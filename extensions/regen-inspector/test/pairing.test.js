// SPDX-License-Identifier: MIT
// Run against the unpacked VSIX, with REGEN_VSIX_ROOT pointing at extension/.
const assert = require('node:assert/strict');
const { test } = require('node:test');
const { join } = require('node:path');
const { listen } = require(join(process.env.REGEN_VSIX_ROOT, 'bridge.js'));
const origin = 'http://127.0.0.1:8522';

function redeem(url, extra = {}) {
  const headers = { 'Content-Type': 'application/json', Authorization: `ReGen-Link ${url.hash.slice(1)}`, ...extra };
  return fetch(url, { method: 'POST', headers, redirect: 'error' });
}

test('only one extension exchange can redeem an invitation; the landing page never contains a credential', async t => {
  const bridge = await listen(origin, () => assert.fail('an invitation must not select a source'));
  t.after(() => bridge.close());
  const url = new URL(bridge.link());
  const session = JSON.parse(bridge.pairing);
  assert.equal(url.origin, `http://127.0.0.1:${session.port}`);
  assert.equal(url.search, '');
  assert.match(url.hash, /^#[a-f0-9]{64}$/);
  assert.ok(!url.href.includes(session.token));
  const page = await fetch(url);
  assert.equal(page.status, 200);
  assert.equal(page.headers.get('referrer-policy'), 'no-referrer');
  assert.match(page.headers.get('content-security-policy'), /default-src 'none'/);
  const html = await page.text();
  assert.ok(!html.includes(url.hash.slice(1)) && !html.includes(session.token));
  for (const header of [{ Origin:origin }, { Cookie:'local=1' }, { Referer:origin }]) {
    const result = await redeem(url, header);
    assert.equal(result.status, 403);
    assert.equal(result.headers.get('access-control-allow-origin'), null);
  }
  assert.equal((await redeem(url, { Authorization:`Bearer ${session.token}` })).status, 401);
  const responses = await Promise.all([redeem(url), redeem(url)]);
  assert.deepEqual(responses.map(r => r.status).sort(), [200, 401]);
  const success = responses.find(r => r.ok);
  assert.equal(success.headers.get('cache-control'), 'no-store');
  assert.deepEqual(await success.json(), session);
  assert.equal((await redeem(url)).status, 401);
});

test('reissuing revokes the outstanding link, not the attachment; detaching closes both', async () => {
  const bridge = await listen(origin, () => assert.fail('unexpected selection'));
  let outstanding;
  try {
    const first = new URL(bridge.link());
    const second = new URL(bridge.link());
    assert.notEqual(first.hash, second.hash);
    assert.equal((await redeem(first)).status, 401);
    assert.equal(await (await redeem(second)).text(), bridge.pairing);
    outstanding = new URL(bridge.link());
  } finally { bridge.close(); }
  assert.throws(() => bridge.link(), /expired/);
  await assert.rejects(redeem(outstanding), /fetch failed/);
});
