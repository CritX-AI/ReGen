// SPDX-License-Identifier: Apache-2.0
import { Failure, need, decode, encode } from './data.mjs';

// Chromium --remote-debugging-pipe: NUL-delimited JSON on inherited fd 3/4.
// No TCP listener, discovery request, WebSocket implementation or CDP event queue.
export class CDP {
  constructor(child, limits, signal, onEvent) {
    this.child = child; this.limits = limits; this.pending = new Map(); this.nextId = 1;
    this.maximum = Math.min(16777216, Math.floor(limits.memory_bytes / 16));
    this.onEvent = onEvent; this.eventCount = 0; this.messageCount = 0; this.failed = null;
    this.signal = signal;
    this.writing = Promise.resolve(); this.queuedBytes = 0;
    signal.addEventListener('abort', () => this.fail(signal.reason), { once: true });
    child.on('error', () => this.fail(new Failure('browser_launch', 'dependency_incomplete')));
    child.on('exit', () => this.fail(new Failure('browser_exit', 'provider_error')));
    child.stdio[3].on('error', () => this.fail(new Failure('cdp_write', 'provider_error')));
    this.reading = this.read(child.stdio[4]); this.reading.catch(error => this.fail(error));
  }
  fail(error) {
    if (this.failed) return; this.failed = error;
    for (const call of this.pending.values()) call.reject(error); this.pending.clear();
    this.onFailure?.(error);
  }
  async read(input) {
    let pending = Buffer.alloc(0);
    for await (const chunk of input) {
      need(pending.length + chunk.length <= this.maximum, 'cdp_message_bytes', 'limit_exceeded');
      pending = pending.length ? Buffer.concat([pending, chunk]) : chunk;
      let end;
      while ((end = pending.indexOf(0)) !== -1) {
        need(++this.messageCount <= this.limits.frames, 'cdp_messages', 'limit_exceeded');
        const value = decode(pending.subarray(0, end), this.maximum, this.limits.depth, Math.min(100000, this.limits.expansion_nodes));
        pending = pending.subarray(end + 1);
        if (value.id !== undefined) {
          const call = this.pending.get(value.id); need(call, 'cdp_unknown_reply', 'protocol_error'); this.pending.delete(value.id);
          if (value.error) call.reject(new Failure('cdp_unsupported_' + call.method.replaceAll('.', '_'), 'unsupported'));
          else call.resolve(value.result ?? {});
        } else {
          need(++this.eventCount <= Math.min(this.limits.frames, 8192), 'cdp_events', 'limit_exceeded');
          // Handler must synchronously dispatch or fail. It may not retain events.
          this.onEvent(value);
        }
      }
    }
    throw new Failure(pending.length ? 'cdp_short_message' : 'cdp_eof', 'provider_error');
  }
  async call(method, params = {}, sessionId = undefined) {
    if (this.failed) throw this.failed; if (this.signal.aborted) throw this.signal.reason;
    need(this.pending.size < 32, 'cdp_inflight', 'limit_exceeded');
    const id = this.nextId++; const message = encode({ id, method, params, ...(sessionId ? { sessionId } : {}) });
    need(message.length <= this.maximum, 'cdp_command_bytes', 'limit_exceeded');
    const result = new Promise((resolve, reject) => this.pending.set(id, { resolve, reject, method }));
    result.catch(() => {});
    this.queuedBytes += message.length + 1;
    need(this.queuedBytes <= this.maximum, 'cdp_write_queue', 'limit_exceeded');
    const writing = this.writing.then(async () => {
      await new Promise((resolve, reject) => this.child.stdio[3].write(message, e => e ? reject(e) : resolve()));
      await new Promise((resolve, reject) => this.child.stdio[3].write(Buffer.from([0]), e => e ? reject(e) : resolve()));
    }).finally(() => { this.queuedBytes -= message.length + 1; });
    this.writing = writing; this.writing.catch(() => {});
    try { await writing; } catch { this.fail(new Failure('cdp_command_pipe', 'provider_error')); }
    return result;
  }
}
