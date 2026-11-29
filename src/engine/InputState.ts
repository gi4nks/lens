export type InputMode = 'shell' | 'ai' | 'slash';

export interface InkKeyEvent {
  char: string | undefined;
  ctrl: boolean;
  meta: boolean;
  shift: boolean;
  return: boolean;
  escape: boolean;
  backspace: boolean;
  delete: boolean;
  tab: boolean;
  upArrow: boolean;
  downArrow: boolean;
  leftArrow: boolean;
  rightArrow: boolean;
  pageUp: boolean;
  pageDown: boolean;
}

export interface InputState {
  input: string;
  cursor: number;
  mode: InputMode;
  ghostText: string;
  hints: string[];
  hintsInput: string;
  selectedHintIndex: number;
  historyIndex: number;
  isShellBusy: boolean;
  pendingFix: string | null;
  pendingPlan: Array<{ cmd: string; explanation: string }> | null;
}
