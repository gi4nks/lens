import { afterEach, describe, expect, it } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { LensDB } from '../LensDB.js';

describe('LensDB secret redaction', () => {
  let database: LensDB | undefined;
  let temporaryDirectory: string | undefined;

  afterEach(() => {
    database?.close();
    database = undefined;
    if (temporaryDirectory) fs.rmSync(temporaryDirectory, { recursive: true, force: true });
    temporaryDirectory = undefined;
  });

  it('stores searchable command/output text while removing credential values', () => {
    database = new LensDB(':memory:');

    database.append({
      command: 'curl --token command-secret https://example.test',
      output: 'using API_KEY=output-secret',
      exit_code: 0,
      cwd: '/tmp',
      timestamp: 1,
    });

    const [record] = database.recent(1);
    expect(record?.command).toBe('curl --token [REDACTED] https://example.test');
    expect(record?.output).toBe('using API_KEY=[REDACTED]');
    expect(JSON.stringify(record)).not.toContain('command-secret');
    expect(JSON.stringify(record)).not.toContain('output-secret');
  });

  it('redacts credentials from remembered failures and fixes', () => {
    database = new LensDB(':memory:');

    database.saveMemory({
      command: 'deploy --password failed-secret',
      error_output: 'Authorization: Bearer error-secret',
      fix_command: 'retry --api-key fix-secret',
      cwd: '/tmp',
    });

    const match = database.findMemoryMatch('deploy --password', 'Authorization failed denied');
    expect(match?.command).toBe('deploy --password [REDACTED]');
    expect(match?.error_output).toBe('Authorization: Bearer [REDACTED]');
    expect(match?.fix_command).toBe('retry --api-key [REDACTED]');
  });

  it('omits zsh hidden commands and clears command, FTS, and error-memory history', () => {
    database = new LensDB(':memory:');
    database.append({ command: ' echo private', output: 'hidden', exit_code: 0, cwd: '/tmp', timestamp: 1 });
    database.append({ command: 'echo retained', output: 'visible', exit_code: 0, cwd: '/tmp', timestamp: 2 });
    database.saveMemory({ command: 'echo failure', error_output: 'denied no permission', cwd: '/tmp' });

    database.clearHistory();

    expect(database.recent()).toEqual([]);
    expect(database.searchFts('retained')).toEqual([]);
    expect(database.findMemoryMatch('echo failure', 'denied permission')).toBeNull();
  });

  it('stores on-disk SQLite history in a private directory and file', () => {
    temporaryDirectory = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-db-permissions-'));
    const file = path.join(temporaryDirectory, 'history.db');
    database = new LensDB(file);

    expect(fs.statSync(temporaryDirectory).mode & 0o777).toBe(0o700);
    expect(fs.statSync(file).mode & 0o777).toBe(0o600);
  });
});
