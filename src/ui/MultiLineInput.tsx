import React from 'react';
import { Box, Text } from 'ink';
import type { Theme } from './themes.js';

interface Props {
  lines: string[];
  cursorLine: number;
  cursorCol: number;
  theme: Theme;
}

export const MultiLineInput: React.FC<Props> = ({ lines, cursorLine, _cursorCol, theme }) => (
  <Box flexDirection="column" width="100%">
    {lines.map((line, i) => (
      <Box key={i}>
        <Text color={theme.dim}>{String(i + 1).padStart(2, ' ')}│ </Text>
        <Text wrap="truncate">{line}</Text>
        {i === cursorLine && <Text color={theme.primary}>█</Text>}
      </Box>
    ))}
  </Box>
);
