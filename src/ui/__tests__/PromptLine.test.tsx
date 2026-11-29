import React from 'react';
import { render } from 'ink-testing-library';
import { describe, expect, it } from 'vitest';
import { PromptLine } from '../PromptLine.js';
import { THEMES } from '../themes.js';

describe('PromptLine', () => {
  it('renders the input around the active cursor', () => {
    const { lastFrame } = render(
      <PromptLine input="gti" cursor={1} mode="shell" ghost="" busy={false} pendingPlan={null} theme={THEMES.dark} />,
    );
    expect(lastFrame()).toContain('gti');
  });

  it('renders multiline input at the selected cursor line', () => {
    const { lastFrame } = render(
      <PromptLine input={'first\nsecond'} cursor={7} mode="shell" ghost="" busy={false} pendingPlan={null} theme={THEMES.dark} />,
    );
    expect(lastFrame()).toContain('1│ first');
    expect(lastFrame()).toContain('2│ s█econd');
  });
});
