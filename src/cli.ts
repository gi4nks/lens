#!/usr/bin/env node

import React from 'react';
import { render } from 'ink';
import { Command } from 'commander';
import { App } from './ui/App.js';
import { ErrorBoundary } from './ui/ErrorBoundary.js';
import { startDaemon, stopDaemon, isDaemonRunning } from './daemon/DaemonServer.js';
import { askDaemon } from './daemon/AskClient.js';
import { goalRunStore } from './daemon/GoalRunStore.js';
import { agentRunStore } from './daemon/AgentRunStore.js';
import packageJson from '../package.json' with { type: 'json' };
const T0 = process.hrtime.bigint();

const program = new Command();

program
  .name('lens')
  .description('Lens - AI Augmented Shell Wrapper')
  .version(packageJson.version);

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
    process.on('SIGTERM', () => { stop(); setTimeout(() => process.exit(0), 1100); });
    process.on('SIGINT', () => { stop(); setTimeout(() => process.exit(0), 1100); });
    console.error('lens daemon started. Use "lens ask <query>" to query it.');
    console.error('Stop with: lens daemon --stop');
  });

// ── Ask command ─────────────────────────────────────────────────────────────
program
  .command('ask [query...]')
  .description('Send a query to the running lens daemon')
  .option('--goal', 'Run the query as a harness goal (SPEC-106)')
  .option('--resume <executionId>', 'Resume a paused daemon goal with the query text as your response')
  .option('--resume-agent <executionId>', 'Resume an interrupted conversational ask while its daemon is still running')
  .option('--turns <count>', 'Additional model/tool turns when resuming (default: 5, max: 20)', (value: string) => Number(value))
  .action(async (queryParts?: string[], options?: { goal?: boolean; resume?: string; resumeAgent?: string; turns?: number }) => {
    const query = queryParts?.join(' ') || '';
    if (!query.trim() || (options?.goal && (options.resume || options.resumeAgent)) || (options?.resume && options.resumeAgent) || (options?.turns !== undefined && !options.resume)) {
      console.error('Usage: lens ask <question> | lens ask --goal <goal> | lens ask --resume <executionId> <response> [--turns 1..20] | lens ask --resume-agent <executionId> <response>');
      process.exit(1);
    }
    if (options?.turns !== undefined && (!Number.isInteger(options.turns) || options.turns < 1 || options.turns > 20)) {
      console.error('--turns must be an integer from 1 to 20');
      process.exit(1);
    }
    await askDaemon(query, {
      goal: options?.goal,
      cwd: process.cwd(),
      ...(options?.resume ? { resume: { executionId: options.resume, additionalTurns: options.turns } } : {}),
      ...(options?.resumeAgent ? { resumeAgent: options.resumeAgent } : {}),
    });
    process.exit(0);
  });

program
  .command('goals [executionId]')
  .description('List recent goal runs or inspect one run by ID')
  .action((executionId?: string) => {
    goalRunStore.recoverInterrupted('tui');
    goalRunStore.recoverInterrupted('daemon');
    const runs = executionId
      ? [goalRunStore.get(executionId)].filter((run) => run !== null)
      : goalRunStore.list(20);
    if (runs.length === 0) {
      console.log(executionId ? `No goal run found: ${executionId}` : 'No saved goal runs.');
      process.exitCode = executionId ? 1 : 0;
      return;
    }
    for (const run of runs) {
      console.log(`${run.status.toUpperCase()}  ${run.executionId}`);
      console.log(`  Goal: ${run.query}`);
      console.log(`  CWD:  ${run.cwd}`);
      console.log(`  Updated: ${run.updatedAt}`);
      if (run.progress) console.log(`  Progress: ${run.progress.status} (${run.progress.score.toFixed(2)})`);
      if (run.lastTool) console.log(`  Last tool: ${run.lastTool}`);
      if (run.exitCode !== undefined) console.log(`  Exit code: ${run.exitCode}`);
      if (run.satisfiedGoals?.length) console.log(`  Satisfied: ${run.satisfiedGoals.join(', ')}`);
      if (run.reason) console.log(`  Reason: ${run.reason}`);
      if (run.lastOutput !== undefined) console.log(`  Output: ${run.lastOutput.slice(0, 500)}`);
      if (run.policyTraces?.length) {
        const violations = run.policyTraces.flatMap(t => t.validation?.violations.map(v => `${v.path}: ${v.message}`) ?? []);
        console.log(`  Policy traces: ${run.policyTraces.length}${violations.length ? ` (${violations.join('; ')})` : ''}`);
      }
      if (run.events?.length) {
        console.log(`  Events: ${run.events.length} (${run.events.map(e => e.type).join(' -> ')})`);
      }
    }
  });

program
  .command('agent-runs [executionId]')
  .description('List recent conversational agent runs or inspect one run')
  .action((executionId?: string) => {
    const runs = executionId ? [agentRunStore.get(executionId)].filter(run => run !== null) : agentRunStore.list(20);
    if (runs.length === 0) {
      console.log(executionId ? `No agent run found: ${executionId}` : 'No saved agent runs.');
      process.exitCode = executionId ? 1 : 0;
      return;
    }
    for (const run of runs) {
      console.log(`${run.status.toUpperCase()}  ${run.executionId}`);
      console.log(`  Query: ${run.query}`);
      console.log(`  CWD:   ${run.cwd}`);
      console.log(`  Model: ${run.provider} / ${run.model}`);
      console.log(`  Events: ${run.events.length}${run.events.length ? ` (${run.events.map(event => `${event.type}${event.tool ? `:${event.tool}` : ''}`).join(' -> ')})` : ''}`);
      if (run.reason) console.log(`  Reason: ${run.reason}`);
    }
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
      exitOnCtrlC: false,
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
