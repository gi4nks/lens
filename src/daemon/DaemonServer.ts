import net from 'net';
import fs from 'fs';
import path from 'path';
import os from 'os';

const SOCKET_PATH = path.join(os.homedir(), '.lens', 'lens.sock');
const PID_PATH = path.join(os.homedir(), '.lens', 'daemon.pid');
const CONFIG_PATH = path.join(os.homedir(), '.lens.json');
const SOCKET_DIR = path.dirname(SOCKET_PATH);

function loadConfig(): { provider: string; model: string; ollamaUrl: string; omlxUrl: string; opencodeUrl: string; apiKeys: Record<string, string> } {
  try {
    if (fs.existsSync(CONFIG_PATH)) {
      const raw = JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf-8'));
      return {
        provider: raw.provider || 'Ollama',
        model: raw.model || 'llama3.2:latest',
        ollamaUrl: raw.ollamaUrl || 'http://localhost:11434',
        omlxUrl: raw.omlxUrl || 'http://parmenide:8010/v1',
        opencodeUrl: raw.opencodeUrl || 'https://opencode.ai/zen/v1',
        apiKeys: raw.apiKeys || {},
      };
    }
  } catch {}
  return {
    provider: 'Ollama',
    model: 'llama3.2:latest',
    ollamaUrl: 'http://localhost:11434',
    omlxUrl: 'http://parmenide:8010/v1',
    opencodeUrl: 'https://opencode.ai/zen/v1',
    apiKeys: {},
  };
}

interface AskRequest {
  type: 'ask';
  query: string;
  model?: string;
  provider?: string;
}

interface GoalRequest {
  type: 'goal';
  query: string;
  model?: string;
  provider?: string;
}

interface AskResponse {
  type: 'response';
  content: string;
}

interface DoneResponse {
  type: 'done';
}

/**
 * Start the lens daemon — listens on a Unix socket for AI queries.
 * Returns a function to stop the daemon.
 */
export function startDaemon(): () => void {
  fs.mkdirSync(SOCKET_DIR, { recursive: true });

  // Clean up stale socket
  try { fs.unlinkSync(SOCKET_PATH); } catch {}

  // Save PID for management
  fs.writeFileSync(PID_PATH, String(process.pid));

  const server = net.createServer((socket) => {
    let buffer = '';

    socket.on('data', async (chunk) => {
      buffer += chunk.toString();
      const lines = buffer.split('\n');
      buffer = lines.pop() || '';

      for (const line of lines) {
        if (!line.trim()) continue;
        try {
          const msg = JSON.parse(line);
          if (msg.type === 'ask') {
            await handleAsk(msg, socket);
          } else if (msg.type === 'goal') {
            await handleGoal(msg, socket);
          }
        } catch {
          socket.write(JSON.stringify({ type: 'error', content: 'Invalid JSON' }) + '\n');
        }
      }
    });

    socket.on('error', () => {});
  });

  server.listen(SOCKET_PATH, () => {
    console.error(`[lens-daemon] Listening on ${SOCKET_PATH}`);
  });

  server.on('error', (err) => {
    console.error(`[lens-daemon] Server error:`, err.message);
  });

  return () => {
    server.close();
    try { fs.unlinkSync(SOCKET_PATH); } catch {}
    try { fs.unlinkSync(PID_PATH); } catch {}
  };
}

async function handleAsk(msg: AskRequest, socket: net.Socket): Promise<void> {
  try {
    const config = loadConfig();
    const providerName = msg.provider || config.provider;
    const modelName = msg.model || config.model;
    const { createProvider, resolveProviderEndpoint } = await import('../ai/Provider.js');
    const provider = createProvider(providerName, {
      model: modelName,
      apiKey: (config as { apiKeys?: Record<string, string> }).apiKeys?.[providerName]
        ?? (config as { apiKeys?: Record<string, string> }).apiKeys?.[providerName.toLowerCase()]
        ?? '',
      endpoint: resolveProviderEndpoint(providerName, config),
    });

    const stream = provider.streamChat([
      { role: 'system', content: 'You are a concise technical assistant. Answer briefly and accurately.' },
      { role: 'user', content: msg.query },
    ]);

    for await (const chunk of stream) {
      const res: AskResponse = { type: 'response', content: chunk };
      socket.write(JSON.stringify(res) + '\n');
    }

    const done: DoneResponse = { type: 'done' };
    socket.write(JSON.stringify(done) + '\n');
  } catch (err: unknown) {
    socket.write(JSON.stringify({ type: 'error', content: String(err) }) + '\n');
  }
}

/**
 * SPEC-106: daemon-hosted harness goal. Streams per-turn progress events and a
 * terminal `done` event with the outcome (DONE/ESCALATED/ABORTED). v1 has no
 * interactive resume — escalations terminate with the intent reason.
 */
async function handleGoal(msg: GoalRequest, socket: net.Socket): Promise<void> {
  try {
    const config = loadConfig();
    const { runGoal } = await import('./GoalRunner.js');
    const result = await runGoal(
      msg.query,
      {
        provider: msg.provider || config.provider,
        model: msg.model || config.model,
        apiKey: (config as { apiKeys?: Record<string, string> }).apiKeys?.[msg.provider || config.provider]
          ?? (config as { apiKeys?: Record<string, string> }).apiKeys?.[(msg.provider || config.provider).toLowerCase()]
          ?? '',
        ollamaUrl: config.ollamaUrl,
        omlxUrl: config.omlxUrl,
        opencodeUrl: config.opencodeUrl,
      },
      {
        onProgress: (p) => socket.write(JSON.stringify({ type: 'progress', ...p }) + '\n'),
      },
    );
    socket.write(JSON.stringify({ type: 'done', ...result }) + '\n');
  } catch (err: unknown) {
    socket.write(JSON.stringify({ type: 'error', content: String(err) }) + '\n');
  }
}

/**
 * Stop a running daemon by reading its PID file.
 */
export function stopDaemon(): boolean {
  try {
    if (fs.existsSync(PID_PATH)) {
      const pid = parseInt(fs.readFileSync(PID_PATH, 'utf-8').trim(), 10);
      process.kill(pid, 'SIGTERM');
      fs.unlinkSync(PID_PATH);
      try { fs.unlinkSync(SOCKET_PATH); } catch {}
      return true;
    }
    return false;
  } catch {
    // Stale PID file
    try { fs.unlinkSync(PID_PATH); } catch {}
    try { fs.unlinkSync(SOCKET_PATH); } catch {}
    return false;
  }
}

/**
 * Check if the daemon is currently running.
 */
export function isDaemonRunning(): boolean {
  try {
    if (fs.existsSync(PID_PATH)) {
      const pid = parseInt(fs.readFileSync(PID_PATH, 'utf-8').trim(), 10);
      process.kill(pid, 0); // Throws if process doesn't exist
      return fs.existsSync(SOCKET_PATH);
    }
    return false;
  } catch {
    return false;
  }
}
