// SPDX-License-Identifier: Apache-2.0
// Optional developer check: Node's built-in runner, no npm or product dependency.
// Executes the shipped client in a bounded browser-surface harness; this is not
// a substitute for the tests in a real browser.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { createHash, webcrypto } = require('node:crypto');
const vm = require('node:vm');
const source = readFileSync(join(__dirname, '../src/client.js'), 'utf8');
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
function generation(id, body = 'new page') {
  const resource = Buffer.from(body);
  const inventory = hash('ordinary accepted inventory');
  const descriptor = Buffer.from(JSON.stringify({ format: 'regen.disposable-generation/1', build_id: id, inventory_sha256: inventory, resources: [{ path: 'index.html', media_type: 'text/html', bytes: resource.length, sha256: hash(resource) }] }));
  return { installed: { build_id: id, descriptor_sha256: hash(descriptor), inventory_sha256: inventory, entry: `/g/${id}/index.html`, source_sha256: [hash('source')] }, descriptor, resource };
}
function status(g, event = 2, outcome = 'installed') {
  return { format: 'regen.disposable-view-status/1', launch_id: 'launch', build_epoch: 'epoch', attempt_sequence: event / 2, event_sequence: event, latest_attempt: outcome, diagnostic: outcome, last_installed: g.installed, disposable: true, source_sha256: [hash('source')] };
}
async function harness() {
  const old = generation('epoch-1');
  let state = status(old);
  const timers = new Map(), navigation = [], requests = [], storage = new Map(), notices = [];
  const routes = new Map(); let next = 0;
  const context = {
    crypto: webcrypto, TextDecoder, Uint8Array, AbortController,
    document: { currentScript: { dataset: { regenScroll: 'session' } }, hidden: false, body: { append: p => notices.push(p) }, createElement: () => ({ textContent: '', setAttribute() {} }) },
    location: { pathname: '/g/epoch-1/index.html', replace: path => navigation.push(path) },
    performance: { now: () => 0 }, scrollY: 250, scrollTo() {},
    sessionStorage: { getItem: k => storage.get(k) ?? null, removeItem: k => storage.delete(k), setItem: (k, v) => storage.set(k, v) },
    setTimeout: (fn, delay) => { const id = ++next; timers.set(id, { fn, delay }); return id; }, clearTimeout: id => timers.delete(id),
    fetch: async (path, options) => {
      requests.push({ path, options });
      if (path === '/__regen/status.json') return new Response(JSON.stringify(state), { headers: { 'Content-Type': 'application/json' } });
      const route = routes.get(path);
      return route ? new Response(route.body, { headers: { 'Content-Type': route.mime } }) : new Response('not found', { status: 404 });
    },
  };
  vm.runInNewContext(source, context, { timeout: 1000 });
  async function settle() {
    for (let i = 0; i < 1000; i++) {
      if (navigation.length || [...timers.values()].some(t => t.delay === 1000)) return;
      await new Promise(resolve => setImmediate(resolve));
    }
    assert.fail('client did not reach a bounded poll or navigation');
  }
  await settle();
  return {
    set: s => { state = s; }, routes, notices, navigation, requests, storage,
    async poll() { const entry = [...timers].find(([, timer]) => timer.delay === 1000); assert.ok(entry); timers.delete(entry[0]); entry[1].fn(); await settle(); },
    add(g) { routes.set(`/g/${g.installed.build_id}/descriptor.json`, { body: g.descriptor, mime: 'application/json' }); routes.set(g.installed.entry, { body: g.resource, mime: 'text/html' }); },
  };
}
test('only a fully verified newly installed generation navigates, with bounded scroll', async () => {
  const h = await harness(); const next = generation('epoch-2'); h.add(next); h.set(status(next, 4)); await h.poll();
  assert.deepEqual(h.navigation, [next.installed.entry]);
  const saved = [...h.storage.values()][0]; assert.ok(saved.length < 128); assert.equal(JSON.parse(saved).y, 250);
  for (const request of h.requests) { assert.equal(request.options.credentials, 'omit'); assert.equal(request.options.mode, 'same-origin'); assert.ok(request.path.startsWith('/__regen/') || request.path.startsWith('/g/')); }
});
for (const problem of ['failed', 'started', 'uncertain', 'missing', 'tampered', 'descriptor', 'mime', 'restart', 'out_of_order', 'same_event']) {
  test(`${problem} preserves current page and visibly marks stale`, async () => {
    const h = await harness(); const next = generation('epoch-2'); h.add(next); let s = status(next, 4);
    if (['failed', 'started', 'uncertain'].includes(problem)) s.latest_attempt = problem;
    if (problem === 'missing') h.routes.delete(next.installed.entry);
    if (problem === 'tampered') h.routes.set(next.installed.entry, { body: Buffer.from('unauthorized'), mime: 'text/html' });
    if (problem === 'descriptor') s.last_installed.descriptor_sha256 = hash('wrong descriptor');
    if (problem === 'mime') h.routes.get(next.installed.entry).mime = 'text/plain';
    if (problem === 'restart') s.launch_id = 'new-launch';
    if (problem === 'out_of_order') s.event_sequence = 1;
    if (problem === 'same_event') s.event_sequence = 2;
    h.set(s); await h.poll();
    assert.deepEqual(h.navigation, []); assert.match(h.notices[0].textContent, /stale/);
    assert.equal(h.storage.size, 0);
  });
}
test('a duplicate unchanged status does not navigate or fetch a candidate', async () => {
  const h = await harness(); await h.poll(); assert.deepEqual(h.navigation, []);
  assert.equal(h.requests.filter(r => r.path !== '/__regen/status.json').length, 0);
});
