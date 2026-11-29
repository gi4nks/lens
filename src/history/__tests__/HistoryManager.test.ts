import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { HistoryManager } from '../HistoryManager.js';

const temporaryDirectories: string[] = [];

function createHistory() {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-history-'));
  temporaryDirectories.push(directory);
  const file = path.join(directory, 'history.jsonl');
  return { history: new HistoryManager(file), file };
}

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    fs.rmSync(directory, { recursive: true, force: true });
  }
});

describe('HistoryManager secret redaction', () => {
  it('keeps benign commands containing key/token words searchable', () => {
    const { history } = createHistory();

    history.append({ userInput: 'ssh-keygen -t ed25519 -C dev@example.test', mode: 'shell', executedCommand: 'ssh-keygen -t ed25519 -C dev@example.test', exitCode: 0 });
    history.append({ userInput: 'echo keyword', mode: 'shell', executedCommand: 'echo keyword', exitCode: 0 });

    expect(history.loadCommandHistory()).toEqual([
      'ssh-keygen -t ed25519 -C dev@example.test',
      'echo keyword',
    ]);
  });

  it('redacts secret values in assignments, named options, auth headers, and all text fields', () => {
    const { history, file } = createHistory();

    history.append({
      userInput: 'export GLB_OMLX_API_KEY=secret-value',
      mode: 'ai',
      executedCommand: 'curl --header "Authorization: Bearer bearer-secret" --token option-secret https://example.test',
      modelResponse: 'Received x-api-key: response-secret',
    });

    const [record] = history.readLastN(1);
    const persisted = fs.readFileSync(file, 'utf8');
    expect(record?.userInput).toBe('export GLB_OMLX_API_KEY=[REDACTED]');
    expect(record?.executedCommand).toBe('curl --header "Authorization: Bearer [REDACTED]" --token [REDACTED] https://example.test');
    expect(record?.modelResponse).toBe('Received x-api-key: [REDACTED]');
    expect(persisted).not.toContain('secret-value');
    expect(persisted).not.toContain('bearer-secret');
    expect(persisted).not.toContain('option-secret');
    expect(persisted).not.toContain('response-secret');
  });

  it('redacts structured credentials, URL passwords, and PEM private-key blocks', () => {
    const { history, file } = createHistory();

    history.append({
      userInput: 'write config {"api_key":"json-secret"}',
      mode: 'shell',
      executedCommand: 'curl https://alice:url-secret@example.test',
      modelResponse: '-----BEGIN OPENSSH PRIVATE KEY-----\nprivate-material\n-----END OPENSSH PRIVATE KEY-----',
    });

    const [record] = history.readLastN(1);
    const persisted = fs.readFileSync(file, 'utf8');
    expect(record?.userInput).toBe('write config {"api_key":"[REDACTED]"}');
    expect(record?.executedCommand).toBe('curl https://alice:[REDACTED]@example.test');
    expect(record?.modelResponse).toBe('[REDACTED]');
    expect(persisted).not.toContain('json-secret');
    expect(persisted).not.toContain('url-secret');
    expect(persisted).not.toContain('private-material');
  });

  it('continues to omit commands hidden by the leading-space convention', () => {
    const { history } = createHistory();

    history.append({ userInput: ' private command', mode: 'shell', executedCommand: ' private command' });

    expect(history.readLastN(1)).toEqual([]);
  });

  it('clears persisted JSONL history explicitly', () => {
    const { history, file } = createHistory();
    history.append({ userInput: 'echo safe', mode: 'shell' });

    expect(fs.statSync(file).mode & 0o777).toBe(0o600);
    history.clear();

    expect(fs.existsSync(file)).toBe(false);
    expect(history.readLastN(1)).toEqual([]);
  });
});
