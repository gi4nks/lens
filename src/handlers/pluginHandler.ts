import { pluginRegistry, LensPlugin } from '../plugins/PluginSystem.js';
import { useAppStore } from '../store/index.js';

export async function handlePlugin(args: string[]): Promise<void> {
  const store = useAppStore.getState();
  const sub = args[0];
  if (sub === 'list') {
    const plugins = pluginRegistry.listPlugins();
    if (plugins.length === 0) {
      store.addHistory({ type: 'system', content: '[Plugin] No plugins loaded' });
    } else {
      store.addHistory({ type: 'system', content: `[Plugin] ${plugins.length} plugin(s) loaded:` });
      for (const p of plugins) {
        store.addHistory({ type: 'system', content: `  ${p.name} v${p.version} — ${p.description || 'no description'}` });
      }
    }
  } else if (sub === 'load' && args[1]) {
    const pluginPath = args.slice(1).join(' ');
    try {
      const mod = await import(/* @vite-ignore */ pluginPath);
      const plugin: LensPlugin = mod.default || mod;
      if (!plugin.name || !plugin.version) {
        store.addHistory({ type: 'system', content: `[Plugin] Invalid plugin: must export name and version` });
      } else {
        plugin._path = pluginPath;
        pluginRegistry.register(plugin);
        store.addHistory({ type: 'system', content: `[Plugin] Loaded: ${plugin.name} v${plugin.version}` });
      }
    } catch (err: unknown) {
      store.addHistory({ type: 'system', content: `[Plugin] Failed to load: ${err instanceof Error ? err.message : String(err)}` });
    }
  } else if (sub === 'unload' && args[1]) {
    const ok = pluginRegistry.unregister(args[1]);
    store.addHistory({ type: 'system', content: ok ? `[Plugin] Unloaded: ${args[1]}` : `[Plugin] Not found: ${args[1]}` });
  } else {
    store.addHistory({ type: 'system', content: '[Plugin] Usage: /plugin list | /plugin load <path> | /plugin unload <name>' });
  }
  useAppStore.setState({ input: '' });
}
