// SPDX-License-Identifier: Apache-2.0
// Opt in with REGEN_VIEWPORT_PAGES: JSON paths to the generated architecture,
// viewport exploration, guide start, graph, build report, closed reading exercise and short result lists.
// CHROMIUM and PLAYWRIGHT_MODULE may select installed runtimes; never downloads.
import test from 'node:test';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
import {resolve} from 'node:path';
import {bookLayersInPlace,showcaseBandAndRows,showcaseLevelsInPlace,questionEvidence,zoomRowHeight,caseToolsWidths,cameraControlBoxes} from './viewport.browser.mjs';
import {caseLabels,readCase} from './case-outline.browser.mjs';
import {guideAppearance,guideMotion,guideSearch} from './guide-appearance.browser.mjs';
import {codeCopy} from './code-copy.browser.mjs';
import {guideBars} from './guide-bars.browser.mjs';
import {preview} from './preview.browser.mjs';
import {diagramFrames,caseTitleAtDepth,inspectorShowsTheFirstNeighbour,inspectorAtSmallestDock,bottomBarHitAreas,fullScreenBarHitAreas,openingLandmarks,panelTransitions,pointerDescent,liveInFullScreen,closeStaysPut,dockLeavesTheDrawing,selectionKeepsTheDrawing,sceneKeepsTheDrawing,tapsThatAreNotADoubleTap,slowDoubleClick,recordLinks,assuranceRecordLinks,closeBoxGestures,tapBoundaries,nestedSelection,arrowPair,paneInsetAfterScrolling,escapeAfterPlainChrome,sceneFullRecordWhenCrowded,sceneCardAfterReveal} from './diagram-frame.browser.mjs';

function geometry(root) {
  const rect = e => { const r = e.getBoundingClientRect(); return [r.x + scrollX,r.y + scrollY,r.width,r.height]; };
  // A dock (the inspector, a scene's selection, Text and settings) lies over the drawing's edge by design and is not a collision;
  // selectionKeepsTheDrawing checks that it leaves the selection in view.
  // The stage clips a magnified drawing. Compare visible tracks, not the world
  // coordinates of offscreen nodes, or the intentional hit targets of the nodes themselves.
  const visible = e => e.checkVisibility({visibilityProperty:true}) && e.getBoundingClientRect().height > 0;
  const surfaces = [...root.querySelectorAll('.rgv-viewport,.rgs-flow,.rgx-stage,.diagram-track')].filter(visible);
  const panels = [...root.querySelectorAll('.rgv-tools,.rgv-minimap,.rgd-more-body,.rgd-focus-cue,.rge-context,.rgs-sheet,.rgs-over,.rgx-panel,.rgx-tools,.rgx-steps-bar,:scope[data-ledger-figure] > section,button,select,summary,[role="tooltip"],.rge-anchor-name,.rgs-said')].filter(visible);
  function painted(e) {
    const {left,right,top,bottom}=e.getBoundingClientRect(), r={left,right,top,bottom};
    for(let parent=e.parentElement;parent && parent!==root.parentElement;parent=parent.parentElement){
      const css=getComputedStyle(parent),clip=parent.getBoundingClientRect();
      if(css.overflowX!=='visible'){r.left=Math.max(r.left,clip.left);r.right=Math.min(r.right,clip.right);}
      if(css.overflowY!=='visible'){r.top=Math.max(r.top,clip.top);r.bottom=Math.min(r.bottom,clip.bottom);}
    }
    if (getComputedStyle(e).clipPath === 'inset(50%)') r.right = r.left;
    return r;
  }
  const overlap = (a,b) => Math.min(a.right,b.right)-Math.max(a.left,b.left) > 1 && Math.min(a.bottom,b.bottom)-Math.max(a.top,b.top) > 1;
  const bookFigure=root.querySelector('.rgd-frame,.rgd-view:not([hidden])>figure');
  return {boxes:[root.previousElementSibling, root, root.nextElementSibling,...(bookFigure?[bookFigure]:[])].map(rect),scroll:[scrollX,scrollY],
    // A dock that keeps to the room its selection leaves (--rgv-dock-cap) scrolls by design.
    cut:panels.filter(p=>p.matches('.rgd-focus-cue,.rge-context:not(:has([data-rge-inspector][open]))') && p.scrollHeight>p.clientHeight+1 && !p.closest('.rgv-workspace')?.style.getPropertyValue('--rgv-dock-cap')).map(p=>[p.className,p.scrollHeight,p.clientHeight]),
    detail:panels.filter(p=>p.matches('.rgd-focus-cue,.rge-context,.rgs-sheet,.rgs-over,.rgx-panel,:scope[data-ledger-figure] > section') || p.parentElement===root && p.tagName==='SECTION').map(p=>{
      const r=painted(p);return Math.min(r.right,innerWidth)>Math.max(r.left,0) ? Math.min(r.bottom,innerHeight)-Math.max(r.top,0) : 0;
    }),
    clipped:panels.filter(e=>{
      // The More button is part of the strip; its open reading pane is not.
      if (!e.matches('.rgd-more>summary') && !(e.matches('button,select,summary') && e.closest('.rgv-tools,.rge-tools'))) return false;
      const r=painted(e), b=e.getBoundingClientRect();
      return b.width-(r.right-r.left)>1 || b.height-(r.bottom-r.top)>1 || e.scrollWidth>e.clientWidth+1;
    }).map(e=>e.getAttribute('aria-label') || e.textContent.trim()),
    disabled:[...root.querySelectorAll('button:disabled')].filter(b=>visible(b) && !b.closest('.rgv-zoom')).map(b=>b.textContent),
    wide:document.documentElement.scrollWidth > innerWidth, collisions:panels.filter(p => !p.matches('.rgd-tool-tip') && !p.closest('.rgv-context-row,.rgd-more-body') && surfaces.some(s => !s.contains(p) && overlap(painted(p),painted(s)))).map(p => p.getAttribute('class') || p.localName)};
}

// Native input and layout notifications can arrive in different rendering updates.
async function until(check,message){
  const end=performance.now()+3500;
  do{if(await check())return;await new Promise(resolve=>setTimeout(resolve,25))}while(performance.now()<end);
  assert.fail(message);
}
function scrollSettled(page) {
  return page.evaluate(() => new Promise(resolve => {
    let last = scrollY, stable = 0;
    function sample() {
      stable = last === scrollY ? stable + 1 : 0;
      last = scrollY;
      if (stable >= 3) resolve(); else requestAnimationFrame(sample);
    }
    requestAnimationFrame(sample);
  }));
}

// A drawing releases an untouched gesture; a reading pane keeps it at its end.
async function pageGestures(page,track,subject='drawing') {
  const prepare=async()=>{
    await track.evaluate((e,subject)=>{
      if (subject==='detail' && e.matches('.rgs-over') && !e.querySelector('.extra-detail') && e.scrollHeight<=e.clientHeight) {
        const row=document.createElement('p');row.className='extra-detail';row.textContent='Further details.';row.style.height=`${e.clientHeight}px`;e.append(row);
      }
      e.scrollIntoView({block:'center',behavior:'instant'});
    },subject);
    // Scrolling can move the phone inspector to the opposite edge of the drawing.
    await scrollSettled(page);
    return track.evaluate(e=>{
      if (getComputedStyle(e).overflowY==='auto') e.scrollTop=e.scrollHeight;
      const r=e.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
      if (!e.contains(document.elementFromPoint(x,y))) throw new Error('Gesture did not start on its target');
      return {x,y,top:scrollY};
    });
  };
  const moved=async(top,kind)=>{
    if (subject==='detail') {
      await scrollSettled(page);
      assert.equal(await page.evaluate(()=>scrollY),top,`Detail passed a ${kind} to the article`);
      return;
    }
    const didMove=await page.waitForFunction(y=>scrollY>y+1,top,{timeout:1500}).then(()=>true,()=>false);
    assert.ok(didMove,`${subject} trapped a vertical ${kind}`);
  };
  const session=await page.context().newCDPSession(page);
  try {
    const {x,y,top}=await prepare();
    const touch=(type,dy)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:dy===null?[]:[{id:0,x,y:y+dy}]});
    await touch('touchStart',0);
    for (const dy of [-12,-32,-64,-92]) await touch('touchMove',dy);
    await touch('touchEnd',null); await moved(top,'swipe');
  } finally { await session.detach(); }
  const {x,y,top}=await prepare();
  await page.mouse.move(x,y);
  for(let i=0;i<3;i++) await page.mouse.wheel(0,60);
  await moved(top,'wheel');
  // The first scroll event proves the gesture escaped; its remaining wheel deltas
  // must settle before the next scenario measures an unrelated opening scroll.
  await scrollSettled(page);
  if(subject==='detail') await track.evaluate(e=>e.querySelector('.extra-detail')?.remove());
}

async function rememberInert(page) {
  await page.evaluate(()=>{ window.beforeInert=new Set(document.querySelectorAll('[inert]')); });
}
async function released(page, control) {
  await page.waitForFunction(()=>!document.fullscreenElement && !document.querySelector('[data-rg-full],.rg-full-page,.rg-full-slot,.rg-full-dialog,[popover]'));
  assert.ok(await page.evaluate(()=>[...document.querySelectorAll('[inert]')].every(n=>window.beforeInert.has(n)) &&
    [...window.beforeInert].every(n=>n.inert)), 'Inert set changed');
  assert.ok(await control.evaluate(e=>document.activeElement===e), 'Focus did not return to the control');
}

// Keep the node references in the browser; equal text or geometry is not the same position.
function rememberBoundary(e) {
  const {parentNode,previousSibling,nextSibling}=e;
  window.boundaryRestored=()=>e.parentNode===parentNode && e.previousSibling===previousSibling && e.nextSibling===nextSibling;
}

const selected = process.env.REGEN_VIEWPORT_PAGES;
test('the graph page permits its emitted reader', {skip: !selected && 'Generate native pages with scripts/embedded_pages.py'}, () => {
  const html = readFileSync(JSON.parse(selected).pages[3],'utf8');
  const reader = html.match(/<script>([\s\S]+?)<\/script>/)[1];
  assert.ok(html.includes(`script-src 'sha256-${createHash('sha256').update(reader).digest('base64')}'`));
});
async function withClosed(resource, run) {
  let first;
  try { return await run(resource); }
  catch (error) { first=error; throw error; }
  finally { try { await resource.close(); } catch (error) { if (!first) throw error; first.cause=error; } }
}
test('a page failure retains a failing close as its cause',async()=>{
  const first=new Error('page'),close=new Error('close');
  await assert.rejects(withClosed({close(){throw close}},()=>{throw first}),error=>error===first&&error.cause===close);
});
const skip = !selected ? 'Generate native pages with scripts/embedded_pages.py' :
  !(process.env.FIREFOX || process.env.CHROMIUM && process.env.PLAYWRIGHT_MODULE) && 'Select Firefox and geckodriver, or Chromium and Playwright';
// Bound the complete collection independently of its per-interaction deadlines.
test('embedded reader interactions stay inside the figure', {skip, timeout:process.env.REGEN_DIAGRAM_MATRIX ? 7200000 : 3600000}, async t => {
  const {pages:paths,binary} = JSON.parse(selected); assert.equal(paths.length,11);
  const gecko=process.env.FIREFOX;
  const engine=gecko ? (await import('./firefox-transport.mjs')).firefox : (await import(process.env.PLAYWRIGHT_MODULE)).chromium;
  let launches=0;
  const launch=async()=>{
    const opened=await engine.launch({executablePath:gecko||process.env.CHROMIUM});launches++;
    try {
      await withClosed(await opened.newPage({viewport:{width:390,height:844}}),async page=>{
        if(gecko&&process.env.REGEN_TEST_LOST_STARTUP==='1'&&launches===1)await opened.loseSession();
        await page.goto('about:blank');
      });
      return opened;
    } catch(error) {try {await opened.close()} catch(close) {error.cause??=close} throw error}
  };
  let browser;
  try{browser=await launch()}catch(first){
    if(!gecko||!/session|marionette|connection.*closed/i.test(first.message))throw first;
    t.diagnostic(`Firefox lost its startup session; relaunching once: ${first.message}`);
    try{browser=await launch()}catch(second){throw new AggregateError([first,second],'Firefox could not establish its startup session')}
  }
  t.after(() => browser?.close());
  // REGEN_TEST_ONLY (a regular expression) runs only the subtests it names, for repeating one of them; the
  // others are reported as skipped.
  if (process.env.REGEN_TEST_ONLY) {
    const only = new RegExp(process.env.REGEN_TEST_ONLY), run = t.test.bind(t);
    t.test = (name, ...rest) => only.test(name) ? run(name, ...rest) : run(name, {skip: 'not selected by REGEN_TEST_ONLY'}, () => {});
  }
  if(gecko&&process.env.REGEN_TEST_LOST_STARTUP==='1')assert.equal(launches,2);
  await t.test('preview keeps the last good page until a repair and restarts current',async()=>
    withClosed(await browser.newPage({viewport:{width:1000,height:700}}),page=>
      preview(page,binary,process.env.REGEN_PREVIEW_SCREENSHOT,message=>t.diagnostic(message))));
  await t.test('copy selects whole commands without moving the block', async () =>
    withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}), page =>
      codeCopy(page,new URL('../model/index.html',pathToFileURL(resolve(paths[2]))))));
  // The Chromium transport can emulate either device scheme and disable script before navigation.
  if (!gecko) await t.test('guide appearance follows the reading options',()=>
    guideAppearance(browser,new URL('../../',pathToFileURL(resolve(paths[2])))));
  if (!gecko) await t.test('full-text search opens a highlighted code passage and keeps the disclosure stable',()=>
    guideSearch(browser,new URL('../../',pathToFileURL(resolve(paths[2])))));
  if (!gecko) await t.test('guide animations preserve source targets across reading options and navigation',()=>
    guideMotion(browser,new URL('../../',pathToFileURL(resolve(paths[2])))));
  await t.test('the guide bars fit in columns and full screen', async () =>
    withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), page =>
      guideBars(page,new URL('../../',pathToFileURL(resolve(paths[2]))))));
  // Diagram frames: names, glyphs, fixed slots, focus and announcements, in both themes.
  // Every pair of width, theme and motion runs once. Firefox sets motion for the whole browser,
  // so a second Firefox without reduced motion takes the other pairs.
  let moving;
  const motionBrowser=async motion=>{
    if(!gecko || motion==='reduce') return browser;
    moving??=await engine.launch({executablePath:gecko,reducedMotion:false}); return moving;
  };
  t.after(() => moving?.close());
  const framePages = [...['diagrams','architecture','qualification'].map(slug=>new URL(`../${slug}/index.html`,pathToFileURL(resolve(paths[2]))).href),
    pathToFileURL(resolve(paths[0])).href, pathToFileURL(resolve(paths[7])).href,
    // Two standalone examples: data-flow (one view with a line key) and kanban (a board without one).
    pathToFileURL(resolve(paths[8])).href, pathToFileURL(resolve(paths[9])).href];
  await t.test('Enter selects two visible boxes without changing a fitted camera', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}), async page => {
      await page.goto(framePages[3]); await page.waitForFunction(()=>document.querySelector('.rgd-book[data-rgd-mounted]'));
      const state = await page.evaluate(async () => {
        const view = document.querySelector('.rgd-view:not([hidden])'), ws = view.querySelector('.rgv-workspace'), host = ws.querySelector('.rgv-viewport');
        ws.scrollIntoView({block:'center'});
        const framing = ws.querySelector('[data-rgv-option="framing"]'); framing.value='focus'; framing.dispatchEvent(new Event('change'));
        ws.querySelector('[aria-label="Fit the whole drawing"]').click();
        await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        const nodes = [...view.querySelectorAll('svg.rgd-svg a.rgd-node')].filter(a=>a.checkVisibility()).slice(0,2);
        return nodes.map(a=>{
          const before=host.regenViewport.snapshot(), rect=()=>a.querySelector('.rgd-name').getBoundingClientRect().toJSON(), first=rect();
          a.focus({preventScroll:true}); a.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));
          return {selected:view.querySelector('[data-selected][data-detail-node]')?.dataset.detailNode===a.dataset.node,
            before, after:host.regenViewport.snapshot(), first,last:rect()};
        });
      });
      assert.equal(state.length,2);
      for (const s of state) { assert.ok(s.selected); assert.deepEqual(s.after,s.before); assert.deepEqual(s.last,s.first); }
    });
  });
  await t.test('a tall inline pane keeps its details and Close on screen without scrolling the article', async () => {
    await withClosed(await browser.newPage({viewport:{width:1440,height:640},reducedMotion:'reduce'}), async page => {
      await page.goto(framePages[3]); await page.waitForFunction(()=>document.querySelector('.rgd-book[data-rgd-mounted]'));
      const state=await page.evaluate(async () => {
        const ws=document.querySelector('.rgd-view:not([hidden]) .rgv-workspace'), pane=ws.querySelector('.rgv-pane');
        ws.closest('.rgd-book').style.height='1800px'; await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        pane.scrollIntoView({block:'center'}); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        const p=pane.getBoundingClientRect(), a=[...pane.querySelectorAll('svg.rgd-svg a.rgd-node')].find(a=>{
          const r=a.getBoundingClientRect();return r.width && r.top>=0 && r.bottom<=innerHeight;
        });
        if (!a || p.top>=0 || p.bottom<=innerHeight) return null;
        // Firefox includes the selection outline in the SVG anchor's painted bounds.
        const label=a.querySelector('.rgd-name'), before=label.getBoundingClientRect(), scroll=scrollY;
        a.focus({preventScroll:true}); a.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));
        ws.querySelector('.rgv-show-details:not([hidden])')?.click();
        const close=ws.querySelector('.rgv-close'), c=close.getBoundingClientRect(), d=ws.querySelector('.rgv-context-row').getBoundingClientRect(), now=label.getBoundingClientRect();
        close.focus({preventScroll:true});
        return {inside:d.top>=Math.max(p.top,0)-1 && d.bottom<=Math.min(p.bottom,innerHeight)+1 && d.left>=p.left-1 && d.right<=p.right+1,
          hit:close.contains(document.elementFromPoint(c.x+c.width/2,c.y+c.height/2)), focus:document.activeElement===close,
          shift:Math.max(Math.abs(now.x-before.x),Math.abs(now.y-before.y),Math.abs(scrollY-scroll))};
      });
      assert.deepEqual(state,{inside:true,hit:true,focus:true,shift:0});
      await page.keyboard.press('Escape');
      assert.ok(await page.evaluate(()=>document.querySelector('.rgd-view:not([hidden]) .rgd-focus-cue').hidden));
    });
  });
  await t.test('1440px a card placed in a partly scrolled figure returns to the pane edge once the figure is back in view', async () => {
    await withClosed(await browser.newPage({viewport:{width:1440,height:640},reducedMotion:'reduce'}), async page => {
      const result = await paneInsetAfterScrolling(page, framePages[3]); assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
      assert.equal(result.measured.back.now.offer, null); assert.equal(result.measured.back.now.side, 'top'); assert.equal(result.measured.back.now.cardVisible, true); assert.equal(result.measured.back.now.cueVisible, true); assert.equal(result.measured.back.now.cueInDock, true);
      assert.equal(result.measured.tools.back.now.offer, null); assert.equal(result.measured.tools.back.now.side, 'top'); assert.equal(result.measured.tools.back.now.cardVisible, true); assert.equal(result.measured.tools.back.now.cueVisible, true); assert.equal(result.measured.tools.back.now.cueInDock, true);
    });
  });
  await t.test('390px a card placed in a partly scrolled figure resets to fallback placement once the figure is back in view', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}), async page => {
      const result = await paneInsetAfterScrolling(page, framePages[3]); assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
      for (const snap of [result.measured.back.now, result.measured.tools.back.now]) {
        assert.equal(snap.offer, 'edge');
        assert.ok(Array.isArray(snap.button), `expected visible Show details bounds, got ${JSON.stringify(snap.button)}`);
        const [left, top, width, height, rightGap, bottomGap] = snap.button;
        assert.ok(width > 0 && height > 0 && left >= -1 && top >= -1 && rightGap >= -1 && bottomGap >= -1, `Show details outside pane: ${JSON.stringify(snap.button)}`);
      }
    });
  });
  await t.test('390px kanban: a card placed in a partly scrolled figure returns to the pane edge once the figure is back in view', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}), async page => {
      const result = await paneInsetAfterScrolling(page, framePages[6]); assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
      assert.equal(result.measured.back.now.offer, null); assert.equal(result.measured.back.now.side, 'bottom'); assert.equal(result.measured.back.now.cardVisible, true); assert.equal(result.measured.back.now.cueVisible, true); assert.equal(result.measured.back.now.cueInDock, true);
      assert.equal(result.measured.tools.back.now.offer, null); assert.equal(result.measured.tools.back.now.side, 'bottom'); assert.equal(result.measured.tools.back.now.cardVisible, true); assert.equal(result.measured.tools.back.now.cueVisible, true); assert.equal(result.measured.tools.back.now.cueInDock, true);
    });
  });
  // Firefox keeps Escape to itself in native full screen; there the window-filling layer is the case.
  for (const scene of [false,true]) for (const layer of gecko ? [true] : [false,true]) await t.test(`${scene?'scene':'diagram'} in ${layer?'window-filling':'native'} full screen: after a press on the bar's plain text, Escape clears the selection, then leaves`, async () => {
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await escapeAfterPlainChrome(page, scene ? pathToFileURL(resolve(paths[1])).href : framePages[3], {scene, layer});
      assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
    });
  });
  for (const width of [390,1440]) for (const via of ['Shift+Enter','double click',...(gecko ? [] : ['double tap'])]) await t.test(`${width}px ${via} opens a crowded scene anchor's full record and focuses Back to summary`, async () => {
    await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:844},reducedMotion:'reduce',hasTouch:via==='double tap'}), async page => {
      const result = await sceneFullRecordWhenCrowded(page, pathToFileURL(resolve(paths[1])).href, {via});
      assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
    });
  });
  for (const width of [320,1440]) await t.test(`${width}px a scene card follows its anchor when a saved camera is moved to reveal it`, async () => {
    await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:640},reducedMotion:'reduce'}), async page => {
      const result = await sceneCardAfterReveal(page, pathToFileURL(resolve(paths[1])).href);
      assert.deepEqual(result.problems, []); assert.ok(result.checked > 0);
    });
  });
  if (!gecko) await t.test('a capped card grows from its current size by touch, then by keyboard', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:844},hasTouch:true,reducedMotion:'reduce'}), async page => {
      let found;
      for (const url of framePages) {
        await page.goto(url); await page.waitForFunction(()=>document.querySelector('.rgd-book[data-rgd-mounted]'));
        found = await page.evaluate(async () => {
          const next = () => new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
          for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]')) {
            book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
            const view = book.querySelector('.rgd-view:not([hidden])'), ws = view.querySelector('.rgv-workspace'), grip = ws.querySelector('.rgv-separator');
            ws.scrollIntoView({block:'center'}); await next();
            for (const anchor of view.querySelectorAll('svg.rgd-svg a.rgd-node')) {
              if (!anchor.checkVisibility()) continue;
              anchor.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));
              ws.querySelector('.rgv-show-details:not([hidden])')?.click();
              if (!grip.checkVisibility() || ws.dataset.rgvDockShape!=='row') continue;
              const now = +grip.getAttribute('aria-valuenow');
              if (now+16 >= +grip.dataset.rgvMin) continue;
              const neighbour = ws.querySelector('.rgd-focus-relations section:not([hidden]) li a');
              if (!neighbour) continue;
              const r=grip.getBoundingClientRect(), x=r.x+r.width/2, y=r.y+r.height/2;
              if (!grip.contains(document.elementFromPoint(x,y))) continue;
              window.testGrip = grip;
              window.testNeighbour = neighbour; ws.querySelector('.rgv-close').focus({preventScroll:true});
              return {now,x,y,sign:ws.dataset.rgvDockSide==='top'?1:-1,min:+grip.getAttribute('aria-valuemin')};
            }
          }
        });
        if (found) break;
      }
      assert.ok(found,'no capped row with a reachable grip'); assert.ok(found.min<=found.now);
      const focused = () => page.evaluate(()=>document.activeElement===window.testNeighbour);
      for (let i=0;i<8 && !await focused();i++) await page.keyboard.press('Tab');
      assert.ok(await focused(),'Tab did not reach the first neighbour in the capped card');
      assert.ok(await page.evaluate(()=>{
        const a=window.testNeighbour, r=a.getBoundingClientRect();
        return a.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
      }),'the first neighbour in the capped card could not be hit');
      const session=await page.context().newCDPSession(page);
      try {
        const touch=(type,dy)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:dy===null?[]:[{id:1,x:found.x,y:found.y+dy}]});
        await touch('touchStart',0); await touch('touchMove',16*found.sign); await touch('touchEnd',null);
      } finally { await session.detach(); }
      const size=()=>page.evaluate(()=>+window.testGrip.getAttribute('aria-valuenow'));
      assert.ok(Math.abs(await size()-found.now-16)<=1,'touch drag did not grow the capped card by 16px');
      await page.keyboard.press(found.sign>0?'ArrowDown':'ArrowUp');
      assert.ok(await size()>found.now+16,'keyboard did not grow the card');
    });
  });
  // REGEN_DIAGRAM_MATRIX names extra pages (a JSON list, for example the gallery of every example book and
  // each standalone example): they run in all eight width, theme and motion combinations besides the routine four.
  const matrixPages = process.env.REGEN_DIAGRAM_MATRIX ? JSON.parse(process.env.REGEN_DIAGRAM_MATRIX).map(path=>pathToFileURL(resolve(path)).href) : [];
  const combinations = [[1440,'light','reduce'],[1440,'dark','no-preference'],[390,'light','no-preference'],[390,'dark','reduce']];
  if (matrixPages.length) for (const [width,theme,reducedMotion] of [[1440,'dark','reduce'],[1440,'light','no-preference'],[390,'dark','no-preference'],[390,'light','reduce']])
    await t.test(`${width}px ${theme} ${reducedMotion} diagram frames, full matrix`, {timeout:600000}, async st => {
      const driver=await motionBrowser(reducedMotion);
      // Every control of every frame kind (the routine pages hold all four kinds) is hovered here; the further pages take the sample.
      const t0=Date.now();
      for (const url of [...framePages, ...matrixPages]) { st.diagnostic(`${width}px ${theme} ${reducedMotion}: ${url.split('/').slice(-2).join('/')} at ${Date.now()-t0} ms`); await withClosed(await driver.newPage({viewport:{width,height:width===390?844:900},reducedMotion}), page => diagramFrames(page, url, {width, theme, allTooltips:framePages.includes(url)})); }
    });
  if (matrixPages.length) for (const [width,theme,reducedMotion] of combinations)
    await t.test(`${width}px ${theme} ${reducedMotion} diagram frames, matrix pages`, {timeout:600000}, async () => {
      const driver=await motionBrowser(reducedMotion);
      for (const url of matrixPages) await withClosed(await driver.newPage({viewport:{width,height:width===390?844:900},reducedMotion}), page => diagramFrames(page, url, {width, theme}));
    });
  for (const width of [1440,390]) await t.test(`${width}px structured and spatial figures open at their top left`, async () => {
    for (const url of [...framePages, ...matrixPages]) await withClosed(await browser.newPage({viewport:{width,height:width===390?844:900},reducedMotion:'reduce'}), async page => assert.deepEqual(await openingLandmarks(page,url),[],url));
  });
  for (const [width,theme,reducedMotion] of combinations)
    await t.test(`${width}px ${theme} ${reducedMotion} diagram frames`, {timeout:360000}, async () => {
      const driver=await motionBrowser(reducedMotion);
      for (const url of framePages)
        await withClosed(await driver.newPage({viewport:{width,height:width===390?844:900},reducedMotion}), async page => {
          await diagramFrames(page, url, {width, theme});
          assert.equal(await page.evaluate(()=>matchMedia('(prefers-reduced-motion: reduce)').matches), reducedMotion==='reduce', 'motion preference');
        });
      if (width===390) await withClosed(await driver.newPage({viewport:{width,height:844},reducedMotion}), async page => {
        for (const {shown, length} of await caseTitleAtDepth(page, framePages[2])) assert.ok(shown >= Math.min(12, length), `case title shows ${shown} characters`);
      });
    });
  for (const width of [1440,390]) await t.test(`${width}px selecting a box shows its first neighbour in the inspector without resizing`, async () => {
    for (const url of framePages.slice(0,4)) await withClosed(await browser.newPage({viewport:{width,height:width===390?844:900},reducedMotion:'reduce'}), async page => {
      const {checked,problems}=await inspectorShowsTheFirstNeighbour(page,url);
      assert.ok(checked>0,`${url}: no box with a neighbour`); assert.deepEqual(problems,[],url);
    });
  });
  // One open panel per figure, by pointer and by keyboard, in each frame kind, inline and in full screen.
  // The routine run walks at 1440 and 320 px inline and at 1440 px in full screen; the full matrix adds 390 px
  // inline and 390 and 320 px in full screen.
  for (const [width,full] of [[1440,false],[320,false],[1440,true],...(matrixPages.length ? [[390,false],[390,true],[320,true]] : [])]) await t.test(`${width}px ${full?'full screen':'inline'}: one panel is open at a time and closing leaves focus where the person went`, {timeout:matrixPages.length ? 1200000 : 300000}, async () => {
    const kinds = new Set();
    // Diagrams supplies the top bar and plain one-view frames, Qualification the assurance case,
    // and the data-flow example the one-view line key. The full matrix walks every frame page.
    for (const url of matrixPages.length ? framePages : [framePages[0], framePages[2], framePages[5]]) await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:844},reducedMotion:'reduce'}), async page => {
      const result = await panelTransitions(page,url,{full}); result.kinds.forEach(kind=>kinds.add(kind)); assert.deepEqual(result.problems,[],url);
    });
    for (const kind of ['top bar','assurance','one view with key','one view']) assert.ok(kinds.has(kind),`no ${kind} figure checked`);
  });
  // Only the Chromium transport can deliver two real taps inside 400 ms.
  for (const touch of gecko ? [false] : [false,true]) await t.test(`a real double ${touch?'tap':'click'} leaves the view message last`, async st => {
    for (const url of framePages.slice(0,4)) await st.test(new URL(url).pathname.split('/').slice(-2,-1)[0], async fixture =>
      withClosed(await browser.newPage({viewport:touch?{width:390,height:844}:{width:1440,height:900},hasTouch:touch,reducedMotion:'reduce'}), async page => {
        const result = await pointerDescent(page,url,{touch});
        assert.deepEqual(result.problems,[],url);
        if (!result.checked) fixture.skip(result.skipped || 'no box with a child view in this figure');
      }));
  });
  // Taps that are not one double tap on one box stay single taps.
  await t.test('a release outside a box, a drag or a second contact stays in the view', async () => {
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},hasTouch:true,reducedMotion:'reduce'}), async page => {
      const result = await tapsThatAreNotADoubleTap(page,framePages[0]);
      for (const line of result.results) t.diagnostic(line);
      assert.deepEqual(result.problems,[]);
    });
  });
  for (const [name,check] of [
    ['two boxes 17 px apart: touch selects the second, a counted mouse pair opens only the first',closeBoxGestures],
    ['touch pairing uses the release-to-press deadline and consecutive input',tapBoundaries],
    ['closing details inside the selection event leaves only the newer status',nestedSelection],
  ]) await t.test(name,async () => withClosed(await browser.newPage({viewport:{width:1440,height:900},hasTouch:true,reducedMotion:'reduce'}),p=>check(p,framePages[3])));
  for (const width of [1440,390]) await t.test(`${width}px an arrow caption and the inspector link select the same relationship`, async () =>
    withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce',hasTouch:true}),async page=>{
      await page.goto(framePages[3]);
      await page.waitForFunction(()=>document.querySelector('.rgd-book[data-rgd-mounted]'));
      const view='.rgd-view:not([hidden])';
      const caption=page.locator(`${view} svg [data-edge-label="book-renderer"]`).filter({visible:true}).first();
      await caption.scrollIntoViewIfNeeded();
      const selected=()=>page.evaluate(()=>document.querySelector('.rgd-view:not([hidden]) [data-detail-edge][data-selected]')?.dataset.detailEdge ?? null);
      const center=()=>caption.evaluate(n=>{const r=n.getBoundingClientRect();return {x:Math.round(r.left+r.width/2),y:Math.round(r.top+r.height/2)};});
      const start=await center();
      await page.mouse.move(start.x,start.y);await page.mouse.down();await page.mouse.move(start.x+24,start.y);await page.mouse.up();
      assert.equal(await selected(),null);
      await caption.click();
      assert.equal(await selected(),'book-renderer');
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.rgdSelectId),'book-renderer');
      await page.keyboard.press('Escape');
      assert.equal(await selected(),null);
      await page.locator(`${view} svg a[data-node="book"]`).filter({visible:true}).first().press('Enter');
      assert.equal(await selected(),null);
      const show=page.locator(`${view} .rgv-show-details:not([hidden])`);
      if (await show.count()) await show.click();
      const visited=[];
      for(let i=0;i<16;i++){
        await page.keyboard.press('Tab');
        const id=await page.evaluate(()=>document.activeElement.closest('.rgd-focus-cue') && document.activeElement.dataset.rgdSelectId);
        if(id)visited.push(id);
        if(id==='book-renderer')break;
      }
      assert.deepEqual(visited,['renderer','book-renderer']);
      await page.keyboard.press('Enter');
      assert.equal(await selected(),'book-renderer');
      assert.equal(await page.evaluate(()=>document.activeElement.textContent),'SOURCE JSON');
      await page.keyboard.press('Escape');
      assert.equal(await selected(),null);
      if(!gecko){
        await caption.scrollIntoViewIfNeeded();
        const tap=async()=>{const {x,y}=await center();await page.touchscreen.tap(x,y);};
        await tap();
        assert.equal(await selected(),'book-renderer');
        await tap();
        await page.waitForFunction(()=>location.hash.endsWith('-edge-book-renderer') && document.querySelector('.rgd-source-records[open]'));
        await page.keyboard.press('Escape');
        await page.waitForFunction(()=>!document.querySelector('.rgd-source-records[open]'));
      }
    }));
  for (const touch of [false,true]) await t.test(`a double ${touch?'tap':'click'} on an arrow opens its record`, async () =>
    withClosed(await browser.newPage({viewport:{width:1440,height:900},hasTouch:touch,reducedMotion:'reduce'}),p=>arrowPair(p,framePages[3],touch)));
  // A double click slower than half a second says one thing per action, inline and in both full-screen forms.
  // Firefox's transport uses the window-filling layer in place of native full screen.
  const modes = gecko ? [null,'layer'] : [null,'native','layer'];
  for (const full of modes) for (const gap of [550,900]) await t.test(`a double click ${gap} ms apart, ${full ? `${full} full screen` : 'inline'}, says one thing per action`, async () => {
    let checked = 0;
    for (const url of framePages.slice(0,4)) { if (checked) break; await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await slowDoubleClick(page,url,{gap,full}); checked += result.checked; assert.deepEqual(result.problems,[],url);
      if (result.checked) t.diagnostic(`${url}: ${JSON.stringify(result.heard)}`);
    }); }
    assert.ok(checked>0,'no figure with a detail view was checked');
  });
  // A record's address opens it through the panel owner however the browser gets there.
  await t.test('a link into a record goes through the panel owner', async () => {
    let checked = 0;
    for (const url of framePages.slice(0,4)) { if (checked) break; await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await recordLinks(page,url); checked += result.checked; assert.deepEqual(result.problems,[],url);
      for (const line of result.results || []) t.diagnostic(line);
    }); }
    assert.ok(checked>0,'no figure with a record was checked');
  });
  for (const mode of ['outline','diagram']) await t.test(`assurance record addresses in ${mode} at load, by link, history and host`,async () =>
    withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),p=>assuranceRecordLinks(p,framePages[2],mode)));
  // What the frame announces stays live in full screen, native and in the window-filling layer.
  for (const layer of [false,true]) await t.test(`${layer?'window-filling':'native'} full screen keeps the live region live`,async () => {
    let checked = 0;
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await liveInFullScreen(page,url,{layer}); checked += result.checked; assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no figure was checked in full screen');
  });
  // A long name in the inspector never pushes Close details out (the long labels of the publication example).
  for (const width of [1440,390,320]) await t.test(`${width}px a long name keeps Close details in place`, async () => {
    let checked = 0;
    for (const url of [pathToFileURL(resolve(paths[10])).href, ...framePages]) await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:844},reducedMotion:'reduce'}), async page => {
      const result = await closeStaysPut(page,url); checked += result.checked; assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no inspector was checked');
  });
  await t.test('the dock leaves the drawing 120px at the default size and at End, and a column keeps 16rem', async () => {
    let checked = 0, columns = 0;
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await dockLeavesTheDrawing(page,url); checked += result.checked; columns += Number(result.column); assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no dock was checked');
    assert.ok(columns>0,'no column was resized at the 20px root font');
  });
  // Selecting a box and opening or closing its inspector move nothing: in every frame page and the exploration
  // scene, inline and in full screen, at 1440, 390 and 320 px. A shift of more than one CSS pixel fails.
  for (const width of [1440,390,320]) for (const full of [false,true]) await t.test(`${width}px ${full?'full screen':'inline'}: selecting a box and closing its inspector keep the drawing in place`, async () => {
    let checked = 0;
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:width===390?844:640},reducedMotion:'reduce'}), async page => {
      const result = await selectionKeepsTheDrawing(page,url,{full}); checked += result.checked; assert.deepEqual(result.problems,[],url);
      assert.ok(result.checked>0,`${url}: no frame was checked`);
    });
    await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:width===390?844:640},reducedMotion:'reduce'}), async page => {
      const result = await sceneKeepsTheDrawing(page,pathToFileURL(resolve(paths[1])).href,{full}); assert.equal(result.checked,1); assert.deepEqual(result.problems,[]);
    });
  });
  // At 320 px Escape returns to the drawing from the inspector, and Close details is whole and hit at its centre.
  await t.test('320px Escape and Close details return to the drawing', async () => {
    let checked = 0;
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width:320,height:640},reducedMotion:'reduce'}), async page => {
      const result = await selectionKeepsTheDrawing(page,url,{escape:true}); checked += result.checked; assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no inspector was checked');
  });
  await t.test('at the smallest dock the inspector keeps Open whole and Tab reaches the first neighbour', async () => {
    let checked = 0;
    for (const url of framePages.slice(0,4)) await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await inspectorAtSmallestDock(page,url); checked += result.checked; assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no inspector at its smallest dock was checked');
  });
  // Three width classes, the same for every frame: below 328px narrow (no minimap, 36px targets),
  // 328px to 391px compact (40px), 392px and wider regular (44px). The widths include both boundaries.
  for (const width of [280,300,320,327,328,356,390,391,392,880]) await t.test(`${width}px frame bottom-bar hit areas are inside the bar and pairwise disjoint`, async () => {
    const kinds = new Set();
    for (const url of [...framePages, pathToFileURL(resolve(paths[7])).href]) await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      for (const {book,kind,state,problems} of await bottomBarHitAreas(page,url,width)) {
        kinds.add(kind); assert.deepEqual(problems,[],`${url} ${book} ${kind}, ${state}`);
      }
    });
    for (const kind of ['one view with key','one view','top bar','assurance']) assert.ok(kinds.has(kind),`${width}px: no ${kind} figure checked`);
  });
  for (const width of [280,327,328,391,392,880]) await t.test(`${width}px full-screen bar hit areas are inside the bar and pairwise disjoint`, async () => {
    const kinds = new Set();
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width,height:700},reducedMotion:'reduce'}), async page => {
      for (const {book,kind,state,problems} of await fullScreenBarHitAreas(page,url,width)) { kinds.add(kind); assert.deepEqual(problems,[],`${url} ${book} ${kind}, ${state}, full screen`); }
    });
    for (const kind of ['one view with key','one view','top bar','assurance']) assert.ok(kinds.has(kind),`${width}px full screen: no ${kind} figure checked`);
  });
  const selectors = ['.rgd-book','.rge-exploration','.regen-showcase','.diagram','.diagram-scroll'];
  await t.test('showcase region order follows the container without moving the drawing on selection',async()=>{
    for(const source of ['auto','stack'])await withClosed(await browser.newPage({viewport:{width:1600,height:960},reducedMotion:'reduce'}),async page=>{
      const route=source==='auto'?'../../index.html':'../start/index.html';
      await page.goto(new URL(route,pathToFileURL(resolve(paths[2]))).href);
      await page.evaluate(()=>document.fonts.ready);
      const root=page.locator('[data-regen-showcase]').first(), row=root.locator('button.rgs-result').first();
      for(const theme of ['light','dark'])for(const width of [358,560,760,940,1280]){
        const label=`${source} ${theme} ${width}px`;
        const shape=await root.evaluate(async(r,{theme,width})=>{
          document.documentElement.dataset.theme=theme;
          r.style.width=`${width}px`;r.style.maxWidth='none';
          await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)));
          // A resize observer schedules the change of reading order on the
          // next frame. Its callback can run after our second animation frame.
          const layout=r.querySelector('.rgs-layout');
          for(let i=0;i<8;i++){
            const ordered=layout.hasAttribute('data-rgs-band');
            if(ordered===(getComputedStyle(layout).getPropertyValue('--rgs-layout').trim()==='band'))break;
            await new Promise(requestAnimationFrame);
          }
          const box=n=>n.getBoundingClientRect(), parts=[...r.querySelectorAll('[data-rgs-part]')].filter(n=>box(n).height>0);
          const violations=[];
          for(const [i,part] of parts.entries()){
            const a=box(part);
            for(const other of parts.slice(i+1)){
              const b=box(other);
              if(!(a.bottom<=b.top+1 || (Math.abs(a.top-b.top)<=1 && a.right<=b.left+1)))violations.push(`${part.dataset.rgsPart} before ${other.dataset.rgsPart}`);
            }
            // The drawing has a local pan surface. Page text has no such escape.
            if(part.dataset.rgsPart==='drawing')continue;
            const words=document.createTreeWalker(part,NodeFilter.SHOW_TEXT);
            for(let n;n=words.nextNode();){
              if(!n.textContent.trim() || n.parentElement.closest('.rgs-said,[hidden]'))continue;
              const range=document.createRange();range.selectNodeContents(n);
              for(const b of range.getClientRects())if(b.width && (b.left<a.left-1||b.right>a.right+1||b.top<a.top-1||b.bottom>a.bottom+1))violations.push(n.textContent);
            }
          }
          const head=box(r.querySelector('[data-rgs-part="header"]')),results=box(r.querySelector('[data-rgs-part="results"]'));
          return {width:box(r).width,parts:parts.map(p=>p.dataset.rgsPart),paired:Math.abs(head.top-results.top)<=1 && Math.min(head.width,results.width)>=width*.3,violations};
        },{theme,width});
        const band=source==='auto' && width>=736;
        assert.equal(shape.width,width,label);assert.equal(shape.paired,band,label);assert.deepEqual(shape.violations,[],label);
        assert.deepEqual(shape.parts,band?['header','results','drawing','key','tools']:['header','drawing','key','tools','results'],label);
        const top=()=>root.evaluate(r=>r.querySelector('[data-rgs-part="drawing"]').getBoundingClientRect().top+scrollY);
        const initial=await top(),ids=await root.evaluate(r=>[...r.querySelectorAll('button.rgs-result')].map(n=>n.dataset.rgsSelect));
        for(const [i,id] of ids.entries()){
          const result=root.locator(`button.rgs-result[data-rgs-select="${id}"]`);
          const claim=await root.locator(`[data-rgs-record="${id}"] h3`).textContent();
          const assessment=await result.locator('.rgs-said').textContent();
          const tip=await result.getAttribute('title');
          assert.ok(tip.startsWith(claim) && tip.endsWith(assessment),`${label}: ${tip}`);
          if(i===0){await result.scrollIntoViewIfNeeded();await result.click()}else await result.press('Enter');
          assert.equal(await root.locator('.rgs-over[open] .rgs-verdict').getAttribute('aria-label'),tip,label);
          assert.equal(await root.locator(`a.rgs-edge[data-rgs-select="${id}"]`).first().getAttribute('aria-current'),'true',label);
          assert.ok(Math.abs(await top()-initial)<.01,label);await page.keyboard.press('Escape');
        }
        const edge=root.locator(`a.rgs-edge[data-rgs-select="${ids[0]}"] .rgs-verb`).filter({visible:true}).first();
        await edge.scrollIntoViewIfNeeded();await edge.click();
        assert.equal(await row.getAttribute('aria-current'),'true',label);await page.keyboard.press('Escape');
      }
    });
  });
  await t.test('wheel units, boundary chaining and release in an embedded drawing',async()=>{
    await withClosed(await browser.newPage({viewport:{width:900,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);
      const view=page.locator('.rgs-flow').filter({visible:true}).first();
      await view.evaluate(v=>{
        document.body.style.paddingBottom='100vh';
        v.scrollIntoView({block:'center',behavior:'instant'});
      });
      const {x,y,width,height}=await view.boundingBox();
      const press=()=>page.mouse.click(x+width/2,y+height/2,{button:'middle'});
      const wheel=(deltaY,deltaMode=0,key='')=>view.evaluate((v,[deltaY,deltaMode,key])=>{
        const consumed=!v.dispatchEvent(new WheelEvent('wheel',{deltaY,deltaMode,[key]:true,bubbles:true,cancelable:true}));
        return {consumed,zoom:Number(v.style.getPropertyValue('--rgs-zoom')||1),height:v.clientHeight};
      },[deltaY,deltaMode,key]);
      await press();
      const line=await wheel(-2,1,'ctrlKey');
      assert(line.consumed && Math.abs(line.zoom-Math.exp(.064))<1e-6);
      const sheet=await wheel(-.25,2,'metaKey');
      assert(sheet.consumed && Math.abs(sheet.zoom-line.zoom*Math.exp(sheet.height*.0005))<1e-6);
      assert((await wheel(-800,0,'altKey')).zoom>sheet.zoom);
      await view.press('Escape');
      assert.equal((await wheel(-12)).consumed,false);
      assert.equal((await wheel(-12,0,'altKey')).consumed,false);
      await press();
      await page.evaluate(()=>document.body.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true})));
      assert.equal((await wheel(-12)).consumed,false);
      await press();
      const top=await view.evaluate(v=>{
        if(v.scrollHeight<=v.clientHeight)throw new Error('Expected vertical travel after zoom');
        v.scrollTop=v.scrollHeight;return scrollY;
      });
      await page.mouse.wheel(0,100);
      await until(()=>page.evaluate(before=>scrollY>before,top),'The bottom edge trapped the page');
    });
  });
  for (const width of [390,1440]) await t.test(`${width}px drawing input ownership`,{timeout:35000},async st=>{
    // Each step is named with its time, so that a time limit says where the time went.
    const t0=Date.now(),mark=what=>st.diagnostic(`${what} at ${Date.now()-t0} ms`);
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      const settle=()=>scrollSettled(page);
      for(const [i,selector] of [[0,'.rgv-viewport'],[1,'.rgv-viewport'],[2,'.rgs-flow'],[2,'.rgx-stage'],[2,'.rgx-board-scroll']]){
        mark(`${selector} on page ${i}: load`);await page.goto(pathToFileURL(resolve(paths[i])).href);
        const first=s=>page.locator(s).filter({visible:true}).first();
        if(selector.startsWith('.rgx')){
          await first('[data-rgx-entry]').press('Enter');
          if(selector.includes('board'))await first('[data-rgx-tab=account]').press('Enter');
        }
        const view=first(selector), middle={button:'middle'};
        const aim=async()=>{
          const [x,y]=await view.evaluate(v=>{
            document.body.style.paddingBottom='100vh';v.scrollIntoView({block:'center',behavior:'instant'});
            const r=v.getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2];
          });await page.mouse.move(x,y);return [x,y];
        };
        const camera=()=>view.evaluate(v=>{
          const depth=v.dataset.pose==='solo'?2+v.querySelectorAll('.fc-ancestor').length:v.dataset.pose==='spread'?1:0;
          return v.matches('.rgx-stage')?[depth,v.querySelector('.fc-world').style.transform]:[
            v.regenViewport?.scale() ?? (v.querySelector('.rgx-board')?.getBoundingClientRect().width || Number(v.style.getPropertyValue('--rgs-zoom') || 1)),
            v.scrollLeft,v.scrollTop];
        });
        const top=()=>page.evaluate(()=>scrollY);
        mark(`${selector}: scrolling past`);await aim();await settle();const untouched=await camera(),start=await top();
        await page.mouse.wheel(0,100);
        if(selector==='.rgx-board-scroll'){
          // A reading pane contains scrolling. The chain overview is a drawing:
          // before a press its wheel belongs to the article, like a swipe.
          await settle();assert.equal(await top(),start,'Board passed the wheel to the article');
          assert.equal((await camera())[0],untouched[0],'Scrolling changed the zoom');
        }else{
          await page.waitForFunction(y=>scrollY>y,start);
          assert.deepEqual(await camera(),untouched,`${selector}: scrolling past moved the drawing`);
        }
        const zoomWheel=async delta=>{
          const modified=selector==='.rgx-board-scroll' || (selector!=='.rgx-stage' &&
            await view.evaluate(v=>v.scrollHeight>v.clientHeight+1 || v.scrollWidth>v.clientWidth+1));
          if(modified)await page.keyboard.down('Alt');
          await page.mouse.wheel(0,delta);
          if(modified)await page.keyboard.up('Alt');
        };
        let [x,y]=await aim();await settle();const fixed=await top();
        await view.evaluate(v=>{v.addEventListener('auxclick',e=>v.dataset.aux=String(e.defaultPrevented),{once:true});});
        mark(`${selector}: middle click and wheel zoom`);await page.mouse.down(middle);await page.mouse.up(middle);
        await until(async()=>await view.getAttribute('data-aux')==='true',`${selector}: middle click default`);
        for(let n=0;n<4;n++)await zoomWheel(-200);
        await until(async()=>(await camera())[0]>untouched[0],`${selector}: wheel did not zoom`);
        assert.equal(await top(),fixed,`${selector}: wheel scrolled the page`);
        if(selector!=='.rgx-stage'){
          // A wide frame can fit the drawing even at maximum magnification.
          // Leave genuine travel on both axes before testing a diagonal drag.
          [x,y]=await view.evaluate(async v=>{
            if(v.scrollWidth-v.clientWidth<132)v.style.maxWidth=`${Math.floor(v.clientWidth/2)}px`;
            if(v.scrollHeight-v.clientHeight<132)v.style.maxHeight=`${Math.floor(v.clientHeight/2)}px`;
            await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
            v.scrollLeft=(v.scrollWidth-v.clientWidth)/2;v.scrollTop=(v.scrollHeight-v.clientHeight)/2;
            const r=v.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2];
          });await page.mouse.move(x,y);
        }
        if (selector==='.rgv-viewport'||selector==='.rgs-flow') {
          // Resizing the drawing may have moved its boundary past the pointer.
          await page.mouse.down(middle);await page.mouse.up(middle);
          const check=await view.evaluate(v=>{
            const wheel=(deltaY,deltaMode=0,mod={})=>!v.dispatchEvent(new WheelEvent('wheel',
              {deltaY,deltaMode,...mod,bubbles:true,cancelable:true}));
            const zoom=()=>v.regenViewport?.scale() ?? Number(v.style.getPropertyValue('--rgs-zoom')||1);
            const level=zoom();
            v.scrollTop=0;
            const top=wheel(-15),down=wheel(2,1),lines=v.scrollTop,up=wheel(-10),position=v.scrollTop;
            v.scrollTop=v.scrollHeight;
            const bottom=wheel(15),same=level===zoom();
            v.scrollTop=(v.scrollHeight-v.clientHeight)/2;
            return {top,down,lines,up,position,bottom,same};
          });
          assert.deepEqual(check,{top:false,down:true,lines:32,up:true,position:22,bottom:false,same:true},selector);
        }
        mark(`${selector}: middle drag`);await page.mouse.down(middle);
        if(selector==='.rgv-viewport'){
          // A refit while the button is held must not retire its pointer capture.
          await view.evaluate(v=>new Promise(done=>{
            const w=v.closest('.rgv-workspace'),watch=new ResizeObserver(()=>{watch.disconnect();done()});
            w.style.width=`${w.clientWidth-2}px`;watch.observe(w);
          }));
        }
        const beforeDrag=await camera();await page.mouse.move(x-65,y-65);
        if(selector==='.rgx-stage')assert.equal(await view.evaluate(v=>v.querySelector('.fc-world').style.transform),'','Reduced motion has no parallax');
        else await until(async()=>{
          const [,left,top]=await camera();
          return (Math.abs(left-beforeDrag[1]-65)<=1&&Math.abs(top-beforeDrag[2]-65)<=1)&&(selector!=='.rgv-viewport'||await view.getAttribute('data-rgv-dragging')==='true');
        },`${selector}: expected 65 px on both axes from ${beforeDrag.slice(1)}`);
        await page.mouse.up(middle);
        await view.evaluate(v=>{v.style.removeProperty('max-width');v.style.removeProperty('max-height')});
        if(selector==='.rgv-viewport')await view.evaluate(v=>v.closest('.rgv-workspace').style.removeProperty('width'));
        for(const key of ['ArrowDown','PageUp','PageDown','Home','End',' ']){await page.keyboard.down(key);await page.keyboard.up(key);}
        await settle();assert.equal(await top(),fixed,`${selector}: drag or key scrolled the page`);
        await page.mouse.move(1,1);
        await until(async()=>await view.getAttribute('data-rg-engaged')===null,`${selector}: pointer leave did not release`);
        await page.mouse.move(x,y);await page.mouse.down(middle);await page.mouse.move(1,1);
        assert.notEqual(await view.getAttribute('data-rg-engaged'),null,`${selector}: drag escaped before release`);
        await page.mouse.up(middle);
        await until(async()=>await view.getAttribute('data-rg-engaged')===null,`${selector}: drag released outside`);
        assert.equal(await top(),fixed,`${selector}: dragging outside moved the page`);
        const control=first('.rg-full-control');
        if (selector==='.rgs-flow') {
          await view.evaluate(v=>{location.hash=v.querySelector('a.rgs-edge[data-rgs-into]').dataset.rgsInto;});
          await page.waitForFunction(()=>!!document.querySelector('.rgs-over[open]'));
          const detail=first('.rgs-over');
          const point=await detail.evaluate(d=>{
            d.scrollTop=0;
            const pad=document.createElement('div');pad.className='wheel-padding';pad.style.height='100vh';d.append(pad);
            const svg=[...d.querySelectorAll('.rgs-map')].find(map=>map.getBoundingClientRect().width),r=svg.getBoundingClientRect(),box=d.getBoundingClientRect();
            const x=(Math.max(box.left,r.left)+Math.min(box.right,r.right))/2;
            const y=(Math.max(box.top,r.top)+Math.min(box.bottom,r.bottom))/2;
            if(!svg.contains(document.elementFromPoint(x,y)))throw new Error('Expected to wheel over the detail map');
            return [x,y];
          });
          await page.mouse.move(...point);await page.mouse.wheel(0,60);
          await until(()=>detail.evaluate(d=>d.scrollTop>0),'Wheel over detail map did not scroll the dialog');
          await detail.evaluate(d=>d.querySelector('.wheel-padding').remove());
          await pageGestures(page,first('.rgs-over'),'detail');
          await first('.rgs-over-close').press('Enter');
        }
        await control.press('Enter');await page.waitForFunction(()=>document.querySelector('[data-rg-full=native],[data-rg-full=layer]')!==null);
        if (selector==='.rgv-viewport'||selector==='.rgs-flow') {
          // A fitted full-screen view must zoom on plain wheel without a prior press.
          await view.press('0');
        }
        await aim();await settle();const full=await camera();
        const wheel=async delta=>{
          await view.evaluate(v=>{window.fullWheel=new Promise(done=>v.addEventListener('wheel',()=>requestAnimationFrame(done),{once:true}))});
          await zoomWheel(delta);await page.evaluate(()=>window.fullWheel);
        };
        await wheel(200);
        if ((await camera())[0]===full[0]) await wheel(-200);
        await until(async()=>(await camera())[0]!==full[0],`${selector}: full-screen wheel needed a press`);
        await control.press('Enter');await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));
        if(selector==='.rgx-board-scroll'){
          await first('[data-rgx-tab=account]').press('Enter');
          await first('.rgx-board .rgx-segment').click();
          assert.notEqual(await view.getAttribute('data-rg-engaged'),null,'A primary press that opens a segment retains the board');
          const before=(await camera())[0],article=await top();
          await view.evaluate(v=>{for(let i=0;i<20;i++)v.dispatchEvent(new WheelEvent('wheel',{altKey:true,deltaY:-4,bubbles:true,cancelable:true}))});
          const after=(await camera())[0];assert(after>before&&after<before*1.25,'Small pixel deltas produce less than one zoom step');assert.equal(await top(),article);
          await view.press('Escape');assert.equal(await view.getAttribute('data-rg-engaged'),null);
          for(const release of ['focus','hide','remove']){
            await aim();await page.mouse.down(middle);await page.mouse.up(middle);
            const released=await view.evaluate(async(v,release)=>{
              if(!v.hasAttribute('data-rg-engaged'))return false;
              const frame=v.closest('.rgx-dialog');
              if(release==='focus'){v.focus();frame.querySelector('[aria-selected=true]').focus()}
              else if(release==='hide')frame.hidden=true;else frame.remove();
              await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
              if(release==='hide')frame.hidden=false;return !v.hasAttribute('data-rg-engaged');
            },release);assert(released,`Release on ${release}`);
          }
        }
      }
      const target=await page.evaluate(()=>`${location.pathname}#${document.querySelector('[data-regen-showcase]').id}~explore~input%2F5`);
      await page.goto('about:blank');await page.goto(new URL(target,pathToFileURL(resolve(paths[2]))).href);
      await page.waitForFunction(()=>!!document.querySelector('[data-rgx-tab=trace][aria-selected=true]'));
      assert.equal(await page.locator('.rgx-board [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
      const badge=page.locator('.rgx-badge').filter({visible:true}).first();
      await badge.press('Enter');
      const close=page.locator('[data-rgx-close]').filter({visible:true}).first();
      await close.press('Enter');await page.locator('[data-rgx-entry]').filter({visible:true}).first().press('Enter');
      assert.equal(await page.locator('[role=tab][aria-selected=true]').first().getAttribute('data-rgx-tab'),'trace');
      assert.equal(await page.locator('.rgx-board [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
      assert.equal(await badge.getAttribute('aria-pressed'),'true');
    });
  });
  await t.test('case marks wrap with their labels',async()=>{
    const url=pathToFileURL(resolve(paths[2],'../../qualification/index.html')).href;
    await withClosed(await browser.newPage({viewport:{width:320,height:844},reducedMotion:'reduce'}),page=>caseLabels(page,url));
  });
  for(const width of [390,1440])await t.test(`${width}px assurance outline and drawing share an address`,async()=>{
    const url=pathToFileURL(resolve(paths[2],'../../qualification/index.html')).href;
    await withClosed(await browser.newPage({viewport:{width,height:844},reducedMotion:'reduce'}),async page=>{
      for(const theme of ['light','dark'])await readCase(page,url,width,theme);
      await page.goto(pathToFileURL(resolve(paths[0])).href);assert.equal(await page.locator('[data-case-control]').count(),0);
    });
  });
  await t.test('390px linked assurance labels keep the held camera',async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:844},hasTouch:true,reducedMotion:'reduce'}),async page=>{
      const session=await page.context().newCDPSession(page);
      const touch=(type,x,y)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{id:0,x,y}]});
      try{for(const mode of ['touch','middle','left']){
        await page.goto(pathToFileURL(resolve(paths[2],'../../qualification/index.html')).href);
        await page.evaluate(()=>{for(let n=document.querySelector('figure.rgd-frame');n;n=n.parentElement)if(n.matches('details'))n.open=true});
        const diagram=page.locator('[data-case-control="Diagram"]');await diagram.scrollIntoViewIfNeeded();await diagram.click();
        const view=page.locator('figure.rgd-frame .rgv-viewport').filter({visible:true}).first();
        const samples=await view.evaluate(async v=>{
          const tools=v.closest('.rgv-workspace').querySelector('.rgv-tools'),b=tools.querySelector('[aria-label="Zoom in"]');
          const off=()=>b.disabled||b.getAttribute('aria-disabled')==='true';
          for(let i=0;i<30&&!off();i++)b.click();
          // A shallow GSN root can fit vertically even at maximum zoom.
          // Give its linked label at least 48 px of real travel on both axes.
          if(v.scrollHeight-v.clientHeight<96)v.style.maxHeight=Math.floor(v.clientHeight/2)+'px';
          if(v.scrollWidth-v.clientWidth<96)v.style.maxWidth=Math.floor(v.clientWidth/2)+'px';
          const samples=[];for(let i=0;i<10;i++){await new Promise(requestAnimationFrame);samples.push([tools.clientHeight,b.checkVisibility() && off()])}return samples;
        });assert(samples.every(s=>s[0]===samples[0][0]&&s[1]));
        const target=()=>view.evaluate(v=>{
          const label=v.querySelector('[data-node="S1"] .rgd-name');label.scrollIntoView({block:'center',inline:'center',behavior:'instant'});
          const r=label.getBoundingClientRect(),x=Math.round(r.x+r.width/2),y=Math.round(r.y+r.height/2);
          return [x,y,document.elementFromPoint(x,y)?.closest('a')?.dataset.node];
        });
        const [x,y,node]=await target();assert.equal(node,'S1');
        // A middle press on the canvas claims subsequent native touch without selecting the link.
        await page.mouse.move(x,y);await page.mouse.down({button:'middle'});await page.mouse.up({button:'middle'});
        const camera=()=>view.evaluate(v=>[v.scrollLeft,v.scrollTop]);const before=await camera();
        const limits=await view.evaluate(v=>[v.scrollWidth-v.clientWidth,v.scrollHeight-v.clientHeight]);
        // A linked strategy near the bottom can only be dragged back up the scroll range.
        const step=before.map((position,axis)=>limits[axis]-position>=48 ? 8 : -8);
        assert(step.every((delta,axis)=>delta>0 || before[axis]>=48),'Expected travel on both axes');
        if(mode==='touch')await touch('touchStart',x,y);else await page.mouse.down({button:mode});
        for(let i=1;i<=6;i++){
          const tx=x-step[0]*i,ty=y-step[1]*i;
          if(mode==='touch')await touch('touchMove',tx,ty);else await page.mouse.move(tx,ty);
          await until(async()=>(await camera()).every((n,k)=>Math.abs(n-before[k]-step[k]*i)<=1),`${mode}: missing move ${i}`);
        }
        if(mode==='touch')await touch('touchEnd');else await page.mouse.up({button:mode});
        assert.equal(await view.evaluate(v=>!!v.querySelector('[data-node="S1"][data-selected]')),false);
        const [tx,ty]=await target();if(mode==='touch'){await touch('touchStart',tx,ty);await touch('touchEnd')}else{await page.mouse.move(tx,ty);await page.mouse.down();await page.mouse.up()}
        await until(()=>view.evaluate(v=>!!v.querySelector('[data-node="S1"][data-selected]')),'Unmoved press must open the strategy record');
      }}finally{await session.detach()}
    });
  });
  await t.test('removing a held viewport releases its deferred refit',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900}}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[0])).href);const view=page.locator('.rgv-viewport').filter({visible:true}).first();await view.scrollIntoViewIfNeeded();
      const r=await view.boundingBox();await page.mouse.move(r.x+r.width/2,r.y+r.height/2);await page.mouse.down({button:'middle'});
      await view.evaluate(async v=>{const w=v.closest('.rgv-workspace'),parent=w.parentElement,next=w.nextSibling;w.remove();await new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)));parent.insertBefore(w,next);w.style.width=w.dataset.rgvNarrow==='true'?'1000px':'480px';w.style.maxWidth='none'});
      await page.mouse.move(1,1);
      await until(()=>view.evaluate(v=>{const w=v.closest('.rgv-workspace');return w.dataset.rgvNarrow===String(w.clientWidth<880)}),'Restored view missed resize while held');
      await page.mouse.up({button:'middle'});
    });
  });
  await t.test('a native tap claims the question board for the next pan',async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:844},hasTouch:true,reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);await page.locator('[data-rgx-entry]').first().press('Enter');await page.locator('[data-rgx-tab=account]').first().press('Enter');
      const view=page.locator('.rgx-board-scroll').filter({visible:true}).first();await view.scrollIntoViewIfNeeded();
      const session=await page.context().newCDPSession(page);try{
        const touch=(type,x,y)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{id:0,x,y}]});
        const r=await view.boundingBox();await touch('touchStart',r.x+r.width*.9,r.y+r.height*.55);await touch('touchEnd');
        await until(async()=>await view.getAttribute('data-rg-engaged')!==null,'The tap did not engage the board');
        // Make the drawing taller than its pane, without another press.
        await view.evaluate(async v=>{v.dispatchEvent(new WheelEvent('wheel',{altKey:true,deltaY:-800,bubbles:true,cancelable:true}));await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));v.scrollTop=0});
        const area=await view.boundingBox(),x=area.x+area.width/2,y=area.y+area.height/2;
        await touch('touchStart',x,y);await touch('touchMove',x,y-24);await touch('touchMove',x,y-56);await touch('touchEnd');
        await until(()=>view.evaluate(v=>Math.abs(v.scrollTop-56)<=1),'The tap leaves the following pan with the drawing');
      }finally{await session.detach()}
    });
  });
  for(const theme of ['light','dark'])await t.test(`${theme} case controls fit each figure width`,async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2],'../../qualification/index.html')).href);
      const frame=page.locator('.rgd-case-frame').first();
      await frame.evaluate((n,theme)=>{document.documentElement.dataset.theme=theme;for(let e=n;e;e=e.parentElement)if(e.matches('details'))e.open=true},theme);
      const diagram=frame.locator('[data-case-control="Diagram"]');await diagram.scrollIntoViewIfNeeded();await diagram.click();
      const {forms,height}=await frame.evaluate(caseToolsWidths);
      assert.deepEqual(forms.map(f=>f.icons),[true],JSON.stringify(forms));
      for(const {width} of [forms[0],forms.at(-1)]){
        await frame.evaluate((n,w)=>{n.style.width=`${w}px`},width);
        const zoom=frame.locator('[aria-label="Zoom in"]').filter({visible:true}).first();
        await zoom.evaluate(n=>n.focus({preventScroll:true}));
        for(const name of ['Fit the whole drawing','Back to the opening view']){
          await page.keyboard.press('Tab');
          assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),name);
        }
      }
      assert(height>0);
    });
  });
  for(const width of [390,1440])await t.test(`${width}px camera targets stay in place`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      for(const file of [resolve(paths[2],'../../adapters/index.html'),paths[1]]){
        await page.goto(pathToFileURL(file).href);
        const workspace=page.locator('.rgv-workspace').filter({visible:true}).first();
        await workspace.scrollIntoViewIfNeeded();await workspace.evaluate(cameraControlBoxes);
      }
    });
  });
  for(const width of [390,1440])await t.test(`${width}px zoom rows keep their height`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      for(const [file,selector] of [[resolve(paths[2],'../../qualification/index.html'),'.rgv-workspace'],[paths[1],'.rgv-workspace'],[paths[2],'.rgx-frame']]){
        await page.goto(pathToFileURL(file).href);await page.evaluate(()=>{for(let n=document.querySelector('figure.rgd-frame');n;n=n.parentElement)if(n.matches('details'))n.open=true});
        if(file.endsWith('/qualification/index.html')){const diagram=page.locator('[data-case-control="Diagram"]');await diagram.scrollIntoViewIfNeeded();await diagram.click();}
        const first=s=>page.locator(s).filter({visible:true}).first();if(file===paths[1])await first('.rge-anchor').click();
        if(file===paths[2]){await first('[data-rgx-entry]').press('Enter');await first('[data-rgx-tab=account]').press('Enter')}
        const heights=await first(selector).evaluate(zoomRowHeight);assert(heights.length>3&&heights[0]>0&&heights.every(h=>h===heights[0]),`${selector}: ${heights}`);
      }
    });
  });
  await t.test('the exchange file has a visible route out of every level',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2],'../../model/index.html')).href);
      const root=page.locator('[data-regen-showcase]').first(),path=root.locator('.rgx-overview-answer');
      const deep='filter:step-1|element:output-1/915',open=part=>root.evaluate((r,p)=>r.rgxExplorer.open(p),part);
      const settle=()=>page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
      const current=()=>path.locator('[aria-current=location]').evaluate(n=>n.textContent);
      const fit=async()=>{await settle();assert.deepEqual(await root.evaluate(r=>[...r.querySelectorAll('.rgx-bar,[role=tablist],.rgx-strip,.rgx-overview-answer,.rgx-tip,.rgx-crumbs,.rgx-location,.rgx-selection,.rgx-footer,.rgx-steps-bar,.rgx-key')].filter(n=>n.clientWidth&&n.scrollWidth>n.clientWidth).map(n=>[n.className,n.scrollWidth,n.clientWidth])),[])};
      const singleRow=()=>path.evaluate(n=>{const bs=[...n.children].filter(b=>b.offsetWidth),centres=bs.map(b=>{const r=b.getBoundingClientRect();return r.y+r.height/2});return Math.max(...centres)-Math.min(...centres)<1});
      const share=()=>root.evaluate(r=>r.querySelector('.fc-panel:not(.fc-wing)').getBoundingClientRect().height/r.querySelector('.rgx-frame').clientHeight);
      for(const [width,height] of [[1280,720],[1440,900],[1920,1080],[1790,2000],[390,844]]){
        await page.setViewportSize({width,height});await open('');await root.locator('.rgx-frame').scrollIntoViewIfNeeded();
        for(const full of [false,true]){
          if(full){await root.locator('.rg-full-control').filter({visible:true}).first().press('Enter');await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'))}
          await open('');await fit();await open('filter:step-1|file:output-1');await settle();const file=await share();
          await open(deep);await fit();assert(await singleRow(),'The path occupies one row');assert.equal(await current(),'identifier');
          assert(Math.abs(await share()-file)<=.10,`Board share in ${width} by ${height}, full screen ${full}: ${await share()} versus ${file}`);
          const up=path.locator('[data-rgx-up]');assert(await up.evaluate(b=>{const r=b.getBoundingClientRect();return b.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))}));
          if(full){assert.deepEqual(await root.evaluate(r=>{const s=r.querySelector('.rgx-frame'),c=r.rgxExplorer.state.selection.cell,text=[...s.children].filter(n=>!n.matches('.rgx-live')&&n.checkVisibility()).map(n=>n.innerText).join('\n');return [c.label,'Excluded at Model, excluded: meta key'].map(word=>text.split(word).length-1)}),[1,1]);}
          if(full&&width===1440){
            const levels=['Exchange file','document','root','links','verifies','integer_extremes','RT-SW-009','reqif','identifier'];
            for(const [i,label] of levels.entries()){
              await open(deep);const segment=path.locator(`button[title="Go to ${label}"]`);await segment.press('Enter');assert.equal(await current(),label);
              if(i>=levels.length-2)continue;
              await open(deep);const frame=root.locator(`.fc-ancestor button[aria-label$=": Go to ${label}"]`);
              assert.equal(await frame.getAttribute('tabindex'),'-1');assert(await frame.evaluate(b=>b.getAttribute('aria-label').includes(b.innerText)));
              const rect=await frame.boundingBox();assert(rect.width>=24&&rect.height>=24);await frame.click();assert.equal(await current(),label);
              await open(deep);await frame.press(' ');assert.equal(await current(),label);
            }
            await open(deep);for(const level of levels.slice(0,-1).reverse()){await up.click();assert.equal(await current(),level)}
            await up.click();assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),'spread');await up.click();assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),'strip');
          }
          if(width===390&&!full){const summary=path.locator('.fc-path-fold summary');await summary.press('Enter');await page.keyboard.press('Escape');assert.equal(await current(),'identifier');await page.keyboard.press('Escape');assert.equal(await current(),'reqif');
            await open(deep);await summary.press('Enter');const hidden=path.locator('.fc-path-fold button').first(),label=await hidden.evaluate(n=>n.textContent);await hidden.press('Enter');assert.equal(await current(),label)}
          if(full){await root.locator('.rg-full-control').filter({visible:true}).first().press('Enter');await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'))}
        }
      }
    });
  });
  const satellite=JSON.parse(readFileSync(resolve(paths[0],'../../satellite-model.coverage.json'),'utf8'));
  for(const [scene,record] of [['chain',null],['satellite',satellite]])await t.test(`${scene} parts reopen the reader's place on a fresh page`,async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      const root=page.locator('[data-regen-showcase]').first();
      async function fresh(){
        await page.goto(pathToFileURL(resolve(paths[0],'../../hosted.html')).href);
        await root.evaluate((r,record)=>{
          if(record){r.rgxExplorer.unmount();r.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(r)}
          r.addEventListener('rgx-change',e=>r.lastPart=e.detail.part);
        },record);
      }
      const snapshot=()=>root.evaluate(r=>{
        const q=s=>r.querySelector(s),tab=q('[aria-selected=true]').dataset.rgxTab,space=tab==='space',card=q('.rgx-selection');
        return {part:r.lastPart,tab,pose:space?q('.rgx-stage').dataset.pose:null,path:q(space?'.rgx-overview-answer':'.rgx-location').textContent,
          card:card.textContent,icons:[...card.querySelectorAll('use')].map(n=>n.getAttribute('href')),actions:[...card.querySelectorAll('button')].map(b=>b.ariaLabel),plate:space?q('.fc-end-plate')?.textContent||'':'',
          filter:r.rgxExplorer.state.only,up:space?!!q('[data-rgx-up]'):!q('.rgx-crumbs').hidden};
      });
      const click=s=>root.evaluate((r,s)=>r.querySelector(s).dispatchEvent(new MouseEvent('click',{bubbles:true})),s);
      const key=k=>root.evaluate((r,k)=>r.querySelector('.rgx-stage').dispatchEvent(new KeyboardEvent('keydown',{key:k.replace('Shift+',''),shiftKey:k.startsWith('Shift+'),bubbles:true})),k);
      const find=async id=>{await root.evaluate((r,id)=>{const s=r.querySelector('input[type=search]');s.value=id;s.dispatchEvent(new Event('input'))},id);
        await page.waitForFunction(id=>!!document.querySelector(`.rgx-node[data-rgx-endpoint="${id}"]`),id);await click(`.rgx-node[data-rgx-endpoint="${id}"]`)};
      const visits=[],save=async label=>{
        const before=await snapshot();
        const levels=await root.evaluate(r=>{
          const path=r.querySelector('.rgx-overview-answer'),space=r.querySelector('[aria-selected=true]').dataset.rgxTab==='space';
          if(!space)return Number(!r.querySelector('.rgx-crumbs').hidden);
          return path.querySelector('[data-rgx-up]')?Math.max(1,path.querySelectorAll('button').length-1):0;
        });
        visits.push({label,before,levels});
      };
      await fresh();await root.evaluate(r=>r.rgxExplorer.open(''));await save('top');
      if(!record){await click('.fc-joint');await save('comparison')}
      await click('.fc-spine button[data-rgx-tone]');await save('spine outcome');
      const outcome=`step:${record?'convert:outcome:source':'format:outcome:extra'}:excluded`,details=root.locator('.rgx-detail');
      assert.equal(visits.at(-1).before.part,outcome);
      const readDetails=()=>details.evaluate(d=>d.checkVisibility()?d.textContent:null),outcomeText=await readDetails();
      assert.ok(outcomeText);
      await click('[data-rgx-tab=account]');await click(`[data-rgx-filter="${record?'convert':'render'}"]`);await save('filtered spine outcome');
      await root.evaluate(r=>r.rgxExplorer.open(''));await key('Home');
      await click('[data-rgx-step]');await save('step card');await key('Home');
      await click('[data-rgx-tab=rules]');await click('[data-rgx-rule-key]');await save('selected rule');await click('[data-rgx-tab=space]');await save('rule');await key('Home');
      await key(record?'Shift+ArrowLeft':'Enter');await save('file');await key('Enter');await save('container');
      await click('[data-rgx-card-clear]');await save('cleared container card');await key('Enter');await save('root container');
      await find(record?'input/336':'input/9');await save('element');await key('Shift+ArrowRight');await save('counterpart');
      if(record)await find('input/351');else{await key('Shift+ArrowRight');await save('converted counterpart');await key('Shift+ArrowRight')}await save('ending');
      assert.match(visits.at(-1).before.part,/^element:/);assert.ok(visits.at(-1).before.plate);
      await click('[data-rgx-tab=trace]');await save('selected trace tab');await click('[data-rgx-tab=space]');
      await click('.rgx-selection [aria-label="Trace this element"]');await save('element trace');await click('[data-rgx-tab=space]');await key('Home');
      await click(`[data-rgx-filter="${record?'convert':'render'}"]`);await save('chip');
      for(const tab of ['account','omitted','difference','rules','trace']){await click(`[data-rgx-tab=${tab}]`);await save(tab)}
      const local=[],open=p=>root.evaluate((r,p)=>r.rgxExplorer.open(p),p);
      const inspect=async(label,selector,expected)=>{
        await click(selector);const {part,card}=await snapshot();assert.ok(card,label);assert.equal(part,expected.part,label);
        local.push({label,expected});
      };
      const member=record?'input/336':'input/9';
      await open(`question:trace|element:${member}`);
      const traceTab=await snapshot();await inspect('trace tab edge','.rgx-chip,.rgx-terminal',traceTab);
      await inspect('trace zone','.rgx-zone[role=button]',traceTab);
      await open(member);const tracePath=await snapshot();await inspect('trace path edge','.rgx-chip,.rgx-terminal',tracePath);
      for(const [k,cases] of [['account',[['step head','.rgx-step-head[role=button]']]],['omitted',[['matrix cell','.rgx-matrix-cell']]],
        ['difference',[['difference chip','.rgx-chip'],['measure','.rgx-measure']]],['rules',[['rule in Details','[data-rgx-rule]']]]]){
        await open(`question:${k}`);const expected=await snapshot();assert.equal(expected.card,'');
        for(const [label,selector] of cases){
          if(label==='rule in Details')await click('.rgx-detail [data-rgx-step]');
          await inspect(label,selector,expected);
        }
      }
      for(const {label,expected} of local){await fresh();await open(expected.part);assert.deepEqual(await snapshot(),expected,label)}
      for(const {label,before,levels} of visits){
        await fresh();await root.evaluate((r,part)=>r.rgxExplorer.open(part),before.part);
        assert.deepEqual(await snapshot(),before,label);
        if(label.endsWith('spine outcome'))assert.equal(await readDetails(),outcomeText);
        for(let i=0;i<levels;i++){await key('Escape');assert.equal(await root.locator('dialog[open]').count(),1,`${label}: level ${i+1}`)}
        if(levels){const top=await snapshot();assert.equal(top.tab,'space',label);assert.equal(top.pose,record?'spread':'strip',label);assert.equal(top.up,false,label)}
        await key('Escape');assert.equal(await root.locator('dialog[open]').count(),0,label);
      }
      for(const part of ['file:missing','container:missing',`step:${record?'convert':'format'}:outcome:missing:missing`]){
        await root.evaluate((r,p)=>r.rgxExplorer.open(p),part);assert.equal((await snapshot()).part,'',part);
      }
    });
  });
  for(const width of [390,1440])await t.test(`${width}px example pages, measured ends and member windows`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},hasTouch:width===390,reducedMotion:'reduce'}),async page=>{
      for(const record of [null,satellite]){
        await page.goto(pathToFileURL(resolve(paths[2])).href);
        const root=page.locator('[data-regen-showcase]').first();
        await root.evaluate((r,record)=>{if(record){r.rgxExplorer.unmount();r.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(r)}r.addEventListener('rgx-change',e=>r.lastPart=e.detail.part);r.rgxExplorer.open()},record);
        const click=selector=>root.evaluate((r,s)=>r.querySelector(s).click(),selector),key=k=>root.evaluate((r,key)=>r.querySelector('.rgx-stage').dispatchEvent(new KeyboardEvent('keydown',{key:key.replace('Shift+',''),shiftKey:key.startsWith('Shift+'),bubbles:true})),k);
        const check=async(k='space')=>{await root.evaluate(()=>new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok))));assert.deepEqual(await root.evaluate(questionEvidence,k),[])};
        for(const expanded of [false,true]){
          if(expanded){await root.locator('.rg-full-control').filter({visible:true}).first().press('Enter');await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'))}
          await check();
          assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),record?'spread':'strip');
          if(!record&&width===390){const captions=await root.evaluate(r=>[...r.querySelectorAll('.fc-cover')].map(b=>{b.dispatchEvent(new PointerEvent('pointerover',{bubbles:true}));const tip=r.querySelector('.rgx-tip');return [b.querySelector('strong').textContent,tip.textContent,tip.scrollWidth<=tip.clientWidth]}));
            for(const [name,text,fits] of captions)assert(fits&&text.startsWith(name));
            assert.match(captions.find(([n])=>n==='JSON with null')[1],/Refuse null:.*1.*4.*typed values/)}
          if(record){assert.equal(await root.locator('[data-rgx-home],.fc-cover,.fc-joint').count(),0);await key('Shift+ArrowLeft')}
          else for(const id of await root.evaluate(r=>r.rgxExplorer.scene.steps.map(st=>st.id))){await click(`.fc-joint[data-step="${id}"]`);await check();await key('Home')}
          for(let i=0;i<(record?2:3);i++){await key('Enter');await check()}
          const find=async id=>{await root.evaluate((r,id)=>{const s=r.querySelector('input[type=search]');s.value=id;s.dispatchEvent(new Event('input'))},id);await page.waitForFunction(id=>!!document.querySelector(`.rgx-node[data-rgx-endpoint="${id}"]`),id);await click(`.rgx-node[data-rgx-endpoint="${id}"]`);await check()};
          if(record){await click('[data-id="input/335"]');await check();await key('.');await check();await find('input/336');await key('.');await check();
            assert.match(await root.locator('.fc-restore').evaluate(b=>b.textContent),/member 1 of 34/);await click('.fc-restore');await check();
            if(expanded&&width===1440){const id=await root.evaluate(r=>r.rgxExplorer.scene.steps[0].links.find(l=>l.from==='input/336'&&l.to).to);
              const change=(label)=>root.evaluate((r,[id,label])=>{const c=r.rgxExplorer.scene.layers.flatMap(f=>f.cells).find(c=>c.id===id),old=c.label;c.label=label;return old},[id,label]);
              const prior=await change('A long counterpart name '.repeat(12));await find('input/336');
              assert.equal(await root.locator('.fc-more-peers').evaluate(b=>b.textContent),'+1');await change(prior);await find('input/336')}
          }
          else {await find('input/11');await key('Enter');await check();await key('Backspace');await find('input/9')}
          await key('Shift+ArrowRight');await check();
          if(record)await find('input/351');else for(let i=0;i<2;i++){await key('Shift+ArrowRight');await check()}
          const ended=await root.evaluate(r=>{const s=r.rgxExplorer.scene,c=r.rgxExplorer.state.selection.cell;return s.steps.flatMap(t=>t.links.filter(l=>l.from===c.id&&!l.to).map(l=>[l.state[0].toUpperCase()+l.state.slice(1)+' at '+t.label,t.rules[l.rule]?.label||l.reason].filter(Boolean).join(', ')))});
          assert(ended.length);assert.deepEqual(await root.locator('.fc-end-plate').evaluate(p=>[...p.children].map(n=>n.textContent)),ended);
          const card=await root.locator('.rgx-selection').evaluate(c=>c.textContent);assert(ended.every(label=>!card.includes(label))&&!card.includes('2 outcomes'));
          assert(await root.locator('.rgx-overview-answer').evaluate(p=>p.scrollWidth<=p.clientWidth));
          assert.equal(await root.locator('[data-follow="1"]').filter({visible:true}).count(),0);await key('Home');
          if(record&&!expanded){
            const stage=root.locator('.rgx-stage');
            for(const d of [-1,1])for(const via of ['turn','shift','swipe','up']){
              await key(d<0?'Shift+ArrowLeft':'Shift+ArrowRight');assert.equal(await stage.getAttribute('data-pose'),'solo');
              if(via==='turn')await click(`.rgx-overview-tools [data-follow="${-d}"]`);
              if(via==='shift')await key(d<0?'Shift+ArrowRight':'Shift+ArrowLeft');
              if(via==='up')await click('[data-rgx-up]');
              if(via==='swipe'){
                await stage.evaluate(s=>s.scrollIntoView({block:'center'}));const r=await stage.boundingBox(),x=r.x+r.width/2,y=r.y+r.height/2;
                const vertical=await stage.getAttribute('data-axis')==='vertical';await page.mouse.move(x,y);await page.mouse.down();await page.mouse.move(x+(vertical?0:d*82),y+(vertical?d*82:0));await page.mouse.up();
              }
              assert.deepEqual(await root.evaluate(r=>[r.querySelector('.rgx-stage').dataset.pose,!!r.querySelector('[data-rgx-up]'),!!r.querySelector('[data-rgx-filter]:not([data-rgx-filter=""])[aria-pressed=true]'),r.lastPart]),['spread',false,false,''],via);
              await key('Escape');assert.equal(await root.locator('dialog[open]').count(),0);await click('[data-rgx-entry]');
            }
            await key('Shift+ArrowLeft');await key('Escape');assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),'spread');
            await key('Escape');assert.equal(await root.locator('dialog[open]').count(),0);await click('[data-rgx-entry]');await key('Shift+ArrowRight');
            await root.evaluate(r=>r.rgxExplorer.open(''));assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),'spread');
            await key('Shift+ArrowLeft');await click('[data-rgx-close]');await click('[data-rgx-entry]');assert.equal(await root.locator('.rgx-stage').getAttribute('data-pose'),'spread')}

        }
        await click('[data-rgx-chain-text]');await root.evaluate(r=>r.rgxExplorer.open('question:rules'));
        assert.equal(await root.locator('.rgx-answer-tools button').first().getAttribute('aria-pressed'),'true');
        await root.evaluate(r=>r.rgxExplorer.open(''));assert.equal(await root.locator('[data-rgx-chain-text]').getAttribute('aria-pressed'),'true');await click('[data-rgx-chain-text]');
        for(const k of ['account','omitted','rules','difference']){
          await click(`[data-rgx-tab="${k}"]`);await check(k);
          assert(await root.evaluate((r,k)=>{r.querySelector(`[data-rgx-tab="${k}"]`).focus();const tip=r.querySelector('.rgx-tip').getBoundingClientRect();return tip.height>0&&tip.bottom<=r.querySelector('.rgx-clusters>h3').getBoundingClientRect().top+1},k));
        }
        if(record){
          await page.goto(pathToFileURL(resolve(paths[2])).href);
          await root.evaluate((r,record)=>{
            const links=record.steps[0].links,source='input/351';links.find(l=>l.from&&l.to).from=source;
            const other=links.find(l=>l.state==='excluded'&&l.from!==source&&!l.outside_elements);other.from=source;delete other.rule;other.reason='The second branch ends without a corresponding value in the output file.';
            r.rgxExplorer.unmount();r.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(r);r.rgxExplorer.open('');
            const search=r.querySelector('input[type=search]');search.value=source;search.dispatchEvent(new Event('input'));
          },record);
          await page.waitForFunction(()=>!!document.querySelector('.rgx-node[data-rgx-endpoint="input/351"]'));await click('.rgx-node[data-rgx-endpoint="input/351"]');
          await check();assert.equal(await page.locator('[data-rg-full]').count(),0);
          await root.locator('.rg-full-control').filter({visible:true}).first().press('Enter');
          await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'));await check();
          assert.equal(await root.locator('.rgx-selection .fc-card-end').count(),0,'Endings are on the drawing, not repeated below it');
          assert.equal(await root.locator('.fc-end-plate').evaluate(p=>p.childElementCount),2);assert.equal(await root.locator('.fc-travel[data-follow="1"]').count(),1);
          const input=await root.evaluate(r=>{const plate=r.querySelector('.fc-end-plate');plate.scrollTop=0;return [new KeyboardEvent('keydown',{key:'ArrowDown',bubbles:true,cancelable:true}),new WheelEvent('wheel',{deltaY:-90,bubbles:true,cancelable:true}),new PointerEvent('pointerdown',{button:0,bubbles:true,cancelable:true})].map(e=>plate.dispatchEvent(e))});assert.deepEqual(input,[true,false,true]);
          await click('.fc-travel[data-follow="1"]');await check();assert.equal(await root.locator('.fc-end-plate,.fc-travel[data-follow="1"]').count(),0);
        }
        if(record){await root.evaluate((r,record)=>{r.rgxExplorer.unmount();delete record.steps[0].totals;delete record.steps[0].scope;r.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(r);r.rgxExplorer.open();r.querySelector('[data-rgx-tab=account]').click()},record);
          const marks=await root.evaluate(r=>['fold','closure'].map(cls=>{const g=r.querySelector(`.rgx-board .rgx-${cls}`);return [g.ariaLabel,...[...g.querySelectorAll('.rgx-shape,text')].map(n=>[n.getBoundingClientRect().top,n.getBoundingClientRect().bottom])] }));
          assert(Math.max(...marks[0].slice(1).map(b=>b[1]))<=Math.min(...marks[1].slice(1).map(b=>b[0])),JSON.stringify(marks));}
      }
    });
  });
  const hosted=pathToFileURL(resolve(paths[0],'../../hosted.html')).href;
  for(const width of [390,1440])await t.test(`${width}px hosted return, routing and modal focus`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      const hash='#chain~explore~question%3Arules';
      await page.goto(hosted+hash);
      const open=part=>page.evaluate(p=>chain.rgxExplorer.open(p),part);
      const shown=()=>page.evaluate(()=>chain.querySelector('[data-rgx-entry]').getAttribute('aria-expanded'));
      assert.equal(await shown(),'false');
      await page.evaluate(()=>{
        window.events=[];for(const type of ['rgx-open','rgx-change','rgx-close'])chain.addEventListener(type,e=>
          events.push([e.type,e.detail.part,chain.querySelector('[data-rgx-entry]').getAttribute('aria-expanded')]));
        hostButton.focus();
      });
      await open('input/5');
      assert.equal(await page.locator('.rgx-board [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
      await open('step:format');assert.equal(await page.locator('.rgx-stage').getAttribute('data-pose'),'spread');
      await open('question:rules');await open('question:rules');
      assert.equal(await page.locator('[aria-selected=true]').getAttribute('data-rgx-tab'),'rules');
      const label=()=>page.evaluate(()=>{
        const b=chain.querySelector('[data-rgx-close]'),r=b.getBoundingClientRect(),f=chain.getBoundingClientRect();
        return [b.textContent,b.getAttribute('aria-label')??b.textContent,parseFloat(getComputedStyle(b).fontSize)>0,
          !b.querySelector('svg')&&getComputedStyle(b,'::before').content==='none',r.width>0&&r.left>=f.left&&r.right<=f.right+1];
      });
      assert.deepEqual(await label(),['Back to the chain','Back to the chain',true,true,true]);
      await page.evaluate(()=>{chain.parentElement.style.width='310px'});
      await page.waitForFunction(()=>chain.clientWidth===310);
      assert.deepEqual(await label(),['Back to the chain','Back to the chain',true,true,true]);
      assert.equal(await page.evaluate(()=>location.hash),hash);
      await page.evaluate(()=>{history.pushState(null,'','#article');history.back()});
      await page.waitForFunction(h=>location.hash===h,hash);assert.equal(await shown(),'true');
      await page.evaluate(()=>history.forward());await page.waitForFunction(()=>location.hash==='#article');
      assert.equal(await shown(),'true');
      await page.evaluate(()=>{chain.parentElement.style.width='';chain.parentElement.className='screen'});
      await page.waitForFunction(()=>!!chain.querySelector('dialog[aria-modal=true]'));
      assert(await page.evaluate(()=>{hostButton.focus();return hostButton.inert&&chain.contains(document.activeElement)}));
      await page.evaluate(()=>{const b=document.createElement('button');b.id='later';document.body.append(b)});
      await page.waitForFunction(()=>document.getElementById('later').inert);
      await page.locator('[aria-selected=true]').press('Shift+Tab');
      assert(await page.evaluate(()=>chain.contains(document.activeElement)));
      await page.locator('[data-rgx-close]').press('Enter');
      assert.deepEqual(await page.evaluate(()=>[hostButton.inert,document.activeElement===hostButton,location.hash,document.querySelectorAll('[inert]').length]),[false,true,'#article',1]);
      assert.deepEqual(await page.evaluate(()=>events),[
        ['rgx-open','input/5','true'],['rgx-change','input/5','true'],['rgx-change','step:format','true'],
        ['rgx-change','question:rules','true'],['rgx-close','question:rules','false']]);
      await page.evaluate(()=>history.back());await page.waitForFunction(h=>location.hash===h,hash);
      assert.equal(await shown(),'false');await page.reload();assert.equal(await shown(),'false');
      await page.evaluate(()=>{location.hash='part=step%3Aformat'});
      await page.waitForFunction(()=>chain.querySelector('.rgx-stage')?.dataset.pose==='spread');
    });
  });
  await t.test('paging and following a path in Details keep focus in the record',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900}}),async page=>{
      await page.goto(hosted);await page.evaluate(()=>{chain.rgxExplorer.open('input/0');chain.querySelector('[data-rgx-details]').click()});
      const panel=page.locator('.rgx-detail'),press=word=>panel.evaluate((d,word)=>{const b=[...d.querySelectorAll('button')].find(b=>b.textContent.includes(word));b.focus();b.click()},word);
      const inside=()=>panel.evaluate(d=>d.contains(document.activeElement));
      await press('more path entries');assert.equal(await panel.evaluate(d=>d.contains(document.activeElement)&&document.activeElement.dataset.rgxPathPage),'next');await press('Previous path entries');assert(await inside());
      await panel.locator('.rgx-trace-steps button').first().press('Enter');assert(await inside());
    });
  });
  await t.test('a full-width tall figure leaves page scrolling and outside focus alone',async()=>{
    await withClosed(await browser.newPage({viewport:{width:700,height:390}}),async page=>{
      const parts=['','input/5','file:input','container:input/1','element:input/5','card:|container:input/1',
        'step:format','step:format:9','filter:format','filter:render|question:account','question:account|element:input/5','step:format:outcome:extra:excluded',''];
      for(const host of [true,false]){
        await page.goto(hosted+(host?'':'?component'));
        await page.evaluate(()=>{
          document.body.style.cssText='margin:0;padding-bottom:120vh';chain.parentElement.style.cssText='width:100%;height:600px';
          chain.addEventListener('rgx-change',e=>chain.lastPart=e.detail.part);
          chain.scrollIntoView();chain.rgxExplorer.open('');hostButton.focus({preventScroll:true});
        });
        const states=await page.evaluate(async({host,parts})=>{
          const states=[],read=()=>states.push([chain.lastPart,document.activeElement===hostButton]);
          const move=async dir=>{const done=new Promise(ok=>window.addEventListener('hashchange',ok,{once:true}));history[dir]();await done;read()};
          for(const part of parts){
            if(host){chain.rgxExplorer.open(part);read()}
            else history.pushState(null,'','#chain~explore'+(part?'~'+encodeURIComponent(part):''));
          }
          if(!host){for(let i=1;i<parts.length;i++)await move('back');for(let i=1;i<parts.length;i++)await move('forward')}
          return states;
        },{host,parts});
        assert.deepEqual(states,(host?parts:[...parts.slice(0,-1).reverse(),...parts.slice(1)]).map(p=>[p,true]));
        assert(await page.evaluate(()=>!chain.querySelector('[aria-modal=true]')&&chain.querySelector('.rg-full-control').checkVisibility()));
      }
      assert.equal(await page.evaluate(()=>{chain.rgxExplorer.open('');history.replaceState(null,'','#chain~explore~stale');chain.rgxExplorer.open('stale');return location.hash}),'#chain~explore');
      await page.evaluate(()=>chain.rgxExplorer.open(''));
      const stage=page.locator('.rgx-stage');
      const before=await page.evaluate(()=>scrollY);
      await page.mouse.move(250,220);await page.mouse.wheel(0,100);
      await page.waitForFunction(top=>scrollY>top,before);await scrollSettled(page);
      assert(await page.evaluate(()=>document.activeElement===hostButton),'Scrolling past the overview changed focus');
      const y=await page.evaluate(()=>scrollY);
      await page.mouse.down({button:'middle'});await page.mouse.up({button:'middle'});
      assert.notEqual(await stage.getAttribute('data-rg-engaged'),null);
      await page.mouse.wheel(0,100);await scrollSettled(page);
      assert.equal(await page.evaluate(()=>scrollY),y,'An engaged drawing passed the wheel to the page');
      await page.locator('[data-rgx-close]').press('Enter');await scrollSettled(page);
      const closed=await page.evaluate(()=>scrollY);
      await page.mouse.wheel(0,100);await page.waitForFunction(top=>scrollY>top,closed);
    });
  });
  await t.test('a short chain keeps the addressed page for full screen',async()=>{
    for(const [part,path,member,cleared] of [
        ['file:input','Original JSON'],['container:input/1','root'],['element:input/5','revision','input/5'],
        ['card:|container:input/1','root'],['card:step:format:9|file:input','Original JSON'],
        ['file:input','Original JSON',null,'card:|file:input']
    ]) await withClosed(await browser.newPage({viewport:{width:390,height:844},hasTouch:true,reducedMotion:'reduce'}),async page=>{
        await page.goto(hosted+'?component');await page.evaluate(part=>{
          document.body.style.margin='0';chain.parentElement.style.height='416px';chain.addEventListener('rgx-change',e=>chain.lastPart=e.detail.part);chain.rgxExplorer.open(part);
        },part);
        const pose=()=>page.evaluate(()=>[chain.lastPart,location.hash,chain.querySelector('.rgx-stage').dataset.pose]);
        const expected=(part,pose)=>[part,'#chain~explore~'+encodeURIComponent(part),pose];
        assert.deepEqual(await pose(),expected(part,'strip'));
        if(cleared){
          await page.locator('.rgx-active button[aria-label^="Clear selection:"]').press('Enter');
          assert.deepEqual(await pose(),expected(cleared,'strip'));
        }
        await page.locator('.rg-full-control').filter({visible:true}).first().press('Enter');
        await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]')&&chain.querySelector('.rgx-stage').dataset.pose==='solo');
        assert.deepEqual(await pose(),expected(cleared||part,'solo'));
        assert.equal(await page.locator('.rgx-overview-answer [aria-current=location]').evaluate(e=>e.textContent),path);
        if(member)assert.equal(await page.evaluate(()=>chain.rgxExplorer.state.selection.cell.id),member);
    });
  });
  await t.test('a foreign fragment closes only the default root without moving the reader',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1000,height:700}}),async page=>{
      await page.goto(hosted+'?mixed');await page.evaluate(()=>{
        chain.rgxExplorer.open('');defaultChain.rgxExplorer.open('question:account');hostButton.focus({preventScroll:true});
        document.body.style.paddingBottom='100vh';scrollTo(0,100);defaultChain.dataset.closes='0';defaultChain.addEventListener('rgx-close',()=>defaultChain.dataset.closes++);location.hash='part=question%3Arules';
      });
      await page.waitForFunction(()=>!defaultChain.querySelector('dialog[open]')&&!!chain.querySelector('[data-rgx-tab=rules][aria-selected=true]'));
      assert.deepEqual(await page.evaluate(()=>[+defaultChain.dataset.closes,document.activeElement===hostButton,scrollY]),[1,true,100]);
    });
  });
  for(const host of [true,false])await t.test(`${host?'Hosted':'Default'} places follow Back, Forward and reload`,async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      const address=part=>(host?'#part=':'#chain~explore~')+encodeURIComponent(part);
      await page.goto(hosted+(host?'?history':'?component')+address('container:input/1'));
      const current=()=>page.evaluate(()=>[chain.rgxExplorer.state.selection?.cell?.id,!!chain.rgxExplorer.state.selection?.inside,chain.querySelector('.rgx-stage')?.dataset.pose]);
      assert.deepEqual(await current(),['input/1',true,'solo']);
      await page.evaluate(()=>{history.pushState(null,'',location.href);chain.querySelector('.fc-tile[data-id="input/3"]').click()});
      const reached=id=>page.waitForFunction(id=>chain.rgxExplorer.state.selection?.cell?.id===id,id);
      await reached('input/3');assert.equal(await page.evaluate(()=>location.hash),address('element:input/3'));
      await page.evaluate(()=>history.back());await reached('input/1');
      assert.deepEqual(await current(),['input/1',true,'solo']);
      await page.evaluate(()=>history.forward());await reached('input/3');await page.reload();await reached('input/3');
      assert.deepEqual(await current(),['input/3',false,'solo']);assert.equal(await page.evaluate(()=>location.hash),address('element:input/3'));
      if(!host){
        await page.evaluate(()=>{location.hash='article'});await page.waitForFunction(()=>!chain.querySelector('dialog[open]'));
        await page.evaluate(()=>history.back());await reached('input/3');
      }
    });
  });
  await t.test('Escape leaves one explorer level and bubbles outside it',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(hosted);
      await page.evaluate(()=>{
        document.body.dataset.escapes='0';window.addEventListener('keydown',e=>{if(e.key==='Escape')document.body.dataset.escapes++});
        Object.defineProperty(document,'fullscreenEnabled',{value:false});hostButton.click();
      });
      const stage=page.locator('.rgx-stage'),pose=()=>stage.getAttribute('data-pose');
      await stage.press('Enter');assert.equal(await pose(),'solo');
      await stage.press('Enter');const path=await page.locator('.rgx-overview-answer').evaluate(n=>n.textContent);
      await page.locator('.rg-full-control').press('Enter');await page.waitForFunction(()=>!!chain.querySelector('[data-rg-full=layer]'));
      await stage.press('Escape');await page.waitForFunction(()=>!chain.querySelector('[data-rg-full]'));
      assert.equal(await page.locator('.rgx-overview-answer').evaluate(n=>n.textContent),path);
      await stage.press('Escape');assert.equal(await pose(),'solo');
      assert.notEqual(await page.locator('.rgx-overview-answer').evaluate(n=>n.textContent),path);
      await stage.press('Escape');assert.equal(await pose(),'strip');
      await page.locator('.rgx-more').press('Enter');
      await page.locator('.rgx-more').press('Escape');assert.equal(await page.locator('.rgx-more').getAttribute('aria-expanded'),'false');
      await page.evaluate(()=>chain.querySelector('.rgx-find').click());
      await page.locator('input[type=search]').press('Escape');assert.equal(await page.locator('.rgx-find').getAttribute('aria-expanded'),'false');
      await page.evaluate(()=>chain.rgxExplorer.open('input/5'));
      await page.locator('[aria-selected=true]').press('Escape');
      assert.equal(await page.locator('dialog[open] [aria-selected=true]').getAttribute('data-rgx-tab'),'space');
      await stage.press('Escape');assert.deepEqual(await page.evaluate(()=>[document.body.dataset.escapes,!!chain.querySelector('dialog[open]')]),['0',false]);
      await page.locator('#hostButton').press('Escape');assert.equal(await page.evaluate(()=>document.body.dataset.escapes),'1');
    });
  });
  for(const [name,url,entry] of [['guide',pathToFileURL(resolve(paths[2])).href,'[data-rgx-entry]'],['hosted',hosted,'#hostButton']]){
    await t.test(`390px ${name} path, counterparts and controls`,async()=>{
      await withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}),async page=>{
        await page.goto(url);const first=s=>page.locator(s).filter({visible:true}).first();
        await page.evaluate(()=>{
          Object.defineProperty(document,'fullscreenEnabled',{value:false});
          const record=document.querySelector('[data-regen-showcase]').rgxExplorer.scene;
          record.layers.find(l=>l.id==='toml').label='Release routing and reconstruction requirements.toml';
        });
        if(name==='hosted')await page.evaluate(()=>chain.parentElement.className='screen');
        await first(entry).press('Enter');
        if(name==='guide')await first('.rg-full-control').press('Enter');
        const stage=first('.rgx-stage'),dlg=first('.rgx-dialog');
        await until(()=>stage.evaluate(s=>Math.abs(s.clientWidth-390)<2),'Expected a phone-width board');
        const toolbar=()=>dlg.evaluate(d=>{
          const buttons=[...d.querySelectorAll('.rgx-bar [role=tab],.rgx-more,[data-rgx-close]')],tip=d.querySelector('.rgx-tip');
          return buttons.map(b=>{const r=b.getBoundingClientRect(),t=tip.getBoundingClientRect();
            return [r.width>0&&[r.left+1,r.right-1].every(x=>b.contains(document.elementFromPoint(x,(r.top+r.bottom)/2))),
              tip.hidden||r.right<=t.left||t.right<=r.left||r.bottom<=t.top||t.bottom<=r.top]});
        });
        for(const tab of ['space','account','omitted','rules','difference','trace']){
          await first(`[data-rgx-tab="${tab}"]`).evaluate(b=>b.focus());
          assert.deepEqual(await toolbar(),Array.from({length:8},()=>[true,true]),`Clipped button or tip on ${tab}`);
        }
        const title=async()=>{await first('.fc-cover').press('Enter');for(const id of ['input/0','input/1','input/2'])await first(`.fc-tile[data-id="${id}"]`).press('Enter')};
        await stage.press('ArrowRight');assert(await first('.rgx-tip').evaluate(n=>{const mark=n.closest('.rgx-frame').querySelector('[data-cursor]');return n.textContent.startsWith(mark.captionParts[0])&&n.scrollWidth===n.clientWidth}));
        await stage.press('Home');await title();
        const peers=await stage.evaluate(s=>[...s.querySelectorAll('.fc-facing')].filter(n=>n.checkVisibility()).map(n=>n.dataset.id));
        const more=first('.fc-more-peers'),extra=await more.count()?Number(await more.evaluate(n=>n.textContent)):0;
        assert.equal(new Set(peers).size+extra,3,'Visible counterparts and their overflow count');
        if(extra){const size=await stage.boundingBox();await more.hover();
          assert.match(await more.getAttribute('aria-label'),new RegExp(`^${extra} more counterpart`));
          assert.equal(await first('.rgx-tip').evaluate(n=>n.textContent),await more.getAttribute('aria-label'));
          assert.deepEqual(await stage.boundingBox(),size);await more.click();
          if(extra>1){const choices=stage.locator('.fc-options button');assert.equal(await stage.evaluate(s=>s.querySelectorAll('.fc-options button').length),extra+1);await choices.first().click()}
          const id=await stage.evaluate(s=>s.querySelector('.fc-tile[data-current]').dataset.id);
          assert(['formatted/2','toml/2','rebuilt/2'].includes(id)&&!peers.includes(id));await stage.press('Home');await title()}
        for(let stop=0;stop<3;stop++){
          for(const d of stop?[-1,1]:[1]){
            await first(`.fc-travel[data-follow="${d}"]`).hover();
            const obstruction=await dlg.evaluate((el,d)=>{
              const rect=n=>n.getBoundingClientRect(),r=rect(el.querySelector(`.fc-travel[data-follow="${d}"]`)),s=rect(el.querySelector('.rgx-stage')),t=rect(el.querySelector('.rgx-tip'));
              if(!t.width||r.left<s.left||r.right>s.right||r.top<s.top||r.bottom>s.bottom)return [r.toJSON(),t.toJSON(),s.toJSON()];
              for(const n of el.querySelectorAll('.fc-panel:not(.fc-wing),.fc-ancestor')){
                const f=rect(n);if((d>0?r.top<f.bottom:r.bottom>f.top)||(t.right>f.left&&t.left<f.right&&t.top<f.bottom&&t.bottom>f.top))return [n.className,r.toJSON(),t.toJSON(),f.toJSON()];
              }return [];
            },d);assert.deepEqual(obstruction,[],`Travel at stop ${stop}, direction ${d}`);
          }
          if(stop<2)await stage.press('Shift+ArrowRight');
        }
        const path=first('.rgx-overview-answer');
        if(process.env.REGEN_VIEWPORT_PICTURES)await page.screenshot({path:resolve(process.env.REGEN_VIEWPORT_PICTURES,`${name}-390-path.png`)});
        await until(()=>path.evaluate(n=>n.scrollWidth<=n.clientWidth&&n.querySelector('[data-rgx-up]').getBoundingClientRect().left>=n.getBoundingClientRect().left),'Up and the containment path fit together');
        for(const sel of ['.rgx-steps-bar','.rgx-key'])assert(await first(sel).evaluate(n=>n.scrollWidth<=n.clientWidth),`${sel} fits`);
        await path.evaluate(n=>n.querySelector('button:not([data-rgx-up])').focus());await page.keyboard.press('Enter');
        assert.equal(await path.evaluate(n=>n.querySelectorAll('button').length),2,'First crumb returns to the file');
      });
    });
    await t.test(`${name} keyboard focus survives explorer redraws`,async()=>{
      await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
        await page.goto(url);await page.evaluate(()=>{Object.defineProperty(document,'fullscreenEnabled',{value:false})});
        const first=s=>page.locator(s).filter({visible:true}).first(),press=(s,k='Enter')=>first(s).press(k);
        const escape=()=>page.keyboard.press('Escape'); // Do not focus a locator to deliver the next key.
        const focus=async selector=>assert.ok(await page.evaluate(s=>document.querySelector('.rgx-dialog[open] .rgx-frame')?.contains(document.activeElement)&&document.activeElement.matches(s),selector),`Expected focus on ${selector}`);
        const stage='.rgx-stage',more='.rgx-more',pose=()=>first(stage).getAttribute('data-pose');
        const reveal=async s=>{if(!await first(s).count())await press(more)};
        const shutShelf=async()=>{if(await first(more+'[aria-expanded=true]').count()){await escape();await focus(more);assert.equal(await first(more).getAttribute('aria-expanded'),'false')}};
        await press(entry);assert.equal(await first('.rgx-dialog').getAttribute('aria-modal'),null);
        await press(stage);await focus(stage);assert.equal(await pose(),'solo');
        const clear='[data-rgx-card-clear]';await reveal(clear);await press(clear);await focus(stage);
        await shutShelf();await escape();await focus(stage);assert.equal(await pose(),'strip');

        await press(stage);const details='[data-rgx-details]';await reveal(details);await press(details);
        await press('.rgx-detail button[title="Close details"]');await focus(details+','+more);
        assert.equal(await first('.rgx-detail').count(),0);await shutShelf();await escape();assert.equal(await pose(),'strip');

        const find='.rgx-find';await reveal(find);await press(find);await focus('input[type=search]');
        await page.keyboard.press('a');await page.waitForFunction(()=>!!document.querySelector('.rgx-cluster'));
        await escape();await focus(find+','+more);assert.equal(await first('.rgx-bar input[type=search]').count(),0);await shutShelf();

        await press('.fc-joint[data-step=format]');await focus(stage);assert.equal(await pose(),'spread');
        const range='.fc-index input',before=await first(range).getAttribute('aria-valuetext');
        await press(range,']');await page.waitForFunction(old=>document.activeElement.matches('.fc-index input')&&document.activeElement.getAttribute('aria-valuetext')!==old,before);
        await focus(range);await escape();await focus(stage);assert.equal(await pose(),'strip');

        await press('[data-rgx-tab=space]','ArrowRight');await focus('[role=tab][aria-selected=true]');
        await press('.rgx-board [role=button]','ArrowDown');await focus('.rgx-board [role=button]');
        await first('.rgx-frame').evaluate(f=>f.style.width='95%');await page.waitForFunction(()=>document.activeElement.matches('.rgx-board-scroll'));
        await focus('.rgx-board-scroll');await escape();await focusOutside();

        await press(entry);await press('[data-rgx-tab=space]');await press(stage);await press('.rgx-bar .rg-full-control');
        await page.waitForFunction(()=>!!document.querySelector('[data-rg-full=layer]'));await escape();
        await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));await focus('.rg-full-control');
        await escape();await focus(stage);assert.equal(await pose(),'strip');await escape();await focusOutside();
        async function focusOutside(){assert.equal(await first('.rgx-dialog[open]').count(),0);assert.ok(await first(entry).evaluate(b=>b===document.activeElement))}
      });
    });
  }
  await t.test('closing or removing the presenter releases its global resources',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[2])).href);
      const result=await page.evaluate(async()=>{
        const root=document.querySelector('[data-regen-showcase]');root.rgxExplorer.unmount();
        const listeners=new Map(),observers=new Set(),allObservers=new Set();
        for(const target of [window,document]){
          const add=target.addEventListener.bind(target),remove=target.removeEventListener.bind(target);
          target.addEventListener=(type,fn,opts)=>{listeners.set(fn,type);opts?.signal?.addEventListener('abort',()=>listeners.delete(fn),{once:true});add(type,fn,opts)};
          target.removeEventListener=(type,fn,opts)=>{listeners.delete(fn);remove(type,fn,opts)};
        }
        for(const key of ['MutationObserver','IntersectionObserver','ResizeObserver']){
          window[key]=class extends window[key]{observe(n,...options){allObservers.add(this);if(n===document||n===document.documentElement||n===document.body)observers.add(this);super.observe(n,...options)}disconnect(){observers.delete(this);allObservers.delete(this);super.disconnect()}};
        }
        const next=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        const sample=()=>[...listeners.values(),...Array.from(observers,()=> 'observer')].sort();
        const other=root.cloneNode(true);other.id='other-scene';root.after(other);
        window.regenExplorer.mount(root);if(other.rgxExplorer)throw Error('Mounted a second root');
        root.rgxExplorer.open();root.rgxExplorer.close();await next();const closed=sample();
        root.rgxExplorer.unmount();await next();const unmounted=[...sample(),...allObservers];
        root.dataset.rgxAddress='host';window.regenExplorer.mount(root);root.rgxExplorer.open();root.querySelector('.rgx-frame').remove();await next();
        return [closed,unmounted,[...sample(),...allObservers]];
      });assert.deepEqual(result,[['hashchange'],[],[]]);
      const file=resolve(paths[2],'../../qualification/index.html');
      await page.goto(pathToFileURL(file).href);
      const tracked=await page.evaluate(async html=>{
        const old=document.querySelector('[data-rgd]'),fresh=new DOMParser().parseFromString(html,'text/html').querySelector('[data-rgd]');
        window.RegenDiagram.unmount(old);old.replaceWith(fresh);
        const signals=[],docAdd=document.addEventListener,elementAdd=HTMLElement.prototype.addEventListener;
        document.addEventListener=function(type,fn,opts){
          if(type==='pointerdown')signals.push(['about',opts?.signal]);
          return docAdd.call(this,type,fn,opts);
        };
        HTMLElement.prototype.addEventListener=function(type,fn,opts){
          if(this.matches('.rgv-separator'))signals.push([type,opts?.signal]);
          return elementAdd.call(this,type,fn,opts);
        };
        try{window.RegenDiagram.mount(fresh);}finally{delete document.addEventListener;delete HTMLElement.prototype.addEventListener;}
        const active=signals.every(([,s])=>s && !s.aborted);
        fresh.querySelector('.rgd-frame').remove();await Promise.resolve();
        return [active,signals.some(([t])=>t==='about'),signals.some(([t])=>t==='keydown'),signals.every(([,s])=>s.aborted)];
      },readFileSync(file,'utf8'));
      assert.deepEqual(tracked,[true,true,true,true]);
    });
  });
  await t.test('a large member window redraws only its facing pages',async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:900},reducedMotion:'reduce'}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[2])).href);
      await page.evaluate(()=>{
        const root=document.querySelector('[data-regen-showcase]'),record=root.querySelector('[data-rgx-scene]');
        root.rgxExplorer.unmount();const scene=JSON.parse(record.textContent);
        for(const file of scene.layers.slice(0,2)){
          const leaf=file.cells.find(c=>c.id===file.id+'/3');
          for(let i=0;i<4096;i++)file.cells.push({...leaf,id:file.id+'/extra'+i,label:'Entry '+i});
        }
        record.textContent=JSON.stringify(scene);window.regenExplorer.mount(root);root.rgxExplorer.open();
        root.querySelector('.fc-joint[data-step=format]').click();
      });
      const stage=page.locator('.rgx-stage').filter({visible:true}).first();
      const result=await stage.evaluate(async s=>{
        const pages=[...s.querySelectorAll('.fc-panel:not(.fc-wing)')],wings=[...s.querySelectorAll('.fc-wing')].map(p=>p.firstChild);
        const spine=s.querySelector('.fc-spine'),old=pages.map(p=>p.querySelector('.fc-grid')),r=pages[0].querySelector('input'),start=old[1].firstChild.textContent;
        let draws=0;const watch=new MutationObserver(rows=>{for(const row of rows)for(const n of row.removedNodes)if(n.matches?.('.fc-grid'))draws++});
        watch.observe(pages[0],{childList:true});for(let i=0;i<20;i++){r.value=i%3;r.oninput()}
        await new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)));watch.disconnect();
        const tickBox=pages[0].querySelector('.fc-ticks');return {draws,wings:spine.isConnected&&wings.every(n=>n.isConnected),pages:old.every(n=>!n.isConnected),paired:start!==pages[1].querySelector('.fc-grid').firstChild.textContent,
          capped:tickBox.childElementCount<=tickBox.clientWidth/2,total:pages[0].querySelector('input').max,range:pages[0].querySelector('input').getAttribute('aria-valuetext')};
      });
      assert.deepEqual([result.draws,result.wings,result.pages,result.paired,result.capped],[1,true,true,true,true]);assert(Number(result.total)>4000);
      const held=await stage.evaluate(async s=>{
        const key=k=>s.dispatchEvent(new KeyboardEvent('keydown',{key:k,bubbles:true}));key('ArrowRight');
        const id=()=>document.getElementById(s.getAttribute('aria-activedescendant')).dataset.id,was=id();
        const move=async delta=>{const r=s.querySelector('.fc-index input');r.value=Number(r.value)+delta;r.oninput();await new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)))};
        await move(1);const same=was===id();await move(-1);return same;
      });assert(held,'A cursor still in the window stays on its member');
      assert.match(result.range,/units|No link/);
      await stage.evaluate(s=>s.dispatchEvent(new KeyboardEvent('keydown',{key:']',altKey:true,ctrlKey:true,bubbles:true})));await page.waitForFunction(value=>document.querySelector('.rgx-stage .fc-index input').getAttribute('aria-valuetext')!==value,result.range);
      await stage.press(',');await page.waitForFunction(value=>document.querySelector('.rgx-stage .fc-index input').getAttribute('aria-valuetext')===value,result.range);
    });
  });
  if(!gecko)for(const width of [390,1440])await t.test(`${width}px metric evidence follows the focused row`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:844},hasTouch:width===390,reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);
      const root=page.locator('[data-regen-showcase]').first();
      await root.getByRole('button',{name:'Explore',exact:true}).press('Enter');
      const details=root.locator('[data-rgx-details]');
      if(!await details.isVisible())await root.locator('.rgx-more').click();
      await details.press('Enter');
      if(await root.locator('.rgx-more[aria-expanded=true]').count())await page.keyboard.press('Escape');
      const pane=root.locator('.rgx-detail');
      await pane.locator('[data-rgx-step=convert]').press('Enter');
      const rows=pane.locator('button.rgx-evidence'),tip=root.getByRole('tooltip');
      assert.equal(await pane.locator('.rgx-evidence[tabindex="0"]').count(),1);
      const key=root.locator('.rgx-frame .rgx-metric-key');
      const height=await root.locator('.rgx-stage').evaluate(n=>n.clientHeight);
      await key.locator('summary').press('Enter');
      assert.match(await key.innerText(),/Host: Recomputed from bytes/);
      assert.equal(await root.locator('.rgx-stage').evaluate(n=>n.clientHeight),height);
      await page.keyboard.press('Escape');
      assert(!await key.evaluate(n=>n.open));
      const producer=rows.filter({has:page.locator('[data-rgx-sign=producer]')}).first();
      const size=await producer.evaluate(b=>{
        const style=getComputedStyle(b);
        return [style.paddingInlineStart,style.paddingInlineEnd,style.minHeight];
      });
      assert.deepEqual(size,['0px','0px',width===390?'44px':'32px']);
      if(width===390)await producer.tap();else await producer.hover();
      assert.match(await tip.innerText(),/Producer only: .*not rechecked/);
      assert(await tip.evaluate(n=>{
        const r=n.getBoundingClientRect();
        return r.left>=0&&r.right<=innerWidth&&r.top>=0&&r.bottom<=innerHeight&&n.scrollWidth<=n.clientWidth&&
          n.contains(document.elementFromPoint(r.left+4,r.top+4));
      }));
      await page.keyboard.press('Escape');
      assert.equal(await tip.count(),0);
      assert.equal(await root.locator('dialog[open]').count(),1);
      await rows.first().focus();
      await page.keyboard.press('ArrowDown');
      assert(await rows.nth(1).evaluate(n=>n===document.activeElement&&n.tabIndex===0));
      assert.equal(await rows.first().getAttribute('tabindex'),'-1');
      assert.deepEqual(await tip.locator('svg').evaluateAll(ns=>ns.map(n=>n.dataset.rgxSign)),
        await rows.nth(1).locator('svg').evaluateAll(ns=>ns.map(n=>n.dataset.rgxSign)));
      await tip.locator('b').first().click();
      assert(await tip.evaluate(n=>n.contains(document.activeElement)&&n.tabIndex===-1));
      await page.keyboard.press('Escape');
      assert.equal(await tip.count(),0);
      assert(await rows.nth(1).evaluate(n=>n===document.activeElement));
      // Leave the bottom of Details below the viewport. Only the pane may move.
      const y=await pane.evaluate(n=>{
        window.scrollBy({top:n.getBoundingClientRect().bottom-innerHeight-60,behavior:'instant'});
        return scrollY;
      });
      assert(await pane.evaluate(n=>n.getBoundingClientRect().bottom>innerHeight));
      for(const [key,row] of [['End',rows.last()],['Home',rows.first()]]){
        await page.keyboard.press(key);
        assert.equal(await page.evaluate(()=>scrollY),y);
        assert(await row.evaluate(b=>{
          const box=b.closest('.rgx-panel').getBoundingClientRect(),r=b.getBoundingClientRect();
          return b===document.activeElement&&r.top>=box.top-1&&r.bottom<=Math.min(box.bottom,innerHeight)+1;
        }));
      }
      await page.keyboard.press('Escape');
      await root.locator('[data-rgx-tab=difference]').click();
      await root.locator('.rgx-measure').first().click();
      assert.equal(await rows.count(),1);
      assert.equal(await root.locator('.rgx-frame .rgx-metric-key:visible').count(),1);
    });
  });
  if(!gecko)await t.test('metric evidence takes Escape before full screen and releases it afterwards',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);
      await page.evaluate(()=>Object.defineProperty(document,'fullscreenEnabled',{value:false}));
      const root=page.locator('[data-regen-showcase]').first();
      await root.locator('[data-rgx-entry]').press('Enter');
      await root.locator('.rgx-bar .rg-full-control').press('Enter');
      const frame=root.locator('[data-rg-full=layer]');
      await frame.waitFor();
      await frame.locator('[data-rgx-toggle=measures]').press('Enter');
      const key=frame.locator('.rgx-frame .rgx-metric-key');
      await key.locator('summary').press('Enter');
      assert(await key.evaluate(n=>n.open));
      await page.keyboard.press('Escape');
      assert(!await key.evaluate(n=>n.open));
      await frame.locator('.rgx-strip button.rgx-evidence').first().focus();
      assert.equal(await frame.getByRole('tooltip').count(),1);
      await page.keyboard.press('Escape');
      assert.equal(await frame.getByRole('tooltip').count(),0);
      assert(await frame.isVisible());
      await page.keyboard.press('Escape');
      await frame.waitFor({state:'detached'});
      assert(await root.locator('dialog[open]').isVisible());
    });
  });
  if(!gecko)await t.test('metric evidence stays readable without script and on paper',async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:844},javaScriptEnabled:false}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);
      const root=page.locator('[data-regen-showcase]').first(),tables=root.locator('[data-rgx-tables]');
      assert(!await root.locator('[data-rgx-entry]').isVisible());
      await tables.locator('.rgx-metric-key summary').click();
      assert.match(await tables.locator('.rgx-metric-key').innerText(),/Producer only: .*not rechecked/);
      await tables.locator('summary').filter({hasText:'Metrics of Convert'}).click();
      const metric=tables.locator('.rgx-metrics:visible');
      assert(await metric.evaluate(n=>n.scrollWidth<=n.clientWidth));
      const first=metric.locator('.rgx-evidence').first();
      assert.equal(await first.locator('svg:visible').count(),3);
      await page.emulateMedia({media:'print'});
      assert.equal(await first.locator('svg:visible').count(),0);
      assert.equal(await first.innerText(),'Observation, Input, Producer only');
      assert(await tables.locator('.rgx-metrics').last().isVisible());
    });
  });
  for(const width of [390,1440])await t.test(`${width}px landing chain links and detail scrolling`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2],'../../../index.html')).href);
      const root=page.locator('[data-regen-showcase]').first(),entry=root.locator('[data-rgx-entry]');
      assert.equal(await entry.evaluate(n=>n.textContent),'Explore');
      await entry.scrollIntoViewIfNeeded();await entry.click();
      const stage=root.locator('.rgx-stage'),key=k=>page.keyboard.press(k);
      const selected=()=>stage.evaluate(s=>[s.querySelector('[data-current]')?.dataset.id,
        document.getElementById(s.getAttribute('aria-activedescendant'))?.dataset.id,document.activeElement===s]);
      // The landing report writes the same service name in two places.
      const [source,...targets]=await root.evaluate(r=>{
        const {steps,layers}=r.rgxExplorer.scene,links=steps.find(s=>s.id==='render').links;
        const id=layers.find(l=>l.id==='field-trace').cells.find(c=>c.address==='/service'&&c.kind==='string').id;
        r.rgxExplorer.open(`element:${id}`);
        return [id,...links.filter(l=>l.from===id&&l.to).map(l=>l.to)];
      });
      assert.equal(targets.length,2);
      const options=stage.locator('.fc-options:not([hidden]) button');
      await stage.press('ArrowRight');assert.equal(await stage.evaluate(s=>s.querySelectorAll('.fc-options:not([hidden]) button').length),3);
      assert(await options.first().evaluate(b=>b===document.activeElement));
      assert(await options.first().evaluate(b=>!b.dispatchEvent(new WheelEvent('wheel',{deltaY:-90,bubbles:true,cancelable:true}))));
      await key('Escape');assert.deepEqual(await selected(),[source,source,true]);
      await key('ArrowRight');await key('ArrowDown');await key('Enter');
      assert.deepEqual(await selected(),[targets[1],targets[1],true]);
      await key('ArrowRight');assert.deepEqual(await selected(),[targets[1],targets[1],true]);
      assert.equal(await stage.locator('.fc-travel[data-follow="1"]').count(),0);
      await stage.locator('.fc-travel[data-follow="-1"]').click();
      assert.deepEqual(await selected(),[source,source,true]);
      const forward=stage.locator('.fc-travel[data-follow="1"]');
      assert.match(await forward.getAttribute('aria-label'),/2 listed links/);
      await forward.click();await options.first().click();
      assert.deepEqual(await selected(),[targets[0],targets[0],true]);
      await key('ArrowLeft');assert.deepEqual(await selected(),[source,source,true]);
      const face=stage.locator('.fc-facing').filter({visible:true}).first();
      if(await face.count()){
        await face.focus();
        assert(await root.locator('.rgx-tip').evaluate(t=>t.checkVisibility()&&t.textContent.trim().length>0));
        const id=await face.getAttribute('data-id');await face.click();assert.deepEqual(await selected(),[id,id,true]);
      }
      const wheel=async(pane,delta)=>{
        const {x,y,width,height}=await pane.boundingBox();
        await page.mouse.move(x+width/2,y+height/2);await page.mouse.wheel(0,delta);await scrollSettled(page);
      };
      for(const tab of ['account','trace','difference','rules']){
        await root.locator(`[data-rgx-tab=${tab}]`).click();
        const board=root.locator('.rgx-board-scroll');await board.scrollIntoViewIfNeeded();
        const top=await page.evaluate(()=>scrollY);
        assert(await board.evaluate(b=>!b.dispatchEvent(new WheelEvent('wheel',{deltaY:-250,bubbles:true,cancelable:true}))));
        await wheel(board,-250);assert.equal(await page.evaluate(()=>scrollY),top);
        await wheel(board,5000);
        if(tab==='difference'||tab==='rules')assert(await board.evaluate(b=>b.scrollTop>0),`${tab} should scroll`);
        await wheel(board,250);assert.equal(await page.evaluate(()=>scrollY),top);
      }
      await root.locator('[data-rgx-tab=space]').click();await stage.press('Home');
      const details=root.locator('[data-rgx-details]');
      if(!await details.evaluate(b=>b.checkVisibility()))await root.locator('.rgx-more').click();
      await details.click();
      const pane=root.locator('.rgx-detail');await pane.scrollIntoViewIfNeeded();
      const article=await page.evaluate(()=>scrollY);
      await wheel(pane,5000);assert(await pane.evaluate(b=>b.scrollTop>0));
      await wheel(pane,180);assert.equal(await page.evaluate(()=>scrollY),article);
      await root.locator('[data-rgx-close]').click();
      assert(await entry.evaluate(b=>document.activeElement===b));
      const y=await page.evaluate(()=>scrollY);
      await page.mouse.wheel(0,160);await until(()=>page.evaluate(y=>scrollY>y,y),'Closing releases the wheel');
    });
  });
  for(const width of [390,1440])await t.test(`${width}px following a value`,async flow=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},hasTouch:width===390,reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);const first=s=>page.locator(s).filter({visible:true}).first();await first('[data-rgx-entry]').press('Enter');const stage=first('.rgx-stage'),key=k=>stage.press(k),pose=()=>stage.getAttribute('data-pose');
      const ax=async()=>{await stage.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));let tree;
        const expected=await stage.evaluate(e=>[...e.querySelectorAll('.fc-panel:not(.fc-wing) button:not(:disabled)')].map(b=>b.getAttribute('aria-label')));
        if(gecko)tree=(await page.chainAccessibility(expected)).map(n=>n[1]);else{const cdp=await page.context().newCDPSession(page);try{const {nodes}=await cdp.send('Accessibility.getFullAXTree'),byId=new Map(nodes.map(n=>[n.nodeId,n])),front=nodes.find(n=>n.role?.value==='application'&&n.name?.value==='Chain overview');tree=[];const visit=n=>{if(n){tree.push(n.name?.value);for(const id of n.childIds||[])visit(byId.get(id))}};visit(front)}finally{await cdp.detach()}}
        assert(expected.length);for(const n of expected)assert(tree.includes(n),`Front entry missing from accessibility tree: ${n}`);const wings=await stage.evaluate(e=>[...e.querySelectorAll('.fc-wing')].map(p=>p.getAttribute('aria-label')));for(const wing of wings)assert(!tree.includes(wing),`Folded panel exposed: ${wing}`);return tree};
      const root=first('[data-regen-showcase]'),evidence=async()=>{
        // The selection row can resize the board. Measure after its resize observer refits the page.
        await stage.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
        assert.deepEqual(await root.evaluate(questionEvidence,'space'),[]);
      };
      const pressMark=async selector=>{
        const point=await stage.evaluate((s,selector)=>{
          s.scrollIntoView({block:'center',behavior:'instant'});const b=s.getBoundingClientRect(),n=selector?s.querySelector(selector):s;
          if(!n)return null;
          const positions=[];
          if(n instanceof SVGPathElement){for(const path of s.querySelectorAll(selector))for(let i=1;i<20;i++){const p=path.getPointAtLength(path.getTotalLength()*i/20).matrixTransform(path.getScreenCTM());positions.push([p.x,p.y])}}
          else{const r=n.getBoundingClientRect();for(const f of [.5,.1,.9,.02])positions.push([r.x+r.width*f,r.y+r.height*f])}
          return positions.find(([x,y])=>{const hit=document.elementFromPoint(Math.round(x),Math.round(y));return x>=b.left&&x<b.right&&y>=b.top&&y<b.bottom&&(selector?hit?.closest(selector):hit===s)});
        },selector);assert(point,`No hit point for ${selector||'canvas'}`);
        await page.mouse.move(1,1);await until(async()=>await stage.getAttribute('data-rg-engaged')===null,'Pointer leave did not release the stage');
        await page.mouse.move(...point);await page.mouse.down();await page.mouse.up();
        await until(async()=>await stage.getAttribute('data-rg-engaged')!==null,`Released after pressing ${selector||'canvas'}`);
        assert(await stage.evaluate(s=>!s.dispatchEvent(new WheelEvent('wheel',{deltaY:1,bubbles:true,cancelable:true}))));
      };
      // Keep one live selection across the transitions, but time each interaction separately.
      const host=first('.rgx-dialog');
      await flow.test('pointer selection and compact layout', {timeout:45000}, async()=>{
        await pressMark(null);await pressMark('.fc-cover');await pressMark('.fc-tile');await key('Home');await pressMark('.fc-joint');await pressMark('.fc-ink path');
        await key('Home');await key('ArrowRight');assert.equal(await stage.evaluate(s=>document.getElementById(s.getAttribute('aria-activedescendant')).dataset.step),'format');
        await key('ArrowRight');assert.equal(await stage.evaluate(s=>document.getElementById(s.getAttribute('aria-activedescendant')).closest('.fc-panel').dataset.panel),'formatted');
        await first('[data-rgx-tab=space]').evaluate(b=>b.focus());assert.equal(await first('.rgx-tip').evaluate(n=>n.textContent),await first('[data-rgx-tab=space]').getAttribute('title'));
        await host.evaluate(n=>n.style.setProperty('height','406px','important'));
        await stage.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
        assert.equal(await host.evaluate(e=>Math.round(e.getBoundingClientRect().height)),406);await evidence();
        if(width===1440){for(let i=0;i<3;i++){await key('Enter');await evidence()}for(let i=0;i<10;i++)await key('ArrowDown');await key('Enter');await evidence()}
        await host.evaluate(n=>n.style.removeProperty('height'));await key('Home');
      });
      for(const expanded of [false,true])await flow.test(expanded?'full screen':'inline', {timeout:45000}, async()=>{
        if(expanded){await first('.rg-full-control').press('Enter');await page.waitForFunction(()=>{const b=document.querySelector('[data-rg-full]')?.getBoundingClientRect();return b&&Math.abs(b.width-innerWidth)<2&&Math.abs(b.height-innerHeight)<2})}
        await key('Home');await ax();await evidence();await first('.fc-joint[data-step=format]').press('Enter');assert.equal(await pose(),'spread');await ax();await evidence();
        await key('Home');await key('Enter');await key('Enter');await key('Enter');assert.match(await first('.rgx-live').evaluate(n=>n.textContent),/Original JSON, document, root/);
        if(width===1440)assert.equal(await stage.evaluate(n=>n.querySelectorAll('.fc-panel:not(.fc-wing) .fc-tile').length),12);
        if(!expanded){
          const snapshot=()=>stage.evaluate(s=>({file:s.querySelector('.fc-panel:not(.fc-wing)').dataset.panel,path:s.closest('.rgx-frame').querySelector('.rgx-overview-answer').textContent,window:s.querySelector('.fc-index input')?.value,cell:s.closest('[data-regen-showcase]').rgxExplorer.state.selection.cell?.id}));
          await key(']');await stage.evaluate(()=>new Promise(requestAnimationFrame));await key('ArrowRight');const initial=await snapshot();
          const settle=()=>stage.evaluate(()=>new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok))));
          await first('.rg-full-control').press('Enter');await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'));await settle();assert.equal((await snapshot()).cell,initial.cell);
          await first('.rg-full-control').press('Enter');await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));await settle();assert.deepEqual(await snapshot(),initial);
          await host.evaluate(e=>e.style.setProperty('height','290px','important'));await settle();assert.equal(await pose(),'strip');
          await host.evaluate(e=>e.style.removeProperty('height'));await settle();assert.deepEqual(await snapshot(),initial);
          await first('[data-rgx-tab=account]').press('Enter');await first('[data-rgx-tab=space]').press('Enter');await settle();assert.deepEqual(await snapshot(),initial);
          await first('[data-rgx-close]').press('Enter');await first('[data-rgx-entry]').press('Enter');await settle();assert.deepEqual(await snapshot(),initial);
          await page.evaluate(()=>{dispatchEvent(new Event('beforeprint'));dispatchEvent(new Event('afterprint'))});await settle();assert.deepEqual(await snapshot(),initial);
          await key('Home');await key('Enter');await key('Enter');await key('Enter');
        }
        const visit=async id=>{for(let i=0;i<16;i++){const current=await stage.evaluate(n=>document.getElementById(n.getAttribute('aria-activedescendant'))?.dataset.id);if(current===id)return;const rank=s=>Number(s.split('/').pop());await key(rank(current)<rank(id)?'ArrowDown':'ArrowUp')}assert.fail(`Keyboard did not reach ${id}`)};
        await visit('input/11');await key('Enter');await ax();await key('Backspace');await visit('input/9');
        assert.equal(await first('.fc-tile[data-current] small').evaluate(n=>n.checkVisibility({visibilityProperty:true})&&n.textContent),'"platform-team"');
        assert.deepEqual(await stage.evaluate(e=>[...e.querySelectorAll('.fc-facing')].map(n=>[n.dataset.id,n.querySelector('strong').textContent]).sort()),['formatted/9','rebuilt/9','toml/9'].map(id=>[id,'owner']));await evidence();
        const point=()=>stage.evaluate(e=>{const r=e.querySelector('.fc-tile[data-current]').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]});let anchor=await point();
        for(const l of ['formatted','toml','rebuilt']){await key('Shift+ArrowRight');assert.equal(await root.evaluate(e=>e.rgxExplorer.state.selection.cell.id),l+'/9');const p=await point();assert(Math.hypot(p[0]-anchor[0],p[1]-anchor[1])<4,`Held centre: ${anchor} → ${p}`);anchor=p}
        await key('Shift+ArrowRight');assert.match(await first('.rgx-live').evaluate(e=>e.textContent),/Omitted at|Omitted, at/);const end=await point();assert(Math.hypot(end[0]-anchor[0],end[1]-anchor[1])<4);
        await evidence();
        await page.evaluate(()=>window.dispatchEvent(new Event('beforeprint')));assert(await page.locator('.fc-print .fc-sequence').count());
        // Printing leaves native full screen asynchronously. Until then Escape belongs to the frame.
        await page.waitForFunction(()=>!document.fullscreenElement&&!document.querySelector('[data-rg-full]'));
        await page.evaluate(()=>dispatchEvent(new Event('afterprint')));assert(await first('.fc-end-plate').count());
        assert.equal(await first('[data-follow="1"]').count(),0);assert.equal(await first('.fc-end-plate strong').evaluate(n=>n.textContent),'Omitted at Render, No template expression reads this value.');await key('Shift+ArrowLeft');assert.equal(await root.evaluate(e=>e.rgxExplorer.state.selection.cell.id),'toml/9');
        assert.match(await first('.rgx-live').evaluate(e=>e.textContent),/Carried on to Rebuilt JSON, at Reconstruct/);
      });
    });
  });
  await t.test('a text-only exploration first measures its pane when revealed', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:900}}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[5])).href);
      const reading = page.locator('[data-rge-ready] .rge-reading');
      assert.ok(await reading.evaluate(el=>!el.closest('details').open && !el.style.getPropertyValue('--rge-reading-height')));
      await reading.evaluate(el=>{el.style.transform='scale(.5)';});
      await page.locator('main > details > summary').press('Enter');
      await page.waitForFunction(()=>parseFloat(document.querySelector('.rge-reading').style.getPropertyValue('--rge-reading-height'))>0);
      assert.ok(await reading.evaluate(el=>Math.abs(parseFloat(el.style.getPropertyValue('--rge-reading-height'))-el.scrollHeight)<=1),
        'The recorded height must match the content, not the scaled box.');
    });
  });
  await t.test('a hosted exploration restores its boundary to the reading pane', async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:900}}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[1])).href);
      const boundary=page.locator('.rge-boundary'), control=page.locator('.rge-scene-bar .rg-full-control');
      await boundary.evaluate(e=>{
        e.closest('.rge-exploration').querySelector('.rge-reading').prepend(e.closest('header'));
        const style=document.createElement('style'); style.textContent='header > .rge-boundary {display:none}'; document.head.append(style);
      });
      await boundary.evaluate(rememberBoundary);
      for(const action of ['button','Escape','refusal']){
        assert.equal(await boundary.evaluate(e=>e.checkVisibility()),false);
        if(action==='Escape') await boundary.evaluate(e=>{e.hidden=true;});
        if(action==='refusal') await control.evaluate(e=>{
          e.closest('.rge-exploration').requestFullscreen=async()=>{throw new TypeError('Fullscreen refused');};
        });
        await control.press('Enter');
        await page.waitForFunction(()=>document.querySelector('[data-rg-full] > .rge-boundary')?.checkVisibility());
        if(action==='refusal') assert.equal(await boundary.evaluate(e=>e.parentNode.dataset.rgFull),'layer');
        await control.press(action==='Escape'?'Escape':'Enter');
        await page.waitForFunction(()=>!document.querySelector('[data-rg-full]') && window.boundaryRestored());
      }
    });
  });
  await t.test('leaving a pending native request never strands the browser', async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900}}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[0])).href);
      const control=page.locator('.rgd-location .rg-full-control');
      for(const action of ['press','Escape','print']){
        await control.evaluate(e=>{
          const frame=e.closest('figure');
          frame.requestFullscreen=async()=>{
            await Element.prototype.requestFullscreen.call(frame);
            window.granted=!!document.fullscreenElement;
            await new Promise(done=>{window.finishRequest=done});
          };
          window.granted=false;
        });
        await control.press('Enter');
        await page.waitForFunction(()=>window.granted);
        if(action==='print') await page.evaluate(()=>dispatchEvent(new Event('beforeprint')));
        else await control.press(action==='press'?'Enter':'Escape');
        await page.evaluate(()=>window.finishRequest());
        await page.waitForFunction(()=>window.granted && !document.fullscreenElement && !document.querySelector('[data-rg-full],.rg-full-page,.rg-full-slot,[popover]'));
        if(action==='print') await page.evaluate(()=>dispatchEvent(new Event('afterprint')));
        assert.equal(await control.getAttribute('aria-label'),'Enter full screen');
      }
      await rememberInert(page);
      await control.evaluate(e=>{
        e.closest('figure').requestFullscreen=()=>new Promise((_,reject)=>{
          window.refuseRequest=()=>reject(new TypeError('Fullscreen refused'));
        });
      });
      await control.press('Enter');
      await control.press('Enter');
      await page.evaluate(()=>window.refuseRequest());
      await released(page,control);
      assert.equal(await control.getAttribute('aria-label'),'Enter full screen');
    });
  });
  await t.test('a host can hide, unmount or remove a full-screen frame', async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900}}),async page=>{

      for(const action of ['hide','unmount','remove']){
        await page.goto(`${pathToFileURL(resolve(paths[0])).href}?${action}`);
        const control=page.locator('.rgd-location .rg-full-control');
        await page.evaluate(()=>{Object.defineProperty(document,'fullscreenEnabled',{value:false});window.inertBefore=[...document.querySelectorAll('[inert]')];});
        await control.press('Enter');
        await page.waitForFunction(()=>document.querySelector('[data-rg-full="layer"]'));
        await control.evaluate((e,action)=>{
          const frame=e.closest('figure'), book=e.closest('.rgd-book');
          if(action==='hide') book.style.display='none';
          if(action==='unmount') window.RegenDiagram.unmount(book);
          if(action==='remove') frame.remove();
        },action);
        await page.waitForFunction(()=>!document.querySelector('.rg-full-slot,.rg-full-page,[popover],[data-rg-full]'));
        assert.ok(await page.evaluate(()=>window.inertBefore.every(n=>n.inert) && [...document.querySelectorAll('[inert]')].every(n=>window.inertBefore.includes(n))));
      }
    });
  });
  await t.test('closing the explorer or its reader releases the screen', async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900}}),async page=>{

      for(const mode of ['native','layer']) for(const owner of ['explorer','reader']){
        await page.goto(`${pathToFileURL(resolve(paths[2])).href}?${mode}-${owner}`);
        const entry=page.locator('[data-rgx-entry]').first();
        await entry.evaluate(e=>{
          window.inertBefore=new Set(document.querySelectorAll('[inert]'));
          const opener=document.createElement('button'); opener.id='host-opener'; opener.textContent='Back to the article';
          e.closest('.regen-showcase').before(opener);
        });
        await entry.press('Enter');
        if(mode==='layer') await page.evaluate(()=>Object.defineProperty(document,'fullscreenEnabled',{value:false}) && true);
        await page.locator('.rgx-bar .rg-full-control').press('Enter');
        await page.waitForFunction(mode=>document.querySelector(`[data-rg-full="${mode}"]`),mode);
        await entry.evaluate((e,owner)=>{
          if(owner==='reader') e.closest('.regen-showcase').style.display='none';
          else {
            const root=e.closest('.regen-showcase');
            root.addEventListener('rgx-close',()=>document.getElementById('host-opener').focus({preventScroll:true}),{once:true});
            root.rgxExplorer.close();
          }
        },owner);
        await page.waitForFunction(()=>!document.fullscreenElement && !document.querySelector('.rgx-dialog[open],[data-rg-full],.rg-full-slot,.rg-full-page,[popover]'));
        if(owner==='explorer') assert.ok(await page.evaluate(()=>document.activeElement.id==='host-opener'));
        assert.ok(await page.evaluate(()=>[...window.inertBefore].every(n=>n.inert) && [...document.querySelectorAll('[inert]')].every(n=>window.inertBefore.has(n))));
      }
    });
  });
  for (const width of [1440,390]) await t.test(`${width}px canvas-alone book`, async () => {
    await withClosed(await browser.newPage({viewport:{width,height:900}}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[7])).href);
      // The host reserves enough height to show the complete drawing, even on a phone.
      await page.locator('.rgd-book').evaluate(e=>e.style.setProperty('--rgd-frame','32rem'));
      const workspace=page.locator('.rgv-workspace');
      await workspace.locator('[aria-label="Fit the whole drawing"][aria-disabled="true"]').waitFor();
      const control=workspace.locator('.rg-full-control');
      assert.ok(await control.evaluate(e=>e.checkVisibility() && !e.closest('.rgv-tools')));
      const capture=async state=>{
        if(process.env.REGEN_VIEWPORT_PICTURES) await page.screenshot({path:resolve(process.env.REGEN_VIEWPORT_PICTURES,`canvas-${width}-${state}.png`)});
      };
      await control.scrollIntoViewIfNeeded(); await capture('inline');
      const footer=()=>page.locator('footer').evaluate(e=>e.getBoundingClientRect().top+scrollY);
      const inline=await footer();
      // With neither fullscreen nor popovers, the containing book must still keep its footprint.
      await page.evaluate(()=>{Object.defineProperty(document,'fullscreenEnabled',{value:false});HTMLElement.prototype.showPopover=undefined;});
      await rememberInert(page);
      await control.press('Enter');
      await page.waitForFunction(()=>document.querySelector('[data-rg-full="layer"]'));
      assert.ok(await control.evaluate(e=>{
        const r=e.closest('[data-rg-full]').getBoundingClientRect();
        return !r.x && !r.y && r.width===innerWidth && r.height===innerHeight;
      }));
      assert.equal(await footer(),inline);
      await capture('fixed'); await control.press('Escape');
      await released(page,control);
      assert.ok(await workspace.evaluate(e=>e.querySelector('.rgv-tools').checkVisibility() && !document.querySelector('.rg-full-slot,.rg-full-dialog,.rg-full-page')));
      assert.equal(await footer(),inline);
    });
  });
  for (const width of [1440,390]) await t.test(`${width}px dialog keeps the open reader panel`, async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900}}),async page=>{

      await page.goto(pathToFileURL(resolve(paths[2])).href);
      await page.evaluate(()=>{
        Object.defineProperty(document,'fullscreenEnabled',{value:false});
        HTMLElement.prototype.showPopover=undefined;
      });
      const reader=page.locator('.rgs-reader').first(), control=reader.locator('.rg-full-control');
      const level=reader.locator('a.rgs-edge[data-rgs-into]').filter({visible:true}).first();
      await level.press('Enter');
      const panel=reader.locator('.rgs-over[open]');
      await panel.evaluate(e=>{
        // Keep this level scrollable at both viewport sizes.
        e.querySelector('.rgs-over-body').style.minHeight='1200px';
        e.scrollTop=48;
      });
      await rememberInert(page);
      await control.press('Enter');
      const split=await panel.evaluate(e=>({
        layer:!!e.closest('.rg-full-dialog'), top:e.scrollTop,
        viewport:e.parentElement.getBoundingClientRect().toJSON(), lineage:e.parentElement.querySelector('.rgs-flows').getBoundingClientRect().height,
        panel:e.getBoundingClientRect().toJSON()
      }));
      assert.ok(split.layer && split.top===48 && !split.lineage && split.panel.height>0 && split.panel.width>0 &&
        ['top','left','height','width'].every(key=>Math.abs(split.panel[key]-split.viewport[key])<=1),
        `The scrolled level must fill the drawing slot: ${JSON.stringify(split)}`);
      await panel.evaluate(e=>{e.scrollTop=96;});
      await control.press('Escape');
      await released(page,control);
      assert.equal(await panel.evaluate(e=>e.scrollTop),96);
    });
  });
  for (const width of [1440,390]) for (const [i,file] of paths.slice(0,5).entries()) await t.test(`${width}px ${selectors[i]}`, {timeout:65000}, async () => {
    await withClosed(await browser.newPage({viewport:{width,height:900}, hasTouch:width===390, reducedMotion:'reduce'}),async page=>{
    // A page action waits up to 15 s: on a machine under heavy load these large pages took longer than 4 s to
    // reach their load event (logs of thirty repeated runs); the subtest's own limit stays 65 s.
    page.setDefaultTimeout(15000);
      const errors=[]; page.on('pageerror',e=>errors.push(e.message));
      await page.goto(pathToFileURL(resolve(file)).href); await page.evaluate(()=>document.fonts.ready);
      const root=page.locator(selectors[i]).first();
      assert.ok(await root.count(),`${file} is missing ${selectors[i]}`);
      const slot=[width===390 ? '.rgd-frame' : '.rgd-book','.rge-scene .rgv-workspace','.rgs-viewport','.diagram','.diagram-scroll'][i];
      const beforeScript=i===1 ? '.rge-scene .rge-viewport' : i===0 && width===390 ? '.rgd-view>figure' : slot;
      // Block scripts, not scripting media queries: a truly scriptless figure is intentionally unbounded.
      const inert=await browser.newPage({viewport:{width,height:900}});
      try {
        await inert.goto(pathToFileURL(resolve(file)).href);
        await inert.setContent(readFileSync(file,'utf8').replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi,''));
        await inert.evaluate(()=>document.fonts.ready);
        assert.equal(await inert.locator('[data-rgd-mounted],[data-rge-ready],.rgs-scripted').count(),0);
        const a=await inert.locator(beforeScript).first().boundingBox(),b=await page.locator(slot).first().boundingBox();
        assert.ok(a && b && Math.abs(a.height-b.height)<=1 && Math.abs(a.width-b.width)<=1,`box changed on mount: ${JSON.stringify([a,b])}`);
      } finally {await inert.close();}
      if(i===0){
        assert.ok(await root.evaluate(root => {
          const book=root.matches('.rgd-book') ? root : root.querySelector('.rgd-book');
          const description=document.getElementById(book.getAttribute('aria-describedby'));
          const style=getComputedStyle(description), menu=book.querySelector('.rgd-view-menu');
          return description.textContent.trim() && style.display!=='none' && style.clipPath==='inset(50%)' &&
            style.position==='absolute' && !menu.querySelector('p') && !menu.textContent.includes(description.textContent);
        }), 'The book describes the figure to assistive technology without printing it above its frame or in the views menu.');
        // Run the retained DOM checks in the page's realm, including their shared helpers.
        const cases=readFileSync(new URL('./viewport.browser.mjs',import.meta.url),'utf8').replace(/^export (?=(async )?function )/gm,'');
        const opening=await page.evaluate(`${cases}\n(async()=>{const book=document.querySelector('.rgd-book');const opening=await openingViewReadable(book);await inspectorFloats(book);return opening;})()`);
        assert.ok(opening.fits,'Architecture should open whole at reading scale');
      } else if(i===2) {
        const guide = page.url();
        // Exercise both the narrow guide column and the full-width landing page.
        const band = await showcaseBandAndRows(page,width===390 ? guide : new URL('../../index.html',guide).href);
        assert.equal(band.wide,width===1440);
        t.diagnostic(`${width}px showcaseBandAndRows: ${JSON.stringify(band)}`);
        await showcaseLevelsInPlace(page,guide);
      }
      const drawing=['.rgd-svg','.rge-anchor','.rgs-svg','.diagram-track svg','.diagram-track svg'][i];
      const type=await root.locator(drawing).filter({visible:true}).first().evaluate((el,i)=>{
        const text=(selector)=>Math.min(...[...el.querySelectorAll(selector)].map(t=>parseFloat(getComputedStyle(t).fontSize)*Math.hypot(t.getScreenCTM().c,t.getScreenCTM().d)));
        return i===1 ? [parseFloat(getComputedStyle(el).fontSize),Infinity] : [text(['.rgd-name','','.rgs-chip text','text','a text:not(.value)'][i]),text(['.rgd-label,.rgd-technical','','.rgs-verb text','text','a text.value'][i])];
      },i);
      if(i===4) assert.ok(type.every(Number.isFinite),'Expected both step names and values in the report drawing');
      assert.ok(type[0]>=11.99 && type[1]>=10.99,`unreadable opening view: ${type}`);
      await root.evaluate(el=>{for(const where of ['beforebegin','afterend']) {const p=document.createElement('p');p.textContent='Surrounding article text.';el.insertAdjacentElement(where,p);}});
      const first=s=>root.locator(s).filter({visible:true}).first();
      const settled=()=>page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
      assert.deepEqual((await root.evaluate(geometry)).clipped,[],'opening: clipped toolbar control');
      if(width===390){
        await root.evaluate(el=>{el.nextElementSibling.style.marginBottom='100vh';});
        await pageGestures(page,first(['.rgv-viewport','.rgv-viewport','.rgs-flow','.diagram-track','.diagram-track'][i]));
        if(i===1) assert.ok(await first('.rgv-tools [aria-label="Fit view"]').evaluate(b=>b.disabled),'Fitted scene keeps its unavailable Fit button');
      }
      const act=async(label,selector,action)=>{
        const e=first(selector); await e.waitFor({timeout:3500});
        await e.evaluate(el=>el.closest('.rgx-dialog')?.scrollIntoView({block:'center',behavior:'instant'}));
        await e.scrollIntoViewIfNeeded(); await settled();
        const before=await root.evaluate(geometry); await action(e); await settled(); const after=await root.evaluate(geometry);
        assert.ok(after.boxes.every((box,i)=>box.every((v,j)=>Math.abs(v-before.boxes[i][j])<=.5)), `${label}: figure or surrounding text moved`);
        assert.deepEqual(after.scroll,before.scroll,`${label}: page scrolled`); assert.equal(after.wide,false,`${label}: horizontal page overflow`);
        assert.deepEqual(after.disabled,[],`${label}: disabled control shown`);
        if(width===390) assert.deepEqual(after.cut,[],`${label}: cut detail`);
        assert.deepEqual(after.clipped,[],`${label}: clipped toolbar control`);
        assert.ok(after.detail.every(px=>px>=48),`${label}: detail clipped or off screen (${after.detail})`);
        assert.deepEqual(after.collisions,[],`${label}: a panel intersects the drawing`); assert.deepEqual(errors,[]);
      };
      const click=s=>act(s,s,e=>e.click()), key=(s,k)=>act(k,s,e=>e.press(k)), hover=s=>act('hover',s,async e=>{
        await e.hover(); assert.equal(await e.evaluate(el=>el.closest('[title]')?.getAttribute('title') || el.querySelector('title')?.textContent || ''),'','Native tooltip over the drawing');
      });
      const change=async(s)=>act(s,s,async e=>{if(await e.evaluate(n=>n.tagName==='SELECT')) await e.selectOption({index:1});else await e.click();});
      const capture=async (state,subject=root)=>{
        if (!process.env.REGEN_VIEWPORT_PICTURES) return;
        const position=await page.evaluate(()=>[scrollX,scrollY]);
        try {
          if(subject) await subject.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'})); await settled();
          await page.screenshot({path:resolve(process.env.REGEN_VIEWPORT_PICTURES,`${gecko?'firefox':'chromium'}-${await page.evaluate(()=>innerWidth)}-${state}.png`)});
        } finally {await page.evaluate(([left,top])=>scrollTo({left,top,behavior:'instant'}),position); await settled();}
      };
      const fullScreen=async (name,track,selection,inside)=>{
        const control=first('.rg-full-control');
        await control.scrollIntoViewIfNeeded(); await settled();
        const layout=()=>root.evaluate(el=>{
          const place=el.matches('[data-rg-full]') ? el.previousElementSibling : el;
          return {boxes:[place.previousElementSibling,place,el.nextElementSibling].map(n=>{
            if(!n) return null; const r=n.getBoundingClientRect(); return [r.x+scrollX,r.y+scrollY,r.width,r.height];
          }),scroll:[scrollX,scrollY]};
        });
        const before=await layout(), size=await first(track).boundingBox(), picked=await selection();
        assert.ok(picked);
        await rememberInert(page);
        await capture(`${name}-inline`,null);
        for (const mode of width===390 && i!==1 ? ['layer'] : ['native','layer']) {
          if(mode==='layer') await page.evaluate(()=>Object.defineProperty(document,'fullscreenEnabled',{configurable:true,value:false}) && true);
          await control.press('Enter');
          await page.waitForFunction(()=>document.querySelector('[data-rg-full="layer"],[data-rg-full="native"]'));
          await settled();
          assert.equal(await control.evaluate(e=>e.closest('[data-rg-full]').dataset.rgFull),mode);
          const expanded=await first(track).boundingBox();
          const screen=await control.evaluate(e=>{
            const r=e.closest('[data-rg-full]').getBoundingClientRect();
            return [r.x,r.y,r.width,r.height,innerWidth,innerHeight];
          });
          assert.deepEqual(screen.slice(0,4),[0,0,...screen.slice(4)],`${name}: uncovered viewport`);
          assert.ok(expanded.width>0 && expanded.height>0 && expanded.width<=screen[4] && expanded.height<=screen[5]);
          if(mode==='layer') assert.ok(expanded.height>size.height || expanded.width>size.width,`${name}: drawing did not refit`);
          assert.equal(await selection(),picked);
          if(mode==='layer') assert.deepEqual(await layout(),before,`${name}: article moved`);
          if(inside) await inside();
          await capture(`${name}-full-${mode}`,null);
          if(mode==='native')await page.evaluate(()=>document.exitFullscreen());else await control.press(track==='.rgx-stage' || i===0 || i===1 ? 'Enter':'Escape');
          await released(page,control); await settled();
          assert.deepEqual(await layout(),before); assert.equal(await selection(),picked);
          if(i===1) assert.ok(await page.evaluate(()=>window.boundaryRestored()),'Boundary moved on exit');
          await page.evaluate(()=>{delete document.fullscreenEnabled;});
          t.diagnostic(`${width}px ${name}: ${mode}; drawing ${size.width}×${size.height} → ${expanded.width}×${expanded.height}`);
        }
        const top=await page.evaluate(()=>{scrollTo({top:0,behavior:'instant'});return scrollY;});
        await page.mouse.move(2,2); await page.mouse.wheel(0,120);
        await page.waitForFunction(y=>scrollY>y,top);
        await page.evaluate(([left,top])=>scrollTo({left,top,behavior:'instant'}),before.scroll); await settled();
      };
      const gestures=async(selector,readCamera,explorer=false)=>{
        for(const gesture of ['pan','pinch']) await act(`engaged touch ${gesture}`,selector,async e=>{
          const session=await page.context().newCDPSession(page),r=await e.boundingBox(),x=r.x+r.width/2,y=r.y+r.height/2;
          const touch=(type,points)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:points.map(([dx,dy],id)=>({id,x:x+dx,y:y+dy}))});
          await page.mouse.move(r.x+6,r.y+6);await page.mouse.down({button:'middle'});await page.mouse.up({button:'middle'});
          const before=await e.evaluate(readCamera);
          try {
            if(gesture==='pan') {await touch('touchStart',[[0,0]]);await touch('touchMove',[explorer?[0,-92]:[0,before[0]>32?30:-30]]);}
            else {await touch('touchStart',[[-25,0],[25,0]]);await touch('touchMove',[[-38,0],[38,0]]);}
            await touch('touchEnd',[]);
            const axis=gesture==='pan'?0:1,expected=explorer?(axis?before[1]+1:'solo'):(axis?before[1]*76/50:before[0]+(before[0]>32?-30:30));
            await until(async()=>{const value=(await e.evaluate(readCamera))[axis];return explorer?value===expected:Math.abs(value-expected)<=(axis?.015:1)},`Touch ${gesture}: expected ${expected} from ${before}`);
          } finally {await session.detach();}
        });
      };
      if(i===0){
        const node='a.rgd-node',host='.rgv-viewport',more='.rgd-more > summary';
        await capture('opening');
        // Before engagement the same wheel is a page gesture, not a camera command.
        await root.evaluate(el=>{el.nextElementSibling.style.marginBottom='100vh';});
        await first(host).hover(); const top=await page.evaluate(()=>scrollY);
        await page.mouse.wheel(0,120); await page.waitForFunction(y=>scrollY>y,top,{timeout:2000});
        assert.equal(await first(host).getAttribute('data-rgv-zoomed'),'false');
        await hover(node);
        if(width===390){
          // Select the same node with opposite ends of the figure nearest the screen edge.
          const positions=[];
          for(const offset of [260,-40]){
            await first(node).evaluate((el,y)=>{
              el.focus({preventScroll:true});
              scrollBy({top:el.closest('figure').getBoundingClientRect().top-y,behavior:'instant'});
            },offset);
            await settled(); positions.push(await page.evaluate(()=>scrollY));
            await page.keyboard.down('Enter'); await page.keyboard.up('Enter'); await settled();
            // The detail lies over the drawing's bottom or top edge, across its width, and leaves the selected box in view.
            const pane=await first('.rgv-context-row').boundingBox(), track=await first(host).boundingBox(), chosen=await first(`${node}[data-selected]`).boundingBox();
            assert.ok(Math.abs(pane.width-track.width)<=1 && (pane.y>=chosen.y+chosen.height-1 || pane.y+pane.height<=chosen.y+1),'Phone detail must lie over an edge of the drawing beside the selected box');
            assert.equal(await page.evaluate(()=>scrollY),positions.at(-1),'Selection moved the page');
            await capture(offset>0?'detail-upper':'detail-lower',null);
            await page.keyboard.down('Escape'); await page.keyboard.up('Escape'); await settled();
          }
          assert.ok(Math.abs(positions[1]-positions[0])>100,'Expected distinct article positions');
        }
        await key(node,'Enter');
        const offered = first('.rgv-show-details'); if (await offered.count()) await offered.click();
        assert.ok(await first('.rgd-focus-cue').count());
        await capture('detail');
        await fullScreen('book',host,()=>first(`${node}[data-selected]`).getAttribute('data-node'));
        const inside=()=>first(`${node}[data-selected]`).evaluate(e=>{
          const r=e.getBoundingClientRect(),p=e.closest('.rgv-viewport').getBoundingClientRect();
          return r.left>=p.left-1 && r.top>=p.top-1 && r.right<=p.right+1 && r.bottom<=p.bottom+1;
        });
        if(width===390) {
          assert.ok(await inside(),'Selected component outside resized pane');
          await pageGestures(page,first('.rgd-focus-cue'),'detail');
        }
        await key(node,'ArrowDown');
        if(width===390) {
          assert.ok(await inside(),'Next component outside resized pane');
          await click('[aria-label="Zoom in"]');await click('[aria-label="Back to the opening view"]');
        }
        await key(node,'Escape'); assert.equal(await first('.rgd-focus-cue').count(),0);
        await act('Engaged wheel zoom',host,async e=>{await e.hover();await page.mouse.down({button:'middle'});await page.mouse.up({button:'middle'});await page.mouse.wheel(0,-180);});
        await click('[aria-label="Fit the whole drawing"]');
        if(!await first('[aria-label="Back to the opening view"]').evaluate(b=>b.disabled||b.getAttribute('aria-disabled')==='true')) await click('[aria-label="Back to the opening view"]');
        await click('[aria-label="Zoom in"]'); assert.equal(await first(host).getAttribute('data-rgv-zoomed'),'true','Explicit magnification engages the local camera'); await key(host,'ArrowDown'); await key('.rgv-minimap','ArrowRight');
        if(width===390) await gestures(host,v=>[v.scrollTop,v.regenViewport.scale()]);
        await act('drag',host,async e=>{const r=await e.boundingBox(),before=await e.evaluate(v=>{v.scrollTop=(v.scrollHeight-v.clientHeight)/2;return v.scrollTop});await page.mouse.move(r.x+8,r.y+40);await page.mouse.down();await page.mouse.move(r.x+8,r.y+12);await until(()=>e.evaluate((v,y)=>Math.abs(v.scrollTop-y-28)<=1,before),'Expected a 28 px pan');await page.mouse.up();});
        await click('[aria-label="Zoom out"]'); await key(host,'+'); await click('[aria-label="Fit the whole drawing"]'); assert.ok(await first('[aria-label="Fit the whole drawing"]').evaluate(b=>b.disabled||b.getAttribute('aria-disabled')==='true'));
        const position=()=>first(host).evaluate(e=>[e.regenViewport.scale(),e.scrollLeft,e.scrollTop]);
        const before=await position();
        await click(more); await key(more,'Escape');
        assert.deepEqual(await position(),before,'Closing More lost the unselected camera');
        await click(more); await key(host,'+'); const zoomed=(await position())[0]; await click(more);
        // Refitting the resized drawing can round the preserved physical zoom.
        const closed=(await position())[0];
        assert.ok(Math.abs(closed-zoomed)<=Math.abs(zoomed)*1e-9,`Closing More discarded the reader’s zoom: ${closed} instead of ${zoomed}`);
        await key(host,'0');
        await first('figure').evaluate(e=>e.scrollIntoView({block:'center',behavior:'instant'})); await settled();
        await click(node); await key(more,'Enter');
        assert.ok(await first('.rgd-more-body').evaluate(e=>e.contains(document.activeElement)));
        const sideBySide=await first(host).evaluate(e=>{
          const view=e.closest('figure'),pane=view.querySelector('.rgd-more-body').getBoundingClientRect(),
            box=view.getBoundingClientRect(),r=e.getBoundingClientRect();
          // The pane lies over the drawing's edge: the drawing keeps its box, and the part left uncovered is its track.
          const uncovered=innerWidth===390 ? pane.top-r.top : pane.left-r.left;
          return r.width>0 && r.left>=box.left && r.top>=box.top && r.bottom<=box.bottom && r.right<=box.right &&
            uncovered>=(innerWidth===390 ? Math.min(192,box.height*.35) : 240);
        });
        assert.ok(sideBySide,'The open pane must leave a drawing track inside the figure');
        const paneType=await first(host).evaluate(e=>{
          const r=e.getBoundingClientRect();
          return ['.rgd-name','.rgd-technical'].map(selector=>{
            const visible=[...e.querySelectorAll(selector)].filter(t=>{
              const b=t.getBoundingClientRect();
              return b.width && b.height && b.right>r.left && b.left<r.right && b.bottom>r.top && b.top<r.bottom && getComputedStyle(t).visibility==='visible';
            });
            return visible.length ? Math.min(...visible.map(t=>parseFloat(getComputedStyle(t).fontSize)*Math.hypot(t.getScreenCTM().c,t.getScreenCTM().d))) : 0;
          });
        });
        assert.ok(paneType[0]>=11.99 && paneType[1]>=10.99,`Unreadable text with More open: ${paneType}`);
        await capture('more'); await click('.rgv-options > summary');
        const labelCount=()=>first(host).evaluate(e=>{
          const r=e.getBoundingClientRect();
          return [...e.querySelectorAll('.rgd-technical,.rgd-prose')].filter(t=>{
            const b=t.getBoundingClientRect();
            return b.width>0 && b.height>0 && b.right>r.left && b.left<r.right && b.bottom>r.top && b.top<r.bottom && getComputedStyle(t).visibility==='visible';
          }).length;
        });
        assert.ok(await labelCount()>0,'Expected a readable label in the visible drawing');
        await change('[data-rgv-option="labels"]'); assert.equal(await labelCount(),0,'Compact labels did not change the open drawing');
        for(const name of ['relations','framing','inspector','minimap']){const s=`[data-rgv-option="${name}"]`;if(await first(s).count())await change(s);}
        await key('.rgv-options > summary','Escape'); assert.ok(await first(more).evaluate(e=>e===document.activeElement));
        const beforeSource=await position(); await click(more); await click('.rgd-source-records > summary');
        assert.equal(await first(host).count(),0); await capture('source'); await click('[data-rgd-action="return"]');
        assert.deepEqual(await position(),beforeSource,'Returning from source lost the camera');
        assert.ok(await first(more).evaluate(e=>e===document.activeElement));
        await key(node,'Shift+Enter'); await click('[data-rgd-action="return"]');
        await click('.rgd-view-picker > summary');await click('.rgd-index a:not([aria-current])');
        await page.goto(`${pathToFileURL(resolve(file)).href}?layers`);
        await page.evaluate(()=>document.fonts.ready);
        t.diagnostic(`${width}px book layers: ${JSON.stringify(await bookLayersInPlace(page,capture))}`);
        await page.goto(`${pathToFileURL(resolve(file)).href}?deep`);
        for(const id of ['renderer','layout']) await first(`a[data-node="${id}"]`).press('Shift+Enter');
        await fullScreen('book-layer-two',host,()=>first('.rgd-view').getAttribute('id'));
        assert.ok(await first(host).evaluate(e=>{
          window.RegenDiagram.unmount(e.closest('.rgd-book'));
          const before=e.regenViewport.scale();
          e.dispatchEvent(new KeyboardEvent('keydown',{key:'+',bubbles:true,cancelable:true}));
          return e.regenViewport.scale()===before;
        }),'A replaced book must not respond to camera commands');
      } else if(i===1){
        await first('.rge-boundary').evaluate(rememberBoundary);
        await fullScreen('exploration','.rgv-viewport',()=>root.getAttribute('data-rge-current'),async()=>{
          assert.ok(await first('.rge-boundary').evaluate(e=>{
            const box=e.getBoundingClientRect(), scene=e.closest('.rge-exploration').querySelector('.rge-scene').getBoundingClientRect();
            return e.textContent.trim() && box.height>0 && box.top>=0 && box.bottom<=scene.top+1 &&
              e.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2));
          }),'The boundary must remain readable above the scene');
          const records=first(':scope > details');
          await records.locator('summary').press('Enter');
          assert.ok(await records.evaluate(d=>{
            const reader=d.parentNode.querySelector('.rge-reader');
            d.scrollTop=d.scrollHeight;
            return d.open && d.scrollTop>0 && d.clientHeight<=innerHeight*.4 &&
              [...reader.querySelectorAll('.rgv-viewport,.rge-reading')].every(n=>n.clientHeight>=120);
          }),'Comparison records must scroll without displacing the scene or story');
          await records.locator('summary').press('Enter');
          await first('.rge-sequence a').press('Enter');
          assert.ok(await root.evaluate(e=>e.querySelector('[data-rge-moment]:not([hidden])').contains(document.activeElement)));
          await first('[data-rge-back]').press('Enter'); await first('[data-rge-forward]').press('Enter');
          await first('.rge-index summary').press('Enter'); await first('.rge-index a').press('Enter');
          await first('.rge-index summary').press('Enter');
          await first('[data-rge-transcript]').press('Enter');
          assert.equal(await root.getAttribute('data-rge-mode'),'transcript');
          await first('[data-rge-transcript]').press('Enter');
          await first('.rge-sequence a').press('Enter'); await capture('story-advanced',null);
          await first('[data-rge-back]').press('Enter');
        });
        await hover('.rge-anchor');await click('.rge-anchor');
        if(width===390) {
          const strip=await first('.rgv-tools').boundingBox(),scene=await first('.rgv-pane').boundingBox();
          assert.ok(strip.height<=55 && strip.height<scene.height,'Selected scene needs one subordinate control row');
          await pageGestures(page,first('.rge-context'),'detail');
        }
        await key('.rge-context button','Escape');
        assert.ok(await first('.rge-anchor').evaluate(e=>e===document.activeElement),'Close lost the opening anchor');
        // Back to the selected scene: Forward, Back and Whole scene now share the transcript row.
        await click('[data-rge-back]');await click('[data-rge-forward]');
        await click('.rge-sequence a');await click('[data-rge-back]');await click('[data-rge-forward]');
        await click('[data-rge-transcript]');await click('[data-rge-transcript]');await click('.rge-scene-options > summary');await change('[data-rge-layer-picker]');
        await click('.rge-anchor-list a');await click('[data-rge-full]');
        assert.ok(await first('.rgv-viewport').evaluate(e=>e.clientHeight>=120 && e.clientWidth>0),'An anchor record must leave at least 120px of scene');
        await capture('record',first('.rge-scene .rgv-workspace'));
        assert.equal(await first('.rge-context').evaluate(e=>getComputedStyle(e).overflowY),'auto');
        await click('.rge-context div > button');
        assert.ok(await first('[data-rge-full]').evaluate(e=>e===document.activeElement));
        await click('[data-rge-full]');
        await key('[data-rge-inspector][open] summary','Escape');
      } else if(i===2){
        async function checkRow(list, count, index, visible, takeover='') {
          assert.equal(await list.evaluate(el=>el.children.length),count);
          const row = list.locator(`:scope > li:nth-child(${index}) .rgs-result`);
          const name = `showcase-${count}-${visible}-${index}${takeover && '-'+takeover}`;
          const snapshot=()=>row.evaluate(el=>{
            const root=el.closest('[data-regen-showcase]'),host=el.closest('#scroll-host');
            const box=n=>['x','y','width','height'].map(k=>Math.round(n.getBoundingClientRect()[k]*2)/2);
            const slot=root.querySelector('.rgs-viewport'),panel=slot.querySelector('dialog[open]');
            return {metadata:['[data-rgs-part="header"]','.rgs-outcomes','.rgs-legend','.rgs-viewport'].map(s=>box(root.querySelector(s))),page:scrollY,host:host?.scrollTop,
              fits:!!panel && box(panel).every((n,i)=>n===box(slot)[i]),focus:panel?.contains(document.activeElement),viewport:[innerWidth,innerHeight]};
          });
          await row.evaluate((el,visible)=>{
            el.scrollIntoView({block:visible==='full'?'center':'end',behavior:'instant'});
            const host=el.closest('#scroll-host') || window;
            if(visible==='upper')host.scrollBy({top:el.getBoundingClientRect().top+10,behavior:'instant'});
            else if(typeof visible==='number')host.scrollBy({top:visible/2,behavior:'instant'});
            el.focus({preventScroll:true});
          },visible);
          const before=await snapshot();
          await page.keyboard.press('Enter');await settled();const open=await snapshot();
          assert.ok(open.fits && open.focus,name);
          assert.deepEqual(open.metadata,before.metadata,name);
          assert.equal(open.page,before.page);assert.equal(open.host,before.host);
          if(count===9 && index===1 && visible==='full'){
            await page.setViewportSize({width,height:880});await settled();assert.ok((await snapshot()).fits);
            await page.setViewportSize({width,height:900});await settled();
          }
          await capture(name,null);await page.keyboard.press('Escape');
          assert.ok(await row.evaluate(el=>document.activeElement===el));
          if(takeover==='trace')assert.ok(await row.evaluate(el=>{
            const root=el.closest('[data-regen-showcase]');
            return !root.querySelector('dialog[open]') && root.querySelector('[data-rgs-trace]').getAttribute('aria-pressed')==='false' && !location.hash;
          }));
          assert.deepEqual((await snapshot()).metadata,before.metadata);return open;
        }
        const list=first('.rgs-results');
        for (const index of [1,4,6,9]) await checkRow(list,9,index,'full');
        for (const index of [1,2,3]) await checkRow(list,9,index,140);
        await checkRow(list,9,4,'upper');
        if (width===390) {
          await page.setViewportSize({width:740,height:360}); await settled();
          const landscape=await checkRow(list,9,4,'full');
          assert.deepEqual(landscape.viewport,[740,360]);
          assert.ok(landscape.fits && landscape.focus,'Landscape detail occupies the figure slot');
          await page.setViewportSize({width,height:900}); await settled();
        }
        await click('a.rgs-chip');await click('[data-rgs-trace]');await click('.rgs-close');
        const lineage=()=>root.evaluate(el=>!el.querySelector('dialog[open]') && !el.hasAttribute('data-rgs-focused') &&
          el.querySelector('[data-rgs-trace]').getAttribute('aria-pressed')==='false' && !location.hash && document.activeElement.matches('a.rgs-chip'));
        assert.ok(await lineage(),'Close returns directly to the selected chip');
        await first('a.rgs-chip').dblclick();
        assert.ok(await first('.rgs-sheet[open] [data-rgs-record]').count());
        await click('.rgs-close');
        assert.ok(await lineage(),'One click closes the double-clicked artifact');
        await first('a.rgs-chip').press('Shift+Enter');
        assert.ok(await first('.rgs-sheet[open] [data-rgs-record]').count());
        await page.keyboard.press('Escape');
        assert.ok(await lineage(),'One Escape closes the keyboard-opened artifact');
        await click('a.rgs-edge[data-rgs-into] .rgs-verb');await hover('.rgs-over a.rgs-rule .rgs-row');await click('.rgs-over a.rgs-rule:not([data-rgs-into]) .rgs-row');await click('.rgs-over-close');
        await fullScreen('reader','.rgs-flow',()=>first('a.rgs-chip').getAttribute('data-rgs-select'),async()=>{
          assert(await first('.rgs-reader [data-rgs-part="key"]').evaluate(n=>{const rect=n.getBoundingClientRect();return rect.top>=n.closest('.rgs-reader').querySelector('.rgs-viewport').getBoundingClientRect().bottom-1&&rect.bottom<=innerHeight+1}),'Full-screen legend follows the drawing');
          await first('[data-rgx-entry]').press('Enter'); await first('[data-rgx-close]').press('Enter');
          assert.ok(await first('.rgs-reader').evaluate(e=>e.dataset.rgFull && e.querySelector('[data-rgx-entry]')===document.activeElement));
        });
        await click('[data-rgx-entry]');
        const surface=()=>root.evaluate(el=>{
          const viewport=el.querySelector('.rgs-viewport'),box=n=>['x','y','width','height'].map(k=>n.getBoundingClientRect()[k]);
          return {bounds:['[data-rgs-part="header"]','.rgs-legend','.rgs-outcomes','.rgs-viewport'].map(s=>box(el.querySelector(s))),content:[...viewport.children].filter(n=>n.checkVisibility()).map(n=>n.className)};
        });
        const closeCoverage=first('[data-rgx-close]');
        await closeCoverage.scrollIntoViewIfNeeded();
        await settled();const openGeometry=await surface();
        assert.deepEqual(openGeometry.content,['rgx-dialog']);
        assert.equal(await first('[role=tab][aria-selected=true]').getAttribute('data-rgx-tab'),'space');
        assert.deepEqual(await root.evaluate(questionEvidence,'space'),[],'Opening overview fits the frame');
        if(width===1440)assert.ok(await first('[data-rgx-enter]').count(),'Zoom stays in the article-width bar');
        await closeCoverage.press('Enter');
        assert.deepEqual((await surface()).bounds,openGeometry.bounds);
        assert.ok(await root.evaluate((r,w)=>{const bs=[...r.querySelector('.rgs-switch').children].map(b=>b.getBoundingClientRect());return bs.every(b=>b.height===bs[0].height && b.y===bs[0].y && (w!==1440 || b.height<=2.5*parseFloat(getComputedStyle(document.documentElement).fontSize)));},width));
        await first('[data-rgx-entry]').press('Enter');assert.deepEqual((await surface()).bounds,openGeometry.bounds);
        const choose=async key=>{await first(`[data-rgx-tab="${key}"]`).press('Enter');await settled();};
        const tools=async()=>{const more=first('.rgx-more[aria-expanded=false]');if(await more.count())await more.press('Enter');};
        await first('[data-rgx-tab="account"]').press('ArrowRight');
        assert.equal(await first('[data-rgx-tab="omitted"]').evaluate(e=>e.getAttribute('aria-selected')),'true');
        await tools();
        await first('.rgx-find').press('Enter');
        await first('.rgx-review-nav input').evaluate(input=>{input.value='input/5';input.dispatchEvent(new Event('input'));});
        await settled();assert.equal(await first('.rgx-answer-tools button').count(),0,'Find is already a list');
        await first('[data-rgx-endpoint="input/5"]').press('Enter');
        const revision=await first('.rgx-board').evaluate(b=>[...b.querySelectorAll('.rgx-element')].map(e=>e.dataset.rgxEndpoint));
        assert.deepEqual(revision,['input/5','formatted/5','toml/5','rebuilt/5','report/2']);
        await first('.rgx-element[data-rgx-endpoint="input/5"]').press(await first('.rgx-board').evaluate(b=>b.dataset.rgxAxis==='down'?'ArrowDown':'ArrowRight'));
        assert.equal(await page.evaluate(()=>document.activeElement.dataset.rgxEndpoint),'formatted/5');
        await first('.rgx-element[data-rgx-endpoint="formatted/5"]').press('Enter');
        assert.equal(await first('.rgx-element[data-rgx-current]').evaluate(e=>e.dataset.rgxEndpoint),'formatted/5');
        await first('.rgx-crumbs>button').press('Enter');
        assert.equal(await first('.rgx-element[data-rgx-current]').evaluate(e=>e.dataset.rgxEndpoint),'input/5');
        await first('.rgx-crumbs>button').press('Enter');assert.equal(await first('.rgx-review-nav input').evaluate(e=>e.value),'input/5');
        for(const expanded of [false,true]) {
          if(expanded) {
            if(width===390) await page.evaluate(()=>{Object.defineProperty(document,'fullscreenEnabled',{configurable:true,value:false});});
            await first('.rg-full-control').press('Enter');
            await page.waitForFunction(()=>document.querySelector('[data-rg-full="native"],[data-rg-full="layer"]'));await settled();
          }
          await first('.rgx-frame').scrollIntoViewIfNeeded();
          const frame=await first('.rgx-frame').boundingBox();
          for(const key of ['account','omitted','trace','difference','rules','space']) {
            await choose(key);
            const tab=first(`[data-rgx-tab="${key}"]`);
            assert.equal(await tab.evaluate(e=>e.getAttribute('aria-selected')),'true');
            assert.ok(await first('.rgx-frame').evaluate(e=>e.querySelector('.rgx-bar').contains(e.querySelector('[role=tablist]')) && e.querySelector('.rgx-crumbs').hidden && [...e.querySelectorAll('button,input,[role=button]')].filter(n=>n.checkVisibility()).every(n=>n.getAttribute('aria-label') || n.textContent.trim())),'One named command strip; no top-level path');
            assert.deepEqual(await root.evaluate(questionEvidence,key),[],key);
            if(width===390)assert.ok(await first('[role=tablist]').evaluate(list=>{const box=list.getBoundingClientRect(),icons=list.querySelectorAll('[role=tab] svg');return icons.length===6 && [...icons].every(icon=>{const r=icon.getBoundingClientRect();return r.width>=15 && r.left>=box.left && r.right<=box.right;});}),'All six question icons are in view');
            if(key==='trace') {
              const room=await first('.rgx-board-scroll').boundingBox();assert.ok(room.height>=frame.height*.6,`Board ${room.height} / frame ${frame.height}`);
              await first('.rgx-board [data-rgx-endpoint]').press('Enter');
              assert.deepEqual(await root.evaluate(questionEvidence,key),[],key);
              const shape=await first('.rgx-board').evaluate(b=>({axis:b.dataset.rgxAxis,edges:b.querySelectorAll('.rgx-connector').length,
                size:Math.min(...[...b.querySelectorAll('text')].map(t=>parseFloat(getComputedStyle(t).fontSize)*Math.hypot(t.getScreenCTM().c,t.getScreenCTM().d)))}));
              assert.ok(shape.edges && shape.size>=11.99,JSON.stringify(shape));if(width===390)assert.equal(shape.axis,'down');
              assert.ok(await first('.rgx-board').evaluate(b=>[...b.querySelectorAll('.rgx-step-head,.rgx-artifact')].every(g=>{
                const lines=[...g.querySelectorAll('.rgx-caption tspan')],label=g.dataset.rgxLabel;
                return lines.every((t,i)=>t.getBBox().height>0 && (!i || t.getBBox().y>lines[i-1].getBBox().y)) && lines.map(t=>t.textContent).join(' ')===label;
              }) && [...b.querySelectorAll('.rgx-element')].every(g=>{const boxes=[...g.querySelectorAll('text')].map(t=>t.getBBox());return g.querySelector('rect').getBBox().height-(Math.max(...boxes.map(r=>r.y+r.height))-Math.min(...boxes.map(r=>r.y)))<=15;})),'Whole words in heads and content-sized element rows');
              if(width===1440 && !expanded){
                const slot=first('.rgs-viewport');await slot.evaluate(e=>e.style.blockSize='406px');await settled();
                assert.ok(await first('.rgx-frame').evaluate(f=>f.hasAttribute('data-rgx-short') && f.querySelector('.rgx-board-scroll').clientHeight>=f.clientHeight*.6 && !f.querySelector('.rgx-selection').checkVisibility()),'A selected path keeps three fifths of a short frame');
                await tools();assert.ok(await first('.rgx-selection').count() && await first('.rgx-badge').count());
                await first('.rgx-more').press('Enter');await slot.evaluate(e=>e.style.removeProperty('block-size'));await settled();
              }
              if(expanded && width===1440){
                await first('.rgx-find').press('Enter');
                await first('.rgx-review-nav input').evaluate(e=>{e.value='input/3';e.dispatchEvent(new Event('input'));});await settled();
                await first('[data-rgx-endpoint="input/3"]').press('Enter');
                assert.ok(await first('.rgx-board-scroll').evaluate(s=>s.scrollWidth<=s.clientWidth+1),'Whole value path fits across');
                assert.deepEqual(await first('.rgx-board').evaluate(b=>[...b.querySelectorAll('tspan')].filter(t=>t.textContent.endsWith('…')).map(t=>t.textContent)),[]);
              }
              assert.ok(await first('.rgx-frame').evaluate(e=>{
                const card=e.querySelector('.rgx-selection').getBoundingClientRect(),node=e.querySelector('.rgx-board [data-rgx-current]').getBoundingClientRect(),board=e.querySelector('.rgx-board-scroll').getBoundingClientRect();
                return e.querySelector('.rgx-detail').hidden && card.height>0 && card.top>=Math.min(node.bottom,board.bottom)-1;
              }),'Selection card leaves the selected mark unobstructed');
              await tools();
              await first('[data-rgx-details]').press('Enter');
              const overlap=await first('.rgx-board-scroll').evaluate(s=>{
                const rect=s.getBoundingClientRect(),panel=s.closest('.rgx-frame').querySelector('.rgx-detail').getBoundingClientRect();
                const hits=(l,r,t,b)=>l<panel.right && r>panel.left && t<panel.bottom && b>panel.top;
                return hits(rect.left,rect.right,rect.top,rect.bottom) || [...s.querySelectorAll('.rgx-mark')].some(n=>{const a=n.getBoundingClientRect();
                  const l=Math.max(a.left,rect.left),r=Math.min(a.right,rect.right),t=Math.max(a.top,rect.top),b=Math.min(a.bottom,rect.bottom);return l<r && t<b && hits(l,r,t,b);});
              });assert.equal(overlap,false,'Selection overlaps the board');await first('.rgx-detail button').press('Enter');
            }
            if(key!=='space') {
              const actual=await first('.rgx-board').evaluate(b=>{
                const tones=root=>[...new Set([...root.querySelectorAll('[data-rgx-tone]')].map(n=>n.dataset.rgxTone))].sort();
                return {board:tones(b),key:tones(b.closest('.rgx-frame').querySelector('.rgx-key')),marks:[...b.querySelectorAll('.rgx-mark')].map(n=>n.getAttribute('aria-label'))};
              });
              assert.deepEqual(actual.board,actual.key,key);
              const glyphs=await first('.rgx-key').evaluate(k=>[...k.querySelectorAll('[data-rgx-tone]')].map(e=>e.querySelector('svg')?.innerHTML));
              assert.ok(glyphs.every(Boolean));assert.equal(new Set(glyphs).size,glyphs.length);
              if(key==='account'){
                if(width===1440 && !expanded)assert.ok(await first('.rgx-board-scroll').evaluate(e=>{const r=e.getBoundingClientRect(),rows=e.querySelectorAll('.rgx-step-head');return rows.length===5 && [...e.querySelectorAll('.rgx-mark')].every(n=>{const a=n.getBoundingClientRect();return a.top>=r.top && a.bottom<=r.bottom;});}),'All five complete ledger rows fit');
                assert.ok(await first('.rgx-board').evaluate(b=>{
                  const bands=b.querySelectorAll('.rgx-band'),labels=b.querySelectorAll('.rgx-segment');
                  return labels.length===bands.length && labels.length>0 && [...labels].every((s,i)=>{const r=s.querySelector('tspan').getBoundingClientRect(),a=bands[i].getBoundingClientRect();
                    const icon=s.querySelector('.rgx-glyph').getBoundingClientRect(),label=s.getBoundingClientRect();
                    return s.dataset.rgxTone===bands[i].dataset.rgxTone && /^\d[\d,]*$/.test(s.querySelector('tspan').textContent) && r.width>=3 && icon.right<=r.left && Math.abs(icon.y+icon.height/2-r.y-r.height/2)<4 && a.x+a.width/2>=label.left && a.x+a.width/2<=label.right && r.y>=a.bottom;});
                }),'Each outcome icon and count sit together under their segment');
              }
              await tools();
              const toggle=first('.rgx-answer-tools button');await toggle.press('Enter');
              assert.deepEqual(await first('.rgx-board-list').evaluate(l=>[...l.querySelectorAll('[data-rgx-mark]')].map(n=>n.textContent)),actual.marks,key);
              await toggle.press('Enter');
            }
            assert.deepEqual(await first('.rgx-frame').boundingBox(),frame,key);
            await capture(`question-${key}${expanded?'-full':''}`,expanded?null:first('.rgx-dialog'));
            if(key==='trace')await first('.rgx-crumbs>button').press('Enter');
          }
          if(expanded) {await first('.rg-full-control').press('Enter');await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));}
        }
        await choose('space');
        await capture('explorer',first('.rgx-dialog'));
        const stage=first('.rgx-stage'),go=k=>key('.rgx-stage',k),pose=()=>stage.getAttribute('data-pose');
        await go('Home');assert.equal(await pose(),'strip');await go('Enter');await go('Enter');await go('Enter');
        assert.match(await first('.rgx-overview-answer').evaluate(n=>n.textContent),/document.*root/);
        await fullScreen('explorer','.rgx-stage',()=>root.evaluate(el=>el.rgxExplorer.state.selection?.cell?.id));
        const shape=()=>stage.evaluate(v=>[v.dataset.pose,v.querySelector('.fc-heading')?.textContent,v.querySelector('.fc-index input')?.value]);
        const moved=await shape();await page.setViewportSize({width,height:850});await settled();assert.deepEqual(await shape(),moved);
        await page.setViewportSize({width,height:900});await settled();await go('Backspace');await go('Backspace');await go('Backspace');assert.equal(await pose(),'strip');
        if(width===390){await page.mouse.move(1,1);await pageGestures(page,stage);await gestures('.rgx-stage',v=>[v.dataset.pose,v.querySelectorAll('.fc-ancestor').length],true);await go('Home')}
        await tools();await click('[data-rgx-enter]');assert.equal(await pose(),'solo');await tools();await click('[data-rgx-home]');
        const inputStep=first('[data-rgx-filter="format"]');await inputStep.press('Enter');assert.equal(await pose(),'spread');
        for(const name of ['rules','measures']){await tools();const s=`[data-rgx-toggle="${name}"]`;await click(s);await click(s);}
        await inputStep.press('Enter');assert.equal(await pose(),'strip');
        const keyEntry=first('.rgx-key button[data-rgx-tone]');
        const snapshot=()=>root.evaluate(el=>{const s=el.rgxExplorer.state;return [s.only,s.details,s.selection?.cell?.id,el.querySelector('[aria-selected=true]').id,location.hash,scrollY];});
        await keyEntry.scrollIntoViewIfNeeded();
        const beforeKey=await snapshot();await keyEntry.press('Enter');assert.deepEqual(await snapshot(),beforeKey);assert.equal(await keyEntry.getAttribute('aria-pressed'),'true');
        await keyEntry.press('Enter');assert.equal(await keyEntry.getAttribute('aria-pressed'),'false');
        const step=first('.rgx-badge');await step.press('Enter');
        for(const k of ['account','omitted','difference','rules','trace','space']){await choose(k);assert.equal(await step.getAttribute('aria-pressed'),'true');assert.deepEqual(await root.evaluate(questionEvidence,k),[],`filtered ${k}`);}
        await step.press('Enter');await go('Enter');await go('ArrowRight');await go('Escape');await click('[data-rgx-close]');
        await page.goto(pathToFileURL(resolve(paths[6])).href);
        for (const index of [2,3]) await checkRow(page.locator('#rows-4 .rgs-results'),4,index,'full');
        const verb=page.locator('#rows-4 a.rgs-edge .rgs-verb').filter({visible:true}).first();
        await verb.scrollIntoViewIfNeeded(); await verb.click();
        const four=page.locator('#rows-4 .rgs-results');
        await checkRow(four,4,3,'full','verb');
        await page.locator('#rows-4 [data-rgs-trace]').press('Enter');
        await checkRow(four,4,3,'full','trace');
        await checkRow(page.locator('#rows-1 .rgs-results'),1,1,70);
        await page.locator('#scroll-host').evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}));
        await checkRow(page.locator('#rows-2 .rgs-results'),2,1,70);
      } else {
        await hover('svg a');await key('svg a','Enter');assert.ok(await first('section button').count());
        if (i===3) await click('section summary'); // Graph bindings are disclosures; report packets are prose.
        await key('section button','Escape');assert.equal(await first('section button').count(),0);
        if(i===4) {
          // Exercise the base rule in the same engine, without typed attr() enhancement.
          const sizes=await root.evaluate(figure=>{
            const svg=figure.querySelector('svg'), track=svg.parentElement;
            const {width,height}=svg.viewBox.baseVal;
            const native=()=>{
              const box=svg.getBoundingClientRect();
              return Number(svg.getAttribute('width'))===width && Number(svg.getAttribute('height'))===height &&
                box.width>=Math.max(track.clientWidth,width)-1 && Math.abs(box.height-box.width*height/width)<=1 &&
                figure.scrollHeight<=figure.clientHeight+1 && track.scrollHeight<=track.clientHeight+1;
            };
            const enhanced=native() && (!CSS.supports('aspect-ratio: attr(width type(<number>)) / attr(height type(<number>))') || getComputedStyle(svg).aspectRatio===`${width} / ${height}`);
            for(const sheet of document.styleSheets) for(const media of sheet.cssRules) if(media instanceof CSSMediaRule) {
              const index=[...media.cssRules].findIndex(r=>r instanceof CSSSupportsRule && r.conditionText.includes('attr('));
              if(index>=0) media.deleteRule(index);
            }
            return [enhanced,native(),getComputedStyle(figure).aspectRatio];
          });
          assert.deepEqual(sizes,[true,true,'auto'],'Native SVG size with and without typed attr()');
          await key('svg a','Enter');
          assert.ok(await root.evaluate(figure=>figure.scrollHeight<=figure.clientHeight+1),'Detail must fit above the caption');
          await key('section button','Escape');
        }
      }
    });
  });
  await t.test('flights keep reader marks on the board and settle on the reduced-motion layout',async t=>{
    async function walk(driver,reduce,record,width,full=false){
      return withClosed(await driver.newPage({viewport:{width,height:width===390?844:900},hasTouch:width===390,reducedMotion:reduce?'reduce':'no-preference'}),async page=>{
        await page.goto(pathToFileURL(resolve(paths[2])).href);
        if(full){await page.locator('[data-rgx-entry]').first().press('Enter');await page.locator('.rgx-dialog[open] .rg-full-control').press('Enter');
          await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'))}
        return page.locator('[data-regen-showcase]').first().evaluate(async(root,{reduce,record})=>{
          if(matchMedia('(prefers-reduced-motion: reduce)').matches!==reduce)throw Error('Wrong motion preference');
          // Keep native rendering and cancellation, but give the flight clock only the time we advance.
          const nativeFrame = window.requestAnimationFrame.bind(window);
          let now = Math.ceil(performance.now());
          Object.defineProperty(performance,'now',{value:()=>now});
          window.requestAnimationFrame = callback => nativeFrame(() => callback(now));
          // Entry panels and slats also use the Web Animations timeline. Sample those at
          // the same instant as the flight so fitWords measures the settled panel sizes.
          const animate = Element.prototype.animate, animations = new Map();
          Element.prototype.animate = function(...args) {
            const animation = animate.apply(this,args);
            if (root.contains(this)) {
              animation.pause(); animation.currentTime = 0; animations.set(animation,now);
            }
            return animation;
          };
          const frame = async (ms=0) => {
            now += ms;
            for (const [animation,begin] of animations) {
              if (now-begin < animation.effect.getComputedTiming().endTime) animation.currentTime = now-begin;
              else { animation.finish(); animations.delete(animation); }
            }
            await new Promise(nativeFrame);
          };
          if(record){root.rgxExplorer.unmount();root.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(root)}
          root.rgxExplorer.open('');const stage=root.querySelector('.rgx-stage');
          const key=k=>stage.dispatchEvent(new KeyboardEvent('keydown',{key:k.replace('Shift+',''),shiftKey:k.startsWith('Shift+'),bubbles:true}));
          const click=s=>root.querySelector(s).click(),visible=n=>n.checkVisibility({visibilityProperty:true});
          const settled=[],flights=[],points=['.fc-panel','.fc-end-plate','.fc-facing','.fc-travel','.fc-stop','.fc-more-peers','.fc-joint','.fc-spine button','.fc-rule','.fc-held','.fc-index input'];
          function sample(step,phase){const board=stage.getBoundingClientRect(),layout=[];
            const point=(x,y,who)=>{x-=board.x;y-=board.y;if(x < -1||x>board.width+1||y < -1||y>board.height+1||Math.abs(x)+Math.abs(y)<1)throw Error(`${step}/${phase}: ${who} at ${x},${y} in ${board.width}x${board.height}`);return [x,y].map(v=>Math.round(v*10)/10)};
            for(const n of stage.querySelectorAll(points.join(','))){if(!visible(n))continue;const r=n.getBoundingClientRect();layout.push([n.dataset.panel||n.className,...point(r.left,r.top,n.className),...point(r.right,r.bottom,n.className)]);
              if(n.matches('.fc-panel,.fc-facing')&&Math.abs(new DOMMatrix(getComputedStyle(n).transform).m33-1)>.001){const walk=document.createTreeWalker(n,NodeFilter.SHOW_TEXT);while(walk.nextNode()){const text=walk.currentNode;if(text.textContent.trim()&&!text.parentElement.closest('svg')&&visible(text.parentElement))throw Error(`${step}/${phase}: turned ${text.textContent}`)}}}
            for(const p of stage.querySelectorAll('.fc-ink path[d],.fc-ink line,.fc-ink polyline'))if(visible(p))for(const d of [0,p.getTotalLength()]){const xy=p.getPointAtLength(d).matrixTransform(p.getScreenCTM());layout.push(point(xy.x,xy.y,'ribbon '+p.textContent))}
            return layout;
          }
          async function visit(label,action){await action();await frame();const flying=stage.hasAttribute('data-flight'),first=sample(label,'first');
            if(flying){await frame(170);if(!stage.hasAttribute('data-flight'))throw Error(label+': no midpoint at 170 ms');sample(label,'middle');flights.push(label)}
            await frame(flying?170:340);if(stage.hasAttribute('data-flight'))throw Error(label+': not settled at 340 ms');
            await frame();const final=sample(label,'settled');settled.push([label,final]);
            const plate=layout=>layout.find(mark=>mark[0]==='fc-end-plate');
            if(plate(final)&&JSON.stringify(plate(first))!==JSON.stringify(plate(final)))throw Error(`${label}: ending moved after first frame: ${plate(first)} → ${plate(final)}`);}
          const find=async id=>{const s=root.querySelector('input[type=search]');s.value=id;s.dispatchEvent(new Event('input'));await frame();click(`.rgx-node[data-rgx-endpoint="${id}"]`)};
          await frame();await frame(340);
          if(!record)await visit('comparison',()=>click('.fc-joint'));
          await visit('source file',()=>key('Shift+ArrowLeft'));await visit('container',()=>key('Enter'));
          await visit('selection',()=>find(record?'input/336':'input/9'));await visit('follow forward',()=>key('Shift+ArrowRight'));
          if(!record){await visit('next file',()=>key('Shift+ArrowRight'));await visit('recorded end',()=>key('Shift+ArrowRight'))}
          await visit('follow back',()=>key('Shift+ArrowLeft'));await visit('home',()=>key('Home'));
          await visit('find ending',()=>find(record?'input/351':'rebuilt/9'));if(!stage.querySelector('.fc-end-plate'))throw Error('No recorded ending');
          await visit('step out',()=>key('Backspace'));return {settled,flights};
        },{reduce,record});
      });
    }
    const scenes=[[null,1440],[satellite,1440],[satellite,390],[null,1440,true]],references=[];
    for(const config of scenes)references.push((await walk(browser,true,...config)).settled);
    // The Firefox motion preference belongs to the private session. Keep one browser alive at a time.
    await browser.close();browser=null;
    await withClosed(await engine.launch({executablePath:gecko||process.env.CHROMIUM,...gecko&&{reducedMotion:false}}),async moving=>{
      await t.test('the landing headline fits the loaded and fallback machine faces',async()=>{
        await withClosed(await moving.newPage({viewport:{width:1440,height:900},reducedMotion:'no-preference'}),async page=>{
          for(const [file,status] of [['index.html','loaded'],['fonts-blocked.html','error']]){
            await page.goto(new URL(`../../${file}`,pathToFileURL(resolve(paths[2]))).href);
            const size=await page.evaluate(async()=>{
              await document.fonts.ready;
              const title=document.querySelector('[data-lead-title]'),reading=document.createRange();
              // The intersection observer starts the sweep after layout. The
              // machine face is hidden during the 3.7 s rest between sweeps.
              const machine=title.querySelector('.lead-machine > span');
              const deadline=performance.now()+8000;
              while (!machine.getBoundingClientRect().width && performance.now()<deadline) {
                await new Promise(requestAnimationFrame);
              }
              reading.selectNodeContents(title.firstElementChild);
              return {face:[...document.fonts].find(f=>f.family.includes('Terminess')).status,
                reading:reading.getBoundingClientRect().width,machine:machine.getBoundingClientRect().width};
            });
            assert.equal(size.face,status);assert.ok(size.reading>0&&Math.abs(size.machine-size.reading)<=1,JSON.stringify(size));
          }
        });
      });
      for(const [i,config] of scenes.entries()){const [record]=config,{settled,flights}=await walk(moving,false,...config);
        for(const label of ['source file','container','follow forward','follow back','find ending',...record?[]:['comparison','recorded end']])assert(flights.includes(label),`Missing ${label} flight`);
        assert.deepEqual(settled,references[i]);}
    });
  });
});
