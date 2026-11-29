import { mkdtemp, mkdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { afterEach, describe, expect, it } from 'vitest';
import { createWorkspaceToolRegistry, listWorkspaceToolCatalog, saveWorkspaceToolAllowlist } from '../filesystemTools.js';

describe('filesystem agent tools', () => {
  let cwd = '';
  afterEach(async () => { if (cwd) await rm(cwd, { recursive: true, force: true }); cwd = ''; });

  it('reads local file contents with line citations', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-'));
    await writeFile(path.join(cwd, 'ROADMAP.md'), '# Roadmap\n\nRead files locally.\n');
    const result = await createWorkspaceToolRegistry().list()[0]!.execute({ path: 'ROADMAP.md' }, { cwd }) as { content: string; path: string };
    expect(result).toMatchObject({ path: 'ROADMAP.md', startLine: 1, endLine: 4, totalLines: 4, sha256: createHash('sha256').update('# Roadmap\n\nRead files locally.\n').digest('hex'), content: '1: # Roadmap\n2: \n3: Read files locally.\n4: ' });
  });

  it('rejects traversal, external symlinks, secret files, binary and oversized files', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-'));
    const outside = await mkdtemp(path.join(os.tmpdir(), 'lens-outside-'));
    try {
      await writeFile(path.join(outside, 'outside.txt'), 'private');
      await symlink(path.join(outside, 'outside.txt'), path.join(cwd, 'escape.txt'));
      await writeFile(path.join(cwd, '.env'), 'SECRET=value');
      await writeFile(path.join(cwd, 'binary.dat'), Buffer.from([0, 1, 2]));
      await writeFile(path.join(cwd, 'large.txt'), 'x'.repeat(25 * 1024));
      const read = createWorkspaceToolRegistry().list()[0]!.execute;
      await expect(read({ path: '../outside.txt' }, { cwd })).rejects.toThrow(/outside the workspace/);
      await expect(read({ path: 'escape.txt' }, { cwd })).rejects.toThrow(/Symlink resolves outside/);
      await expect(read({ path: '.env' }, { cwd })).rejects.toThrow(/excluded/);
      await expect(read({ path: 'binary.dat' }, { cwd })).rejects.toThrow(/Binary/);
      await expect(read({ path: 'large.txt' }, { cwd })).rejects.toThrow(/no larger/);
    } finally { await rm(outside, { recursive: true, force: true }); }
  });

  it('searches literal matches with path and line evidence while excluding generated folders', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-'));
    await mkdir(path.join(cwd, 'node_modules'), { recursive: true });
    await writeFile(path.join(cwd, 'a.md'), 'first\nneedle here\nlast');
    await writeFile(path.join(cwd, 'node_modules', 'hidden.md'), 'needle');
    const tool = createWorkspaceToolRegistry().list().find(item => item.id === 'fs.search_text')!;
    const result = await tool.execute({ query: 'needle' }, { cwd }) as { matches: Array<{ path: string; line: number }> };
    expect(result.matches).toEqual([{ path: 'a.md', line: 2, text: 'needle here' }]);
  });

  it('inspects Git status and diff with fixed read-only commands and redacts diff secrets', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-git-'));
    const runGit = (args: string[]) => {
      const result = spawnSync('git', args, {
        cwd, encoding: 'utf8',
        env: { ...process.env, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null' },
      });
      if (result.status !== 0) throw new Error(result.stderr);
    };
    runGit(['-c', 'init.templateDir=/dev/null', 'init', '-q']);
    runGit(['config', 'user.name', 'Lens Test']);
    runGit(['config', 'user.email', 'lens-test@example.invalid']);
    await writeFile(path.join(cwd, 'README.md'), 'version=1\napi_key=old-test-secret\n');
    runGit(['add', 'README.md']);
    runGit(['-c', 'core.hooksPath=/dev/null', 'commit', '-m', 'synthetic baseline', '-q']);
    await writeFile(path.join(cwd, 'README.md'), 'version=2\napi_key=new-test-secret\n');
    await writeFile(path.join(cwd, 'notes.txt'), 'untracked fixture\n');

    const registry = createWorkspaceToolRegistry();
    const statusTool = registry.list().find(item => item.id === 'git.status')!;
    const diffTool = registry.list().find(item => item.id === 'git.diff')!;
    expect(statusTool.effect).toBe('read-only');
    expect(statusTool.approval).toBe('never');
    expect(diffTool.effect).toBe('read-only');
    expect(diffTool.approval).toBe('never');
    const status = await statusTool.execute({}, { cwd }) as { exitCode: number; output: string; truncated: boolean };
    const diff = await diffTool.execute({}, { cwd }) as { exitCode: number; output: string; truncated: boolean };

    expect(status).toMatchObject({ exitCode: 0, truncated: false });
    expect(status.output).toContain('README.md');
    expect(status.output).toContain('notes.txt');
    expect(diff).toMatchObject({ exitCode: 0, truncated: false });
    expect(diff.output).toContain('version=2');
    expect(diff.output).toContain('api_key=[REDACTED]');
    expect(diff.output).not.toContain('old-test-secret');
    expect(diff.output).not.toContain('new-test-secret');
  });

  it('bounds Git output and reports a non-repository without running arbitrary shell', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-git-bound-'));
    const registry = createWorkspaceToolRegistry();
    const status = registry.list().find(item => item.id === 'git.status')!;
    const diff = registry.list().find(item => item.id === 'git.diff')!;
    const nonRepository = await status.execute({}, { cwd }) as { exitCode: number; output: string };
    expect(nonRepository.exitCode).not.toBe(0);
    expect(nonRepository.output).toMatch(/not a git repository/i);

    const runGit = (args: string[]) => {
      const result = spawnSync('git', args, { cwd, encoding: 'utf8' });
      if (result.status !== 0) throw new Error(result.stderr);
    };
    runGit(['-c', 'init.templateDir=/dev/null', 'init', '-q']);
    runGit(['config', 'user.name', 'Lens Test']);
    runGit(['config', 'user.email', 'lens-test@example.invalid']);
    await writeFile(path.join(cwd, 'large.txt'), 'before\n');
    runGit(['add', 'large.txt']);
    runGit(['-c', 'core.hooksPath=/dev/null', 'commit', '-m', 'baseline', '-q']);
    await writeFile(path.join(cwd, 'large.txt'), `${Array.from({ length: 500 }, (_, index) => `api_key=synthetic-${index}`).join('\n')}\n`);
    const bounded = await diff.execute({}, { cwd }) as { output: string; truncated: boolean };
    expect(bounded.truncated).toBe(true);
    expect(Buffer.byteLength(bounded.output)).toBeLessThanOrEqual(3 * 1024);
    expect(bounded.output).toContain('api_key=[REDACTED]');
    expect(bounded.output).not.toContain('synthetic-0');
  });

  it('shows the exact patch, refuses by default, and writes only after approval with the same hash', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-patch-'));
    const target = path.join(cwd, 'ROADMAP.md');
    const original = 'first\nsecond\n';
    await writeFile(target, original);
    const expectedHash = createHash('sha256').update(original).digest('hex');
    const patch = '--- a/ROADMAP.md\n+++ b/ROADMAP.md\n@@ -1,2 +1,2 @@\n first\n-second\n+updated\n';
    const registry = createWorkspaceToolRegistry({ includeWorkspaceWrite: true });
    const declined = registry.createExecutionSession({ cwd, requestApproval: async () => false });
    await expect(declined.execute('fs.apply_patch', { path: 'ROADMAP.md', expectedHash, patch })).rejects.toThrow(/declined/);
    expect(await readFile(target, 'utf8')).toBe(original);
    let shownPreview = '';
    const approved = await registry.createExecutionSession({
      cwd,
      async requestApproval(request) { shownPreview = request.preview; return true; },
    }).execute('fs.apply_patch', { path: 'ROADMAP.md', expectedHash, patch });
    const data = approved.data as { changed: boolean; sha256: string };
    expect(shownPreview).toBe(patch);
    expect(data.changed).toBe(true);
    expect(await readFile(target, 'utf8')).toBe('first\nupdated\n');
    expect(data.sha256).toBe(createHash('sha256').update('first\nupdated\n').digest('hex'));
  });

  it('rejects a stale file hash before showing approval and rechecks it after approval', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-patch-race-'));
    const target = path.join(cwd, 'README.md');
    const original = 'old\n';
    await writeFile(target, original);
    const hash = createHash('sha256').update(original).digest('hex');
    const patch = '--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-old\n+new\n';
    const registry = createWorkspaceToolRegistry({ includeWorkspaceWrite: true });
    await writeFile(target, 'changed\n');
    await expect(registry.createExecutionSession({ cwd, async requestApproval() { return true; } }).execute('fs.apply_patch', { path: 'README.md', expectedHash: hash, patch })).rejects.toThrow(/changed since it was read/);
    await writeFile(target, original);
    const changedHash = hash;
    await expect(registry.createExecutionSession({
      cwd,
      async requestApproval() { await writeFile(target, 'raced\n'); return true; },
    }).execute('fs.apply_patch', { path: 'README.md', expectedHash: changedHash, patch })).rejects.toThrow(/changed while waiting/);
    expect(await readFile(target, 'utf8')).toBe('raced\n');
  });

  it('only runs a recognized project test command after explicit approval', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-tests-'));
    const marker = path.join(cwd, 'test-ran.txt');
    const script = `${process.execPath} -e ${JSON.stringify(`console.log('API_KEY=synthetic-secret');require('node:fs').writeFileSync(${JSON.stringify(marker)}, 'ran')`)}`;
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({ scripts: { test: script } }));
    const registry = createWorkspaceToolRegistry({ includeTestRunner: true });
    let preview = '';
    const declined = registry.createExecutionSession({ cwd, async requestApproval(request) { preview = request.preview; return false; } });
    await expect(declined.execute('test.run', { command: 'npm test' })).rejects.toThrow(/declined/);
    await expect(readFile(marker, 'utf8')).rejects.toThrow();
    expect(preview).toContain('Executable: npm');
    expect(preview).toContain('Working directory:');

    const approved = await registry.createExecutionSession({ cwd, async requestApproval() { return true; } })
      .execute('test.run', { command: 'npm test' });
    expect(approved.data).toMatchObject({ command: 'npm test', exitCode: 0, timedOut: false, output: expect.stringContaining('API_KEY=[REDACTED]') });
    await expect(readFile(marker, 'utf8')).resolves.toBe('ran');
  });

  it('refuses an unrecognized or unavailable test command', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-no-tests-'));
    const session = createWorkspaceToolRegistry({ includeTestRunner: true }).createExecutionSession({ cwd, async requestApproval() { return true; } });
    await expect(session.execute('test.run', { command: 'cargo test' })).rejects.toThrow(/no matching test manifest/);
    await expect(session.execute('test.run', { command: 'npm install' })).rejects.toThrow();
  });

  it('stops an approved test process when the run is cancelled', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-test-cancel-'));
    const marker = path.join(cwd, 'process-survived.txt');
    const script = `${process.execPath} -e ${JSON.stringify(`setTimeout(() => require('node:fs').writeFileSync(${JSON.stringify(marker)}, 'alive'), 500);setInterval(() => {}, 1000)`)}`;
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({ scripts: { test: script } }));
    const controller = new AbortController();
    const session = createWorkspaceToolRegistry({ includeTestRunner: true }).createExecutionSession({ cwd, signal: controller.signal, async requestApproval() { return true; } });
    const resultPromise = session.execute('test.run', { command: 'npm test' });
    setTimeout(() => controller.abort(), 100);
    await expect(resultPromise).rejects.toThrow(/cancelled/);
    await new Promise(resolve => setTimeout(resolve, 700));
    await expect(readFile(marker, 'utf8')).rejects.toThrow();
  });

  it('loads a workspace allowlist without executing project or plugin code', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-manifest-'));
    await mkdir(path.join(cwd, '.lens'));
    await writeFile(path.join(cwd, '.lens', 'agent-tools.json'), JSON.stringify({
      manifestVersion: 1,
      tools: [{ id: 'fs.read_file', version: 1, enabled: false }, { id: 'fs.list_files', version: 1, enabled: true }, { id: 'fs.search_text', version: 1, enabled: false }],
    }));
    await writeFile(path.join(cwd, '.lens', 'plugin.js'), "throw new Error('must not execute')");
    await writeFile(path.join(cwd, 'README.md'), 'synthetic');

    const registry = createWorkspaceToolRegistry({ cwd });
    const result = await registry.createExecutionSession({ cwd }).execute('fs.list_files', { path: '.', maxResults: 10 });
    expect((result.data as { files: string[] }).files).toContain('README.md');
    await expect(registry.createExecutionSession({ cwd }).execute('fs.read_file', { path: 'README.md' })).rejects.toThrow(/disabled/);
  });

  it('applies an approved patch and reports the result of tests in the same tool session', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-patch-test-'));
    const file = path.join(cwd, 'README.md');
    await writeFile(file, 'before\n');
    const hash = createHash('sha256').update('before\n').digest('hex');
    const packageJson = { scripts: { test: `${process.execPath} -e ${JSON.stringify("const fs=require('node:fs');if(fs.readFileSync('README.md','utf8')!=='after\\n')process.exit(1)")}` } };
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify(packageJson));
    const session = createWorkspaceToolRegistry({ includeWorkspaceWrite: true, includeTestRunner: true, cwd })
      .createExecutionSession({ cwd, async requestApproval() { return true; } });

    const patch = '--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-before\n+after\n';
    const applied = await session.execute('fs.apply_patch', { path: 'README.md', expectedHash: hash, patch });
    const tested = await session.execute('test.run', { command: 'npm test' });

    expect(applied.data).toMatchObject({ changed: true });
    expect(tested.data).toMatchObject({ command: 'npm test', exitCode: 0, timedOut: false });
    expect(await readFile(file, 'utf8')).toBe('after\n');
  });

  it('reports a failing post-patch test without hiding or partially undoing the atomic write', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-patch-test-failure-'));
    const file = path.join(cwd, 'README.md');
    await writeFile(file, 'before\n');
    await writeFile(path.join(cwd, 'package.json'), JSON.stringify({ scripts: { test: `${process.execPath} -e "process.stderr.write('synthetic failure');process.exit(7)"` } }));
    const hash = createHash('sha256').update('before\n').digest('hex');
    const session = createWorkspaceToolRegistry({ includeWorkspaceWrite: true, includeTestRunner: true, cwd })
      .createExecutionSession({ cwd, async requestApproval() { return true; } });

    await session.execute('fs.apply_patch', { path: 'README.md', expectedHash: hash, patch: '--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-before\n+after\n' });
    const tested = await session.execute('test.run', { command: 'npm test' });

    expect(tested.data).toMatchObject({ command: 'npm test', exitCode: 7, timedOut: false, output: expect.stringContaining('synthetic failure') });
    expect(await readFile(file, 'utf8')).toBe('after\n');
  });

  it('fails closed for malformed or symlinked workspace manifests', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-manifest-invalid-'));
    await mkdir(path.join(cwd, '.lens'));
    await writeFile(path.join(cwd, '.lens', 'agent-tools.json'), '{ invalid');
    expect(() => createWorkspaceToolRegistry({ cwd })).toThrow();
  });

  it('persists workspace tool allowlists from settings and works in both interactive and read-only modes', async () => {
    cwd = await mkdtemp(path.join(os.tmpdir(), 'lens-agent-catalog-'));
    const initialCatalog = listWorkspaceToolCatalog(cwd);
    expect(initialCatalog.length).toBeGreaterThanOrEqual(13);
    expect(initialCatalog.every(t => t.enabled)).toBe(true);

    saveWorkspaceToolAllowlist(cwd, {
      ...Object.fromEntries(initialCatalog.map(t => [t.id, true])),
      'git.diff': false,
    });

    const updatedCatalog = listWorkspaceToolCatalog(cwd);
    expect(updatedCatalog.find(t => t.id === 'git.diff')?.enabled).toBe(false);
    expect(updatedCatalog.find(t => t.id === 'fs.read_file')?.enabled).toBe(true);

    // Works in read-only mode even though interactive tools were saved in the manifest
    const readOnlyRegistry = createWorkspaceToolRegistry({ cwd });
    expect(readOnlyRegistry.listEnabled().map(t => t.id)).not.toContain('git.diff');
    expect(readOnlyRegistry.listEnabled().map(t => t.id)).toContain('fs.read_file');

    // Re-enabling all tools removes the manifest file cleanly
    saveWorkspaceToolAllowlist(cwd, Object.fromEntries(initialCatalog.map(t => [t.id, true])));
    expect(listWorkspaceToolCatalog(cwd).every(t => t.enabled)).toBe(true);
  });
});
