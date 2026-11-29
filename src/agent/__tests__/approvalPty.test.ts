import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as pty from '@lydell/node-pty';
import { afterEach, describe, expect, it } from 'vitest';

const tempDirs: string[] = [];
const workerPath = fileURLToPath(new URL('./approvalPtyWorker.tsx', import.meta.url));
const patchWorkerPath = fileURLToPath(new URL('./patchApprovalPtyWorker.tsx', import.meta.url));
const tsxLoaderPath = fileURLToPath(import.meta.resolve('tsx/esm'));

afterEach(() => {
  for (const dir of tempDirs.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

describe.skipIf(process.platform === 'win32')('agent approval through the real Lens prompt in a PTY', () => {
  it.each([
    { input: 'y', expected: 'approved' },
    { input: 'n', expected: 'declined' },
  ])('routes terminal input "$input" to the patch approval without submitting it to the shell', async ({ input, expected }) => {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-approval-pty-home-'));
    tempDirs.push(home);
    const terminal = pty.spawn(process.execPath, ['--import', tsxLoaderPath, workerPath], {
      name: 'xterm-256color', cols: 100, rows: 24, cwd: process.cwd(),
      env: { ...process.env, HOME: home, TERM: 'xterm-256color' },
    });

    let output = '';
    terminal.onData(chunk => { output += chunk; });
    const waitFor = async (predicate: () => boolean, label: string) => {
      const deadline = Date.now() + 10_000;
      while (!predicate() && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 20));
      expect(predicate(), `PTY did not reach ${label}. Output:\n${output}`).toBe(true);
    };

    try {
      await waitFor(() => output.includes('__READY__'), 'approval prompt');
      expect(output).toContain('Apply patch to synthetic.txt');
      expect(output).toContain('--- a/synthetic.txt');
      terminal.write(input);
      await new Promise(resolve => setTimeout(resolve, 100));
      terminal.write('\r');
      await waitFor(() => output.includes(`__APPROVAL_RESULT__${expected}__`), `${expected} result`);
      expect(output).not.toContain('__SHELL_WRITE__');
    } finally {
      await new Promise<void>(resolve => {
        const timer = setTimeout(resolve, 1_000);
        terminal.onExit(() => { clearTimeout(timer); resolve(); });
        terminal.kill();
      });
    }
  }, 15_000);

  it('runs the real agent registry and applies the exact patch only after TUI approval', async () => {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-agent-patch-pty-home-'));
    const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-agent-patch-pty-workspace-'));
    tempDirs.push(home, workspace);
    fs.writeFileSync(path.join(workspace, 'synthetic.txt'), 'status=before\n');
    const terminal = pty.spawn(process.execPath, ['--import', tsxLoaderPath, patchWorkerPath], {
      name: 'xterm-256color', cols: 100, rows: 24, cwd: workspace,
      env: { ...process.env, HOME: home, TERM: 'xterm-256color' },
    });

    let output = '';
    terminal.onData(chunk => { output += chunk; });
    const waitFor = async (predicate: () => boolean, label: string) => {
      const deadline = Date.now() + 10_000;
      while (!predicate() && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 20));
      expect(predicate(), `PTY did not reach ${label}. Output:\n${output}`).toBe(true);
    };

    try {
      await waitFor(() => output.includes('__APPROVAL_PREVIEW__'), 'patch approval preview');
      expect(output).toContain('-status=before');
      expect(output).toContain('+status=after');
      expect(fs.readFileSync(path.join(workspace, 'synthetic.txt'), 'utf8')).toBe('status=before\n');
      terminal.write('y');
      await new Promise(resolve => setTimeout(resolve, 100));
      terminal.write('\r');
      await waitFor(() => output.includes('__RUN_DONE__'), 'completed agent run');
      expect(output).toContain('Synthetic patch applied.');
      expect(output).not.toContain('__SHELL_WRITE__');
      expect(fs.readFileSync(path.join(workspace, 'synthetic.txt'), 'utf8')).toBe('status=after\n');
    } finally {
      await new Promise<void>(resolve => {
        const timer = setTimeout(resolve, 1_000);
        terminal.onExit(() => { clearTimeout(timer); resolve(); });
        terminal.kill();
      });
    }
  }, 15_000);
});
