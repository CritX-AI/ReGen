// SPDX-License-Identifier: Apache-2.0
// Parent for coverage.browser.mjs: drives headless Chromium over its DevTools protocol, with no dependency.
// Usage: node coverage.browser.run.mjs TRACED_URL [SAMPLED_URL] [METRICS_ONLY_URL]
//   TRACED_URL        a generated page whose showcase names an element trace (the documentation landing page)
//   SAMPLED_URL       a page generated from a sampled trace; METRICS_ONLY_URL one from metrics alone
// Environment: CHROMIUM names the browser binary (default chromium). Exit status 1 when a check fails.
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as checks from './coverage.browser.mjs';

const urls = process.argv.slice(2);
if (!urls.length) { console.error('usage: node coverage.browser.run.mjs TRACED_URL [SAMPLED_URL] [METRICS_ONLY_URL]'); process.exit(2); }
const profile = mkdtempSync(join(tmpdir(), 'regen-coverage-'));
const browser = spawn(process.env.CHROMIUM || 'chromium', ['--headless=new', '--no-first-run', '--hide-scrollbars', `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--window-size=1440,900', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
const endpoint = await new Promise((resolve, reject) => { let seen = ''; const timer = setTimeout(() => reject(new Error(`no DevTools endpoint: ${seen}`)), 15000);
  browser.stderr.on('data', data => { seen += data; const found = seen.match(/DevTools listening on (ws:\/\/\S+)/); if (found) { clearTimeout(timer); resolve(found[1]); } }); });
const target = (await (await fetch(`http://127.0.0.1:${new URL(endpoint).port}/json/list`)).json()).find(entry => entry.type === 'page');
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(resolve => socket.addEventListener('open', resolve, { once: true }));
let serial = 0; const pending = new Map(), waiting = [];
socket.addEventListener('message', event => { const message = JSON.parse(event.data);
  if (message.id && pending.has(message.id)) { const { resolve, reject } = pending.get(message.id); pending.delete(message.id); if (message.error) reject(new Error(JSON.stringify(message.error))); else resolve(message.result); }
  else for (const listener of [...waiting]) listener(message); });
const send = (method, params = {}) => new Promise((resolve, reject) => { const id = ++serial; pending.set(id, { resolve, reject }); socket.send(JSON.stringify({ id, method, params })); });
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
const evaluate = async code => { const reply = await send('Runtime.evaluate', { expression: typeof code === 'string' ? code : `(${code})()`, awaitPromise: true, returnByValue: true }); if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description || reply.exceptionDetails.text); return reply.result.value; };
const keys = { Enter: 13, Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, End: 35, Home: 36 };
const page = { evaluate, goto: url => visit(url),
  async waitForSelector(selector) { for (let tries = 0; tries < 80; tries++) { if (await evaluate(`!!document.querySelector(${JSON.stringify(selector)})`)) return; await pause(100); } throw new Error(`No ${selector} within 8 s.`); },
  async click(selector) { const box = await evaluate(`(box => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 }))(document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect())`);
    for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: box.x, y: box.y, button: 'left', clickCount: 1 }); await pause(250); },
  keyboard: { async press(key) { const event = { key, code: key, windowsVirtualKeyCode: keys[key] || key.toUpperCase().charCodeAt(0) }; if (key === 'Enter') event.text = '\r';
    await send('Input.dispatchKeyEvent', { type: key.length === 1 || key === 'Enter' ? 'keyDown' : 'rawKeyDown', ...event }); await send('Input.dispatchKeyEvent', { type: 'keyUp', ...event }); await pause(200); } } };
const visit = async url => { const loaded = new Promise(resolve => { const listener = message => { if (message.method === 'Page.loadEventFired') { waiting.splice(waiting.indexOf(listener), 1); resolve(); } }; waiting.push(listener); });
  await send('Page.navigate', { url: 'about:blank' }); await loaded;
  const again = new Promise(resolve => { const listener = message => { if (message.method === 'Page.loadEventFired') { waiting.splice(waiting.indexOf(listener), 1); resolve(); } }; waiting.push(listener); });
  await send('Page.navigate', { url }); await again; await pause(600); };
await send('Page.enable'); await send('Runtime.enable');
await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
let failed = 0;
for (const [index, name] of ['coverageExplorer', 'sampledTrace', 'metricsOnly'].entries()) {
  if (!urls[index]) { console.log(`${name}: not run, no page given`); continue; }
  try { await visit(urls[index]); console.log(`${name}: ok ${JSON.stringify(await checks[name](page))}`); } catch (error) { failed++; console.log(`${name}: FAILED ${error.message}`); }
}
socket.close(); browser.kill('SIGKILL'); await pause(200); rmSync(profile, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
