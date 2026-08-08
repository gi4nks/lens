import { describe, it, expect } from 'vitest';
import { createProvider, resolveProviderEndpoint } from '../Provider.js';
import { WiseAIProvider } from '../WiseProvider.js';

describe('createProvider routing (SPEC-107)', () => {
  it('routes OMLX to WiseAIProvider', () => {
    const p = createProvider('OMLX', { model: 'mlx-community/Qwen2.5-32B-Instruct-4bit', apiKey: 'k' });
    expect(p).toBeInstanceOf(WiseAIProvider);
  });

  it('routes opencode to WiseAIProvider', () => {
    expect(createProvider('opencode', { model: 'x', apiKey: 'k' })).toBeInstanceOf(WiseAIProvider);
  });

  it('keeps openai on the legacy provider', () => {
    expect(createProvider('openai', { model: 'gpt-4o', apiKey: 'k' })).not.toBeInstanceOf(WiseAIProvider);
  });

  it('throws for unknown providers', () => {
    expect(() => createProvider('unknown', {})).toThrow('Unknown provider');
  });
});

describe('resolveProviderEndpoint (SPEC-107)', () => {
  it('resolves omlx with the parmenide default', () => {
    expect(resolveProviderEndpoint('OMLX', {})).toBe('http://parmenide:8010/v1');
    expect(resolveProviderEndpoint('omlx', { omlxUrl: 'http://x:9999/v1' })).toBe('http://x:9999/v1');
  });

  it('resolves opencode with the default gateway', () => {
    expect(resolveProviderEndpoint('opencode', {})).toBe('https://opencode.ai/zen/v1');
    expect(resolveProviderEndpoint('opencode', { opencodeUrl: 'http://gw:9999/v1' })).toBe('http://gw:9999/v1');
  });

  it('resolves ollama with the /api/chat suffix convention', () => {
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
    const wc = wiseConfig('OMLX', 'http://parmenide:8010/v1/');
    expect(wc.omlx).toEqual({ apiKey: 'k', baseUrl: 'http://parmenide:8010/v1' });
    expect(wc.ollama).toBeUndefined();
    expect(wc.opencode).toBeUndefined();
  });

  it('builds opencode config with normalized baseUrl', () => {
    const wc = wiseConfig('opencode', 'https://opencode.ai/zen/v1/');
    expect(wc.opencode).toEqual({ apiKey: 'k', baseUrl: 'https://opencode.ai/zen/v1' });
  });

  it('strips the /api/chat suffix for ollama', () => {
    const wc = wiseConfig('ollama', 'http://localhost:11434/api/chat');
    expect(wc.ollama).toEqual({ baseUrl: 'http://localhost:11434' });
  });

  it('falls back to provider defaults when no endpoint is passed', () => {
    const wc = wiseConfig('OMLX');
    expect(wc.omlx).toEqual({ apiKey: 'k', baseUrl: 'http://parmenide:8010/v1' });
  });
});
