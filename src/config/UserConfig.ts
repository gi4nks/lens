import fs from 'fs';
import path from 'path';
import os from 'os';
import YAML from 'yaml';

export interface LensConfig {
  theme: string;
  editor: string;
  multiLine: boolean;
  showPrompt: boolean;
  scrollback: number;
  defaultShell: string;
}

const CONFIG_PATH = path.join(os.homedir(), '.lens', 'config.yaml');

const DEFAULTS: LensConfig = {
  theme: 'dark',
  editor: 'vim',
  multiLine: false,
  showPrompt: true,
  scrollback: 5000,
  defaultShell: 'zsh',
};

export function loadConfig(): LensConfig {
  try {
    if (!fs.existsSync(CONFIG_PATH)) return { ...DEFAULTS };
    const raw = fs.readFileSync(CONFIG_PATH, 'utf-8');
    return { ...DEFAULTS, ...YAML.parse(raw) };
  } catch {
    return { ...DEFAULTS };
  }
}

export function saveConfig(partial: Partial<LensConfig>): void {
  try {
    const dir = path.dirname(CONFIG_PATH);
    if (!fs.existsSync(dir)) fs.mkdirSync(dir, { recursive: true });
    const existing = loadConfig();
    const merged = { ...existing, ...partial };
    fs.writeFileSync(CONFIG_PATH, YAML.stringify(merged));
  } catch {}
}
