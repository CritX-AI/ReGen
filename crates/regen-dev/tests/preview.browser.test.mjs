// SPDX-License-Identifier: Apache-2.0
// Use a local documentation build, Chromium and Playwright. No downloads.
import test from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {fileURLToPath} from 'node:url';

const {REGEN_BIN, CHROMIUM, PLAYWRIGHT_MODULE} = process.env;
const skip = !(REGEN_BIN && CHROMIUM && PLAYWRIGHT_MODULE) && 'Set REGEN_BIN, CHROMIUM and PLAYWRIGHT_MODULE';

test('live guide keeps a readable snapshot through failure, repair and page removal', {skip, timeout: 90000}, async t => {
  const root = mkdtempSync(join(tmpdir(), 'regen-live-'));
  const source = join(root, 'source'), inputs = join(root, 'inputs');
  mkdirSync(source);
  mkdirSync(inputs);
  const home = {source:'README.md', title:'Guide', slug:'', id:'home'};
  const notes = {source:'notes.md', title:'Notes', slug:'notes', id:'notes'};
  const select = pages => writeFileSync(join(inputs, 'pages.json'), JSON.stringify(pages));
  const save = bytes => writeFileSync(join(source, notes.source), bytes);
  const content = text => `# Notes\n\n${text}\n\n## More detail\n\n${'A paragraph of notes.\n\n'.repeat(90)}`;
  select([home, notes]);
  writeFileSync(join(source, home.source), '# Guide\n\nThe front page.\n');
  save(content('First draft.'));
  const child = spawn(REGEN_BIN, ['docs-dev', '--session', 'continuity', '--source-root', source,
    '--inputs-root', inputs, '--resource-root', fileURLToPath(new URL('../../../', import.meta.url)),
    '--output', join(root, 'live'), '--evidence', 'complete'], {stdio:['pipe', 'pipe', 'inherit']});
  const closed = once(child, 'close');
  t.after(async () => {
    if (child.exitCode === null) child.stdin.end('\n');
    const [exit] = await closed;
    rmSync(root, {recursive:true, force:true});
    assert.equal(exit, 0);
  });
  const lines = createInterface({input:child.stdout});
  const {value} = await lines[Symbol.asyncIterator]().next();
  assert.ok(value, 'docs-dev stopped before announcing a generation');
  const ready = JSON.parse(value);
  const catalog = () => JSON.parse(readFileSync(ready.editor_session, 'utf8')).generation;
  const {chromium} = await import(PLAYWRIGHT_MODULE);
  const browser = await chromium.launch({executablePath:CHROMIUM});
  t.after(() => browser.close());
  const context = await browser.newContext({reducedMotion:'reduce'});
  const page = await context.newPage();
  const wait = (tab, state) => tab.waitForSelector(`body[data-state="${state}"] #preview:visible`);
  const frame = tab => tab.frameLocator('#preview');
  const preview = new URL('__regen/preview/continuity/guide/notes/index.html#more-detail', ready.url);
  await page.goto(new URL('__regen/preview/continuity/', ready.url).href);
  await wait(page, 'installed');
  await frame(page).getByText('The front page.', {exact:true}).waitFor();
  await page.goto(preview.href.replace('index.html', ''));
  await wait(page, 'installed');
  const first = catalog();
  const snapshot = await page.locator('#open').getAttribute('href');
  assert.equal(snapshot, new URL(`g/${first}/guide/notes/index.html#more-detail`, ready.url).href);
  await frame(page).locator('.source-note > summary').click();
  const sourceTab = context.waitForEvent('page');
  await frame(page).locator('#regen-documentation-source-path a').click();
  const originalSource = await sourceTab;
  await originalSource.waitForLoadState();
  assert.match(await originalSource.locator('body').innerText(), /# Notes/);
  await originalSource.close();
  await frame(page).getByText('First draft.', {exact:true}).waitFor();
  const direct = await context.newPage();
  await direct.goto(snapshot);
  assert.equal(direct.url(), snapshot);
  await direct.getByText('First draft.', {exact:true}).waitFor();

  save(Uint8Array.of(0xff));
  await wait(page, 'failed');
  assert.equal(catalog(), first);
  await frame(page).getByText('First draft.', {exact:true}).waitFor();
  await page.reload();
  await wait(page, 'failed');
  await frame(page).getByText('First draft.', {exact:true}).waitFor();
  const rootTab = await context.newPage();
  await rootTab.goto(ready.url);
  await wait(rootTab, 'failed');
  await frame(rootTab).getByText('The front page.', {exact:true}).waitFor();
  await rootTab.close();

  // Hold the real replacement document in transit. The original remains usable,
  // and a scroll during the handover is the one the replacement must inherit.
  let release, hold;
  const paused = new Promise(resolve => { release = resolve; });
  const pending = new Promise(resolve => { hold = resolve; });
  await page.route(url => url.pathname.endsWith('/guide/notes/index.html'), async route => {
    if (route.request().resourceType() === 'document') {
      hold();
      await paused;
    }
    await route.continue();
  });
  save(content('Second draft.'));
  await pending;
  const second = catalog();
  assert.notEqual(second, first);
  const top = await frame(page).locator('body').evaluate(() => {
    window.scrollTo(0, 715);
    return window.scrollY;
  });
  assert.equal(top, 715);
  assert.equal(await page.locator('#generation').textContent(), first);
  assert.ok(await frame(page).getByText('First draft.', {exact:true}).isVisible());
  release();
  await wait(page, 'installed');
  await frame(page).getByText('Second draft.', {exact:true}).waitFor();
  assert.equal(await page.locator('#generation').textContent(), second);
  assert.equal(await frame(page).locator('body').evaluate(() => window.scrollY), top);
  assert.equal(page.url(), preview.href);
  const next = new URL(`g/${second}/guide/notes/index.html#more-detail`, ready.url).href;
  assert.equal(await page.locator('#open').getAttribute('href'), next);
  const original = await page.evaluate(async url => (await fetch(url, {redirect:'error'})).text(), snapshot);
  assert.match(original, /First draft\./);
  for (const id of [first, second]) {
    const report = await context.request.get(new URL(`g/${id}/guide/regen-site.json`, ready.url).href);
    assert.equal(report.status(), 404);
  }
  await direct.reload();
  await wait(direct, 'installed');
  assert.equal(direct.url(), preview.href);
  await frame(direct).getByText('Second draft.', {exact:true}).waitFor();

  select([home]);
  await wait(page, 'missing');
  await frame(page).getByText('The front page.', {exact:true}).waitFor();
  assert.equal(page.url(), ready.url);
  const expired = await direct.goto(snapshot);
  assert.equal(expired.status(), 404);
  await direct.getByRole('link', {name:'Open the live preview'}).click();
  await wait(direct, 'installed');
  await frame(direct).getByText('The front page.', {exact:true}).waitFor();
});
