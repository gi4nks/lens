import { describe, it, expect } from 'vitest';
import React from 'react';
import { render } from 'ink-testing-library';
import { groupHistoryForRender, OutputRenderer } from '../OutputRenderer.js';
import { HistoryMessage } from '../HistoryMessage.js';
import type { Theme } from '../themes.js';
import type { HistoryEntry } from '../../store/index.js';

const mockTheme: Theme = {
  name: 'test',
  primary: 'cyan',
  secondary: 'magenta',
  accent: 'blue',
  success: 'green',
  warning: 'yellow',
  error: 'red',
  dim: 'gray',
  bg: '#000',
  fg: 'white',
  border: 'gray',
  selection: 'cyan',
  info: 'magenta',
};

function entry(overrides: Partial<HistoryEntry> & { type: HistoryEntry['type']; content: string }): HistoryEntry {
  return {
    id: '1',
    timestamp: Date.now(),
    ...overrides,
  } as HistoryEntry;
}

describe('groupHistoryForRender', () => {
  it('groups consecutive same-command shell entries', () => {
    const entries: HistoryEntry[] = [
      entry({ type: 'shell', content: 'file1.txt', command: 'ls' }),
      entry({ type: 'shell', content: 'file2.txt', command: 'ls' }),
      entry({ type: 'system', content: 'done' }),
    ];
    const groups = groupHistoryForRender(entries);
    expect(groups).toHaveLength(2);
    expect(groups[0].type).toBe('shell');
    expect(groups[0].command).toBe('ls');
    expect(groups[0].lines).toEqual(['file1.txt', 'file2.txt']);
    expect(groups[1].type).toBe('system');
  });

  it('separates different command groups', () => {
    const entries: HistoryEntry[] = [
      entry({ type: 'shell', content: 'file1', command: 'ls' }),
      entry({ type: 'shell', content: 'modified', command: 'git status' }),
    ];
    const groups = groupHistoryForRender(entries);
    expect(groups).toHaveLength(2);
  });

  it('preserves timestamp from first entry in group', () => {
    const ts = 1712345678000;
    const entries: HistoryEntry[] = [
      entry({ type: 'shell', content: 'file1', command: 'ls', timestamp: ts }),
      entry({ type: 'shell', content: 'file2', command: 'ls', timestamp: ts + 100 }),
    ];
    const groups = groupHistoryForRender(entries);
    expect(groups[0].timestamp).toBe(ts);
  });

  it('skips empty entries and coalesces preceding command echo into the shell group', () => {
    const ts = 1712345678000;
    const entries: HistoryEntry[] = [
      entry({ type: 'system', content: '❯ ls -la', timestamp: ts }),
      entry({ type: 'shell', content: 'file1.txt', command: 'ls -la', timestamp: ts + 50 }),
      entry({ type: 'shell', content: '   ', command: 'ls -la', timestamp: ts + 60 }),
    ];
    const groups = groupHistoryForRender(entries);
    expect(groups).toHaveLength(1);
    expect(groups[0]).toEqual({
      type: 'shell',
      command: 'ls -la',
      lines: ['file1.txt'],
      timestamp: ts,
    });
  });
});

describe('OutputRenderer dispatcher', () => {
  it('styles the AI question like a command and the answer like output', () => {
    const question = render(
      React.createElement(HistoryMessage, {
        group: { type: 'system', command: undefined, lines: ['✦ qual è il file più grande?'] },
        theme: mockTheme,
      }),
    );
    const answer = render(
      React.createElement(HistoryMessage, {
        group: { type: 'ai', command: undefined, lines: ['Il file più grande è app.ts.'] },
        theme: mockTheme,
      }),
    );

    expect(question.lastFrame()).toContain('✦');
    expect(question.lastFrame()).not.toContain('TU');
    expect(question.lastFrame()).toContain('qual è il file più grande?');
    expect(answer.lastFrame()).toContain('↳');
    expect(answer.lastFrame()).not.toContain('LENS');
    expect(answer.lastFrame()).toContain('Il file più grande è app.ts.');
  });

  it('puts the AI question timestamp on the same row as its command-like prompt', () => {
    const { lastFrame } = render(
      React.createElement(HistoryMessage, {
        group: { type: 'system', command: undefined, lines: ['✦ dimmi il file più grande'] },
        timestamp: new Date(2026, 10, 12, 4, 19, 51).getTime(),
        theme: mockTheme,
      }),
    );
    const questionRow = lastFrame()?.split('\n').find(line => line.includes('✦ dimmi il file più grande'));
    expect(questionRow).toContain('04:19:51');
  });

  it('leaves ordinary system messages unchanged', () => {
    const { lastFrame } = render(
      React.createElement(HistoryMessage, {
        group: { type: 'system', command: undefined, lines: ['System message'] },
        theme: mockTheme,
      }),
    );
    expect(lastFrame()).toContain('System message');
    expect(lastFrame()).not.toContain('◆ LENS');
  });

  it('renders ls short format', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'shell', command: 'ls', lines: ['file1.txt  file2.ts'], timestamp: Date.now() },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('file1.txt');
    expect(lastFrame()).toContain('file2.ts');
  });

  it('renders git status', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'shell', command: 'git status', lines: ['On branch main', 'nothing to commit, working tree clean'], timestamp: Date.now() },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('On branch main');
  });

  it('renders git log', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'shell', command: 'git log --oneline', lines: ['commit abc1234 fix: something', 'commit def5678 feat: add'], timestamp: Date.now() },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('abc1234');
    expect(lastFrame()).toContain('fix:');
  });

  it('renders git diff', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'shell', command: 'git diff', lines: [
          'diff --git a/src/file.ts b/src/file.ts',
          '--- a/src/file.ts',
          '+++ b/src/file.ts',
          '@@ -1,3 +1,4 @@',
          ' unchanged',
          '-removed',
          '+added',
        ], timestamp: Date.now() },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('diff --git');
    expect(lastFrame()).toContain('+added');
    expect(lastFrame()).toContain('-removed');
  });

  it('renders default for unknown commands', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'shell', command: 'echo hello', lines: ['hello world'], timestamp: Date.now() },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('hello world');
  });

  it('renders ai messages in info color', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'ai', command: undefined, lines: ['AI response text'] },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('AI response text');
  });

  it('renders system messages', () => {
    const { lastFrame } = render(
      React.createElement(OutputRenderer, {
        group: { type: 'system', command: undefined, lines: ['System message'] },
        theme: mockTheme,
      })
    );
    expect(lastFrame()).toContain('System message');
  });
});
