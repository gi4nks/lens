import React from 'react';
import { Text } from 'ink';
import { AppFooter, THEMES, symbols } from '@gi4nks/ink';
import type { HintItem } from '@gi4nks/ink';
import { useAppStore } from '../store/index.js';

const HINTS: Array<HintItem | '|'> = [
  { key: 'Ctrl+D', description: 'exit' },
  { key: 'Tab', description: 'completions' },
  { key: 'Shift+↑/↓', description: 'scroll' },
];

interface FooterProps {
  position?: string;
}

export const Footer = ({ position }: FooterProps) => {
  const isThinking = useAppStore((state) => state.isThinking);
  const model = useAppStore((state) => state.model);
  const error = useAppStore((state) => state.error);
  const scrollOffset = useAppStore((state) => state.scrollOffset);
  const backgroundTasks = useAppStore((state) => state.backgroundTasks);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const runningCount = backgroundTasks.filter((t) => t.status === 'running').length;

  const statusContent = (
    <>
      {scrollOffset > 0 && (
        <Text color={theme.warning} bold>{'↑ SCROLLED  '}</Text>
      )}
      {runningCount > 0 && (
        <Text color={theme.warning} bold>{symbols.warning} {runningCount} running<Text>{'  '}</Text></Text>
      )}
      {error ? (
        <Text color={theme.error}>{symbols.cross} {error}<Text>{'  '}</Text></Text>
      ) : null}
      {isThinking ? (
        <Text color={theme.secondary} bold>{symbols.ai} thinking...</Text>
      ) : (
        <Text color={theme.success} dimColor>{symbols.ai} {model}</Text>
      )}
    </>
  );

  return (
    <AppFooter
      theme={theme}
      hints={HINTS}
      statusContent={statusContent}
      position={position}
    />
  );
};
