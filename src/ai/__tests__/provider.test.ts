import { describe, it, expect } from 'vitest';
import { createProvider, normalizeOmlxEndpoint, resolveProviderEndpoint } from '../Provider.js';
import { WiseAIProvider } from '../WiseProvider.js';

describe('createProvider routing (SPEC-107)', () => {
  it('routes OMLX to WiseAIProvider', () => {
    const p = createProvider('OMLX', { model: 'mlx-community/Qwen2.5-32B-Instruct-4bit', apiKey: 'k' });
    expect(p).toBeInstanceOf(WiseAIProvider);
  });

  it('routes opencode to WiseAIProvider', () => {
    expect(createProvider('opencode', { model: 'x', apiKey: 'k' })).toBeInstanceOf(WiseAIProvider);
  });

  it('routes openai through Wise for native structured tool calls', () => {
    expect(createProvider('openai', { model: 'gpt-4o', apiKey: 'k' })).toBeInstanceOf(WiseAIProvider);
  });

  it('throws for unknown providers', () => {
    expect(() => createProvider('unknown', {})).toThrow('Unknown provider');
  });
});

describe('resolveProviderEndpoint (SPEC-107)', () => {
  it('resolves omlx with the parmenide default', () => {
    expect(resolveProviderEndpoint('OMLX', {})).toBe('http://parmenide:8000/v1');
    expect(resolveProviderEndpoint('OMLX', { omlxUrl: 'http://parmenide:11434/v1' })).toBe('http://parmenide:8000/v1');
    expect(resolveProviderEndpoint('omlx', { omlxUrl: 'http://x:9999/v1' })).toBe('http://x:9999/v1');
  });

  it('normalizes saved legacy Parmenide ports for display and requests', () => {
    expect(normalizeOmlxEndpoint('http://parmenide:11434/v1')).toBe('http://parmenide:8000/v1');
    expect(normalizeOmlxEndpoint('http://other-host:11434/v1')).toBe('http://other-host:11434/v1');
  });

  it('resolves opencode with the default gateway', () => {
    expect(resolveProviderEndpoint('opencode', {})).toBe('https://opencode.ai/zen/v1');
    expect(resolveProviderEndpoint('opencode', { opencodeUrl: 'http://gw:9999/v1' })).toBe('http://gw:9999/v1');
  });

  it('resolves ollama with the /api/chat suffix convention', () => {
    expect(resolveProviderEndpoint('ollama', {})).toBe('http://127.0.0.1:8000/api/chat');
    expect(resolveProviderEndpoint('ollama', { ollamaUrl: 'http://parmenide:11434' })).toBe('http://parmenide:11434/api/chat');
  });

  it('returns undefined for providers without an endpoint concept', () => {
    expect(resolveProviderEndpoint('gemini', {})).toBeUndefined();
  });
});

describe('WiseAIProvider wiseConfig (SPEC-107)', () => {
  function wiseConfig(provider: string, endpoint?: string, apiKey = 'k') {
    const p = createProvider(provider, { model: 'm', apiKey, endpoint }) as WiseAIProvider;
    return (p as unknown as { wiseConfig: Record<string, unknown> }).wiseConfig;
  }

  it('builds omlx config with normalized baseUrl', () => {
    const wc = wiseConfig('OMLX', 'http://parmenide:8000/v1/');
    expect(wc.omlx).toEqual({ apiKey: 'k', baseUrl: 'http://parmenide:8000/v1' });
    expect(wc.ollama).toBeUndefined();
    expect(wc.opencode).toBeUndefined();
  });

  it('builds opencode config with normalized baseUrl', () => {
    const wc = wiseConfig('opencode', 'https://opencode.ai/zen/v1/');
    expect(wc.opencode).toEqual({ apiKey: 'k', baseUrl: 'https://opencode.ai/zen/v1' });
  });

  it('strips the /api/chat suffix for ollama', () => {
    const wc = wiseConfig('ollama', 'http://localhost:11434/api/chat');
    expect(wc.ollama).toEqual({ baseUrl: 'http://localhost:11434', apiKey: 'k' });
  });

  it('falls back to provider defaults when no endpoint is passed', () => {
    const wc = wiseConfig('OMLX');
    expect(wc.omlx).toEqual({ apiKey: 'k', baseUrl: 'http://parmenide:8000/v1' });
  });

  it('uses the model context limit for the native Ollama client', () => {
    const p = createProvider('ollama', { model: 'qwen3.5:9b-mlx', apiKey: 'k' }) as WiseAIProvider;
    const wc = (p as unknown as { wiseConfig: Record<string, unknown> }).wiseConfig;
    expect(wc.ollama).toEqual({
      baseUrl: 'http://127.0.0.1:8000',
      apiKey: 'k',
      extraBody: { num_ctx: 8192 },
    });
  });

  it('includes OpenAI configuration in Wise for structured tool calling', () => {
    const p = createProvider('openai', { model: 'gpt-4o', apiKey: 'test-key', endpoint: 'https://api.openai.com/v1' }) as WiseAIProvider;
    const wc = (p as unknown as { wiseConfig: Record<string, unknown> }).wiseConfig;
    expect(wc.openai).toEqual({ apiKey: 'test-key', baseUrl: 'https://api.openai.com/v1' });
  });

  it('surfaces stream errors instead of silently yielding an empty stream', async () => {
    const p = createProvider('ollama', {
      model: 'qwen3.5:9b-mlx',
      endpoint: 'http://127.0.0.1:1/api/chat',
    });

    await expect(async () => {
      for await (const chunk of p.streamChat([{ role: 'user', content: 'ciao' }])) {
        expect(chunk).toBeDefined();
      }
    }).rejects.toThrow(/AI request failed \(ollama qwen3\.5:9b-mlx @ http:\/\/127\.0\.0\.1:1\)/);
  });
});
