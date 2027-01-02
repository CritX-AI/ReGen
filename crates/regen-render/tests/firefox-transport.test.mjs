// SPDX-License-Identifier: Apache-2.0
// The Firefox helper's launch against a stand-in driver: the port fallback, a driver that stalls at each
// startup step (its status, the session, the BiDi subscription) and the deadline's signal each end the
// driver's whole process group before its profile is removed.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';
import {pageControls} from './firefox-transport.mjs';

function controls(document, act) {
  const evaluate = async (body, ...args) =>
    runInNewContext(`(function(){${body}})(...args)`, {document, args, innerWidth: 800, innerHeight: 600});
  return pageControls({evaluate, act});
}

test('locator.textContent reads the nested match and preserves whitespace', async () => {
  const leaf = {textContent: '  Diagram  '};
  const root = {querySelectorAll: s => s === 'span' ? [leaf] : []};
  const document = {querySelectorAll: s => s === 'section' ? [root] : []};
  const {locator} = controls(document);
  assert.equal(await locator('section').locator('span').textContent(), leaf.textContent);
});

test('locator.count resolves all descendants and applies first and nth at their position in the chain', async () => {
  const shared = {textContent: 'Second'};
  const sections = [
    {querySelectorAll: () => [{textContent: 'First'}, shared]},
    {querySelectorAll: () => [shared]},
  ];
  const {locator} = controls({querySelectorAll: s => s === 'section' ? sections : []});
  const roots = locator('section'), rows = roots.locator('span');
  assert.equal(await locator('missing').locator('span').count(), 0);
  assert.equal(await rows.count(), 2);
  assert.equal(await rows.first().count(), 1);
  assert.equal(await roots.first().locator('span').count(), 2);
  assert.equal(await roots.nth(1).locator('span').count(), 1);
  assert.equal(await rows.nth(1).textContent(), 'Second');
  assert.equal(await rows.nth(2).count(), 0);
  assert.equal(await rows.filter({hasText: 'second'}).first().textContent(), 'Second');
  sections.push({querySelectorAll: () => [{textContent: 'Third'}]});
  assert.equal(await rows.count(), 3);
});

test('locator.isVisible and visibility filters distinguish hidden, empty and missing matches', async () => {
  const item = (visible, height) => ({
    checkVisibility: ({visibilityProperty}) => visibilityProperty && visible,
    getBoundingClientRect: () => ({width: 10, height}),
  });
  const {locator} = controls({querySelectorAll: () => [item(false, 10), item(true, 0), item(true, 10)]});
  const rows = locator('li');
  assert.equal(await rows.first().isVisible(), false);
  assert.equal(await rows.nth(1).isVisible(), false);
  assert.equal(await rows.nth(2).isVisible(), true);
  assert.equal(await rows.nth(3).isVisible(), false);
  assert.equal(await rows.filter({visible: true}).count(), 1);
  assert.equal(await rows.first().filter({visible: true}).count(), 0);
  assert.equal(await rows.filter({visible: true}).first().isVisible(), true);
});

test('locator.dblclick sends one double click at the painted target', async () => {
  const button = {
    getBoundingClientRect: () => ({left: 20, right: 60, top: 10, bottom: 30}),
    closest: () => null, contains: node => node === button,
  };
  const events = [];
  const {locator} = controls({querySelectorAll: () => [button], elementFromPoint: () => button},
    async pointer => events.push(pointer.actions));
  await locator('button').first().dblclick();
  assert.deepEqual(events, [[
    {type: 'pointerMove', x: 40, y: 20, duration: 0},
    {type: 'pointerDown', button: 0}, {type: 'pointerUp', button: 0},
    {type: 'pointerDown', button: 0}, {type: 'pointerUp', button: 0},
  ]]);
});

test('mouse.click moves first and uses the same button for press and release', async () => {
  const events = [];
  const {mouse} = pageControls({act: async pointer => {
    assert.equal(pointer.parameters.pointerType, 'mouse');
    events.push(...pointer.actions);
  }});
  await mouse.click(12.6, 25.2);
  await mouse.click(42, 17, {button: 'middle'});
  assert.deepEqual(events, [
    {type: 'pointerMove', x: 13, y: 25, duration: 0},
    {type: 'pointerDown', button: 0}, {type: 'pointerUp', button: 0},
    {type: 'pointerMove', x: 42, y: 17, duration: 0},
    {type: 'pointerDown', button: 1}, {type: 'pointerUp', button: 1},
  ]);
});

test('mouse.wheel sends one immediate delta at the last click position', async () => {
  const wheels = [];
  const {mouse} = pageControls({act: async source => {
    if (source.type === 'wheel') wheels.push(...source.actions);
  }});
  await mouse.click(12.6, 25.2);
  await mouse.wheel(4, -120);
  assert.deepEqual(wheels, [{type: 'scroll', x: 13, y: 25, deltaX: 4, deltaY: -120, duration: 0}]);
});

const skip = process.platform === 'win32' && 'The helper relies on POSIX process groups';
const helper = new URL('./firefox-transport.mjs', import.meta.url).href;

// A driver that refuses port 0, then listens on the port it is given, starts a long-lived "browser" in its own
// process group and, by STANDIN_MODE, refuses a session (refuse), never answers its status (stall-status) or
// the session request (stall), or opens a BiDi socket that never acknowledges the subscription (stall-subscribe).
const standIn = `#!${process.execPath}
import {appendFileSync} from 'node:fs';
import http from 'node:http';
import {createHash} from 'node:crypto';
import {spawn} from 'node:child_process';
const args = process.argv.slice(2), get = k => Number(args[args.indexOf(k) + 1]);
const port = get('--port'), bidi = get('--websocket-port'), profile = args[args.indexOf('--profile-root') + 1];
const record = o => appendFileSync(process.env.STANDIN_LOG, JSON.stringify(o) + '\\n');
if (port === 0 || bidi === 0) {
  record({pid: process.pid, port, bidi, refused: true});
  console.error('error: invalid port 0');
  process.exit(64);
}
const browser = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1e6)'], {stdio: 'ignore'});
http.createServer((req, res) => {
  res.setHeader('content-type', 'application/json');
  const mode = process.env.STANDIN_MODE;
  if (req.url === '/status') return mode === 'stall-status' ? undefined : res.end(JSON.stringify({value: {ready: true}}));
  if (req.method === 'POST' && req.url === '/session') {
    if (mode === 'stall') return;
    if (mode === 'stall-subscribe') return res.end(JSON.stringify({value: {sessionId: 'stand-in', capabilities: {webSocketUrl: 'ws://127.0.0.1:' + bidi + '/session/stand-in'}}}));
    res.statusCode = 500;
    return res.end(JSON.stringify({value: {error: 'session not created', message: 'stand-in refuses a session'}}));
  }
  res.statusCode = 404;
  res.end(JSON.stringify({value: {error: 'unknown command'}}));
}).listen(port, '127.0.0.1', () => {
  record({pid: process.pid, browser: browser.pid, port, bidi, profile});
  console.log('Listening on 127.0.0.1:' + port);
});
// The BiDi socket: the handshake completes, and no message is ever answered.
const socket = http.createServer((req, res) => { res.statusCode = 404; res.end(); });
socket.on('upgrade', (req, conn) => {
  const accept = createHash('sha1').update(req.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
  conn.write('HTTP/1.1 101 Switching Protocols\\r\\nUpgrade: websocket\\r\\nConnection: Upgrade\\r\\nSec-WebSocket-Accept: ' + accept + '\\r\\n\\r\\n');
  conn.on('data', () => record({bidiMessage: true}));
});
socket.listen(bidi, '127.0.0.1');
`;

function setUp(t, mode) {
  const dir = mkdtempSync(join(tmpdir(), 'gecko-standin-'));
  const driver = join(dir, 'driver.mjs'), log = join(dir, 'driver.log');
  writeFileSync(driver, standIn);
  chmodSync(driver, 0o755);
  writeFileSync(log, '');
  t.after(() => rmSync(dir, {recursive: true, force: true}));
  return {env: {GECKODRIVER: driver, STANDIN_LOG: log, STANDIN_MODE: mode},
    records: () => readFileSync(log, 'utf8').split('\n').filter(Boolean).map(line => JSON.parse(line))};
}

const exists = pid => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
async function gone(pids) {
  // A killed process may stay a zombie for a moment until it is reaped.
  for (let end = Date.now() + 5000; pids.some(exists) && Date.now() < end;) await new Promise(r => setTimeout(r, 50));
  assert.deepEqual(pids.filter(exists), [], 'driver or browser outlived the launch');
}

async function launch(t, mode, startupMs) {
  const {env, records} = setUp(t, mode);
  const saved = Object.fromEntries(Object.keys(env).map(k => [k, process.env[k]]));
  Object.assign(process.env, env);
  t.after(() => { for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k]; else process.env[k] = v; });
  const {firefox} = await import(helper);
  const error = await firefox.launch({executablePath: '/nonexistent/firefox', startupMs}).then(() => null, e => e);
  return {error, records: records()};
}

test('a driver that rejects port 0 is started again on two ports from the system', {skip, timeout: 60000}, async t => {
  const {error, records} = await launch(t, 'refuse', 30000);
  assert.match(String(error?.message), /stand-in refuses a session/);
  assert.equal(records.length, 2);
  assert.deepEqual([records[0].refused, records[0].port, records[0].bidi], [true, 0, 0]);
  assert.ok(records[1].port > 0 && records[1].bidi > 0 && records[1].port !== records[1].bidi, JSON.stringify(records[1]));
  await gone([records[0].pid, records[1].pid, records[1].browser]);
  assert.ok(!existsSync(records[1].profile), 'the profile was kept');
});

test('a session start that gets no answer ends in the cleanup', {skip, timeout: 60000}, async t => {
  const started = performance.now();
  const {error, records} = await launch(t, 'stall', 1500);
  assert.match(String(error?.message), /did not start a session within 1\.5 s/);
  assert.ok(performance.now() - started < 30000);
  await gone([records[1].pid, records[1].browser]);
  assert.ok(!existsSync(records[1].profile), 'the profile was kept');
});

test('a status request that gets no answer ends in the cleanup', {skip, timeout: 60000}, async t => {
  const started = performance.now();
  const {error, records} = await launch(t, 'stall-status', 1500);
  assert.match(String(error?.message), /did not answer its status within 1\.5 s/);
  assert.ok(performance.now() - started < 30000);
  await gone([records[1].pid, records[1].browser]);
  assert.ok(!existsSync(records[1].profile), 'the profile was kept');
});

test('a BiDi subscription that gets no answer ends in the cleanup', {skip, timeout: 60000}, async t => {
  const started = performance.now();
  const {error, records} = await launch(t, 'stall-subscribe', 1500);
  assert.match(String(error?.message), /did not answer the BiDi subscription within 1\.5 s/);
  assert.ok(records.some(r => r.bidiMessage), 'the subscription never reached the socket');
  assert.ok(performance.now() - started < 30000);
  const listening = records.find(r => r.browser);
  await gone([listening.pid, listening.browser]);
  assert.ok(!existsSync(listening.profile), 'the profile was kept');
});

test('the deadline\'s SIGTERM to the launching process ends the driver group', {skip, timeout: 60000}, async t => {
  const {env, records} = setUp(t, 'stall');
  const child = spawn(process.execPath, ['--input-type=module', '-e',
    `const {firefox} = await import(${JSON.stringify(helper)});
     await firefox.launch({executablePath: '/nonexistent/firefox', startupMs: 600000});`],
  {env: {...process.env, ...env}, stdio: ['ignore', 'ignore', 'pipe']});
  const ended = new Promise(r => child.once('exit', (code, signal) => r({code, signal})));
  for (let end = Date.now() + 20000; !records().some(r => r.browser) && Date.now() < end;) await new Promise(r => setTimeout(r, 50));
  const listening = records().find(r => r.browser);
  assert.ok(listening, 'the stand-in never listened');
  child.kill('SIGTERM');
  assert.deepEqual(await ended, {code: null, signal: 'SIGTERM'});
  await gone([listening.pid, listening.browser]);
  assert.ok(listening.profile && !existsSync(listening.profile), 'the profile was kept');
});
