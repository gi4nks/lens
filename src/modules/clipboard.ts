import { execSync } from 'child_process';
import os from 'os';

/**
 * Copy text to system clipboard.
 * Uses pbcopy on macOS, xclip on Linux.
 */
export function copyToClipboard(text: string): boolean {
  if (!text?.trim()) return false;

  try {
    const platform = os.platform();
    if (platform === 'darwin') {
      execSync('pbcopy', { input: text });
      return true;
    } else if (platform === 'linux') {
      execSync('xclip -selection clipboard', { input: text });
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

/**
 * Send a native desktop notification.
 * macOS: osascript display notification
 * Linux: notify-send
 */
export function sendNotification(title: string, message: string): void {
  try {
    const platform = os.platform();
    if (platform === 'darwin') {
      const script = `display notification "${message.replace(/"/g, '\\"')}" with title "${title.replace(/"/g, '\\"')}"`;
      execSync(`osascript -e '${script}'`);
    } else if (platform === 'linux') {
      execSync(`notify-send "${title}" "${message}"`);
    }
  } catch {
    // Notifications are best-effort
  }
}
