import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type MemoryRecord, SapiensClient, loadSapiensConfig, saveSapiensConfig } from '../connector.js';
import { AgentToolRegistry } from '../../agent/ToolRegistry.js';
import { registerSapiensTools } from '../tools.js';

const id = '11111111-1111-4111-8111-111111111111';
let home: string;
const record: MemoryRecord = { id, scope: 'personal', content: 'Use pnpm for this project', status: 'proposed' };
beforeEach(() => {
  home = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-sapiens-'));
  vi.spyOn(os, 'homedir').mockReturnValue(home);
  vi.stubEnv('SAPIENS_TOKEN', 'synthetic-only');
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.unstubAllEnvs(); fs.rmSync(home, { recursive: true, force: true }); });
function setup() { saveSapiensConfig({ mode: 'manual' }); }
function mockApi() {
  let memory: typeof record | null = null;
  const fetch = vi.fn(async (url: string, options: RequestInit) => {
    expect((options.headers as Record<string, string>).Authorization).toBe('Bearer synthetic-only');
    const body = options.body ? JSON.parse(options.body as string) : undefined;
    if (url.endsWith('/v1/memories')) {
      expect(body.source.type).toBe('user_input');
      expect(body.source.client).toBeUndefined();
      memory = { ...record, content: body.content };
      return Response.json(memory);
    }
    if (url.endsWith('/v1/context')) {
      expect(body.scope).toBe('personal'); expect(body.limit).toBe(5);
      return Response.json({ items: memory?.status === 'confirmed' ? [memory] : [] });
    }
    if (url.endsWith('/confirm')) { memory!.status = 'confirmed'; return Response.json(memory); }
    if (url.endsWith(`/v1/memories/${id}`)) return Response.json(memory);
    return new Response(null, { status: 404 });
  });
  vi.stubGlobal('fetch', fetch);
  return fetch;
}
describe('optional Sapiens connector', () => {
  it('defaults off, sends no request, and stores no token in private configuration', async () => {
    const fetch = mockApi();
    expect(loadSapiensConfig().mode).toBe('off');
    await expect(new SapiensClient().search('project')).rejects.toThrow('disabled');
    expect(fetch).not.toHaveBeenCalled();
    setup();
    const file = path.join(home, '.lens/sapiens.json');
    expect(fs.readFileSync(file, 'utf8')).not.toContain('synthetic-only');
    expect(fs.statSync(file).mode & 0o777).toBe(0o600);
  });
  it('runs propose → exclusion → confirm → inclusion against the API contract', async () => {
    setup(); mockApi(); const client = new SapiensClient();
    const proposed = await client.propose(record.content);
    expect(proposed.status).toBe('proposed');
    expect((await client.search('pnpm')).items).toEqual([]);
    await client.transition(id, 'confirm', proposed);
    expect((await client.search('pnpm')).items[0]?.content).toBe(record.content);
  });
  it('rejects credentials, redirects, forbidden scopes and changed proposals', async () => {
    setup(); const client = new SapiensClient();
    await expect(client.propose('password=private')).rejects.toThrow('credentials');
    vi.stubGlobal('fetch', vi.fn(async (_url, options) => {
      expect(options.redirect).toBe('error');
      return Response.json({ ...record, scope: 'other' });
    }));
    await expect(client.get(id)).rejects.toThrow('scope');
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ ...record, content: 'Changed proposal' })));
    await expect(client.transition(id, 'confirm', record)).rejects.toThrow('changed');
  });
  it('fails visibly on auth, malformed and oversized responses without retries', async () => {
    setup(); const client = new SapiensClient();
    const fetch = vi.fn(async () => new Response(null, { status: 403 })); vi.stubGlobal('fetch', fetch);
    await expect(client.search('query')).rejects.toThrow('403'); expect(fetch).toHaveBeenCalledTimes(1);
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ items: [{ nonsense: true }] })));
    await expect(client.search('query')).rejects.toThrow();
    vi.stubGlobal('fetch', vi.fn(async () => new Response('x'.repeat(140000))));
    await expect(client.search('query')).rejects.toThrow('invalid response');
  });
  it('cancels active requests on disable and rejects stale configuration', async () => {
    setup(); const client = new SapiensClient();
    vi.stubGlobal('fetch', vi.fn((_url, options) => new Promise((_resolve, reject) => {
      options.signal.addEventListener('abort', () => reject(new Error('aborted')));
    })));
    const pending = client.search('query');
    saveSapiensConfig({ mode: 'off' });
    await expect(pending).rejects.toThrow('cancelled');
    await expect(client.search('query')).rejects.toThrow('disabled');
  });
  it('preserves document citations, rejects other scopes and handles missing tokens', async () => {
    setup(); const client = new SapiensClient();
    const hit = { scope: 'personal', chunkId: id, documentId: id, documentTitle: 'Guide', ordinal: 0, textContent: 'Deploy safely', locator: { line: 4 } };
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ items: [hit] })));
    expect(await client.documents('deploy')).toEqual({ items: [hit] });
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ items: [{ ...hit, scope: 'other' }] })));
    await expect(client.documents('deploy')).rejects.toThrow('scope');
    vi.stubEnv('SAPIENS_TOKEN', '');
    await expect(client.search('query')).rejects.toThrow('not configured');
  });
  it('requires provider consent and only registers read tools', () => {
    setup(); const registry = new AgentToolRegistry(); registerSapiensTools(registry);
    expect(registry.list()).toEqual([]);
    saveSapiensConfig({ providerConsent: true }); registerSapiensTools(registry);
    expect(registry.list().map(tool => tool.id)).toEqual(['sapiens.search', 'sapiens.documents']);
    expect(registry.list().every(tool => tool.effect === 'read-only')).toBe(true);
  });
});
