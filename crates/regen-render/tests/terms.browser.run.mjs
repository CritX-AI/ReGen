// SPDX-License-Identifier: Apache-2.0
// Browser check of term help (regen-terms.js) on the generated glossary example, in headless
// Chromium over its DevTools protocol, with no dependency. Build the example first:
//   regen documentation --glossary docs/glossary.json --glossary-page p03-glossary \
//     examples/glossary PREPARED STAGE .          (PREPARED/pages.json: the selection's pages)
// Usage: node terms.browser.run.mjs STAGE/guide [SCREENSHOT_DIRECTORY]
// Environment: CHROMIUM names the browser (default chromium); PROFILE_ROOT the directory of its
// temporary profile (default TMPDIR), which is removed; the browser is killed at the end.
// Exit status 1 when a check fails.
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [guideArgument, shots] = process.argv.slice(2);
if (!guideArgument) { console.error('usage: node terms.browser.run.mjs STAGE/guide [SCREENSHOT_DIRECTORY]'); process.exit(2); }
const guide = resolve(guideArgument);
const url = (page, query = '') => `${pathToFileURL(join(guide, page)).href}${query}`;
if (shots) mkdirSync(shots, { recursive: true });
const profile = mkdtempSync(join(process.env.PROFILE_ROOT || tmpdir(), 'regen-terms-'));
const browser = spawn(process.env.CHROMIUM || 'chromium', ['--headless=new', '--no-first-run', '--hide-scrollbars', '--allow-file-access-from-files',
  `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--window-size=1280,900', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
let failed = 0;
const errors = [];
try {
  const endpoint = await new Promise((resolve, reject) => { let seen = ''; const timer = setTimeout(() => reject(new Error(`no DevTools endpoint: ${seen}`)), 15000);
    browser.stderr.on('data', data => { seen += data; const found = seen.match(/DevTools listening on (ws:\/\/\S+)/); if (found) { clearTimeout(timer); resolve(found[1]); } }); });
  const target = (await (await fetch(`http://127.0.0.1:${new URL(endpoint).port}/json/list`)).json()).find(entry => entry.type === 'page');
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise(resolve => socket.addEventListener('open', resolve, { once: true }));
  let serial = 0; const pending = new Map(), waiting = [];
  socket.addEventListener('message', event => { const message = JSON.parse(event.data);
    if (message.id && pending.has(message.id)) { const { resolve, reject } = pending.get(message.id); pending.delete(message.id); if (message.error) reject(new Error(JSON.stringify(message.error))); else resolve(message.result); }
    else { if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails.exception?.description || message.params.exceptionDetails.text);
      if (message.method === 'Runtime.consoleAPICalled' && message.params.type === 'error') errors.push(message.params.args.map(arg => arg.value ?? arg.description).join(' '));
      for (const listener of [...waiting]) listener(message); } });
  const send = (method, params = {}) => new Promise((resolve, reject) => { const id = ++serial; pending.set(id, { resolve, reject }); socket.send(JSON.stringify({ id, method, params })); });
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  const evaluate = async code => { const reply = await send('Runtime.evaluate', { expression: `(${code})()`, awaitPromise: true, returnByValue: true });
    if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description || reply.exceptionDetails.text); return reply.result.value; };
  const visit = async address => { const loaded = new Promise(resolve => { const listener = message => { if (message.method === 'Page.loadEventFired') { waiting.splice(waiting.indexOf(listener), 1); resolve(); } }; waiting.push(listener); });
    await send('Page.navigate', { url: address }); await loaded; await pause(400); };
  const key = async (name, code) => { for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: name, code: name, windowsVirtualKeyCode: code }); await pause(150); };
  // A screenshot waits out the overlay's short fade.
  const shot = async name => { if (!shots) return; await pause(250); const { data } = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(join(shots, `${name}.png`), Buffer.from(data, 'base64')); };
  const check = async (name, run) => { try { const detail = await run(); console.log(`${name}: ok${detail === undefined ? '' : ` ${JSON.stringify(detail)}`}`); } catch (error) { failed++; console.log(`${name}: FAILED ${error.message}`); } };
  const require = (condition, message) => { if (!condition) throw new Error(message); };
  await send('Page.enable'); await send('Runtime.enable');
  // A headless page has no window focus: emulate it, so focus and blur reach the page.
  await send('Emulation.setFocusEmulationEnabled', { enabled: true });
  await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  // The layout of the article in each mode: a mark decorates text in place.
  const layout = () => evaluate(() => { const article = document.querySelector('main article'); const box = article.getBoundingClientRect();
    return { height: Math.round(box.height), width: Math.round(box.width), page: document.documentElement.scrollHeight }; });

  await visit(url('index.html'));
  const off = await layout();
  await check('off by default: nothing marked, references are plain links', async () => {
    const state = await evaluate(() => ({ mode: document.documentElement.dataset.regenTerms, marked: document.querySelectorAll('[data-regen-mark]').length,
      marks: document.querySelectorAll('.regen-term').length, references: document.querySelectorAll('a.regen-term-ref[href*="#critic"]').length,
      settings: !!document.querySelector('[data-regen-terms-settings]:not([hidden]) select[name="regen-terms-mode"]') }));
    require(state.mode === 'off' && state.marked === 0 && state.marks > 10 && state.references === 2 && state.settings, JSON.stringify(state));
    await evaluate(() => document.querySelector('a.regen-term-ref').focus());
    require(await evaluate(() => !document.getElementById('regen-terms-tip') || document.getElementById('regen-terms-tip').hidden), 'a tooltip opened while term help is off');
    return state;
  });
  await shot('1-off');

  await visit(url('index.html', '?terms=hints'));
  await check('?terms=hints marks selected terms quietly, one tab stop per term, layout unchanged', async () => {
    const state = await evaluate(() => { const marks = [...document.querySelectorAll('.regen-term[data-regen-mark="hints"]')];
      const style = getComputedStyle(marks[0]);
      return { mode: document.documentElement.dataset.regenTerms, marked: marks.length, focusable: marks.filter(mark => mark.tabIndex === 0).length,
        distinct: new Set(marks.map(mark => mark.dataset.term)).size, links: document.querySelectorAll('a.regen-term-link').length,
        decoration: `${style.textDecorationLine} ${style.textDecorationStyle}`, stored: localStorage.getItem('regen.terms.v1') }; });
    require(state.mode === 'hints' && state.marked > 10 && state.focusable === state.distinct && state.links === 0, JSON.stringify(state));
    require(state.decoration === 'underline dotted' && state.stored === null, JSON.stringify(state));
    const now = await layout();
    require(now.height === off.height && now.page === off.page, `layout moved: ${JSON.stringify([off, now])}`);
    return state;
  });
  await shot('2-hints');
  await check('focus explains a term in an overlay, Escape dismisses it, nothing moves', async () => {
    const before = await layout();
    const tip = await evaluate(() => { const mark = document.querySelector('.regen-term[data-term="packet"][tabindex="0"]'); mark.focus();
      const tip = document.getElementById('regen-terms-tip'); const box = tip.getBoundingClientRect(); const term = mark.getBoundingClientRect();
      return { shown: !tip.hidden, role: tip.getAttribute('role'), described: mark.getAttribute('aria-describedby'), text: tip.textContent,
        below: box.top >= term.bottom - 1, position: getComputedStyle(tip).position, open: tip.matches(':popover-open') }; });
    require(tip.shown && tip.role === 'tooltip' && tip.described === 'regen-terms-tip' && tip.position === 'fixed', JSON.stringify(tip));
    require(tip.text.startsWith('packetOne closed manifest') && tip.text.endsWith('Open in glossary'), tip.text);
    const after = await layout();
    require(after.height === before.height && after.page === before.page, 'the tooltip moved the page');
    await shot('3-hints-tooltip');
    await key('Escape', 27);
    require(await evaluate(() => document.getElementById('regen-terms-tip').hidden && !document.querySelector('[aria-describedby="regen-terms-tip"]')), 'Escape left the tooltip open');
    return { below: tip.below, popover: tip.open };
  });
  await check('an abbreviation shows its expansion; an instance its concept', async () => {
    const texts = await evaluate(() => { const show = (id, written) => { const mark = [...document.querySelectorAll(`.regen-term[data-term="${id}"]`)].find(item => item.textContent === written);
      mark.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
      const text = document.getElementById('regen-terms-tip').textContent; mark.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); return text; };
      return [show('assumption-of-use', 'AoU'), show('aou-1', 'AoU-1')]; });
    const abbreviation = texts.find(text => text.startsWith('AoU: '));
    require(abbreviation && abbreviation.startsWith('AoU: assumption of use'), JSON.stringify(texts));
    require(texts[1].startsWith('AoU-1One of the assumptions of use'), texts[1]);
    return texts.map(text => text.slice(0, 60));
  });
  await check('the settings open in Reading options; filters reduce the marks', async () => {
    const state = await evaluate(() => { document.querySelector('[data-reading-options]').open = true;
      const filters = document.querySelector('[data-regen-terms-filters]');
      const select = document.querySelector('select[name="regen-terms-experience"]'); select.value = 'expert'; select.dispatchEvent(new Event('change', { bubbles: true }));
      const expert = document.querySelectorAll('.regen-term[data-regen-mark]').length;
      const stored = JSON.parse(localStorage.getItem('regen.terms.v1'));
      return { filters: !filters.hidden, expert, stored, mode: document.documentElement.dataset.regenTerms }; });
    require(state.filters && state.expert > 0 && state.stored.experience === 'expert' && state.stored.mode === 'off' && state.mode === 'hints', JSON.stringify(state));
    await shot('4-reading-options');
    await evaluate(() => { const select = document.querySelector('select[name="regen-terms-experience"]'); select.value = 'new'; select.dispatchEvent(new Event('change', { bubbles: true }));
      document.querySelector('[data-reading-options]').open = false; });
    return state;
  });

  await check('keyboard in hints mode: Enter explains and pins, Enter again opens the entry', async () => {
    await evaluate(() => { document.querySelector('[data-reading-options]').open = false; document.querySelector('.regen-term[data-term="manifest"][tabindex="0"]').focus(); });
    await key('Enter', 13);
    const pinned = await evaluate(() => { const tip = document.getElementById('regen-terms-tip');
      return { pinned: !tip.hidden && tip.hasAttribute('data-pinned'), text: tip.textContent, focused: document.activeElement.dataset.term }; });
    require(pinned.pinned && pinned.focused === 'manifest' && pinned.text.endsWith('Open in glossary, or press the term again'), JSON.stringify(pinned));
    await shot('3b-hints-pinned');
    await key('Enter', 13);
    await pause(800);
    const at = await evaluate(() => ({ path: location.pathname, hash: location.hash }));
    require(at.path.endsWith('/glossary/index.html') && at.hash === '#manifest', JSON.stringify(at));
    return at;
  });

  await visit(url('index.html', '?terms=links'));
  await check('?terms=links makes every selected use a link to its entry, layout unchanged', async () => {
    const state = await evaluate(() => ({ links: [...document.querySelectorAll('.regen-term > a.regen-term-link')].map(link => link.getAttribute('href')),
      marks: document.querySelectorAll('.regen-term[data-regen-mark="links"]').length }));
    require(state.links.length === state.marks && state.links.length > 10 && state.links.every(href => /^glossary\/index\.html#[a-z0-9-]+$/.test(href)), JSON.stringify(state));
    const now = await layout();
    require(now.height === off.height && now.page === off.page, `layout moved: ${JSON.stringify([off, now])}`);
    await evaluate(() => document.querySelector('.regen-term[data-term="manifest"] > a').focus());
    require(await evaluate(() => document.querySelector('.regen-term[data-term="manifest"] > a').getAttribute('aria-describedby') === 'regen-terms-tip'), 'the focused link is not described');
    await shot('5-links-tooltip');
    return { links: state.links.length };
  });

  await visit(url('argument/index.html', '?terms=hints'));
  await check('the diagram inspector marks the terms of a statement', async () => {
    await evaluate(() => document.querySelector('svg.rgd-svg a.rgd-node[data-node="G1"]').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window })));
    await pause(500);
    const state = await evaluate(() => { const statement = document.querySelector('.rgd-focus-statement');
      return { text: statement?.textContent, marks: [...(statement?.querySelectorAll('.regen-term[data-regen-mark]') || [])].map(mark => mark.dataset.term) }; });
    require(state.marks.includes('packet') && state.marks.includes('assumption-of-use'), JSON.stringify(state));
    await evaluate(() => document.querySelector('.rgd-focus-statement .regen-term[data-term="assumption-of-use"]').dispatchEvent(new FocusEvent('focusin', { bubbles: true })));
    await shot('6-inspector-tooltip');
    return state;
  });

  await visit(url('glossary/index.html', '?terms=hints'));
  await check('the glossary page offers a choice per entry, which the other pages follow', async () => {
    const count = await evaluate(() => { const choices = document.querySelectorAll('select.regen-terms-choice:not([hidden])');
      const packet = document.querySelector('[data-regen-term-entry="packet"] select.regen-terms-choice'); packet.value = 'never'; packet.dispatchEvent(new Event('change', { bubbles: true }));
      return choices.length; });
    require(count === 11, `choices ${count}`);
    await shot('7-glossary');
    await visit(url('index.html', '?terms=hints'));
    const packets = await evaluate(() => document.querySelectorAll('.regen-term[data-term="packet"][data-regen-mark]').length);
    require(packets === 0, `packet still marked ${packets}`);
    await evaluate(() => localStorage.removeItem('regen.terms.v1'));
    return { choices: count };
  });

  await visit(url('index.html', '?terms=hints'));
  await check('print and forced colours keep marks quiet; reduced motion has no transition', async () => {
    await send('Emulation.setEmulatedMedia', { media: 'print' });
    const print = await evaluate(() => getComputedStyle(document.querySelector('.regen-term[data-regen-mark]')).textDecorationLine);
    await send('Emulation.setEmulatedMedia', { media: '', features: [{ name: 'forced-colors', value: 'active' }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
    const forced = await evaluate(() => { const mark = document.querySelector('.regen-term[data-regen-mark]'); mark.focus();
      return { decoration: getComputedStyle(mark).textDecorationLine, transition: getComputedStyle(document.getElementById('regen-terms-tip')).transitionDuration }; });
    await send('Emulation.setEmulatedMedia', { media: '', features: [] });
    require(print === 'none' && forced.decoration === 'underline' && forced.transition === '0s', JSON.stringify({ print, forced }));
    return { print, forced };
  });
  await check('no script error on any page', async () => { require(!errors.length, errors.join(' | ')); });
  socket.close();
} catch (error) {
  failed++; console.log(`browser: FAILED ${error.message}`);
} finally {
  browser.kill('SIGKILL');
  await new Promise(resolve => setTimeout(resolve, 200));
  rmSync(profile, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
