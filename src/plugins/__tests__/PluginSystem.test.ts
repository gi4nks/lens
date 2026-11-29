import { describe, it, expect, vi, beforeEach } from 'vitest';
import { PluginRegistry, LensPlugin, SuggestionContext } from '../PluginSystem.js';

function makePlugin(overrides: Partial<LensPlugin> = {}): LensPlugin {
  return {
    name: 'test',
    version: '1.0.0',
    ...overrides,
  };
}

describe('PluginRegistry', () => {
  let registry: PluginRegistry;

  beforeEach(() => {
    registry = new PluginRegistry();
    vi.spyOn(console, 'log').mockImplementation(() => {});
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.clearAllMocks();
  });

  describe('register', () => {
    it('registers a plugin', () => {
      const plugin = makePlugin();
      registry.register(plugin);
      expect(registry.getPlugin('test')).toBe(plugin);
      expect(console.log).toHaveBeenCalledWith('[Plugin] Registered: test v1.0.0');
    });

    it('calls onActivate when registering', () => {
      const onActivate = vi.fn();
      registry.register(makePlugin({ onActivate }));
      expect(onActivate).toHaveBeenCalledOnce();
    });

    it('skips duplicate registration', () => {
      registry.register(makePlugin());
      registry.register(makePlugin());
      expect(console.warn).toHaveBeenCalledWith('[Plugin] "test" already registered, skipping');
    });

    it('does not register a plugin whose activation hook throws', () => {
      registry.register(makePlugin({ onActivate: () => { throw new Error('bad activation'); } }));
      expect(registry.getPlugin('test')).toBeUndefined();
      expect(console.warn).toHaveBeenCalledWith('[Plugin] Failed to activate "test": bad activation');
    });
  });

  describe('unregister', () => {
    it('removes a plugin and calls onDeactivate', () => {
      const onDeactivate = vi.fn();
      registry.register(makePlugin({ onDeactivate }));
      const ok = registry.unregister('test');
      expect(ok).toBe(true);
      expect(onDeactivate).toHaveBeenCalledOnce();
      expect(registry.getPlugin('test')).toBeUndefined();
    });

    it('returns false for unknown plugin', () => {
      expect(registry.unregister('nonexistent')).toBe(false);
    });
  });

  describe('listPlugins', () => {
    it('returns all registered plugins', () => {
      registry.register(makePlugin({ name: 'a' }));
      registry.register(makePlugin({ name: 'b' }));
      expect(registry.listPlugins()).toHaveLength(2);
    });
  });

  describe('dispatchCommand', () => {
    it('passes command through unchanged when no plugins have onCommand', () => {
      const result = registry.dispatchCommand('ls -la');
      expect(result).toBe('ls -la');
    });

    it('chains onCommand hooks in registration order', () => {
      const p1 = makePlugin({ name: 'p1', onCommand: (cmd: string) => cmd + ' | head' });
      const p2 = makePlugin({ name: 'p2', onCommand: (cmd: string) => 'time ' + cmd });
      registry.register(p1);
      registry.register(p2);
      expect(registry.dispatchCommand('ls')).toBe('time ls | head');
    });

    it('returns null when a plugin blocks with null', () => {
      registry.register(makePlugin({
        name: 'blocker',
        onCommand: () => null,
      }));
      expect(registry.dispatchCommand('rm -rf /')).toBeNull();
    });

    it('stops chain on null blocking', () => {
      const downstream = vi.fn(() => 'modified');
      registry.register(makePlugin({ name: 'blocker', onCommand: () => null }));
      registry.register(makePlugin({ name: 'downstream', onCommand: downstream }));
      registry.dispatchCommand('danger');
      expect(downstream).not.toHaveBeenCalled();
    });

    it('preserves previous result when plugin returns undefined', () => {
      registry.register(makePlugin({ name: 'passthrough', onCommand: () => undefined }));
      expect(registry.dispatchCommand('ls')).toBe('ls');
    });

    it('skips plugins without onCommand', () => {
      registry.register(makePlugin({ name: 'noop' }));
      expect(registry.dispatchCommand('ls')).toBe('ls');
    });

    it('ignores and disables a failing hook while continuing the chain', () => {
      const downstream = vi.fn((cmd: string) => `checked ${cmd}`);
      registry.register(makePlugin({ name: 'broken', onCommand: () => { throw new Error('broken command hook'); } }));
      registry.register(makePlugin({ name: 'downstream', onCommand: downstream }));

      expect(registry.dispatchCommand('deploy')).toBe('checked deploy');
      expect(registry.dispatchCommand('deploy')).toBe('checked deploy');
      expect(downstream).toHaveBeenCalledTimes(2);
      expect(console.warn).toHaveBeenCalledTimes(1);
    });

    it('fails closed when the safety command hook throws', () => {
      registry.register(makePlugin({ name: 'safety', onCommand: () => { throw new Error('policy unavailable'); } }));
      expect(registry.dispatchCommand('rm -rf /tmp/data')).toBeNull();
    });
  });

  describe('dispatchOutput', () => {
    it('calls onOutput on all plugins', () => {
      const a = vi.fn();
      const b = vi.fn();
      registry.register(makePlugin({ name: 'a', onOutput: a }));
      registry.register(makePlugin({ name: 'b', onOutput: b }));
      const ctx: SuggestionContext = { command: 'ls', exitCode: 0, output: '', cwd: '/', history: [] };
      registry.dispatchOutput(ctx);
      expect(a).toHaveBeenCalledWith(ctx);
      expect(b).toHaveBeenCalledWith(ctx);
    });

    it('handles plugins without onOutput', () => {
      registry.register(makePlugin({ name: 'noop' }));
      expect(() => registry.dispatchOutput({} as SuggestionContext)).not.toThrow();
    });

    it('isolates a broken output hook and still runs remaining hooks', () => {
      const healthy = vi.fn();
      registry.register(makePlugin({ name: 'broken', onOutput: () => { throw new Error('bad output'); } }));
      registry.register(makePlugin({ name: 'healthy', onOutput: healthy }));
      const ctx: SuggestionContext = { command: 'npm test', exitCode: 0, output: '', cwd: '/', history: [] };

      expect(() => registry.dispatchOutput(ctx)).not.toThrow();
      registry.dispatchOutput(ctx);
      expect(healthy).toHaveBeenCalledTimes(2);
      expect(console.warn).toHaveBeenCalledTimes(1);
    });
  });

  describe('dispatchSuggest', () => {
    it('collects suggestions from all plugins', () => {
      registry.register(makePlugin({
        name: 'a',
        onSuggest: () => [{ cmd: 'git add', description: 'Stage files' }],
      }));
      registry.register(makePlugin({
        name: 'b',
        onSuggest: () => [{ cmd: 'git commit', description: 'Commit' }],
      }));
      const suggestions = registry.dispatchSuggest({} as SuggestionContext);
      expect(suggestions).toHaveLength(2);
    });

    it('returns empty array when no plugins suggest', () => {
      registry.register(makePlugin({ name: 'noop' }));
      expect(registry.dispatchSuggest({} as SuggestionContext)).toEqual([]);
    });

    it('ignores a throwing suggestion hook and collects later suggestions', () => {
      registry.register(makePlugin({ name: 'broken', onSuggest: () => { throw new Error('bad suggestion'); } }));
      registry.register(makePlugin({ name: 'healthy', onSuggest: () => [{ cmd: 'git status', description: 'Status' }] }));

      expect(registry.dispatchSuggest({} as SuggestionContext)).toEqual([
        { cmd: 'git status', description: 'Status' },
      ]);
    });
  });

  describe('dispatchSystemPrompt', () => {
    it('chains prompt modifications', () => {
      registry.register(makePlugin({
        name: 'addContext',
        onSystemPrompt: (p: string) => p + '\nContext: project is Node.js',
      }));
      registry.register(makePlugin({
        name: 'addRole',
        onSystemPrompt: (p: string) => 'You are a shell expert.\n' + p,
      }));
      const result = registry.dispatchSystemPrompt('Base prompt');
      expect(result).toBe('You are a shell expert.\nBase prompt\nContext: project is Node.js');
    });
  });
});
