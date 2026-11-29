import { ContextParser } from '../modules/ContextParser.js';
import { historyManager } from '../history/HistoryManager.js';
import { taskTracker } from '../modules/TaskTracker.js';
import { pluginRegistry } from '../plugins/PluginSystem.js';
import { createProvider, resolveProviderEndpoint, Message } from '../ai/Provider.js';
import { fitPromptToBudget, ollamaModelBudget } from '../ai/contextBudget.js';
import { buildEffectiveSystemPrompt } from '../ai/systemPrompts.js';
import { useAppStore } from '../store/index.js';
import { formatFileSize, inspectLocalQuestion, type LocalInspectionResult } from './localInspection.js';
import { runAgentTurn } from '../agent/AgentRuntime.js';
import { requestAgentApproval } from '../agent/ApprovalGate.js';

/**
 * SPEC-105: deterministic progress block injected into /gpt prompts while a
 * harness goal is active. No active goal → no block (backward compatible).
 */
export function buildProgressBlock(): string | null {
  const { harness } = useAppStore.getState();
  if (!harness.activeGoal || !harness.lastProgress) return null;
  const parts = [
    '# harness progress',
    `status: ${harness.lastProgress.status} (score ${harness.lastProgress.score.toFixed(2)})`,
    `satisfied goals: ${harness.satisfiedGoals.join(', ') || '(none)'}`,
    `missing goals: ${harness.missingGoals.join(', ') || '(none)'}`,
    harness.recoveryLevel > 0 ? `recovery level: ${harness.recoveryLevel}` : null,
  ].filter((p): p is string => p !== null);
  return parts.join('\n');
}

export function isQuestionQuery(query: string): boolean {
  const text = query.trim();
  if (!text) return false;
  if (text.endsWith('?')) return true;
  return /^(?:che\b|cosa\b|qual[ei]?\b|quant[oiae]\b|chi\b|dove\b|perch[eé]\b|come\s+(?:mai|funziona|si\s+chiama)\b|spiega\b|riassumi\b|descrivi\b|analizza\b|dimmi\b|elenca\b|mostra(?:mi)?\s+(?:i|il|la|le|gli|lo|qual|che|cosa)\b|what\b|which\b|who\b|where\b|why\b|when\b|how\s+(?:many|much|big|large|long|old|does|do|is|are|can)\b|explain\b|describe\b|summarize\b|analyze\b|tell\s+me\b)/i.test(text);
}

export function isAgentRequest(query: string): boolean {
  if (isQuestionQuery(query)) return true;
  const text = query.trim();
  if (/\b(?:read|leggi|find|trova|search|cerca|inspect|esamina|compare|confronta|analy[sz]e|analizza|summari[sz]e|riassumi)\b/i.test(text)) return true;
  return /(?:^|[\\/])[\w.-]+\.(?:md|mdx|txt|json|ya?ml|toml|ini|ts|tsx|js|jsx|py|go|rs|sh)\b/i.test(text);
}

function isSimpleRequest(query: string, isAutoTranslation: boolean): boolean {
  if (isAutoTranslation) return true;
  const text = query.trim();
  const complex = /\b(?:analy[sz]\w*|debug\w*|diagnos\w*|implement\w*|refactor\w*|architect\w*|design\w*|plan\w*|compare\w*|investig\w*|repair\w*|fix\w*|progetta\w*|architettur\w*|analizza\w*|confronta\w*|investiga\w*|correggi)\b/i.test(text);
  if (text.length <= 180 && !complex) return true;
  return text.length <= 2000 && /\b(?:rewrit\w*|riscriv\w*|extract\w*|estrai|traduc\w*|format\w*|classif\w*|summari[sz]\w*|riassum\w*|short answer|risposta breve)\b/i.test(text);
}

export async function handleGpt(
  query: string,
  cmd: string,
  localInspector: typeof inspectLocalQuestion = inspectLocalQuestion,
): Promise<void> {
  const store = useAppStore.getState();
  const activeSession = store.sessions.find(s => s.id === store.activeSessionId) || store.sessions[0];
  const isAutoTranslation = !cmd.startsWith('/gpt ') && !isAgentRequest(query);

  store.addCommandHistory(cmd);
  store.setIsThinking(true);

  const history = activeSession.history;
  const recentOutput = history
    .slice(-15)
    .map(h => h.type === 'shell' && h.command
      ? `[shell command: ${h.command}] ${h.content}`
      : `[${h.type}] ${h.content}`)
    .join('\n');

  store.addHistory({ type: 'system', content: `✦ ${query}` });

  const cwd = activeSession.cwd;
  const taskContext = taskTracker.getTaskContextString();
  const taskBlock = taskContext ? `\n\nCurrent Task Context:\n${taskContext}` : '';
  const progressBlock = buildProgressBlock();
  const progressSection = progressBlock ? `\n\n${progressBlock}` : '';

  const baseSystemPrompt = buildEffectiveSystemPrompt(isAutoTranslation ? 'nlp_translator' : 'assistant_chat');
  const dispatchedPrompt = isAutoTranslation
    ? baseSystemPrompt
    : pluginRegistry.dispatchSystemPrompt(baseSystemPrompt);
  const pluginInjectedContext = dispatchedPrompt.startsWith(baseSystemPrompt)
    ? dispatchedPrompt.slice(baseSystemPrompt.length).trim()
    : '';
  const systemPrompt = baseSystemPrompt;
  const isBoundedOllamaAgent = !isAutoTranslation
    && store.provider.toLowerCase() === 'ollama'
    && Boolean(ollamaModelBudget(store.model));
  const boundedRecentOutput = isBoundedOllamaAgent && recentOutput.length > 600
    ? recentOutput.slice(-600)
    : recentOutput;
  const boundedPluginContext = isBoundedOllamaAgent && pluginInjectedContext.length > 400
    ? pluginInjectedContext.slice(0, 400).trimEnd()
    : pluginInjectedContext;
  const contextPrompt = [
    `Current CWD: ${cwd}`,
    `Recent shell output:\n${boundedRecentOutput}`,
    taskBlock.trim(),
    progressSection.trim(),
    boundedPluginContext,
  ].filter(Boolean).join('\n\n');

  try {
    const inspection = isQuestionQuery(query) ? await localInspector(query, cwd) : null;
    if (inspection) {
      await renderLocalInspection(query, cmd, activeSession.id, inspection);
      store.setIsThinking(false);
      return;
    }

    store.addConversation('user', query);
    const conversation = useAppStore.getState().conversationHistory;
    const priorMessages: Message[] = conversation.slice(0, -1).map((message) => ({
      role: message.role as 'user' | 'assistant',
      content: message.content,
    }));
    const prompt = fitPromptToBudget({
      model: store.model,
      instructions: systemPrompt,
      context: contextPrompt,
      history: priorMessages,
      request: query,
      reserveTokens: !isAutoTranslation && store.provider.toLowerCase() === 'ollama' ? 3200 : 0,
    });
    if (prompt.compacted) {
      store.addHistory({
        type: 'system',
        content: `[Context] Compacted the model request to about ${prompt.estimatedInputTokens} input tokens; full Lens history remains visible.`,
      });
    }
    if (!isAutoTranslation) {
      store.addHistory({ type: 'ai', content: '' });
    }

    const activeProvider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
      endpoint: resolveProviderEndpoint(store.provider, store),
    });
    let full = '';
    const appendText = (chunk: string) => {
      full += chunk;
      if (!isAutoTranslation) {
        const current = useAppStore.getState();
        const session = current.sessions.find(item => item.id === current.activeSessionId);
        const append = session?.history.at(-1)?.type === 'ai';
        store.addHistory({ type: 'ai', content: chunk, ...(append ? { append: true } : {}) });
      }
    };
    if (!isAutoTranslation && activeProvider.streamWithTools) {
      full = await runAgentTurn({
        provider: activeProvider,
        messages: prompt.messages,
        cwd,
        providerName: store.provider,
        model: store.model,
        ...(store.provider.toLowerCase() === 'ollama' && isSimpleRequest(query, false) ? { think: false } : {}),
        requestApproval: request => requestAgentApproval(activeSession.id, request),
        onEvent(event) {
          if (event.type === 'text') appendText(event.text);
          else if (event.type === 'tool-call') {
            const name = event.name.replaceAll('__', '.');
            store.addHistory({ type: 'system', content: `⌕ ${name}: ${JSON.stringify(event.input)}` });
          } else if (event.type === 'tool-result') {
            const output = event.output as { data?: Record<string, unknown> };
            const data = output?.data;
            const summary = summarizeWorkspaceToolResult(event.name, data) ?? 'completed';
            store.addHistory({ type: 'system', content: `↳ ${event.name.replaceAll('__', '.')} · ${summary}` });
          } else {
            store.addHistory({ type: 'system', content: `⛔ ${event.name.replaceAll('__', '.')}: ${event.error}` });
          }
        },
      });
    } else {
      const stream = activeProvider.streamChat(prompt.messages, {
        ...(store.provider.toLowerCase() === 'ollama' && isSimpleRequest(query, isAutoTranslation) ? { think: false } : {}),
      });
      for await (const chunk of stream) appendText(chunk);
    }

    historyManager.append({
      userInput: query,
      mode: isAutoTranslation ? 'nlp' : 'ai',
      modelResponse: full,
    });

    if (!full.trim()) {
      store.addHistory({
        type: 'system',
        content: `[Error] Empty response from AI provider (${store.provider} / ${store.model}).`,
      });
      store.setIsThinking(false);
      return;
    }

    store.addConversation('assistant', full);

    if (isAutoTranslation) {
      try {
        const jsonMatch = full.match(/\{[\s\S]*"suggestions"[\s\S]*\}/);
        if (jsonMatch) {
          const parsed = JSON.parse(jsonMatch[0]);
          if (parsed.suggestions && Array.isArray(parsed.suggestions) && parsed.suggestions.length > 0) {
            const suggestions = parsed.suggestions.slice(0, 3);
            useAppStore.setState({ suggestions, view: 'suggestions', input: '' });
            store.setIsThinking(false);
            return;
          }
        }
        store.addHistory({ type: 'ai', content: full.trim() });
      } catch {
        store.addHistory({ type: 'ai', content: full.trim() });
      }
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
  }
  store.setIsThinking(false);
}

export function summarizeWorkspaceToolResult(name: string, data: Record<string, unknown> | undefined): string | null {
  if (!data) return null;
  const tool = name.replaceAll('__', '.');
  const truncated = data.truncated === true;

  if (tool === 'fs.read_file' && typeof data.path === 'string') {
    const range = typeof data.startLine === 'number' && typeof data.endLine === 'number'
      ? `:${data.startLine}-${data.endLine}`
      : '';
    return `${data.path}${range}`;
  }

  if (tool === 'fs.read_many' && Array.isArray(data.files)) {
    const entries = data.files as Array<{ path?: string; ok?: boolean }>;
    const okEntries = entries.filter(e => e.ok !== false);
    const paths = entries.map(e => e.path).filter((p): p is string => typeof p === 'string');
    return `${okEntries.length}/${entries.length} file(s)${paths.length ? ` (${paths.join(', ')})` : ''}${truncated ? '; truncated' : ''}`;
  }

  if (tool === 'fs.list_files' && Array.isArray(data.files)) {
    return `${data.files.length} file(s)`;
  }

  if (tool === 'fs.search_text' && Array.isArray(data.matches)) {
    return `${data.matches.length} match(es)`;
  }

  if (tool === 'fs.apply_patch' && typeof data.path === 'string') {
    return `${data.path} (${data.changed === true ? 'patched' : 'unchanged'})`;
  }

  if (tool === 'project.inspect') {
    const projectName = typeof data.projectName === 'string' && data.projectName ? data.projectName : 'workspace';
    const types = Array.isArray(data.projectTypes) ? (data.projectTypes as string[]) : [];
    const scripts = Array.isArray(data.scripts) ? data.scripts.length : 0;
    return `${projectName} (${types.join('/') || 'generic'} · ${scripts} script(s))`;
  }

  if (tool === 'test.discover') {
    const candidates = Array.isArray(data.candidates)
      ? (data.candidates as Array<{ command?: string }>).map(c => c.command).filter((c): c is string => Boolean(c))
      : [];
    const otherCount = Array.isArray(data.otherScripts) ? data.otherScripts.length : 0;
    return candidates.length > 0
      ? `${candidates.join(', ')}${otherCount > 0 ? ` (+${otherCount} script(s))` : ''}`
      : `no default runner (${otherCount} script(s))`;
  }

  if (tool === 'ssh.list_hosts' && Array.isArray(data.hosts)) {
    const hosts = (data.hosts as Array<{ alias?: string }>).map(h => h.alias).filter((a): a is string => Boolean(a));
    return hosts.length > 0
      ? `${hosts.length} host(s): ${hosts.slice(0, 4).join(', ')}${hosts.length > 4 ? '…' : ''}`
      : '0 host(s)';
  }

  if (tool === 'ssh.inspect_host' && typeof data.host === 'string') {
    const check = typeof data.inspection === 'string' ? data.inspection : 'check';
    const exitCode = typeof data.exitCode === 'number' ? data.exitCode : null;
    const state = data.timedOut === true
      ? 'timed out'
      : data.cancelled === true
        ? 'cancelled'
        : exitCode === 0
          ? 'ok (exit 0)'
          : `failed (${exitCode ?? 'no exit code'})`;
    return `${data.host} (${check}) · ${state}${truncated ? '; output truncated' : ''}`;
  }

  if (typeof data.output !== 'string') return null;
  const lines = data.output.split(/\r?\n/).filter(Boolean);
  const exitCode = typeof data.exitCode === 'number' ? data.exitCode : null;

  if (tool === 'git.status') {
    const branch = lines.find(line => line.startsWith('## '))?.slice(3) ?? 'branch unknown';
    const changes = lines.filter(line => !line.startsWith('## ')).length;
    const state = exitCode !== 0 ? `git status failed (${exitCode ?? 'no exit code'})`
      : changes === 0 ? `${branch}; clean` : `${branch}; ${changes} changed path(s)`;
    return `${state}${truncated ? '; output truncated' : ''}`;
  }

  if (tool === 'git.diff') {
    const files = lines.filter(line => line.startsWith('diff --git ')).length;
    const added = lines.filter(line => line.startsWith('+') && !line.startsWith('+++')).length;
    const removed = lines.filter(line => line.startsWith('-') && !line.startsWith('---')).length;
    const state = exitCode !== 0 ? `git diff failed (${exitCode ?? 'no exit code'})`
      : `${files} file(s), +${added}/-${removed} line(s)`;
    return `${state}${truncated ? '; output truncated' : ''}`;
  }

  if (tool === 'git.log') {
    const state = exitCode !== 0
      ? `git log failed (${exitCode ?? 'no exit code'})`
      : `${lines.length} commit(s)`;
    return `${state}${truncated ? '; output truncated' : ''}`;
  }

  if (tool === 'git.show') {
    const commitHeader = lines.find(line => line.startsWith('commit '))?.slice(7, 14);
    const state = exitCode !== 0
      ? `git show failed (${exitCode ?? 'no exit code'})`
      : `${commitHeader ? `commit ${commitHeader} · ` : ''}${lines.length} line(s)`;
    return `${state}${truncated ? '; output truncated' : ''}`;
  }

  if (tool === 'test.run') {
    const command = typeof data.command === 'string' ? data.command : 'test command';
    const state = data.timedOut === true ? `${command} timed out`
      : exitCode === null ? `${command} ended without an exit code` : `${command} exited ${exitCode}`;
    return `${state}${truncated ? '; output truncated' : ''}`;
  }

  return null;
}

async function renderLocalInspection(
  query: string,
  input: string,
  sessionId: string,
  inspection: LocalInspectionResult,
): Promise<void> {
  const store = useAppStore.getState();
  if (inspection.command) {
    store.addHistoryToSession(sessionId, {
      type: 'system',
      content: `${inspection.executed ? '⌕ Read-only inspection' : '⛔ Inspection blocked before execution'}: ${inspection.command}`,
    });
  }

  let answer: string;
  if (inspection.executed && inspection.output !== undefined) {
    store.addHistoryToSession(sessionId, {
      type: 'shell',
      command: inspection.command,
      content: inspection.output,
    });
  }
  if (inspection.status === 'success' && inspection.filePath && inspection.sizeBytes !== undefined) {
    const safePath = inspection.filePath.replace(/`/g, '\\`').replace(/[\r\n]/g, ' ');
    answer = `Il file più grande sotto la cartella corrente è \`${safePath}\` (${formatFileSize(inspection.sizeBytes)}, ${inspection.sizeBytes} byte).`;
  } else if (inspection.status === 'empty') {
    answer = 'Non ho trovato file regolari nella cartella corrente o nelle sue sottocartelle.';
  } else {
    answer = `Non sono riuscito a completare l’ispezione: ${inspection.message || 'errore sconosciuto'}`;
  }

  store.addHistoryToSession(sessionId, { type: 'ai', content: answer });
  store.addConversation('user', query);
  store.addConversation('assistant', answer);
  historyManager.append({
    userInput: input,
    mode: 'nlp',
    ...(inspection.executed && inspection.command ? { executedCommand: inspection.command } : {}),
    exitCode: inspection.status === 'success' || inspection.status === 'empty' ? 0 : 1,
    modelResponse: answer,
  });
}

export async function shouldRouteToAI(cmd: string): Promise<boolean> {
  if (cmd.startsWith('/gpt ')) return true;
  if (cmd.startsWith('/')) return false;
  return !(await ContextParser.isShellCommand(cmd));
}
