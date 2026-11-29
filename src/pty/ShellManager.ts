import * as pty from '@lydell/node-pty';
import os from 'os';
import fs from 'fs';
import path from 'path';
import { EventEmitter } from 'events';
import { writeZshStartupFiles } from './zshStartup.js';
import { parsePtyChunk } from './oscParser.js';
import { isInteractiveShellCommand } from './interactiveShell.js';

export class ShellManager extends EventEmitter {
  private ptyProcess: pty.IPty | null = null;
  public isRunning: boolean = false;
  public isBusy: boolean = false;
  public isInteractive: boolean = false;
  private oscParserState = { pending: '' };

  start(initialCwd?: string) {
    let shellFile = process.env.SHELL || '/bin/zsh';
    if (os.platform() === 'win32') shellFile = 'powershell.exe';

    const cleanEnv = { ...process.env };
    for (const key of Object.keys(cleanEnv)) {
      if (key.toLowerCase().startsWith('npm_')) {
        delete cleanEnv[key];
      }
    }

    let args: string[] = [];

    // Inject shell-specific initialization for CWD and Exit Code tracking
    if (shellFile.includes('zsh')) {
      const zdotdir = path.join(os.tmpdir(), 'lens-zsh');
      const userZdotdir = process.env.ZDOTDIR || process.env.HOME || os.homedir();
      writeZshStartupFiles(zdotdir, userZdotdir);
      cleanEnv['ZDOTDIR'] = zdotdir;
    } else if (shellFile.includes('bash')) {
      const bashrc = path.join(os.tmpdir(), 'lens-bashrc');
      const bashrcContent = `
stty -echo -icrnl
export CLICOLOR=1
alias ls='ls -G -h'
alias grep='grep --color=auto'
[ -f /etc/bash.bashrc ] && . /etc/bash.bashrc
[ -f ~/.bashrc ] && . ~/.bashrc
_lens_prompt() {
  local exit_code=$?
  printf "\\033]7;%s\\007" "$PWD"
  printf "\\033]9001;exitCode=%d\\007" "$exit_code"
}
PROMPT_COMMAND="_lens_prompt"
stty -echo -icrnl
`;
      fs.writeFileSync(bashrc, bashrcContent);
      args = ['--rcfile', bashrc];
    } else if (shellFile.includes('fish')) {
      const fishInit = `
stty -echo -icrnl
set -gx CLICOLOR 1
alias ls 'ls -G -h'
alias grep 'grep --color=auto'
function fish_greeting; end
function _lens_post_exec --on-event fish_postexec
    set -l last_status $status
    printf "\\033]7;%s\\007" $PWD
    printf "\\033]9001;exitCode=%d\\007" $last_status
end
stty -echo -icrnl
`;
      args = ['-C', fishInit];
    }

    // Create the pseudo-terminal
    this.ptyProcess = pty.spawn(shellFile, args, {
      name: 'xterm-color',
      cols: process.stdout.columns || 80,
      rows: process.stdout.rows || 24,
      cwd: initialCwd || process.cwd(),
      env: cleanEnv as Record<string, string>,
    });

    this.isRunning = true;

    this.ptyProcess.onData((data: string) => {
      const parsed = parsePtyChunk(this.oscParserState, data);
      if (this.isInteractive) this.emit('interactiveData', data);
      // 1. Convert \r\n to \n, then convert standalone \r to nothing (prevents overlapping lines in Ink)
      // 2. Strip complex ANSI cursor escapes, keeping only 'm' which are graphic Rendition (colors)
      // 3. Strip all OSC sequences (title, cwd, etc.) using BEL (\x07) or ST (\x1b\\) as terminator
      this.emit('data', parsed.output);
      for (let rawCwd of parsed.cwd) {
        if (rawCwd.startsWith('file://')) {
          try {
            // URL pathname on macOS might contain %20 etc.
            const url = new URL(rawCwd);
            rawCwd = decodeURIComponent(url.pathname);
          } catch {
            // Manual cleanup if URL is malformed
            rawCwd = rawCwd.replace(/^file:\/\/[^\/]+/, '');
            rawCwd = decodeURIComponent(rawCwd);
          }
        }
        // Strip any remaining control characters that might have leaked in
        rawCwd = rawCwd.replace(/[\x00-\x1f\x7f]/g, '');
        if (rawCwd) this.emit('cwd', rawCwd);
      }
      for (const exitCode of parsed.exitCodes) {
        this.isBusy = false;
        if (this.isInteractive) {
          this.isInteractive = false;
          this.emit('interactive', false);
        }
        this.emit('exitCode', exitCode);
      }
    });

    this.ptyProcess.onExit(({ exitCode }: { exitCode: number; signal?: number }) => {
      this.isRunning = false;
      this.isBusy = false;
      this.isInteractive = false;
      this.emit('interactive', false);
      this.emit('exit', exitCode);
    });
  }

  write(cmd: string) {
    if (this.ptyProcess && this.isRunning) {
      if (cmd.includes('\r') || cmd.includes('\n')) {
        this.isBusy = true;
        if (isInteractiveShellCommand(cmd)) {
          this.isInteractive = true;
          this.emit('interactive', true);
        }
      }
      this.ptyProcess.write(cmd);
    }
  }

  sendSignal(signal: string) {
    if (this.ptyProcess && this.isRunning) {
       this.ptyProcess.write(signal);
    }
  }

  resize(cols: number, rows: number) {
    if (this.ptyProcess && this.isRunning) {
      this.ptyProcess.resize(cols, rows);
    }
  }

  stop() {
    if (this.ptyProcess) {
      this.ptyProcess.kill();
      this.isRunning = false;
      this.isInteractive = false;
      this.emit('interactive', false);
    }
  }
}
