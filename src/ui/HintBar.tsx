import React from 'react';
import { Box, Text } from 'ink';
import { getFileColor } from './fileColors.js';
import type { Theme } from './themes.js';

export const HintBar = ({ hints, selected, input, theme }: {
  hints: string[];
  selected: number;
  input?: string;
  theme: Theme;
}) => {
  if (hints.length === 0 || (input === '' && selected < 0)) return null;
  const visibleHints: string[] = [];
  let w = 3;
  const termWidth = process.stdout.columns || 80;
  for (let i = 0; i < hints.length; i++) {
    const hw = hints[i].length + 2;
    if (w + hw > termWidth - 1) break;
    visibleHints.push(hints[i]);
    w += hw;
  }
  const truncated = hints.length > visibleHints.length;

  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        {visibleHints.map((hint, i) => {
          const active = selected >= 0 && i === selected;
          const isDir = hint.endsWith('/');
          const color = getFileColor(hint, theme);
          return (
            <Text
              key={i}
              color={active ? theme.bg : color}
              bold={active || isDir}
              backgroundColor={active ? theme.primary : undefined}
            >
              {hint}{' '}
            </Text>
          );
        })}
      </Text>
      {truncated && (
        <Text color={theme.dim}>{'  '}+{hints.length - visibleHints.length} more</Text>
      )}
    </Box>
  );
};
