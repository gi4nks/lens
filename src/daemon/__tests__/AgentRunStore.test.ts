import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { AgentRunStore } from '../AgentRunStore.js';

const directories: string[] = [];
afterEach(() => { for (const directory of directories.splice(0)) fs.rmSync(directory, { recursive: true, force: true }); });

describe('AgentRunStore', () => {
  it('persists redacted lifecycle and tool summaries without storing file contents', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-agent-runs-'));
    directories.push(directory);
    const store = new AgentRunStore(directory);
    store.create({ executionId: 'ask-1', pid: process.pid, provider: 'Ollama', model: 'qwen', query: 'explain token=synthetic-secret', cwd: directory });
    store.recordEvent('ask-1', { type: 'tool-call', name: 'fs__read_file', input: { path: 'ROADMAP.md', query: 'api_key=synthetic-secret' } });
    store.recordEvent('ask-1', { type: 'tool-result', name: 'fs__read_file', output: { data: { path: 'ROADMAP.md', startLine: 1, endLine: 5, sha256: 'a'.repeat(64), content: 'private file body' } } });
    store.update('ask-1', { status: 'completed' });

    const saved = fs.readFileSync(path.join(directory, 'ask-1.json'), 'utf8');
    const restored = new AgentRunStore(directory).get('ask-1');
    expect(restored?.status).toBe('completed');
    expect(restored?.query).toContain('[REDACTED]');
    expect(restored?.events).toHaveLength(2);
    expect(restored?.events[0]?.detail).not.toContain('synthetic-secret');
    expect(restored?.events[1]?.detail).toContain('ROADMAP.md:1-5');
    expect(saved).not.toContain('private file body');
    expect(saved).not.toContain('synthetic-secret');
    expect(fs.statSync(path.join(directory, 'ask-1.json')).mode & 0o777).toBe(0o600);
  });

  it('marks only interrupted runs from dead processes failed without replaying them', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-agent-recovery-'));
    directories.push(directory);
    const store = new AgentRunStore(directory, pid => pid === 999);
    store.create({ executionId: 'dead-run', pid: 100, provider: 'Ollama', model: 'qwen', query: 'run', cwd: directory });
    store.create({ executionId: 'live-run', pid: 999, provider: 'Ollama', model: 'qwen', query: 'run', cwd: directory });
    store.create({ executionId: 'done-run', pid: 100, provider: 'Ollama', model: 'qwen', query: 'run', cwd: directory });
    store.update('done-run', { status: 'completed' });
    expect(store.recoverInterrupted()).toBe(1);
    expect(store.get('dead-run')?.status).toBe('failed');
    expect(store.get('live-run')?.status).toBe('running');
    expect(store.get('done-run')?.status).toBe('completed');
  });
});
