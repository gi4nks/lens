import React, { useEffect, useRef } from 'react';
import { Box, useInput } from 'ink';
import { useInputEngine } from '../hooks/useInputEngine.js';
import { FixBar } from './FixBar.js';
import { PromptLine } from './PromptLine.js';
import { HintBar } from './HintBar.js';
import { THEMES } from './themes.js';
import { useAppStore } from '../store/index.js';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputAction } from '../engine/actions.js';

export const GhostPrompt = ({ engine, onAction }: {
  engine: InputEngine;
  onAction: (actions: InputAction[]) => void;
}) => {
  const state = useInputEngine(engine);
  const currentThemeName = useAppStore((s) => s.theme);
  const commandHistory = useAppStore((s) => s.commandHistory);
  const cwd = useAppStore((s) => s.cwd);
  const theme = THEMES[currentThemeName] || THEMES.dark;
  const modeSyncIdRef = useRef(0);
  const hintsSyncIdRef = useRef(0);

  useEffect(() => {
    const id = ++modeSyncIdRef.current;
    if (!state.input) {
      engine.setMode('shell');
      return;
    }
    import('../modules/ContextParser.js').then(({ ContextParser }) => {
      ContextParser.isShellCommand(state.input).then((isShell) => {
        if (id === modeSyncIdRef.current) engine.setMode(isShell ? 'shell' : 'ai');
      });
    });
  }, [engine, state.input]);

  useEffect(() => {
    if (state.selectedHintIndex >= 0) return;
    const atEnd = state.cursor === Array.from(state.input).length;
    if (atEnd && state.input.length > 0 && !state.input.endsWith(' ')) {
      const match = [...commandHistory].reverse().find(
        (cmd) => cmd.startsWith(state.input) && cmd !== state.input,
      );
      engine.setGhostText(match ? match.slice(state.input.length) : '');
    } else {
      engine.setGhostText('');
    }

    const completionPrefix = Array.from(state.input).slice(0, state.cursor).join('');
    const id = ++hintsSyncIdRef.current;
    import('../modules/ContextParser.js').then(({ ContextParser }) => {
      if (id !== hintsSyncIdRef.current) return;
      const hints = ContextParser.getHints(completionPrefix, cwd, commandHistory);
      engine.setHints(hints, completionPrefix);
    });
  }, [commandHistory, cwd, engine, state.cursor, state.input, state.selectedHintIndex]);

  useInput((char, key) => {
    const actions = engine.handleKeyEvent({ char, ...key });
    if (actions.length > 0) onAction(actions);
  });

  const promptRows = state.input.includes('\n') ? state.input.split('\n').length : 1;
  const showFix = Boolean(state.pendingFix && state.input === '');
  const showHints = state.hints.length > 0 && (state.input !== '' || state.selectedHintIndex >= 0);

  return (
    <Box flexDirection="column" width="100%"
      height={promptRows + (showFix ? 1 : 0) + (showHints ? 1 : 0)}>
      <FixBar fix={state.pendingFix} input={state.input} theme={theme} />
      <PromptLine input={state.input} cursor={state.cursor} mode={state.mode}
        ghost={state.ghostText} busy={state.isShellBusy}
        pendingPlan={state.pendingPlan} theme={theme} />
      <HintBar hints={state.hints} selected={state.selectedHintIndex} input={state.input} theme={theme} />
    </Box>
  );
};
