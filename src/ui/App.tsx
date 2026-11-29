import React, { useEffect, useState, useRef } from 'react';
import { useApp, useInput } from 'ink';
import { useAppStore } from '../store/index.js';
import { useShellEvents } from '../hooks/useShellEvents.js';
import { handleSubmit as cmdHandler, handleSignal as sigHandler, type CommandHandlerDeps } from '../handlers/commandHandler.js';
import { AppShell } from './AppShell.js';
import { THEMES } from './themes.js';
import { checkCrashRecovery, clearSessionState } from '../recovery/SessionRecovery.js';
import { InputEngine } from '../engine/InputEngine.js';
import { syncStagedPromptInput } from '../engine/stagedInput.js';
import { loadConfig } from '../config/UserConfig.js';
import type { InputAction } from '../engine/actions.js';
import { copyRecentShellOutput } from './outputClipboard.js';
import { cancelAllActiveGoals } from '../harness/activeGoals.js';
import { taskManager } from '../tasks/BackgroundTaskManager.js';
import { encodeTerminalKey } from '../pty/interactiveShell.js';

type AppStateView = 'shell' | 'config' | 'history' | 'suggestions' | 'output' | 'tasks' | 'task-output' | 'aliases';

export const App = ({ benchmark: _benchmark }: { benchmark?: boolean } = {}) => {
  const [termHeight, setTermHeight] = useState(process.stdout.rows || 24);
  const { exit: inkExit } = useApp();

  const activeSessionId = useAppStore((s) => s.activeSessionId);
  const sessions = useAppStore((s) => s.sessions);
  const activeSession = sessions.find(s => s.id === activeSessionId) || sessions[0];
  const view = useAppStore((s) => s.view);
  const scrollOffset = useAppStore((s) => s.scrollOffset);
  const stagedInput = useAppStore((s) => s.input);
  const currentThemeName = useAppStore((s) => s.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const { shellsRef, lastShellCmdRef } = useShellEvents(termHeight, setTermHeight);
  const interactive = Boolean(activeSession.isShellInteractive);
  useInput((input, key) => {
    const sequence = encodeTerminalKey(input, key);
    if (sequence) shellsRef.current.get(activeSessionId)?.write(sequence);
  }, { isActive: interactive });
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

  // Views such as history/output/suggestions stage a selected command in the
  // store before returning to the prompt. Keep the InputEngine as the editor,
  // but import that external selection when the shell view becomes active.
  useEffect(() => {
    syncStagedPromptInput(engine, view, stagedInput);
  }, [engine, stagedInput, view]);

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
          cancelAllActiveGoals();
          clearSessionState();
          taskManager.killAll();
          for (const [, shell] of shellsRef.current) {
            try { shell.stop(); } catch {}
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
            import('../modules/clipboard.js').then(({ copyToClipboard }) => {
              if (copyRecentShellOutput(session.history, copyToClipboard)) {
                useAppStore.getState().addHistory({
                  type: 'system',
                  content: '[Clipboard] Copied last output',
                });
              } else {
                useAppStore.getState().addHistory({
                  type: 'system',
                  content: '[Clipboard] Could not copy output to the system clipboard',
                });
              }
            });
          }
          break;
        }
        case 'scroll':
          if (act.amount > 0) useAppStore.getState().scrollUp(act.amount);
          else useAppStore.getState().scrollDown(Math.abs(act.amount));
          break;
        case 'tab': {
          const state = useAppStore.getState();
          if (act.action === 'new') {
            const cwd = state.sessions.find(s => s.id === state.activeSessionId)?.cwd || process.cwd();
            state.addSession(cwd);
          } else if (act.action === 'close') {
            if (state.sessions.length > 1) {
              state.removeSession(state.activeSessionId);
            }
          } else if (act.action === 'next' || act.action === 'prev') {
            if (state.sessions.length > 1) {
              const curIdx = state.sessions.findIndex(s => s.id === state.activeSessionId);
              const nextIdx = act.action === 'next'
                ? (curIdx + 1) % state.sessions.length
                : (curIdx - 1 + state.sessions.length) % state.sessions.length;
              state.setActiveSession(state.sessions[nextIdx].id);
            }
          } else if (act.action === 'switch' && act.index) {
            const target = state.sessions[act.index - 1];
            if (target) {
              state.setActiveSession(target.id);
            }
          }
          break;
        }
      }
    }
  };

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
        ? `[Session] Restored ${savedState.sessions.length} session(s) (history >1h unavailable)`
        : `[Session] Restored ${savedState.sessions.length} session(s), ${totalHistory} commands in history.`,
    });
  }, []);

  if (interactive) return null;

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
