// SPDX-License-Identifier: Apache-2.0
// Transport/identity admission only. All business logic executes in the Rust module.
import {
  MAX_CONTROL, DEFAULT_CAPACITY, capacityProfile as selectCapacity, assert, artifact, binding,
  byteBinding, bytesView, canonical, digest, exactKeys, strictMetadata
} from './bundle.mjs';
const utf8 = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const fields = ['model', 'state_schema', 'command_schema', 'projection_schema', 'snapshot_schema',
  'source', 'toolchain', 'native_provider', 'wasm_module', 'numeric_policy', 'dependency_inventory'];
const byteFields = new Set(['source', 'wasm_module', 'dependency_inventory']);
function validateIdentityShape(identity) {
  exactKeys(identity, [...fields, 'abi']);
  assert(typeof identity.abi === 'string', 'ABI identity shape');
  for (const field of fields) {
    const value = identity[field];
    if (field === 'wasm_module' && value === null) continue;
    if (byteFields.has(field)) {
      exactKeys(value, ['sha256', 'bytes']);
      assert(typeof value.sha256 === 'string' && Number.isSafeInteger(value.bytes) && value.bytes >= 0, 'byte identity shape');
    } else {
      exactKeys(value, ['id', 'version', 'sha256']);
      assert(['id', 'version', 'sha256'].every(key => typeof value[key] === 'string'), 'binding shape');
    }
  }
}
function validateIdentity(identity) {
  exactKeys(identity, [...fields, 'abi']);
  assert(identity.abi === 'regen.model.linear-memory/1' && identity.wasm_module !== null, 'ABI/WASM identity unavailable');
  for (const field of fields) (byteFields.has(field) ? byteBinding : binding)(identity[field]);
}
function cursor(bytes) {
  let p = 0;
  return {
    get remaining() { return bytes.length - p; },
    byte() { assert(p < bytes.length, 'truncated WASM'); return bytes[p++]; },
    take(n) { assert(Number.isSafeInteger(n) && n >= 0 && n <= bytes.length - p, 'range overflow'); const b = bytes.subarray(p, p + n); p += n; return b; },
    u32() { let n = 0; for (let i = 0; i < 5; i++) { const b = this.byte(); if (i === 4) assert(b <= 15, 'u32 overflow'); n += (b & 127) * 2 ** (7 * i); if (!(b & 128)) return n; } throw new Error('u32 overflow'); },
    text() { return utf8.decode(this.take(this.u32())); }
  };
}
export function inspectModule(bytes, selectedProfile = DEFAULT_CAPACITY) {
  const profile = selectCapacity(selectedProfile); bytesView(bytes, profile.resource_bytes);
  const r = cursor(bytes);
  assert([...r.take(8)].join(',') === '0,97,115,109,1,0,0,0', 'WASM version');
  const types = [], functions = [], exports = new Map(); let memoryCount = 0;
  while (r.remaining) {
    const id = r.byte(), section = cursor(r.take(r.u32()));
    if (id === 1) {
      const count = section.u32();
      for (let i = 0; i < count; i++) {
        assert(section.byte() === 0x60, 'function type');
        const args = [...section.take(section.u32())], results = [...section.take(section.u32())];
        types.push({ args, results });
      }
    } else if (id === 2) assert(section.u32() === 0, 'imports forbidden');
    else if (id === 3) { const count = section.u32(); for (let i = 0; i < count; i++) functions.push(section.u32()); }
    else if (id === 5) {
      memoryCount = section.u32(); assert(memoryCount === 1, 'one memory required');
      assert(section.u32() === 1 && section.u32() === profile.wasm_initial_pages && section.u32() === profile.wasm_maximum_pages, 'memory must match trusted capacity profile');
    } else if (id === 7) {
      const count = section.u32(); for (let i = 0; i < count; i++) {
        const name = section.text(), kind = section.byte(), index = section.u32();
        assert(!exports.has(name), 'duplicate export'); exports.set(name, { kind, index });
      }
    } else continue;
    assert(section.remaining === 0, 'section trailing bytes');
  }
  assert(memoryCount === 1, 'memory declaration missing');
  const expected = ['memory', 'regen_abi_version', 'regen_alloc', 'regen_free', 'regen_call'];
  assert(exports.size === expected.length && expected.every(name => exports.has(name)), 'exact export set required');
  assert(exports.get('memory').kind === 2 && exports.get('memory').index === 0, 'memory export');
  for (const [name, argc, returns] of [['regen_abi_version', 0, 1], ['regen_alloc', 1, 1], ['regen_free', 2, 0], ['regen_call', 6, 1]]) {
    const exp = exports.get(name), type = types[functions[exp.index]];
    assert(exp.kind === 0 && type && type.args.length === argc && type.args.every(t => t === 0x7f)
      && type.results.length === returns && type.results.every(t => t === 0x7f), `${name} signature`);
  }
}
export class ModelHost {
  #identity; #instance; #capacity; #busy = false; #eligible = false; #closed = false;
  get actionEligible() { return this.#eligible && !this.#closed; } // Identity only, never permission.
  get identity() { return structuredClone(this.#identity); }
  static async openObserved(identityBytes, identityArtifact, observations, { capacityProfile = DEFAULT_CAPACITY } = {}) {
    const profile = selectCapacity(capacityProfile);
    // Snapshot metadata and the executable before the first await. Digest snapshots every
    // other BufferSource synchronously; those provenance buffers are never used again.
    const bytes = bytesView(identityBytes, MAX_CONTROL).slice();
    artifact(identityArtifact); const expected = structuredClone(identityArtifact);
    assert(bytes.length === expected.bytes, 'identity artifact length');
    const identity = strictMetadata(bytes); validateIdentity(identity);
    assert(observations instanceof Map && observations.size === fields.length, 'complete observed identity required');
    const hashes = [digest(bytes)]; let total = bytes.length, wasm;
    for (const field of fields) {
      const observed = observations.get(field); exactKeys(observed, ['binding', 'bytes']);
      (byteFields.has(field) ? byteBinding : binding)(observed.binding);
      const selected = structuredClone(observed.binding);
      assert(canonical(selected) === canonical(identity[field]), 'observed binding join');
      const content = bytesView(observed.bytes, profile.id === DEFAULT_CAPACITY ? profile.observations_bytes : profile.resource_bytes);
      total += content.length; assert(total <= profile.observations_bytes, 'aggregate observation byte bound');
      if (byteFields.has(field)) assert(content.length === selected.bytes, 'observed byte length');
      if (field === 'wasm_module') wasm = bytesView(content, profile.resource_bytes).slice();
      hashes.push(digest(content, profile.observations_bytes));
    }
    const actual = await Promise.all(hashes);
    assert(actual[0] === expected.sha256, 'identity artifact digest');
    for (let i = 0; i < fields.length; i++) assert(actual[i + 1] === identity[fields[i]].sha256, 'observed identity digest');
    inspectModule(wasm, profile.id);
    const module = await WebAssembly.compile(wasm);
    assert(WebAssembly.Module.imports(module).length === 0, 'imports forbidden');
    const instance = await WebAssembly.instantiate(module, {});
    assert(instance.exports.regen_abi_version() === 65536, 'ABI version');
    assert(instance.exports.memory.buffer.byteLength === profile.wasm_initial_pages * 65536, 'initial pages');
    const host = new ModelHost(); host.#identity = identity; host.#instance = instance; host.#capacity = profile;
    host.#eligible = true; return host;
  }
  close() { this.#closed = true; this.#eligible = false; this.#instance = undefined; }
  // Conformance only: obtaining raw exports irrevocably disables normal calls.
  get adversarialExports() { assert(!this.#closed, 'host closed'); this.#eligible = false; return this.#instance.exports; }
  async call(op, input, capacity = this.#capacity.bundle_bytes) {
    assert(!this.#busy && this.actionEligible, 'module busy or identity eligibility disabled');
    assert(Number.isInteger(op) && op >= 1 && op <= 5, 'operation bound');
    assert(Number.isInteger(capacity) && capacity >= 0 && capacity <= this.#capacity.bundle_bytes, 'host capacity bound');
    bytesView(input, this.#capacity.observations_bytes);
    const result = { status: 1, written: 0, required: 0, bytes: new Uint8Array() };
    if (input.length > this.#capacity.bundle_bytes) return { ...result, status: 3 };
    if (input.length < 4) return result;
    const metadataLength = new DataView(input.buffer, input.byteOffset, input.byteLength).getUint32(0, true);
    if (metadataLength > MAX_CONTROL || metadataLength > input.length - 4) return { ...result, status: metadataLength > MAX_CONTROL ? 3 : 1 };
    let metadata;
    try {
      metadata = strictMetadata(input.subarray(4, 4 + metadataLength));
      validateIdentityShape(metadata?.model);
    } catch (error) { return { ...result, status: error.status || 1 }; }
    if (canonical(metadata.model) !== canonical(this.#identity)) {
      this.#eligible = false; return { ...result, status: 5 };
    }
    this.#busy = true; const ex = this.#instance.exports; const allocations = [];
    let failed = false;
    try {
      const allocate = n => { const ptr = ex.regen_alloc(n) >>> 0; assert(ptr !== 0, 'module allocation failed'); allocations.push([ptr, n]); return ptr; };
      const ip = allocate(input.length), out = capacity === 0 ? 0 : allocate(capacity), rp = allocate(8);
      new Uint8Array(ex.memory.buffer, ip, input.length).set(input);
      new Uint8Array(ex.memory.buffer, out, capacity).fill(0xa5);
      const status = ex.regen_call(op, ip, input.length, out, capacity, rp);
      assert(Number.isInteger(status) && status >= 0 && status <= 6, 'invalid ABI status');
      if (status === 5 || status === 6) this.#eligible = false;
      const view = new DataView(ex.memory.buffer), written = view.getUint32(rp, true), required = view.getUint32(rp + 4, true);
      assert(written <= capacity && required <= this.#capacity.bundle_bytes, 'invalid result lengths');
      if (status !== 0) {
        assert(written === 0, 'partial result on failure');
        assert(new Uint8Array(ex.memory.buffer, out, capacity).every(b => b === 0xa5), 'output mutated on failure');
        assert(status === 4 ? required > capacity : required === 0, 'failure required length');
      } else assert(written === required && written > 0, 'incomplete result');
      return { status, written, required, bytes: new Uint8Array(ex.memory.buffer, out, written).slice() };
    } catch (error) {
      failed = true; this.close(); throw error;
    } finally {
      try { if (!failed) for (const [ptr, length] of allocations.reverse()) ex.regen_free(ptr, length); }
      catch (error) { this.close(); throw error; }
      finally { this.#busy = false; }
    }
  }
}
