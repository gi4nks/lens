import { constants } from 'node:fs';
import { open, realpath } from 'node:fs/promises';
import path from 'node:path';
import { z } from 'zod';
import { AgentToolRegistry, type AgentTool } from './ToolRegistry.js';

const MAX_MANIFEST_BYTES = 64 * 1024;
const ROOT_FILES = [
  'package.json', 'pnpm-lock.yaml', 'yarn.lock', 'bun.lock', 'bun.lockb', 'package-lock.json',
  'tsconfig.json', 'Cargo.toml', 'go.mod', 'pyproject.toml', 'Makefile', 'README.md',
] as const;
const SAFE_SCRIPT_NAME = /^[a-zA-Z0-9:_-]{1,64}$/;

interface ProjectSnapshot {
  projectName: string | null;
  projectTypes: string[];
  manifests: string[];
  packageManager: string | null;
  scripts: string[];
  technologies: string[];
  packageJson: Record<string, unknown> | null;
}

async function inspectRoot(cwd: string): Promise<ProjectSnapshot> {
  const root = await realpath(cwd);
  const contents = new Map<string, string>();
  for (const name of ROOT_FILES) {
    try {
      const file = path.join(root, name);
      const handle = await open(file, constants.O_RDONLY | constants.O_NOFOLLOW);
      try {
        const info = await handle.stat();
        if (!info.isFile() || info.size > MAX_MANIFEST_BYTES) continue;
        const bytes = await handle.readFile();
        if (bytes.includes(0)) continue;
        contents.set(name, new TextDecoder('utf-8', { fatal: true }).decode(bytes));
      } finally { await handle.close(); }
    } catch { /* Missing, unreadable, oversized, or non-UTF-8 root files are omitted. */ }
  }

  let pkg: Record<string, unknown> | null = null;
  try {
    const parsed: unknown = JSON.parse(contents.get('package.json') ?? '');
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) pkg = parsed as Record<string, unknown>;
  } catch { /* A malformed package manifest is not trusted or surfaced verbatim. */ }

  const scriptsRecord = pkg?.scripts && typeof pkg.scripts === 'object' && !Array.isArray(pkg.scripts)
    ? pkg.scripts as Record<string, unknown>
    : {};
  const scripts = Object.keys(scriptsRecord).filter(name => SAFE_SCRIPT_NAME.test(name)).sort().slice(0, 50);
  const dependencies = {
    ...(pkg?.dependencies && typeof pkg.dependencies === 'object' ? pkg.dependencies as Record<string, unknown> : {}),
    ...(pkg?.devDependencies && typeof pkg.devDependencies === 'object' ? pkg.devDependencies as Record<string, unknown> : {}),
  };
  const technologies = [
    ['next', 'Next.js'], ['react', 'React'], ['vue', 'Vue'], ['svelte', 'Svelte'],
    ['vitest', 'Vitest'], ['jest', 'Jest'], ['typescript', 'TypeScript'], ['@tauri-apps/api', 'Tauri'],
  ].filter(([dependency]) => dependency in dependencies).map(([, label]) => label);
  const packageManagerField = typeof pkg?.packageManager === 'string' ? pkg.packageManager.split('@')[0] : '';
  const packageManager = ['npm', 'pnpm', 'yarn', 'bun'].includes(packageManagerField)
    ? packageManagerField
    : contents.has('pnpm-lock.yaml') ? 'pnpm'
      : contents.has('yarn.lock') ? 'yarn'
        : contents.has('bun.lock') || contents.has('bun.lockb') ? 'bun'
          : contents.has('package-lock.json') || contents.has('package.json') ? 'npm' : null;
  const projectTypes = [
    contents.has('package.json') && 'node',
    contents.has('tsconfig.json') && 'typescript',
    contents.has('Cargo.toml') && 'rust',
    contents.has('go.mod') && 'go',
    contents.has('pyproject.toml') && 'python',
    contents.has('Makefile') && 'make',
  ].filter((value): value is string => Boolean(value));

  return {
    projectName: typeof pkg?.name === 'string' && pkg.name.length <= 256 ? pkg.name : null,
    projectTypes,
    manifests: [...contents.keys()].filter(name => name !== 'README.md').sort(),
    packageManager,
    scripts,
    technologies: [...new Set(technologies)].sort(),
    packageJson: pkg,
  };
}

const projectInspectTool: AgentTool<Record<string, never>, Omit<ProjectSnapshot, 'packageJson'>> = {
  id: 'project.inspect', version: 1,
  description: 'Inspect known root project manifests and report project types, package manager, technology hints, and script names. Never returns script bodies, environment values, or arbitrary file contents.',
  inputSchema: z.object({}).strict(),
  outputSchema: z.object({
    projectName: z.string().nullable(),
    projectTypes: z.array(z.string()),
    manifests: z.array(z.string()),
    packageManager: z.string().nullable(),
    scripts: z.array(z.string()),
    technologies: z.array(z.string()),
  }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: 5 * 1024 },
  async execute(_input, context) {
    const snapshot = await inspectRoot(context.cwd);
    return {
      projectName: snapshot.projectName,
      projectTypes: snapshot.projectTypes,
      manifests: snapshot.manifests,
      packageManager: snapshot.packageManager,
      scripts: snapshot.scripts,
      technologies: snapshot.technologies,
    };
  },
};

const testDiscoverTool: AgentTool<Record<string, never>, { candidates: Array<{ command: string; source: string }>; otherScripts: string[] }> = {
  id: 'test.discover', version: 1,
  description: 'Discover test commands that the current approved test.run tool can execute. Reports package script names only; never runs or returns package script bodies.',
  inputSchema: z.object({}).strict(),
  outputSchema: z.object({
    candidates: z.array(z.object({ command: z.enum(['npm test', 'cargo test', 'go test ./...']), source: z.string() }).strict()),
    otherScripts: z.array(z.string()),
  }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 5000, maxOutputBytes: 3 * 1024 },
  async execute(_input, context) {
    const snapshot = await inspectRoot(context.cwd);
    const candidates: Array<{ command: 'npm test' | 'cargo test' | 'go test ./...'; source: string }> = [];
    const scripts = snapshot.packageJson?.scripts && typeof snapshot.packageJson.scripts === 'object' && !Array.isArray(snapshot.packageJson.scripts)
      ? snapshot.packageJson.scripts as Record<string, unknown>
      : {};
    if (typeof scripts.test === 'string') candidates.push({ command: 'npm test', source: 'package.json#scripts.test' });
    if (snapshot.manifests.includes('Cargo.toml')) candidates.push({ command: 'cargo test', source: 'Cargo.toml' });
    if (snapshot.manifests.includes('go.mod')) candidates.push({ command: 'go test ./...', source: 'go.mod' });
    const otherScripts = Object.keys(scripts).filter(name => name !== 'test' && SAFE_SCRIPT_NAME.test(name)).sort().slice(0, 40);
    return { candidates, otherScripts };
  },
};

export function registerProjectTools(registry: AgentToolRegistry): void {
  registry.register(projectInspectTool).register(testDiscoverTool);
}
