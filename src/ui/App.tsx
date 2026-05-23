import React, { useState, useMemo, useEffect } from 'react';

import { useAppStore } from '../store/index.js';
import { ProjectAnalyzer } from '../analyzer/ProjectAnalyzer.js';
import { useShellEvents } from '../hooks/useShellEvents.js';
import { handleSubmit as cmdHandler, handleSignal as sigHandler, CommandHandlerDeps } from '../handlers/commandHandler.js';
import { AppShell } from './AppShell.js';
import { THEMES } from './themes.js';
import { checkCrashRecovery } from '../recovery/SessionRecovery.js';

export const App = ({ benchmark }: { benchmark?: boolean } = {}) => {
  const [termHeight, setTermHeight] = useState(process.stdout.rows || 24);

  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const sessions = useAppStore((state) => state.sessions);
  const activeSession = sessions.find(s => s.id === activeSessionId) || sessions[0];
  const view = useAppStore((state) => state.view);
  const scrollOffset = useAppStore((state) => state.scrollOffset);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const cwd = useAppStore((state) => state.cwd);
  const projectContext = useMemo(() => ProjectAnalyzer.getContext(cwd), [cwd]);

  // Shell events: PTY lifecycle, data buffering, exit code handling
  const { shellsRef, lastShellCmdRef } = useShellEvents(termHeight, setTermHeight);

  // Command handler deps
  const commandDeps: CommandHandlerDeps = { shellsRef, lastShellCmdRef };

  const handleSubmit = async (cmd: string) => cmdHandler(cmd, commandDeps);
  const handleSignal = (signal: string) => sigHandler(signal, shellsRef, activeSessionId);

  // Crash recovery: detect if lens previously crashed and restore sessions
  useEffect(() => {
    const recovery = checkCrashRecovery();
    if (!recovery || recovery.isStale) return;

    const store = useAppStore.getState();
    const { state } = recovery;

    // Restore recovered sessions (skip default which already exists)
    const existingIds = new Set(store.sessions.map(s => s.id));
    const idMapping: Record<string, string> = {};

    for (const saved of state.sessions) {
      if (existingIds.has(saved.id)) {
        idMapping[saved.id] = saved.id;
        continue;
      }
      const newId = store.addSession(saved.cwd);
      idMapping[saved.id] = newId;
      // Rename to match saved session name
      const curSessions = useAppStore.getState().sessions;
      useAppStore.setState({
        sessions: curSessions.map(s =>
          s.id === newId ? { ...s, name: saved.name } : s
        ),
      });
    }

    // Restore active session via ID mapping
    const restoredActiveId = idMapping[state.activeSessionId];
    if (restoredActiveId) {
      store.setActiveSession(restoredActiveId);
    }

    store.addHistory({
      type: 'system',
      content: `[Recovery] Ripristinate ${state.sessions.length} sessioni dal crash precedente.`,
    });
  }, []);

  return (
    <AppShell
      theme={theme}
      termHeight={termHeight}
      sessions={sessions}
      activeSessionId={activeSessionId}
      view={view}
      history={activeSession.history}
      scrollOffset={scrollOffset}
      handleSubmit={handleSubmit}
      handleSignal={handleSignal}
    />
  );
};
