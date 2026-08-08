import { create } from 'zustand';
import { createSessionSlice, SessionSlice } from './slices/sessionSlice.js';
import { createConfigSlice, ConfigSlice } from './slices/configSlice.js';
import { createUISlice, UISlice } from './slices/uiSlice.js';
import { createHistorySlice, HistorySlice } from './slices/historySlice.js';
import { createHarnessSlice, HarnessSlice } from './slices/harnessSlice.js';

export type { HistoryEntry, AliasEntry, SafetyCheck, SuggestionItem, OrchestrationItem, ShellSession, BackgroundTask } from './types.js';

export type AppState = SessionSlice & ConfigSlice & UISlice & HistorySlice & HarnessSlice;

export const useAppStore = create<AppState>()((...args) => ({
  ...createSessionSlice(...args),
  ...createConfigSlice(...args),
  ...createUISlice(...args),
  ...createHistorySlice(...args),
  ...createHarnessSlice(...args),
}));
