import fs from 'fs';
import path from 'path';
import os from 'os';
import type { HistoryEntry } from '../store/index.js';
import { redactHistoryText } from '../history/redaction.js';

const MAX_HISTORY = 1000;
const SESSION_SAVE_DEBOUNCE_MS = 250;

function stateDir(): string {
  return path.join(os.homedir(), '.lens');
}

function stateFile(): string {
  return path.join(stateDir(), 'session.json');
}

let pendingSaveTimer: ReturnType<typeof setTimeout> | undefined;
let pendingSave: { sessions: StoreSession[]; activeSessionId: string; commandHistory?: string[] } | undefined;

export interface SavedSession {
  id: string;
  name: string;
  cwd: string;
  history: HistoryEntry[];
}

export interface SessionState {
  pid: number;
  sessions: SavedSession[];
  activeSessionId: string;
  commandHistory: string[];
  timestamp: number;
}

interface StoreSession {
  id: string;
  name: string;
  cwd: string;
  history: HistoryEntry[];
}

function ensureDir(): void {
  const dir = stateDir();
  if (!fs.existsSync(dir)) {
    fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  }
}

/**
 * Save current session state to disk.
 * Called after every command completion and on session changes.
 */
export function saveSessionState(sessions: StoreSession[], activeSessionId: string, commandHistory?: string[]): void {
  try {
    ensureDir();
    const state: SessionState = {
      pid: process.pid,
      sessions: sessions.map(s => ({
        id: s.id,
        name: s.name,
        cwd: s.cwd,
        history: s.history.slice(-MAX_HISTORY).map(entry => ({
          ...entry,
          content: redactHistoryText(entry.content),
          ...(entry.command ? { command: redactHistoryText(entry.command, true) } : {}),
        })),
      })),
      activeSessionId,
      commandHistory: (commandHistory ?? [])
        .map(command => redactHistoryText(command, true))
        .filter(command => command !== '[REDACTED]'),
      timestamp: Date.now(),
    };
    const file = stateFile();
    const temporary = `${file}.${process.pid}.tmp`;
    try {
      fs.writeFileSync(temporary, JSON.stringify(state, null, 2), { mode: 0o600 });
      fs.renameSync(temporary, file);
    } finally {
      try { fs.unlinkSync(temporary); } catch {}
    }
  } catch {
    // Silently fail — state persistence is best-effort
  }
}

/** Coalesces rapid TUI updates and writes only the latest recovery snapshot. */
export function scheduleSessionStateSave(sessions: StoreSession[], activeSessionId: string, commandHistory?: string[]): void {
  pendingSave = { sessions, activeSessionId, commandHistory };
  if (pendingSaveTimer) clearTimeout(pendingSaveTimer);
  pendingSaveTimer = setTimeout(flushPendingSessionSave, SESSION_SAVE_DEBOUNCE_MS);
}

export function flushPendingSessionSave(): void {
  if (pendingSaveTimer) clearTimeout(pendingSaveTimer);
  pendingSaveTimer = undefined;
  const current = pendingSave;
  pendingSave = undefined;
  if (current) saveSessionState(current.sessions, current.activeSessionId, current.commandHistory);
}

function cancelPendingSessionSave(): void {
  if (pendingSaveTimer) clearTimeout(pendingSaveTimer);
  pendingSaveTimer = undefined;
  pendingSave = undefined;
}

/**
 * Load saved session state from disk.
 */
export function loadSessionState(): SessionState | null {
  try {
    const file = stateFile();
    if (!fs.existsSync(file)) return null;
    const raw = fs.readFileSync(file, 'utf-8');
    return JSON.parse(raw) as SessionState;
  } catch {
    return null;
  }
}

/**
 * Check if lens crashed by comparing saved PID against running processes.
 * Returns the saved state if a crash is detected, null otherwise.
 */
export function checkCrashRecovery(): { state: SessionState; isStale: boolean } | null {
  const state = loadSessionState();
  if (!state) return null;

  // State older than 1 hour is considered stale (don't restore)
  const isStale = Date.now() - state.timestamp > 3600_000;

  // Check if the saved PID is still alive
  try {
    process.kill(state.pid, 0);
    // Process exists — lens is still running or PID was recycled
    // If it's been more than 30 seconds, assume PID was recycled (crash detected)
    if (!isStale && Date.now() - state.timestamp < 30_000) {
      return null; // Likely still running
    }
  } catch {
    // Process doesn't exist — crash detected
  }

  return { state, isStale };
}

/**
 * Clear saved session state (on clean exit).
 */
export function clearSessionState(): void {
  cancelPendingSessionSave();
  try {
    const file = stateFile();
    if (fs.existsSync(file)) {
      fs.unlinkSync(file);
    }
  } catch {
    // Best-effort
  }
}
