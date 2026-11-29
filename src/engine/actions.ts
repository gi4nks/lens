export type InputAction =
  | { type: 'submit'; text: string }
  | { type: 'signal'; signal: string }
  | { type: 'exit' }
  | { type: 'navigate'; view: string }
  | { type: 'copy-output' }
  | { type: 'scroll'; amount: number }
  | { type: 'tab'; action: 'new' | 'close' | 'next' | 'prev' | 'switch'; index?: number };

export type ActionName =
  | 'shell-interrupt'
  | 'shell-exit'
  | 'job-suspend'
  | 'history-search'
  | 'newline'
  | 'submit'
  | 'backspace'
  | 'delete'
  | 'cursor-left'
  | 'cursor-word-left'
  | 'cursor-word-right'
  | 'cursor-start'
  | 'cursor-end'
  | 'delete-word-backward'
  | 'delete-word-forward'
  | 'kill-line-backward'
  | 'kill-line-forward'
  | 'tab-complete'
  | 'tab-new'
  | 'tab-close'
  | 'tab-next'
  | 'tab-prev'
  | 'tab-switch-1'
  | 'tab-switch-2'
  | 'tab-switch-3'
  | 'tab-switch-4'
  | 'tab-switch-5'
  | 'tab-switch-6'
  | 'tab-switch-7'
  | 'tab-switch-8'
  | 'tab-switch-9'
  | 'history-up'
  | 'history-down'
  | 'accept-ghost'
  | 'scroll-up'
  | 'scroll-down'
  | 'copy-output'
  | 'fix-apply'
  | 'char-input';
