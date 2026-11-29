// SPDX-License-Identifier: Apache-2.0
import { createHash } from 'node:crypto';
import { Failure, need, uint, closed, decode, encode, sha256 } from './data.mjs';

export const LIMITS = Object.freeze({
  control_bytes: 131072, frame_bytes: 65536, stream_bytes: 1073741824,
  input_resource_bytes: 16777216, output_bytes: 16777216, report_bytes: 131072,
  stderr_bytes: 16384, spool_bytes: 16777216, memory_bytes: 268435456,
  artifacts: 128, resources: 96, outputs: 16, streams: 144, open_streams: 4,
  frames: 32768, units: 4096, diagnostics: 16, depth: 32, dag_nodes: 64,
  dag_edges: 128, wall_ms: 60000, cpu_ms: 60000, cancel_grace_ms: 1000,
  kill_grace_ms: 1000, handshake_ms: 5000, credit_bytes: 65536,
  queue_bytes: 262144, expansion_nodes: 20000, alias_depth: 16,
});
export function minimum(host, provider) {
  closed(host, Object.keys(LIMITS), 'limits_fields'); closed(provider, Object.keys(LIMITS), 'provider_limits');
  return Object.fromEntries(Object.keys(LIMITS).map(k => [k, Math.min(uint(host[k]), uint(provider[k]), LIMITS[k])]));
}
function integer64(buffer, offset) {
  const n = buffer.readBigUInt64BE(offset); need(n <= BigInt(Number.MAX_SAFE_INTEGER), 'wire_integer', 'protocol_error'); return Number(n);
}
function sameArtifact(a, b) {
  return ['id', 'role', 'media_type', 'bytes', 'sha256', 'display_name'].every(k => a[k] === b[k]) &&
    (a.profile && b.profile ? ['id', 'version', 'sha256'].every(k => a.profile[k] === b.profile[k]) : a.profile === b.profile);
}
export class Wire {
  constructor(input, output, limits = LIMITS) {
    this.input = input; this.output = output; this.limits = limits; this.received = 0; this.sent = 0;
    this.iterator = this.frames();
    this.writing = Promise.resolve(); this.queuedBytes = 0;
    this.writeError = null; output.on('error', error => { this.writeError = error; });
  }
  async *frames() {
    let pending = Buffer.alloc(0);
    for await (const chunk of this.input) {
      need(pending.length + chunk.length <= Math.min(this.limits.queue_bytes, this.limits.memory_bytes / 16), 'wire_queue', 'limit_exceeded');
      pending = pending.length ? Buffer.concat([pending, chunk]) : chunk;
      while (pending.length >= 13) {
        const kind = pending[0], m = pending.readUInt32BE(1), n = integer64(pending, 5);
        need([1, 3, 6, 7, 8, 9, 10].includes(kind), 'host_frame_kind', 'protocol_error');
        need(kind === 8 ? m === 16 && n > 0 && n <= this.limits.frame_bytes : n === 0 && m <= this.limits.control_bytes, 'wire_lengths', 'protocol_error');
        need(13 + m + n <= this.limits.queue_bytes, 'wire_frame_queue', 'limit_exceeded');
        if (pending.length < 13 + m + n) break;
        need(++this.received <= this.limits.frames, 'receive_frames', 'limit_exceeded');
        const metadataBytes = pending.subarray(13, 13 + m);
        const metadata = kind === 8 ? [integer64(metadataBytes, 0), integer64(metadataBytes, 8)] : decode(metadataBytes, this.limits.control_bytes, this.limits.depth);
        const payload = pending.subarray(13 + m, 13 + m + n);
        pending = pending.subarray(13 + m + n);
        yield { kind, metadata, payload };
      }
    }
    need(pending.length === 0, 'short_host_frame', 'protocol_error');
  }
  async next() {
    const item = await this.iterator.next(); need(!item.done, 'premature_host_eof', 'protocol_error'); return item.value;
  }
  async bytes(bytes) {
    if (this.writeError) throw new Failure('protocol_output_pipe', 'protocol_error');
    await new Promise((resolve, reject) => this.output.write(bytes, error => error ? reject(error) : resolve()));
  }
  async send(kind, metadata, payload = null) {
    need(++this.sent <= this.limits.frames, 'send_frames', 'limit_exceeded');
    const m = kind === 8 ? Buffer.alloc(16) : encode(metadata);
    if (kind === 8) { m.writeBigUInt64BE(BigInt(metadata[0]), 0); m.writeBigUInt64BE(BigInt(metadata[1]), 8); }
    need(m.length <= this.limits.control_bytes && (!payload || payload.length <= this.limits.frame_bytes), 'send_bound', 'limit_exceeded');
    const prefix = Buffer.alloc(13); prefix[0] = kind; prefix.writeUInt32BE(m.length, 1); prefix.writeBigUInt64BE(BigInt(payload?.length ?? 0), 5);
    const size = 13 + m.length + (payload?.length ?? 0); this.queuedBytes += size;
    need(this.queuedBytes <= this.limits.queue_bytes, 'writer_queue', 'limit_exceeded');
    // Serialize whole frames, including cancellation-independent credit grants.
    const writing = this.writing.then(async () => {
      await this.bytes(prefix); await this.bytes(m); if (payload) await this.bytes(payload);
    }).finally(() => { this.queuedBytes -= size; });
    this.writing = writing; this.writing.catch(() => {});
    await writing;
  }
}
export class InvocationTransport {
  constructor(wire, invocation, abort) {
    this.wire = wire; this.inv = invocation; this.abort = abort; this.streams = new Map();
    this.bodies = new Map(); this.expected = new Map(); this.credits = new Map(); this.creditWait = new Map();
    this.inputBytes = 0; this.outputBytes = 0; this.streamCount = 0; this.active = 0; this.done = false;
    need(invocation.inputs.length <= wire.limits.artifacts && invocation.resources.resources.length <= wire.limits.resources, 'inventory_count', 'limit_exceeded');
    const all = [...invocation.inputs, invocation.operation.config.artifact, ...invocation.resources.resources.map(r => r.artifact)];
    need(all.length <= wire.limits.artifacts + wire.limits.resources + 1, 'artifact_count', 'limit_exceeded');
    for (const artifact of all) {
      const prior = this.expected.get(artifact.id);
      need(!prior || sameArtifact(prior, artifact), 'conflicting_artifact');
      if (!prior) {
        uint(artifact.bytes, wire.limits.stream_bytes); this.inputBytes += artifact.bytes;
        need(this.inputBytes <= Math.min(wire.limits.input_resource_bytes, Math.floor(wire.limits.memory_bytes / 128)), 'retained_input_bound', 'limit_exceeded');
        this.expected.set(artifact.id, artifact);
      }
    }
    this.inputReady = new Promise((resolve, reject) => { this.resolveInput = resolve; this.rejectInput = reject; });
    this.inputReady.catch(() => {});
    this.abort.signal.addEventListener('abort', () => {
      const error = this.abort.signal.reason; this.rejectInput(error);
      for (const waiter of this.creditWait.values()) waiter.reject(error);
    }, { once: true });
  }
  check() { if (this.abort.signal.aborted) throw this.abort.signal.reason; }
  async pump() {
    try {
      while (!this.done) {
        const frame = await this.wire.next(); this.check(); const m = frame.metadata;
        if (frame.kind === 10) {
          closed(m, ['request_id', 'reason']); need(m.request_id === this.inv.request_id, 'cancel_request', 'protocol_error');
          throw new Failure('caller_cancelled', 'cancelled');
        }
        if (frame.kind === 7) {
          closed(m, ['request_id', 'stream_id', 'grant_bytes']); const prior = this.credits.get(m.stream_id);
          need(m.request_id === this.inv.request_id && prior !== undefined, 'credit_stream', 'protocol_error');
          uint(m.grant_bytes, this.wire.limits.credit_bytes, 1);
          need(prior + m.grant_bytes <= this.wire.limits.credit_bytes, 'credit_window', 'protocol_error');
          this.credits.set(m.stream_id, prior + m.grant_bytes); this.creditWait.get(m.stream_id)?.resolve(); this.creditWait.delete(m.stream_id); continue;
        }
        if (frame.kind === 6) {
          closed(m, ['request_id', 'stream_id', 'content']);
          closed(m.content, ['direction', 'artifact']);
          need(m.request_id === this.inv.request_id && uint(m.stream_id) > 0 && m.stream_id % 2 === 0 && !this.streams.has(m.stream_id), 'input_stream_id', 'protocol_error');
          need(++this.streamCount <= this.wire.limits.streams && ++this.active <= this.wire.limits.open_streams, 'input_stream_count', 'limit_exceeded');
          const artifact = m.content.artifact, expected = this.expected.get(artifact?.id);
          need(['input', 'resource'].includes(m.content.direction) && expected && sameArtifact(expected, artifact) && !this.bodies.has(artifact.id), 'input_artifact', 'protocol_error');
          need(![...this.streams.values()].some(s => s.artifact.id === artifact.id), 'duplicate_input', 'protocol_error');
          const stream = { artifact, body: Buffer.alloc(artifact.bytes), offset: 0, credit: 0, hash: createHash('sha256'), ended: false };
          this.streams.set(m.stream_id, stream); await this.grant(m.stream_id, stream); continue;
        }
        if (frame.kind === 8) {
          const [id, offset] = m, stream = this.streams.get(id);
          need(stream && !stream.ended && offset === stream.offset && frame.payload.length <= stream.credit && offset + frame.payload.length <= stream.body.length, 'input_data', 'protocol_error');
          frame.payload.copy(stream.body, offset); stream.hash.update(frame.payload); stream.offset += frame.payload.length; stream.credit -= frame.payload.length;
          if (!stream.credit) await this.grant(id, stream); continue;
        }
        if (frame.kind === 9) {
          closed(m, ['request_id', 'stream_id', 'bytes', 'sha256']); const stream = this.streams.get(m.stream_id);
          need(m.request_id === this.inv.request_id && stream && !stream.ended && m.bytes === stream.offset && stream.offset === stream.body.length && m.sha256 === stream.artifact.sha256 && stream.hash.digest('hex') === m.sha256, 'input_end', 'protocol_error');
          stream.ended = true; this.active--; this.bodies.set(stream.artifact.id, stream.body);
          if (this.bodies.size === this.expected.size) this.resolveInput(); continue;
        }
        throw new Failure('unexpected_host_frame', 'protocol_error');
      }
    } catch (error) { if (!this.done) this.abort.abort(error); }
  }
  async grant(id, stream) {
    const grant = Math.min(this.wire.limits.credit_bytes, stream.body.length - stream.offset);
    if (grant) { stream.credit += grant; await this.wire.send(7, { request_id: this.inv.request_id, stream_id: id, grant_bytes: grant }); }
  }
  async output(id, declaration, body) {
    this.check(); this.outputBytes += body.length;
    need(this.outputBytes <= Math.min(this.wire.limits.output_bytes, this.wire.limits.spool_bytes) && body.length <= Math.min(declaration.maximum_bytes, this.wire.limits.stream_bytes, declaration.kind === 'report' ? this.wire.limits.report_bytes : this.wire.limits.output_bytes), 'output_cap', 'limit_exceeded');
    need(++this.streamCount <= this.wire.limits.streams, 'output_stream_count', 'limit_exceeded');
    this.credits.set(id, 0);
    await this.wire.send(6, { request_id: this.inv.request_id, stream_id: id, content: { direction: declaration.kind === 'report' ? 'report' : 'output', declaration } });
    for (let offset = 0; offset < body.length;) {
      this.check();
      if (!this.credits.get(id)) {
        await new Promise((resolve, reject) => { this.creditWait.set(id, { resolve, reject }); if (this.abort.signal.aborted) reject(this.abort.signal.reason); }); continue;
      }
      const size = Math.min(this.credits.get(id), this.wire.limits.frame_bytes, body.length - offset);
      await this.wire.send(8, [id, offset], body.subarray(offset, offset + size)); this.credits.set(id, this.credits.get(id) - size); offset += size;
    }
    this.check(); const digest = sha256(body);
    await this.wire.send(9, { request_id: this.inv.request_id, stream_id: id, bytes: body.length, sha256: digest });
    const artifact = Object.fromEntries(['id', 'role', 'media_type', 'profile'].map(k => [k, declaration[k]]));
    return { artifact: { ...artifact, bytes: body.length, sha256: digest, display_name: null }, kind: declaration.kind };
  }
}
