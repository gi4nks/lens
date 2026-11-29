import { AIProvider, Message, ProviderConfig, ModelInfo, StreamRequestOptions, type AgentProviderEvent } from './types.js';
import { WiseAIProvider } from './WiseProvider.js';

export type { AIProvider, Message, ProviderConfig };

/** Store fields needed to resolve a provider endpoint. */
export interface ProviderEndpointStore {
  ollamaUrl?: string;
  omlxUrl?: string;
  opencodeUrl?: string;
}

export function normalizeOmlxEndpoint(url: string): string {
  return url.replace(/^http:\/\/parmenide:(?:8010|11234|11434)(?=\/|$)/i, 'http://parmenide:8000');
}

/**
 * Single routing point for provider endpoints (SPEC-107):
 * - Ollama → `{url}/api/chat` (lens convention, wise strips it back)
 * - oMLX → OpenAI-compatible base URL (default parmenide:8000/v1)
 * - OpenCode → OpenAI-compatible base URL (default opencode.ai/zen/v1)
 */
export function resolveProviderEndpoint(provider: string, store: ProviderEndpointStore): string | undefined {
  switch (provider.toLowerCase()) {
    case 'ollama':
      return `${store.ollamaUrl || 'http://127.0.0.1:8000'}/api/chat`;
    case 'omlx':
      return normalizeOmlxEndpoint(store.omlxUrl || 'http://parmenide:8000/v1');
    case 'opencode':
      return store.opencodeUrl || 'https://opencode.ai/zen/v1';
    default:
      return undefined;
  }
}

export function createProvider(name: string, config: Partial<ProviderConfig>): AIProvider {
  switch (name.toLowerCase()) {
    case 'ollama':
    case 'gemini':
    case 'anthropic':
    case 'omlx':
    case 'opencode':
    case 'openai':
      return new WiseAIProvider(name, config);
    default:
      throw new Error(`Unknown provider: ${name}`);
  }
}

// ─── Legacy Providers (kept for OpenAI or as reference) ──────────────────────

export class OpenAIProvider implements AIProvider {
  private model: string;
  private apiKey: string;
  private endpoint: string;

  constructor(config: Partial<ProviderConfig> = {}) {
    this.model = config.model || 'gpt-4o';
    this.apiKey = config.apiKey || '';
    this.endpoint = config.endpoint || 'https://api.openai.com/v1/chat/completions';
  }

  async *streamWithTools(messages: import('ai').ModelMessage[], tools: import('ai').ToolSet, options: StreamRequestOptions = {}): AsyncGenerator<AgentProviderEvent, void, unknown> {
    const provider = new WiseAIProvider('openai', { model: this.model, apiKey: this.apiKey, endpoint: this.endpoint.replace(/\/chat\/completions$/, '') });
    yield* provider.streamWithTools(messages, tools, options);
  }

  async *streamChat(messages: Message[], options: StreamRequestOptions = {}): AsyncGenerator<string, void, unknown> {
    if (!this.apiKey) throw new Error('OpenAI API key not set. Use /config to configure it.');

    const response = await fetch(this.endpoint, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': `Bearer ${this.apiKey}`,
      },
      body: JSON.stringify({ model: this.model, messages, stream: true }),
      signal: options.signal,
    });

    if (!response.ok) {
      const err = await response.text();
      throw new Error(`OpenAI error ${response.status}: ${err}`);
    }
    if (!response.body) throw new Error('No response body from OpenAI');

    const reader = response.body.getReader();
    const decoder = new TextDecoder('utf-8');
    let buffer = '';

    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split('\n');
      buffer = lines.pop() ?? '';
      for (const line of lines) {
        if (!line.startsWith('data: ') || line === 'data: [DONE]') continue;
        try {
          const parsed = JSON.parse(line.slice(6));
          const text = parsed?.choices?.[0]?.delta?.content;
          if (text) yield text;
        } catch {}
      }
    }
  }

  async listModels(): Promise<ModelInfo[]> {
    if (!this.apiKey) return [];
    try {
      const baseUrl = this.endpoint.replace(/\/chat\/completions$/, '');
      const response = await fetch(`${baseUrl}/models`, {
        headers: { 'Authorization': `Bearer ${this.apiKey}` },
      });
      if (!response.ok) return [];
      const data = await response.json() as { data?: { id: string }[] };
      return (data?.data || []).map(m => ({
        id: m.id,
        name: m.id,
        provider: 'openai' as const,
      }));
    } catch {
      return [];
    }
  }

  async embed(text: string): Promise<number[]> {
    if (!this.apiKey) return [];
    const url = 'https://api.openai.com/v1/embeddings';
    try {
      const response = await fetch(url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Authorization': `Bearer ${this.apiKey}`,
        },
        body: JSON.stringify({
          model: 'text-embedding-3-small',
          input: text,
        }),
      });
      if (!response.ok) return [];
      const data = await response.json() as { data?: { embedding?: number[] }[] };
      return data?.data?.[0]?.embedding || [];
    } catch {
      return [];
    }
  }
}
