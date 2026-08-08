import { createProvider, resolveProviderEndpoint } from '../ai/Provider.js';
import { useAppStore } from '../store/index.js';

export async function handleModels(): Promise<void> {
  const store = useAppStore.getState();
  store.setIsThinking(true);
  store.addHistory({ type: 'system', content: '[Models] Fetching available models...' });

  try {
    const provider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider] || store.apiKeys[store.provider.toLowerCase()],
      endpoint: resolveProviderEndpoint(store.provider, store),
    });
    const models = await provider.listModels();
    if (models.length > 0) {
      store.addHistory({ type: 'system', content: `[Models] ${models.length} available from ${store.provider}:` });
      for (const m of models.slice(0, 20)) {
        store.addHistory({ type: 'system', content: `  ${m.id}` });
      }
      if (models.length > 20) {
        store.addHistory({ type: 'system', content: `  ... and ${models.length - 20} more` });
      }
      store.addHistory({ type: 'system', content: `[Models] Use /model <name> to switch` });
    } else {
      store.addHistory({ type: 'system', content: '[Models] No models found or provider unreachable' });
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] Failed to list models: ${err instanceof Error ? err.message : String(err)}` });
  }

  store.setIsThinking(false);
  useAppStore.setState({ input: '' });
}
