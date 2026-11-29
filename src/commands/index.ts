import { handleSapiens } from '../handlers/sapiensHandler.js';
import fs from 'fs';
import { commandRegistry, SlashCommand } from '../modules/CommandRegistry.js';
import { useAppStore } from '../store/index.js';
import { THEMES } from '../ui/themes.js';
import { taskManager } from '../tasks/BackgroundTaskManager.js';
import { loadConfig, saveConfig, LensConfig } from '../config/UserConfig.js';
import { handleOllama } from '../handlers/ollamaHandler.js';
import { handlePlugin } from '../handlers/pluginHandler.js';
import { handleModels } from '../handlers/modelsHandler.js';
import { handleBg } from '../handlers/bgHandler.js';
import { handleHistory } from '../handlers/historyHandler.js';
import { handleFix } from '../handlers/fixHandler.js';
import { handleGoal } from '../handlers/goalHandler.js';
import { handleAlias } from '../handlers/aliasHandler.js';
import { handleGpt } from '../handlers/gptHandler.js';
import { goalRunStore } from '../daemon/GoalRunStore.js';
import { cancelAllActiveGoals } from '../harness/activeGoals.js';
import { clearSessionState, flushPendingSessionSave, saveSessionState } from '../recovery/SessionRecovery.js';
import { historyManager } from '../history/HistoryManager.js';
import { lensDB } from '../db/LensDB.js';

function parseConfigValue(key: keyof LensConfig, val: string): string | boolean | number {
  if (val === 'true') return true;
  if (val === 'false') return false;
  const num = Number(val);
  if (!isNaN(num) && key === 'scrollback') return num;
  return val;
}

const quitCommand: SlashCommand = {
  name: '/quit',
  description: 'Exit Lens',
  execute: () => {
    cancelAllActiveGoals();
    clearSessionState();
    taskManager.killAll();
    process.exit(0);
  }
};

const qCommand: SlashCommand = {
  name: '/q',
  description: 'Exit Lens (shortcut)',
  execute: quitCommand.execute
};

const helpCommand: SlashCommand = {
  name: '/help',
  description: 'Show help information',
  execute: (ctx) => {
    const lines = [
      '[Help] Lens Terminal Assistant Commands:',
      ...commandRegistry.list()
        .sort((a, b) => a.name.localeCompare(b.name))
        .map(cmd => `  ${cmd.name.padEnd(15)} ${cmd.description}`),
    ];
    ctx.addHistory({ type: 'system', content: lines.join('\n') });
  }
};

const clearCommand: SlashCommand = {
  name: '/clear',
  description: 'Clear session history',
  execute: () => {
    useAppStore.getState().addHistoryBatch([]);
    useAppStore.setState((state) => ({
      sessions: state.sessions.map(s => s.id === state.activeSessionId ? { ...s, history: [] } : s)
    }));
  }
};

const themeCommand: SlashCommand = {
  name: '/theme',
  description: 'Change UI theme (or open /settings if no args)',
  execute: (ctx) => {
    const newTheme = ctx.args[0];
    if (!newTheme) {
      useAppStore.setState({ view: 'config', input: '' });
      return;
    }
    if (THEMES[newTheme]) {
      useAppStore.getState().setTheme(newTheme);
      ctx.addHistory({ type: 'system', content: `[Config] Theme changed to: ${THEMES[newTheme].name}` });
    } else {
      ctx.addHistory({ type: 'system', content: `[Error] Theme not found. Available: ${Object.keys(THEMES).join(', ')}` });
    }
    useAppStore.setState({ input: '' });
  }
};

const modelCommand: SlashCommand = {
  name: '/model',
  description: 'Set AI model (or list with /models)',
  execute: (ctx) => {
    const newModel = ctx.args[0];
    if (newModel) {
      useAppStore.getState().setModel(newModel);
      ctx.addHistory({ type: 'system', content: `[Config] Model changed to: ${newModel}` });
    } else {
      ctx.addHistory({ type: 'system', content: '[Info] Current model: ' + useAppStore.getState().model + '. Use /settings or /models.' });
    }
    useAppStore.setState({ input: '' });
  }
};

const providerCommand: SlashCommand = {
  name: '/provider',
  description: 'Change AI provider (or open /settings if no args)',
  execute: (ctx) => {
    const newProvider = ctx.args[0];
    if (newProvider) {
      useAppStore.getState().setProvider(newProvider);
      ctx.addHistory({ type: 'system', content: `[Config] Provider changed to: ${newProvider}` });
      useAppStore.setState({ input: '' });
    } else {
      useAppStore.setState({ view: 'config', input: '' });
    }
  }
};

const settingsCommand: SlashCommand = {
  name: '/settings',
  description: 'Open interactive Lens settings screen',
  execute: () => {
    useAppStore.setState({ view: 'config', input: '' });
  }
};

const pluginCommand: SlashCommand = {
  name: '/plugin',
  description: 'Manage plugins: list, load <path>, unload <name>',
  execute: async (ctx) => { await handlePlugin(ctx.args); }
};

const ollamaCommand: SlashCommand = {
  name: '/ollama',
  description: 'Set Ollama URL (e.g. /ollama http://127.0.0.1:8000)',
  execute: async (ctx) => { await handleOllama(ctx.args); }
};

const omlxCommand: SlashCommand = {
  name: '/omlx',
  description: 'Set oMLX URL (e.g. /omlx http://parmenide:8000/v1)',
  execute: (ctx) => {
    const url = ctx.args.join(' ');
    if (url) {
      useAppStore.getState().setOmlxUrl(url);
      ctx.addHistory({ type: 'system', content: `[Config] oMLX URL changed to: ${url}` });
    } else {
      ctx.addHistory({ type: 'system', content: `[Config] Current oMLX URL: ${useAppStore.getState().omlxUrl}` });
    }
    useAppStore.setState({ input: '' });
  }
};

const opencodeCommand: SlashCommand = {
  name: '/opencode',
  description: 'Set OpenCode URL (e.g. /opencode https://opencode.ai/zen/v1)',
  execute: (ctx) => {
    const url = ctx.args.join(' ');
    if (url) {
      useAppStore.getState().setOpencodeUrl(url);
      ctx.addHistory({ type: 'system', content: `[Config] OpenCode URL changed to: ${url}` });
    } else {
      ctx.addHistory({ type: 'system', content: `[Config] Current OpenCode URL: ${useAppStore.getState().opencodeUrl}` });
    }
    useAppStore.setState({ input: '' });
  }
};

const apiKeyCommand: SlashCommand = {
  name: '/apikey',
  description: 'Set API key for a provider: /apikey <provider> <key>',
  execute: (ctx) => {
    const [provider, ...rest] = ctx.args;
    const key = rest.join(' ');
    if (provider && key) {
      useAppStore.getState().setApiKey(provider, key);
      ctx.addHistory({ type: 'system', content: `[Config] API key set for provider: ${provider}` });
    } else {
      ctx.addHistory({ type: 'system', content: '[Error] Usage: /apikey <provider> <key>' });
    }
    useAppStore.setState({ input: '' });
  }
};

const modelsCommand: SlashCommand = {
  name: '/models',
  description: 'List available AI models',
  execute: async () => { await handleModels(); }
};

const configCommand: SlashCommand = {
  name: '/config',
  description: 'View/set user configuration (or use /settings for interactive UI)',
  execute: (ctx) => {
    const args = ctx.args;
    if (args[0] === 'ui' || args[0] === 'edit') {
      useAppStore.setState({ view: 'config', input: '' });
      return;
    }
    if (args.length === 0 || args[0] === 'show') {
      const config = loadConfig();
      ctx.addHistory({ type: 'system', content: '[Config] Current configuration:' });
      for (const [k, v] of Object.entries(config)) {
        ctx.addHistory({ type: 'system', content: `  ${k}: ${v}` });
      }
      ctx.addHistory({ type: 'system', content: 'Use /settings for interactive UI or /config set <key> <value>.' });
      useAppStore.setState({ input: '' });
      return;
    }
    if (args[0] === 'set' && args.length >= 3) {
      const key = args[1] as keyof LensConfig;
      const val = args.slice(2).join(' ');
      const parsed = parseConfigValue(key, val);
      saveConfig({ [key]: parsed });
      useAppStore.getState().setUserConfig({ [key]: parsed });
      ctx.addHistory({ type: 'system', content: `[Config] ${key} set to ${parsed}` });
      useAppStore.setState({ input: '' });
      return;
    }
    ctx.addHistory({ type: 'system', content: 'Usage: /config show | /config set <key> <value>' });
    useAppStore.setState({ input: '' });
  }
};

const outputViewCommand: SlashCommand = {
  name: '/output',
  description: 'Browse past command outputs',
  execute: (ctx) => {
    const query = ctx.args.join(' ');
    useAppStore.setState({ view: 'output', outputViewQuery: query, input: '' });
  }
};

const tasksViewCommand: SlashCommand = {
  name: '/tasks',
  description: 'Manage background tasks',
  execute: () => {
    useAppStore.setState({ view: 'tasks', input: '' });
  }
};

const goalsCommand: SlashCommand = {
  name: '/goals',
  description: 'Show recent goal run states or inspect one: /goals [executionId]',
  execute: (ctx) => {
    goalRunStore.recoverInterrupted('tui');
    goalRunStore.recoverInterrupted('daemon');
    const targetId = ctx.args[0];
    if (targetId) {
      const run = goalRunStore.get(targetId);
      if (!run) {
        ctx.addHistory({ type: 'system', content: `[Goals] No goal run found: ${targetId}` });
      } else {
        const lines = [
          `[Goals] ${run.status.toUpperCase()}  ${run.executionId}  (${run.query})`,
          `  CWD: ${run.cwd}  Updated: ${run.updatedAt}`,
        ];
        if (run.progress) lines.push(`  Progress: ${run.progress.status} (${run.progress.score.toFixed(2)})`);
        if (run.exitCode !== undefined) lines.push(`  Exit code: ${run.exitCode}`);
        if (run.lastOutput !== undefined) lines.push(`  Output: ${run.lastOutput.slice(0, 500)}`);
        if (run.policyTraces?.length) {
          const violations = run.policyTraces.flatMap(t => t.validation?.violations.map(v => `${v.path}: ${v.message}`) ?? []);
          lines.push(`  Policy traces: ${run.policyTraces.length}${violations.length ? ` (${violations.join('; ')})` : ''}`);
        }
        if (run.events?.length) {
          lines.push(`  Events (${run.events.length}): ${run.events.map(e => e.type).join(' -> ')}`);
        }
        if (run.reason) lines.push(`  Reason: ${run.reason}`);
        ctx.addHistory({ type: 'system', content: lines.join('\n') });
      }
      useAppStore.setState({ input: '' });
      return;
    }
    const records = goalRunStore.list(10);
    if (records.length === 0) {
      ctx.addHistory({ type: 'system', content: '[Goals] No saved goal runs' });
    } else {
      const lines = [
        '[Goals] Recent runs:',
        ...records.map(run => {
          const result = run.exitCode !== undefined ? ` (exit ${run.exitCode})` : '';
          return `  ${run.status.padEnd(16)} ${run.executionId}${result}  ${run.query}`;
        }),
      ];
      ctx.addHistory({ type: 'system', content: lines.join('\n') });
    }
    useAppStore.setState({ input: '' });
  },
};

const aliasViewCommand: SlashCommand = {
  name: '/alias',
  description: 'Manage aliases (interactive TUI if no args)',
  execute: (ctx) => {
    if (ctx.args.length === 0) {
      useAppStore.setState({ view: 'aliases', input: '' });
    } else {
      handleAlias(ctx.args);
    }
  }
};

const gptCommand: SlashCommand = {
  name: '/gpt',
  description: 'Ask AI for help or a multi-step plan',
  execute: async (ctx) => {
    const query = ctx.args.join(' ');
    if (!query) {
      ctx.addHistory({ type: 'system', content: '[Error] Usage: /gpt <your question>' });
      useAppStore.setState({ input: '' });
      return;
    }
    await handleGpt(query, ctx.raw);
  }
};

const fixCommand: SlashCommand = {
  name: '/fix',
  description: 'Analyze and suggest a fix for last failed command',
  execute: async () => { await handleFix(); }
};

const goalCommand: SlashCommand = {
  name: '/goal',
  description: 'Run or resume a harness goal: /goal <description> | /goal --resume <id> <response>',
  execute: async (ctx) => {
    if (ctx.args[0] === '--resume') {
      const executionId = ctx.args[1];
      const response = ctx.args.slice(2).join(' ').trim();
      if (!executionId || !response) {
        ctx.addHistory({ type: 'system', content: '[Error] Usage: /goal --resume <executionId> <your response>' });
        useAppStore.setState({ input: '' });
        return;
      }
      await handleGoal('', ctx.addHistory, { executionId, response });
      return;
    }
    const query = ctx.args.join(' ');
    if (!query) {
      ctx.addHistory({ type: 'system', content: '[Error] Usage: /goal <your goal>' });
      useAppStore.setState({ input: '' });
      return;
    }
    await handleGoal(query, ctx.addHistory);
  }
};

const bgCommand: SlashCommand = {
  name: '/bg',
  description: 'Run command in background',
  execute: async (ctx) => {
    const store = useAppStore.getState();
    const cwd = store.sessions.find(s => s.id === store.activeSessionId)?.cwd || process.cwd();
    await handleBg(ctx.args, cwd);
  }
};

const historySearchCommand: SlashCommand = {
  name: '/history',
  description: 'Search history, or clear it with /history clear confirm',
  execute: async (ctx) => {
    if (ctx.args.length === 0) {
      useAppStore.setState({ view: 'history', input: '' });
    } else if (ctx.args[0] === 'clear' && ctx.args.length === 1) {
      ctx.addHistory({
        type: 'system',
        content: '[History] This removes Lens command, output, AI, and error-memory history. Confirm with /history clear confirm.',
      });
      useAppStore.setState({ input: '' });
    } else if (ctx.args[0] === 'clear' && ctx.args.length === 2 && ctx.args[1] === 'confirm') {
      try {
        flushPendingSessionSave();
        lensDB.clearHistory();
        historyManager.clear();
        useAppStore.setState(state => ({
          commandHistory: [],
          historyIndex: 0,
          sessions: state.sessions.map(session => ({ ...session, history: [] })),
          input: '',
        }));
        const cleared = useAppStore.getState();
        saveSessionState(cleared.sessions, cleared.activeSessionId, cleared.commandHistory);
        ctx.addHistory({ type: 'system', content: '[History] Lens command, output, AI, error-memory, and session history cleared.' });
      } catch (error) {
        ctx.addHistory({ type: 'system', content: `[History] Could not clear all history: ${error instanceof Error ? error.message : String(error)}` });
        useAppStore.setState({ input: '' });
      }
    } else {
      await handleHistory(ctx.args.join(' '));
    }
  }
};

const tabCommand: SlashCommand = {
  name: '/tab',
  description: 'Manage tabs: /tab new [cwd] | /tab switch <index> | /tab close',
  execute: (ctx) => {
    const sub = ctx.args[0];
    const store = useAppStore.getState();

    if (sub === 'new') {
      const cwd = ctx.args[1] || store.sessions.find(s => s.id === store.activeSessionId)?.cwd || process.cwd();
      store.addSession(cwd);
      ctx.addHistory({ type: 'system', content: '[Tabs] Created new session' });
    } else if (sub === 'switch') {
      const idx = parseInt(ctx.args[1], 10) - 1;
      if (store.sessions[idx]) {
        store.setActiveSession(store.sessions[idx].id);
        ctx.addHistory({ type: 'system', content: `[Tabs] Switched to tab ${idx + 1}` });
      } else {
        ctx.addHistory({ type: 'system', content: '[Tabs] Invalid tab index' });
      }
    } else if (sub === 'close') {
      if (store.sessions.length > 1) {
        store.removeSession(store.activeSessionId);
        ctx.addHistory({ type: 'system', content: '[Tabs] Session closed' });
      } else {
        ctx.addHistory({ type: 'system', content: '[Tabs] Cannot close the last session' });
      }
    } else {
      ctx.addHistory({ type: 'system', content: '[Tabs] Usage: /tab new [cwd] | /tab switch <index> | /tab close' });
    }
    useAppStore.setState({ input: '' });
  }
};

const exportCommand: SlashCommand = {
  name: '/export',
  description: 'Export active session history to Markdown: /export [filename]',
  execute: (ctx) => {
    const store = useAppStore.getState();
    const active = store.sessions.find(s => s.id === store.activeSessionId);
    if (!active) return;

    const filename = ctx.args[0] || `lens-export-${Date.now()}.md`;
    const content = active.history
      .map(h => {
        const prefix = h.type === 'shell' ? '❯ ' : h.type === 'ai' ? '🤖 ' : 'ℹ️ ';
        return `${prefix}${h.content}`;
      })
      .join('\n');

    try {
      fs.writeFileSync(filename, `# Lens Session Export - ${new Date().toLocaleString()}\n\n${content}`);
      ctx.addHistory({ type: 'system', content: `[Export] History saved to ${filename}` });
    } catch (err: unknown) {
      ctx.addHistory({ type: 'system', content: `[Export] Error: ${err instanceof Error ? err.message : String(err)}` });
    }
    useAppStore.setState({ input: '' });
  }
};

export function registerBuiltinCommands() {
  commandRegistry.register({ name: '/sapiens', description: 'Optional shared memory: status, search, documents, remember, confirm/reject, configuration', execute: handleSapiens });
  commandRegistry.register(helpCommand);
  commandRegistry.register(clearCommand);
  commandRegistry.register(settingsCommand);
  commandRegistry.register(themeCommand);
  commandRegistry.register(modelCommand);
  commandRegistry.register(providerCommand);
  commandRegistry.register(pluginCommand);
  commandRegistry.register(ollamaCommand);
  commandRegistry.register(omlxCommand);
  commandRegistry.register(opencodeCommand);
  commandRegistry.register(apiKeyCommand);
  commandRegistry.register(modelsCommand);
  commandRegistry.register(configCommand);
  commandRegistry.register(historySearchCommand);
  commandRegistry.register(outputViewCommand);
  commandRegistry.register(tasksViewCommand);
  commandRegistry.register(goalsCommand);
  commandRegistry.register(aliasViewCommand);
  commandRegistry.register(gptCommand);
  commandRegistry.register(fixCommand);
  commandRegistry.register(goalCommand);
  commandRegistry.register(bgCommand);
  commandRegistry.register(tabCommand);
  commandRegistry.register(exportCommand);
  commandRegistry.register(quitCommand);
  commandRegistry.register(qCommand);
}
