import { afterEach, describe, expect, it, vi } from 'vitest';

const ptyState = vi.hoisted(() => ({
  onExit: undefined as ((event: { exitCode: number }) => void) | undefined,
  onData: undefined as ((data: string) => void) | undefined,
  writes: [] as string[],
}));

vi.mock('@lydell/node-pty', () => ({
  spawn: () => ({
    onData: (callback: (data: string) => void) => { ptyState.onData = callback; },
    onExit: (callback: (event: { exitCode: number }) => void) => { ptyState.onExit = callback; },
    kill: () => undefined,
    write: (data: string) => { ptyState.writes.push(data); },
    resize: () => undefined,
  }),
}));

describe('ShellManager child process lifecycle', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    ptyState.onExit = undefined;
    ptyState.onData = undefined;
    ptyState.writes = [];
  });

  it('does not terminate Lens or restore its alt screen when a shell PTY exits', async () => {
    const { ShellManager } = await import('../ShellManager.js');
    const exit = vi.spyOn(process, 'exit').mockImplementation((() => { throw new Error('process.exit called'); }) as never);
    const stdoutWrite = vi.spyOn(process.stdout, 'write').mockImplementation((() => true) as never);
    const shell = new ShellManager();
    shell.start();

    expect(ptyState.onExit).toBeDefined();
    expect(() => ptyState.onExit?.({ exitCode: 1 })).not.toThrow();
    expect(exit).not.toHaveBeenCalled();
    expect(stdoutWrite).not.toHaveBeenCalledWith('\u001b[?1049l');
  });

  it('enters interactive mode for SSH, forwards raw terminal output, and exits on the shell marker', async () => {
    const { ShellManager } = await import('../ShellManager.js');
    const shell = new ShellManager();
    const mode = vi.fn();
    const raw = vi.fn();
    const completed = vi.fn();
    shell.start();
    shell.on('interactive', mode);
    shell.on('interactiveData', raw);
    shell.on('exitCode', completed);

    shell.write('ssh gianluca@platone\r');
    expect(shell.isInteractive).toBe(true);
    expect(mode).toHaveBeenLastCalledWith(true);
    ptyState.onData?.('\u001b[?1049hPassword: ');
    expect(raw).toHaveBeenCalledWith('\u001b[?1049hPassword: ');
    expect(shell.isInteractive).toBe(true);

    ptyState.onData?.('\u001b]9001;exitCode=0\u0007');
    expect(shell.isInteractive).toBe(false);
    expect(mode).toHaveBeenLastCalledWith(false);
    expect(completed).toHaveBeenCalledWith(0);
  });
});
