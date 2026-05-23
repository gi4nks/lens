# Lens Plugin System

Lens supports a lightweight plugin system for extending its behaviour.
This document covers the API, hook reference, and example plugins.

## Table of Contents

- [Architecture Overview](#architecture-overview)
- [Writing a Plugin](#writing-a-plugin)
- [Hook Reference](#hook-reference)
- [Example: Simple Plugin](#example-simple-plugin)
- [Example: Plugin with Hooks](#example-plugin-with-hooks)
- [Built-in Plugins](#built-in-plugins)
- [FAQ](#faq)

---

## Architecture Overview

```
┌─────────────────────────────┐
│      PluginRegistry          │  singleton — manages all plugins
│  register()  unregister()    │
│  dispatchCommand()           │
│  dispatchOutput()            │
│  dispatchSuggest()           │
│  dispatchSystemPrompt()      │
└──────────┬──────────────────┘
           │ dispatches to all registered plugins
     ┌─────┴─────┐
     │  Plugin A  │  LensPlugin { name, version, hooks }
     │  Plugin B  │
     │  Plugin C  │
     └───────────┘
```

Plugins are registered at startup (in `useShellEvents.ts` bootstrap effect)
or dynamically via `/plugin load <path>` (future).

Each plugin is a plain JavaScript object conforming to `LensPlugin`.
All hooks are optional.

---

## Writing a Plugin

### Minimal Plugin

```typescript
import { LensPlugin } from '../plugins/PluginSystem.js';

export const myPlugin: LensPlugin = {
  name: 'my-plugin',
  version: '1.0.0',
  description: 'Does something useful',
};
```

### Full Plugin

```typescript
import { LensPlugin, SuggestionContext } from '../plugins/PluginSystem.js';

export const myPlugin: LensPlugin = {
  name: 'my-plugin',
  version: '1.0.0',
  description: 'Full example with all hooks',

  onActivate() {
    console.log('[my-plugin] Activated');
  },

  onDeactivate() {
    console.log('[my-plugin] Deactivated');
  },

  onCommand(command: string) {
    // Modify or block commands before execution
    if (command.includes('rm -rf /')) return null; // block
    return command.replace('--force', '-f'); // modify
  },

  onOutput(ctx: SuggestionContext) {
    // React to completed commands
    if (ctx.exitCode !== 0) {
      console.log(`[my-plugin] Command failed: ${ctx.command}`);
    }
  },

  onSuggest(ctx: SuggestionContext) {
    // Return command suggestions shown in the history
    if (ctx.command.startsWith('git add')) {
      return [{ cmd: 'git commit', description: '[my-plugin] Stage → commit' }];
    }
  },

  onSystemPrompt(prompt: string) {
    // Inject context into AI system prompts
    return `${prompt}\n\nAdditional context from my-plugin.`;
  },
};
```

---

## Hook Reference

### `onActivate(): void`

Called once when the plugin is registered. Use for setup, timers, or initialisation.

### `onDeactivate(): void`

Called on unregistration. Cleanup resources (event listeners, timers, file handles).

### `onCommand(command: string): string | null | undefined`

Fires **before** every shell command execution, after alias expansion.

| Return value | Behaviour |
|---|---|
| `string` | Replace the original command |
| `null` | Block execution entirely |
| `undefined` | Passthrough (no change) |

### `onOutput(ctx: SuggestionContext): void`

Fires **after** every shell command completes. Useful for logging, notifications,
or side effects.

**`SuggestionContext`** fields:

| Field | Type | Description |
|---|---|---|
| `command` | `string` | The executed command |
| `exitCode` | `number` | Exit code (0 = success) |
| `output` | `string` | Last 2000 chars of stdout+stderr |
| `cwd` | `string` | Working directory at execution time |
| `history` | `HistoryEntry[]` | Recent session history |

### `onSuggest(ctx: SuggestionContext): CommandSuggestion[] | undefined`

Fires after every command. Return suggestions to show in the history feed.

**`CommandSuggestion`**:

```typescript
{ cmd: string; description: string }
```

### `onSystemPrompt(prompt: string): string`

Fires when building AI system prompts (`/gpt`, NL auto-translation).
Return the modified prompt with additional context.

---

## Example: Simple Plugin

**`src/plugins/examples/hello.ts`** — built-in example.

```typescript
export const helloPlugin: LensPlugin = {
  name: 'hello',
  version: '1.0.0',
  description: 'Demonstration plugin',

  onActivate() {
    console.log('[hello] Plugin activated!');
  },

  onSuggest(ctx) {
    if (ctx.command.startsWith('git ')) {
      return [{ cmd: 'git status', description: '[hello] Check repo status' }];
    }
    if (ctx.command.startsWith('npm ')) {
      return [{ cmd: 'npm outdated', description: '[hello] Check outdated packages' }];
    }
  },

  onSystemPrompt(prompt) {
    return `${prompt}\n\n[Plugin: hello] Remember to suggest the simplest solution first.`;
  },
};
```

---

## Example: Plugin with Hooks

**`src/plugins/examples/git-status.ts`** — built-in, useful for daily use.

Detects when you're in a git repo with uncommitted changes and:

- Logs a warning via `onOutput` when the repo is dirty
- Suggests next git actions via `onSuggest` (add → commit → push → log)

```typescript
export const gitStatusPlugin: LensPlugin = {
  name: 'git-status',
  version: '1.0.0',
  description: 'Git repo awareness',

  onOutput(ctx) {
    // Uses git status --porcelain to check for dirty files
    // Logs: "[git-status] main: 3 uncommitted change(s)"
  },

  onSuggest(ctx) {
    // git add  → suggest git commit
    // git commit (success) → suggest git push
    // git push (success) → suggest git log --oneline -5
  },
};
```

To use: register in bootstrap (already done for built-in examples).

---

## Built-in Plugins

| Plugin | Description | Enabled by default |
|---|---|---|
| `hello` | Demo plugin — shows basic hooks | ✅ |
| `git-status` | Git repo awareness — dirty state warnings, next-step suggestions | ✅ |
| (your plugin here) | — | — |

Built-in plugins are registered in `src/hooks/useShellEvents.ts`:

```typescript
pluginRegistry.register(helloPlugin);
pluginRegistry.register(gitStatusPlugin);
```

To disable a built-in plugin, comment out its registration line.

---

## Plugin Tips

1. **Keep `onCommand` fast** — it blocks command execution. No network calls.
2. **Use `onOutput` for side effects** — logging, file writes, notifications.
3. **Use `onSuggest` for intelligence** — analyse context and return suggestions.
4. **Use `onSystemPrompt` sparingly** — too much injected context degrades AI quality.
5. **Test your plugin** by running commands and checking the history output.
6. **Name collisions** — plugin names must be unique within the registry.

---

## FAQ

**Q: Can I load plugins from disk without modifying the code?**
A: Not yet. Dynamic plugin loading (`/plugin load <path>`, `~/.lens/plugins/`)
is planned but not implemented. Currently, plugins are registered at build time.

**Q: Can I unload a plugin at runtime?**
A: Yes, via `pluginRegistry.unregister('plugin-name')`. A `/plugin` command
to manage plugins from the UI is planned.

**Q: Does a plugin affect performance?**
A: Each hook is called synchronously. Keep `onCommand` lightweight.
`onOutput` and `onSuggest` are called after command execution (not on the
critical path), so they won't slow down the shell.

**Q: Can plugins have their own dependencies?**
A: Yes — import any npm module or Node built-in. The plugin is bundled with
tsup at build time.
