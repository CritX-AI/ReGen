// SPDX-License-Identifier: Apache-2.0
// Run in a browser against the assembled native/WASM packages.
const require = (condition, message) => { if (!condition) throw new Error(message); };
const sameBytes = (left, right) => left.length === right.length && left.every((byte,index) => byte === right[index]);
async function rejects(action, message) { let rejected=false;try{await action();}catch{rejected=true;}require(rejected,message); }
export async function diagramLocalStudioRegression(manifestLocator) {
  const manifest=new URL(manifestLocator,location.href),{LocalStudioModel}=await import(new URL('./local-studio.mjs',manifest));
  await rejects(()=>LocalStudioModel.open(manifest,{packageFormat:'regen.logo-studio-package/1',modelId:'regen.diagram-palette-studio'}),'wrong package format admitted');
  await rejects(()=>LocalStudioModel.open(manifest,{packageFormat:'regen.diagram-studio-package/1',modelId:'regen.logo.cut-aperture'}),'wrong explicitly selected model admitted');
  const model=await LocalStudioModel.open(manifest,{packageFormat:'regen.diagram-studio-package/1',modelId:'regen.diagram-palette-studio'});
  try {
    // open itself requires exact initial complete native/WASM result equality.
    const initial=model.exportState(),source=model.state.book_json,projection=model.projection;
    const preview=new DOMParser().parseFromString(projection.preview_html,'text/html');
    const book=preview.querySelector('section[data-rgd-preview]');
    require(preview.getElementById(book.getAttribute('aria-describedby'))?.textContent===JSON.parse(source).description,
      'The native preview must describe the book');
    const triadic = palette => palette.design.kind === 'harmony' && palette.design.scheme === 'triadic';
    require(!('palette' in JSON.parse(source)) && triadic(JSON.parse(projection.export_json).palette),
      'The starter uses the renderer default and exports its Triadic configuration');
    const view=projection.controls.views[0].id;
    const next=await model.projectContext({format:'regen.diagram-view/1',view,selection:null,appearance:'dark'});
    require(sameBytes(initial,model.exportState()),'context changed exact authored state');
    require(next.revision===projection.revision&&next.export_json===projection.export_json,'context changed revision or exported configuration');
    require(next.products.length===3&&next.products.some(product=>product.id==='diagram-palette-viewport'&&product.media_type==='image/svg+xml'),'native image product population incomplete');
    require(Number.isSafeInteger(next.mapping.viewport.width)&&Number.isSafeInteger(next.mapping.viewport.height)&&next.mapping.viewport.box_unit==='hundredth_px','native camera geometry absent');
    const presentation={labels:'compact',relations:false,minimap:true,inspector:true,framing:'focus',expanded:true};
    const displayed=await model.projectContext({format:'regen.diagram-view/1',view,selection:null,appearance:'dark',presentation});
    require(sameBytes(initial,model.exportState())&&displayed.export_json===projection.export_json,'display options changed authored export');
    require(Object.keys(presentation).every(key=>displayed.mapping.viewport.options[key]===presentation[key]),'native display options failed to combine');
    require(displayed.preview_svg!==next.preview_svg&&displayed.preview_svg.includes('data-rgv-labels=\"compact\"')&&displayed.preview_svg.includes('data-rgv-relations=\"false\"'),'image controls did not change native SVG');
    const inherited=await model.projectContext({format:'regen.diagram-view/1',view,selection:null,appearance:'dark',presentation:{labels:null,minimap:false}});
    require(inherited.mapping.viewport.options.labels==='full'&&inherited.mapping.viewport.options.minimap===false,'null reader field did not inherit native default');
    const first=next.controls.elements[0];
    await model.projectContext({format:'regen.diagram-view/1',view,selection:{kind:first.kind,id:first.id},appearance:'light'});
    require(sameBytes(initial,model.exportState())&&model.projection.export_json===projection.export_json,'selection changed authored export');
    const beforeRejected=model.projection.preview_html;
    await rejects(()=>model.projectContext({format:'regen.diagram-view/1',view,selection:{kind:'node',id:'missing-element'},appearance:'light'}),'unknown selected element admitted');
    require(sameBytes(initial,model.exportState())&&model.projection.preview_html===beforeRejected,'rejected context partially committed');
    await rejects(()=>model.replaceBook(` \n${source}`,{format:'regen.diagram-view/1',view,selection:{kind:'node',id:'missing-element'},appearance:'light'}),'replacement with invalid context admitted');
    require(sameBytes(initial,model.exportState())&&model.projection.preview_html===beforeRejected,'rejected replacement projection committed source or context');
    await rejects(()=>model.replaceBook('{"format":'),'malformed replacement admitted');
    require(sameBytes(initial,model.exportState())&&model.projection.preview_html===beforeRejected,'malformed replacement changed the selected study');
    await model.projectContext(null);
    const palette=structuredClone(model.projection.configuration.palette);palette.title='Browser regression palette';palette.design={kind:'literal',colors:['#102030','#A0B0C0']};palette.swatches=[];palette.rules=[];palette.manual=[];
    await model.apply({kind:'set_palette',palette});
    require(model.state.revision===1&&model.state.book_json===source,'palette edit changed source text or wrong revision');
    const exportText=model.projection.export_json,configuration=JSON.parse(exportText);
    require(configuration.view===null&&configuration.palette.title===palette.title,'reusable configuration export is not complete');
    const encoder=new TextEncoder();
    for(const product of model.projection.products){
      const text=product.id==='diagram-palette-config'?exportText:product.id==='diagram-palette-preview'?model.projection.preview_html:product.id==='diagram-palette-viewport'?model.projection.preview_svg:null;
      require(text!==null,'unexpected native product');const bytes=encoder.encode(text);
      const hash=[...new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))].map(byte=>byte.toString(16).padStart(2,'0')).join('');
      require(bytes.length===product.bytes&&hash===product.sha256,'native product UTF-8 bytes differ from binding');
    }
    const changed=model.exportState();await model.apply({kind:'noop'});require(sameBytes(changed,model.exportState()),'noop changed exact state');
    await rejects(()=>model.apply({kind:'set_palette',palette:{...palette,tint:41}}),'invalid palette admitted');require(sameBytes(changed,model.exportState()),'invalid palette partially committed');
    const imported={...model.state,book_json:` \n${source}\n\t`};await model.importState(encoder.encode(JSON.stringify(imported)));
    require(model.state.book_json===imported.book_json,'import normalized exact authored book text');
    const saved = {...model.state, configuration:{...configuration,palette:{...palette,design:{kind:'brand'}}}};
    await model.importState(encoder.encode(JSON.stringify(saved)));
    require(triadic(model.projection.configuration.palette) && model.projection.configuration.palette.title===palette.title, 'Saved brand design must read as Triadic without replacing the palette name');
    await model.reset();require(sameBytes(initial,model.exportState()),'reset did not restore exact initial state');
    return {model:model.identity.model.id,native_wasm_initial_equality:true,context_non_authoring:true,palette_edit_import_export:true};
  }finally{model.close();}
}
export async function logoLocalStudioRegression(manifestLocator) {
  const manifest=new URL(manifestLocator,location.href),{LocalStudioModel}=await import(new URL('./local-studio.mjs',manifest));
  const model=await LocalStudioModel.open(manifest,{packageFormat:'regen.logo-studio-package/1',modelId:'regen.logo.cut-aperture'});
  try {
    const initial=model.exportState();await model.apply({kind:'rename',name:'Shared local client regression'});
    await model.capture('shared-client-mark','mark');await model.select('shared-client-mark');
    require(model.snapshots.snapshots.find(snapshot=>snapshot.id==='shared-client-mark')?.selection==='selected','Logo capture/select migration failed');
    const changed=model.exportState();await model.importState(changed);require(sameBytes(changed,model.exportState()),'Logo explicit state import changed bytes');
    await model.reset();require(sameBytes(initial,model.exportState()),'Logo reset migration failed');
    return {model:model.identity.model.id,native_wasm_initial_equality:true,capture_select_import_reset:true};
  }finally{model.close();}
}

// Run on the assembled Studio page after its real worker has become ready.
export async function diagramCameraRegression() {
  const ready = () => new Promise((resolve, reject) => {
    const button = document.querySelector('#export-palette');
    if (!button.disabled) { resolve(); return; }
    const observer = new MutationObserver(() => {
      if (!button.disabled) { clearTimeout(timer); observer.disconnect(); resolve(); }
    });
    const timer = setTimeout(() => { observer.disconnect(); reject(new Error('Native preview did not settle')); }, 15000);
    observer.observe(button, { attributes: true, attributeFilter: ['disabled'] });
  });
  const choose = async (selector, value) => {
    const control = document.querySelector(selector);
    control.value = value; control.dispatchEvent(new Event('change', { bubbles: true })); await ready();
  };
  const camera = () => document.querySelector('#preview-camera');
  const snapshot = () => camera().regenViewport.snapshot();
  const sameCamera = (a, b) => Math.abs(a.zoom-b.zoom)<1e-9 && a.center.every((n,i)=>Math.abs(n-b.center[i])<2);
  await ready();
  const checkAppearance = theme => {
    require(document.documentElement.dataset.theme === theme && document.querySelector('#appearance').value === theme, 'Studio appearance disagrees with its control');
    const image = decodeURIComponent(document.querySelector('#preview-frame').nativeImageSource);
    require(image.includes(`data-rgd-appearance="${theme}"`), 'Native preview disagrees with Studio appearance');
  };
  checkAppearance('dark');
  require(!document.querySelector('#draft-label,.boundary,#model-status,.gallery-intro,.preview-note'), 'Removed Studio copy is still present');
  const design = document.querySelector('#design-select');
  require(design.value === 'triadic' && !design.querySelector('option[value="brand"]'), 'Studio must open with Triadic and no brand choice');
  require(!camera().closest('.rgv-workspace').querySelector('.rg-full-control'), 'The whole-page preview must not offer a frame-only full screen');
  await choose('[data-rgv-option=framing]', 'overview');
  await choose('#element-select', '');
  document.querySelector('.rgv-tools button:nth-of-type(3)').click();
  document.querySelector('.rgv-tools button:nth-of-type(2)').click();
  // At phone width the zoomed overview need not contain the renderer.
  const target = JSON.parse(document.querySelector('#native-identity').textContent).geometry.targets.find(t=>t.node==='renderer');
  camera().regenViewport.reveal(target.boxes.map(box=>box.map(v=>v/100)));
  const overview = snapshot();
  const state = () => [document.querySelector('#preview-frame').srcdoc,document.querySelector('#preview-source iframe').srcdoc,document.querySelector('.studio-viewport-context h3').textContent,document.querySelector('.studio-viewport-context p').textContent];
  const rest = state();
  require(rest[2] && rest[3], 'Expected a view title and description at rest');
  await choose('#element-select', JSON.stringify({ kind:'node', id:'renderer' }));
  require(sameCamera(overview, snapshot()), 'Selecting an already visible node reset the overview camera');
  const record = () => JSON.parse(document.querySelector('#mapping-record').textContent);
  const source = document.querySelector('#diagram-source').value;
  for (const route of ['close', 'Escape', 'background']) {
    const stage = document.querySelector('#preview-stage');
    require(record().selection?.id === 'renderer' && stage.querySelector('.rgv-map-selection rect'), 'Expected selected native record and highlight');
    if (route === 'close') stage.querySelector('.rgv-close').click();
    else if (route === 'Escape') camera().dispatchEvent(new KeyboardEvent('keydown', {key:route, bubbles:true}));
    else {
      const box = camera().getBoundingClientRect();
      camera().dispatchEvent(new MouseEvent('click', {clientX:box.left+1, clientY:box.top+1, bubbles:true}));
    }
    await ready();
    require(!record().selection && !document.querySelector('#element-select').value
      && !document.querySelector('#element-label').value && document.querySelector('#diagram-source').value === source
      && !stage.querySelector('.rgv-map-selection rect') && stage.querySelector('.rgv-workspace[data-rgv-context="true"]')
      && state().every((value,i)=>value===rest[i]), `${route} left a selected record or highlight`);
    const split = stage.querySelector('.rgv-separator'), held = JSON.stringify(camera().getBoundingClientRect());
    stage.querySelector('.rgv-close').click();
    require(split.checkVisibility() && !stage.querySelector('.studio-viewport-context').checkVisibility(), 'Closing the view pane hid its separator');
    // The view pane lies over the preview's edge: closing and reopening it neither moves nor resizes the preview.
    require(JSON.stringify(camera().getBoundingClientRect()) === held, 'Closing the view pane moved or resized the preview');
    split.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));
    require(stage.querySelector('.studio-viewport-context').checkVisibility(), 'Separator did not restore the view pane');
    require(JSON.stringify(camera().getBoundingClientRect()) === held, 'Reopening the view pane moved or resized the preview');
    // Home sets the smallest open pane, which the separator reports as its minimum; Enter restores the size.
    split.dispatchEvent(new KeyboardEvent('keydown',{key:'Home',bubbles:true}));
    require(stage.querySelector('.studio-viewport-context').checkVisibility() && Math.abs(+split.getAttribute('aria-valuenow') - +split.getAttribute('aria-valuemin')) <= 1, 'Home did not set the smallest open pane');
    split.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));
    await choose('#element-select', JSON.stringify({kind:'node', id:'renderer'}));
  }
  // A press on the preview selects the box under the pointer and keeps the reader's camera, as in a reader.
  await choose('#element-select', '');
  await choose('[data-rgv-option=framing]', 'focus');
  document.querySelector('.rgv-tools [aria-label="Fit the whole drawing"]').click();
  const pressed = target.boxes[0].map(v=>v/100);
  // Only part of the box is in the pane, its centre still is: a selection without the press would move the camera to it.
  const painted = () => new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
  const zoomIn = document.querySelector('.rgv-tools [aria-label="Zoom in"]');
  camera().scrollIntoView({block:'center'});
  const onScreen = () => {
    const f=camera().querySelector('.rgv-frame').getBoundingClientRect(), k=camera().regenViewport.scale(), p=camera().getBoundingClientRect();
    const b=[f.left+pressed[0]*k,f.top+pressed[1]*k,f.left+(pressed[0]+pressed[2])*k,f.top+(pressed[1]+pressed[3])*k];
    return {b,p,centre:[(b[0]+b[2])/2,(b[1]+b[3])/2]};
  };
  for (let i=0;i<3;i++) { zoomIn.click(); await painted(); }
  for (const [axis,cut] of [['scrollLeft',(b,p)=>b[0]-p.left+(b[2]-b[0])/4],['scrollLeft',(b,p)=>b[2]-p.right-(b[2]-b[0])/4],['scrollTop',(b,p)=>b[1]-p.top+(b[3]-b[1])/4],['scrollTop',(b,p)=>b[3]-p.bottom-(b[3]-b[1])/4]]) {
    const {b,p}=onScreen(); camera()[axis]+=cut(b,p); await painted();
    const now=onScreen(), partly=now.b[0]<now.p.left-1 || now.b[2]>now.p.right+1 || now.b[1]<now.p.top-1 || now.b[3]>now.p.bottom+1;
    if (partly && now.centre[0]>now.p.left && now.centre[0]<now.p.right && now.centre[1]>now.p.top && now.centre[1]<now.p.bottom) break;
  }
  {
    const {b,p,centre}=onScreen();
    require(b[0]<p.left-1 || b[2]>p.right+1 || b[1]<p.top-1 || b[3]>p.bottom+1, 'The pressed box is wholly inside the pane: the press would keep the camera without its origin');
    require(document.elementFromPoint(...centre)?.closest('#preview-camera') && centre[0]>p.left && centre[0]<p.right && centre[1]>p.top && centre[1]<p.bottom, 'The centre of the partly shown box is not in the pane');
  }
  const held = snapshot(), frame = camera().querySelector('.rgv-frame').getBoundingClientRect(), k = camera().regenViewport.scale();
  // Delay delivery, not computation: the selection still comes from the real worker.
  const {LocalStudioModel} = await import(new URL('local-studio.mjs',location.href));
  const project = LocalStudioModel.prototype.projectContext;
  LocalStudioModel.prototype.projectContext = async function(context) {
    const result = await project.call(this,context); await new Promise(resolve=>setTimeout(resolve,5100)); return result;
  };
  try {
    camera().dispatchEvent(new MouseEvent('click', {clientX:frame.left+(pressed[0]+pressed[2]/2)*k, clientY:frame.top+(pressed[1]+pressed[3]/2)*k, bubbles:true}));
    await ready();
  } finally { LocalStudioModel.prototype.projectContext = project; }
  require(record().selection?.id === 'renderer', 'A press on the preview did not select the box under it');
  require(sameCamera(held, snapshot()), 'A press on the preview moved its camera');
  // A fresh picker request for the same node is navigation, not the preceding press.
  await choose('#element-select', '');
  const fitWhole = document.querySelector('.rgv-tools [aria-label="Fit the whole drawing"]'); fitWhole.click();
  const all = JSON.parse(document.querySelector('#native-identity').textContent).geometry.targets;
  const distant = all.filter(t=>t.node!==target.node).sort((a,b)=>{
    const distance=t=>Math.hypot(t.boxes[0][0]-target.boxes[0][0],t.boxes[0][1]-target.boxes[0][1]);
    return distance(b)-distance(a);
  })[0];
  const screen = () => {
    const f=camera().querySelector('.rgv-frame').getBoundingClientRect(), k=camera().regenViewport.scale();
    return [f.left+(pressed[0]+pressed[2]/2)*k,f.top+(pressed[1]+pressed[3]/2)*k];
  };
  const [x,y]=screen(); camera().dispatchEvent(new MouseEvent('click',{clientX:x,clientY:y,bubbles:true})); await ready();
  await choose('#element-select',JSON.stringify({kind:'node',id:distant.node}));
  camera().regenViewport.focus(distant.boxes.map(b=>b.map(v=>v/100)));
  const inPane = () => { const [x,y]=screen(), r=camera().getBoundingClientRect();return x>=r.left && x<r.right && y>=r.top && y<r.bottom; };
  require(!inPane(),'The distant target did not take the preceding selection off screen');
  await choose('#element-select',JSON.stringify({kind:'node',id:target.node}));
  require(inPane(),'A later picker request inherited the preview press and left its node off screen');
  // The card keeps clear of what a selection protects: a selected arrow its endpoints, a selected box its
  // directly connected boxes, including a change view's arrows before and after the change.
  const original = window.RegenViewport, protectedBy = [];
  window.RegenViewport = {mount:(...args) => {
    const controller = original.mount(...args), select = controller.selection;
    controller.selection = (boxes, options = {}) => { protectedBy.push(options.around || []); return select(boxes, options); };
    return controller;
  }};
  const neighbours = () => {
    const around = protectedBy.at(-1) || [], targets = JSON.parse(document.querySelector('#native-identity').textContent).geometry.targets;
    const same = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < .01);
    return targets.filter(t => t.boxes.some(box => around.some(a => same(a, box.map(v => v/100))))).map(t => t.node).sort();
  };
  const openSample = async id => {
    const gallery = document.querySelector('#diagram-gallery');
    if (!gallery.open) { const opened = new Promise(r => gallery.addEventListener('toggle', r, {once:true})); document.querySelector('#browse-diagrams').click(); await opened; }
    if (!document.querySelector('#replacement-confirmation').hidden) {
      const confirm = document.querySelector('#confirm-replacement'); confirm.checked = true; confirm.dispatchEvent(new Event('change', {bubbles:true}));
    }
    document.querySelector(`[data-open-sample="${id}"]`).click(); await ready();
    require(JSON.parse(document.querySelector('#diagram-source').value).views.some(v => v.id === document.querySelector('#view-select').value), `the ${id} sample did not open`);
  };
  // Each case is judged on its own: a wrong set for one does not hide the others.
  const misses = [];
  const expectNeighbours = async (selection, expected, what) => {
    const value = JSON.stringify(selection);
    require([...document.querySelector('#element-select').options].some(o => o.value === value), `${what} is not offered by the element picker`);
    protectedBy.length = 0; await choose('#element-select', value);
    require(record().selection?.kind === selection.kind && record().selection?.id === selection.id, `${what} was not selected`);
    if (JSON.stringify(neighbours()) !== JSON.stringify([...expected].sort())) misses.push(`${what} protected ${JSON.stringify(neighbours())}, expected ${JSON.stringify([...expected].sort())}`);
  };
  try {
    const shown = () => JSON.parse(document.querySelector('#diagram-source').value).views.find(v => v.id === document.querySelector('#view-select').value);
    const arrow = shown().edges.find(e => e.from !== e.to);
    await expectNeighbours({kind:'edge', id:arrow.id}, [arrow.from, arrow.to], `the arrow ${arrow.id}`);
    await openSample('architecture-delta');
    const delta = shown(), ends = e => [e.before, e.after].filter(Boolean).flatMap(v => [v.from, v.to]);
    const changed = delta.edges.find(e => e.before && e.after && ends(e).length === 4 && new Set(ends(e)).size === 3);
    require(changed, 'the change view has no arrow whose endpoint changed');
    await expectNeighbours({kind:'edge', id:changed.id}, new Set(ends(changed)), `the changed arrow ${changed.id}`);
    const box = delta.nodes.find(n => delta.edges.filter(e => ends(e).includes(n.id)).some(e => !e.before) && delta.edges.filter(e => ends(e).includes(n.id)).some(e => !e.after));
    require(box, 'the change view has no box with a removed and an added arrow');
    const peers = new Set(delta.edges.flatMap(e => ends(e).includes(box.id) ? ends(e) : []).filter(id => id !== box.id));
    await expectNeighbours({kind:'node', id:box.id}, peers, `the changed box ${box.id}`);
    await openSample('architecture');
    require(!misses.length, misses.join('; '));
  } finally { window.RegenViewport = original; }
  document.querySelector('.rgv-tools button:nth-of-type(2)').click();
  camera().scrollLeft += 40;
  const before = snapshot();
  await choose('#appearance', 'light'); checkAppearance('light');
  require(sameCamera(before, snapshot()), 'Appearance projection discarded the reader camera');
  const title = document.querySelector('#palette-title');
  title.value += ' camera regression'; title.dispatchEvent(new Event('input', { bubbles:true }));
  await ready();
  require(sameCamera(before, snapshot()), 'Palette projection discarded the reader camera');
  return { overview_selection_preserved:true, appearance_camera_preserved:true, palette_camera_preserved:true };
}

// The next two run from outside the page, with a Playwright page (or one with the same mouse, keyboard and
// evaluate), on an assembled Studio after diagramCameraRegression and before diagramWorkbenchRegression.
const settled = page => page.waitForFunction(() => !document.querySelector('#export-source').disabled && !document.querySelector('#apply-structure').disabled, null, {timeout: 20000});
const centre = (page, selector) => page.evaluate(selector => { const e = document.querySelector(selector); e.scrollIntoView({block: 'center'}); const r = e.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, selector);
const press = async (page, selector) => { const at = await centre(page, selector); await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up(); };

// The camera bar: the zoom, fit and opening-view controls carry the reader's icons and names; every control
// is apart from the others; Display options, opened by a real click on its summary, shows each of its
// settings with a visible label, hit at its centre and not cut by any box around it.
export async function diagramCameraBarRegression(page) {
  await settled(page);
  const names = await page.evaluate(() => [...document.querySelectorAll('#preview-stage .rgv-tools .rgv-zoom button')].map(b => [b.getAttribute('aria-label'), b.querySelector('svg[data-carbon]')?.dataset.carbon || null, b.textContent.trim()]));
  require(JSON.stringify(names) === JSON.stringify([['Zoom out', 'zoom--out', ''], ['Zoom in', 'zoom--in', ''], ['Fit the whole drawing', 'fit-to-screen', ''], ['Back to the opening view', 'reset', '']]),
    `camera controls do not carry the reader's icons and names: ${JSON.stringify(names)}`);
  const apart = await page.evaluate(() => {
    const bar = document.querySelector('#preview-stage .rgv-tools'), out = [];
    const parts = [...bar.querySelectorAll(':scope button:not([hidden]),:scope>.rgv-minimap,:scope>.rgv-options>summary')].filter(c => c.checkVisibility({visibilityProperty: true})).map(c => [c, c.getBoundingClientRect()]);
    parts.forEach(([a, r], i) => parts.slice(i + 1).forEach(([b, q]) => { if (Math.min(r.right, q.right) - Math.max(r.left, q.left) > .5 && Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top) > .5) out.push(`${a.getAttribute('aria-label') || a.textContent} and ${b.getAttribute('aria-label') || b.textContent}`); }));
    return out;
  });
  require(!apart.length, `Camera controls overlap: ${apart.join('; ')}`);
  await press(page, '#preview-stage .rgv-tools>.rgv-options>summary');
  const shown = await page.evaluate(async () => {
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const options = document.querySelector('#preview-stage .rgv-tools>.rgv-options'), problems = [], labels = [];
    if (!options.open) return {problems: ['a click did not open Display options'], labels};
    for (const row of options.querySelectorAll('label')) {
      if (!row.checkVisibility({visibilityProperty: true})) continue;
      const name = [...row.childNodes].filter(n => n.nodeType === Node.TEXT_NODE).map(n => n.textContent).join('').trim(), r = row.getBoundingClientRect();
      if (!name || r.width < 1 || r.height < 1) { problems.push(`a setting without a visible label: ${row.outerHTML.slice(0, 80)}`); continue; }
      labels.push(name);
      if (!row.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))) problems.push(`${name} is not hit at its centre`);
      for (let box = row.parentElement; box && box !== document.body; box = box.parentElement) {
        const css = getComputedStyle(box); if (css.overflowX === 'visible' && css.overflowY === 'visible') continue;
        const c = box.getBoundingClientRect();
        if (!(r.left >= c.left - .5 && r.right <= c.right + .5 && r.top >= c.top - .5 && r.bottom <= c.bottom + .5)) problems.push(`${name} is cut`);
      }
    }
    return {problems, labels, mapless: !!options.closest('[data-rgv-mapless]')};
  });
  require(!shown.problems.length, `Display options: ${shown.problems.join('; ')}`);
  const expected = ['Labels', 'Emphasize relations', ...(shown.mapless ? [] : ['Show minimap']), 'Show inspector', 'Selection framing', 'Expand canvas'];
  require(JSON.stringify(shown.labels) === JSON.stringify(expected), `Display options shows ${JSON.stringify(shown.labels)}, expected ${JSON.stringify(expected)}`);
  await press(page, '#preview-stage .rgv-tools>.rgv-options>summary');
  return {reader_icons_and_names: true, camera_bar_apart: true, display_options_labelled: shown.labels};
}

// A view title typed with real keys into its authoring field reaches the admitted source, the view index and
// the preview.
export async function diagramTypedTitleRegression(page, title = 'Typed view title') {
  await settled(page);
  require(await page.evaluate(() => document.querySelectorAll('[id="view-title"]').length === 1 && document.getElementById('view-title').matches('input')), 'the view title field is not the only element with its id');
  const viewId = await page.evaluate(() => JSON.parse(document.getElementById('diagram-source').value).views[0].id);
  await page.evaluate(id => { const select = document.getElementById('view-select'); if (select.value !== id) { select.value = id; select.dispatchEvent(new Event('change', {bubbles: true})); } }, viewId);
  await settled(page);
  // The field sits in the collapsed "Edit current view and selection"; a person opens it first.
  if (!await page.evaluate(() => document.getElementById('view-title').closest('details').open)) {
    await page.evaluate(() => { document.getElementById('view-title').closest('details').querySelector(':scope>summary').id ||= 'structure-summary'; });
    await press(page, '#structure-summary');
  }
  require(await page.evaluate(() => !document.getElementById('view-title').disabled && document.getElementById('view-title').checkVisibility()), 'the view title field is not shown or not enabled');
  await press(page, '#view-title');
  require(await page.evaluate(() => document.activeElement?.id === 'view-title'), 'a click did not focus the view title field');
  await page.keyboard.press('Control+A'); await page.keyboard.press('Backspace');
  await page.keyboard.type(title);
  require(await page.evaluate(title => document.getElementById('view-title').value === title, title), 'typing did not reach the view title field');
  await press(page, '#apply-structure'); await settled(page);
  const result = await page.evaluate(({title, viewId}) => ({
    admitted: JSON.parse(document.getElementById('diagram-source').value).views[0].title === title,
    index: document.getElementById('view-select').value === viewId && document.getElementById('view-select').selectedOptions[0].textContent.includes(title),
  }), {title, viewId});
  require(result.admitted, 'the typed view title was not admitted');
  require(result.index, 'the typed view title did not reach the view index');
  await page.waitForFunction(title => document.getElementById('preview-context').textContent.startsWith(title), title, {timeout: 20000});
  return {typed_title_admitted: true, view_index: true, preview: true};
}

// Run with the model request refused by the browser transport.
export function diagramModelFailureRegression() {
  const error = document.querySelector('#preview-stage').previousElementSibling;
  require(error.checkVisibility() && error.getAttribute('role') === 'alert'
    && error.textContent === 'The diagram model could not start; reload the page to try again.', 'Missing preview recovery instruction');
  require(document.querySelector('#export-source').disabled, 'Failed model enabled authoring');
}

// Run on a fresh assembled page. The parent drives real browser downloads and
// reimports the saved study, then compares their bytes with the returned source/bindings.
export async function diagramWorkbenchRegression() {
  const $ = id => document.getElementById(id);
  const waitFor = predicate => new Promise((resolve, reject) => {
    if (predicate()) { resolve(); return; }
    const observer = new MutationObserver(() => {
      if (predicate()) { clearTimeout(timer); observer.disconnect(); resolve(); }
    });
    const timer = setTimeout(() => { observer.disconnect(); reject(new Error(`Workbench did not settle: ${$('error-text').textContent}`)); }, 20000);
    observer.observe(document.body, { attributes:true, childList:true, characterData:true, subtree:true });
  });
  const ready = () => waitFor(() => !$('export-source').disabled);
  const input = (id, value) => { $(id).value = value; $(id).dispatchEvent(new Event('input', { bubbles:true })); };
  const select = (id, value) => { $(id).value = value; $(id).dispatchEvent(new Event('change', { bubbles:true })); };
  await ready();
  const cards = [...document.querySelectorAll('[data-sample-card]')];
  const ids = cards.map(card => card.dataset.sampleCard);
  const sameCamera = (left, right) => Math.abs(left.zoom - right.zoom) < 1e-9 && left.center.every((value, index) => Math.abs(value - right.center[index]) < 2);
  const painted = async () => { await new Promise(requestAnimationFrame); await new Promise(requestAnimationFrame); };
  const manifest = await (await fetch('./studio-manifest.json', { credentials:'omit' })).json();
  const browse = async () => {
    if ($('diagram-gallery').open) return;
    const opened = new Promise(resolve => $('diagram-gallery').addEventListener('toggle', resolve, { once:true }));
    $('browse-diagrams').click(); await opened;
  };
  const openCard = async id => {
    await browse();
    const button = document.querySelector(`[data-open-sample="${id}"]`);
    if (!$('replacement-confirmation').hidden) {
      require(button.disabled, 'replacement did not require fresh confirmation');
      $('confirm-replacement').checked = true;
      $('confirm-replacement').dispatchEvent(new Event('change', { bubbles:true }));
    }
    button.click(); await ready();
    require(!$('diagram-gallery').open, 'opening a diagram did not return to the workbench');
  };
  require(ids.length === 15 && new Set(ids).size === 15, 'all typed examples plus palette mappings must be discoverable');
  const corner = document.createElement('canvas');
  corner.width = corner.height = 1;
  const pixel = corner.getContext('2d', { willReadFrequently:true });
  for (const id of ids) {
    await browse();
    const card = cards.find(card => card.dataset.sampleCard === id), image = card.querySelector('img');
    image.scrollIntoView({ block:'center', behavior:'instant' }); await image.decode();
    require(image.naturalWidth > 0 && image.naturalHeight > 0, `native thumbnail did not render: ${id}`);
    pixel.clearRect(0, 0, 1, 1);
    pixel.drawImage(image, 0, 0);
    require(pixel.getImageData(0, 0, 1, 1).data[3] === 0, `opaque thumbnail canvas: ${id}`);
    await openCard(id);
    require($('error').hidden, `native example refused: ${id}`);
    const sample = manifest.samples.find(item => item.id === id);
    const expectedSource = await (await fetch(sample.path, { credentials:'omit' })).text();
    require($('diagram-source').value === expectedSource, `example did not become the exact admitted source: ${id}`);
  }
  const exploded = manifest.samples.find(sample => sample.kind === 'exploded_axonometric');
  await openCard(exploded.id);
  select('element-select', JSON.stringify({ kind:'node', id:'board' })); await ready();
  require($('view-select').value === 'sensor-parts' && !$('explore-child').hidden, 'selected board did not expose its admitted child');
  const nestedSource = $('diagram-source').value, nestedPaletteTitle = $('palette-title').value;
  input('palette-title', `${nestedPaletteTitle} nested study`); await ready();
  const authoredStudy = async () => {
    let blob;
    const original = URL.createObjectURL;
    const capture = event => {
      if (event.target.closest('a[download]')) event.preventDefault();
    };
    URL.createObjectURL = value => { blob = value; return original.call(URL, value); };
    document.addEventListener('click', capture, true);
    try {
      $('export-study').click(); require(blob instanceof Blob, 'study export did not produce real bytes');
      return new Uint8Array(await blob.arrayBuffer());
    } finally {
      URL.createObjectURL = original; document.removeEventListener('click', capture, true);
    }
  };
  const unchangedContext = () => $('view-select').value === 'sensor-parts' && $('element-select').value === JSON.stringify({ kind:'node', id:'board' });
  const blockedNavigation = () => {
    require($('explore-child').disabled && $('export-source').disabled, 'pending draft did not guard nested navigation and exports');
    $('explore-child').click();
    require(unchangedContext() && $('view-breadcrumbs').children.length === 1, 'blocked navigation corrupted the current path');
  };
  input('diagram-source', '{"pending":'); blockedNavigation();
  require($('diagram-source').value === '{"pending":', 'navigation lost pending source');
  $('restore-source').click(); await ready();
  input('rules', '['); blockedNavigation();
  require($('rules').value === '[', 'navigation lost pending rules');
  $('discard-inputs').click(); await ready();
  const override = document.querySelector('[data-semantic-id="element-tone-hex"]');
  override.value = '#123456'; override.dispatchEvent(new Event('input', { bubbles:true })); blockedNavigation();
  require(override.value === '#123456', 'navigation lost pending override');
  $('discard-inputs').click(); await ready();
  const invalidBase = document.querySelector('[data-semantic-id="base-tone-hex"]');
  invalidBase.value = '#12'; invalidBase.dispatchEvent(new Event('input', { bubbles:true })); blockedNavigation();
  require(invalidBase.value === '#12', 'navigation lost invalid palette');
  $('discard-inputs').click(); await ready();
  const chooseOption = async (name, value) => {
    const control = document.querySelector(`[data-rgv-option="${name}"]`);
    control.value = value; control.dispatchEvent(new Event('change', { bubbles:true })); await ready();
  };
  await chooseOption('framing', 'overview'); await chooseOption('labels', 'compact');
  document.querySelector('.rgv-tools button:nth-of-type(2)').click();
  await painted();
  const parentCamera = $('preview-camera').regenViewport.snapshot(), parentOptions = $('preview-camera').regenViewport.options();
  const beforeNesting = await authoredStudy(), nestedRevision = JSON.parse($('native-identity').textContent).authored_revision;
  $('explore-child').focus(); $('explore-child').click(); await ready();
  require($('view-select').value === 'board-detail' && $('view-breadcrumbs').children.length === 2, 'board exploration did not descend into the finer assembly');
  require(document.activeElement === $('view-up'), 'descent lost navigation focus');
  if (innerWidth <= 800) {
    const navigation = $('view-navigation').getBoundingClientRect();
    require(navigation.top >= 0 && navigation.top < innerHeight / 4,
      'nested navigation left its destination controls away from the viewport start');
  }
  const staticMotion = matchMedia('(prefers-reduced-motion: reduce)').matches || !$('navigation-motion').checked;
  const cues = document.getElementById('navigation-cue')?.getAnimations() || [];
  require(staticMotion ? cues.length === 0 : cues.length === 1 && cues[0].effect.getTiming().duration > 0
    && cues[0].effect.getTiming().duration <= 300, 'navigation motion did not honor the reader preference');
  await Promise.all(cues.map(cue => cue.finished));
  require(sameBytes(beforeNesting, await authoredStudy()), 'descent or motion changed exact authored study bytes');
  await chooseOption('framing', 'overview'); await chooseOption('labels', 'full');
  document.querySelector('.rgv-tools button:nth-of-type(2)').click();
  await painted();
  const childCamera = $('preview-camera').regenViewport.snapshot();
  $('view-up').click(); await ready();
  await painted();
  const returnedCamera = $('preview-camera').regenViewport.snapshot();
  require(unchangedContext() && document.activeElement === $('explore-child'), 'return did not restore selected board and action focus');
  require(sameCamera(returnedCamera, parentCamera) && JSON.stringify($('preview-camera').regenViewport.options()) === JSON.stringify(parentOptions), 'return discarded parent camera or options');
  $('explore-child').click(); await ready();
  require(sameCamera($('preview-camera').regenViewport.snapshot(), childCamera), 'revisiting a child discarded its camera');
  document.querySelector('[data-view-ancestor="0"]').click(); await ready();
  require(unchangedContext() && $('view-breadcrumbs').children.length === 1, 'breadcrumb did not restore the exact parent path');
  require(sameBytes(beforeNesting, await authoredStudy()) && $('diagram-source').value === nestedSource
    && JSON.parse($('native-identity').textContent).authored_revision === nestedRevision, 'nesting changed source, palette or revision');
  await Promise.all((document.getElementById('navigation-cue')?.getAnimations() || []).map(cue => cue.finished));
  select('appearance', $('appearance').value === 'light' ? 'dark' : 'light'); await ready();
  require(!document.getElementById('navigation-cue'), 'appearance started an unrelated navigation cue');
  const appearance = $('appearance').value;
  require(cards.every(card => card.querySelector('source').media === (appearance === 'dark' ? 'all' : 'not all')), 'gallery ignored explicit Studio appearance');
  const sharedBook = JSON.parse(nestedSource);
  sharedBook.views.find(view => view.id === 'sensor-parts').nodes.find(node => node.id === 'cover').child = 'board-detail';
  input('diagram-source', JSON.stringify(sharedBook, null, 2)); $('apply-source').click(); await ready();
  select('element-select', JSON.stringify({ kind:'node', id:'cover' })); await ready();
  const sharedStudy = await authoredStudy();
  $('explore-child').click(); await ready();
  require($('view-select').value === 'board-detail', 'shared admitted child could not be reached from its second parent part');
  $('view-up').click(); await ready();
  require($('element-select').value === JSON.stringify({ kind:'node', id:'cover' }) && sameBytes(sharedStudy, await authoredStudy()),
    'shared-child return restored the other parent part or authored state');
  $('explore-child').click();
  input('palette-title', `${$('palette-title').value} during navigation`); await ready();
  require($('view-select').value === 'board-detail' && $('view-breadcrumbs').children.length === 2,
    'palette input during native navigation lost the accepted nesting path');
  $('view-up').click(); await ready();
  require($('element-select').value === JSON.stringify({ kind:'node', id:'cover' }), 'interrupted navigation lost its exact parent part');
  select('view-select', 'board-detail'); await ready();
  require($('view-breadcrumbs').children.length === 1 && $('view-up').hidden, 'sibling view index retained an unrelated descent path');
  select('view-select', 'sensor-parts'); await ready();
  await openCard('architecture');
  require($('view-breadcrumbs').children.length === 1 && $('view-up').hidden, 'source replacement retained the old nesting path');
  const source = $('diagram-source').value;
  $('apply-structure').click(); await ready();
  require($('diagram-source').value === source, 'no-op fields rewrote source formatting');
  const node = JSON.parse(source).views[0].nodes[0];
  select('element-select', JSON.stringify({ kind:'node', id:node.id })); await ready();
  require($('element-label').value === node.label, 'selected field was not initialized from admitted source');
  input('element-label', 'Studio authored label');
  require($('view-select').matches(':disabled') && $('export-source').disabled && $('import-diagram').disabled && $('sample-controls').disabled, 'field draft did not block context/export/replacement');
  $('apply-structure').click(); await ready();
  require(JSON.parse($('diagram-source').value).views[0].nodes[0].label === 'Studio authored label', 'field edit was not admitted');
  const book = JSON.parse($('diagram-source').value); book.views[0].description = 'Studio authored source description';
  const authored = ` \n${JSON.stringify(book, null, 2)}\n\t`;
  input('diagram-source', authored);
  const paletteTitle = $('palette-title').value;
  const oldFrame = $('preview-frame');
  input('palette-title', `${paletteTitle} retained draft`);
  await waitFor(() => $('preview-frame') !== oldFrame && !$('apply-source').disabled);
  require($('diagram-source').value === authored && $('export-palette').disabled, 'palette projection lost or omitted a source draft');
  $('apply-source').click(); await ready();
  require($('diagram-source').value === authored, 'native-admitted source bytes were normalized');
  const frame = $('preview-frame'), selection = $('element-select').value, view = $('view-select').value;
  input('diagram-source', '{"format":');
  $('apply-source').click();
  await waitFor(() => !$('error').hidden);
  require($('diagram-source').value === '{"format":' && $('preview-frame') === frame, 'refusal lost the draft or last valid preview');
  require($('element-select').value === selection && $('view-select').value === view, 'refusal changed reading context');
  $('restore-source').click(); await ready();
  require($('diagram-source').value === authored, 'restore did not recover exact admitted source');
  require($('preview-frame').getAttribute('sandbox') === '', 'native image lost empty sandbox isolation');
  input('diagram-source', authored + '\n');
  const base = document.querySelector('[data-semantic-id="base-tone-hex"]');
  base.value = '#12'; base.dispatchEvent(new Event('input', { bubbles:true }));
  require($('apply-source').disabled, 'diagram Apply may discard an unrelated invalid palette draft');
  $('restore-source').click();
  require(base.value === '#12' && !base.checkValidity() && $('export-source').disabled,
    'diagram Restore cleared an unrelated palette error');
  $('discard-inputs').click(); await ready();
  input('view-title', $('view-title').value + ' pending');
  const restoredFrame = $('preview-frame');
  select('design-select', 'literal');
  await waitFor(() => $('preview-frame') !== restoredFrame && !$('apply-structure').disabled);
  input('literal-colors', '#not-a-color');
  await waitFor(() => !$('error').hidden);
  require($('apply-structure').disabled, 'field Apply may discard a native-rejected palette draft');
  $('restore-structure').click();
  require($('literal-colors').value === '#not-a-color' && $('export-source').disabled,
    'field Restore cleared a native palette rejection');
  $('discard-inputs').click(); await ready();
  const retained = authored.replaceAll('\n', '\r\n');
  const transfer = new DataTransfer();
  transfer.items.add(new File([retained], 'crlf-diagram.json', { type:'application/json' }));
  $('import-diagram').files = transfer.files;
  $('import-diagram').dispatchEvent(new Event('change', { bubbles:true })); await ready();
  const revision = JSON.parse($('native-identity').textContent).authored_revision;
  $('diagram-source').dispatchEvent(new Event('input', { bubbles:true }));
  $('apply-source').click(); await ready();
  require(JSON.parse($('native-identity').textContent).authored_revision === revision,
    'untouched CRLF source was normalized and committed by Apply');
  return { all_examples_loaded:ids, native_thumbnail_cards:true, nested_navigation:true,
    exact_nested_study_preserved:true, per_view_camera_options:true, navigation_drafts_guarded:true,
    navigation_motion:staticMotion ? 'static' : `${cues[0].effect.getTiming().duration}ms`, structure_and_source_authoring:true, exact_noop_source:true,
    drafts_retained:true, refusal_recovery:true, mixed_palette_errors_preserved:true,
    untouched_crlf_preserved:true, authored_source:retained,
    palette_title:`${paletteTitle} retained draft`, products:JSON.parse($('native-identity').textContent) };
}
