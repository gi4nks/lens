import React, { useMemo } from 'react';
import { Text } from 'ink';
import { AppHeader, THEMES } from '@gi4nks/ink';
import { Environment } from '../modules/Environment.js';
import { useAppStore } from '../store/index.js';
import packageJson from '../../package.json' with { type: 'json' };

export const Header = () => {
  const rawCwd = useAppStore((state) => state.cwd);
  const cwd = rawCwd.replace(process.env.HOME || '', '~');
  const modules = useMemo(() => Environment.getContextModules(), [rawCwd]);
  const currentThemeName = useAppStore((state) => state.theme);
  const theme = THEMES[currentThemeName] || THEMES.dark;
  const version = packageJson.version;

  const rightContent = (
    <>
      {modules.map((m, idx) => (
        <Text key={idx}>
          <Text color={m.color}>{m.symbol} </Text>
          <Text dimColor>{m.text}<Text>{'  '}</Text></Text>
        </Text>
      ))}
    </>
  );

  return (
    <AppHeader
      appName="lens"
      version={version}
      theme={theme}
      cwd={cwd}
      rightContent={rightContent}
    />
  );
};
