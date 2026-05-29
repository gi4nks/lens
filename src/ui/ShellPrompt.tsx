import React from 'react';
import { Text } from 'ink';
import { THEMES } from './themes.js';
import { useAppStore } from '../store/index.js';

const ANSI_RE = /\x1B\[[0-9;?]*[a-zA-Z]|\x1B[=>]|\x1B\][^\x07]*\x07/g;
const stripAnsi = (s: string) => s.replace(ANSI_RE, '');

interface Props {
  prompt: string;
}

export const ShellPrompt: React.FC<Props> = ({ prompt }) => {
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  return (
    <Text wrap="truncate" color={theme.dim}>
      {stripAnsi(prompt)}
    </Text>
  );
};
