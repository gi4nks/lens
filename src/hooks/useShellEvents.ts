import { useEffect, useRef } from 'react';
import fs from 'fs';
import path from 'path';
import os from 'os';

import { ShellManager } from '../pty/ShellManager.js';
import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { historyManager } from '../history/HistoryManager.js';
import { redactHistoryText } from '../history/redaction.js';
import { lensDB } from '../db/LensDB.js';
import { useAppStore } from '../store/index.js';
import { wireTaskManagerToStore } from '../tasks/BackgroundTaskManager.js';
import { registerBuiltinCommands } from '../commands/index.js';
import { aliasManager } from '../alias/AliasManager.js';
import { scheduleSessionStateSave } from '../recovery/SessionRecovery.js';
import { taskTracker } from '../modules/TaskTracker.js';
import { pluginRegistry, loadPluginsFromDisk } from '../plugins/PluginSystem.js';
import { helloPlugin } from '../plugins/examples/hello.js';
import { gitStatusPlugin } from '../plugins/examples/git-status.js';
import { aliasPlugin } from '../plugins/built-in/alias-plugin.js';
import { safetyPlugin } from '../plugins/built-in/safety-plugin.js';
import { memoryPlugin } from '../plugins/built-in/memory-plugin.js';
import { projectAnalyzerPlugin } from '../plugins/built-in/project-analyzer-plugin.js';
import { proactiveSuggestionsPlugin } from '../plugins/built-in/proactive-suggestions-plugin.js';
import { extractPrompt, stripPrompt } from '../pty/PromptParser.js';
import { OutputSpill } from '../pty/OutputSpill.js';
import { cancelActiveGoal } from '../harness/activeGoals.js';

const FLUSH_INTERVAL_MS = 50;
const MAX_HISTORY_LINES = 500;
const OUTPUT_SPILL_DIR = path.join(os.homedir(), '.lens', 'spill');

export function useShellEvents(termHeight: number, setTermHeight: (h: number) => void) {
  const shellsRef = useRef<Map<string, ShellManager>>(new Map());
  type SessionRuntime = {
    lastCommand: string | null;
    ptyBuffer: string;
    cmdOutput: string;
    pendingLines: { type: 'shell'; content: string; command: string | undefined }[];
    lineCount: number;
    spillWriter: OutputSpill | null;
    spillPath: string;
    listenersAttached: boolean;
    cleanup?: () => void;
  };
  const runtimesRef = useRef<Map<string, SessionRuntime>>(new Map());
  const runtimeFor = (id: string): SessionRuntime => {
    let runtime = runtimesRef.current.get(id);
    if (!runtime) {
      const spillDir = path.join(OUTPUT_SPILL_DIR, id);
      fs.mkdirSync(spillDir, { recursive: true });
      runtime = { lastCommand: null, ptyBuffer: '', cmdOutput: '', pendingLines: [], lineCount: 0, spillWriter: null, spillPath: path.join(spillDir, `${Date.now()}.log`), listenersAttached: false };
      runtimesRef.current.set(id, runtime);
    }
    return runtime;
  };
  // Command submission always writes to the currently selected session; PTY
  // listeners retain the command in their own session runtime.
  const lastShellCmdRef = {
    get current() { return runtimeFor(useAppStore.getState().activeSessionId).lastCommand; },
    set current(value: string | null) { runtimeFor(useAppStore.getState().activeSessionId).lastCommand = value; },
  } as React.MutableRefObject<string | null>;

  // Bootstrap: register commands (fast), defer history I/O for startup speed
  useEffect(() => {
    registerBuiltinCommands();
    useAppStore.getState().setAliases(aliasManager.list());
    wireTaskManagerToStore();

    // Welcome message on first run
    const welcomeFile = path.join(os.homedir(), '.lens', '.welcome_shown');
    if (!fs.existsSync(welcomeFile)) {
      try {
        fs.mkdirSync(path.join(os.homedir(), '.lens'), { recursive: true });
        fs.writeFileSync(welcomeFile, '1');
        useAppStore.getState().addHistory({ type: 'system', content: 'Welcome to Lens! Type /help for commands, or just type a shell command to begin.' });
        useAppStore.getState().addHistory({ type: 'system', content: '  /gpt <query> — ask AI  ·  /models — list models  ·  /config — settings' });
        useAppStore.getState().addHistory({ type: 'system', content: '  Ctrl+R — search history  ·  Ctrl+Shift+C — copy output' });
        useAppStore.getState().addHistory({ type: 'system', content: '  ❯ = shell  ·  ✦ AI = AI mode (auto-detected)' });
      } catch {}
    }
    pluginRegistry.register(helloPlugin);
    pluginRegistry.register(gitStatusPlugin);
    pluginRegistry.register(aliasPlugin);
    pluginRegistry.register(safetyPlugin);
    pluginRegistry.register(memoryPlugin);
    pluginRegistry.register(projectAnalyzerPlugin);
    pluginRegistry.register(proactiveSuggestionsPlugin);
    loadPluginsFromDisk();
    setTimeout(() => {
      historyManager.bootstrapFromShell();
      const cmds = historyManager.loadCommandHistory(100);
      if (cmds.length > 0) {
        useAppStore.setState({ commandHistory: cmds, historyIndex: cmds.length });
      }
    }, 0);
  }, []);

  // Terminal resize
  useEffect(() => {
    const handleResize = () => {
      setTermHeight(process.stdout.rows);
      shellsRef.current.forEach(shell => {
        shell.resize(process.stdout.columns || 80, process.stdout.rows || 24);
      });
    };
    process.stdout.on('resize', handleResize);
    return () => { process.stdout.off('resize', handleResize); };
  }, [setTermHeight]);

  // Manage Shell instances for each session + persist state
  const sessions = useAppStore((state) => state.sessions);
  useEffect(() => {
    sessions.forEach(session => {
      if (!shellsRef.current.has(session.id)) {
        const shell = new ShellManager();
        shell.start(session.cwd !== process.cwd() ? session.cwd : undefined);
        shellsRef.current.set(session.id, shell);
      }
    });

    shellsRef.current.forEach((shell, id) => {
      if (!sessions.find(s => s.id === id)) {
        cancelActiveGoal(id);
        runtimesRef.current.get(id)?.cleanup?.();
        runtimesRef.current.delete(id);
        shell.stop();
        shellsRef.current.delete(id);
      }
    });
  }, [sessions]);

  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const commandHistory = useAppStore((state) => state.commandHistory);

  // Persist session state on changes (create, close, switch)
  useEffect(() => {
    scheduleSessionStateSave(sessions, activeSessionId, commandHistory);
  }, [sessions.length, activeSessionId, commandHistory]);

  // Wire events for the active shell
  useEffect(() => {
    const shell = shellsRef.current.get(activeSessionId);
    if (!shell) return;
    const runtime = runtimeFor(activeSessionId);
    if (runtime.listenersAttached) return;

    const flushPending = () => {
      if (runtime.pendingLines.length > 0) {
        const batch = runtime.pendingLines.splice(0);
        useAppStore.getState().addHistoryBatchToSession(activeSessionId, batch);
      }
    };

    const flushTimer = setInterval(flushPending, FLUSH_INTERVAL_MS);
    const spillPath = runtime.spillPath;

    const onData = (data: string) => {
      useAppStore.getState().setSessionShellBusy(activeSessionId, shell.isBusy);
      if (shell.isInteractive) return;
      runtime.ptyBuffer += data;

      if (runtime.ptyBuffer.includes('\n')) {
        const lines = runtime.ptyBuffer.split('\n');
        runtime.ptyBuffer = lines.pop() || '';
        const cmd = runtime.lastCommand;
        let echoChecked = false;

        for (const rawLine of lines) {
          if (rawLine.trim().length === 0) continue;
      if (cmd && !echoChecked) {
        echoChecked = true;
        const cleanLine = rawLine
          .replace(/\x1B\[[0-9;?]*[a-zA-Z]/g, '')
          .replace(/\x1B[=>]/g, '')
          .replace(/\x1B\][^\x07]*\x07/g, '')
          .trim();
        if (cleanLine === cmd || cleanLine.endsWith(cmd)) continue;
      }

      // Detect shell prompt (when no command is active)
      if (!cmd) {
        const prompt = extractPrompt(rawLine + '\n');
        if (prompt) {
          useAppStore.setState(state => ({
            sessions: state.sessions.map(s => s.id === activeSessionId ? { ...s, shellPrompt: prompt } : s)
          }));
          continue;
        }
      }

      runtime.cmdOutput += rawLine + '\n';
          runtime.lineCount++;

          if (runtime.lineCount <= MAX_HISTORY_LINES) {
            runtime.pendingLines.push({ type: 'shell', content: rawLine, command: cmd ?? undefined });
          } else if (!runtime.spillWriter) {
            runtime.spillWriter = new OutputSpill(spillPath);
            runtime.spillWriter.append(rawLine, runtime.cmdOutput);
            useAppStore.getState().addHistoryToSession(activeSessionId, {
              type: 'system',
              content: `[Output truncated — showing last ${MAX_HISTORY_LINES} lines. Full log: ${spillPath}]`,
            });
          } else {
            runtime.spillWriter.append(rawLine, runtime.cmdOutput);
          }
        }

        // Post-loop: check if the last pending line is a prompt (when cmd is active)
        if (cmd && runtime.pendingLines.length > 0) {
          const last = runtime.pendingLines[runtime.pendingLines.length - 1];
          const prompt = extractPrompt(last.content + '\n');
          if (prompt) {
            useAppStore.setState(state => ({
              sessions: state.sessions.map(s => s.id === activeSessionId ? { ...s, shellPrompt: prompt } : s)
            }));
          }
        }
      }
    };

    const onCwd = (newCwd: string) => {
      useAppStore.getState().setSessionCwd(activeSessionId, newCwd);
    };

    const onInteractive = (interactive: boolean) => {
      useAppStore.getState().setSessionShellInteractive(activeSessionId, interactive);
    };
    const onInteractiveData = (data: string) => {
      if (useAppStore.getState().activeSessionId === activeSessionId) process.stdout.write(data);
    };

    const onShellExit = (code: number) => {
      const store = useAppStore.getState();
      if (!store.sessions.some(session => session.id === activeSessionId)) return;
      store.setSessionShellBusy(activeSessionId, false);
      store.addHistoryToSession(activeSessionId, {
        type: 'system',
        content: `[Shell] This session's shell exited with code ${code}. Close this tab or create a new one to continue.`,
      });
    };

    const onExitCode = async (code: number) => {
      // Flush any remaining pending lines
      if (runtime.pendingLines.length > 0) {
        const batch = runtime.pendingLines.splice(0);
        useAppStore.getState().addHistoryBatchToSession(activeSessionId, batch);
      }

      // Close spill stream
      await runtime.spillWriter?.finish();
      runtime.spillWriter = null;
      runtime.lineCount = 0;

      useAppStore.getState().setSessionShellBusy(activeSessionId, false);
      if (runtime.ptyBuffer.length > 0) {
        if (runtime.ptyBuffer.trim().length > 0) {
          const prompt = extractPrompt(runtime.ptyBuffer);
          if (prompt) {
            useAppStore.setState(state => ({
              sessions: state.sessions.map(s => s.id === activeSessionId ? { ...s, shellPrompt: prompt } : s)
            }));
          } else {
            runtime.cmdOutput += runtime.ptyBuffer;
            useAppStore.getState().addHistoryToSession(activeSessionId, {
              type: 'shell',
              content: runtime.ptyBuffer,
              command: runtime.lastCommand ?? undefined,
            });
          }
        }
        runtime.ptyBuffer = '';
      }

      const cmd = runtime.lastCommand;
      const outputRaw = runtime.cmdOutput;
      runtime.cmdOutput = '';

      // Strip trailing prompt from output before using for history/DB
      const promptExtracted = extractPrompt(outputRaw);
      if (promptExtracted) {
        useAppStore.setState(state => ({
          sessions: state.sessions.map(s => s.id === activeSessionId ? { ...s, shellPrompt: promptExtracted } : s)
        }));
      }
      const output = stripPrompt(outputRaw);

      if (cmd !== null) {
        const safeCommand = redactHistoryText(cmd, true);
        const safeOutput = redactHistoryText(output);
        historyManager.append({ userInput: cmd, mode: 'shell', executedCommand: cmd, exitCode: code });

        let embeddingBuffer: Buffer | undefined;
        try {
          const store = useAppStore.getState();
          const provider = createProvider(store.provider, {
            model: store.model,
            apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
            endpoint: resolveProviderEndpoint(store.provider, store),
          });
          const vector = await provider.embed(safeCommand);
          if (vector.length > 0) embeddingBuffer = Buffer.from(new Float32Array(vector).buffer);
        } catch {}

        const session = useAppStore.getState().sessions.find(s => s.id === activeSessionId);
        // SPEC-105: a harness goal in progress keeps the task active (goal wins).
        taskTracker.processCommand(safeCommand, session?.cwd || '', code, useAppStore.getState().harness.activeGoal);

        lensDB.append({
          command: safeCommand,
          output: safeOutput.slice(-4000),
          exit_code: code,
          cwd: session?.cwd || '',
          timestamp: Date.now(),
          embedding: embeddingBuffer,
        });

        if (code !== 0) {
          // Extract error context from output
          const errorKeywords = /error|fail|not found|denied|refused|not exist|cannot|unable|permission|enoent|eacces|econnrefused|errno|warning|npm err/i;
          const errorLines = output
            .split('\n')
            .filter(line => errorKeywords.test(line))
            .slice(0, 5)
            .map(l => l.trim())
            .filter(l => l.length > 0);
          if (errorLines.length > 0) {
            useAppStore.getState().addHistoryToSession(activeSessionId, {
              type: 'system',
              content: `⚠️ ${errorLines.join(' | ')}`,
            });
          }

          // AI fix suggestion (memory matching is now handled by memory plugin)
          const fixPrompt = `The command "${safeCommand}" failed with exit code ${code}.
Output:
${safeOutput.slice(-2000)}

Analyze the error and suggest EXACTLY ONE command to fix it. Reply ONLY with the command in the format: FIX_COMMAND: <command>`;
          try {
            const store = useAppStore.getState();
            const activeProvider = createProvider(store.provider, {
              model: store.model,
              apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
              endpoint: resolveProviderEndpoint(store.provider, store),
            });
            const stream = activeProvider.streamChat([{ role: 'user', content: fixPrompt }]);
            let full = '';
            for await (const chunk of stream) full += chunk;
            const match = full.match(/FIX_COMMAND:\s*(.+)/);
            if (match && match[1]) {
              const fixCmd = match[1].trim();
              if (useAppStore.getState().activeSessionId === activeSessionId) {
                useAppStore.getState().setAiFixSuggestion(fixCmd);
              }
              // Save the fix for future memory matches
              lensDB.saveMemory({
                command: cmd,
                error_output: output.slice(0, 2000),
                fix_command: fixCmd,
                cwd: session?.cwd || '',
              });
            }
          } catch {}
        } else {
          if (useAppStore.getState().activeSessionId === activeSessionId) {
            useAppStore.getState().setAiFixSuggestion(null);
          }
        }

        // Plugin hooks
        const ctx = {
          command: safeCommand,
          exitCode: code,
          output: safeOutput.slice(0, 2000),
          cwd: session?.cwd || '',
          history: session?.history || [],
        };
        pluginRegistry.dispatchOutput(ctx);
        const pluginSuggestions = pluginRegistry.dispatchSuggest(ctx);
        if (pluginSuggestions.length > 0) {
          useAppStore.getState().addHistoryToSession(activeSessionId, {
            type: 'system',
            content: pluginSuggestions.slice(0, 2).map(s => `[Plugin] ${s.description}: ${s.cmd}`).join('\n'),
          });
        }

        runtime.lastCommand = null;
      }

      // Persist session state after every command
      const store = useAppStore.getState();
      scheduleSessionStateSave(store.sessions, store.activeSessionId, store.commandHistory);
    };

    shell.on('data', onData);
    shell.on('interactive', onInteractive);
    shell.on('interactiveData', onInteractiveData);
    shell.on('cwd', onCwd);
    shell.on('exitCode', onExitCode);
    shell.on('exit', onShellExit);

    runtime.listenersAttached = true;
    // Keep listeners alive when the user switches tabs. Each shell has an
    // isolated runtime and writes its output into its own session history.
    runtime.cleanup = () => {
      clearInterval(flushTimer);
      flushPending();
      runtime.spillWriter?.close();
      runtime.spillWriter = null;
      shell.off('data', onData);
      shell.off('interactive', onInteractive);
      shell.off('interactiveData', onInteractiveData);
      shell.off('cwd', onCwd);
      shell.off('exitCode', onExitCode);
      shell.off('exit', onShellExit);
      runtime.listenersAttached = false;
    };
  }, [activeSessionId]);

  useEffect(() => () => {
    for (const runtime of runtimesRef.current.values()) {
      runtime.cleanup?.();
    }
  }, []);

  return { shellsRef, lastShellCmdRef };
}
