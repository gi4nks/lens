#!/usr/bin/env node

import React from 'react';
import { render } from 'ink';
import { Command } from 'commander';
import { App } from './ui/App.js';
import { ErrorBoundary } from './ui/ErrorBoundary.js';
import { startDaemon, stopDaemon, isDaemonRunning } from './daemon/DaemonServer.js';
import { askDaemon } from './daemon/AskClient.js';
const T0 = process.hrtime.bigint();

const program = new Command();

program
  .name('lens')
  .description('Lens - AI Augmented Shell Wrapper')
  .version('1.0.0');

// ── Daemon command ──────────────────────────────────────────────────────────
program
  .command('daemon')
  .description('Start the lens daemon (background AI service)')
  .option('--stop', 'Stop the running daemon')
  .action(async (options?: { stop?: boolean }) => {
    if (options?.stop) {
      if (stopDaemon()) {
        console.log('lens daemon stopped.');
      } else {
        console.log('No running daemon found.');
      }
      process.exit(0);
    }

    if (isDaemonRunning()) {
      console.error('lens daemon is already running.');
      process.exit(1);
    }

    const stop = startDaemon();
    process.on('SIGTERM', () => { stop(); process.exit(0); });
    process.on('SIGINT', () => { stop(); process.exit(0); });
    console.error('lens daemon started. Use "lens ask <query>" to query it.');
    console.error('Stop with: lens daemon --stop');
  });

// ── Ask command ─────────────────────────────────────────────────────────────
program
  .command('ask [query...]')
  .description('Send a query to the running lens daemon')
  .option('--goal', 'Run the query as a harness goal (SPEC-106)')
  .action(async (queryParts?: string[], options?: { goal?: boolean }) => {
    const query = queryParts?.join(' ') || '';
    if (!query.trim()) {
      console.error('Usage: lens ask <your question>');
      process.exit(1);
    }
    await askDaemon(query, { goal: options?.goal });
    process.exit(0);
  });

// ── Default: launch TUI ─────────────────────────────────────────────────────
program
  .option('--benchmark', 'Measure cold start time and exit')
  .allowUnknownOption();

program.action((options?: { benchmark?: boolean }) => {
  const isBench = !!options?.benchmark;

  if (!isBench) {
    process.stdout.write('\x1b[?1049h');
  }

  const T1 = process.hrtime.bigint();
  const { waitUntilExit } = render(
    React.createElement(
      ErrorBoundary,
      null,
      React.createElement(App as React.FC<{ benchmark?: boolean }>, { benchmark: isBench }),
    ),
    {
      ...(isBench ? { stdout: process.stderr } : {}),
      onRender: () => {
        if (isBench) {
          const T2 = process.hrtime.bigint();
          const importMs = Number(T1 - T0) / 1_000_000;
          const renderMs = Number(T2 - T1) / 1_000_000;
          const totalMs = Number(T2 - T0) / 1_000_000;
          console.error(JSON.stringify({ importMs, renderMs, totalMs }));
          setTimeout(() => process.exit(0), 1000);
        }
      },
    }
  );

  waitUntilExit().then(() => {
    if (!isBench) {
      process.stdout.write('\x1b[?1049l');
    }
    process.exit(0);
  });
});

program.parse(process.argv);
