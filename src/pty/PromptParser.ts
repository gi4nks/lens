const ANSI_RE = /\x1B\[[0-9;?]*[a-zA-Z]|\x1B[=>]|\x1B\][^\x07]*\x07/g;
const stripAnsi = (s: string) => s.replace(ANSI_RE, '');

export function extractPrompt(raw: string): string | null {
  const lines = raw.split('\n').filter(Boolean);
  if (lines.length === 0) return null;
  const last = stripAnsi(lines[lines.length - 1]);

  if (/[$%#>] $/.test(last)) return lines[lines.length - 1];
  if (!/^\s/.test(last) && !/^(error|warning|done|✔|✘)/i.test(last)) return lines[lines.length - 1];
  return null;
}

export function stripPrompt(output: string): string {
  const lines = output.split('\n');
  if (lines.length === 0) return output;
  const last = stripAnsi(lines[lines.length - 1]);
  if (last && /[$%#>] $/.test(last)) {
    return lines.slice(0, -1).join('\n');
  }
  return output;
}

export function stripPromptFromLines(lines: string[]): { cleaned: string[]; prompt: string | null } {
  if (lines.length === 0) return { cleaned: lines, prompt: null };
  const last = stripAnsi(lines[lines.length - 1]);
  if (last && /[$%#>] $/.test(last)) {
    return { cleaned: lines.slice(0, -1), prompt: lines[lines.length - 1] };
  }
  return { cleaned: lines, prompt: null };
}
