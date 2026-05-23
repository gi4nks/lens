import { streamText, CoreMessage } from 'ai';
import { createAIModel, listModels as wiseListModels, ProviderName, ProviderConfig as WiseProviderConfig } from '@gi4nks/wise';
import { AIProvider, Message, ProviderConfig, ModelInfo } from './types.js';

export class WiseAIProvider implements AIProvider {
  private providerName: ProviderName;
  private modelId: string;
  private wiseConfig: WiseProviderConfig;

  constructor(provider: string, config: Partial<ProviderConfig>) {
    this.providerName = provider.toLowerCase() as ProviderName;
    this.modelId = config.model || '';
    
    const baseUrl = config.endpoint
      ? config.endpoint.replace(/\/api\/chat\/?$/, '')
      : undefined;
    this.wiseConfig = {
      anthropic: this.providerName === 'anthropic' ? { apiKey: config.apiKey || '' } : undefined,
      gemini: this.providerName === 'gemini' ? { apiKey: config.apiKey || '' } : undefined,
      ollama: this.providerName === 'ollama' ? { baseUrl } : undefined,
    };
  }

  async *streamChat(messages: Message[]): AsyncGenerator<string, void, unknown> {
    const model = createAIModel(this.providerName, this.modelId, this.wiseConfig);
    
    // Map lens messages to AI SDK v6 CoreMessage format
    const aiMessages: CoreMessage[] = messages.map(m => ({
      role: m.role as CoreMessage['role'],
      content: m.content,
    }));

    const result = streamText({
      model,
      messages: aiMessages,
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
