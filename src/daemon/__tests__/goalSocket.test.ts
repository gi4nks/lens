import { EventEmitter } from 'node:events';
import { describe, expect, it } from 'vitest';
import { withSocketCancellation } from '../goalSocket.js';

class SocketCloseEmitter extends EventEmitter {
  destroyed = false;

  disconnect(): void {
    this.destroyed = true;
    this.emit('close');
  }
}

describe('withSocketCancellation', () => {
  it('aborts the goal when its socket emits close', async () => {
    const socket = new SocketCloseEmitter();
    let runSignal: AbortSignal | undefined;
    const run = withSocketCancellation(socket, signal => {
      runSignal = signal;
      return new Promise<void>(resolve => signal.addEventListener('abort', () => resolve(), { once: true }));
    });

    socket.disconnect();
    await run;

    expect(runSignal?.aborted).toBe(true);
    expect(socket.listenerCount('close')).toBe(0);
  });

  it('passes an already-aborted signal when the socket is closed before the run starts', async () => {
    const socket = new SocketCloseEmitter();
    socket.destroyed = true;

    await expect(withSocketCancellation(socket, async signal => {
      expect(signal.aborted).toBe(true);
      return 'cancelled';
    })).resolves.toBe('cancelled');
  });

  it('also cancels the run when the daemon owner shuts down', async () => {
    const socket = new SocketCloseEmitter();
    const shutdown = new AbortController();
    let runSignal: AbortSignal | undefined;
    const run = withSocketCancellation(socket, signal => {
      runSignal = signal;
      return new Promise<void>(resolve => signal.addEventListener('abort', () => resolve(), { once: true }));
    }, shutdown.signal);

    shutdown.abort(new Error('daemon stopping'));
    await run;

    expect(runSignal?.aborted).toBe(true);
    expect((runSignal?.reason as Error).message).toBe('daemon stopping');
    expect(socket.listenerCount('close')).toBe(0);
  });
});
