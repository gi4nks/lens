import { mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { afterEach, describe, expect, it } from 'vitest';
import { createWorkspaceToolRegistry } from '../filesystemTools.js';

describe('workspace intelligence tools', () => {
  let cwd = '';
  afterEach(async () => { if (cwd) await rm(cwd, { recursive: true, force: true }); cwd = ''; });

  it('inspects recognized root manifests and reports safe project metadata only', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-project-inspect-'));
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({
      name: 'synthetic-app',
      scripts: { test: 'node unsafe-test-command.js', lint: 'private script body' },
      dependencies: { next: '1.0.0', zod: '1.0.0' },
      devDependencies: { vitest: '1.0.0', typescript: '1.0.0' },
    }));
    await writeFile(path.join(cwd, 'pnpm-lock.yaml'), 'synthetic');
    await writeFile(path.join(cwd, 'tsconfig.json'), '{}');
    await writeFile(path.join(cwd, '.env'), 'API_KEY=synthetic-secret');
    const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'project.inspect')!;

    const result = await tool.execute({}, { cwd }) as {
      projectName: string | null; projectTypes: string[]; manifests: string[];
      packageManager: string | null; scripts: string[]; technologies: string[];
    };

    expect(result).toMatchObject({
      projectName: 'synthetic-app',
      projectTypes: expect.arrayContaining(['node', 'typescript']),
      manifests: expect.arrayContaining(['package.json', 'pnpm-lock.yaml', 'tsconfig.json']),
      packageManager: 'pnpm',
      scripts: ['lint', 'test'],
      technologies: expect.arrayContaining(['Next.js', 'Vitest', 'TypeScript']),
    });
    expect(JSON.stringify(result)).not.toContain('private script body');
    expect(JSON.stringify(result)).not.toContain('synthetic-secret');
    expect(JSON.stringify(result)).not.toContain('.env');
  });

  it('does not follow symlinked project manifests', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-project-symlink-'));
    const outside = await mkdtemp(path.join(os.tmpdir(), 'lens-project-outside-'));
    try {
      await writeFile(path.join(outside, 'package.json'), JSON.stringify({ name: 'outside-project' }));
      await symlink(path.join(outside, 'package.json'), path.join(cwd, 'package.json'));
      const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'project.inspect')!;
      const result = await tool.execute({}, { cwd }) as { projectName: string | null; manifests: string[] };
      expect(result.projectName).toBeNull();
      expect(result.manifests).not.toContain('package.json');
    } finally { await rm(outside, { recursive: true, force: true }); }
  });

  it('discovers only supported test commands and never returns package script bodies', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-test-discover-'));
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({ scripts: {
      test: 'node private-test-command.js', lint: 'node private-lint-command.js',
    } }));
    await writeFile(path.join(cwd, 'go.mod'), 'module example.invalid/synthetic\n');
    const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'test.discover')!;

    const result = await tool.execute({}, { cwd }) as { candidates: Array<{ command: string; source: string }>; otherScripts: string[] };

    expect(result.candidates).toEqual([
      { command: 'npm test', source: 'package.json#scripts.test' },
      { command: 'go test ./...', source: 'go.mod' },
    ]);
    expect(result.otherScripts).toEqual(['lint']);
    expect(JSON.stringify(result)).not.toContain('private-test-command');
    expect(JSON.stringify(result)).not.toContain('private-lint-command');
  });

  it('reads several bounded workspace files with line and hash evidence', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-read-many-'));
    await writeFile(path.join(cwd, 'README.md'), '# Readme\nsecond line\nthird line\n');
    await writeFile(path.join(cwd, 'ROADMAP.md'), '# Roadmap\nphase one\n');
    const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'fs.read_many')!;

    const result = await tool.execute({ files: [
      { path: 'README.md', startLine: 2, endLine: 3 },
      { path: 'ROADMAP.md' },
    ] }, { cwd }) as { files: Array<{ ok: boolean; path: string; content?: string; sha256?: string }>; truncated: boolean };

    expect(result.truncated).toBe(false);
    expect(result.files).toHaveLength(2);
    expect(result.files[0]).toMatchObject({ ok: true, path: 'README.md', content: '2: second line\n3: third line' });
    expect(result.files[0]!.sha256).toMatch(/^[a-f0-9]{64}$/);
    expect(result.files[1]).toMatchObject({ ok: true, path: 'ROADMAP.md' });
  });

  it('keeps partial read_many results when one path is invalid and bounds the aggregate output', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-read-many-limit-'));
    await writeFile(path.join(cwd, 'large.md'), Array.from({ length: 160 }, (_, i) => `line ${i} ${'x'.repeat(100)}`).join('\n'));
    const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'fs.read_many')!;
    const result = await tool.execute({ files: [
      { path: 'large.md' }, { path: '../outside.md' },
    ] }, { cwd }) as { files: Array<{ ok: boolean; path: string; error?: string; content?: string; truncated?: boolean }>; truncated: boolean };

    expect(result.files[0]).toMatchObject({ ok: true, path: 'large.md', truncated: true });
    expect(result.files[1]).toMatchObject({ ok: false, path: '../outside.md' });
    expect(Buffer.byteLength(JSON.stringify(result))).toBeLessThanOrEqual(4 * 1024);
  });

  it('lists recent commits and shows only a validated commit hash with bounded redacted output', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-git-history-'));
    const git = (args: string[]) => {
      const result = spawnSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null' } });
      if (result.status !== 0) throw new Error(result.stderr);
      return result.stdout.trim();
    };
    git(['-c', 'init.templateDir=/dev/null', 'init', '-q']);
    git(['config', 'user.name', 'Lens Test']);
    git(['config', 'user.email', 'lens-test@example.invalid']);
    await writeFile(path.join(cwd, 'README.md'), 'version=1\napi_key=synthetic-history-secret\n');
    git(['add', 'README.md']);
    git(['-c', 'core.hooksPath=/dev/null', 'commit', '-m', 'synthetic initial commit', '-q']);
    const hash = git(['rev-parse', 'HEAD']);
    const registry = createWorkspaceToolRegistry();
    const logTool = registry.list().find(item => item.id === 'git.log')!;
    const showTool = registry.list().find(item => item.id === 'git.show')!;

    const log = await logTool.execute({ limit: 5 }, { cwd }) as { exitCode: number; output: string; truncated: boolean };
    const show = await showTool.execute({ commit: hash }, { cwd }) as { exitCode: number; output: string; truncated: boolean };

    expect(log).toMatchObject({ exitCode: 0, truncated: false });
    expect(log.output).toContain('synthetic initial commit');
    expect(show).toMatchObject({ exitCode: 0, truncated: false });
    expect(show.output).toContain('synthetic initial commit');
    expect(show.output).toContain('api_key=[REDACTED]');
    expect(show.output).not.toContain('synthetic-history-secret');
    await expect(registry.createExecutionSession({ cwd }).execute('git.show', { commit: '--output=/tmp/evil' })).rejects.toThrow();
  });
});
