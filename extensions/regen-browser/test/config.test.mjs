// SPDX-License-Identifier: Apache-2.0
import test from 'node:test';
import assert from 'node:assert/strict';
import { validateConfig, resourcePath, declarations } from '../src/config.mjs';
import { sha256, encode } from '../src/data.mjs';
import { LIMITS } from '../src/wire.mjs';
import { BROWSER_ARGUMENTS, checkPolicy, observe } from '../src/browser.mjs';
function fixture() {
  const html = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" id="shape"/>');
  const artifact = { id: 'document', role: 'browser-resource', media_type: 'image/svg+xml', bytes: html.length, sha256: sha256(html) };
  const config = {
    format: 'regen.browser-config/1', entry: '/shape.svg',
    resources: [{ path: '/shape.svg', artifact_id: 'document', kind: 'document', media_type: artifact.media_type, bytes: artifact.bytes, sha256: artifact.sha256 }],
    viewport: { width: 200, height: 120, device_scale: 1 },
    environment: { browser: { product: 'selected-product', revision: 'selected-revision', protocolVersion: 'selected-protocol', jsVersion: 'selected-js' }, runtime: process.version, locale: 'en-US', timezone: 'UTC', color_scheme: 'light', reduced_motion: 'no-preference' },
    targets: [{ id: 'shape', selector: '#shape', properties: ['fill', 'opacity'] }], animations: [], sample_ms: 250,
    readiness: { condition: 'fonts-images-document', timeout_ms: 1000 }, script_mode: 'deny', font_policy: 'supplied_only',
    outputs: [{ role: 'environment', type: 'environment', target: null }, { role: 'styles', type: 'styles', target: null }],
  };
  const inv = { resources: { resources: [{ artifact }] }, expected_outputs: [] };
  const bodies = new Map([['document', html]]);
  return { config, inv, bodies };
}
test('declared resource bytes, inventory, media and hash all agree', () => {
  const { config, inv, bodies } = fixture(); const selected = validateConfig(config, inv, bodies, LIMITS);
  assert.deepEqual(selected.get('/shape.svg').body, bodies.get('document'));
  for (const mutate of [
    c => { c.resources[0].sha256 = '0'.repeat(64); },
    c => { c.resources[0].bytes++; },
    c => { c.resources[0].artifact_id = 'ambient'; },
    c => { c.resources[0].media_type = 'text/html'; },
  ]) {
    const changed = structuredClone(config); mutate(changed); assert.throws(() => validateConfig(changed, inv, bodies, LIMITS), error => error.code === 'resource_identity');
  }
  bodies.set('document', Buffer.from('changed')); assert.throws(() => validateConfig(config, inv, bodies, LIMITS), error => error.code === 'resource_identity');
});
test('ambient paths, aliases, queries and external schemes cannot become resources', () => {
  for (const path of ['file:///etc/data', 'https://example.invalid/x', '/../x', '/a/./b', '/a//b', '/a?x=1', '/a#x', '/a%2fb', '//server/x', '/a\\b']) assert.throws(() => resourcePath(path));
  assert.equal(resourcePath('/assets/font-1.woff2'), '/assets/font-1.woff2');
});
test('unknown config fields, duplicate resource paths and unselected scripts reject', () => {
  const { config, inv, bodies } = fixture();
  assert.throws(() => validateConfig({ ...config, arbitrary_command: 'not accepted' }, inv, bodies, LIMITS), error => error.code === 'closed_object');
  const duplicated = structuredClone(config); duplicated.resources.push({ ...duplicated.resources[0] });
  assert.throws(() => validateConfig(duplicated, inv, bodies, LIMITS), error => error.code === 'resource_duplicate');
  const script = structuredClone(config); script.resources[0].kind = 'script';
  assert.throws(() => validateConfig(script, inv, bodies, LIMITS), error => error.code === 'script_not_selected');
});
test('animation/target/output selection cannot silently narrow missing populations', () => {
  const { config, inv, bodies } = fixture();
  const missing = structuredClone(config); missing.animations.push({ target: 'absent', name: 'fade' });
  assert.throws(() => validateConfig(missing, inv, bodies, LIMITS), error => error.code === 'animation_target');
  const duplicate = structuredClone(config); duplicate.targets.push(structuredClone(duplicate.targets[0]));
  assert.throws(() => validateConfig(duplicate, inv, bodies, LIMITS), error => error.code === 'target_identity');
  const noReport = structuredClone(config); noReport.outputs[0].type = 'png'; noReport.outputs[0].target = 'shape';
  assert.throws(() => validateConfig(noReport, inv, bodies, LIMITS), error => error.code === 'required_observations');
  const extra = structuredClone(config); extra.outputs.push({ role: 'styles', type: 'svg', target: 'shape' });
  assert.throws(() => validateConfig(extra, inv, bodies, LIMITS), error => error.code === 'output_selection');
});
test('output bytes require exact expected role, media, kind and cardinality declarations', () => {
  const { config, inv, bodies } = fixture();
  const profile = { id: 'selected-profile', version: '1.0.0', sha256: 'a'.repeat(64) };
  for (const output of config.outputs) {
    const d = { id: output.role, role: output.role, kind: output.type === 'environment' ? 'report' : 'primary_required', media_type: 'application/json', profile, maximum_bytes: 8192 };
    const bytes = encode(d); bodies.set('declare-' + output.role, bytes);
    inv.resources.resources.push({ artifact: { id: 'declare-' + output.role, role: 'output-declaration' } });
    inv.expected_outputs.push({ role: d.role, kind: d.kind, minimum: 1, maximum: 1 });
  }
  assert.equal(declarations(inv, bodies, config, LIMITS).length, 2);
  inv.expected_outputs[0].minimum = 0;
  assert.throws(() => declarations(inv, bodies, config, LIMITS), error => error.code === 'expected_output');
});

test('fixed browser launch does not disable security or smuggle writable authority', () => {
  assert.ok(BROWSER_ARGUMENTS.includes('--remote-debugging-pipe'));
  for (const flag of BROWSER_ARGUMENTS) {
    assert.doesNotMatch(flag, /no-sandbox|disable-(?:web-security|site-isolation|setuid-sandbox|component-update)|ignore-certificate|CertificateTransparency|use-mock-keychain|password-store=basic/);
    assert.doesNotMatch(flag, /remote-debugging-port|user-data-dir|disk-cache-dir|user-agent/);
  }
});

test('profile and complete output maxima reserve one finite spool budget before browser launch', async () => {
  await assert.rejects(observe({ profile_spool_bytes: 1 }, {}, new Map(), [{ maximum_bytes: LIMITS.spool_bytes }], {}, LIMITS, new AbortController()), error => error.code === 'profile_output_spool_reservation');
});

test('read-only native selections reject as unsupported before any browser/runtime path probe', async () => {
  const policy = {
    format: 'regen.browser-launch/1',
    browser: { path: '/not-opened/browser', bytes: 0, sha256: '0'.repeat(64) },
    runtime: { path: '/not-opened/node', bytes: 0, sha256: '0'.repeat(64) },
    members: [], environment: {}, work_root: '/not-opened/work', profile_spool_bytes: 1,
    native_policy: process.platform === 'darwin' ? 'macos-seatbelt/4' : 'linux-landlock-seccomp/2',
  };
  await assert.rejects(checkPolicy(policy, LIMITS), error => error.disposition === 'unsupported' && ['native_platform', 'native_writable_profile_unavailable'].includes(error.code));
  await assert.rejects(checkPolicy({ ...policy, native_policy: 'macos-seatbelt/3' }, LIMITS), error => error.code === 'native_policy');
});
