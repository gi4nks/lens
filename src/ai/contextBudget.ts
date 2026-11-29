import type { Message } from './types.js';

export interface OllamaModelBudget {
  contextTokens: number;
  inputTokens: number;
  maxOutputTokens: number;
}

export interface BudgetedPrompt {
  messages: Message[];
  estimatedInputTokens: number;
  compacted: boolean;
}

const FORMAT_MARGIN_TOKENS = 128;
const CHARS_PER_ESTIMATED_TOKEN = 2;

export function ollamaModelBudget(model: string): OllamaModelBudget | undefined {
  const tag = model.trim().toLowerCase();
  if (tag === 'qwen3.5:9b-mlx') {
    return { contextTokens: 8192, inputTokens: 7000, maxOutputTokens: 1064 };
  }
  if (tag === 'gemma4:12b-mlx' || tag === 'gemma4:12b-mlx-12k') {
    return { contextTokens: 12288, inputTokens: 10500, maxOutputTokens: 1660 };
  }
  return undefined;
}

/** Conservative estimate for English/Italian prose mixed with code and JSON. */
export function estimateInputTokens(messages: Message[]): number {
  const contentTokens = messages.reduce(
    (sum, message) => sum + Math.ceil(message.content.length / CHARS_PER_ESTIMATED_TOKEN) + 4,
    0,
  );
  return contentTokens + FORMAT_MARGIN_TOKENS;
}

function clipText(text: string, maxTokens: number): string {
  const maxChars = Math.max(0, maxTokens * CHARS_PER_ESTIMATED_TOKEN);
  if (text.length <= maxChars) return text;
  if (maxChars <= 32) return text.slice(-maxChars);
  const marker = '\n[older context omitted]\n';
  const available = Math.max(0, maxChars - marker.length);
  const head = Math.floor(available * 0.35);
  return `${text.slice(0, head)}${marker}${text.slice(-(available - head))}`;
}

function summarizeText(text: string): string {
  const normalized = text.replace(/\s+/g, ' ').trim();
  if (normalized.length <= 240) return normalized;

  const sentences = normalized.match(/[^.!?]+[.!?]+|[^.!?]+$/g) ?? [normalized];
  const important = sentences.filter((sentence) =>
    /\b(decid(?:ed|e|iamo)|decision(?:s|e|i)?|must|should|constraint|limit|avoid|open|pending|todo|require|serve|vincol)\b/i.test(sentence),
  );
  const selected = important.length > 0 ? important : [sentences[0]!, sentences.at(-1)!];
  const result = [...new Set(selected)].join(' ').replace(/\s+/g, ' ').trim();
  return result.length <= 240 ? result : `${result.slice(0, 180)}…${result.slice(-56)}`;
}

function groupTurns(messages: Message[]): Message[][] {
  const turns: Message[][] = [];
  for (const message of messages) {
    if (message.role === 'user' || turns.length === 0) turns.push([message]);
    else turns[turns.length - 1]!.push(message);
  }
  return turns;
}

function fitHistory(history: Message[], maxTokens: number): { messages: Message[]; compacted: boolean } {
  if (history.length === 0 || maxTokens <= 0) return { messages: [], compacted: history.length > 0 };
  if (estimateInputTokens(history) <= maxTokens) return { messages: history, compacted: false };

  const turns = groupTurns(history);
  const recentTurns: Message[][] = [];
  let recentTokens = 0;
  const recentLimit = Math.floor(maxTokens * 0.65);
  let firstRecentIndex = turns.length;

  for (let i = turns.length - 1; i >= 0; i--) {
    const turn = turns[i]!;
    const tokens = estimateInputTokens(turn) - FORMAT_MARGIN_TOKENS;
    if (recentTokens + tokens > recentLimit) break;
    recentTurns.unshift(turn);
    recentTokens += tokens;
    firstRecentIndex = i;
  }

  const olderTurns = turns.slice(0, firstRecentIndex);
  let summaryText = olderTurns.flatMap((turn) => turn.map((message) =>
    `${message.role === 'user' ? 'User' : 'Assistant'}: ${summarizeText(message.content)}`,
  )).join('\n');
  const summaryBudget = Math.max(0, maxTokens - recentTokens - 12);
  let recent = [...recentTurns];
  let summary = summaryText ? clipText(summaryText, summaryBudget) : '';
  const build = () => [
    ...(summary ? [{ role: 'system' as const, content: `Earlier conversation summary (condensed):\n${summary}` }] : []),
    ...recent.flat(),
  ];
  let messages = build();

  // If the estimate still exceeds its share, shrink the summary first, then
  // remove the oldest complete turn. Never split a recent user/assistant pair.
  while (messages.length > 0 && estimateInputTokens(messages) > maxTokens) {
    const summaryTokens = Math.ceil(summary.length / CHARS_PER_ESTIMATED_TOKEN);
    if (summary && summaryTokens > 0) {
      const overflow = estimateInputTokens(messages) - maxTokens;
      summary = clipText(summary, Math.max(0, summaryTokens - overflow - 8));
    } else {
      recent.shift();
    }
    messages = build();
  }
  return { messages, compacted: true };
}

/**
 * Fits Lens's disposable prompt copy to a model budget. Instructions and the
 * latest request stay intact; old context is condensed, then recent turns are
 * retained as complete user/assistant groups when space permits.
 */
export function fitPromptToBudget(input: {
  model: string;
  instructions: string;
  context: string;
  history: Message[];
  request: string;
  reserveTokens?: number;
}): BudgetedPrompt {
  const budget = ollamaModelBudget(input.model);
  const fixed = [
    { role: 'system' as const, content: input.instructions },
    { role: 'user' as const, content: input.request },
  ];
  if (!budget) {
    return {
      messages: [fixed[0]!, ...(input.context ? [{ role: 'system' as const, content: input.context }] : []), ...input.history, fixed[1]!],
      estimatedInputTokens: estimateInputTokens([...fixed, ...input.history]),
      compacted: false,
    };
  }

  const inputLimit = Math.max(0, budget.inputTokens - Math.max(0, input.reserveTokens ?? 0));
  const fixedTokens = estimateInputTokens(fixed);
  if (fixedTokens > inputLimit) {
    throw new Error(`Current request and system instructions exceed the ${inputLimit}-token input budget for ${input.model}; shorten or split the request.`);
  }

  const available = inputLimit - fixedTokens;
  const rawContextTokens = input.history.length > 0 ? Math.floor(available * 0.6) : available;
  // When reserveTokens > 0 (agent tool turns), keep ambient system context
  // bounded so WiseAIProvider.streamWithTools does not consume the tool-result
  // budget with multi-kilobyte shell/project context on subsequent steps.
  const contextTokens = (input.reserveTokens ?? 0) > 0 ? Math.min(rawContextTokens, 600) : rawContextTokens;
  const historyTokens = Math.max(0, available - contextTokens);
  let context = clipText(input.context, contextTokens);
  const history = fitHistory(input.history, historyTokens);
  const build = () => [
    fixed[0]!,
    ...(context ? [{ role: 'system' as const, content: context }] : []),
    ...history.messages,
    fixed[1]!,
  ];
  let messages = build();

  while (estimateInputTokens(messages) > inputLimit && context.length > 0) {
    const overflow = estimateInputTokens(messages) - inputLimit;
    context = clipText(context, Math.max(0, Math.ceil(context.length / CHARS_PER_ESTIMATED_TOKEN) - overflow - 8));
    messages = build();
  }
  if (estimateInputTokens(messages) > inputLimit) {
    throw new Error(`Current request and system instructions exceed the ${inputLimit}-token input budget for ${input.model}; shorten or split the request.`);
  }

  return {
    messages,
    estimatedInputTokens: estimateInputTokens(messages),
    compacted: context !== input.context || history.compacted,
  };
}

/** Applies the same limit at the provider boundary for non-/gpt call paths. */
export function fitMessagesToBudget(messages: Message[], model: string, reserveTokens = 0): BudgetedPrompt {
  const budget = ollamaModelBudget(model);
  if (!budget) {
    return { messages, estimatedInputTokens: estimateInputTokens(messages), compacted: false };
  }

  const inputLimit = Math.max(0, budget.inputTokens - Math.max(0, reserveTokens));
  const lastRequestIndex = messages.findLastIndex((message) => message.role !== 'system');
  if (lastRequestIndex < 0) {
    const estimatedInputTokens = estimateInputTokens(messages);
    if (estimatedInputTokens > inputLimit) {
      throw new Error(`System instructions exceed the ${inputLimit}-token input budget for ${model}.`);
    }
    return { messages, estimatedInputTokens, compacted: false };
  }

  const systems = messages.filter((message) => message.role === 'system');
  const primarySystem = systems[0];
  const extraContextRaw = systems.slice(1).map((m) => m.content).join('\n\n');
  const history = messages.slice(0, lastRequestIndex).filter((message) => message.role !== 'system');
  const request = messages[lastRequestIndex]!;
  const fixed = [...(primarySystem ? [primarySystem] : []), request];
  if (estimateInputTokens(fixed) > inputLimit) {
    throw new Error(`Current request and system instructions exceed the ${inputLimit}-token input budget for ${model}; shorten or split the request.`);
  }

  const available = inputLimit - estimateInputTokens(fixed);
  const rawContextShare = extraContextRaw
    ? (history.length > 0 ? Math.floor(available * 0.6) : available)
    : 0;
  const contextShare = reserveTokens > 0 ? Math.min(rawContextShare, 600) : rawContextShare;
  let clippedContext = extraContextRaw ? clipText(extraContextRaw, contextShare) : '';
  const fittedHistory = fitHistory(history, Math.max(0, available - (clippedContext ? Math.ceil(clippedContext.length / CHARS_PER_ESTIMATED_TOKEN) + 4 : 0)));
  const build = () => [
    ...(primarySystem ? [primarySystem] : []),
    ...(clippedContext ? [{ role: 'system' as const, content: clippedContext }] : []),
    ...fittedHistory.messages,
    request,
  ];
  let fittedMessages = build();
  while (estimateInputTokens(fittedMessages) > inputLimit && clippedContext.length > 0) {
    const overflow = estimateInputTokens(fittedMessages) - inputLimit;
    clippedContext = clipText(clippedContext, Math.max(0, Math.ceil(clippedContext.length / CHARS_PER_ESTIMATED_TOKEN) - overflow - 8));
    fittedMessages = build();
  }
  const estimatedInputTokens = estimateInputTokens(fittedMessages);
  if (estimatedInputTokens > inputLimit) {
    throw new Error(`Current request and system instructions exceed the ${inputLimit}-token input budget for ${model}; shorten or split the request.`);
  }
  return {
    messages: fittedMessages,
    estimatedInputTokens,
    compacted: fittedHistory.compacted || clippedContext !== extraContextRaw,
  };
}

/**
 * Fits the AI SDK's per-step message history, including tool calls/results.
 * Older user turns are removed only as complete groups, so an assistant
 * tool-call message is never separated from its corresponding tool result.
 */
export function fitModelMessagesToBudget<T extends { role: string; content: unknown }>(
  messages: T[],
  model: string,
  reserveTokens = 0,
): { messages: T[]; estimatedInputTokens: number; compacted: boolean } {
  const budget = ollamaModelBudget(model);
  if (!budget) return { messages, estimatedInputTokens: estimateModelMessages(messages), compacted: false };
  const limit = Math.max(0, budget.inputTokens - Math.max(0, reserveTokens));
  if (estimateModelMessages(messages) <= limit) {
    return { messages, estimatedInputTokens: estimateModelMessages(messages), compacted: false };
  }

  const turns: T[][] = [];
  for (const message of messages) {
    if (message.role === 'user' || turns.length === 0) turns.push([message]);
    else turns[turns.length - 1]!.push(message);
  }
  const rawLatest = turns.at(-1) ?? [];
  const latest = compactLatestTurnToolOutputs(rawLatest, limit);
  const latestCompacted = latest !== rawLatest;
  if (estimateModelMessages(latest) > limit) {
    throw new Error(`Current request and its tool results exceed the ${limit}-token input budget for ${model}; narrow the request or tool output.`);
  }

  const older = turns.slice(0, -1).flat();
  const summaries = older.map(message => {
    const text = typeof message.content === 'string' ? message.content : JSON.stringify(message.content);
    const compact = text.replace(/\s+/g, ' ').trim();
    return compact ? compact.slice(0, 220) : '';
  }).filter(Boolean);
  const summary = summaries.length
    ? [{ role: 'user', content: `Earlier conversation context (condensed; tool results may be incomplete):\n${summaries.join('\n')}` } as T]
    : [];
  let fitted = [...summary, ...latest];
  while (summary.length && estimateModelMessages(fitted) > limit) {
    const summaryText = summary[0]!.content;
    if (typeof summaryText !== 'string' || summaryText.length <= 48) {
      summary.length = 0;
    } else {
      summary[0] = { ...summary[0]!, content: `${summaryText.slice(0, Math.max(32, summaryText.length - (estimateModelMessages(fitted) - limit) * CHARS_PER_ESTIMATED_TOKEN))}…` };
    }
    fitted = [...summary, ...latest];
  }
  if (estimateModelMessages(fitted) > limit) {
    throw new Error(`Current request and its tool results exceed the ${limit}-token input budget for ${model}; narrow the request or tool output.`);
  }
  return { messages: fitted, estimatedInputTokens: estimateModelMessages(fitted), compacted: true || latestCompacted };
}

const COMPACT_SKIP_KEYS = new Set(['type', 'toolCallId', 'toolName', 'toolId', 'path', 'role', 'status']);

function truncateToolPayloadValue(value: unknown, maxStringChars: number, key?: string): unknown {
  if (typeof value === 'string') {
    if ((key && COMPACT_SKIP_KEYS.has(key)) || value.length <= maxStringChars) return value;
    const marker = '\n[tool output truncated to fit model context]\n';
    if (maxStringChars <= marker.length + 32) {
      return `${value.slice(0, Math.max(0, maxStringChars - 1))}…`;
    }
    const available = maxStringChars - marker.length;
    const head = Math.floor(available * 0.65);
    return `${value.slice(0, head)}${marker}${value.slice(-(available - head))}`;
  }
  if (Array.isArray(value)) {
    return value.map((item) => truncateToolPayloadValue(item, maxStringChars));
  }
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      out[k] = truncateToolPayloadValue(v, maxStringChars, k);
    }
    return out;
  }
  return value;
}

function compactLatestTurnToolOutputs<T extends { role: string; content: unknown }>(turn: T[], limit: number): T[] {
  if (estimateModelMessages(turn) <= limit) return turn;
  if (!turn.some((m) => m.role === 'tool')) return turn;

  let maxChars = 4000;
  let current = turn;
  while (estimateModelMessages(current) > limit && maxChars >= 120) {
    current = turn.map((message) =>
      message.role === 'tool'
        ? ({ ...message, content: truncateToolPayloadValue(message.content, maxChars) } as T)
        : message,
    );
    if (estimateModelMessages(current) <= limit) break;
    maxChars = Math.floor(maxChars * 0.65);
  }
  return current;
}

function estimateModelMessages(messages: Array<{ role: string; content: unknown }>): number {
  const characters = messages.reduce((sum, message) => sum + JSON.stringify(message).length, 0);
  return Math.ceil(characters / CHARS_PER_ESTIMATED_TOKEN) + FORMAT_MARGIN_TOKENS;
}
