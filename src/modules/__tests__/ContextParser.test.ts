import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { applyCompletion } from '../../engine/completion.js';
import { ContextParser } from '../ContextParser.js';

const temporaryPaths: string[] = [];

afterEach(() => {
  for (const file of temporaryPaths.splice(0)) fs.rmSync(file, { recursive: true, force: true });
  (ContextParser as unknown as { shellCache: Map<string, boolean> }).shellCache.clear();
});

describe('ContextParser.isShellCommand', () => {
  it('treats empty input, slash commands, builtins, and explicit paths as shell input', async () => {
    expect(await ContextParser.isShellCommand('')).toBe(true);
    expect(await ContextParser.isShellCommand('  ')).toBe(true);
    expect(await ContextParser.isShellCommand('/help')).toBe(true);
    expect(await ContextParser.isShellCommand('/gpt test')).toBe(true);
    expect(await ContextParser.isShellCommand('ls -la')).toBe(true);
    expect(await ContextParser.isShellCommand('cd ..')).toBe(true);
    expect(await ContextParser.isShellCommand('./script.sh')).toBe(true);
    expect(await ContextParser.isShellCommand('/usr/bin/python')).toBe(true);
  });

  it('recognizes commands found on PATH and caches missing commands', async () => {
    expect(await ContextParser.isShellCommand('which --version')).toBe(true);
    const missing = `lens-missing-command-${process.pid}-${Date.now()}`;
    expect(await ContextParser.isShellCommand(missing)).toBe(false);
    expect(await ContextParser.isShellCommand(missing)).toBe(false);
  });

  it('does not interpret shell metacharacters while checking whether a command exists', async () => {
    const sentinel = path.join(os.tmpdir(), `lens-which-injection-${process.pid}-${Date.now()}`);
    temporaryPaths.push(sentinel);
    const firstWord = `lens-command-that-does-not-exist;touch\${IFS}${sentinel}`;

    await expect(ContextParser.isShellCommand(`${firstWord} argument`)).resolves.toBe(false);
    expect(fs.existsSync(sentinel)).toBe(false);
  });
});

describe('ContextParser.getHints', () => {
  it('returns slash commands for empty input and filters matching commands', () => {
    const all = ContextParser.getHints('', '/home');
    expect(all).toContain('/help');
    expect(all).toContain('/gpt');
    const matching = ContextParser.getHints('/h', '/home');
    expect(matching).toContain('/help');
    expect(matching).toContain('/history');
    expect(matching).not.toContain('/gpt');
  });

  it('returns filesystem candidates that preserve directory prefixes and escapable names', () => {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-completion-'));
    temporaryPaths.push(cwd);
    fs.mkdirSync(path.join(cwd, 'src'));
    fs.writeFileSync(path.join(cwd, 'src', 'file name.txt'), 'synthetic');

    const hints = ContextParser.getHints('cat src/fi', cwd);
    expect(hints).toContain('file name.txt');
    expect(applyCompletion('cat src/fi', 'cat src/fi'.length, hints[0], []).input)
      .toBe('cat src/file\\ name.txt');
  });
});
