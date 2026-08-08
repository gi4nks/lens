/**
 * TaskTracker — heuristic-based task inference for cross-command context.
 *
 * Detects task boundaries using simple rules:
 * - git checkout/switch → new task (branch change)
 * - cd to different project → new task
 * - Idle > 5 min → new task
 * - git commit, deploy, build success → end current task
 */

import { execSync } from 'child_process';
import fs from 'fs';
import path from 'path';

export interface TaskContext {
  label: string;
  gitBranch: string | null;
  commands: string[];
  startTime: number;
  isActive: boolean;
}

const IDLE_THRESHOLD_MS = 5 * 60 * 1000; // 5 min

function getGitBranch(dir: string): string | null {
  try {
    const out = execSync('git rev-parse --abbrev-ref HEAD 2>/dev/null', {
      cwd: dir,
      encoding: 'utf-8',
      timeout: 3000,
    }).trim();
    return out || null;
  } catch {
    return null;
  }
}

function getProjectName(dir: string): string | null {
  // Check for common project markers
  const markers = ['package.json', 'go.mod', 'Cargo.toml', 'pom.xml', 'Gemfile', 'setup.py', 'Makefile', '.git'];
  let current = dir;
  for (let i = 0; i < 5; i++) {
    for (const marker of markers) {
      if (fs.existsSync(path.join(current, marker))) {
        return path.basename(current);
      }
    }
    const parent = path.dirname(current);
    if (parent === current) break;
    current = parent;
  }
  return path.basename(dir);
}

const TASK_END_PATTERNS = [
  /^git\s+commit\b/,
  /^git\s+push\b/,
  /^git\s+merge\b/,
  /^npm\s+run\s+build\b/,
  /^cargo\s+build\b/,
  /^go\s+build\b/,
  /^docker\s+push\b/,
  /^kubectl\s+apply\b/,
  /^terraform\s+apply\b/,
  /^make\s+(deploy|release|publish)\b/,
  /^serverless\s+deploy\b/,
];

const NEW_TASK_PATTERNS = [
  /^git\s+(checkout|switch|restore)\b/,
  /^npm\s+(init|create)\b/,
  /^npx\s+create-/,
];

export class TaskTracker {
  private currentTask: TaskContext | null = null;
  private lastCommandTime: number = Date.now();
  private lastCwd: string = '';
  private lastProject: string | null = null;

  /**
   * Process a command and return updated task context.
   * `goalActive` (SPEC-105): while a harness goal is active, task-end patterns
   * (git commit/push, builds…) do NOT deactivate the task — goal presence wins.
   */
  processCommand(command: string, cwd: string, _exitCode: number, goalActive = false): TaskContext | null {
    const now = Date.now();
    const idleTime = now - this.lastCommandTime;
    this.lastCommandTime = now;

    // Detect project
    const project = getProjectName(cwd);
    const projectChanged = project && this.lastProject && project !== this.lastProject;

    // Detect git branch
    const branch = getGitBranch(cwd);

    // Check for new task triggers
    const isNewTask =
      idleTime > IDLE_THRESHOLD_MS ||                     // idle timeout
      projectChanged ||                                     // different project
      NEW_TASK_PATTERNS.some(p => p.test(command)) ||      // explicit new-task commands
      !this.currentTask;                                    // first command ever

    // Check for task end triggers
    const isEndTask = TASK_END_PATTERNS.some(p => p.test(command));

    if (isNewTask || (isEndTask && this.currentTask && !goalActive)) {
      // Start new task. Task-end patterns (commit/push/build…) close the current
      // task by starting the next one — UNLESS a harness goal is active
      // (SPEC-105: goal presence wins, the loop may issue end-pattern commands).
      const label = this.inferTaskLabel(command, branch, project);
      this.currentTask = {
        label,
        gitBranch: branch,
        commands: [command],
        startTime: now,
        isActive: true,
      };
    } else if (this.currentTask) {
      // Continue current task
      this.currentTask.commands.push(command);
      if (branch && branch !== this.currentTask.gitBranch) {
        this.currentTask.gitBranch = branch;
      }
    }

    this.lastCwd = cwd;
    this.lastProject = project;

    return this.currentTask;
  }

  /** Get current task context string for AI prompt injection */
  getTaskContextString(): string {
    if (!this.currentTask || this.currentTask.commands.length === 0) return '';

    const parts: string[] = [];
    parts.push(`Current task: ${this.currentTask.label}`);
    if (this.currentTask.gitBranch) {
      parts.push(`Git branch: ${this.currentTask.gitBranch}`);
    }
    const cmdCount = this.currentTask.commands.length;
    parts.push(`Commands executed in this task: ${cmdCount}`);
    if (cmdCount <= 10) {
      parts.push(`Recent commands:\n${this.currentTask.commands.slice(-5).join('\n')}`);
    }
    parts.push(`Task active: ${this.currentTask.isActive ? 'yes' : 'no (recently completed)'}`);

    return parts.join('\n');
  }

  private inferTaskLabel(command: string, branch: string | null, project: string | null): string {
    if (branch && branch !== 'main' && branch !== 'master') {
      return `Work on branch ${branch}${project ? ` (${project})` : ''}`;
    }
    if (command.startsWith('git checkout') || command.startsWith('git switch')) {
      return `Reviewing/exploring${project ? ` in ${project}` : ''}`;
    }
    if (command.startsWith('npm init') || command.startsWith('npx create')) {
      return `Scaffolding new project${project ? `: ${project}` : ''}`;
    }
    return `Working${project ? ` on ${project}` : ''}`;
  }
}

export const taskTracker = new TaskTracker();
