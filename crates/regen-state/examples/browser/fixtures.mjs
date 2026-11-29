// SPDX-License-Identifier: Apache-2.0
// Example-only locators for model_native prepare output. Not a production loader.
import { MAX_CONTROL, DEFAULT_CAPACITY, capacityProfile as selectCapacity, assert, digest, strictMetadata, bytesView, exactKeys, validDigest } from '../../browser/bundle.mjs';
const files = [
  ['model', 'model.json'], ['state_schema', 'state.schema.json'], ['command_schema', 'command.schema.json'],
  ['projection_schema', 'projection.schema.json'], ['snapshot_schema', 'snapshot.schema.json'],
  ['numeric_policy', 'numeric.json'], ['source', 'source.bundle'], ['toolchain', 'toolchain.txt'],
  ['native_provider', 'native.bin'], ['wasm_module', 'model.wasm'], ['dependency_inventory', 'Cargo.lock']
];
export const MAX_FIXTURE_CASES = 2048;
export async function admitCaseManifest(bytes, { caseManifestSha256, caseCount, maxCases = 1024 } = {}) {
  assert(validDigest(caseManifestSha256), 'independent case-manifest pin required');
  assert(Number.isSafeInteger(maxCases) && maxCases > 0 && maxCases <= MAX_FIXTURE_CASES, 'finite fixture bound');
  assert(Number.isSafeInteger(caseCount) && caseCount > 0 && caseCount <= maxCases, 'independent exact case count required');
  const captured = bytesView(bytes, MAX_CONTROL).slice();
  assert(await digest(captured, MAX_CONTROL) === caseManifestSha256, 'fixture case-manifest pin');
  const cases = strictMetadata(captured);
  assert(Array.isArray(cases) && cases.length === caseCount, 'exact fixture count');
  const names = new Set(), file = value => typeof value === 'string' && /^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(value);
  for (const fixture of cases) {
    exactKeys(fixture, ['name', 'operation', 'status', 'input', 'expected']);
    assert(file(fixture.name) && !names.has(fixture.name), 'unique fixture name');
    names.add(fixture.name);
    assert(Number.isInteger(fixture.operation) && fixture.operation >= 1 && fixture.operation <= 5
      && Number.isInteger(fixture.status) && fixture.status >= 0 && fixture.status <= 5
      && file(fixture.input) && (fixture.status === 0 ? file(fixture.expected) : fixture.expected === null), 'fixture metadata');
  }
  return cases;
}
export async function readFixture(locator, maximum = 8388608) {
  const url = new URL(locator, location.href);
  assert(url.origin === location.origin && !url.username && !url.password && !url.hash, 'fixture origin');
  const controller = new AbortController(), timer = setTimeout(() => controller.abort(), 4000);
  let reader;
  try {
    const response = await fetch(url, { cache: 'no-store', credentials: 'omit', mode: 'same-origin', redirect: 'error', signal: controller.signal });
    assert(response.ok && response.body, 'fixture response');
    const length = response.headers.get('content-length');
    assert(length !== null && /^(0|[1-9][0-9]*)$/.test(length), 'fixture length required');
    const n = Number(length); assert(Number.isSafeInteger(n) && n <= maximum, 'fixture byte bound');
    const out = new Uint8Array(n); let p = 0; reader = response.body.getReader();
    while (true) { const { done, value } = await reader.read(); if (done) break; assert(value.length <= n - p, 'fixture overrun'); out.set(value, p); p += value.length; }
    assert(p === n, 'fixture truncation'); return out;
  } finally { await reader?.cancel().catch(() => {}); clearTimeout(timer); controller.abort(); }
}
export async function observeFixtures(identityURL, pin, read = readFixture, { capacityProfile = DEFAULT_CAPACITY } = {}) {
  const profile = selectCapacity(capacityProfile);
  assert(typeof pin === 'string' && /^[0-9a-f]{64}$/.test(pin), 'independent identity pin required');
  const identityBytes = await read(identityURL, MAX_CONTROL);
  assert(await digest(identityBytes) === pin, 'fixture identity pin');
  const identity = strictMetadata(identityBytes), observations = new Map();
  let total = identityBytes.length;
  for (const [field, file] of files) {
    const maximum = Math.min(profile.observations_bytes - total,
      profile.id === DEFAULT_CAPACITY ? profile.observations_bytes : profile.resource_bytes);
    const bytes = await read(new URL(file, identityURL), maximum);
    assert(bytes.length <= maximum, 'fixture observation byte bound');
    total += bytes.length; observations.set(field, { binding: identity[field], bytes });
  }
  const common = await read(new URL('common.schema.json', identityURL), MAX_CONTROL);
  const identityArtifact = { id: 'fixture-model-identity', role: 'model-identity', media_type: 'application/json',
    profile: { id: 'urn:regen:contract:common:1', version: '1.0.0', sha256: await digest(common) },
    bytes: identityBytes.length, sha256: pin, display_name: null };
  return { identityBytes, identityArtifact, observations };
}
