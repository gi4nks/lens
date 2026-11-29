import type { EventEmitter } from 'node:events';

type ClosableSocket = EventEmitter & { destroyed: boolean };

/** Tie a daemon goal's lifetime to the requesting socket connection. */
export async function withSocketCancellation<T>(
  socket: ClosableSocket,
  run: (signal: AbortSignal) => Promise<T>,
  parentSignal?: AbortSignal,
): Promise<T> {
  const controller = new AbortController();
  const onClose = () => controller.abort(new Error('client disconnected'));
  const onParentAbort = () => controller.abort(parentSignal?.reason ?? new Error('daemon stopping'));

  if (socket.destroyed) onClose();
  else socket.once('close', onClose);
  if (parentSignal?.aborted) onParentAbort();
  else parentSignal?.addEventListener('abort', onParentAbort, { once: true });

  try {
    return await run(controller.signal);
  } finally {
    socket.off('close', onClose);
    parentSignal?.removeEventListener('abort', onParentAbort);
  }
}
