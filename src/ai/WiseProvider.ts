import { streamText, ModelMessage } from 'ai';
import { createAIModel, listModels as wiseListModels, ProviderName, ProviderConfig as WiseProviderConfig } from '@gi4nks/wise';
import { AIProvider, Message as LensMessage, ProviderConfig, ModelInfo } from './types.js';

const DEFAULT_BASE_URLS: Record<string, string> = {
  omlx: 'http://parmenide:8010/v1',
  opencode: 'https://opencode.ai/zen/v1',
  ollama: 'http://localhost:11434',
};

export class WiseAIProvider implements AIProvider {
  private providerName: ProviderName;
  private modelId: string;
  private wiseConfig: WiseProviderConfig;

  constructor(provider: string, config: Partial<ProviderConfig>) {
    this.providerName = provider.toLowerCase() as ProviderName;
    this.modelId = config.model || '';

    // lens passes `{ollamaUrl}/api/chat` for Ollama; oMLX/OpenCode endpoints are
    // OpenAI-compatible base URLs as-is. Normalize trailing slashes only.
    const baseUrl = (config.endpoint ?? DEFAULT_BASE_URLS[this.providerName])
      ?.replace(/\/api\/chat\/?$/, '')
      .replace(/\/+$/, '');
    const apiKey = config.apiKey || '';

    this.wiseConfig = {
      anthropic: this.providerName === 'anthropic' ? { apiKey } : undefined,
      gemini: this.providerName === 'gemini' ? { apiKey } : undefined,
      ollama: this.providerName === 'ollama' ? { baseUrl } : undefined,
      omlx: this.providerName === 'omlx' ? { apiKey, baseUrl } : undefined,
      opencode: this.providerName === 'opencode' ? { apiKey, baseUrl } : undefined,
    };
  }

  async *streamChat(messages: LensMessage[]): AsyncGenerator<string, void, unknown> {
    const model = createAIModel(this.providerName, this.modelId, this.wiseConfig);

    // AI SDK v7: system messages must go through the `instructions` option
    // (openai-compatible providers reject `role: 'system'` in messages).
    const system = messages.filter(m => m.role === 'system').map(m => m.content).join('\n');
    const aiMessages = messages
      .filter(m => m.role !== 'system')
      .map(m => ({
        role: m.role,
        content: m.content,
      })) as ModelMessage[];

    const result = streamText({
      model,
      messages: aiMessages,
      ...(system ? { instructions: system } : {}),
    });

    for await (const delta of result.textStream) {
      yield delta;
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
      const baseUrl = this.wiseConfig.ollama?.baseUrl || 'http://localhost:11434';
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
