import React from 'react';
import { Box, Text } from 'ink';
import type { Theme } from './themes.js';

export const FixBar = ({ fix, input, theme }: {
  fix: string | null;
  input: string;
  theme: Theme;
}) => {
  if (!fix || input !== '') return null;
  return (
    <Box width="100%" height={1} paddingLeft={1}>
      <Text>
        <Text color={theme.primary} bold>[F] Fix: </Text>
        <Text color={theme.dim} italic>{fix}</Text>
      </Text>
    </Box>
  );
};
