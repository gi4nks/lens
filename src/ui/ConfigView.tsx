import React from 'react';
import { Box, Text } from 'ink';
import { useAppStore } from '../store/index.js';
import { THEMES } from './themes.js';
import { ConfigView as SharedConfigView } from '@gi4nks/ink';
import type { AIConfig, ThemeName } from '@gi4nks/ink';

export const ConfigView = () => {
  const store = useAppStore();
  const theme = THEMES[store.theme] || THEMES.dark;

  const aiConfig: AIConfig = {
    provider: (store.provider as AIConfig['provider']) ?? 'Gemini',
    model: store.model,
    apiKey: store.apiKeys[store.provider] ?? '',
    ollamaUrl: store.ollamaUrl,
  };

  const handleSave = (
    _values: Record<string, unknown>,
    newAI?: AIConfig,
    newTheme?: ThemeName,
  ) => {
    const s = useAppStore.getState();
    if (newAI) {
      s.setProvider(newAI.provider);
      s.setModel(newAI.model);
      if (newAI.ollamaUrl) s.setOllamaUrl(newAI.ollamaUrl);
      if (newAI.apiKey?.trim()) s.setApiKey(newAI.provider, newAI.apiKey.trim());
    }
    if (newTheme) s.setTheme(newTheme);
    useAppStore.setState({ view: 'shell', input: '' });
    s.addHistory({
      type: 'system',
      content: `[Config] Saved: ${newAI?.provider ?? store.provider} (${newAI?.model ?? store.model}) · Theme: ${newTheme ?? store.theme}`,
    });
  };

  const handleCancel = () => {
    useAppStore.setState({ view: 'shell', input: '' });
  };

  return (
    <Box flexDirection="column" paddingX={4} paddingY={1}>
      <Box marginBottom={1}>
        <Text dimColor>Navigate with ↑↓ · Press s to save · ESC/q to cancel</Text>
      </Box>
      <SharedConfigView
        title="CONFIGURATION"
        fields={[
          { label: 'History Max', key: 'maxHistory', type: 'number' },
        ]}
        values={{ maxHistory: store.maxHistorySize }}
        aiConfig={aiConfig}
        theme={theme}
        themeName={(store.theme as ThemeName) || 'dark'}
        isActive={store.view === 'config'}
        onSave={handleSave}
        onCancel={handleCancel}
        appName="lens"
      />
    </Box>
  );
};
