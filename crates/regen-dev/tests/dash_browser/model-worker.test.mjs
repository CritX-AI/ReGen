// SPDX-License-Identifier: Apache-2.0
// Transport scheduling harness only. Actual Rust/WASM operations run in browser conformance.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ModelWorker } from '../../browser/model-worker.mjs';
const fields = ['model', 'state_schema', 'command_schema', 'projection_schema', 'snapshot_schema', 'source', 'toolchain', 'native_provider', 'wasm_module', 'numeric_policy', 'dependency_inventory'];
function harness(t) {
  const descriptors = new Map(['location', 'Worker', 'setTimeout', 'clearTimeout', 'performance'].map(k => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
  const timers = new Map(), workers = []; let now = 0, next = 0;
  const set = (key, value) => Object.defineProperty(globalThis, key, { configurable: true, writable: true, value });
  set('location', { origin: 'https://control.example' });
  set('performance', { now: () => now });
  set('setTimeout', (callback, delay) => { assert.equal(delay, 5000); timers.set(++next, callback); return next; });
  set('clearTimeout', id => timers.delete(id));
  set('Worker', class {
    constructor(url, options) { this.url = url; this.options = options; this.messages = []; this.terminated = 0; workers.push(this); }
    postMessage(value, transfer) { this.messages.push(structuredClone(value, { transfer })); }
    terminate() { this.terminated++; }
    emit(value) { this.onmessage({ data: value }); }
  });
  t.after(() => { for (const [key, descriptor] of descriptors) { if (descriptor) Object.defineProperty(globalThis, key, descriptor); else delete globalThis[key]; } });
  const profile = { id: 'transport-test', version: '1.0.0', sha256: '1'.repeat(64) };
  const identityBytes = new Uint8Array([1]);
  const identityArtifact = { id: 'test-identity', role: 'model-identity', media_type: 'application/json', profile, sha256: '2'.repeat(64), bytes: 1, display_name: null };
  const observations = new Map(fields.map(field => [field, { binding: ['source', 'wasm_module', 'dependency_inventory'].includes(field) ? { sha256: '3'.repeat(64), bytes: 1 } : profile, bytes: new Uint8Array([4]) }]));
  const options = { workerURL: 'https://control.example/explicit-worker.mjs', hostURL: 'https://control.example/inventory/model-host.mjs' };
  const start = signal => ModelWorker.openObserved(identityBytes, identityArtifact, observations, { ...options, signal });
  return { workers, timers, observations, options, start, advance: ms => { now += ms; }, async open() {
    const promise = start(), worker = workers.at(-1);
    assert.equal(worker.messages[0].hostURL, options.hostURL); assert.equal(worker.options.type, 'module');
    worker.emit({ kind: 'opened', ticket: 1, editGeneration: 0 });
    return { client: await promise, worker };
  } };
}
const result = (ticket = 2, editGeneration = 7) => ({ kind: 'result', ticket, editGeneration, eligible: true,
  result: { status: 0, written: 1, required: 1, bytes: new Uint8Array([9]) } });
test('single flight retains caller bytes, exact tickets and explicit close', async t => {
  const h = harness(t), { client, worker } = await h.open();
  const input = new Uint8Array([5]), pending = client.call(3, input, { editGeneration: 7 });
  input[0] = 6;
  assert.equal(worker.messages[1].bundle[0], 5); assert.equal(input.length, 1);
  assert.throws(() => client.call(3, input), /busy/);
  worker.emit(result()); const got = await pending;
  assert.equal(got.ticket, 2); assert.equal(got.editGeneration, 7); assert.equal(client.actionEligible, true);
  client.close(); client.close(); assert.equal(worker.terminated, 1); assert.equal(h.timers.size, 0);
  assert.throws(() => client.call(3, input));
});
for (const reason of ['cancelled', 'deadline', 'late', 'ticket', 'edit', 'unknown', 'partial', 'trap', 'message_failure', 'worker_failure', 'closed']) {
  test(`${reason} terminates once and late messages cannot replay or restore eligibility`, async t => {
    const h = harness(t), { client, worker } = await h.open(), controller = new AbortController();
    const pending = client.call(2, new Uint8Array([1]), { editGeneration: 7, signal: controller.signal });
    let code = reason;
    if (reason === 'cancelled') controller.abort();
    else if (reason === 'deadline') { h.advance(5000); [...h.timers.values()][0](); }
    else if (reason === 'late') { h.advance(5000); worker.emit(result()); code = 'deadline'; }
    else if (['ticket', 'edit', 'unknown', 'partial'].includes(reason)) {
      const message = result();
      if (reason === 'ticket') message.ticket = 1;
      if (reason === 'edit') message.editGeneration = 6;
      if (reason === 'unknown') message.authorized = true;
      if (reason === 'partial') message.result.status = 1;
      worker.emit(message); code = 'protocol_failure';
    } else if (reason === 'trap') worker.emit({ kind: 'failure', ticket: 2, editGeneration: 7, code: 'trap' });
    else if (reason === 'message_failure') worker.onmessageerror({});
    else if (reason === 'worker_failure') worker.onerror({ preventDefault() {} });
    else client.close();
    await assert.rejects(pending, e => e.code === code);
    worker.emit(result());
    assert.equal(client.actionEligible, false); assert.equal(worker.terminated, 1); assert.equal(h.timers.size, 0);
    assert.equal(worker.messages.length, 2); assert.throws(() => client.call(2, new Uint8Array([1])));
  });
}
test('closed bounded inputs reject before worker creation/postMessage', async t => {
  const h = harness(t);
  const observed = h.observations.get('source'); observed.binding.authorized = true;
  await assert.rejects(h.start(), /closed worker message/); assert.equal(h.workers.length, 0);
  delete observed.binding.authorized;
  const controller = new AbortController(); controller.abort(); await assert.rejects(h.start(controller.signal)); assert.equal(h.workers.length, 0);
  const { client, worker } = await h.open();
  assert.throws(() => client.call(0, new Uint8Array()));
  assert.throws(() => client.call(2, new Uint8Array(8388609)));
  assert.throws(() => client.call(2, new Uint8Array(), { editGeneration: Number.MAX_SAFE_INTEGER + 1 }));
  const detached = new Uint8Array([1]); structuredClone(detached, { transfer: [detached.buffer] }); assert.throws(() => client.call(2, detached));
  assert.equal(worker.messages.length, 1); client.close();
});
