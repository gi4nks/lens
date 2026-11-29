import React from 'react';
import { Text } from 'ink';
import { AppFooter, THEMES, symbols } from '@gi4nks/ink';
import type { HintItem } from '@gi4nks/ink';
import { useAppStore } from '../store/index.js';

const SINGLE_TAB_HINTS: Array<HintItem | '|'> = [
  { key: 'Ctrl+T', description: 'new tab' },
  { key: 'Tab', description: 'completions' },
  { key: 'Shift+↑/↓', description: 'scroll' },
  { key: '/settings', description: 'config' },
  { key: 'Ctrl+D', description: 'exit' },
];

const MULTI_TAB_HINTS: Array<HintItem | '|'> = [
  { key: 'Alt+[/]', description: 'switch tab' },
  { key: 'Ctrl+T', description: 'new tab' },
  { key: 'Shift+↑/↓', description: 'scroll' },
  { key: '/settings', description: 'config' },
  { key: 'Ctrl+D', description: 'exit' },
];

const CONFIG_HINTS: Array<HintItem | '|'> = [
  { key: '↑↓', description: 'select' },
  { key: 'Tab/1-5', description: 'tab' },
  { key: '←→/Enter', description: 'edit' },
  { key: 's', description: 'save' },
  { key: 'Esc', description: 'close' },
];

export function getFooterHints(view: string, tabCount: number): Array<HintItem | '|'> {
  if (view === 'config') return CONFIG_HINTS;
  return tabCount > 1 ? MULTI_TAB_HINTS : SINGLE_TAB_HINTS;
}

interface FooterProps {
  position?: string;
}

export const Footer = ({ position }: FooterProps) => {
  const view = useAppStore((state) => state.view);
  const sessions = useAppStore((state) => state.sessions);
  const isThinking = useAppStore((state) => state.isThinking);
  const pendingAgentApproval = useAppStore((state) => state.pendingAgentApproval);
  const provider = useAppStore((state) => state.provider);
  const model = useAppStore((state) => state.model);
  const error = useAppStore((state) => state.error);
  const scrollOffset = useAppStore((state) => state.scrollOffset);
  const backgroundTasks = useAppStore((state) => state.backgroundTasks);
  const activeGoal = useAppStore((state) => state.harness.activeGoal);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const runningCount = backgroundTasks.filter((t) => t.status === 'running').length;
  const aiLabel = provider ? `${provider} · ${model}` : model;

  const statusContent = (
    <>
      {scrollOffset > 0 && (
        <Text color={theme.warning} bold>{'↑ SCROLLED  '}</Text>
      )}
      {activeGoal && (
        <Text color={theme.primary} bold>{'🎯 goal active  '}</Text>
      )}
      {runningCount > 0 && (
        <Text color={theme.warning} bold>{symbols.warning} {runningCount} running<Text>{'  '}</Text></Text>
      )}
      {error ? (
        <Text color={theme.error}>{symbols.cross} {error}<Text>{'  '}</Text></Text>
      ) : null}
      {pendingAgentApproval ? (
        <Text color={theme.warning} bold>{symbols.warning} Awaiting approval (y/n)</Text>
      ) : isThinking ? (
        <Text color={theme.secondary} bold>{symbols.ai} {provider ? `${provider} · ` : ''}thinking...</Text>
      ) : (
        <Text color={theme.success} dimColor>{symbols.ai} {aiLabel}</Text>
      )}
    </>
  );

  return (
    <AppFooter
      theme={theme}
      hints={getFooterHints(view, sessions.length)}
      statusContent={statusContent}
      position={position}
    />
  );
};
