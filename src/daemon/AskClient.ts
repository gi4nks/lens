import net from 'net';
import path from 'path';
import os from 'os';

const SOCKET_PATH = path.join(os.homedir(), '.lens', 'lens.sock');

export interface AskOptions {
  /** SPEC-106: run the query as a harness goal (daemon-hosted orchestrator). */
  goal?: boolean;
  /** Resolve goal commands from the directory where the client was invoked. */
  cwd?: string;
  resume?: { executionId: string; additionalTurns?: number };
  /** Resume an in-memory conversational checkpoint kept by the live daemon. */
  resumeAgent?: string;
}

export function buildAskRequest(query: string, opts: AskOptions = {}): Record<string, unknown> {
  return {
    type: opts.resumeAgent ? 'agent_resume' : opts.resume ? 'user_response' : opts.goal ? 'goal' : 'ask',
    ...(opts.resumeAgent
      ? { executionId: opts.resumeAgent, response: query }
      : opts.resume
      ? { executionId: opts.resume.executionId, response: query, additionalTurns: opts.resume.additionalTurns }
      : { query }),
    ...(opts.cwd ? { cwd: opts.cwd } : {}),
  };
}

/**
 * Send an "ask" (or harness "goal") query to a running lens daemon.
 * Streams the response/progress to stdout and resolves when done.
 */
export function askDaemon(query: string, opts: AskOptions = {}): Promise<void> {
  return new Promise((resolve, _reject) => {
    const socket = net.createConnection(SOCKET_PATH, () => {
      const msg = JSON.stringify(buildAskRequest(query, opts)) + '\n';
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
          } else if (msg.type === 'tool-event') {
            const event = msg.event as { type?: string; name?: string; input?: unknown; output?: unknown; error?: string };
            const toolName = event.name?.replaceAll('__', '.') ?? 'unknown';
            if (event.type === 'tool-call') process.stdout.write(`\n[tool] ${toolName} ${JSON.stringify(event.input)}\n`);
            else if (event.type === 'tool-result') {
              const data = (event.output as { data?: { path?: string; startLine?: number; endLine?: number; files?: string[]; matches?: unknown[] } } | undefined)?.data;
              const summary = data?.path ? `${data.path}:${data.startLine}-${data.endLine}` : data?.files ? `${data.files.length} files` : data?.matches ? `${data.matches.length} matches` : 'completed';
              process.stdout.write(`[tool result] ${toolName} · ${summary}\n`);
            } else if (event.type === 'tool-error') process.stdout.write(`[tool error] ${toolName} · ${event.error}\n`);
          } else if (msg.type === 'progress') {
            process.stdout.write(`[progress] ${msg.status} (score ${Number(msg.score).toFixed(2)})\n`);
          } else if (msg.type === 'done') {
            if (opts.goal || opts.resume) {
              const summary = msg.status === 'DONE'
                ? `[goal] ✅ DONE — satisfied: ${(msg.satisfiedGoals ?? []).join(', ') || '(none)'}`
                : `[goal] ${msg.status}${msg.reason ? ` — ${msg.reason}` : ''}${msg.intentReason ? ` (${msg.intentReason})` : ''}`;
              process.stdout.write(summary + '\n');
            } else if (opts.resumeAgent && typeof msg.executionId === 'string') {
              process.stdout.write(`\n[agent] Resumed run completed: ${msg.executionId}\n`);
            } else {
              process.stdout.write('\n');
              if (typeof msg.executionId === 'string') process.stdout.write(`[agent] Run: ${msg.executionId} (inspect with lens agent-runs ${msg.executionId})\n`);
            }
            socket.end();
            resolve();
          } else if (msg.type === 'busy') {
            process.stderr.write(`[goal] daemon already has an active run (${msg.executionId})\n`);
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
