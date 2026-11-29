import React from 'react';
import { Box, Text } from 'ink';
import type { RenderGroup } from './OutputRenderer.js';
import type { Theme } from './themes.js';

const ANSWER_BACKGROUND = '#252525';
const SYSTEM_BACKGROUND = '#1b2430';
const WARNING_BACKGROUND = '#2b2418';
const ERROR_BACKGROUND = '#2d1b1e';

function formatTime(timestamp: number): string {
  const date = new Date(timestamp);
  return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}:${String(date.getSeconds()).padStart(2, '0')}`;
}

function renderSystemLine(line: string, index: number, theme: Theme): React.ReactNode {
  const errorMatch = line.match(/^(\[Error\]|⛔)\s*(.*)$/);
  if (errorMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.error} bold>{errorMatch[1]} </Text>
        <Text color={theme.fg}>{errorMatch[2]}</Text>
      </Text>
    );
  }

  const warnMatch = line.match(/^(\[(?:Safety|Approval)\]|⚠)\s*(.*)$/);
  if (warnMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.warning} bold>{warnMatch[1]} </Text>
        <Text color={theme.fg}>{warnMatch[2]}</Text>
      </Text>
    );
  }

  const toolCallMatch = line.match(/^(⌕\s+[^:]+:)(\s*.*)$/);
  if (toolCallMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.info} bold>{toolCallMatch[1]}</Text>
        <Text color={theme.dim}>{toolCallMatch[2]}</Text>
      </Text>
    );
  }

  const toolResultMatch = line.match(/^(↳\s+[^\s·]+)(\s+·\s+)(.*)$/);
  if (toolResultMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.success} bold>{toolResultMatch[1]}</Text>
        <Text color={theme.dim}>{toolResultMatch[2]}</Text>
        <Text color={theme.fg}>{toolResultMatch[3]}</Text>
      </Text>
    );
  }

  const tagMatch = line.match(/^(\[[A-Za-z0-9_-]+\])\s*(.*)$/);
  if (tagMatch) {
    const rest = tagMatch[2] ?? '';
    const isHeader = rest.endsWith(':');
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.primary} bold>{tagMatch[1]} </Text>
        <Text color={isHeader ? theme.accent : theme.fg} bold={isHeader}>{rest}</Text>
      </Text>
    );
  }

  const slashRowMatch = line.match(/^(\s+\/[a-zA-Z0-9_-]+)(\s+)(.+)$/);
  if (slashRowMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.info} bold>{slashRowMatch[1]}</Text>
        <Text>{slashRowMatch[2]}</Text>
        <Text color={theme.fg}>{slashRowMatch[3]}</Text>
      </Text>
    );
  }

  const kvRowMatch = line.match(/^(\s+[A-Za-z0-9_.-]+:)(\s+)(.+)$/);
  if (kvRowMatch) {
    return (
      <Text key={index} wrap="wrap">
        <Text color={theme.secondary} bold>{kvRowMatch[1]}</Text>
        <Text>{kvRowMatch[2]}</Text>
        <Text color={theme.fg}>{kvRowMatch[3]}</Text>
      </Text>
    );
  }

  return (
    <Text key={index} color={theme.fg} wrap="wrap">
      {line}
    </Text>
  );
}

export function HistoryMessage({ group, theme, timestamp }: { group: RenderGroup; theme: Theme; timestamp?: number }) {
  const content = group.lines.join('\n');

  if (group.type === 'system' && content.startsWith('✦ ')) {
    return (
      <Text wrap="wrap">
        {timestamp !== undefined && <Text color={theme.dim}>{formatTime(timestamp)} </Text>}
        <Text color={theme.primary} bold>{`✦ ${content.slice(2)}`}</Text>
      </Text>
    );
  }

  if (group.type === 'ai') {
    return (
      <Box width="100%" paddingX={1} backgroundColor={ANSWER_BACKGROUND}>
        <Text wrap="wrap">
          <Text color={theme.success} bold>↳ </Text>
          <Text color={theme.fg}>{content}</Text>
        </Text>
      </Box>
    );
  }

  if (group.type === 'system' && content.startsWith('[Approval] ') && content.includes('\n')) {
    const lines = content.split('\n');
    return (
      <Box width="100%" flexDirection="column" paddingX={1} backgroundColor={WARNING_BACKGROUND}>
        {lines.map((line, i) => {
          if (i === 0) {
            return <Text key={i} color={theme.warning} bold wrap="wrap">{line}</Text>;
          }
          if (line.startsWith('Type y to proceed')) {
            return <Text key={i} color={theme.accent} bold wrap="wrap">{line}</Text>;
          }
          if (line.startsWith('--- ') || line.startsWith('+++ ')) {
            return <Text key={i} color={theme.dim} wrap="wrap">{line}</Text>;
          }
          if (line.startsWith('@@ ')) {
            return <Text key={i} color={theme.info} wrap="wrap">{line}</Text>;
          }
          if (line.startsWith('+')) {
            return <Text key={i} color={theme.success} wrap="wrap">{line}</Text>;
          }
          if (line.startsWith('-')) {
            return <Text key={i} color={theme.error} wrap="wrap">{line}</Text>;
          }
          return <Text key={i} color={theme.fg} wrap="wrap">{line}</Text>;
        })}
      </Box>
    );
  }

  const trimmed = content.trimStart();
  const isError = trimmed.startsWith('[Error]') || trimmed.startsWith('⛔');
  const isWarning = trimmed.startsWith('[Safety]') || trimmed.startsWith('[Approval]') || trimmed.startsWith('⚠');
  const bgColor = isError ? ERROR_BACKGROUND : isWarning ? WARNING_BACKGROUND : SYSTEM_BACKGROUND;
  const lines = content.split('\n');

  return (
    <Box width="100%" flexDirection="column" paddingX={1} backgroundColor={bgColor}>
      {lines.map((line, i) => renderSystemLine(line, i, theme))}
    </Box>
  );
}
