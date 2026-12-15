// SPDX-License-Identifier: Apache-2.0
// Explicit local qualification bytes only; no server, package install or model double.
import { open, realpath } from 'node:fs/promises';
import { isAbsolute, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { modelConformance } from '../crates/regen-state/examples/browser/conformance.mjs';
import { observeFixtures, admitCaseManifest } from '../crates/regen-state/examples/browser/fixtures.mjs';
import { DEFAULT_CAPACITY, capacityProfile, assert, digest } from '../crates/regen-state/browser/bundle.mjs';

const args = process.argv.slice(2), options = {}, seen = new Set();
const flags = new Map([['--capacity-profile', 'capacityProfile'], ['--probe-case', 'probeCase'], ['--max-cases', 'maxCases']]);
while (args[0]?.startsWith('--')) {
  const flag = args.shift(), key = flags.get(flag);
  assert(key && !seen.has(flag) && args.length > 0, 'unknown, repeated or incomplete qualification option');
  seen.add(flag); const value = args.shift();
  options[key] = key === 'maxCases' ? Number(value) : value;
}
// This trusted CLI selection precedes reading candidate identity/corpus bytes.
const profile = capacityProfile(options.capacityProfile ?? DEFAULT_CAPACITY);
const [directory, pin, caseManifestSha256, count, ...extra] = args;
assert(directory && pin && caseManifestSha256 && count && extra.length === 0, 'usage: node scripts/check_model.mjs [--capacity-profile PROFILE] [--probe-case NAME] [--max-cases COUNT] QUALIFICATION_DIRECTORY IDENTITY_SHA256 CASE_MANIFEST_SHA256 CASE_COUNT');
assert(/^[1-9][0-9]*$/.test(count), 'exact case count spelling');
Object.assign(options, { caseManifestSha256, caseCount: Number(count) });
const root = await realpath(resolve(directory));
const identityURL = pathToFileURL(resolve(root, 'identity.json'));
const casesURL = pathToFileURL(resolve(root, 'cases/cases.json'));
async function readLocal(locator, maximum = 8388608) {
  const url = new URL(locator);
  assert(url.protocol === 'file:' && !url.search && !url.hash, 'local fixture URL required');
  const path = fileURLToPath(url), selected = await realpath(path), name = relative(root, selected);
  assert(name && !isAbsolute(name) && name !== '..' && !name.startsWith(`..${sep}`) && selected === path, 'fixture escapes selected root or uses a symlink');
  const file = await open(selected, 'r');
  try {
    const before = await file.stat();
    assert(before.isFile() && Number.isSafeInteger(before.size) && before.size <= maximum, 'fixture byte bound');
    const bytes = new Uint8Array(before.size);
    let offset = 0;
    while (offset < bytes.length) {
      const { bytesRead } = await file.read(bytes, offset, bytes.length - offset, null);
      assert(bytesRead > 0, 'fixture truncation');
      offset += bytesRead;
    }
    const { bytesRead } = await file.read(new Uint8Array(1), 0, 1, null), after = await file.stat();
    assert(bytesRead === 0 && before.size === after.size && before.mtimeMs === after.mtimeMs && before.ctimeMs === after.ctimeMs, 'fixture changed during capture');
    return bytes;
  } finally { await file.close(); }
}
const manifestBytes = await readLocal(casesURL, 1048576);
const { cases, observations, observed } = await modelConformance(
  () => observeFixtures(identityURL, pin, readLocal, options), manifestBytes,
  (name, maximum) => readLocal(new URL(name, casesURL), maximum), options);
for (const key of ['source', 'toolchain', 'native_provider', 'dependency_inventory']) {
  assert(observed.observations.has(key), 'qualification requires ' + key);
}
await admitCaseManifest(await readLocal(casesURL, 1048576), options);
assert(await digest(await readLocal(identityURL, 1048576)) === pin, 'fixture identity changed during qualification');
console.log(JSON.stringify({
  format: 'regen.native-wasm-conformance/1', runtime: { node: process.version, v8: process.versions.v8 },
  identity_sha256: pin, capacity_profile: profile.id, capacity_limits: profile,
  case_manifest_sha256: caseManifestSha256, case_count: options.caseCount,
  probe_case: options.probeCase ?? 'meaningful-left', max_cases: options.maxCases ?? 1024,
  fixture_count: cases.length, cases: observations,
  status: 'passed', installed_browser: 'not_performed', worker_lifecycle: 'not_performed',
  scope: 'Actual selected Rust WASM through ModelHost and raw ABI; complete native fixture byte parity. Browser and engine-owner acceptance remain separate.'
}, null, 2));
