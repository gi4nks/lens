import { describe, expect, it } from 'vitest';
import { isInteractiveShellCommand, encodeTerminalKey } from './interactiveShell.js';

describe('interactive shell support', () => {
  it.each(['ssh gianluca@platone', '  ssh -t host top', 'command ssh host', 'sudo ssh host'])(
    'recognizes foreground SSH command: %s', command => {
      expect(isInteractiveShellCommand(command)).toBe(true);
    },
  );

  it.each(['ls -la', 'echo ssh', 'ssh-keygen -t ed25519'])('keeps ordinary commands in Lens: %s', command => {
    expect(isInteractiveShellCommand(command)).toBe(false);
  });

  it('encodes printable input and common terminal keys', () => {
    expect(encodeTerminalKey('a', {})).toBe('a');
    expect(encodeTerminalKey('', { return: true })).toBe('\r');
    expect(encodeTerminalKey('', { backspace: true })).toBe('\x7f');
    expect(encodeTerminalKey('', { upArrow: true })).toBe('\x1b[A');
    expect(encodeTerminalKey('c', { ctrl: true })).toBe('\x03');
  });
});
