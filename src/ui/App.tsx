import React, { useState, useEffect } from 'react';

import { useAppStore } from '../store/index.js';
import { useShellEvents } from '../hooks/useShellEvents.js';
import { handleSubmit as cmdHandler, handleSignal as sigHandler, CommandHandlerDeps } from '../handlers/commandHandler.js';
import { AppShell } from './AppShell.js';
import { THEMES } from './themes.js';
import { loadSessionState } from '../recovery/SessionRecovery.js';

export const App = ({ benchmark: _benchmark }: { benchmark?: boolean } = {}) => {
  const [termHeight, setTermHeight] = useState(process.stdout.rows || 24);

  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const sessions = useAppStore((state) => state.sessions);
  const activeSession = sessions.find(s => s.id === activeSessionId) || sessions[0];
  const view = useAppStore((state) => state.view);
  const scrollOffset = useAppStore((state) => state.scrollOffset);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  // Shell events: PTY lifecycle, data buffering, exit code handling
  const { shellsRef, lastShellCmdRef } = useShellEvents(termHeight, setTermHeight);

  // Command handler deps
  const commandDeps: CommandHandlerDeps = { shellsRef, lastShellCmdRef };

  const handleSubmit = async (cmd: string) => cmdHandler(cmd, commandDeps);
  const handleSignal = (signal: string) => sigHandler(signal, shellsRef, activeSessionId);
  const handleWrite = (text: string) => {
    const shell = shellsRef.current.get(activeSessionId);
    if (shell) shell.write(text);
  };

  // Restore sessions from disk on every startup
  useEffect(() => {
    const savedState = loadSessionState();
    if (!savedState) return;

    const store = useAppStore.getState();
    const existingIds = new Set(store.sessions.map(s => s.id));
    const idMapping: Record<string, string> = {};
    const oneHour = 3600_000;
    const isStale = Date.now() - savedState.timestamp > oneHour;

    for (const saved of savedState.sessions) {
      if (existingIds.has(saved.id)) {
        idMapping[saved.id] = saved.id;
        const curSessions = useAppStore.getState().sessions;
        useAppStore.setState({
          sessions: curSessions.map(s =>
            s.id === saved.id
              ? { ...s, history: isStale ? [] : (saved.history || []) }
              : s
          ),
        });
        continue;
      }
      const newId = store.addSession(saved.cwd);
      idMapping[saved.id] = newId;
      const curSessions = useAppStore.getState().sessions;
      useAppStore.setState({
        sessions: curSessions.map(s =>
          s.id === newId
            ? { ...s, name: saved.name, history: isStale ? [] : (saved.history || []) }
            : s
        ),
      });
    }

    const restoredActiveId = idMapping[savedState.activeSessionId];
    if (restoredActiveId) store.setActiveSession(restoredActiveId);

    const totalHistory = savedState.sessions.reduce((n, s) => n + (s.history?.length || 0), 0);
    store.addHistory({
      type: 'system',
      content: isStale
        ? `[Session] Ripristinate ${savedState.sessions.length} sessioni (history >1h non disponibile)`
        : `[Session] Ripristinate ${savedState.sessions.length} sessioni, ${totalHistory} comandi in cronologia.`,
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
      handleWrite={handleWrite}
    />
  );
};
