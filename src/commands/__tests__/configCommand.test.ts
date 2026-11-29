import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { CommandContext } from '../../modules/CommandRegistry.js';

vi.mock('../../config/UserConfig.js', () => ({
  loadConfig: vi.fn(() => ({
    theme: 'dark',
    editor: 'vim',
    multiLine: false,
    showPrompt: true,
    scrollback: 5000,
    defaultShell: 'zsh',
  })),
  saveConfig: vi.fn(),
}));

describe('/config command', () => {
  let ctx: { args: string[]; raw: string; addHistory: CommandContext['addHistory'] };

  beforeEach(async () => {
    vi.clearAllMocks();
    ctx = {
      args: [],
      raw: '',
      addHistory: vi.fn() as unknown as CommandContext['addHistory'],
    };
  });

  it('/config show displays current configuration', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    expect(cmd).toBeDefined();
    ctx.args = ['show'];
    await cmd!.execute(ctx);
    const { loadConfig } = await import('../../config/UserConfig.js');
    expect(loadConfig).toHaveBeenCalled();
    expect(ctx.addHistory).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'system', content: '[Config] Current configuration:' })
    );
  });

  it('/config with no arguments shows current configuration', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    ctx.args = [];
    await cmd!.execute(ctx);
    expect(ctx.addHistory).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'system', content: '[Config] Current configuration:' })
    );
  });

  it('/config set <key> <value> saves config and confirms', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    ctx.args = ['set', 'theme', 'light'];
    await cmd!.execute(ctx);
    const { saveConfig } = await import('../../config/UserConfig.js');
    expect(saveConfig).toHaveBeenCalledWith({ theme: 'light' });
    expect(ctx.addHistory).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'system', content: '[Config] theme set to light' })
    );
  });

  it('/config set parses boolean values', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    ctx.args = ['set', 'multiLine', 'true'];
    await cmd!.execute(ctx);
    const { saveConfig } = await import('../../config/UserConfig.js');
    expect(saveConfig).toHaveBeenCalledWith({ multiLine: true });
    expect(ctx.addHistory).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'system', content: '[Config] multiLine set to true' })
    );
  });

  it('/config set parses numeric scrollback value', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    ctx.args = ['set', 'scrollback', '10000'];
    await cmd!.execute(ctx);
    const { saveConfig } = await import('../../config/UserConfig.js');
    expect(saveConfig).toHaveBeenCalledWith({ scrollback: 10000 });
  });

  it('/config with invalid usage shows help message', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    registerBuiltinCommands();
    const cmd = commandRegistry.getCommand('/config');
    ctx.args = ['set'];
    await cmd!.execute(ctx);
    expect(ctx.addHistory).toHaveBeenCalledWith(
      expect.objectContaining({ content: 'Usage: /config show | /config set <key> <value>' })
    );
  });

  it('/settings opens interactive settings view', async () => {
    const { registerBuiltinCommands } = await import('../index.js');
    const { commandRegistry } = await import('../../modules/CommandRegistry.js');
    const { useAppStore } = await import('../../store/index.js');
    registerBuiltinCommands();
    useAppStore.setState({ view: 'shell' });
    const cmd = commandRegistry.getCommand('/settings');
    expect(cmd).toBeDefined();
    await cmd!.execute(ctx);
    expect(useAppStore.getState().view).toBe('config');
  });
});
