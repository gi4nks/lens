import net from 'net';
import path from 'path';
import os from 'os';

const SOCKET_PATH = path.join(os.homedir(), '.lens', 'lens.sock');

/**
 * Send an "ask" query to a running lens daemon.
 * Streams the response to stdout and resolves when done.
 */
export function askDaemon(query: string): Promise<void> {
  return new Promise((resolve, _reject) => {
    const socket = net.createConnection(SOCKET_PATH, () => {
      const msg = JSON.stringify({ type: 'ask', query }) + '\n';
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
          } else if (msg.type === 'done') {
            process.stdout.write('\n');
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
