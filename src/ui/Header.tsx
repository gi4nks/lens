import React, { useMemo } from 'react';
import path from 'node:path';
import { Box, Text } from 'ink';
import { THEMES, layout } from '@gi4nks/ink';
import { Environment } from '../modules/Environment.js';
import { useAppStore } from '../store/index.js';
import type { ShellSession } from '../store/index.js';

export interface HeaderTabItem {
  id: string;
  index: number;
  label: string;
  active: boolean;
  busy: boolean;
}

export function formatTabItems(
  sessions: Pick<ShellSession, 'id' | 'cwd' | 'isShellBusy'>[],
  activeSessionId: string,
  homeDir = process.env.HOME || ''
): HeaderTabItem[] {
  return sessions.map((session, idx) => {
    const normalizedCwd = session.cwd || '';
    const shortName = homeDir && normalizedCwd === homeDir
      ? '~'
      : (path.basename(normalizedCwd) || normalizedCwd || 'shell');
    return {
      id: session.id,
      index: idx + 1,
      label: `${idx + 1}:${shortName}${session.isShellBusy ? '⏳' : ''}`,
      active: session.id === activeSessionId,
      busy: Boolean(session.isShellBusy),
    };
  });
}

export const Header = () => {
  const rawCwd = useAppStore((state) => state.cwd);
  const sessions = useAppStore((state) => state.sessions);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const cwd = rawCwd.replace(process.env.HOME || '', '~');
  const gitInfo = useMemo(() => Environment.getGitInfo(rawCwd), [rawCwd]);
  const tabs = useMemo(() => formatTabItems(sessions, activeSessionId), [sessions, activeSessionId]);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const rightContent = (
    <>
      {tabs.map((tab) => (
        <Text key={tab.id}>
          <Text
            color={tab.active ? theme.primary : (tab.busy ? theme.warning : undefined)}
            bold={tab.active}
            dimColor={!tab.active && !tab.busy}
          >
            {tab.active ? `[${tab.label}]` : tab.label}
          </Text>
          <Text>{'  '}</Text>
        </Text>
      ))}
      {gitInfo && (
        <Text>
          <Text color={gitInfo.color}>{gitInfo.symbol} </Text>
          <Text dimColor>{gitInfo.text}</Text>
        </Text>
      )}
    </>
  );

  return (
    <Box flexDirection="column" width="100%" backgroundColor={theme.bg}>
      <Box
        flexDirection="row"
        width="100%"
        justifyContent="space-between"
        paddingX={layout.paddingX}
      >
        <Box>
          <Text color={theme.primary} bold>lens</Text>
          <Text color={theme.dim}> in </Text>
          <Text color={theme.accent}>{cwd}</Text>
        </Box>
        <Box>{rightContent}</Box>
      </Box>
    </Box>
  );
};
