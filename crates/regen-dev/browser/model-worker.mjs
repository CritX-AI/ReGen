// SPDX-License-Identifier: Apache-2.0
// Dedicated single-flight transport. No model semantics, credentials, or write replay.
import { DEFAULT_CAPACITY, capacityProfile as selectCapacity } from '../../regen-state/browser/bundle.mjs';
const CONTROL = 1048576;
const fields = ['model', 'state_schema', 'command_schema', 'projection_schema', 'snapshot_schema',
  'source', 'toolchain', 'native_provider', 'wasm_module', 'numeric_policy', 'dependency_inventory'];
function assert(ok, message) { if (!ok) throw new Error(message); }
function closed(value, keys) {
  assert(value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(k => Object.hasOwn(value, k)), 'closed worker message');
}
function bytes(value, max) {
  assert(value instanceof Uint8Array && value.buffer instanceof ArrayBuffer && !value.buffer.resizable
    && value.byteLength <= max, 'worker byte bound');
  new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
}
function counter(value) { assert(Number.isSafeInteger(value) && value >= 0, 'worker ticket'); }
function moduleURL(value) {
  assert(typeof value === 'string' || value instanceof URL, 'explicit module locator required');
  const url = new URL(value);
  assert(['http:', 'https:'].includes(url.protocol) && url.origin === globalThis.location.origin
    && !url.username && !url.password && !url.hash && !url.search, 'same-origin module locator');
  return url.href;
}
function error(code) { const e = new Error(`model worker ${code}`); e.code = code; return e; }
function admission(identityBytes, identityArtifact, observations, copy, profile) {
  bytes(identityBytes, CONTROL);
  assert(observations instanceof Map && observations.size === fields.length, 'complete worker observations');
  const identity = identityArtifact;
  // Bound and close metadata before allocating its transport snapshot.
  closed(identity, ['id', 'role', 'media_type', 'profile', 'bytes', 'sha256', 'display_name']);
  closed(identity.profile, ['id', 'version', 'sha256']);
  const string = (value, max) => assert(typeof value === 'string' && value.length <= max, 'worker metadata bound');
  string(identity.id, 128); string(identity.role, 128); string(identity.media_type, 128);
  string(identity.sha256, 64); string(identity.profile.id, 128); string(identity.profile.version, 64); string(identity.profile.sha256, 64);
  assert(identity.display_name === null || typeof identity.display_name === 'string' && identity.display_name.length <= 512, 'worker display name');
  counter(identity.bytes); assert(identity.bytes === identityBytes.length, 'worker identity length');
  let total = identityBytes.length; const observed = new Map();
  for (const field of fields) {
    const item = observations.get(field); closed(item, ['binding', 'bytes']); bytes(item.bytes, profile.id === DEFAULT_CAPACITY ? profile.observations_bytes : profile.resource_bytes);
    total += item.bytes.length; assert(total <= profile.observations_bytes, 'worker aggregate observation bound');
    const binding = item.binding;
    if (['source', 'wasm_module', 'dependency_inventory'].includes(field)) {
      closed(binding, ['sha256', 'bytes']); counter(binding.bytes); assert(binding.bytes === item.bytes.length, 'worker observed length');
    } else { closed(binding, ['id', 'version', 'sha256']); string(binding.id, 128); string(binding.version, 64); }
    string(binding.sha256, 64);
    observed.set(field, { binding: structuredClone(binding), bytes: copy ? item.bytes.slice() : item.bytes });
  }
  return { identityBytes: copy ? identityBytes.slice() : identityBytes, identityArtifact: structuredClone(identity), observations: observed };
}
export class ModelWorker {
  #worker; #pending; #capacity; #next = 0; #ready = false; #closed = false; #eligible = false;
  get actionEligible() { return this.#ready && this.#eligible && !this.#closed; }
  static async openObserved(identityBytes, identityArtifact, observations, { workerURL, hostURL, signal, capacityProfile = DEFAULT_CAPACITY } = {}) {
    const profile = selectCapacity(capacityProfile);
    assert(!signal?.aborted, 'worker opening cancelled');
    const locator = moduleURL(workerURL), host = moduleURL(hostURL);
    const payload = admission(identityBytes, identityArtifact, observations, true, profile);
    const client = new ModelWorker(); client.#capacity = profile;
    client.#worker = new Worker(locator, { type: 'module', name: 'regen-model' });
    client.#worker.onmessage = event => client.#receive(event.data);
    client.#worker.onerror = event => { event.preventDefault(); client.#stop('worker_failure'); };
    client.#worker.onmessageerror = () => client.#stop('message_failure');
    const transfer = [payload.identityBytes.buffer, ...[...payload.observations.values()].map(o => o.bytes.buffer)];
    await client.#request({ kind: 'open', hostURL: host, capacityProfile: profile.id, ...payload }, transfer, signal, 0);
    client.#ready = true; client.#eligible = true; return client;
  }
  call(operation, bundle, { capacity = this.#capacity.bundle_bytes, editGeneration = 0, signal } = {}) {
    assert(this.actionEligible && !this.#pending, 'worker not eligible or busy');
    assert(Number.isInteger(operation) && operation >= 1 && operation <= 5, 'worker operation');
    assert(Number.isInteger(capacity) && capacity >= 0 && capacity <= this.#capacity.bundle_bytes, 'worker capacity');
    counter(editGeneration); bytes(bundle, this.#capacity.bundle_bytes);
    // Keep caller/draft bytes intact. Transfer only this exact bounded snapshot.
    const input = bundle.slice();
    return this.#request({ kind: 'call', operation, bundle: input, capacity }, [input.buffer], signal, editGeneration);
  }
  #request(payload, transfer, signal, editGeneration) {
    assert(!this.#closed && !this.#pending && this.#next < Number.MAX_SAFE_INTEGER, 'worker lifecycle/ticket');
    if (signal?.aborted) { this.#stop('cancelled'); return Promise.reject(error('cancelled')); }
    const ticket = ++this.#next;
    return new Promise((resolve, reject) => {
      const started = performance.now();
      const abort = () => this.#stop('cancelled');
      const timer = setTimeout(() => this.#stop('deadline'), this.#capacity.deadline_ms);
      this.#pending = { ticket, editGeneration, capacity: payload.capacity, resolve, reject, timer, signal, abort, started };
      signal?.addEventListener('abort', abort, { once: true });
      try { this.#worker.postMessage({ ...payload, ticket, editGeneration }, transfer); }
      catch { this.#stop('message_failure'); }
    });
  }
  #receive(message) {
    const pending = this.#pending;
    if (this.#closed) return; // A terminated worker's queued response cannot restore eligibility.
    try {
      assert(pending, 'unsolicited worker response');
      if (performance.now() - pending.started >= this.#capacity.deadline_ms) { this.#stop('deadline'); return; }
      closed(message, message?.kind === 'opened' ? ['kind', 'ticket', 'editGeneration']
        : message?.kind === 'result' ? ['kind', 'ticket', 'editGeneration', 'result', 'eligible']
          : ['kind', 'ticket', 'editGeneration', 'code']);
      assert(message.ticket === pending.ticket && message.editGeneration === pending.editGeneration, 'stale worker ticket');
      if (message.kind === 'failure') {
        assert(['trap', 'host_failure', 'invalid_message', 'admission_failure'].includes(message.code), 'worker failure code');
        this.#stop(message.code); return;
      }
      assert(message.kind === (this.#ready ? 'result' : 'opened'), 'worker phase');
      if (message.kind === 'result') {
        const r = message.result; closed(r, ['status', 'written', 'required', 'bytes']); bytes(r.bytes, this.#capacity.bundle_bytes);
        assert(Number.isInteger(r.status) && r.status >= 0 && r.status <= 6
          && Number.isInteger(r.written) && r.written >= 0 && r.written === r.bytes.length
          && Number.isInteger(r.required) && r.required >= 0 && r.required <= this.#capacity.bundle_bytes
          && (r.status === 0 ? r.written > 0 && r.written === r.required && r.written <= pending.capacity
            : r.written === 0 && (r.status === 4 ? r.required > pending.capacity : r.required === 0))
          && typeof message.eligible === 'boolean' && (![5, 6].includes(r.status) || !message.eligible), 'worker ABI result');
        this.#eligible = message.eligible;
        this.#finish(); pending.resolve({ ...r, ticket: pending.ticket, editGeneration: pending.editGeneration });
        if (!this.#eligible) this.#stop('ineligible');
      } else { this.#finish(); pending.resolve(); }
    } catch { this.#stop('protocol_failure'); }
  }
  #finish() {
    const p = this.#pending; if (!p) return;
    clearTimeout(p.timer); p.signal?.removeEventListener('abort', p.abort); this.#pending = undefined;
  }
  #stop(code) {
    if (this.#closed) return;
    this.#closed = true; this.#ready = false; this.#eligible = false;
    const p = this.#pending; this.#finish(); this.#worker?.terminate(); p?.reject(error(code));
  }
  close() { this.#stop('closed'); }
}
// One module can be imported by a window consumer or launched as its dedicated worker.
// The host locator is explicit, same-origin, and must be served as an already-admitted
// trusted shell asset. It is not discovered from identity data or a source-tree sibling.
if (typeof DedicatedWorkerGlobalScope !== 'undefined' && globalThis instanceof DedicatedWorkerGlobalScope) {
  let host, profile, busy = false, opened = false, lastTicket = 0;
  globalThis.onmessage = async event => {
    const m = event.data; let ticket = 0, editGeneration = 0, invoking = false;
    try {
      counter(m?.ticket); counter(m?.editGeneration); ticket = m.ticket; editGeneration = m.editGeneration;
      assert(ticket === lastTicket + 1 && !busy, 'worker single flight'); lastTicket = ticket;
      assert(m.kind === (opened ? 'call' : 'open'), 'worker phase');
      busy = true;
      if (m.kind === 'open') {
        closed(m, ['kind', 'ticket', 'editGeneration', 'hostURL', 'capacityProfile', 'identityBytes', 'identityArtifact', 'observations']);
        profile = selectCapacity(m.capacityProfile);
        const payload = admission(m.identityBytes, m.identityArtifact, m.observations, false, profile);
        const { ModelHost } = await import(moduleURL(m.hostURL));
        host = await ModelHost.openObserved(payload.identityBytes, payload.identityArtifact, payload.observations, { capacityProfile: profile.id });
        opened = true; globalThis.postMessage({ kind: 'opened', ticket, editGeneration });
      } else {
        closed(m, ['kind', 'ticket', 'editGeneration', 'operation', 'bundle', 'capacity']);
        assert(Number.isInteger(m.operation) && m.operation >= 1 && m.operation <= 5, 'worker operation');
        assert(Number.isInteger(m.capacity) && m.capacity >= 0 && m.capacity <= profile.bundle_bytes, 'worker capacity'); bytes(m.bundle, profile.bundle_bytes);
        invoking = true;
        const result = await host.call(m.operation, m.bundle, m.capacity);
        const eligible = host.actionEligible;
        globalThis.postMessage({ kind: 'result', ticket, editGeneration, result, eligible }, [result.bytes.buffer]);
        if (!eligible) { host.close(); globalThis.close(); }
      }
    } catch (failure) {
      const code = failure instanceof WebAssembly.RuntimeError ? 'trap'
        : invoking ? 'host_failure' : opened ? 'invalid_message' : 'admission_failure';
      host?.close(); globalThis.postMessage({ kind: 'failure', ticket, editGeneration, code }); globalThis.close();
    } finally { busy = false; }
  };
}
