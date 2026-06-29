import { createProvider } from '../ai/Provider.js';
import { lensDB } from '../db/LensDB.js';
import { cosineSimilarity } from '../modules/SemanticSearch.js';
import { useAppStore } from '../store/index.js';

export async function handleHistory(query: string): Promise<void> {
  const store = useAppStore.getState();
  if (!query) return;

  store.addCommandHistory(`/history ${query}`);
  store.setIsThinking(true);
  store.addHistory({ type: 'system', content: `[History] Searching semantically for: "${query}"...` });

  try {
    const provider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider],
      endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
    });

    const queryVector = await provider.embed(query);
    if (queryVector.length === 0) {
      throw new Error('Could not generate embedding for query');
    }

    const records = lensDB.withEmbeddings(1000);

    let bestMatch: string | null = null;
    let highestScore = -1;

    for (const record of records) {
      if (!record.embedding) continue;
      const recordVector = new Float32Array(record.embedding.buffer, record.embedding.byteOffset, record.embedding.byteLength / 4);
      const score = cosineSimilarity(queryVector, recordVector);
      if (score > highestScore) {
        highestScore = score;
        bestMatch = record.command;
      }
    }

    if (bestMatch && highestScore > 0.6) {
      useAppStore.setState({ input: bestMatch });
      store.addHistory({ type: 'system', content: `[History] Best match (${Math.round(highestScore * 100)}% similarity): ${bestMatch}. Press Enter to execute.` });
    } else {
      store.addHistory({ type: 'system', content: '[History] No semantic match found in recent history' });
    }
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] Semantic search failed: ${err instanceof Error ? err.message : String(err)}` });
  }

  store.setIsThinking(false);
}
