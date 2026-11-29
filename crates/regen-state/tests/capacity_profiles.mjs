// Capacity/framing regressions only. No model execution or authenticated delivery is claimed.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { capacityProfile, DEFAULT_CAPACITY, draftRecoveryBytes, packCall, decodeFrame } from '../browser/bundle.mjs';
const large = 'regen.model-capacity.large/1';
for (const [id, name] of [[DEFAULT_CAPACITY, 'bounded-v1'], [large, 'large-v1']]) {
  const native = JSON.parse(await readFile(new URL(`../src/capacity/${name}.json`, import.meta.url)));
  const browser = capacityProfile(id);
  for (const field of Object.keys(browser)) assert.equal(native[field], browser[field], `native/browser profile field ${field}`);
  assert.equal(native.call_accounted_memory_bytes, 268435456);
  assert.equal(native.host_working_memory_ceiling_bytes, native.wasm_maximum_pages * 65536);
  assert.equal(native.candidate_selects_profile, false);
  assert.equal(native.capacity_is_rss_guarantee, false);
}
assert.throws(() => capacityProfile('candidate-large'));
assert.equal(draftRecoveryBytes(), 10747908);
assert.equal(draftRecoveryBytes(large), 211025924);
const encode = text => new TextEncoder().encode(text);
const body = new Uint8Array(9 * 1048576), artifacts = [{ id: 'payload', bytes: body }];
const candidateMetadata = encode(JSON.stringify({ capacityProfile: large }));
assert.throws(() => packCall(candidateMetadata, artifacts)); // Candidate bytes cannot opt in.
const frame = packCall(encode('{}'), artifacts, large);
assert.throws(() => decodeFrame(frame));
assert.equal(decodeFrame(frame, large).artifacts.get('payload').length, body.length);
assert.throws(() => packCall(new Uint8Array(1048577), [], large)); // Controls are not payloads.
console.log(JSON.stringify({ capacity_records_match: true, defaults_unchanged: true, trusted_opt_in_only: true, authenticated_delivery: 'not_exercised' }));
