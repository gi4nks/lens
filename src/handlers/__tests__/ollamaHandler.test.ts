import { describe, it, expect, vi, beforeEach } from 'vitest';

const mockSetOllamaUrl = vi.fn();
const mockAddHistory = vi.fn();
const mockSetState = vi.fn();

vi.mock('../../store/index.js', () => ({
    useAppStore: { getState: () => ({ ollamaUrl: 'http://127.0.0.1:8000', setOllamaUrl: mockSetOllamaUrl, addHistory: mockAddHistory }), setState: mockSetState },
}));

describe('handleOllama', () => {
  beforeEach(() => { vi.clearAllMocks(); });

  it('sets the Ollama URL when provided', async () => {
    const { handleOllama } = await import('../ollamaHandler.js');
    await handleOllama(['http://remote-host:8000']);
    expect(mockSetOllamaUrl).toHaveBeenCalledWith('http://remote-host:8000');
  });

  it('shows current URL when no args', async () => {
    const { handleOllama } = await import('../ollamaHandler.js');
    await handleOllama([]);
    expect(mockAddHistory).toHaveBeenCalledWith(expect.objectContaining({ content: '[Config] Current Ollama URL: http://127.0.0.1:8000' }));
    expect(mockSetOllamaUrl).not.toHaveBeenCalled();
  });
});
