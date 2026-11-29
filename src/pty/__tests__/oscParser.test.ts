import { describe, expect, it } from 'vitest';
import { parsePtyChunk } from '../oscParser.js';

describe('parsePtyChunk', () => {
  it('extracts cwd and exit code controls without exposing them as output', () => {
    const result = parsePtyChunk({ pending: '' }, 'hello\r\n\x1b]7;/tmp/project\x07\x1b]9001;exitCode=7\x07');
    expect(result).toEqual({ output: 'hello\n', cwd: ['/tmp/project'], exitCodes: [7] });
  });

  it('reassembles controls split across arbitrary PTY chunks', () => {
    const state = { pending: '' };
    expect(parsePtyChunk(state, 'out\x1b')).toEqual({ output: 'out', cwd: [], exitCodes: [] });
    expect(parsePtyChunk(state, ']9001;exitCode=')).toEqual({ output: '', cwd: [], exitCodes: [] });
    expect(parsePtyChunk(state, '23\x07prompt')).toEqual({ output: 'prompt', cwd: [], exitCodes: [23] });
    expect(state.pending).toBe('');
  });

  it('accepts ST terminators and removes unrelated OSC sequences', () => {
    expect(parsePtyChunk({ pending: '' }, '\x1b]0;title\x1b\\\x1b]7;/tmp/a\x1b\\')).toEqual({
      output: '', cwd: ['/tmp/a'], exitCodes: [],
    });
  });

  it('keeps an incomplete OSC buffered until its terminator arrives', () => {
    const state = { pending: '' };
    expect(parsePtyChunk(state, 'before\x1b]9001;exitCode=')).toEqual({ output: 'before', cwd: [], exitCodes: [] });
    expect(parsePtyChunk(state, '0\x07after')).toEqual({ output: 'after', cwd: [], exitCodes: [0] });
  });
});
