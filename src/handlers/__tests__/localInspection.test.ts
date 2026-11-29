import { describe, expect, it, vi } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { formatFileSize, inspectLocalQuestion, isLargestFileQuestion } from '../localInspection.js';

describe('local read-only inspection', () => {
  it('recognizes a direct Italian largest-file question but not a how-to request', () => {
    expect(isLargestFileQuestion("quale e' il file piu grande nella cartella")).toBe(true);
    expect(isLargestFileQuestion("dimmi quel e' il file piu' grande in questa cartella")).toBe(true);
    expect(isLargestFileQuestion('which is the largest file in this directory')).toBe(true);
    expect(isLargestFileQuestion('come faccio a trovare il file più grande nella cartella')).toBe(false);
    expect(isLargestFileQuestion('quale cartella è la più grande')).toBe(false);
  });

  it('executes one fixed platform-specific command after the policy check and parses paths with spaces', async () => {
    const checkPolicy = vi.fn().mockReturnValue(null);
    const execute = vi.fn().mockResolvedValue({
      exit_code: 0,
      output: '2097152 ./assets/large image.png\n',
    });

    const result = await inspectLocalQuestion(
      "quale e' il file piu grande nella cartella",
      '/tmp/sample-project',
      { checkPolicy, execute },
    );

    expect(result).toMatchObject({
      status: 'success',
      filePath: './assets/large image.png',
      sizeBytes: 2_097_152,
    });
    expect(result?.command).toContain('find . -type f');
    expect(checkPolicy).toHaveBeenCalledWith(result?.command, '/tmp/sample-project');
    expect(execute).toHaveBeenCalledTimes(1);
    expect(execute).toHaveBeenCalledWith(result?.command, '/tmp/sample-project');
  });

  it('does not execute when the command policy blocks inspection', async () => {
    const execute = vi.fn();
    const result = await inspectLocalQuestion('what is the largest file in this folder', '/tmp/project', {
      checkPolicy: () => 'blocked by project policy',
      execute,
    });

    expect(result?.status).toBe('error');
    expect(result?.message).toContain('blocked by project policy');
    expect(execute).not.toHaveBeenCalled();
  });

  it('reports an empty folder and formats binary sizes', async () => {
    const result = await inspectLocalQuestion('which is the largest file in this directory', '/tmp/empty', {
      checkPolicy: () => null,
      execute: async () => ({ exit_code: 0, output: '' }),
    });

    expect(result?.status).toBe('empty');
    expect(formatFileSize(2_097_152)).toBe('2.0 MiB');
    expect(formatFileSize(512)).toBe('512 B');
  });

  it('returns the actual largest regular file from a synthetic directory tree', async () => {
    const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-largest-file-'));
    try {
      fs.mkdirSync(path.join(cwd, 'assets'));
      fs.writeFileSync(path.join(cwd, 'small.txt'), 'small');
      fs.writeFileSync(path.join(cwd, 'assets', 'large image.bin'), Buffer.alloc(128));

      const result = await inspectLocalQuestion('which is the largest file in this directory', cwd);

      expect(result).toMatchObject({
        status: 'success',
        filePath: './assets/large image.bin',
        sizeBytes: 128,
      });
    } finally {
      fs.rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('returns null for requests outside the supported local inspection intent', async () => {
    const execute = vi.fn();
    expect(await inspectLocalQuestion('explain how to find large files', '/tmp/project', { execute })).toBeNull();
    expect(execute).not.toHaveBeenCalled();
  });
});
