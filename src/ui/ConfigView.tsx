import { loadSapiensConfig, saveSapiensConfig } from '../sapiens/connector.js';
import React, { useEffect, useState } from 'react';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { spawnSync } from 'child_process';
import { Box, Text, useInput } from 'ink';
import { useAppStore } from '../store/index.js';
import { THEMES } from './themes.js';
import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { ollamaModelBudget } from '../ai/contextBudget.js';
import {
  DEFAULT_SYSTEM_PROMPTS,
  SYSTEM_PROMPT_DEFINITIONS,
  getSystemPrompt,
  saveCustomPrompts,
  type SystemPromptKey,
} from '../ai/systemPrompts.js';
import { pluginRegistry, type LensPlugin } from '../plugins/PluginSystem.js';
import { aliasPlugin } from '../plugins/built-in/alias-plugin.js';
import { safetyPlugin } from '../plugins/built-in/safety-plugin.js';
import { memoryPlugin } from '../plugins/built-in/memory-plugin.js';
import { projectAnalyzerPlugin } from '../plugins/built-in/project-analyzer-plugin.js';
import { proactiveSuggestionsPlugin } from '../plugins/built-in/proactive-suggestions-plugin.js';
import {
  listWorkspaceToolCatalog,
  saveWorkspaceToolAllowlist,
  type CatalogToolMetadata,
} from '../agent/filesystemTools.js';
import { Environment } from '../modules/Environment.js';
import packageJson from '../../package.json' with { type: 'json' };

const PROVIDERS = ['Ollama', 'OMLX', 'OpenCode', 'Gemini', 'Anthropic', 'OpenAI'] as const;
const THEME_NAMES = Object.keys(THEMES);
const EDITORS = ['vim', 'nvim', 'nano', 'code', 'cursor'];
const SHELLS = ['zsh', 'bash', 'fish'];

const ENDPOINT_PRESETS: Record<string, string[]> = {
  ollama: [
    'http://100.111.246.99:8000',
    'http://127.0.0.1:8000',
    'http://127.0.0.1:11434',
    'http://parmenide:11434',
  ],
  omlx: [
    'http://parmenide:8000/v1',
    'http://100.111.246.99:8000/v1',
    'http://127.0.0.1:8000/v1',
  ],
  opencode: ['https://opencode.ai/zen/v1'],
};

interface BuiltinPluginMeta {
  plugin: LensPlugin;
  shortLabel: string;
  hookLabel: string;
  summary: string;
}

const BUILTIN_PLUGINS: BuiltinPluginMeta[] = [
  {
    plugin: aliasPlugin,
    shortLabel: 'Alias Expander',
    hookLabel: 'onCommand',
    summary: 'Expands user-defined aliases before command execution.',
  },
  {
    plugin: safetyPlugin,
    shortLabel: 'Safety Gate',
    hookLabel: 'onCommand',
    summary: 'Blocks dangerous shell commands with a confirmation prompt.',
  },
  {
    plugin: memoryPlugin,
    shortLabel: 'Error Memory',
    hookLabel: 'onOutput',
    summary: 'Saves failed commands and recalls working fixes automatically.',
  },
  {
    plugin: projectAnalyzerPlugin,
    shortLabel: 'Project Context',
    hookLabel: 'onSystemPrompt',
    summary: 'Injects project stack and structure into AI system prompts.',
  },
  {
    plugin: proactiveSuggestionsPlugin,
    shortLabel: 'Workflow Hints',
    hookLabel: 'onSuggest',
    summary: 'Suggests follow-up commands (e.g., git add → git commit).',
  },
];

export type SettingCategory = 'ai' | 'ui' | 'plugins' | 'prompts' | 'tools' | 'sapiens';

const CATEGORIES: { id: SettingCategory; badge: string; title: string }[] = [
  { id: 'ai', badge: '1', title: 'AI' },
  { id: 'ui', badge: '2', title: 'Terminal' },
  { id: 'plugins', badge: '3', title: 'Plugins' },
  { id: 'prompts', badge: '4', title: 'Prompts' },
  { id: 'tools', badge: '5', title: 'Tools' },
  { id: 'sapiens', badge: '6', title: 'Sapiens' },
];

const CATALOG_TOOLS: CatalogToolMetadata[] = listWorkspaceToolCatalog();

const PROMPT_SHORT_LABELS: Record<SystemPromptKey, string> = {
  assistant_chat: 'Assistant (/gpt)',
  nlp_translator: 'Translator (NL)',
  goal_executor: 'Goal & /fix',
  daemon_ask: 'Daemon (ask)',
  custom_instructions: 'Custom Rules',
};

type SettingKey =
  | 'provider'
  | 'model'
  | 'endpoint'
  | 'apiKey'
  | 'theme'
  | 'showPrompt'
  | 'multiLine'
  | 'defaultShell'
  | 'editor'
  | 'maxHistorySize'
  | 'scrollback'
  | 'plugin:alias'
  | 'plugin:safety'
  | 'plugin:memory'
  | 'plugin:project-analyzer'
  | 'plugin:proactive-suggestions'
  | 'prompt:assistant_chat'
  | 'prompt:nlp_translator'
  | 'prompt:goal_executor'
  | 'prompt:daemon_ask'
  | 'prompt:custom_instructions'
  | 'sapiensMode'
  | 'sapiensConsent'
  | `tool:${string}`;

interface SettingItem {
  key: SettingKey;
  category: SettingCategory;
  label: string;
  description: string;
}

const ITEMS: SettingItem[] = [
  { key: 'sapiensMode', category: 'sapiens', label: 'Mode', description: 'Optional shared memory. Configure URL/scope with /sapiens; token via SAPIENS_TOKEN.' },
  { key: 'sapiensConsent', category: 'sapiens', label: 'Send to AI', description: 'Allow retrieved Sapiens content to reach the configured AI provider.' },
  { key: 'provider', category: 'ai', label: 'Provider', description: 'Inference backend for /gpt, NL queries, /fix, and /goal.' },
  { key: 'model', category: 'ai', label: 'Model', description: 'Active model tag. Press [t] to query server models.' },
  { key: 'endpoint', category: 'ai', label: 'Endpoint', description: 'Server URL for Ollama, OMLX, or OpenCode.' },
  { key: 'apiKey', category: 'ai', label: 'API Key', description: 'Authentication key for the selected provider.' },

  { key: 'theme', category: 'ui', label: 'Theme', description: 'Color palette for terminal UI, ls, git, and AI output.' },
  { key: 'showPrompt', category: 'ui', label: 'Shell Prompt', description: 'Show secondary shell prompt line above the > input.' },
  { key: 'multiLine', category: 'ui', label: 'Multi-line', description: 'Enable multi-line command editing in the prompt.' },
  { key: 'defaultShell', category: 'ui', label: 'Shell', description: 'Default shell binary spawned for new tabs.' },
  { key: 'editor', category: 'ui', label: 'Editor', description: 'External editor used when pressing [e] on a prompt.' },
  { key: 'maxHistorySize', category: 'ui', label: 'History Max', description: 'Maximum entries kept in session history.' },
  { key: 'scrollback', category: 'ui', label: 'Scrollback', description: 'Scrollback buffer limit in ~/.lens/config.yaml.' },

  ...BUILTIN_PLUGINS.map((p): SettingItem => ({
    key: `plugin:${p.plugin.name}` as SettingKey,
    category: 'plugins',
    label: p.shortLabel,
    description: p.summary,
  })),

  ...SYSTEM_PROMPT_DEFINITIONS.map((def): SettingItem => ({
    key: `prompt:${def.key}` as SettingKey,
    category: 'prompts',
    label: PROMPT_SHORT_LABELS[def.key],
    description: def.description,
  })),

  ...CATALOG_TOOLS.map((tool): SettingItem => ({
    key: `tool:${tool.id}`,
    category: 'tools',
    label: tool.id,
    description: tool.description,
  })),
];

export const ConfigView = ({ termHeight = process.stdout.rows || 28 }: { termHeight?: number }) => {
  const store = useAppStore();
  const [termCols, setTermCols] = useState(process.stdout.columns || 100);
  const [termRows, setTermRows] = useState(termHeight);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [sapiensConfig, setSapiensConfig] = useState(loadSapiensConfig);
  const [isEditing, setIsEditing] = useState(false);
  const [editBuffer, setEditBuffer] = useState('');
  const [promptScroll, setPromptScroll] = useState(0);

  useEffect(() => {
    setTermRows(termHeight);
  }, [termHeight]);

  useEffect(() => {
    const onResize = () => {
      setTermCols(process.stdout.columns || 100);
      setTermRows(process.stdout.rows || termHeight);
    };
    process.stdout.on('resize', onResize);
    return () => {
      process.stdout.off('resize', onResize);
    };
  }, [termHeight]);

  const activeSession = store.sessions.find(s => s.id === store.activeSessionId) || store.sessions[0];
  const workspaceCwd = activeSession?.cwd || store.cwd || process.cwd();

  const initialPluginsState = (): Record<string, boolean> => {
    const map: Record<string, boolean> = {};
    for (const { plugin } of BUILTIN_PLUGINS) {
      map[plugin.name] = Boolean(pluginRegistry.getPlugin(plugin.name));
    }
    return map;
  };

  const initialToolsState = (): Record<string, boolean> => {
    const map: Record<string, boolean> = {};
    for (const tool of listWorkspaceToolCatalog(workspaceCwd)) {
      map[tool.id] = tool.enabled;
    }
    return map;
  };

  const initialPromptsState = (): Record<SystemPromptKey, string> => ({
    assistant_chat: getSystemPrompt('assistant_chat'),
    nlp_translator: getSystemPrompt('nlp_translator'),
    goal_executor: getSystemPrompt('goal_executor'),
    daemon_ask: getSystemPrompt('daemon_ask'),
    custom_instructions: getSystemPrompt('custom_instructions'),
  });

  // Draft state
  const [provider, setProvider] = useState<string>(store.provider || 'Ollama');
  const [model, setModel] = useState<string>(store.model || 'qwen3.5:9b-mlx');
  const [ollamaUrl, setOllamaUrl] = useState<string>(store.ollamaUrl || 'http://127.0.0.1:8000');
  const [omlxUrl, setOmlxUrl] = useState<string>(store.omlxUrl || 'http://parmenide:8000/v1');
  const [opencodeUrl, setOpencodeUrl] = useState<string>(store.opencodeUrl || 'https://opencode.ai/zen/v1');
  const [apiKeys, setApiKeys] = useState<Record<string, string>>({ ...store.apiKeys });
  const [themeName, setThemeName] = useState<string>(store.theme || 'ocean');
  const [showPrompt, setShowPrompt] = useState<boolean>(store.userConfig?.showPrompt ?? false);
  const [multiLine, setMultiLine] = useState<boolean>(store.userConfig?.multiLine ?? false);
  const [defaultShell, setDefaultShell] = useState<string>(store.userConfig?.defaultShell || 'zsh');
  const [editor, setEditor] = useState<string>(store.userConfig?.editor || 'vim');
  const [maxHistorySize, setMaxHistorySize] = useState<number>(store.maxHistorySize || 50);
  const [scrollback, setScrollback] = useState<number>(store.userConfig?.scrollback ?? 5000);
  const [enabledPlugins, setEnabledPlugins] = useState<Record<string, boolean>>(initialPluginsState);
  const [enabledTools, setEnabledTools] = useState<Record<string, boolean>>(initialToolsState);
  const [prompts, setPrompts] = useState<Record<SystemPromptKey, string>>(initialPromptsState);

  const [fetchedModels, setFetchedModels] = useState<string[]>([]);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [statusTone, setStatusTone] = useState<'info' | 'success' | 'error'>('info');
  const [lastLatencyMs, setLastLatencyMs] = useState<number | null>(null);

  const activeTheme = THEMES[themeName] || THEMES[store.theme] || THEMES.dark;
  const currentItem = ITEMS[selectedIndex];
  const activeCategory = currentItem.category;
  const providerLower = provider.toLowerCase();

  const selectedPromptKey = currentItem.key.startsWith('prompt:')
    ? (currentItem.key.slice('prompt:'.length) as SystemPromptKey)
    : null;

  const getActiveEndpoint = (prov = provider): string => {
    const p = prov.toLowerCase();
    if (p === 'ollama') return ollamaUrl;
    if (p === 'omlx') return omlxUrl;
    if (p === 'opencode') return opencodeUrl;
    return '(Cloud Default)';
  };

  const setActiveEndpoint = (val: string) => {
    if (providerLower === 'ollama') setOllamaUrl(val);
    else if (providerLower === 'omlx') setOmlxUrl(val);
    else if (providerLower === 'opencode') setOpencodeUrl(val);
  };

  const getActiveApiKey = (prov = provider): string => {
    return apiKeys[prov] ?? apiKeys[prov.toLowerCase()] ?? '';
  };

  const setActiveApiKey = (val: string) => {
    setApiKeys(prev => ({
      ...prev,
      [provider]: val,
      [provider.toLowerCase()]: val,
    }));
  };

  const savedToolsMap = initialToolsState();
  const isDirty =
    JSON.stringify(sapiensConfig) !== JSON.stringify(loadSapiensConfig()) ||
    provider !== store.provider ||
    model !== store.model ||
    ollamaUrl !== store.ollamaUrl ||
    omlxUrl !== store.omlxUrl ||
    opencodeUrl !== store.opencodeUrl ||
    themeName !== store.theme ||
    showPrompt !== (store.userConfig?.showPrompt ?? false) ||
    multiLine !== (store.userConfig?.multiLine ?? false) ||
    defaultShell !== (store.userConfig?.defaultShell || 'zsh') ||
    editor !== (store.userConfig?.editor || 'vim') ||
    maxHistorySize !== store.maxHistorySize ||
    scrollback !== (store.userConfig?.scrollback ?? 5000) ||
    BUILTIN_PLUGINS.some(({ plugin }) => enabledPlugins[plugin.name] !== Boolean(pluginRegistry.getPlugin(plugin.name))) ||
    CATALOG_TOOLS.some(t => enabledTools[t.id] !== savedToolsMap[t.id]) ||
    SYSTEM_PROMPT_DEFINITIONS.some(def => prompts[def.key] !== getSystemPrompt(def.key));

  const handleReset = () => {
    setProvider(store.provider || 'Ollama');
    setModel(store.model || 'qwen3.5:9b-mlx');
    setOllamaUrl(store.ollamaUrl || 'http://127.0.0.1:8000');
    setOmlxUrl(store.omlxUrl || 'http://parmenide:8000/v1');
    setOpencodeUrl(store.opencodeUrl || 'https://opencode.ai/zen/v1');
    setApiKeys({ ...store.apiKeys });
    setThemeName(store.theme || 'ocean');
    setShowPrompt(store.userConfig?.showPrompt ?? false);
    setMultiLine(store.userConfig?.multiLine ?? false);
    setDefaultShell(store.userConfig?.defaultShell || 'zsh');
    setEditor(store.userConfig?.editor || 'vim');
    setMaxHistorySize(store.maxHistorySize || 50);
    setScrollback(store.userConfig?.scrollback ?? 5000);
    setEnabledPlugins(initialPluginsState());
    setEnabledTools(initialToolsState());
    setSapiensConfig(loadSapiensConfig());
    setPrompts(initialPromptsState());
    setStatusTone('info');
    setStatusMessage('↺ Reverted unsaved changes.');
  };

  const applyPluginChanges = () => {
    for (const { plugin } of BUILTIN_PLUGINS) {
      if (pluginRegistry.getPlugin(plugin.name)) {
        pluginRegistry.unregister(plugin.name);
      }
    }
    for (const { plugin } of BUILTIN_PLUGINS) {
      if (enabledPlugins[plugin.name]) {
        pluginRegistry.register(plugin);
      }
    }
  };

  const handleSave = () => {
    try { saveSapiensConfig(sapiensConfig); } catch {
      setStatusMessage('Unable to save Sapiens settings.'); return;
    }
    const s = useAppStore.getState();
    s.setProvider(provider);
    s.setModel(model);
    s.setOllamaUrl(ollamaUrl);
    s.setOmlxUrl(omlxUrl);
    s.setOpencodeUrl(opencodeUrl);
    for (const [k, v] of Object.entries(apiKeys)) {
      if (v !== undefined) {
        s.setApiKey(k, v);
      }
    }
    s.setTheme(themeName);
    s.setMaxHistorySize(maxHistorySize);
    s.setUserConfig({
      theme: themeName,
      showPrompt,
      multiLine,
      defaultShell,
      scrollback,
      editor,
    });
    applyPluginChanges();
    try {
      saveWorkspaceToolAllowlist(workspaceCwd, enabledTools);
    } catch {}
    saveCustomPrompts(prompts);
    useAppStore.setState({ view: 'shell', input: '' });
    const activePluginCount = BUILTIN_PLUGINS.filter(p => enabledPlugins[p.plugin.name]).length;
    const activeToolCount = CATALOG_TOOLS.filter(t => enabledTools[t.id] !== false).length;
    const customPromptCount = SYSTEM_PROMPT_DEFINITIONS.filter(
      def => prompts[def.key] !== DEFAULT_SYSTEM_PROMPTS[def.key]
    ).length;
    s.addHistory({
      type: 'system',
      content: `[Settings] Saved: ${provider} (${model}) · Theme: ${themeName} · Plugins: ${activePluginCount}/${BUILTIN_PLUGINS.length} · Tools: ${activeToolCount}/${CATALOG_TOOLS.length} · Custom Prompts: ${customPromptCount}`,
    });
  };

  const handleTestConnection = async () => {
    setStatusTone('info');
    setStatusMessage(`⏳ Testing ${provider} (${getActiveEndpoint(provider)})...`);
    const startedAt = Date.now();
    try {
      const endpoint = resolveProviderEndpoint(provider, {
        ollamaUrl,
        omlxUrl,
        opencodeUrl,
      });
      const client = createProvider(provider, {
        model,
        apiKey: getActiveApiKey(provider),
        endpoint,
      });
      const models = await client.listModels();
      const elapsed = Date.now() - startedAt;
      setLastLatencyMs(elapsed);
      if (models.length > 0) {
        const ids = models.map(m => m.id);
        setFetchedModels(ids);
        if (!ids.includes(model)) {
          setModel(ids[0]);
        }
        setStatusTone('success');
        setStatusMessage(`✓ Connected in ${elapsed}ms (${ids.length} models)`);
      } else {
        setStatusTone('error');
        setStatusMessage(`✗ No models returned from ${provider} (${elapsed}ms)`);
      }
    } catch (err) {
      setStatusTone('error');
      setStatusMessage(`✗ ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const openPromptInExternalEditor = (promptKey: SystemPromptKey) => {
    const tmpFile = path.join(os.tmpdir(), `lens-prompt-${promptKey}-${process.pid}.md`);
    try {
      fs.writeFileSync(tmpFile, prompts[promptKey] ?? '', 'utf-8');
      const editorCmd = editor.trim() || process.env.EDITOR || 'vim';
      const parts = editorCmd.split(/\s+/);
      const bin = parts[0]!;
      const extraArgs = parts.slice(1);
      if ((bin === 'code' || bin === 'cursor') && !extraArgs.includes('--wait')) {
        extraArgs.push('--wait');
      }
      const res = spawnSync(bin, [...extraArgs, tmpFile], { stdio: 'inherit' });
      if (res.status === 0 && fs.existsSync(tmpFile)) {
        const updated = fs.readFileSync(tmpFile, 'utf-8').replace(/\r\n/g, '\n').trimEnd();
        const next = { ...prompts, [promptKey]: updated };
        setPrompts(next);
        saveCustomPrompts(next);
        setStatusTone('success');
        setStatusMessage(`✓ Saved "${PROMPT_SHORT_LABELS[promptKey]}" from ${bin}`);
      } else if (res.error) {
        setStatusTone('error');
        setStatusMessage(`✗ Editor "${bin}" failed: ${res.error.message}`);
      }
    } catch (err) {
      setStatusTone('error');
      setStatusMessage(`✗ Editor error: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      try { fs.rmSync(tmpFile, { force: true }); } catch {}
    }
  };

  const resetSelectedPromptToDefault = (promptKey: SystemPromptKey) => {
    const defVal = DEFAULT_SYSTEM_PROMPTS[promptKey];
    const next = { ...prompts, [promptKey]: defVal };
    setPrompts(next);
    saveCustomPrompts(next);
    setPromptScroll(0);
    setStatusTone('info');
    setStatusMessage(`↺ Reset "${PROMPT_SHORT_LABELS[promptKey]}" to default`);
  };

  const startEditingCurrent = () => {
    const key = currentItem.key;
    if (key === 'model') {
      setEditBuffer(model);
      setIsEditing(true);
    } else if (key === 'endpoint') {
      if (providerLower === 'ollama' || providerLower === 'omlx' || providerLower === 'opencode') {
        setEditBuffer(getActiveEndpoint());
        setIsEditing(true);
      }
    } else if (key === 'apiKey') {
      setEditBuffer(getActiveApiKey());
      setIsEditing(true);
    } else if (key === 'defaultShell') {
      setEditBuffer(defaultShell);
      setIsEditing(true);
    } else if (key === 'editor') {
      setEditBuffer(editor);
      setIsEditing(true);
    } else if (key === 'maxHistorySize') {
      setEditBuffer(String(maxHistorySize));
      setIsEditing(true);
    } else if (key === 'scrollback') {
      setEditBuffer(String(scrollback));
      setIsEditing(true);
    } else if (selectedPromptKey) {
      setEditBuffer(prompts[selectedPromptKey] ?? '');
      setIsEditing(true);
    }
  };

  const commitEdit = () => {
    const key = currentItem.key;
    const trimmed = editBuffer.trim();
    if (key === 'model' && trimmed) setModel(trimmed);
    else if (key === 'endpoint' && trimmed) setActiveEndpoint(trimmed);
    else if (key === 'apiKey') setActiveApiKey(trimmed);
    else if (key === 'defaultShell' && trimmed) setDefaultShell(trimmed);
    else if (key === 'editor' && trimmed) setEditor(trimmed);
    else if (key === 'maxHistorySize') {
      const n = parseInt(trimmed, 10);
      if (!isNaN(n) && n >= 5) setMaxHistorySize(n);
    } else if (key === 'scrollback') {
      const n = parseInt(trimmed, 10);
      if (!isNaN(n) && n >= 100) setScrollback(n);
    } else if (selectedPromptKey) {
      const next = { ...prompts, [selectedPromptKey]: editBuffer };
      setPrompts(next);
      saveCustomPrompts(next);
      setStatusTone('success');
      setStatusMessage(`✓ Updated "${PROMPT_SHORT_LABELS[selectedPromptKey]}"`);
    }
    setIsEditing(false);
  };

  const cycleCurrent = (dir: 1 | -1) => {
    const key = currentItem.key;
    if (key === 'sapiensMode') {
      const modes = ['off', 'manual', 'assisted'] as const;
      setSapiensConfig(prev => ({ ...prev, mode: modes[(modes.indexOf(prev.mode) + dir + 3) % 3] }));
    } else if (key === 'sapiensConsent') {
      setSapiensConfig(prev => ({ ...prev, providerConsent: !prev.providerConsent }));
    } else if (key === 'provider') {
      const idx = PROVIDERS.findIndex(p => p.toLowerCase() === provider.toLowerCase());
      const next = PROVIDERS[(idx + dir + PROVIDERS.length) % PROVIDERS.length];
      setProvider(next);
      setFetchedModels([]);
      setLastLatencyMs(null);
    } else if (key === 'model' && fetchedModels.length > 0) {
      const idx = Math.max(0, fetchedModels.indexOf(model));
      const next = fetchedModels[(idx + dir + fetchedModels.length) % fetchedModels.length];
      setModel(next);
    } else if (key === 'endpoint') {
      const presets = ENDPOINT_PRESETS[providerLower];
      if (presets && presets.length > 0) {
        const cur = getActiveEndpoint();
        const idx = presets.indexOf(cur);
        const next = presets[(idx + dir + presets.length) % presets.length];
        setActiveEndpoint(next);
      }
    } else if (key === 'theme') {
      const idx = Math.max(0, THEME_NAMES.indexOf(themeName));
      const next = THEME_NAMES[(idx + dir + THEME_NAMES.length) % THEME_NAMES.length];
      setThemeName(next);
    } else if (key === 'showPrompt') {
      setShowPrompt(v => !v);
    } else if (key === 'multiLine') {
      setMultiLine(v => !v);
    } else if (key === 'defaultShell') {
      const idx = Math.max(0, SHELLS.indexOf(defaultShell));
      const next = SHELLS[(idx + dir + SHELLS.length) % SHELLS.length];
      setDefaultShell(next);
    } else if (key === 'editor') {
      const idx = Math.max(0, EDITORS.indexOf(editor));
      const next = EDITORS[(idx + dir + EDITORS.length) % EDITORS.length];
      setEditor(next);
    } else if (key === 'maxHistorySize') {
      setMaxHistorySize(v => Math.max(10, Math.min(500, v + dir * 10)));
    } else if (key === 'scrollback') {
      setScrollback(v => Math.max(500, Math.min(50000, v + dir * 1000)));
    } else if (key.startsWith('plugin:')) {
      const pluginName = key.slice('plugin:'.length);
      setEnabledPlugins(prev => ({ ...prev, [pluginName]: !prev[pluginName] }));
    } else if (key.startsWith('tool:')) {
      const toolId = key.slice('tool:'.length);
      setEnabledTools(prev => ({ ...prev, [toolId]: prev[toolId] === false }));
    }
  };

  const jumpToCategory = (cat: SettingCategory) => {
    const idx = ITEMS.findIndex(item => item.category === cat);
    if (idx >= 0) {
      setSelectedIndex(idx);
      setPromptScroll(0);
    }
  };

  useInput((input, key) => {
    if (isEditing) {
      if (key.return) {
        commitEdit();
      } else if (key.escape) {
        setIsEditing(false);
      } else if (key.backspace || key.delete) {
        setEditBuffer(prev => prev.slice(0, -1));
      } else if (key.ctrl && input === 'u') {
        setEditBuffer('');
      } else if (key.ctrl && input === 'n') {
        setEditBuffer(prev => prev + '\n');
      } else if (!key.ctrl && !key.meta && input) {
        setEditBuffer(prev => prev + input);
      }
      return;
    }

    if (key.escape || input === 'q') {
      useAppStore.setState({ view: 'shell', input: '' });
      return;
    }

    if (input === 's' || (key.ctrl && input === 's')) {
      handleSave();
      return;
    }

    if (input === 'r') {
      handleReset();
      return;
    }

    if (input === 't') {
      void handleTestConnection();
      return;
    }

    if (selectedPromptKey && input === 'e') {
      openPromptInExternalEditor(selectedPromptKey);
      return;
    }

    if (selectedPromptKey && input === 'd') {
      resetSelectedPromptToDefault(selectedPromptKey);
      return;
    }

    if (selectedPromptKey && input === '[') {
      setPromptScroll(s => Math.max(0, s - 4));
      return;
    }

    if (selectedPromptKey && input === ']') {
      setPromptScroll(s => s + 4);
      return;
    }

    if (input === '1') { jumpToCategory('ai'); return; }
    if (input === '2') { jumpToCategory('ui'); return; }
    if (input === '3') { jumpToCategory('plugins'); return; }
    if (input === '4') { jumpToCategory('prompts'); return; }
    if (input === '5') { jumpToCategory('tools'); return; }
    if (input === '6') { jumpToCategory('sapiens'); return; }

    if (key.tab) {
      const curCatIdx = CATEGORIES.findIndex(c => c.id === activeCategory);
      const nextCat = CATEGORIES[(curCatIdx + 1) % CATEGORIES.length]!;
      jumpToCategory(nextCat.id);
      return;
    }

    if (key.upArrow) {
      setSelectedIndex(i => (i - 1 + ITEMS.length) % ITEMS.length);
      setPromptScroll(0);
      return;
    }

    if (key.downArrow) {
      setSelectedIndex(i => (i + 1) % ITEMS.length);
      setPromptScroll(0);
      return;
    }

    if (key.leftArrow) {
      cycleCurrent(-1);
      return;
    }

    if (key.rightArrow) {
      cycleCurrent(1);
      return;
    }

    if (key.return || input === ' ') {
      const k = currentItem.key;
      if (
        k === 'sapiensMode' || k === 'sapiensConsent' ||
        k === 'provider' ||
        k === 'theme' ||
        k === 'showPrompt' ||
        k === 'multiLine' ||
        k.startsWith('plugin:') ||
        k.startsWith('tool:')
      ) {
        cycleCurrent(1);
      } else if (key.return) {
        startEditingCurrent();
      }
    }
  }, { isActive: store.view === 'config' });

  const panelHeight = Math.max(8, termRows - (isEditing ? 9 : 7));
  const leftColWidth = Math.max(30, Math.min(44, Math.floor((termCols - 5) * 0.44)));
  const labelColWidth = Math.max(14, Math.min(20, leftColWidth - 15));
  const rightColWidth = Math.max(28, termCols - leftColWidth - 5);
  const compactHeight = panelHeight < 15;

  const renderBadgeToggle = (enabled: boolean) => (
    <Text color={enabled ? activeTheme.success : activeTheme.dim} bold={enabled} wrap="truncate-end">
      {enabled ? '● ON' : '○ OFF'}
    </Text>
  );

  const renderValue = (item: SettingItem, isSelected: boolean): React.ReactNode => {
    if (isSelected && isEditing && !item.key.startsWith('prompt:')) {
      return (
        <Text color={activeTheme.accent} bold wrap="truncate-end">
          {editBuffer}█
        </Text>
      );
    }

    if (item.key.startsWith('plugin:')) {
      const pluginName = item.key.slice('plugin:'.length);
      return renderBadgeToggle(Boolean(enabledPlugins[pluginName]));
    }

    if (item.key.startsWith('tool:')) {
      const toolId = item.key.slice('tool:'.length);
      const toolMeta = CATALOG_TOOLS.find(t => t.id === toolId);
      const enabled = enabledTools[toolId] !== false;
      const needsApproval = toolMeta?.approval === 'always';
      return (
        <Text color={enabled ? (needsApproval ? activeTheme.warning : activeTheme.success) : activeTheme.dim} bold={enabled} wrap="truncate-end">
          {enabled ? (needsApproval ? '● ASK (y/n)' : '● ON') : '○ OFF'}
        </Text>
      );
    }

    if (item.key.startsWith('prompt:')) {
      const pKey = item.key.slice('prompt:'.length) as SystemPromptKey;
      const isCustom = prompts[pKey] !== DEFAULT_SYSTEM_PROMPTS[pKey];
      if (pKey === 'custom_instructions') {
        const hasRules = Boolean(prompts[pKey]?.trim());
        return (
          <Text color={hasRules ? activeTheme.accent : activeTheme.dim} bold={hasRules} wrap="truncate-end">
            {hasRules ? '● active' : '○ empty'}
          </Text>
        );
      }
      return (
        <Text color={isCustom ? activeTheme.warning : activeTheme.success} bold={isCustom} wrap="truncate-end">
          {isCustom ? '● custom' : '○ default'}
        </Text>
      );
    }

    switch (item.key) {
      case 'sapiensMode': return <Text>{sapiensConfig.mode}</Text>;
      case 'sapiensConsent': return renderBadgeToggle(sapiensConfig.providerConsent);
      case 'provider':
        return <Text color={activeTheme.accent} bold wrap="truncate-end">◀ {provider} ▶</Text>;
      case 'model':
        return (
          <Text color={activeTheme.fg} bold={isSelected} wrap="truncate-end">
            {fetchedModels.length > 0 ? `◀ ${model} ▶` : model}
          </Text>
        );
      case 'endpoint':
        return <Text color={activeTheme.info} wrap="truncate-end">{getActiveEndpoint()}</Text>;
      case 'apiKey': {
        const k = getActiveApiKey();
        return k ? (
          <Text color={activeTheme.success} wrap="truncate-end">{'•'.repeat(Math.min(8, k.length))} (set)</Text>
        ) : (
          <Text color={activeTheme.dim} wrap="truncate-end">not set</Text>
        );
      }
      case 'theme':
        return <Text color={activeTheme.accent} bold wrap="truncate-end">◀ {themeName} ▶</Text>;
      case 'showPrompt':
        return renderBadgeToggle(showPrompt);
      case 'multiLine':
        return renderBadgeToggle(multiLine);
      case 'defaultShell':
        return <Text color={activeTheme.fg} wrap="truncate-end">◀ {defaultShell} ▶</Text>;
      case 'editor':
        return <Text color={activeTheme.fg} wrap="truncate-end">◀ {editor} ▶</Text>;
      case 'maxHistorySize':
        return <Text color={activeTheme.fg} wrap="truncate-end">◀ {maxHistorySize} ▶</Text>;
      case 'scrollback':
        return <Text color={activeTheme.fg} wrap="truncate-end">◀ {scrollback} ▶</Text>;
    }
  };

  const renderRightPanel = () => {
    const category = currentItem.category;
    if (category === 'sapiens') return <Box flexDirection="column"><Text bold>Sapiens shared memory</Text><Text>Mode: {sapiensConfig.mode}</Text><Text>URL: {sapiensConfig.url}</Text><Text>Scope: {sapiensConfig.scope}</Text><Text>Token: {process.env.SAPIENS_TOKEN ? 'configured' : 'missing'}</Text><Text>Use /sapiens test for authenticated status.</Text><Text>/sapiens url URL · /sapiens scope NAME</Text><Text>No history upload. Writes require explicit approval.</Text></Box>;

    if (category === 'prompts' && selectedPromptKey) {
      const def = SYSTEM_PROMPT_DEFINITIONS.find(d => d.key === selectedPromptKey)!;
      const content = isEditing ? editBuffer : (prompts[selectedPromptKey] ?? '');
      const isCustom = (prompts[selectedPromptKey] ?? '') !== DEFAULT_SYSTEM_PROMPTS[selectedPromptKey];
      const rawLines = (content || '(empty — press Enter to write or [e] to open in editor)').split('\n');
      const maxPreviewLines = Math.max(4, panelHeight - 9);
      const clampedScroll = Math.min(promptScroll, Math.max(0, rawLines.length - maxPreviewLines));
      const visibleLines = rawLines.slice(clampedScroll, clampedScroll + maxPreviewLines);
      const estTokens = Math.ceil(content.length / 2);

      return (
        <Box flexDirection="column" flexGrow={1} paddingX={1} paddingY={0} overflow="hidden">
          <Box justifyContent="space-between">
            <Text color={activeTheme.accent} bold wrap="truncate-end">
              {def.label}
            </Text>
            <Text color={isCustom ? activeTheme.warning : activeTheme.success} bold wrap="truncate-end">
              {isCustom ? '● Customized' : '○ Default'}  <Text color={activeTheme.dim}>({estTokens} tok)</Text>
            </Text>
          </Box>
          <Text color={activeTheme.dim} wrap="truncate-end">{def.description}</Text>

          <Box
            marginTop={1}
            flexDirection="column"
            flexGrow={1}
            backgroundColor={activeTheme.bg}
            paddingX={2}
            paddingY={1}
            overflow="hidden"
          >
            {visibleLines.map((line, i) => (
              <Text key={i} color={isEditing ? activeTheme.accent : activeTheme.fg} wrap="truncate-end">
                {line || ' '}
                {isEditing && i === visibleLines.length - 1 ? '█' : ''}
              </Text>
            ))}
            {rawLines.length > maxPreviewLines && (
              <Box marginTop={1}>
                <Text color={activeTheme.dim} wrap="truncate-end">
                  Lines {clampedScroll + 1}-{Math.min(rawLines.length, clampedScroll + maxPreviewLines)}/{rawLines.length} · press [ or ] to scroll
                </Text>
              </Box>
            )}
          </Box>

          <Box marginTop={1}>
            <Text color={activeTheme.dim} wrap="truncate-end">
              <Text color={activeTheme.accent} bold>[Enter]</Text> inline edit  ·  <Text color={activeTheme.accent} bold>[e]</Text> open in {editor}  ·  <Text color={activeTheme.warning} bold>[d]</Text> restore default
            </Text>
          </Box>
        </Box>
      );
    }

    if (category === 'ai') {
      const resolvedUrl = resolveProviderEndpoint(provider, { ollamaUrl, omlxUrl, opencodeUrl }) || '(Cloud API)';
      const budget = providerLower === 'ollama' ? ollamaModelBudget(model) : undefined;
      const hasKey = Boolean(getActiveApiKey());

      return (
        <Box flexDirection="column" paddingX={1} overflow="hidden">
          <Text color={activeTheme.accent} bold wrap="truncate-end">
            AI Connection Summary
          </Text>
          <Text color={activeTheme.dim} wrap="truncate-end">{currentItem.description}</Text>

          <Box
            marginTop={1}
            flexDirection="column"
            backgroundColor={activeTheme.bg}
            paddingX={2}
            paddingY={1}
          >
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Provider   </Text>
              <Text color={activeTheme.fg} bold>{provider}</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Model      </Text>
              <Text color={activeTheme.accent} bold>{model}</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Endpoint   </Text>
              <Text color={activeTheme.info}>{resolvedUrl}</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Auth       </Text>
              <Text color={hasKey ? activeTheme.success : activeTheme.dim}>
                {hasKey ? '● API Key Set' : '○ Local / No Key'}
              </Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Budget     </Text>
              <Text color={activeTheme.fg}>
                {budget
                  ? `${budget.contextTokens} ctx · ${budget.inputTokens} in · ${budget.maxOutputTokens} out`
                  : 'Provider default'}
              </Text>
            </Text>
            {lastLatencyMs !== null && (
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Latency    </Text>
                <Text color={activeTheme.success}>{lastLatencyMs} ms</Text>
              </Text>
            )}
          </Box>

          {!compactHeight && (
            <Box marginTop={1} flexDirection="column">
              <Text color={activeTheme.secondary} bold wrap="truncate-end">
                Server Models {fetchedModels.length > 0 ? `(${fetchedModels.length})` : ''}
              </Text>
              {fetchedModels.length > 0 ? (
                fetchedModels.slice(0, Math.max(1, panelHeight - 13)).map(m => (
                  <Text key={m} color={m === model ? activeTheme.accent : activeTheme.dim} bold={m === model} wrap="truncate-end">
                    {m === model ? ' ● ' : ' ○ '}
                    {m}
                  </Text>
                ))
              ) : (
                <Text color={activeTheme.dim} wrap="truncate-end">
                  Press <Text color={activeTheme.accent} bold>[t]</Text> to test connection & load server models.
                </Text>
              )}
            </Box>
          )}
        </Box>
      );
    }

    if (category === 'ui') {
      const runtimeModules = Environment.getRuntimeModules(workspaceCwd);
      const gitInfo = Environment.getGitInfo(workspaceCwd);
      const runtimeSummary = runtimeModules.length > 0
        ? runtimeModules.map(m => `${m.symbol} ${m.text}`).join('  ·  ')
        : 'None detected in workspace';

      return (
        <Box flexDirection="column" paddingX={1} overflow="hidden">
          <Text color={activeTheme.accent} bold wrap="truncate-end">
            Theme Preview — {activeTheme.name}
          </Text>
          <Text color={activeTheme.dim} wrap="truncate-end">{currentItem.description}</Text>

          <Box marginTop={1} flexDirection="column">
            <Box>
              <Box width={14}><Text color={activeTheme.primary} wrap="truncate-end">██ Primary</Text></Box>
              <Box width={14}><Text color={activeTheme.secondary} wrap="truncate-end">██ Secondary</Text></Box>
              <Box width={14}><Text color={activeTheme.accent} wrap="truncate-end">██ Accent</Text></Box>
            </Box>
            <Box>
              <Box width={14}><Text color={activeTheme.success} wrap="truncate-end">██ Success</Text></Box>
              <Box width={14}><Text color={activeTheme.warning} wrap="truncate-end">██ Warning</Text></Box>
              <Box width={14}><Text color={activeTheme.error} wrap="truncate-end">██ Error</Text></Box>
            </Box>
          </Box>

          <Box
            marginTop={1}
            flexDirection="column"
            backgroundColor={activeTheme.bg}
            paddingX={2}
            paddingY={1}
          >
            <Text color={activeTheme.secondary} bold wrap="truncate-end">
              System & Runtime Versions
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Lens       </Text>
              <Text color={activeTheme.fg} bold>v{packageJson.version}</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Node / OS  </Text>
              <Text color={activeTheme.fg}>{process.version} ({process.platform} {process.arch})</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Shell      </Text>
              <Text color={activeTheme.info}>{defaultShell}</Text>
              {gitInfo ? <Text color={activeTheme.dim}>{`  ·  ${gitInfo.symbol} ${gitInfo.text}`}</Text> : null}
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Workspace  </Text>
              <Text color={activeTheme.success}>{runtimeSummary}</Text>
            </Text>
          </Box>

          {!compactHeight && (
            <Box
              marginTop={1}
              flexDirection="column"
              backgroundColor={activeTheme.bg}
              paddingX={2}
              paddingY={1}
            >
              <Text color={activeTheme.dim} wrap="truncate-end">
                12:30:00  <Text color={activeTheme.primary} bold>❯ ls -la</Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>drwxr-xr-x 5 user </Text>
                <Text color={activeTheme.accent} bold>src/</Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>-rw-r--r-- 1 user </Text>
                <Text color={activeTheme.success}>package.json</Text>
              </Text>
              <Text color={activeTheme.info} wrap="truncate-end">
                ✦ AI Assistant ({provider} · {model})
              </Text>
            </Box>
          )}
        </Box>
      );
    }

    if (category === 'tools') {
      const selectedToolId = currentItem.key.startsWith('tool:')
        ? currentItem.key.slice('tool:'.length)
        : null;
      const toolMeta = CATALOG_TOOLS.find(t => t.id === selectedToolId);
      const enabledCount = CATALOG_TOOLS.filter(t => enabledTools[t.id] !== false).length;
      const isToolEnabled = selectedToolId ? enabledTools[selectedToolId] !== false : true;

      return (
        <Box flexDirection="column" paddingX={1} overflow="hidden">
          <Text color={activeTheme.accent} bold wrap="truncate-end">
            Agent Tool Inspector ({enabledCount}/{CATALOG_TOOLS.length} enabled in workspace)
          </Text>
          {toolMeta ? (
            <Box
              marginTop={1}
              flexDirection="column"
              backgroundColor={activeTheme.bg}
              paddingX={2}
              paddingY={1}
            >
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Tool ID    </Text>
                <Text color={activeTheme.fg} bold>{toolMeta.id} v{toolMeta.version}</Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Status     </Text>
                <Text color={isToolEnabled ? activeTheme.success : activeTheme.warning} bold>
                  {isToolEnabled ? '● Enabled' : '○ Disabled (.lens/agent-tools.json)'}
                </Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Effect     </Text>
                <Text color={toolMeta.effect === 'read-only' ? activeTheme.success : activeTheme.warning} bold>
                  {toolMeta.effect}
                </Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Approval   </Text>
                <Text color={toolMeta.approval === 'always' ? activeTheme.warning : activeTheme.info}>
                  {toolMeta.approval === 'always' ? 'Always requires interactive y/n consent' : 'Automatic (read-only)'}
                </Text>
              </Text>
              <Text wrap="truncate-end">
                <Text color={activeTheme.dim}>Limits     </Text>
                <Text color={activeTheme.fg}>
                  {Math.round(toolMeta.limits.timeoutMs / 1000)}s timeout · {Math.round(toolMeta.limits.maxOutputBytes / 1024)} KiB max output
                </Text>
              </Text>
              {!compactHeight && (
                <Box marginTop={1}>
                  <Text color={activeTheme.fg} wrap="wrap">{toolMeta.description}</Text>
                </Box>
              )}
            </Box>
          ) : null}
          {!compactHeight && (
            <Box marginTop={1}>
              <Text color={activeTheme.dim} wrap="truncate-end">
                Press <Text color={activeTheme.accent} bold>[Space]</Text> or <Text color={activeTheme.accent} bold>[←/→]</Text> to toggle tool · <Text color={activeTheme.success} bold>[s]</Text> to save allowlist
              </Text>
            </Box>
          )}
        </Box>
      );
    }

    const selectedPluginName = currentItem.key.startsWith('plugin:')
      ? currentItem.key.slice('plugin:'.length)
      : null;
    const selectedPluginMeta = BUILTIN_PLUGINS.find(p => p.plugin.name === selectedPluginName);
    const activeCount = BUILTIN_PLUGINS.filter(p => enabledPlugins[p.plugin.name]).length;

    return (
      <Box flexDirection="column" paddingX={1} overflow="hidden">
        <Text color={activeTheme.accent} bold wrap="truncate-end">
          Plugin Inspector ({activeCount}/{BUILTIN_PLUGINS.length} enabled)
        </Text>
        {selectedPluginMeta ? (
          <Box
            marginTop={1}
            flexDirection="column"
            backgroundColor={activeTheme.bg}
            paddingX={2}
            paddingY={1}
          >
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Plugin   </Text>
              <Text color={activeTheme.fg} bold>{selectedPluginMeta.plugin.name} v{selectedPluginMeta.plugin.version}</Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Status   </Text>
              <Text color={enabledPlugins[selectedPluginMeta.plugin.name] ? activeTheme.success : activeTheme.warning} bold>
                {enabledPlugins[selectedPluginMeta.plugin.name] ? '● Enabled' : '○ Disabled'}
              </Text>
            </Text>
            <Text wrap="truncate-end">
              <Text color={activeTheme.dim}>Hook     </Text>
              <Text color={activeTheme.info}>{selectedPluginMeta.hookLabel}</Text>
            </Text>
            {!compactHeight && (
              <Box marginTop={1}>
                <Text color={activeTheme.fg} wrap="wrap">{selectedPluginMeta.summary}</Text>
              </Box>
            )}
          </Box>
        ) : null}
      </Box>
    );
  };

  const categoryItems = ITEMS.map((item, globalIdx) => ({ item, globalIdx })).filter(
    entry => entry.item.category === activeCategory
  );
  // Inner rows inside the bordered Left Column = panelHeight - 2
  const availableListRows = Math.max(4, panelHeight - 2);
  const maxVisibleCategoryRows = categoryItems.length <= availableListRows
    ? categoryItems.length
    : Math.max(3, availableListRows - 2);
  const activePosInCategory = Math.max(0, categoryItems.findIndex(entry => entry.globalIdx === selectedIndex));
  const windowStart = categoryItems.length > maxVisibleCategoryRows
    ? Math.min(
        Math.max(0, activePosInCategory - Math.floor(maxVisibleCategoryRows / 2)),
        categoryItems.length - maxVisibleCategoryRows,
      )
    : 0;
  const visibleCategoryItems = categoryItems.slice(windowStart, windowStart + maxVisibleCategoryRows);

  return (
    <Box flexDirection="column" flexGrow={1} paddingX={1} width="100%" overflow="hidden">
      {/* Top Category Tabs Bar — Single Line with High-Contrast Pill */}
      <Box
        justifyContent="space-between"
        backgroundColor={activeTheme.bg}
        paddingX={1}
        marginBottom={1}
      >
        <Box>
          <Text color={activeTheme.accent} bold>
            ⚙ SETTINGS
          </Text>
          <Text color={activeTheme.dim}>  </Text>
          {CATEGORIES.map((cat) => {
            const isActive = cat.id === activeCategory;
            return (
              <Box key={cat.id} marginRight={1}>
                <Text
                  color={isActive ? '#000000' : activeTheme.fg}
                  backgroundColor={isActive ? activeTheme.accent : undefined}
                  bold={isActive}
                >
                  {` ${cat.badge}:${cat.title} `}
                </Text>
              </Box>
            );
          })}
        </Box>
        <Box>
          {isDirty ? (
            <Text color={activeTheme.warning} bold wrap="truncate-end">
              {termCols < 88 ? '● Modified' : '● Modified (press s to save)'}
            </Text>
          ) : (
            <Text color={activeTheme.success} wrap="truncate-end">✓ Saved</Text>
          )}
        </Box>
      </Box>

      {/* Main 2-Column Content — Bounded to Exact Terminal Dimensions */}
      <Box flexDirection="row" height={panelHeight} width="100%" overflow="hidden">
        {/* Left Column: Active Category Settings List */}
        <Box
          flexDirection="column"
          width={leftColWidth}
          height={panelHeight}
          flexShrink={0}
          borderStyle="round"
          borderColor={activeTheme.border}
          paddingX={1}
          paddingY={0}
          overflow="hidden"
        >
          {windowStart > 0 && (
            <Box paddingX={1}>
              <Text color={activeTheme.dim} wrap="truncate-end">↑ {windowStart} more</Text>
            </Box>
          )}
          {visibleCategoryItems.map(({ item, globalIdx }) => {
            const isSelected = globalIdx === selectedIndex;
            return (
              <Box
                key={item.key}
                backgroundColor={isSelected ? activeTheme.selection : undefined}
                paddingX={1}
              >
                <Box width={labelColWidth} flexShrink={0}>
                  <Text color={isSelected ? activeTheme.accent : activeTheme.fg} bold={isSelected} wrap="truncate-end">
                    {isSelected ? '❯ ' : '  '}
                    {item.label}
                  </Text>
                </Box>
                <Box flexGrow={1} overflow="hidden">
                  {renderValue(item, isSelected)}
                </Box>
              </Box>
            );
          })}
          {windowStart + maxVisibleCategoryRows < categoryItems.length && (
            <Box paddingX={1}>
              <Text color={activeTheme.dim} wrap="truncate-end">↓ {categoryItems.length - (windowStart + maxVisibleCategoryRows)} more</Text>
            </Box>
          )}
        </Box>

        {/* Right Column: Clean Contextual Detail Card */}
        <Box
          flexDirection="column"
          width={rightColWidth}
          height={panelHeight}
          marginLeft={1}
          borderStyle="round"
          borderColor={activeTheme.primary}
          paddingX={1}
          overflow="hidden"
        >
          {renderRightPanel()}

          {statusMessage && (
            <Box marginTop={1} paddingX={1}>
              <Text
                color={
                  statusTone === 'success'
                    ? activeTheme.success
                    : statusTone === 'error'
                      ? activeTheme.error
                      : activeTheme.info
                }
                bold
                wrap="truncate-end"
              >
                {statusMessage}
              </Text>
            </Box>
          )}
        </Box>
      </Box>

      {isEditing && (
        <Box marginTop={1} backgroundColor={activeTheme.bg} paddingX={1}>
          <Text color={activeTheme.accent} bold>
            ⌨ Editing — Enter confirm · Ctrl+N newline · Ctrl+U clear · Esc cancel
          </Text>
        </Box>
      )}
    </Box>
  );
};
