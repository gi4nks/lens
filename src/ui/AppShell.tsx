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
import { HistoryMessage } from './HistoryMessage.js';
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

const ANSI_RE = /\x1B\[[0-9;?]*[a-zA-Z]|\x1B[=>]|\x1B\][^\x07]*(?:\x07|\x1B\\)/g;
const SHELL_OUTPUT_BACKGROUND = '#252525';

function terminalCharWidth(char: string): number {
  if (/\p{Mark}/u.test(char)) return 0;
  return /[\u1100-\u115f\u2329\u232a\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe10-\ufe19\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6\u{1f300}-\u{1faff}]/u.test(char) ? 2 : 1;
}

function visualLineCount(content: string, width: number): number {
  const plain = content.replace(ANSI_RE, '');
  return plain.split('\n').reduce((total, line) => {
    let column = 0;
    let rows = 1;
    for (const char of line) {
      const charWidth = char === '\t' ? 8 - (column % 8) : terminalCharWidth(char);
      if (column > 0 && column + charWidth > width) {
        rows++;
        column = 0;
      }
      column += charWidth;
      if (column >= width) {
        rows++;
        column = 0;
      }
    }
    return total + rows;
  }, 0);
}

export function sliceHistoryForViewport(
  history: HistoryEntry[],
  maxLines: number,
  scrollOffset: number,
  terminalWidth = process.stdout.columns || 80,
): { visibleHistory: HistoryEntry[]; startIndex: number; endIndex: number } {
  const endIndex = Math.max(0, history.length - scrollOffset);
  if (endIndex === 0) {
    return { visibleHistory: [], startIndex: 0, endIndex: 0 };
  }

  let startIndex = endIndex;
  let usedLines = 0;
  let nextEntry: HistoryEntry | null = null;

  for (let i = endIndex - 1; i >= 0; i--) {
    const entry = history[i];
    const trimmed = entry.content.trim();
    if (!trimmed) {
      startIndex = i;
      continue;
    }

    const contentLines = visualLineCount(entry.content, Math.max(20, terminalWidth - 4));
    const startsNewGroup =
      nextEntry === null ||
      nextEntry.type !== entry.type ||
      entry.type !== 'shell' ||
      !entry.command ||
      nextEntry.command !== entry.command;
    const headerText = entry.type === 'shell' && entry.command
      ? `${entry.timestamp ? `${formatTime(entry.timestamp)} ` : ''} ❯ ${entry.command}`
      : entry.timestamp ? formatTime(entry.timestamp) : '';
    const headerLines = startsNewGroup && headerText
      ? visualLineCount(headerText, Math.max(20, terminalWidth - 4))
      : 0;
    const groupTransitionLines = startsNewGroup ? headerLines + (nextEntry ? 1 : 0) : 0;
    const cost = contentLines + groupTransitionLines;

    if (nextEntry !== null && usedLines + cost > maxLines) {
      break;
    }

    usedLines += cost;
    nextEntry = entry;
    startIndex = i;
  }

  return {
    visibleHistory: history.slice(startIndex, endIndex),
    startIndex,
    endIndex,
  };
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
  const pendingAgentApproval = useAppStore((state) => state.pendingAgentApproval);
  const activeSession = sessions.find(s => s.id === activeSessionId);
  const shellPrompt = activeSession?.shellPrompt;
  const maxVisibleHistoryItems = Math.max(4, termHeight - 13);
  const { visibleHistory, startIndex, endIndex } = sliceHistoryForViewport(
    history,
    maxVisibleHistoryItems,
    scrollOffset,
  );
  const renderedGroups = groupHistoryForRender(visibleHistory);
  const itemsAbove = startIndex;
  const itemsBelow = history.length - endIndex;
  const scrollPercent = history.length > visibleHistory.length && history.length > 0
    ? startIndex / Math.max(1, history.length - visibleHistory.length)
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
            <ConfigView termHeight={termHeight} />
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
              {renderedGroups.map((group, index) => (
                <Box key={index} width="100%" marginBottom={index < renderedGroups.length - 1 ? 1 : 0}>
                  <Box flexDirection="column" width="100%">
                    {!(group.type === 'system' && group.lines[0]?.startsWith('✦ '))
                      && (group.timestamp || (group.type === 'shell' && group.command)) && (
                      <Text color={theme.dim}>
                        {group.timestamp ? formatTime(group.timestamp) : ''}
                        {group.type === 'shell' && group.command ? (
                          <Text color={theme.primary} bold>{`  ❯ ${group.command}`}</Text>
                        ) : null}
                      </Text>
                    )}
                    {group.type === 'shell' ? (
                      <Box width="100%" paddingX={1} backgroundColor={SHELL_OUTPUT_BACKGROUND}>
                        <OutputRenderer group={group} theme={theme} />
                      </Box>
                    ) : (
                      <HistoryMessage
                        group={group}
                        theme={theme}
                        timestamp={group.type === 'system' && group.lines[0]?.startsWith('✦ ') ? group.timestamp : undefined}
                      />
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
        {view === 'shell' && history.length > visibleHistory.length && (
          <Box width={1} flexDirection="column" paddingTop={1}>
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
      {view !== 'config' && view !== 'history' && view !== 'suggestions' && view !== 'output' && view !== 'tasks' && view !== 'task-output' && view !== 'aliases' && (
        <Box backgroundColor={theme.bg} width="100%" flexDirection="column">
          {pendingAgentApproval && pendingAgentApproval.sessionId === activeSessionId && (
            <Box paddingLeft={1}>
              <Text color={theme.warning} bold>
                {`⚠ Approval required (${pendingAgentApproval.toolId}): type [y] + Enter to approve, or [n] + Enter to decline`}
              </Text>
            </Box>
          )}
          {userConfig?.showPrompt && shellPrompt ? (
            <Box paddingLeft={1}>
              <ShellPrompt prompt={shellPrompt} />
            </Box>
          ) : null}
          <GhostPrompt engine={engine} onAction={onInputAction} />
        </Box>
      )}

      {/* FOOTER */}
      <Box backgroundColor={theme.bg} paddingX={1}>
        <Footer position={scrollOffset > 0 ? `${scrollOffset}/${history.length}` : undefined} />
      </Box>
    </Box>
  );
};
