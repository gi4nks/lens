import fs from 'fs';
import path from 'path';
import os from 'os';
import type { HistoryEntry } from '../store/index.js';

const STATE_DIR = path.join(os.homedir(), '.lens');
const STATE_FILE = path.join(STATE_DIR, 'session.json');
const MAX_HISTORY = 1000;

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
  if (!fs.existsSync(STATE_DIR)) {
    fs.mkdirSync(STATE_DIR, { recursive: true });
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
        history: s.history.slice(-MAX_HISTORY),
      })),
      activeSessionId,
      commandHistory: commandHistory ?? [],
      timestamp: Date.now(),
    };
    fs.writeFileSync(STATE_FILE, JSON.stringify(state, null, 2));
  } catch {
    // Silently fail — state persistence is best-effort
  }
}

/**
 * Load saved session state from disk.
 */
export function loadSessionState(): SessionState | null {
  try {
    if (!fs.existsSync(STATE_FILE)) return null;
    const raw = fs.readFileSync(STATE_FILE, 'utf-8');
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
  try {
    if (fs.existsSync(STATE_FILE)) {
      fs.unlinkSync(STATE_FILE);
    }
  } catch {
    // Best-effort
  }
}
