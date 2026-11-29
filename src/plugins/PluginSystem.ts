import fs from 'fs';
import path from 'path';
import os from 'os';
import { HistoryEntry } from '../store/index.js';

/**
 * Context passed to suggestion hooks.
 */
export interface SuggestionContext {
  command: string;
  exitCode: number;
  output: string;
  cwd: string;
  history: HistoryEntry[];
}

/**
 * A suggestion returned by a plugin's onSuggest hook.
 */
export interface CommandSuggestion {
  cmd: string;
  description: string;
}

/**
 * Lens plugin interface.
 *
 * A plugin is a plain object with lifecycle hooks.
 * All hooks are optional — a plugin only needs to implement what it uses.
 */
export interface LensPlugin {
  name: string;
  version: string;
  description?: string;
  /** Path the plugin was loaded from (set automatically for external plugins). */
  _path?: string;

  /**
   * Called once when the plugin is registered.
   */
  onActivate?: () => void;

  /**
   * Called once when the plugin is unregistered.
   */
  onDeactivate?: () => void;

  /**
   * Pre-exec hook. Receives the raw command before execution.
   * Return a modified command, null to skip execution, or undefined to passthrough.
   */
  onCommand?: (command: string) => string | null | undefined;

  /**
   * Post-exec hook. Called after each command completes (shell commands only).
   */
  onOutput?: (ctx: SuggestionContext) => void;

  /**
   * Suggestion hook. Called after each command.
   * Return an array of suggestions or undefined.
   */
  onSuggest?: (ctx: SuggestionContext) => CommandSuggestion[] | undefined;

  /**
   * AI system prompt injection. Receives the current system prompt and can return
   * a modified version with additional context.
   */
  onSystemPrompt?: (prompt: string) => string;
}

/**
 * Plugin registry — singleton that manages plugin registration and hook dispatch.
 */
export class PluginRegistry {
  private plugins: Map<string, LensPlugin> = new Map();
  private disabledHooks = new Set<string>();

  private invoke<T>(plugin: LensPlugin, hook: keyof LensPlugin, fallback: T, callback: () => T): T {
    const hookId = `${plugin.name}.${String(hook)}`;
    if (this.disabledHooks.has(hookId)) return fallback;
    try {
      return callback();
    } catch (error) {
      this.disabledHooks.add(hookId);
      console.warn(`[Plugin] Disabled ${String(hook)} hook for "${plugin.name}" after error: ${error instanceof Error ? error.message : String(error)}`);
      return fallback;
    }
  }

  register(plugin: LensPlugin): void {
    if (this.plugins.has(plugin.name)) {
      console.warn(`[Plugin] "${plugin.name}" already registered, skipping`);
      return;
    }
    this.plugins.set(plugin.name, plugin);
    try {
      plugin.onActivate?.();
    } catch (error) {
      this.plugins.delete(plugin.name);
      console.warn(`[Plugin] Failed to activate "${plugin.name}": ${error instanceof Error ? error.message : String(error)}`);
      return;
    }
    console.log(`[Plugin] Registered: ${plugin.name} v${plugin.version}`);
  }

  unregister(name: string): boolean {
    const plugin = this.plugins.get(name);
    if (!plugin) return false;
    try {
      plugin.onDeactivate?.();
    } catch (error) {
      console.warn(`[Plugin] Deactivation failed for "${plugin.name}": ${error instanceof Error ? error.message : String(error)}`);
    }
    this.plugins.delete(name);
    for (const hook of ['onActivate', 'onDeactivate', 'onCommand', 'onOutput', 'onSuggest', 'onSystemPrompt']) {
      this.disabledHooks.delete(`${name}.${hook}`);
    }
    console.log(`[Plugin] Unregistered: ${name}`);
    return true;
  }

  getPlugin(name: string): LensPlugin | undefined {
    return this.plugins.get(name);
  }

  listPlugins(): LensPlugin[] {
    return Array.from(this.plugins.values());
  }

  // ── Hook dispatchers ─────────────────────────────────────────────────────

  dispatchCommand(command: string): string | null | undefined {
    let result: string | null | undefined = command;
    for (const plugin of this.plugins.values()) {
      if (!plugin.onCommand) continue;
      // If the safety gate itself fails, fail closed instead of executing the command.
      const fallback = plugin.name === 'safety' ? null : undefined;
      const pluginResult = this.invoke(plugin, 'onCommand', fallback, () => plugin.onCommand!(result ?? command));
      if (pluginResult === null) {
        console.log(`[Plugin] "${plugin.name}" blocked command: ${command}`);
        return null;
      }
      if (pluginResult !== undefined) {
        result = pluginResult;
      }
    }
    return result;
  }

  dispatchOutput(ctx: SuggestionContext): void {
    for (const plugin of this.plugins.values()) {
      if (plugin.onOutput) this.invoke(plugin, 'onOutput', undefined, () => plugin.onOutput!(ctx));
    }
  }

  dispatchSuggest(ctx: SuggestionContext): CommandSuggestion[] {
    const all: CommandSuggestion[] = [];
    for (const plugin of this.plugins.values()) {
      const suggestions = plugin.onSuggest
        ? this.invoke(plugin, 'onSuggest', undefined, () => plugin.onSuggest!(ctx))
        : undefined;
      if (suggestions) all.push(...suggestions);
    }
    return all;
  }

  dispatchSystemPrompt(prompt: string): string {
    let result = prompt;
    for (const plugin of this.plugins.values()) {
      if (plugin.onSystemPrompt) {
        result = this.invoke(plugin, 'onSystemPrompt', result, () => plugin.onSystemPrompt!(result));
      }
    }
    return result;
  }
}

export const pluginRegistry = new PluginRegistry();

const PLUGINS_DIR = path.join(os.homedir(), '.lens', 'plugins');

/**
 * Load all plugins from ~/.lens/plugins/ directory.
 * Scans for .js files, dynamically imports each, and registers them.
 * Silently skips files that don't export a valid LensPlugin.
 */
export async function loadPluginsFromDisk(): Promise<void> {
  try {
    fs.mkdirSync(PLUGINS_DIR, { recursive: true });
  } catch { return; }

  let files: string[];
  try {
    files = fs.readdirSync(PLUGINS_DIR).filter(f => f.endsWith('.js'));
  } catch { return; }

  for (const file of files) {
    const filePath = path.join(PLUGINS_DIR, file);
    try {
      const mod = await import(/* @vite-ignore */ filePath);
      const plugin: LensPlugin = mod.default || mod;
      if (!plugin.name || !plugin.version) {
        console.warn(`[Plugin] Skipping ${file}: missing name or version`);
        continue;
      }
      plugin._path = filePath;
      pluginRegistry.register(plugin);
    } catch (err: unknown) {
      console.warn(`[Plugin] Failed to load ${file}: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
}
