import { StateCreator } from 'zustand';
import fs from 'fs';
import path from 'path';
import os from 'os';
import { loadConfig as loadUserConfig, saveConfig as saveUserConfig, type LensConfig } from '../../config/UserConfig.js';
import { normalizeOmlxEndpoint } from '../../ai/Provider.js';

const CONFIG_PATH = path.join(os.homedir(), '.lens.json');

function loadConfig() {
  try {
    if (fs.existsSync(CONFIG_PATH)) {
      return JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf-8'));
    }
  } catch {}
  return { provider: 'Ollama', model: 'qwen3.5:9b-mlx', apiKeys: {}, theme: 'dark', maxHistorySize: 50 };
}

function saveConfig(data: Record<string, unknown>) {
  try {
    const existing = fs.existsSync(CONFIG_PATH) ? JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf-8')) : {};
    fs.writeFileSync(CONFIG_PATH, JSON.stringify({ ...existing, ...data }, null, 2));
  } catch {}
}

const initialConfig = loadConfig();

export interface ConfigSlice {
  provider: string;
  model: string;
  apiKeys: Record<string, string>;
  ollamaUrl: string;
  omlxUrl: string;
  opencodeUrl: string;
  theme: string;
  maxHistorySize: number;
  userConfig: LensConfig;
  setProvider: (provider: string) => void;
  setModel: (model: string) => void;
  setApiKey: (provider: string, key: string) => void;
  setOllamaUrl: (url: string) => void;
  setOmlxUrl: (url: string) => void;
  setOpencodeUrl: (url: string) => void;
  setTheme: (theme: string) => void;
  setMaxHistorySize: (size: number) => void;
  setUserConfig: (partial: Partial<LensConfig>) => void;
}

export const createConfigSlice: StateCreator<ConfigSlice, [], [], ConfigSlice> = (set) => ({
  provider: initialConfig.provider || 'Ollama',
  model: initialConfig.model || 'qwen3.5:9b-mlx',
  apiKeys: initialConfig.apiKeys || {},
  ollamaUrl: initialConfig.ollamaUrl || 'http://127.0.0.1:8000',
  omlxUrl: normalizeOmlxEndpoint(initialConfig.omlxUrl || 'http://parmenide:8000/v1'),
  opencodeUrl: initialConfig.opencodeUrl || 'https://opencode.ai/zen/v1',
  theme: initialConfig.theme || 'dark',
  maxHistorySize: initialConfig.maxHistorySize || 50,
  userConfig: loadUserConfig(),

  setProvider: (provider) => { set({ provider }); saveConfig({ provider }); },
  setModel: (model) => { set({ model }); saveConfig({ model }); },
  setApiKey: (provider, key) => set((state) => {
    const apiKeys = { ...state.apiKeys, [provider]: key, [provider.toLowerCase()]: key };
    saveConfig({ apiKeys });
    return { apiKeys };
  }),
  setOllamaUrl: (ollamaUrl) => { set({ ollamaUrl }); saveConfig({ ollamaUrl }); },
  setOmlxUrl: (omlxUrl) => { set({ omlxUrl }); saveConfig({ omlxUrl }); },
  setOpencodeUrl: (opencodeUrl) => { set({ opencodeUrl }); saveConfig({ opencodeUrl }); },
  setTheme: (theme) => { set({ theme }); saveConfig({ theme }); },
  setMaxHistorySize: (maxHistorySize) => { set({ maxHistorySize }); saveConfig({ maxHistorySize }); },
  setUserConfig: (partial) => set((state) => {
    saveUserConfig(partial);
    return { userConfig: { ...state.userConfig, ...partial } };
  }),
});
