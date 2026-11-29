import { streamText, ModelMessage, stepCountIs, type ToolSet } from 'ai';
import { createAIModel, listModels as wiseListModels, ProviderName, ProviderConfig as WiseProviderConfig } from '@gi4nks/wise';
import { AIProvider, Message as LensMessage, ProviderConfig, ModelInfo, StreamRequestOptions, type AgentProviderEvent } from './types.js';
import { estimateInputTokens, fitMessagesToBudget, fitModelMessagesToBudget, ollamaModelBudget } from './contextBudget.js';

const DEFAULT_BASE_URLS: Record<string, string> = {
  omlx: 'http://parmenide:8000/v1',
  opencode: 'https://opencode.ai/zen/v1',
  ollama: 'http://127.0.0.1:8000',
};

let ollamaRequestQueue: Promise<void> = Promise.resolve();

async function acquireOllamaRequest(): Promise<() => void> {
  let release!: () => void;
  const next = new Promise<void>((resolve) => { release = resolve; });
  const previous = ollamaRequestQueue;
  ollamaRequestQueue = previous.then(() => next);
  await previous;
  return release;
}

export class WiseAIProvider implements AIProvider {
  private providerName: ProviderName;
  private modelId: string;
  private baseUrl: string | undefined;
  private wiseConfig: WiseProviderConfig;

  constructor(provider: string, config: Partial<ProviderConfig>) {
    this.providerName = provider.toLowerCase() as ProviderName;
    this.modelId = config.model || '';

    // lens passes `{ollamaUrl}/api/chat` for Ollama; oMLX/OpenCode endpoints are
    // OpenAI-compatible base URLs as-is. Normalize trailing slashes only.
    const baseUrl = (config.endpoint ?? DEFAULT_BASE_URLS[this.providerName])
      ?.replace(/\/api\/chat\/?$/, '')
      .replace(/\/+$/, '');
    this.baseUrl = baseUrl;
    const apiKey = config.apiKey || '';
    const modelBudget = this.providerName === 'ollama' ? ollamaModelBudget(this.modelId) : undefined;

    this.wiseConfig = {
      anthropic: this.providerName === 'anthropic' ? { apiKey } : undefined,
      gemini: this.providerName === 'gemini' ? { apiKey } : undefined,
      ollama: this.providerName === 'ollama'
        ? {
            baseUrl,
            ...(apiKey ? { apiKey } : {}),
            ...(modelBudget ? { extraBody: { num_ctx: modelBudget.contextTokens } } : {}),
          }
        : undefined,
      omlx: this.providerName === 'omlx' ? { apiKey, baseUrl } : undefined,
      opencode: this.providerName === 'opencode' ? { apiKey, baseUrl } : undefined,
      openai: this.providerName === 'openai' ? { apiKey, baseUrl } : undefined,
    };
  }

  private formatProviderError(error: unknown): Error {
    const messages: string[] = [];
    let current: unknown = error;
    const seen = new Set<unknown>();
    while (current && typeof current === 'object' && !seen.has(current)) {
      seen.add(current);
      const errObj = current as { message?: unknown; code?: unknown; cause?: unknown };
      if (typeof errObj.message === 'string' && errObj.message.trim()) {
        const msg = errObj.message.trim();
        if (!messages.includes(msg)) {
          messages.push(msg);
        }
      }
      current = errObj.cause;
    }
    const meaningful = messages.filter(m => m.toLowerCase() !== 'fetch failed');
    const detail = (meaningful.length > 0 ? meaningful.join(' — ') : messages.join(' — '))
      || String(error);
    const target = [this.providerName, this.modelId, this.baseUrl ? `@ ${this.baseUrl}` : '']
      .filter(Boolean)
      .join(' ');
    return new Error(`AI request failed (${target}): ${detail}`);
  }

  async *streamChat(messages: LensMessage[], requestOptions: StreamRequestOptions = {}): AsyncGenerator<string, void, unknown> {
    const modelBudget = this.providerName === 'ollama' ? ollamaModelBudget(this.modelId) : undefined;
    const ollamaConfig = this.wiseConfig.ollama;
    const modelConfig = this.providerName === 'ollama' && requestOptions.think !== undefined
      ? {
          ...this.wiseConfig,
          ollama: {
            ...ollamaConfig,
            extraBody: { ...(ollamaConfig?.extraBody ?? {}), think: requestOptions.think },
          },
        }
      : this.wiseConfig;
    const model = createAIModel(this.providerName, this.modelId, modelConfig);

    // AI SDK v7: system messages must go through the `instructions` option
    // (openai-compatible providers reject `role: 'system'` in messages).
    const budgetedMessages = this.providerName === 'ollama'
      ? fitMessagesToBudget(messages, this.modelId).messages
      : messages;
    const system = budgetedMessages.filter(m => m.role === 'system').map(m => m.content).join('\n');
    const aiMessages = budgetedMessages
      .filter(m => m.role !== 'system')
      .map(m => ({
        role: m.role,
        content: m.content,
      })) as ModelMessage[];

    const release = this.providerName === 'ollama' ? await acquireOllamaRequest() : undefined;
    let streamError: unknown;
    try {
      const result = streamText({
        model,
        messages: aiMessages,
        ...(system ? { instructions: system } : {}),
        ...(modelBudget ? { maxOutputTokens: modelBudget.maxOutputTokens } : {}),
        abortSignal: requestOptions.signal,
        onError: ({ error }) => {
          streamError = error;
        },
      });

      for await (const delta of result.textStream) {
        yield delta;
      }

      if (streamError) {
        throw this.formatProviderError(streamError);
      }
    } catch (err) {
      if (streamError && err instanceof Error && err.message.startsWith('AI request failed (')) {
        throw err;
      }
      throw this.formatProviderError(streamError ?? err);
    } finally {
      release?.();
    }
  }

  async *streamWithTools(messages: ModelMessage[], tools: ToolSet, requestOptions: StreamRequestOptions = {}): AsyncGenerator<AgentProviderEvent, void, unknown> {
    const ollamaConfig = this.wiseConfig.ollama;
    const modelConfig = this.providerName === 'ollama' && requestOptions.think !== undefined
      ? { ...this.wiseConfig, ollama: { ...ollamaConfig, extraBody: { ...(ollamaConfig?.extraBody ?? {}), think: requestOptions.think } } }
      : this.wiseConfig;
    const model = createAIModel(this.providerName, this.modelId, modelConfig);
    const modelBudget = this.providerName === 'ollama' ? ollamaModelBudget(this.modelId) : undefined;
    const system = [
      ...messages.filter(m => m.role === 'system').map(m => typeof m.content === 'string' ? m.content : JSON.stringify(m.content)),
      requestOptions.instructions,
    ].filter(Boolean).join('\n\n');
    const aiMessages = messages.filter(m => m.role !== 'system');
    const fitStep = (stepMessages: ModelMessage[], stepInstructions: string) => fitModelMessagesToBudget(
      stepMessages,
      this.modelId,
      700 + estimateInputTokens([{ role: 'system', content: stepInstructions }]),
    ).messages;
    const release = this.providerName === 'ollama' ? await acquireOllamaRequest() : undefined;
    let streamError: unknown;
    try {
      const result = streamText({
        model, messages: aiMessages, ...(system ? { instructions: system } : {}), tools,
        stopWhen: stepCountIs(6), abortSignal: requestOptions.signal,
        // Tool schemas are sent alongside messages. Keep a conservative slice
        // of the input allowance free for them on every SDK-managed tool step.
        prepareStep: ({ messages, instructions }) => {
          const instructionText = typeof instructions === 'string' ? instructions : instructions ? JSON.stringify(instructions) : system;
          const fitted = modelBudget ? fitStep(messages, instructionText) : messages;
          requestOptions.onStepMessages?.({ messages: fitted, instructions: instructionText });
          return { messages: fitted };
        },
        ...(modelBudget ? { maxOutputTokens: modelBudget.maxOutputTokens } : {}),
        onError: ({ error }) => { streamError = error; },
      });
      for await (const part of result.fullStream) {
        if (part.type === 'text-delta') yield { type: 'text', text: part.text };
        else if (part.type === 'tool-call') yield { type: 'tool-call', name: part.toolName, input: part.input, ...(part.toolCallId ? { toolCallId: part.toolCallId } : {}) };
        else if (part.type === 'tool-result') yield { type: 'tool-result', name: part.toolName, output: part.output, ...(part.toolCallId ? { toolCallId: part.toolCallId } : {}) };
        else if (part.type === 'tool-error') yield { type: 'tool-error', name: part.toolName, error: String(part.error), ...(part.toolCallId ? { toolCallId: part.toolCallId } : {}) };
        else if (part.type === 'error') streamError = part.error;
      }
      if (streamError) throw this.formatProviderError(streamError);
    } catch (error) {
      if (error instanceof Error && error.message.startsWith('AI request failed (')) throw error;
      throw this.formatProviderError(streamError ?? error);
    } finally {
      release?.();
    }
  }

  async listModels(): Promise<ModelInfo[]> {
    try {
      const models = await wiseListModels(this.providerName, this.wiseConfig);
      return models.map(m => ({ id: m.id, name: m.name || m.id, provider: this.providerName }));
    } catch {
      return [];
    }
  }

  async embed(text: string): Promise<number[]> {
    // Keep legacy embed logic if needed, or implement via wise if we add it
    if (this.providerName === 'ollama') {
      const baseUrl = this.wiseConfig.ollama?.baseUrl || 'http://127.0.0.1:8000';
      const embedEndpoint = `${baseUrl}/api/embeddings`;
      try {
        const response = await fetch(embedEndpoint, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ model: this.modelId, prompt: text }),
        });
        if (!response.ok) return [];
        const data = await response.json() as { embedding?: number[] };
        return data?.embedding || [];
      } catch {
        return [];
      }
    }
    return [];
  }
}
