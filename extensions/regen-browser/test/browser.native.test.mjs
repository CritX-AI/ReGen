// SPDX-License-Identifier: Apache-2.0
// Opt-in real installed-runtime + ordinary compiled-facade tests, never downloads.
// A missing prerequisite skips this cell; an explicitly selected broken cell FAILS.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, writeFile, mkdir, stat } from 'node:fs/promises';
import { join, isAbsolute } from 'node:path';
import { prepare } from '../tools/prepare.mjs';
import { consume } from '../tools/run.mjs';
import { sha256, encode } from '../src/data.mjs';
const selected = process.env.REGEN_BROWSER_SELECTION;
const host = process.env.REGEN_BROWSER_HOST;
const root = process.env.REGEN_BROWSER_TEST_ROOT;
const enabled = Boolean(selected && host && root);
function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') return Object.fromEntries(Object.keys(value).sort().map(k => [k, canonical(value[k])]));
  return value;
}
async function fixture(name) {
  assert.ok([selected, host, root].every(isAbsolute));
  const selection = JSON.parse(await readFile(selected, 'utf8'));
  const scratch = join(root, name + '-scratch'), out = join(root, name);
  await mkdir(scratch, { mode: 0o700 });
  const selectionPath = join(root, name + '-selection.json');
  await writeFile(selectionPath, encode({ ...selection, work_root: scratch }), { flag: 'wx' });
  await prepare(selectionPath, out, host); return out;
}
async function mutate(out, id, bytes, editConfig = null) {
  const planPath = join(out, 'browser-plan.json'), plan = JSON.parse(await readFile(planPath, 'utf8'));
  const node = plan.nodes[0];
  const artifact = node.resources.resources.find(r => r.artifact.id === id).artifact;
  artifact.bytes = bytes.length; artifact.sha256 = sha256(bytes); await writeFile(join(out, id + '.bytes'), bytes);
  if (editConfig) {
    const config = JSON.parse(await readFile(join(out, 'browser-config.bytes'), 'utf8'));
    editConfig(config, artifact); const configBytes = encode(config);
    await writeFile(join(out, 'browser-config.bytes'), configBytes);
    for (const a of [node.operation.config.artifact, ...node.resources.resources.map(r => r.artifact)]) if (a.id === 'browser-config') { a.bytes = configBytes.length; a.sha256 = sha256(configBytes); }
  }
  const { closure_sha256: _old, ...body } = node.resources;
  node.resources.closure_sha256 = sha256(Buffer.concat([Buffer.from('regen.resources/1\n'), encode(canonical(body)), Buffer.from('\n')]));
  await writeFile(planPath, encode(plan));
}
async function configOnly(out, change) {
  const config = JSON.parse(await readFile(join(out, 'browser-config.bytes'), 'utf8')); change(config);
  const bytes = encode(config);
  // Both the operation binding and resource must carry the renewed identity.
  const path = join(out, 'browser-plan.json'), plan = JSON.parse(await readFile(path, 'utf8')), node = plan.nodes[0];
  await writeFile(join(out, 'browser-config.bytes'), bytes);
  for (const artifact of [node.operation.config.artifact, ...node.resources.resources.map(r => r.artifact)]) if (artifact.id === 'browser-config') { artifact.bytes = bytes.length; artifact.sha256 = sha256(bytes); }
  const { closure_sha256: _old, ...body } = node.resources;
  node.resources.closure_sha256 = sha256(Buffer.concat([Buffer.from('regen.resources/1\n'), encode(canonical(body)), Buffer.from('\n')])); await writeFile(path, encode(plan));
}
async function success(out) {
  const result = await consume(out); assert.equal(result.exit, 0, JSON.stringify(result.observation));
  assert.equal(result.observation.executable_process.exit_code, 0); assert.equal(result.observation.executable_process.stdout_eof, true);
  assert.equal(result.observation.installation.synchronized, true);
  const output = join(out, 'observation-output');
  const styles = JSON.parse(await readFile(join(output, 'styles.json'), 'utf8'));
  const environment = JSON.parse(await readFile(join(output, 'environment.json'), 'utf8'));
  const png = await readFile(join(output, 'preview-png.png')), svg = await readFile(join(output, 'snapshot-svg.svg'), 'utf8');
  assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  assert.match(svg, /<svg/); assert.match(svg, /opacity:\s*0\.25/);
  assert.equal(styles.sample_ms, 250); assert.equal(styles.animations[0].play_state, 'paused'); assert.equal(styles.animations[0].current_time_ms, 250);
  assert.equal(styles.targets.find(t => t.id === 'tile').properties.find(p => p.property === 'opacity').value, '0.25');
  assert.equal(environment.determinism, 'environment_bound'); assert.equal(environment.font_status, 'no_observed_glyphs');
  assert.equal(environment.local_fonts_enabled, false); assert.equal(environment.font_policy, 'supplied_only');
  assert.equal(environment.runtime.version, process.version);
  const plan = JSON.parse(await readFile(join(out, 'browser-plan.json'), 'utf8'));
  assert.deepEqual(environment.implementation, plan.nodes[0].operation.implementation);
  assert.deepEqual(styles.observed_environment.viewport, { width: 200, height: 120, device_scale: 1 });
  assert.equal(environment.source_binding, 'generated_unknown_source_locations');
  assert.equal(environment.resources.every(r => r.requested), true);
  return styles;
}
async function rejected(out, code) {
  const result = await consume(out); assert.notEqual(result.exit, 0);
  assert.ok(JSON.stringify(result.observation).includes(code), 'must reach intended observer failure, not startup failure: ' + JSON.stringify(result.observation));
  await assert.rejects(stat(join(out, 'observation-output')), error => error.code === 'ENOENT');
}
test('real selected browser observations, palette/sample, exact resource denial and limits', { skip: !enabled, timeout: 360000 }, async t => {
  await mkdir(root, { mode: 0o700 });
  await t.test('style + actual paused animation + PNG + SVG + environment', async () => {
    const styles = await success(await fixture('light'));
    assert.equal(styles.targets.find(t => t.id === 'tile').properties.find(p => p.property === 'fill').value, 'rgb(23, 91, 177)');
  });
  await t.test('selected color scheme changes real computed palette', async () => {
    const out = await fixture('dark'); await configOnly(out, c => { c.environment.color_scheme = 'dark'; });
    const styles = await success(out); assert.equal(styles.targets.find(t => t.id === 'tile').properties.find(p => p.property === 'fill').value, 'rgb(239, 133, 49)');
  });
  await t.test('undeclared stylesheet import is denied, never ambient fallback', async () => {
    const out = await fixture('undeclared'); const bytes = Buffer.concat([Buffer.from('@import url("/not-declared.css");\n'), await readFile(join(out, 'vector-palette.bytes'))]);
    await mutate(out, 'vector-palette', bytes, (c, artifact) => { const r = c.resources.find(r => r.artifact_id === artifact.id); r.bytes = artifact.bytes; r.sha256 = artifact.sha256; });
    await rejected(out, 'undeclared_resource_request');
  });
  await t.test('PNG cap rejects before screenshot allocation or any output success', async () => {
    const out = await fixture('cap'); const d = JSON.parse(await readFile(join(out, 'declare-preview-png.bytes'), 'utf8')); d.maximum_bytes = 1;
    await mutate(out, 'declare-preview-png', encode(d)); await rejected(out, 'png_preallocation_cap');
  });
  await t.test('actual environment mismatch is not a successful sample', async () => {
    const out = await fixture('mismatch'); await configOnly(out, c => { c.environment.browser.revision += '-mismatch'; }); await rejected(out, 'browser_version_mismatch');
  });
  await t.test('selected-subtree system font fallback rejects supplied-only claims', async () => {
    const out = await fixture('font-fallback');
    const html = (await readFile(join(out, 'vector-document.bytes'), 'utf8')).replace('</svg>', '<text x="4" y="90" style="font-family:system-ui">Fallback glyphs</text></svg>');
    await mutate(out, 'vector-document', Buffer.from(html), (c, artifact) => { const r = c.resources.find(r => r.artifact_id === artifact.id); r.bytes = artifact.bytes; r.sha256 = artifact.sha256; });
    await rejected(out, 'unresolved_system_font_fallback');
  });
  await t.test('local() font sources cannot masquerade as supplied fonts', async () => {
    const out = await fixture('local-font');
    const html = (await readFile(join(out, 'vector-document.bytes'), 'utf8')).replace('</svg>', '<text x="4" y="90" style="font-family:Borrowed">Local font glyphs</text></svg>');
    await mutate(out, 'vector-document', Buffer.from(html), (c, artifact) => { const r = c.resources.find(r => r.artifact_id === artifact.id); r.bytes = artifact.bytes; r.sha256 = artifact.sha256; });
    const css = Buffer.concat([Buffer.from('@font-face {font-family:Borrowed;src:local("Arial");}\\n'), await readFile(join(out, 'vector-palette.bytes'))]);
    await mutate(out, 'vector-palette', css, (c, artifact) => { const r = c.resources.find(r => r.artifact_id === artifact.id); r.bytes = artifact.bytes; r.sha256 = artifact.sha256; });
    await rejected(out, 'unresolved_system_font_fallback');
  });
  await t.test('sampling deadline reports timeout, not partial output', async () => {
    const out = await fixture('timeout'), planPath = join(out, 'browser-plan.json');
    const bytes = await readFile(join(out, 'extension/fixtures/stall.js'));
    const plan = JSON.parse(await readFile(planPath, 'utf8')), node = plan.nodes[0];
    const script = { id: 'stall-script', role: 'browser-resource', media_type: 'application/javascript', profile: node.operation.profile, bytes: bytes.length, sha256: sha256(bytes), display_name: null };
    await writeFile(join(out, 'stall-script.bytes'), bytes, { flag: 'wx' });
    node.resources.resources.push({ logical_id: script.id, artifact: script, kind: 'data', base: null });
    await writeFile(planPath, encode(plan));
    const argvPath = join(out, 'consumer-argv.json'), argv = JSON.parse(await readFile(argvPath, 'utf8'));
    argv.push('--source', 'stall-script=stall-script.bytes'); await writeFile(argvPath, encode(argv));
    await configOnly(out, c => {
      c.script_mode = 'declared_external_only'; c.readiness.timeout_ms = 300;
      c.resources.push({ path: '/stall.js', artifact_id: script.id, kind: 'script', media_type: script.media_type, bytes: script.bytes, sha256: script.sha256 });
    });
    const html = (await readFile(join(out, 'vector-document.bytes'), 'utf8')).replace('</body>', '<script src="/stall.js"></script></body>');
    await mutate(out, 'vector-document', Buffer.from(html), (c, artifact) => { const r = c.resources.find(r => r.artifact_id === artifact.id); r.bytes = artifact.bytes; r.sha256 = artifact.sha256; });
    await rejected(out, 'sampling_timeout');
  });
});
