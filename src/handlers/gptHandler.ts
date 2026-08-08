import { ContextParser } from '../modules/ContextParser.js';
import { historyManager } from '../history/HistoryManager.js';
import { ProjectAnalyzer } from '../analyzer/ProjectAnalyzer.js';
import { taskTracker } from '../modules/TaskTracker.js';
import { pluginRegistry } from '../plugins/PluginSystem.js';
import { OrchestrationEngine } from '../engine/OrchestrationEngine.js';
import { createProvider, resolveProviderEndpoint, Message } from '../ai/Provider.js';
import { useAppStore } from '../store/index.js';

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

export async function handleGpt(query: string, cmd: string): Promise<void> {
  const store = useAppStore.getState();
  const activeSession = store.sessions.find(s => s.id === store.activeSessionId) || store.sessions[0];
  const isAutoTranslation = !cmd.startsWith('/gpt ');

  store.addCommandHistory(cmd);
  store.setIsThinking(true);

  const history = activeSession.history;
  const recentOutput = history
    .slice(-10)
    .map(h => `[${h.type}] ${h.content}`)
    .join('\n');

  const cwd = activeSession.cwd;
  const projectContext = ProjectAnalyzer.getContext(cwd);
  const taskContext = taskTracker.getTaskContextString();
  const taskBlock = taskContext ? `\n\nCurrent Task Context:\n${taskContext}` : '';
  const progressBlock = buildProgressBlock();
  const progressSection = progressBlock ? `\n\n${progressBlock}` : '';

  const systemPrompt = pluginRegistry.dispatchSystemPrompt(
    isAutoTranslation
      ? `The user asked in natural language: "${query}". You are a macOS terminal translator. Current CWD: ${cwd}. Recent shell output:\n${recentOutput}${taskBlock}${progressSection}\n\nProvide a JSON response with exactly this format, nothing else:\n{\n  "suggestions": [\n    {"cmd": "command1", "description": "short explanation"},\n    {"cmd": "command2", "description": "short explanation"},\n    {"cmd": "command3", "description": "short explanation"}\n  ]\n}\nThe descriptions must be short (max 50 chars). Commands must be exact and runnable on macOS.`
      : `You are a technical development assistant. Use the project context below to provide accurate and relevant answers. Current CWD: ${cwd}. Recent shell history:\n${recentOutput}${taskBlock}${progressSection}\n\nProject Context:\n${projectContext}\n\nIf the user asks to execute a series of actions (e.g. "create a project", "install packages"), respond including a final JSON with this format:\n{\n  "orchestration_plan": [\n    {"cmd": "command1", "explanation": "security or technical reason for this step"},\n    {"cmd": "command2", "explanation": "security or technical reason for this step"}\n  ]\n}`
  );

  store.addHistory({ type: 'ai', content: '' });
  store.addConversation('user', query);

  try {
    const convHistory = store.conversationHistory.slice(-10);
    const payload: Message[] = [
      { role: 'system', content: systemPrompt },
      ...convHistory.slice(0, -1).map(m => ({ role: m.role as 'user' | 'assistant', content: m.content })),
      { role: 'user', content: query },
    ];

    const activeProvider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
      endpoint: resolveProviderEndpoint(store.provider, store),
    });
    const stream = activeProvider.streamChat(payload);

    let full = '';
    for await (const chunk of stream) {
      full += chunk;
      if (!isAutoTranslation) {
        store.addHistory({ type: 'ai', content: chunk, append: true });
      }
    }

    historyManager.append({
      userInput: query,
      mode: isAutoTranslation ? 'nlp' : 'ai',
      modelResponse: full,
    });

    store.addConversation('assistant', full);

    if (isAutoTranslation) {
      try {
        const jsonMatch = full.match(/\{[\s\S]*"suggestions"[\s\S]*\}/);
        if (jsonMatch) {
          const parsed = JSON.parse(jsonMatch[0]);
          if (parsed.suggestions && Array.isArray(parsed.suggestions)) {
            const suggestions = parsed.suggestions.slice(0, 3);
            useAppStore.setState({ suggestions, view: 'suggestions', input: '' });
          }
        }
      } catch {
        store.addHistory({ type: 'system', content: '[Error] Unable to parse suggestions' });
      }
    } else {
      const plan = OrchestrationEngine.extractPlan(full);
      if (plan && plan.length > 0) {
        // SPEC-102: frozen plans are deprecated — execution now routes through
        // the harness goal executor (/goal), which compiles the request into a
        // GoalSpec and verifies completion with predicates.
        const planDisplay = plan.map(p => `  ❯ ${p.cmd}\n    └─ ${p.explanation}`).join('\n');
        store.addHistory({
          type: 'system',
          content: `[Orchestration] Detected ${plan.length}-step plan:\n${planDisplay}\nExecute with: /goal ${JSON.stringify(query)}`,
        });
        useAppStore.setState({ input: '' });
      }
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
  }
  store.setIsThinking(false);
}

export async function shouldRouteToAI(cmd: string): Promise<boolean> {
  if (cmd.startsWith('/gpt ')) return true;
  if (cmd.startsWith('/')) return false;
  return !(await ContextParser.isShellCommand(cmd));
}
