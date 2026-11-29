// SPDX-License-Identifier: Apache-2.0
import { ModelHost } from '../../browser/model-host.mjs';
import { DEFAULT_CAPACITY, capacityProfile as selectCapacity, canonical, decodeFrame, decodeResult, packCall, strictMetadata, digest } from '../../browser/bundle.mjs';
import { ModelWorker } from '../../../regen-dev/browser/model-worker.mjs';
import { observeFixtures, readFixture, admitCaseManifest, MAX_FIXTURE_CASES } from './fixtures.mjs';
import { workerBoundaries } from '../../../regen-dev/tests/dash_browser/model-worker.browser.mjs';
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const equal = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);
// Qualification-only allocator expectations, matching capacity/{bounded,large}-v1.json
// and wasm.rs. The production host's selected profile owns all transport limits.
const ownedBytes = new Map([[DEFAULT_CAPACITY, 24 * 1048576], ['regen.model-capacity.large/1', 640 * 1048576]]);
function qualificationOptions({ capacityProfile = DEFAULT_CAPACITY, probeCase = 'meaningful-left', maxCases = 1024 } = {}) {
  const profile = selectCapacity(capacityProfile);
  assert(typeof probeCase === 'string' && probeCase.length > 0, 'explicit probe case');
  assert(Number.isInteger(maxCases) && maxCases > 0 && maxCases <= MAX_FIXTURE_CASES, 'finite fixture bound');
  return { profile, probeCase, maxCases };
}
// Shared direct/native parity and raw ABI checks; only byte transport is supplied.
// Every fixture gets a fresh VM. Opening still performs the real host's complete
// observation admission; no identity cache or executable substitute is introduced.
export async function modelConformance(observe, manifestBytes, readCase, options = {}) {
  const { profile, probeCase } = qualificationOptions(options);
  const cases = await admitCaseManifest(manifestBytes, options);
  const valid = cases.find(c => c.name === probeCase);
  assert(valid?.operation === 2 && valid.status === 0 && valid.expected, 'successful reduce probe required');
  // Admission precedes even model observation reads, not only WASM instantiation.
  const observed = await observe();
  const open = () => ModelHost.openObserved(observed.identityBytes, observed.identityArtifact, observed.observations, { capacityProfile: profile.id });
  const observations = [];
  for (const fixture of cases) {
    const input = await readCase(fixture.input, profile.bundle_bytes);
    const expected = fixture.expected ? await readCase(fixture.expected, profile.bundle_bytes) : new Uint8Array();
    const host = await open();
    try {
      // Native exact output size avoids a gratuitous 256MiB output allocation on
      // every LargeV1 case. Independent short/exact-capacity probes follow below.
      const got = await host.call(fixture.operation, input, fixture.expected ? expected.length : 64);
      assert(got.status === fixture.status, `${fixture.name}: expected status ${fixture.status}, got ${got.status}`);
      assert(equal(got.bytes, expected), `${fixture.name}: native/WASM complete output byte mismatch`);
      if (fixture.status === 5) assert(!host.actionEligible, `${fixture.name}: identity mismatch left actions eligible`);
      observations.push({ name: fixture.name, status: got.status, written: got.written, required: got.required });
    } finally { host.close(); }
  }
  const input = await readCase(valid.input, profile.bundle_bytes);
  let host = await open();
  const capacity = await host.call(valid.operation, input, 1);
  assert(capacity.status === 4 && capacity.written === 0 && capacity.required > 1, 'insufficient-capacity semantics');
  const zeroCapacity = await host.call(valid.operation, input, 0);
  assert(zeroCapacity.status === 4 && zeroCapacity.written === 0 && zeroCapacity.required === capacity.required, 'zero-capacity pure probe');
  const first = await host.call(valid.operation, input, capacity.required);
  const second = await host.call(valid.operation, input, capacity.required);
  const nativeExpected = await readCase(valid.expected, profile.bundle_bytes);
  assert(decodeFrame(nativeExpected, profile.id).metadata.semantic_changed === true, 'probe must exercise a meaningful state-changing reduce');
  assert(equal(first.bytes, nativeExpected), 'capacity probes changed actual native consumer outcome');
  assert(first.status === 0 && equal(first.bytes, second.bytes), 'capacity probe/repeated reduce committed state');
  observations.push({ name: 'capacity-pure-repeat', required: capacity.required, status: first.status });
  // Invalid ranges/ownership must not mutate output or result; direct test access disables eligibility.
  const ex = host.adversarialExports;
  // Exercise rejected metadata/resources in the actual module as well as host admission above.
  // Final source/native/WASM/toolchain/dependency hashes are intentionally external host observations.
  for (const fixture of cases.filter(c => c.status !== 0)) {
    const bytes = await readCase(fixture.input, profile.bundle_bytes), size = Math.max(1, bytes.length);
    if (fixture.status === 5 && canonical(decodeFrame(bytes, profile.id).metadata.model) !== canonical(host.identity)) {
      observations.push({ name: `host-only-${fixture.name}`, status: 5, raw_abi: 'not_performed_external_identity_observation' });
      continue;
    }
    const isolated = await open(), ex = isolated.adversarialExports;
    const p = ex.regen_alloc(size) >>> 0, q = ex.regen_alloc(64) >>> 0, r = ex.regen_alloc(8) >>> 0;
    assert(p && q && r, `${fixture.name}: raw allocation`);
    new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
    new Uint8Array(ex.memory.buffer, q, 64).fill(0xa5); new Uint8Array(ex.memory.buffer, r, 8).fill(0x5a);
    const status = ex.regen_call(fixture.operation, p, bytes.length, q, 64, r);
    assert(status === fixture.status, `${fixture.name}: actual module rejection differs`);
    assert(new Uint8Array(ex.memory.buffer, q, 64).every(b => b === 0xa5), `${fixture.name}: raw partial output`);
    if (bytes.length === 0) assert(new Uint8Array(ex.memory.buffer, r, 8).every(b => b === 0x5a), 'empty raw range mutated result');
    else assert(new DataView(ex.memory.buffer).getUint32(r, true) === 0
      && new DataView(ex.memory.buffer).getUint32(r + 4, true) === 0, `${fixture.name}: failed invocation has result lengths`);
    ex.regen_free(p, size); ex.regen_free(q, 64); ex.regen_free(r, 8);
    observations.push({ name: `raw-${fixture.name}`, status });
    isolated.close();
  }
  const ip = ex.regen_alloc(input.length) >>> 0, out = ex.regen_alloc(64) >>> 0, rp = ex.regen_alloc(8) >>> 0;
  assert(ip && out && rp, 'owned allocation');
  new Uint8Array(ex.memory.buffer, ip, input.length).set(input);
  for (const [name, args] of [
    ['alias-output', [valid.operation, ip, input.length, ip, input.length, rp]],
    ['alias-result', [valid.operation, ip, input.length, out, 64, out]],
    ['negative-length', [valid.operation, ip, -1, out, 64, rp]],
    ['zero-input-length', [valid.operation, ip, 0, out, 64, rp]],
    ['negative-capacity', [valid.operation, ip, input.length, out, -1, rp]],
    ['out-of-bounds-output', [valid.operation, ip, input.length, ex.memory.buffer.byteLength - 4, 64, rp]],
    ['out-of-bounds-result', [valid.operation, ip, input.length, out, 64, ex.memory.buffer.byteLength - 4]],
    ['overflow-range', [valid.operation, -8, 32, out, 64, rp]],
    ['allocation-range-overrun', [valid.operation, ip + 8, input.length, out, 64, rp]],
    ['forged-pointer', [valid.operation, 8, input.length, out, 64, rp]]
  ]) {
    new Uint8Array(ex.memory.buffer, out, 64).fill(0xa5); new Uint8Array(ex.memory.buffer, rp, 8).fill(0x5a);
    assert(ex.regen_call(...args) === 1, `${name}: invalid range accepted`);
    assert(new Uint8Array(ex.memory.buffer, out, 64).every(b => b === 0xa5), `${name}: partial output`);
    assert(new Uint8Array(ex.memory.buffer, rp, 8).every(b => b === 0x5a), `${name}: result area changed before range admission`);
    observations.push({ name, status: 1 });
  }
  assert(ex.regen_alloc(0) === 0 && ex.regen_alloc(-1) === 0 && ex.regen_alloc(profile.bundle_bytes + 1) === 0, 'allocation length limits');
  assert(ex.regen_call(99, ip, input.length, out, 64, rp) === 2, 'unknown opcode');
  const mismatchedOperation = valid.operation === 1 ? 2 : 1;
  assert(ex.regen_call(mismatchedOperation, ip, input.length, out, 64, rp) === 1, 'opcode disagrees with selected fixture operation');
  assert(equal(new Uint8Array(ex.memory.buffer, ip, input.length), input), 'invalid calls mutated input');
  // Contained interior/unaligned ranges are legal; only overlapping/unowned/out-of-range areas reject.
  const ibSize = input.length + 16, obSize = first.required + 16;
  const ib = ex.regen_alloc(ibSize) >>> 0, ob = ex.regen_alloc(obSize) >>> 0, rb = ex.regen_alloc(24) >>> 0;
  assert(ib && ob && rb, 'interior buffer allocation');
  new Uint8Array(ex.memory.buffer, ib, ibSize).fill(0x33);
  new Uint8Array(ex.memory.buffer, ib + 8, input.length).set(input);
  for (const cap of [0, first.required - 1, first.required]) {
    new Uint8Array(ex.memory.buffer, ob, obSize).fill(0xa5);
    new Uint8Array(ex.memory.buffer, rb, 24).fill(0x5a);
    const code = ex.regen_call(valid.operation, ib + 8, input.length, cap === 0 ? 0 : ob + 8, cap, rb + 3);
    const results = new DataView(ex.memory.buffer, rb + 3, 8);
    assert(code === (cap < first.required ? 4 : 0), `interior capacity ${cap} status`);
    assert(results.getUint32(0, true) === (code === 0 ? first.required : 0)
      && results.getUint32(4, true) === first.required, 'interior result lengths');
    if (code === 0) assert(equal(new Uint8Array(ex.memory.buffer, ob + 8, first.required), first.bytes), 'interior exact-capacity native output mismatch');
    else assert(new Uint8Array(ex.memory.buffer, ob, obSize).every(b => b === 0xa5), 'interior short-capacity partial output');
    assert(new Uint8Array(ex.memory.buffer, ob, 8).every(b => b === 0xa5)
      && new Uint8Array(ex.memory.buffer, ob + 8 + first.required, 8).every(b => b === 0xa5), 'output buffer guard mutation');
    assert(new Uint8Array(ex.memory.buffer, rb, 3).every(b => b === 0x5a)
      && new Uint8Array(ex.memory.buffer, rb + 11, 13).every(b => b === 0x5a), 'result buffer guard mutation');
    observations.push({ name: `interior-capacity-${cap}`, status: code, required: first.required });
  }
  assert(equal(new Uint8Array(ex.memory.buffer, ib + 8, input.length), input)
    && new Uint8Array(ex.memory.buffer, ib, 8).every(b => b === 0x33)
    && new Uint8Array(ex.memory.buffer, ib + input.length + 8, 8).every(b => b === 0x33), 'interior input/guard mutation');
  ex.regen_free(ib, ibSize); ex.regen_free(ob, obSize); ex.regen_free(rb, 24);
  new Uint8Array(ex.memory.buffer, rp, 8).fill(0x5a);
  assert(ex.regen_call(valid.operation, ib + 8, input.length, out, 64, rp) === 1, 'freed input range accepted');
  assert(new Uint8Array(ex.memory.buffer, rp, 8).every(b => b === 0x5a), 'freed range changed result');
  const reused = ex.regen_alloc(ibSize) >>> 0; assert(reused !== 0, 'allocation after release');
  new Uint8Array(ex.memory.buffer, reused, input.length).set(input);
  assert(ex.regen_call(valid.operation, reused, input.length, out, 64, rp) === 4, 'released capacity not reusable as a new owned buffer');
  assert(new DataView(ex.memory.buffer).getUint32(rp + 4, true) === first.required, 'reuse changed required bytes');
  ex.regen_free(reused, ibSize);
  observations.push({ name: 'free-reallocate-current-ownership', status: 4 });
  ex.regen_free(ip, input.length); ex.regen_free(out, 64); ex.regen_free(rp, 8);
  let trapped = false;
  try { ex.regen_free(ip, input.length); } catch (error) { trapped = error instanceof WebAssembly.RuntimeError; }
  assert(trapped, 'double free must trap');
  observations.push({ name: 'raw-double-free-trap', trapped });
  // Raw exports bypass host.call: observe the VM trap, then explicitly close.
  for (const kind of ['interior', 'wrong-length', 'unowned', 'negative-length']) {
    const isolated = await open(), exports = isolated.adversarialExports;
    const owned = exports.regen_alloc(16) >>> 0; assert(owned !== 0, `${kind}: allocation`);
    const [pointer, length] = kind === 'interior' ? [owned + 8, 8] : kind === 'wrong-length' ? [owned, 8]
      : kind === 'unowned' ? [8, 16] : [owned, -1];
    let failed = false;
    try { exports.regen_free(pointer, length); } catch (error) { failed = error instanceof WebAssembly.RuntimeError; }
    assert(failed, `${kind}: invalid free did not trap`);
    isolated.close();
    observations.push({ name: `raw-free-${kind}-trap`, trapped: failed, disposal: 'explicit_close' });
  }
  host.close();
  host = await open();
  const recovered = await host.call(valid.operation, input, first.required);
  assert(equal(recovered.bytes, first.bytes), 'fresh instance after trap differs');
  observations.push({ name: 'trap-discard-fresh-instance', status: recovered.status });
  const allocated = [], raw = host.adversarialExports, ownedMaximum = ownedBytes.get(profile.id);
  for (let remaining = ownedMaximum; remaining > 0;) {
    const length = Math.min(remaining, profile.bundle_bytes), p = raw.regen_alloc(length) >>> 0;
    assert(p !== 0, `${ownedMaximum}-byte aggregate allocation admission`);
    allocated.push([p, length]); remaining -= length;
  }
  assert(raw.regen_alloc(8) === 0, 'aggregate allocation ceiling');
  for (const [p, length] of allocated) raw.regen_free(p, length);
  observations.push({ name: 'aggregate-owned-allocation-bound', bytes: ownedMaximum, status: 0 });
  const slots = [];
  for (let i = 0; i < 64; i++) { const p = raw.regen_alloc(8); assert(p !== 0, '64 allocation slots'); slots.push(p); }
  assert(raw.regen_alloc(8) === 0, 'allocation slot ceiling');
  for (const p of slots) raw.regen_free(p, 8);
  const pages = raw.memory.buffer.byteLength / 65536; let refusedGrowth = false;
  try { raw.memory.grow(profile.wasm_maximum_pages + 1 - pages); } catch (error) { refusedGrowth = error instanceof RangeError; }
  assert(refusedGrowth && raw.memory.buffer.byteLength === pages * 65536, 'actual memory maximum exceeded');
  observations.push({ name: 'owned-slot-and-actual-memory-ceilings', slots: 64, maximum_pages: profile.wasm_maximum_pages, status: 0 });
  host.close();
  return { observed, cases, observations };
}
export async function conformance(identityUrl, identityPin, casesUrl, selection = {}) {
  const { profile, probeCase, maxCases } = qualificationOptions(selection);
  const selected = { ...selection, capacityProfile: profile.id, probeCase, maxCases };
  const manifestBytes = await readFixture(casesUrl, 1048576);
  const readCase = (name, maximum = profile.bundle_bytes) => readFixture(new URL(name, casesUrl), maximum);
  const { observed, cases, observations } = await modelConformance(
    () => observeFixtures(identityUrl, identityPin, readFixture, selected), manifestBytes, readCase, selected);
  const options = {
    workerURL: new URL('../../../regen-dev/browser/model-worker.mjs', import.meta.url),
    hostURL: new URL('../../browser/model-host.mjs', import.meta.url),
    capacityProfile: profile.id
  };
  for (const fixture of cases) {
    const input = await readCase(fixture.input);
    const worker = await ModelWorker.openObserved(observed.identityBytes, observed.identityArtifact, observed.observations, options);
    try {
      const expected = fixture.expected ? await readCase(fixture.expected) : new Uint8Array();
      const result = await worker.call(fixture.operation, input, { editGeneration: 17, capacity: fixture.expected ? expected.length : 64 });
      assert(result.status === fixture.status && equal(result.bytes, expected), `${fixture.name}: worker/native byte mismatch`);
      assert(result.editGeneration === 17 && result.ticket === 2, 'worker request/edit ticket');
      if (fixture.status === 5) assert(!worker.actionEligible, `${fixture.name}: mismatched worker remained eligible`);
      if (fixture.status === 0) {
        const frame = decodeFrame(input, profile.id);
        const packed = packCall(frame.metadataBytes, [...frame.artifacts].map(([id, bytes]) => ({ id, bytes })), profile.id);
        assert(equal(packed, input), 'packCall changed exact fixture bytes');
        const declarations = frame.metadata.resources.resources.filter(r => r.artifact.role === 'output-declaration')
          .map(r => strictMetadata(frame.artifacts.get(r.artifact.id)));
        await decodeResult(result.bytes, declarations, profile.id);
      }
      observations.push({ name: `worker-${fixture.name}`, status: result.status, ticket: result.ticket });
    } finally { worker.close(); }
  }
  const probe = cases.find(c => c.name === probeCase);
  observations.push(...await workerBoundaries(observed, await readCase(probe.input),
    await readCase(probe.expected), options));
  await admitCaseManifest(await readFixture(casesUrl, 1048576), selected);
  assert(await digest(await readFixture(identityUrl, 1048576)) === identityPin, 'fixture identity changed during qualification');
  return { userAgent: navigator.userAgent, crossOriginIsolated, identity_sha256: identityPin,
    capacity_profile: profile.id, capacity_limits: profile,
    case_manifest_sha256: selected.caseManifestSha256, case_count: selected.caseCount,
    fixture_count: cases.length, max_cases: maxCases, probe_case: probeCase,
    worker_parity: 'actual_all_native_fixtures', worker_lifecycle: 'exercised_selected_profile',
    cases: observations };
}
const params = typeof location === 'undefined' ? null : new URL(location.href).searchParams;
if (params?.has('identity')) {
  const output = document.querySelector('pre');
  try {
    const selected = {};
    if (params.has('capacity-profile')) selected.capacityProfile = params.get('capacity-profile');
    if (params.has('probe-case')) selected.probeCase = params.get('probe-case');
    if (params.has('max-cases')) selected.maxCases = Number(params.get('max-cases'));
    selected.caseManifestSha256 = params.get('case-manifest-sha256');
    selected.caseCount = Number(params.get('case-count'));
    const result = await conformance(new URL(params.get('identity'), location.href), params.get('pin'), new URL(params.get('cases'), location.href), selected);
    output.textContent = JSON.stringify(result, null, 2); document.documentElement.dataset.result = 'passed';
    globalThis.regenConformance = { result };
  } catch (error) {
    output.textContent = String(error.stack || error); document.documentElement.dataset.result = 'failed';
    globalThis.regenConformance = { error: String(error.stack || error) };
  }
}
