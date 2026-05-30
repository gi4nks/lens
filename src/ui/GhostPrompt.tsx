import React from 'react';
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
  const theme = THEMES[currentThemeName] || THEMES.dark;

  useInput((char, key) => {
    const actions = engine.handleKeyEvent({ char, ...key });
    if (actions.length > 0) onAction(actions);
  });

  return (
    <Box flexDirection="column" width="100%"
      height={state.input.includes('\n') ? state.input.split('\n').length + 2 : 3}>
      <FixBar fix={state.pendingFix} input={state.input} theme={theme} />
      <PromptLine input={state.input} mode={state.mode}
        ghost={state.ghostText} busy={state.isShellBusy}
        pendingPlan={state.pendingPlan} theme={theme} />
      <HintBar hints={state.hints} selected={state.selectedHintIndex} theme={theme} />
    </Box>
  );
};
