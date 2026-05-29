import React, { useEffect, useState, useRef, useCallback } from 'react';
import { Box, Text, useInput } from 'ink';
import { useAppStore } from '../store/index.js';
import { ContextParser } from '../modules/ContextParser.js';
import { THEMES } from './themes.js';
import { getFileColor } from './fileColors.js';
import { MultiLineInput } from './MultiLineInput.js';

export const GhostPrompt = ({ onSubmit, onSignal, onWrite }: { onSubmit: (text: string) => void, onSignal: (signal: string) => void, onWrite?: (text: string) => void }) => {
  const [selectedHintIndex, setSelectedHintIndex] = useState(-1);
  const input = useAppStore((state) => state.input);
  const commandHistory = useAppStore((state) => state.commandHistory);
  const historyIndex = useAppStore((state) => state.historyIndex);
  const ghostText = useAppStore((state) => state.ghostText);
  const hints = useAppStore((state) => state.hints);
  const setInput = useAppStore((state) => state.setInput);
  const setGhostText = useAppStore((state) => state.setGhostText);
  const setHints = useAppStore((state) => state.setHints);
  const addCommandHistory = useAppStore((state) => state.addCommandHistory);
  const setHistoryIndex = useAppStore((state) => state.setHistoryIndex);
  const scrollUp = useAppStore((state) => state.scrollUp);
  const scrollDown = useAppStore((state) => state.scrollDown);
  const resetScroll = useAppStore((state) => state.resetScroll);
  const aiFixSuggestion = useAppStore((state) => state.aiFixSuggestion);
  const setAiFixSuggestion = useAppStore((state) => state.setAiFixSuggestion);
  const isShellBusy = useAppStore((state) => state.isShellBusy);
  const pendingOrchestrationPlan = useAppStore((state) => state.pendingOrchestrationPlan);
  const cwd = useAppStore((state) => state.cwd);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const isTabPress = useRef(false);
  const lines = input.split('\n');
  const cursorLine = lines.length - 1;
  const cursorCol = lines[cursorLine]?.length ?? 0;

  // Fast path: bypass React re-renders for shell commands
  const isFastPathRef = useRef(false);
  const localInputRef = useRef(input);
  const syncTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const scheduleSync = useCallback(() => {
    if (syncTimerRef.current) return;
    syncTimerRef.current = setTimeout(() => {
      setInput(localInputRef.current);
      syncTimerRef.current = null;
    }, 30);
  }, []);

  const flushSync = useCallback(() => {
    if (syncTimerRef.current) {
      clearTimeout(syncTimerRef.current);
      syncTimerRef.current = null;
    }
    setInput(localInputRef.current);
  }, []);

  const [isShell, setIsShell] = useState(true);

  useEffect(() => {
    const checkShell = async () => {
      const result = await ContextParser.isShellCommand(input);
      setIsShell(result);
    };
    checkShell();
  }, [input]);

  // Activate fast path when in shell mode
  useEffect(() => {
    if (isShell && !isShellBusy && onWrite) {
      isFastPathRef.current = true;
      localInputRef.current = input;
    } else {
      isFastPathRef.current = false;
      flushSync();
    }
    return () => {
      isFastPathRef.current = false;
      flushSync();
    };
  }, [isShell, isShellBusy, onWrite]);

  useEffect(() => {
    // Hide ghost text if input ends with a space to avoid confusion with file hints
    if (input.length > 0 && !input.endsWith(' ')) {
      const match = [...commandHistory].reverse().find(
        (cmd) => cmd.startsWith(input) && cmd !== input
      );
      setGhostText(match ? match.slice(input.length) : '');
    } else {
      setGhostText('');
    }

    if (!isTabPress.current) {
      const newHints = ContextParser.getHints(input, cwd, commandHistory);
      setHints(newHints);
      setSelectedHintIndex(-1);
    }
    isTabPress.current = false;
  }, [input, commandHistory, cwd, setGhostText, setHints, setSelectedHintIndex]);

  useInput((char, key) => {
    // ── Fast path: handle shell commands without triggering React re-render ──
    if (isFastPathRef.current) {
      if (key.ctrl && char === 'd') {
        onSignal('\x04');
        setTimeout(() => process.exit(0), 500);
        return;
      }

      if (key.ctrl && char === 'z') {
        onSignal('\x1a');
        return;
      }

      if (key.ctrl && char === 'c') {
        onSignal('\x03');
        localInputRef.current = '';
        flushSync();
        return;
      }

      if (key.ctrl && char === 'r') {
        useAppStore.setState({ view: 'history' });
        return;
      }

      if (key.return && key.meta) {
        localInputRef.current += '\n';
        scheduleSync();
        return;
      }

      if (key.return) {
        const cmd = localInputRef.current;
        if (cmd.trim().length > 0) {
          localInputRef.current = '';
          flushSync();
          resetScroll();
          addCommandHistory(cmd);
          onSubmit(cmd);
        }
        return;
      }

      if (key.backspace || key.delete) {
        localInputRef.current = localInputRef.current.slice(0, -1);
        scheduleSync();
        return;
      }

      if (key.upArrow) {
        if (historyIndex > 0) {
          const newIndex = historyIndex - 1;
          setHistoryIndex(newIndex);
          const cmd = commandHistory[newIndex] || '';
          localInputRef.current = cmd;
          flushSync();
        }
        return;
      }

      if (key.downArrow) {
        if (historyIndex < commandHistory.length - 1) {
          const newIndex = historyIndex + 1;
          setHistoryIndex(newIndex);
          localInputRef.current = commandHistory[newIndex] || '';
          flushSync();
        } else if (historyIndex === commandHistory.length - 1) {
          setHistoryIndex(commandHistory.length);
          localInputRef.current = '';
          flushSync();
        }
        return;
      }

      if (key.tab) {
        if (ghostText) {
          localInputRef.current += ghostText;
          flushSync();
          setGhostText('');
        }
        return;
      }

      if (key.rightArrow) {
        if (ghostText) {
          localInputRef.current += ghostText;
          flushSync();
          setGhostText('');
        }
        return;
      }

      if (char) {
        localInputRef.current += char;
        scheduleSync();
        return;
      }

      return;
    }

    // ── Normal path (AI / slash commands) ──
    if (key.ctrl && char === 'd') {
      onSignal('\x04');
      setTimeout(() => process.exit(0), 500);
      return;
    }

    if (key.ctrl && char === 'z') {
      onSignal('\x1a');
      return;
    }

    if (key.ctrl && char === 'c') {
      onSignal('\x03'); // Send SIGINT sequence
      setInput('');
      return;
    }

    if (key.ctrl && char === 'r') {
      useAppStore.setState({ view: 'history' });
      return;
    }

    if (key.ctrl && key.shift && char === 'c') {
      const state = useAppStore.getState();
      const session = state.sessions.find(s => s.id === state.activeSessionId);
      if (session) {
        const lastOutput = session.history
          .filter(h => h.type === 'shell')
          .slice(-20)
          .map(h => h.content)
          .join('\n');
        if (lastOutput.trim()) {
          import('../modules/clipboard.js').then(({ copyToClipboard }) => {
            if (copyToClipboard(lastOutput)) {
              useAppStore.getState().addHistory({ type: 'system', content: '[Clipboard] Copied last output' });
            }
          });
        }
      }
      return;
    }

    if (key.pageDown || (key.shift && key.downArrow)) return scrollDown(10);
    if (key.pageUp || (key.shift && key.upArrow)) return scrollUp(10);

    if (key.upArrow) {
      if (historyIndex > 0) {
        const newIndex = historyIndex - 1;
        setHistoryIndex(newIndex);
        setInput(commandHistory[newIndex] || '');
      }
      return;
    }
    if (key.downArrow) {
      if (historyIndex < commandHistory.length - 1) {
        const newIndex = historyIndex + 1;
        setHistoryIndex(newIndex);
        setInput(commandHistory[newIndex] || '');
      } else if (historyIndex === commandHistory.length - 1) {
        setHistoryIndex(commandHistory.length);
        setInput('');
      }
      return;
    }

    if (key.tab) {
      if (hints.length > 0) {
        isTabPress.current = true;
        const nextIndex = (selectedHintIndex + 1) % hints.length;
        setSelectedHintIndex(nextIndex);
        const tokens = input.split(' ');
        tokens[tokens.length - 1] = hints[nextIndex];
        setInput(tokens.join(' '));
      } else if (ghostText) {
        setInput(input + ghostText);
      }
      return;
    }

    if (key.return && key.meta) {
      setInput(input + '\n');
      return;
    }

    if (key.return && !key.shift && !key.meta) {
      if (input.trim().length > 0) {
        resetScroll();
        addCommandHistory(input);
        onSubmit(input);
        setInput('');
      }
      return;
    }

    if (key.backspace || key.delete) {
      setInput(input.slice(0, -1));
      return;
    }

    if (key.rightArrow) {
      if (ghostText) {
        setInput(input + ghostText);
        setGhostText('');
      }
      return;
    }

    if (char === 'f' || char === 'F') {
      if (aiFixSuggestion && input === '') {
        resetScroll();
        addCommandHistory(aiFixSuggestion);
        onSubmit(aiFixSuggestion);
        setAiFixSuggestion(null);
        return;
      }
    }

    if (char) {
      setInput(input + char);
      if (aiFixSuggestion) setAiFixSuggestion(null);
    }
  });

  // --- RIGA 3: HINTS ---
  const visibleHints: string[] = [];
  let currentW = 3;
  const termWidth = process.stdout.columns || 80;
  for (let i = 0; i < hints.length; i++) {
    const w = hints[i].length + 2; 
    if (currentW + w > termWidth - 1) break;
    visibleHints.push(hints[i]);
    currentW += w;
  }

  const hintTruncated = hints.length > visibleHints.length;

  return (
    <Box flexDirection="column" width="100%" height={input.includes('\n') ? lines.length + 2 : 3}>
      
      {/* RIGA 1: FIX */}
      <Box width="100%" height={1} paddingLeft={1}>
        {aiFixSuggestion && input === '' ? (
          <Text>
            <Text color={theme.primary} bold>[F] Fix: </Text>
            <Text color={theme.dim} italic>{aiFixSuggestion}</Text>
          </Text>
        ) : null}
      </Box>

      {/* RIGA 2: PROMPT */}
      {input.includes('\n') ? (
        <Box width="100%" paddingLeft={1}>
          <MultiLineInput lines={lines} cursorLine={cursorLine} cursorCol={cursorCol} theme={theme} />
        </Box>
      ) : (
        <Box width="100%" height={1} paddingLeft={1}>
          <Text>
            <Text color={isShell ? theme.secondary : theme.primary} bold>
              {isShellBusy ? '⏳ ' : `${isShell ? '❯' : '✦'} `}
            </Text>
            <Text backgroundColor={isShell ? undefined : theme.primary} color={isShell ? undefined : theme.bg}>
              {isShell ? '' : ' AI '}
            </Text>
            <Text>{isShellBusy ? '' : ` ${input}`}</Text>
            <Text color={theme.dim}>
              {isShellBusy 
                ? ' Shell is busy... (Ctrl+C to abort)' 
                : (pendingOrchestrationPlan ? ' Execute plan? (y/n)' : ` ${ghostText}`)
              }
            </Text>
          </Text>
        </Box>
      )}

      {/* RIGA 3: SUGGERIMENTI/HINTS */}
      <Box width="100%" height={1} paddingLeft={1}>
        <Text>
          {visibleHints.map((hint, i) => {
            const isActive = selectedHintIndex >= 0 && i === selectedHintIndex;
            const isDir = hint.endsWith('/');
            const textColor = getFileColor(hint, theme);

            return (
              <Text 
                key={i} 
                color={isActive ? theme.bg : textColor} 
                bold={isActive || isDir}
                backgroundColor={isActive ? theme.primary : undefined}
              >
                {hint}{' '}
              </Text>
            );
          })}
        </Text>
        {hintTruncated && (
          <Text color={theme.dim}>
            {'  '}+{hints.length - visibleHints.length} more
          </Text>
        )}
      </Box>

    </Box>
  );
};
