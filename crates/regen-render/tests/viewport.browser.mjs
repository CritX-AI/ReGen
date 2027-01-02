// SPDX-License-Identifier: Apache-2.0
// Run on a fresh, visible, natively generated page containing two mounted
// DiagramBooks and one exploration scene. No fabricated SVG, paint or backend.
const require = (condition, message) => { if (!condition) throw new Error(message); };
const all = (root, selector) => [...root.querySelectorAll(selector)];
async function settled() {
  require(!document.hidden, 'The real browser fixture must be visible.');
  await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(new Error('Browser fixture did not settle.')), 3000);
    requestAnimationFrame(() => requestAnimationFrame(() => { clearTimeout(timeout); resolve(); }));
  });
}
async function click(target) {
  require(target && !target.disabled, 'An enabled native fixture control is required.');
  target.dispatchEvent(new MouseEvent('click', {bubbles:true, cancelable:true, button:0, view:window}));
  await settled();
}
function activeView(book) {
  const view = all(book, '.rgd-view').find(view => !view.hidden);
  require(view, 'A visible native diagram view is required.'); return view;
}
function camera(view) {
  const host = view.matches('.rge-exploration') ? view.querySelector('.rge-viewport') : view.querySelector('.rgd-scroll');
  require(host?.regenViewport, 'The actual shared camera must be mounted.'); return host;
}
// Zoom controls carry their action as an accessible name; some show only a glyph.
// A reader's frame names its camera actions by what they do.
const frameNames = {'Fit view':'Fit the whole drawing','Reset view':'Back to the opening view'};
function button(view, label) {
  if (view.querySelector('.rgv-workspace[data-rgv-frame]')) label = frameNames[label] || label;
  return all(view, '.rgv-tools button').find(button => (button.getAttribute('aria-label') || button.textContent) === label);
}
// A view may carry several arrangements of itself; the page width shows one.
function drawing(view) {
  const shown = all(view, 'svg.rgd-svg').filter(candidate => getComputedStyle(candidate).display !== 'none');
  require(shown.length === 1, `Exactly one arrangement of a view must be on show, found ${shown.length}.`); return shown[0];
}
// The opening camera and the inspector both aim at names a reader can read in place.
function readable(view, host) {
  const frame=host.getBoundingClientRect(),labels=all(drawing(view),'[data-node][data-selected] text.rgd-name').map(label=>label.getBoundingClientRect());
  require(labels.length && labels.every(label=>label.height>=11),'Selected primary labels remain too small to read.');
  require(labels.every(label=>label.left>=frame.left-1 && label.right<=frame.right+1 && label.top>=frame.top-1 && label.bottom<=frame.bottom+1),'The selected component is outside its canvas.');
  return labels.map(label=>label.height);
}
async function option(view, name, value) {
  const field = all(view, '[data-rgv-option]').find(field => field.dataset.rgvOption === name);
  require(field && !field.disabled, `Native reader option ${name} is required.`);
  if (field.tagName === 'SELECT') field.value = value; else field.checked = value;
  field.dispatchEvent(new Event('change', {bubbles:true})); await settled();
}
function sameCamera(host, before, after) {
  require(Math.abs(before.zoom-after.zoom)<1e-9, `Retained zoom changed: ${before.zoom} -> ${after.zoom}.`);
  const world = all(host, 'svg.rgd-svg').find(candidate => getComputedStyle(candidate).display !== 'none')?.viewBox.baseVal;
  const scene = host.querySelector('[data-rge-canvas]')?.dataset.rgeCanvas.split(/[\s,]+/).map(Number);
  require(world || scene?.length===2, 'Native world dimensions are required.');
  const fit = Math.min(host.clientWidth/(world?.width || scene[0]),host.clientHeight/(world?.height || scene[1]));
  require(before.center.every((value,index)=>Math.abs(value-after.center[index])*fit*before.zoom<=2), 'Retained camera center moved by more than two physical pixels.');
}
async function changeZoom(view) {
  const control = button(view,'Zoom in');
  await click(control && !control.disabled ? control : button(view,'Zoom out'));
}
async function back() {
  await new Promise((resolve,reject) => {
    const timeout = setTimeout(() => { removeEventListener('popstate', restored); reject(new Error('Native browser Back did not complete.')); },3000);
    function restored() { clearTimeout(timeout); resolve(); }
    addEventListener('popstate',restored,{once:true}); history.back();
  });
  await settled();
}
function childNode(view) {
  const record = all(view,'[data-detail-node]').find(record=>record.querySelector('[data-rgd-child]'));
  const node = record && all(drawing(view),'[data-node]').find(node=>node.dataset.node===record.dataset.detailNode);
  require(node, 'The native fixture needs a component with a real child view.'); return node;
}
export async function retainedFocusCamera(book) {
  require(book?.hasAttribute('data-rgd-mounted'), 'A mounted native DiagramBook is required.');
  const view=activeView(book),host=camera(view),node=childNode(view),results=[];
  await option(view,'framing','focus');
  for (const navigation of ['breadcrumb','browser-back']) {
    await changeZoom(view);
    const before=host.regenViewport.snapshot();
    await click(node);
    require(activeView(book)!==view,'Child navigation did not enter another native view.');
    if(navigation==='breadcrumb'){
      await click(book.querySelector('.rgd-view-picker > summary'));
      await click(all(book,'.rgd-breadcrumbs a').find(link=>link.hash===`#${view.id}`));
    }
    else await back();
    require(activeView(book)===view,'Native return did not restore its parent view.');
    const after=host.regenViewport.snapshot(); sameCamera(host,before,after);
    results.push({navigation,before,after});
  }
  return {name:'focus-framing-retained-camera',results};
}
export async function relationshipKeyboardReturn(book) {
  const view=activeView(book),records=view.querySelector('.rgd-source-records');
  require(records,'Complete native source records are required.');
  if(records.open)await click(records.querySelector(':scope > summary'));
  const edge=drawing(view).querySelector('a[data-rgd-select-kind="edge"][data-rgd-select-id]');
  require(edge,'A focusable native relationship anchor is required.');
  edge.focus({preventScroll:true});
  require(document.activeElement===edge,'Native relationship did not receive keyboard focus.');
  edge.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true})); await settled();
  require(!records.open && view.querySelector('svg [data-selected]'),'Enter must select without opening source records.');
  edge.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',shiftKey:true,bubbles:true,cancelable:true})); await settled();
  require(records.open,'Shift+Enter on the native relationship anchor did not open its full record.');
  await click(records.querySelector('[data-rgd-action="return"]'));
  const returned=document.activeElement;
  require(!records.open && returned?.closest('svg.rgd-svg') && returned.dataset.rgdSelectKind==='edge'
    && returned.dataset.rgdSelectId===edge.dataset.rgdSelectId,'Return did not restore focus to the selected native relationship.');
  returned.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',shiftKey:true,bubbles:true,cancelable:true})); await settled();
  require(records.open,'Returned relationship did not retain working detail navigation.');
  document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true})); await settled();
  require(!records.open && document.activeElement?.dataset.rgdSelectId===edge.dataset.rgdSelectId,'Escape did not return relationship focus.');
  return {name:'relationship-enter-return-escape',relationship:edge.dataset.rgdSelectId};
}
export async function overviewSceneSelection(scene) {
  require(scene?.dataset.rgeReady==='true','A mounted native exploration scene is required.');
  const host=camera(scene),markers=all(scene,'[data-rge-point]');
  const initial=markers.find(marker=>marker.hasAttribute('aria-current'));
  const marker=markers.find(marker=>marker!==initial);
  require(markers.length>=2 && marker,'The fresh native scene needs at least two inspectable anchors.');
  await option(scene,'framing','overview'); await click(scene.querySelector('[data-rge-overview]'));
  const before=host.regenViewport.snapshot(); require(before.zoom===1,'Scene fixture must start fitted.');
  await click(marker); const after=host.regenViewport.snapshot(); sameCamera(host,before,after);
  require(marker.getAttribute('aria-current')==='location','Scene selection was not applied.');
  return {name:'overview-visible-scene-anchor',anchor:marker.hash,before,after};
}
export async function foreignBookCameraHistory(book,otherBook) {
  require(book!==otherBook && otherBook?.hasAttribute('data-rgd-mounted'),'Two distinct native books are required.');
  const other=activeView(otherBook),host=camera(other);
  await option(other,'framing','overview'); await click(button(other,'Fit view')); await click(button(other,'Zoom in'));
  const before=host.regenViewport.snapshot(); require(Math.abs(before.zoom-1.25)<1e-9,'Other book must retain a real 125% camera.');
  const view=activeView(book); await click(childNode(view));
  require(book.contains(document.getElementById(decodeURIComponent(location.hash.slice(1)))),'The pushed fragment must belong to the first book.');
  await click(button(other,'Zoom in')); const changed=host.regenViewport.snapshot();
  require(changed.zoom>before.zoom,'The second entry must contain a different other-book camera.');
  await back(); const after=host.regenViewport.snapshot(); sameCamera(host,before,after);
  require(!otherBook.contains(document.activeElement),'Foreign-fragment replay stole focus into the other book.');
  return {name:'foreign-book-scoped-camera-back',before,changed,after};
}
export async function selectionStaysOnCanvas(book) {
  const view=activeView(book),host=camera(view),records=view.querySelector('.rgd-source-records');
  const node=all(drawing(view),'[data-node]').find(node=>{
    const detail=all(view,'[data-detail-node]').find(detail=>detail.dataset.detailNode===node.dataset.node);
    return detail && !detail.querySelector('[data-rgd-child]');
  });
  require(node && records,'A native leaf component and complete source are required.');
  require(view.querySelector('.rgd-focus-cue').hidden && !view.querySelector('.rgd-more').open,'A diagram must open on its canvas alone.');
  await click(button(view,'Fit view'));
  if(records.open)await click(records.querySelector(':scope > summary'));
  const position=[scrollX,scrollY],before=host.regenViewport.snapshot();
  // Everything after the figure must stay where it is when the inspector opens.
  const place=()=>[document.documentElement.scrollHeight,book.getBoundingClientRect().bottom+scrollY],settledPlace=place();
  await click(node);
  require(Math.abs(scrollY-position[1])<1 && Math.abs(scrollX-position[0])<1,'Selecting a component moved the page away from its canvas.');
  require(place().every((value,index)=>Math.abs(value-settledPlace[index])<1),'Selecting a component moved the content below its canvas.');
  require(host.regenViewport.snapshot().zoom>=before.zoom,'Selecting a component zoomed away from it.');
  readable(view,host);
  require(view.querySelector('.rgd-focus-cue').hidden && node.hasAttribute('data-selected'),'An ordinary selection must stay on the drawing.');
  require(!records.open,'A first click exposed deep source records.');
  const target=document.getElementById(location.hash.slice(1));
  require(target?.closest('svg.rgd-svg'),'A normal reading selection points at off-canvas metadata.');
  for (const detail of [1,2]) node.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true,button:0,detail,view:window}));await settled();
  require(!records.open,'Double-clicking a leaf component must stay on the canvas rather than opening source records.');
  await click(view.querySelector('.rgd-more > summary'));
  await click(records.querySelector(':scope > summary'));
  require(records.open,'Explicit source-records disclosure did not open.');
  await click(records.querySelector('[data-rgd-action="return"]'));
  require(!records.open && Math.abs(scrollY-position[1])<1,'Return from detail did not restore the reading position.');
  return {name:'content-first-selection',node:node.dataset.node,before,after:host.regenViewport.snapshot(),position};
}
export async function componentPickerFocus(book) {
  const view=activeView(book),host=camera(view),record=view.querySelector('[data-detail-node]');
  const entry=drawing(view).querySelector('a[data-node][tabindex="0"]');
  require(entry && record,'The drawing needs a keyboard entry.');
  await option(view,'framing','focus'); await click(button(view,'Fit view'));
  const position=[scrollX,scrollY]; entry.focus({preventScroll:true});
  entry.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));await settled();
  const focused=host.regenViewport.snapshot();
  require(activeView(book)===view,'Component selection entered a child view without a separate navigation action.');
  require(scrollX===position[0] && scrollY===position[1],'Component selection scrolled the document.');
  require(document.activeElement?.closest('svg.rgd-svg')?.dataset.node===entry.dataset.node || document.activeElement?.dataset.node===entry.dataset.node,
    'Component selection did not move focus to that component on the canvas.');
  require(view.querySelector('.rgd-focus-heading > strong').textContent===view.querySelector(`[data-detail-node="${CSS.escape(entry.dataset.node)}"] summary`).textContent,
    'The selected component does not have its readable source label in the inspector.');
  require(!view.querySelector('.rgd-source-records').open,'Component selection opened deep source records.');
  // Relationship entries in the drawer return focus to the selected node.
  const next=view.querySelector('.rgd-more .rgd-focus-relations li > a[data-rgd-select-kind="node"]');
  if(next){
    await click(view.querySelector('.rgd-more > summary'));
    const target=next.dataset.rgdSelectId; await click(next);
    require(view.querySelector('svg [data-node][data-selected]')?.dataset.node===target,'A relationship entry did not select its neighbour.');
    require(document.activeElement.dataset.node===target,'Following a relationship lost the selected node.');
    readable(view,host);
  }
  await click(button(view,'Back to the opening view'));
  require(view.querySelector('.rgd-focus-cue').hidden && host.regenViewport.snapshot().home===true,'Reset did not restore the opening view.');
  return {name:'keyboard-entry-and-relationship-walk',component:entry.dataset.node,focused,position};
}
// Camera actions may change availability, never the target under the pointer.
export async function cameraControlBoxes(workspace) {
  const row=workspace.querySelector('.rgv-tools'), map=row.querySelector('.rgv-minimap');
  const boxes=()=>[...workspace.querySelectorAll('.rgv-zoom button:not([hidden]),.rgv-minimap,.rgd-about,.rg-full-control,.rgd-more>summary')].map(n=>{
    const {x,y,width,height}=n.getBoundingClientRect();
    // A narrow frame (below 328px) holds 36px targets and no map; a compact one (below 392px) 40px
    // targets and a 40px map; a full frame 44px and a 64px map.
    const least=workspace.hasAttribute('data-rgv-mapless')?36:workspace.hasAttribute('data-rgv-compact')?40:44;
    if((width<least-.5 || height<least-.5) && !(n.matches('[data-rgv-frame] .rgv-minimap') && width>=least-4.5 && height>=32))throw Error(`Undersized control: ${n.getAttribute('aria-label')}`);
    if(!n.disabled && n.checkVisibility({visibilityProperty:true}) && [x+2,x+width/2,x+width-2].some(px=>!n.contains(document.elementFromPoint(px,y+height/2))))
      throw Error(`Covered camera control: ${n.getAttribute('aria-label')}`);
    return [x,y,width,height];
  });
  const initial=JSON.stringify(boxes()), frame=map.querySelector('.rgv-map-frame');
  // A reader's frame keeps an unavailable control focusable and inert; other cameras disable it.
  const reader=workspace.hasAttribute('data-rgv-frame'),off=b=>b.disabled || b.getAttribute('aria-disabled')==='true';
  const names=reader?['Zoom in','Zoom out','Zoom in','Fit the whole drawing','Zoom in','Back to the opening view']:['Zoom in','Zoom out','Zoom in','Fit view','Zoom in','Reset view'];
  for(const name of names){
    const b=row.querySelector(`[aria-label="${name}"]`);if(name===names[5] && b.hidden)continue;
    if(off(b))throw Error(`Unavailable camera action: ${name}`);
    b.click();await new Promise(requestAnimationFrame);
    if(JSON.stringify(boxes())!==initial || row.scrollWidth>row.clientWidth)throw Error(`${name} moved or clipped a control`);
    if(name===names[3] && (!off(b) || frame.checkVisibility() || (!reader && !map.checkVisibility())))throw Error('Fit must leave the drawing alone on the map.');
    if(name==='Zoom in' && workspace.querySelector('.rgv-viewport').dataset.rgvPannable==='true' && !frame.checkVisibility())throw Error('A cropped drawing needs a visible minimap frame.');
  }
  const preference=workspace.querySelector('[data-rgv-option="minimap"]');
  for(const visible of [false,true]){
    preference.click();await new Promise(requestAnimationFrame);
    // A reader's minimap keeps its slot and shows only while part of the drawing is out of view.
    const shown=reader?map.checkVisibility({visibilityProperty:true}):map.checkVisibility();
    if(shown!==(visible && (!reader || workspace.querySelector('.rgv-viewport').dataset.rgvPannable==='true')))throw Error('Show minimap must apply even at the opening camera.');
  }
}

// Measure the command row, not the viewport: the latter also responds to selection.
export async function zoomRowHeight(root) {
  const board=root.matches('.rgx-frame'),bar=root.querySelector(board?'.rgx-bar':'.rgv-tools'),view=root.querySelector('.rgv-viewport'),camera=view?.regenViewport,prior=camera?.snapshot();
  const control=name=>bar.querySelector(`[aria-label="${name}"]`),heights=[];
  for(const name of ['Zoom out','Zoom in','Zoom out'])for(let i=0;i<20;i++){
    const b=control(name);heights.push(bar.getBoundingClientRect().height);if(!b||b.hidden||b.disabled)break;
    const drawing=root.querySelector('.rgx-graph');const before=board?drawing.getBoundingClientRect().width:camera.scale();
    b.click();await new Promise(requestAnimationFrame);if(before===(board?drawing.getBoundingClientRect().width:camera.scale()))break;
  }
  if(camera)camera.restore(prior);else control('Fit diagram').click();return heights;
}

// Exercise the actual case figure: every camera control keeps one icon form and its slot at every width.
export async function caseToolsWidths(frame) {
  const view = frame.querySelector('.rgd-view:not([hidden])');
  const row = view.querySelector('.rgv-tools'), zoom = row.querySelector('.rgv-zoom');
  const buttons = [...zoom.querySelectorAll('button')], map = row.querySelector('.rgv-minimap');
  const text = view.querySelector('.rgd-more>summary');
  const box = n => n.getBoundingClientRect();
  let height; const forms = [];
  frame.style.maxWidth = 'none'; frame.style.boxSizing = 'border-box';
  const camera=view.querySelector('.rgv-viewport').regenViewport;
  for (const width of [...Array.from({length:481}, (_, i) => 280+i), 1440]) {
    frame.style.width = `${width}px`;
    camera.refresh();
    const r = box(row), end = box(text), f = box(frame);
    const check = (ok, reason) => { if (!ok) throw new Error(`${width}px: ${reason}`); };
    check(f.width === width && r.height === (height ??= r.height), 'figure width or row height');
    const controls = [...buttons, map, text];
    const rects = controls.map(box);
    // Fixed slots from the left edge: 44px each, the minimap 8px after Reset; Text and settings at the right edge.
    // Below 392px every frame takes the compact slots: 2px padding and gap, 40px targets and a 40px map.
    // Below 328px it has no minimap and 36px targets.
    const space = view.querySelector('.rgv-workspace'), mapless = space.clientWidth < 328;
    check(space.hasAttribute('data-rgv-mapless') === mapless && space.hasAttribute('data-rgv-compact') === space.clientWidth < 392, 'width class');
    const [pad, size, gap, mapWidth] = mapless ? [2, 36, 0, 0] : space.clientWidth < 392 ? [2, 40, 2, 40] : [4, 44, 8, 64];
    rects.slice(0, 4).forEach((b, i) => check(Math.abs(b.left - (f.left + 1 + pad + size*i)) < .51 && b.width === size && b.height === size, `slot ${i} at ${b.left - f.left}`));
    if (mapless) check(!map.getClientRects().length && !map.checkVisibility(), 'no minimap below 328px');
    else check(Math.abs(rects[4].left - (rects[3].right + gap)) < .51 && rects[4].width === mapWidth && rects[4].height === 32, 'minimap slot');
    check(Math.abs(end.right - (f.right - 1 - pad)) < .51 && end.width === size && end.top >= r.top && end.bottom <= r.bottom, 'Text and settings slot');
    for (const [i, b] of rects.entries()) if (i && i < (mapless ? 4 : 5)) check(b.left >= rects[i-1].right - .02, `overlap at ${i}`);
    for (const [i, name] of ['Fit the whole drawing','Back to the opening view'].entries()) {
      const b = buttons[i+2];
      check(!b.disabled && b.tabIndex === 0 && b.getAttribute('aria-label') === name && !b.textContent.trim() && b.querySelector('svg[data-carbon]'), name);

    }
    const icons = buttons.every(b => !!box(b.querySelector('svg')).width);
    if (!forms.length || forms.at(-1).icons !== icons) forms.push({width, icons});
  }
  return {height, forms};
}
// When the world cannot fit at reading size it pans locally instead.
export async function openingViewReadable(book) {
  require(book?.hasAttribute('data-rgd-mounted'), 'A mounted native DiagramBook is required.');
  const view=activeView(book),host=camera(view),shown=drawing(view),world=shown.viewBox.baseVal,frame=host.getBoundingClientRect();
  const scale=shown.getBoundingClientRect().width/world.width,tools=view.querySelector('.rgv-tools'),map=view.querySelector('.rgv-minimap');
  const visible=element=>!!element && element.getClientRects().length>0;
  const sizes=selector=>all(shown,selector).map(text=>parseFloat(getComputedStyle(text).fontSize)*scale);
  const names=sizes('text.rgd-name'),labels=[...sizes('text.rgd-label'),...sizes('text.rgd-technical')];
  const fits = host.scrollWidth<=host.clientWidth+1 && host.scrollHeight<=host.clientHeight+1;
  require(names.every(size=>size>=11.99) && labels.every(size=>size>=10.99),`Unreadable opening view: names ${Math.min(...names)}, labels ${Math.min(...labels)}.`);
  const drawn=shown.getBoundingClientRect(),cropped=drawn.left<frame.left-.5 || drawn.right>frame.right+.5 || drawn.top<frame.top-.5 || drawn.bottom>frame.bottom+.5;
  require(visible(map) && visible(map.querySelector('.rgv-map-frame'))===cropped, 'Outline only the visible part of a cropped drawing.');
  require((button(view,'Fit the whole drawing').getAttribute('aria-disabled')==='true')===(host.regenViewport.snapshot().zoom===1), 'Fit must be available precisely when it can change the scale.');
  if (fits) {
    for (const node of all(shown,'[data-node]')) {const b=node.getBoundingClientRect(); require(b.left>=frame.left-1 && b.right<=frame.right+1 && b.top>=frame.top-1 && b.bottom<=frame.bottom+1,'A fitted component is clipped.');}
  } else require(visible(tools),'A larger world needs local navigation.');
  return {name:'opening-view-readable',fits,scale,arrangement:shown.dataset.rgdArrangement,names:Math.min(...names,Infinity),labels:Math.min(...labels,Infinity)};
}
// Ordinary selection highlights the drawing and leaves the article in place.
export async function inspectorFloats(book) {
  const view=activeView(book),shown=drawing(view),node=shown.querySelector('a.rgd-node'),cue=view.querySelector('.rgd-focus-cue');
  shown.closest('figure').scrollIntoView({block:'center',behavior:'instant'});
  require(node && cue,'A selectable native component and its detail panel are required.');
  const place=()=>[scrollX,scrollY,document.documentElement.scrollHeight],before=place();
  await click(node);
  require(cue.hidden && !view.querySelector('.rgv-context-row').checkVisibility(),'Ordinary nodes must not open a floating inspector.');
  require(place().every((value,index)=>Math.abs(value-before[index])<1),'Selection changed the page position or height.');
  const box=node.getBoundingClientRect();
  require(node.hasAttribute('data-selected') && view.querySelector('svg [data-relation-focus]'),'Missing selection or incident edge.');
  require(!cue.querySelector('[data-rgd-direction]') && view.querySelector('.rgd-more [data-rgd-direction] li'),'The text alternative must retain the relationship list.');
  node.focus({preventScroll:true});
  node.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true})); await settled();
  require(cue.hidden && !view.querySelector('svg [data-selected]'),'Escape did not clear the selection and its detail panel.');
  require(place().every((value,index)=>Math.abs(value-before[index])<1),'Closing the detail panel scrolled the page or changed its height.');
  return {name:'detail-panel',node:node.dataset.node,box:[box.left,box.top,box.width,box.height]};
}
// When the column changes width the page shows another arrangement; the camera,
// keyboard entry and selection follow it.
export async function arrangementFollowsWidth(book) {
  const view=activeView(book),host=camera(view),figure=host.closest('figure'),all_=all(view,'svg.rgd-svg');
  if(all_.length<2)return {name:'arrangement-follows-width',arrangements:all_.length};
  const first=drawing(view),node=first.querySelector('a.rgd-node'); await click(node);
  const narrowest=all_.at(-1),width=narrowest.viewBox.baseVal.width+2,previous=figure.style.width;
  figure.style.width=`${Math.ceil(width)}px`; await settled(); await settled();
  const now=drawing(view);
  require(now===narrowest,'A narrow column did not show the narrowest arrangement.');
  require(now.parentElement===first.parentElement && now.getBoundingClientRect().width>0,'The camera did not adopt the arrangement on show.');
  require(now.querySelector('[data-node][data-selected]')?.dataset.node===node.dataset.node,'The selection did not follow the arrangement.');
  require(all(view,'svg.rgd-svg a[tabindex="0"]').every(anchor=>now.contains(anchor)),'Keyboard entry stayed in an arrangement that is not on show.');
  require(now===first || host.regenViewport.snapshot().home===true,'A newly shown arrangement must open at its own home view.');
  figure.style.width=previous; await settled(); await settled();
  require(drawing(view)===first,'Restoring the column width did not restore the arrangement.');
  await click(view.querySelector('[data-rgd-action="clear"]'));
  return {name:'arrangement-follows-width',arrangements:all_.length,narrow:width};
}
export async function viewportInteractionRegression({book,otherBook,scene}) {
  return [await openingViewReadable(book),await inspectorFloats(book),await arrangementFollowsWidth(book),await selectionStaysOnCanvas(book),await componentPickerFocus(book),await retainedFocusCamera(book),await relationshipKeyboardReturn(book),await overviewSceneSelection(scene),await foreignBookCameraHistory(book,otherBook)];
}

// Selection and deep links survive the switch between overview and docked record.
export async function showcaseSelectionReload(page, url) {
  await page.goto(url);
  await page.waitForSelector('[data-regen-showcase].rgs-scripted');
  const state = () => page.evaluate(() => {
    const root = document.querySelector('[data-regen-showcase]'), sheet = root.querySelector('dialog[data-rgs-detail]'), over = root.querySelector('dialog[data-rgs-over]'), chip = root.querySelector('[data-test-chip]');
    const box = element => { const area = element.getBoundingClientRect(); return [area.left, area.top + scrollY, area.width, area.height].map(Math.round).join(','); };
    return { place:[scrollX, scrollY, document.documentElement.scrollHeight], sheet:sheet.getClientRects().length > 0, record:sheet.querySelector('[data-rgs-record]')?.dataset.rgsRecord || null,
      stored:root.querySelector('[data-rgs-records]').hidden, traced:[...root.querySelectorAll('[data-rgs-traced]')].every(item => item.hidden), pressed:root.querySelector('[data-rgs-trace]')?.getAttribute('aria-pressed'),
      focused:root.hasAttribute('data-rgs-focused'), current:chip?.getAttribute('aria-current') === 'true', expanded:chip?.getAttribute('aria-expanded'), fragment:location.hash,
      rows:root.querySelectorAll('button.rgs-result').length, quiet:root.querySelectorAll('.rgs-unchecked a.rgs-quiet').length, total:Number(root.querySelector('.rgs-coverage')?.dataset.rgsTotal),
      clipped:[...root.querySelectorAll('.rgs-flow')].some(flow => flow.scrollWidth > flow.clientWidth + 1),
      wide:root.getBoundingClientRect().width, tallest:Math.max(0, ...[...root.querySelectorAll('button.rgs-result')].map(row => row.getBoundingClientRect().height)),
      drawn:[...root.querySelectorAll('svg.rgs-svg')].filter(drawing => drawing.getClientRects().length).map(drawing => ({ name:drawing.dataset.rgsArrangement, text:13 * drawing.getBoundingClientRect().width / drawing.viewBox.baseVal.width })),
      removed:root.querySelectorAll('.rgs-captions, .rgs-caption, .rgs-meanings, .rgs-boundary, .rgs-flow figcaption').length, legends:root.querySelectorAll('.rgs-legend').length,
      figure:box(root),
      over:over.getClientRects().length > 0, told:over.querySelector('.rgs-step')?.textContent || '', inside:over.contains(document.activeElement),
      within:box(over)===box(root.querySelector('.rgs-viewport')),
      docked:over.parentElement===root.querySelector('.rgs-viewport') && over.open && !over.matches(':modal') };
  });
  const key = await page.evaluate(() => {
    const chip = [...document.querySelectorAll('[data-regen-showcase] a.rgs-chip')].find(item => item.getClientRects().length);
    if (!chip) throw new Error('Native fixture needs a visible artifact chip.');
    chip.setAttribute('data-test-chip', ''); chip.scrollIntoView({ block:'center', behavior:'instant' });
    document.querySelector('[data-regen-showcase] button.rgs-result')?.setAttribute('data-test-row', ''); return chip.dataset.rgsSelect;
  });
  const opened = await state();
  require(opened.stored && !opened.sheet && !opened.over && opened.traced && opened.pressed === 'false', 'The showcase must open on results and figure alone.');
  require(opened.rows + opened.quiet === opened.total && !opened.clipped, 'Rows, the unchecked line and the figure must agree and fit.');
  require(opened.drawn.length === 1 && opened.drawn[0].text >= 11.45, 'Exactly one arrangement must show, with names and verbs at 11.5px or more.');
  require(opened.wide < 640 || opened.tallest < 52, 'From 40rem every result row is one line.');
  require(opened.removed === 0 && opened.legends === 1, 'The figure carries one legend line and no caption, caption area, marks disclosure or boundary sentence.');
  if (opened.rows) {
    // A row shows its sentence in the overlay; the figure, what follows it and the page stay put.
    const described = await page.evaluate(() => { const row = document.querySelector('[data-test-row]'); row.scrollIntoView({ block:'center', behavior:'instant' });
      return [document.getElementById(row.getAttribute('aria-describedby'))?.textContent, scrollY, document.documentElement.scrollHeight]; });
    const before = await state();
    await page.click('[data-test-row]');
    const told = await state();
    require(told.within && told.docked && told.inside && described[0] && told.told.includes(described[0]) && !told.sheet,'The selected row must open its sentence with focus inside its dock.');
    require(told.place[1] === described[1] && told.place[2] === described[2] && told.figure === before.figure, 'Opening the dock moved the page or the figure.');
    await page.evaluate(() => document.dispatchEvent(new KeyboardEvent('keydown', { key:'Escape', bubbles:true, cancelable:true })));
    const shut = await state();
    require(!shut.over && !shut.focused && shut.place[1] === described[1] && shut.place[2] === described[2] && shut.figure === before.figure, 'Escape must close the overlay and release the row without moving the page.');
    require(await page.evaluate(() => document.activeElement === document.querySelector('[data-test-row]')), 'Closing the overlay must return focus to the row it came from.');
    await page.evaluate(() => document.querySelector('[data-test-chip]').scrollIntoView({ block:'center', behavior:'instant' }));
  }
  const settled = await state();
  await page.click('[data-test-chip]');
  const lit = await state();
  require(lit.focused && lit.current && !lit.sheet && !lit.over && lit.fragment === '' && lit.place.every((value, index) => value === settled.place[index]) && lit.figure === settled.figure,
    'Selecting an artifact without tracing must only light the figure, in place.');
  // Bring the control into view first, so the comparison sees only what the sheet does.
  await page.evaluate(() => document.querySelector('[data-regen-showcase] [data-rgs-trace]').scrollIntoView({ block:'center', behavior:'instant' }));
  const ready = await state();
  await page.click('[data-regen-showcase] [data-rgs-trace]');
  const traced = await state();
  require(traced.pressed === 'true' && traced.sheet && traced.record === key && traced.expanded === 'true' && traced.fragment.length > 1, 'Tracing raw bytes did not open the selected record.');
  require(traced.place[0] === ready.place[0] && traced.place[1] === ready.place[1], 'Opening the detail sheet scrolled the page.');
  await page.reload();
  const restored = await page.evaluate(() => { const root = document.querySelector('[data-regen-showcase]'), sheet = root.querySelector('dialog[data-rgs-detail]');
    return { fragment:location.hash, sheet:sheet.getClientRects().length > 0, record:sheet.querySelector('[data-rgs-record]')?.dataset.rgsRecord, pressed:root.querySelector('[data-rgs-trace]').getAttribute('aria-pressed') }; });
  require(restored.fragment === traced.fragment && restored.sheet && restored.record === key && restored.pressed === 'true', 'A link to a record must reopen it with tracing on.');
  const closed = async () => {
    const now = await state();
    require(!now.sheet && !now.record && !now.over && !now.focused && !now.fragment && now.traced && now.pressed === 'false',
      'One dismissal must return to the lineage with tracing off.');
    require(await page.evaluate(() => document.activeElement === document.querySelector('[data-regen-showcase] [data-rgs-trace]')),
      'With no originating chip, dismissal must focus the trace button.');
  };
  await page.keyboard.press('Escape');
  await closed();
  const entry = await page.evaluate(() => {
    const root = document.querySelector('[data-regen-showcase]');
    return (root.querySelector('a.rgs-chip[data-rgs-entry]') || root.querySelector('a.rgs-chip')).dataset.rgsSelect;
  });
  await page.click('[data-regen-showcase] [data-rgs-trace]');
  const initial = await state();
  require(initial.sheet && initial.record === entry && initial.pressed === 'true', 'Tracing without a selection must open the entry artifact.');
  await page.click('[data-regen-showcase] .rgs-close');
  await closed();
  return restored;
}

// Header, drawing and metadata remain separate at every width. Every mark in a
// result has a name, and a result opens the recorded words in the drawing's slot.
export async function showcaseBandAndRows(page, url) {
  await page.goto(url);
  await page.waitForSelector('[data-regen-showcase] .rgs-outcomes button.rgs-result');
  await page.evaluate(() => document.querySelector('[data-regen-showcase] .rgs-results').scrollIntoView({block:'center',behavior:'instant'}));
  const state = () => page.evaluate(() => {
    const root = document.querySelector('[data-regen-showcase]'), band = root.querySelector('.rgs-outcomes'), header = root.querySelector('[data-rgs-part="header"]'), table = band.querySelector('.rgs-results'), over = root.querySelector('dialog[data-rgs-over]');
    const tally = root.querySelector('.rgs-coverage'), notes = document.getElementById('station-readings');
    const box = element => { const area = element.getBoundingClientRect(); return { left:area.left, right:area.right, top:area.top + scrollY, bottom:area.bottom + scrollY, width:area.width, height:area.height }; };
    const text = element => { const range = document.createRange(); range.selectNodeContents(element.firstChild); return box(range); };
    const legend = [...root.querySelectorAll('.rgs-legend svg')].map(mark => mark.innerHTML);
    return { frame:root.getBoundingClientRect().width, rem:parseFloat(getComputedStyle(document.documentElement).fontSize), band:box(band), header:box(header), heading:text(header.querySelector('h2')), paragraph:box(header.querySelector('p')), table:box(table),
      stacked:root.closest('[data-rgs-layout]')?.dataset.rgsLayout === 'stack',
      tally:box(tally), tallyInBand:band.contains(tally), tallyInHeader:header.contains(tally),
      notes:notes && box(notes), notesInHeader:header.contains(notes),
      // A paragraph set in columns is measured by one column.
      measure:(() => { const text = header.querySelector('p'), style = getComputedStyle(text), count = parseInt(style.columnCount, 10) || 1; return (text.getBoundingClientRect().width - (count - 1) * (parseFloat(style.columnGap) || 0)) / count; })(), units:table.hasAttribute('data-rgs-units'), figure:box(root.querySelector('.rgs-flow')), page:document.documentElement.scrollHeight, scroll:[scrollX, scrollY],
      overflow:document.documentElement.scrollWidth > innerWidth + 1, focused:[...table.querySelectorAll('button.rgs-result')].indexOf(document.activeElement),
      over:over.open ? box(over) : null, reader:box(root), viewport:box(root.querySelector('.rgs-viewport')), legend:box(root.querySelector('.rgs-legend')), told:over.querySelector('.rgs-step')?.textContent || '', inside:over.contains(document.activeElement),
      rows:[...table.querySelectorAll('button.rgs-result')].map(row => { const said = row.querySelector('.rgs-said'), count = row.querySelector('.rgs-count'), heard = row.cloneNode(true);
        for (const unheard of heard.querySelectorAll('[aria-hidden="true"]')) unheard.remove();
        return { box:box(row), claim:text(row.querySelector('.rgs-result-title')), said:said.textContent, name:heard.textContent, tip:box(said),
          count:count ? count.textContent : null, slash:count ? box(count.lastElementChild).left : null, unit:row.querySelector('.rgs-unit')?.textContent ?? null,
          marks:[...row.querySelectorAll('.rgs-marks svg')].map(mark => ({ left:box(mark).left, named:legend.filter(shape => shape === mark.innerHTML).length, ink:getComputedStyle(mark).fill === getComputedStyle(row.querySelector('.rgs-result-title')).color })),
          outcome:legend.filter(shape => shape === row.querySelector(':scope > svg').innerHTML).length }; }) };
  });
  // The host can request a stack at every width. Only automatic layouts switch at 46rem.
  const rest = await state(), wide = rest.frame >= 46 * rest.rem && !rest.stacked, near = (a, b) => Math.abs(a - b) <= 1, unseen = row => row.tip.width <= 1 && row.tip.height <= 1;
  require(!rest.overflow, 'The showcase must not widen the page.');
  const fits = (item, parent) => item.width > 0 && item.height > 0 && item.left >= parent.left - 1 && item.right <= parent.right + 1 &&
    item.top >= parent.top - 1 && item.bottom <= parent.bottom + 1;
  require(rest.header.bottom<=rest.viewport.top && rest.viewport.bottom<=rest.legend.top && (wide
    ? near(rest.header.top,rest.band.top) && rest.header.right<=rest.band.left && rest.band.bottom<=rest.viewport.top
    : rest.legend.bottom<=rest.table.top), 'The heading, results, drawing and key must not overlap.');
  if (wide && !rest.notes) {
    require(rest.tallyInBand && fits(rest.tally, rest.band) && rest.table.bottom<=rest.tally.top+1,
      'The tally must fit below the results in the wide band.');
  } else {
    require(rest.tallyInHeader && fits(rest.tally, rest.header) && rest.paragraph.bottom<=rest.tally.top+1 && rest.tally.bottom<=rest.viewport.top,
      'The header tally must follow the summary and precede the drawing.');
    if (rest.notes) require(rest.notesInHeader && fits(rest.notes, rest.header) && rest.tally.bottom<=rest.notes.top+1,
      'Station reading notes must stay below the tally in the header.');
  }
  require(near(rest.figure.height,rest.viewport.height) && near(rest.figure.width,rest.viewport.width),'Only the drawing fills the viewport.');
  const measured = rest.rows.filter(row => row.count !== null), heard = row => row.said.match(/(\d+) of (\d+) ([^,]+?)(?:,|$)/);
  require(rest.rows.length > 0 && rest.rows.every(row => unseen(row) && row.name.endsWith(row.said) && /^(Held|Refused|Not held)/.test(row.said) && row.outcome === 1), 'Every row keeps its outcome word in its name, out of sight, and uses an outcome mark the legend names once.');
  require(measured.every(row => { const words = heard(row); return words && row.count === `${words[1]}/${words[2]}`; }), 'A compact count repeats the measure its row states in words.');
  const kinds = new Set(measured.map(row => heard(row)[3].trim()));
  require(rest.units === kinds.size > 1 && measured.every(row => rest.units ? row.unit === heard(row)[3].trim() : row.unit === null), 'A unit shows beside the counts only where the rows count different things.');
  require(rest.rows.every(row => row.marks.every(mark => mark.named === 1 && mark.ink)), 'Every property mark is ink and named once in the legend.');
  if (rest.frame >= 36 * rest.rem) {
    require(measured.every(row => near(row.slash, measured[0].slash)) && rest.rows.flatMap(row => row.marks.slice(0, 1)).every((mark, _, all) => near(mark.left, all[0].left)), 'Counts meet at the slash and marks share a column.');
    require(rest.rows.every(row => row.box.height < 52), 'From 36rem every result row is one line.');
  }
  // No tip: keyboard focus on a row shows nothing beside it and opens nothing.
  if (rest.rows.length > 1) {
    await page.evaluate(() => document.querySelectorAll('[data-regen-showcase] .rgs-results button.rgs-result')[1].focus({ preventScroll:true }));
    await page.keyboard.press('Shift+Tab');
    const held = await state();
    require(held.focused === 0 && held.rows.every(unseen) && held.over === null, 'Keyboard focus on a row shows no tip and opens nothing.');
  }
  // Selecting a row opens its words in the overlay and moves neither the page, the band, the table nor the figure.
  await page.evaluate(() => document.querySelector('[data-regen-showcase] .rgs-results button.rgs-result').focus({ preventScroll:true }));
  const before = await state();
  await page.keyboard.press('Enter');
  const during = await state(), steady = now => ['reader','viewport','legend','band','header','table','tally'].every(key=>['left','top','width','height'].every(side=>near(now[key][side],before[key][side]))) && now.page === before.page && now.scroll.every((value,axis)=>value===before.scroll[axis]);
  require(during.over && during.inside && during.told.includes(rest.rows[0].said), 'A selected row states its words in the overlay, with focus inside.');
  require(steady(during) && near(during.over.top,before.viewport.top) && near(during.over.height,before.viewport.height), 'Detail must fill the drawing slot without moving metadata.');
  await page.keyboard.press('Escape');
  const after = await state();
  require(after.over === null && after.focused === 0 && steady(after), 'Escape closes the overlay, returns focus to the row and leaves heading, paragraph and page as they were.');
  return { wide, rows:rest.rows.length, units:rest.units };
}

// Open native levels, follow rules and return through the same frame and URL.
export async function showcaseLevelsInPlace(page, url) {
  await page.goto(url);
  await page.waitForSelector('[data-regen-showcase].rgs-scripted');
  const state = () => page.evaluate(() => {
    const root = document.querySelector('[data-regen-showcase]'), over = root.querySelector('dialog[data-rgs-over]'), on = over.querySelector('.rgs-level[data-rgs-on]');
    const box = element => { const area = element.getBoundingClientRect(); return [area.left, area.top + scrollY, area.width, area.height].map(Math.round).join(','); };
    const area=over.getBoundingClientRect(), overview=root.querySelector('.rgs-viewport').getBoundingClientRect();
    return {open:over.open, level:on?.id || null, fragment:location.hash, place:[scrollX,scrollY,document.documentElement.scrollHeight].join(','), frame:box(root),
      crumbs:over.querySelectorAll('.rgs-over-bar .rgs-crumbs li').length, step:over.querySelector('.rgs-step')?.textContent || '',
      told:[...over.querySelectorAll('.rgs-tell')].filter(item => getComputedStyle(item).visibility === 'visible').map(item => item.dataset.rgsTell),
      maps:on ? [...on.querySelectorAll('svg.rgs-map')].filter(map => map.getClientRects().length).length : 0, parked:root.querySelectorAll('.rgs-levels > .rgs-level').length, levels:root.querySelectorAll('.rgs-level').length,
      within:area.top>=0 && area.bottom<=innerHeight+1 && area.left>=0 && area.right<=innerWidth+1,
      edges:[area.left+4,area.right-4].every(x=>over.contains(document.elementFromPoint(x,Math.min(innerHeight-1,area.top+area.height/2)))),
      docked:['top','left','width','height'].every(k=>Math.abs(area[k]-overview[k])<=1),focus:over.contains(document.activeElement),
      verb:document.activeElement?.closest?.('a.rgs-edge')?.dataset.rgsInto || null, picked:on?.dataset.rgsPicked ?? null, lit:on ? on.querySelectorAll('a.rgs-rule[aria-current]').length : 0 };
  });
  const press = selector => page.evaluate(selector => { const root = document.querySelector('[data-regen-showcase]');
    const target = [...root.querySelectorAll(selector)].find(item => item.getClientRects().length && getComputedStyle(item).visibility === 'visible'); if (!target) return false;
    target.dispatchEvent(new MouseEvent('click', { bubbles:true, cancelable:true, button:0, view:window })); return true; }, selector);
  const escape = () => page.evaluate(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key:'Escape', bubbles:true, cancelable:true })); });
  await page.evaluate(() => document.querySelector('[data-regen-showcase] .rgs-flows').scrollIntoView({ block:'center', behavior:'instant' }));
  const lineage = await state();
  require(!lineage.open && lineage.level === null && lineage.fragment === '' && lineage.parked === lineage.levels, 'The showcase must open on the lineage, every level out of sight.');
  const steady=(now,what)=>require(now.place===lineage.place && now.frame===lineage.frame,`${what} moved the page or its reader.`);
  const shown=(now,what)=>require(now.open && now.within && now.edges && now.docked && now.focus,`${what} failed to focus the docked detail.`);
  require(await press('svg.rgs-svg a.rgs-edge[data-rgs-into] .rgs-verb'), 'The lineage needs a transformation that opens.');
  const inside = await state();
  require(inside.level && inside.fragment === `#${encodeURIComponent(inside.level)}` && inside.maps === 1 && inside.crumbs === 2 && inside.step.length > 0,
    'Activating a verb must open its transformation in the overlay, with a breadcrumb and the step\'s sentence.');
  const stageLayout=()=>page.evaluate(()=>{const over=document.querySelector('dialog[data-rgs-over][open]');
    return {bars:[...over.querySelectorAll('.rgs-level-bar,.rgs-over-bar')].filter(n=>n.getBoundingClientRect().height>0).length,
      summary:over.querySelector('.rgs-step').getBoundingClientRect().height,note:over.querySelector('.rgs-tells').getBoundingClientRect().height};});
  const folded=await stageLayout();require(folded.bars===1 && folded.summary<=1 && folded.note<=1,'The drawing opens with one bar and no prose.');
  await press('.rgs-over-bar .rgs-info');const expanded=await stageLayout();require(expanded.summary>1 && expanded.note>1,'Information reveals the full stage statement and note.');
  require(inside.told.length === 1 && inside.told[0] === 'summary', 'The overlay must state what the open level shows.');
  shown(inside, 'Opening a transformation'); steady(inside, 'Opening a transformation');
  require(await press('dialog[data-rgs-over] svg.rgs-map a.rgs-rule:not([data-rgs-into])'), 'A level needs a rule to select.');
  const picked = await state();
  require(picked.picked !== null && picked.lit >= 1 && picked.told.length === 1 && picked.told[0] === picked.picked, 'Selecting a rule must mark it with its parts and show its sentence.');
  steady(picked, 'Selecting a rule');
  const adapter = await press('dialog[data-rgs-over] .rgs-over-bar > .rgs-into');
  if (adapter) {
    const rules = await state();
    require(rules.level !== inside.level && rules.crumbs === 3 && rules.told[0] === 'summary', 'One more step must open the adapter rules.');
    shown(rules, 'Opening the adapter'); steady(rules, 'Opening the adapter');
    await escape();
    const back = await state();
    require(back.level === inside.level, 'Escape must go back one level.'); steady(back, 'Going back one level');
  }
  await escape();
  const closed = await state();
  require(!closed.open && closed.level === null && closed.fragment === '' && closed.parked === closed.levels && closed.verb === inside.level, 'Escape at a transformation must close the overlay and return focus to its verb.');
  steady(closed, 'Closing the overlay');
  await press('svg.rgs-svg a.rgs-edge[data-rgs-into] .rgs-verb');
  await page.reload();
  await page.waitForSelector('[data-regen-showcase] dialog[data-rgs-over] .rgs-level[data-rgs-on]');
  const restored = await state();
  require(restored.open && restored.level === inside.level && restored.maps === 1, 'A link to a level must reopen it.');
  require(await press('dialog[data-rgs-over] .rgs-crumbs a'), 'An open level needs its breadcrumb.');
  const back = await state();
  require(!back.open && back.level === null && back.fragment === '', 'The first breadcrumb must return to the lineage.');
  return { opened:inside.level, adapter, restored:restored.level };
}

// Compare the entire page outside the persistent figure, including elements with no box.
export async function bookLayersInPlace(page, capture) {
  const frame = page.locator('.rgd-frame');
  await frame.evaluate(el => el.scrollIntoView({block:'center',behavior:'instant'}));
  const state = () => frame.evaluate(async frame => {
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    const rect = el => { const {x,y,width,height} = el.getBoundingClientRect(); return [x,y,width,height]; };
    const visible = el => el.checkVisibility({visibilityProperty:true});
    const view = frame.querySelector('.rgd-view:not([hidden])');
    const shelf = frame.closest('.rgd-slot').querySelector(':scope > .rgd-key-shelf');
    const outside = [...document.querySelectorAll('*')].filter(el => !frame.contains(el));
    return {frame:rect(frame), scroll:[scrollX,scrollY], outside:outside.map(el=>[el.localName,visible(el),rect(el),shelf?.contains(el) ? el.closest('[data-rgd-key-view]')?.dataset.rgdKeyView : undefined]),
      controls:[...frame.querySelectorAll('.rgd-location>button, .rgd-location summary, .rgd-view-menu')].filter(visible).map(rect),
      view:view.id, key:view.dataset.rgdView, focused:document.activeElement.matches('.rgd-view-picker>summary')};
  });
  const opening = await state(), same = (a,b) => a.every((v,i)=>Math.abs(v-b[i])<=.5);
  const check = async () => {
    const now = await state(), [x,y,w,h] = now.frame;
    require(same(now.frame,opening.frame) && same(now.scroll,opening.scroll),'Layer navigation moved the frame or scrolled the page.');
    require(now.outside.length===opening.outside.length,'Layer navigation changed the elements outside the frame.');
    now.outside.forEach(([name,visible,box,key],i)=>{
      const [previous,wasVisible,wasBox]=opening.outside[i];
      // Only the current view's caption may become visible. Its slot stays put.
      require(name===previous && visible===(key ? key===now.key : wasVisible) && same(box,wasBox),`Outside ${name} #${i} changed: ${wasBox} to ${box}.`);
    });
    require(now.controls.length && now.controls.every(([l,t,cw,ch])=>cw>0 && ch>0 && l>=x-.5 && t>=y-.5 && l+cw<=x+w+.5 && t+ch<=y+h+.5),'Path control escaped the frame.');
    return now;
  };
  const picker = frame.locator('.rgd-view-picker > summary'), layers = [opening.view];
  for (const id of ['renderer','layout']) {
    await frame.locator(`.rgd-view:not([hidden]) a[data-node="${id}"]`).filter({visible:true}).first().press('Shift+Enter');
    const now = await check();
    require(now.focused && !layers.includes(now.view),'Child link did not enter a new layer with keyboard focus.');
    layers.push(now.view);
  }
  await capture('layer-two',frame);
  const more = frame.locator('.rgd-view:not([hidden]) .rgd-more > summary');
  await more.press('Enter');
  // Text and settings takes focus as a region: the view's description and notes, without its title or other ways in.
  require(await more.evaluate(summary => {
    const body = summary.nextElementSibling, view = summary.closest('.rgd-view');
    const pane = body.getBoundingClientRect(), first = body.firstElementChild.getBoundingClientRect();
    return body.firstElementChild === document.activeElement && document.activeElement.matches('.rgd-panel-heading') && !body.contains(view.querySelector(`#${CSS.escape(view.getAttribute('aria-labelledby'))}`)) &&
      body.querySelector(':scope > p:not(.rgd-parents,.rgd-boundary-note)') && !body.querySelector('.rgd-parents') && body.querySelector('.rgd-notes') &&
      first.height > 0 && first.top >= pane.top && first.bottom <= pane.bottom;
  }), 'Text and settings must focus its first heading, then read the description and the notes.');
  await capture('layer-two-more',frame);
  await more.press('Escape');
  await picker.press('Enter'); const deep = await check();
  const path = await frame.evaluate(el => [...el.querySelectorAll('nav[aria-label="Exploration path"] li > :is(a,span)')].map(n=>[n.textContent,n.getAttribute('aria-current')]));
  require(path.length===3 && path.at(-1)[1]==='location','The full path needs both ancestors and the current layer.');
  await capture('layer-two-path',frame);
  await picker.press('Escape');
  const dismissed = await check();
  require(dismissed.view===layers[2] && dismissed.focused && !await picker.evaluate(el=>el.parentElement.open),'Escape must close the path and focus the layer name.');
  await picker.press('Escape');
  require((await check()).view===layers[1],'Escape did not go up one layer.');
  await frame.locator('.rgd-location > .rgd-up').press('Enter');
  require((await check()).view===opening.view,'Up to the parent view did not return to the first view.');
  await page.evaluate(()=>history.back());
  await page.waitForFunction(id=>!document.getElementById(id).hidden,layers[1]);
  require((await check()).view===layers[1],'Browser Back after going up must restore the previous layer.');
  await page.goto(`${page.url().split('?')[0]}?direct#${layers[2]}`);
  await picker.press('Enter');
  require(await frame.evaluate(el=>el.querySelector('.rgd-location > .rgd-up').hasAttribute('data-rgd-idle') &&
    el.querySelector('.rgd-breadcrumbs').closest('.rgd-menu-section').hidden &&
    el.querySelector('.rgd-index a:not([aria-current])').checkVisibility()), 'A direct view link opens the views list without a path or a shown Up to control.');
  await frame.locator('.rgd-index a:not([aria-current])').first().press('Enter');
  require((await state()).view!==layers[2],'The view index must navigate from a direct link.');
  await more.press('Enter');
  require(await frame.evaluate(el=>{
    const views = [...el.querySelectorAll('.rgd-view')].map(view=>{
      const body = view.querySelector('.rgd-more-body');
      return {body, contents:[...body.children], work:view.querySelector('.rgv-workspace')};
    });
    const heading = document.activeElement;
    if (!heading.matches('.rgd-panel-heading') || !el.querySelector('.rgd-view:not([hidden])').contains(heading)) return false;
    dispatchEvent(new Event('beforeprint'));
    const follows = (a,b) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
    const ordered = views.every(({contents,work})=>contents.filter(n=>n.matches('[id$="-heading"],p:not(.rgd-boundary-note)')).every(n=>follows(n,work)) &&
      contents.filter(n=>n.matches('.rgd-notes,.rgd-change-ledger')).every(n=>follows(work,n) && !work.contains(n)));
    dispatchEvent(new Event('afterprint'));
    return ordered && heading === document.activeElement && views.every(({body,contents})=>contents.every((n,i)=>body.children[i]===n));
  }), 'Printing must put descriptions before drawings and notes after, then restore Text and settings and its focus.');
  return {frame:deep.frame,controls:deep.controls,scroll:deep.scroll,outside:deep.outside.length};
}

// Inspect what the reader gets, using the embedded record rather than the component's projections.
export function questionEvidence(root,key) {
  const scene=JSON.parse(root.querySelector('[data-rgx-scene]').textContent);
  const dlg=root.querySelector('.rgx-dialog'),stage=dlg.querySelector('.rgx-stage'),problems=[];
  const controls=[...dlg.querySelectorAll('[role=tab]')];
  if(controls.map(b=>b.dataset.rgxTab).join(' ')!=='space trace account difference')problems.push('tab order');
  if(!dlg.querySelector(`[data-rgx-tab="${key}"][aria-selected=true]`))problems.push('selected tab');
  const overlap=(a,b)=>Math.min(a.right,b.right)-Math.max(a.left,b.left)>1&&Math.min(a.bottom,b.bottom)-Math.max(a.top,b.top)>1;
  function fit(selector){
    const visible=[...dlg.querySelectorAll(selector)].filter(n=>n.checkVisibility()&&n.getBoundingClientRect().width);
    for(const [i,n] of visible.entries()){
      if(n.scrollWidth>n.clientWidth+2||n.scrollHeight>n.clientHeight+2)problems.push(['clipped',n.textContent,n.clientHeight,n.scrollHeight]);
      for(const other of visible.slice(i+1)){
        if(overlap(n.getBoundingClientRect(),other.getBoundingClientRect()))problems.push(['overlap',n.textContent,other.textContent]);
      }
    }
  }
  fit('.rgx-bar button,.rgx-bar input');
  if(stage.dataset.pose==='overview'){
    const buttons=stage.querySelectorAll('.rgx-graph button');
    if(buttons.length!==scene.layers.length+scene.steps.length)problems.push('missing node');
    if(stage.querySelectorAll('path').length!==scene.steps.reduce((n,s)=>n+s.from.length+Number(!!s.to),0))problems.push('missing connection');
    fit('.rgx-graph button');
  }else if(stage.dataset.pose==='step'){
    fit('[data-cell],.rgx-wire-label');
    const files=[...stage.querySelectorAll('[data-rgx-file]')].map(n=>n.dataset.rgxFile);
    const step=scene.steps.find(s=>[...s.from,s.to].filter(Boolean).join('|')===files.join('|'));
    if(!step)problems.push('unrecorded comparison');
    else{
      const cells=new Set([...stage.querySelectorAll('[data-cell]')].map(b=>b.dataset.cell));
      const drawn=step.links.filter(l=>(!l.from||cells.has(l.from))&&(!l.to||cells.has(l.to))&&(l.from||l.to));
      if(stage.querySelectorAll('.rgx-lines path').length!==drawn.length)problems.push('missing wire');
    }
  }else if(key==='account'){
    for(const row of stage.querySelectorAll('.rgx-ledger')){
      const step=scene.steps.find(s=>s.id===row.querySelector('[data-rgx-step]').dataset.rgxStep);
      const counts=[...row.querySelectorAll(':scope>div>b')].map(n=>n.textContent);
      for(const [i,n] of [[0,step.scope?.measured],[1,step.totals?.carried],[3,step.scope?.outside]])
        if(n!=null&&counts[i]!==n.toLocaleString('en-US'))problems.push([step.id,counts,n]);
    }
  }
  if(stage.scrollWidth>stage.clientWidth+1)problems.push('board wider than pane');
  return problems;
}
