// SPDX-License-Identifier: Apache-2.0
// ABI metadata/framing only. Domain documents remain opaque Rust model inputs.
export const MAX_BUNDLE = 8388608;
export const MAX_CONTROL = 1048576;
export const MAX_OBSERVATIONS = 64 * 1048576;
// Explicit trusted embedding policy. No model, call or candidate selects this.
export const DEFAULT_CAPACITY = 'regen.model-capacity.bounded/1';
const capacities = new Map([
  [DEFAULT_CAPACITY, Object.freeze({ id: DEFAULT_CAPACITY, bundle_bytes: 8388608, resource_bytes: 8388608, command_bytes: 1048576, control_bytes: 1048576, observations_bytes: 67108864, shared_payload_bytes: 67108864, wasm_initial_pages: 16, wasm_maximum_pages: 1024, deadline_ms: 5000 })],
  ['regen.model-capacity.large/1', Object.freeze({ id: 'regen.model-capacity.large/1', bundle_bytes: 268435456, resource_bytes: 134217728, command_bytes: 75497472, control_bytes: 1048576, observations_bytes: 268435456, shared_payload_bytes: 268435456, wasm_initial_pages: 16, wasm_maximum_pages: 16384, deadline_ms: 60000 })],
]);
export function capacityProfile(id = DEFAULT_CAPACITY) {
  const profile = capacities.get(id); assert(profile, 'unknown trusted model capacity profile'); return profile;
}
export function draftRecoveryBytes(selectedProfile = DEFAULT_CAPACITY) {
  const p = capacityProfile(selectedProfile); return 4 + 262144 + p.resource_bytes + 1048576 + p.command_bytes;
}
const utf8 = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const encoder = new TextEncoder();
export function assert(condition, message) { if (!condition) throw new Error(message); }
export function bytesView(bytes, maximum = MAX_BUNDLE) {
  assert(bytes instanceof Uint8Array && bytes.buffer instanceof ArrayBuffer
    && !bytes.buffer.resizable, 'owned fixed byte buffer required');
  // Constructing a view rejects detached buffers (including detached empty views).
  new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  assert(bytes.byteLength <= maximum, 'byte bound');
  return bytes;
}
export async function digest(bytes, maximum = MAX_OBSERVATIONS) {
  bytesView(bytes, maximum);
  // SubtleCrypto snapshots the BufferSource before returning its promise.
  return [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))]
    .map(b => b.toString(16).padStart(2, '0')).join('');
}
export function canonical(value) {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  if (value && typeof value === 'object') return `{${Object.keys(value).sort().map(k => `${JSON.stringify(k)}:${canonical(value[k])}`).join(',')}}`;
  return JSON.stringify(value);
}
export function exactKeys(value, keys) {
  assert(value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(k => Object.hasOwn(value, k)), 'closed metadata fields');
}
export const validId = id => typeof id === 'string' && /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(id);
export const validDigest = hash => typeof hash === 'string' && /^[0-9a-f]{64}$/.test(hash);
const validVersion = value => typeof value === 'string' && value.length <= 64
  && /^\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.-]+)?$/.test(value);
export function binding(value) {
  exactKeys(value, ['id', 'version', 'sha256']);
  assert(validId(value.id) && validVersion(value.version) && validDigest(value.sha256), 'binding');
}
export function byteBinding(value) {
  exactKeys(value, ['sha256', 'bytes']);
  assert(validDigest(value.sha256) && Number.isSafeInteger(value.bytes) && value.bytes >= 0 && value.bytes <= 2147483648, 'byte binding');
}
export const runtimeFields = Object.freeze(['model', 'state_schema', 'command_schema',
  'projection_schema', 'snapshot_schema', 'numeric_policy', 'wasm_module']);
const provenance = ['source', 'toolchain', 'native_provider', 'dependency_inventory'];
export const byteFields = new Set(['source', 'wasm_module', 'dependency_inventory']);
export function identityFields(identity) {
  const fields = [...runtimeFields, ...provenance.filter(k => Object.hasOwn(identity, k))];
  exactKeys(identity, [...fields, 'abi']);
  return fields;
}
export function admitModel(identity, observations, profile) {
  const fields = identityFields(identity);
  assert(identity.abi === 'regen.model.linear-memory/1', 'ABI identity unavailable');
  assert(observations instanceof Map && observations.size <= fields.length
    && runtimeFields.every(k => observations.has(k)), 'complete runtime observations required');
  for (const field of fields) (byteFields.has(field) ? byteBinding : binding)(identity[field]);
  let total = encoder.encode(JSON.stringify(identity)).length;
  for (const [field, item] of observations) {
    assert(fields.includes(field), 'unexpected model observation');
    exactKeys(item, ['binding', 'bytes']);
    (byteFields.has(field) ? byteBinding : binding)(item.binding);
    assert(canonical(item.binding) === canonical(identity[field]), 'observed binding join');
    const bytes = bytesView(item.bytes, profile.id === DEFAULT_CAPACITY ? profile.observations_bytes : profile.resource_bytes);
    total += bytes.length;
    assert(total <= profile.observations_bytes, 'aggregate observation byte bound');
    if (byteFields.has(field)) assert(bytes.length === item.binding.bytes, 'observed byte length');
  }
}
export function artifact(value) {
  exactKeys(value, ['id', 'role', 'media_type', 'profile', 'bytes', 'sha256', 'display_name']);
  binding(value.profile);
  assert(validId(value.id) && validId(value.role) && validDigest(value.sha256)
    && Number.isSafeInteger(value.bytes) && value.bytes >= 0 && value.bytes <= 1073741824
    && typeof value.media_type === 'string' && value.media_type.length <= 128
    && /^[a-z0-9][a-z0-9!#$&^_.+\-]*\/[a-z0-9][a-z0-9!#$&^_.+\-]*$/.test(value.media_type)
    && (value.display_name === null || (typeof value.display_name === 'string' && value.display_name.length <= 512
      && [...value.display_name].length <= 256 && !/[\x00-\x1f\x7f/\\]/.test(value.display_name))), 'artifact');
}
// Admission scanner: JSON.parse alone loses duplicate decoded names and accepts lone surrogates.
export function strictMetadata(bytes) {
  return strictJson(bytes, MAX_CONTROL);
}
// Explicit model JSON payloads retain the same scalar/depth/unit rules.
// This is not an arbitrary-format parser or a larger control envelope.
export function strictPayload(bytes, maximum) {
  assert(Number.isSafeInteger(maximum) && maximum > 0 && maximum <= MAX_BUNDLE, 'model payload byte bound');
  return strictJson(bytes, maximum);
}
function strictJson(bytes, maximum) {
  bytesView(bytes, maximum);
  const text = utf8.decode(bytes); let p = 0, units = 0;
  const whitespace = () => { while (p < text.length && /[ \t\r\n]/.test(text[p])) p++; };
  const string = () => {
    assert(text[p] === '"', 'JSON string'); const start = p++;
    while (p < text.length) {
      const c = text[p++];
      if (c === '\\') { assert(p < text.length, 'JSON escape'); p++; }
      else if (c === '"') {
        const value = JSON.parse(text.slice(start, p));
        assert(!value.includes('\0'), 'NUL metadata string');
        for (let i = 0; i < value.length; i++) {
          const c = value.charCodeAt(i);
          if (c >= 0xd800 && c <= 0xdbff) { const low = value.charCodeAt(++i); assert(low >= 0xdc00 && low <= 0xdfff, 'unpaired surrogate'); }
          else assert(c < 0xdc00 || c > 0xdfff, 'unpaired surrogate');
        }
        return value;
      }
    }
    throw new Error('unterminated JSON string');
  };
  const value = depth => {
    if (depth > 64 || ++units > 1000000) { const error = new Error('metadata depth/unit bound'); error.status = 3; throw error; }
    whitespace(); const c = text[p];
    if (c === '"') { string(); return; }
    if (c === '{') {
      p++; whitespace(); const names = new Set();
      if (text[p] === '}') { p++; return; }
      while (true) {
        whitespace(); const key = string(); assert(!names.has(key), 'duplicate JSON field'); names.add(key);
        whitespace(); assert(text[p++] === ':', 'JSON colon'); value(depth + 1); whitespace();
        const separator = text[p++]; if (separator === '}') return; assert(separator === ',', 'JSON object separator');
      }
    }
    if (c === '[') {
      p++; whitespace(); if (text[p] === ']') { p++; return; }
      while (true) { value(depth + 1); whitespace(); const separator = text[p++]; if (separator === ']') return; assert(separator === ',', 'JSON array separator'); }
    }
    const token = /^(?:null|true|false|-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?)/.exec(text.slice(p));
    assert(token, 'JSON scalar');
    // Metadata counters must be exact mathematical integers; never round through f64.
    if (/^-?\d/.test(token[0])) {
      const [mantissa, exponent = '0'] = token[0].toLowerCase().split('e');
      const negative = mantissa.startsWith('-');
      const unsigned = negative ? mantissa.slice(1) : mantissa;
      const [whole, fraction = ''] = unsigned.split('.');
      let digits = (whole + fraction).replace(/^0+/, '');
      if (digits) {
        assert(exponent.length <= 7, 'metadata integer exponent');
        const shift = Number(exponent) - fraction.length;
        if (shift < 0) { assert(-shift <= digits.length && /^0*$/.test(digits.slice(digits.length + shift)), 'metadata integer'); digits = digits.slice(0, digits.length + shift); }
        else { assert(digits.length + shift <= 16, 'unsafe metadata integer'); digits += '0'.repeat(shift); }
        assert(digits.length <= 16 && BigInt(digits || '0') <= 9007199254740991n, 'unsafe metadata integer');
      }
    }
    p += token[0].length;
  };
  value(0); whitespace(); assert(p === text.length, 'trailing JSON bytes');
  return JSON.parse(text);
}
export function decodeFrame(bytes, selectedProfile = DEFAULT_CAPACITY) {
  const profile = capacityProfile(selectedProfile); bytesView(bytes, profile.bundle_bytes);
  let p = 0;
  const take = n => { assert(n <= bytes.length - p, 'truncated bundle'); const b = bytes.subarray(p, p + n); p += n; return b; };
  const integer = () => { const b = take(4); return new DataView(b.buffer, b.byteOffset, 4).getUint32(0, true); };
  const length = integer(); assert(length <= MAX_CONTROL, 'metadata byte bound');
  const metadataBytes = take(length), metadata = strictMetadata(metadataBytes);
  const count = integer(); assert(count <= 1024, 'artifact count');
  const artifacts = new Map();
  for (let i = 0; i < count; i++) {
    const size = integer(); assert(size <= 128, 'ID byte bound');
    const id = utf8.decode(take(size)); assert(validId(id) && !artifacts.has(id), 'invalid or duplicate artifact ID');
    artifacts.set(id, take(integer()));
  }
  assert(p === bytes.length, 'trailing bundle bytes');
  return { metadata, metadataBytes, artifacts };
}
export function packCall(metadataBytes, artifacts, selectedProfile = DEFAULT_CAPACITY) {
  const profile = capacityProfile(selectedProfile);
  bytesView(metadataBytes, MAX_CONTROL); strictMetadata(metadataBytes);
  assert(Array.isArray(artifacts) && artifacts.length <= 1024, 'artifact count');
  let size = 8 + metadataBytes.length; const ids = new Set();
  for (const entry of artifacts) {
    exactKeys(entry, ['id', 'bytes']); bytesView(entry.bytes, profile.resource_bytes);
    assert(validId(entry.id) && !ids.has(entry.id), 'invalid or duplicate artifact ID'); ids.add(entry.id);
    size += 8 + entry.id.length + entry.bytes.length; assert(size <= profile.bundle_bytes, 'bundle byte bound');
  }
  const out = new Uint8Array(size), view = new DataView(out.buffer); let p = 0;
  const integer = n => { view.setUint32(p, n, true); p += 4; };
  integer(metadataBytes.length); out.set(metadataBytes, p); p += metadataBytes.length; integer(artifacts.length);
  for (const { id, bytes } of artifacts) { integer(id.length); out.set(encoder.encode(id), p); p += id.length; integer(bytes.length); out.set(bytes, p); p += bytes.length; }
  return out;
}
function diagnostic(value) {
  const text = value => typeof value === 'string' && value.length <= 32768 && [...value].length <= 16384;
  const list = (value, max) => Array.isArray(value) && value.length <= max;
  const span = value => {
    exactKeys(value, ['artifact_id', 'sha256', 'start', 'end']);
    assert(validId(value.artifact_id) && validDigest(value.sha256)
      && Number.isSafeInteger(value.start) && value.start >= 0 && Number.isSafeInteger(value.end)
      && value.start <= value.end && value.end <= 2147483648, 'diagnostic span');
  };
  exactKeys(value, ['code', 'severity', 'message', 'phase', 'related_ids', 'spans', 'units']);
  assert(validId(value.code) && ['info', 'warning', 'error'].includes(value.severity) && text(value.message)
    && ['admission', 'negotiation', 'input', 'operation', 'comparison', 'output', 'installation', 'recovery'].includes(value.phase)
    && list(value.related_ids, 128) && value.related_ids.every(validId) && new Set(value.related_ids).size === value.related_ids.length
    && list(value.spans, 128) && list(value.units, 128), 'diagnostic metadata');
  value.spans.forEach(span);
  for (const unit of value.units) {
    exactKeys(unit, ['id', 'universe', 'universe_version', 'span', 'occurrence', 'path']);
    assert(validId(unit.id) && validVersion(unit.universe_version)
      && ['source_bytes', 'lexical_trivia', 'syntax', 'typed_values', 'domain_obligations', 'program_branches'].includes(unit.universe)
      && Number.isSafeInteger(unit.occurrence) && unit.occurrence >= 0
      && list(unit.path, 64) && unit.path.every(text), 'diagnostic unit');
    if (unit.span !== null) span(unit.span);
  }
}
// declarations: actual OutputDeclaration records, not claims about emitted identities.
// Only newly emitted artifacts are returned; unchanged document references resolve from the call.
export async function decodeResult(bundleBytes, declarations, selectedProfile = DEFAULT_CAPACITY) {
  const profile = capacityProfile(selectedProfile);
  const owned = bytesView(bundleBytes, profile.bundle_bytes).slice();
  const { metadata, artifacts } = decodeFrame(owned, profile.id);
  exactKeys(metadata, ['format', 'disposition', 'state', 'projection', 'snapshot', 'semantic_changed', 'invalidated_snapshots', 'diagnostics']);
  assert(metadata.format === 'regen.model-result/1'
    && ['completed', 'unsupported', 'invalid_input', 'dependency_incomplete', 'limit_exceeded', 'cancelled', 'timeout', 'protocol_error', 'provider_error'].includes(metadata.disposition)
    && typeof metadata.semantic_changed === 'boolean' && Array.isArray(metadata.invalidated_snapshots)
    && metadata.invalidated_snapshots.length <= 1024 && metadata.invalidated_snapshots.every(validId)
    && Array.isArray(metadata.diagnostics) && metadata.diagnostics.length <= 1024, 'model result metadata');
  metadata.diagnostics.forEach(diagnostic);
  assert(Array.isArray(declarations) && declarations.length <= 1024, 'declarations bound');
  const declared = new Map();
  for (const d of declarations) {
    exactKeys(d, ['id', 'role', 'media_type', 'profile', 'kind', 'maximum_bytes']); binding(d.profile);
    assert(validId(d.id) && validId(d.role) && !declared.has(d.id)
      && ['primary_required', 'primary_optional', 'inverse_support', 'report'].includes(d.kind)
      && typeof d.media_type === 'string' && d.media_type.length > 0 && d.media_type.length <= 128
      && Number.isSafeInteger(d.maximum_bytes) && d.maximum_bytes >= 0 && d.maximum_bytes <= 1073741824, 'output declaration');
    declared.set(d.id, structuredClone(d));
  }
  const references = new Map();
  for (const name of ['state', 'projection', 'snapshot']) {
    const doc = metadata[name]; if (doc === null) continue;
    exactKeys(doc, ['artifact', 'schema']); artifact(doc.artifact); binding(doc.schema);
    const previous = references.get(doc.artifact.id);
    assert(!previous || canonical(previous) === canonical(doc.artifact), 'mixed document reference');
    references.set(doc.artifact.id, doc.artifact);
  }
  for (const [id, bytes] of artifacts) {
    const a = references.get(id), d = declared.get(id);
    assert(a && d && a.role === d.role && a.media_type === d.media_type
      && canonical(a.profile) === canonical(d.profile) && a.bytes === bytes.length
      && bytes.length <= d.maximum_bytes && await digest(bytes, profile.resource_bytes) === a.sha256, 'emitted output binding');
  }
  for (const [id] of references) if (declared.has(id)) assert(artifacts.has(id), 'referenced emitted output missing');
  for (const d of declared.values()) if (d.kind === 'primary_required' && metadata.disposition === 'completed') assert(artifacts.has(d.id), 'required output missing');
  return { metadata, artifacts };
}
