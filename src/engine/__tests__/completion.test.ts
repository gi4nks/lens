import { describe, expect, it } from 'vitest';
import { applyCompletion } from '../completion.js';

describe('applyCompletion', () => {
  it('keeps the directory prefix while completing a path token', () => {
    const input = 'cat ./src/fi';
    expect(applyCompletion(input, Array.from(input).length, 'file.ts', [])).toEqual({
      input: 'cat ./src/file.ts', cursor: Array.from('cat ./src/file.ts').length,
    });
  });

  it('escapes spaces in an unquoted filename', () => {
    const input = 'cat fi';
    expect(applyCompletion(input, input.length, 'file name.txt', []).input).toBe('cat file\\ name.txt');
  });

  it('preserves an open quote while completing a filename', () => {
    const input = "cat 'fi";
    expect(applyCompletion(input, Array.from(input).length, 'file name.txt', []).input).toBe("cat 'file name.txt");
  });

  it('keeps an existing closing quote after completing the token', () => {
    const input = `cat "fi"`;
    expect(applyCompletion(input, Array.from(input).length, 'file name.txt', []).input).toBe(`cat "file name.txt"`);
  });

  it('uses a matching command history entry as a whole-line suggestion', () => {
    expect(applyCompletion('gi', 2, 'git status --short', ['git status --short'])).toEqual({
      input: 'git status --short', cursor: 18,
    });
  });
});
