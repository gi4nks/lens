export interface CompletionResult {
  input: string;
  cursor: number;
}

function escapeCompletion(value: string, tokenPrefix: string): string {
  let quote: 'single' | 'double' | null = null;
  let escaped = false;
  for (const char of tokenPrefix) {
    if (escaped) { escaped = false; continue; }
    if (char === '\\') { escaped = true; continue; }
    if (char === "'" && quote !== 'double') quote = quote === 'single' ? null : 'single';
    else if (char === '"' && quote !== 'single') quote = quote === 'double' ? null : 'double';
  }
  if (quote === 'single') return value.replace(/'/g, "'\\''");
  if (quote === 'double') return value.replace(/[\\"$`]/g, '\\$&');
  return value.replace(/[\\\s\$`"'!#&()*?\[\]{};<>|~]/g, '\\$&');
}

function lastTokenStart(text: string): number {
  let quote: 'single' | 'double' | null = null;
  let escaped = false;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (escaped) { escaped = false; continue; }
    if (char === '\\') { escaped = true; continue; }
    if (char === "'" && quote !== 'double') quote = quote === 'single' ? null : 'single';
    else if (char === '"' && quote !== 'single') quote = quote === 'double' ? null : 'double';
    else if (/\s/.test(char) && !quote) start = i + 1;
  }
  return start;
}

export function applyCompletion(input: string, cursor: number, hint: string, commandHistory: string[]): CompletionResult {
  const chars = Array.from(input);
  const prefix = chars.slice(0, cursor).join('');
  const suffix = chars.slice(cursor).join('');
  const tokenStart = lastTokenStart(prefix);
  let tokenPrefix = prefix.slice(tokenStart);
  const isWholeCommand = cursor === chars.length && tokenStart === 0
    && (hint.startsWith('/') || hint.endsWith(' ') || commandHistory.includes(hint));

  if (isWholeCommand) {
    const result = hint;
    return { input: result, cursor: Array.from(result).length };
  }

  const openingQuote = tokenPrefix[0] === "'" || tokenPrefix[0] === '"' ? tokenPrefix[0] : '';
  const quoteIsClosed = openingQuote !== '' && tokenPrefix.length > 1 && tokenPrefix.endsWith(openingQuote);
  const closingQuote = quoteIsClosed ? openingQuote : '';
  if (quoteIsClosed) tokenPrefix = tokenPrefix.slice(0, -1);
  const directoryPrefix = tokenPrefix.slice(0, tokenPrefix.lastIndexOf('/') + 1)
    || (tokenPrefix.startsWith("'") || tokenPrefix.startsWith('"') ? tokenPrefix[0] : '');
  const escapedHint = escapeCompletion(hint, tokenPrefix);
  const replacement = `${prefix.slice(0, tokenStart)}${directoryPrefix}${escapedHint}${closingQuote}${suffix}`;
  const nextCursor = Array.from(prefix.slice(0, tokenStart) + directoryPrefix + escapedHint + closingQuote).length;
  return { input: replacement, cursor: nextCursor };
}
