// SPDX-License-Identifier: Apache-2.0
// Supply the installed index.html and its original set.json. Originals live at
// their logical keys relative to that set. No browser or package downloads.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {dirname,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const {REGEN_GSN_PAGE:entry,REGEN_GSN_SET:setPath,PLAYWRIGHT_MODULE,CHROMIUM} = process.env;
const json = path => JSON.parse(readFileSync(path,'utf8'));
function originals() {
  const set = json(setPath), nodes = [], links = [], cases = new Map();
  for (const {id,key} of set.cases) cases.set(id,json(resolve(dirname(setPath),key)));
  const sorted = [...cases.keys()].sort();
  const identity = (product,id) => cases.size === 1 ? id :
    product.length + id.length < 128 ? `${product}:${id}` : `c${sorted.indexOf(product)+1}.${id}`;
  const scopes = new Map();
  for (const [product,doc] of cases) {
    const name = id => identity(product,id);
    scopes.set(product,{
      root:name(doc.case.root_goal),
      nodes:doc.nodes.map(n => [name(n.id),n.statement]),
      links:doc.links.map(l => [l.kind,name(l.from),name(l.to),name(l.id)]),
      children:[...new Set(doc.nodes.filter(n => n.away).map(n => n.away.module))].sort()
    });
    for (const node of doc.nodes) {
      nodes.push([name(node.id),node.statement]);
      if (node.away) {
        const target = node.away.module, goal = node.away.goal || cases.get(target).case.root_goal;
        links.push(['join',name(node.id),identity(target,goal)]);
      }
    }
    for (const edge of doc.links) links.push([edge.kind,name(edge.from),name(edge.to),name(edge.id)]);
  }
  return {nodes,links,cases:[...cases.keys()],scopes,root:set.root};
}

function drawing() {
  const map = document.querySelector('.rgd-map'), host = map.querySelector('.rgd-map-scroll');
  const nodes = [], links = [], boxes = [], faults = [], shapes = [];
  const rect = element => element.getBoundingClientRect();
  const svg = map.querySelector('.rgd-svg'), frame = rect(host), world = rect(svg);
  const scene = svg.viewBox.baseVal;
  if (!world.width || !world.height || Math.max(scene.width,scene.height)>16384) faults.push('invalid world');
  for (const element of [svg,...svg.querySelectorAll('g,rect,text,path,ellipse')]) {
    for (const attr of element.attributes) {
      if (/^(viewBox|data-map-box|transform|d|x|y|width|height|font-size|rx|ry|cx|cy)$/.test(attr.name) &&
          /NaN|Infinity|\.\d{3}/.test(attr.value)) faults.push(`coordinate ${attr.value}`);
    }
  }
  if (world.left < frame.left-1 || world.right > frame.right+1 || world.top < frame.top-1 || world.bottom > frame.bottom+1) faults.push('not fitted');
  for (const heading of map.querySelectorAll('[data-map-heading]:not([hidden])')) {
    const text = heading.querySelector('text'), name = rect(text), band = rect(heading.querySelector('rect'));
    if (matchMedia('print').matches && Math.abs(parseFloat(getComputedStyle(text).fontSize)-Number(text.getAttribute('font-size')))>.01)
      faults.push(`screen zoom changed printed heading size ${heading.dataset.mapHeading}`);
    if (name.left < band.left-1 || name.right > band.right+1 || name.top < band.top-1 || name.bottom > band.bottom+1)
      faults.push(`heading outside band ${heading.dataset.mapHeading}`);
  }
  for (const node of map.querySelectorAll('[data-map-box]:not([hidden])')) {
    const link = node.querySelector('a'), id = link.dataset.node, bounds = rect(link.querySelector('[data-role="bounds"]'));
    if (!bounds.width || !bounds.height) faults.push(`invisible ${id}`);
    for (const [other,r] of boxes) if (Math.min(r.right,bounds.right)>Math.max(r.left,bounds.left)+.5 && Math.min(r.bottom,bounds.bottom)>Math.max(r.top,bounds.top)+.5) faults.push(`${id} overlaps ${other}`);
    boxes.push([id,bounds]);
    const [x,y,w,h] = node.dataset.mapBox.split(' ').map(Number);
    const shape = link.querySelector('[data-role="bounds"]'), body = shape.getBBox();
    const tag = node.querySelector('.rgd-map-id');
    if (svg.hasAttribute('data-isolated') && matchMedia('screen').matches) {
      const label = getComputedStyle(link.querySelector('.rgd-label'));
      if (parseFloat(label.fontSize)*svg.getScreenCTM().a < 9.99 &&
          (label.visibility !== 'hidden' || !tag?.getClientRects().length))
        faults.push(`unreadable fitted label ${id}`);
    }
    if (tag && getComputedStyle(tag).display !== 'none') {
      const area = tag.getBBox();
      const band = link.querySelector('.rgd-gsn-band');
      if (band && area.y+area.height >= band.getBBox().y) faults.push(`overview ID touches module band ${id}`);
      for (const left of [area.x,area.x+area.width]) for (const top of [area.y,area.y+area.height]) {
        if (!shape.isPointInFill(new DOMPoint(left,top))) faults.push(`overview ID outside ${id}`);
      }
    }
    if (x<0 || y<0 || x+w>scene.width+.02 || y+h>scene.height+.02 ||
        Math.abs(body.width-w)>.02 || body.height>h+.02) faults.push(`bounds ${id}`);
    if (shape.tagName==='ellipse' && shape.rx.baseVal.value===shape.ry.baseVal.value) {
      const tag = link.querySelector('.rgd-label').getBBox();
      for (const left of [tag.x,tag.x+tag.width]) for (const top of [tag.y,tag.y+tag.height]) {
        if (!shape.isPointInFill(new DOMPoint(left,top))) faults.push(`label outside circle ${id}`);
      }
    }
    shapes.push({id,x,y,w,h,shape});
    const detail = document.getElementById(link.getAttribute('href').slice(1));
    const row = document.querySelector(`[data-case-node="${CSS.escape(id)}"]`);
    const head = row.dataset.caseAliases.split(' ').map(alias=>document.getElementById(alias))
      .find(d=>d.closest('.rgd-view').querySelector('[data-detail-node]')===d);
    if (head && head!==detail) faults.push(`wrong focused view ${id}`);
    nodes.push([id,detail.querySelector('[data-rgd-statement]').textContent]);
  }
  for (const item of map.querySelectorAll('[data-map-link]:not([hidden])')) {
    const {mapLink:kind,from,to} = item.dataset;
    const path = item.querySelector('path');
    if (!path.getTotalLength()) faults.push(`empty ${from} ${to}`);
    const points = path.getAttribute('d').split(/[ML]/).slice(1).map(pair=>pair.trim().split(' ').map(Number));
    for (let i=1;i<points.length;i++) {
      const [x1,y1]=points[i-1], [x2,y2]=points[i];
      if (x1!==x2 && y1!==y2) faults.push(`diagonal ${from} ${to}`);
      for (const {id,x,y,w,h,shape} of shapes) {
        const l=Math.max(x,Math.min(x1,x2)), r=Math.min(x+w,Math.max(x1,x2));
        const t=Math.max(y,Math.min(y1,y2)), b=Math.min(y+h,Math.max(y1,y2));
        if (l>r || t>b || r-l+b-t<.03) continue;
        // A projected port may end in the empty corner of a slanted
        // outline or the mark strip. Never allow a cut through the shape.
        const terminal = (i===1 && id===from) || (i===points.length-1 && id===to);
        if (!terminal || shape.isPointInFill(new DOMPoint((l+r)/2-x,(t+b)/2-y))) faults.push(`${from} to ${to} cuts ${id}`);
      }
    }
    if (kind === 'confidence') continue;
    const row = [kind,from,to];
    if (kind !== 'join') row.push(document.getElementById(item.getAttribute('href').slice(1)).dataset.detailEdge);
    links.push(row);
    const target = document.getElementById(`argument-map-edge-${to}`)?.querySelector('path');
    if (kind === 'challenges' && target && !target.isPointInStroke(path.getPointAtLength(path.getTotalLength()))) faults.push(`missed ${to}`);
  }
  if (document.documentElement.scrollWidth > innerWidth) faults.push('overflow');
  return {nodes,links,cases:[...map.querySelectorAll('[data-map-case]:not([hidden])')].map(e=>e.dataset.mapCase),faults};
}

async function traverse(page,expected,touch) {
  const map = page.locator('.rgd-map'), host = map.locator('.rgd-map-scroll');
  const heading = id => map.locator(`[data-open-case="${id}"]`);
  const up = map.locator('.rgd-map-up'), search = page.getByRole('searchbox');
  const selected = () => map.locator('.rgd-map-readout strong').textContent();
  const camera = () => host.evaluate(h => [h.querySelector('svg').getScreenCTM().a,h.scrollLeft,h.scrollTop]);
  const checkCamera = async before => {
    const after = await camera();
    assert.ok(after.every((value,i) => Math.abs(value-before[i]) <= (i ? 1 : .001)),`${before} -> ${after}`);
  };
  if (expected.cases.length === 1) {
    assert.equal(await map.locator('[data-map-heading],[data-open-case],.rgd-map-up').count(),0);
    return;
  }
  const original = await host.locator('.rgd-svg').elementHandle();
  const visit = new Set();
  // Hit painted pixels, not an arbitrary point in a route's bounding box.
  for (const selector of ['[data-map-case]','[data-map-link] path','[data-node] [data-role="bounds"]']) {
    await host.press('0');
    const point = await host.evaluate((host,selector) => {
      for (const element of host.querySelectorAll(selector)) {
        const b=element.getBoundingClientRect();
        for (const f of [.5,.9,.1,.75,.25]) {
          const {x,y}=element.matches('path') ? element.getPointAtLength(element.getTotalLength()*f).matrixTransform(element.getScreenCTM()) :
            {x:b.left+b.width*f,y:b.top+b.height*f};
          const px = Math.round(x), py = Math.round(y);
          if (document.elementFromPoint(px,py)?.matches(selector)) return {x:px,y:py};
        }
      }
    },selector);
    assert.ok(point,selector);
    await page.mouse.click(point.x,point.y);
    assert.equal(await up.isVisible(),false,selector);
    assert.equal(await map.locator('[data-map-case]:visible').count(),expected.cases.length);
  }
  await map.getByRole('button',{name:'Back to the opening view'}).click();
  async function check(id) {
    assert.ok(await original.evaluate(svg => svg.isConnected));
    const actual = await page.evaluate(drawing), scope = expected.scopes.get(id);
    assert.deepEqual(actual.faults,[],id);
    assert.deepEqual(actual.cases,[]);
    assert.deepEqual(actual.nodes.sort(),scope.nodes.sort(),id);
    assert.deepEqual(actual.links.sort(),scope.links.sort(),id);
    assert.deepEqual(await map.locator('[data-open-case]:visible').allTextContents().then(values=>values.sort()),scope.children);
    assert.ok((await selected()).startsWith(scope.root+' '));
    assert.equal(await map.locator('[data-map-heading]:visible,[data-map-link="join"]:visible').count(),0);
    const outside = expected.scopes.get(expected.cases.find(other=>other!==id)).root;
    await search.fill(outside);
    assert.equal(await map.locator('.rgd-map-find span').textContent(),'No matches');
    await search.fill('');
    if (visit.has(id)) return;
    visit.add(id);
    for (const child of scope.children) {
      assert.ok((await heading(child).boundingBox()).height >= 44);
      await search.fill(scope.nodes.at(-1)[0]); await search.press('Enter');
      await host.press('+'); await host.press('ArrowDown');
      const before = await camera(), selection = await selected(), term = await search.inputValue();
      if (touch) await heading(child).tap(); else await heading(child).press('Space');
      assert.equal(await up.getAttribute('aria-label'),`Up to ${id}`);
      await check(child);
      await up.click();
      assert.equal(await selected(),selection);
      assert.equal(await search.inputValue(),term);
      await checkCamera(before);
    }
  }
  const direct = expected.cases.find(id=>id!==expected.root);
  const target = map.locator(`[data-map-heading="${direct}"]`);
  const [tab] = await Promise.all([
    page.context().waitForEvent('page',{timeout:10000}),
    target.click(touch ? {button:'middle'} : {modifiers:['ControlOrMeta']})
  ]);
  try {
    await tab.waitForLoadState();
    assert.equal(new URL(tab.url()).hash,`#argument-map-case-${direct}`);
    assert.equal(await tab.locator('.rgd-map-bar strong').textContent(),direct);
    await tab.locator('.rgd-map-up').click();
    assert.deepEqual((await tab.evaluate(drawing)).cases.sort(),expected.cases.slice().sort());
  } finally { await tab.close(); }
  assert.equal(await up.isVisible(),false);
  const root = map.locator(`[data-map-heading="${expected.root}"]`);
  if (touch) await root.tap(); else await root.press('Enter');
  await check(expected.root);
  assert.equal(visit.size,expected.cases.length);
  await up.click();
  await target.click();
  await check(direct);
  await page.goBack();
  assert.equal(await up.isVisible(),false);
  await page.goForward();
  assert.equal(await up.getAttribute('aria-label'),'Up to all cases');
  await page.getByRole('button',{name:'Case key'}).click();
  await page.locator('[data-case-key="Goal"]').click();
  assert.equal(await map.locator('[hidden] [data-case-match]').count(),0);
  assert.ok(await map.locator('[data-case-match]').count()>0);
  await page.goBack();
  await map.getByRole('button',{name:'Inspect',exact:true}).click();
  await page.locator('[data-case-control="Map"]').click();
  await check(direct);
  await page.locator('[data-case-control="Outline"]').click();
  await page.goBack();
  await check(direct);
  const term = expected.scopes.get(direct).nodes.at(-1)[0];
  await search.fill(term); await search.press('Enter'); await host.press('+');
  const before = await camera(), selection = await selected(), address = page.url();
  const result = await map.locator('.rgd-map-find span').textContent();
  await page.evaluate(() => window.dispatchEvent(new Event('beforeprint')));
  await page.emulateMedia({media:'print'});
  const printed = await page.evaluate(drawing);
  assert.deepEqual(printed.faults,[]);
  for (const key of ['nodes','links','cases']) assert.deepEqual(printed[key].sort(),expected[key].slice().sort());
  assert.equal(await host.locator('[data-selected]').count(),0);
  assert.ok(await page.locator('.rgd-case-outline').isVisible());
  await page.emulateMedia({media:'screen'});
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  assert.equal(await selected(),selection);
  assert.equal(await search.inputValue(),term);
  assert.equal(await map.locator('.rgd-map-find span').textContent(),result);
  assert.equal(await up.getAttribute('aria-label'),'Up to all cases');
  assert.equal(await map.locator('.rgd-map-bar strong').textContent(),direct);
  assert.equal(await host.locator('[data-selected]').count(),1);
  assert.equal(page.url(),address);
  await checkCamera(before);
  await up.click();
  assert.deepEqual((await page.evaluate(drawing)).faults,[]);
}

test('linked case map follows the supplied originals', {skip:!entry}, async t => {
  const expected = originals();
  const {chromium} = await import(PLAYWRIGHT_MODULE || 'playwright');
  const browser = await chromium.launch({executablePath:CHROMIUM});
  t.after(() => browser.close());
  for (const width of [390,1440]) await t.test(`${width}px`, async t => {
    const page = await browser.newPage({viewport:{width,height:844},hasTouch:width===390,reducedMotion:'reduce'});
    t.after(() => page.close());
    const errors = []; page.on('pageerror',error => errors.push(error.message));
    await page.goto(pathToFileURL(resolve(entry)).href);
    const mode = () => page.locator('.rgd-case-frame').getAttribute('data-case-mode');
    assert.equal(await mode(),'map');
    const actual = await page.evaluate(drawing);
    assert.deepEqual(actual.faults,[]);
    for (const key of ['nodes','links','cases']) assert.deepEqual(actual[key].sort(),expected[key].sort());
    await traverse(page,expected,width===390);
    const search = page.getByRole('searchbox'), canvas = page.locator('.rgd-map-scroll');
    await search.fill('no match for this missing identifier');
    assert.equal(await page.locator('.rgd-map-find span').textContent(),'No matches');
    const [id,statement] = expected.nodes.at(-1);
    await search.fill(id); await search.press('Enter');
    assert.equal(await page.locator('.rgd-map-up').isVisible(),false);
    assert.equal(await page.locator('.rgd-map-readout p').textContent(),statement);
    const size = () => canvas.evaluate(host => host.querySelector('svg').getScreenCTM().a);
    assert.ok(await size() >= .99);
    await canvas.press('+'); assert.ok(await size() > 1);
    await page.getByRole('button',{name:'Inspect',exact:true}).click();
    assert.equal(await mode(),'diagram');
    assert.equal(await page.locator('.rgd-view:not([hidden]) [data-detail-node][data-selected]').getAttribute('data-detail-node'),id);
    await page.goBack(); assert.equal(await mode(),'map'); assert.ok(await size() > 1);
    const address = page.url();
    await canvas.press('Escape');
    assert.equal(page.url(),address);
    assert.ok(await canvas.evaluate(host=>document.activeElement===host));
    assert.equal(await page.locator(`.rgd-view [data-detail-node="${id}"][data-selected]`).count(),1);
    await page.getByRole('button',{name:'Enter full screen'}).click();
    await page.locator('.rgd-case-frame:is([data-rg-full="native"],[data-rg-full="layer"])').waitFor();
    await canvas.press('Escape');
    await page.locator('.rgd-case-frame:not([data-rg-full])').waitFor();
    assert.equal(page.url(),address);
    assert.equal(await mode(),'map');
    await page.locator('[data-case-control="Outline"]').click();
    assert.equal(await page.locator('[data-case-selected]').getAttribute('data-case-node'),id);
    await page.locator('[data-case-control="Map"]').click();
    await canvas.press('Escape');
    assert.equal(page.url(),address);
    await canvas.press('0'); assert.deepEqual((await page.evaluate(drawing)).faults,[]);
    const picker = page.getByRole('combobox',{name:'Locate a case'});
    if (expected.cases.length > 1) for (const index of [1,2]) {
      // The first case resets to the same fragment, the next to a different one.
      await picker.selectOption({index});
      assert.equal(await page.locator('.rgd-map-up').isVisible(),false);
      assert.ok(await size() >= .99);
      await canvas.press('+'); await canvas.press('ArrowDown');
      const camera = () => canvas.evaluate(host=>[host.querySelector('svg').getScreenCTM().a,host.scrollLeft,host.scrollTop]);
      const before = await camera(), prior = page.url();
      await page.locator('.rgd-map [aria-label="Back to the opening view"]').click();
      assert.equal(await search.inputValue(),'');
      assert.deepEqual((await page.evaluate(drawing)).faults,[]);
      await page.goBack();
      assert.equal(page.url(),prior);
      const restored = await camera();
      assert.ok(Math.abs(restored[0]-before[0])<.001 && Math.abs(restored[1]-before[1])<=1 && Math.abs(restored[2]-before[2])<=1,
        `expected ${before}, got ${restored}`);
    }
    await page.emulateMedia({media:'print'});
    assert.deepEqual((await page.evaluate(drawing)).faults,[]);
    assert.ok(await page.locator('.rgd-case-outline').isVisible());
    assert.deepEqual(errors,[]);
  });
});
