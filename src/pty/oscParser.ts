export interface OscParserState {
  pending: string;
}

export interface ParsedPtyChunk {
  output: string;
  cwd: string[];
  exitCodes: number[];
}

/** Remove OSC controls and extract Lens cwd/exit events, including across PTY chunk boundaries. */
export function parsePtyChunk(state: OscParserState, chunk: string): ParsedPtyChunk {
  const input = state.pending + chunk;
  state.pending = '';
  const cwd: string[] = [];
  const exitCodes: number[] = [];
  let output = '';
  let cursor = 0;

  while (cursor < input.length) {
    const start = input.indexOf('\x1b]', cursor);
    if (start < 0) {
      const remainder = input.slice(cursor);
      if (remainder.endsWith('\x1b')) {
        output += remainder.slice(0, -1);
        state.pending = '\x1b';
      } else {
        output += remainder;
      }
      break;
    }
    output += input.slice(cursor, start);

    const bel = input.indexOf('\x07', start + 2);
    const st = input.indexOf('\x1b\\', start + 2);
    const terminator = bel < 0 ? st : st < 0 ? bel : Math.min(bel, st);
    if (terminator < 0) {
      state.pending = input.slice(start);
      break;
    }

    const payload = input.slice(start + 2, terminator);
    const end = terminator + (terminator === bel ? 1 : 2);
    if (payload.startsWith('7;')) {
      const value = payload.slice(2);
      if (value) cwd.push(value);
    } else {
      const exitMatch = /^9001;exitCode=(\d+)$/.exec(payload);
      if (exitMatch) exitCodes.push(Number(exitMatch[1]));
    }
    cursor = end;
  }

  const cleanOutput = output
    .replace(/\r\n/g, '\n')
    .replace(/\r/g, '')
    .replace(/\x1B\[[0-9;]*[A-KFGsuHLMJP]/g, '')
    .replace(/\x1B[PQX^][^\x1B]*\x1B\\/g, '')
    .replace(/\x1B[()][A-Z0-9]/g, '');

  return { output: cleanOutput, cwd, exitCodes };
}
