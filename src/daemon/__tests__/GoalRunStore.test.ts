import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { GoalRunStore } from '../GoalRunStore.js';
import { EMPTY_BUDGET, type ExecutionCheckpoint } from '../../harness/engine/index.js';

const temporaryDirectories: string[] = [];

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    fs.rmSync(directory, { recursive: true, force: true });
  }
});

describe('GoalRunStore', () => {
  it('persists lifecycle and progress updates atomically per run', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-store-'));
    temporaryDirectories.push(directory);
    const store = new GoalRunStore(directory);
    store.create({ executionId: 'run-1', owner: 'tui', pid: 101, query: 'synthetic goal', cwd: directory, status: 'queued' });
    store.update('run-1', { status: 'running', progress: { status: 'PROGRESS', score: 0.5 } });

    const persisted = new GoalRunStore(directory).get('run-1');
    expect(persisted?.status).toBe('running');
    expect(persisted?.progress).toEqual({ status: 'PROGRESS', score: 0.5 });
    expect(fs.statSync(path.join(directory, 'run-1.json')).mode & 0o777).toBe(0o600);
  });

  it('persists a serializable paused checkpoint with the lifecycle record', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-checkpoint-'));
    temporaryDirectories.push(directory);
    const store = new GoalRunStore(directory);
    const checkpoint: ExecutionCheckpoint = {
      version: 1,
      executionId: 'paused-1',
      input: { goal: 'complete a synthetic task', cwd: directory },
      state: {
        executionId: 'paused-1',
        facts: { 'tool.result': { value: 'already done', source: 'TOOL', confidence: 'VERIFIED', timestamp: new Date().toISOString() } },
        constraints: [],
        satisfiedGoals: [],
        missingGoals: [],
        failures: [],
        progress: { status: 'NEUTRAL', score: 0, components: {} },
        recovery: { level: 0, attemptsRemaining: 1 },
        budgets: { ...EMPTY_BUDGET },
        goal: { utility: 0 },
      },
      recentTurns: [],
      noOpStreak: 0,
      sameFailureCount: 0,
    };
    store.create({ executionId: 'paused-1', owner: 'daemon', pid: 101, query: 'complete a synthetic task', cwd: directory, status: 'waiting-for-user', checkpoint });

    const restored = new GoalRunStore(directory).get('paused-1');
    expect(restored?.checkpoint).toEqual(checkpoint);
    expect(fs.statSync(path.join(directory, 'paused-1.json')).mode & 0o777).toBe(0o600);

    store.update('paused-1', { status: 'running', checkpoint: undefined });
    expect(store.get('paused-1')?.checkpoint).toBeUndefined();
  });

  it('marks interrupted active runs as failed without retrying them', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-store-'));
    temporaryDirectories.push(directory);
    const store = new GoalRunStore(directory, pid => pid === 999);
    store.create({ executionId: 'running-1', owner: 'daemon', pid: 101, query: 'already executed once', cwd: directory, status: 'running' });
    store.create({ executionId: 'queued-1', owner: 'daemon', pid: 102, query: 'not started', cwd: directory, status: 'queued' });
    store.create({ executionId: 'done-1', owner: 'daemon', pid: 103, query: 'finished', cwd: directory, status: 'completed' });
    store.create({ executionId: 'paused-1', owner: 'daemon', pid: 104, query: 'waiting for user', cwd: directory, status: 'waiting-for-user' });
    store.create({ executionId: 'other-owner', owner: 'tui', pid: 101, query: 'other process', cwd: directory, status: 'running' });
    store.create({ executionId: 'still-alive', owner: 'daemon', pid: 999, query: 'active process', cwd: directory, status: 'running' });

    expect(store.recoverInterrupted('daemon')).toBe(2);
    expect(store.get('running-1')?.status).toBe('failed');
    expect(store.get('queued-1')?.reason).toContain('not resumed');
    expect(store.get('done-1')?.status).toBe('completed');
    expect(store.get('paused-1')?.status).toBe('waiting-for-user');
    expect(store.get('other-owner')?.status).toBe('running');
    expect(store.get('still-alive')?.status).toBe('running');
  });

  it('leaves a live process record untouched during recovery', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-store-'));
    temporaryDirectories.push(directory);
    const store = new GoalRunStore(directory, () => true);
    store.create({ executionId: 'live-run', owner: 'daemon', pid: 101, query: 'still running', cwd: directory, status: 'running' });

    expect(store.recoverInterrupted('daemon')).toBe(0);
    expect(store.get('live-run')?.status).toBe('running');
  });

  it('lists runs newest first and rejects unsafe IDs', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-goal-store-'));
    temporaryDirectories.push(directory);
    const store = new GoalRunStore(directory);
    store.create({ executionId: 'run_a', owner: 'tui', pid: 1, query: 'a', cwd: directory, status: 'completed' });
    store.create({ executionId: 'run_b', owner: 'tui', pid: 1, query: 'b', cwd: directory, status: 'cancelled' });

    expect(store.list(1)[0]?.executionId).toBe('run_b');
    expect(() => store.get('../outside')).toThrow('Invalid goal execution ID');
  });
});
