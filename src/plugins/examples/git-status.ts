import { LensPlugin, SuggestionContext } from '../PluginSystem.js';
import { execSync } from 'child_process';

/**
 * plugin-git-status: useful plugin that warns about uncommitted changes.
 *
 * - onOutput: after every command, checks if cwd is a git repo with dirty state
 * - onSuggest: after git add/commit, suggests next logical git action
 */
export const gitStatusPlugin: LensPlugin = {
  name: 'git-status',
  version: '1.0.0',
  description: 'Git repo awareness — warns about dirty repos, suggests next git actions',

  onOutput(ctx: SuggestionContext) {
    if (ctx.exitCode !== 0) return;

    // Only check every few commands to avoid perf impact
    if (!shouldCheckGit(ctx.command)) return;

    try {
      const status = execSync('git status --porcelain 2>/dev/null', {
        cwd: ctx.cwd,
        encoding: 'utf-8',
        timeout: 2000,
      }).trim();

      if (status) {
        const lines = status.split('\n').length;
        const branch = execSync('git rev-parse --abbrev-ref HEAD 2>/dev/null', {
          cwd: ctx.cwd,
          encoding: 'utf-8',
          timeout: 1000,
        }).trim();
        console.log(`[git-status] ${branch}: ${lines} uncommitted change(s)`);
      }
    } catch {
      // Not a git repo or git not available — silently skip
    }
  },

  onSuggest(ctx) {
    if (!ctx.cwd) return;

    try {
      execSync('git rev-parse --git-dir 2>/dev/null', {
        cwd: ctx.cwd,
        encoding: 'utf-8',
        timeout: 1000,
      });
    } catch {
      return; // Not a git repo
    }

    const suggestions = [];

    if (ctx.command.startsWith('git add')) {
      suggestions.push({
        cmd: 'git commit',
        description: 'Stage files → commit them',
      });
    }

    if (ctx.command.startsWith('git commit') && ctx.exitCode === 0) {
      suggestions.push({
        cmd: 'git push',
        description: 'Commit done → push to remote',
      });
    }

    if (ctx.command.startsWith('git push') && ctx.exitCode === 0) {
      suggestions.push({
        cmd: 'git log --oneline -5',
        description: 'Pushed → show recent commits',
      });
    }

    return suggestions.length > 0 ? suggestions : [];
  },
};

/**
 * Only check git every few commands to keep things snappy.
 */
let checkCounter = 0;
function shouldCheckGit(_command: string): boolean {
  checkCounter++;
  // Check on every git command, otherwise every 5th command
  if (_command.startsWith('git ')) return true;
  return checkCounter % 5 === 0;
}
