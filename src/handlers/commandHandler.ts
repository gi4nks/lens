import { ContextParser } from '../modules/ContextParser.js';
import { historyManager } from '../history/HistoryManager.js';
import { safetyChecker } from '../safety/SafetyChecker.js';
import { ProjectAnalyzer } from '../analyzer/ProjectAnalyzer.js';
import { taskTracker } from '../modules/TaskTracker.js';
import { pluginRegistry, LensPlugin } from '../plugins/PluginSystem.js';
import { aliasManager } from '../alias/AliasManager.js';
import { OrchestrationEngine } from '../engine/OrchestrationEngine.js';
import { lensDB } from '../db/LensDB.js';
import { cosineSimilarity } from '../modules/SemanticSearch.js';
import { taskManager } from '../tasks/BackgroundTaskManager.js';
import { commandRegistry } from '../modules/CommandRegistry.js';
import { createProvider, Message } from '../ai/Provider.js';
import { ShellManager } from '../pty/ShellManager.js';
import { useAppStore } from '../store/index.js';

export interface CommandHandlerDeps {
  shellsRef: React.MutableRefObject<Map<string, ShellManager>>;
  lastShellCmdRef: React.MutableRefObject<string | null>;
}

export function handleSignal(signal: string, shellsRef: React.MutableRefObject<Map<string, ShellManager>>, activeSessionId: string) {
  const shell = shellsRef.current.get(activeSessionId);
  if (shell) shell.sendSignal(signal);
}

export async function handleSubmit(
  cmd: string,
  deps: CommandHandlerDeps
): Promise<void> {
  const { shellsRef, lastShellCmdRef } = deps;
  const store = useAppStore.getState();
  const activeSession = store.sessions.find(s => s.id === store.activeSessionId) || store.sessions[0];

  if (!cmd.trim() || activeSession.isShellBusy) return;
  const shell = shellsRef.current.get(store.activeSessionId);
  if (!shell) return;

  // ── Handle exit command ────────────────────────────────────────────────────
  if (cmd.trim() === 'exit') {
    shell.write('\x04');
    setTimeout(() => process.exit(0), 500);
    return;
  }

  // ── Handle pending orchestration plan confirmation ────────────────────────
  if (store.pendingOrchestrationPlan) {
    const answer = cmd.trim().toLowerCase();
    if (answer === 'y') {
      const plan = [...store.pendingOrchestrationPlan];
      useAppStore.getState().setPendingOrchestrationPlan(null);
      useAppStore.getState().addHistory({ type: 'system', content: `[Orchestration] Starting ${plan.length} commands...` });

      for (const item of plan) {
        useAppStore.getState().addHistory({ type: 'system', content: `  ❯ ${item.cmd}` });
        lastShellCmdRef.current = item.cmd;
        if (shell) {
          shell.write(item.cmd + '\r');
          await new Promise((r) => setTimeout(r, 1000));
        }
      }
      useAppStore.setState({ input: '' });
    } else if (answer === 'n') {
      useAppStore.getState().addHistory({ type: 'system', content: '[Orchestration] Plan cancelled' });
      useAppStore.getState().setPendingOrchestrationPlan(null);
      useAppStore.setState({ input: '' });
    }
    return;
  }

  // ── Handle pending safety check confirmation ──────────────────────────────
  if (store.pendingSafetyCheck) {
    const answer = cmd.trim().toLowerCase();
    if (answer === 'y') {
      lastShellCmdRef.current = store.pendingSafetyCheck.command;
      useAppStore.getState().addCommandHistory(store.pendingSafetyCheck.command);
      useAppStore.getState().addHistory({ type: 'system', content: `❯ ${store.pendingSafetyCheck.command}` });
      if (shell) {
        shell.write(store.pendingSafetyCheck.command + '\r');
      }
      useAppStore.getState().setPendingSafetyCheck(null);
      useAppStore.setState({ input: '' });
    } else if (answer === 'n') {
      useAppStore.getState().addHistory({ type: 'system', content: '[Safety] Command cancelled' });
      useAppStore.getState().setPendingSafetyCheck(null);
      useAppStore.setState({ input: '' });
    }
    return;
  }

  // ── Slash Commands Registry ───────────────────────────────────────────────
  if (cmd.startsWith('/')) {
    const parts = cmd.trim().split(/\s+/);
    const commandName = parts[0];
    const args = parts.slice(1);

      const manualCommands = ['/bg', '/history', '/models', '/ollama', '/plugin', '/alias', '/fix', '/gpt'];

    const slashCmd = commandRegistry.getCommand(commandName);
    if (slashCmd && !manualCommands.includes(commandName)) {
      await slashCmd.execute({ args, raw: cmd, addHistory: useAppStore.getState().addHistory });
      return;
    }

    // Unknown slash command — show error instead of falling through to shell
    if (!slashCmd && !manualCommands.includes(commandName)) {
      useAppStore.getState().addHistory({ type: 'system', content: `[Error] Unknown command: ${commandName}. Type /help for available commands.` });
      useAppStore.setState({ input: '' });
      return;
    }

    // Manual commands: handled below
  }

  if (cmd.startsWith('/ollama ')) {
    const url = cmd.replace('/ollama ', '').trim();
    if (url) {
      useAppStore.getState().setOllamaUrl(url);
      useAppStore.getState().addHistory({ type: 'system', content: `[Config] Ollama URL changed to: ${url}` });
    } else {
      useAppStore.getState().addHistory({ type: 'system', content: `[Config] Current Ollama URL: ${store.ollamaUrl}` });
    }
    useAppStore.setState({ input: '' });
    return;
  }

  if (cmd.startsWith('/plugin ')) {
    const parts = cmd.split(' ');
    const sub = parts[1];
    if (sub === 'list') {
      const plugins = pluginRegistry.listPlugins();
      if (plugins.length === 0) {
        useAppStore.getState().addHistory({ type: 'system', content: '[Plugin] No plugins loaded' });
      } else {
        useAppStore.getState().addHistory({ type: 'system', content: `[Plugin] ${plugins.length} plugin(s) loaded:` });
        for (const p of plugins) {
          useAppStore.getState().addHistory({ type: 'system', content: `  ${p.name} v${p.version} — ${p.description || 'no description'}` });
        }
      }
    } else if (sub === 'load' && parts[2]) {
      const pluginPath = parts.slice(2).join(' ');
      try {
        const mod = await import(/* @vite-ignore */ pluginPath);
        const plugin: LensPlugin = mod.default || mod;
        if (!plugin.name || !plugin.version) {
          useAppStore.getState().addHistory({ type: 'system', content: `[Plugin] Invalid plugin: must export name and version` });
        } else {
          plugin._path = pluginPath;
          pluginRegistry.register(plugin);
          useAppStore.getState().addHistory({ type: 'system', content: `[Plugin] Loaded: ${plugin.name} v${plugin.version}` });
        }
      } catch (err: unknown) {
        useAppStore.getState().addHistory({ type: 'system', content: `[Plugin] Failed to load: ${err instanceof Error ? err.message : String(err)}` });
      }
    } else if (sub === 'unload' && parts[2]) {
      const ok = pluginRegistry.unregister(parts[2]);
      useAppStore.getState().addHistory({ type: 'system', content: ok ? `[Plugin] Unloaded: ${parts[2]}` : `[Plugin] Not found: ${parts[2]}` });
    } else {
      useAppStore.getState().addHistory({ type: 'system', content: '[Plugin] Usage: /plugin list | /plugin load <path> | /plugin unload <name>' });
    }
    useAppStore.setState({ input: '' });
    return;
  }

  if (cmd === '/history') {
    useAppStore.setState({ view: 'history', input: '' });
    return;
  }

  if (cmd === '/models') {
    useAppStore.getState().setIsThinking(true);
    useAppStore.getState().addHistory({ type: 'system', content: '[Models] Fetching available models...' });

    try {
      const provider = createProvider(store.provider, {
        model: store.model,
        apiKey: store.apiKeys[store.provider],
        endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
      });
      const models = await provider.listModels();
      if (models.length > 0) {
        useAppStore.getState().addHistory({ type: 'system', content: `[Models] ${models.length} available from ${store.provider}:` });
        for (const m of models.slice(0, 20)) {
          useAppStore.getState().addHistory({ type: 'system', content: `  ${m.id}` });
        }
        if (models.length > 20) {
          useAppStore.getState().addHistory({ type: 'system', content: `  ... and ${models.length - 20} more` });
        }
        useAppStore.getState().addHistory({ type: 'system', content: `[Models] Use /model <name> to switch` });
      } else {
        useAppStore.getState().addHistory({ type: 'system', content: '[Models] No models found or provider unreachable' });
      }
    } catch (err: unknown) {
      useAppStore.getState().addHistory({ type: 'system', content: `[Error] Failed to list models: ${err instanceof Error ? err.message : String(err)}` });
    }

    useAppStore.getState().setIsThinking(false);
    useAppStore.setState({ input: '' });
    return;
  }

  if (cmd.startsWith('/bg ')) {
    const raw = cmd.replace('/bg ', '').trim();
    const cwdMatch = raw.match(/--cwd\s+(\S+)\s*/);
    const cwdOverride = cwdMatch ? cwdMatch[1] : null;
    const rawCmd = cwdMatch ? raw.replace(cwdMatch[0], '').trim() : raw;
    const expanded = aliasManager.expand(rawCmd);
    const taskCwd = cwdOverride
      ? cwdOverride.replace(/^~/, process.env.HOME || '')
      : activeSession.cwd;
    const label = rawCmd.split(' ')[0];
    taskManager.spawn(expanded, taskCwd, label);
    useAppStore.getState().addHistory({ type: 'system', content: `[bg] Started: ${expanded} (cwd: ${taskCwd})` });
    useAppStore.setState({ input: '' });
    return;
  }

  if (cmd.startsWith('/history ')) {
    const query = cmd.replace('/history ', '').trim();
    if (!query) return;

    useAppStore.getState().addCommandHistory(cmd);
    useAppStore.getState().setIsThinking(true);
    useAppStore.getState().addHistory({ type: 'system', content: `[History] Searching semantically for: "${query}"...` });

    try {
      const provider = createProvider(store.provider, {
        model: store.model,
        apiKey: store.apiKeys[store.provider],
        endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
      });

      const queryVector = await provider.embed(query);
      if (queryVector.length === 0) {
        throw new Error('Could not generate embedding for query');
      }

      const records = lensDB.withEmbeddings(1000);

      let bestMatch: string | null = null;
      let highestScore = -1;

      for (const record of records) {
        if (!record.embedding) continue;
        const recordVector = new Float32Array(record.embedding.buffer, record.embedding.byteOffset, record.embedding.byteLength / 4);
        const score = cosineSimilarity(queryVector, recordVector);

        if (score > highestScore) {
          highestScore = score;
          bestMatch = record.command;
        }
      }

      if (bestMatch && highestScore > 0.6) {
        useAppStore.setState({ input: bestMatch });
        useAppStore.getState().addHistory({ type: 'system', content: `[History] Best match (${Math.round(highestScore * 100)}% similarity): ${bestMatch}. Press Enter to execute.` });
      } else {
        useAppStore.getState().addHistory({ type: 'system', content: '[History] No semantic match found in recent history' });
      }
    } catch (err: unknown) {
      useAppStore.getState().addHistory({ type: 'system', content: `[Error] Semantic search failed: ${err instanceof Error ? err.message : String(err)}` });
    }

    useAppStore.getState().setIsThinking(false);
    return;
  }

  if (cmd.startsWith('/fix')) {
    const records = historyManager.readLastN(20);
    const failed = records.reverse().find((r) => r.exitCode !== undefined && r.exitCode !== 0);

    if (!failed) {
      useAppStore.getState().addHistory({ type: 'system', content: '[Fix] No failed command found in recent history' });
      return;
    }

    const failedCmd = failed.executedCommand || failed.userInput;
    const fixPrompt = `The command failed: "${failedCmd}"\nExit code: ${failed.exitCode}\n\nBriefly explain why it might have failed and suggest a solution.`;

    useAppStore.getState().addCommandHistory(cmd);
    useAppStore.getState().setIsThinking(true);
    useAppStore.getState().addHistory({ type: 'ai', content: '' });

    try {
      const activeProvider = createProvider(store.provider, {
        model: store.model,
        apiKey: store.apiKeys[store.provider],
        endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
      });
      const stream = activeProvider.streamChat([{ role: 'user', content: fixPrompt }]);

      let full = '';
      for await (const chunk of stream) {
        full += chunk;
        useAppStore.getState().addHistory({ type: 'ai', content: chunk, append: true } as never);
      }

      historyManager.append({
        userInput: `/fix: ${failedCmd}`,
        mode: 'ai',
        modelResponse: full,
      });
    } catch (err: unknown) {
      useAppStore.getState().addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
    }
    useAppStore.getState().setIsThinking(false);
    return;
  }

  if (cmd === '/alias') {
    useAppStore.setState({ view: 'aliases', input: '' });
    return;
  }

  if (cmd.startsWith('/alias')) {
    const parts = cmd.split(' ');
    const subcommand = parts[1];

    if (subcommand === 'list') {
      const aliasEntries = aliasManager.list();
      if (aliasEntries.length === 0) {
        useAppStore.getState().addHistory({ type: 'system', content: '[Alias] No aliases defined' });
      } else {
        aliasEntries.forEach((a) => {
          useAppStore.getState().addHistory({ type: 'system', content: `  ${a.name} → ${a.command}` });
        });
      }
    } else if (subcommand === 'add' && parts.length >= 4) {
      const name = parts[2];
      const command = parts.slice(3).join(' ');
      aliasManager.add(name, command);
      useAppStore.getState().setAliases(aliasManager.list());
      useAppStore.getState().addHistory({ type: 'system', content: `[Alias] Added: ${name} → ${command}` });
    } else if (subcommand === 'remove' && parts[2]) {
      const removed = aliasManager.remove(parts[2]);
      useAppStore.getState().setAliases(aliasManager.list());
      useAppStore.getState().addHistory({
        type: 'system',
        content: removed
          ? `[Alias] Removed: ${parts[2]}`
          : `[Alias] Not found: ${parts[2]}`,
      });
    } else {
      useAppStore.getState().addHistory({ type: 'system', content: '[Alias] Usage: /alias list | /alias add <name> <command> | /alias remove <name>' });
    }
    useAppStore.setState({ input: '' });
    return;
  }

  // Traditional explicit AI request (or if it falls back to NLP translation)
  const isAutoTranslation = !cmd.startsWith('/gpt ');
  if (cmd.startsWith('/gpt ') || !(await ContextParser.isShellCommand(cmd))) {
    const query = cmd.startsWith('/gpt ') ? cmd.replace('/gpt ', '') : cmd;

    useAppStore.getState().addCommandHistory(cmd);
    useAppStore.getState().setIsThinking(true);

    const history = activeSession.history;
    const recentOutput = history
      .slice(-10)
      .map(h => `[${h.type}] ${h.content}`)
      .join('\n');

    const cwd = activeSession.cwd;
    const projectContext = ProjectAnalyzer.getContext(cwd);
    const taskContext = taskTracker.getTaskContextString();
    const taskBlock = taskContext ? `\n\nCurrent Task Context:\n${taskContext}` : '';

    const systemPrompt = pluginRegistry.dispatchSystemPrompt(
      isAutoTranslation
        ? `The user asked in natural language: "${query}". You are a macOS terminal translator. Current CWD: ${cwd}. Recent shell output:\n${recentOutput}${taskBlock}\n\nProvide a JSON response with exactly this format, nothing else:\n{\n  "suggestions": [\n    {"cmd": "command1", "description": "short explanation"},\n    {"cmd": "command2", "description": "short explanation"},\n    {"cmd": "command3", "description": "short explanation"}\n  ]\n}\nThe descriptions must be short (max 50 chars). Commands must be exact and runnable on macOS.`
        : `You are a technical development assistant. Use the project context below to provide accurate and relevant answers. Current CWD: ${cwd}. Recent shell history:\n${recentOutput}${taskBlock}\n\nProject Context:\n${projectContext}\n\nIf the user asks to execute a series of actions (e.g. "create a project", "install packages"), respond including a final JSON with this format:\n{\n  "orchestration_plan": [\n    {"cmd": "command1", "explanation": "security or technical reason for this step"},\n    {"cmd": "command2", "explanation": "security or technical reason for this step"}\n  ]\n}`
    );

      useAppStore.getState().addHistory({ type: 'ai', content: '' });
      useAppStore.getState().addConversation('user', query);

      try {
        const convHistory = store.conversationHistory.slice(-10); // last 10 exchanges
        const payload: Message[] = [
          { role: 'system', content: systemPrompt },
          ...convHistory.slice(0, -1).map(m => ({ role: m.role as 'user' | 'assistant', content: m.content })),
          { role: 'user', content: query },
        ];

      const activeProvider = createProvider(store.provider, {
        model: store.model,
        apiKey: store.apiKeys[store.provider],
        endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
      });
      const stream = activeProvider.streamChat(payload);

      let full = '';
      for await (const chunk of stream) {
        full += chunk;
        if (!isAutoTranslation) {
          useAppStore.getState().addHistory({ type: 'ai', content: chunk, append: true } as never);
        }
      }

      historyManager.append({
        userInput: query,
        mode: isAutoTranslation ? 'nlp' : 'ai',
        modelResponse: full,
      });

      useAppStore.getState().addConversation('assistant', full);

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
          useAppStore.getState().addHistory({ type: 'system', content: '[Error] Unable to parse suggestions' });
        }
      } else {
        const plan = OrchestrationEngine.extractPlan(full);
        if (plan && plan.length > 0) {
          useAppStore.getState().setPendingOrchestrationPlan(plan);
          const planDisplay = plan.map(p => `  ❯ ${p.cmd}\n    └─ ${p.explanation}`).join('\n');
          useAppStore.getState().addHistory({
            type: 'system',
            content: `[Orchestration] Proposed plan:\n${planDisplay}\nExecute? (y/n)`,
          });
          useAppStore.setState({ input: '' });
        }
      }
    } catch (err: unknown) {
      useAppStore.getState().addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
    }
    useAppStore.getState().setIsThinking(false);
  } else {
    // Expand aliases
    let expandedCmd = aliasManager.expand(cmd);

    // Plugin onCommand hook
    const pluginResult = pluginRegistry.dispatchCommand(expandedCmd);
    if (pluginResult === null) {
      useAppStore.getState().addHistory({ type: 'system', content: '[Plugin] Command blocked' });
      useAppStore.setState({ input: '' });
      return;
    }
    if (pluginResult !== undefined) {
      expandedCmd = pluginResult;
    }

    // Safety check for shell commands
    const safetyResult = safetyChecker.check(expandedCmd);
    if (safetyResult.isDangerous) {
      useAppStore.getState().setPendingSafetyCheck({ command: expandedCmd, reason: safetyResult.reason });
      useAppStore.getState().addHistory({
        type: 'system',
        content: `⚠️  Dangerous command: ${safetyResult.reason}\nExecute anyway? (y/n)`,
      });
      useAppStore.setState({ input: '' });
      return;
    }

    // Execute safe shell command
    lastShellCmdRef.current = expandedCmd;
    useAppStore.getState().addCommandHistory(cmd);
    useAppStore.getState().addHistory({ type: 'system', content: `❯ ${expandedCmd}` });
    if (shell) {
      shell.write(expandedCmd + '\r');
    }
  }
}
