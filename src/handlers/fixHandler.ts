import { historyManager } from '../history/HistoryManager.js';
import { createProvider } from '../ai/Provider.js';
import { useAppStore } from '../store/index.js';

export async function handleFix(): Promise<void> {
  const store = useAppStore.getState();
  const records = historyManager.readLastN(20);
  const failed = records.reverse().find((r) => r.exitCode !== undefined && r.exitCode !== 0);

  if (!failed) {
    store.addHistory({ type: 'system', content: '[Fix] No failed command found in recent history' });
    return;
  }

  const failedCmd = failed.executedCommand || failed.userInput;
  const fixPrompt = `The command failed: "${failedCmd}"\nExit code: ${failed.exitCode}\n\nBriefly explain why it might have failed and suggest a solution.`;

  store.addCommandHistory('/fix');
  store.setIsThinking(true);
  store.addHistory({ type: 'ai', content: '' });

  try {
    const activeProvider = createProvider(store.provider, {
      model: store.model,
      apiKey: store.apiKeys[store.provider],
      endpoint: store.provider.toLowerCase() === 'ollama' ? `${store.ollamaUrl}/api/chat` : undefined,
    });
    const stream = activeProvider.streamChat([{ role: 'user', content: fixPrompt }]);

    let full = '';
    for await (const chunk of stream) {
      full += chunk;
      store.addHistory({ type: 'ai', content: chunk, append: true });
    }

    historyManager.append({
      userInput: `/fix: ${failedCmd}`,
      mode: 'ai',
      modelResponse: full,
    });
  } catch (err: unknown) {
    store.addHistory({ type: 'system', content: `[Error] ${err instanceof Error ? err.message : String(err)}` });
  }
  store.setIsThinking(false);
}
