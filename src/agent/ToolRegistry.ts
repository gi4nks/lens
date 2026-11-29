import { tool, type ToolSet } from 'ai';
import { z } from 'zod';

export type ToolEffect = 'read-only' | 'workspace-write' | 'external' | 'destructive';
export interface ToolExecutionContext {
  cwd: string;
  signal?: AbortSignal;
  requestApproval?: (request: { toolId: string; summary: string; preview: string }) => Promise<boolean>;
  approvalGranted?: boolean;
  approvalReceipt?: { toolId: string; input: unknown; summary: string; preview: string };
}

export interface AgentTool<I = unknown, O = unknown> {
  id: `${string}.${string}`;
  version: number;
  description: string;
  inputSchema: z.ZodType<I>;
  outputSchema: z.ZodType<O>;
  effect: ToolEffect;
  approval: 'never' | 'on-policy' | 'always';
  limits: { timeoutMs: number; maxOutputBytes: number };
  approvalPreview?: (input: I, context: ToolExecutionContext) => Promise<{ summary: string; preview: string; requiresApproval?: boolean }>;
  execute(input: I, context: ToolExecutionContext): Promise<O>;
}

export interface ToolExecutionSession {
  execute(toolId: string, raw: unknown): Promise<{ toolId: string; version: number; data: unknown }>;
}

const toolManifestSchema = z.object({
  manifestVersion: z.literal(1),
  tools: z.array(z.object({ id: z.string(), version: z.number().int().min(1), enabled: z.boolean() }).strict()).max(100),
}).strict();

// The registry erases each tool's I/O types at the runtime dispatch boundary;
// the schemas remain authoritative and validate both values before/after execution.
interface RegisteredTool {
  id: `${string}.${string}`;
  version: number;
  description: string;
  inputSchema: z.ZodType;
  outputSchema: z.ZodType;
  effect: ToolEffect;
  approval: 'never' | 'on-policy' | 'always';
  limits: { timeoutMs: number; maxOutputBytes: number };
  approvalPreview?(input: unknown, context: ToolExecutionContext): Promise<{ summary: string; preview: string; requiresApproval?: boolean }>;
  execute(input: unknown, context: ToolExecutionContext): Promise<unknown>;
}

export class AgentToolRegistry {
  private readonly tools = new Map<string, RegisteredTool>();
  private readonly disabled = new Set<string>();

  register<I, O>(toolDefinition: AgentTool<I, O>): this {
    if (!/^[a-z][a-z0-9_-]*\.[a-z][a-z0-9_.-]*$/.test(toolDefinition.id)) {
      throw new Error(`Invalid agent tool ID: ${toolDefinition.id}`);
    }
    if (this.tools.has(toolDefinition.id)) throw new Error(`Duplicate agent tool ID: ${toolDefinition.id}`);
    if (toolDefinition.version < 1 || !Number.isInteger(toolDefinition.version)) throw new Error('Tool version must be a positive integer');
    this.tools.set(toolDefinition.id, toolDefinition as unknown as RegisteredTool);
    return this;
  }

  list(): RegisteredTool[] { return [...this.tools.values()]; }
  listEnabled(): RegisteredTool[] { return this.list().filter(item => !this.disabled.has(item.id)); }

  enable(toolId: string): this {
    if (!this.tools.has(toolId)) throw new Error(`Unknown agent tool: ${toolId}`);
    this.disabled.delete(toolId);
    return this;
  }

  disable(toolId: string): this {
    if (!this.tools.has(toolId)) throw new Error(`Unknown agent tool: ${toolId}`);
    this.disabled.add(toolId);
    return this;
  }

  applyManifest(raw: unknown): this {
    const manifest = toolManifestSchema.parse(raw);
    const seen = new Set<string>();
    for (const entry of manifest.tools) {
      if (seen.has(entry.id)) throw new Error(`Duplicate tool in agent manifest: ${entry.id}`);
      seen.add(entry.id);
      const registered = this.tools.get(entry.id);
      if (!registered) throw new Error(`Manifest references an unknown agent tool: ${entry.id}`);
      if (registered.version !== entry.version) throw new Error(`Agent tool version mismatch for ${entry.id}: manifest ${entry.version}, registered ${registered.version}`);
    }
    const enabled = new Set(manifest.tools.filter(entry => entry.enabled).map(entry => entry.id));
    for (const id of this.tools.keys()) {
      if (enabled.has(id)) this.disabled.delete(id);
      else this.disabled.add(id);
    }
    return this;
  }

  createExecutionSession(context: ToolExecutionContext, limits = { maxCalls: 8, maxOutputBytes: 5 * 1024 }): ToolExecutionSession {
    const enabledTools = this.listEnabled();
    const forbidden = enabledTools.filter(item => item.effect === 'destructive'
      || (item.effect === 'read-only' && item.approval !== 'never')
      || ((item.effect === 'workspace-write' || item.effect === 'external')
        && (item.approval !== 'always' || !context.requestApproval || !item.approvalPreview)));
    if (forbidden.length) throw new Error(`Agent runtime cannot expose tools requiring policy or approval: ${forbidden.map(item => item.id).join(', ')}`);
    let calls = 0;
    let outputBytes = 0;
    let executionQueue = Promise.resolve();
    const completedCalls = new Map<string, { toolId: string; version: number; data: unknown }>();
    const toolMap = this.tools;
    const disabledTools = this.disabled;
    return {
      async execute(toolId, raw) {
        const definition = toolMap.get(toolId);
        if (!definition) throw new Error(`Unknown agent tool: ${toolId}`);
        if (disabledTools.has(toolId)) throw new Error(`Agent tool is disabled: ${toolId}`);
        const input = definition.inputSchema.parse(raw);
        const callKey = `${toolId}:${JSON.stringify(input)}`;
        const cached = completedCalls.get(callKey);
        if (cached) return cached;
        let release!: () => void;
        const previous = executionQueue;
        executionQueue = new Promise<void>(resolve => { release = resolve; });
        await previous;
        try {
          if (context.signal?.aborted) throw new Error('Tool execution cancelled');
          if (++calls > limits.maxCalls) throw new Error(`Agent exceeded the ${limits.maxCalls} tool-call budget`);
          let executionContext = context;
          if (definition.effect === 'workspace-write' || definition.effect === 'external') {
            const approvalPreview = await definition.approvalPreview!(input, context);
            if (approvalPreview.requiresApproval !== false) {
              const approved = await context.requestApproval!({ toolId: definition.id, summary: approvalPreview.summary, preview: approvalPreview.preview });
              if (!approved) throw new Error('Workspace change was declined by the user.');
              executionContext = {
                ...context,
                approvalGranted: true,
                approvalReceipt: { toolId: definition.id, input, summary: approvalPreview.summary, preview: approvalPreview.preview },
              };
            }
          }
          const output = await withTimeout(definition.execute(input, executionContext), definition.limits.timeoutMs, context.signal);
          const validated = definition.outputSchema.parse(output);
          const bytes = Buffer.byteLength(JSON.stringify(validated));
          if (bytes > definition.limits.maxOutputBytes) throw new Error(`Tool ${definition.id} exceeded its output limit`);
          if (outputBytes + bytes > limits.maxOutputBytes) throw new Error(`Agent exceeded its ${Math.floor(limits.maxOutputBytes / 1024)} KB aggregate tool-output budget; request narrower excerpts.`);
          outputBytes += bytes;
          const result = { toolId: definition.id, version: definition.version, data: validated };
          completedCalls.set(callKey, result);
          return result;
        } finally { release(); }
      },
    };
  }

  toAiSdkTools(context: ToolExecutionContext): ToolSet {
    const session = this.createExecutionSession(context);
    return Object.fromEntries(this.listEnabled().map(definition => [definition.id.replaceAll('.', '__'), tool({
      description: `${definition.description} (tool ${definition.id} v${definition.version}; effect: ${definition.effect})`,
      inputSchema: definition.inputSchema as z.ZodType,
      execute: (raw: unknown) => session.execute(definition.id, raw),
    })])) as ToolSet;
  }
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number, signal?: AbortSignal): Promise<T> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(new Error('Tool execution cancelled'));
    const timer = setTimeout(() => reject(new Error(`Tool timed out after ${timeoutMs}ms`)), timeoutMs);
    timer.unref?.();
    const abort = () => reject(new Error('Tool execution cancelled'));
    signal?.addEventListener('abort', abort, { once: true });
    promise.then(resolve, reject).finally(() => {
      clearTimeout(timer);
      signal?.removeEventListener('abort', abort);
    });
  });
}
