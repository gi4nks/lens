import { StateCreator } from 'zustand';
import type { ProgressStatus } from '../../harness/engine/index.js';

/**
 * SPEC-105: harness execution state surfaced to the lens store.
 * - activeGoal: true while a /goal run is in progress (goal presence wins over
 *   TaskTracker heuristics while active).
 * - lastProgress / satisfiedGoals / missingGoals / recoveryLevel: last run state,
 *   rendered by the UI and available for prompt injection.
 */
export interface HarnessState {
  activeGoal: boolean;
  lastProgress: { status: ProgressStatus; score: number } | null;
  satisfiedGoals: string[];
  missingGoals: string[];
  recoveryLevel: number;
}

export interface HarnessSlice {
  harness: HarnessState;
  setHarnessState: (patch: Partial<HarnessState>) => void;
}

const initialHarness: HarnessState = {
  activeGoal: false,
  lastProgress: null,
  satisfiedGoals: [],
  missingGoals: [],
  recoveryLevel: 0,
};

export const createHarnessSlice: StateCreator<HarnessSlice, [], [], HarnessSlice> = (set) => ({
  harness: initialHarness,
  setHarnessState: (patch) => set((state) => ({ harness: { ...state.harness, ...patch } })),
});
