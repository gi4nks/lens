import { describe, expect, it } from 'vitest';
import { buildAskRequest } from '../AskClient.js';

describe('buildAskRequest', () => {
  it('sends a response to resume the saved execution ID', () => {
    expect(buildAskRequest('Proceed with the verified change.', {
      resume: { executionId: 'goal-123', additionalTurns: 4 },
    })).toEqual({
      type: 'user_response',
      executionId: 'goal-123',
      response: 'Proceed with the verified change.',
      additionalTurns: 4,
    });
  });

  it('includes the client cwd when starting a daemon goal', () => {
    expect(buildAskRequest('inspect this project', { goal: true, cwd: '/tmp/project' })).toEqual({
      type: 'goal',
      query: 'inspect this project',
      cwd: '/tmp/project',
    });
  });

  it('includes the client cwd for conversational agent requests too', () => {
    expect(buildAskRequest('read ROADMAP.md', { cwd: '/tmp/project' })).toEqual({
      type: 'ask', query: 'read ROADMAP.md', cwd: '/tmp/project',
    });
  });

  it('resumes a live daemon conversational checkpoint without changing its execution ID', () => {
    expect(buildAskRequest('Continue from the last verified result.', { resumeAgent: 'agent-123' })).toEqual({
      type: 'agent_resume', executionId: 'agent-123', response: 'Continue from the last verified result.',
    });
  });
});
