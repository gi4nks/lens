export interface Message {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface ProviderConfig {
  model: string;
  apiKey?: string;
  endpoint?: string;
}

export interface ModelInfo {
  id: string;
  name: string;
  provider: string;
}

export interface AIProvider {
  streamChat(messages: Message[]): AsyncGenerator<string, void, unknown>;
  embed(text: string): Promise<number[]>;
  listModels(): Promise<ModelInfo[]>;
}
