import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  DEFAULT_SYSTEM_PROMPTS,
  buildEffectiveSystemPrompt,
  getSystemPrompt,
  isPromptCustomized,
  loadCustomPrompts,
  saveCustomPrompts,
} from '../systemPrompts.js';

describe('systemPrompts registry', () => {
  const originalHome = process.env.HOME;
  let tempHome = '';

  beforeEach(() => {
    tempHome = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-prompts-test-'));
    process.env.HOME = tempHome;
  });

  afterEach(() => {
    process.env.HOME = originalHome;
    if (tempHome) {
      fs.rmSync(tempHome, { recursive: true, force: true });
    }
  });

  it('returns built-in defaults when no custom prompts file exists', () => {
    expect(loadCustomPrompts()).toEqual({});
    expect(getSystemPrompt('assistant_chat')).toBe(DEFAULT_SYSTEM_PROMPTS.assistant_chat);
    expect(getSystemPrompt('nlp_translator')).toBe(DEFAULT_SYSTEM_PROMPTS.nlp_translator);
    expect(getSystemPrompt('goal_executor')).toBe(DEFAULT_SYSTEM_PROMPTS.goal_executor);
    expect(getSystemPrompt('daemon_ask')).toBe(DEFAULT_SYSTEM_PROMPTS.daemon_ask);
    expect(isPromptCustomized('assistant_chat')).toBe(false);
  });

  it('persists custom prompt overrides and resets when restored to default', () => {
    saveCustomPrompts({
      assistant_chat: 'Rispondi sempre in italiano tecnico.',
    });

    expect(isPromptCustomized('assistant_chat')).toBe(true);
    expect(getSystemPrompt('assistant_chat')).toBe('Rispondi sempre in italiano tecnico.');
    expect(getSystemPrompt('nlp_translator')).toBe(DEFAULT_SYSTEM_PROMPTS.nlp_translator);

    saveCustomPrompts({
      assistant_chat: DEFAULT_SYSTEM_PROMPTS.assistant_chat,
    });
    expect(isPromptCustomized('assistant_chat')).toBe(false);
    expect(loadCustomPrompts()).toEqual({});
  });

  it('appends custom_instructions only to conversational prompts (assistant_chat and daemon_ask)', () => {
    saveCustomPrompts({
      custom_instructions: 'Preferisci sempre rg e fd su macOS.',
    });

    expect(buildEffectiveSystemPrompt('assistant_chat')).toContain('Preferisci sempre rg e fd su macOS.');
    expect(buildEffectiveSystemPrompt('daemon_ask')).toContain('Preferisci sempre rg e fd su macOS.');
    expect(buildEffectiveSystemPrompt('nlp_translator')).not.toContain('Preferisci sempre rg e fd su macOS.');
    expect(buildEffectiveSystemPrompt('goal_executor')).not.toContain('Preferisci sempre rg e fd su macOS.');
  });
});
