import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import * as pty from '@lydell/node-pty';
import { afterEach, describe, expect, it } from 'vitest';
import { writeZshStartupFiles } from '../zshStartup.js';

const tempDirs: string[] = [];

afterEach(() => {
  for (const dir of tempDirs.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

describe('writeZshStartupFiles', () => {
  it('chains the user startup files and installs hooks after the user zshrc', () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-zsh-startup-'));
    tempDirs.push(root);
    const lensDir = path.join(root, 'lens');
    const userDir = path.join(root, 'user config');
    fs.mkdirSync(userDir);
    fs.writeFileSync(path.join(userDir, '.zshenv'), 'export LENS_TEST_FROM_ZSHENV=present\n');
    fs.writeFileSync(path.join(userDir, '.zshrc'), 'precmd_functions=()\nexport LENS_TEST_FROM_ZSHRC=present\n');

    writeZshStartupFiles(lensDir, userDir);

    const zshenv = fs.readFileSync(path.join(lensDir, '.zshenv'), 'utf8');
    const zshrc = fs.readFileSync(path.join(lensDir, '.zshrc'), 'utf8');
    expect(zshenv).toContain('source "$ZDOTDIR/.zshenv"');
    expect(zshrc).toContain('source "$ZDOTDIR/.zshrc"');
    expect(zshrc.indexOf('source "$ZDOTDIR/.zshrc"')).toBeLessThan(zshrc.indexOf('add-zsh-hook precmd _lens_precmd'));
    expect(zshrc).toContain('add-zsh-hook chpwd _lens_chpwd');
    expect(zshenv).toContain(path.resolve(userDir));
  });

  it.skipIf(!fs.existsSync('/bin/zsh'))('runs with user rc files and retains exit/cwd hooks in a real PTY', async () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-zsh-pty-'));
    tempDirs.push(root);
    const lensDir = path.join(root, 'lens');
    const userDir = path.join(root, 'user');
    fs.mkdirSync(userDir);
    const configuredZdotdir = path.join(userDir, '.config', 'zsh');
    fs.mkdirSync(configuredZdotdir, { recursive: true });
    fs.writeFileSync(path.join(userDir, '.zshenv'), 'export LENS_USER_ENV_OK=yes\nexport ZDOTDIR="$HOME/.config/zsh"\n');
    fs.writeFileSync(path.join(configuredZdotdir, '.zshrc'), 'precmd_functions=()\nexport LENS_USER_RC_OK=yes\nprint -r -- $LENS_USER_ENV_OK:$LENS_USER_RC_OK:$ZDOTDIR\n');
    writeZshStartupFiles(lensDir, userDir);

    const shell = pty.spawn('/bin/zsh', ['-i'], {
      name: 'xterm-color', cols: 80, rows: 24, cwd: userDir,
      env: { ...process.env, HOME: userDir, ZDOTDIR: lensDir, TERM: 'xterm-color' },
    });
    let output = '';
    shell.onData((chunk) => { output += chunk; });
    const waitFor = async (predicate: () => boolean) => {
      const deadline = Date.now() + 5000;
      while (!predicate() && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 20));
      expect(predicate()).toBe(true);
    };

    try {
      await waitFor(() => output.includes('\x1b]9001;exitCode='));
      expect(output).toContain('yes:yes');
      expect(output).toContain(configuredZdotdir);
      shell.write('false\r');
      await waitFor(() => /\x1b\]9001;exitCode=1(?:\x07|\x1b\\)/.test(output));
      shell.write('cd /tmp\r');
      await waitFor(() => /\x1b\]7;\/tmp(?:\x07|\x1b\\)/.test(output));
      await waitFor(() => /\x1b\]9001;exitCode=0(?:\x07|\x1b\\)/.test(output));
      const status130Count = (output.match(/\x1b\]9001;exitCode=130(?:\x07|\x1b\\)/g) ?? []).length;
      shell.write('sleep 5\r');
      await new Promise(resolve => setTimeout(resolve, 150));
      shell.write('\x03');
      await waitFor(() => (output.match(/\x1b\]9001;exitCode=130(?:\x07|\x1b\\)/g) ?? []).length > status130Count);
    } finally {
      await new Promise<void>((resolve) => {
        const timeout = setTimeout(resolve, 1500);
        shell.onExit(() => {
          clearTimeout(timeout);
          resolve();
        });
        shell.kill();
      });
    }
  }, 10000);
});
