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
import {diagramFrames,caseTitleAtDepth,neighboursInDrawer,inspectorAtSmallestDock,bottomBarHitAreas,fullScreenBarHitAreas,openingLandmarks,panelTransitions,pointerDescent,liveInFullScreen,closeStaysPut,dockLeavesTheDrawing,selectionKeepsTheDrawing,sceneKeepsTheDrawing,tapsThatAreNotADoubleTap,slowDoubleClick,recordLinks,assuranceRecordLinks,closeBoxGestures,tapBoundaries,nestedSelection,arrowPair,paneInsetAfterScrolling,escapeAfterPlainChrome,sceneFullRecordWhenCrowded,sceneCardAfterReveal} from './diagram-frame.browser.mjs';

function geometry(root) {
  const rect = e => { const r = e.getBoundingClientRect(); return [r.x + scrollX,r.y + scrollY,r.width,r.height]; };
  // A dock (the inspector, a scene's selection, Text and settings) lies over the drawing's edge by design and is not a collision;
  // selectionKeepsTheDrawing checks that it leaves the selection in view.
  // The stage clips a magnified drawing. Compare visible tracks, not the world
  // coordinates of offscreen nodes, or the intentional hit targets of the nodes themselves.
  const visible = e => e.checkVisibility({visibilityProperty:true}) && e.getBoundingClientRect().height > 0;
  const surfaces = [...root.querySelectorAll('.rgv-viewport,.rgs-flow,.rgx-stage,.diagram-track')].filter(visible);
  const panels = [...root.querySelectorAll('.rgv-tools,.rgv-minimap,.rgd-more-body,.rgd-focus-cue,.rge-context,.rgs-sheet,.rgs-over,.rgx-panel,.rgx-tools,:scope[data-ledger-figure] > section,button,select,summary,[role="tooltip"],.rge-anchor-name,.rgs-said')].filter(visible);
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
  const {pages:paths,binary} = JSON.parse(selected); assert.equal(paths.length,12);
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
  await t.test('a native palette above 4 MiB keeps diagram selection active', async () => {
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      await page.goto(pathToFileURL(resolve(paths[11])).href);
      const book = page.locator('.rgd-book');
      const length = await book.locator('template[data-rgd-colors]').evaluate(t => t.content.textContent.length);
      assert.ok(length > 4 * 1024 * 1024, `Expected a large palette, got ${length} code units`);
      assert.equal(await book.evaluate(b => b.querySelector('.rgd-error')?.textContent ?? null), null);
      assert.equal(await page.locator('[data-rgd-fallback]').count(), 0);
      assert.ok(await book.evaluate(b => b.hasAttribute('data-rgd-mounted')));
      const view = book.locator('.rgd-view:not([hidden])');
      const selected = view.locator('[data-detail-node="n0"][data-selected]');
      await view.locator('a[data-node="n0"]').press('Enter');
      assert.equal(await selected.count(), 1);
      await view.locator('[data-rgd-action="clear"]').press('Enter');
      assert.equal(await selected.count(), 0);
    });
  });
  await t.test('a vertical scrollbar gutter keeps the embedded opening camera stable', async () => {
    const check = async reader => withClosed(await reader.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      await page.goto(framePages[4]);
      const samples = await page.locator('.rgd-scroll.rgv-viewport').evaluate(async host => {
        const {width,height} = host.querySelector('.rgd-svg').viewBox.baseVal;
        // The drawing fits exactly across the frame until vertical overflow reserves a gutter.
        host.style.width = `${width}px`;
        host.style.height = `${Math.round(.8 * height)}px`;
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
        await frame();
        const samples = [];
        for (let i=0; i<6; i++) {
          await frame();
          samples.push({width, outer:host.offsetWidth, inner:host.clientWidth, ratio:host.clientHeight/height,
            pannable:host.dataset.rgvPannable, scale:host.regenViewport.scale()});
        }
        return samples;
      });
      for (const s of samples) {
        assert.equal(s.outer, s.width);
        assert.ok(s.ratio >= .72 && s.ratio < 1);
        assert.equal(s.pannable, 'true', JSON.stringify(samples));
        assert.equal(s.scale, 1);
        if (gecko) assert.ok(s.inner < s.width, 'Expected classic scrollbars in Firefox');
      }
    });
    // The overlay scrollbar preference applies to the whole Firefox session.
    if (gecko) await withClosed(await engine.launch({executablePath:gecko,classicScrollbars:true}), check);
    else await check(browser);
  });
  await t.test('Enter selects two visible boxes without changing a fitted camera', async () => {
    await withClosed(await browser.newPage({viewport:{width:390,height:844},reducedMotion:'reduce'}), async page => {
      await page.goto(framePages[3]); await page.waitForFunction(()=>document.querySelector('.rgd-book[data-rgd-mounted]'));
      const state = await page.evaluate(async () => {
        const view = document.querySelector('.rgd-view:not([hidden])'), ws = view.querySelector('.rgv-workspace'), host = ws.querySelector('.rgv-viewport');
        ws.scrollIntoView({block:'center'});
        const framing = ws.querySelector('[data-rgv-option="framing"]'); framing.value='focus'; framing.dispatchEvent(new Event('change'));
        ws.querySelector('[aria-label="Fit the whole drawing"]').click();
        await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        const nodes = [...view.querySelectorAll('svg.rgd-svg a.rgd-node')].filter(a=>a.checkVisibility() &&
          !view.querySelector(`[data-detail-node="${CSS.escape(a.dataset.node)}"] [data-rgd-child]`)).slice(0,2);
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
  for (const [width, height, index] of [[1440,640,3],[390,844,3],[390,844,6]]) {
    await t.test(`${width}px ordinary selection stays on the drawing through a partial page scroll and toolbar focus (${index})`, async () => {
      await withClosed(await browser.newPage({viewport:{width,height},reducedMotion:'reduce'}), async page => {
        const result = await paneInsetAfterScrolling(page, framePages[index]);
        assert.deepEqual(result.problems, []); assert.equal(result.checked, 1);
      });
    });
  }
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
  if (!gecko) await t.test('a docked inspector grows from its current size by touch, then by keyboard', async () => {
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
              if (!anchor.checkVisibility() || view.querySelector(`[data-detail-node="${CSS.escape(anchor.dataset.node)}"] [data-rgd-child]`)) continue;
              anchor.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));
              ws.querySelector('.rgv-show-details:not([hidden])')?.click();
              if (!grip.checkVisibility() || ws.dataset.rgvDockShape!=='row') continue;
              const now = +grip.getAttribute('aria-valuenow');
              if (now+32 >= +grip.getAttribute('aria-valuemax')) continue;
              const r=grip.getBoundingClientRect(), x=r.x+r.width/2, y=r.y+r.height/2;
              if (!grip.contains(document.elementFromPoint(x,y))) continue;
              window.testGrip = grip;
              ws.querySelector('.rgv-close').focus({preventScroll:true});
              return {now,x,y,sign:ws.dataset.rgvDockSide==='top'?1:-1,min:+grip.getAttribute('aria-valuemin')};
            }
          }
        });
        if (found) break;
      }
      assert.ok(found,'no resizable inspector with a reachable grip'); assert.ok(found.min<=found.now);
      const focused = () => page.evaluate(()=>document.activeElement===window.testGrip);
      for (let i=0;i<8 && !await focused();i++) await page.keyboard.press('Tab');
      assert.ok(await focused(),'Tab did not reach the resize grip');
      assert.ok(await page.evaluate(()=>{
        const a=window.testGrip, r=a.getBoundingClientRect();
        return a.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
      }),'the resize grip could not be hit');
      const session=await page.context().newCDPSession(page);
      try {
        const touch=(type,dy)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:dy===null?[]:[{id:1,x:found.x,y:found.y+dy}]});
        await touch('touchStart',0); await touch('touchMove',16*found.sign); await touch('touchEnd',null);
      } finally { await session.detach(); }
      const size=()=>page.evaluate(()=>+window.testGrip.getAttribute('aria-valuenow'));
      assert.ok(Math.abs(await size()-found.now-16)<=1,'touch drag did not grow the inspector by 16px');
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
  for (const width of [1440,390]) await t.test(`${width}px relationships stay in Text and settings`, async () => {
    for (const url of framePages.slice(0,4)) await withClosed(await browser.newPage({viewport:{width,height:width===390?844:900},reducedMotion:'reduce'}), async page => {
      const {checked,problems}=await neighboursInDrawer(page,url);
      assert.ok(checked>0,`${url}: no box with a neighbour`); assert.deepEqual(problems,[],url);
    });
  });
  // One open panel per figure, by pointer and by keyboard, in each frame kind, inline and in full screen.
  // The routine run walks at 1440 and 320 px inline and at 1440 px in full screen; the full matrix adds 390 px
  // inline and 390 and 320 px in full screen.
  for (const [width,full] of [[1440,false],[320,false],[1440,true],...(matrixPages.length ? [[390,false],[390,true],[320,true]] : [])]) await t.test(`${width}px ${full?'full screen':'inline'}: one panel is open at a time and closing leaves focus where the person went`, {timeout:matrixPages.length ? 1200000 : 300000}, async () => {
    const kinds = new Set();
    // Diagrams supplies the top bar, Qualification the assurance case and
    // the two standalone examples a single view without and with a line key.
    for (const url of matrixPages.length ? framePages : [framePages[0], framePages[2], framePages[4], framePages[5]]) await withClosed(await browser.newPage({viewport:{width,height:width===1440?900:844},reducedMotion:'reduce'}), async page => {
      const result = await panelTransitions(page,url,{full}); result.kinds.forEach(kind=>kinds.add(kind)); assert.deepEqual(result.problems,[],url);
    });
    for (const kind of ['top bar','assurance','one view with key','one view']) assert.ok(kinds.has(kind),`no ${kind} figure checked`);
  });
  // Only the Chromium transport exposes touch injection.
  for (const touch of gecko ? [false] : [false,true]) await t.test(`a single ${touch?'tap':'click'} leaves the view message last`, async st => {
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
    ['two boxes 17 px apart: touch selects the second, a counted mouse pair keeps the first',closeBoxGestures],
    ['touch pairing uses the release-to-press deadline and consecutive input',tapBoundaries],
    ['closing details inside the selection event leaves only the newer status',nestedSelection],
  ]) await t.test(name,async () => withClosed(await browser.newPage({viewport:{width:1440,height:900},hasTouch:true,reducedMotion:'reduce'}),p=>check(p,framePages[3])));
  for (const width of [1440,390]) await t.test(`${width}px an arrow caption and the text alternative select the same relationship`, async () =>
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
      await page.locator(`${view} .rgd-more > summary`).click();
      const visited=[];
      for(let i=0;i<16;i++){
        await page.keyboard.press('Tab');
        const id=await page.evaluate(()=>document.activeElement.closest('.rgd-more .rgd-focus-relations') && document.activeElement.dataset.rgdSelectId);
        if(id)visited.push(id);
        if(id==='book-renderer')break;
      }
      assert.deepEqual(visited,['renderer','book-renderer']);
      await page.keyboard.press('Enter');
      assert.equal(await selected(),'book-renderer');
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.rgdSelectId),'book-renderer');
      await page.keyboard.press('Escape');
      assert.equal(await selected(),null);
      if(!gecko){
        await caption.scrollIntoViewIfNeeded();
        const tap=async()=>{const {x,y}=await center();await page.touchscreen.tap(x,y);};
        await tap();
        assert.equal(await selected(),'book-renderer');
        await tap();
        assert.equal(await selected(),'book-renderer');
        assert(await page.evaluate(()=>location.hash.endsWith('-edge-book-renderer') && !document.querySelector('.rgd-more[open]')));
        await page.keyboard.press('Escape');
        assert.equal(await selected(),null);
      }
    }));
  for (const touch of [false,true]) await t.test(`a double ${touch?'tap':'click'} on an arrow keeps it selected on the canvas`, async () =>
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
  await t.test('the dock leaves the drawing 120px at the default size and at End', async () => {
    let checked = 0;
    for (const url of framePages) await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}), async page => {
      const result = await dockLeavesTheDrawing(page,url); checked += result.checked; assert.deepEqual(result.problems,[],url);
    });
    assert.ok(checked>0,'no dock was checked');
  });
  // Ordinary selection preserves the camera. The case and part dock preserves the frame.
  for (const width of [1440,390,320]) for (const full of [false,true]) await t.test(`${width}px ${full?'full screen':'inline'}: selection and dismissal keep the frame in place`, async () => {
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
  await t.test('at its minimum the dock stays below the drawing and Close is reachable', async () => {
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
      for(const [i,selector] of [[0,'.rgv-viewport'],[1,'.rgv-viewport'],[2,'.rgs-flow'],[2,'.rgx-canvas']]){
        mark(`${selector} on page ${i}: load`);await page.goto(pathToFileURL(resolve(paths[i])).href);
        const first=s=>page.locator(s).filter({visible:true}).first();
        if(selector.startsWith('.rgx')){
          await first('[data-rgx-entry]').press('Enter');
        }
        const view=first(selector), middle={button:'middle'};
        const aim=async()=>{
          const [x,y]=await view.evaluate(v=>{
            document.body.style.paddingBottom='100vh';v.scrollIntoView({block:'center',behavior:'instant'});
            const r=v.getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2];
          });await page.mouse.move(x,y);return [x,y];
        };
        const camera=()=>view.evaluate(v=>{
          return [
            v.regenViewport?.scale() ?? (v.querySelector('.rgx-graph')?.getBoundingClientRect().width || Number(v.style.getPropertyValue('--rgs-zoom') || 1)),
            v.scrollLeft,v.scrollTop];
        });
        const top=()=>page.evaluate(()=>scrollY);
        mark(`${selector}: scrolling past`);await aim();await settle();const untouched=await camera(),start=await top();
        await page.mouse.wheel(0,100);
        await page.waitForFunction(y=>scrollY>y,start);
        assert.deepEqual(await camera(),untouched,`${selector}: scrolling past moved the drawing`);
        const zoomWheel=async delta=>{
          const modified=await view.evaluate(v=>v.scrollHeight>v.clientHeight+1 || v.scrollWidth>v.clientWidth+1);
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
        {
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
        await until(async()=>{
          const [,left,top]=await camera();
          return (Math.abs(left-beforeDrag[1]-65)<=1&&Math.abs(top-beforeDrag[2]-65)<=1)&&(selector!=='.rgv-viewport'||await view.getAttribute('data-rgv-dragging')==='true');
        },`${selector}: expected 65 px on both axes from ${beforeDrag.slice(1)}`);
        await page.mouse.up(middle);
        await view.evaluate(v=>{v.style.removeProperty('max-width');v.style.removeProperty('max-height')});
        if(selector==='.rgv-viewport')await view.evaluate(v=>v.closest('.rgv-workspace').style.removeProperty('width'));
        for(const key of ['ArrowDown','PageUp','PageDown','Home','End',...selector==='.rgx-canvas'?[]:[' ']]){await page.keyboard.down(key);await page.keyboard.up(key);}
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
        if(selector==='.rgx-canvas'){
          await view.press('0');await aim();await page.mouse.down(middle);await page.mouse.up(middle);
          const before=(await camera())[0],article=await top();
          await view.evaluate(v=>{for(let i=0;i<20;i++)v.dispatchEvent(new WheelEvent('wheel',{altKey:true,deltaY:-4,bubbles:true,cancelable:true}))});
          const after=(await camera())[0];assert(after>before&&after<before*1.25,'Small pixel deltas produce less than one zoom step');assert.equal(await top(),article);
          await first('[aria-selected=true]').focus();assert.equal(await view.getAttribute('data-rg-engaged'),null);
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
      assert.equal(await page.locator('.rgx-path [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
      const close=page.locator('[data-rgx-close]').filter({visible:true}).first();
      await close.press('Enter');await page.locator('[data-rgx-entry]').filter({visible:true}).first().press('Enter');
      assert.equal(await page.locator('[role=tab][aria-selected=true]').first().getAttribute('data-rgx-tab'),'trace');
      assert.equal(await page.locator('.rgx-path [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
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
        const destination=await view.evaluate(v=>v.closest('.rgd-view').querySelector('[data-detail-node="S1"] [data-rgd-child]').hash.slice(1));
        const current=()=>view.evaluate(v=>v.closest('.rgd-view').id);
        const original=await current();
        assert.notEqual(destination,original);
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
        assert.equal(await current(),original);
        assert.equal(await view.evaluate(v=>!!v.querySelector('[data-node="S1"][data-selected]')),false);
        const [tx,ty]=await target();if(mode==='touch'){await touch('touchStart',tx,ty);await touch('touchEnd')}else{await page.mouse.move(tx,ty);await page.mouse.down();await page.mouse.up()}
        await until(async()=>await current()===destination,'Unmoved press must enter the linked strategy');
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
  await t.test('a native tap claims the chain drawing for the next pan',async()=>{
    await withClosed(await browser.newPage({viewport:{width:390,height:844},hasTouch:true,reducedMotion:'reduce'}),async page=>{
      await page.goto(pathToFileURL(resolve(paths[2])).href);await page.locator('[data-rgx-entry]').first().press('Enter');
      const view=page.locator('.rgx-canvas').filter({visible:true}).first();await view.scrollIntoViewIfNeeded();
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
      for(const file of [resolve(paths[2],'../../diagrams/index.html'),paths[1]]){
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
        if(file===paths[2]){await first('[data-rgx-entry]').press('Enter');}
        const heights=await first(selector).evaluate(zoomRowHeight);assert(heights.length>3&&heights[0]>0&&heights.every(h=>h===heights[0]),`${selector}: ${heights}`);
      }
    });
  });
  const hosted=pathToFileURL(resolve(paths[0],'../../hosted.html')).href;
  const satellite=JSON.parse(readFileSync(resolve(paths[0],'../../satellite-model.coverage.json'),'utf8'));
  for(const [width,height] of [[1440,900],[1280,800],[390,844]])await t.test(`${width}px landing chain navigation, wires, branches and HTML changes`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height},reducedMotion:'reduce'}),async page=>{
      const errors=[];
      if(!gecko){
        page.on('pageerror',e=>errors.push(e.message));
        page.on('console',m=>{if(m.type()==='error')errors.push(m.text())});
      }
      await page.goto(pathToFileURL(resolve(paths[2],'../../../index.html')).href);
      const root=page.locator('[data-regen-showcase]').first(),entry=root.locator('[data-rgx-entry]');
      const stage=root.locator('.rgx-stage'),key=k=>page.keyboard.press(k);
      const selected=()=>stage.locator('[data-rgx-current]').evaluate(n=>n.dataset.layer||n.dataset.step||n.dataset.cell);
      const check=async k=>assert.deepEqual(await root.evaluate(questionEvidence,k),[]);
      const open=part=>root.evaluate((r,p)=>r.rgxExplorer.open(p),part);
      const active=()=>root.locator('[aria-selected=true]').getAttribute('data-rgx-tab');
      const pose=()=>stage.getAttribute('data-pose');
      const settle=()=>page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
      const clickTab=async tab=>{await root.locator(`[data-rgx-tab="${tab}"]`).click();await settle();assert.equal(await active(),tab);await check(tab)};
      await entry.press('Enter');await settle();await check('space');
      assert.equal(await selected(),'sqlite');
      for(const [k,id] of [['ArrowDown','local-pod'],['ArrowRight','configure'],['ArrowLeft','postgres-schema'],
        ['ArrowLeft','migrate'],['ArrowRight','postgres-schema'],['ArrowRight','configure'],['ArrowRight','compose'],
        ['ArrowRight','kubernetes'],['ArrowDown','quadlet'],['ArrowUp','kubernetes'],['ArrowDown','quadlet']]){
        await key(k);assert.equal(await selected(),id,k);
      }
      await key('Enter');assert.equal(await pose(),'step');await settle();await check('space');
      await key('ArrowDown');const from=await selected();
      await key('ArrowRight');
      const pills=root.locator('[data-rgx-hop]');
      assert.equal(await pills.count(),2);
      await key('ArrowDown');await key('Enter');
      assert.match(await selected(),/^quadlet\//);await key('ArrowLeft');assert.equal(await selected(),from);
      await key('Backspace');assert.equal(await pose(),'step');
      await key('Escape');assert.equal(await pose(),'overview');
      await key('Home');await key('Enter');assert.equal(await pose(),'artifact');
      await key('ArrowDown');await key('ArrowDown');await key('ArrowUp');
      await key('ArrowRight');assert.equal(await pose(),'step');
      assert.match(await selected(),/^postgres-schema\//);
      await settle();await check('space');
      assert(await stage.locator('.rgx-lines [data-active]').count());
      const replay=await page.evaluate(()=>location.hash);
      await page.reload();await settle();assert.equal(await pose(),'step');
      assert.equal(await page.evaluate(()=>location.hash),replay);
      assert.match(await selected(),/^postgres-schema\//);
      await stage.locator('.rgx-wire-label').first().click();
      assert(await root.locator('.rgx-panel details[data-rgx-rule][open]').count());
      await stage.press('Home');
      await root.locator('.rgx-file[data-layer=needs]').click();
      await stage.locator('[data-cell]').filter({hasText:'REQ-01'}).first().click();
      assert.equal(await pills.count(),3);
      await key('ArrowRight');await key('ArrowDown');await key('Enter');
      assert.match(await selected(),/^policy\//);
      await pills.first().click();assert.match(await selected(),/^needs\//);
      await key('ArrowRight');await key('ArrowUp');await key('Enter');
      assert.match(await selected(),/^regulated-guide\//);
      await key('Home');
      const find=root.locator('.rgx-bar input');
      await find.fill('REQ-01');await find.press('Enter');await settle();
      assert.equal(await active(),'trace');await check('trace');
      const text=await stage.innerText();
      for(const term of ['REQ-01','ReqIF','CERT policy','Regulated HTML','bytes'])assert(text.includes(term),term);
      await clickTab('account');await stage.locator('[aria-pressed]').first().click();
      assert.match(decodeURIComponent(await page.evaluate(()=>location.hash)),/question:omitted/);
      await open('question:omitted');
      assert.equal(await active(),'account');assert(await stage.locator('.rgx-reasons [data-rgx-endpoint]').count());
      await stage.locator('.rgx-reasons [data-rgx-endpoint]').first().click();assert.equal(await pose(),'artifact');
      await clickTab('difference');
      const html=stage.locator('.rgx-diff').first();
      assert.match(await html.innerText(),/6 shared blocks unchanged.*7 added.*0 removed/);
      assert.equal(await html.locator('details[open] [data-rgx-endpoint]').count(),7);
      assert.match(await html.innerText(),/REQ-06/);
      const sql=stage.locator('.rgx-diff').filter({hasText:'Migrate'}).first();
      assert.match(await sql.innerText(),/float8/);assert.match(await sql.innerText(),/REAL/);
      await html.locator('[data-rgx-step]').click();await settle();await check('space');
      assert.equal(await stage.locator('[data-rgx-file="regulated-guide"] [data-cell]').count(),13);
      assert.equal(await stage.locator('[data-rgx-file="service-guide"] [data-cell]').count(),6);
      assert.equal(await stage.locator('.rgx-wire-label[aria-label="Generated"]').first().textContent(),'Generated');
      assert.equal(await stage.locator('[data-cell] strong').filter({hasText:'Start the collector'}).first().textContent(),
        'Start the collector after the schema migration…');
      await key('Escape');await key('Escape');assert(!await stage.isVisible());
      assert(await entry.evaluate(n=>document.activeElement===n));
      assert.deepEqual(errors,[]);
    });
  });
  for(const width of [390,1440])await t.test(`${width}px project records, deep links, member windows and metrics`,async()=>{
    await withClosed(await browser.newPage({viewport:{width,height:900},reducedMotion:'reduce'}),async page=>{
      const root=page.locator('[data-regen-showcase]').first(),stage=root.locator('.rgx-stage');
      const open=part=>root.evaluate((r,p)=>r.rgxExplorer.open(p),part);
      for(const chapter of ['requirements','model']){
        await page.goto(pathToFileURL(resolve(paths[2],'../../'+chapter+'/index.html')).href);
        await open('');assert.deepEqual(await root.evaluate(questionEvidence,'space'),[]);
        if(chapter==='model'){
          await open('element:output-1/915');
          assert.equal(await stage.locator('[data-rgx-current]').getAttribute('data-cell'),'output-1/915');
          assert(await stage.locator('[data-cell]').count()<=60);
          await stage.locator('header button').first().click();
          assert.notEqual(await stage.locator('[data-rgx-current]').getAttribute('data-cell'),'output-1/915');
        }
        await open('question:account');await open('question:difference');
        await open('step:step-1');assert.equal(await stage.getAttribute('data-pose'),'step');
        await root.locator('.rgx-bar .rg-full-control').press('Enter');
        await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'));
        assert.equal(await stage.getAttribute('data-pose'),'step');
        await root.locator('[data-rgx-close]').click();
        await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));
      }
      await page.goto(hosted);
      await root.evaluate((r,record)=>{
        r.rgxExplorer.unmount();r.querySelector('[data-rgx-scene]').textContent=JSON.stringify(record);window.regenExplorer.mount(r);
      },satellite);
      await open('element:input/336');assert.equal(await stage.locator('[data-rgx-current]').getAttribute('data-cell'),'input/336');
      await stage.press('ArrowRight');assert.equal(await stage.getAttribute('data-pose'),'step');
      await page.goto(pathToFileURL(resolve(paths[2])).href);await open('step:convert');
      const metrics=root.locator('.rgx-panel details').filter({hasText:'Metrics ('}).first();
      await metrics.locator('summary').first().click();
      const evidence=metrics.locator('.rgx-evidence');
      assert(await evidence.count()>1);
      await evidence.first().focus();
      assert.equal(await root.getByRole('tooltip').count(),1);
      await page.keyboard.press('ArrowDown');
      assert(await evidence.nth(1).evaluate(n=>n===document.activeElement));
      await page.keyboard.press('Escape');
      assert.equal(await root.getByRole('tooltip').count(),0);
      assert.equal(await stage.getAttribute('data-pose'),'step');
      await root.locator('.rgx-panel .rgx-metric-key summary').first().click();await page.keyboard.press('Escape');
      assert(!await root.locator('.rgx-panel .rgx-metric-key').evaluate(n=>n.open));
      await open('step:render');
      assert.equal(await stage.locator('[data-rgx-file]').count(),4,'All template and value sources stay available');
      await open('step:refuse-null');
      assert.match(await stage.innerText(),/No output/);
      await open('step:convert:0');
      assert(await root.locator('[data-rgx-rule="0"]').evaluate(d=>d.open));
      await root.locator('[data-rgx-close]').press('Enter');
    });
  });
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
      assert.equal(await page.locator('.rgx-path [data-rgx-current]').first().getAttribute('data-rgx-endpoint'),'input/5');
      await open('step:format');assert.equal(await page.locator('.rgx-stage').getAttribute('data-pose'),'step');
      await open('question:omitted');await open('question:omitted');
      assert.equal(await page.locator('[aria-selected=true]').getAttribute('data-rgx-tab'),'account');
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
        ['rgx-change','question:omitted','true'],['rgx-close','question:omitted','false']]);
      await page.evaluate(()=>history.back());await page.waitForFunction(h=>location.hash===h,hash);
      assert.equal(await shown(),'false');await page.reload();assert.equal(await shown(),'false');
      await page.evaluate(()=>{location.hash='part=step%3Aformat'});
      await page.waitForFunction(()=>chain.querySelector('.rgx-stage')?.dataset.pose==='step');
    });
  });
  await t.test('a full-width tall figure leaves page scrolling and outside focus alone',async()=>{
    await withClosed(await browser.newPage({viewport:{width:700,height:390}}),async page=>{
      const parts=['','input/5','file:input','element:input/5','step:format','step:format:0',
        'filter:render|question:account','question:omitted','question:difference',''];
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
      const stage=page.locator('.rgx-canvas');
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
  await t.test('a foreign fragment closes only the default root without moving the reader',async()=>{
    await withClosed(await browser.newPage({viewport:{width:1000,height:700}}),async page=>{
      await page.goto(hosted+'?mixed');await page.evaluate(()=>{
        chain.rgxExplorer.open('');defaultChain.rgxExplorer.open('question:account');hostButton.focus({preventScroll:true});
        document.body.style.paddingBottom='100vh';scrollTo(0,100);defaultChain.dataset.closes='0';defaultChain.addEventListener('rgx-close',()=>defaultChain.dataset.closes++);location.hash='part=question%3Aomitted';
      });
      await page.waitForFunction(()=>!defaultChain.querySelector('dialog[open]')&&!!chain.querySelector('[data-rgx-tab=account][aria-selected=true]'));
      assert.deepEqual(await page.evaluate(()=>[+defaultChain.dataset.closes,document.activeElement===hostButton,scrollY]),[1,true,100]);
    });
  });
  for(const host of [true,false])await t.test(`${host?'Hosted':'Default'} places follow Back, Forward and reload`,async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      const address=part=>(host?'#part=':'#chain~explore~')+encodeURIComponent(part);
      await page.goto(hosted+(host?'?history':'?component')+address('element:input/1'));
      const current=()=>page.evaluate(()=>[chain.rgxExplorer.state.selection?.cell?.id,chain.querySelector('.rgx-stage')?.dataset.pose]);
      assert.deepEqual(await current(),['input/1','artifact']);
      await page.evaluate(()=>{history.pushState(null,'',location.href);chain.querySelector('[data-cell="input/3"]').click()});
      const reached=id=>page.waitForFunction(id=>chain.rgxExplorer.state.selection?.cell?.id===id,id);
      await reached('input/3');assert.equal(await page.evaluate(()=>location.hash),address('element:input/3'));
      await page.evaluate(()=>history.back());await reached('input/1');
      assert.deepEqual(await current(),['input/1','artifact']);
      await page.evaluate(()=>history.forward());await reached('input/3');await page.reload();await reached('input/3');
      assert.deepEqual(await current(),['input/3','artifact']);assert.equal(await page.evaluate(()=>location.hash),address('element:input/3'));
      if(!host){
        await page.evaluate(()=>{location.hash='article'});await page.waitForFunction(()=>!chain.querySelector('dialog[open]'));
        await page.evaluate(()=>history.back());await reached('input/3');
      }
    });
  });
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
  await t.test('Escape steps back in the explorer, then leaves full screen with the explorer open', async()=>{
    await withClosed(await browser.newPage({viewport:{width:1440,height:900},reducedMotion:'reduce'}),async page=>{
      for(const expandFirst of [false,true]){
        await page.goto(pathToFileURL(resolve(paths[2])).href);
        // Use the window-filling layer so the browser delivers Escape to the page.
        await page.evaluate(()=>Object.defineProperty(document,'fullscreenEnabled',{value:false}) && true);
        const reader=page.locator('.rgs-reader').first(),control=reader.locator('.rg-full-control');
        const open=()=>reader.locator('[data-rgx-entry]').press('Enter');
        await rememberInert(page);
        if(!expandFirst)await open();
        await control.press('Enter');
        await page.waitForFunction(()=>document.querySelector('[data-rg-full="layer"]'));
        if(expandFirst)await open();
        await reader.locator('[data-rgx-tab=account]').press('Enter');
        await page.keyboard.press('Escape');
        assert.equal(await reader.getAttribute('data-rg-full'),'layer');
        assert.equal(await reader.locator('.rgx-stage').getAttribute('data-pose'),'overview');
        await page.keyboard.press('Escape');
        await released(page,control);
        assert.ok(await reader.locator('.rgx-dialog[open]').isVisible());
        await page.keyboard.press('Escape');
        assert.equal(await reader.locator('.rgx-dialog[open]').count(),0);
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
      // Escape dismisses the step first. Exit full screen with the step still open.
      await control.press('Enter');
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
            assert.equal(await first('.rgv-context-row').count(),0);
            assert.ok(await first(`${node}[data-selected]`).count());
            assert.equal(await page.evaluate(()=>scrollY),positions.at(-1),'Selection moved the page');
            await capture(offset>0?'detail-upper':'detail-lower',null);
            await page.keyboard.down('Escape'); await page.keyboard.up('Escape'); await settled();
          }
          assert.ok(Math.abs(positions[1]-positions[0])>100,'Expected distinct article positions');
        }
        await key(node,'Enter');
        assert.equal(await first('.rgd-focus-cue').count(),0);
        await capture('detail');
        const selectedNode=()=>first(`${node}[data-selected]`);
        // Selecting the same node again must survive a browser-initiated exit.
        await fullScreen('book',host,()=>selectedNode().getAttribute('data-node'),()=>selectedNode().click());
        const inside=()=>first(`${node}[data-selected]`).evaluate(e=>{
          const r=e.getBoundingClientRect(),p=e.closest('.rgv-viewport').getBoundingClientRect();
          return r.left>=p.left-1 && r.top>=p.top-1 && r.right<=p.right+1 && r.bottom<=p.bottom+1;
        });
        if(width===390) {
          assert.ok(await inside(),'Selected component outside resized pane');
          assert.ok(await first('svg [data-relation-focus]').count());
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
        await key('a[data-node="renderer"]','Shift+Enter');
        await click('.rgd-location > .rgd-up:not([data-rgd-idle])');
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
        if(width===1440)assert.ok(await first('[aria-label="Zoom in"]').count(),'Zoom stays in the article-width bar');
        await closeCoverage.press('Enter');
        assert.deepEqual((await surface()).bounds,openGeometry.bounds);
        assert.ok(await root.evaluate((r,w)=>{const bs=[...r.querySelector('.rgs-switch').children].map(b=>b.getBoundingClientRect());return bs.every(b=>b.height===bs[0].height && b.y===bs[0].y && (w!==1440 || b.height<=2.5*parseFloat(getComputedStyle(document.documentElement).fontSize)));},width));
        await first('[data-rgx-entry]').press('Enter');assert.deepEqual((await surface()).bounds,openGeometry.bounds);
        const choose=async key=>{await first(`[data-rgx-tab="${key}"]`).press('Enter');await settled();};
        await first('[data-rgx-tab=account]').press('ArrowRight');
        assert.equal(await first('[aria-selected=true]').getAttribute('data-rgx-tab'),'difference');
        const find=first('.rgx-bar input');
        await find.fill('input/5');await find.press('Enter');
        const revision=await first('.rgx-path').evaluate(b=>[...new Set([...b.querySelectorAll('.rgx-element')].map(e=>e.dataset.rgxEndpoint))]);
        assert.deepEqual(revision,['input/5','formatted/5','toml/5','rebuilt/5','report/2']);
        await first('[data-rgx-endpoint="formatted/5"]').press('Enter');
        assert.equal(await first('.rgx-element[data-rgx-current]').evaluate(e=>e.dataset.rgxEndpoint),'formatted/5');
        await page.keyboard.press('Escape');
        assert.equal(await find.evaluate(e=>e.value),'input/5');
        for(const expanded of [false,true]){
          if(expanded){
            // Firefox takes Escape in native full screen. Use the layer so the explorer receives it.
            if(gecko)await page.evaluate(()=>{Object.defineProperty(document,'fullscreenEnabled',{value:false});});
            await first('.rgx-bar .rg-full-control').press('Enter');
            await page.waitForFunction(()=>!!document.querySelector('[data-rg-full]'));
          }
          for(const k of ['account','difference','trace','space']){
            await choose(k);assert.deepEqual(await root.evaluate(questionEvidence,k),[],k);
          }
          await first('.rgx-stage').press('Home');await page.keyboard.press('Enter');
          assert.equal(await first('.rgx-stage').getAttribute('data-pose'),'artifact');
          await page.keyboard.press('Escape');
          if(expanded){
            assert.equal(await first('.rgx-stage').getAttribute('data-pose'),'overview');
            await first('.rgx-bar .rg-full-control').press('Enter');
            await page.waitForFunction(()=>!document.querySelector('[data-rg-full]'));
          }
        }
        await click('[data-rgx-close]');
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
  await t.test('landing typography with motion enabled',async t=>{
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
    });
  });
});
