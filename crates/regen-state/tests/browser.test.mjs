// SPDX-License-Identifier: Apache-2.0
// Optional Node built-in runner; byte/ABI boundaries, not native/browser qualification.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { MAX_BUNDLE, MAX_CONTROL, strictMetadata, strictPayload, packCall, decodeFrame, decodeResult, digest } from '../browser/bundle.mjs';
import { ModelHost, inspectModule } from '../browser/model-host.mjs';
import { boundaryModule } from '../../regen-dev/tests/dash_browser/wasm-boundaries.mjs';
import { admitCaseManifest } from '../examples/browser/fixtures.mjs';
import { modelConformance } from '../examples/browser/conformance.mjs';
globalThis.crypto ??= webcrypto;
const encode = text => new TextEncoder().encode(text);
const metadata = value => encode(JSON.stringify(value));
const binding = { id: 'test.binding', version: '1.0.0', sha256: '1'.repeat(64) };
async function observed(wasm = boundaryModule()) {
  const content = encode('observed provenance bytes'), hash = await digest(content);
  const profile = { ...binding, sha256: hash };
  const identity = Object.fromEntries(['model', 'state_schema', 'command_schema', 'projection_schema', 'snapshot_schema', 'toolchain', 'native_provider', 'numeric_policy'].map(f => [f, profile]));
  identity.source = identity.dependency_inventory = { sha256: hash, bytes: content.length };
  identity.wasm_module = { sha256: await digest(wasm), bytes: wasm.length };
  identity.abi = 'regen.model.linear-memory/1';
  const observations = new Map(Object.entries(identity).filter(([f]) => f !== 'abi').map(([f, b]) => [f, { binding: b, bytes: f === 'wasm_module' ? wasm : content }]));
  return { identity, observations };
}
const open = o => ModelHost.open(o.identity, o.observations);
test('only runtime artifacts are needed for compact and full manifests', async () => {
  const o = await observed();
  const optional = ['source', 'native_provider', 'dependency_inventory', 'toolchain'];
  for (const key of optional) o.observations.delete(key);
  (await open(o)).close();
  for (const key of optional) delete o.identity[key];
  const host = await open(o);
  await assert.rejects(host.call(1, packCall(metadata({ model: o.identity }), []), 64), WebAssembly.RuntimeError);
});
test('finite corpus admission binds original raw bytes and exact independent count', async () => {
  const cases = [
    { name: 'meaningful-left', operation: 2, status: 0, input: 'left.in', expected: 'left.expected' },
    { name: 'reject', operation: 1, status: 1, input: 'reject.in', expected: null },
  ];
  const raw = metadata(cases), selection = { caseManifestSha256: await digest(raw), caseCount: 2 };
  assert.deepEqual(await admitCaseManifest(raw, selection), cases);
  for (const options of [
    {}, { ...selection, caseManifestSha256: 'A'.repeat(64) },
    { ...selection, caseManifestSha256: '0'.repeat(64) },
    { ...selection, caseCount: 1 }, { ...selection, caseCount: 3 }, { ...selection, caseCount: 0 },
    { ...selection, caseCount: 2049 }, { ...selection, maxCases: 1 },
  ]) await assert.rejects(admitCaseManifest(raw, options));
  for (const candidate of [
    metadata(cases.slice(0, 1)), metadata([...cases, { ...cases[1], name: 'extra' }]),
    metadata([{ ...cases[0], name: 'coherently-replaced' }, cases[1]]),
    encode(JSON.stringify(cases, null, 2)), raw.subarray(0, raw.length - 1),
  ]) {
    let dispatched = false;
    const forbidden = async () => { dispatched = true; throw new Error('dispatch must not run'); };
    await assert.rejects(modelConformance(forbidden, candidate, forbidden, selection), /case-manifest pin/);
    assert.equal(dispatched, false, 'changed population reached observation or a named case');
  }
  for (const candidate of [
    encode('[{"name":"a","name":"b"}]'), metadata([{ ...cases[0], extra: true }, cases[1]]),
    metadata([cases[0], cases[0]]), metadata([{ ...cases[0], expected: null }, cases[1]]),
    metadata([{ ...cases[0], operation: 99 }, cases[1]]),
  ]) await assert.rejects(admitCaseManifest(candidate, { ...selection, caseManifestSha256: await digest(candidate) }));
  await assert.rejects(admitCaseManifest(new Uint8Array(MAX_CONTROL + 1), selection), /byte bound/);
  // A separately selected subset is not the original two-case population.
  const subset = metadata(cases.slice(0, 1));
  assert.equal((await admitCaseManifest(subset, { caseManifestSha256: await digest(subset), caseCount: 1 })).length, 1);
});
test('strict metadata rejects ambiguous encodings before typed admission', () => {
  for (const text of ['{"a":1,"\\u0061":2}', '{"a":"\\ud800"}', '{"a":"\\u0000"}', '\ufeff{}', '{}x', '{"a":9007199254740992}', '{"a":1.1}', '{"a":90071992547409920e-1}', '[0,]']) assert.throws(() => strictMetadata(encode(text)), text);
  assert.throws(() => strictMetadata(new Uint8Array([0xff])));
  assert.throws(() => strictMetadata(new Uint8Array(MAX_CONTROL + 1)));
  assert.deepEqual(strictMetadata(encode('{"a":10e-1,"b":-0,"c":9007199254740991}')), { a: 1, b: -0, c: 9007199254740991 });
  assert.throws(() => strictMetadata(encode('['.repeat(66) + '0' + ']'.repeat(66))));
});
test('explicit model payload capacity does not enlarge control admission', () => {
  const value = { revision: 9007199254740991, svg: `<svg><title>é 😀</title><!--${'x'.repeat(MAX_CONTROL)}--></svg>` };
  const bytes = metadata(value);
  assert.deepEqual(strictPayload(bytes, bytes.length), value);
  assert.throws(() => strictMetadata(bytes));
  assert.throws(() => strictPayload(bytes, bytes.length - 1));
  for (const maximum of [undefined, 0, -1, 1.5, Infinity, MAX_BUNDLE + 1]) assert.throws(() => strictPayload(bytes, maximum));
});
test('large model payloads retain decoded-key and scalar rejection', () => {
  const prefix = `{"svg":"${'x'.repeat(MAX_CONTROL)}",`;
  for (const suffix of [
    '"name":1,"\\u006eame":2}',
    '"counter":9007199254740992}',
    '"counter":1.5}',
    '"label":"\\ud800"}',
    '"label":"\\u0000"}',
  ]) assert.throws(() => strictPayload(encode(prefix + suffix), MAX_BUNDLE));
  const invalidUtf8 = encode(prefix + '"label":"?"}');
  invalidUtf8[invalidUtf8.length - 3] = 0xff;
  assert.throws(() => strictPayload(invalidUtf8, MAX_BUNDLE));
});
test('pack/decode retains exact metadata/content and rejects incomplete frames', () => {
  const raw = encode('{ "opaque":true }'), content = new Uint8Array([0, 255, 1]);
  const bundle = packCall(raw, [{ id: 'input', bytes: content }]);
  const decoded = decodeFrame(bundle);
  assert.deepEqual(decoded.metadataBytes, raw); assert.deepEqual(decoded.artifacts.get('input'), content);
  raw.fill(0); content.fill(0); assert.deepEqual(decoded.artifacts.get('input'), new Uint8Array([0, 255, 1]));
  for (let n = 0; n < bundle.length; n++) assert.throws(() => decodeFrame(bundle.subarray(0, n)));
  assert.throws(() => decodeFrame(new Uint8Array([...bundle, 0])));
  assert.throws(() => decodeFrame(new Uint8Array([255, 255, 255, 255])));
  assert.throws(() => packCall(encode('{}'), [{ id: 'a', bytes: content }, { id: 'a', bytes: content }]));
  assert.throws(() => packCall(encode('{}'), [{ id: '../bad%', bytes: content }]));
  assert.throws(() => packCall(encode('{}'), [{ id: 'a', bytes: new Uint8Array(MAX_BUNDLE) }]));
  assert.throws(() => packCall(encode('{}'), Array.from({ length: 1025 }, (_, i) => ({ id: `a${i}`, bytes: content }))));
  const detached = encode('{}'); structuredClone(detached, { transfer: [detached.buffer] });
  assert.throws(() => packCall(detached, []));
  if (typeof SharedArrayBuffer !== 'undefined') assert.throws(() => decodeFrame(new Uint8Array(new SharedArrayBuffer(8))));
});
test('observed identity rejects changed bytes, missing/mixed bindings and unknown identity fields', async () => {
  for (const mode of ['identity', 'content', 'missing', 'mixed', 'extra', 'nullable']) {
    const o = await observed();
    if (mode === 'identity') o.identity.abi = 'foreign';
    if (mode === 'content') o.observations.get('source').bytes = encode('changed');
    if (mode === 'missing') o.observations.delete('numeric_policy');
    if (mode === 'mixed') o.observations.set('model', { binding: { ...o.identity.model, id: 'foreign' }, bytes: o.observations.get('model').bytes });
    if (mode === 'extra' || mode === 'nullable') {
      if (mode === 'extra') o.identity.unknown = true; else delete o.identity.wasm_module;
    }
    await assert.rejects(open(o), undefined, mode);
  }
});
test('admission owns executable snapshot and trap irreversibly closes host', async () => {
  const o = await observed(), promise = open(o);
  o.observations.get('wasm_module').bytes.fill(0); // Original must never become executable after admission.
  const host = await promise;
  assert.equal(host.actionEligible, true);
  const input = packCall(metadata({ model: o.identity }), []);
  await assert.rejects(host.call(1, input, 64), WebAssembly.RuntimeError);
  assert.equal(host.actionEligible, false); await assert.rejects(host.call(1, input, 64)); host.close();
});
test('malformed model metadata does not revoke an admitted executable', async () => {
  const o = await observed(), host = await open(o);
  try {
    const incomplete = structuredClone(o.identity); delete incomplete.source;
    const wrongType = structuredClone(o.identity); wrongType.native_provider.id = 7;
    for (const value of [null, 5, [], {}, { model: null }, { model: [] }, { model: {} }, { model: incomplete }, { model: wrongType }]) {
      const result = await host.call(1, packCall(metadata(value), []), 64);
      assert.equal(result.status, 1); assert.equal(result.written, 0);
      assert.equal(host.actionEligible, true);
    }
    // This inspected adversarial module traps on call: the malformed frames must
    // not have invoked it, and the admitted host must still reach the real VM.
    await assert.rejects(host.call(1, packCall(metadata({ model: o.identity }), []), 64), WebAssembly.RuntimeError);
    assert.equal(host.actionEligible, false);
  } finally { host.close(); }
  const nullable = await open(o);
  try {
    const result = await nullable.call(1, packCall(metadata({ model: { ...o.identity, wasm_module: null } }), []), 64);
    assert.equal(result.status, 5); assert.equal(nullable.actionEligible, false);
  } finally { nullable.close(); }
});
test('ABI inspection rejects export/signature/memory drift and actual version disagreement', async () => {
  inspectModule(boundaryModule());
  for (const options of [{ extraExport: true }, { wrongCallSignature: true }, { pages: 17 }, { maximum: 1025 }]) assert.throws(() => inspectModule(boundaryModule('trap', options)));
  await assert.rejects(open(await observed(boundaryModule('trap', { version: 65535 }))), /ABI version/);
});
test('result framing binds all emitted bytes to real declarations and required outputs', async () => {
  const bytes = encode('opaque domain bytes'), hash = await digest(bytes);
  const declaration = { id: 'output', role: 'model-projection', media_type: 'application/json', profile: binding, kind: 'primary_optional', maximum_bytes: 64 };
  const artifact = { id: 'output', role: declaration.role, media_type: declaration.media_type, profile: binding, bytes: bytes.length, sha256: hash, display_name: null };
  const result = { format: 'regen.model-result/1', disposition: 'completed', state: null, projection: { artifact, schema: binding }, snapshot: null, semantic_changed: false, invalidated_snapshots: [], diagnostics: [] };
  const framed = packCall(metadata(result), [{ id: 'output', bytes }]);
  const decoded = await decodeResult(framed, [declaration]); assert.deepEqual(decoded.artifacts.get('output'), bytes);
  for (const declarations of [[], [{ ...declaration, role: 'foreign' }], [{ ...declaration, maximum_bytes: 1 }], [{ ...declaration, profile: { ...binding, id: 'foreign' } }]]) await assert.rejects(decodeResult(framed, declarations));
  const corrupt = framed.slice(); corrupt[corrupt.length - 1] ^= 1; await assert.rejects(decodeResult(corrupt, [declaration]));
  await assert.rejects(decodeResult(packCall(metadata({ ...result, projection: null }), []), [{ ...declaration, kind: 'primary_required' }]));
  await assert.rejects(decodeResult(packCall(metadata({ ...result, extra: true }), []), []));
});

test('document references retain independent schemas and reconcile identical shared identities', async () => {
  const bytes = encode('opaque observed input'), profile = { ...binding, id: 'grammar' }, schema = { ...binding, id: 'domain-schema' };
  const artifact = { id: 'input', role: 'model-input', media_type: 'application/json', profile,
    bytes: bytes.length, sha256: await digest(bytes), display_name: null };
  const document = { artifact, schema };
  const result = { format: 'regen.model-result/1', disposition: 'completed', state: document, projection: document,
    snapshot: null, semantic_changed: false, invalidated_snapshots: [], diagnostics: [] };
  const decoded = await decodeResult(packCall(metadata(result), []), []);
  assert.deepEqual(decoded.metadata.state, document); assert.deepEqual(decoded.metadata.projection, document);
  assert.equal(decoded.artifacts.has('input'), false);
  const changed = { ...document, artifact: { ...artifact, sha256: '2'.repeat(64) } };
  await assert.rejects(decodeResult(packCall(metadata({ ...result, projection: changed }), []), []));
  const declaration = { id: 'output', role: 'model-projection', media_type: 'application/json', profile,
    kind: 'primary_optional', maximum_bytes: 64 };
  const output = { artifact: { ...artifact, id: declaration.id, role: declaration.role }, schema };
  const emitted = await decodeResult(packCall(metadata({ ...result, state: null, projection: output }),
    [{ id: 'output', bytes }]), [declaration]);
  assert.deepEqual(emitted.artifacts.get('output'), bytes);
});

test('uppercase artifact MIME tokens cannot enter accepted emitted results', async () => {
  const bytes = encode('opaque bytes');
  for (const media_type of ['Application/json', 'application/Json']) {
    const artifact = { id: 'output', role: 'model-projection', media_type, profile: binding,
      bytes: bytes.length, sha256: await digest(bytes), display_name: null };
    const result = { format: 'regen.model-result/1', disposition: 'completed', state: null,
      projection: { artifact, schema: binding }, snapshot: null, semantic_changed: false, invalidated_snapshots: [], diagnostics: [] };
    const declaration = { id: artifact.id, role: artifact.role, media_type, profile: binding, kind: 'primary_optional', maximum_bytes: 64 };
    await assert.rejects(decodeResult(packCall(metadata(result), [{ id: 'output', bytes }]), [declaration]));
  }
});
