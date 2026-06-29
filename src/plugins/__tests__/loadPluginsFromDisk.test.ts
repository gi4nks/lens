import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import fs from 'fs';
import path from 'path';
import os from 'os';

const testDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-test-'));
const pluginsDir = path.join(testDir, '.lens', 'plugins');

vi.mock('os', async (importOriginal) => {
  const actual = await importOriginal<typeof import('os')>();
  return { ...actual, homedir: () => testDir };
});

describe('loadPluginsFromDisk', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    fs.mkdirSync(pluginsDir, { recursive: true });
  });

  afterEach(() => {
    fs.rmSync(testDir, { recursive: true, force: true });
  });

  it('skips plugins missing name or version', async () => {
    fs.writeFileSync(path.join(pluginsDir, 'invalid.js'), 'export default { version: "1.0.0" };');
    const { loadPluginsFromDisk, pluginRegistry } = await import('../PluginSystem.js');
    const spy = vi.spyOn(pluginRegistry, 'register');
    await loadPluginsFromDisk();
    expect(spy).not.toHaveBeenCalled();
  });

  it('handles missing directory gracefully', async () => {
    fs.rmSync(pluginsDir, { recursive: true, force: true });
    const { loadPluginsFromDisk } = await import('../PluginSystem.js');
    await expect(loadPluginsFromDisk()).resolves.toBeUndefined();
  });

  it('handles empty directory', async () => {
    const { loadPluginsFromDisk, pluginRegistry } = await import('../PluginSystem.js');
    const spy = vi.spyOn(pluginRegistry, 'register');
    await loadPluginsFromDisk();
    expect(spy).not.toHaveBeenCalled();
  });
});
