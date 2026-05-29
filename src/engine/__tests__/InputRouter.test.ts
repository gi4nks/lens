import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('../../modules/ContextParser.js', () => ({
  ContextParser: {
    isShellCommand: vi.fn(),
  },
}));

describe('InputRouter', () => {
  let InputRouter: typeof import('../InputRouter.js').InputRouter;
  let ContextParser: typeof import('../../modules/ContextParser.js').ContextParser;

  beforeEach(async () => {
    vi.clearAllMocks();
    InputRouter = (await import('../InputRouter.js')).InputRouter;
    ContextParser = (await import('../../modules/ContextParser.js')).ContextParser;
  });

  it('classifies slash commands', async () => {
    const router = new InputRouter();
    expect(await router.classify('/help')).toBe('slash');
    expect(await router.classify('/config show')).toBe('slash');
  });

  it('classifies shell commands as shell', async () => {
    vi.mocked(ContextParser.isShellCommand).mockResolvedValue(true);
    const router = new InputRouter();
    const result = await router.classify('ls');
    expect(result).toBe('shell');
  });

  it('classifies unknown commands as ai', async () => {
    vi.mocked(ContextParser.isShellCommand).mockResolvedValue(false);
    const router = new InputRouter();
    const result = await router.classify('what is the weather?');
    expect(result).toBe('ai');
  });
});
