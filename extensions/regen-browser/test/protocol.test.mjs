// SPDX-License-Identifier: Apache-2.0
import test from 'node:test';
import assert from 'node:assert/strict';
import { PassThrough, Writable } from 'node:stream';
import { once } from 'node:events';
import { spawn } from 'node:child_process';
import { mkdtemp, realpath, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Wire, LIMITS, minimum, InvocationTransport } from '../src/wire.mjs';
import { CDP } from '../src/cdp.mjs';
import { decode, encode, sha256, Failure } from '../src/data.mjs';

function frame(kind, metadata, payload = Buffer.alloc(0)) {
  const m = kind === 8 ? Buffer.alloc(16) : encode(metadata);
  if (kind === 8) { m.writeBigUInt64BE(BigInt(metadata[0]), 0); m.writeBigUInt64BE(BigInt(metadata[1]), 8); }
  const prefix = Buffer.alloc(13); prefix[0] = kind; prefix.writeUInt32BE(m.length, 1); prefix.writeBigUInt64BE(BigInt(payload.length), 5);
  return Buffer.concat([prefix, m, payload]);
}
async function *receive(input) {
  let buffer = Buffer.alloc(0);
  for await (const bytes of input) {
    buffer = Buffer.concat([buffer, bytes]); assert.ok(buffer.length <= 262144);
    while (buffer.length >= 13) {
      const kind = buffer[0], m = buffer.readUInt32BE(1), n = Number(buffer.readBigUInt64BE(5));
      assert.ok(m <= 131072 && n <= 65536); if (buffer.length < 13 + m + n) break;
      const metadata = kind === 8 ? [Number(buffer.readBigUInt64BE(13)), Number(buffer.readBigUInt64BE(21))] : decode(buffer.subarray(13, 13 + m), 131072);
      yield { kind, metadata, payload: buffer.subarray(13 + m, 13 + m + n) }; buffer = buffer.subarray(13 + m + n);
    }
  }
  assert.equal(buffer.length, 0);
}

test('strict metadata rejects duplicate keys, invalid UTF-8, trailing and excessive structure', () => {
  for (const bytes of [Buffer.from('{"a":1,"a":2}'), Buffer.from('[0]false'), Buffer.from([0xff]), Buffer.from('{"a":{"b":0}}')]) assert.throws(() => decode(bytes, 1024, 1));
  assert.deepEqual(decode(Buffer.from('{"empty":[],"false":false,"null":null}'), 1024), { empty: [], false: false, null: null });
});
test('elementwise minima include host limits narrower than provider', () => {
  const host = { ...LIMITS, frame_bytes: 17, credit_bytes: 31, memory_bytes: 1048576 };
  assert.deepEqual(minimum(host, LIMITS), host); assert.throws(() => minimum({ ...host, unexpected: 1 }, LIMITS));
});
test('wire consumes split raw octets and rejects a prefix before allocating oversized data', async () => {
  const input = new PassThrough(), wire = new Wire(input, new PassThrough());
  const raw = Buffer.from([0, 255, 10, 34, 92]), packet = frame(8, [2, 0], raw);
  for (let i = 0; i < packet.length; i += 2) input.write(packet.subarray(i, i + 2)); input.end();
  const observed = await wire.next(); assert.deepEqual(observed.metadata, [2, 0]); assert.deepEqual(observed.payload, raw);
  const bad = new PassThrough(), parser = new Wire(bad, new PassThrough());
  const prefix = Buffer.alloc(13); prefix[0] = 8; prefix.writeUInt32BE(16, 1); prefix.writeBigUInt64BE(65537n, 5); bad.end(prefix);
  await assert.rejects(parser.next(), error => error.code === 'wire_lengths');
});
test('concurrent credit/control writers cannot splice frame prefixes', async () => {
  const chunks = [];
  const output = new Writable({ write(bytes, _encoding, callback) { chunks.push(Buffer.from(bytes)); setImmediate(callback); } });
  const wire = new Wire(new PassThrough(), output);
  const credit = { request_id: 'request', stream_id: 2, grant_bytes: 4 };
  const terminal = { request_id: 'request' };
  await Promise.all([wire.send(7, credit), wire.send(4, terminal)]);
  assert.deepEqual(Buffer.concat(chunks), Buffer.concat([frame(7, credit), frame(4, terminal)]));
});
test('input transport rejects out-of-credit data and bounds retained bodies', async () => {
  const artifact = { id: 'config', role: 'configuration', bytes: 4, sha256: sha256(Buffer.from('1234')) };
  const invocation = { request_id: 'r', inputs: [], operation: { config: { artifact } }, resources: { resources: [] } };
  const input = new PassThrough(), output = new PassThrough(), abort = new AbortController();
  const wire = new Wire(input, output, { ...LIMITS, credit_bytes: 2 });
  const transport = new InvocationTransport(wire, invocation, abort); transport.pump();
  input.write(frame(6, { request_id: 'r', stream_id: 2, content: { direction: 'resource', artifact } }));
  input.write(frame(8, [2, 0], Buffer.from('123')));
  await assert.rejects(transport.inputReady, error => error.code === 'input_data'); input.destroy(); output.destroy();
  assert.throws(() => new InvocationTransport(new Wire(new PassThrough(), new PassThrough(), { ...LIMITS, memory_bytes: 128 }), invocation, new AbortController()), error => error.code === 'retained_input_bound');
});
test('CDP writes serialize NUL-delimited commands while replies arrive out of order', async () => {
  const child = new PassThrough(); child.stdio = [null, null, new PassThrough(), new PassThrough(), new PassThrough()];
  const abort = new AbortController(), cdp = new CDP(child, LIMITS, abort.signal, () => {});
  const chunks = []; child.stdio[3].on('data', bytes => chunks.push(bytes));
  const a = cdp.call('Browser.getVersion'), b = cdp.call('Target.getTargets');
  await new Promise(resolve => setImmediate(resolve));
  const packets = Buffer.concat(chunks).toString().split('\0').filter(Boolean).map(JSON.parse);
  assert.deepEqual(packets.map(p => p.method), ['Browser.getVersion', 'Target.getTargets']);
  child.stdio[4].write(Buffer.from(JSON.stringify({ id: packets[1].id, result: { targetInfos: [] } }) + '\0' + JSON.stringify({ id: packets[0].id, result: { product: 'Chromium' } }) + '\0'));
  assert.deepEqual(await a, { product: 'Chromium' }); assert.deepEqual(await b, { targetInfos: [] });
  abort.abort(new Failure('test_cancel', 'cancelled')); child.stdio[4].destroy();
});
test('actual provider negotiates, grants finite raw credit, accepts CANCEL without input completion and exits EOF', { timeout: 10000 }, async () => {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'regen-browser-protocol-')));
  const descriptorPath = join(root, 'descriptor.json'), policyPath = join(root, 'policy.json');
  const descriptor = { format: 'regen.adapter/1', id: 'regen-browser', operations: [{ operation: 'transform', determinism: 'environment_bound', limits: LIMITS }, { operation: 'parse', determinism: 'environment_bound', limits: LIMITS }] };
  const bytes = encode(descriptor); await writeFile(descriptorPath, bytes); await writeFile(policyPath, '{}');
  const child = spawn(process.execPath, [fileURLToPath(new URL('../src/adapter.mjs', import.meta.url)), '--descriptor', descriptorPath, '--launch-policy', policyPath], { env: {}, stdio: ['pipe', 'pipe', 'pipe'] });
  const exit = once(child, 'close'); const frames = receive(child.stdout)[Symbol.asyncIterator]();
  let stderr = '';
  child.stderr.setEncoding('utf8').on('data', chunk => { stderr += chunk; });
  async function nextFrame(expected) {
    const { done, value } = await frames.next();
    if (done) {
      const [code, signal] = await exit;
      assert.fail(`Expected ${expected}; provider exited with status ${code ?? signal}; stderr: ${stderr.trim() || '(empty)'}`);
    }
    return value;
  }
  try {
    child.stdin.write(frame(1, { protocol_major: 1, minor_min: 0, minor_max: 0, required_features: ['raw-data/1', 'duplex-credit/1'], nonce: 'a'.repeat(64), limits: LIMITS }));
    const ack = await nextFrame('HELLO_ACK'); assert.equal(ack.kind, 2); assert.equal(ack.metadata.descriptor_sha256, sha256(bytes));
    const artifact = { id: 'config', bytes: 4, sha256: sha256(Buffer.from('{}  ')) };
    child.stdin.write(frame(3, { invocation: { format: 'regen.invocation/1', request_id: 'cancel-case', limits: LIMITS, inputs: [], resources: { resources: [] }, operation: { operation: 'transform', config: { artifact }, implementation: { adapter_id: 'regen-browser', descriptor_sha256: sha256(bytes) } } } }));
    assert.equal((await nextFrame('READY')).kind, 4);
    child.stdin.write(frame(6, { request_id: 'cancel-case', stream_id: 2, content: { direction: 'resource', artifact } }));
    assert.equal((await nextFrame('CREDIT')).metadata.grant_bytes, 4);
    child.stdin.write(frame(10, { request_id: 'cancel-case', reason: 'caller' }));
    const complete = await nextFrame('COMPLETE'); assert.equal(complete.kind, 11); assert.equal(complete.metadata.disposition, 'cancelled'); assert.deepEqual(complete.metadata.outputs.entries, []);
    assert.equal((await frames.next()).done, true); const [code] = await exit; assert.equal(code, 0);
  } finally { child.kill(); await rm(root, { recursive: true, force: true }); }
});

test('withheld output credit is cancellable, and a declared cap rejects before STREAM_BEGIN', async () => {
  const chunks = [], output = new Writable({ write(bytes, _encoding, callback) { chunks.push(Buffer.from(bytes)); callback(); } });
  const input = new PassThrough(), wire = new Wire(input, output), abort = new AbortController();
  const artifact = { id: 'config', bytes: 0, sha256: sha256(Buffer.alloc(0)) };
  const transport = new InvocationTransport(wire, { request_id: 'r', inputs: [], operation: { config: { artifact } }, resources: { resources: [] } }, abort);
  const declaration = { id: 'result', role: 'styles', kind: 'primary_required', media_type: 'application/json', profile: {}, maximum_bytes: 10 };
  const waiting = transport.output(1, declaration, Buffer.from('raw')); waiting.catch(() => {});
  await new Promise(resolve => setImmediate(resolve));
  abort.abort(new Failure('caller_cancelled', 'cancelled'));
  await assert.rejects(waiting, error => error.disposition === 'cancelled');
  assert.deepEqual(Buffer.concat(chunks), frame(6, { request_id: 'r', stream_id: 1, content: { direction: 'output', declaration } }));
  const otherChunks = [], sink = new Writable({ write(bytes, _encoding, callback) { otherChunks.push(bytes); callback(); } });
  const other = new InvocationTransport(new Wire(new PassThrough(), sink), { request_id: 'r', inputs: [], operation: { config: { artifact } }, resources: { resources: [] } }, new AbortController());
  await assert.rejects(other.output(1, { ...declaration, maximum_bytes: 2 }, Buffer.from('raw')), error => error.code === 'output_cap');
  assert.equal(otherChunks.length, 0); input.destroy(); output.destroy(); sink.destroy();
});

test('raw input identity ignores JSON key order, not bytes, and resource caps count declared entries', async () => {
  const raw = Buffer.from([0, 255, 0]);
  const artifact = { id: 'a', role: 'configuration', media_type: 'application/octet-stream', profile: { id: 'p', version: '1.0.0', sha256: 'a'.repeat(64) }, bytes: raw.length, sha256: sha256(raw), display_name: null };
  const reordered = { display_name: null, sha256: artifact.sha256, bytes: raw.length, profile: { sha256: artifact.profile.sha256, version: '1.0.0', id: 'p' }, media_type: artifact.media_type, role: artifact.role, id: 'a' };
  const inv = { request_id: 'r', inputs: [], operation: { config: { artifact } }, resources: { resources: [] } };
  const input = new PassThrough(), output = new PassThrough(), wire = new Wire(input, output);
  const transport = new InvocationTransport(wire, inv, new AbortController()), pumping = transport.pump();
  input.write(frame(6, { request_id: 'r', stream_id: 2, content: { direction: 'resource', artifact: reordered } }));
  input.write(frame(8, [2, 0], raw));
  input.write(frame(9, { request_id: 'r', stream_id: 2, bytes: raw.length, sha256: artifact.sha256 }));
  await transport.inputReady; assert.deepEqual(transport.bodies.get('a'), raw);
  input.end(); await pumping; output.destroy();
  const limited = new Wire(new PassThrough(), new PassThrough(), { ...LIMITS, resources: 1 });
  assert.throws(() => new InvocationTransport(limited, { ...inv, resources: { resources: [{ artifact }, { artifact }] } }, new AbortController()), error => error.code === 'inventory_count');
  limited.input.destroy(); limited.output.destroy();
});
