import React, { useEffect, useState, useRef } from 'react';
import { useApp } from 'ink';
import { useAppStore } from '../store/index.js';
import { useShellEvents } from '../hooks/useShellEvents.js';
import { handleSubmit as cmdHandler, handleSignal as sigHandler, type CommandHandlerDeps } from '../handlers/commandHandler.js';
import { AppShell } from './AppShell.js';
import { THEMES } from './themes.js';
import { checkCrashRecovery, clearSessionState } from '../recovery/SessionRecovery.js';
import { InputEngine } from '../engine/InputEngine.js';
import { loadConfig } from '../config/UserConfig.js';
import type { InputAction } from '../engine/actions.js';

type AppStateView = 'shell' | 'config' | 'history' | 'suggestions' | 'output' | 'tasks' | 'task-output' | 'aliases';

export const App = ({ benchmark: _benchmark }: { benchmark?: boolean } = {}) => {
  const [termHeight, setTermHeight] = useState(process.stdout.rows || 24);
  const { exit: inkExit } = useApp();

  const activeSessionId = useAppStore((s) => s.activeSessionId);
  const sessions = useAppStore((s) => s.sessions);
  const activeSession = sessions.find(s => s.id === activeSessionId) || sessions[0];
  const view = useAppStore((s) => s.view);
  const scrollOffset = useAppStore((s) => s.scrollOffset);
  const currentThemeName = useAppStore((s) => s.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const { shellsRef, lastShellCmdRef } = useShellEvents(termHeight, setTermHeight);
  const commandDeps: CommandHandlerDeps = { shellsRef, lastShellCmdRef };
  const handleSubmit = async (cmd: string) => cmdHandler(cmd, commandDeps);
  const handleSignal = (signal: string) => sigHandler(signal, shellsRef, activeSessionId);

  // ── InputEngine ──
  const userConfig = loadConfig();
  const engineRef = useRef<InputEngine | null>(null);
  if (!engineRef.current) {
    engineRef.current = new InputEngine({
      historySource: () => useAppStore.getState().commandHistory,
      keybindings: userConfig.keybindings,
    });
  }
  const engine = engineRef.current;

  const handleInputAction = (actions: InputAction[]) => {
    for (const act of actions) {
      switch (act.type) {
        case 'submit':
          useAppStore.getState().addCommandHistory(act.text);
          useAppStore.getState().resetScroll();
          handleSubmit(act.text);
          break;
        case 'signal':
          handleSignal(act.signal);
          break;
        case 'exit':
          clearSessionState();
          for (const [, shell] of shellsRef.current) {
            try { shell.kill(); } catch {}
          }
          inkExit();
          setTimeout(() => process.exit(0), 100);
          break;
        case 'navigate':
          useAppStore.setState({ view: act.view as AppStateView });
          break;
        case 'copy-output': {
          const state = useAppStore.getState();
          const session = state.sessions.find(s => s.id === state.activeSessionId);
          if (session) {
            const text = session.history
              .filter(h => h.type === 'shell')
              .slice(-20)
              .map(h => h.content)
              .join('\n');
            if (text.trim()) {
              import('../modules/clipboard.js').then(({ copyToClipboard }) => {
                if (copyToClipboard(text)) {
                  useAppStore.getState().addHistory({
                    type: 'system',
                    content: '[Clipboard] Copied last output',
                  });
                }
              });
            }
          }
          break;
        }
        case 'scroll':
          if (act.amount > 0) useAppStore.getState().scrollUp(act.amount);
          else useAppStore.getState().scrollDown(Math.abs(act.amount));
          break;
      }
    }
  };

  // ── Sync ContextParser mode when input changes (cancellable) ──
  const inputSnapshot = engine.getSnapshot().input;
  const modeSyncIdRef = useRef(0);
  useEffect(() => {
    const id = ++modeSyncIdRef.current;
    if (inputSnapshot) {
      import('../modules/ContextParser.js').then(({ ContextParser }) => {
        ContextParser.isShellCommand(inputSnapshot).then((isShell) => {
          if (id === modeSyncIdRef.current) {
            engine.setMode(isShell ? 'shell' : 'ai');
          }
        });
      });
    } else {
      engine.setMode('shell');
    }
  }, [inputSnapshot]);

  // ── Sync shell busy state from store ──
  useEffect(() => {
    const unsub = useAppStore.subscribe(
      (s, prevS) => {
        const busy = s.sessions.find(se => se.id === s.activeSessionId)?.isShellBusy;
        const prevBusy = prevS.sessions.find(se => se.id === prevS.activeSessionId)?.isShellBusy;
        if (busy !== prevBusy) engine.setShellBusy(busy ?? false);
      },
    );
    return unsub;
  }, [engine]);

  // ── Sync ghost text + hints when input changes ──
  const commandHistory = useAppStore((s) => s.commandHistory);
  const cwd = useAppStore((s) => s.cwd);

  useEffect(() => {
    const input = inputSnapshot;
    if (input.length > 0 && !input.endsWith(' ')) {
      const match = [...commandHistory].reverse().find(
        (cmd) => cmd.startsWith(input) && cmd !== input,
      );
      engine.setGhostText(match ? match.slice(input.length) : '');
    } else {
      engine.setGhostText('');
    }

    import('../modules/ContextParser.js').then(({ ContextParser }) => {
      const hints = ContextParser.getHints(input, cwd, commandHistory);
      engine.setHints(hints);
    });
  }, [inputSnapshot, commandHistory, cwd]);

  // ── Sync aiFixSuggestion from store ──
  const aiFixSuggestion = useAppStore((s) => s.aiFixSuggestion);
  useEffect(() => {
    engine.setPendingFix(aiFixSuggestion);
  }, [aiFixSuggestion]);

  // ── Sync pendingOrchestrationPlan from store ──
  const pendingOrchestrationPlan = useAppStore((s) => s.pendingOrchestrationPlan);
  useEffect(() => {
    engine.setPendingPlan(pendingOrchestrationPlan);
  }, [pendingOrchestrationPlan]);

  // ── Restore sessions from disk (crash or clean restart) ──
  useEffect(() => {
    const result = checkCrashRecovery();
    if (!result) return;

    const { state: savedState, isStale } = result;

    const store = useAppStore.getState();
    const existingIds = new Set(store.sessions.map(s => s.id));
    const idMapping: Record<string, string> = {};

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

    // Restore commandHistory
    if (savedState.commandHistory?.length) {
      useAppStore.setState({
        commandHistory: savedState.commandHistory,
        historyIndex: savedState.commandHistory.length,
      });
    }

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
      engine={engine}
      onInputAction={handleInputAction}
    />
  );
};
