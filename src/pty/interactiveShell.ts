/** SSH needs the terminal's input and control sequences, unlike captured shell commands. */
export function isInteractiveShellCommand(command: string): boolean {
  const normalized = command.trim().replace(/^(?:(?:sudo|command|env)\s+)+/, '');
  return /^(?:\S+\/)?ssh(?:\s|$)/.test(normalized);
}

interface TerminalKey {
  return?: boolean;
  backspace?: boolean;
  delete?: boolean;
  tab?: boolean;
  escape?: boolean;
  upArrow?: boolean;
  downArrow?: boolean;
  rightArrow?: boolean;
  leftArrow?: boolean;
  pageUp?: boolean;
  pageDown?: boolean;
  home?: boolean;
  end?: boolean;
  ctrl?: boolean;
  meta?: boolean;
}

export function encodeTerminalKey(input: string, key: TerminalKey): string {
  let sequence = input;
  if (key.return) sequence = '\r';
  else if (key.backspace || key.delete) sequence = key.delete ? '\x1b[3~' : '\x7f';
  else if (key.tab) sequence = '\t';
  else if (key.escape) sequence = '\x1b';
  else if (key.upArrow) sequence = '\x1b[A';
  else if (key.downArrow) sequence = '\x1b[B';
  else if (key.rightArrow) sequence = '\x1b[C';
  else if (key.leftArrow) sequence = '\x1b[D';
  else if (key.pageUp) sequence = '\x1b[5~';
  else if (key.pageDown) sequence = '\x1b[6~';
  else if (key.home) sequence = '\x1b[H';
  else if (key.end) sequence = '\x1b[F';
  else if (key.ctrl && input.length === 1) {
    const code = input.toLowerCase().charCodeAt(0);
    if (code >= 97 && code <= 122) sequence = String.fromCharCode(code - 96);
    else return '';
  } else if (key.ctrl) return '';

  if (key.meta && sequence && !sequence.startsWith('\x1b')) sequence = `\x1b${sequence}`;
  return sequence;
}
