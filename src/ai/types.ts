export interface Message {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface ProviderConfig {
  model: string;
  apiKey?: string;
  endpoint?: string;
}

export interface StreamRequestOptions {
  /** Disable provider reasoning for short Ollama requests when supported. */
  think?: boolean;
  /** Cancel an in-flight provider request with the owning goal/run. */
  signal?: AbortSignal;
  /** Provider SDK messages from the latest fully completed tool step; kept by callers in memory only. */
  onStepMessages?: (checkpoint: { messages: import('ai').ModelMessage[]; instructions: string }) => void;
  /** Additional system instructions when resuming from provider-native messages. */
  instructions?: string;
}

export type AgentProviderEvent =
  | { type: 'text'; text: string }
  | { type: 'tool-call'; name: string; input: unknown; toolCallId?: string }
  | { type: 'tool-result'; name: string; output: unknown; toolCallId?: string }
  | { type: 'tool-error'; name: string; error: string; toolCallId?: string };

export interface ModelInfo {
  id: string;
  name: string;
  provider: string;
}

export interface AIProvider {
  streamChat(messages: Message[], options?: StreamRequestOptions): AsyncGenerator<string, void, unknown>;
  streamWithTools?(messages: import('ai').ModelMessage[], tools: import('ai').ToolSet, options?: StreamRequestOptions): AsyncGenerator<AgentProviderEvent, void, unknown>;
  embed(text: string): Promise<number[]>;
  listModels(): Promise<ModelInfo[]>;
}
