import { useEffect, useRef } from 'react';
import fs from 'fs';
import path from 'path';
import os from 'os';

import { ShellManager } from '../pty/ShellManager.js';
import { createProvider } from '../ai/Provider.js';
import { historyManager } from '../history/HistoryManager.js';
import { lensDB } from '../db/LensDB.js';
import { useAppStore } from '../store/index.js';
import { wireTaskManagerToStore } from '../tasks/BackgroundTaskManager.js';
import { registerBuiltinCommands } from '../commands/index.js';
import { aliasManager } from '../alias/AliasManager.js';
import { saveSessionState } from '../recovery/SessionRecovery.js';
import { getProactiveSuggestion } from '../db/LensDB.js';
import { taskTracker } from '../modules/TaskTracker.js';
import { pluginRegistry } from '../plugins/PluginSystem.js';
import { helloPlugin } from '../plugins/examples/hello.js';
import { gitStatusPlugin } from '../plugins/examples/git-status.js';
import { extractPrompt, stripPrompt } from '../pty/PromptParser.js';

const FLUSH_INTERVAL_MS = 50;
const MAX_HISTORY_LINES = 500;
const OUTPUT_SPILL_DIR = path.join(os.homedir(), '.lens', 'spill');

export function useShellEvents(termHeight: number, setTermHeight: (h: number) => void) {
  const shellsRef = useRef<Map<string, ShellManager>>(new Map());
  const lastShellCmdRef = useRef<string | null>(null);
  const ptyBufferRef = useRef('');
  const cmdOutputRef = useRef('');
  const pendingLinesRef = useRef<{ type: 'shell'; content: string; command: string | undefined }[]>([]);
  const flushTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const lineCountRef = useRef(0);
  const spillStreamRef = useRef<fs.WriteStream | null>(null);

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
        shell.stop();
        shellsRef.current.delete(id);
      }
    });
  }, [sessions]);

  const activeSessionId = useAppStore((state) => state.activeSessionId);

  // Persist session state on changes (create, close, switch)
  useEffect(() => {
    saveSessionState(sessions, activeSessionId);
  }, [sessions.length, activeSessionId]);

  // Wire events for the active shell
  useEffect(() => {
    const shell = shellsRef.current.get(activeSessionId);
    if (!shell) return;

    const flushPending = () => {
      if (pendingLinesRef.current.length > 0) {
        const batch = pendingLinesRef.current.splice(0);
        useAppStore.getState().addHistoryBatch(batch);
      }
    };

    const flushTimer = setInterval(flushPending, FLUSH_INTERVAL_MS);
    flushTimerRef.current = flushTimer;

    // Start a new spill file for this command
    const spillDir = path.join(OUTPUT_SPILL_DIR, activeSessionId);
    fs.mkdirSync(spillDir, { recursive: true });
    const spillPath = path.join(spillDir, `${Date.now()}.log`);
    lineCountRef.current = 0;

    const onData = (data: string) => {
      if (activeSessionId !== useAppStore.getState().activeSessionId) return;

      useAppStore.getState().setShellBusy(shell.isBusy);
      ptyBufferRef.current += data;

      if (ptyBufferRef.current.includes('\n')) {
        const lines = ptyBufferRef.current.split('\n');
        ptyBufferRef.current = lines.pop() || '';
        const cmd = lastShellCmdRef.current;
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
          const sid = useAppStore.getState().activeSessionId;
          useAppStore.setState(state => ({
            sessions: state.sessions.map(s => s.id === sid ? { ...s, shellPrompt: prompt } : s)
          }));
          continue;
        }
      }

      cmdOutputRef.current += rawLine + '\n';
          lineCountRef.current++;

          if (lineCountRef.current <= MAX_HISTORY_LINES) {
            pendingLinesRef.current.push({ type: 'shell', content: rawLine, command: cmd ?? undefined });
          }
        }

        // Spill excess to disk
        if (lineCountRef.current > MAX_HISTORY_LINES && !spillStreamRef.current) {
          spillStreamRef.current = fs.createWriteStream(spillPath, { flags: 'a' });
          useAppStore.getState().addHistory({
            type: 'system',
            content: `[Output truncated — showing last ${MAX_HISTORY_LINES} lines. Full log: ${spillPath}]`,
          });
        }
        if (spillStreamRef.current) {
          for (const rawLine of lines) {
            if (rawLine.trim().length > 0) {
              spillStreamRef.current.write(rawLine + '\n');
            }
          }
        }

        // Post-loop: check if the last pending line is a prompt (when cmd is active)
        if (cmd && pendingLinesRef.current.length > 0) {
          const last = pendingLinesRef.current[pendingLinesRef.current.length - 1];
          const prompt = extractPrompt(last.content + '\n');
          if (prompt) {
            pendingLinesRef.current.pop();
            const sid = useAppStore.getState().activeSessionId;
            useAppStore.setState(state => ({
              sessions: state.sessions.map(s => s.id === sid ? { ...s, shellPrompt: prompt } : s)
            }));
          }
        }
      }
    };

    const onCwd = (newCwd: string) => {
      if (activeSessionId === useAppStore.getState().activeSessionId) {
        useAppStore.getState().setCwd(newCwd);
      }
    };

    const onExitCode = async (code: number) => {
      if (activeSessionId !== useAppStore.getState().activeSessionId) return;

      // Flush any remaining pending lines
      if (pendingLinesRef.current.length > 0) {
        const batch = pendingLinesRef.current.splice(0);
        useAppStore.getState().addHistoryBatch(batch);
      }

      // Close spill stream
      if (spillStreamRef.current) {
        spillStreamRef.current.end();
        spillStreamRef.current = null;
      }
      lineCountRef.current = 0;

      useAppStore.getState().setShellBusy(false);
      if (ptyBufferRef.current.length > 0) {
        if (ptyBufferRef.current.trim().length > 0) {
          const prompt = extractPrompt(ptyBufferRef.current);
          if (prompt) {
            const sid = useAppStore.getState().activeSessionId;
            useAppStore.setState(state => ({
              sessions: state.sessions.map(s => s.id === sid ? { ...s, shellPrompt: prompt } : s)
            }));
          } else {
            cmdOutputRef.current += ptyBufferRef.current;
            useAppStore.getState().addHistory({
              type: 'shell',
              content: ptyBufferRef.current,
              command: lastShellCmdRef.current ?? undefined,
            });
          }
        }
        ptyBufferRef.current = '';
      }

      const cmd = lastShellCmdRef.current;
      const outputRaw = cmdOutputRef.current;
      cmdOutputRef.current = '';

      // Strip trailing prompt from output before using for history/DB
      const promptExtracted = extractPrompt(outputRaw);
      if (promptExtracted) {
        const sid = useAppStore.getState().activeSessionId;
        useAppStore.setState(state => ({
          sessions: state.sessions.map(s => s.id === sid ? { ...s, shellPrompt: promptExtracted } : s)
        }));
      }
      const output = stripPrompt(outputRaw);

      if (cmd !== null) {
        historyManager.append({ userInput: cmd, mode: 'shell', executedCommand: cmd, exitCode: code });

        let embeddingBuffer: Buffer | undefined;
        try {
          const store = useAppStore.getState();
          const provider = createProvider(store.provider, {
            model: store.model,
            apiKey: store.apiKeys[store.provider],
            endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
          });
          const vector = await provider.embed(cmd);
          if (vector.length > 0) embeddingBuffer = Buffer.from(new Float32Array(vector).buffer);
        } catch {}

        const session = useAppStore.getState().sessions.find(s => s.id === activeSessionId);
        taskTracker.processCommand(cmd, session?.cwd || '', code);

        lensDB.append({
          command: cmd,
          output: output.slice(-4000),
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
            useAppStore.getState().addHistory({
              type: 'system',
              content: `⚠️ ${errorLines.join(' | ')}`,
            });
          }

          // Save to memory for future recall
          lensDB.saveMemory({
            command: cmd,
            error_output: output.slice(0, 2000),
            cwd: session?.cwd || '',
          });

          // Check memory for similar previous failures
          const memoryMatch = lensDB.findMemoryMatch(cmd, output);
          if (memoryMatch && memoryMatch.fix_command) {
            lensDB.bumpMemoryHit(memoryMatch.id);
            useAppStore.getState().addHistory({
              type: 'system',
              content: `[Memory] Hai già avuto questo errore. La soluzione era: ${memoryMatch.fix_command}`,
            });
          } else {
            // AI fix suggestion (only if no memory match)
            const fixPrompt = `The command "${cmd}" failed with exit code ${code}.
Output:
${output.slice(-2000)}

Analyze the error and suggest EXACTLY ONE command to fix it. Reply ONLY with the command in the format: FIX_COMMAND: <command>`;
            try {
              const store = useAppStore.getState();
              const activeProvider = createProvider(store.provider, {
                model: store.model,
                apiKey: store.apiKeys[store.provider],
                endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
              });
              const stream = activeProvider.streamChat([{ role: 'user', content: fixPrompt }]);
              let full = '';
              for await (const chunk of stream) full += chunk;
              const match = full.match(/FIX_COMMAND:\s*(.+)/);
              if (match && match[1]) {
                const fixCmd = match[1].trim();
                useAppStore.getState().setAiFixSuggestion(fixCmd);
                // Save the fix for future memory matches
                lensDB.saveMemory({
                  command: cmd,
                  error_output: output.slice(0, 2000),
                  fix_command: fixCmd,
                  cwd: session?.cwd || '',
                });
              }
            } catch {}
          }
        } else {
          useAppStore.getState().setAiFixSuggestion(null);

          // Proactive suggestion for successful commands
          const suggestion = getProactiveSuggestion(cmd, code);
          if (suggestion) {
            useAppStore.getState().addHistory({
              type: 'system',
              content: `[Hint] ${suggestion.description}: ${suggestion.suggest}`,
            });
          }
        }

        // Plugin hooks
        const ctx = {
          command: cmd || '',
          exitCode: code,
          output: output.slice(0, 2000),
          cwd: session?.cwd || '',
          history: session?.history || [],
        };
        pluginRegistry.dispatchOutput(ctx);
        const pluginSuggestions = pluginRegistry.dispatchSuggest(ctx);
        if (pluginSuggestions.length > 0) {
          useAppStore.getState().addHistory({
            type: 'system',
            content: pluginSuggestions.slice(0, 2).map(s => `[Plugin] ${s.description}: ${s.cmd}`).join('\n'),
          });
        }

        lastShellCmdRef.current = null;
      }

      // Persist session state after every command
      const store = useAppStore.getState();
      saveSessionState(store.sessions, store.activeSessionId);
    };

    shell.on('data', onData);
    shell.on('cwd', onCwd);
    shell.on('exitCode', onExitCode);

    return () => {
      clearInterval(flushTimer);
      flushTimerRef.current = null;
      if (spillStreamRef.current) {
        spillStreamRef.current.end();
        spillStreamRef.current = null;
      }
      shell.off('data', onData);
      shell.off('cwd', onCwd);
      shell.off('exitCode', onExitCode);
    };
  }, [activeSessionId]);

  return { shellsRef, lastShellCmdRef };
}
