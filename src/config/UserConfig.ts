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
  keybindings: Record<string, string>;
}

const CONFIG_PATH = path.join(os.homedir(), '.lens', 'config.yaml');

const DEFAULTS: Readonly<LensConfig> = {
  theme: 'dark',
  editor: 'vim',
  multiLine: false,
  showPrompt: false,
  scrollback: 5000,
  defaultShell: 'zsh',
  keybindings: {},
};

function validateConfig(raw: Record<string, unknown>): Partial<LensConfig> {
  const valid: Partial<LensConfig> = {};
  if (typeof raw.theme === 'string') valid.theme = raw.theme;
  if (typeof raw.editor === 'string') valid.editor = raw.editor;
  if (typeof raw.multiLine === 'boolean') valid.multiLine = raw.multiLine;
  if (typeof raw.showPrompt === 'boolean') valid.showPrompt = raw.showPrompt;
  if (typeof raw.scrollback === 'number') valid.scrollback = raw.scrollback;
  if (typeof raw.defaultShell === 'string') valid.defaultShell = raw.defaultShell;
  if (raw.keybindings && typeof raw.keybindings === 'object' && !Array.isArray(raw.keybindings)) {
    valid.keybindings = raw.keybindings as Record<string, string>;
  }
  return valid;
}

export function loadConfig(): LensConfig {
  try {
    if (!fs.existsSync(CONFIG_PATH)) return { ...DEFAULTS };
    const raw = fs.readFileSync(CONFIG_PATH, 'utf-8');
    const parsed = YAML.parse(raw);
    if (parsed && typeof parsed === 'object') {
      return { ...DEFAULTS, ...validateConfig(parsed as Record<string, unknown>) };
    }
    return { ...DEFAULTS };
  } catch {
    return { ...DEFAULTS };
  }
}

export function saveConfig(partial: Partial<LensConfig>): void {
  try {
    const dir = path.dirname(CONFIG_PATH);
    if (!fs.existsSync(dir)) fs.mkdirSync(dir, { recursive: true });

    let existing: LensConfig;
    try {
      if (fs.existsSync(CONFIG_PATH)) {
        const raw = fs.readFileSync(CONFIG_PATH, 'utf-8');
        const parsed = YAML.parse(raw);
        if (parsed && typeof parsed === 'object') {
          existing = { ...DEFAULTS, ...validateConfig(parsed as Record<string, unknown>) };
        } else {
          console.error(`lens: warning: invalid YAML in ${CONFIG_PATH}, preserving original file`);
          return;
        }
      } else {
        existing = { ...DEFAULTS };
      }
    } catch {
      console.error(`lens: warning: could not parse ${CONFIG_PATH}, preserving original file`);
      return;
    }

    const merged = { ...existing, ...partial };
    fs.writeFileSync(CONFIG_PATH, YAML.stringify(merged));
  } catch {}
}
