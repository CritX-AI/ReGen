// SPDX-License-Identifier: Apache-2.0
// Run by coverage.browser.run.mjs beside this file (node coverage.browser.run.mjs TRACED_URL [SAMPLED_URL]
// [METRICS_ONLY_URL]) on fresh, visible, natively generated pages whose showcase names its records under `explore`:
// one with a full element trace and metrics, one with a sampled trace, one with metrics alone. The parent
// supplies a page handle (goto, evaluate, waitForSelector, click, keyboard.press). No fabricated scene or backend.
const require = (condition, message) => { if (!condition) throw new Error(message); };
const X = `document.querySelector('[data-regen-showcase]').rgxExplorer`;
const settle = page => page.evaluate(`new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 40))))`);
const press = async (page, selector) => { require(await page.evaluate(`(() => { const node = document.querySelector(${JSON.stringify(selector)}); if (!node) return false; node.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, view: window })); return true; })()`), `Missing control ${selector}`); await settle(page); };
async function open(page) {
  await page.waitForSelector('[data-rgx-entry]:not([hidden])');
  const before = await page.evaluate(`(() => { document.querySelector('[data-rgx-entry]').focus(); return { y: scrollY, high: document.documentElement.scrollHeight }; })()`);
  await press(page, '[data-rgx-entry]');
  await page.waitForSelector('dialog.rgx-dialog[open]');
  await press(page, '[data-rgx-tab="space"]');
  return before;
}
export async function coverageExplorer(page) {
  const before=await open(page);
  const state=()=>page.evaluate(`${X}.state.selection?.cell?.id`);
  const seen=await page.evaluate(`(() => {
    const {layers,steps}=${X}.scene;
    return {nodes:document.querySelectorAll('.rgx-graph button').length,expected:layers.length+steps.length,
      tabs:[...document.querySelectorAll('.rgx-bar [role=tab]')].map(t=>t.dataset.rgxTab),
      pair:steps[0].links.find(l=>l.to&&layers[0].cells.some(c=>c.id===l.from&&c.span))};
  })()`);
  require(seen.nodes===seen.expected,'The overview must expose every joint and artifact');
  require(seen.tabs.join(' ')==='space trace account difference','The four views must be accessible');
  await press(page,'.rgx-joint');
  await press(page,`[data-cell="${seen.pair.from}"]`);
  await page.keyboard.press('ArrowRight');require(await state()===seen.pair.to,'Follow the mapping forward');
  await page.keyboard.press('ArrowLeft');require(await state()===seen.pair.from,'Return to the source');
  await press(page,'[data-rgx-trace]');
  require(await page.evaluate(`document.querySelector('.rgx-hop')?.innerText.includes('bytes')`),'The recorded ranges belong on the path');
  await press(page,'[data-rgx-tab=account]');
  await press(page,'.rgx-stage [aria-pressed]');
  require(await page.evaluate(`decodeURIComponent(location.hash).endsWith('question:omitted')`),'Keep the legacy exclusions route');
  await press(page,'[data-rgx-tab=difference]');
  require(await page.evaluate(`document.querySelectorAll('.rgx-diff').length>0`),'Show recorded differences');
  await press(page,'[data-rgx-close]');
  require(await page.evaluate(`!document.querySelector('.rgx-dialog').open && document.activeElement===document.querySelector('[data-rgx-entry]') && scrollY===${before.y} && document.documentElement.scrollHeight===${before.high}`),'Return to the article');
  return {nodes:seen.nodes,tabs:seen.tabs};
}
export async function sampledTrace(page) {
  await open(page);
  const seen = await page.evaluate(`({ label: document.querySelector('.rgx-listing')?.title || '', mode: ${X}.scene.listing.mode, listed: ${X}.scene.listing.elements_listed, total: ${X}.scene.listing.elements_total,
    badge: document.querySelector('.rgx-joint').getAttribute('aria-label'), carried: ${X}.scene.steps[0].totals.carried, measured: ${X}.scene.steps[0].scope.measured })`);
  require(seen.mode==='sampled'&&seen.label.includes(`${seen.listed.toLocaleString('en-US')} of ${seen.total.toLocaleString('en-US')}`),'Label the sampled listing');
  require(seen.badge.includes(`${seen.carried} of ${seen.measured}`),'Display measured totals independent of sampling');
  return seen;
}
export async function metricsOnly(page) {
  const url=await page.evaluate('location.href');
  await open(page);
  await press(page,'.rgx-joint');
  const seen=await page.evaluate(`({
    hidden:document.querySelector('.rgx-bar input').hidden,
    text:document.querySelector('.rgx-panel').innerText,
    counts:document.querySelectorAll('.rgx-counts [data-rgx-tone]').length,
    expected:${X}.scene.steps[0].links.length,
    elements:document.querySelectorAll('[data-cell]').length
  })`);
  require(seen.hidden&&!seen.elements&&seen.text.includes('counts only'),'A metrics-only scene must explain its granularity');
  require(seen.counts===seen.expected&&seen.counts>0,'Report rule counts without listing individual elements');
  await press(page,'.rgx-counts [data-rgx-tone]');
  const part=await page.evaluate('location.hash');
  await page.goto(url.split('#')[0]+part);
  await page.waitForSelector('.rgx-panel details[data-rgx-rule][open]');
  require(await page.evaluate('location.hash')===part,'The selected rule must survive a reload');
  await press(page,'[data-rgx-tab=account]');
  const account=await page.evaluate(`(() => {
    const reasons=document.querySelector('.rgx-ledger .rgx-reasons');
    const step=${X}.scene.steps[0];
    return {text:reasons.innerText,details:reasons.querySelectorAll('details').length,
      exclusions:step.links.filter(l=>l.state==='excluded').map(l=>step.rules[l.rule].label)};
  })()`);
  require(!account.text.includes('Source, Carried'),'A mapped rule without endpoints is not an end mark');
  require(!account.details,'Rule counts without endpoints must not open empty disclosures');
  require(account.exclusions.every(label=>account.text.includes(label)),'Keep the exclusion summaries');
  return {counts:seen.counts};
}
