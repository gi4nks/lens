import { aliasManager } from '../alias/AliasManager.js';
import { taskManager } from '../tasks/BackgroundTaskManager.js';
import { useAppStore } from '../store/index.js';

export async function handleBg(args: string[], cwd: string): Promise<void> {
  const raw = args.join(' ').trim();
  const cwdMatch = raw.match(/--cwd\s+(\S+)\s*/);
  const cwdOverride = cwdMatch ? cwdMatch[1] : null;
  const rawCmd = cwdMatch ? raw.replace(cwdMatch[0], '').trim() : raw;
  const expanded = aliasManager.expand(rawCmd);
  const taskCwd = cwdOverride
    ? cwdOverride.replace(/^~/, process.env.HOME || '')
    : cwd;
  const label = rawCmd.split(' ')[0];
  taskManager.spawn(expanded, taskCwd, label);
  useAppStore.getState().addHistory({ type: 'system', content: `[bg] Started: ${expanded} (cwd: ${taskCwd})` });
  useAppStore.setState({ input: '' });
}
