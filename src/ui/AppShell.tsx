import React from 'react';
import { Box, Text } from 'ink';

import { Header } from './Header.js';
import { Footer } from './Footer.js';
import { GhostPrompt } from './GhostPrompt.js';
import { ConfigView } from './ConfigView.js';
import { HistoryView } from './HistoryView.js';
import { SuggestionsView } from './SuggestionsView.js';
import { OutputView } from './OutputView.js';
import { TasksView } from './TasksView.js';
import { TaskOutputView } from './TaskOutputView.js';
import { AliasView } from './AliasView.js';
import { OutputRenderer, groupHistoryForRender } from './OutputRenderer.js';
import { HistoryEntry, ShellSession } from '../store/index.js';
import { Theme } from './themes.js';

interface AppShellProps {
  theme: Theme;
  termHeight: number;
  sessions: ShellSession[];
  activeSessionId: string;
  view: string;
  history: HistoryEntry[];
  scrollOffset: number;
  handleSubmit: (cmd: string) => Promise<void>;
  handleSignal: (signal: string) => void;
}

export const AppShell = ({
  theme,
  termHeight,
  sessions,
  activeSessionId,
  view,
  history,
  scrollOffset,
  handleSubmit,
  handleSignal,
}: AppShellProps) => {
  const maxVisibleHistoryItems = Math.max(10, termHeight - 12);
  const startIndex = Math.max(0, history.length - maxVisibleHistoryItems - scrollOffset);
  const visibleHistory = history.slice(startIndex, startIndex + maxVisibleHistoryItems);

  return (
    <Box flexDirection="column" height={termHeight} width="100%">
      {/* HEADER */}
      <Box backgroundColor={theme.bg} paddingX={1} paddingY={1} flexDirection="column">
        <Header />

        {/* TABS */}
        <Box marginTop={1}>
          {sessions.map((session, idx) => (
            <Box key={session.id} marginRight={2} paddingX={1} borderStyle="round" borderColor={session.id === activeSessionId ? theme.primary : theme.dim}>
              <Text color={session.id === activeSessionId ? theme.primary : theme.dim} bold={session.id === activeSessionId}>
                {idx + 1} {session.name} {session.isShellBusy ? '⚡' : ''}
              </Text>
            </Box>
          ))}
        </Box>
      </Box>

      {/* BODY | COMMANDS */}
      <Box flexGrow={1} flexDirection="column" paddingX={1} overflowY="hidden">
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
          groupHistoryForRender(visibleHistory).map((group, index) => (
            <Box key={index} width="100%">
              {group.type === 'shell' ? (
                <OutputRenderer group={group} theme={theme} />
              ) : (
                <Text wrap="wrap" color={group.type === 'ai' ? theme.secondary : theme.warning}>
                  {group.lines[0]}
                </Text>
              )}
            </Box>
          ))
        )}
      </Box>

      {/* PROMPT */}
      {view !== 'history' && view !== 'suggestions' && view !== 'output' && view !== 'tasks' && view !== 'task-output' && view !== 'aliases' && (
        <Box backgroundColor={theme.bg} height={3} width="100%" flexDirection="column">
          {view === 'config' ? (
            <Box paddingY={1} paddingX={1} width="100%">
              <Text dimColor>   Configuration Mode Active...</Text>
            </Box>
          ) : (
            <GhostPrompt onSubmit={handleSubmit} onSignal={handleSignal} />
          )}
        </Box>
      )}

      {/* FOOTER */}
      <Box paddingX={1}>
        <Footer />
      </Box>
    </Box>
  );
};
