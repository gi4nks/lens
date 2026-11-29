import net from 'net';
import fs from 'fs';
import path from 'path';
import os from 'os';
import { randomUUID } from 'crypto';
import type { ResumeExecution } from '../harness/engine/index.js';
import type { ModelMessage } from 'ai';
import { withSocketCancellation } from './goalSocket.js';
import { goalRunStore } from './GoalRunStore.js';
import { agentRunStore } from './AgentRunStore.js';

const SOCKET_PATH = path.join(os.homedir(), '.lens', 'lens.sock');
const PID_PATH = path.join(os.homedir(), '.lens', 'daemon.pid');
const CONFIG_PATH = path.join(os.homedir(), '.lens.json');
let activeGoalExecutionId: string | null = null;
let daemonShutdownController: AbortController | null = null;
interface AgentResumeCheckpoint { messages: ModelMessage[]; instructions: string }
const agentResumeCheckpoints = new Map<string, AgentResumeCheckpoint>();
const activeAgentResumes = new Set<string>();
function saveAgentResumeCheckpoint(executionId: string, checkpoint: AgentResumeCheckpoint): void {
  if (Buffer.byteLength(JSON.stringify(checkpoint)) > 64 * 1024) {
    agentResumeCheckpoints.delete(executionId);
    return;
  }
  agentResumeCheckpoints.delete(executionId);
  agentResumeCheckpoints.set(executionId, checkpoint);
  while (agentResumeCheckpoints.size > 10) {
    const oldest = agentResumeCheckpoints.keys().next().value as string | undefined;
    if (!oldest) break;
    agentResumeCheckpoints.delete(oldest);
  }
}

function loadConfig(configPath = CONFIG_PATH): { provider: string; model: string; ollamaUrl: string; omlxUrl: string; opencodeUrl: string; apiKeys: Record<string, string> } {
  try {
    if (fs.existsSync(configPath)) {
      const raw = JSON.parse(fs.readFileSync(configPath, 'utf-8'));
      return {
        provider: raw.provider || 'Ollama',
        model: raw.model || 'qwen3.5:9b-mlx',
        ollamaUrl: raw.ollamaUrl || 'http://127.0.0.1:8000',
        omlxUrl: raw.omlxUrl || 'http://parmenide:8000/v1',
        opencodeUrl: raw.opencodeUrl || 'https://opencode.ai/zen/v1',
        apiKeys: raw.apiKeys || {},
      };
    }
  } catch {}
  return {
    provider: 'Ollama',
    model: 'qwen3.5:9b-mlx',
    ollamaUrl: 'http://127.0.0.1:8000',
    omlxUrl: 'http://parmenide:8000/v1',
    opencodeUrl: 'https://opencode.ai/zen/v1',
    apiKeys: {},
  };
}

export interface AskRequest {
  type: 'ask';
  query: string;
  cwd?: string;
  model?: string;
  provider?: string;
}

interface GoalRequest {
  type: 'goal';
  query: string;
  cwd?: string;
  model?: string;
  provider?: string;
}

interface AgentResumeRequest { type: 'agent_resume'; executionId: string; response: string }

interface UserResponseRequest {
  type: 'user_response';
  executionId: string;
  response: string;
  additionalTurns?: number;
}

interface AskResponse {
  type: 'response';
  content: string;
}

interface DoneResponse {
  type: 'done';
  executionId?: string;
}

/**
 * Start the lens daemon — listens on a Unix socket for AI queries.
 * Returns a function to stop the daemon.
 */
export function startDaemon(options: { socketPath?: string; pidPath?: string; configPath?: string; agentStore?: typeof agentRunStore; goalStore?: typeof goalRunStore } = {}): () => void {
  const socketPath = options.socketPath ?? SOCKET_PATH;
  const pidPath = options.pidPath ?? PID_PATH;
  const configPath = options.configPath ?? CONFIG_PATH;
  const shutdownController = new AbortController();
  daemonShutdownController = shutdownController;
  fs.mkdirSync(path.dirname(socketPath), { recursive: true });
  const recoveredGoals = (options.goalStore ?? goalRunStore).recoverInterrupted('daemon');
  if (recoveredGoals > 0) console.error(`[lens-daemon] Marked ${recoveredGoals} interrupted goal run(s) as failed; they were not retried.`);
  (options.agentStore ?? agentRunStore).recoverInterrupted();

  // Clean up stale socket
  try { fs.unlinkSync(socketPath); } catch {}

  // Save PID for management
  fs.writeFileSync(pidPath, String(process.pid));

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
            await handleAsk(msg, socket, options.agentStore ?? agentRunStore, configPath);
          } else if (msg.type === 'agent_resume') {
            await handleAgentResume(msg, socket, options.agentStore ?? agentRunStore, configPath);
          } else if (msg.type === 'goal') {
            await handleGoal(msg, socket);
          } else if (msg.type === 'user_response') {
            await handleUserResponse(msg, socket);
          }
        } catch {
          socket.write(JSON.stringify({ type: 'error', content: 'Invalid JSON' }) + '\n');
        }
      }
    });

    socket.on('error', () => {});
  });

  server.listen(socketPath, () => {
    console.error(`[lens-daemon] Listening on ${socketPath}`);
  });

  server.on('error', (err) => {
    console.error(`[lens-daemon] Server error:`, err.message);
  });

  return () => {
    shutdownController.abort(new Error('daemon stopping'));
    if (activeGoalExecutionId) {
      const record = goalRunStore.get(activeGoalExecutionId);
      if (record && (record.status === 'queued' || record.status === 'running')) {
        goalRunStore.update(activeGoalExecutionId, { status: 'cancelled', reason: 'Daemon stopped', checkpoint: undefined });
      }
    }
    server.close();
    agentResumeCheckpoints.clear();
    try { fs.unlinkSync(socketPath); } catch {}
    try { fs.unlinkSync(pidPath); } catch {}
  };
}

export async function handleAsk(msg: AskRequest, socket: net.Socket, runStore = agentRunStore, configPath = CONFIG_PATH): Promise<void> {
  const executionId = randomUUID();
  let runCreated = false;
  let runCancelled = false;
  try {
    const config = loadConfig(configPath);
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

    await withSocketCancellation(socket, async (signal) => {
      const onAbort = () => { runCancelled = true; };
      signal.addEventListener('abort', onAbort, { once: true });
      const cwd = typeof msg.cwd === 'string' && msg.cwd.length > 0 ? path.resolve(msg.cwd) : process.cwd();
      runStore.create({ executionId, pid: process.pid, provider: providerName, model: modelName, query: msg.query, cwd });
      runCreated = true;
      const { buildEffectiveSystemPrompt } = await import('../ai/systemPrompts.js');
      const messages = [
        { role: 'system' as const, content: buildEffectiveSystemPrompt('daemon_ask') },
        { role: 'user' as const, content: msg.query },
      ];
      const { runAgentTurn } = await import('../agent/AgentRuntime.js');
      if (provider.streamWithTools) {
        await runAgentTurn({
          provider, messages, cwd, providerName, model: modelName, signal,
          onStepMessages(checkpoint) {
            saveAgentResumeCheckpoint(executionId, { messages: checkpoint.messages, instructions: checkpoint.instructions });
          },
          onEvent(event) {
            runStore.recordEvent(executionId, event);
            if (signal.aborted || socket.destroyed) return;
            if (event.type === 'text') socket.write(JSON.stringify({ type: 'response', content: event.text, executionId }) + '\n');
            else socket.write(JSON.stringify({ type: 'tool-event', event, executionId }) + '\n');
          },
        });
      } else {
        const stream = provider.streamChat(messages, { signal });
        for await (const chunk of stream) {
          if (signal.aborted || socket.destroyed) break;
          const res: AskResponse = { type: 'response', content: chunk };
          socket.write(JSON.stringify(res) + '\n');
        }
      }

      runStore.update(executionId, { status: signal.aborted ? 'cancelled' : 'completed' });
      if (!signal.aborted) agentResumeCheckpoints.delete(executionId);
      signal.removeEventListener('abort', onAbort);
      if (!signal.aborted && !socket.destroyed) {
        const done: DoneResponse = { type: 'done', executionId };
        socket.write(JSON.stringify(done) + '\n');
      }
    }, daemonShutdownController?.signal);
  } catch (err: unknown) {
    if (runCreated) {
      try { runStore.update(executionId, { status: runCancelled ? 'cancelled' : 'failed', reason: String(err).slice(0, 500) }); } catch {}
      if (!runCancelled) agentResumeCheckpoints.delete(executionId);
    }
    if (!socket.destroyed) {
      socket.write(JSON.stringify({ type: 'error', content: String(err) }) + '\n');
    }
  }
}

/** Resume an interrupted ask while the daemon process still holds its checkpoint in memory. */
async function handleAgentResume(msg: AgentResumeRequest, socket: net.Socket, runStore: typeof agentRunStore, configPath: string): Promise<void> {
  if (typeof msg.response !== 'string' || !msg.response.trim() || msg.response.length > 10_000) {
    socket.write(JSON.stringify({ type: 'error', content: 'A non-empty response of 10,000 characters or fewer is required.' }) + '\n');
    return;
  }
  const record = runStore.get(msg.executionId);
  const checkpoint = agentResumeCheckpoints.get(msg.executionId);
  if (!record || !checkpoint || !['cancelled', 'failed'].includes(record.status) || activeAgentResumes.has(msg.executionId)) {
    socket.write(JSON.stringify({ type: 'error', content: `Agent run ${msg.executionId} has no in-memory resumable checkpoint. Resume is available only before the daemon exits.` }) + '\n');
    return;
  }
  activeAgentResumes.add(msg.executionId);
  const executionId = record.executionId;
  let runCancelled = false;
  try {
    const config = loadConfig(configPath);
    const { createProvider, resolveProviderEndpoint } = await import('../ai/Provider.js');
    const provider = createProvider(record.provider, {
      model: record.model,
      apiKey: config.apiKeys[record.provider] ?? config.apiKeys[record.provider.toLowerCase()] ?? '',
      endpoint: resolveProviderEndpoint(record.provider, config),
    });
    runStore.update(executionId, { status: 'running', reason: undefined });
    await withSocketCancellation(socket, async signal => {
      signal.addEventListener('abort', () => { runCancelled = true; }, { once: true });
      const { runAgentTurn } = await import('../agent/AgentRuntime.js');
      await runAgentTurn({
        provider,
        resumeMessages: [...checkpoint.messages, { role: 'user', content: msg.response }],
        resumeInstructions: checkpoint.instructions,
        cwd: record.cwd,
        providerName: record.provider,
        model: record.model,
        signal,
        onStepMessages(next) { saveAgentResumeCheckpoint(executionId, next); },
        onEvent(event) {
          runStore.recordEvent(executionId, event);
          if (signal.aborted || socket.destroyed) return;
          if (event.type === 'text') socket.write(JSON.stringify({ type: 'response', content: event.text, executionId }) + '\n');
          else socket.write(JSON.stringify({ type: 'tool-event', event, executionId }) + '\n');
        },
      });
      runStore.update(executionId, { status: signal.aborted ? 'cancelled' : 'completed' });
      if (!signal.aborted && !socket.destroyed) socket.write(JSON.stringify({ type: 'done', executionId }) + '\n');
    }, daemonShutdownController?.signal);
    if (!runCancelled) agentResumeCheckpoints.delete(executionId);
  } catch (error) {
    try { runStore.update(executionId, { status: runCancelled ? 'cancelled' : 'failed', reason: String(error).slice(0, 500) }); } catch {}
    if (!runCancelled) agentResumeCheckpoints.delete(executionId);
    if (!socket.destroyed) socket.write(JSON.stringify({ type: 'error', content: String(error) }) + '\n');
  } finally {
    activeAgentResumes.delete(executionId);
  }
}

/**
 * SPEC-106: daemon-hosted harness goal. Streams per-turn progress events and a
 * terminal `done` event with the outcome (DONE/ESCALATED/ABORTED).
 */
async function handleGoal(msg: GoalRequest, socket: net.Socket): Promise<void> {
  if (activeGoalExecutionId) {
    socket.write(JSON.stringify({ type: 'busy', executionId: activeGoalExecutionId }) + '\n');
    return;
  }
  const executionId = randomUUID();
  activeGoalExecutionId = executionId;
  try {
    const cwd = typeof msg.cwd === 'string' && msg.cwd.length > 0 ? path.resolve(msg.cwd) : process.cwd();
    const config = loadConfig();
    goalRunStore.create({
      executionId, owner: 'daemon', pid: process.pid, query: msg.query, cwd, status: 'queued',
      provider: msg.provider || config.provider, model: msg.model || config.model,
    });
    await runStoredGoal(executionId, msg.query, cwd, socket, undefined, {
      provider: msg.provider || config.provider,
      model: msg.model || config.model,
    });
  } catch (err: unknown) {
    const current = goalRunStore.get(executionId);
    if (current && (current.status === 'queued' || current.status === 'running')) {
      goalRunStore.update(executionId, { status: 'failed', reason: String(err) });
    }
    if (!socket.destroyed) socket.write(JSON.stringify({ type: 'error', content: String(err) }) + '\n');
  } finally {
    if (activeGoalExecutionId === executionId) activeGoalExecutionId = null;
  }
}

async function handleUserResponse(msg: UserResponseRequest, socket: net.Socket): Promise<void> {
  if (activeGoalExecutionId) {
    socket.write(JSON.stringify({ type: 'busy', executionId: activeGoalExecutionId }) + '\n');
    return;
  }
  const record = goalRunStore.get(msg.executionId);
  if (!record || record.owner !== 'daemon' || record.status !== 'waiting-for-user' || !record.checkpoint) {
    socket.write(JSON.stringify({ type: 'error', content: `Goal ${msg.executionId} has no resumable daemon checkpoint.` }) + '\n');
    return;
  }
  if (typeof msg.response !== 'string' || !msg.response.trim()) {
    socket.write(JSON.stringify({ type: 'error', content: 'A non-empty user response is required.' }) + '\n');
    return;
  }
  if (msg.response.length > 10_000) {
    socket.write(JSON.stringify({ type: 'error', content: 'The response must be 10,000 characters or fewer.' }) + '\n');
    return;
  }
  activeGoalExecutionId = record.executionId;
  await runStoredGoal(record.executionId, record.query, record.cwd, socket, {
    checkpoint: record.checkpoint,
    response: msg.response,
    additionalTurns: msg.additionalTurns,
  }, { provider: record.provider, model: record.model });
}

async function runStoredGoal(
  executionId: string,
  query: string,
  cwd: string,
  socket: net.Socket,
  resume?: ResumeExecution,
  overrides: { provider?: string; model?: string } = {},
): Promise<void> {
  try {
    const config = loadConfig();
    const providerName = overrides.provider || config.provider;
    const { runGoal } = await import('./GoalRunner.js');
    let runSignal: AbortSignal | undefined;
    goalRunStore.update(executionId, {
      status: 'running', pid: process.pid,
      ...(resume ? { checkpoint: undefined } : {}),
    });
    const result = await withSocketCancellation(socket, (signal) => {
      runSignal = signal;
      return runGoal(
        query,
        {
          provider: providerName,
          model: overrides.model || config.model,
          apiKey: config.apiKeys[providerName] ?? config.apiKeys[providerName.toLowerCase()] ?? '',
          ollamaUrl: config.ollamaUrl,
          omlxUrl: config.omlxUrl,
          opencodeUrl: config.opencodeUrl,
        },
        {
          onProgress: (p) => {
            goalRunStore.update(executionId, { status: 'running', progress: { status: p.status, score: p.score } });
            if (!socket.destroyed) socket.write(JSON.stringify({ type: 'progress', ...p }) + '\n');
          },
        },
        cwd,
        signal,
        executionId,
        resume,
      );
    }, daemonShutdownController?.signal);
    goalRunStore.update(executionId, {
      status: result.status === 'DONE' ? 'completed'
        : result.status === 'ESCALATED' ? 'waiting-for-user'
          : runSignal?.aborted ? 'cancelled' : 'failed',
      ...(result.reason ? { reason: result.reason } : {}),
      ...(result.intentReason ? { intentReason: result.intentReason } : {}),
      satisfiedGoals: result.satisfiedGoals,
      ...(result.lastTool ? { lastTool: result.lastTool } : {}),
      ...(result.exitCode !== undefined ? { exitCode: result.exitCode } : {}),
      ...(result.lastOutput !== undefined ? { lastOutput: result.lastOutput } : {}),
      ...(result.events ? { events: result.events } : {}),
      ...(result.policyTraces ? { policyTraces: result.policyTraces } : {}),
      checkpoint: result.status === 'ESCALATED' ? result.checkpoint : undefined,
    });
    if (!socket.destroyed) {
      const terminalResult = { ...result };
      delete terminalResult.checkpoint;
      delete terminalResult.events;
      socket.write(JSON.stringify({ type: 'done', ...terminalResult }) + '\n');
    }
  } catch (err: unknown) {
    const current = goalRunStore.get(executionId);
    if (current && (current.status === 'queued' || current.status === 'running')) {
      goalRunStore.update(executionId, { status: 'failed', reason: String(err), checkpoint: undefined });
    }
    if (!socket.destroyed) socket.write(JSON.stringify({ type: 'error', content: String(err) }) + '\n');
  } finally {
    if (activeGoalExecutionId === executionId) activeGoalExecutionId = null;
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
