const ASSIGNMENT_RE = /(^|[\s,{;])(["']?[A-Za-z_][A-Za-z0-9_-]*["']?\s*(?:=|:)\s*)(?:"([^"]*)"|'([^']*)'|([^\s;&|,}]+))/g;
const SENSITIVE_NAME_RE = /(?:api[_-]?key|(?:access|auth)?[_-]?token|password|passwd|secret|private[_-]?key)/i;
const SECRET_OPTION_RE = /(--(?:api[-_]?key|access[-_]?token|auth[-_]?token|token|password|passwd|secret|client[-_]?secret|private[-_]?key)(?:=|\s+))(?:"([^"]*)"|'([^']*)'|([^\s;&|]+))/gi;
const AUTH_HEADER_RE = /(\b(?:authorization|proxy-authorization|x-api-key|api-key)\s*:\s*)(?:(bearer|basic)\s+)?([^\s"';,]+)/gi;
const URL_PASSWORD_RE = /(\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@]+:)[^\s/@]+(@)/gi;
const PRIVATE_KEY_BLOCK_RE = /-----BEGIN ([A-Z0-9 ]*PRIVATE KEY)-----[\s\S]*?-----END \1-----/g;

/** Redacts credential values while keeping surrounding commands and output useful. */
export function redactHistoryText(text: string, command = false): string {
  if (command && text.startsWith(' ')) return '[REDACTED]'; // leading space = intentionally hidden (zsh convention)

  return text
    .replace(ASSIGNMENT_RE, (_match, boundary: string, prefix: string, doubleQuoted: string | undefined, singleQuoted: string | undefined, bareValue: string | undefined) => {
      const name = prefix.replace(/["'\s:=]/g, '');
      const originalValue = doubleQuoted !== undefined ? `"${doubleQuoted}"` : singleQuoted !== undefined ? `'${singleQuoted}'` : bareValue;
      const value = SENSITIVE_NAME_RE.test(name)
        ? doubleQuoted !== undefined ? `"[REDACTED]"` : singleQuoted !== undefined ? `'[REDACTED]'` : '[REDACTED]'
        : originalValue;
      return `${boundary}${prefix}${value ?? ''}`;
    })
    .replace(SECRET_OPTION_RE, (_match, prefix: string, doubleQuoted: string | undefined, singleQuoted: string | undefined) => {
      const value = doubleQuoted !== undefined ? `"[REDACTED]"` : singleQuoted !== undefined ? `'[REDACTED]'` : '[REDACTED]';
      return `${prefix}${value}`;
    })
    .replace(AUTH_HEADER_RE, (_match, prefix: string, scheme: string | undefined) => `${prefix}${scheme ? `${scheme} ` : ''}[REDACTED]`)
    .replace(URL_PASSWORD_RE, '$1[REDACTED]$2')
    .replace(PRIVATE_KEY_BLOCK_RE, '[REDACTED]');
}
