import net from 'net';
import path from 'path';
import os from 'os';

const SOCKET_PATH = path.join(os.homedir(), '.lens', 'lens.sock');

export interface AskOptions {
  /** SPEC-106: run the query as a harness goal (daemon-hosted orchestrator). */
  goal?: boolean;
}

/**
 * Send an "ask" (or harness "goal") query to a running lens daemon.
 * Streams the response/progress to stdout and resolves when done.
 */
export function askDaemon(query: string, opts: AskOptions = {}): Promise<void> {
  return new Promise((resolve, _reject) => {
    const socket = net.createConnection(SOCKET_PATH, () => {
      const msg = JSON.stringify({ type: opts.goal ? 'goal' : 'ask', query }) + '\n';
      socket.write(msg);
    });

    let buffer = '';

    socket.on('data', (chunk) => {
      buffer += chunk.toString();
      const lines = buffer.split('\n');
      buffer = lines.pop() || '';

      for (const line of lines) {
        if (!line.trim()) continue;
        try {
          const msg = JSON.parse(line);
          if (msg.type === 'response') {
            process.stdout.write(msg.content);
          } else if (msg.type === 'progress') {
            process.stdout.write(`[progress] ${msg.status} (score ${Number(msg.score).toFixed(2)})\n`);
          } else if (msg.type === 'done') {
            if (opts.goal) {
              const summary = msg.status === 'DONE'
                ? `[goal] ✅ DONE — satisfied: ${(msg.satisfiedGoals ?? []).join(', ') || '(none)'}`
                : `[goal] ${msg.status}${msg.reason ? ` — ${msg.reason}` : ''}${msg.intentReason ? ` (${msg.intentReason})` : ''}`;
              process.stdout.write(summary + '\n');
            } else {
              process.stdout.write('\n');
            }
            socket.end();
            resolve();
          } else if (msg.type === 'error') {
            console.error('\n[error]', msg.content);
            socket.end();
            resolve();
          }
        } catch {
          // Partial JSON, wait for more data
        }
      }
    });

    socket.on('error', (err: NodeJS.ErrnoException) => {
      if (err.code === 'ENOENT' || err.code === 'ECONNREFUSED') {
        console.error('lens daemon is not running. Start it with: lens daemon');
      } else {
        console.error('Socket error:', err.message);
      }
      resolve();
    });

    socket.on('close', () => {
      resolve();
    });
  });
}
