import { StateCreator } from 'zustand';
import crypto from 'node:crypto';
import { HistoryEntry } from '../types.js';

export interface HistorySlice {
  commandHistory: string[];
  historyIndex: number;
  addHistory: (entry: Omit<HistoryEntry, 'id' | 'timestamp'>) => void;
  addHistoryBatch: (entries: Omit<HistoryEntry, 'id' | 'timestamp'>[]) => void;
  addHistoryToSession: (sessionId: string, entry: Omit<HistoryEntry, 'id' | 'timestamp'>) => void;
  addHistoryBatchToSession: (sessionId: string, entries: Omit<HistoryEntry, 'id' | 'timestamp'>[]) => void;
  addCommandHistory: (cmd: string) => void;
  setHistoryIndex: (index: number) => void;
}

export const createHistorySlice: StateCreator<
  HistorySlice & { activeSessionId: string; sessions: { id: string; history: HistoryEntry[] }[] },
  [],
  [],
  HistorySlice
> = (set) => ({
  commandHistory: [],
  historyIndex: 0,

  addHistory: (entry) =>
    set((state) => {
      const sessions = state.sessions.map(s => {
        if (s.id !== state.activeSessionId) return s;
        let history = [...s.history];
        if (entry.append && history.length > 0) {
          const last = history[history.length - 1];
          const updated = { ...last, content: last.content + entry.content };
          history = [...history.slice(0, -1), updated];
        } else {
          history = [...history, { ...entry, id: crypto.randomUUID(), timestamp: Date.now() }].slice(-500);
        }
        return { ...s, history };
      });
      return { sessions };
    }),
  addHistoryBatch: (entries) =>
    set((state) => {
      const sessions = state.sessions.map(s => {
        if (s.id !== state.activeSessionId) return s;
        const newEntries = entries.map((e) => ({ ...e, id: crypto.randomUUID(), timestamp: Date.now() }));
        return { ...s, history: [...s.history, ...newEntries].slice(-500) };
      });
      return { sessions };
    }),
  addHistoryToSession: (sessionId, entry) => set((state) => ({
    sessions: state.sessions.map(s => {
      if (s.id !== sessionId) return s;
      const history = entry.append && s.history.length > 0
        ? [...s.history.slice(0, -1), { ...s.history[s.history.length - 1], content: s.history[s.history.length - 1].content + entry.content }]
        : [...s.history, { ...entry, id: crypto.randomUUID(), timestamp: Date.now() }].slice(-500);
      return { ...s, history };
    }),
  })),
  addHistoryBatchToSession: (sessionId, entries) => set((state) => ({
    sessions: state.sessions.map(s => s.id === sessionId
      ? { ...s, history: [...s.history, ...entries.map(e => ({ ...e, id: crypto.randomUUID(), timestamp: Date.now() }))].slice(-500) }
      : s),
  })),
  addCommandHistory: (cmd) => set((state) => {
    const newHistory = [...state.commandHistory, cmd].slice(-100);
    return { commandHistory: newHistory, historyIndex: newHistory.length };
  }),
  setHistoryIndex: (index) => set({ historyIndex: index }),
});
