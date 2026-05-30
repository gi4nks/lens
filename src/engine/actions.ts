export type InputAction =
  | { type: 'submit'; text: string }
  | { type: 'signal'; signal: string }
  | { type: 'exit' }
  | { type: 'navigate'; view: string }
  | { type: 'copy-output' }
  | { type: 'scroll'; amount: number };

export type ActionName =
  | 'shell-interrupt'
  | 'shell-exit'
  | 'job-suspend'
  | 'history-search'
  | 'newline'
  | 'submit'
  | 'backspace'
  | 'delete'
  | 'tab-complete'
  | 'history-up'
  | 'history-down'
  | 'accept-ghost'
  | 'scroll-up'
  | 'scroll-down'
  | 'copy-output'
  | 'fix-apply'
  | 'char-input';
