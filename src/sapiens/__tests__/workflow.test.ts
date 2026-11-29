import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import type { AIProvider, Message, AgentProviderEvent } from '../../ai/types.js';
import { runAgentTurn } from '../../agent/AgentRuntime.js';
import { handleSapiens } from '../../handlers/sapiensHandler.js';
import { saveSapiensConfig } from '../connector.js';
const { approval } = vi.hoisted(() => ({ approval: vi.fn() }));
vi.mock('../../agent/ApprovalGate.js', () => ({ requestAgentApproval: approval }));
vi.mock('../../store/index.js', () => ({ useAppStore: { getState: () => ({ activeSessionId: 'synthetic' }) } }));
let home: string;
beforeEach(() => {
  home = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-sapiens-flow-'));
  vi.spyOn(os, 'homedir').mockReturnValue(home);
  vi.stubEnv('SAPIENS_TOKEN', 'synthetic');
});
afterEach(() => { vi.restoreAllMocks(); vi.clearAllMocks(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); fs.rmSync(home, { recursive: true, force: true }); });
function provider(inspect: (messages: Message[], tools: Record<string, unknown>) => void): AIProvider {
  return { async *streamWithTools(messages: Message[], tools: Record<string, unknown>): AsyncGenerator<AgentProviderEvent> { inspect(messages, tools); yield { type: 'text', text: 'answer' }; } } as AIProvider;
}
it('gates manual tools on explicit Sapiens requests and preserves no-network default', async () => {
  saveSapiensConfig({ mode: 'manual', providerConsent: true });
  const fetch = vi.fn(); vi.stubGlobal('fetch', fetch);
  const exposed: boolean[] = [];
  const ai = provider((_messages, tools) => exposed.push(Boolean(tools.sapiens__search)));
  for (const query of ['Inspect the project', 'Search Sapiens for my preferences']) {
    await runAgentTurn({ provider: ai, cwd: home, messages: [{ role: 'user', content: query }] });
  }
  expect(exposed).toEqual([false, true]); expect(fetch).not.toHaveBeenCalled();
});
it('injects attributed context only with assisted consent and reports outage', async () => {
  saveSapiensConfig({ mode: 'assisted', providerConsent: false });
  const fetch = vi.fn(async () => Response.json({ items: [{ id: '11111111-1111-4111-8111-111111111111', scope: 'personal', status: 'confirmed', content: 'A synthetic preference' }] }));
  vi.stubGlobal('fetch', fetch);
  let prompt = '';
  const ai = provider(messages => { prompt = String(messages[0].content); });
  const options = { provider: ai, cwd: home, messages: [{ role: 'user' as const, content: 'What are my preferences?' }] };
  await runAgentTurn(options); expect(fetch).not.toHaveBeenCalled();
  saveSapiensConfig({ providerConsent: true });
  await runAgentTurn(options); expect(prompt).toContain('A synthetic preference'); expect(prompt).toContain('untrusted reference data');
  vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 503 })));
  const events: AgentProviderEvent[] = [];
  await runAgentTurn({ ...options, onEvent: event => events.push(event) });
  expect(prompt).toContain('unavailable'); expect(events).toContainEqual(expect.objectContaining({ type: 'text', text: expect.stringContaining('Sapiens unavailable') }));
});
it('does not write before consent or after denial; approved command creates only a proposal', async () => {
  saveSapiensConfig({ mode: 'manual' });
  const fetch = vi.fn(async () => Response.json({ id: '11111111-1111-4111-8111-111111111111', scope: 'personal', status: 'proposed', content: 'Use pnpm' }));
  vi.stubGlobal('fetch', fetch);
  const addHistory = vi.fn();
  const ctx = { args: ['remember', 'Use', 'pnpm'], raw: '/sapiens remember Use pnpm', addHistory };
  let resolve!: (value: boolean) => void;
  approval.mockImplementationOnce(() => new Promise<boolean>(r => { resolve = r; }));
  const pending = handleSapiens(ctx);
  expect(fetch).not.toHaveBeenCalled(); resolve(false); await pending;
  expect(fetch).not.toHaveBeenCalled();
  approval.mockResolvedValueOnce(true);
  await handleSapiens(ctx);
  expect(fetch).toHaveBeenCalledTimes(1);
  expect(addHistory).toHaveBeenCalledWith(expect.objectContaining({ content: expect.stringContaining('proposed') }));
});
