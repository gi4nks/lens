import React from 'react';
import { Box, Text } from 'ink';
import { MultiLineInput } from './MultiLineInput.js';
import type { InputMode } from '../engine/InputState.js';
import type { Theme } from './themes.js';

export const PromptLine = ({ input, cursor, mode, ghost, busy, pendingPlan, theme }: {
  input: string;
  cursor: number;
  mode: InputMode;
  ghost: string;
  busy: boolean;
  pendingPlan: Array<{ cmd: string; explanation: string }> | null;
  theme: Theme;
}) => {
  const lines = input.split('\n');
  const chars = Array.from(input);
  const beforeCursor = chars.slice(0, cursor).join('');
  const cursorLine = beforeCursor.split('\n').length - 1;
  const cursorCol = Array.from(beforeCursor.split('\n').at(-1) ?? '').length;

  if (input.includes('\n')) {
    return (
      <Box width="100%" paddingLeft={1}>
        <MultiLineInput lines={lines} cursorLine={cursorLine} cursorCol={cursorCol} theme={theme} />
      </Box>
    );
  }

  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        <Text color={mode === 'shell' ? theme.secondary : theme.primary} bold>
          {busy ? '\u23F3 ' : `${mode === 'shell' ? '\u276F' : '\u2726'} `}
        </Text>
        {mode !== 'shell' && (
          <Text backgroundColor={theme.primary} color={theme.bg}> AI </Text>
        )}
        {!busy && <Text> {beforeCursor}<Text inverse>{chars[cursor] ?? ' '}</Text>{chars.slice(cursor + 1).join('')}</Text>}
        <Text color={theme.dim}>
          {busy
            ? ' Shell is busy... (Ctrl+C to abort)'
            : (pendingPlan ? ' Execute plan? (y/n)' : ` ${ghost}`)
          }
        </Text>
      </Text>
    </Box>
  );
};
