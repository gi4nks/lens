import { StateCreator } from 'zustand';
import crypto from 'node:crypto';
import { ShellSession, HistoryEntry } from '../types.js';

export interface SessionSlice {
  sessions: ShellSession[];
  activeSessionId: string;
  cwd: string;
  addSession: (cwd: string) => string;
  removeSession: (id: string) => void;
  setActiveSession: (id: string) => void;
  setCwd: (cwd: string) => void;
  setShellBusy: (busy: boolean) => void;
}

export const createSessionSlice: StateCreator<SessionSlice, [], [], SessionSlice> = (set) => ({
  sessions: [{ id: 'default', name: 'bash', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }],
  activeSessionId: 'default',
  cwd: process.cwd(),

  addSession: (cwd) => {
    const id = crypto.randomUUID();
    const newSession: ShellSession = { id, name: 'bash', cwd, history: [], isShellBusy: false, shellPrompt: '' };
    set((state) => ({ sessions: [...state.sessions, newSession], activeSessionId: id }));
    return id;
  },
  removeSession: (id) => set((state) => {
    if (state.sessions.length <= 1) return state;
    const sessions = state.sessions.filter(s => s.id !== id);
    const activeSessionId = state.activeSessionId === id ? sessions[0].id : state.activeSessionId;
    return { sessions, activeSessionId };
  }),
  setActiveSession: (id) => set({ activeSessionId: id }),
  setCwd: (cwd) => set((state) => ({
    cwd,
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, cwd } : s),
  })),
  setShellBusy: (isShellBusy) => set((state) => ({
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, isShellBusy } : s),
  })),
});
