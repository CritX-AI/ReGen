// SPDX-License-Identifier: Apache-2.0
// Invoked by the ordinary browser conformance runner with real model fixture bindings.
import { ModelWorker } from '../../browser/model-worker.mjs';
import { bytesView, capacityProfile, digest, decodeFrame, packCall } from '../../../regen-state/browser/bundle.mjs';
import { boundaryModule, withBoundaryModule } from './wasm-boundaries.mjs';
const assert = (ok, text) => { if (!ok) throw new Error(text); };
async function rejects(promise, code) {
  try { await promise; } catch (e) { assert(e.code === code, `expected ${code}, got ${e.code}`); return; }
  throw new Error(`expected worker rejection: ${code}`);
}
export async function workerBoundaries(observed, input, expected, options) {
  const profile = capacityProfile(options.capacityProfile);
  bytesView(expected, profile.bundle_bytes);
  const results = [], open = (o = observed) => ModelWorker.openObserved(o.identityBytes, o.identityArtifact, o.observations, options);
  let worker = await open();
  try {
    const controller = new AbortController();
    const pending = worker.call(2, input, { capacity: expected.length, signal: controller.signal, editGeneration: 23 });
    assertThrows(() => worker.call(2, input), 'second in-flight call accepted');
    controller.abort();
    await rejects(pending, 'cancelled');
    assert(!worker.actionEligible, 'cancelled worker remained eligible');
    assertThrows(() => worker.call(2, input), 'cancelled worker replayed');
    results.push({ name: 'worker-cancel-single-flight-no-replay', eligible: worker.actionEligible });
  } finally { worker.close(); }
  worker = await open();
  try {
    const closing = worker.call(2, input, { capacity: expected.length });
    worker.close(); await rejects(closing, 'closed');
    worker.close(); assert(!worker.actionEligible, 'closed worker restored eligibility');
    results.push({ name: 'worker-close-in-flight', eligible: worker.actionEligible });
  } finally { worker.close(); }
  for (const kind of ['trap', 'loop']) {
    // These actual WASM faults exercise transport lifetime only, not domain logic.
    // Their memory declaration follows explicit host policy, never candidate data.
    const boundary = await withBoundaryModule(observed, boundaryModule(kind, {
      pages: profile.wasm_initial_pages, maximum: profile.wasm_maximum_pages,
    }), digest);
    worker = await open(boundary);
    try {
      const frame = decodeFrame(input, profile.id);
      // Only replace the explicitly observed model identity, retaining exact opaque operands.
      const call = { ...frame.metadata, model: boundary.identity };
      const bundle = packCall(new TextEncoder().encode(JSON.stringify(call)),
        [...frame.artifacts].map(([id, bytes]) => ({ id, bytes })), profile.id);
      const started = performance.now();
      await rejects(worker.call(2, bundle, { capacity: 64 }), kind === 'trap' ? 'trap' : 'deadline');
      assert(!worker.actionEligible, 'failed worker remained eligible');
      assertThrows(() => worker.call(2, bundle), 'failed operation replayed');
      results.push({ name: `worker-${kind}-terminate-no-replay`, elapsed: performance.now() - started,
        deadline_ms: profile.deadline_ms, eligible: worker.actionEligible });
    } finally { worker.close(); }
  }
  // Recovery is a new independent call on the same admitted real Rust module, never replay.
  worker = await open();
  try {
    const result = await worker.call(2, input, { capacity: expected.length, editGeneration: 24 });
    assert(result.status === 0 && result.editGeneration === 24 && result.bytes.length === expected.length
      && result.bytes.every((byte, index) => byte === expected[index]), 'fresh admitted worker differs from native output');
    results.push({ name: 'worker-explicit-fresh-admission', status: result.status });
  } finally { worker.close(); }
  return results;
}
function assertThrows(action, text) { let threw = false; try { action(); } catch { threw = true; } assert(threw, text); }
