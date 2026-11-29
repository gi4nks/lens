# SPEC-110 — Approval-Gated SSH Inspection

- **ID**: SPEC-110
- **Cluster**: AI / Safety
- **Status**: Implemented (2026-11-12)
- **Date**: 2026-11-12
- **Source**: Agent Runtime Roadmap Phase 5

## 1. Purpose

Let Lens discover explicit SSH aliases and perform a small set of useful remote
health checks without exposing SSH keys, interpreting arbitrary remote commands,
or silently opening network connections.

## 2. Scope

- `ssh.list_hosts` reads `~/.ssh/config` with a 64 KiB cap and no symlink
  following. It returns explicit safe aliases, configured usernames, and ports.
- `ssh.inspect_host` is available only in the interactive TUI, where Lens can
  show an approval prompt. It supports `connectivity`, `system`, and `storage`.
- No arbitrary commands, file reads/writes, forwarding, tunnels, proxy commands,
  or file transfers are exposed by these tools.

## 3. Flows

1. The model can request `ssh.list_hosts`; no connection is made.
2. For a remote check, it selects an explicit alias and one check from the enum.
3. Lens resolves only safe `HostName`, `User`, and `Port` fields from the SSH
   config. It does not evaluate `Include`, `Match`, `ProxyCommand`, or other
   local command directives.
4. Lens shows the resolved target and exact fixed command; the user approves or
   declines. The resolved target and preview are revalidated after approval.
5. OpenSSH runs with batch authentication, strict host-key checking, no SSH
   config, no TTY, no forwarding, bounded time/output, and the existing local
   SSH agent if configured. Output is redacted before returning to the model.

## 4. Invariants

- User SSH keys are never read or returned by Lens; authentication uses the
  existing OpenSSH identity/agent mechanisms.
- No external connection is opened without approval for the exact alias, target,
  inspection mode, and remote command.
- Changing SSH config while approval is pending invalidates the approval.
- The remote command is a constant selected from the three allowed inspection
  modes; model-provided shell text is never passed to SSH.
- Host keys must already be trusted; Lens never accepts a new host key.
- Daemon and Harriet runtimes do not expose `ssh.inspect_host` because they lack
  the interactive approval callback.

## 5. Acceptance criteria

- **G1**: Explicit safe aliases are listed; wildcard patterns and key paths are
  not returned.
- **G2**: `ssh.inspect_host` is unavailable without interactive approval support.
- **G3**: Declined approval prevents process creation; approval displays the
  exact target and fixed remote command.
- **G4**: The fixed argv enforces strict host-key checking, batch mode, disabled
  forwarding, no TTY, and `HostKeyAlias` matching the chosen alias.
- **G5**: A target changed after approval is rejected before the SSH process
  starts.
- **G6**: Process output is bounded and secret-redacted; cancellation and timeout
  are reported explicitly.

## 6. Implementation map

| Concern | File(s) |
|---|---|
| SSH profiles, allowlisted commands, bounded process | `src/agent/sshTools.ts` |
| Approval policy for external-effect tools | `src/agent/ToolRegistry.ts` |
| TUI-only tool exposure | `src/agent/AgentRuntime.ts` |
| Focused tests using synthetic config and fake SSH executable | `src/agent/__tests__/sshTools.test.ts` |

## 7. Related

- SPEC-108 (typed runtime), SPEC-109 (workspace intelligence), and
  [`../agent-runtime-roadmap.md`](../agent-runtime-roadmap.md).
