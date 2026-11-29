import { randomUUID } from 'node:crypto';
import { useAppStore } from '../store/index.js';

interface ApprovalRequest { toolId: string; summary: string; preview: string }
interface PendingApproval { id: string; sessionId: string; request: ApprovalRequest; resolve: (approved: boolean) => void; timer: ReturnType<typeof setTimeout> }

let pending: PendingApproval | null = null;

export function requestAgentApproval(sessionId: string, request: ApprovalRequest): Promise<boolean> {
  if (pending) return Promise.reject(new Error('Another agent approval is already pending.'));
  const id = randomUUID();
  const store = useAppStore.getState();
  store.setPendingAgentApproval?.({ sessionId, toolId: request.toolId, summary: request.summary });
  store.addHistoryToSession(sessionId, {
    type: 'system',
    content: `[Approval] ${request.summary}\n${request.preview}\nType y to proceed with this exact action or n to decline.`,
  });
  return new Promise(resolve => {
    const timer = setTimeout(() => resolveAgentApproval(sessionId, false, 'Approval timed out; no changes were written.'), 120_000);
    timer.unref?.();
    pending = { id, sessionId, request, resolve, timer };
  });
}

export function hasPendingAgentApproval(sessionId?: string): boolean {
  return Boolean(pending && (!sessionId || pending.sessionId === sessionId));
}

export function resolveAgentApproval(sessionId: string, approved: boolean, message?: string): boolean {
  if (!pending || pending.sessionId !== sessionId) return false;
  const current = pending;
  pending = null;
  clearTimeout(current.timer);
  const store = useAppStore.getState();
  store.setPendingAgentApproval?.(null);
  store.addHistoryToSession(sessionId, {
    type: 'system',
    content: message ?? `[Approval] ${approved ? 'Approved' : 'Declined'}: ${current.request.summary}`,
  });
  current.resolve(approved);
  return true;
}

export function cancelAgentApproval(sessionId: string): void {
  resolveAgentApproval(sessionId, false, '[Approval] Cancelled; no changes were written.');
}
