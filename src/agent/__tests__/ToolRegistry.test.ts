import { describe, expect, it } from 'vitest';
import { z } from 'zod';
import { AgentToolRegistry, type AgentTool } from '../ToolRegistry.js';

const testTool: AgentTool<{ value: string }, { value: string }> = {
  id: 'test.echo', version: 1, description: 'Test echo',
  inputSchema: z.object({ value: z.string() }).strict(),
  outputSchema: z.object({ value: z.string() }).strict(),
  effect: 'read-only', approval: 'never', limits: { timeoutMs: 1000, maxOutputBytes: 100 },
  async execute(input) { return input; },
};

describe('AgentToolRegistry', () => {
  it('registers namespaced tools and rejects collisions or invalid contracts', () => {
    const registry = new AgentToolRegistry().register(testTool);
    expect(registry.list().map(item => item.id)).toEqual(['test.echo']);
    expect(() => registry.register(testTool)).toThrow(/Duplicate/);
    expect(() => registry.register({ ...testTool, id: 'bad', version: 1 } as unknown as AgentTool)).toThrow(/Invalid agent tool ID/);
  });

  it('validates tool input and output schemas at execution', async () => {
    const bound = new AgentToolRegistry().register(testTool).toAiSdkTools({ cwd: process.cwd() })['test__echo'] as unknown as { execute: (...args: unknown[]) => Promise<unknown> };
    await expect(bound.execute({ value: 42 }, {})).rejects.toThrow();
    await expect(bound.execute({ value: 'ok' }, {})).resolves.toEqual({ toolId: 'test.echo', version: 1, data: { value: 'ok' } });
  });

  it('enforces output bounds and cancellation', async () => {
    const tooLarge = { ...testTool, async execute() { return { value: 'x'.repeat(200) }; } } as AgentTool;
    const largeBound = new AgentToolRegistry().register(tooLarge).toAiSdkTools({ cwd: process.cwd() })['test__echo'] as unknown as { execute: (...args: unknown[]) => Promise<unknown> };
    await expect(largeBound.execute({ value: 'ignored' }, {})).rejects.toThrow(/output limit/);
    const controller = new AbortController(); controller.abort();
    const cancelled = new AgentToolRegistry().register(testTool).toAiSdkTools({ cwd: process.cwd(), signal: controller.signal })['test__echo'] as unknown as { execute: (...args: unknown[]) => Promise<unknown> };
    await expect(cancelled.execute({ value: 'x' }, {})).rejects.toThrow(/cancelled/);
  });

  it('reuses the result of an identical call instead of repeating its effect', async () => {
    let executions = 0;
    const once = { ...testTool, async execute(input: { value: string }) { executions++; return input; } };
    const session = new AgentToolRegistry().register(once).createExecutionSession({ cwd: process.cwd() });
    const first = await session.execute('test.echo', { value: 'same' });
    const second = await session.execute('test.echo', { value: 'same' });
    expect(second).toEqual(first);
    expect(executions).toBe(1);
  });

  it('enables and disables registered tools without changing the runtime', async () => {
    const registry = new AgentToolRegistry().register(testTool).disable('test.echo');
    expect(registry.toAiSdkTools({ cwd: process.cwd() })).not.toHaveProperty('test__echo');
    await expect(registry.createExecutionSession({ cwd: process.cwd() }).execute('test.echo', { value: 'x' })).rejects.toThrow(/disabled/);
    registry.enable('test.echo');
    expect(registry.toAiSdkTools({ cwd: process.cwd() })).toHaveProperty('test__echo');
    expect(() => registry.disable('unknown.echo')).toThrow(/Unknown/);
  });

  it('applies versioned manifests as an allowlist without granting new capabilities', () => {
    const registry = new AgentToolRegistry().register(testTool);
    registry.applyManifest({ manifestVersion: 1, tools: [{ id: 'test.echo', version: 1, enabled: true }] });
    expect(registry.toAiSdkTools({ cwd: process.cwd() })).toHaveProperty('test__echo');
    expect(() => registry.applyManifest({ manifestVersion: 1, tools: [{ id: 'test.echo', version: 2, enabled: true }] })).toThrow(/version mismatch/);
    expect(() => registry.applyManifest({ manifestVersion: 1, tools: [{ id: 'external.exec', version: 1, enabled: true }] })).toThrow(/unknown agent tool/);
  });

  it('fails closed for tools that require policy or interactive approval', () => {
    const writeTool = { ...testTool, id: 'fs.write_file', effect: 'workspace-write' as const, approval: 'always' as const } as unknown as AgentTool;
    expect(() => new AgentToolRegistry().register(writeTool).toAiSdkTools({ cwd: process.cwd() })).toThrow(/cannot expose tools requiring policy or approval/);
  });
});
