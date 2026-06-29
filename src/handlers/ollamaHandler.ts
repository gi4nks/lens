import { useAppStore } from '../store/index.js';

export async function handleOllama(args: string[]): Promise<void> {
  const url = args.join(' ');
  const store = useAppStore.getState();
  if (url) {
    store.setOllamaUrl(url);
    store.addHistory({ type: 'system', content: `[Config] Ollama URL changed to: ${url}` });
  } else {
    store.addHistory({ type: 'system', content: `[Config] Current Ollama URL: ${store.ollamaUrl}` });
  }
  useAppStore.setState({ input: '' });
}
