// SPDX-License-Identifier: Apache-2.0
// Adversarial transport fixtures ONLY: no successful domain/model implementation.
// Both modules pass structural ABI inspection, then trap or loop at regen_call.
const encoder = new TextEncoder();
const integer = n => { const out = []; do { const low = n & 127; n >>>= 7; out.push(low | (n ? 128 : 0)); } while (n); return out; };
const vector = items => [...integer(items.length), ...items.flat()];
const section = (id, bytes) => [id, ...integer(bytes.length), ...bytes];
const name = text => [...integer(text.length), ...encoder.encode(text)];
export function boundaryModule(kind = 'trap', { pages = 16, maximum = 1024, version = 65536, extraExport = false, wrongCallSignature = false } = {}) {
  const type = (args, results) => [0x60, ...vector(args.map(() => [0x7f])), ...vector(results.map(() => [0x7f]))];
  const exports = [['memory', 2, 0], ['regen_abi_version', 0, 0], ['regen_alloc', 0, 1], ['regen_free', 0, 2], ['regen_call', 0, 3]];
  if (extraExport) exports.push(['unexpected', 0, 0]);
  const body = instructions => { const bytes = [0, ...instructions, 0x0b]; return [...integer(bytes.length), ...bytes]; };
  // Signed positive i32 constant encoding for the version and allocator origin.
  const constant = n => { const out = integer(n); if (out.at(-1) & 64) { out[out.length - 1] |= 128; out.push(0); } return [0x41, ...out]; };
  return new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0,
    ...section(1, vector([type([], [1]), type([1], [1]), type([1, 1], []), type(wrongCallSignature ? [1] : [1, 1, 1, 1, 1, 1], [1])])),
    ...section(3, vector([[0], [1], [2], [3]])),
    ...section(5, [1, 1, ...integer(pages), ...integer(maximum)]),
    ...section(6, [1, 0x7f, 1, ...constant(4096), 0x0b]),
    ...section(7, vector(exports.map(([text, kind, index]) => [...name(text), kind, index]))),
    ...section(10, vector([
      body(constant(version)),
      body([0x23, 0, 0x23, 0, 0x20, 0, 0x6a, 0x24, 0]),
      body([]),
      body(kind === 'loop' ? [0x03, 0x40, 0x0c, 0, 0x0b, 0x00] : [0x00])
    ]))]);
}
export async function withBoundaryModule(observed, wasm, digest) {
  const identity = JSON.parse(new TextDecoder().decode(observed.identityBytes));
  identity.wasm_module = { bytes: wasm.length, sha256: await digest(wasm) };
  const identityBytes = encoder.encode(JSON.stringify(identity));
  const observations = new Map(observed.observations);
  observations.set('wasm_module', { binding: identity.wasm_module, bytes: wasm });
  return { identityBytes, identityArtifact: { ...observed.identityArtifact, bytes: identityBytes.length, sha256: await digest(identityBytes) }, observations, identity };
}
