import type { HistoryEntry } from '../store/types.js';

export function recentShellOutput(history: Pick<HistoryEntry, 'type' | 'content'>[], limit = 20): string {
  return history
    .filter(entry => entry.type === 'shell')
    .slice(-limit)
    .map(entry => entry.content)
    .join('\n');
}

export function copyRecentShellOutput(
  history: Pick<HistoryEntry, 'type' | 'content'>[],
  copy: (text: string) => boolean,
): boolean {
  const text = recentShellOutput(history);
  return text.trim().length > 0 && copy(text);
}
