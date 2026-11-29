import { registerSapiensTools } from '../sapiens/tools.js';
import { lstat, readFile, readdir, realpath, rename, unlink, writeFile } from 'node:fs/promises';
import { existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import path from 'node:path';
import { z } from 'zod';
import { redactHistoryText } from '../history/redaction.js';
import { AgentToolRegistry, type AgentTool, type ToolExecutionContext } from './ToolRegistry.js';
import { registerProjectTools } from './projectTools.js';
import { registerSSHTools } from './sshTools.js';

const MAX_FILE_BYTES = 24 * 1024;
const MAX_RESULTS = 40;
const MAX_GIT_OUTPUT_BYTES = 3 * 1024;
const EXCLUDED = new Set(['.git', 'node_modules', 'dist', 'build', '.next', '.env', '.ssh', '.aws']);
const blockedName = /^(?:\.env(?:\..*)?|\.npmrc|\.netrc|.*\.(?:pem|key|p12|pfx)|id_(?:rsa|ed25519)|credentials(?:\..*)?|secrets?(?:\..*)?)$/i;
const isExcludedName = (name: string) => EXCLUDED.has(name) || blockedName.test(name) || /^\.lens-patch-.*\.tmp$/.test(name);

async function resolveWorkspacePath(inputPath: string, context: ToolExecutionContext): Promise<string> {
  if (path.isAbsolute(inputPath)) throw new Error('Only workspace-relative paths are allowed');
  const root = await realpath(context.cwd);
  const candidate = path.resolve(root, inputPath);
  if (candidate !== root && !candidate.startsWith(`${root}${path.sep}`)) throw new Error('Path is outside the workspace');
  const actual = await realpath(candidate);
  if (actual !== root && !actual.startsWith(`${root}${path.sep}`)) throw new Error('Symlink resolves outside the workspace');
  const relative = path.relative(root, actual);
  if (relative.split(path.sep).some(isExcludedName)) throw new Error('Path is excluded as private or generated data');
  return actual;
}

async function workspaceRoot(context: ToolExecutionContext): Promise<string> { return realpath(context.cwd); }

interface GitInspectionResult { exitCode: number | null; output: string; truncated: boolean; timedOut: boolean; cancelled: boolean }

const gitStatusTool: AgentTool<Record<string, never>, GitInspectionResult> = {
  id: 'git.status', version: 1,
  description: 'Inspect the current workspace Git branch and changed/untracked paths. This read-only tool uses fixed arguments and does not read file contents.',
  inputSchema: z.object({}).strict(),
  outputSchema: z.object({ exitCode: z.number().int().nullable(), output: z.string(), truncated: z.boolean(), timedOut: z.boolean(), cancelled: z.boolean() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: 5 * 1024 },
  async execute(_input, context) {
    await workspaceRoot(context);
    return runGitInspection(['status', '--short', '--branch', '--untracked-files=normal', '--', '.'], context.cwd, context.signal);
  },
};

const gitDiffTool: AgentTool<Record<string, never>, GitInspectionResult> = {
  id: 'git.diff', version: 1,
  description: 'Inspect tracked staged and unstaged changes against HEAD in the current workspace. Read-only; external diff drivers and text conversion are disabled, output is bounded and redacted.',
  inputSchema: z.object({}).strict(),
  outputSchema: z.object({ exitCode: z.number().int().nullable(), output: z.string(), truncated: z.boolean(), timedOut: z.boolean(), cancelled: z.boolean() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: 5 * 1024 },
  async execute(_input, context) {
    await workspaceRoot(context);
    return runGitInspection(['diff', '--no-ext-diff', '--no-textconv', '--no-color', '--no-renames', 'HEAD', '--', '.'], context.cwd, context.signal);
  },
};

const gitLogTool: AgentTool<{ limit?: number }, GitInspectionResult> = {
  id: 'git.log', version: 1,
  description: 'List a bounded number of recent commits in the current workspace using fixed read-only Git arguments.',
  inputSchema: z.object({ limit: z.number().int().min(1).max(20).default(10) }).strict(),
  outputSchema: z.object({ exitCode: z.number().int().nullable(), output: z.string(), truncated: z.boolean(), timedOut: z.boolean(), cancelled: z.boolean() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: MAX_GIT_OUTPUT_BYTES },
  async execute(input, context) {
    await workspaceRoot(context);
    return runGitInspection(['log', '-n', String(input.limit ?? 10), '--date=short', '--format=%h%x09%ad%x09%s', '--', '.'], context.cwd, context.signal);
  },
};

const gitShowTool: AgentTool<{ commit: string }, GitInspectionResult> = {
  id: 'git.show', version: 1,
  description: 'Inspect one commit by hexadecimal object ID, returning a bounded, redacted patch and summary with external diff helpers disabled.',
  inputSchema: z.object({ commit: z.string().regex(/^[a-f0-9]{7,40}$/i) }).strict(),
  outputSchema: z.object({ exitCode: z.number().int().nullable(), output: z.string(), truncated: z.boolean(), timedOut: z.boolean(), cancelled: z.boolean() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: MAX_GIT_OUTPUT_BYTES },
  async execute(input, context) {
    await workspaceRoot(context);
    return runGitInspection(['show', '--no-ext-diff', '--no-textconv', '--no-renames', '--format=fuller', '--stat', '--patch', input.commit], context.cwd, context.signal);
  },
};

function runGitInspection(args: string[], cwd: string, signal?: AbortSignal): Promise<GitInspectionResult> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return resolve({ exitCode: null, output: '', truncated: false, timedOut: false, cancelled: true });
    const env: NodeJS.ProcessEnv = {
      ...process.env,
      GIT_CONFIG_NOSYSTEM: '1',
      GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
      GIT_CONFIG_COUNT: '0',
      GIT_OPTIONAL_LOCKS: '0',
      GIT_TERMINAL_PROMPT: '0',
      GIT_PAGER: 'cat',
      PAGER: 'cat',
    };
    for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE', 'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'GIT_CONFIG_PARAMETERS', 'GIT_EXTERNAL_DIFF', 'GIT_DIFF_OPTS']) delete env[key];
    const child = spawn('git', ['--no-pager', '-c', 'core.fsmonitor=false', '-c', 'core.pager=cat', ...args], {
      cwd, env, shell: false, detached: process.platform !== 'win32', stdio: ['ignore', 'pipe', 'pipe'],
    });
    const chunks: Buffer[] = [];
    let storedBytes = 0;
    let truncated = false;
    let timedOut = false;
    let settled = false;
    let forceKillTimer: ReturnType<typeof setTimeout> | undefined;
    const stop = (killSignal: NodeJS.Signals) => {
      try {
        if (process.platform !== 'win32' && child.pid) process.kill(-child.pid, killSignal);
        else child.kill(killSignal);
      } catch { /* The process may have exited between the check and signal. */ }
      if (killSignal === 'SIGTERM' && !forceKillTimer) {
        forceKillTimer = setTimeout(() => stop('SIGKILL'), 1000);
        forceKillTimer.unref?.();
      }
    };
    const append = (chunk: Buffer) => {
      const remaining = MAX_GIT_OUTPUT_BYTES - storedBytes;
      if (remaining > 0) {
        const accepted = chunk.subarray(0, remaining);
        chunks.push(accepted);
        storedBytes += accepted.length;
      }
      if (chunk.length > remaining) truncated = true;
    };
    child.stdout.on('data', append);
    child.stderr.on('data', append);
    const timer = setTimeout(() => { timedOut = true; stop('SIGTERM'); }, 5000);
    timer.unref?.();
    const abort = () => stop('SIGTERM');
    signal?.addEventListener('abort', abort, { once: true });
    child.once('error', error => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (forceKillTimer) clearTimeout(forceKillTimer);
      signal?.removeEventListener('abort', abort);
      reject(error);
    });
    child.once('close', (exitCode, childSignal) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (forceKillTimer) clearTimeout(forceKillTimer);
      signal?.removeEventListener('abort', abort);
      const raw = Buffer.concat(chunks).toString('utf8');
      const redacted = args[0] === 'diff' || args[0] === 'show' ? redactGitDiff(raw) : redactHistoryText(raw);
      const { text: output, truncated: redactionTruncated } = truncateUtf8(redacted, MAX_GIT_OUTPUT_BYTES);
      truncated ||= redactionTruncated;
      resolve({ exitCode, output, truncated, timedOut, cancelled: signal?.aborted === true || childSignal === 'SIGTERM' && !timedOut });
    });
  });
}

function redactGitDiff(diff: string): string {
  return diff.split('\n').map(line => {
    if (line.startsWith('+++ ') || line.startsWith('--- ')) return line;
    let prefix = '';
    let content = line;
    while (content.startsWith('+') || content.startsWith('-')) {
      prefix += content[0];
      content = content.slice(1);
    }
    return `${prefix}${redactHistoryText(content)}`;
  }).join('\n');
}

function truncateUtf8(value: string, maxBytes: number): { text: string; truncated: boolean } {
  let text = '';
  let bytes = 0;
  for (const character of value) {
    const size = Buffer.byteLength(character);
    if (bytes + size > maxBytes) return { text, truncated: true };
    text += character;
    bytes += size;
  }
  return { text, truncated: false };
}

const readFileTool: AgentTool<{ path: string; startLine?: number; endLine?: number }, { path: string; startLine: number; endLine: number; totalLines: number; sha256: string; content: string }> = {
  id: 'fs.read_file', version: 1,
  description: 'Read a small UTF-8 text file from the workspace, optionally selecting a line range.',
  inputSchema: z.object({ path: z.string().min(1).max(1024), startLine: z.number().int().min(1).optional(), endLine: z.number().int().min(1).optional() }).strict(),
  outputSchema: z.object({ path: z.string(), startLine: z.number(), endLine: z.number(), totalLines: z.number(), sha256: z.string(), content: z.string() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 3000, maxOutputBytes: 32 * 1024 },
  async execute(input, context) {
    const file = await resolveWorkspacePath(input.path, context);
    const info = await lstat(file);
    if (!info.isFile() || info.size > MAX_FILE_BYTES) throw new Error(`File must be regular text no larger than ${MAX_FILE_BYTES} bytes`);
    const buffer = await readFile(file);
    if (buffer.includes(0)) throw new Error('Binary files cannot be read');
    const text = new TextDecoder('utf-8', { fatal: true }).decode(buffer);
    const lines = text.split(/\r?\n/);
    const start = Math.min(input.startLine ?? 1, Math.max(1, lines.length));
    const end = Math.min(input.endLine ?? lines.length, lines.length);
    if (end < start) throw new Error('endLine must be greater than or equal to startLine');
    return { path: path.relative(await workspaceRoot(context), file), startLine: start, endLine: end, totalLines: lines.length, sha256: createHash('sha256').update(buffer).digest('hex'), content: lines.slice(start - 1, end).map((line, i) => `${start + i}: ${line}`).join('\n') };
  },
};

const readManyEntrySchema = z.discriminatedUnion('ok', [
  z.object({ ok: z.literal(true), path: z.string(), startLine: z.number(), endLine: z.number(), totalLines: z.number(), sha256: z.string(), content: z.string(), truncated: z.boolean() }).strict(),
  z.object({ ok: z.literal(false), path: z.string(), error: z.string() }).strict(),
]);
type ReadManyEntry = z.infer<typeof readManyEntrySchema>;
const READ_MANY_OUTPUT_BYTES = 4 * 1024;
const readManyTool: AgentTool<{ files: Array<{ path: string; startLine?: number; endLine?: number }> }, { files: ReadManyEntry[]; truncated: boolean }> = {
  id: 'fs.read_many', version: 1,
  description: 'Read up to four small workspace text files or line ranges in one bounded call. Each result includes its relative path and line numbers; individual read failures do not discard other results.',
  inputSchema: z.object({ files: z.array(z.object({ path: z.string().min(1).max(128), startLine: z.number().int().min(1).optional(), endLine: z.number().int().min(1).optional() }).strict()).min(1).max(4) }).strict(),
  outputSchema: z.object({ files: z.array(readManyEntrySchema).max(4), truncated: z.boolean() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 10_000, maxOutputBytes: READ_MANY_OUTPUT_BYTES },
  async execute(input, context) {
    const files: ReadManyEntry[] = [];
    for (const request of input.files) {
      try {
        const result = await readFileTool.execute(request, context);
        files.push({ ok: true, ...result, truncated: false });
      } catch (error) {
        files.push({ ok: false, path: request.path, error: safeReadError(error) });
      }
    }
    const successes = files.filter((entry): entry is Extract<ReadManyEntry, { ok: true }> => entry.ok);
    const base = files.map(entry => entry.ok ? { ...entry, content: '', truncated: true } : entry);
    const baseBytes = Buffer.byteLength(JSON.stringify({ files: base, truncated: true }));
    const perFileBudget = successes.length === 0 ? 0 : Math.max(0, Math.floor((READ_MANY_OUTPUT_BYTES - baseBytes - 128) / successes.length));
    let truncated = false;
    const bounded = files.map(entry => {
      if (!entry.ok) return entry;
      const content = truncateUtf8(entry.content, perFileBudget);
      truncated ||= content.truncated;
      return { ...entry, content: content.text, truncated: content.truncated };
    });
    return { files: bounded, truncated };
  },
};

function safeReadError(error: unknown): string {
  const message = error instanceof Error ? error.message : '';
  if (/outside the workspace|absolute|traversal/i.test(message)) return 'Path is outside the workspace.';
  if (/symlink/i.test(message)) return 'Symlink paths are not readable.';
  if (/excluded|private|generated/i.test(message)) return 'Path is excluded as private or generated data.';
  if (/binary|utf-8|UTF-8/i.test(message)) return 'File is not readable UTF-8 text.';
  if (/no larger than|oversized/i.test(message)) return 'File exceeds the read size limit.';
  if (/endLine/i.test(message)) return 'Requested line range is invalid.';
  return 'File could not be read in the workspace.';
}

const listFilesTool: AgentTool<{ path?: string; maxResults?: number }, { files: string[] }> = {
  id: 'fs.list_files', version: 1,
  description: 'List workspace files recursively, excluding private and generated directories.',
  inputSchema: z.object({ path: z.string().default('.'), maxResults: z.number().int().min(1).max(MAX_RESULTS).default(MAX_RESULTS) }).strict(),
  outputSchema: z.object({ files: z.array(z.string()) }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: 24 * 1024 },
  async execute(input, context) {
    const root = await workspaceRoot(context);
    const start = await resolveWorkspacePath(input.path ?? '.', context);
    const maxResults = input.maxResults ?? MAX_RESULTS;
    const result: string[] = [];
    const visit = async (dir: string): Promise<void> => {
      if (result.length >= maxResults || context.signal?.aborted) return;
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        if (isExcludedName(entry.name)) continue;
        const full = path.join(dir, entry.name);
        if (entry.isSymbolicLink()) continue;
        if (entry.isDirectory()) await visit(full);
        else if (entry.isFile()) result.push(path.relative(root, full));
        if (result.length >= maxResults) break;
      }
    };
    await visit(start);
    return { files: result };
  },
};

const searchTextTool: AgentTool<{ query: string; path?: string; maxResults?: number }, { matches: Array<{ path: string; line: number; text: string }> }> = {
  id: 'fs.search_text', version: 1,
  description: 'Search literal text in workspace text files and return bounded matching lines.',
  inputSchema: z.object({ query: z.string().min(1).max(256), path: z.string().default('.'), maxResults: z.number().int().min(1).max(MAX_RESULTS).default(MAX_RESULTS) }).strict(),
  outputSchema: z.object({ matches: z.array(z.object({ path: z.string(), line: z.number(), text: z.string() }).strict()) }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 8000, maxOutputBytes: 24 * 1024 },
  async execute(input, context) {
    const root = await workspaceRoot(context);
    const base = await resolveWorkspacePath(input.path ?? '.', context);
    const maxResults = input.maxResults ?? MAX_RESULTS;
    const matches: Array<{ path: string; line: number; text: string }> = [];
    const visit = async (dir: string): Promise<void> => {
      if (matches.length >= maxResults || context.signal?.aborted) return;
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        if (isExcludedName(entry.name) || entry.isSymbolicLink()) continue;
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) await visit(full);
        else if (entry.isFile()) {
          try {
            const info = await lstat(full);
            if (info.size > MAX_FILE_BYTES) continue;
            const content = await readFile(full);
            if (content.includes(0)) continue;
            const lines = new TextDecoder('utf-8', { fatal: true }).decode(content).split(/\r?\n/);
            lines.forEach((text, index) => {
              if (matches.length < maxResults && text.toLocaleLowerCase().includes(input.query.toLocaleLowerCase())) matches.push({ path: path.relative(root, full), line: index + 1, text: text.slice(0, 500) });
            });
          } catch { /* Ignore unreadable and non-UTF-8 files. */ }
        }
        if (matches.length >= maxResults) break;
      }
    };
    await visit(base);
    return { matches };
  },
};

interface ApplyPatchInput { path: string; expectedHash: string; patch: string }
interface ApplyPatchResult { path: string; sha256: string; changed: boolean }

const applyPatchTool: AgentTool<ApplyPatchInput, ApplyPatchResult> = {
  id: 'fs.apply_patch', version: 1,
  description: 'Apply a unified diff to one workspace text file after showing the exact patch and receiving explicit approval. First read the file and pass its sha256.',
  inputSchema: z.object({ path: z.string().min(1).max(1024), expectedHash: z.string().regex(/^[a-f0-9]{64}$/), patch: z.string().min(1).max(16 * 1024) }).strict(),
  outputSchema: z.object({ path: z.string(), sha256: z.string(), changed: z.boolean() }).strict(),
  effect: 'workspace-write', approval: 'always', limits: { timeoutMs: 10_000, maxOutputBytes: 18 * 1024 },
  async approvalPreview(input, context) {
    const prepared = await preparePatch(input, context);
    return {
      summary: `Apply the proposed patch to ${input.path}`,
      preview: prepared.candidate === prepared.source ? '[No file changes in this patch.]' : prepared.preview,
      requiresApproval: prepared.candidate !== prepared.source,
    };
  },
  async execute(input, context) {
    const prepared = await preparePatch(input, context);
    if (prepared.candidate === prepared.source) return { path: input.path, sha256: prepared.currentHash, changed: false };
    if (!context.approvalGranted) throw new Error('Workspace writes require explicit approval in Lens.');
    if (context.signal?.aborted) throw new Error('Patch cancelled before write.');
    const latest = await readFile(prepared.file);
    const latestHash = createHash('sha256').update(latest).digest('hex');
    if (latestHash !== input.expectedHash) throw new Error('Patch target changed while waiting for approval; no changes were written.');
    const temp = path.join(path.dirname(prepared.file), `.lens-patch-${randomUUID()}.tmp`);
    try {
      await writeFile(temp, prepared.candidate, { mode: prepared.info.mode & 0o777 });
      if (context.signal?.aborted) throw new Error('Patch cancelled before write.');
      await rename(temp, prepared.file);
    } catch (error) {
      await unlink(temp).catch(() => undefined);
      throw error;
    }
    const nextHash = createHash('sha256').update(prepared.candidate).digest('hex');
    return { path: input.path, sha256: nextHash, changed: true };
  },
};

const TEST_COMMANDS = ['npm test', 'cargo test', 'go test ./...'] as const;
type TestCommand = typeof TEST_COMMANDS[number];
interface TestRunInput { command: TestCommand }
interface TestRunResult { command: TestCommand; exitCode: number | null; signal: string | null; timedOut: boolean; output: string }
const testRunTool: AgentTool<TestRunInput, TestRunResult> = {
  id: 'test.run', version: 1,
  description: 'Run a recognized project test command in the workspace after showing it and receiving explicit approval. Supported commands are npm test, cargo test, and go test ./... when their project manifests exist.',
  inputSchema: z.object({ command: z.enum(TEST_COMMANDS) }).strict(),
  outputSchema: z.object({ command: z.enum(TEST_COMMANDS), exitCode: z.number().int().nullable(), signal: z.string().nullable(), timedOut: z.boolean(), output: z.string() }).strict(),
  effect: 'workspace-write', approval: 'always', limits: { timeoutMs: 10 * 60_000, maxOutputBytes: 12 * 1024 },
  async approvalPreview(input, context) {
    const invocation = await resolveTestInvocation(input.command, context);
    return {
      summary: `Run ${input.command} in ${path.resolve(context.cwd)}`,
      preview: `Executable: ${invocation.file}\nArguments: ${invocation.args.join(' ')}\nWorking directory: ${path.resolve(context.cwd)}\nThe test process may modify files in this workspace.`,
    };
  },
  async execute(input, context) {
    if (!context.approvalGranted) throw new Error('Running project tests requires explicit approval in Lens.');
    const invocation = await resolveTestInvocation(input.command, context);
    const result = await runTestProcess(invocation.file, invocation.args, context.cwd, context.signal);
    return { command: input.command, ...result };
  },
};

async function resolveTestInvocation(command: TestCommand, context: ToolExecutionContext): Promise<{ file: string; args: string[] }> {
  if (command === 'npm test') {
    try {
      const manifest = JSON.parse(await readFile(path.join(context.cwd, 'package.json'), 'utf8')) as { scripts?: Record<string, unknown> };
      if (typeof manifest.scripts?.test === 'string') return { file: 'npm', args: ['test'] };
    } catch { /* Missing or invalid manifest is reported below. */ }
  }
  if (command === 'cargo test' && await lstat(path.join(context.cwd, 'Cargo.toml')).then(() => true, () => false)) return { file: 'cargo', args: ['test'] };
  if (command === 'go test ./...' && await lstat(path.join(context.cwd, 'go.mod')).then(() => true, () => false)) return { file: 'go', args: ['test', './...'] };
  throw new Error(`${command} is unavailable: the workspace has no matching test manifest/script.`);
}

function runTestProcess(file: string, args: string[], cwd: string, signal?: AbortSignal): Promise<Omit<TestRunResult, 'command'>> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(new Error('Test run cancelled before start.'));
    const child = spawn(file, args, { cwd, shell: false, detached: process.platform !== 'win32', stdio: ['ignore', 'pipe', 'pipe'] });
    const chunks: Buffer[] = [];
    let storedBytes = 0;
    let timedOut = false;
    let settled = false;
    let forceKillTimer: ReturnType<typeof setTimeout> | undefined;
    const stop = (killSignal: NodeJS.Signals) => {
      try {
        if (process.platform !== 'win32' && child.pid) process.kill(-child.pid, killSignal);
        else child.kill(killSignal);
      } catch { /* The process may have exited between the check and signal. */ }
      if (killSignal === 'SIGTERM' && !forceKillTimer) {
        forceKillTimer = setTimeout(() => stop('SIGKILL'), 2000);
        forceKillTimer.unref?.();
      }
    };
    const append = (chunk: Buffer) => {
      const remaining = 11 * 1024 - storedBytes;
      if (remaining > 0) {
        const accepted = chunk.subarray(0, remaining);
        chunks.push(accepted);
        storedBytes += accepted.length;
      }
    };
    child.stdout.on('data', append);
    child.stderr.on('data', append);
    const timer = setTimeout(() => { timedOut = true; stop('SIGTERM'); }, 10 * 60_000);
    timer.unref?.();
    const abort = () => stop('SIGTERM');
    signal?.addEventListener('abort', abort, { once: true });
    child.once('error', error => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (forceKillTimer) clearTimeout(forceKillTimer);
      signal?.removeEventListener('abort', abort);
      reject(error);
    });
    child.once('close', (exitCode, childSignal) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (forceKillTimer) clearTimeout(forceKillTimer);
      signal?.removeEventListener('abort', abort);
      const output = Buffer.concat(chunks).toString('utf8');
      const clipped = storedBytes >= 11 * 1024 ? `${output}\n[output truncated at 11 KiB]` : output;
      resolve({ exitCode, signal: childSignal, timedOut, output: redactHistoryText(clipped) });
    });
  });
}

async function preparePatch(input: ApplyPatchInput, context: ToolExecutionContext) {
  const root = await workspaceRoot(context);
  const requestedPath = path.resolve(root, input.path);
  const relative = path.relative(root, requestedPath);
  if (relative.startsWith('..') || path.isAbsolute(relative)) throw new Error('Path is outside the workspace');
  let cursor = root;
  for (const segment of relative.split(path.sep)) {
    if (!segment || segment === '.') continue;
    cursor = path.join(cursor, segment);
    if ((await lstat(cursor)).isSymbolicLink()) throw new Error('Patch targets cannot be symlinks.');
  }
  const file = await resolveWorkspacePath(input.path, context);
  const info = await lstat(file);
  if (!info.isFile() || info.size > MAX_FILE_BYTES) throw new Error(`Patch target must be a regular text file no larger than ${MAX_FILE_BYTES} bytes`);
  const original = await readFile(file);
  if (original.includes(0)) throw new Error('Binary files cannot be patched');
  const currentHash = createHash('sha256').update(original).digest('hex');
  if (currentHash !== input.expectedHash) throw new Error(context.approvalGranted
    ? 'Patch target changed while waiting for approval; no changes were written.'
    : 'Patch target changed since it was read; read it again before proposing a patch.');
  const source = new TextDecoder('utf-8', { fatal: true }).decode(original);
  const candidate = applyUnifiedDiff(source, input.path, input.patch);
  return { file, info, currentHash, source, candidate, preview: input.patch };
}

function applyUnifiedDiff(source: string, target: string, patch: string): string {
  const patchLines = patch.replace(/\r\n/g, '\n').split('\n');
  if (!patchLines[0]?.startsWith('--- ') || !patchLines[1]?.startsWith('+++ ')) throw new Error('Patch must use a unified diff with --- and +++ headers.');
  const oldPath = patchLines[0].slice(4).replace(/^[ab]\//, '');
  const newPath = patchLines[1].slice(4).replace(/^[ab]\//, '');
  if (oldPath !== target || newPath !== target || oldPath.includes('..') || newPath.includes('..')) throw new Error('Patch headers must target only the requested workspace-relative path.');
  const originalLines = source.replace(/\r\n/g, '\n').split('\n');
  const result: string[] = [];
  let sourceIndex = 0;
  let index = 2;
  let hunkCount = 0;
  while (index < patchLines.length) {
    const header = patchLines[index]!;
    const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(header);
    if (!match) { if (header === '' && index === patchLines.length - 1) break; throw new Error('Patch contains an invalid unified-diff hunk.'); }
    const oldStartNumber = Number(match[1]);
    const oldCount = Number(match[2] ?? 1);
    const oldStart = oldCount === 0 ? oldStartNumber : oldStartNumber - 1;
    const newCount = Number(match[4] ?? 1);
    if (oldStart < sourceIndex || oldStart > originalLines.length) throw new Error('Patch hunk is out of order or outside the file.');
    result.push(...originalLines.slice(sourceIndex, oldStart));
    sourceIndex = oldStart;
    index++;
    let consumed = 0;
    let produced = 0;
    while (index < patchLines.length && !patchLines[index]!.startsWith('@@ ')) {
      const line = patchLines[index]!;
      if (line === '' && index === patchLines.length - 1) break;
      if (line.startsWith('--- ') && index + 1 < patchLines.length && patchLines[index + 1]!.startsWith('+++ ')) break;
      if (line.startsWith(' ')) {
        if (originalLines[sourceIndex] !== line.slice(1)) throw new Error(`Patch context mismatch at line ${sourceIndex + 1}.`);
        result.push(line.slice(1)); sourceIndex++; consumed++; produced++;
      } else if (line.startsWith('-')) {
        if (originalLines[sourceIndex] !== line.slice(1)) throw new Error(`Patch removal mismatch at line ${sourceIndex + 1}.`);
        sourceIndex++; consumed++;
      } else if (line.startsWith('+')) { result.push(line.slice(1)); produced++; }
      else if (line.startsWith('\\')) { /* no-newline marker */ }
      else throw new Error('Patch contains an invalid hunk line.');
      index++;
    }
    if (consumed !== oldCount || produced !== newCount) throw new Error('Patch hunk line counts do not match its header.');
    hunkCount++;
  }
  if (hunkCount === 0) throw new Error('Patch does not contain any hunks.');
  result.push(...originalLines.slice(sourceIndex));
  return result.join('\n');
}

export function createWorkspaceToolRegistry(options: { includeSapiens?: boolean; includeWorkspaceWrite?: boolean; includeTestRunner?: boolean; includeRemoteAccess?: boolean; cwd?: string; sshConfigPath?: string; sshExecutable?: string } = {}): AgentToolRegistry {
  const registry = new AgentToolRegistry().register(readFileTool).register(readManyTool).register(listFilesTool).register(searchTextTool)
    .register(gitStatusTool).register(gitDiffTool).register(gitLogTool).register(gitShowTool);
  registerProjectTools(registry);
  if (options.includeSapiens) registerSapiensTools(registry);
  registerSSHTools(registry, { includeRemoteAccess: options.includeRemoteAccess, configPath: options.sshConfigPath, executable: options.sshExecutable });
  if (options.includeWorkspaceWrite) registry.register(applyPatchTool);
  if (options.includeTestRunner) registry.register(testRunTool);
  if (options.cwd) {
    const root = realpathSync(options.cwd);
    const directory = path.join(root, '.lens');
    const manifestPath = path.join(directory, 'agent-tools.json');
    try {
      if (lstatSync(directory).isSymbolicLink() || !lstatSync(directory).isDirectory()) throw new Error('Workspace agent manifest directory must be a real directory.');
      const info = lstatSync(manifestPath);
      if (info.isSymbolicLink() || !info.isFile()) throw new Error('Workspace agent manifest must be a regular file.');
      if (info.size > 16 * 1024) throw new Error('Workspace agent manifest exceeds 16 KiB.');
      const rawManifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as unknown;
      if (rawManifest && typeof rawManifest === 'object' && !Array.isArray(rawManifest) && Array.isArray((rawManifest as { tools?: unknown[] }).tools)) {
        const omittedInteractiveIds = new Set<string>();
        for (const id of ['sapiens.search', 'sapiens.documents']) {
          if (!registry.list().some(tool => tool.id === id)) omittedInteractiveIds.add(id);
        }
        if (!options.includeWorkspaceWrite) omittedInteractiveIds.add('fs.apply_patch');
        if (!options.includeTestRunner) omittedInteractiveIds.add('test.run');
        if (!options.includeRemoteAccess) omittedInteractiveIds.add('ssh.inspect_host');
        const filteredTools = ((rawManifest as { tools: Array<{ id?: unknown }> }).tools).filter(
          entry => !(entry && typeof entry === 'object' && typeof entry.id === 'string' && omittedInteractiveIds.has(entry.id)),
        );
        registry.applyManifest({ ...(rawManifest as Record<string, unknown>), tools: filteredTools });
      } else {
        registry.applyManifest(rawManifest);
      }
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error;
    }
  }
  return registry;
}

export interface CatalogToolMetadata {
  id: string;
  version: number;
  description: string;
  effect: 'read-only' | 'workspace-write' | 'external' | 'destructive';
  approval: 'never' | 'on-policy' | 'always';
  limits: { timeoutMs: number; maxOutputBytes: number };
  enabled: boolean;
}

export function listWorkspaceToolCatalog(cwd?: string): CatalogToolMetadata[] {
  let registry: AgentToolRegistry;
  try {
    registry = createWorkspaceToolRegistry({
      includeWorkspaceWrite: true,
      includeTestRunner: true,
      includeRemoteAccess: true,
      cwd,
    });
  } catch {
    registry = createWorkspaceToolRegistry({
      includeWorkspaceWrite: true,
      includeTestRunner: true,
      includeRemoteAccess: true,
    });
  }
  const enabledIds = new Set(registry.listEnabled().map(t => t.id));
  return registry.list().map(t => ({
    id: t.id,
    version: t.version,
    description: t.description,
    effect: t.effect,
    approval: t.approval,
    limits: t.limits,
    enabled: enabledIds.has(t.id),
  }));
}

export function saveWorkspaceToolAllowlist(cwd: string, enabledTools: Record<string, boolean>): void {
  const allTools = createWorkspaceToolRegistry({
    includeWorkspaceWrite: true,
    includeTestRunner: true,
    includeRemoteAccess: true,
  }).list();
  const root = realpathSync(cwd);
  const directory = path.join(root, '.lens');
  const manifestPath = path.join(directory, 'agent-tools.json');
  const allEnabled = allTools.every(tool => enabledTools[tool.id] !== false);
  if (allEnabled) {
    if (existsSync(manifestPath)) {
      rmSync(manifestPath, { force: true });
    }
    return;
  }
  if (!existsSync(directory)) {
    mkdirSync(directory, { recursive: true });
  }
  const manifest = {
    manifestVersion: 1,
    tools: allTools.map(tool => ({
      id: tool.id,
      version: tool.version,
      enabled: enabledTools[tool.id] !== false,
    })),
  };
  writeFileSync(manifestPath, JSON.stringify(manifest, null, 2), 'utf8');
}

export async function executeFileRead(input: { path: string }, cwd: string): Promise<Awaited<ReturnType<AgentTool<{ path: string }, unknown>['execute']>>> {
  return readFileTool.execute(input, { cwd } as ToolExecutionContext);
}
