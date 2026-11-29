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
  const box = value => Array.isArray(value) && value.length === 4 && value.every(Number.isFinite);
  const bounds = boxes => { const x = Math.min(...boxes.map(b=>b[0])), y = Math.min(...boxes.map(b=>b[1])); return [x,y,Math.max(...boxes.map(b=>b[0]+b[2])),Math.max(...boxes.map(b=>b[1]+b[3]))]; };
  // `reading` opts a consumer into a legible opening camera: {frame, anchor, landmarks}
  // are functions returning world boxes; legible/scale/maximum are world-to-CSS scales
  // and may be functions. `present` names the surface and world on show when a
  // consumer keeps several drawings of one view and lets the page choose between them.
  function mount(host, {surface, world, options = {}, onOptions = () => {}, onCamera = () => {}, onPick = () => false, onReset = () => {}, onPresent = () => {}, minimapImage, pickSurface = false, reading = null, fullScreen = true}) {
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
    const button = (label, action, glyph) => {
      const item = document.createElement('button'); item.type = 'button'; item.textContent = glyph || label;
      if (glyph) { item.setAttribute('aria-label', label); item.title = label; item.classList.add('rgv-glyph'); }
      item.addEventListener('click', action, {signal}); cluster.append(item); return item;
    };
    const out = button('Zoom out', () => scale(zoom / 1.25), '−');
    const percent = document.createElement('output'); percent.setAttribute('aria-label', read ? 'Zoom level' : 'Zoom relative to fitted view'); cluster.append(percent);
    const into = button('Zoom in', () => scale(zoom * 1.25), '+');
    const icon = (viewBox, attrs) => {
      const mark = svg('svg', {viewBox, width:20, height:20, 'aria-hidden':'true'});
      mark.append(svg('path', attrs)); return mark;
    };
    function actionButton(word, action, mark) {
      const item = button(word, action), label = document.createElement('span');
      label.textContent = word; item.replaceChildren(label, mark); item.className = 'rgv-action';
      item.title = `${word} view`; item.setAttribute('aria-label', item.title); return item;
    }
    const fitButton = actionButton('Fit', () => whole(), icon('0 0 24 24', {d:'M3 5v14m18-14v14M6 12h12m-9-3-3 3 3 3m6-6 3 3-3 3',fill:'none',stroke:'currentColor','stroke-width':2}));
    const resetButton = actionButton('Reset', () => { reset(); onReset(); }, icon('0 0 32 32', {d:'M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z',fill:'currentColor'}));
    into.title = 'Zoom in. Press the drawing to zoom with the wheel.';
    const settings = document.createElement('details'); settings.className = 'rgv-options';
    const summary = document.createElement('summary'); summary.textContent = 'Display options'; settings.append(summary);
    summary.title = summary.textContent; summary.setAttribute('aria-label', summary.title);
    summary.append(icon('0 0 24 24', {d:'M3 6h7m4 0h7M3 12h12m4 0h2M3 18h3m4 0h11M10 3v6m5 0v6m-9 0v6',fill:'none',stroke:'currentColor','stroke-width':2}));
    const fields = new Map();
    for (const [name, label, choices] of [['labels','Labels',['full','compact']],['relations','Emphasize relations'],['minimap','Show minimap'],['inspector','Show inspector'],['framing','Selection framing',['overview','focus']],['expanded','Expand canvas']]) {
      const row = document.createElement('label'); row.append(document.createTextNode(label + ' '));
      const input = document.createElement(choices ? 'select' : 'input');
      if (choices) for (const value of choices) { const option = document.createElement('option'); option.value = value; option.textContent = value; input.append(option); }
      else input.type = 'checkbox';
      input.dataset.rgvOption = name;
      input.addEventListener('change', () => { prefs[name] = choices ? input.value : input.checked; applyOptions(); if (name === 'framing' && prefs.framing === 'focus') frame(selected); }, {signal});
      row.append(input); settings.append(row); fields.set(name, input);
    }
    tools.append(cluster, settings);
    const map = svg('svg', {viewBox:world.join(' '), role:'img', 'aria-label':'Minimap: whole view, selection and visible frame. Arrow keys move the frame.', tabindex:'0', preserveAspectRatio:'xMidYMid meet', hidden:''});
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
    const book = host.closest('.rgd-book');
    if (fullScreen && !host.closest('.rge-exploration') && !book?.querySelector(':scope > .rgd-index')) {
      window.RegenFullScreen(workspace, book && embedded ? canvas : tools, signal);
    }
    if (embedded) {
      workspace.dataset.rgvEmbedded = '';
      canvas.append(pane, tools); percent.hidden = true; resetButton.hidden = !read;
      fields.get('expanded').parentElement.remove();
      // Text-only controls need a real target; a scene without labels or edges has neither.
      fields.get('labels').parentElement.hidden = !surface.querySelector('.rgd-technical,.rgd-prose');
    }
    if (read) workspace.dataset.rgvReading = 'true';
    const owner=host.closest('.rgd-book,.rge-exploration') || workspace.parentElement?.closest('figure,section') || host;
    const sizes=dockSizes.get(owner) || {}; dockSizes.set(owner,sizes);
    let separator, drag=null, lastPress=null, dismiss=()=>{}, toggleDock;
    const narrow = () => workspace.dataset.rgvNarrow === 'true';
    function limits() {
      const extent=narrow()?workspace.clientHeight:workspace.clientWidth;
      const max=narrow()? Math.max(0,Math.min(extent-96,extent*(workspace.clientWidth<560?.48:.68))) : Math.max(0,extent-240);
      return {axis:narrow()?'height':'width',min:Math.min(max,narrow()?80:152),max};
    }
    function syncSeparator() {
      if (!separator || (!toggleDock && workspace.dataset.rgvContext!=='true')) return;
      const {axis,min,max}=limits(), chosen=sizes[axis];
      if (chosen===undefined) workspace.style.removeProperty('--rgv-dock-size');
      else workspace.style.setProperty('--rgv-dock-size',`${clamp(chosen,min,max)}px`);
      workspace.toggleAttribute('data-rgv-sized',chosen!==undefined);
      separator.setAttribute('aria-orientation',narrow()?'horizontal':'vertical');
      separator.setAttribute('aria-valuemin','0'); separator.setAttribute('aria-valuemax',Math.round(max));
      const size=contextual ? Math.round(footer.getBoundingClientRect()[axis]) : 0;
      separator.setAttribute('aria-valuenow',size); separator.setAttribute('aria-valuetext',`${size} pixels`);
    }
    function resize(size) {
      const {axis,min,max}=limits();
      if(size<min){if(contextual){drag=null; if(toggleDock)toggleDock(false);else dismiss();} return;}
      if(!contextual)toggleDock?.(true);
      sizes[axis]=clamp(size,min,max); syncSeparator();
    }
    function inspect(content, closeButton, dock) {
      footer.prepend(content); if(separator)return;
      const close=closeButton || document.createElement('button');
      close.type='button'; close.classList.add('rgv-close'); close.setAttribute('aria-label','Close details'); close.title='Close details';
      const cross=svg('svg',{viewBox:'0 0 24 24','aria-hidden':'true'});cross.append(svg('path',{d:'m6 6 12 12M6 18 18 6'}));close.replaceChildren(cross);
      if(!closeButton){
        content.prepend(close);close.addEventListener('click',()=>{selection([],{reframe:false});context(false);host.focus({preventScroll:true});},{signal});
      }
      dismiss=()=>{if(!dock || selected.length)close.click();};
      toggleDock=dock;
      workspace.toggleAttribute('data-rgv-collapsible',!!dock);
      separator=document.createElement('div'); separator.className='rgv-separator'; separator.tabIndex=0;
      separator.setAttribute('role','separator'); separator.setAttribute('aria-label','Resize details');
      content.id ||= `${keys.id}-details`; separator.setAttribute('aria-controls',content.id); footer.prepend(separator);
      const coordinate=e=>narrow()?e.clientY:e.clientX;
      separator.addEventListener('pointerdown',e=>{
        if(e.button!==0 || !e.isPrimary)return;
        drag={id:e.pointerId,origin:coordinate(e),size:contextual?footer.getBoundingClientRect()[limits().axis]:0};
        separator.setPointerCapture(e.pointerId);separator.focus({preventScroll:true});e.preventDefault();
      },{signal});
      separator.addEventListener('pointermove',e=>{if(drag?.id!==e.pointerId)return;
        const shift=drag.origin-coordinate(e); if(Math.abs(shift)>2)drag.moved=true;
        if(drag.moved)resize(drag.size+shift);
      },{signal});
      separator.addEventListener('pointerup',e=>{
        if(drag?.id!==e.pointerId)return;
        const point=coordinate(e);
        if(!drag.moved && lastPress && e.timeStamp-lastPress.time<500 && Math.abs(point-lastPress.point)<8){
          resetSize();lastPress=null;
        }else if(!drag.moved && !contextual)toggleDock?.(true);
        else lastPress=drag.moved?null:{point,time:e.timeStamp};
      },{signal});
      separator.addEventListener('lostpointercapture',()=>{drag=null;},{signal});
      function resetSize(){delete sizes[limits().axis]; if(!contextual)toggleDock?.(true);syncSeparator();}
      separator.addEventListener('keydown',e=>{
        if(e.key==='Enter'){e.preventDefault();resetSize();return;}
        const {axis,max}=limits(),now=footer.getBoundingClientRect()[axis];
        const sizes={Home:0,End:max,[narrow()?'ArrowUp':'ArrowLeft']:now+16,[narrow()?'ArrowDown':'ArrowRight']:now-16};
        if(Object.hasOwn(sizes,e.key)){e.preventDefault();resize(!contextual && sizes[e.key]>now ? Math.max(limits().min,sizes[e.key]) : sizes[e.key]);}
      },{signal});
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
    function offset() { return [Math.max(inset,(host.clientWidth-width*fit*zoom)/2),Math.max(inset,(host.clientHeight-height*fit*zoom)/2)]; }
    function readCenter() {
      if (!host.clientWidth || !host.clientHeight) return;
      const [ox,oy] = offset(); center = [wx + (host.scrollLeft + host.clientWidth / 2 - ox) / (fit * zoom), wy + (host.scrollTop + host.clientHeight / 2 - oy) / (fit * zoom)];
      center = [clamp(center[0],wx,wx+width),clamp(center[1],wy,wy+height)];
    }
    function engaged() { return embedded ? !pristine && zoom > 1 + 1e-6 : zoom > Math.max(1, homeZoom) + 1e-6; }
    function updateMap() {
      const visible = view(); ['x','y','width','height'].forEach((name,index) => viewFrame.setAttribute(name,visible[index]));
      percent.value = `${Math.round((read ? fit : 1)*zoom*100)}%`; percent.textContent = percent.value; out.disabled = zoom <= 1; into.disabled = zoom >= maxZoom;
      host.dataset.rgvZoomed = String(read ? engaged() : zoom > 1);
      const partial = (width-visible[2])*fit*zoom > .5 || (height-visible[3])*fit*zoom > .5;
      host.dataset.rgvPannable = String(partial);
      viewFrame.toggleAttribute('hidden', !partial);
      fitButton.disabled = zoom <= 1;
      resetButton.disabled = read ? pristine && !selected.length : fitButton.disabled;
      if (embedded) {
        fields.get('inspector').parentElement.hidden = !selected.length;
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
    // Take over another drawing of the same view. The camera starts again at home.
    function adopt(next) {
      if (!next || next.surface === surface || !valid(next.world)) return false;
      for (const name of ['width','height','position','left','top']) surface.style.removeProperty(name);
      surface = next.surface; [wx, wy, width, height] = next.world;
      if (surface.parentElement !== stage) stage.append(surface);
      map.setAttribute('viewBox', next.world.join(' ')); map.style.aspectRatio = `${width} / ${height}`;
      landmarks = null; marks.replaceChildren(); highlights.replaceChildren(); selected = [];
      pristine = !!read; zoom = 1; center = [wx + width/2, wy + height/2];
      return true;
    }
    function layout() {
      if (printing) return;
      workspace.dataset.rgvNarrow = String(workspace.clientWidth < 880);
      syncSeparator();
      if (!host.clientWidth || !host.clientHeight) return;
      // Keep the button row intact even in a column too narrow for the map.
      if (embedded) workspace.toggleAttribute('data-rgv-map-shelf', prefs.minimap &&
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
        homeZoom = zoom = Math.max(1, read.scale / fit); complete = zoom <= 1;
        const anchor = !complete && read.anchor();
        center = anchor ? [anchor[0]+anchor[2]/2,anchor[1]+anchor[3]/2] : [wx+width/2,wy+height/2];
      }
      zoom = clamp(zoom,1,maxZoom);
      const sw = width * fit * zoom, sh = height * fit * zoom, [ox,oy] = offset();
      stage.style.width = `${Math.max(host.clientWidth,sw + 2*inset)}px`; stage.style.height = `${Math.max(host.clientHeight,sh + 2*inset)}px`;
      surface.style.setProperty('width', `${sw}px`); surface.style.setProperty('height', `${sh}px`);
      surface.style.position = 'absolute'; surface.style.left = `${ox}px`; surface.style.top = `${oy}px`;
      host.scrollLeft = (center[0]-wx)*fit*zoom+ox-host.clientWidth/2; host.scrollTop = (center[1]-wy)*fit*zoom+oy-host.clientHeight/2;
      expected = [host.scrollLeft, host.scrollTop];
      updateMap();
    }
    function scale(value, point) {
      const before = fit * zoom; readCenter(); pristine = false;
      if (point) { const [ox,oy] = offset(); const x = wx + (host.scrollLeft+point[0]-ox)/before, y = wy + (host.scrollTop+point[1]-oy)/before;
        zoom = clamp(value,1,maxZoom); center = [x+(host.clientWidth/2-point[0])/(fit*zoom),y+(host.clientHeight/2-point[1])/(fit*zoom)];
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
      if (read) { readCenter(); return bring(boxes, [], 0); }
      const [x,y,w,h] = view();
      if (boxes.some(b=>b[0]<x || b[1]<y || b[0]+b[2]>x+w || b[1]+b[3]>y+h)) focus(boxes);
    }
    function frame(boxes, around = []) {
      if (!boxes.length) return;
      if (!read) return prefs.framing === 'focus' ? focus(boxes) : reveal(boxes);
      readCenter(); bring(boxes, around.filter(box), prefs.framing === 'focus' ? read.scale : 0);
    }
    function selection(boxes, {reframe = true, around = []} = {}) {
      selected = boxes.filter(box);
      highlights.replaceChildren(...selected.map(b=>svg('rect',{x:b[0],y:b[1],width:b[2],height:b[3],rx:6})));
      const height = embedded && reframe && host.clientHeight;
      if (reframe) frame(selected, around);
      if (embedded) updateMap();
      // Opening the inspector can resize the drawing's track.
      if (height && height !== host.clientHeight) { layout(); reveal(selected); }
    }
    function applyOptions() {
      for (const [name,input] of fields) { if (input.tagName === 'SELECT') input.value=prefs[name]; else input.checked=prefs[name]; }
      host.dataset.rgvExpanded=String(prefs.expanded); workspace.dataset.rgvExpanded=String(prefs.expanded);
      routes.toggleAttribute('hidden',!prefs.relations);
      map.toggleAttribute('hidden', !prefs.minimap);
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
      pristine = false; expected = [host.scrollLeft, host.scrollTop]; updateMap(); onCamera(snapshot());
    }, {passive:true,signal});
    const input = window.RegenViewInput(host, signal);
    host.addEventListener('wheel', event => { if (!input.active() || event.defaultPrevented) return; event.preventDefault(); const area=host.getBoundingClientRect(); scale(zoom*Math.exp(-event.deltaY*.002),[event.clientX-area.left,event.clientY-area.top]); }, {passive:false,signal});
    host.addEventListener('keydown', event => {
      if (event.target !== host) return;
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
      if (!event.target.closest('a')) host.setPointerCapture(event.pointerId);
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
      if (event.defaultPrevented || suppressClick || event.target.closest('a,button,input,select,summary,[data-node],[data-edge]')) return;
      if (pickSurface) {
        const area=host.getBoundingClientRect(),[ox,oy]=offset();
        if (onPick([wx+(host.scrollLeft+event.clientX-area.left-ox)/(fit*zoom),wy+(host.scrollTop+event.clientY-area.top-oy)/(fit*zoom)],12/(fit*zoom))) return;
      }
      if (workspace.dataset.rgvContext==='true') dismiss();
    }, {signal});
    const locate = event => {
      event.preventDefault(); event.stopPropagation();
      const matrix=map.getScreenCTM(); if(!matrix)return;
      const point=new DOMPoint(event.clientX,event.clientY).matrixTransform(matrix.inverse());
      if(onPick([point.x,point.y],12/Math.abs(matrix.a)))return;
      pristine=false; center=[clamp(point.x,wx,wx+width),clamp(point.y,wy,wy+height)]; layout(); onCamera(snapshot());
    };
    map.addEventListener('click',locate,{signal});
    map.addEventListener('keydown',event=>{ if(event.key==='Enter'){event.preventDefault();onPick(center,12/Math.abs(map.getScreenCTM()?.a || 1));} },{signal});
    map.addEventListener('keydown',event=>{ if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','0','+','=','-'].includes(event.key))return; event.preventDefault(); if(event.key==='0')whole();else if(event.key==='+'||event.key==='=')scale(zoom*1.25);else if(event.key==='-')scale(zoom/1.25);else{readCenter();pristine=false;center[0]+=event.key==='ArrowLeft'?-width/10:event.key==='ArrowRight'?width/10:0;center[1]+=event.key==='ArrowUp'?-height/10:event.key==='ArrowDown'?height/10:0;layout();onCamera(snapshot());} },{signal});
    // A toolbar wrapping during a drag is not a pointer cancellation. Keep the
    // pressed camera until release, then fit the latest dimensions once.
    const observer = new ResizeObserver(()=>{if(!host.isConnected){refitOnRelease=false;cancel();return}if(pointer)refitOnRelease=true;else layout();}); observer.observe(host); observer.observe(workspace); observer.observe(probe);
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
    const controller = {reset,whole,focus,reveal,selection,relations,snapshot,restore,context,refresh:layout,inspect,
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
  const active = () => view.hasAttribute('data-rg-engaged') || !!full();
  let contact;
  const release = () => {
    contact=null;view.removeAttribute('data-rg-engaged'); size.disconnect(); visibility.disconnect();intersection.disconnect();
    window.removeEventListener('keydown',escape,true);window.removeEventListener('pointerup',outside,true);window.removeEventListener('pointerdown',pressOutside,true);
  };
  // Capture can be lost when a drawing replaces the pressed node during a drag.
  const outside = e => {const r=boundary.getBoundingClientRect();if(e.clientX<r.left||e.clientX>=r.right||e.clientY<r.top||e.clientY>=r.bottom)release()};
  const pressOutside=e=>{if(!boundary.contains(e.target))release()};
  const escape = e => {
    if (e.key === 'Escape' && view.contains(e.target) && !full()) {
      release();
      if (!view.closest('.rgv-workspace[data-rgv-context="true"]')) { e.preventDefault(); e.stopImmediatePropagation(); }
    }
  };
  const size = new ResizeObserver(() => { if (!view.clientWidth || !view.clientHeight) release(); });
  const visibility = new MutationObserver(() => { if (!view.isConnected || !view.checkVisibility({visibilityProperty:true})) release(); });
  const intersection=new IntersectionObserver(entries=>{if(!entries.at(-1).isIntersecting)release()});
  const engage = () => {
    if (view.hasAttribute('data-rg-engaged') || full()) return;
    for(let n=view;n;n=n.parentElement)visibility.observe(n,{childList:true,attributes:true,attributeFilter:['hidden','open','class','style']});
    view.setAttribute('data-rg-engaged',''); size.observe(view);intersection.observe(view);window.addEventListener('pointerdown',pressOutside,true);window.addEventListener('keydown',escape,true);window.addEventListener('pointerup',outside,true);
  };
  const on = (type, fn) => view.addEventListener(type, fn, {signal});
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
    boundary.addEventListener('wheel', e => {
      if(!active())return;e.preventDefault();
      const scale=e.deltaMode===1?16:e.deltaMode===2?view.clientHeight:1;
      if(e.deltaX)view.scrollBy(e.deltaX*scale,0);
      if(e.deltaY){if(e.shiftKey)view.scrollBy(e.deltaY*scale,0);else scrollZoom(Math.exp(-e.deltaY*scale*.002))}
    }, {passive:false,signal});
    on('keydown', e => {
      if (e.target !== view) return;
      if (['+','=','-','0'].includes(e.key)) { e.preventDefault(); scrollZoom(e.key==='0'?0:e.key==='-'?.8:1.25); }
      else if (e.key.startsWith('Arrow')) {e.preventDefault();view.scrollBy(e.key==='ArrowLeft'?-64:e.key==='ArrowRight'?64:0,e.key==='ArrowUp'?-64:e.key==='ArrowDown'?64:0)}
    });
  }
  signal?.addEventListener('abort', release, {once:true});
  return {active,release};
};
// Some wheel devices chain a new gesture at the boundary even with CSS containment.
if (typeof window !== 'undefined') window.RegenContainScroll ??= (pane,signal) => {
  pane.addEventListener('wheel', e => {
    if (e.defaultPrevented || !e.deltaY || e.ctrlKey || e.target.closest('.rg-input-view')) return;
    for (let n=e.target; pane.contains(n); n=n.parentElement) {
      if (n.scrollHeight>n.clientHeight && /auto|scroll/.test(getComputedStyle(n).overflowY)
          && (e.deltaY<0 ? n.scrollTop>0 : n.scrollTop+n.clientHeight<n.scrollHeight-1)) return;
    }
    e.preventDefault();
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
    document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && frame.dataset.rgFull === 'native') finish(); }, options);
    window.addEventListener('keydown', e => { if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); exit(); } }, {...options, capture:true});
    window.addEventListener('beforeprint', exit, options);
    try {
      if (!document.fullscreenEnabled || !frame.requestFullscreen) throw new Error();
      await frame.requestFullscreen();
      if (session !== current) return;
      frame.dataset.rgFull = 'native';
      if (current.leave || document.fullscreenElement !== frame) return exit();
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
