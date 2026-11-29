import { runCommandExecutor, runCommandMetadata } from '../harness/shell-tool.js';

export interface LocalInspectionResult {
  command: string;
  executed: boolean;
  status: 'success' | 'empty' | 'error';
  output?: string;
  filePath?: string;
  sizeBytes?: number;
  message?: string;
}

export interface LocalInspectionDependencies {
  checkPolicy?: (command: string, cwd: string) => string | null;
  execute?: (command: string, cwd: string) => Promise<{ exit_code: number; output: string }>;
}

function normalizeQuery(query: string): string {
  return query
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .replace(/[’']/g, ' ')
    .toLowerCase();
}

export function isLargestFileQuestion(query: string): boolean {
  const text = normalizeQuery(query.trim());
  if (!text || /^(?:how\s+(?:do|can)|come\s+(?:faccio|posso)|quale\s+comando)\b/.test(text)) return false;

  const mentionsFile = /\b(?:file|files|documento|documenti)\b/.test(text);
  const asksForLargest = /\b(?:piu\s+grande|piu\s+grosso|piu\s+grossa|maggiore|largest|biggest|most\s+space)\b/.test(text);
  const hasLocalScope = /\b(?:cartella|directory|folder|dir|progetto|repo|repository|qui|here|current)\b/.test(text);
  return mentionsFile && asksForLargest && hasLocalScope;
}

function largestFileCommand(): string | null {
  if (process.platform === 'darwin') {
    return "find . -type f -exec stat -f '%z %N' {} + | sort -nr | head -n 1";
  }
  if (process.platform === 'linux') {
    return "find . -type f -printf '%s %p\\n' | sort -nr | head -n 1";
  }
  return null;
}

function defaultPolicyError(command: string, cwd: string): string | null {
  const policyCheck = runCommandMetadata({ cwd }).policyCheck;
  const result = policyCheck?.({ cmd: command });
  if (!result || result.ok) return null;
  return result.violations.map((violation) => violation.actual || violation.message).join('; ')
    || 'blocked by the active command policy';
}

async function defaultExecute(command: string, cwd: string): Promise<{ exit_code: number; output: string }> {
  const result = await runCommandExecutor({ cmd: command, timeoutMs: 30_000 }, cwd);
  return {
    exit_code: typeof result.exit_code === 'number' ? result.exit_code : 1,
    output: typeof result.output === 'string' ? result.output : '',
  };
}

/** Answer the supported local file-size question using one fixed, read-only command. */
export async function inspectLocalQuestion(
  query: string,
  cwd: string,
  dependencies: LocalInspectionDependencies = {},
): Promise<LocalInspectionResult | null> {
  if (!isLargestFileQuestion(query)) return null;

  const command = largestFileCommand();
  if (!command) {
    return { command: '', executed: false, status: 'error', message: `Local inspection is not supported on ${process.platform}.` };
  }

  let executed = false;
  try {
    const policyError = (dependencies.checkPolicy ?? defaultPolicyError)(command, cwd);
    if (policyError) {
      return { command, executed: false, status: 'error', message: `Blocked by Lens safety policy: ${policyError}` };
    }

    executed = true;
    const result = await (dependencies.execute ?? defaultExecute)(command, cwd);
    if (result.exit_code !== 0) {
      return { command, executed, status: 'error', output: result.output, message: result.output || `Command exited with code ${result.exit_code}.` };
    }

    const line = result.output.trim().split(/\r?\n/, 1)[0] || '';
    if (!line) return { command, executed, status: 'empty', output: '' };

    const separator = line.indexOf(' ');
    const sizeBytes = Number(separator >= 0 ? line.slice(0, separator) : NaN);
    const filePath = separator >= 0 ? line.slice(separator + 1) : '';
    if (!Number.isSafeInteger(sizeBytes) || sizeBytes < 0 || !filePath) {
      return { command, executed, status: 'error', output: result.output, message: 'Could not parse the file size result.' };
    }
    return { command, executed, status: 'success', output: result.output, filePath, sizeBytes };
  } catch (error) {
    return {
      command,
      executed,
      status: 'error',
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

export function formatFileSize(sizeBytes: number): string {
  if (sizeBytes < 1024) return `${sizeBytes} B`;
  const units = ['KiB', 'MiB', 'GiB', 'TiB'];
  let value = sizeBytes;
  let unitIndex = -1;
  do {
    value /= 1024;
    unitIndex++;
  } while (value >= 1024 && unitIndex < units.length - 1);
  return `${value.toFixed(1)} ${units[unitIndex]}`;
}
