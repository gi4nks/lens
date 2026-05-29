import { create } from 'zustand';
import fs from 'fs';
import path from 'path';
import os from 'os';
import crypto from 'node:crypto';
import { loadConfig as loadUserConfig, type LensConfig } from '../config/UserConfig.js';

const CONFIG_PATH = path.join(os.homedir(), '.lens.json');

function loadConfig() {
   try {
      if (fs.existsSync(CONFIG_PATH)) {
         return JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf-8'));
      }
   } catch {}
   return { provider: 'Ollama', model: 'llama3.1:latest', apiKeys: {}, theme: 'dark', maxHistorySize: 50 };
}

function saveConfig(data: Partial<Pick<AppState, 'provider' | 'model' | 'apiKeys' | 'theme' | 'maxHistorySize' | 'ollamaUrl'>>) {
   try {
      const existing = fs.existsSync(CONFIG_PATH)
         ? JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf-8'))
         : {};
      fs.writeFileSync(CONFIG_PATH, JSON.stringify({ ...existing, ...data }, null, 2));
   } catch {}
}

const initialConfig = loadConfig();

export interface HistoryEntry {
  id: string;
  type: 'shell' | 'ai' | 'system';
  content: string;
  append?: boolean;
  command?: string; // command that produced this shell output line
  timestamp: number; // epoch ms, auto-set by store
}

export interface AliasEntry {
  name: string;
  command: string;
}

export interface SafetyCheck {
  command: string;
  reason: string;
}

export interface SuggestionItem {
  cmd: string;
  description: string;
}

export interface OrchestrationItem {
  cmd: string;
  explanation: string;
}

export interface ShellSession {
  id: string;
  name: string;
  cwd: string;
  history: HistoryEntry[];
  isShellBusy: boolean;
  shellPrompt: string;
}

export interface BackgroundTask {
  id: string;
  label: string;
  command: string;
  cwd: string;
  status: 'running' | 'done' | 'failed' | 'killed';
  pid?: number;
  output: string[];
  logPath: string;
  startTime: number;
  endTime?: number;
  exitCode?: number;
}

interface AppState {
  input: string;
  ghostText: string;
  isThinking: boolean;
  sessions: ShellSession[];
  activeSessionId: string;
  commandHistory: string[];
  historyIndex: number;
  hints: string[];
  selectedHintIndex: number;
  provider: string;
  model: string;
  apiKeys: Record<string, string>;
  ollamaUrl: string;
  theme: string;
  maxHistorySize: number;
  userConfig: LensConfig;
  view: 'shell' | 'config' | 'history' | 'suggestions' | 'output' | 'tasks' | 'task-output' | 'aliases';
  outputViewQuery: string;
  backgroundTasks: BackgroundTask[];
  selectedTaskId: string | null;
  error: string | null;
  scrollOffset: number;
  cwd: string; // compatibility for ProjectAnalyzer
  conversationHistory: { role: string; content: string }[];
  aliases: AliasEntry[];
  pendingSafetyCheck: SafetyCheck | null;
  suggestions: SuggestionItem[];
  selectedSuggestionIndex: number;
  aiFixSuggestion: string | null;
  pendingOrchestrationPlan: OrchestrationItem[] | null;

  // Actions
  addSession: (cwd: string) => string;
  removeSession: (id: string) => void;
  setActiveSession: (id: string) => void;
  setInput: (text: string) => void;
  setGhostText: (text: string) => void;
  setHints: (hints: string[]) => void;
  setSelectedHintIndex: (index: number) => void;
  setIsThinking: (thinking: boolean) => void;
  addHistory: (entry: Omit<HistoryEntry, 'id'>) => void;
  addHistoryBatch: (entries: Omit<HistoryEntry, 'id'>[]) => void;
  addCommandHistory: (cmd: string) => void;
  setHistoryIndex: (index: number) => void;
  setProvider: (provider: string) => void;
  setModel: (model: string) => void;
  setApiKey: (provider: string, key: string) => void;
  setOllamaUrl: (url: string) => void;
  setError: (error: string | null) => void;
  scrollUp: (amount: number) => void;
  scrollDown: (amount: number) => void;
  resetScroll: () => void;
  setCwd: (cwd: string) => void;
  setAliases: (aliases: AliasEntry[]) => void;
  setPendingSafetyCheck: (check: SafetyCheck | null) => void;
  setTheme: (theme: string) => void;
  setMaxHistorySize: (size: number) => void;
  setSuggestions: (suggestions: SuggestionItem[]) => void;
  setSelectedSuggestionIndex: (index: number) => void;
  setAiFixSuggestion: (suggestion: string | null) => void;
  setShellBusy: (busy: boolean) => void;
  setPendingOrchestrationPlan: (plan: OrchestrationItem[] | null) => void;
  setSelectedTaskId: (id: string | null) => void;
  addConversation: (role: string, content: string) => void;
  clearConversation: () => void;
}

export const useAppStore = create<AppState>((set, _get) => ({
  input: '',
  ghostText: '',
  isThinking: false,
  sessions: [
    { id: 'default', name: 'bash', cwd: process.cwd(), history: [], isShellBusy: false, shellPrompt: '' }
  ],
  activeSessionId: 'default',
  commandHistory: [],
  historyIndex: 0,
  hints: [],
  selectedHintIndex: 0,
  provider: initialConfig.provider || 'Ollama',
  model: initialConfig.model || 'llama3.1:latest',
  apiKeys: initialConfig.apiKeys || {},
  ollamaUrl: initialConfig.ollamaUrl || 'http://localhost:11434',
  theme: initialConfig.theme || 'dark',
  maxHistorySize: initialConfig.maxHistorySize || 50,
  userConfig: loadUserConfig(),
  view: 'shell',
  outputViewQuery: '',
  error: null,
  scrollOffset: 0,
  cwd: process.cwd(),
  aliases: [],
  pendingSafetyCheck: null,
  suggestions: [],
  selectedSuggestionIndex: 0,
  aiFixSuggestion: null,
  pendingOrchestrationPlan: null,
  conversationHistory: [],
  backgroundTasks: [],
  selectedTaskId: null,

  addSession: (cwd) => {
    const id = crypto.randomUUID();
    const newSession: ShellSession = {
      id,
      name: 'bash',
      cwd,
      history: [],
      isShellBusy: false,
      shellPrompt: ''
    };
    set((state) => ({
      sessions: [...state.sessions, newSession],
      activeSessionId: id
    }));
    return id;
  },
  removeSession: (id) => set((state) => {
    if (state.sessions.length <= 1) return state;
    const sessions = state.sessions.filter(s => s.id !== id);
    const activeSessionId = state.activeSessionId === id ? sessions[0].id : state.activeSessionId;
    return { sessions, activeSessionId };
  }),
  setActiveSession: (activeSessionId) => set({ activeSessionId }),
  setInput: (text) => set({ input: text }),
  setGhostText: (text) => set({ ghostText: text }),
  setHints: (hints) => set({ hints, selectedHintIndex: 0 }),
  setSelectedHintIndex: (index) => set({ selectedHintIndex: index }),
  setIsThinking: (thinking) => set({ isThinking: thinking }),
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
          history = [
            ...history,
            { ...entry, id: crypto.randomUUID(), timestamp: Date.now() },
          ].slice(-500);
        }
        return { ...s, history };
      });
      return { sessions };
    }),
  addHistoryBatch: (entries) =>
    set((state) => {
      const sessions = state.sessions.map(s => {
        if (s.id !== state.activeSessionId) return s;
        const newEntries = entries.map((e) => ({
          ...e,
          id: crypto.randomUUID(),
          timestamp: Date.now(),
        }));
        return { ...s, history: [...s.history, ...newEntries].slice(-500) };
      });
      return { sessions };
    }),
  addCommandHistory: (cmd) => set((state) => {
    const newHistory = [...state.commandHistory, cmd].slice(-100);
    return { commandHistory: newHistory, historyIndex: newHistory.length };
  }),
  setHistoryIndex: (index) => set({ historyIndex: index }),
  setProvider: (provider) => {
    set({ provider });
    saveConfig({ provider });
  },
  setModel: (model) => {
    set({ model });
    saveConfig({ model });
  },
  setApiKey: (provider, key) => set((state) => {
    const apiKeys = { ...state.apiKeys, [provider]: key };
    saveConfig({ apiKeys });
    return { apiKeys };
  }),
  setOllamaUrl: (ollamaUrl) => {
    set({ ollamaUrl });
    saveConfig({ ollamaUrl });
  },
  setError: (error) => set({ error }),
  scrollUp: (amount) => set((state) => {
    const active = state.sessions.find(s => s.id === state.activeSessionId);
    const histLen = active ? active.history.length : 0;
    return {
      scrollOffset: Math.min(state.scrollOffset + amount, Math.max(0, histLen - 5))
    };
  }),
  scrollDown: (amount) => set((state) => ({
    scrollOffset: Math.max(0, state.scrollOffset - amount)
  })),
  resetScroll: () => set({ scrollOffset: 0 }),
  setCwd: (cwd) => set((state) => ({
    cwd, // sync for context parser
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, cwd } : s)
  })),
  setAliases: (aliases) => set({ aliases }),
  setPendingSafetyCheck: (check) => set({ pendingSafetyCheck: check }),
  setTheme: (theme) => {
    set({ theme });
    saveConfig({ theme });
  },
  setMaxHistorySize: (maxHistorySize) => {
    set({ maxHistorySize });
    saveConfig({ maxHistorySize });
  },
  setSuggestions: (suggestions) => set({ suggestions, selectedSuggestionIndex: 0 }),
  setSelectedSuggestionIndex: (index) => set({ selectedSuggestionIndex: index }),
  setAiFixSuggestion: (suggestion) => set({ aiFixSuggestion: suggestion }),
  setShellBusy: (isShellBusy) => set((state) => ({
    sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, isShellBusy } : s)
  })),
  setPendingOrchestrationPlan: (pendingOrchestrationPlan) => set({ pendingOrchestrationPlan }),
  setSelectedTaskId: (selectedTaskId) => set({ selectedTaskId }),
  addConversation: (role, content) => set((state) => ({
    conversationHistory: [...state.conversationHistory, { role, content }].slice(-20),
  })),
  clearConversation: () => set({ conversationHistory: [] }),
}));
