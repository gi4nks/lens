import { describe, it, expect, vi, beforeEach } from 'vitest';

const mockList = vi.fn();
const mockAdd = vi.fn();
const mockRemove = vi.fn();
const mockSetAliases = vi.fn();
const mockAddHistory = vi.fn();
const mockSetState = vi.fn();

vi.mock('../../store/index.js', () => ({
  useAppStore: { getState: () => ({ addHistory: mockAddHistory, setAliases: mockSetAliases }), setState: mockSetState },
}));

vi.mock('../../alias/AliasManager.js', () => ({
  aliasManager: { list: mockList, add: mockAdd, remove: mockRemove },
}));

describe('handleAlias', () => {
  beforeEach(() => { vi.clearAllMocks(); });

  it('lists aliases', async () => {
    mockList.mockReturnValue([{ name: 'g', command: 'git' }]);
    const { handleAlias } = await import('../aliasHandler.js');
    handleAlias([]);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: '  g → git' }));
  });

  it('shows empty message when no aliases', async () => {
    mockList.mockReturnValue([]);
    const { handleAlias } = await import('../aliasHandler.js');
    handleAlias([]);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: '[Alias] No aliases defined' }));
  });

  it('adds an alias', async () => {
    mockList.mockReturnValue([{ name: 'g', command: 'git' }]);
    const { handleAlias } = await import('../aliasHandler.js');
    handleAlias(['add', 'g', 'git']);
    expect(mockAdd).toHaveBeenCalledWith('g', 'git');
    expect(mockSetAliases).toHaveBeenCalled();
  });

  it('removes an alias', async () => {
    mockRemove.mockReturnValue(true);
    mockList.mockReturnValue([]);
    const { handleAlias } = await import('../aliasHandler.js');
    handleAlias(['remove', 'g']);
    expect(mockRemove).toHaveBeenCalledWith('g');
  });
});
