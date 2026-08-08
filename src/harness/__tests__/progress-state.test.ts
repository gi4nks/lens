import { describe, it, expect, beforeEach } from 'vitest';
import { TaskTracker } from '../../modules/TaskTracker.js';
import { buildProgressBlock } from '../../handlers/gptHandler.js';
import { useAppStore } from '../../store/index.js';

describe('TaskTracker goal awareness (SPEC-105)', () => {
  let tracker: TaskTracker;

  beforeEach(() => {
    tracker = new TaskTracker();
  });

  it('closes the task on task-end patterns without an active goal (new task starts)', () => {
    tracker.processCommand('git checkout -b feat/x', '/proj', 0);
    const ctx = tracker.processCommand('git commit -m "wip"', '/proj', 0);
    // git commit is a TASK_END pattern → a NEW task starts (the old one closes).
    expect(ctx?.commands).toEqual(['git commit -m "wip"']);
    expect(ctx?.isActive).toBe(true);
  });

  it('keeps the task open on task-end patterns while a goal is active', () => {
    tracker.processCommand('git checkout -b feat/x', '/proj', 0);
    const ctx = tracker.processCommand('git commit -m "wip"', '/proj', 0, true);
    // Goal presence wins: the commit continues the current task instead of
    // closing it (SPEC-105).
    expect(ctx?.commands).toEqual(['git checkout -b feat/x', 'git commit -m "wip"']);
    expect(ctx?.isActive).toBe(true);
  });
});

describe('harness progress block injection (SPEC-105)', () => {
  beforeEach(() => {
    useAppStore.setState({ harness: { activeGoal: false, lastProgress: null, satisfiedGoals: [], missingGoals: [], recoveryLevel: 0 } });
  });

  it('returns null when no goal is active (backward compatible)', () => {
    expect(buildProgressBlock()).toBeNull();
  });

  it('renders the deterministic progress block while a goal is active', () => {
    useAppStore.setState({
      harness: {
        activeGoal: true,
        lastProgress: { status: 'STRONG_PROGRESS', score: 0.8 },
        satisfiedGoals: ['p1'],
        missingGoals: [],
        recoveryLevel: 0,
      },
    });
    const block = buildProgressBlock();
    expect(block).toContain('# harness progress');
    expect(block).toContain('STRONG_PROGRESS');
    expect(block).toContain('satisfied goals: p1');
  });

  it('includes the recovery level when the harness is in recovery', () => {
    useAppStore.setState({
      harness: {
        activeGoal: true,
        lastProgress: { status: 'STAGNATION', score: 0 },
        satisfiedGoals: [],
        missingGoals: ['p1'],
        recoveryLevel: 2,
      },
    });
    expect(buildProgressBlock()).toContain('recovery level: 2');
  });
});

describe('harness store slice (SPEC-105)', () => {
  it('stores and patches harness state', () => {
    useAppStore.getState().setHarnessState({ activeGoal: true });
    expect(useAppStore.getState().harness.activeGoal).toBe(true);
    useAppStore.getState().setHarnessState({ activeGoal: false, recoveryLevel: 1 });
    expect(useAppStore.getState().harness.activeGoal).toBe(false);
    expect(useAppStore.getState().harness.recoveryLevel).toBe(1);
  });
});
