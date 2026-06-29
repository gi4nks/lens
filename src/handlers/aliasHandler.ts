import { aliasManager } from '../alias/AliasManager.js';
import { useAppStore } from '../store/index.js';

export function handleAlias(args: string[]): void {
  const store = useAppStore.getState();
  const subcommand = args[0];

  if (!subcommand || subcommand === 'list') {
    const aliasEntries = aliasManager.list();
    if (aliasEntries.length === 0) {
      store.addHistory({ type: 'system', content: '[Alias] No aliases defined' });
    } else {
      aliasEntries.forEach((a: { name: string; command: string }) => {
        store.addHistory({ type: 'system', content: `  ${a.name} → ${a.command}` });
      });
    }
  } else if (subcommand === 'add' && args.length >= 3) {
    const name = args[1];
    const command = args.slice(2).join(' ');
    aliasManager.add(name, command);
    store.setAliases(aliasManager.list());
    store.addHistory({ type: 'system', content: `[Alias] Added: ${name} → ${command}` });
  } else if (subcommand === 'remove' && args[1]) {
    const removed = aliasManager.remove(args[1]);
    store.setAliases(aliasManager.list());
    store.addHistory({
      type: 'system',
      content: removed ? `[Alias] Removed: ${args[1]}` : `[Alias] Not found: ${args[1]}`,
    });
  } else {
    store.addHistory({ type: 'system', content: '[Alias] Usage: /alias list | /alias add <name> <command> | /alias remove <name>' });
  }
  useAppStore.setState({ input: '' });
}
