import { createProvider } from '../ai/Provider.js';
import { lensDB } from '../db/LensDB.js';
import { rankByCosine } from '../modules/SemanticSearch.js';
import { useAppStore } from '../store/index.js';
import { redactHistoryText } from '../history/redaction.js';

export async function handleHistory(query: string): Promise<void> {
  const store = useAppStore.getState();
  if (!query) return;
  const safeQuery = redactHistoryText(query);

  store.addCommandHistory(`/history ${safeQuery}`);
  store.setIsThinking(true);
  store.addHistory({ type: 'system', content: `[History] Searching semantically for: "${safeQuery}"...` });

  try {
    const provider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider],
      endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
    });

    const queryVector = await provider.embed(safeQuery);
    if (queryVector.length === 0) {
      throw new Error('Could not generate embedding for query');
    }

    const records = lensDB.withEmbeddings(1000);

    const best = rankByCosine(queryVector, records)[0];

    if (best && best.score > 0.6) {
      useAppStore.setState({ input: best.record.command });
      store.addHistory({ type: 'system', content: `[History] Best match (${Math.round(best.score * 100)}% similarity): ${best.record.command}. Press Enter to execute.` });
    } else {
      store.addHistory({ type: 'system', content: '[History] No semantic match found in recent history' });
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] Semantic search failed: ${err instanceof Error ? err.message : String(err)}` });
  }

  store.setIsThinking(false);
}
