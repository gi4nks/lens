import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('fs', () => ({
  default: {
    existsSync: vi.fn(() => false),
    readFileSync: vi.fn(),
    writeFileSync: vi.fn(),
    mkdirSync: vi.fn(),
  },
  existsSync: vi.fn(() => false),
  readFileSync: vi.fn(),
  writeFileSync: vi.fn(),
  mkdirSync: vi.fn(),
}));

describe('UserConfig', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('returns defaults when no config file exists', async () => {
    const { loadConfig } = await import('../UserConfig.js');
    const config = loadConfig();
    expect(config.theme).toBe('dark');
    expect(config.editor).toBe('vim');
    expect(config.multiLine).toBe(false);
    expect(config.showPrompt).toBe(false);
    expect(config.scrollback).toBe(5000);
    expect(config.defaultShell).toBe('zsh');
  });
});
