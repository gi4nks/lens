import { LensPlugin, CommandSuggestion } from '../PluginSystem.js';

/**
 * plugin-hello: demonstration plugin.
 *
 * - onActivate: logs a welcome message
 * - onSuggest: suggests commands based on what you just ran
 * - onSystemPrompt: adds a friendly reminder to the AI prompt
 */
export const helloPlugin: LensPlugin = {
  name: 'hello',
  version: '1.0.0',
  description: 'Demonstration plugin — says hello and shows how hooks work',

  onActivate() {
    console.log('[hello] Plugin activated! Type any command to see suggestions.');
  },

  onDeactivate() {
    console.log('[hello] Goodbye!');
  },

  onSuggest(ctx): CommandSuggestion[] | undefined {
    const suggestions: CommandSuggestion[] = [];

    if (ctx.exitCode === 0 && ctx.command.startsWith('git ')) {
      suggestions.push({
        cmd: 'git status',
        description: '[hello] Check repository status',
      });
    }

    if (ctx.command.startsWith('npm ')) {
      suggestions.push({
        cmd: 'npm outdated',
        description: '[hello] Check for outdated packages',
      });
    }

    return suggestions.length > 0 ? suggestions : undefined;
  },

  onSystemPrompt(prompt) {
    return `${prompt}\n\n[Plugin: hello] Remember to suggest the simplest solution first.`;
  },
};
