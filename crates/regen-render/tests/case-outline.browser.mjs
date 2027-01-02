// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';

export async function caseLabels(page, url) {
  await page.goto(url);
  for (const width of [320,358,390]) {
    await page.setViewportSize({width,height:844});
    const result = await page.evaluate(async () => {
      const frame = document.querySelector('.rgd-case-frame');
      for (let n=frame;n;n=n.parentElement) if (n.matches('details')) n.open=true;
      const control = name => frame.querySelector(`[data-case-control="${name}"]`)?.click();
      // The case key reads in the Key panel; one outline button opens every branch.
      control('Outline'); control('Open all'); if (frame.querySelector('.rgd-key-panel').hidden) frame.querySelector('.rgd-location > .rgd-key').click();
      await document.fonts.ready;
      const mismatches=[];
      function compare(pair) {
        const mark=pair.querySelector('b,svg').getBoundingClientRect();
        const word=[...pair.childNodes].find(n=>n.nodeType===3 && n.textContent.trim());
        const offset=word.textContent.search(/\S/), range=document.createRange();
        range.setStart(word,offset); range.setEnd(word,offset+1);
        const glyph=range.getBoundingClientRect();
        if (!mark.height || !glyph.height || glyph.top>=mark.bottom || mark.top>=glyph.bottom)
          mismatches.push(pair.textContent.trim());
      }
      frame.querySelectorAll('.rgd-case-row :is(.rgd-case-kind,.rgd-case-state),[data-case-key]').forEach(compare);
      // Inspect the real heading once per distinct combination: the details row has less room than the outline.
      const rows=new Map();
      for(const row of frame.querySelectorAll('[data-case-node]')) rows.set(row.dataset.caseType+' '+row.dataset.caseStates,row);
      for(const row of rows.values()) {
        control('Outline'); row.querySelector('.rgd-case-row').click(); control('Diagram');
        const visible=()=>frame.querySelector('.rgd-view:not([hidden])');
        const face=()=>[...visible().querySelectorAll(`[data-node="${row.dataset.caseNode}"]`)].find(n=>n.getBoundingClientRect().width);
        const select=()=>face().dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));
        const parent=visible();
        select();
        // A linked goal opens its own view. Inspect its face in that view.
        if(parent.hidden)select();
        const view=visible(),node=face();
        view.querySelector('.rgv-show-details:not([hidden])')?.click();
        const pairs=view.querySelectorAll('.rgd-focus-heading :is(.rgd-case-kind,.rgd-case-state)');
        if (!pairs.length) mismatches.push(row.dataset.caseNode+' missing heading');
        pairs.forEach(compare);
        for (const state of node.querySelectorAll('[data-rgd-state]')) {
          // SVG node faces pair the status mark with the identifier, not a repeated status word.
          const mark=state.getBoundingClientRect(), id=node.querySelector('.rgd-label').getBoundingClientRect();
          if (!mark.height || id.top>=mark.bottom || mark.top>=id.bottom) mismatches.push(row.dataset.caseNode+' face');
        }
      }
      return {combinations:rows.size,mismatches};
    });
    assert.ok(result.combinations>0); assert.deepEqual(result.mismatches,[],`${width}px case labels`);
  }
}

export async function readCase(page,url,width,theme){
  await page.goto(url);
  const control=name=>page.locator(`[data-case-control="${name}"]`);
  const click=async item=>{await item.scrollIntoViewIfNeeded();await item.click();};
  const view=page.locator('.rgd-view:not([hidden])'), track=view.locator('.rgv-viewport');
  const node=id=>view.locator(`.rgd-svg [data-node="${id}"]`).filter({visible:true});
  const geometry=n=>{
    const track=n.closest('.rgv-viewport').getBoundingClientRect(), box=n.getBoundingClientRect(), name=n.querySelector('.rgd-name');
    return {inside:box.left>=track.left && box.right<=track.right && box.top>=track.top && box.bottom<=track.bottom,
      visible:box.left<track.right && box.right>track.left && box.top<track.bottom && box.bottom>track.top,
      below:track.bottom-box.bottom, font:parseFloat(getComputedStyle(name).fontSize)*name.getScreenCTM().a};
  };
  const root=page.locator('[data-case-node="G1"] > details > summary');
  await page.evaluate(theme=>{document.documentElement.dataset.theme=theme;for(let n=document.querySelector('.rgd-case-frame');n;n=n.parentElement)if(n.matches('details'))n.open=true;},theme);
  assert.equal(await page.locator('.rgd-case-frame').getAttribute('data-case-mode'),'outline');
  const visible=id=>page.locator(`[data-case-node="${id}"] .rgd-case-row`).first().evaluate(n=>n.checkVisibility()&&n.getBoundingClientRect().height>=44);
  await click(control('Diagram'));
  const top=await node('G1').evaluate(geometry);
  const offset=await track.evaluate(n=>n.scrollTop);
  // Firefox reports fractional scroll positions even at the opening pixel.
  assert(top.inside && top.font>=12 && Math.abs(offset)<=.5,`opening goal starts at the top at reading size: ${JSON.stringify({...top,offset})}`);
  // The one Key in the top bar shows the shown view's line styles beside the case key.
  const about=page.locator('.rgd-case-frame .rgd-location > .rgd-key'), key=page.locator('.rgd-case-frame .rgd-key-panel');
  await about.scrollIntoViewIfNeeded();
  const box=()=>track.boundingBox(); const atRest=await box();
  await about.press('Enter'); assert(await key.evaluate(n=>!n.hidden && n.querySelector('[data-rgd-key-for]:not([hidden]) .rgd-about-key li') && !n.querySelector('.rgd-about-key :is(button,a)')));
  assert.deepEqual(await box(),atRest); await about.press('Escape');assert(await key.evaluate(n=>n.hidden));
  await click(about);await track.scrollIntoViewIfNeeded(); const bg=await box();await page.mouse.move(bg.x+3,bg.y+3);await page.mouse.down();await page.mouse.up();assert(await key.evaluate(n=>n.hidden));
  // The Supported check mark spans the icon horizontally.
  assert(await node('G1').evaluate(n=>!n.querySelector('.rgd-technical') && n.querySelector('.rgd-label').textContent==='G1' &&
    n.querySelector('.rgd-status-mark[data-rgd-state="Supported"]').getBoundingClientRect().width>=14));
  // A status mark names itself in the inspector heading, never in a box over the drawing.
  await node('G1').locator('[data-rgd-state]').hover();assert(await node('G1').evaluate(()=>[...document.querySelectorAll('[role="tooltip"]')].every(t=>!t.checkVisibility())));
  await track.press('Tab'); assert(await node('G1').evaluate(n=>n===document.activeElement && [...document.querySelectorAll('[role="tooltip"]')].every(t=>!t.checkVisibility())));
  await node('G1').press('Enter');
  assert(await node('G1').evaluate(n=>n.closest('.rgd-view').querySelector('.rgd-focus-meta').textContent.includes(n.querySelector('[data-rgd-state]').dataset.rgdState)));
  const split=view.locator('.rgv-separator'),frame=view.locator('.rgv-workspace');const framed=await frame.boundingBox();
  assert.equal(await view.locator('[data-rgd-action="clear"]').getAttribute('aria-label'),'Close details');
  const size=async()=>Number(await split.getAttribute('aria-valuenow'));const def=await size();
  await split.press('End');assert.equal(await size(),Number(await split.getAttribute('aria-valuemax')));
  await split.press('Enter');assert(Math.abs(await size()-def)<=1);await split.press('End');
  if(await split.evaluate(()=>matchMedia('(pointer:coarse)').matches)){const box=await split.boundingBox();assert(Math.min(box.width,box.height)>=24);}
  // The dock lies over the drawing's edge that leaves the selection in view: the arrow and the drag
  // pointing out of the drawing shrink it.
  const side=(await split.getAttribute('aria-orientation'))==='vertical',edge=await frame.getAttribute('data-rgv-dock-side');
  const away=side?(edge==='left'?-1:1):(edge==='top'?-1:1),shrink=side?(away>0?'ArrowRight':'ArrowLeft'):(away>0?'ArrowDown':'ArrowUp');
  await split.press(shrink);const prior=await size();
  const handle=await split.boundingBox(),sx=handle.x+handle.width/2,sy=handle.y+handle.height/2;
  await page.mouse.move(sx,sy); await page.mouse.down(); await page.mouse.move(sx+(side?24*away:0),sy+(side?0:24*away));await page.mouse.up();
  assert(Math.abs(await size()-(prior-24))<=1);assert.deepEqual(await frame.boundingBox(),framed);
  await split.click();await split.click();const restored=await size();assert(Math.abs(restored-def)<=1,`restored ${restored}, default ${def}`);
  // Home sets the smallest open size, which the separator reports as its minimum; the next step down closes.
  await split.press('Home');assert(Math.abs(await size()-Number(await split.getAttribute('aria-valuemin')))<=1);assert(await node('G1').evaluate(n=>n.hasAttribute('data-selected')));
  // Restoring the default size chooses the panel's place again: read its edge before the last step.
  const column=(await split.getAttribute('aria-orientation'))==='vertical',last=await frame.getAttribute('data-rgv-dock-side');
  await split.press(column?(last==='left'?'ArrowLeft':'ArrowRight'):(last==='top'?'ArrowUp':'ArrowDown'));
  assert(await node('G1').evaluate(n=>!n.hasAttribute('data-selected')));assert.deepEqual(await frame.boundingBox(),framed);
  await click(control('Outline'));
  assert(await visible('G1')&&await visible('S1')&&!await visible('Sn3'));
  await click(root);assert(!await visible('S1'));await root.press('Enter');assert(await visible('S1'));
  await click(control('Open all'));assert(await visible('Sn3'));
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth && [...document.querySelectorAll('.rgd-case-statement')].every(n=>n.scrollWidth<=n.clientWidth+1)));
  await control('Close all').press('Enter');assert(!await visible('S1'));
  await page.goto(`${url}#doc-diagram-1-view-regen-v4-node-Sn3`);
  await page.waitForFunction(()=>document.activeElement?.closest('[data-case-node]')?.dataset.caseNode==='Sn3');
  assert(await visible('Sn3'));
  assert.equal(await page.locator('.rgd-case-row[aria-current="true"]').getAttribute('id'), 'doc-diagram-1-view-regen-v4-node-Sn3-row');
  await click(page.locator('.rgd-case-frame .rgd-location > .rgd-key'));
  assert.deepEqual(await page.evaluate(()=>[...document.querySelectorAll('.rgd-case-key>div')].map(group=>
    [group.querySelector('strong').textContent,...[...group.querySelectorAll('button')].map(b=>b.dataset.caseKey)])),
    [['Status','Supported','Challenged'],['Challenges','Defeated challenge'],
      ['Element types','Assumption','Context','Goal','Solution','Strategy']]);
  const members=selector=>page.evaluate(selector=>[...document.querySelectorAll(selector)].map(row=>row.dataset.caseNode).sort(),selector);
  const matches=()=>members('[data-case-node][data-case-match]');
  await click(page.locator('[data-case-key="Supported"]'));
  const challenges=['CG1','CG2','CG3'];
  assert.deepEqual(await members('[data-case-states="Challenged|Defeated challenge"]'),challenges);
  assert.deepEqual(await matches(),(await members('[data-case-node]')).filter(id=>!challenges.includes(id)));
  await click(page.locator('.rgd-case-frame .rgd-location > .rgd-key'));
  const solutionKey=page.locator('[data-case-key="Solution"]');
  await solutionKey.scrollIntoViewIfNeeded();
  assert(await solutionKey.evaluate(n=>{const k=n.closest('details'), b=n.getBoundingClientRect();return b.top>=k.getBoundingClientRect().top && b.bottom<=k.getBoundingClientRect().bottom;}));
  await click(solutionKey);
  const solutions=await members('[data-case-node][data-case-type="Solution"]');
  assert(solutions.includes('Sn3') && solutions.includes('Sn40'));
  assert.deepEqual(await matches(),solutions);
  await click(control('Diagram'));
  assert.equal(await view.locator('.rgd-about').count(),0,'the case key belongs in the shared toolbar');
  const selected=node('Sn3'), solution=await selected.evaluate(geometry);
  assert.notEqual(await selected.getAttribute('data-selected'),null);
  assert(solution.inside && solution.font>=12,'the whole selected solution at reading size');
  assert(solution.below<=10 || (await node('G2').evaluate(geometry)).visible,'use the remaining height toward the supporting goal');
  const panel=view.locator('.rgd-focus-cue'), close=panel.locator('button[data-rgd-action="clear"]');
  assert.equal(await panel.locator('[data-rgd-direction]').count(),0);
  const neighbour = view.locator('.rgd-more .rgd-focus-relations a[data-rgd-select-id="G2"]');
  const statement = await view.locator('[data-detail-node="G2"] [data-rgd-statement]').evaluate(n=>n.textContent);
  assert.equal(await neighbour.locator('.rgd-focus-target').evaluate(n=>n.textContent), statement);
  assert.equal(await neighbour.getAttribute('title'), statement);
  assert((await neighbour.getAttribute('aria-label')).includes(statement));
  assert.equal(await neighbour.locator('.rgd-focus-relation').evaluate(n=>n.textContent), 'supported by');
  assert.equal(await panel.evaluate(n=>n.checkVisibility()),width!==390);
  if(width===1440){
    // Below 16rem of content width the inspector puts type and status below the identifier.
    assert(await panel.evaluate(n=>{
      const h=n.querySelector('.rgd-focus-heading'), [id,meta,close]=[...h.children].map(c=>c.getBoundingClientRect());
      const narrow=h.clientWidth<16*parseFloat(getComputedStyle(document.documentElement).fontSize);
      const aligned=narrow ? meta.top>=id.bottom : meta.top<id.bottom && id.top<meta.bottom;
      return aligned && id.top<close.bottom && close.top<id.bottom && meta.right<=close.left && n.scrollHeight<=n.clientHeight+1;
    }),'the solution heading fits beside the close button');
  }
  if(width===390){
    assert(await track.evaluate(n=>{
      const f=n.closest('.rgd-case-frame'), bar=f.querySelector('.rgd-location');
      const css=getComputedStyle(bar), row=bar.clientHeight-parseFloat(css.paddingTop)-parseFloat(css.paddingBottom);
      // One row: the mode buttons (40px in a frame below 392px) sit in the bar's single 44px row.
      const modes=bar.querySelector('.rgd-case-modes').offsetHeight;
      return modes<=row && row<2*modes && n.clientHeight>=.55*f.clientHeight;
    }),'one toolbar row; the track takes most of the frame');
    for(const keyboard of [false,true]){
      const height=await track.evaluate(n=>n.clientHeight);
      if(keyboard)await selected.press('Enter');else await click(selected);
      assert(await panel.evaluate(n=>n.checkVisibility() && n.contains(document.activeElement)));
      assert(await track.evaluate((n,h)=>n.clientHeight<h,height), 'details reserve their own track');
      assert(await selected.evaluate(n=>{const r=n.getBoundingClientRect(),d=n.closest('.rgd-view').querySelector('.rgv-context-row').getBoundingClientRect();return r.bottom<=d.top+.5 || r.top>=d.bottom-.5;}),'open details leave the selected solution in sight');
      if(keyboard)await close.press('Enter');else await click(close);
      assert(!await panel.evaluate(n=>n.checkVisibility()));
      assert(await selected.evaluate(n=>!n.hasAttribute('data-selected') && n===document.activeElement));
    }
  }
  for(const id of ['Sn40','Sn3']){
    // The drawing address lands on the canvas. A record address opens its source.
    await node(id).evaluate(anchor=>{location.hash=anchor.id;});
    await page.waitForFunction(id=>document.activeElement?.closest('svg [data-selected]')?.dataset.node===id,id);
    const box=await node(id).evaluate(geometry);assert(box.inside && box.font>=12);
    if (width!==390) await view.evaluate(v=>v.querySelector('.rgv-show-details:not([hidden])')?.click());
    assert.equal(await panel.evaluate(n=>n.checkVisibility()),width!==390);
    if(id==='Sn40')assert((await node('G2').evaluate(geometry)).visible,'the supported goal appears when within reach');
  }
  assert.deepEqual(await page.evaluate(()=>[...new Set([...document.querySelectorAll('svg [data-node][data-case-match]')].map(n=>n.dataset.node))].sort()),solutions);
  await click(control('Outline'));assert(await visible('Sn3'));
  assert.equal(await page.evaluate(()=>document.activeElement.closest('[data-case-node]')?.dataset.caseNode),'Sn3');
  await click(page.locator('.rgd-case-frame .rgd-location > .rgd-key'));await click(solutionKey);
  assert.equal(await page.evaluate(()=>document.querySelectorAll('[data-case-match]').length),0);
}
