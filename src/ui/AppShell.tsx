import React from 'react';
import { Box, Text } from 'ink';

import { Header } from './Header.js';
import { Footer } from './Footer.js';
import { GhostPrompt } from './GhostPrompt.js';
import { ShellPrompt } from './ShellPrompt.js';
import { ConfigView } from './ConfigView.js';
import { HistoryView } from './HistoryView.js';
import { SuggestionsView } from './SuggestionsView.js';
import { OutputView } from './OutputView.js';
import { TasksView } from './TasksView.js';
import { TaskOutputView } from './TaskOutputView.js';
import { AliasView } from './AliasView.js';
import { OutputRenderer, groupHistoryForRender } from './OutputRenderer.js';
import { useAppStore } from '../store/index.js';
import type { HistoryEntry, ShellSession } from '../store/index.js';
import type { Theme } from './themes.js';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputAction } from '../engine/actions.js';

function formatTime(ts: number): string {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}:${String(d.getSeconds()).padStart(2, '0')}`;
}

interface AppShellProps {
  theme: Theme;
  termHeight: number;
  sessions: ShellSession[];
  activeSessionId: string;
  view: string;
  history: HistoryEntry[];
  scrollOffset: number;
  engine: InputEngine;
  onInputAction: (actions: InputAction[]) => void;
}

export const AppShell = ({
  theme,
  termHeight,
  sessions,
  activeSessionId,
  view,
  history,
  scrollOffset,
  engine,
  onInputAction,
}: AppShellProps) => {
  const userConfig = useAppStore((state) => state.userConfig);
  const activeSession = sessions.find(s => s.id === activeSessionId);
  const shellPrompt = activeSession?.shellPrompt;
  const maxVisibleHistoryItems = Math.max(10, termHeight - 12);
  const startIndex = Math.max(0, history.length - maxVisibleHistoryItems - scrollOffset);
  const visibleHistory = history.slice(startIndex, startIndex + maxVisibleHistoryItems);
  const itemsAbove = startIndex;
  const itemsBelow = history.length - startIndex - visibleHistory.length;
  const scrollPercent = history.length > maxVisibleHistoryItems
    ? startIndex / (history.length - maxVisibleHistoryItems)
    : 0;
  const barHeight = Math.min(maxVisibleHistoryItems, 8);
  const thumbPos = Math.round(scrollPercent * (barHeight - 1));

  return (
    <Box flexDirection="column" height={termHeight} width="100%">
      {/* HEADER */}
      <Box backgroundColor={theme.bg} paddingX={1} paddingY={1}>
        <Header />
      </Box>

      {/* BODY | COMMANDS */}
      <Box flexGrow={1} flexDirection="row" overflowY="hidden">
        <Box flexGrow={1} flexDirection="column" paddingX={1}>
          {view === 'config' ? (
            <ConfigView />
          ) : view === 'history' ? (
            <HistoryView />
          ) : view === 'suggestions' ? (
            <SuggestionsView />
          ) : view === 'output' ? (
            <OutputView />
          ) : view === 'tasks' ? (
            <TasksView />
          ) : view === 'task-output' ? (
            <TaskOutputView />
          ) : view === 'aliases' ? (
            <AliasView />
          ) : (
            <>
              {itemsAbove > 0 && (
                <Box>
                  <Text color={theme.dim}>↑ {itemsAbove} more</Text>
                </Box>
              )}
              {groupHistoryForRender(visibleHistory).map((group, index) => (
                <Box key={index} width="100%" marginBottom={index < visibleHistory.length - 1 ? 1 : 0}>
                  <Box flexDirection="column" width="100%">
                    {group.timestamp && (
                      <Text color={theme.dim}>
                        {formatTime(group.timestamp)}
                      </Text>
                    )}
                    {group.type === 'shell' ? (
                      <OutputRenderer group={group} theme={theme} />
                    ) : (
                      <Text wrap="wrap" color={group.type === 'ai' ? theme.info : theme.warning}>
                        {group.lines[0]}
                      </Text>
                    )}
                  </Box>
                </Box>
              ))}
              {itemsBelow > 0 && (
                <Box>
                  <Text color={theme.dim}>↓ {itemsBelow} more</Text>
                </Box>
              )}
            </>
          )}
        </Box>
        {/* Scrollbar */}
        {history.length > maxVisibleHistoryItems && (
          <Box width={1} flexDirection="column" justifyContent="space-between">
            {Array.from({ length: barHeight }, (_, i) => (
              <Box key={i} height={1}>
                <Text color={i === thumbPos ? theme.primary : theme.dim}>
                  {i === thumbPos ? '┃' : '│'}
                </Text>
              </Box>
            ))}
          </Box>
        )}
      </Box>

      {/* PROMPT */}
      {view !== 'history' && view !== 'suggestions' && view !== 'output' && view !== 'tasks' && view !== 'task-output' && view !== 'aliases' && (
        <Box backgroundColor={theme.bg} width="100%" flexDirection="column">
          {view === 'config' ? (
            <Box paddingY={1} paddingX={1} width="100%">
              <Text dimColor>   Configuration Mode Active...</Text>
            </Box>
          ) : (
            <>
              {userConfig?.showPrompt && shellPrompt ? (
                <Box paddingLeft={1}>
                  <ShellPrompt prompt={shellPrompt} />
                </Box>
              ) : null}
              <GhostPrompt engine={engine} onAction={onInputAction} />
            </>
          )}
        </Box>
      )}

      {/* FOOTER */}
      <Box backgroundColor={theme.bg} paddingX={1}>
        <Footer position={scrollOffset > 0 ? `${scrollOffset}/${history.length}` : undefined} />
      </Box>
    </Box>
  );
};
