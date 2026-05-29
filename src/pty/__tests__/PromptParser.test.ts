import { describe, it, expect } from 'vitest';
import { extractPrompt, stripPrompt } from '../PromptParser.js';

describe('extractPrompt', () => {
  it('extracts zsh prompt ending with $', () => {
    expect(extractPrompt('λ ~/projects/lens $ ')).toBe('λ ~/projects/lens $ ');
  });
  it('returns null for indented command output', () => {
    expect(extractPrompt('  file1.txt\n  file2.txt')).toBeNull();
  });
  it('returns null for error diagnostic output', () => {
    expect(extractPrompt('file1.txt\nerror: ENOENT')).toBeNull();
  });
  it('extracts git-aware prompt', () => {
    expect(extractPrompt('~/projects/lens (main) $ ')).toBe('~/projects/lens (main) $ ');
  });
});

describe('stripPrompt', () => {
  it('removes prompt line from output', () => {
    expect(stripPrompt('line1\nline2\n~/test $ ')).toBe('line1\nline2');
  });
  it('returns unchanged output without prompt', () => {
    expect(stripPrompt('line1\nline2')).toBe('line1\nline2');
  });
});
