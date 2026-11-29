// SPDX-License-Identifier: Apache-2.0
// Fixed argv is supplied by native registration; no environment/PATH discovery.
import { Failure, need, closed, boundFile, decode, sha256 } from './data.mjs';
import { Wire, InvocationTransport, LIMITS, minimum } from './wire.mjs';
import { validateConfig, declarations } from './config.mjs';
import { observe } from './browser.mjs';

function inventory(request, entries) {
  return { format: 'regen.outputs/1', request_id: request, entries, inverse_mode: 'primary_output_only', disclosure_state: 'unknown', disclosures: [], source_carrying_codec: false };
}
async function main() {
  need(process.argv.length === 6 && process.argv[2] === '--descriptor' && process.argv[4] === '--launch-policy', 'fixed_arguments');
  const descriptorBytes = await boundFile(process.argv[3], LIMITS.control_bytes);
  const descriptor = decode(descriptorBytes, LIMITS.control_bytes);
  const policy = decode(await boundFile(process.argv[5], LIMITS.control_bytes), LIMITS.control_bytes);
  need(descriptor.format === 'regen.adapter/1' && descriptor.id === 'regen-browser' && descriptor.operations.length === 2 && descriptor.operations[0].determinism === 'environment_bound', 'browser_descriptor');
  const wire = new Wire(process.stdin, process.stdout);
  let timer, transport, request, terminal = false, ready = false;
  const abort = new AbortController();
  const watchdog = reason => abort.abort(new Failure(reason, 'timeout'));
  timer = setTimeout(() => { process.stderr.write('regen-browser:handshake_timeout\n'); process.exit(1); }, LIMITS.handshake_ms);
  try {
    const hello = await wire.next(); need(hello.kind === 1, 'hello_required', 'protocol_error');
    closed(hello.metadata, ['protocol_major', 'minor_min', 'minor_max', 'required_features', 'limits', 'nonce']);
    const h = hello.metadata;
    need(h.protocol_major === 1 && h.minor_min <= 0 && h.minor_max >= 0 && Array.isArray(h.required_features) && h.required_features.length === 2 && ['raw-data/1', 'duplex-credit/1'].every(f => h.required_features.includes(f)), 'hello_version_features', 'protocol_error');
    need(typeof h.nonce === 'string' && /^[a-f0-9]{64}$/.test(h.nonce), 'hello_nonce', 'protocol_error');
    const limits = minimum(h.limits, descriptor.operations[0].limits); wire.limits = limits;
    clearTimeout(timer); timer = setTimeout(() => { watchdog('invocation_timeout'); process.stdin.destroy(); }, limits.wall_ms);
    await wire.send(2, { protocol_major: 1, minor: 0, features: ['raw-data/1', 'duplex-credit/1'], limits, nonce: h.nonce, descriptor_sha256: sha256(descriptorBytes) });
    const invoke = await wire.next(); need(invoke.kind === 3, 'invoke_required', 'protocol_error'); closed(invoke.metadata, ['invocation']);
    const inv = invoke.metadata.invocation; request = inv.request_id;
    need(inv.format === 'regen.invocation/1' && typeof request === 'string', 'invocation');
    need(Object.keys(limits).every(k => inv.limits[k] === limits[k]), 'invocation_limits', 'protocol_error');
    const op = descriptor.operations.find(o => o.operation === inv.operation.operation);
    need(op && inv.operation.implementation.adapter_id === descriptor.id && inv.operation.implementation.descriptor_sha256 === sha256(descriptorBytes), 'operation_binding', 'protocol_error');
    transport = new InvocationTransport(wire, inv, abort);
    await wire.send(4, { request_id: request });
    ready = true;
    const pumping = transport.pump(); pumping.catch(error => abort.abort(error));
    await transport.inputReady; transport.check();
    let entries = [];
    const config = decode(transport.bodies.get(inv.operation.config.artifact.id), limits.control_bytes, limits.depth);
    if (inv.operation.operation === 'parse') {
      // This versioned profile is *only* the grammar of finite octet sequences.
      // Accepting it does not assert PNG/SVG/HTML semantics or file validity.
      closed(config, ['format', 'grammar']);
      need(config.format === 'regen.browser-octets/1' && config.grammar === 'finite_octets' && inv.expected_outputs.length === 0, 'opaque_parser_config');
      need(inv.inputs.length === 1 && op.inputs.some(m => m.media_type === inv.inputs[0].media_type && m.profile.sha256 === inv.inputs[0].profile.sha256), 'opaque_profile');
    } else {
      need(op.determinism === 'environment_bound', 'observation_determinism');
      const resources = validateConfig(config, inv, transport.bodies, limits);
      const selected = declarations(inv, transport.bodies, config, limits);
      const payloads = await observe(policy, config, resources, selected, inv, limits, abort);
      transport.check();
      for (let i = 0; i < selected.length; i++) entries.push(await transport.output(2 * i + 1, selected[i], payloads.get(selected[i].role)));
    }
    transport.check();
    await wire.send(11, { request_id: request, disposition: 'completed', outputs: inventory(request, entries), reports: entries.filter(e => e.kind === 'report').map(e => e.artifact), diagnostics: [] });
    terminal = true;
  } catch (error) {
    const failure = abort.signal.aborted ? abort.signal.reason : error;
    const code = failure instanceof Failure ? failure.code : 'adapter_internal_error';
    const disposition = failure instanceof Failure ? failure.disposition : 'provider_error';
    // Never copy exception paths, browser stderr, URLs or source snippets to reports.
    if (request && !terminal) {
      const diagnostics = [{ code, severity: 'error', message: code, phase: 'output', related_ids: [], spans: [], units: [] }];
      await wire.send(ready ? 11 : 5, ready
        ? { request_id: request, disposition, outputs: inventory(request, []), reports: [], diagnostics }
        : { request_id: request, disposition, diagnostics }).catch(() => {});
    } else process.stderr.write('regen-browser:' + code + '\n');
    // A well-framed negative disposition is not a successful observation, but
    // exits cleanly so native evidence retains the intended typed rejection.
    process.exitCode = request ? 0 : 1;
  } finally {
    clearTimeout(timer); if (transport) transport.done = true;
    process.stdin.destroy(); process.stdout.end();
  }
}
main().catch(() => { process.stderr.write('regen-browser:startup_failure\n'); process.exitCode = 1; process.stdin.destroy(); });
