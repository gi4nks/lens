import { constants } from 'node:fs';
import { open } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { homedir } from 'node:os';
import path from 'node:path';
import { z } from 'zod';
import { redactHistoryText } from '../history/redaction.js';
import { AgentToolRegistry, type AgentTool, type ToolExecutionContext } from './ToolRegistry.js';

const MAX_SSH_CONFIG_BYTES = 64 * 1024;
const MAX_SSH_OUTPUT_BYTES = 2500;
const HOST_ALIAS = /^[A-Za-z0-9][A-Za-z0-9._-]{0,62}$/;
const HOST_NAME = /^[A-Za-z0-9][A-Za-z0-9.:-]{0,252}$/;
const USER_NAME = /^[A-Za-z0-9._-]{1,64}$/;

export interface SSHHostProfile { alias: string; hostName: string; user: string | null; port: number }

interface SSHToolOptions {
  includeRemoteAccess?: boolean;
  configPath?: string;
  /** Injectable only for isolated process tests; production uses the system OpenSSH binary. */
  executable?: string;
}

const listHostsTool: AgentTool<Record<string, never>, { hosts: Array<{ alias: string; user: string | null; port: number }> }> = {
  id: 'ssh.list_hosts', version: 1,
  description: 'List explicit SSH aliases from ~/.ssh/config. Returns aliases, configured usernames, and ports only; it does not connect or reveal key paths or file contents.',
  inputSchema: z.object({}).strict(),
  outputSchema: z.object({ hosts: z.array(z.object({ alias: z.string(), user: z.string().nullable(), port: z.number().int() }).strict()).max(64) }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 3000, maxOutputBytes: 4 * 1024 },
  async execute(_input, context) {
    const configPath = (context as SSHContext).sshConfigPath ?? path.join(homedir(), '.ssh', 'config');
    const hosts = await readSSHHostProfiles(configPath);
    return { hosts: hosts.map(({ alias, user, port }) => ({ alias, user, port })) };
  },
};

interface SSHContext extends ToolExecutionContext { sshConfigPath?: string; sshExecutable?: string }
type SSHInspection = 'connectivity' | 'system' | 'storage';
const REMOTE_COMMANDS: Record<SSHInspection, string> = {
  connectivity: 'printf LENS_SSH_OK',
  system: 'hostname; uname -srm; uptime',
  storage: 'df -h',
};

const inspectHostTool: AgentTool<{ host: string; inspection: SSHInspection }, { host: string; inspection: SSHInspection; exitCode: number | null; output: string; truncated: boolean; timedOut: boolean; cancelled: boolean }> = {
  id: 'ssh.inspect_host', version: 1,
  description: 'Connect to one explicit SSH config alias and run a fixed read-only inspection (connectivity, system, or storage). Requires approval for the exact host and command. No arbitrary remote commands, forwarding, or file transfer.',
  inputSchema: z.object({ host: z.string().regex(HOST_ALIAS), inspection: z.enum(['connectivity', 'system', 'storage']) }).strict(),
  outputSchema: z.object({ host: z.string(), inspection: z.enum(['connectivity', 'system', 'storage']), exitCode: z.number().int().nullable(), output: z.string(), truncated: z.boolean(), timedOut: z.boolean(), cancelled: z.boolean() }).strict(),
  effect: 'external', approval: 'always', limits: { timeoutMs: 12_000, maxOutputBytes: MAX_SSH_OUTPUT_BYTES },
  async approvalPreview(input, context) {
    const profile = await findHostProfile(input.host, (context as SSHContext).sshConfigPath);
    return {
      summary: `SSH ${input.inspection} check on ${profile.alias}`,
      preview: formatSSHPreview(profile, input.inspection),
    };
  },
  async execute(input, rawContext) {
    const context = rawContext as SSHContext;
    if (!context.approvalGranted) throw new Error('Remote SSH access requires explicit approval in Lens.');
    const profile = await findHostProfile(input.host, context.sshConfigPath);
    const receipt = context.approvalReceipt;
    const summary = `SSH ${input.inspection} check on ${profile.alias}`;
    const preview = formatSSHPreview(profile, input.inspection);
    if (!receipt || receipt.toolId !== 'ssh.inspect_host'
      || JSON.stringify(receipt.input) !== JSON.stringify(input)
      || receipt.summary !== summary || receipt.preview !== preview) {
      throw new Error('SSH target configuration changed after approval; no remote connection was opened.');
    }
    const invocation = buildSSHInspectionInvocation(profile, input.inspection, context.sshExecutable);
    const result = await runSSHInspection(invocation, context.signal);
    return { host: profile.alias, inspection: input.inspection, ...result };
  },
};

export function registerSSHTools(registry: AgentToolRegistry, options: SSHToolOptions = {}): void {
  const configPath = options.configPath ?? path.join(homedir(), '.ssh', 'config');
  const sshExecutable = options.executable ?? '/usr/bin/ssh';
  registry.register({
    ...listHostsTool,
    async execute(input, context) { return listHostsTool.execute(input, { ...context, sshConfigPath: configPath } as SSHContext); },
  });
  if (options.includeRemoteAccess) registry.register({
    ...inspectHostTool,
    async approvalPreview(input, context) { return inspectHostTool.approvalPreview!(input, { ...context, sshConfigPath: configPath } as SSHContext); },
    async execute(input, context) { return inspectHostTool.execute(input, { ...context, sshConfigPath: configPath, sshExecutable } as SSHContext); },
  });
}

export async function readSSHHostProfiles(configPath = path.join(homedir(), '.ssh', 'config')): Promise<SSHHostProfile[]> {
  let source: string;
  try {
    const handle = await open(configPath, constants.O_RDONLY | constants.O_NOFOLLOW);
    try {
      const info = await handle.stat();
      if (!info.isFile() || info.size > MAX_SSH_CONFIG_BYTES) return [];
      source = new TextDecoder('utf-8', { fatal: true }).decode(await handle.readFile());
    } finally { await handle.close(); }
  } catch { return []; }
  return parseSSHHostProfiles(source);
}

export function parseSSHHostProfiles(source: string): SSHHostProfile[] {
  const blocks: Array<{ aliases: string[]; hostName?: string; user?: string; port?: number }> = [];
  let current: (typeof blocks)[number] | undefined;
  for (const rawLine of source.split(/\r?\n/)) {
    const line = rawLine.trim().replace(/\s+#.*$/, '');
    if (!line || line.startsWith('#')) continue;
    const [directive, ...values] = line.split(/\s+/);
    if (!directive || values.length === 0) continue;
    if (directive.toLowerCase() === 'host') {
      const aliases = values.filter(value => HOST_ALIAS.test(value));
      current = aliases.length ? { aliases } : undefined;
      if (current) blocks.push(current);
      continue;
    }
    if (!current) continue; // Ignore globals, Match, Include, ProxyCommand, and other directives.
    const value = values[0]!;
    switch (directive.toLowerCase()) {
      case 'hostname': if (!current.hostName && HOST_NAME.test(value)) current.hostName = value; break;
      case 'user': if (!current.user && USER_NAME.test(value)) current.user = value; break;
      case 'port': {
        const port = Number(value);
        if (!current.port && Number.isInteger(port) && port > 0 && port <= 65535) current.port = port;
        break;
      }
    }
  }
  const profiles = new Map<string, SSHHostProfile>();
  for (const block of blocks) {
    for (const alias of block.aliases) {
      if (!profiles.has(alias)) profiles.set(alias, {
        alias,
        hostName: block.hostName ?? alias,
        user: block.user ?? null,
        port: block.port ?? 22,
      });
    }
  }
  return [...profiles.values()].sort((a, b) => a.alias.localeCompare(b.alias)).slice(0, 64);
}

async function findHostProfile(alias: string, configPath?: string): Promise<SSHHostProfile> {
  const profile = (await readSSHHostProfiles(configPath)).find(host => host.alias === alias);
  if (!profile) throw new Error(`SSH alias is not present as an explicit host in the configured SSH file: ${alias}`);
  return profile;
}

function formatTarget(profile: SSHHostProfile): string {
  return `${profile.user ? `${profile.user}@` : ''}${profile.hostName}:${profile.port} (alias ${profile.alias})`;
}

function formatSSHPreview(profile: SSHHostProfile, inspection: SSHInspection): string {
  return `SSH target: ${formatTarget(profile)}\nRemote command: ${REMOTE_COMMANDS[inspection]}\nHost key checking: strict; batch authentication only\nForwarding and local commands: disabled\nThis opens an external SSH connection.`;
}

export function buildSSHInspectionInvocation(profile: SSHHostProfile, inspection: SSHInspection, executable = '/usr/bin/ssh'): { file: string; args: string[]; hostAlias: string; inspection: SSHInspection } {
  if (!HOST_ALIAS.test(profile.alias) || !HOST_NAME.test(profile.hostName)
    || (profile.user !== null && !USER_NAME.test(profile.user))
    || !Number.isInteger(profile.port) || profile.port < 1 || profile.port > 65535) {
    throw new Error('SSH profile contains an unsupported host, user, or port value.');
  }
  const args = [
    '-F', '/dev/null', '-T',
    '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=7', '-o', 'ConnectionAttempts=1',
    '-o', 'StrictHostKeyChecking=yes', '-o', `HostKeyAlias=${profile.alias}`, '-o', 'ClearAllForwardings=yes',
    '-o', 'PermitLocalCommand=no', '-o', 'RequestTTY=no',
    '-p', String(profile.port),
  ];
  if (profile.user) args.push('-l', profile.user);
  args.push('--', profile.hostName, REMOTE_COMMANDS[inspection]);
  return { file: executable, args, hostAlias: profile.alias, inspection };
}

interface SSHRunResult { exitCode: number | null; output: string; truncated: boolean; timedOut: boolean; cancelled: boolean }
function runSSHInspection(invocation: ReturnType<typeof buildSSHInspectionInvocation>, signal?: AbortSignal): Promise<SSHRunResult> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return resolve({ exitCode: null, output: '', truncated: false, timedOut: false, cancelled: true });
    const env: NodeJS.ProcessEnv = {
      PATH: process.env.PATH ?? '/usr/bin:/bin',
      HOME: homedir(),
      ...(process.env.SSH_AUTH_SOCK ? { SSH_AUTH_SOCK: process.env.SSH_AUTH_SOCK } : {}),
    };
    const child = spawn(invocation.file, invocation.args, { env, shell: false, detached: process.platform !== 'win32', stdio: ['ignore', 'pipe', 'pipe'] });
    const chunks: Buffer[] = [];
    let bytes = 0;
    let truncated = false;
    let timedOut = false;
    let settled = false;
    let forceKillTimer: ReturnType<typeof setTimeout> | undefined;
    const append = (chunk: Buffer) => {
      const room = MAX_SSH_OUTPUT_BYTES - bytes;
      if (room > 0) { chunks.push(chunk.subarray(0, room)); bytes += Math.min(room, chunk.length); }
      if (chunk.length > room) truncated = true;
    };
    child.stdout.on('data', append);
    child.stderr.on('data', append);
    const stop = (signalName: NodeJS.Signals) => {
      try {
        if (process.platform !== 'win32' && child.pid) process.kill(-child.pid, signalName);
        else child.kill(signalName);
      } catch { /* process may have exited between the check and signal */ }
      if (signalName === 'SIGTERM' && !forceKillTimer) {
        forceKillTimer = setTimeout(() => stop('SIGKILL'), 1000);
        forceKillTimer.unref?.();
      }
    };
    const timer = setTimeout(() => { timedOut = true; stop('SIGTERM'); }, 10_000);
    timer.unref?.();
    const abort = () => stop('SIGTERM');
    signal?.addEventListener('abort', abort, { once: true });
    child.once('error', error => {
      if (settled) return;
      settled = true; clearTimeout(timer); if (forceKillTimer) clearTimeout(forceKillTimer); signal?.removeEventListener('abort', abort); reject(error);
    });
    child.once('close', (exitCode, childSignal) => {
      if (settled) return;
      settled = true; clearTimeout(timer); if (forceKillTimer) clearTimeout(forceKillTimer); signal?.removeEventListener('abort', abort);
      const raw = Buffer.concat(chunks).toString('utf8');
      const redacted = redactHistoryText(raw);
      let output = '';
      let outputBytes = 0;
      for (const character of redacted) {
        const characterBytes = Buffer.byteLength(character);
        if (outputBytes + characterBytes > MAX_SSH_OUTPUT_BYTES) { truncated = true; break; }
        output += character;
        outputBytes += characterBytes;
      }
      resolve({ exitCode, output, truncated, timedOut, cancelled: signal?.aborted === true || childSignal === 'SIGTERM' && !timedOut });
    });
  });
}

