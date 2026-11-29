import { StateCreator } from 'zustand';
import crypto from 'node:crypto';
import { ShellSession } from '../types.js';

export interface SessionSlice {
  sessions: ShellSession[];
  activeSessionId: string;
  cwd: string;
  addSession: (cwd: string) => string;
  removeSession: (id: string) => void;
  setActiveSession: (id: string) => void;
  setCwd: (cwd: string) => void;
  setShellBusy: (busy: boolean) => void;
  setSessionCwd: (id: string, cwd: string) => void;
  setSessionShellBusy: (id: string, busy: boolean) => void;
  setSessionShellInteractive: (id: string, interactive: boolean) => void;
}

export const createSessionSlice: StateCreator<SessionSlice, [], [], SessionSlice> = (set) => ({
  sessions: [{ id: 'default', name: 'bash', cwd: process.cwd(), history: [], isShellBusy: false, isShellInteractive: false, shellPrompt: '' }],
  activeSessionId: 'default',
  cwd: process.cwd(),

  addSession: (cwd) => {
    const id = crypto.randomUUID();
    const newSession: ShellSession = { id, name: 'bash', cwd, history: [], isShellBusy: false, isShellInteractive: false, shellPrompt: '' };
    set((state) => ({ sessions: [...state.sessions, newSession], activeSessionId: id, cwd }));
    return id;
  },
  removeSession: (id) => set((state) => {
    if (state.sessions.length <= 1) return state;
    const sessions = state.sessions.filter(s => s.id !== id);
    const nextActive = state.activeSessionId === id
      ? sessions[0]
      : (sessions.find(s => s.id === state.activeSessionId) ?? sessions[0]);
    return { sessions, activeSessionId: nextActive.id, cwd: nextActive.cwd };
  }),
  setActiveSession: (id) => set((state) => {
    const target = state.sessions.find(s => s.id === id);
    return { activeSessionId: id, cwd: target ? target.cwd : state.cwd };
  }),
  setCwd: (cwd) => set((state) => ({
    cwd,
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, cwd } : s),
  })),
  setShellBusy: (isShellBusy) => set((state) => ({
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, isShellBusy } : s),
  })),
  setSessionCwd: (id, cwd) => set((state) => ({
    cwd: state.activeSessionId === id ? cwd : state.cwd,
    sessions: state.sessions.map(s => s.id === id ? { ...s, cwd } : s),
  })),
  setSessionShellBusy: (id, isShellBusy) => set((state) => ({
    sessions: state.sessions.map(s => s.id === id ? { ...s, isShellBusy } : s),
  })),
  setSessionShellInteractive: (id, isShellInteractive) => set((state) => ({
    sessions: state.sessions.map(s => s.id === id ? { ...s, isShellInteractive } : s),
  })),
});
