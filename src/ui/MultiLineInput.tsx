import React from 'react';
import { Box, Text } from 'ink';
import type { Theme } from './themes.js';

interface Props {
  lines: string[];
  cursorLine: number;
  cursorCol: number;
  theme: Theme;
}

export const MultiLineInput: React.FC<Props> = ({ lines, cursorLine, cursorCol, theme }) => (
  <Box flexDirection="column" width="100%">
    {lines.map((line, i) => (
      <Box key={i}>
        <Text color={theme.dim}>{String(i + 1).padStart(2, ' ')}│ </Text>
        {i === cursorLine ? (
          <>
            <Text>{Array.from(line).slice(0, cursorCol).join('')}</Text>
            <Text color={theme.primary}>█</Text>
            <Text>{Array.from(line).slice(cursorCol).join('')}</Text>
          </>
        ) : (
          <Text wrap="truncate">{line}</Text>
        )}
      </Box>
    ))}
  </Box>
);
