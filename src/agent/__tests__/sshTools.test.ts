import { chmod, mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { createWorkspaceToolRegistry } from '../filesystemTools.js';
import { buildSSHInspectionInvocation, parseSSHHostProfiles, readSSHHostProfiles } from '../sshTools.js';

describe('SSH workspace tools', () => {
  let dir = '';
  afterEach(async () => { if (dir) await rm(dir, { recursive: true, force: true }); dir = ''; });

  it('parses only explicit safe aliases and ignores wildcard, include, and proxy directives', () => {
    const profiles = parseSSHHostProfiles(`
Host *
  User global-user
  ProxyCommand dangerous-local-command
Host platone
  HostName 100.95.66.84
  User gianluca
  Port 22
  IdentityFile ~/.ssh/id_ed25519
  ProxyJump jumpbox
Host staging* production?
  HostName invalid.example
Host platone
  HostName ignored.example
`);
    expect(profiles).toEqual([{ alias: 'platone', hostName: '100.95.66.84', user: 'gianluca', port: 22 }]);
  });

  it('lists aliases and never exposes destination hostnames or key paths', async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), 'lens-ssh-config-'));
    const configPath = path.join(dir, 'config');
    await writeFile(configPath, 'Host parmenide\n  HostName 100.111.246.99\n  User gianluca\n  IdentityFile ~/.ssh/private-key\n');
    expect(await readSSHHostProfiles(configPath)).toEqual([{ alias: 'parmenide', hostName: '100.111.246.99', user: 'gianluca', port: 22 }]);
    const registry = createWorkspaceToolRegistry({ sshConfigPath: configPath });
    const tool = registry.list().find(item => item.id === 'ssh.list_hosts')!;
    const result = await tool.execute({}, { cwd: dir }) as { hosts: unknown[] };
    expect(result.hosts).toEqual([{ alias: 'parmenide', user: 'gianluca', port: 22 }]);
    expect(JSON.stringify(result)).not.toContain('100.111.246.99');
    expect(JSON.stringify(result)).not.toContain('private-key');
  });

  it('builds fixed SSH argv with strict host checking and only allowlisted remote commands', () => {
    const invocation = buildSSHInspectionInvocation({ alias: 'host', hostName: 'host.example', user: 'alice', port: 2222 }, 'system', '/tmp/fake-ssh');
    expect(invocation).toMatchObject({ file: '/tmp/fake-ssh', hostAlias: 'host', inspection: 'system' });
    expect(invocation.args).toContain('StrictHostKeyChecking=yes');
    expect(invocation.args).toContain('HostKeyAlias=host');
    expect(invocation.args).toContain('ClearAllForwardings=yes');
    expect(invocation.args.at(-1)).toBe('hostname; uname -srm; uptime');
    expect(invocation.args).not.toContain('~/.ssh/config');
    expect(() => buildSSHInspectionInvocation({ alias: 'host', hostName: '-oProxyCommand=evil', user: null, port: 22 }, 'connectivity')).toThrow();
  });

  it('requires exact interactive approval before an external SSH connection', async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), 'lens-ssh-approval-'));
    const configPath = path.join(dir, 'config');
    await writeFile(configPath, 'Host platone\n  HostName platone.home\n  User gianluca\n');
    const registry = createWorkspaceToolRegistry({ includeRemoteAccess: true, sshConfigPath: configPath, sshExecutable: '/tmp/ssh-must-not-run' });
    expect(registry.list().map(item => item.id)).toContain('ssh.inspect_host');
    expect(() => registry.createExecutionSession({ cwd: dir })).toThrow(/cannot expose tools requiring policy or approval/);
    let shown = '';
    const session = registry.createExecutionSession({ cwd: dir, async requestApproval(request) { shown = request.preview; return false; } });
    await expect(session.execute('ssh.inspect_host', { host: 'platone', inspection: 'connectivity' })).rejects.toThrow(/declined/);
    expect(shown).toContain('SSH target: gianluca@platone.home:22 (alias platone)');
    expect(shown).toContain('Remote command: printf LENS_SSH_OK');
    await expect(session.execute('ssh.inspect_host', { host: 'unknown', inspection: 'system' })).rejects.toThrow(/not present/);
  });

  it('runs a fake SSH client only after approval and aborts if the target changes', async () => {
    dir = await mkdtemp(path.join(os.tmpdir(), 'lens-ssh-approve-run-'));
    const configPath = path.join(dir, 'config');
    const fakeSSH = path.join(dir, 'ssh');
    await writeFile(configPath, 'Host platone\n  HostName platone.home\n  User gianluca\n');
    await writeFile(fakeSSH, '#!/bin/sh\nprintf LENS_SSH_OK\n');
    await chmod(fakeSSH, 0o700);
    const registry = createWorkspaceToolRegistry({ includeRemoteAccess: true, sshConfigPath: configPath, sshExecutable: fakeSSH });
    const session = registry.createExecutionSession({ cwd: dir, async requestApproval() { return true; } });
    const result = await session.execute('ssh.inspect_host', { host: 'platone', inspection: 'connectivity' });
    expect(result.data).toMatchObject({ host: 'platone', inspection: 'connectivity', exitCode: 0, output: 'LENS_SSH_OK', cancelled: false });

    const changedSession = registry.createExecutionSession({ cwd: dir, async requestApproval() {
      await writeFile(configPath, 'Host platone\n  HostName other.example\n  User gianluca\n');
      return true;
    } });
    await expect(changedSession.execute('ssh.inspect_host', { host: 'platone', inspection: 'connectivity' })).rejects.toThrow(/changed after approval/);
  });
});
