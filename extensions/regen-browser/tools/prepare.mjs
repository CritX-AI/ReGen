// SPDX-License-Identifier: Apache-2.0
// Hashes supplied installed bytes; no browser execution/install,
// runtime discovery, PATH search, shell, network or package-manager invocation.
import { mkdir, writeFile, copyFile, realpath, lstat, readdir } from 'node:fs/promises';
import { resolve, join, dirname, isAbsolute } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { need, closed, boundFile, fileIdentity, encode, decode, sha256 } from '../src/data.mjs';
import { LIMITS } from '../src/wire.mjs';
import metadata from '../package.json' with { type: 'json' };
const execute = promisify(execFile);
const source = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const FILES = ['src/adapter.mjs', 'src/data.mjs', 'src/wire.mjs', 'src/config.mjs', 'src/cdp.mjs', 'src/browser.mjs', 'schemas/config.schema.json', 'schemas/environment.schema.json', 'schemas/octets.schema.json', 'profiles/octets.txt', 'fixtures/vector.html', 'fixtures/palette.css', 'fixtures/stall.js', 'README.md', 'LICENSE', 'NOTICE', 'package.json'];
const binding = (id, bytes) => ({ id, version: '1.0.0', sha256: sha256(bytes) });
function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') return Object.fromEntries(Object.keys(value).sort().map(k => [k, canonical(value[k])]));
  return value;
}
export async function prepare(selectionPath, output, regen) {
  need(isAbsolute(selectionPath) && isAbsolute(output) && isAbsolute(regen), 'absolute_parent_paths');
  const selected = decode(await boundFile(selectionPath, 131072), 131072);
  closed(selected, ['format', 'browser', 'browser_version', 'runtime_inventory', 'browser_environment', 'work_root', 'native_policy', 'address_space_bytes', 'profile_spool_bytes']);
  need(selected.format === 'regen.browser-selection/1', 'selection_version');
  need(await realpath(selected.browser) === selected.browser && await realpath(regen) === regen, 'canonical_executables');
  need((await lstat(selected.work_root)).isDirectory() && await realpath(selected.work_root) === selected.work_root && (await readdir(selected.work_root)).length === 0, 'fresh_work_root');
  const native = ({ linux: ['linux-x86_64', 'linux-landlock-seccomp/2'], darwin: ['macos-arm64', 'macos-seatbelt/3'], win32: ['windows-x86_64', 'windows-job-trusted/1'] })[process.platform];
  need(native && selected.native_policy === native[1], 'selected_native_profile');
  need(process.platform === 'darwin' ? process.arch === 'arm64' : process.arch === 'x64', 'native_architecture');
  const policyIsolation = process.platform === 'win32' ? 'trusted_in_process' : 'confined_process';
  need(process.platform === 'win32' ? selected.address_space_bytes === null : Number.isSafeInteger(selected.address_space_bytes) && selected.address_space_bytes >= LIMITS.memory_bytes && selected.address_space_bytes <= (process.platform === 'darwin' ? 32 : 8) * 2 ** 30, 'selected_address_space');
  const inventory = decode(await boundFile(selected.runtime_inventory, 131072), 131072);
  need(Array.isArray(inventory) && inventory.length <= 64, 'explicit_runtime_inventory');
  const runtime = await realpath(process.execPath), browser = selected.browser;
  const runtimeIdentity = await fileIdentity(runtime), browserIdentity = await fileIdentity(browser);
  const held = [];
  for (const member of inventory) {
    closed(member, ['id', 'path', 'kind']);
    need(['runtime', 'asset'].includes(member.kind), 'runtime_inventory_kind');
    held.push({ ...member, ...await fileIdentity(member.path) });
  }
  need(new Set(held.map(m => m.path)).size === held.length && new Set(held.map(m => m.id)).size === held.length, 'runtime_inventory_duplicates');
  await mkdir(output, { mode: 0o700 });
  const install = join(output, 'extension');
  for (const file of FILES) {
    const dest = join(install, file); await mkdir(dirname(dest), { recursive: true, mode: 0o700 }); await copyFile(join(source, file), dest);
  }
  const configSchema = await boundFile(join(install, 'schemas/config.schema.json'), 131072);
  const resultSchema = await boundFile(join(install, 'schemas/environment.schema.json'), 131072);
  const parseSchema = await boundFile(join(install, 'schemas/octets.schema.json'), 131072);
  const profileBytes = await boundFile(join(install, 'profiles/octets.txt'), 131072);
  const configBinding = binding('urn:regen:browser:config:1', configSchema), resultBinding = binding('urn:regen:browser:environment:1', resultSchema);
  const parseBinding = binding('urn:regen:browser:octets-config:1', parseSchema), octets = binding('regen.browser.observation-octets/1', profileBytes);
  const media = [
    { media_type: 'application/octet-stream', profile: octets }, { media_type: 'application/json', profile: octets },
    { media_type: 'image/png', profile: octets }, { media_type: 'image/svg+xml', profile: octets }, { media_type: 'application/json', profile: resultBinding },
  ];
  const descriptor = {
    format: 'regen.adapter/1', id: 'regen-browser', version: metadata.version, package_sha256: runtimeIdentity.sha256,
    contract_major: 1, minor_min: 0, minor_max: 0,
    operations: [
      { operation: 'transform', inputs: [media[0]], outputs: media.slice(1), config_schema: configBinding, result_schema: resultBinding, determinism: 'environment_bound', inverse_relations: [], limits: LIMITS, required_capabilities: [], streaming: false },
      { operation: 'parse', inputs: media, outputs: [media[0]], config_schema: parseBinding, result_schema: resultBinding, determinism: 'environment_bound', inverse_relations: [], limits: LIMITS, required_capabilities: [], streaming: false },
    ], license_expression: 'Apache-2.0', notices: [], dependencies: [], targets: [native[0]],
  };
  const descriptorPath = join(output, 'browser.descriptor.json'), policyPath = join(output, 'browser.launch.json');
  const descriptorBytes = encode(descriptor); await writeFile(descriptorPath, descriptorBytes, { flag: 'wx' });
  const policy = {
    format: 'regen.browser-launch/1', browser: { path: browser, ...browserIdentity }, runtime: { path: runtime, ...runtimeIdentity }, members: held,
    environment: selected.browser_environment, work_root: selected.work_root, native_policy: selected.native_policy, profile_spool_bytes: selected.profile_spool_bytes,
  };
  await writeFile(policyPath, encode(policy), { flag: 'wx' });
  const members = [
    { path: runtime, kind: 'executable', ...runtimeIdentity }, { path: browser, kind: 'interpreter', ...browserIdentity },
    ...held.map(({ path, kind, bytes, sha256 }) => ({ path, kind, bytes, sha256 })),
  ];
  for (const file of [...FILES.map(f => join(install, f)), descriptorPath, policyPath]) members.push({ path: file, kind: file.endsWith('.mjs') ? (file.endsWith('adapter.mjs') ? 'script' : 'import') : 'asset', ...await fileIdentity(file) });
  need(new Set(members.map(m => m.path)).size === members.length, 'closure_duplicates');
  const registration = {
    format: 'regen.local-executable/2', adapter_id: 'regen-browser', executable: runtime,
    argv: ['--no-addons', '--disable-proto=throw', '--max-old-space-size=64', join(install, 'src/adapter.mjs'), '--descriptor', descriptorPath, '--launch-policy', policyPath],
    descriptor_sha256: sha256(descriptorBytes), target: native[0], isolation: selected.native_policy, address_space_bytes: selected.address_space_bytes,
    members: members.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0),
  };
  await writeFile(join(output, 'browser.registration.json'), encode(registration), { flag: 'wx' });
  // The existing already-built facade is used only for inert identity/metadata.
  async function host(...args) {
    const result = await execute(regen, [...args, '--root', output, '--json'], { env: {}, timeout: 30000, maxBuffer: 2097152, windowsHide: true });
    return decode(Buffer.from(result.stdout), 2097152);
  }
  await copyFile(regen, join(output, 'host-package.bin'));
  const metadata = await host('compiled-descriptor', '--package', 'host-package.bin');
  await writeFile(join(output, 'host-descriptor.json'), metadata.descriptor_utf8, { flag: 'wx' });
  await writeFile(join(output, 'host-runtime.json'), encode({ isolation: 'trusted_in_process', qualification: 'not_run', custody: 'explicit_local_parent_not_independently_qualified' }), { flag: 'wx' });
  const external = await host('executable-identity', '--registration', 'browser.registration.json', '--adapter-descriptor', 'browser.descriptor.json');
  const implementation = Object.fromEntries(['adapter_id', 'version', 'package_sha256', 'descriptor_sha256', 'runtime_closure'].map(k => [k, external[k]]));
  const commonBytes = Buffer.from(metadata.common_schema_utf8), common = binding('urn:regen:contract:common:1', commonBytes);
  const sources = [], resources = [];
  async function artifact(id, role, bytes, profile, media_type = 'application/json', resource = true, kind = 'data') {
    const file = id + '.bytes'; await writeFile(join(output, file), bytes, { flag: 'wx' }); sources.push([id, file]);
    const artifact = { id, role, media_type, profile, bytes: bytes.length, sha256: sha256(bytes), display_name: null };
    if (resource) resources.push({ logical_id: id, artifact, kind, base: null }); return artifact;
  }
  const input = await artifact('observation-request', 'input', Buffer.alloc(0), octets, 'application/octet-stream', false);
  const document = await artifact('vector-document', 'browser-resource', await boundFile(join(install, 'fixtures/vector.html'), 1048576), octets, 'text/html');
  const stylesheet = await artifact('vector-palette', 'browser-resource', await boundFile(join(install, 'fixtures/palette.css'), 1048576), octets, 'text/css');
  const config = {
    format: 'regen.browser-config/1', entry: '/vector.html',
    resources: [
      { path: '/vector.html', artifact_id: document.id, kind: 'document', media_type: document.media_type, bytes: document.bytes, sha256: document.sha256 },
      { path: '/palette.css', artifact_id: stylesheet.id, kind: 'style', media_type: stylesheet.media_type, bytes: stylesheet.bytes, sha256: stylesheet.sha256 },
    ], viewport: { width: 200, height: 120, device_scale: 1 },
    environment: { browser: selected.browser_version, runtime: process.version, locale: 'en-US', timezone: 'UTC', color_scheme: 'light', reduced_motion: 'no-preference' },
    targets: [
      { id: 'sample', selector: '#sample', properties: ['color', 'fill', 'opacity', 'transform'] },
      { id: 'tile', selector: '#tile', properties: ['color', 'fill', 'opacity', 'transform'] },
    ], animations: [{ target: 'tile', name: 'fade' }], sample_ms: 250,
    readiness: { condition: 'fonts-images-document', timeout_ms: 10000 }, script_mode: 'deny', font_policy: 'supplied_only',
    outputs: [{ role: 'styles', type: 'styles', target: null }, { role: 'environment', type: 'environment', target: null }, { role: 'preview-png', type: 'png', target: 'sample' }, { role: 'snapshot-svg', type: 'svg', target: 'sample' }],
  };
  const configArtifact = await artifact('browser-config', 'configuration', encode(config), configBinding);
  const parseConfig = await artifact('browser-octets-config', 'parser-configuration', encode({ format: 'regen.browser-octets/1', grammar: 'finite_octets' }), parseBinding);
  for (const [id, bytes, profile] of [['browser-config-schema', configSchema, configBinding], ['browser-result-schema', resultSchema, resultBinding], ['browser-parser-schema', parseSchema, parseBinding], ['browser-octets-profile', profileBytes, octets], ['common-schema', commonBytes, common]]) await artifact(id, 'schema', bytes, profile, id === 'browser-octets-profile' ? 'text/plain' : 'application/json', true, 'schema');
  const parser = profile => ({ implementation, operation: 'parse', profile, config: { artifact: parseConfig, schema: parseBinding } });
  const policyDocument = {
    dimensions: ['format_validity'], equivalence: { id: octets, object_order: 'significant', number: 'exact_spelling', negative_zero: 'distinct', nan: 'unsupported', unicode: 'scalar_exact', absence: 'distinct_from_null', record_order: 'significant', multiplicity: 'preserved', trivia: 'significant', datetime: 'typed_components', allowed_losses: [] },
    inverse_mode: 'primary_output_only', inverse: null, comparator: null, extractor: parser(octets), expected_relation: null, isolation: policyIsolation, payload_disclosure_required: false,
  };
  await artifact('browser-evaluation-policy', 'evaluation-policy', encode(policyDocument), common);
  await artifact('browser-octets-validator', 'format-validator', encode(parser(octets)), common);
  await artifact('browser-environment-validator', 'format-validator', encode(parser(resultBinding)), common);
  const outputs = [], destinations = [];
  for (const output of config.outputs) {
    const report = output.type === 'environment', kind = report ? 'report' : 'primary_required';
    const media_type = ({ environment: 'application/json', styles: 'application/json', png: 'image/png', svg: 'image/svg+xml' })[output.type];
    const profile = report ? resultBinding : octets;
    const declaration = { id: output.role, role: output.role, media_type, profile, kind, maximum_bytes: output.type === 'png' ? 524288 : 32768 };
    await artifact('declare-' + output.role, 'output-declaration', encode(declaration), common);
    outputs.push({ role: output.role, kind, minimum: 1, maximum: 1, media_profiles: [{ media_type, profile }] });
    destinations.push({ artifact_id: output.role, relative_path: output.role + ({ png: '.png', svg: '.svg', environment: '.json', styles: '.json' })[output.type] });
  }
  const resourceSet = { format: 'regen.resources/1', resolution: 'portable-relative-exact/1', resources };
  resourceSet.closure_sha256 = sha256(Buffer.concat([Buffer.from('regen.resources/1\n'), encode(canonical(resourceSet)), Buffer.from('\n')]));
  const plan = { format: 'regen.build-plan/1', inputs: [input], nodes: [{ id: 'browser-observation', kind: 'adapter', operation: { implementation, operation: 'transform', profile: octets, config: { artifact: configArtifact, schema: configBinding } }, inputs: [{ artifact_id: input.id, role: 'input' }], resources: resourceSet, outputs, depends_on: [] }], destinations, limits: LIMITS };
  await writeFile(join(output, 'browser-plan.json'), encode(plan), { flag: 'wx' });
  const argv = [regen, 'executable-build', '--root', output, '--plan', 'browser-plan.json', '--request', 'browser-observation', '--package', 'host-package.bin', '--descriptor', 'host-descriptor.json', '--runtime-closure', 'host-runtime.json', '--registration', 'browser.registration.json', '--adapter-descriptor', 'browser.descriptor.json', '--adapter', 'regen-browser', '--output', 'observation-output', '--json'];
  for (const [id, file] of sources) argv.push('--source', id + '=' + file);
  await writeFile(join(output, 'consumer-argv.json'), encode(argv), { flag: 'wx' });
  await writeFile(join(output, 'preparation.json'), encode({ execution: 'not_run', qualification: 'not_run', native_profile: selected.native_policy, writable_profile_supported: process.platform === 'win32', limitations: ['Runtime inventory completeness is the caller/native profile responsibility, not inferred from this list.', 'Existing Linux/macOS profiles deny required writable scratch; Windows Job is not filesystem/network isolation.', 'Native/external work-root disk quota is required for a hard spool ceiling; Chromium cache flags alone are advisory.', 'A new reviewed scratch-capable host profile is required; no registration write is such a grant.'], runtime: runtimeIdentity, browser: browserIdentity, descriptor: { bytes: descriptorBytes.length, sha256: sha256(descriptorBytes) } }), { flag: 'wx' });
  return { preparation: 'not_executed', argv_file: join(output, 'consumer-argv.json'), native_profile: selected.native_policy };
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { need(process.argv.length === 5, 'usage_selection_output_regen'); console.log(JSON.stringify(await prepare(...process.argv.slice(2)))); }
  catch (error) { console.error(error.code ?? 'preparation_failed'); process.exitCode = 1; }
}
