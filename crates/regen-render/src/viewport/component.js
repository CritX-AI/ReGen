/* SPDX-License-Identifier: Apache-2.0
 * One physical camera for native SVG and image-admitted scenes. No authored writes. */
(() => {
  'use strict';
  if (window.RegenViewport) return;
  const ns = 'http://www.w3.org/2000/svg';
  const svg = (tag, attrs = {}) => { const item = document.createElementNS(ns, tag); for (const [name, value] of Object.entries(attrs)) item.setAttribute(name, value); return item; };
  const clamp = (n, lo, hi) => Math.max(lo, Math.min(hi, n));
  let mounted = 0;
  const dockSizes = new WeakMap();
  // One window-level Tab marker without per-view rAF scheduling: Tab retains the pending KeyboardEvent with one
  // next-frame expiration, capture-phase focusin consumes it on the first focus transition (ignoring defaultPrevented
  // Tab events even when focus() runs synchronously inside the same handler) and starts only the target toolbar's
  // two-frame hold when its dock is visibly rendered, and any non-Tab keydown, wheel, touch or press clears both.
  let tabEvent = null, tabKeyExpire = 0, cancelTabHold = null;
  const toolbarTabFocus = new WeakMap();
  const clearTabKey = () => {
    tabEvent = null;
    if (tabKeyExpire) { cancelAnimationFrame(tabKeyExpire); tabKeyExpire = 0; }
  };
  const clearTabFocus = () => { clearTabKey(); cancelTabHold?.(); };
  window.addEventListener('keydown', event => {
    if (event.key === 'Tab') {
      cancelTabHold?.(); clearTabKey();
      if (event.defaultPrevented) return;
      tabEvent = event;
      tabKeyExpire = requestAnimationFrame(() => { tabEvent = null; tabKeyExpire = 0; });
    } else clearTabFocus();
  }, {capture: true});
  window.addEventListener('keydown', event => { if (event.key === 'Tab' && event.defaultPrevented) clearTabKey(); });
  window.addEventListener('focusin', event => {
    const ev = tabEvent;
    if (!ev) return;
    clearTabKey();
    if (ev.defaultPrevented) return;
    const bar = event.target instanceof Element ? event.target.closest('.rgv-tools') : null;
    if (bar) toolbarTabFocus.get(bar)?.();
  }, {capture: true});
  for (const type of ['wheel', 'touchmove', 'pointerdown']) window.addEventListener(type, clearTabFocus, {capture: true, passive: true});
  const box = value => Array.isArray(value) && value.length === 4 && value.every(Number.isFinite);
  const bounds = boxes => { const x = Math.min(...boxes.map(b=>b[0])), y = Math.min(...boxes.map(b=>b[1])); return [x,y,Math.max(...boxes.map(b=>b[0]+b[2])),Math.max(...boxes.map(b=>b[1]+b[3]))]; };
  // `reading` opts a consumer into a legible opening camera: {frame, anchor, landmarks}
  // are functions returning world boxes; legible/scale/maximum are world-to-CSS scales
  // and may be functions. `present` names the surface and world on show when a
  // consumer keeps several drawings of one view and lets the page choose between them.
  function mount(host, {surface, world, options = {}, onOptions = () => {}, onCamera = () => {}, onPick = () => false, onReset = () => {}, onPresent = () => {}, minimapImage, pickSurface = false, reading = null, fullScreen = true, controls = null}) {
    if (host.regenViewport) return host.regenViewport;
    const embedded = !!host.closest('.rgd-book:not([data-rgd-preview]),.rge-exploration');
    const valid = box => Array.isArray(box) && box.length === 4 && box.every(Number.isFinite) && box[2] > 0 && box[3] > 0;
    if (!surface || !valid(world)) throw new Error('Invalid native viewport geometry.');
    const lifetime = new AbortController(), signal = lifetime.signal;
    let [wx, wy, width, height] = world;
    const read = reading ? {legible:.85, scale:1, maximum:1.25, pad:16, frame:() => [wx, wy, width, height], anchor:() => null, landmarks:() => [], present:null, ...reading} : null;
    const setting = name => typeof read[name] === 'function' ? read[name]() : read[name];
    let zoom = 1, fit = 1, maxZoom = 8, center = [wx + width / 2, wy + height / 2], selected = [], pointer = null, suppressClick = false, printing = false;
    // The opening camera stays responsive until the reader moves it.
    let pristine = !!read, homeZoom = 1, expected = [0, 0], landmarks = null, complete = false;
    const isScrollable = () => host.scrollHeight > host.clientHeight + 1 || host.scrollWidth > host.clientWidth + 1;
    const touches = new Map(); let pinch = null;
    const prefs = {...options};
    if (Object.keys(prefs).length !== 6 || !['compact','full'].includes(prefs.labels) || !['overview','focus'].includes(prefs.framing) || !['relations','minimap','inspector','expanded'].every(name=>typeof prefs[name]==='boolean')) throw new Error('Incomplete native presentation options.');
    const stage = document.createElement('div'); stage.className = 'rgv-stage';
    surface.before(stage); stage.append(surface); host.classList.add('rgv-viewport');
    // The host keeps the name its owner gave it; the keys are its description.
    const keys = document.createElement('span'); keys.id = `rgv-keys-${++mounted}`; keys.hidden = true;
    keys.textContent = 'Arrow keys pan, plus and minus zoom, zero fits the whole view.';
    if (!host.hasAttribute('aria-label') && !host.hasAttribute('aria-labelledby')) host.setAttribute('aria-label', 'Canvas');
    host.setAttribute('aria-describedby', keys.id);
    host.tabIndex = 0;
    const tools = document.createElement('div'); tools.className = 'rgv-tools'; tools.setAttribute('role', 'toolbar'); tools.setAttribute('aria-label', 'Canvas controls');
    const cluster = document.createElement('div'); cluster.className = 'rgv-zoom'; cluster.setAttribute('role', 'group'); cluster.setAttribute('aria-label', 'Zoom');
    // A diagram reader passes `controls.glyph`: every camera control is then one
    // icon in a fixed slot, and a control that cannot act stays focusable but inert.
    // A host with a camera bar of its own (Diagram Studio) passes `controls.ownBar` with the glyphs: its
    // zoom, fit and opening-view controls then carry the reader's icons and names in its own bar.
    const frameControls = !!controls?.glyph && !controls.ownBar, readerIcons = !!controls?.glyph;
    const inert = item => item.getAttribute('aria-disabled') === 'true';
    const button = (label, action, glyph) => {
      const item = document.createElement('button'); item.type = 'button'; item.textContent = glyph || label;
      if (glyph) { item.setAttribute('aria-label', label); item.title = label; item.classList.add('rgv-glyph'); }
      item.addEventListener('click', event => { if (!inert(item)) action(event); }, {signal}); cluster.append(item); return item;
    };
    const iconButton = (label, action, carbon) => {
      const item = button(label, action); item.className = 'rgv-icon'; item.setAttribute('aria-label', label); item.replaceChildren(controls.glyph(carbon));
      // In a bar of its own there is no frame tooltip: the browser's names the icon.
      if (!frameControls) { item.classList.add('rgv-glyph'); item.title = label; }
      return item;
    };
    const unavailable = (item, value) => {
      if (!frameControls) { item.disabled = value; return; }
      if (value) item.setAttribute('aria-disabled', 'true'); else item.removeAttribute('aria-disabled');
    };
    const out = readerIcons ? iconButton('Zoom out', () => scale(zoom / 1.25), 'zoom--out') : button('Zoom out', () => scale(zoom / 1.25), '−');
    const percent = document.createElement('output'); percent.setAttribute('aria-label', read ? 'Zoom level' : 'Zoom relative to fitted view'); cluster.append(percent);
    const into = readerIcons ? iconButton('Zoom in', () => scale(zoom * 1.25), 'zoom--in') : button('Zoom in', () => scale(zoom * 1.25), '+');
    const icon = (viewBox, attrs) => {
      const mark = svg('svg', {viewBox, width:20, height:20, 'aria-hidden':'true'});
      mark.append(svg('path', attrs)); return mark;
    };
    function actionButton(word, action, mark) {
      const item = button(word, action), label = document.createElement('span');
      label.textContent = word; item.replaceChildren(label, mark); item.className = 'rgv-action';
      item.title = `${word} view`; item.setAttribute('aria-label', item.title); return item;
    }
    const fitButton = readerIcons ? iconButton('Fit the whole drawing', () => whole(), 'fit-to-screen')
      : actionButton('Fit', () => whole(), icon('0 0 24 24', {d:'M3 5v14m18-14v14M6 12h12m-9-3-3 3 3 3m6-6 3 3-3 3',fill:'none',stroke:'currentColor','stroke-width':2}));
    function resetView() { const before = snapshot(); reset(); onReset(before); }
    const resetButton = readerIcons ? iconButton('Back to the opening view', resetView, 'reset')
      : actionButton('Reset', resetView, icon('0 0 32 32', {d:'M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z',fill:'currentColor'}));
    if (!readerIcons) into.title = 'Zoom in. Press the drawing, then use Alt and the wheel to zoom.';
    const settings = document.createElement('details'); settings.className = 'rgv-options';
    const summary = document.createElement('summary'); summary.textContent = 'Display options'; settings.append(summary);
    summary.title = summary.textContent; summary.setAttribute('aria-label', summary.title);
    summary.append(icon('0 0 24 24', {d:'M3 6h7m4 0h7M3 12h12m4 0h2M3 18h3m4 0h11M10 3v6m5 0v6m-9 0v6',fill:'none',stroke:'currentColor','stroke-width':2}));
    const fields = new Map();
    for (const [name, label, choices] of [['labels','Labels',['full','compact']],['relations','Emphasize relations'],['minimap','Show minimap'],['inspector','Show inspector'],['framing','Selection framing',['overview','focus']],['expanded','Expand canvas']]) {
      const row = document.createElement('label'); row.append(document.createTextNode(label + ' '));
      const input = document.createElement(choices ? 'select' : 'input');
      if (choices) for (const value of choices) { const option = document.createElement('option'); option.value = value; option.textContent = frameControls ? value[0].toUpperCase() + value.slice(1) : value; input.append(option); }
      else input.type = 'checkbox';
      input.dataset.rgvOption = name;
      input.addEventListener('change', () => { prefs[name] = choices ? input.value : input.checked; applyOptions(); if (name === 'framing' && prefs.framing === 'focus') frame(selected); }, {signal});
      row.append(input); settings.append(row); fields.set(name, input);
    }
    tools.append(cluster, settings);
    const map = svg('svg', {viewBox:world.join(' '), role:'img', 'aria-label':'Minimap: whole view, selection and visible frame. Arrow keys move the frame.', tabindex:'0', preserveAspectRatio:'xMidYMid meet', hidden:''});
    if (frameControls) { map.setAttribute('aria-label', 'Minimap'); map.setAttribute('aria-description', 'Shows the visible part. Arrow keys move it.'); }
    map.classList.add('rgv-minimap'); map.style.aspectRatio = `${width} / ${height}`;
    const marks = svg('g', {class:'rgv-map-marks'});
    const miniature = read ? marks : surface instanceof SVGElement ? svg('use', {href:`#${surface.querySelector(':scope > g[id]').id}`}) : svg('image', {href:minimapImage || surface.querySelector('img')?.src || '', x:wx, y:wy, width, height});
    if (!read && surface instanceof SVGElement) { const group = svg('g', {class:'rgd-svg'}); group.append(miniature); map.append(group); } else map.append(miniature);
    const highlights = svg('g', {class:'rgv-map-selection'}), viewFrame = svg('rect', {class:'rgv-map-frame', fill:'none'}); map.append(highlights, viewFrame);
    const footer = document.createElement('div'); footer.className = 'rgv-context-row';
    const workspace = document.createElement('div'); workspace.className = 'rgv-workspace';
    const canvas = document.createElement('div'); canvas.className = 'rgv-canvas';
    const probe = document.createElement('div'); probe.className = 'rgv-probe'; probe.setAttribute('aria-hidden', 'true');
    const pane = document.createElement('div'); pane.className = 'rgv-pane';
    host.before(workspace); pane.append(host, probe, keys); tools.insertBefore(map, settings);
    canvas.append(...(read ? [pane, tools] : [tools, pane])); workspace.append(canvas, footer);
    // The frame reads in visual order: drawing, inspector, then the bottom bar.
    if (frameControls) { workspace.dataset.rgvFrame = ''; workspace.append(tools); }
    const book = host.closest('.rgd-book');
    let fullControl = null;
    if (fullScreen && !host.closest('.rge-exploration') && !book?.querySelector(':scope > .rgd-index')) {
      fullControl = window.RegenFullScreen(workspace, frameControls ? workspace : book && embedded ? canvas : tools, signal).button;
    }
    if (embedded) {
      workspace.dataset.rgvEmbedded = '';
      if (!frameControls) canvas.append(pane, tools);
      percent.hidden = true; resetButton.hidden = !read;
      fields.get('expanded').parentElement.remove();
      // Text-only controls need a real target; a scene without labels or edges has neither.
      fields.get('labels').parentElement.hidden = !surface.querySelector('.rgd-technical,.rgd-prose');
    }
    if (read) workspace.dataset.rgvReading = 'true';
    const owner=host.closest('.rgd-book,.rge-exploration') || workspace.parentElement?.closest('figure,section') || host;
    const sizes=dockSizes.get(owner) || {}; dockSizes.set(owner,sizes);
    let separator, drag=null, lastPress=null, dismiss=()=>{}, toggleDock;
    const narrow = () => workspace.dataset.rgvNarrow === 'true';
    // Diagram inspectors always use the bottom track. Other hosts can
    // place a row or column beside the selection and resize it inward.
    let dock = null, opening = null, nearby = [], otherBoxes = [], resized = false, replace = true, explicit = false, measureMinimum;
    // Set while the article scrolls to reveal a control that Tab or Shift+Tab reached (Firefox scrolls it into view).
    let tabFocusScroll = false, tabFocusFrame = 0;
    const showDetails = document.createElement('button');
    showDetails.type = 'button'; showDetails.className = 'rgv-show-details'; showDetails.textContent = 'Show details'; showDetails.hidden = true;
    showDetails.addEventListener('click', () => {
      explicit = true;
      if (settings.contains(showDetails)) {
        settings.open = false;
        const more = settings.closest('.rgd-more'); if (more?.open) more.querySelector('summary').click();
      }
      replace = true; place(); footer.querySelector('.rgv-close')?.focus({preventScroll:true});
    }, {signal});
    const rowShape = () => frameControls || (dock?.shape ?? (narrow() ? 'row' : 'column')) === 'row';
    const sign = () => (rowShape() ? dock?.y === 'top' : dock?.x === 'left') ? -1 : 1;
    // Keep room for the drawing where the pane can hold both it and the readable card.
    const USABLE_DRAWING = 120;
    function limits(shape = rowShape() ? 'row' : 'column') {
      const rows = shape === 'row', extent=rows?workspace.clientHeight:workspace.clientWidth;
      const declared=parseFloat(workspace.style.getPropertyValue('--rgv-dock-min'))||0;
      let max=rows? Math.max(0,Math.min(extent-96,extent*(workspace.clientWidth<560?.48:.68))) : Math.max(0,extent-240);
      // Other hosts can request a column with a readable minimum width.
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      if (!rows) return {axis:'width',min:Math.min(max,readerIcons?16*rem:152),max};
      if (!frameControls) return {axis:'height',min:Math.min(max,Math.max(80,declared)),max};
      // The inspector owns a separate row. Its limit cannot depend on the
      // drawing's height, which changes as the reader moves the separator.
      const room = Math.max(0, extent - tools.offsetHeight);
      max = Math.floor(Math.min(room, Math.max(68, Math.min(max, room - USABLE_DRAWING))));
      return {axis:'height',min:Math.min(108, max),max};
    }
    function syncSeparator() {
      if (!separator || (!toggleDock && workspace.dataset.rgvContext!=='true') || workspace.closest('[hidden]')) return;
      const {axis,min,max}=limits(), chosen=sizes[axis];
      if (chosen===undefined) workspace.style.removeProperty('--rgv-dock-size');
      else workspace.style.setProperty('--rgv-dock-size',`${clamp(chosen,min,max)}px`);
      workspace.toggleAttribute('data-rgv-sized',chosen!==undefined);
      separator.setAttribute('aria-orientation',rowShape()?'horizontal':'vertical');
      // The ordinary minimum (Home) can exceed a capped card's opening size.
      separator.dataset.rgvMin=String(Math.round(min));
      // A placed panel takes its content's height; before it is placed a row keeps its smallest size.
      workspace.style.setProperty('--rgv-dock-floor',`${dock || !rowShape() ? 0 : Math.round(min)}px`);
      if (dock?.capped) workspace.style.setProperty('--rgv-dock-cap',`${Math.round(rowShape() ? dock.hmax : dock.w)}px`); else workspace.style.removeProperty('--rgv-dock-cap');
      // The dock's default size keeps within the same room as a chosen one.
      workspace.style.setProperty('--rgv-dock-room',`${Math.floor(max)}px`);
      const size=contextual ? Math.round(footer.getBoundingClientRect()[axis]) : 0;
      separator.setAttribute('aria-valuemin',Math.min(size,Math.round(min))); separator.setAttribute('aria-valuemax',Math.max(size,Math.round(max)));
      separator.setAttribute('aria-valuenow',size); separator.setAttribute('aria-valuetext',`${size} pixels`);
    }
    function resize(size, floor=Infinity) {
      const {axis,min,max}=limits();
      if (!resized && dock && sizes[axis]===undefined) opening = {...dock};
      const set = value => { if (!dock) return; if (axis === 'height') { dock.hmax = value; dock.fixed = true; } else dock.w = value; };
      // Between a smaller opening size and the smallest size the dock follows the pointer by its room alone.
      if(size<min && size>=floor && contextual && dock){set(Math.round(size)); dock.capped=true; resized=true; applyDock(); return;}
      if(size<min){if(contextual){drag=null; if(toggleDock)toggleDock(false);else dismiss();} return;}
      if(!contextual)toggleDock?.(true);
      // A size the reader chooses is theirs: it is no longer limited by the room beside the selection.
      resized=true; sizes[axis]=clamp(size,min,max); set(sizes[axis]); if (dock) dock.capped=false; applyDock();
    }
    function inspect(content, closeButton, toggle, minimum) {
      measureMinimum = minimum;
      footer.prepend(content); if(separator)return;
      const close=closeButton || document.createElement('button');
      close.type='button'; close.classList.add('rgv-close'); close.setAttribute('aria-label','Close details'); close.title='Close details';
      const cross=svg('svg',{viewBox:'0 0 24 24','aria-hidden':'true'});cross.append(svg('path',{d:'m6 6 12 12M6 18 18 6'}));close.replaceChildren(cross);
      if(!closeButton){
        content.prepend(close);close.addEventListener('click',()=>{selection([],{reframe:false});context(false);host.focus({preventScroll:true});},{signal});
      }
      dismiss=()=>{if(!toggle || selected.length)close.click();};
      toggleDock=toggle;
      workspace.toggleAttribute('data-rgv-collapsible',!!toggle);
      separator=document.createElement('div'); separator.className='rgv-separator'; separator.tabIndex=0;
      separator.setAttribute('role','separator'); separator.setAttribute('aria-label','Resize details');
      content.id ||= `${keys.id}-details`; separator.setAttribute('aria-controls',content.id);
      showDetails.setAttribute('aria-controls',content.id); footer.append(showDetails);
      // In a reader's frame the grip follows the inspector it resizes in the tab order.
      if (frameControls) footer.append(separator); else footer.prepend(separator);
      const coordinate=e=>rowShape()?e.clientY:e.clientX;
      separator.addEventListener('pointerdown',e=>{
        if(e.button!==0 || !e.isPrimary)return;
        drag={id:e.pointerId,origin:coordinate(e),size:contextual?footer.getBoundingClientRect()[limits().axis]:0};
        separator.setPointerCapture(e.pointerId);separator.focus({preventScroll:true});e.preventDefault();
      },{signal});
      separator.addEventListener('pointermove',e=>{if(drag?.id!==e.pointerId)return;
        const shift=(drag.origin-coordinate(e))*sign(); if(Math.abs(shift)>2)drag.moved=true;
        // A drag stops at the smallest open size; pulled 40px further, it closes the dock.
        // A dock opened smaller than its smallest size (to leave the selection in view) grows from where it is.
        const want=drag.size+shift, least=Math.min(limits().min, drag.size>0 ? Math.round(drag.size) : Infinity);
        if(drag.moved)resize(want<least && want>=least-40 ? least : want, least);
      },{signal});
      separator.addEventListener('pointerup',e=>{
        if(drag?.id!==e.pointerId)return;
        const point=coordinate(e);
        if(!drag.moved && lastPress && e.timeStamp-lastPress.time<500 && Math.abs(point-lastPress.point)<8){
          resetSize();lastPress=null;
        }else if(!drag.moved && !contextual)toggleDock?.(true);
        else lastPress=drag.moved?null:{point,time:e.timeStamp};
      },{signal});
      separator.addEventListener('lostpointercapture',()=>{drag=null; if(replace)place();},{signal});
      // The default size is the one the dock opened with, beside the selection.
      function resetSize(){
        delete sizes[limits().axis]; if(!contextual)toggleDock?.(true); resized=false;
        if (opening) { dock=opening; opening=null; applyDock(); }
        else { replace=true; place(); }
      }
      separator.addEventListener('keydown',e=>{
        if(e.key==='Enter'){e.preventDefault();resetSize();return;}
        const {axis,min,max}=limits(),now=contextual?footer.getBoundingClientRect()[axis]:0;
        // Shrinking stops at the smallest open size; the next step down closes the dock.
        const smaller=now>min+.5?Math.max(min,now-16):0;
        // The arrow pointing into the drawing enlarges the dock, the one pointing out of it shrinks it.
        const [grow,shrink]=rowShape()?['ArrowUp','ArrowDown']:['ArrowLeft','ArrowRight'], flip=sign()<0;
        const sizes={Home:min,End:max,[flip?shrink:grow]:Math.max(min,now+16),[flip?grow:shrink]:smaller};
        if(Object.hasOwn(sizes,e.key)){e.preventDefault();resize(sizes[e.key]);}
      },{signal});
      // Once the reader is using the card, scrolling the article must not replace its tab stops with an opener.
      content.addEventListener('focusin',()=>{explicit=true;},{signal});
      workspace.addEventListener('keydown',e=>{
        if(e.key==='Escape' && !e.defaultPrevented && workspace.dataset.rgvContext==='true' && !workspace.querySelector('.rgd-more[open],.rgd-about[aria-expanded="true"],[data-rge-inspector][open]')) {
          e.preventDefault();e.stopPropagation();dismiss();
        }
      },{signal});
      syncSeparator();
    }
    let contextual = true;
    const routes = svg('g', {class:'rgv-map-routes'}); miniature.parentElement.append(routes);
    function view() {
      const [ox,oy] = offset(), scale = fit*zoom;
      const left = Math.max(0,host.scrollLeft-ox), top = Math.max(0,host.scrollTop-oy);
      return [wx+left/scale,wy+top/scale,Math.min(width,(host.scrollLeft+host.clientWidth-ox)/scale)-left/scale,Math.min(height,(host.scrollTop+host.clientHeight-oy)/scale)-top/scale];
    }
    const inset = embedded && !read ? 24 : 0;
    // A horizontal scrollbar can come and go as the reader engages the canvas.
    // Center on the frame, while measuring visible content against the scrollport.
    const cameraHeight = () => embedded ? host.offsetHeight : host.clientHeight;
    function offset() { return [Math.max(inset,(host.clientWidth-width*fit*zoom)/2),Math.max(inset,(cameraHeight()-height*fit*zoom)/2)]; }
    function readCenter() {
      if (!host.clientWidth || !host.clientHeight) return;
      const [ox,oy] = offset(); center = [wx + (host.scrollLeft + host.clientWidth / 2 - ox) / (fit * zoom), wy + (host.scrollTop + cameraHeight() / 2 - oy) / (fit * zoom)];
      center = [clamp(center[0],wx,wx+width),clamp(center[1],wy,wy+height)];
    }
    function engaged() { return embedded ? !pristine && zoom > 1 + 1e-6 : zoom > Math.max(1, homeZoom) + 1e-6; }
    function updateMap() {
      const visible = view(); ['x','y','width','height'].forEach((name,index) => viewFrame.setAttribute(name,visible[index]));
      percent.value = `${Math.round((read ? fit : 1)*zoom*100)}%`; percent.textContent = percent.value; unavailable(out, zoom <= 1); unavailable(into, zoom >= maxZoom);
      host.dataset.rgvZoomed = String(read ? engaged() : zoom > 1);
      const partial = (width-visible[2])*fit*zoom > .5 || (height-visible[3])*fit*zoom > .5;
      host.dataset.rgvPannable = String(partial);
      viewFrame.toggleAttribute('hidden', !partial);
      unavailable(fitButton, zoom <= 1);
      unavailable(resetButton, read ? pristine && !selected.length : zoom <= 1);
      // The minimap keeps its slot; it shows only while part of the drawing is out of view.
      if (frameControls) {
        map.toggleAttribute('data-rgv-idle', !partial || !prefs.minimap);
        // A focused map that goes idle hands focus to the canvas it showed.
        if (map.hasAttribute('data-rgv-idle') && document.activeElement === map) host.focus({preventScroll:true});
      }
      if (embedded) {
        fields.get('inspector').parentElement.hidden = controls?.inspector === false || !selected.length;
        fields.get('framing').parentElement.hidden = !selected.length;
        fields.get('relations').parentElement.hidden = !selected.length || !(surface.querySelector('[data-relation-focus]') || routes.childElementCount && !map.hasAttribute('hidden'));
      }
      if (read && !map.hasAttribute('hidden') && !landmarks) {
        const boxes = read.landmarks().filter(box);
        if (boxes.length) { landmarks = boxes; marks.replaceChildren(...boxes.map(b=>svg('rect',{x:b[0],y:b[1],width:b[2],height:b[3],rx:6}))); }
      }
    }
    // Opening camera: the whole frame when its names stay legible, otherwise a
    // readable scale that starts at the entry anchor. Height follows the frame.
    function home() {
      const limit = probe.offsetHeight || host.clientHeight, cw = host.clientWidth, pad = setting('pad'), legible = setting('legible'), maximum = setting('maximum');
      // Candidate frames arrive widest first; the first one that stays legible wins.
      const offered = read.frame(), frames = (box(offered) ? [offered] : Array.isArray(offered) ? offered : []).filter(item => box(item) && item[2] > 0 && item[3] > 0);
      if (!frames.length) frames.push([wx, wy, width, height]);
      // Width decides: a frame that reads at this width is shown whole, and the
      // canvas takes the height it needs. The page scrolls; the canvas does not.
      const whole = item => (cw - 2*pad)/item[2];
      // A host that sizes the canvas itself (--rgv-fill: 1, the height in --rgv-max-height)
      // keeps that height: the frame is fitted into it whole while its names stay readable.
      const fill = getComputedStyle(workspace).getPropertyValue('--rgv-fill').trim() === '1';
      const fits = item => Math.min(maximum, whole(item), (limit - 2*pad)/item[3]);
      const readable = Math.min(legible, .45);
      const [fx,fy,fw,fh] = fill ? frames.find(item => fits(item) >= readable) || frames.at(-1)
        : frames.find(item => whole(item) >= legible) || frames.at(-1);
      let target = fill ? fits([fx,fy,fw,fh]) : whole([fx,fy,fw,fh]), anchored = target < (fill ? readable : legible);
      // Enlarging stops where the drawing would no longer fit the window's height.
      const roomy = fill ? target : Math.max(1, Math.min(maximum, (innerHeight*.9 - 2*pad)/fh));
      target = anchored ? read.scale : Math.min(target, roomy);
      complete = !anchored;
      const needed = Math.ceil(fh*target + 2*pad);
      const tall = fill ? limit : anchored ? (prefs.expanded ? limit : clamp(needed, Math.min(limit, 192), limit)) : Math.min(needed, 8192);
      workspace.style.setProperty('--rgv-height', `${tall}px`);
      const ch = host.clientHeight || tall, visible = [cw/target, ch/target], gap = pad/target;
      const start = anchored && box(read.anchor()) ? read.anchor() : [fx,fy,0,0];
      const along = (from, length, anchor, extent) => length + 2*gap <= extent ? from + length/2
        : clamp(anchor - 1.5*gap, from - gap, from + length + gap - extent) + extent/2;
      center = [along(fx,fw,start[0],visible[0]), along(fy,fh,start[1],visible[1])];
      return target;
    }
    // A native presentation can also reuse the surface with different
    // landmarks, even when two cases have exactly the same dimensions.
    let presentation;
    function adopt(next) {
      if (!next || (next.surface === surface && next.key === presentation) || !valid(next.world)) return false;
      presentation = next.key;
      for (const name of ['width','height','position','left','top']) surface.style.removeProperty(name);
      surface = next.surface; [wx, wy, width, height] = next.world;
      if (surface.parentElement !== stage) stage.append(surface);
      map.setAttribute('viewBox', next.world.join(' ')); map.style.aspectRatio = `${width} / ${height}`;
      landmarks = null; marks.replaceChildren(); highlights.replaceChildren(); selected = [];
      pristine = !!read; zoom = 1; center = [wx + width/2, wy + height/2];
      return true;
    }
    function layout() {
      opening = null; // A changed camera, frame or record needs a fresh automatic placement.
      if (printing || workspace.closest('[hidden]')) return;
      workspace.dataset.rgvNarrow = String(workspace.clientWidth < 880);
      // Below 392px the full bottom bar (eight slots in the worst case) does not fit: every frame that
      // narrow takes the compact slots alike, never a different order. Below 328px a frame has no
      // minimap and no map slot (data-rgv-mapless); the other controls keep their slots and order.
      // A camera bar that carries its own Display options (Diagram Studio's preview) takes the same
      // classes by its own width.
      if (frameControls || !embedded) {
        const mapless = workspace.clientWidth < 328;
        workspace.toggleAttribute('data-rgv-compact', workspace.clientWidth < 392);
        workspace.toggleAttribute('data-rgv-mapless', mapless);
        // Without a map its preference has nothing to show, and a focused map hands focus to the canvas.
        fields.get('minimap').parentElement.hidden = mapless;
        if (mapless && document.activeElement === map) host.focus({preventScroll:true});
      }
      if (frameControls) place();
      else syncSeparator();
      if (!host.clientWidth || !host.clientHeight) return;
      // Keep the button row intact even in a column too narrow for the map.
      if (embedded && !frameControls) workspace.toggleAttribute('data-rgv-map-shelf', prefs.minimap &&
        tools.clientWidth < (tools.querySelector('.rgd-about') ? 292 : read ? 236 : 190));
      if (read?.present && adopt(read.present())) onPresent();
      const target = !embedded && read && pristine ? home() : null;
      const previousFit = fit;
      fit = Math.min(Math.max(1,host.clientWidth-2*inset) / width, Math.max(1,host.clientHeight-2*inset) / height);
      // A dock opening can change both canvas dimensions. Keep a magnified
      // label at its chosen physical size rather than shrinking it a second time.
      if (embedded && !pristine && zoom > 1) zoom *= previousFit / fit;
      const frameFit=Math.min(Math.max(1,host.clientWidth-2*inset)/width,Math.max(1,workspace.clientHeight-2*inset)/height);
      maxZoom = embedded ? Math.max(2*frameFit,1.5)/fit : Math.max(8,(read ? 2*read.scale : 1)/fit);
      if (target !== null) homeZoom = zoom = Math.max(1, target/fit);
      if (embedded && pristine) {
        // Panning reserves a scrollbar gutter. Let the borderless frame decide
        // whether to fit so the resulting change in clientWidth cannot reverse it.
        const autoFit = read.traverse || (width > Math.max(1, host.offsetWidth - 2*inset) && fit >= 0.72 * read.scale);
        homeZoom = zoom = autoFit ? 1 : Math.max(1, read.scale / fit); complete = zoom <= 1;
        const anchor = !complete && read.anchor();
        center = anchor ? [anchor[0]+anchor[2]/2,anchor[1]+anchor[3]/2] : [wx+width/2,wy+height/2];
      }
      if (read?.traverse) maxZoom = Math.max(maxZoom, 3);
      zoom = clamp(zoom,1,maxZoom);
      const sw = width * fit * zoom, sh = height * fit * zoom, [ox,oy] = offset();
      stage.style.width = `${Math.max(host.clientWidth,sw + 2*inset)}px`; stage.style.height = `${Math.max(host.clientHeight,sh + 2*inset)}px`;
      surface.style.setProperty('width', `${sw}px`); surface.style.setProperty('height', `${sh}px`);
      surface.style.position = 'absolute'; surface.style.left = `${ox}px`; surface.style.top = `${oy}px`;
      host.dataset.rgvPannable = String(isScrollable());
      host.scrollLeft = (center[0]-wx)*fit*zoom+ox-host.clientWidth/2; host.scrollTop = (center[1]-wy)*fit*zoom+oy-cameraHeight()/2;
      expected = [host.scrollLeft, host.scrollTop];
      updateMap(); if (!frameControls) place();
      host.dataset.rgvPannable = String(isScrollable());
    }
    // Position and resize the context panel within its frame.
    const DOCK_VARS = ['--rgv-dock-w','--rgv-dock-h','--rgv-dock-hmax','--rgv-dock-cap'];
    function applyDock() {
      if (!dock) return;
      Object.assign(workspace.dataset, {rgvDockShape:dock.shape, rgvDockX:dock.x, rgvDockY:dock.y, rgvDockSide:dock.shape === 'row' ? dock.y : dock.x});
      workspace.toggleAttribute('data-rgv-dock-full', dock.w >= host.clientWidth - .5);
      // A panel with room for all of its content lays it out whole; a smaller one keeps room for its first rows.
      workspace.toggleAttribute('data-rgv-dock-natural', !!dock.fits);
      workspace.style.setProperty('--rgv-dock-w', `${Math.round(dock.w)}px`);
      workspace.style.setProperty('--rgv-dock-hmax', `${Math.round(dock.hmax)}px`);
      if (dock.fixed) workspace.style.setProperty('--rgv-dock-h', `${Math.round(dock.hmax)}px`); else workspace.style.removeProperty('--rgv-dock-h');
      syncSeparator();
    }
    function clearDock() {
      dock = opening = null; explicit = false; showDetails.hidden = true; workspace.removeAttribute('data-rgv-offer');
      for (const name of ['rgvDockShape','rgvDockX','rgvDockY','rgvDockSide']) delete workspace.dataset[name];
      workspace.removeAttribute('data-rgv-dock-full'); workspace.removeAttribute('data-rgv-dock-natural'); for (const name of DOCK_VARS) workspace.style.removeProperty(name);
    }
    // The panel's natural height at a width: its content laid out, unconstrained.
    function natural(w) {
      const style = footer.style, saved = {}, scrolled = [footer, ...footer.querySelectorAll('*')].filter(el => el.scrollTop || el.scrollLeft).map(el => [el, el.scrollTop, el.scrollLeft]);
      for (const name of ['width','height','maxHeight','minHeight','contain','alignSelf']) saved[name] = style[name];
      const was = workspace.hasAttribute('data-rgv-dock-natural'); workspace.setAttribute('data-rgv-dock-natural', '');
      Object.assign(style, {width:`${w}px`, height:'auto', maxHeight:'none', minHeight:'0', contain:'none', alignSelf:'start'});
      const measure = {height:footer.getBoundingClientRect().height, min:measureMinimum?.() || 0}; Object.assign(style, saved);
      if (!was) workspace.removeAttribute('data-rgv-dock-natural');
      for (const [el, top, left] of scrolled) { el.scrollTop = top; el.scrollLeft = left; }
      return measure;
    }
    // Diagram frames reserve a row. Other hosts consider a column (16rem to 22rem, 30% of the pane between) at either side, top or bottom, where it
    // leaves 120px of drawing beside it; a row (the pane's width in a narrow frame, at most 40rem in a wide
    // one) at the top or bottom, left or right; and either one shortened to the room beside the selection, or
    // beside the selection and its neighbours. Each is scored, in this order: whether it covers the selected
    // element, how many of its neighbours, whether it is smaller than its smallest size (a column 16rem, a row
    // its heading, Open and one neighbour row; it may be, down to 10rem or its heading and two lines, only to spare the
    // selection or a neighbour), how many other boxes, whether it is shortened, whether it moves from where the
    // panel was, how much of the boxes it covers, then a fixed preference (a column at the top right in a wide
    // frame, a row at the bottom in a narrow one, as before).
    function place(scrolling = false) {
      const shown = workspace.dataset.rgvContext === 'true' && !!separator;
      if (!shown) { clearDock(); replace = true; return; }
      if (workspace.querySelector(':scope > .rgd-more[open]')) return;
      if (frameControls) {
        if (scrolling || drag || !workspace.clientHeight) return;
        const {min, max} = limits('row');
        let hmax, fits = false;
        if (sizes.height !== undefined) {
          hmax = clamp(sizes.height, min, max);
        } else {
          const cap = Math.min(max, Math.max(min, Math.min(196, Math.round((workspace.clientHeight - tools.offsetHeight) / 3))));
          const measured = Math.ceil(natural(workspace.clientWidth).height);
          const floor = Math.min(68, cap);
          if (measured > 0) {
            fits = measured <= cap;
            hmax = clamp(measured, floor, cap);
          } else {
            hmax = clamp(cap, min, max);
          }
        }
        dock = {shape:'row', x:'left', y:'bottom', w:workspace.clientWidth, hmax, fixed:true, fits, capped:sizes.height === undefined && hmax < min};
        replace = false;
        applyDock();
        return;
      }
      if (!scrolling && !replace) { syncSeparator(); return; }
      // A host whose pane does not fill the dock's grid cell (its own bar above or below the drawing) keeps that bar clear.
      const p = pane.getBoundingClientRect(), cell = canvas.getBoundingClientRect();
      // Anchor to the part of a tall inline pane on screen, without scrolling the article.
      const pageTop = workspace.closest('[data-rg-full]') ? 0 : parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) || 0;
      const visibleH = Math.min(innerHeight,p.bottom) - Math.max(pageTop,p.top);
      const topInset = visibleH >= 48 ? Math.max(0,pageTop-p.top) : 0, bottomInset = visibleH >= 48 ? Math.max(0,p.bottom-innerHeight) : 0;
      const edges = (top, bottom) => [p.top-cell.top+top,cell.right-p.right,cell.bottom-p.bottom+bottom,p.left-cell.left].map(v=>`${Math.max(0,Math.ceil(v))}px`).join(' ');
      const inset = edges(topInset, bottomInset);
      if (scrolling) {
        const current = workspace.style.getPropertyValue('--rgv-pane-inset');
        // Focus in the card holds it; so does the scroll that reveals a toolbar control reached by Tab, which would
        // otherwise resize the card mid-walk and change the tab stops. A deliberate scroll still re-places it.
        if (footer.contains(document.activeElement) || (tabFocusScroll && tools.contains(document.activeElement))) return;
        // A pane that fits the window follows the article only until its card is back at the pane's own edge.
        if (host.clientHeight<=innerHeight-pageTop && current===edges(0, 0)) return;
        if (visibleH<48 || current===inset) return;
        replace = true;
      }
      workspace.style.setProperty('--rgv-pane-inset',inset);
      const W = host.clientWidth, H = Math.max(0,host.clientHeight-Math.ceil(topInset)-Math.ceil(bottomInset));
      // A choice waits for the end of a drag of the grip.
      if (!W || !H || drag) { if (dock) applyDock(); else syncSeparator(); return; }
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      if (resized && dock) {
        const rows = rowShape(), {max} = limits();
        if (rows || max >= 16*rem) {
          dock.w = Math.min(rows ? W : max, rows ? dock.w : sizes.width ?? dock.w);
          dock.hmax = rows ? Math.min(H,max,sizes.height ?? dock.hmax) : H;
          replace = false; applyDock(); return;
        }
        resized = false; replace = true; // The host no longer has room for a column.
      }
      replace = false;
      workspace.removeAttribute('data-rgv-offer'); showDetails.hidden = true;
      const rows = narrow(), margin = 8;
      const scaleNow = fit*zoom, [ox,oy] = offset();
      const local = b => { const l = (b[0]-wx)*scaleNow+ox-host.scrollLeft, t = (b[1]-wy)*scaleNow+oy-host.scrollTop-Math.ceil(topInset); return [l,t,l+b[2]*scaleNow,t+b[3]*scaleNow]; };
      const visible = r => r[2] > 0 && r[0] < W && r[3] > 0 && r[1] < H;
      const same = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < 1);
      // The selection and its neighbours count with the ring a selected or neighbouring box draws around itself.
      const ring = r => [r[0]-margin, r[1]-margin, r[2]+margin, r[3]+margin];
      const own = selected.map(local).filter(visible).map(ring), near = nearby.map(local).filter(visible).map(ring);
      const others = (read ? landmarks || read.landmarks().filter(box) : otherBoxes).filter(b => !selected.some(o => same(o, b)) && !nearby.some(n => same(n, b))).map(local).filter(visible);
      const rowW = rows ? W : Math.min(W, 40*rem);
      const heights = new Map(), measured = w => { w = Math.round(w); if (!heights.has(w)) heights.set(w, natural(w)); return heights.get(w); };
      const content = w => measured(w).height;
      if (measureMinimum) workspace.style.setProperty('--rgv-dock-min',`${measured(rowW).min}px`);
      const colLim = limits('column'), rowLim = limits('row');
      const share = (parseFloat(getComputedStyle(footer).getPropertyValue('--rgv-dock-share')) || 45) / 100;
      // A column is offered where it is at least 16rem wide (the reader's own width if they chose one) and leaves
      // 120px of drawing beside it.
      const colW = sizes.width !== undefined ? clamp(sizes.width, colLim.min, Math.max(colLim.min, colLim.max)) : clamp(.3*W, 16*rem, 22*rem);
      const columns = colLim.max >= 16*rem && colW <= colLim.max + .5 && W - colW >= USABLE_DRAWING;
      const rowMax = Math.min(H, Math.max(share*canvas.clientHeight, rowLim.min)), rowFloor = Math.min(rowLim.min, rowMax);
      const rowHeight = () => Math.min(H,clamp(sizes.height, rowLim.min, rowLim.max));
      // The least a shortened panel keeps: a column 10rem, a row its heading and two lines of what follows.
      const least = {column:10*rem, row:Math.min(rowFloor, 124)};
      const choose = () => {
        const shapes = columns ? (rows ? ['row','column'] : ['column','row']) : ['row'];
        const corners = {column:[['right','top'],['left','top'],['right','bottom'],['left','bottom']], row:rows ? [['left','bottom'],['left','top']] : [['left','bottom'],['right','bottom'],['left','top'],['right','top']]};
        const candidates = [];
        for (const shape of shapes) for (const [x, y] of corners[shape]) {
          // limit: the panel's largest height (its content's height below that); a capped panel is shortened, or
          // narrowed, to leave a list of boxes uncovered; a tiny one is then smaller than its smallest size.
          const full = shape === 'column' ? {w:colW, limit:H} : {w:rowW, limit:sizes.height !== undefined ? rowHeight() : rowMax, fixed:sizes.height !== undefined};
          candidates.push({shape, x, y, ...full, capped:false});
          for (const list of [own, [...own, ...near]]) {
            if (!list.length) continue;
            const height = Math.min(full.limit, full.fixed ? full.limit : content(full.w));
            if (shape === 'column') {
              const span = list.filter(r => r[1] < (y === 'top' ? height : H) && r[3] > (y === 'top' ? 0 : H - height));
              if (!span.length) continue;
              const room = x === 'right' ? W - Math.max(...span.map(r => r[2])) : Math.min(...span.map(r => r[0]));
              if (room >= least.column && room < full.w) candidates.push({shape, x, y, w:room, limit:H, capped:true});
            } else {
              const left = x === 'left' ? 0 : W - full.w, span = list.filter(r => r[0] < left + full.w && r[2] > left);
              if (!span.length) continue;
              const room = y === 'bottom' ? H - Math.max(...span.map(r => r[3])) : Math.min(...span.map(r => r[1]));
              if (room >= least.row && room < height) candidates.push({shape, x, y, w:full.w, limit:room, fixed:full.fixed, capped:true});
            }
          }
        }
        const scored = candidates.map((c, index) => {
          const h = c.fixed ? c.limit : Math.min(c.limit, content(c.w));
          const left = c.x === 'left' ? 0 : W - c.w, top = c.y === 'top' ? 0 : H - h, R = [left, top, left + c.w, top + h];
          const part = r => Math.max(0, Math.min(R[2], r[2], W) - Math.max(R[0], r[0], 0)) * Math.max(0, Math.min(R[3], r[3], H) - Math.max(R[1], r[1], 0));
          const hits = list => list.filter(r => Math.min(R[2], r[2]) - Math.max(R[0], r[0]) > 1 && Math.min(R[3], r[3]) - Math.max(R[1], r[1]) > 1).length;
          const moved = dock && (dock.shape !== c.shape || dock.x !== c.x || dock.y !== c.y) ? 1 : 0;
          return {c:{shape:c.shape, x:c.x, y:c.y, w:c.w, hmax:c.limit, fixed:!!c.fixed, capped:c.capped, fits:!c.fixed && content(c.w) <= c.limit + .5},
            key:[hits(own) ? 1 : 0, hits(near), (c.shape === 'row' ? h+.5 < Math.min(content(c.w),measured(c.w).min || rowLim.min) : c.w+.5 < colLim.min) ? 1 : 0, hits(others), c.capped ? 1 : 0, moved, [...own, ...near, ...others].reduce((sum, r) => sum + part(r), 0), index]};
        });
        scored.sort((a, b) => { for (let i = 0; i < a.key.length; i++) if (Math.abs(a.key[i] - b.key[i]) > .5) return a.key[i] - b.key[i]; return 0; });
        return scored[0];
      };
      const chosen = choose();
      dock = chosen.c;
      const fillsVisiblePane = H < host.clientHeight && dock.w >= W-1 && dock.hmax >= H-1 && content(dock.w) >= H-1;
      if (!explicit && (chosen.key[0] || chosen.key[1] || selected.length && fillsVisiblePane)) {
        // A compact action instead of an automatic card over a box. If even the action
        // cannot clear it, keep it in the existing display options outside the drawing.
        footer.append(showDetails); showDetails.hidden = false;
        const w = showDetails.offsetWidth+2, h = showDetails.offsetHeight+2;
        const protectedBoxes = own.concat(near).sort((a,b)=>a[1]-b[1]);
        let edge;
        for (const x of ['right','left']) {
          const l = x === 'left' ? 0 : W-w;
          let t = 0;
          for (const r of protectedBoxes) {
            if (r[2]<=l || r[0]>=l+w) continue;
            if (r[1]>=t+h) break;
            t = Math.max(t,Math.ceil(r[3]));
          }
          if (w<=W && t+h<=H) { edge = {x,t}; break; }
        }
        workspace.dataset.rgvOffer = edge ? 'edge' : 'options';
        if (edge) {
          dock = {shape:'row',x:edge.x,y:'top',w,hmax:h,fixed:true};
          workspace.style.setProperty('--rgv-offer-top',`${edge.t}px`);
        } else settings.append(showDetails);
      }
      applyDock();
    }
    function scale(value, point) {
      const before = fit * zoom; readCenter(); pristine = false;
      if (point) { const [ox,oy] = offset(); const x = wx + (host.scrollLeft+point[0]-ox)/before, y = wy + (host.scrollTop+point[1]-oy)/before;
        zoom = clamp(value,1,maxZoom); center = [x+(host.clientWidth/2-point[0])/(fit*zoom),y+(cameraHeight()/2-point[1])/(fit*zoom)];
      } else zoom = clamp(value,1,maxZoom);
      layout(); onCamera(snapshot());
    }
    function whole() { pristine = false; zoom = 1; center = [wx+width/2,wy+height/2]; layout(); onCamera(snapshot()); }
    function reset() { if (!read) return whole(); pristine = true; layout(); onCamera(snapshot()); }
    // Keep the reader's scale. Pan only as far as needed, and raise an
    // unreadable overview to `minimum` around the selection.
    function bring(boxes, around, minimum) {
      // A whole, untouched frame already shows every selection.
      if (read && pristine && complete && (!embedded || fit >= minimum)) return;
      const before = fit*zoom, target = clamp(Math.max(before, minimum), fit, fit*maxZoom), gap = 24/target;
      const visible = [host.clientWidth/target, host.clientHeight/target], own = bounds(boxes);
      let wide = around.length ? bounds([...boxes,...around]) : own;
      if (wide[2]-wide[0]+2*gap > visible[0] || wide[3]-wide[1]+2*gap > visible[1]) wide = own;
      if (Math.abs(target-before) > 1e-9) center = [(wide[0]+wide[2])/2,(wide[1]+wide[3])/2];
      else {
        const now = view(), moved = [0,1].map(axis => {
          const from = wide[axis], to = wide[axis+2], extent = visible[axis], origin = center[axis]-extent/2;
          if (to-from+2*gap > extent) return from-gap+extent/2;
          if (from-gap < now[axis]) return from-gap+extent/2;
          if (to+gap > now[axis]+now[axis+2]) return to+gap-extent/2;
          return origin+extent/2;
        });
        if (Math.abs(moved[0]-center[0]) < .5 && Math.abs(moved[1]-center[1]) < .5) return;
        center = moved;
      }
      pristine = false; zoom = target/fit; layout(); onCamera(snapshot());
    }
    function focus(boxes, {nativeScale = false, fitBounds = false} = {}) {
      boxes = boxes.filter(box); if (!boxes.length) return;
      if (read && !fitBounds) { readCenter(); return bring(boxes, [], nativeScale ? Math.max(1, read.scale) : read.scale); }
      const [x,y,right,bottom] = bounds(boxes);
      pristine = false;
      center = [(x+right)/2,(y+bottom)/2];
      zoom = clamp(nativeScale ? 1/fit : Math.min(host.clientWidth/((right-x+48)*fit),host.clientHeight/((bottom-y+48)*fit)),1,maxZoom);
      layout(); onCamera(snapshot());
    }
    function reveal(boxes) {
      boxes = boxes.filter(box); if (!boxes.length) return;
      // Where the drawing is on screen and at what scale, as local(b) in place() reads it: a scroll offset held at
      // the top left with a smaller zoom still moves the selection.
      const pose = () => { const s = fit*zoom, [ox,oy] = offset(); return [ox-host.scrollLeft, oy-host.scrollTop, s]; };
      const was = pose();
      if (read) { readCenter(); bring(boxes, [], 0); }
      else {
        const [x,y,w,h] = view();
        if (boxes.some(b=>b[0]<x || b[1]<y || b[0]+b[2]>x+w || b[1]+b[3]>y+h)) focus(boxes);
      }
      // A camera moved to bring the selection into view places its card again beside the selection's new position.
      const now = pose();
      if (Math.abs(now[0]-was[0]) > .5 || Math.abs(now[1]-was[1]) > .5 || Math.abs(now[2]-was[2]) > 1e-6) { replace = true; place(); }
    }
    function frame(boxes, around = []) {
      if (!boxes.length) return;
      if (!read) return prefs.framing === 'focus' ? focus(boxes) : reveal(boxes);
      readCenter(); bring(boxes, around.filter(box), prefs.framing === 'focus' ? read.scale : 0);
    }
    function selection(boxes, {reframe = true, around = [], others = []} = {}) {
      selected = boxes.filter(box); nearby = around.filter(box); otherBoxes = others; resized = explicit = false; replace = true;
      opening = null;
      highlights.replaceChildren(...selected.map(b=>svg('rect',{x:b[0],y:b[1],width:b[2],height:b[3],rx:6})));
      if (reframe && selected.length) {
        const [x,y,w,h] = view();
        if (selected.some(b=>b[0]<x-.5 || b[1]<y-.5 || b[0]+b[2]>x+w+.5 || b[1]+b[3]>y+h+.5)) frame(selected, nearby);
      }
      if (embedded) updateMap();
      place();
    }
    function applyOptions() {
      for (const [name,input] of fields) { if (input.tagName === 'SELECT') input.value=prefs[name]; else input.checked=prefs[name]; }
      host.dataset.rgvExpanded=String(prefs.expanded); workspace.dataset.rgvExpanded=String(prefs.expanded);
      routes.toggleAttribute('hidden',!prefs.relations);
      map.toggleAttribute('hidden', !prefs.minimap && !frameControls);
      footer.dataset.rgvMinimap = String(prefs.minimap); footer.dataset.rgvInspector = String(prefs.inspector);
      workspace.dataset.rgvContext = String(prefs.inspector && contextual);
      const owner = host.closest('.rgd-view,.rge-exploration') || host;
      owner.setAttribute('data-rgv-labels',prefs.labels); owner.setAttribute('data-rgv-relations',String(prefs.relations));
      onOptions({...prefs}); layout();
    }
    function snapshot() { if (!pristine) readCenter(); return {zoom,center:[...center],...(read ? {home:pristine} : {})}; }
    function restore(value) {
      if (!value || !Number.isFinite(value.zoom) || value.zoom<1 || value.zoom>Math.max(8,width,height) || !Array.isArray(value.center) || value.center.length!==2 || !value.center.every(Number.isFinite)) return;
      pristine = !!read && value.home === true;
      zoom=value.zoom; center=[clamp(value.center[0],wx,wx+width),clamp(value.center[1],wy,wy+height)]; layout(); return true;
    }
    host.addEventListener('scroll', () => {
      if (Math.abs(host.scrollLeft-expected[0]) <= 1 && Math.abs(host.scrollTop-expected[1]) <= 1) return;
      opening = null;
      pristine = false; expected = [host.scrollLeft, host.scrollTop]; updateMap(); onCamera(snapshot());
    }, {passive:true,signal});
    const input = window.RegenViewInput(host, signal);
    for (const control of [into, out, fitButton]) control.addEventListener('click', input.engage, {signal});
    let underZoom = 1, lastWheel = -Infinity;
    host.addEventListener('wheel', event => {
      // Over a bubble an inward wheel gesture can start traversal directly.
      // Gaps in an untouched inline drawing still scroll the article.
      if (read?.traverse && !event.defaultPrevented) {
        const modified = event.ctrlKey || event.metaKey || event.altKey;
        if (event.deltaY > 0 && zoom <= 1 && !read.canGoUp() && !modified) return;
        if (!input.active() && (modified || event.target.closest('[data-node]') || read.canGoUp())) input.engage();
      }
      input.wheel(event, factor => {
        if (read?.traverse) {
          // The camera itself stops at Fit. Accumulate smaller trackpad
          // deltas below Fit only for the duration of this outward gesture.
          if (factor >= 1 || event.timeStamp - lastWheel > 240) underZoom = 1;
          lastWheel = event.timeStamp;
          const requested = zoom * factor * underZoom;
          underZoom = Math.min(1, requested);
          if (read.traverse(requested, event)) { underZoom = 1; return; }
        }
        const area = host.getBoundingClientRect();
        scale(zoom * factor, [event.clientX - area.left, event.clientY - area.top]);
      }, !!read?.traverse);
    }, {passive:false,signal});
    host.addEventListener('keydown', event => {
      if (event.target !== host) return;
      if (['0','+','=','-'].includes(event.key)) input.engage();
      if (event.key==='0') whole(); else if (event.key==='+' || event.key==='=') scale(zoom*1.25); else if (event.key==='-') scale(zoom/1.25);
      else if (['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(event.key)) { host.scrollLeft+=event.key==='ArrowLeft'?-64:event.key==='ArrowRight'?64:0; host.scrollTop+=event.key==='ArrowUp'?-64:event.key==='ArrowDown'?64:0; }
      else return; event.preventDefault();
    }, {signal});
    host.addEventListener('pointerdown', event => {
      suppressClick = false;
      if (![0,1].includes(event.button) || !input.active() || (event.button===0 && event.target.closest('button,input,select,summary'))) return;
      if (event.pointerType==='touch') {
        if (touches.size>=2) return;
        touches.set(event.pointerId,[event.clientX,event.clientY]);
        if (touches.size===2) { const [a,b]=[...touches.values()]; pinch={distance:Math.max(1,Math.hypot(a[0]-b[0],a[1]-b[1])),zoom}; }
      }
      if (!pointer) pointer={id:event.pointerId,x:event.clientX,y:event.clientY,left:host.scrollLeft,top:host.scrollTop,moved:false};
      if (!event.target.closest('a,[data-edge-label]')) host.setPointerCapture(event.pointerId);
      host.focus({preventScroll:true});
    }, {signal});
    host.addEventListener('pointermove', event => {
      if (touches.has(event.pointerId)) touches.set(event.pointerId,[event.clientX,event.clientY]);
      if (pinch && touches.size===2) {
        const [a,b]=[...touches.values()], area=host.getBoundingClientRect(); if(pointer)pointer.moved=true;
        scale(pinch.zoom*Math.hypot(a[0]-b[0],a[1]-b[1])/pinch.distance,[(a[0]+b[0])/2-area.left,(a[1]+b[1])/2-area.top]); return;
      }
      if (!pointer || event.pointerId!==pointer.id) return;
      const dx=event.clientX-pointer.x,dy=event.clientY-pointer.y; pointer.moved ||= Math.abs(dx)+Math.abs(dy)>4;
      if (pointer.moved && !host.hasPointerCapture(event.pointerId)) host.setPointerCapture(event.pointerId);
      if (pointer.moved) host.dataset.rgvDragging = 'true';
      host.scrollLeft=pointer.left-dx; host.scrollTop=pointer.top-dy;
    }, {signal});
    let refitOnRelease = false;
    const cancel = event => {
      if (!pointer && !touches.size) return;
      if (event && pointer && event.pointerId!==pointer.id && !touches.has(event.pointerId)) return;
      const ids=[...touches.keys()]; if(pointer)ids.push(pointer.id);
      suppressClick=!!pointer?.moved; pointer=null; pinch=null; touches.clear(); delete host.dataset.rgvDragging;
      for(const id of new Set(ids))if(host.hasPointerCapture(id))host.releasePointerCapture(id);
      if (refitOnRelease) {refitOnRelease=false;readCenter();layout();}
    };
    for (const type of ['pointerup','pointercancel']) host.addEventListener(type,cancel,{signal});
    document.addEventListener('lostpointercapture',event=>{
      if(event.target===host||event.target===document)cancel(event);
    },{signal});
    host.addEventListener('click', event => { if(suppressClick && event.detail){event.preventDefault();event.stopPropagation();suppressClick=false;} },{capture:true,signal});
    host.addEventListener('click', event => {
      if (event.defaultPrevented || suppressClick || event.target.closest('a,button,input,select,summary,[data-node],[data-edge],[data-edge-label]')) return;
      if (pickSurface) {
        const area=host.getBoundingClientRect(),[ox,oy]=offset();
        if (onPick([wx+(host.scrollLeft+event.clientX-area.left-ox)/(fit*zoom),wy+(host.scrollTop+event.clientY-area.top-oy)/(fit*zoom)],12/(fit*zoom),'canvas')) return;
      }
      if (workspace.dataset.rgvContext==='true' || (frameControls && selected.length)) dismiss();
    }, {signal});
    const locate = event => {
      event.preventDefault(); event.stopPropagation();
      const matrix=map.getScreenCTM(); if(!matrix)return;
      const point=new DOMPoint(event.clientX,event.clientY).matrixTransform(matrix.inverse());
      if(onPick([point.x,point.y],12/Math.abs(matrix.a),'minimap'))return;
      pristine=false; center=[clamp(point.x,wx,wx+width),clamp(point.y,wy,wy+height)]; layout(); onCamera(snapshot());
    };
    map.addEventListener('click',locate,{signal});
    map.addEventListener('keydown',event=>{ if(event.key==='Enter'){event.preventDefault();onPick(center,12/Math.abs(map.getScreenCTM()?.a || 1),'minimap');} },{signal});
    map.addEventListener('keydown',event=>{ if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','0','+','=','-'].includes(event.key))return; event.preventDefault(); if(event.key==='0')whole();else if(event.key==='+'||event.key==='=')scale(zoom*1.25);else if(event.key==='-')scale(zoom/1.25);else{readCenter();pristine=false;center[0]+=event.key==='ArrowLeft'?-width/10:event.key==='ArrowRight'?width/10:0;center[1]+=event.key==='ArrowUp'?-height/10:event.key==='ArrowDown'?height/10:0;layout();onCamera(snapshot());} },{signal});
    // A toolbar wrapping during a drag is not a pointer cancellation. Keep the
    // pressed camera until release, then fit the latest dimensions once.
    const observer = new ResizeObserver(()=>{if(!host.isConnected){refitOnRelease=false;cancel();return}replace=true;if(pointer)refitOnRelease=true;else layout();}); observer.observe(host); observer.observe(workspace); observer.observe(probe);
    const pageScroll = () => { opening=null; if (dock && !drag) place(true); };
    addEventListener('scroll',pageScroll,{passive:true,signal});
    // Only the view whose toolbar receives focus from Tab while its dock is visibly rendered holds placement for
    // two frames; any non-Tab keydown, wheel, touch or press cancels the hold immediately via the window marker.
    const endTabFocusScroll = () => {
      cancelAnimationFrame(tabFocusFrame); tabFocusFrame = 0; tabFocusScroll = false;
      if (cancelTabHold === endTabFocusScroll) cancelTabHold = null;
    };
    const holdTabFocusScroll = () => {
      cancelTabHold?.(); tabFocusScroll = true; cancelTabHold = endTabFocusScroll;
      tabFocusFrame = requestAnimationFrame(() => { tabFocusFrame = requestAnimationFrame(endTabFocusScroll); });
    };
    toolbarTabFocus.set(tools, () => {
      if (dock && dock !== 'options' && workspace.dataset.rgvOffer !== 'options' && workspace.dataset.rgvContext === 'true' && !footer.hidden && footer.getClientRects().length > 0) holdTabFocusScroll();
    });
    signal.addEventListener('abort', () => { toolbarTabFocus.delete(tools); endTabFocusScroll(); }, {once: true});
    let printCamera;
    const beforePrint = () => {printCamera=snapshot();printing=true;cancel();};
    const afterPrint = () => {printing=false;restore(printCamera);};
    addEventListener('beforeprint',beforePrint,{signal}); addEventListener('afterprint',afterPrint,{signal});
    function relations(lines) {
      routes.replaceChildren(...lines.filter(box).map(line=>svg('line',{x1:line[0],y1:line[1],x2:line[2],y2:line[3]})));
    }
    // A consumer may withdraw the context column while it has nothing to show.
    function context(visible) {
      contextual = !!visible; workspace.dataset.rgvContext = String(prefs.inspector && contextual); layout();
    }
    window.RegenContainScroll(footer,signal);
    const controller = {reset,whole,focus,reveal,selection,relations,snapshot,restore,context,refresh:({explicit:requested=false}={})=>{if(requested)explicit=true;replace=true;layout();},inspect,fullScreen:fullControl,
      showInspector:visible=>{prefs.inspector=visible;applyOptions();},
      // A layer over the canvas for detail that must not move the page.
      overlay:layer=>pane.append(layer), scale:()=>fit*zoom, options:()=>({...prefs}), image:src=>{if(miniature.localName==='image')miniature.setAttribute('href',src);},
      destroy:()=>{refitOnRelease=false;lifetime.abort();cancel();observer.disconnect();}
    };
    host.regenViewport=controller; applyOptions(); return controller;
  }
  window.RegenViewport=Object.freeze({mount});
})();
/* Shared frame control */
// An untouched swipe belongs to the article. A tap claims subsequent gestures:
// browsers choose touch-action before dispatching pointerdown.
if (typeof window !== 'undefined') window.RegenViewInput ??= (view, signal, scrollZoom, boundary=view) => {
  view.classList.add('rg-input-view');
  const full = () => view.closest('[data-rg-full],[data-rgx-room]');
  // A standalone argument map owns the canvas, unlike an inline article.
  const active = () => view.hasAttribute('data-rg-engaged') || view.hasAttribute('data-rgv-direct') || !!full();
  let contact;
  const release = () => {
    contact=null;view.removeAttribute('data-rg-chain');view.removeAttribute('data-rg-engaged'); size.disconnect(); visibility.disconnect();intersection.disconnect();
    window.removeEventListener('keydown',escape,true);window.removeEventListener('pointerup',outside,true);window.removeEventListener('pointerdown',pressOutside,true);
  };
  // Capture can be lost when a drawing replaces the pressed node during a drag.
  const outside = e => {const r=boundary.getBoundingClientRect();if(e.clientX<r.left||e.clientX>=r.right||e.clientY<r.top||e.clientY>=r.bottom)release()};
  const pressOutside=e=>{if(!boundary.contains(e.target))release()};
  const escape = e => {
    if (e.key === 'Escape' && !full()) {
      release();
      if (view.contains(e.target) && !view.querySelector('svg.rgd-svg [data-selected]') && !view.closest('.rgv-workspace[data-rgv-context="true"]')) { e.preventDefault(); e.stopImmediatePropagation(); }
    }
  };
  // Chromium chooses the overscroll policy before it delivers the wheel.
  // Expose an edge as soon as the preceding scroll reaches it.
  const updateEdge = () => {
    if (view.hasAttribute('data-rg-engaged')) {
      view.toggleAttribute('data-rg-chain', view.scrollTop <= 0 || view.scrollTop + view.clientHeight >= view.scrollHeight - .5);
    }
  };
  const size = new ResizeObserver(() => {
    if (!view.clientWidth || !view.clientHeight) release();
    else updateEdge();
  });
  const visibility = new MutationObserver(() => { if (!view.isConnected || !view.checkVisibility({visibilityProperty:true})) release(); });
  const intersection=new IntersectionObserver(entries=>{if(!entries.at(-1).isIntersecting)release()});
  const engage = () => {
    if (view.hasAttribute('data-rg-engaged') || full()) return;
    for(let n=view;n;n=n.parentElement)visibility.observe(n,{childList:true,attributes:true,attributeFilter:['hidden','open','class','style']});
    view.setAttribute('data-rg-engaged',''); updateEdge(); size.observe(view);intersection.observe(view);window.addEventListener('pointerdown',pressOutside,true);window.addEventListener('keydown',escape,true);window.addEventListener('pointerup',outside,true);
  };
  const on = (type, fn) => view.addEventListener(type, fn, {signal});
  view.addEventListener('scroll', updateEdge, {passive:true,signal});
  on('pointerdown', e => {
    if (e.pointerType === 'touch' && !active()) { contact = e.pointerId; return; }
    engage();
    if (e.button === 1) e.preventDefault();
    const focusable = e.target.closest('a,button,input,select,[tabindex]');
    if (e.button === 1 || !focusable || !view.contains(focusable)) view.focus({preventScroll:true});
    // Capture at the hit element so an unmoved press still activates its link.
    if (e.target.hasPointerCapture && e.isTrusted) e.target.setPointerCapture(e.pointerId);
  });
  on('pointerup', e => {
    if (e.button === 1) e.preventDefault();
    if (contact === e.pointerId) { engage(); contact = null; }
    outside(e);
  });
  on('pointercancel', () => { contact = null; release(); });
  boundary.addEventListener('pointerleave', e => { if (e.pointerType !== 'touch' && !e.buttons) release(); },{signal});
  on('focusout', e => { if (!view.contains(e.relatedTarget)) release(); });
  for (const type of ['mousedown','mouseup','auxclick']) on(type, e => { if (e.button === 1) e.preventDefault(); });
  on('dragstart', e => { if (active()) e.preventDefault(); });
  on('keydown', e => {
    if (!active()) return;
    if (['ArrowLeft','ArrowRight','ArrowUp','ArrowDown',' ','PageUp','PageDown','Home','End'].includes(e.key)
        && !e.target.closest('input,select,textarea') && !(e.key === ' ' && e.target.closest('button'))) e.preventDefault();
  });
  // The wheel belongs to the article until the reader engages the drawing.
  // Leave outward deltas uncancelled so the browser can chain to the page.
  const isScrollable = () => view.scrollHeight > view.clientHeight + 1 || view.scrollWidth > view.clientWidth + 1;
  function wheel(e, zoomBy, continuous = false) {
    if (e.defaultPrevented || !active()) return;
    const mode = e.deltaMode;
    const unit = mode === 1 ? 16 : mode === 2 ? view.clientHeight : 1;
    const dy = e.deltaY * unit;
    if (continuous || e.ctrlKey || e.metaKey || e.altKey || !isScrollable()) {
      if (!dy) return;
      e.preventDefault();
      zoomBy(Math.exp(-dy * .002));
      return;
    }
    const sideways = e.shiftKey && !e.deltaX;
    const x = sideways ? dy : e.deltaX * (mode === 2 ? view.clientWidth : unit);
    const y = sideways ? 0 : dy;
    const travels = (delta, position, extent) => delta < 0 ? position > 0 : delta > 0 && position < extent - .5;
    const moves = y ? travels(y, view.scrollTop, view.scrollHeight - view.clientHeight)
                    : travels(x, view.scrollLeft, view.scrollWidth - view.clientWidth);
    if (!moves) return;
    e.preventDefault();
    view.scrollBy(x, y);
    updateEdge();
  }
  if (scrollZoom) {
    const points=new Map();
    let moved;
    on('pointerdown', e => {
      if (!active() || ![0,1].includes(e.button)) return;
      if (!points.size) moved=false;
      points.set(e.pointerId,[e.clientX,e.clientY]);
    });
    on('pointermove', e => {
      const last=points.get(e.pointerId);if(!last)return;
      const next=[e.clientX,e.clientY],dx=next[0]-last[0],dy=next[1]-last[1];
      if (!moved && Math.abs(dx)+Math.abs(dy)<4) return;
      moved=true;points.set(e.pointerId,next);
      if(points.size===2){
        const other=[...points.values()].find(p=>p!==next);
        const span=p=>Math.hypot(p[0]-other[0],p[1]-other[1]);
        if(span(last)>0)scrollZoom(span(next)/span(last));
      }else view.scrollBy(-dx,-dy);
    });
    for (const type of ['pointercancel','pointerup']) on(type, e=>points.delete(e.pointerId));
    view.addEventListener('click', e => { if (moved && e.detail) { moved = false; e.preventDefault(); e.stopImmediatePropagation(); } }, {capture:true,signal});
    boundary.addEventListener('wheel', e => wheel(e, scrollZoom), {passive:false,signal});
    on('keydown', e => {
      if (e.target !== view) return;
      if (['+','=','-','0'].includes(e.key)) { e.preventDefault(); scrollZoom(e.key==='0'?0:e.key==='-'?.8:1.25); }
      else if (e.key.startsWith('Arrow')) {e.preventDefault();view.scrollBy(e.key==='ArrowLeft'?-64:e.key==='ArrowRight'?64:0,e.key==='ArrowUp'?-64:e.key==='ArrowDown'?64:0)}
    });
  }
  signal?.addEventListener('abort', release, {once:true});
  return {active, engage, release, wheel};
};
// Some wheel devices chain a new gesture at the boundary even with CSS containment.
if (typeof window !== 'undefined') window.RegenContainScroll ??= (pane,signal) => {
  // A fitted inline pane leaves the gesture to the page.
  const isolated = () => pane.matches?.(':modal') || pane.closest?.('[data-rg-full]');
  pane.addEventListener('wheel', e => {
    const start = e.target?.nodeType === 1 ? e.target : e.target?.parentElement;
    if (e.defaultPrevented || e.ctrlKey || !start || start.closest('.rg-input-view')) return;
    if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      const dx = e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX;
      if (!dx) return;
      let blockedHoriz = false;
      for (let n=start; pane.contains(n); n=n.parentElement) {
        if (n.scrollWidth>n.clientWidth && /auto|scroll/.test(getComputedStyle(n).overflowX)) {
          if (dx<0 ? n.scrollLeft>0 : n.scrollLeft+n.clientWidth<n.scrollWidth-1) return;
          blockedHoriz = true;
        }
      }
      if (blockedHoriz || isolated()) e.preventDefault();
      return;
    }
    if (!e.deltaY) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? pane.clientHeight : 1;
    const dy = e.deltaY * unit;
    let blockedInner = false;
    for (let n=start; pane.contains(n); n=n.parentElement) {
      if (n.scrollHeight>n.clientHeight && /auto|scroll/.test(getComputedStyle(n).overflowY)) {
        if (dy<0 ? n.scrollTop>0 : n.scrollTop+n.clientHeight<n.scrollHeight-1) {
          if (blockedInner) { e.preventDefault(); n.scrollBy(0, dy); }
          return;
        }
        blockedInner = true;
      }
    }
    if (blockedInner || isolated()) e.preventDefault();
  },{passive:false,signal});
};
if (typeof window !== 'undefined') window.RegenFullScreen ??= (frame, strip, signal) => {
  const button = document.createElement('button');
  button.type = 'button'; button.className = 'rg-full-control';
  const ns = 'http://www.w3.org/2000/svg', icon = document.createElementNS(ns, 'svg'), path = document.createElementNS(ns, 'path');
  icon.setAttribute('viewBox', '0 0 24 24'); icon.setAttribute('aria-hidden', 'true'); icon.append(path); button.append(icon); strip.append(button);
  const label = on => {
    button.title = on ? 'Exit full screen' : 'Enter full screen'; button.setAttribute('aria-label', button.title);
    path.setAttribute('d', on ? 'M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6' : 'M9 3H3v6m12-6h6v6M3 15v6h6m6 0h6v-6');
  };
  label(false);
  const root = document.documentElement;
  const visible = node => node.isConnected && node.getClientRects().length && getComputedStyle(node).visibility === 'visible';
  // Reparenting through a dialog recreates scroll boxes; keep their positions across each move.
  const paneScroll = () => {
    const panes = [];
    for (const node of frame.querySelectorAll('*')) {
      if (node.scrollLeft || node.scrollTop) panes.push([node, node.scrollLeft, node.scrollTop]);
    }
    return () => { for (const [node, left, top] of panes) node.scrollTo({left, top, behavior:'instant'}); };
  };
  let session;
  const finish = () => {
    if (!session) return;
    const {slot, inert, dialog, life, x, y, pop, refocus, observer, afterClose} = session;
    const restoreScroll = dialog && paneScroll();
    session = null; life.abort(); observer.disconnect();
    if (document.fullscreenElement === null) navigator.keyboard?.unlock?.();
    if (pop && frame.hasAttribute('popover')) { if (frame.isConnected) frame.hidePopover(); frame.removeAttribute('popover'); }
    delete frame.dataset.rgFull;
    root.classList.remove('rg-full-page','rg-full-gutter'); root.style.removeProperty('--rg-full-padding');
    frame.style.removeProperty('--rg-full-width');
    if (dialog) {
      dialog.close();
      if (frame.parentElement === dialog) dialog.replaceWith(frame); else dialog.remove();
      restoreScroll();
    }
    slot.remove(); for (const sibling of inert) sibling.inert = false;
    label(false); window.scrollTo({left:x, top:y, behavior:'instant'});
    if (refocus && visible(button)) button.focus({preventScroll:true});
    afterClose?.();
    frame.dispatchEvent(new Event('rg-full-resize'));
  };
  const exit = () => {
    if (!session) return;
    if (frame.dataset.rgFull === 'pending') { session.leave = true; return; }
    if (document.fullscreenElement !== frame) return finish();
    if (!session.leaving) {
      session.leaving = true;
      document.exitFullscreen().catch(() => { if (!document.fullscreenElement) finish(); else if (session) session.leaving = false; });
    }
  };
  // A closing figure gives focus to its opener, not to its fullscreen button.
  const close = () => {
    if (!session) return;
    session.refocus = false;
    for (const sibling of session.inert.splice(0)) sibling.inert = false;
    exit();
  };
  signal?.addEventListener('abort', close, {once:true});
  button.addEventListener('click', async () => {
    if (session) { exit(); return; }
    const rect = frame.getBoundingClientRect(), css = getComputedStyle(frame), slot = document.createElement('div');
    slot.className = 'rg-full-slot'; slot.setAttribute('aria-hidden', 'true');
    Object.assign(slot.style, {width:`${rect.width}px`, height:`${rect.height}px`, margin:css.margin, flex:'none', gridArea:css.gridArea, boxSizing:'border-box'});
    const life = new AbortController(), options = {signal:life.signal};
    const observer = new MutationObserver(check);
    const size = new ResizeObserver(check); size.observe(frame); size.observe(slot);
    life.signal.addEventListener('abort', () => size.disconnect(), {once:true});
    const current = session = {life, slot, observer, origin:button.parentElement, inert:[], x:scrollX, y:scrollY, refocus:true};
    function check() {
      if (session === current && (frame.closest('[hidden]') || !visible(frame) || !visible(slot))) close();
    }
    // Preserve an existing scrollbar's space, never introduce one on an overlay-scrollbar page.
    const gutter = Math.max(0, innerWidth - root.clientWidth);
    root.style.setProperty('--rg-full-padding', `${parseFloat(getComputedStyle(root).paddingInlineEnd) + gutter}px`);
    const restoreScroll = !frame.showPopover && paneScroll();
    frame.before(slot); frame.dataset.rgFull = 'pending'; label(true);
    root.classList.add('rg-full-page');
    for (let node = frame; node; node = node.parentElement) observer.observe(node, {attributes:true, childList:true});
    const layerWidth = () => frame.style.setProperty('--rg-full-width', `${Math.max(innerWidth, root.clientWidth)}px`);
    window.addEventListener('resize', () => { if (frame.dataset.rgFull === 'layer') layerWidth(); check(); }, options);
    document.addEventListener('fullscreenchange', () => {
      if (document.fullscreenElement || frame.dataset.rgFull !== 'native') return;
      // The browser can take Escape without delivering a key event to the page.
      if (!current.leaving) frame.dispatchEvent(new Event('rg-full-dismiss'));
      finish();
    }, options);
    // A panel open inside the frame takes the first Escape (it cancels rg-full-escape); the next one leaves.
    window.addEventListener('keydown', e => {
      if (e.key !== 'Escape' || !frame.dispatchEvent(new Event('rg-full-escape', {cancelable:true}))) return;
      e.preventDefault(); e.stopImmediatePropagation(); exit();
    }, {...options, capture:true});
    window.addEventListener('beforeprint', exit, options);
    try {
      if (!document.fullscreenEnabled || !frame.requestFullscreen) throw new Error();
      await frame.requestFullscreen();
      if (session !== current) return;
      frame.dataset.rgFull = 'native';
      if (current.leave || document.fullscreenElement !== frame) return exit();
      // Where the browser lets the page keep a short Escape (holding it still leaves), the frame's own
      // handler decides: an open panel closes first.
      navigator.keyboard?.lock?.(['Escape']).catch(() => {});
    } catch {
      if (session !== current) return;
      if (current.leave || !visible(slot)) return finish();
      frame.dataset.rgFull = 'layer';
      if (gutter) root.classList.add('rg-full-gutter');
      layerWidth();
      if (frame.showPopover) {
        frame.setAttribute('popover', 'manual'); frame.showPopover(); current.pop = true;
      } else {
        // A modal dialog escapes containment without changing the surrounding container queries.
        const dialog = current.dialog = document.createElement('dialog');
        dialog.className = 'rg-full-dialog'; frame.before(dialog); dialog.append(frame);
        dialog.addEventListener('cancel', event => { event.preventDefault(); exit(); }, options);
        dialog.showModal();
        restoreScroll?.();
      }
      window.scrollTo({left:current.x, top:current.y, behavior:'instant'});
    }
    for (let node = frame; node.parentElement && node !== document.body; node = node.parentElement) {
      for (const sibling of node.parentElement.children) if (sibling !== node && sibling instanceof HTMLElement && !sibling.inert) { sibling.inert = true; current.inert.push(sibling); }
    }
    button.focus({preventScroll:true}); frame.dispatchEvent(new Event('rg-full-resize'));
  }, {signal});
  return {button, closeWithin:(owner, afterClose) => {
    if (!session || !owner.contains(session.origin)) return afterClose();
    session.afterClose = afterClose; close();
  }};
};
