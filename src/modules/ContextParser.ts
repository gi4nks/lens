import fs from 'fs';
import path from 'path';
import { execFile } from 'child_process';
import { promisify } from 'util';

const execFileAsync = promisify(execFile);

const SLASH_COMMANDS = [
  '/settings',
  '/help',
  '/clear',
  '/config',
  '/history',
  '/output',
  '/gpt',
  '/goal',
  '/goals',
  '/fix',
  '/alias',
  '/bg',
  '/tasks',
  '/model',
  '/models',
  '/theme',
  '/provider',
  '/quit',
  '/q',
];

export class ContextParser {
  private static shellCache = new Map<string, boolean>();

  // Returns contextual hints/autocompletions based on the current input string
  static getHints(input: string, cwd: string, commandHistory: string[] = []): string[] {
    const str = input.trimLeft();
    if (!str) return SLASH_COMMANDS; // default suggestions

    if (str.startsWith('/')) {
      return SLASH_COMMANDS.filter((cmd) => cmd.startsWith(str) && cmd !== str);
    }

    const tokens = input.split(' ');
    const lastToken = tokens[tokens.length - 1];

    // 1. If it's the first token, suggest from history + common builtins
    if (tokens.length === 1 && !input.endsWith(' ')) {
      const builtins = [
        'cd', 'ls', 'git', 'npm', 'yarn', 'node', 'python', 'docker', 'brew', 'cat', 'rm'
      ];
      const fromHistory = [...new Set(commandHistory)]
        .filter(c => c.startsWith(str) && c !== str)
        .slice(0, 5);
      
      const fromBuiltins = builtins
        .filter(b => b.startsWith(str) && b !== str)
        .map(b => b + ' ');

      const combined = [...new Set([...fromHistory, ...fromBuiltins])].slice(0, 5);
      if (combined.length > 0) return combined;
    }

    // 2. Autocomplete files/folders for the last token
    try {
      let targetDir = cwd;
      let filePrefix = lastToken;

      if (lastToken.includes('/')) {
        const parts = lastToken.split('/');
        filePrefix = parts.pop() || '';
        const dirPart = parts.join('/');
        targetDir = path.resolve(cwd, dirPart);
      }

      if (fs.existsSync(targetDir) && fs.statSync(targetDir).isDirectory()) {
        const files = fs.readdirSync(targetDir);
        return files
          .filter((f) => {
             const startsWithPrefix = f.startsWith(filePrefix);
             const isHidden = f.startsWith('.');
             const isRequestedHidden = filePrefix.startsWith('.');
             
             if (!isRequestedHidden && isHidden) return false;
             
             return startsWithPrefix && f !== filePrefix;
          })
          .sort((a, b) => {
             // Check if they are directories
             const pathA = path.join(targetDir, a);
             const pathB = path.join(targetDir, b);
             let isDirA = false;
             let isDirB = false;
             try { isDirA = fs.statSync(pathA).isDirectory(); } catch {}
             try { isDirB = fs.statSync(pathB).isDirectory(); } catch {}
             
             if (isDirA && !isDirB) return -1;
             if (!isDirA && isDirB) return 1;
             
             // Case-insensitive alphabetical sort
             return a.toLowerCase().localeCompare(b.toLowerCase());
          })
          .map((f) => {
             const fullPath = path.join(targetDir, f);
             try {
                if (fs.statSync(fullPath).isDirectory()) return f + '/';
             } catch {}
             return f;
          })
          .slice(0, 5); // Max 5 hints
      }
    } catch {
      // Ignore fs errors silently for UI
    }

    return [];
  }

  // Heuristic to detect if a command is a known shell executable or natural language
  static async isShellCommand(input: string): Promise<boolean> {
    const raw = input.trim();
    if (!raw) return true; // empty is shell
    
    // Commands that force NLP or internal
    if (raw.startsWith('/')) return true; 

    const firstWord = raw.split(' ')[0];
    
    // Check cache first
    if (this.shellCache.has(firstWord)) {
      return this.shellCache.get(firstWord)!;
    }

    const builtins = [
      'cd', 'ls', 'echo', 'rm', 'mkdir', 'git', 'npm', 'yarn', 'node', 'go', 'python',
      'cat', 'cp', 'mv', 'pwd', 'clear', 'bash', 'zsh', 'touch', 'docker', 'brew', 'sudo'
    ];

    if (builtins.includes(firstWord)) {
      this.shellCache.set(firstWord, true);
      return true;
    }
    
    if (firstWord.startsWith('./') || firstWord.startsWith('/')) {
      return true;
    }

    try {
      // Use standard UNIX which to see if it's in PATH
      const { stdout } = await execFileAsync('which', [firstWord]);
      const isShell = stdout.trim().length > 0;
      this.shellCache.set(firstWord, isShell);
      return isShell;
    } catch {
      // `which` exits with 1 if not found
      this.shellCache.set(firstWord, false);
      return false;
    }
  }
}
