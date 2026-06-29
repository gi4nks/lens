import { LensPlugin, SuggestionContext } from '../PluginSystem.js';
import { lensDB } from '../../db/LensDB.js';
import { useAppStore } from '../../store/index.js';

export const memoryPlugin: LensPlugin = {
  name: 'memory',
  version: '1.0.0',
  description: 'Remembers past errors and suggests fixes from history',

  onOutput(ctx: SuggestionContext): void {
    if (ctx.exitCode === 0) return;

    lensDB.saveMemory({
      command: ctx.command,
      error_output: ctx.output.slice(0, 2000),
      cwd: ctx.cwd,
    });

    const memoryMatch = lensDB.findMemoryMatch(ctx.command, ctx.output);
    if (memoryMatch && memoryMatch.fix_command) {
      lensDB.bumpMemoryHit(memoryMatch.id);
      useAppStore.getState().addHistory({
        type: 'system',
        content: `[Memory] Hai già avuto questo errore. La soluzione era: ${memoryMatch.fix_command}`,
      });
    }
  },
};
