import { LensPlugin, CommandSuggestion, SuggestionContext } from '../PluginSystem.js';
import { getProactiveSuggestion } from '../../db/LensDB.js';

export const proactiveSuggestionsPlugin: LensPlugin = {
  name: 'proactive-suggestions',
  version: '1.0.0',
  description: 'Suggests next commands based on what you just ran',

  onSuggest(ctx: SuggestionContext): CommandSuggestion[] | undefined {
    const suggestion = getProactiveSuggestion(ctx.command, ctx.exitCode);
    if (suggestion) {
      return [{
        cmd: suggestion.suggest,
        description: suggestion.description,
      }];
    }
    return undefined;
  },
};
