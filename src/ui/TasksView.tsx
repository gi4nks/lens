import React, { useState, useEffect } from 'react';
import { Box, Text, useInput } from 'ink';
import { useAppStore } from '../store/index.js';
import { taskManager, formatElapsed, homePath } from '../tasks/BackgroundTaskManager.js';
import { goalRunStore } from '../daemon/GoalRunStore.js';
import { THEMES } from './themes.js';
import type { Theme } from './themes.js';

const STATUS_ICON: Record<string, string> = {
  running: '●',
  done: '✓',
  failed: '✗',
  killed: '○',
};

function statusColor(status: string, theme: Theme): string {
  switch (status) {
    case 'running': return theme.success;
    case 'done': return theme.dim;
    case 'failed': return theme.error;
    case 'killed': return theme.warning;
    default: return theme.dim;
  }
}

export const TasksView = () => {
  const tasks = useAppStore((state) => state.backgroundTasks);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const [cursor, setCursor] = useState(0);
  const [filterText, setFilterText] = useState('');
  const [filterActive, setFilterActive] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [, tick] = useState(0);

  // Tick every second to refresh elapsed times on running tasks
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, []);

  const filtered = tasks.filter((t) => {
    if (!filterText) return true;
    const q = filterText.toLowerCase();
    return (
      t.label.toLowerCase().includes(q) ||
      t.command.toLowerCase().includes(q) ||
      t.cwd.toLowerCase().includes(q)
    );
  });

  const safeCursor = Math.min(cursor, Math.max(0, filtered.length - 1));
  const selected = filtered[safeCursor];
  const runningCount = tasks.filter((t) => t.status === 'running').length;
  const recentGoals = goalRunStore.list(5);

  useInput((char, key) => {
    if (filterActive) {
      if (key.escape) {
        setFilterActive(false);
        setFilterText('');
        return;
      }
      if (key.return) {
        setFilterActive(false);
        return;
      }
      if (key.backspace || key.delete) {
        setFilterText((s) => s.slice(0, -1));
        return;
      }
      if (char && !key.ctrl && !key.meta) {
        setFilterText((s) => s + char);
      }
      return;
    }

    if (confirmDelete) {
      if (char === 'y') {
        useAppStore.setState((state) => ({
          backgroundTasks: state.backgroundTasks.filter((t) => t.status === 'running'),
        }));
        setConfirmDelete(false);
        setCursor(0);
      } else {
        setConfirmDelete(false);
      }
      return;
    }

    if (key.escape || char === 'q') {
      useAppStore.setState({ view: 'shell' });
      return;
    }

    if (key.upArrow) {
      setCursor((c) => Math.max(0, c - 1));
      return;
    }

    if (key.downArrow) {
      setCursor((c) => Math.min(filtered.length - 1, c + 1));
      return;
    }

    if (key.return && selected) {
      useAppStore.setState({ view: 'task-output', selectedTaskId: selected.id });
      return;
    }

    if (char === 'f' || char === 'F') {
      setFilterActive(true);
      return;
    }

    if ((char === 'k' || char === 'K') && selected?.status === 'running') {
      taskManager.kill(selected.id);
      return;
    }

    if (char === 'd' || char === 'D') {
      const hasDone = tasks.some((t) => t.status !== 'running');
      if (hasDone) setConfirmDelete(true);
      return;
    }
  });

  return (
    <Box flexDirection="column" padding={1}>
      {/* Header */}
      <Box marginBottom={1} justifyContent="space-between">
        <Text color={theme.primary} bold>⚡ Background Tasks</Text>
        <Text color={runningCount > 0 ? theme.success : theme.dim}>
          {runningCount > 0 ? `${runningCount} running` : 'idle'}
          {tasks.length > 0 ? ` · ${tasks.length} total` : ''}
        </Text>
      </Box>

      {/* Filter bar */}
      <Box marginBottom={1}>
        {filterActive ? (
          <Text>Filter: <Text color={theme.warning}>{filterText || ' '}</Text><Text color={theme.warning}>▌</Text></Text>
        ) : (
          <Text dimColor>F: filter · Enter: view output · K: kill · D: clear done · Esc: back</Text>
        )}
      </Box>

      {/* Task list */}
      {filtered.length === 0 ? (
        <Text dimColor>{tasks.length === 0 ? '(no background tasks)' : '(no matches)'}</Text>
      ) : (
        filtered.map((task, i) => {
          const isSelected = i === safeCursor;
          const icon = STATUS_ICON[task.status] || '?';
          const color = statusColor(task.status, theme);

          return (
            <Box key={task.id}>
              <Text bold={isSelected}>{isSelected ? '▶ ' : '  '}</Text>
              <Text color={color}>{icon} </Text>
              <Text bold={isSelected} wrap="truncate">
                {task.label.padEnd(18).slice(0, 18)}
              </Text>
              <Text dimColor wrap="truncate">
                <Text>{'  '}</Text>{homePath(task.cwd).padEnd(20).slice(0, 20)}
              </Text>
              <Text dimColor><Text>{'  '}</Text>{formatElapsed(task)}</Text>
              {task.status !== 'running' && task.exitCode !== undefined && (
                <Text color={task.exitCode === 0 ? theme.success : theme.error}>
                  <Text>{'  '}</Text>[exit: {task.exitCode}]
                </Text>
              )}
              {task.status === 'running' && (
                <Text color={theme.success}><Text>{'  '}</Text>[running]</Text>
              )}
              {task.status === 'killed' && (
                <Text color={theme.warning}><Text>{'  '}</Text>[killed]</Text>
              )}
            </Box>
          );
        })
      )}

      {/* Confirm delete */}
      {confirmDelete && (
        <Box marginTop={1}>
          <Text color={theme.warning}>Remove all completed tasks? (y/n)</Text>
        </Box>
      )}

      <Box marginTop={1}>
        <Text dimColor>
          {safeCursor + 1}/{Math.max(1, filtered.length)}
          {filterText ? `  filter: "${filterText}"` : ''}
        </Text>
      </Box>

      {/* Goal Runs section (SPEC-106 §6) */}
      {recentGoals.length > 0 && (
        <Box flexDirection="column" marginTop={1}>
          <Text color={theme.primary} bold>🎯 Recent Goal Runs</Text>
          {recentGoals.map((goal) => {
            const score = Math.max(0, Math.min(1, goal.progress?.score ?? (goal.status === 'completed' ? 1 : 0)));
            const filled = Math.round(score * 10);
            const bar = `${'█'.repeat(filled)}${'░'.repeat(10 - filled)}`;
            return (
              <Box key={goal.executionId}>
                <Text dimColor>{goal.executionId.slice(0, 8)} </Text>
                <Text color={goal.status === 'completed' ? theme.success : goal.status === 'running' ? theme.primary : goal.status === 'waiting-for-user' ? theme.warning : theme.error}>
                  {goal.status.padEnd(16)}
                </Text>
                <Text dimColor> [{bar}] </Text>
                <Text wrap="truncate">{goal.query}</Text>
              </Box>
            );
          })}
        </Box>
      )}
    </Box>
  );
};
