import fs from 'node:fs';
import { createHash } from 'node:crypto';
import os from 'node:os';
import path from 'node:path';
import { z } from 'zod';
import { redactHistoryText as redactSensitiveText } from '../history/redaction.js';

export const configSchema = z.object({
  mode: z.enum(['off', 'manual', 'assisted']).default('off'),
  url: z.string().url().default('http://127.0.0.1:8787'),
  scope: z.string().trim().min(1).max(240).default('personal'),
  providerConsent: z.boolean().default(false),
}).strict();
export type SapiensConfig = z.infer<typeof configSchema>;
const configPath = () => path.join(os.homedir(), '.lens', 'sapiens.json');
const active = new Set<AbortController>();
export function loadSapiensConfig(): SapiensConfig {
  try { return configSchema.parse(JSON.parse(fs.readFileSync(configPath(), 'utf8'))); }
  catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return configSchema.parse({});
    throw new Error('Invalid Sapiens configuration; repair ~/.lens/sapiens.json.');
  }
}
export function saveSapiensConfig(update: Partial<SapiensConfig>): SapiensConfig {
  const config = configSchema.parse({ ...loadSapiensConfig(), ...update });
  const url = new URL(config.url);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error('Sapiens URL must be HTTP(S) without credentials, query or fragment.');
  for (const controller of active) controller.abort();
  const file = configPath();
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  fs.writeFileSync(`${file}.tmp`, JSON.stringify(config, null, 2), { mode: 0o600 });
  fs.chmodSync(`${file}.tmp`, 0o600);
  fs.renameSync(`${file}.tmp`, file);
  return config;
}
const recordSchema = z.object({ id: z.string().uuid(), scope: z.string(), content: z.string().max(16000), status: z.enum(['proposed', 'confirmed', 'rejected', 'superseded', 'expired']), source: z.unknown().optional() }).passthrough();
export type MemoryRecord = z.infer<typeof recordSchema>;
const listSchema = z.object({ items: z.array(recordSchema).max(100) });
const idSchema = z.string().uuid();
export class SapiensClient {
  constructor(readonly config = loadSapiensConfig()) {}
  private check() {
    const current = loadSapiensConfig();
    if (this.config.mode === 'off' || current.mode === 'off') throw new Error('Sapiens is disabled.');
    if (JSON.stringify(current) !== JSON.stringify(this.config)) throw new Error('Sapiens configuration changed; retry explicitly.');
    if (!process.env.SAPIENS_TOKEN) throw new Error('SAPIENS_TOKEN is not configured.');
    const url = new URL(this.config.url);
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error('Invalid Sapiens URL.');
  }
  async request(route: string, body?: unknown, signal?: AbortSignal): Promise<unknown> {
    this.check();
    const controller = new AbortController();
    const abort = () => controller.abort();
    if (signal?.aborted) controller.abort();
    signal?.addEventListener('abort', abort, { once: true });
    active.add(controller);
    const timer = setTimeout(abort, 3000);
    try {
      const response = await fetch(`${this.config.url.replace(/\/$/, '')}${route}`, {
        method: body === undefined ? 'GET' : 'POST', redirect: 'error', signal: controller.signal,
        headers: { Authorization: `Bearer ${process.env.SAPIENS_TOKEN}`, 'Content-Type': 'application/json' },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      });
      if (!response.ok) throw new Error(`Sapiens HTTP ${response.status}`);
      const reader = response.body?.getReader();
      if (!reader) throw new Error('Empty Sapiens response.');
      const chunks: Uint8Array[] = [];
      let size = 0;
      while (true) {
        const chunk = await reader.read();
        if (chunk.done) break;
        size += chunk.value.byteLength;
        if (size > 128 * 1024) { await reader.cancel(); throw new Error('Sapiens response exceeds 128 KiB.'); }
        chunks.push(chunk.value);
      }
      return JSON.parse(Buffer.concat(chunks).toString('utf8')) as unknown;
    } catch (error) {
      if (controller.signal.aborted) throw new Error('Sapiens request cancelled or timed out.');
      if (error instanceof Error && error.message.startsWith('Sapiens HTTP')) throw error;
      throw new Error('Sapiens request failed or returned an invalid response.');
    } finally { clearTimeout(timer); active.delete(controller); signal?.removeEventListener('abort', abort); }
  }
  async search(query: string, signal?: AbortSignal) {
    const result = listSchema.parse(await this.request('/v1/context', { query: redactSensitiveText(z.string().trim().min(1).max(500).parse(query)), scope: this.config.scope, purpose: 'lens-assistant', limit: 5 }, signal));
    return { items: result.items.map(item => this.validateRecord(item)).filter(item => item.status === 'confirmed') };
  }
  private validateRecord(raw: unknown): MemoryRecord {
    const item = recordSchema.parse(raw);
    if (item.scope !== this.config.scope) throw new Error('Sapiens returned a record outside the selected scope.');
    return { ...JSON.parse(redactSensitiveText(JSON.stringify(item))), fingerprint: createHash('sha256').update(JSON.stringify(raw)).digest('hex') } as MemoryRecord;
  }
  async get(id: string, signal?: AbortSignal) { return this.validateRecord(await this.request(`/v1/memories/${idSchema.parse(id)}`, undefined, signal)); }
  async proposals(signal?: AbortSignal) {
    const params = new URLSearchParams({ scope: this.config.scope, status: 'proposed', limit: '5' });
    const result = listSchema.parse(await this.request(`/v1/memories?${params}`, undefined, signal));
    return { items: result.items.map(item => this.validateRecord(item)).filter(item => item.status === 'proposed') };
  }
  async documents(query: string, signal?: AbortSignal) {
    const result = z.object({ items: z.array(z.object({ scope: z.string(), chunkId: z.string().uuid(), documentId: z.string().uuid(), documentTitle: z.string(), ordinal: z.number().int(), textContent: z.string(), locator: z.record(z.string(), z.unknown()) })).max(5) }).parse(await this.request('/v1/documents/search', { query: redactSensitiveText(z.string().trim().min(1).max(500).parse(query)), scope: this.config.scope, limit: 5 }, signal));
    if (result.items.some(item => item.scope !== this.config.scope)) throw new Error('Document outside selected scope.');
    return JSON.parse(redactSensitiveText(JSON.stringify(result))) as unknown;
  }
  async propose(content: string, signal?: AbortSignal) {
    const text = z.string().trim().min(3).max(4000).parse(content);
    if (redactSensitiveText(text) !== text) throw new Error('Memory appears to contain credentials.');
    const proposed = this.validateRecord(await this.request('/v1/memories', { content: text, scope: this.config.scope, kind: 'fact', horizon: 'long', topic: 'lens-explicit', confidence: 1, source: { type: 'user_input', reference: 'lens-explicit-request' } }, signal));
    if (proposed.status !== 'proposed') throw new Error('Sapiens did not return a proposed memory.');
    return proposed;
  }
  async transition(id: string, action: 'confirm' | 'reject', expected: MemoryRecord, signal?: AbortSignal) {
    const current = await this.get(id, signal);
    if (current.status !== 'proposed' || JSON.stringify(current) !== JSON.stringify(expected)) throw new Error('Proposal changed since preview; review again.');
    return this.validateRecord(await this.request(`/v1/memories/${idSchema.parse(id)}/${action}`, {}, signal));
  }
}
export function boundedSapiensText(value: unknown, max = 4000): string {
  const text = redactSensitiveText(JSON.stringify(value));
  return text.length <= max ? text : `${text.slice(0, max)}\n[truncated]`;
}
