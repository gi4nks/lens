import { LensPlugin } from '../PluginSystem.js';
import { aliasManager } from '../../alias/AliasManager.js';

export const aliasPlugin: LensPlugin = {
  name: 'alias',
  version: '1.0.0',
  description: 'Expands user-defined aliases before command execution',

  onCommand(command: string): string | null | undefined {
    const expanded = aliasManager.expand(command);
    return expanded !== command ? expanded : undefined;
  },
};
