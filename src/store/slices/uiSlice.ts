import { StateCreator } from 'zustand';
import { AliasEntry, SafetyCheck, SuggestionItem, OrchestrationItem, BackgroundTask } from '../types.js';

export interface UISlice {
  input: string;
  ghostText: string;
  isThinking: boolean;
  hints: string[];
  selectedHintIndex: number;
  view: 'shell' | 'config' | 'history' | 'suggestions' | 'output' | 'tasks' | 'task-output' | 'aliases';
  outputViewQuery: string;
  error: string | null;
  scrollOffset: number;
  aliases: AliasEntry[];
  pendingSafetyCheck: SafetyCheck | null;
  pendingAgentApproval: { sessionId: string; toolId: string; summary: string } | null;
  suggestions: SuggestionItem[];
  selectedSuggestionIndex: number;
  aiFixSuggestion: string | null;
  pendingOrchestrationPlan: OrchestrationItem[] | null;
  conversationHistory: { role: string; content: string }[];
  backgroundTasks: BackgroundTask[];
  selectedTaskId: string | null;

  setInput: (text: string) => void;
  setGhostText: (text: string) => void;
  setHints: (hints: string[]) => void;
  setSelectedHintIndex: (index: number) => void;
  setIsThinking: (thinking: boolean) => void;
  setError: (error: string | null) => void;
  scrollUp: (amount: number) => void;
  scrollDown: (amount: number) => void;
  resetScroll: () => void;
  setAliases: (aliases: AliasEntry[]) => void;
  setPendingSafetyCheck: (check: SafetyCheck | null) => void;
  setPendingAgentApproval: (approval: { sessionId: string; toolId: string; summary: string } | null) => void;
  setSuggestions: (suggestions: SuggestionItem[]) => void;
  setSelectedSuggestionIndex: (index: number) => void;
  setAiFixSuggestion: (suggestion: string | null) => void;
  setPendingOrchestrationPlan: (plan: OrchestrationItem[] | null) => void;
  setSelectedTaskId: (id: string | null) => void;
  addConversation: (role: string, content: string) => void;
  clearConversation: () => void;
}

export const createUISlice: StateCreator<
  UISlice & { activeSessionId: string; sessions: { id: string; history: unknown[] }[] },
  [],
  [],
  UISlice
> = (set) => ({
  input: '',
  ghostText: '',
  isThinking: false,
  hints: [],
  selectedHintIndex: 0,
  view: 'shell',
  outputViewQuery: '',
  error: null,
  scrollOffset: 0,
  aliases: [],
  pendingSafetyCheck: null,
  pendingAgentApproval: null,
  suggestions: [],
  selectedSuggestionIndex: 0,
  aiFixSuggestion: null,
  pendingOrchestrationPlan: null,
  conversationHistory: [],
  backgroundTasks: [],
  selectedTaskId: null,

  setInput: (text) => set({ input: text }),
  setGhostText: (text) => set({ ghostText: text }),
  setHints: (hints) => set({ hints, selectedHintIndex: 0 }),
  setSelectedHintIndex: (index) => set({ selectedHintIndex: index }),
  setIsThinking: (thinking) => set({ isThinking: thinking }),
  setError: (error) => set({ error }),
  scrollUp: (amount) => set((state) => {
    const active = state.sessions.find(s => s.id === state.activeSessionId);
    const histLen = active ? active.history.length : 0;
    return { scrollOffset: Math.min(state.scrollOffset + amount, Math.max(0, histLen - 5)) };
  }),
  scrollDown: (amount) => set((state) => ({ scrollOffset: Math.max(0, state.scrollOffset - amount) })),
  resetScroll: () => set({ scrollOffset: 0 }),
  setAliases: (aliases) => set({ aliases }),
  setPendingSafetyCheck: (check) => set({ pendingSafetyCheck: check }),
  setPendingAgentApproval: (approval) => set({ pendingAgentApproval: approval }),
  setSuggestions: (suggestions) => set({ suggestions, selectedSuggestionIndex: 0 }),
  setSelectedSuggestionIndex: (index) => set({ selectedSuggestionIndex: index }),
  setAiFixSuggestion: (suggestion) => set({ aiFixSuggestion: suggestion }),
  setPendingOrchestrationPlan: (plan) => set({ pendingOrchestrationPlan: plan }),
  setSelectedTaskId: (id) => set({ selectedTaskId: id }),
  addConversation: (role, content) => set((state) => ({
    conversationHistory: [...state.conversationHistory, { role, content }].slice(-20),
  })),
  clearConversation: () => set({ conversationHistory: [] }),
});
