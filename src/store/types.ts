export interface HistoryEntry {
  id: string;
  type: 'shell' | 'ai' | 'system';
  content: string;
  append?: boolean;
  command?: string;
  timestamp: number;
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
  isShellInteractive?: boolean;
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
