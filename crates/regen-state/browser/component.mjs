// SPDX-License-Identifier: Apache-2.0
// Progressive enhancement only. The model owns all transitions and projections.
import { assert, canonical, capacityProfile, decodeResult, digest, MAX_CONTROL,
  packCall, runtimeFields, strictMetadata, validDigest } from './bundle.mjs';
import { ModelWorker } from '../../regen-dev/browser/model-worker.mjs';

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true });
const encode = value => encoder.encode(JSON.stringify(value));
const operations = new Map([['reduce', 2], ['project', 3], ['snapshot', 4], ['classify_change', 5]]);
async function read(url, maximum, expected) {
  assert(url.origin === location.origin && !url.username && !url.password, 'Expected a same-origin resource');
  const response = await fetch(url, { credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000) });
  assert(response.ok && response.body, 'Component resource unavailable');
  const reader = response.body.getReader(), bytes = new Uint8Array(maximum);
  let length = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      assert(value.length <= maximum - length, 'Component resource exceeds byte limit');
      bytes.set(value, length); length += value.length;
    }
  } finally { await reader.cancel(); }
  if (expected) {
    assert(length === maximum, 'Component resource length mismatch');
    assert(await digest(bytes, maximum) === expected, 'Component resource digest mismatch');
  }
  return bytes.subarray(0, length);
}
async function openModel(locator) {
  const base = new URL(locator, location.href);
  const descriptor = strictMetadata(await read(base, MAX_CONTROL));
  assert(descriptor.format === 'regen.component-model/1', 'Unknown model descriptor');
  const { identity, artifacts, common, limits } = descriptor;
  const profile = capacityProfile(descriptor.capacity_profile), observations = new Map();
  let remaining = profile.observations_bytes;
  async function load(ref, initial = false) {
    assert(Number.isSafeInteger(ref.bytes) && ref.bytes > 0 && ref.bytes <= Math.min(remaining, profile.resource_bytes)
      && validDigest(ref.sha256) && /^[a-z0-9_.-]+$/i.test(ref.path), 'Invalid component binding');
    remaining -= ref.bytes;
    // ModelHost verifies the seven runtime bindings in the worker.
    return read(new URL(ref.path, base), ref.bytes, initial ? ref.sha256 : undefined).then(bytes => {
      assert(bytes.length === ref.bytes, 'Component resource length mismatch'); return bytes;
    });
  }
  for (const field of runtimeFields) {
    const ref = artifacts[field];
    assert(identity[field].sha256 === ref.sha256, 'Component manifest mismatch');
    observations.set(field, { binding: identity[field], bytes: await load(ref) });
  }
  const initial = { state: await load(artifacts.initial_state, true),
    snapshot: artifacts.initial_snapshots ? await load(artifacts.initial_snapshots, true) : null };
  const resources = { format: 'regen.resources/1', resolution: 'portable-relative-exact/1', resources: [] };
  const payloads = [], declarations = [];
  const artifact = async (id, role, profileBinding, bytes) => ({ id, role, profile: profileBinding,
    media_type: 'application/json', display_name: null, bytes: bytes.length, sha256: await digest(bytes, profile.resource_bytes) });
  async function resource(id, role, kind, schema, bytes) {
    resources.resources.push({ logical_id: id, artifact: await artifact(id, role, schema, bytes), kind, base: null });
    payloads.push({ id, bytes });
  }
  for (const [field, { binding, bytes }] of observations) {
    if (field !== 'wasm_module') await resource(field.replaceAll('_', '-'), 'model-resource', 'schema', binding, bytes);
  }
  for (const [name, schema] of [['state', identity.state_schema], ['projection', identity.projection_schema],
    ['snapshots', identity.snapshot_schema], ['result', identity.model]]) {
    const declaration = { id: `output-${name}`, role: `model-${name}`, profile: schema, media_type: 'application/json',
      maximum_bytes: profile.resource_bytes, kind: name === 'result' ? 'report' : 'primary_optional' };
    declarations.push(declaration);
    await resource(`declare-${name}`, 'output-declaration', 'data', common, encode(declaration));
  }
  resources.closure_sha256 = await digest(encoder.encode(`regen.resources/1\n${canonical(resources)}\n`));
  const workerURL = new URL('../../regen-dev/browser/model-worker.mjs', import.meta.url);
  const hostURL = new URL('./model-host.mjs', import.meta.url);
  const options = { workerURL, hostURL, capacityProfile: profile.id };
  const client = typeof Worker === 'undefined' && typeof window === 'undefined' && globalThis.process?.versions?.node
    ? await (await import(hostURL.href)).ModelHost.open(identity, observations, options)
    : await ModelWorker.open(identity, observations, options);
  async function call(operation, accepted, command = null) {
    assert(operations.has(operation), 'Unknown model operation');
    const inputs = new Map();
    async function document(id, schema, bytes) {
      if (!bytes) return null;
      const doc = { artifact: await artifact(id, 'model-input', schema, bytes), schema };
      inputs.set(id, { doc, id, bytes }); return doc;
    }
    const call = { format: 'regen.model-call/1', operation, model: identity, resources, limits,
      state: await document('input-state', identity.state_schema, accepted.state),
      prior_snapshot: await document('input-snapshots', identity.snapshot_schema, accepted.snapshot),
      command: await document('input-command', identity.command_schema, command && encode(command)) };
    const frames = [...inputs.values()].map(({ id, bytes }) => ({ id, bytes })).concat(payloads);
    const response = await client.call(operations.get(operation), packCall(encode(call), frames, profile.id));
    assert(response.status === 0, `Model call failed (${response.status})`);
    const result = await decodeResult(response.bytes, declarations, profile.id), meta = result.metadata;
    if (meta.disposition === 'invalid_input') return { invalid: meta.diagnostics.map(d => d.message).join('\n') || 'Invalid input' };
    assert(meta.disposition === 'completed', meta.disposition);
    function resolve(doc) {
      if (!doc) return null;
      const id = doc.artifact.id, input = inputs.get(id);
      if (input) { assert(canonical(input.doc) === canonical(doc), 'Changed input reference'); return input.bytes; }
      assert(result.artifacts.has(id), 'Missing model output'); return result.artifacts.get(id);
    }
    return { state: resolve(meta.state), snapshot: resolve(meta.snapshot), projection: resolve(meta.projection), changed: meta.semantic_changed };
  }
  return { initial, call, close: () => client.close() };
}
function pointer(value, path) {
  assert(path === '' || path.startsWith('/'), 'Expected a JSON pointer');
  for (const part of path.split('/').slice(1)) {
    const key = part.replaceAll('~1', '/').replaceAll('~0', '~');
    assert(value != null && Object.hasOwn(value, key), `Missing projection ${path}`); value = value[key];
  }
  return value == null ? '' : typeof value === 'object' ? JSON.stringify(value) : String(value);
}
function render(nodes, projection) {
  for (const node of nodes) for (const { name, value } of node.attributes) {
    if (name === 'data-regen-text') node.textContent = pointer(projection, value);
    if (name === 'data-regen-value') node.value = pointer(projection, value);
    if (name.startsWith('data-regen-attr-')) {
      const attr = name.slice(16);
      assert(/^(?:aria-[\w-]+|data-[\w-]+|class|title|alt|placeholder|role|disabled|hidden|checked|readonly|required|open)$/.test(attr), 'Unsafe projection attribute');
      const text = pointer(projection, value);
      if (/^(disabled|hidden|checked|readonly|required|open)$/.test(attr)) node.toggleAttribute(attr, text === 'true');
      else node.setAttribute(attr, text);
    }
  }
}
export async function enhance(root) {
  const nodes = [...root.querySelectorAll('*')].filter(n => n.closest('[data-regen-state]') === root);
  const status = text => { for (const n of nodes) if (n.hasAttribute('data-regen-status')) n.textContent = text; };
  const model = await openModel(root.getAttribute('data-regen-state'));
  let accepted = model.initial, busy = false;
  const events = new AbortController();
  async function update(control) {
    if (busy) return;
    busy = true;
    try {
      let next = model.initial;
      if (control?.hasAttribute('data-regen-reset')) for (const n of nodes) if (n.hasAttribute('data-regen-command')) n.removeAttribute('aria-invalid');
      if (control?.hasAttribute('data-regen-command')) {
        const command = Object.create(null);
        for (const input of control.elements || control.form?.elements || []) {
          if (!input.name || input.disabled || ['submit', 'button', 'reset', 'file'].includes(input.type) || (input.type === 'radio' && !input.checked)) continue;
          command[input.name] = input.type === 'checkbox' ? input.checked : ['number', 'range'].includes(input.type) ? input.valueAsNumber : input.value;
        }
        command.kind = control.getAttribute('data-regen-command');
        const operation = control.getAttribute('data-regen-operation') || 'reduce';
        next = await model.call(operation, accepted, command);
        if (next.invalid) { control.setAttribute('aria-invalid', 'true'); status(next.invalid); return; }
        control.removeAttribute('aria-invalid');
        if (operation === 'classify_change') { status(next.changed ? 'Changed' : 'Unchanged'); return; }
      }
      const projected = await model.call('project', next);
      assert(projected.projection, projected.invalid || 'Missing projection');
      render(nodes, JSON.parse(decoder.decode(projected.projection)));
      accepted = next; status('Ready');
    } finally { busy = false; }
  }
  try { await update(); } catch (error) { model.close(); throw error; }
  for (const control of nodes) {
    if (!control.hasAttribute('data-regen-command') && !control.hasAttribute('data-regen-reset')) continue;
    control.addEventListener(control.tagName === 'FORM' ? 'submit' : 'click', event => {
      event.preventDefault(); update(control).catch(error => status(error.message));
    }, { signal: events.signal });
  }
  return { close() { events.abort(); model.close(); } };
}
if (typeof document !== 'undefined') for (const root of document.querySelectorAll('[data-regen-state]')) {
  enhance(root).catch(error => { const status = root.querySelector('[data-regen-status]'); if (status) status.textContent = error.message; });
}
