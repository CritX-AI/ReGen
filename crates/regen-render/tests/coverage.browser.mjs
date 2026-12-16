// SPDX-License-Identifier: Apache-2.0
// Run by coverage.browser.run.mjs beside this file (node coverage.browser.run.mjs TRACED_URL [SAMPLED_URL]
// [METRICS_ONLY_URL]) on fresh, visible, natively generated pages whose showcase names its records under `explore`:
// one with a full element trace and metrics, one with a sampled trace, one with metrics alone. The parent
// supplies a page handle (goto, evaluate, waitForSelector, click, keyboard.press). No fabricated scene or backend.
const require = (condition, message) => { if (!condition) throw new Error(message); };
const X = `document.querySelector('[data-regen-showcase]').rgxExplorer`;
const settle = page => page.evaluate(`new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 420))))`);
const press = async (page, selector) => { require(await page.evaluate(`(() => { const node = document.querySelector(${JSON.stringify(selector)}); if (!node) return false; node.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, view: window })); return true; })()`), `Missing control ${selector}`); await settle(page); };
async function open(page) {
  await page.waitForSelector('[data-rgx-entry]:not([hidden])');
  const before = await page.evaluate(`(() => { document.querySelector('[data-rgx-entry]').focus(); return { y: scrollY, high: document.documentElement.scrollHeight }; })()`);
  await press(page, '[data-rgx-entry]');
  await page.waitForSelector('dialog.rgx-dialog[open]');
  await press(page, '[data-rgx-tab="space"]');
  return before;
}
/// Follow a carried value through the actual faces, then restore the article.
export async function coverageExplorer(page) {
  const before=await open(page),state=()=>page.evaluate(`${X}.state.selection?.cell?.id`);
  const source=await page.evaluate(`${X}.scene.steps[0].links.find(l=>l.from&&l.to&&!${X}.scene.layers[0].cells.find(k=>k.id===l.from).holds).from`);
  await press(page,'.rgx-find');await page.evaluate(`(()=>{const e=document.querySelector('.rgx-review-nav input');e.value=${JSON.stringify(source)};e.dispatchEvent(new Event('input'))})()`);await settle(page);
  await press(page,`[data-rgx-endpoint="${source}"]`);require(await state()===source,'Find opens the listed member');
  require(await page.evaluate(`document.querySelectorAll('.fc-facing').length>0 && document.querySelector('.rgx-panel').hidden`),'Selection shows counterparts without opening details');
  await press(page,'[data-rgx-details]');const hops=await page.evaluate(`document.querySelectorAll('.rgx-path li').length`);require(hops>=2,'Details lists the path');await press(page,'[data-rgx-details]');
  await press(page,'[data-follow="1"]');const last=await state();require(last&&last!==source,'Follow forward arrives at the target');await press(page,'[data-follow="-1"]');require(await state()===source,'Follow back returns to the source');
  await press(page,'[data-rgx-home]');await press(page,'.fc-joint');require(await page.evaluate(`document.querySelector('.rgx-stage').dataset.pose==='spread'`),'Joint opens the comparison');
  for(const key of ['rules','measures']){await press(page,`[data-rgx-toggle="${key}"]`);require(await page.evaluate(`${X}.state.${key}`),`${key} on`);await press(page,`[data-rgx-toggle="${key}"]`)}
  await press(page,'.rgx-key [data-rgx-tone]');require(await page.evaluate(`!!document.querySelector('.rgx-stage [data-rgx-dim]')`),'Outcome highlight dims other marks');
  await press(page,'[data-rgx-close]');require(await page.evaluate(`!document.querySelector('.rgx-dialog').open && document.activeElement===document.querySelector('[data-rgx-entry]') && scrollY===${before.y} && document.documentElement.scrollHeight===${before.high}`),'Close restores the article');return {source,hops,last};
}
/// A sampled trace is labelled as sampled and keeps the record's totals.
export async function sampledTrace(page) {
  await open(page);
  const seen = await page.evaluate(`({ label: document.querySelector('.rgx-listing')?.title || '', mode: ${X}.scene.listing.mode, listed: ${X}.scene.listing.elements_listed, total: ${X}.scene.listing.elements_total,
    badge: document.querySelector('.rgx-badge').getAttribute('aria-label'), carried: ${X}.scene.steps[0].totals.carried, measured: ${X}.scene.steps[0].scope.measured })`);
  require(seen.mode === 'sampled' && seen.label.includes(`${seen.listed.toLocaleString('en-US')} of ${seen.total.toLocaleString('en-US')}`), 'A sampled view must give the number shown individually.');
  require(seen.badge.includes(`${seen.carried} of ${seen.measured}`), 'Counts must be the record totals, not what is listed.');
  return seen;
}
/// Metrics alone: ribbons and tables, and nothing that needs elements.
export async function metricsOnly(page) {
  const url=await page.evaluate('location.href');
  await open(page);
  await press(page,'[data-rgx-details]');
  const seen = await page.evaluate(`({ tracing: ${X}.scene.tracing, rows: document.querySelectorAll('.fc-tile').length, ribbons: document.querySelectorAll('.fc-joint').length,
    controls: [...document.querySelectorAll('[data-rgx-toggle]')].map(button => button.dataset.rgxToggle), find:document.querySelector('.rgx-find').hidden, said: document.querySelector('.rgx-main .rgx-panel').textContent })`);
  const single=await page.evaluate(`${X}.scene.steps.length===1`);
  require(!seen.tracing && seen.rows === 0 && (single ? await page.evaluate(`document.querySelector('.rgx-stage').dataset.pose==='spread'`) : seen.ribbons > 0), 'Metrics alone must show the comparison or joints and no element entries.');
  require(!seen.controls.includes('all') && seen.find && seen.said.includes('single elements cannot be followed'), 'Controls that need elements must be absent, and the scene must say why.');
  await press(page,'[data-rgx-details]');
  const step=await page.evaluate(`document.querySelector('.fc-joint')?.dataset.step ?? ${X}.scene.steps[0].id`);
  if(!single)await press(page,'.fc-joint');
  const mark='.fc-spine button[data-rgx-tone]',tone=await page.evaluate(`document.querySelector('${mark}').dataset.rgxTone`);
  const listen=()=>page.evaluate(`document.addEventListener('rgx-change',e=>document.lastPart=e.detail.part)`),
    read=()=>page.evaluate(`(() => {const d=document.querySelector('.rgx-detail');return [document.lastPart,d?.checkVisibility()?d.textContent:null]})()`);
  await listen();await press(page,mark);
  const [part,details]=await read();
  require(part===`step:${step}:outcome::${tone}` && details,'A counts-only outcome must report its state and open Details.');
  await page.goto(url);await page.waitForSelector('[data-rgx-entry]:not([hidden])');
  await listen();await page.evaluate(`${X}.open(${JSON.stringify(part)})`);
  const [replayed,text]=await read();
  require(replayed===part && text===details,'Reopening the counts-only outcome must restore its part and visible Details.');
  return { ribbons: seen.ribbons };
}
