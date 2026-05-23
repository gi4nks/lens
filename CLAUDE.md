# Lens Shell — Technical Reference for AI Agents

This document is a comprehensive technical reference for agents working on the Lens Shell codebase. Read this before making changes.

---

## Overview

Lens Shell is a full-screen TUI terminal assistant built with **React + Ink**. It wraps multiple PTYs (via `@lydell/node-pty`) running the user's shell. Input is classified as either a native shell command, natural language (AI), or internal slash commands.

---

## Architecture: File Map

```
src/
  cli.ts                        Entry point. Renders the Ink app.
  ui/
    App.tsx                     Root component. Manages multiple ShellManager instances (Tabs) and session state.
    GhostPrompt.tsx             Input row with async shell command detection and history-aware hints.
    OutputRenderer.tsx          Command-aware output renderer (ls, git status, git log, default).
    fileColors.ts               Maps filenames/extensions to theme-consistent colors.
    themes.ts                   Theme definitions.
    OutputView.tsx              /output command: SQLite DB browser UI.
    HistoryView.tsx             /history view.
    ConfigView.tsx              /config view.
    SuggestionsView.tsx         NL suggestion picker (multi-step plan UI).
    TasksView.tsx               /tasks view: background task list.
    TaskOutputView.tsx          Full-screen output view for a selected background task.
    AliasView.tsx               /alias TUI: interactive alias manager.
  pty/
    ShellManager.ts             PTY lifecycle, shell init scripts, OSC 7/9001 parsing. Robust ANSI scrubbing.
  tasks/
    BackgroundTaskManager.ts    Background process manager (spawn). Persists logs to ~/.lens/tasks/.
  modules/
    ContextParser.ts            isShellCommand() (async + LRU cache) + getHints() (history-aware).
    CommandRegistry.ts          Pluggable registry for slash commands.
    SemanticSearch.ts           Vector-based cosine similarity utility.
  commands/
    index.ts                    Built-in slash command definitions (/tab, /export, etc.).
  store/
    index.ts                    Zustand store. Supports ShellSessions and batch history updates.
  db/
    LensDB.ts                   SQLite persistence. Supports vector embeddings (BLOB) for commands.
  history/
    HistoryManager.ts           Text-based command history log.
  safety/
    SafetyChecker.ts            Dangerous command detection.
  ai/
    Provider.ts                 AI provider interface (Ollama, Gemini, OpenAI, Anthropic). Supports embeddings.
  alias/
    AliasManager.ts             Alias storage and resolution.
  engine/
    OrchestrationEngine.ts      Parses AI plans with dry-run explanations.
  analyzer/
    ProjectAnalyzer.ts          Project type detection for AI context.
```

---

## PTY & Session Layer

- **Multi-session**: `App.tsx` manages a `Map<string, ShellManager>`, where each key is a Session ID.
- **PTY Injection**: Shells track CWD (OSC 7) and Exit Codes (OSC 9001).
- **ANSI Scrubbing**: Robust regex cleaning of complex escape sequences (CSI, OSC, DCS).

---

## Hybrid Input (`src/modules/ContextParser.ts`)

`ContextParser.isShellCommand(input)` is **asynchronous** with an **LRU cache**:
1. Checks for empty input or slash commands.
2. Checks builtin allowlist and absolute/relative paths.
3. Falls back to async `which` lookup.

`ContextParser.getHints(input, cwd, history)` provides:
- History-aware suggestions for the first token.
- Filesystem completion for subsequent tokens.

---

## Slash Commands (`src/modules/CommandRegistry.ts`)

Commands are modularized and registered in `src/commands/index.ts`.

| Command | Behavior |
|---|---|
| `/gpt <prompt>` | AI query with multi-step plan support. |
| `/fix` | Analyzes last error and suggests a fix. |
| `/tab new/switch/close` | **Manage concurrent shell sessions**. |
| `/history [query]` | History browser or **Semantic Vector Search**. |
| `/export [file]` | Save active session history to Markdown. |
| `/bg <cmd>` | Background execution with persistent disk logs. |
| `/output`, `/tasks`, `/alias` | Dedicated TUI views. |

---

## Local RAG & Semantic Search

Lens implements a local retrieval system:
- **Embeddings**: AI providers generate vector embeddings for every command.
- **Cosine Similarity**: `/history <query>` compares query vector against stored embeddings in `LensDB.ts`.

---

## Performance Optimization

- **Zustand Batching**: `addHistoryBatch` groups output lines to minimize React re-renders.
- **Async Heuristics**: Non-blocking command detection.

---

## 📊 11. Implementation Status (Last Updated: 2026-04-05)

### ✅ Recently Completed (This Session)

1. **Architecture & Performance**
   - **Multi-session (Tabs)**: Concurrent shell instances with independent state.
   - **Async ContextParser**: Non-blocking heuristic with LRU caching.
   - **Performance Batching**: Grouped state updates for history.
2. **AI & Semantic Search**
   - **Local RAG**: Vector search for history using embeddings.
   - **AI Dry-Run Mode**: Detailed explanations for orchestrated plans.
3. **Infrastructure**
   - **Modular Commands**: Registry-based slash command system.
   - **Task Persistence**: Disk-based logging for background processes.
   - **ANSI Robustness**: Improved TUI stability.

### 🚀 Known Active Areas

- Advanced multi-step orchestration refinements.
- Enhanced file system autocomplete.

### ⚠️ Known Gaps / TODOs

- Persist Tab state across application restarts.
- Semantic search over background task logs.
