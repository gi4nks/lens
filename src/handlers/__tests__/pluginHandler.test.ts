import { describe, it, expect, vi, beforeEach } from 'vitest';

const mockAddHistory = vi.fn();
const mockSetState = vi.fn();
const mockListPlugins = vi.fn();
const mockRegister = vi.fn();
const mockUnregister = vi.fn();

vi.mock('../../store/index.js', () => ({
  useAppStore: { getState: () => ({ addHistory: mockAddHistory }), setState: mockSetState },
}));

vi.mock('../../plugins/PluginSystem.js', () => ({
  pluginRegistry: { listPlugins: mockListPlugins, register: mockRegister, unregister: mockUnregister },
  LensPlugin: {},
}));

describe('handlePlugin', () => {
  beforeEach(() => { vi.clearAllMocks(); });

  it('lists plugins', async () => {
    mockListPlugins.mockReturnValue([{ name: 'test', version: '1.0.0', description: 'A test' }]);
    const { handlePlugin } = await import('../pluginHandler.js');
    await handlePlugin(['list']);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: expect.stringContaining('test v1.0.0') }));
  });

  it('shows empty when no plugins', async () => {
    mockListPlugins.mockReturnValue([]);
    const { handlePlugin } = await import('../pluginHandler.js');
    await handlePlugin(['list']);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: '[Plugin] No plugins loaded' }));
  });

  it('unloads a plugin', async () => {
    mockUnregister.mockReturnValue(true);
    const { handlePlugin } = await import('../pluginHandler.js');
    await handlePlugin(['unload', 'test']);
    expect(mockUnregister).toHaveBeenCalledWith('test');
  });

  it('shows usage for invalid subcommand', async () => {
    const { handlePlugin } = await import('../pluginHandler.js');
    await handlePlugin(['invalid']);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: expect.stringContaining('Usage:') }));
  });
});
