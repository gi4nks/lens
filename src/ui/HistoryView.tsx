import React, { useState, useMemo, useEffect, useRef } from 'react';
import { Box, Text, useInput } from 'ink';
import { useAppStore } from '../store/index.js';
import { lensDB } from '../db/LensDB.js';
import { fuzzyMatch } from '../modules/fuzzyMatch.js';
import { THEMES } from './themes.js';

const MAX_VISIBLE = 15;

export const HistoryView = () => {
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;

  const [query, setQuery] = useState('');
  const [cursor, setCursor] = useState(0);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Load all commands once (capped at 5000)
  const allCommands = useMemo(() => lensDB.allCommands(5000), []);

  // Fuzzy-filter + sort results
  const results = useMemo(() => {
    if (!query.trim()) {
      return allCommands.slice(0, MAX_VISIBLE);
    }
    const scored: { record: typeof allCommands[0]; score: number }[] = [];
    for (const cmd of allCommands) {
      const score = fuzzyMatch(query, cmd.command);
      if (score !== null) {
        scored.push({ record: cmd, score });
      }
    }
    scored.sort((a, b) => b.score - a.score);
    return scored.slice(0, MAX_VISIBLE).map(s => s.record);
  }, [query, allCommands]);

  // Selected record for preview
  const selectedRecord = useMemo(() => {
    if (selectedId !== null) return lensDB.byId(selectedId);
    if (results.length === 0) return null;
    return lensDB.byId(results[cursor].id);
  }, [selectedId, results, cursor]);

  // Reset cursor when results change
  useEffect(() => {
    setCursor(0);
    setSelectedId(null);
  }, [query]);

  const close = () => useAppStore.setState({ view: 'shell' });

  const insert = (cmd: string) => {
    useAppStore.setState({ input: cmd, view: 'shell' });
  };

  useInput((char, key) => {
    if (key.escape) {
      close();
      return;
    }

    if (key.return && results.length > 0) {
      insert(results[cursor].command);
      return;
    }

    if (key.upArrow) {
      setCursor((c) => Math.max(0, c - 1));
      setSelectedId(null);
      return;
    }

    if (key.downArrow) {
      setCursor((c) => Math.min(results.length - 1, c + 1));
      setSelectedId(null);
      return;
    }

    if (key.tab && results.length > 0) {
      // Cycle through results with tab
      setCursor((c) => (c + 1) % results.length);
      setSelectedId(null);
      return;
    }

    if (key.delete || key.backspace) {
      setQuery((q) => q.slice(0, -1));
      return;
    }

    if (char && !key.ctrl && !key.meta) {
      setQuery((q) => q + char);
    }
  });

  return (
    <Box flexDirection="column" padding={1} height="100%">
      {/* Search bar */}
      <Box marginBottom={1}>
        <Text bold color={theme.primary}>
          {'> '}
        </Text>
        <Text>{query || '(type to fuzzy-search history)'}</Text>
        <Text dimColor>
          {'  '}
          {results.length > 0
            ? `${cursor + 1}/${results.length}`
            : 'no results'}
        </Text>
      </Box>

      {/* Results list */}
      <Box flexDirection="column" flexGrow={1} overflowY="hidden">
        {results.map((cmd, i) => (
          <Box key={cmd.id}>
            <Text
              bold={i === cursor}
              color={i === cursor ? theme.primary : theme.fg}
              backgroundColor={i === cursor ? theme.highlight : undefined}
            >
              {i === cursor ? '❯ ' : '  '}
              {cmd.command}
              {' '}
            </Text>
            {cmd.exit_code !== 0 && (
              <Text color={theme.error} bold>!</Text>
            )}
          </Box>
        ))}
      </Box>

      {/* Preview pane */}
      {selectedRecord && selectedRecord.output && (
        <Box
          flexDirection="column"
          borderStyle="round"
          borderColor={theme.dim}
          paddingX={1}
          paddingY={0}
          marginTop={1}
          height={6}
          overflowY="hidden"
        >
          <Text dimColor wrap="wrap">
            {selectedRecord.output.slice(0, 400)}
          </Text>
        </Box>
      )}

      {/* Footer hints */}
      <Box marginTop={1}>
        <Text dimColor>
          ↑↓ navigate · Enter insert · Tab cycle · ESC close · type to filter
        </Text>
      </Box>
    </Box>
  );
};
