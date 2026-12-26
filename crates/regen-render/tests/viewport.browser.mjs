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
    await click(node); await changeZoom(view);
    const before=host.regenViewport.snapshot();
    const child=view.querySelector('.rgd-focus-cue [data-rgd-child]');
    require(child,'Selected native component must expose its child link.'); await click(child);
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
  require(!view.querySelector('.rgd-focus-cue').hidden,'Selection did not open the inspector.');
  require(!records.open,'A first click exposed deep source records.');
  const target=document.getElementById(location.hash.slice(1));
  require(target?.closest('svg.rgd-svg'),'A normal reading selection points at off-canvas metadata.');
  for (const detail of [1,2]) node.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true,button:0,detail,view:window}));await settled();
  require(records.open,'Deliberate double activation did not open deeper detail.');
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
  // Relationship entries walk the graph and keep reading in the inspector.
  const next=view.querySelector('.rgd-focus-relations li > a[data-rgd-select-kind="node"]');
  if(next){
    const target=next.dataset.rgdSelectId; await click(next);
    require(view.querySelector('svg [data-node][data-selected]')?.dataset.node===target,'A relationship entry did not select its neighbour.');
    require(document.activeElement===view.querySelector('.rgd-focus-heading > strong'),'Following a relationship lost the inspector heading.');
    readable(view,host);
  }
  await click(view.querySelector('[data-rgd-action="clear"]'));
  require(view.querySelector('.rgd-focus-cue').hidden && host.regenViewport.snapshot().home===true,'Clear did not restore the opening view.');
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
    const drawing=root.querySelector('.rgx-board');const before=board?drawing.getBoundingClientRect().width:camera.scale();
    b.click();await new Promise(requestAnimationFrame);if(before===(board?drawing.getBoundingClientRect().width:camera.scale()))break;
  }
  if(camera)camera.restore(prior);else control('Fit drawing').click();return heights;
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
// The open inspector takes a track inside the frame; it never floats above the article.
export async function inspectorFloats(book) {
  const view=activeView(book),shown=drawing(view),node=shown.querySelector('a.rgd-node'),cue=view.querySelector('.rgd-focus-cue');
  shown.closest('figure').scrollIntoView({block:'center',behavior:'instant'});
  require(node && cue,'A selectable native component and its detail panel are required.');
  const place=()=>[scrollX,scrollY,document.documentElement.scrollHeight],before=place();
  await click(node);
  require(!cue.hidden && cue.getClientRects().length>0,'Selection did not show the detail panel.');
  require(place().every((value,index)=>Math.abs(value-before[index])<1),'Showing the detail panel scrolled the page or changed its height.');
  const box=cue.getBoundingClientRect(),own=(node.querySelector('[data-role="bounds"],[data-role="silhouette"]')||node).getBoundingClientRect();
  require(box.right<=own.left+1 || box.left>=own.right-1 || box.bottom<=own.top+1 || box.top>=own.bottom-1,'The detail panel covers the component it describes.');
  const frame=view.querySelector('.rgv-workspace').getBoundingClientRect();
  require(box.top>=0 && box.bottom<=innerHeight+1 && box.left>=0 && box.right<=innerWidth+1,'The detail panel is not wholly on screen.');
  require(box.top>=frame.top-1 && box.bottom<=frame.bottom+1 && box.left>=frame.left-1 && box.right<=frame.right+1,'The detail panel escaped its frame.');
  require(!cue.querySelector('a[data-rgd-details]') && all(cue,'a').every(link=>link.matches('[data-rgd-child],.rgd-focus-relations li > a')),'The panel carries only its neighbours and its one authored link.');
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
    const box = element => { const area = element.getBoundingClientRect(); return { left:area.left, right:area.right, top:area.top + scrollY, bottom:area.bottom + scrollY, width:area.width, height:area.height }; };
    const text = element => { const range = document.createRange(); range.selectNodeContents(element.firstChild); return box(range); };
    const legend = [...root.querySelectorAll('.rgs-legend svg')].map(mark => mark.innerHTML);
    return { frame:root.getBoundingClientRect().width, rem:parseFloat(getComputedStyle(document.documentElement).fontSize), band:box(band), header:box(header), heading:text(header.querySelector('h2')), paragraph:box(header.querySelector('p')), table:box(table),
      tally:box(root.querySelector('.rgs-coverage')), last:box([...table.querySelectorAll('li')].at(-1)), align:getComputedStyle(header).textAlign, grid:getComputedStyle(band).display === 'grid',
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
  const rest = await state(), wide = rest.frame >= 46 * rest.rem, near = (a, b) => Math.abs(a - b) <= 1, unseen = row => row.tip.width <= 1 && row.tip.height <= 1;
  require(!rest.overflow, 'The showcase must not widen the page.');
  require(rest.viewport.bottom<=rest.legend.top && (wide
    ? near(rest.header.top,rest.band.top) && rest.table.bottom<=rest.tally.top+1 && rest.band.bottom<=rest.viewport.top
    : rest.tally.bottom<=rest.viewport.top && rest.legend.bottom<=rest.table.top), 'The tally belongs to the band or to the stacked heading; the key follows the drawing.');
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
  const scene=root.rgxExplorer.scene,dlg=root.querySelector('.rgx-dialog'),board=dlg.querySelector('.rgx-board');
  const tab=dlg.querySelector(`[data-rgx-tab="${key}"]`),problems=[];
  const equal=(a,b)=>{if(a!==b)problems.push([a,b]);},num=n=>n.toLocaleString('en-US'),unit=(n,u)=>`${num(n)} ${u}${n===1?'':'s'}`;
  const noun=(n,plural)=>n===1?plural.replace(/(units|members|values|nodes|ranges|bytes|elements|items|documents|attributes)$/,s=>s.slice(0,-1)):plural;
  const only=root.rgxExplorer.state.only,steps=scene.steps.filter(s=>!only || s.id===only),cells=new Map(scene.layers.flatMap(f=>f.cells.map(c=>[c.id,c]))),rows=new Set();
  let pairs=0,diff=0,rules=0,fired=0;
  for(const st of steps){
    rules+=st.rules.length;fired+=st.rules.filter(r=>r.count>0).length;
    for(const l of st.links){
      const a=cells.get(l.from),b=cells.get(l.to);
      if(l.state==='mapped' && a && b){pairs++;if((a.text!=null && b.text!=null && a.text!==b.text && !l.same?.includes('value')) || (a.kind && b.kind && a.kind!==b.kind && !l.same?.includes('class')))diff++;}
      if(['excluded','omitted'].includes(l.state) && !l.outside_elements && (!a || scene.layers.find(f=>f.id===st.from[0]).cells.includes(a)))rows.add(JSON.stringify([st.rules[l.rule]?.label || l.state,l.state,!!st.rules[l.rule],st.scope?.universe]));
    }
  }
  const held=`${steps.filter(s=>s.outcome==='held').length} of ${unit(steps.length,'step check')} held`,used=`${num(fired)} of ${num(rules)} fired`;
  const brief={space:unit(steps.length,'step'),account:held,omitted:unit(rows.size,'row'),rules:used,difference:`${num(diff)} of ${unit(pairs,'listed pair')} differ`}[key];
  const count=key==='account'?'':key==='rules'?`${num(fired)}/${num(rules)}`:key==='difference'?`${num(diff)}/${num(pairs)}`:brief?.split(' ')[0] || '';
  equal(tab.querySelector('small').textContent,count);if(brief && !tab.title.endsWith(brief))problems.push([tab.title,brief]);
  const panel=dlg.querySelector(`[role=tabpanel][id="${tab.getAttribute('aria-controls')}"]`);equal(panel?.getAttribute('aria-labelledby'),tab.id);
  const body=n=>[...n.querySelectorAll('svg path')].map(p=>p.getAttribute('d')).join('|');
  const keyBodies=new Set([...dlg.querySelectorAll('.rgx-key button[data-rgx-tone],.rgx-steps-bar button svg')].map(n=>n.matches('svg')?[...n.querySelectorAll('path')].map(p=>p.getAttribute('d')).join('|'):body(n)).filter(Boolean));
  for(const n of dlg.querySelectorAll('.rgx-bar button[title],.rgx-selection button,.fc-travel,[data-rgx-up],.rgx-board-camera button'))if(body(n)&&keyBodies.has(body(n)))problems.push(['control repeats key',n.title]);
  const actions={'Chain overview':'panels','Step coverage':'ledger','Exclusions and omissions':'sieve','Element trace':'path','Differences':'compare','Rule use':'rules-used',
    'Navigation help':'information','About this listing':'information','Text view':'listing',Details:'record',Enter:'plus',Up:'up',Measures:'measures',
    'Follow forward':'follow-forward','Follow back':'follow-back','Turn forward':'follow-forward','Turn back':'follow-back','Unfold chain':'unfold',
    'Rule names':'rule-names','Find an element':'find','More tools':'more',Close:'close','Clear selection':'erase','Clear highlight':'clear-tone',
    'Zoom in':'plus','Zoom out':'minus','Fit drawing':'fit','Show all steps':'step-filter','Trace this element':'trace-action','Enter full screen':'M9 3H3v6m12-6h6v6M3 15v6h6m6 0h6v-6',
    'Exit full screen':'M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6'};
  const keyMarks={mapped:'none',refused:'refused',failed:'failed',different:'bytes',excluded:'download',omitted:'arrow-left',consumed:'pause',generated:'play',template:'template',normalized:'settings-adjust',not_written:'document',unknown:'unchecked',remainder:'search',outside:'cube',held:'unchecked',unchecked:'unchecked'};
  // Group silhouettes, not action names. A key mark must not look like an action.
  const families={record:'stacked panels',panels:'folded panels',compare:'paired columns',ledger:'ruled grid',listing:'lines',
    'rules-used':'lines with triangle',find:'lines with lens',document:'sheet',download:'arrow down',up:'arrow up',
    'follow-forward':'bent arrow right','follow-back':'bent arrow left','arrow-left':'straight arrow left'};
  const silhouettes=new Map();
  const drawings=new Map();
  for(const b of dlg.querySelectorAll('.rgx-bar button,.rgx-key button,.rgx-selection button,.fc-travel,[data-rgx-up]')){
    if(!body(b))continue;const action=(b.ariaLabel||b.textContent).split(':')[0],figure=b.querySelector('svg').dataset.figure||body(b);
    equal(figure,b.hasAttribute('data-rgx-tone')?keyMarks[b.dataset.rgxTone]:actions[action]);
    // Details has two closed horizontal panels, not a sheet or an open arrow stroke.
    if(figure==='record'){
      const parts=body(b).match(/M[^M]+/gi)||[];
      equal(parts.length,2);for(const part of parts)equal(/^M[\d ]+h\d+v\d+H\d+z$/i.test(part.trim()),true);
    }
    const family=families[figure]||body(b),role=b.hasAttribute('data-rgx-tone')?'key':action;
    for(const [otherRole,otherFigure] of silhouettes.get(family)||[])if(otherRole!==role&&(otherRole==='key'||role==='key'||otherFigure!==figure))problems.push(['shared silhouette',family,otherRole,role]);
    if(!silhouettes.has(family))silhouettes.set(family,new Map());silhouettes.get(family).set(role,figure);
    if(!b.checkVisibility())continue;
    const prior=drawings.get(body(b));if(prior&&prior!==action&&![prior,action].every(s=>['Navigation help','About this listing'].includes(s)))problems.push(['same drawing',prior,action]);
    drawings.set(body(b),action);
  }
  if(key==='space'){
    const frame=dlg.querySelector('.rgx-stage').getBoundingClientRect();
    const stage=dlg.querySelector('.rgx-stage'),pose=stage.dataset.pose;
    if(!pose||!stage.querySelector('.fc-panel'))problems.push('No chain');
    if(pose==='strip')for(const mark of stage.querySelectorAll('.fc-panel,.fc-joint')){const r=mark.getBoundingClientRect();if(r.left<frame.left-1||r.right>frame.right+1||r.top<frame.top-1||r.bottom>frame.bottom+1)problems.push([mark.title||mark.dataset.panel,'outside unfolded chain']);}
    const coverForms=new Set();
    if(pose==='strip')for(const layer of scene.layers){
      const name=stage.querySelector(`[data-panel="${CSS.escape(layer.id)}"] .fc-cover strong`);
      equal(name?.checkVisibility({visibilityProperty:true})&&name.textContent,layer.label);
      const cover=name.parentElement,external=new Set(scene.steps.flatMap(s=>s.links.filter(l=>l.outside_elements||!l.from).map(l=>l.from||l.to)));
      let top=layer.cells.filter(c=>!c.within),inside=top.filter(c=>{const children=layer.cells.filter(k=>k.within===c.id);return c.holds||(!external.has(c.id)&&(!children.length||children.some(k=>!external.has(k.id))))}),level=null;
      while(inside.length===1&&layer.cells.some(c=>c.within===inside[0].id)){level=inside[0];top=inside=layer.cells.filter(c=>c.within===level.id)}
      if(!cover.title.includes(`${level?.label||'File'}: ${top.length} ${top.length===1?'entry':'entries'}`))problems.push(['wrong cover level',layer.label]);
      const mini=[...cover.querySelectorAll('.fc-mini>span')];
      equal(mini.map(n=>n.dataset.member).join(),top.slice(0,mini.length).map(c=>c.id).join());equal(mini.every(n=>n.querySelector('svg')&&!n.textContent&&!n.querySelector('[title]')),true);if(frame.width>1100&&cover.clientHeight>110&&top.length&&!mini.length)problems.push(['empty cover',layer.label]);
      if(top.length){const row=cover.querySelector('.fc-mini'),shown=mini.some(n=>n.checkVisibility({visibilityProperty:true}));coverForms.add(!shown?'header':row.hasAttribute('data-marks')?'marks':'tiles')}
      const source=scene.steps.filter(s=>s.from[0]===layer.id),header=cover.querySelector(':scope > .fc-band');
      const at=source.length===1&&header?source[0]:null;
      if(at&&!cover.ariaLabel.includes(at.label+':'))problems.push(['unnamed cover step',layer.label]);
      const kindMarks={'member name':'flag',member:'flag',key:'flag',number:'kind-number',integer:'kind-number',boolean:'kind-bool',null:'kind-null',string:'kind-string',
        array:'table-of-contents',object:'kind-object',table:'kind-object','inline table':'kind-object',root:'kind-object',for:'kind-expression',interpolation:'kind-expression',include:'kind-expression','template text':'kind-expression','html text':'book',syntax:'terminal','source bytes':'terminal','lexical trivia':'text-line-spacing'};
      for(const n of mini){const c=cells.get(n.dataset.member),tones=new Map();equal(n.querySelector('svg')?.dataset.figure,c.count>1?'data':kindMarks[c.kind]||'data');
        for(const l of at?.links||[]){if(l.outside_elements)continue;let k=cells.get(l.from);while(k&&k!==c)k=cells.get(k.within);if(k)tones.set(l.state,(tones.get(l.state)||0)+l.count)}
        equal([...n.querySelectorAll('.fc-band i')].map(i=>[i.dataset.rgxTone,+i.style.flexGrow]).sort().toString(),[...tones].sort().toString());
      }
      for(const c of top)if(!cover.ariaLabel.includes(`${c.label}, ${num(c.holds?.total??c.count)} ${noun(c.holds?.total??c.count,c.holds?'members':c.kind||'units')}`))problems.push([c.label,'unnamed top entry']);
      const total=cover.querySelector('.fc-total').textContent;
      equal(cover.textContent,layer.label+total);equal(cover.ariaLabel,cover.title);if(!cover.ariaLabel.includes(total))problems.push([total,'unnamed total']);
      if(layer.total!==undefined)equal(total,`${num(layer.total)} ${noun(layer.total,layer.unit||'elements')}`);
    }
    if(pose==='strip'){
      if(coverForms.size>1)problems.push(['mixed cover forms',...coverForms]);
      const joints=[...stage.querySelectorAll('.fc-joint')].map(n=>n.getBoundingClientRect());
      if(matchMedia('(pointer:coarse)').matches)for(const cover of stage.querySelectorAll('.fc-cover')){const c=cover.getBoundingClientRect();if(joints.some(j=>c.left<j.right-.5&&c.right>j.left+.5&&c.top<j.bottom-.5&&c.bottom>j.top+.5))problems.push(['joint crosses cover',cover.title])}
      const labels=[...stage.querySelectorAll('.fc-cover strong,.fc-total,.fc-mini>span')].filter(n=>n.checkVisibility({visibilityProperty:true})).flatMap(n=>{
        const range=document.createRange();range.selectNodeContents(n);return [...range.getClientRects()];
      });
      const wires=[...stage.querySelectorAll('.fc-ink line,.fc-ink polyline')];let i=0;
      for(const [j,st] of scene.steps.entries())for(const id of [...st.from,st.to].filter(Boolean)){
        const wire=wires[i++];if(!wire){problems.push([st.label,id,'missing connector']);continue}
        const len=wire.getTotalLength(),ctm=wire.getScreenCTM(),at=d=>wire.getPointAtLength(d).matrixTransform(ctm),end=at(len),r=joints[j];
        const inside=(p,b,pad)=>p.x>b.left+pad&&p.x<b.right-pad&&p.y>b.top+pad&&p.y<b.bottom-pad;
        if(!inside(end,r,-1)||inside(end,r,1))problems.push([st.label,id,'not at joint edge']);
        for(let k=0;k<=Math.ceil(len);k++){
          const p=at(Math.min(k,len));if(joints.some(b=>inside(p,b,.75))||labels.some(b=>inside(p,b,0))){
            problems.push([st.label,id,'connector crosses label',p.x,p.y]);break;
          }
        }
      }
      equal(i,wires.length);
    }
    if(pose==='strip')for(const st of scene.steps){
      const joint=stage.querySelector(`.fc-joint[data-step="${CSS.escape(st.id)}"]`);
      const share=st.headline||(st.scope&&st.totals?{value:st.totals.carried,of:st.scope.measured,unit:st.scope.universe}:st.measures.find(m=>m.headline&&m.form==='share'));
      equal(joint.ariaLabel,joint.title);if(share){equal(joint.textContent,`${num(share.value)}/${num(share.of)}`);if(!joint.title.includes(`${num(share.value)} of ${num(share.of)} ${noun(share.of,share.unit)}`))problems.push([st.label,'unnamed share'])}
      if(scene.tracing&&st.totals&&scene.steps.filter(s=>s.from[0]===st.from[0]).length===1){
        const marks=stage.querySelector(`[data-panel="${CSS.escape(st.from[0])}"] .fc-cover>.fc-band`);
        const counts=new Map(),src=new Set(scene.layers.find(f=>f.id===st.from[0]).cells.map(c=>c.id));
        for(const link of st.links)if(!link.outside_elements&&src.has(link.from)&&!link.to)counts.set(link.state,(counts.get(link.state)||0)+link.count);
        if(st.totals.carried||marks.querySelector('[data-rgx-tone=mapped]'))counts.set('mapped',st.totals.carried);
        const gap=st.scope.measured-[...counts.values()].reduce((a,b)=>a+b,0);if(gap>0)counts.set('remainder',gap);
        equal([...marks.children].map(n=>[n.dataset.rgxTone,+n.style.flexGrow]).sort().toString(),[...counts].sort().toString());
        const name=marks.parentElement.ariaLabel;if(counts.size&&(!name.includes(st.label+':')||!name.includes(`${num(st.scope.measured)} ${noun(st.scope.measured,st.scope.universe)}`)))problems.push(['unnamed cover counts',name]);
        if(counts.size){equal(marks.ariaLabel,marks.title);for(const text of [st.label+':',`${num(st.scope.measured)} ${noun(st.scope.measured,st.scope.universe)}`])if(!marks.title.includes(text))problems.push(['unnamed band',text]);
          for(const n of [marks.parentElement,joint])if(!n.title.includes(marks.title)||!n.ariaLabel.includes(marks.title))problems.push([st.label,'missing breakdown']);}
      }
    }
    if(pose==='spread'&&scene.tracing){
      const st=steps[0],src=new Set(scene.layers.find(l=>l.id===st.from[0]).cells.map(c=>c.id)),counts=new Map();
      for(const l of st.links){if(l.from&&l.to)continue;const section=!l.from?'begun':l.outside_elements||!src.has(l.from)?'extra':'source';
        const k=section+'/'+l.state;counts.set(k,(counts.get(k)||0)+l.count)}
      for(const wire of stage.querySelectorAll('.fc-ink path'))if(wire.textContent.includes(': no counterpart listed at ')&&(wire.hasAttribute('data-rgx-tone')||wire.hasAttribute('data-rgx-dim')!==!!root.rgxExplorer.state.highlight))problems.push(['outcome without a link',wire.textContent]);
      const shown=stage.querySelectorAll('.fc-spine [data-section]');equal(shown.length,counts.size);
      for(const b of shown){const section=b.dataset.section,n=counts.get(section+'/'+b.dataset.rgxTone);
        equal(b.textContent,`${num(n)} ${scene.listing?.mode==='complete'?'':'listed '}${noun(n,section==='source'?st.scope?.universe||'units':'units')}`)}
    }
    for(const p of stage.querySelectorAll('.fc-panel:not(.fc-wing)')){
      const index=p.querySelector('.fc-index'),first=p.querySelector('.fc-tile');if(!first)continue;
      const file=scene.layers.find(f=>f.id===p.dataset.panel),within=cells.get(first.dataset.id).within;
      const st=pose==='spread'?steps[0]:scene.steps.find(s=>s.from.includes(file.id));
      let list=file.cells.filter(c=>c.within===within);
      if(pose==='spread'&&file.id===st.to){const rank=new Map();const ids=[...stage.querySelector(`[data-panel="${CSS.escape(st.from[0])}"]`).querySelectorAll('.fc-tile')].map(n=>n.dataset.id);
        const targets=new Set(list.map(c=>c.id)),ancestor=(id,accept)=>{for(let c=cells.get(id);c;c=cells.get(c.within))if(accept(c.id))return c.id};
        for(const link of st.links){if(!link.from)continue;const id=ancestor(link.to,k=>targets.has(k)),i=ids.indexOf(ancestor(link.from,k=>ids.includes(k)));if(id)rank.set(id,Math.min(rank.get(id)??Infinity,i<0?ids.length+1:i))}
        list.sort((a,b)=>(rank.get(a.id)??ids.length)-(rank.get(b.id)??ids.length));}
      const direct=new Map(list.map(c=>[c.id,c.id]));for(const c of file.cells){let parent=c;while(parent&&!direct.has(parent.id))parent=cells.get(parent.within);if(parent)direct.set(c.id,direct.get(parent.id))}
      const tones=new Map();for(const l of st?.links||[]){if(l.outside_elements)continue;const id=direct.get(file.id===st.to?l.to:l.from);if(!id)continue;if(!tones.has(id))tones.set(id,new Map());const m=tones.get(id);m.set(l.state,(m.get(l.state)||0)+l.count)}
      const units=scene.listing?.mode==='complete'?'units':'listed units';
      for(const tile of p.querySelectorAll('.fc-tile:has(.fc-counts)')){
        const c=cells.get(tile.dataset.id),m=tones.get(c.id)||new Map(),summary=tile.querySelector('.fc-counts');
        equal(summary.textContent,`${unit(c.holds.total,'member')}${[...m.values()].map(num).join('')}${m.size?' '+noun([...m.values()].reduce((a,b)=>a+b,0),units):''}`);
        equal([...tile.querySelectorAll('.fc-band i')].map(i=>[i.dataset.rgxTone,+i.style.flexGrow]).sort().toString(),[...m].sort().toString());
        if(m.size&&!tile.ariaLabel.endsWith(noun([...m.values()].reduce((a,b)=>a+b,0),units)))problems.push(['unnamed tile units',c.id]);
      }
      if(!index)continue;
      const ticks=index.querySelector('.fc-ticks');if(ticks.childElementCount>ticks.clientWidth/2)problems.push(['too many ticks',file.label]);
      for(const [i,tick] of [...ticks.children].entries()){
        const start=Math.floor(i*list.length/ticks.childElementCount),end=Math.floor((i+1)*list.length/ticks.childElementCount),sum=new Map();let neutral=0;
        for(const c of list.slice(start,end)){if(!tones.has(c.id))neutral++;for(const [state,n] of tones.get(c.id)||[])sum.set(state,(sum.get(state)||0)+n)}
        equal([...tick.children].map(n=>[n.dataset.rgxTone,+n.style.flexGrow]).sort().toString(),[...sum].sort().toString());
        if(neutral&&!tick.title.includes('No link at this step: '+neutral))problems.push(['unlinked entry',tick.title]);
      }
    }
    for(const b of stage.querySelectorAll('.fc-tile[data-id],.fc-facing[data-id]')){
      const c=cells.get(b.dataset.id),p=cells.get(c.within),prefix=p?.address?.replace(/\/$/,'')+'/';
      const relative=pose==='solo'&&b.matches('.fc-tile')&&p&&(c.label.startsWith(p.label+'.')||c.label.endsWith('…'))&&c.address?.startsWith(prefix)&&c.address.slice(prefix.length);
      equal(b.querySelector('strong').textContent,relative||c.label);
    }
    const visible=n=>n.checkVisibility({visibilityProperty:true}),overlaps=(a,b)=>a.left<b.right-.5&&a.right>b.left+.5&&a.top<b.bottom-.5&&a.bottom>b.top+.5;
    const tiles=[...stage.querySelectorAll('.fc-panel .fc-tile')];
    for(const b of [...tiles,...stage.querySelectorAll('.fc-facing')])if(!stage.hasAttribute('data-flight')&&visible(b)&&!visible(b.querySelector('strong')))problems.push(['hidden name',b.dataset.id]);
    if(pose==='solo'&&!stage.hasAttribute('data-flight'))for(const tile of tiles){
      const name=tile.querySelector('.fc-name strong'),range=document.createRange();
      for(const text of name.childNodes)if(text.nodeType===Node.TEXT_NODE){range.selectNodeContents(text);const rects=[...range.getClientRects()];
        if(rects.length>1&&rects.reduce((sum,r)=>sum+r.width,0)<=name.parentElement.clientWidth+.5)problems.push(['avoidable split',text.textContent]);}
      if(frame.width>1100&&tile.closest('.fc-panel').querySelector('.fc-index')&&getComputedStyle(name).fontSize!=='13px')problems.push(['scaled paged name',tile.dataset.id]);
    }
    const ending=stage.querySelector('.fc-end-plate');
    if(ending&&!stage.hasAttribute('data-flight')){
      const page=stage.querySelector('.fc-panel:not(.fc-wing)').getBoundingClientRect(),r=ending.getBoundingClientRect();
      const below=r.top>=page.bottom-.5,ctx=document.createElement('canvas').getContext('2d');
      if(below&&(Math.abs(page.left-r.left)>1||Math.abs(page.width-r.width)>1))problems.push(['ending not aligned below page',page.width,r.width]);
      if(!below&&frame.width<590)problems.push(['ending beside narrow page',frame.width]);
      for(const name of ending.querySelectorAll('strong')){
        const font=getComputedStyle(name);ctx.font=`${font.fontWeight} ${font.fontSize} ${font.fontFamily}`;
        const measure=Math.min(ctx.measureText('0').width*22,ctx.measureText(name.textContent).width);
        if(!below&&name.getBoundingClientRect().width<measure-1)problems.push(['short ending measure',name.textContent,measure]);
      }
    }
    if(pose!=='strip'&&!stage.hasAttribute('data-flight')){
      const obstacles=[...tiles,...stage.querySelectorAll('.fc-panel .fc-ancestor')].map(n=>[n,n.getBoundingClientRect()]);
      for(const n of stage.querySelectorAll('.fc-wing,.fc-facing,.fc-end-plate'))if(visible(n))for(const [b,r] of obstacles)if(overlaps(n.getBoundingClientRect(),r))problems.push(['mark on front',n.dataset.id||n.dataset.panel||n.className,b.dataset.id||b.className,[n.offsetLeft,n.offsetTop,r.x-frame.x,r.y-frame.y,r.width,r.height]]);
      for(const path of stage.querySelectorAll('.fc-ink path[d]'))for(const length of [0,path.getTotalLength()]){
        const point=path.getPointAtLength(length).matrixTransform(path.getScreenCTM());
        const radius=Number(path.getAttribute('stroke-width'))/2;
        for(const tile of tiles)if(overlaps({left:point.x-radius,right:point.x+radius,top:point.y-radius,bottom:point.y+radius},tile.getBoundingClientRect()))problems.push(['ribbon end on tile',tile.dataset.id,path.textContent,[point.x,point.y]]);
      }
    }
    if(!stage.hasAttribute('data-flight'))for(const face of stage.querySelectorAll('.fc-panel,.fc-ancestor,.fc-end-plate')){if(!visible(face))continue;
      const r=face.getBoundingClientRect();if(r.left<frame.left-1||r.right>frame.right+1||r.top<frame.top-1||r.bottom>frame.bottom+1)problems.push([face.className,'outside plate',[r.x-frame.x,r.y-frame.y,r.width,r.height],[frame.width,frame.height],stage.scrollTop]);
    }
    const overlays=[...stage.querySelectorAll('.fc-facing,.fc-end-plate,.fc-more-peers,.fc-stop,.fc-travel,.fc-rule,.fc-joint,.fc-spine button')].filter(n=>n.checkVisibility({visibilityProperty:true}));
    for(const [i,a] of overlays.entries())for(const b of overlays.slice(i+1)){
      const x=a.getBoundingClientRect(),y=b.getBoundingClientRect();if(x.left<y.right-.5&&x.right>y.left+.5&&x.top<y.bottom-.5&&x.bottom>y.top+.5)problems.push(['overlapping marks',a.title,b.title]);
    }
    const walk=document.createTreeWalker(stage,NodeFilter.SHOW_TEXT);while(walk.nextNode()){
      const t=walk.currentNode,n=t.parentElement;if(!t.textContent.trim()||n.closest('svg,.fc-options')||!n.checkVisibility({visibilityProperty:true}))continue;
      const range=document.createRange();range.selectNodeContents(t);const r=range.getBoundingClientRect();
      for(const token of t.textContent.matchAll(n.closest('.fc-end-plate')?/[^\s._/:\-]+/gu:/\d[\d,]*|[^\s]:|×\s*\d+/g)){
        range.setStart(t,token.index);range.setEnd(t,token.index+token[0].length);
        if(new Set([...range.getClientRects()].map(r=>Math.round(r.top))).size>1)problems.push([token[0],'split label']);
      }
      const panel=n.closest('.fc-panel'),face=n.closest('.fc-ancestor,.fc-tile,.fc-cover,.fc-facing,.fc-joint')||panel||stage,b=face.getBoundingClientRect();
      if(panel){const m=new DOMMatrix(getComputedStyle(panel).transform);if(Math.abs(m.m33-1)>.001)problems.push([t.textContent,'turned face'])}
      const plane=panel||face,scale=plane.offsetWidth?plane.getBoundingClientRect().width/parseFloat(getComputedStyle(plane).width):1;
      if(parseFloat(getComputedStyle(n).fontSize)*scale<11.98||r.left<Math.max(b.left,frame.left)-1||r.right>Math.min(b.right,frame.right)+1||r.top<Math.max(b.top,frame.top)-1||r.bottom>Math.min(b.bottom,frame.bottom)+1)problems.push([t.textContent,'cut or small',r.height]);
    }
    return problems;
  }
  const heading=dlg.querySelector('.rgx-clusters>h3 span');
  equal(heading.previousElementSibling.textContent,tab.ariaLabel);
  equal(tab.title.startsWith(tab.ariaLabel),true);
  // A connector must enter the edge of a visible mark, with a straight
  // approach long enough for the arrowhead, never through an intervening label.
  const shapes=[...board.querySelectorAll('.rgx-mark')].map(g=>g.querySelectorAll(':scope > .rgx-shape')).map(rs=>rs[rs.length-1].getBBox());
  const near=(a,b)=>Math.abs(a-b)<.1;
  for(const marker of board.querySelectorAll('marker')){
    // Gecko reports an empty box for paths in <defs>. Measure the same
    // path in the board's coordinate system without painting it.
    const path=marker.querySelector('path').cloneNode(false);
    path.setAttribute('visibility','hidden');board.append(path);
    const edge=path.getBBox();path.remove();
    if(!near(edge.x+edge.width,marker.refX.baseVal.value))problems.push(['connector extends past marker',marker.id]);
  }
  for(const path of board.querySelectorAll('.rgx-connector')){
    const len=path.getTotalLength(),end=path.getPointAtLength(len),tail=path.getPointAtLength(len-10);
    if(Math.hypot(end.x-tail.x,end.y-tail.y)<9.9)problems.push(['short approach',path.getAttribute('d')]);
    if(!shapes.some(r=>near(end.x,tail.x)?(near(end.y,r.y)||near(end.y,r.y+r.height))&&end.x>r.x&&end.x<r.x+r.width:
      (near(end.x,r.x)||near(end.x,r.x+r.width))&&end.y>r.y&&end.y<r.y+r.height))problems.push(['detached arrow',end.x,end.y]);
    if(key==='difference'){
      const d=board.dataset.rgxAxis==='down',start=path.getPointAtLength(0);
      for(const p of [start,end])if(!shapes.some(r=>d?near(p.x,r.x+r.width/2)&&(near(p.y,r.y)||near(p.y,r.y+r.height)):
        near(p.y,r.y+r.height/2)&&(near(p.x,r.x)||near(p.x,r.x+r.width))))problems.push(['off-center comparison',p.x,p.y]);
    }
  }
  const note=st=>{
    const sampled=scene.listing?.mode==='sampled',source=new Set(scene.layers.find(f=>f.id===st.from[0])?.cells.map(c=>c.id));
    const by=new Map();let outsideEnds=0;const ends=['excluded','omitted','refused','not_written','consumed','failed','unknown'];
    for(const l of st.links)if(ends.includes(l.state)){if(l.outside_elements||l.from&&!source.has(l.from))outsideEnds+=l.count;else by.set(l.state,(by.get(l.state)||0)+l.count)}
    const left=(by.get('excluded')||0)+(by.get('omitted')||0),other=[...by].filter(([s])=>!['omitted','excluded'].includes(s));
    const states=other.map(([s,n])=>`${num(n)} ${s.replaceAll('_',' ')}`);
    if(!st.scope||!st.totals)return `The record gives no totals for this step. Listed links (${scene.listing?.mode||'rule ribbons'}): ${num(st.links.length)}.`;
    if(!st.to){const share=st.measures.find(m=>m.id==='refusal.declared'&&m.form==='share'&&m.of>0);const verdict=st.outcome==='refused'&&share?(share.value===share.of?'Refused as declared':share.value===0?'Refused without a declared code':'Refused'):({held:'Held',failed:'Not held',refused:'Refused',unchecked:'Not checked'})[st.outcome];return `${verdict}. No target${states.length?': '+states.join(', '):''}.`}
    const gap=st.scope.measured-st.totals.carried-[...by.values()].reduce((a,b)=>a+b,0);
    const closure=gap>0?`${num(gap)} not accounted for`:gap<0?`${num(-gap)} more than measured`:states.length?'':sampled||st.totals.ended!==left+outsideEnds?'closure not established':'none unaccounted for';
    return `${num(st.scope.measured)} ${noun(st.scope.measured,st.scope.universe)} measured: ${[`${num(st.totals.carried)} carried`,`${num(left)} left out`,...states].join(', ')}${sampled?' (sampled listing)':''}${closure?'; '+closure:''}.`;
  };
  const outcomes={failed:'not held',unchecked:'not checked',refused:'refused'},other=steps.filter(s=>s.outcome!=='held').map(s=>`${s.label}: ${outcomes[s.outcome]}`);
  const answer={account:steps.length===1?note(steps[0]):`${held}.${other.length?' '+other.join('; ')+'.':''}`,rules:`${used}. Rules count applications; the ends count units on listed links.`,omitted:`${unit(rows.size,'row')} for declared exclusions and omissions of the measured source.`,difference:(diff?`${num(diff)} of ${unit(pairs,'listed pair')} differ in recorded text or kind.`:`No difference in recorded text or kind is shown for ${unit(pairs,'listed pair')}.`)+' Recorded text is cut to 48 characters.'};
  if(key==='trace'){
    const id=board.querySelector('[data-rgx-current]')?.dataset.rgxEndpoint;
    if(!id)answer.trace='Find an element or select a container to follow its listed links.';
    else {
      const c=cells.get(id),front=new Set([id]),reached=new Set(),ends=new Set();
      if(c.holds)for(const n of cells.values())if(front.has(n.within))front.add(n.id);
      for(const src of front)for(const st of scene.steps)for(const l of st.links.filter(l=>l.from===src)){
        if(l.to){reached.add(l.to);if(cells.get(l.to).count===1)front.add(l.to);}
        else ends.add(`${st.label}, ${l.state.replaceAll('_',' ')}`);
      }
      const files=scene.layers.filter(f=>!f.cells.includes(c) && f.cells.some(n=>reached.has(n.id))).map(f=>f.label);
      const result=[files.length && `reaches ${files.join(', ')}`,ends.size && `ends at ${[...ends].join('; ')}`].filter(Boolean).join('; ');
      const lead=`${c.label}${c.count>1?` (group of ${num(c.count)})`:''} ${result || 'has no further listed target'}.`;
      if(!heading.textContent.startsWith(lead))problems.push([heading.textContent,lead]);
    }
  }
  if(answer[key])equal(heading.textContent,answer[key]);
  if(key==='account')for(const st of steps){

    const sentence=steps.length===1?heading.textContent:[...board.querySelectorAll('.rgx-step-head')].find(g=>g.getAttribute('aria-label').startsWith(st.label+', '))?.getAttribute('aria-label');
    if(!sentence?.includes(note(st)))problems.push([st.label,sentence,note(st)]);
  }
  if(key==='omitted')for(const st of steps){
    const counts=new Map();for(const l of st.links.filter(l=>['excluded','omitted'].includes(l.state))){
      const label=st.rules[l.rule]?.label || l.state[0].toUpperCase()+l.state.slice(1),u=l.outside_elements?cells.get(l.from).kind:st.scope.universe;
      const k=`${label}~${u}`;counts.set(k,(counts.get(k)||0)+l.count);
    }
    const marks=new Map([...board.querySelectorAll('.rgx-matrix-cell')].map(c=>[c.getAttribute('aria-label'),c]));
    const bars=new Map([...board.querySelectorAll('.rgx-band')].map(r=>[r.querySelector('title').textContent,r]));
    for(const [k,n] of counts){
      const [label,u]=k.split('~'),name=`${st.label}, ${label}: ${num(n)} ${noun(n,u)}`,mark=marks.get(name),bar=bars.get(name);
      if(!mark || !bar){problems.push([name,'missing cell or bar']);continue;}
      const peak=Math.max(...[...counts].filter(([key])=>key.split('~')[1]===u).map(([,v])=>v));
      const fraction=bar.getBBox().width/(mark.querySelector('.rgx-shape').getBBox().width-14);
      if(Math.abs(fraction-n/peak)>.001)problems.push([name,'bar scale',fraction,n/peak]);
    }
  }
  for(const line of board.querySelectorAll('tspan')){
    const r=line.closest('.rgx-mark').querySelector('rect.rgx-shape').getBBox(),l=line.getBBox();
    if(l.x<r.x-1 || l.x+l.width>r.x+r.width+1 || l.y+l.height>r.y+r.height+1)problems.push([line.textContent,'outside node']);
  }
  if(heading.parentElement.scrollWidth>heading.parentElement.clientWidth+1)problems.push(['answer clipped']);
  return problems;
}
