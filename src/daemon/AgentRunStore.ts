import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { redactHistoryText } from '../history/redaction.js';
import type { AgentProviderEvent } from '../ai/types.js';

export type AgentRunStatus = 'running' | 'completed' | 'failed' | 'cancelled';
export interface AgentRunEvent { at: string; type: string; tool?: string; detail?: string }
export interface AgentRunRecord {
  executionId: string;
  pid: number;
  provider: string;
  model: string;
  query: string;
  cwd: string;
  status: AgentRunStatus;
  createdAt: string;
  updatedAt: string;
  events: AgentRunEvent[];
  reason?: string;
}

/** Persists only lifecycle/tool summaries, never raw local file content. */
export class AgentRunStore {
  constructor(
    private readonly directory = path.join(os.homedir(), '.lens', 'agent-runs'),
    private readonly isProcessAlive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } },
  ) {}

  create(record: Pick<AgentRunRecord, 'executionId' | 'pid' | 'provider' | 'model' | 'query' | 'cwd'>): AgentRunRecord {
    const now = new Date().toISOString();
    const full: AgentRunRecord = { ...record, query: redactHistoryText(record.query), status: 'running', createdAt: now, updatedAt: now, events: [] };
    this.write(full);
    return full;
  }

  recordEvent(executionId: string, event: AgentProviderEvent): void {
    if (event.type === 'text') return;
    const current = this.get(executionId);
    if (!current) throw new Error(`Unknown agent run: ${executionId}`);
    const name = event.type === 'tool-error' || event.type === 'tool-call' || event.type === 'tool-result'
      ? event.name.replaceAll('__', '.') : undefined;
    let detail = '';
    if (event.type === 'tool-call') detail = summarizeInput(event.input);
    else if (event.type === 'tool-result') detail = summarizeOutput(event.output);
    else if (event.type === 'tool-error') detail = redactHistoryText(event.error).slice(0, 500);
    const events = [...current.events, { at: new Date().toISOString(), type: event.type, ...(name ? { tool: name } : {}), ...(detail ? { detail } : {}) }].slice(-200);
    this.update(executionId, { events });
  }

  update(executionId: string, patch: Partial<Pick<AgentRunRecord, 'status' | 'reason' | 'events'>>): AgentRunRecord {
    const current = this.get(executionId);
    if (!current) throw new Error(`Unknown agent run: ${executionId}`);
    const next = { ...current, ...patch, updatedAt: new Date().toISOString() };
    this.write(next);
    return next;
  }

  get(executionId: string): AgentRunRecord | null {
    try { return JSON.parse(fs.readFileSync(this.filePath(executionId), 'utf8')) as AgentRunRecord; }
    catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return null;
      throw error;
    }
  }

  list(limit = 20): AgentRunRecord[] {
    if (!Number.isInteger(limit) || limit < 1) return [];
    let files: string[];
    try { files = fs.readdirSync(this.directory).filter(file => /^[\w-]+\.json$/.test(file)); }
    catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return [];
      throw error;
    }
    return files.map(file => {
      try { return JSON.parse(fs.readFileSync(path.join(this.directory, file), 'utf8')) as AgentRunRecord; }
      catch { return null; }
    }).filter((record): record is AgentRunRecord => record !== null)
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)).slice(0, limit);
  }

  recoverInterrupted(): number {
    let recovered = 0;
    for (const record of this.list(Number.MAX_SAFE_INTEGER)) {
      if (record.status !== 'running') continue;
      if (this.isProcessAlive(record.pid)) continue;
      this.update(record.executionId, { status: 'failed', reason: 'Daemon stopped before the agent run completed; it was not replayed.' });
      recovered++;
    }
    return recovered;
  }

  private filePath(executionId: string): string {
    if (!/^[\w-]+$/.test(executionId)) throw new Error('Invalid agent run ID');
    return path.join(this.directory, `${executionId}.json`);
  }

  private write(record: AgentRunRecord): void {
    const file = this.filePath(record.executionId);
    fs.mkdirSync(this.directory, { recursive: true, mode: 0o700 });
    const temporary = `${file}.${randomUUID()}.tmp`;
    try {
      fs.writeFileSync(temporary, `${JSON.stringify(record, null, 2)}\n`, { encoding: 'utf8', mode: 0o600 });
      fs.renameSync(temporary, file);
    } finally { try { fs.unlinkSync(temporary); } catch {} }
  }
}

function summarizeInput(input: unknown): string {
  if (!input || typeof input !== 'object' || Array.isArray(input)) return '';
  const value = input as Record<string, unknown>;
  return redactHistoryText(JSON.stringify(Object.fromEntries(Object.entries(value).filter(([key]) => /^(path|startLine|endLine|command)$/.test(key))))).slice(0, 500);
}

function summarizeOutput(output: unknown): string {
  if (!output || typeof output !== 'object') return '';
  const data = (output as { data?: Record<string, unknown> }).data;
  if (!data) return '';
  if (typeof data.path === 'string') return `${data.path}${data.startLine ? `:${data.startLine}-${data.endLine}` : ''} sha256=${String(data.sha256 ?? '').slice(0, 16)}`;
  if (Array.isArray(data.files)) return `${data.files.length} file(s)`;
  if (Array.isArray(data.matches)) return `${data.matches.length} match(es)`;
  if (typeof data.exitCode === 'number' || data.exitCode === null) return `exit=${data.exitCode}; timedOut=${String(data.timedOut)}`;
  return 'completed';
}

export const agentRunStore = new AgentRunStore();
