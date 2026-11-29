import { execSync } from 'child_process';
import fs from 'fs';
import path from 'path';

export interface Module {
  symbol: string;
  text: string;
  color: string;
}

export class Environment {
  static getContextModules(cwd = process.cwd()): Module[] {
    const modules: Module[] = [];

    const git = this.getGitInfo(cwd);
    if (git) modules.push(git);

    modules.push(...this.getRuntimeModules(cwd));

    return modules;
  }

  static getRuntimeModules(cwd = process.cwd()): Module[] {
    const modules: Module[] = [];

    const go = this.getGoModule(cwd);
    if (go) modules.push(go);

    const node = this.getNodeModule(cwd);
    if (node) modules.push(node);

    const py = this.getPythonModule(cwd);
    if (py) modules.push(py);

    const rust = this.getRustModule(cwd);
    if (rust) modules.push(rust);

    return modules;
  }

  private static safeExec(cmd: string, cwd = process.cwd()): string | null {
    try {
      return execSync(cmd, { cwd, stdio: 'pipe', encoding: 'utf-8' }).trim();
    } catch {
      return null;
    }
  }

  static getGitInfo(cwd = process.cwd()): Module | null {
    const branch = this.safeExec('git branch --show-current', cwd);
    if (!branch) return null;

    const statusObj = this.safeExec('git status --short', cwd);
    const isDirty = statusObj ? statusObj.length > 0 : false;

    return {
      symbol: '',
      text: `${branch}${isDirty ? '*' : ''}`,
      color: '#F05032',
    };
  }

  static getGoModule(cwd = process.cwd()): Module | null {
    if (fs.existsSync(path.join(cwd, 'go.mod'))) {
      const out = this.safeExec('go version', cwd);
      let version = 'unknown';
      if (out) {
        const parts = out.split(' ');
        if (parts.length >= 3) {
          version = parts[2].replace('go', '');
        }
      }
      return { symbol: '🐹', text: version, color: '#00ADD8' };
    }
    return null;
  }

  static getNodeModule(cwd = process.cwd()): Module | null {
    if (fs.existsSync(path.join(cwd, 'package.json'))) {
      const out = this.safeExec('node --version', cwd);
      return { symbol: '🟢', text: out || 'unknown', color: '#339933' };
    }
    return null;
  }

  static getPythonModule(cwd = process.cwd()): Module | null {
    const isPy = ['requirements.txt', 'pyproject.toml', 'setup.py'].some(f =>
      fs.existsSync(path.join(cwd, f))
    );
    if (isPy) {
      const out = this.safeExec('python3 --version', cwd);
      let version = 'unknown';
      if (out) {
        const parts = out.split(' ');
        if (parts.length >= 2) {
          version = parts[1];
        } else {
          version = out;
        }
      }
      return { symbol: '🐍', text: version, color: '#3776AB' };
    }
    return null;
  }

  static getRustModule(cwd = process.cwd()): Module | null {
    if (fs.existsSync(path.join(cwd, 'Cargo.toml'))) {
      const out = this.safeExec('rustc --version', cwd);
      let version = 'unknown';
      if (out) {
        const parts = out.split(' ');
        if (parts.length >= 2) {
          version = parts[1];
        }
      }
      return { symbol: '🦀', text: version, color: '#E57324' };
    }
    return null;
  }
}
