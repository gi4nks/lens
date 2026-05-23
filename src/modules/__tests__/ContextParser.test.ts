import { describe, it, expect, vi, beforeEach } from 'vitest';
import { ContextParser } from '../ContextParser.js';
import { exec } from 'child_process';

vi.mock('child_process', () => ({
  exec: vi.fn()
}));

describe('ContextParser', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    // Reset private cache for tests if possible, 
    // but since it's private static we might need a workaround 
    // or just rely on the fact that first calls will populate it.
    (ContextParser as any).shellCache.clear();
  });

  describe('isShellCommand', () => {
    it('should return true for empty input', async () => {
      expect(await ContextParser.isShellCommand('')).toBe(true);
      expect(await ContextParser.isShellCommand('  ')).toBe(true);
    });

    it('should return true for slash commands', async () => {
      expect(await ContextParser.isShellCommand('/help')).toBe(true);
      expect(await ContextParser.isShellCommand('/gpt test')).toBe(true);
    });

    it('should return true for builtins', async () => {
      expect(await ContextParser.isShellCommand('ls -la')).toBe(true);
      expect(await ContextParser.isShellCommand('cd ..')).toBe(true);
    });

    it('should return true for relative or absolute paths', async () => {
      expect(await ContextParser.isShellCommand('./script.sh')).toBe(true);
      expect(await ContextParser.isShellCommand('/usr/bin/python')).toBe(true);
    });

    it('should return true if which finds the command', async () => {
      const mockExec = vi.mocked(exec);
      mockExec.mockImplementation((cmd, callback: any) => {
        callback(null, { stdout: '/usr/bin/custom-cmd\n' });
        return {} as any;
      });

      const result = await ContextParser.isShellCommand('custom-cmd');
      expect(result).toBe(true);
      expect(mockExec).toHaveBeenCalledWith('which custom-cmd', expect.any(Function));
    });

    it('should return false if which does not find the command', async () => {
      const mockExec = vi.mocked(exec);
      mockExec.mockImplementation((cmd, callback: any) => {
        callback(new Error('not found'), { stdout: '' });
        return {} as any;
      });

      const result = await ContextParser.isShellCommand('unknown-cmd');
      expect(result).toBe(false);
    });

    it('should use cache for subsequent calls', async () => {
      const mockExec = vi.mocked(exec);
      mockExec.mockImplementation((cmd, callback: any) => {
        callback(null, { stdout: '/usr/bin/cached-cmd\n' });
        return {} as any;
      });

      await ContextParser.isShellCommand('cached-cmd');
      await ContextParser.isShellCommand('cached-cmd');
      
      expect(mockExec).toHaveBeenCalledTimes(1);
    });
  });

  describe('getHints', () => {
    it('should return slash commands for empty input', () => {
      const hints = ContextParser.getHints('', '/home');
      expect(hints).toContain('/help');
      expect(hints).toContain('/gpt');
    });

    it('should return matching slash commands', () => {
      const hints = ContextParser.getHints('/h', '/home');
      expect(hints).toContain('/help');
      expect(hints).toContain('/history');
      expect(hints).not.toContain('/gpt');
    });
  });
});
