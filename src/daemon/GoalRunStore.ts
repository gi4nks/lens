import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import type { ExecutionCheckpoint, HarnessEvent, TraceEvent } from '../harness/engine/index.js';

export type GoalRunStatus = 'queued' | 'running' | 'waiting-for-user' | 'completed' | 'failed' | 'cancelled';

export interface GoalRunRecord {
  executionId: string;
  owner: 'daemon' | 'tui';
  pid: number;
  provider?: string;
  model?: string;
  query: string;
  cwd: string;
  status: GoalRunStatus;
  createdAt: string;
  updatedAt: string;
  progress?: { status: string; score: number; satisfiedGoals?: string[]; missingGoals?: string[] };
  reason?: string;
  intentReason?: string;
  satisfiedGoals?: string[];
  lastTool?: string;
  exitCode?: number;
  lastOutput?: string;
  events?: HarnessEvent[];
  policyTraces?: TraceEvent[];
  checkpoint?: ExecutionCheckpoint;
}

/** Durable, per-run metadata. State files are private to the current user. */
export class GoalRunStore {
  constructor(
    private readonly directory = path.join(os.homedir(), '.lens', 'goals'),
    private readonly isProcessAlive = (pid: number) => {
      try { process.kill(pid, 0); return true; }
      catch { return false; }
    },
  ) {}

  create(record: Omit<GoalRunRecord, 'createdAt' | 'updatedAt'>): GoalRunRecord {
    const now = new Date().toISOString();
    const full = { ...record, createdAt: now, updatedAt: now };
    this.write(full);
    return full;
  }

  update(executionId: string, patch: Partial<Omit<GoalRunRecord, 'executionId' | 'createdAt'>>): GoalRunRecord {
    const current = this.get(executionId);
    if (!current) throw new Error(`Unknown goal run: ${executionId}`);
    const next = { ...current, ...patch, executionId, createdAt: current.createdAt, updatedAt: new Date().toISOString() };
    this.write(next);
    return next;
  }

  get(executionId: string): GoalRunRecord | null {
    const file = this.filePath(executionId);
    try {
      return JSON.parse(fs.readFileSync(file, 'utf8')) as GoalRunRecord;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return null;
      throw error;
    }
  }

  list(limit = 20): GoalRunRecord[] {
    if (!Number.isInteger(limit) || limit < 1) return [];
    let files: string[];
    try {
      files = fs.readdirSync(this.directory).filter(file => /^[\w-]+\.json$/.test(file));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return [];
      throw error;
    }
    return files
      .map(file => {
        try { return JSON.parse(fs.readFileSync(path.join(this.directory, file), 'utf8')) as GoalRunRecord; }
        catch { return null; }
      })
      .filter((record): record is GoalRunRecord => record !== null)
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt) || b.executionId.localeCompare(a.executionId))
      .slice(0, limit);
  }

  recoverInterrupted(owner: GoalRunRecord['owner']): number {
    let recovered = 0;
    for (const record of this.list(Number.MAX_SAFE_INTEGER)) {
      if (record.owner !== owner || this.isProcessAlive(record.pid)) continue;
      if (record.status !== 'queued' && record.status !== 'running') continue;
      this.update(record.executionId, {
        status: 'failed',
        reason: 'Daemon restarted before the run reached a terminal state; it was not resumed to avoid repeating commands.',
      });
      recovered++;
    }
    return recovered;
  }

  private filePath(executionId: string): string {
    if (!/^[\w-]+$/.test(executionId)) throw new Error('Invalid goal execution ID');
    return path.join(this.directory, `${executionId}.json`);
  }

  private write(record: GoalRunRecord): void {
    const file = this.filePath(record.executionId);
    fs.mkdirSync(this.directory, { recursive: true, mode: 0o700 });
    const temporary = `${file}.${randomUUID()}.tmp`;
    try {
      fs.writeFileSync(temporary, `${JSON.stringify(record, null, 2)}\n`, { encoding: 'utf8', mode: 0o600 });
      fs.renameSync(temporary, file);
    } finally {
      try { fs.unlinkSync(temporary); } catch {}
    }
  }
}

export const goalRunStore = new GoalRunStore();
