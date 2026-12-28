// SPDX-License-Identifier: Apache-2.0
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
    document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && frame.dataset.rgFull === 'native') finish(); }, options);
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
/* End shared frame control */
// Coverage explorer. Presentation only: layers, cells, steps, rules, links and measures are native output
// (regen.coverage-scene/1, loaded from an element trace and a metrics record). This component places, projects,
// traces and highlights them; it computes nothing about a run and draws no path, count or measure the scene
// does not contain. A number it words itself is a count of what the reader selected, and says so.
(() => {
  'use strict';
  const SVG = 'http://www.w3.org/2000/svg';
  const WORD = { mapped: 'Carried', excluded: 'Excluded', omitted: 'Omitted', refused: 'Refused', not_written: 'Not written', consumed: 'Consumed', failed: 'Failed', unknown: 'Unknown', generated: 'Generated', template: 'From the template', normalized: 'Normalized' };
  const EFFECT = { mapped: 'carries', excluded: 'excludes', refused: 'refuses', silent: 'writes nothing itself' };
  const OUTCOME = { held: 'Held', refused: 'Refused', failed: 'Not held', unchecked: 'Not checked' };
  const TURN = { bytes: 'Reversible to the byte', values: 'Values recoverable', none: 'One-way' };
  const SAME = { value: 'Value unchanged', class: 'Class unchanged', address: 'Address unchanged', lexeme: 'Spelling unchanged' };
  const set = (node, attrs) => { for (const [key, value] of Object.entries(attrs)) if (value !== null && value !== undefined && value !== false) node.setAttribute(key, value === true ? '' : value); return node; };
  const el = (name, attrs = {}, ...children) => { const node = set(document.createElement(name), attrs); node.append(...children.filter(child => child !== null && child !== undefined)); return node; };
  const svg = (name, attrs = {}, ...children) => { const node = set(document.createElementNS(SVG, name), attrs); node.append(...children.filter(child => child !== null && child !== undefined)); return node; };
  const push = (map, key, value) => { const list = map.get(key); if (list) list.push(value); else map.set(key, [value]); };
  const number = value => value.toLocaleString('en-US');
  // The advance the native figures assume for 13px names; text is clipped to its row with it.
  const advance = (text, size) => { let sum = 0; for (const c of text) sum += c.codePointAt(0) >= 0x2e80 ? 1 : 'MWmw@%&'.includes(c) ? .92 : c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' ? .66 : 'ilj.,:;\'|! '.includes(c) ? .3 : 'tfr'.includes(c) ? .4 : .6; return sum * size; };
  const clip = (text, room, size) => { if (advance(text, size) <= room) return text; let kept = '',width=advance('…',size); for (const c of text) { width+=advance(c,size);if (width > room) break; kept += c; } return `${kept.trimEnd()}…`; };
  const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  // A metric's identifier in a reader's words; the identifier itself stays beside it.
  const FAMILY = { coverage: 'Coverage', fidelity: 'Fidelity', roundtrip: 'Round trip', exercise: 'Rules exercised', loss: 'Loss', bytes: 'Bytes', accounting: 'Accounting', normalize: 'Normal form', table: 'Rule table', acceptance: 'Accepted', refusal: 'Refusal', agreement: 'Agreement', spec: 'Specification', size: 'Size' };
  const titled = id => { const [family, ...rest] = id.split('.'), tail = rest.join(' ').replace(/_/g, ' '); return `${FAMILY[family] || family.replace(/_/g, ' ')}${tail && tail !== 'rules' ? `: ${tail}` : ''}`; };
  const figure = measure => measure.form === 'share' ? `${number(measure.value)} of ${number(measure.of)} ${unitName(measure.of,measure.unit)}`.trim() : measure.form === 'count' ? `${number(measure.value)} ${unitName(measure.value,measure.unit)}`.trim() : measure.word.replace(/_/g, ' ');

  // Each row retains the exact scene objects it represents. Counts of displayed records
  // are deliberately separate from measured units, rule applications and listing totals.
  function reviewGroups(scene, question, {term = '', selected = ''} = {}, cells=cellMap(scene)) {
    const groups = [], children = new Map();
    for (const file of scene.layers) for (const cell of file.cells) {
      if (cell.within) push(children, cell.within, cell.id);
    }
    const group = (label, kind, note, rows) => groups.push({label, kind, note, rows});
    const query = term.trim().toLowerCase();
    if (question === 'find' || question === 'trace' && !selected) {
      for (const file of scene.layers) {
        const rows = file.cells.filter(c => !c.whole && (!query || [c.label,c.id,c.address,c.text].some(s=>s?.toLowerCase().includes(query)))).map(cell=>({cell}));
        if (rows.length) group(file.label, 'document', file.unit, rows);
      }
      return groups;
    }
    const traced = new Set();
    if (question === 'trace') {
      const starts = [selected];
      for (let n=0;n<starts.length;n++) for (const id of children.get(starts[n]) || []) starts.push(id);
      for (const [a,b] of [['from','to'],['to','from']]) {
        const edges = new Map();
        for (const step of scene.steps) for (const link of step.links) if(link[a]) push(edges,link[a],link);
        const queue = starts.slice(), seen = new Set(queue);
        for(let n=0;n<queue.length;n++) for(const link of edges.get(queue[n]) || []) {
          traced.add(link); if(link[b] && !(cells.get(link[b])?.count>1) && !seen.has(link[b])) {seen.add(link[b]);queue.push(link[b]);}
        }
      }
    }
    for (const step of scene.steps) {
      const rows = step.links.filter(link=>traced.has(link)).map(link=>({step,link}));
      if(rows.length) group(step.label,'none',step.title,rows);
    }
    return groups;
  }
  const END = new Set(['excluded','omitted','refused','not_written','consumed','failed','unknown']);
  const MARK = {mapped:'none',refused:'refused',failed:'failed',different:'bytes',excluded:'download',omitted:'arrow-left',consumed:'pause',generated:'play',template:'template',normalized:'settings-adjust',not_written:'document',unknown:'unchecked',remainder:'search',outside:'cube'};
  const word = state => ({different:'Listed difference',outside:'Outside scope',remainder:'Not established'})[state] || WORD[state] || OUTCOME[state] || state;
  const endLabel=l=>[`${word(l.state)} at ${l.step.label}`,l.rule?.label||l.reason].filter(Boolean).join(', ');
  // Inflect the count noun, not a qualifier such as “on identical bytes” or an opaque unit symbol.
  const unitName=(n,label)=>n===1?label.replace(/\b(units|members|elements|values|bytes|nodes|ranges|containers|pairs|rules|runs|transformations|codes|outcomes|refusals|names|steps|artifacts|applications|records|rows|groups|links|counterparts|fields|kinds|items|documents|attributes|scalars)(?= (?:of|in|on) |$)/,s=>s.slice(0,-1)):label;
  const short = (n, unit) => `${number(n)} ${unit}${n===1?'':'s'}`;
  const kindIcon = (kind='',count=1) => {
    if(count>1)return 'data';
    for(const [pattern,glyph] of [[/report range|html text|byte range/,'book'],[/expression|template|interpolation|^for$|include/,'kind-expression'],
      [/trivia/,'text-line-spacing'],[/syntax|source bytes/,'terminal'],[/key|member|attribute name/,'flag'],[/\bid\b|identifier/,'kind-id'],
      [/ref|link/,'flow-data'],[/date|time/,'reset'],[/bool/,'kind-bool'],[/null|empty/,'kind-null'],[/number|integer|float|decimal/,'kind-number'],
      [/object|table|root/,'kind-object'],[/array|list|items|documents/,'table-of-contents'],[/string|text|title/,'kind-string']])if(pattern.test(kind))return glyph;
    return 'data';
  };
  const declared = state => state==='excluded' || state==='omitted';
  const cellMap = scene => new Map(scene.layers.flatMap(f=>f.cells.map(c=>[c.id,c])));
  const tabNames = {
    space:['Chain overview','panels'], account:['Step coverage','ledger'],
    omitted:['Exclusions and omissions','sieve'], trace:['Element trace','path'],
    difference:['Differences','compare'], rules:['Rule use','rules-used']
  };
  const viewName=key=>key==='find'?'Find an element':tabNames[key][0];
  // Navigation and element kinds are not verdicts. All paths share a 32-unit view box.
  const symbols={panels:'M3 7l8-2v20l-8 2z M11 5l9 3v20l-9-3 M20 8l9-3v20l-9 3',ledger:'M4 5h24v22H4z M4 12h24 M12 12v15 M4 19h24',sieve:'M3 6h26L19 18v7l-6 3V18z',path:'M5 5h6v6H5z M21 21h6v6h-6z M8 11v10h16',compare:'M4 5h9v22H4z M19 5h9v22h-9z M6 12h5 M21 19h5', 'rules-used':'M4 6h16 M4 15h12 M4 24h9 M21 13l7 5-7 5z', 'trace-action':'M4 26V15h13V6 M11 10l6-5 6 5 M4 21h6v6H4z',
    'follow-forward':'M5 8h8v8h12m-7-7 7 7-7 7','follow-back':'M27 8h-8v8H7m7-7-7 7 7 7',
    up:'M6 6h20 M16 27V12m-7 7 7-7 7 7',measures:'M4 10h24v12H4z M10 10v7m6-7v4m6-4v7',
    find:'M4 7h15 M4 14h9 M4 21h6 M23 22a6 6 0 1 0-1 1l6 6',
    'rule-names':'M4 8h16l8 8-8 8H4z M9 16h7',listing:'M4 7h24 M4 16h24 M4 25h16',
    'step-filter':'M4 8h12v16H4z M20 12l6 4-6 4','clear-tone':'M5 8h22l-9 10v7h-4v-7z M22 23l6 6m0-6-6 6',
    'kind-id':'M9 4L6 28 M22 4l-3 24 M3 12h25 M2 20h25','kind-bool':'M4 9h24v14H4z M9 12v8 M19 12h5v8h-5z','kind-null':'M7 8h18v16H7z M10 21l12-10','kind-expression':'M11 6L3 16l8 10 M21 6l8 10-8 10','kind-number':'M5 10l5-4v21 M16 11c0-7 11-7 11 0l-10 15h11','kind-object':'M12 4H9v9l-4 3 4 3v9h3 M20 4h3v9l4 3-4 3v9h-3','kind-string':'M6 9h7v8l-5 6 M19 9h7v8l-5 6'};
  function briefs(scene,matrix,comp,flows) {
    const fired=flows.reduce((n,f)=>n+f.fired.length,0),rules=scene.steps.reduce((n,s)=>n+s.rules.length,0);
    return {space:short(scene.steps.length,'step'),account:`${scene.steps.filter(s=>s.outcome==='held').length} of ${short(scene.steps.length,'step check')} held`,
      omitted:short(matrix.filter(r=>r.section==='Measured source').length,'row'),difference:`${number(comp.changed)} of ${short(comp.pairs,'listed pair')} differ`,rules:`${number(fired)} of ${number(rules)} fired`};
  }
  // Representatives are chosen along paths, not independently in each file: the
  // first member of a container can still be followed all the way to its range.
  function pathBoard(scene, rows, selected, full=false, offered=[], individual=false, cells=cellMap(scene)) {
    const nodeLimit=full?32:16, edgeLimit=full?32:12, incident=new Map(), relevant=new Set(offered);
    if(selected) relevant.add(selected);
    for(const row of rows) for(const id of [row.link.from,row.link.to]) if(id) {relevant.add(id);push(incident,id,row);}
    const visible=new Set();
    for(const seed of [selected,...relevant]) {
      if(!seed || visible.has(seed) || visible.size>=nodeLimit) continue;
      const queue=[seed];visible.add(seed);
      for(let i=0;i<queue.length && visible.size<nodeLimit;i++) for(const {link} of incident.get(queue[i])||[]) {
        const id=link.from===queue[i]?link.to:link.from;
        if(id && !visible.has(id) && visible.size<nodeLimit) {visible.add(id);queue.push(id);}
      }
    }
    const columns=[], anchors=new Map(), membership=new Map();
    for(const f of [...scene.layers].sort((a,b)=>a.rank-b.rank || a.lane-b.lane)) {
      const groups=new Map();
      for(const c of f.cells) if(relevant.has(c.id)) push(groups,c.within || '',c);
      if(!groups.size) continue;
      const clusters=[], overflow=[];
      for(const [parent,all] of groups) {
        const shown=all.filter(c=>visible.has(c.id));
        if(!shown.length) {overflow.push(...all);continue;}
        const path=[];for(let id=parent;id;id=cells.get(id)?.within) path.unshift(cells.get(id).label);
        if(selected && !cells.get(selected)?.holds && parent)all.push(...f.cells.filter(c=>c.within===parent && !relevant.has(c.id)));
        const cluster={title:path.join(' › ') || f.label,shown,all,fold:all.filter(c=>!visible.has(c.id))};
        clusters.push(cluster);for(const c of shown) anchors.set(c.id,c.id);
      }
      if(overflow.length)clusters.push({title:'Other containers',shown:[],all:overflow,fold:overflow});
      for(const cluster of clusters) {
        const folds=new Map();
        for(const cell of cluster.all)membership.set(cell.id,cluster);
        for(const cell of cluster.fold) {
          const states=new Set((incident.get(cell.id)||[]).map(r=>r.link.state));
          push(folds,states.size===1?[...states][0]:'',cell);
        }
        cluster.folds=[...folds].map(([state,members])=>({state,members}));
        for(const fold of cluster.folds)for(const c of fold.members)anchors.set(c.id,fold);
      }
      columns.push({file:f,clusters});
    }
    const bundles=new Map(), ids=new Map();let serial=0;
    const index=anchor=>{if(!ids.has(anchor)) ids.set(anchor,++serial);return ids.get(anchor);};
    for(const row of rows) {
      const {step,link}=row, from=anchors.get(link.from),to=anchors.get(link.to);
      if(!from && !to) continue;
      const group=!individual && (!selected || cells.get(selected)?.holds && link.from!==selected && link.to!==selected);
      const a=group?membership.get(link.from):from,b=group?membership.get(link.to):to;
      const key=[step.id,link.rule,link.state,index(a),index(b)].join('|');
      const edge=bundles.get(key) || {from,to,step,state:link.state,rule:step.rules[link.rule],rows:[],count:0};
      bundles.set(key,edge);edge.rows.push(row);edge.count+=link.count;
      if(edge.rows.length>1){edge.from=a;edge.to=b;}
    }
    const byStep=new Map();for(const e of bundles.values())push(byStep,e.step,e);
    const all=[],edges=[];for(let i=0;all.length<bundles.size;i++)for(const batch of byStep.values())if(batch[i]){
      all.push(batch[i]);if(i<6 && edges.length<edgeLimit)edges.push(batch[i]);
    }
    const chosen=cells.get(selected), own=columns.find(c=>c.file.cells.includes(chosen));
    // Incoming links give context, but only downstream targets are destinations.
    const next=new Set([selected]);
    if(chosen?.holds)for(const c of own.file.cells)if(next.has(c.within))next.add(c.id);
    const ends=new Set(),together=new Set(),reached=new Set(),out=new Map();
    if(chosen && !chosen.holds)for(const {link} of rows)for(const id of [link.from,link.to])if(id!==selected && cells.get(id)?.count>1)together.add(cells.get(id));
    for(const r of rows)push(out,r.link.from,r);
    for(const id of next)for(const {link,step} of out.get(id)||[]){
      if(!link.to){ends.add(`${step.label}, ${word(link.state).toLowerCase()}`);continue;}
      reached.add(link.to);
      const target=cells.get(link.to);
      if(target.count>1){if(!chosen?.holds)together.add(target);}else next.add(link.to);
    }
    const files=columns.filter(c=>c!==own && c.file.cells.some(n=>reached.has(n.id))).map(c=>c.file.label);
    const name=chosen && `${chosen.label}${chosen.count>1?` (group of ${number(chosen.count)})`:''}`;
    const result=[files.length && `reaches ${files.join(', ')}`,ends.size && `ends at ${[...ends].join('; ')}`].filter(Boolean).join('; ');
    const boundary=[...together].map(c=>`The record follows these ${number(c.count)} only together. Select ${c.label} to trace the group.`);
    return {columns,edges,remaining:all.filter(e=>!edges.includes(e)),key:[...new Set(edges.map(e=>e.state))],
      answer:selected?[`${name} ${result || 'has no further listed target'}.`,...boundary].join(' '):`${short(relevant.size,'listed element')} ${relevant.size===1?'is':'are'} available here.`};
  }
  function ledger(scene) {
    const sampled=scene.listing?.mode==='sampled';
    return scene.steps.map(step=>{
      const main=scene.layers.find(f=>f.id===step.from?.[0]),sources=main && new Set(main.cells.map(c=>c.id));
      const byState=new Map(),starts=new Map(),other=new Map(),{totals,scope}=step;
      for(const link of step.links) {
        const secondary=sources && link.from && !sources.has(link.from);
        const set=link.outside_elements || secondary?other:END.has(link.state) || link.state==='mapped'?byState:starts;
        push(set,link.state,{step,link});
      }
      const parts=set=>[...set].map(([state,rows])=>({state,rows,count:rows.reduce((n,r)=>n+r.link.count,0)}));
      const source=parts(byState),begun=parts(starts),extra=parts(other);
      const carried=source.find(p=>p.state==='mapped');
      if(totals && carried)carried.count=totals.carried;
      else if(totals?.carried)source.unshift({state:'mapped',count:totals.carried,rows:[]});
      const left=source.filter(p=>declared(p.state)).reduce((n,p)=>n+p.count,0);
      const otherwise=source.filter(p=>END.has(p.state) && !declared(p.state));
      const accounted=totals && totals.carried+left+otherwise.reduce((n,p)=>n+p.count,0);
      const rest=scope && totals?scope.measured-accounted:0;
      const exact=!!(scope && totals && !sampled && !rest && !otherwise.length && left+extra.filter(p=>END.has(p.state)).reduce((n,p)=>n+p.count,0)===totals.ended);
      const listing=scene.listing?.mode || 'rule ribbons';
      const states=otherwise.map(p=>`${number(p.count)} ${word(p.state).toLowerCase()}`);
      let note;
      if(!scope || !totals)note=`The record gives no totals for this step. Listed links (${listing}): ${number(step.links.length)}.`;
      else if(!step.to){
        const m=step.measures?.find(m=>m.id==='refusal.declared' && m.form==='share' && m.of>0);
        const result=step.outcome==='refused' && m?(m.value===m.of?'Refused as declared':m.value===0?'Refused without a declared code':'Refused'):OUTCOME[step.outcome];
        note=`${result || step.title}. No target${states.length?`: ${states.join(', ')}`:''}.`;
      }
      else {
        const closure=rest>0?`${number(rest)} not accounted for`:rest<0?`${number(-rest)} more than measured`:exact?'none unaccounted for':otherwise.length?'':'closure not established';
        note=`${number(scope.measured)} ${unitName(scope.measured,scope.universe)} measured: ${[`${number(totals.carried)} carried`,`${number(left)} left out`,...states].join(', ')}${sampled?' (sampled listing)':''}${closure?`; ${closure}`:''}.`;
      }
      if(rest>0)source.push({state:'remainder',count:rest,rows:[]});
      if(scope?.outside)source.push({state:'outside',count:scope.outside,rows:[],reason:scope.reason});
      return {step,source,begun,extra,exact,left,rest,note};
    });
  }
  const stepShare=step=>step.headline || (step.scope && step.totals
    ? {value:step.totals.carried,of:step.scope.measured,unit:step.scope.universe}
    : step.measures.find(m=>m.headline && m.form==='share'));
  function endMarks(account,cells,complete){
    const marks=[];
    for(const [section,title] of [['source','Source'],['extra','Outside the source'],['begun','Written']]){
      for(const {state,rows} of account[section]){
        const ends=rows.filter(({link:l})=>!l.from||!l.to);if(!ends.length)continue;
        const count=ends.reduce((n,{link})=>n+link.count,0);
        const kinds=[...new Set(ends.map(({link})=>cells.get(link.from||link.to)?.kind).filter(Boolean))];
        const unit=section==='source'?account.step.scope?.universe||'units':'units';
        const amount=`${number(count)} ${complete?'':'listed '}${unitName(count,unit)}`;
        const label=[title,word(state),amount,...(section==='source'?[]:kinds)].join(', ');
        marks.push({section,state,ends,count,amount,label});
      }
    }
    return marks;
  }
  function linkArrival(l,d,layerOf){
    const source=layerOf.get(l.from),target=layerOf.get(l.to);
    const direction=source&&target?(d>0?' from '+source.label:' on to '+target.label):'';
    return [word(l.state)+direction,`at ${l.step.label}`,l.rule?'by '+l.rule.label:'',
      l.same.includes('value')?'value unchanged':'',direction?'':l.reason].filter(Boolean).join(', ');
  }
  function policyMatrix(ledgers,cells) {
    const rows=new Map();
    for(const {step,source,extra} of ledgers)for(const part of [...source,...extra])if(declared(part.state))for(const record of part.rows){
      const {link}=record,outside=!!link.outside_elements || extra.includes(part),rule=step.rules[link.rule],label=rule?.label || word(link.state);
      const section=outside?'Outside the measured source':step.scope && step.totals?'Measured source':'Listed links without source totals';
      const unit=outside?cells.get(link.from)?.kind || 'units':step.scope?.universe || 'listed units';
      const key=JSON.stringify([section,label,!!rule,unit,part.state]),row=rows.get(key) || {label,state:part.state,section,unit,steps:new Map(),rows:[]};
      rows.set(key,row);row.rows.push(record);
      const cell=row.steps.get(step) || {count:0,rows:[]};row.steps.set(step,cell);cell.count+=link.count;cell.rows.push(record);
    }
    const peaks=new Map();
    for(const row of rows.values())for(const [st,c] of row.steps){
      const k=JSON.stringify([st.id,row.section,row.unit]);peaks.set(k,Math.max(peaks.get(k)||0,c.count));
    }
    for(const row of rows.values())for(const [st,c] of row.steps)c.peak=peaks.get(JSON.stringify([st.id,row.section,row.unit]));
    return [...rows.values()].sort((a,b)=>a.label.localeCompare(b.label));
  }
  function ruleFlows(scene,cells=cellMap(scene)) {
    return scene.steps.map(step=>{
      const sets=new Map();for(const link of step.links)push(sets,link.rule,{step,link});
      const rules=step.rules.map((rule,index)=>{
        const rows=sets.get(index)||[],side=end=>{
          const groups=new Map();
          for(const row of rows) {
            const {link}=row,c=cells.get(link[end]),label=c?.kind || (c?'Element':end==='to' && END.has(link.state)?word(link.state):end==='from' && !END.has(link.state) && link.state!=='mapped'?word(link.state):'');
            if(!label)continue;
            const key=JSON.stringify([label,link.state]),g=groups.get(key)||{label,state:link.state,count:0,rows:[]};groups.set(key,g);g.count+=link.count;g.rows.push(row);
          }
          const gs=[...groups.values()];
          if(gs.length<=2)return gs;
          const rest=gs.slice(1);return [gs[0],{label:`${rest.length} more kinds`,rows:rest.flatMap(g=>g.rows),count:rest.reduce((n,g)=>n+g.count,0)}];
        };
        return {rule,rows,source:side('from'),target:side('to')};
      });
      return {step,fired:rules.filter(r=>r.rule.count).sort((a,b)=>b.rule.count-a.rule.count),idle:rules.filter(r=>!r.rule.count)};
    });
  }
  function comparisons(scene,cells=cellMap(scene)) {
    const groups=new Map();
    let pairs=0,changed=0;
    for(const step of scene.steps)for(const link of step.links) {
      const a=cells.get(link.from),b=cells.get(link.to);if(!a || !b || link.state!=='mapped')continue;
      pairs++;
      const observed=['text','kind'].filter(k=>a[k]!=null && b[k]!=null && (k!=='kind' || a.kind && b.kind) && a[k]!==b[k]);
      const prop=k=>k==='text'?'value':'class',fields=observed.filter(k=>!link.same?.includes(prop(k)));
      const names=observed.filter(k=>link.same?.includes(prop(k))).map(k=>k==='text'?'Spelling differs; value found unchanged':'Kind names differ; class found unchanged');
      const kept=Object.keys(SAME).filter(k=>link.same?.includes(k)).map(k=>k==='lexeme'?'spelling':k);
      const title=[fields.length && `Different ${fields.join(' and ')}`,...names].filter(Boolean).join('. ') || (kept.length?`Found unchanged in ${kept.join(', ')}`:'Not recorded as unchanged');
      if(fields.length)changed++;
      const key=JSON.stringify([step.id,title]),g=groups.get(key) || {step,title,fields,rows:[]};
      groups.set(key,g);g.rows.push({step,link,a,b});
    }
    return {groups:[...groups.values()].sort((a,b)=>Number(!!b.fields.length)-Number(!!a.fields.length)),pairs,changed};
  }
  // Panel centres are relative to the eye; the portrait chain runs down the page.
  const clamp=(v,lo,hi)=>Math.max(lo,Math.min(hi,v));
  function foldLayout(scene,W,H,pose,layer,step,plate,jointGap=78,coarse=false) {
    const phone=W<590||!!plate?.endBelow,D=Math.max(510,Math.min(1400,(phone?W:H)*1.75));
    const chain=scene.layers.filter(l=>l.place==='chain').sort((a,b)=>a.rank-b.rank);
    const axis=(along,across,z,length,width,r=0)=>phone?{x:across,y:along,z,w:width,h:length,r:r?-r:0,t:0}:{x:along,y:across,z,w:length,h:width,r,t:0};
    const span=phone?H:W,cross=phone?W:H;
    const unique=xs=>[...new Set(xs)].sort((a,b)=>a-b);
    const ranks=unique(scene.layers.map(l=>l.rank)),lanes=unique(scene.layers.map(l=>l.lane??0)),n=ranks.length;
    const slots=new Map(),tier=new Set(),row=cross/lanes.length;
    const gap=Math.min(phone?clamp((span-12-72*n)/Math.max(1,n-1),coarse?44:24,46):jointGap,phone&&coarse?Math.max(1,(span-12-16*n)/Math.max(1,n-1)):span/(2*n)),length=Math.max(1,Math.min(phone?142:250,(span-12-(n-1)*gap)/n)),pitch=length+gap;
    const width=Math.min(phone?cross*.89:250,phone&&length<90?row-4:row*(lanes.length===1?.75:.86));
    // In a short touch frame, give a wrapped header its second line without narrowing a joint.
    const weights=ranks.map(rank=>phone&&length<36&&scene.layers.some(l=>l.rank===rank&&advance(l.label||'',12)+16>width)?1.7:1);
    const unit=length*n/weights.reduce((a,b)=>a+b,0),lengths=weights.map(w=>w*unit),centers=[];let edge=-((n-1)*pitch+length)/2;
    for(const h of lengths){centers.push(edge+h/2);edge+=h+gap}
    for(const l of scene.layers){
      if(l.place!=='chain')tier.add(l);
      const i=ranks.indexOf(l.rank),along=centers[i];
      const across=(lanes.indexOf(l.lane??0)-(lanes.length-1)/2)*row;
      slots.set(l,axis(along,across,0,lengths[i],width));
    }
    if(pose!=='strip'){
      const fronts=pose==='spread'?[step.a,step.b].filter(Boolean):[layer],two=fronts.length===2;
      const gap=two?Math.min(phone?64:98,Math.max(phone&&coarse?46:0,span*.12)):0;
      const length=plate?(phone?plate.h:plate.w):two&&phone?Math.min(154,(span-gap-12)/2):span*(two?.35:phone?.64:.50),breadth=plate?(phone?plate.w:plate.h):Math.min(phone?cross*.9:cross*.78,520);
      fronts.forEach((l,i)=>slots.set(l,axis(two?(i-.5)*(length+gap):0,0,0,length,breadth)));
      for(const sign of [-1,1]){
        const front=fronts[sign<0?0:fronts.length-1],at=front.rank;
        const rest=chain.filter(l=>sign*(l.rank-at)>0).sort((a,b)=>sign*(a.rank-b.rank));
        const rim=plate?(phone&&sign<0?plate.nest:phone?0:plate.rim||0):0;
        let edge=(phone?slots.get(front).y:slots.get(front).x)+sign*(length/2+rim+6),z=0;
        // Unproject successive hinge positions to recover a rigid panel between them.
        for(const [i,l] of rest.entries()){
          const next=edge+sign*(span/2-sign*edge-5)/(1+.8*(rest.length-i-1)),nz=z-(phone?135:225);
          const a=edge*(1-z/D),b=next*(1-nz/D),angle=Math.atan2(sign*(z-nz),Math.abs(b-a))*180/Math.PI;
          slots.set(l,axis((a+b)/2,0,(z+nz)/2,Math.hypot(b-a,nz-z),breadth,angle));edge=next;z=nz;
        }
      }
      // Lay out the hinge in projected coordinates. Both edges recede from it.
      const rows=new Map();
      for(const l of scene.layers.filter(l=>!fronts.includes(l)&&!slots.get(l).r)){
        const ref=fronts.find(c=>c.rank===l.rank)||fronts[0],sign=Math.sign((l.lane||0)-(ref.lane||0))||1;
        const lane=Math.abs((l.lane||0)-(ref.lane||0))||1,key=[l.rank,sign].join('/');
        const row=Math.max(lane,1+(rows.get(key)||0));rows.set(key,row);
        const near=slots.get(chain.find(c=>c.rank===l.rank))||slots.get(ref);
        const rim=plate?(phone?plate.rim||0:sign<0?plate.nest:0):0;
        const width=Math.max(24,Math.min(breadth*.27,cross/2-breadth/2-rim-20)),len=Math.min(length,phone?near.h:near.w)*.65;
        const edge=breadth/2+rim+12+(row-1)*(width+12),z=Math.min(-24,near.z),far=z-width*.55;
        const a=edge*(1-z/D),b=(edge+width)*(1-far/D);
        const g=axis(phone?near.y:near.x,sign*(a+b)/2,(z+far)/2,len,Math.hypot(b-a,z-far));
        g.t=sign*(phone?1:-1)*Math.atan2(z-far,b-a)*180/Math.PI;slots.set(l,g);
      }
    }
    return {slots,tier,D,phone,chain};
  }
  // Below these frame sizes two readable pages, their spine and the controls do not fit.
  const flatFit=(w,h)=>w<300||h<(w<590?460:355);
  function tickBuckets(list,width,outcomes){
    const count=Math.min(list.length,Math.floor(width/2)),buckets=[];
    for(let i=0;i<count;i++){
      const start=Math.floor(i*list.length/count),end=Math.floor((i+1)*list.length/count);
      const tones=new Map();let neutral=0;
      for(let j=start;j<end;j++){
        const m=outcomes(list[j]);if(!m.size)neutral++;
        for(const [state,n] of m)tones.set(state,(tones.get(state)||0)+n);
      }
      buckets.push({start,end,tones,neutral});
    }
    return buckets;
  }
  function plateWindow(list,start,cap,id){
    const at=id?list.findIndex(c=>c.id===id):-1,limit=Math.min(cap,list.length);
    if(at>=0)start=clamp(start,at-limit+1,at);start=clamp(start,0,list.length-limit);
    return {start,limit,shown:list.slice(start,start+limit)};
  }
  // Follow each direction separately. Meeting a group does not identify a member.
  function counterparts(c,out,into,cells){const ids=new Set(),edges=new Set(),forward=new Set();
    if(c)for(const [map,end] of [[out,'to'],[into,'from']]){const visited=new Set([c.id]),q=[c.id];
      for(let i=0;i<q.length;i++)for(const l of map.get(q[i])||[]){edges.add(l);const id=l[end];if(!id||visited.has(id))continue;
        visited.add(id);ids.add(id);if(map===out)forward.add(id);if(!(cells.get(id).count>1))q.push(id)}}return {ids,edges,forward};
  }
  function travelAnchor(eye,point){return {x:eye.x-point.x,y:eye.y-point.y}}
  function foldBundles(links,port){
    const groups=new Map();
    for(const l of links){const a=l.from&&port(l.from),b=l.to&&port(l.to);if(!a&&!b)continue;
      const key=JSON.stringify([a,b,l.at,l.state]),v=groups.get(key)||{a,b,state:l.state,rule:l.rule,links:[],count:0};
      groups.set(key,v);v.links.push(l);v.count+=l.count;
    }
    return [...groups.values()];
  }
  function routePart(hash,id) {
    let route;try{route=decodeURIComponent(hash.slice(1))}catch{return null}
    const prefix=`${id}~explore`;
    return route===prefix?'':route.startsWith(prefix+'~')?route.slice(prefix.length+1):null;
  }
  function stepSelection(part,steps){
    if(!part.startsWith('step:'))return null;
    const id=part.slice(5),exact=steps.find(s=>s.id===id);
    if(exact)return {step:exact};
    const suffix=/:(?:(\d+)|outcome:([^:]*:[^:]+))$/.exec(id),step=suffix&&steps.find(s=>s.id===id.slice(0,suffix.index));
    if(!step)return null;
    if(suffix[2])return {step,outcome:suffix[2]};
    return step.rules[Number(suffix[1])]?{step,rule:Number(suffix[1])}:null;
  }
  if (typeof document === 'undefined') { if (typeof module !== 'undefined') module.exports = {symbols,tabNames,kindIcon,MARK,foldLayout,flatFit,plateWindow,tickBuckets,counterparts,travelAnchor,foldBundles,reviewGroups,pathBoard,briefs,cellMap,ledger,endMarks,stepShare,linkArrival,policyMatrix,ruleFlows,comparisons,routePart,stepSelection}; return; }
  // One stop per list, not three stops per metric. The native key owns both
  // the geometry and the wording; only the active row gets a description.
  function metricEvidence(root,key,signal){
    const signs=new Map([...key.querySelectorAll('svg')].map(mark=>[mark.dataset.rgxSign,
      {mark,label:mark.parentElement.querySelector('b').textContent}]));
    const entries=m=>[signs.get(m.basis),signs.get(m.scope),signs.get(m.checked_by)];
    const labels=items=>items.map(item=>item.label).join(', ');
    function button(m,first){
      const items=entries(m);
      return el('button',{type:'button',class:'rgx-evidence',tabindex:first?0:-1,
        'aria-label':`${titled(m.id)}: ${labels(items)}`},...items.map(item=>item.mark.cloneNode(true)));
    }
    const tip=el('div',{class:'rgx-metric-tip',id:`${root.id}~metric-tip`,role:'tooltip',popover:'manual',tabindex:-1});
    let current=null,pinned=false,watch;
    function hide(){
      if(!current)return;
      current.removeAttribute('aria-describedby');current=null;pinned=false;tip.remove();
      listen();
    }
    function close(){
      key.open=false;
      if(current)hide();else listen();
    }
    function place(){
      if(!current)return;
      if(!current.checkVisibility()||!tip.isConnected)return hide();
      const r=current.getBoundingClientRect(),width=document.documentElement.clientWidth;
      const pane=current.closest('.rgx-panel,.rgx-strip,.rgx-wide').getBoundingClientRect();
      if(r.bottom<Math.max(0,pane.top)||r.top>Math.min(innerHeight,pane.bottom)||r.right<0||r.left>width)return hide();
      // Keep the next row reachable by mouse. In narrow windows use the roomier side vertically.
      const beside=width-r.right>=tip.offsetWidth+8,above=r.top,below=innerHeight-r.bottom;
      tip.style.maxHeight=`${beside?innerHeight-16:Math.max(above,below)-8}px`;
      const left=beside?r.right:Math.max(8,Math.min(width-tip.offsetWidth-8,r.right-tip.offsetWidth));
      const top=beside?Math.max(8,Math.min(innerHeight-tip.offsetHeight-8,r.top)) : below>=above?r.bottom:r.top-tip.offsetHeight;
      tip.style.left=`${left}px`;tip.style.top=`${top}px`;
    }
    function show(b){
      if(current===b)return;
      hide();current=b;
      tip.replaceChildren(...[...b.querySelectorAll('svg')].map(mark=>signs.get(mark.dataset.rgxSign).mark.parentElement.cloneNode(true)));
      b.after(tip);b.setAttribute('aria-describedby',tip.id);tip.showPopover();place();listen();
    }
    function wire(region){
      const on=(type,fn)=>region.addEventListener(type,e=>{
        const b=e.target.closest('button.rgx-evidence');if(b)fn(b,e);
      },{signal});
      const group=b=>b.closest('.rgx-gauges,.rgx-strip,table');
      // Removing a popover can fire pointerover on a different row under a stationary pointer.
      on('pointermove',(b,e)=>{if(e.pointerType==='mouse'&&!pinned)show(b)});
      region.addEventListener('pointerout',e=>{
        if(!pinned&&current&&e.pointerType==='mouse'&&current!==document.activeElement&&!tip.contains(document.activeElement)&&
           !current.contains(e.relatedTarget)&&!tip.contains(e.relatedTarget))hide();
      },{signal});
      on('focusin',b=>{
        const old=group(b)?.querySelector('.rgx-evidence[tabindex="0"]');
        if(old)old.tabIndex=-1;
        b.tabIndex=0;
        const pane=b.closest('.rgx-panel,.rgx-strip');
        if(pane){
          const r=b.getBoundingClientRect(),box=pane.getBoundingClientRect();
          const top=Math.max(0,box.top),bottom=Math.min(innerHeight,box.bottom);
          pane.scrollBy({top:r.top<top?r.top-top:Math.max(0,r.bottom-bottom),
            left:r.left<box.left?r.left-box.left:Math.max(0,r.right-box.right)});
        }else b.scrollIntoView({block:'nearest',inline:'nearest'});
        show(b);
      });
      on('focusout',(b,e)=>{if(b===current&&!tip.contains(e.relatedTarget))hide()});
      on('click',b=>{if(b===current&&pinned)hide();else{show(b);pinned=true}});
      on('keydown',(b,e)=>{
        if(e.altKey||e.ctrlKey||e.metaKey||!['ArrowUp','ArrowDown','Home','End'].includes(e.key))return;
        const list=group(b);if(!list)return;
        const rows=[...list.querySelectorAll('button.rgx-evidence')].filter(n=>n.closest('.rgx-gauges,.rgx-strip,table')===list);
        const i=rows.indexOf(b);
        e.preventDefault();e.stopPropagation();
        rows[{Home:0,End:rows.length-1,ArrowUp:i-1,ArrowDown:i+1}[e.key]]?.focus({preventScroll:true});
      });
    }
    tip.addEventListener('focusout',e=>{
      if(e.relatedTarget!==current&&!tip.contains(e.relatedTarget))hide();
    },{signal});
    function escape(e){
      if(e.key!=='Escape'||(!current&&!key.open))return false;
      e.preventDefault();e.stopImmediatePropagation();
      if(current){
        if(tip.contains(document.activeElement))current.focus({preventScroll:true});
        hide();
      }else{close();key.querySelector('summary').focus({preventScroll:true})}
      return true;
    }
    function outside(e){
      if(key.open&&!key.contains(e.target)){key.open=false;listen()}
      if(current&&!current.contains(e.target)&&!tip.contains(e.target))hide();
    }
    function listen(){
      if(!current&&!key.open){watch?.abort();watch=null;return}
      if(watch)return;
      watch=new AbortController();
      const {signal}=watch,capture={capture:true,signal};
      // A full-screen reader may have registered first. Let the original Escape reach help.
      root.addEventListener('rg-full-escape',e=>e.preventDefault(),capture);
      window.addEventListener('keydown',escape,capture);
      window.addEventListener('pointerdown',outside,capture);
      window.addEventListener('focusin',outside,capture);
      window.addEventListener('scroll',place,capture);
      window.addEventListener('resize',place,{signal});
      window.addEventListener('beforeprint',hide,{signal});
    }
    key.addEventListener('toggle',listen,{signal});
    signal.addEventListener('abort',close,{once:true});
    // A standalone measurement page keeps its tables even with script.
    const tables=root.querySelector('[data-rgx-tables]');
    if(tables&&!root.querySelector('.rgs-reader')){
      wire(tables);
      signal.addEventListener('abort',()=>{
        for(const b of tables.querySelectorAll('button.rgx-evidence'))b.replaceWith(el('span',{class:'rgx-evidence'},...b.children));
      },{once:true});
      for(const table of tables.querySelectorAll('.rgx-metrics table')){
        table.querySelectorAll('span.rgx-evidence').forEach((row,i)=>{
          const name=row.closest('tr').querySelector('code').textContent;
          row.replaceWith(el('button',{type:'button',class:'rgx-evidence',tabindex:i?-1:0,
            'aria-label':`${titled(name)}: ${row.textContent}`},...row.children));
        });
      }
    }
    return {button,words:m=>labels(entries(m)),hide,close,escape,wire};
  }
  const mount = root => {
    if(!root?.matches('[data-regen-showcase]') || root.rgxExplorer)return;
    const block = root.querySelector('script[data-rgx-scene]'), entry = root.querySelector('[data-rgx-entry]');
    if (!block || !entry) return;
    let scene; try { scene = JSON.parse(block.textContent); } catch { return; }
    if (scene.format !== 'regen.coverage-scene/1' || !Array.isArray(scene.layers) || !Array.isArray(scene.steps)) return;
    const life=new AbortController(),observed=observer=>{life.signal.addEventListener('abort',()=>observer.disconnect(),{once:true});return observer};
    const template=root.querySelector('template[data-rgx-icons]')?.content;
    const glyphs = new Map([...(template?.querySelectorAll('svg[data-rgx-icon]') || [])].map(icon => [icon.dataset.rgxIcon, icon]));
    const metricKey=template?.querySelector('.rgx-metric-key')?.cloneNode(true);
    if(!metricKey&&(scene.measures.length||scene.steps.some(step=>step.measures.length)))return;
    const evidence=metricKey&&metricEvidence(root,metricKey,life.signal);
    // Carbon Design System, Copyright IBM Corp. 2016, 2023 (Apache-2.0).
    // Unchanged 32-unit bodies; src/explorer-icons.provenance.json identifies the sources.
    for(const [name,body] of Object.entries({
      'information':'<path d="M17 22 17 14 13 14 13 16 15 16 15 22 12 22 12 24 20 24 20 22 17 22z"/><path d="M16,8a1.5,1.5,0,1,0,1.5,1.5A1.5,1.5,0,0,0,16,8Z"/><path d="M16,30A14,14,0,1,1,30,16,14,14,0,0,1,16,30ZM16,4A12,12,0,1,0,28,16,12,12,0,0,0,16,4Z"/>',
      'flag':'<path d="M6,30H4V2H28l-5.8,9L28,20H6ZM6,18H24.33L19.8,11l4.53-7H6Z"/>',
      'cube':'<path d="M28.5039,8.1362l-12-7a1,1,0,0,0-1.0078,0l-12,7A1,1,0,0,0,3,9V23a1,1,0,0,0,.4961.8638l12,7a1,1,0,0,0,1.0078,0l12-7A1,1,0,0,0,29,23V9A1,1,0,0,0,28.5039,8.1362ZM16,3.1577,26.0156,9,16,14.8423,5.9844,9ZM5,10.7412l10,5.833V28.2588L5,22.4258ZM17,28.2588V16.5742l10-5.833V22.4258Z"/>',
      'table-of-contents':'<path d="M4 6H22V8H4z"/><path d="M4 12H22V14H4z"/><path d="M4 18H22V20H4z"/><path d="M4 24H22V26H4z"/><path d="M26 6H28V8H26z"/><path d="M26 12H28V14H26z"/><path d="M26 18H28V20H26z"/><path d="M26 24H28V26H26z"/>',
      'flow-data':'<path d="M20,23H11.86a4.17,4.17,0,0,0-.43-1L22,11.43A3.86,3.86,0,0,0,24,12a4,4,0,1,0-3.86-5H11.86a4,4,0,1,0,0,2h8.28a4.17,4.17,0,0,0,.43,1L10,20.57A3.86,3.86,0,0,0,8,20a4,4,0,1,0,3.86,5H20v3h8V20H20ZM8,10a2,2,0,1,1,2-2A2,2,0,0,1,8,10ZM24,6a2,2,0,1,1-2,2A2,2,0,0,1,24,6ZM8,26a2,2,0,1,1,2-2A2,2,0,0,1,8,26Zm14-4h4v4H22Z"/>',
      'settings-adjust':'<path d="M30,8h-4.1c-0.5-2.3-2.5-4-4.9-4s-4.4,1.7-4.9,4H2v2h14.1c0.5,2.3,2.5,4,4.9,4s4.4-1.7,4.9-4H30V8z M21,12c-1.7,0-3-1.3-3-3&#9;s1.3-3,3-3s3,1.3,3,3S22.7,12,21,12z"/><path d="M2,24h4.1c0.5,2.3,2.5,4,4.9,4s4.4-1.7,4.9-4H30v-2H15.9c-0.5-2.3-2.5-4-4.9-4s-4.4,1.7-4.9,4H2V24z M11,20c1.7,0,3,1.3,3,3&#9;s-1.3,3-3,3s-3-1.3-3-3S9.3,20,11,20z"/>',
      'text-line-spacing':'<path d="M17 6H30V8H17z"/><path d="M17 12H27V14H17z"/><path d="M17 18H30V20H17z"/><path d="M17 24H27V26H17z"/><path d="M11.59 13.41 8 9.83 8 9.83 4.41 13.42 3 12 8 7 13 12 11.59 13.41z"/><path d="M11.59 18.59 8 22.17 8 22.17 4.41 18.58 3 20 8 25 13 20 11.59 18.59z"/>',
      'reset':'<path d="M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z"/>',
      'pause':'<path d="M12,8V24H8V8h4m0-2H8A2,2,0,0,0,6,8V24a2,2,0,0,0,2,2h4a2,2,0,0,0,2-2V8a2,2,0,0,0-2-2Z"/><path d="M24,8V24H20V8h4m0-2H20a2,2,0,0,0-2,2V24a2,2,0,0,0,2,2h4a2,2,0,0,0,2-2V8a2,2,0,0,0-2-2Z"/>',
      'terminal':'<path d="M26,4H6A2,2,0,0,0,4,6V26a2,2,0,0,0,2,2H26a2,2,0,0,0,2-2V6A2,2,0,0,0,26,4Zm0,2v4H6V6ZM6,26V12H26V26Z" transform="translate(0 .01)"/><path d="M10.76 16.18 13.58 19.01 10.76 21.84 12.17 23.25 16.41 19.01 12.17 14.77 10.76 16.18z"/>',
      'download':'<path d="M26,24v4H6V24H4v4H4a2,2,0,0,0,2,2H26a2,2,0,0,0,2-2h0V24Z"/><path d="M26 14 24.59 12.59 17 20.17 17 2 15 2 15 20.17 7.41 12.59 6 14 16 24 26 14z"/>',
      'book':'<path d="M19 10H26V12H19z"/><path d="M19 15H26V17H19z"/><path d="M19 20H26V22H19z"/><path d="M6 10H13V12H6z"/><path d="M6 15H13V17H6z"/><path d="M6 20H13V22H6z"/><path d="M28,5H4A2.002,2.002,0,0,0,2,7V25a2.002,2.002,0,0,0,2,2H28a2.002,2.002,0,0,0,2-2V7A2.002,2.002,0,0,0,28,5ZM4,7H15V25H4ZM17,25V7H28V25Z"/>',
      'search':'<path d="M29,27.5859l-7.5521-7.5521a11.0177,11.0177,0,1,0-1.4141,1.4141L27.5859,29ZM4,13a9,9,0,1,1,9,9A9.01,9.01,0,0,1,4,13Z"/>',
      'play':'<path d="M7,28a1,1,0,0,1-1-1V5a1,1,0,0,1,1.4819-.8763l20,11a1,1,0,0,1,0,1.7525l-20,11A1.0005,1.0005,0,0,1,7,28ZM8,6.6909V25.3088L24.9248,16Z"/>',
      'arrow-left':'<path d="M14 26 15.41 24.59 7.83 17 28 17 28 15 7.83 15 15.41 7.41 14 6 4 16 14 26z"/>',
    })) {
      const mark=svg('svg',{class:'rgs-icon',viewBox:'0 0 32 32',width:16,height:16,fill:'currentColor','aria-hidden':'true'});
      mark.innerHTML=body;glyphs.set(name,mark);
    }
    for(const [name,d] of Object.entries(symbols))glyphs.set(name,svg('svg',{class:'rgs-icon',width:16,height:16,viewBox:'0 0 32 32','aria-hidden':true},svg('path',{d,fill:'none',stroke:'currentColor','stroke-width':2})));
    const icon = (name, tone) => { const found = glyphs.get(name); if (!found) return null; const copy = found.cloneNode(true); copy.dataset.figure=name;copy.removeAttribute('data-rgx-icon'); if (tone) copy.dataset.rgsOutcome = tone; return copy; };
    const placed = (name, x, y, tone) => { const found = glyphs.get(name); if (!found) return null; const copy = svg('svg', { class: 'rgx-glyph', x, y, width: 16, height: 16, viewBox: '0 0 32 32', 'aria-hidden': 'true', 'data-rgs-outcome': tone }); copy.innerHTML = found.innerHTML; return copy; };
    const toolIcon = (label, glyph, attrs={}) => {
      const strokes={unfold:'M8 7h8v10H8z M2 12h5m-2-3-3 3 3 3m12-3h5m-3-3 3 3-3 3',record:'M3 3h18v5H3z M3 12h18v9H3z',erase:'M3 14l10-10 8 8-9 9H9z M7 10l8 8',plus:'M5 12h14m-7-7v14',minus:'M5 12h14',fit:'M3 5v14m18-14v14M6 12h12m-9-3-3 3 3 3m6-6 3 3-3 3',close:'M6 6l12 12M18 6 6 18',more:'M4 12h3m3.5 0h3m3.5 0h3'};
      const mark=strokes[glyph]?svg('svg',{width:16,height:16,viewBox:'0 0 24 24','aria-hidden':true},svg('path',{d:strokes[glyph],fill:'none',stroke:'currentColor','stroke-width':2})):icon(glyph);
      if(mark)mark.dataset.figure=glyph;return el('button',{type:'button',title:label,'aria-label':label,...attrs},mark);
    };

    // The scene with lookups. Nothing here is derived knowledge about the run.
    const cells = new Map(), layerOf = new Map(), kids = new Map(), layers = new Map(scene.layers.map(layer => [layer.id, layer])), links = [], out = new Map(), into = new Map();
    for (const layer of scene.layers) for (const cell of layer.cells) { cells.set(cell.id, cell); layerOf.set(cell.id, layer); if (cell.within) push(kids, cell.within, cell); }
    for (const step of scene.steps) {
      step.own = step.links.map((link, slot) => ({ step, slot, rule: link.rule === undefined ? null : step.rules[link.rule], at: link.rule === undefined ? null : link.rule, from: link.from || null, to: link.to || null, state: link.state, count: link.count, reason: link.reason, same: link.same || [] }));
      for (const link of step.own) { links.push(link); if (link.from) push(out, link.from, link); if (link.to) push(into, link.to, link); }
      // The two layers a step's links run between: its measured source and its target, where it wrote one.
      step.a = layers.get(step.from[0]); step.b = step.to ? layers.get(step.to) : null;
      step.feeds = step.from.slice(1).filter(id => !step.own.some(link => link.from && layerOf.get(link.from).id === id)).map(id => layers.get(id));
    }
    const tracing=scene.tracing;
    const naming = cell => `${cell.label}${cell.kind ? `, ${cell.kind}` : ''}${cell.count > 1 ? `, group of ${number(cell.count)}` : ''}`;
    const name = link => link.rule ? link.rule.label : WORD[link.state].toLowerCase();
    const single=scene.steps.length===1?scene.steps[0]:null;
    // The only step is the top comparison. Only its chip applies a filter.
    const stepFilter=(id,chip=false)=>(!single||chip)&&id||'';
    const setStepFilter=(id,chip)=>{state.only=stepFilter(id,chip)};
    const state={rules:false,measures:false,highlight:'',only:'',selection:null,details:false,textMode:false};
    let dialog=null,shell,strip,stage,panel,live,full,reader,before=null,origin=null,chainView;
    const bars={}, camera={distance:0,homed:true};
    const lines = layer => [layer.total !== undefined ? `${number(layer.total)} ${unitName(layer.total,layer.unit || 'elements')}` : null, layer.bytes !== undefined ? `${short(layer.bytes,'byte')}` : null].filter(Boolean);
    // Hand off focus before removing its owner; a nonmodal figure must not reclaim outside focus.
    function leave(region, opener) {
      if(!region?.contains(document.activeElement))return;
      const target=opener?.checkVisibility()?opener:
        [stage,shell.querySelector('.rgx-clusters'),shell.querySelector('.fc-listing')].find(n=>n?.checkVisibility());
      target?.focus({preventScroll:true});
    }

    function renderMeasures(){
      evidence?.hide();
      const cards = state.measures ? scene.steps.filter(step => step.measures.length && (!state.only || step.id === state.only)).map(step => { const chosen = step.measures.filter(measure => measure.headline); return { step, list: (chosen.length ? chosen : step.measures).slice(0, 3) }; }) : [];
      leave(strip,bars.tools.querySelector('[data-rgx-toggle=measures]'));
      strip.hidden=!state.measures;
      strip.replaceChildren(...cards.map(({step,list},index)=>el('div',{class:'rgx-card','data-rgs-outcome':step.outcome},
        el('button',{type:'button',class:'rgx-verb','data-rgx-step':step.id},icon(step.outcome,step.outcome),step.label),
        ...list.map((m,i)=>el('div',{class:'rgx-fact'},el('span',{},titled(m.id)),
          el('span',{},m.form==='share'?`${number(m.value)}/${number(m.of)}`:figure(m)),evidence.button(m,!index&&!i))))));
      if(state.measures && scene.measures.length)strip.append(el('details',{},el('summary',{},'Set measures'),gauges(scene.measures)));
      if(state.measures&&!strip.childElementCount)strip.append('No metrics for this step.');
    }
    function stepFilters() {
      leave(bars.steps);
      bars.steps.replaceChildren(el('button',{type:'button','data-rgx-filter':'','aria-pressed':String(!state.only),title:'Show every step'},'All'));
      for(const step of scene.steps) {
        const share=stepShare(step);
        const label=[step.label,step.title,OUTCOME[step.outcome],share && `${number(share.value)} of ${number(share.of)} ${unitName(share.of,share.unit)}`,TURN[step.reversible]].filter(Boolean).join(', ');
        bars.steps.append(el('button',{type:'button',class:'rgx-badge','data-rgx-filter':step.id,'data-rgs-outcome':step.outcome,'aria-pressed':String(state.only===step.id),'aria-label':label,title:label},
          icon(step.outcome,step.outcome),el('span',{},step.label),share && el('small',{},`${number(share.value)}/${number(share.of)}`),step.reversible && icon(step.reversible)));
      }
    }
    const path = (starts, lit) => { for (const [edges, end] of [[out, 'to'], [into, 'from']]) { const queue = [...starts], done = new Set(starts);
      while (queue.length) { const id = queue.shift(); lit.cells.add(id); for (const link of edges.get(id) || []) { lit.links.add(link); lit.steps.add(link.step); const next = link[end]; if (next && !done.has(next)) { done.add(next); queue.push(next); } } } } };
    const within = cell => { const all = [cell.id]; for (const kid of kids.get(cell.id) || []) all.push(...within(kid)); return all; };
    const trace = () => { const lit = { cells: new Set(), links: new Set(), steps: new Set() }, chosen = state.selection;
      const add = link => { lit.links.add(link); lit.steps.add(link.step); if (link.from) lit.cells.add(link.from); if (link.to) lit.cells.add(link.to); };
      // A closed container is traced with what it holds.
      if (chosen?.cell) path(within(chosen.cell), lit);
      else if (chosen?.step) { for (const link of chosen.step.own) if (chosen.rule === undefined || link.at === chosen.rule) add(link); lit.steps.add(chosen.step); const site = chosen.rule === undefined ? null : chosen.step.rules[chosen.rule].site; if (site) lit.cells.add(site); }
      else if (state.highlight) { for (const link of links) if(link.state===state.highlight)add(link); }
      else return null;
      return lit; };
    const told = lit => { const items = [], noted = new Set(), rank = cell => { const layer = layerOf.get(cell.id); return [layer.rank, layer.lane, layer.cells.indexOf(cell)]; };
      const on = [...lit.cells].map(id => cells.get(id)).sort((a, b) => { const x = rank(a), y = rank(b); return x[0] - y[0] || x[1] - y[1] || x[2] - y[2]; });
      for (const cell of on) { const layer = layerOf.get(cell.id), arrived = (into.get(cell.id) || []).filter(link => lit.links.has(link));
        const how = arrived.map(link => link.from ? `carried by ${name(link)} (${link.step.label})${link.same.length ? `, unchanged: ${link.same.join(', ')}` : ''}` : `${WORD[link.state].toLowerCase()} at ${link.step.label}${link.reason ? `: ${link.reason}` : ''}`).join('; ') || (into.has(cell.id) ? '' : 'starts here');
        items.push({ cell, text: `${layer.label}: ${cell.label}${cell.kind ? ` (${cell.kind})` : ''}${cell.count > 1 ? `, group of ${number(cell.count)}` : ''}${how ? `, ${how}` : ''}` });
        for (const link of (out.get(cell.id) || []).filter(link => lit.links.has(link) && !link.to)) items.push({ end: link, text: `Ends at ${link.step.label}, ${WORD[link.state].toLowerCase()}${link.rule ? ` by ${link.rule.label}` : ''}${link.count > 1 ? `, ${number(link.count)}` : ''}${link.reason ? `, ${link.reason}` : ''}` });
        // An element a step does not measure is outside it: neither carried nor lost. That is said once for each step.
        for (const step of scene.steps) if (step.a === layer && step.scope?.outside && !out.has(cell.id) && !kids.has(cell.id) && !noted.has(step.id) && noted.add(step.id))
          items.push({ note: true, text: `Outside what ${step.label} measures (${step.scope.universe}): neither carried nor lost.${step.scope.reason ? ` ${step.scope.reason}` : ''}` }); }
      return items; };
    const gauges = measures => el('dl', { class: 'rgx-gauges' }, ...measures.flatMap((measure,i) => { const share = measure.form === 'share' && measure.of ? measure.value / measure.of : null;
      return [el('dt', {}, titled(measure.id), el('code', {}, measure.id)), el('dd', {}, el('div', { class: 'rgx-value' },
        el('span', {}, figure(measure), share !== null ? el('span', { class: 'rgx-meter', 'aria-hidden': 'true' }, el('span', { style: `width:${Math.round(share * 100)}%` })) : null),
        evidence.button(measure,!i)),
        measure.reason ? el('span', { class: 'rgx-why' }, measure.reason) : null,
        measure.parts?.length ? el('details', {}, el('summary', {}, `${measure.parts.length} parts`), el('ul', {}, ...measure.parts.map(part => el('li', {}, `${part.key}: ${[part.value !== undefined ? `${number(part.value)}${part.of !== undefined ? ` of ${number(part.of)}` : ''}` : '', part.word ? part.word.replace(/_/g, ' ') : ''].filter(Boolean).join(', ')}`)))) : null)]; }));
    const tell = () => { const chosen = state.selection, lit = trace(), body = [];
      const heading = (text, sub) => el('header', { class: 'rgx-told' }, el('h3', { tabindex: -1 }, text), sub ? el('p', {}, sub) : null);
      const list = items => el('ol', { class: 'rgx-path' }, ...items.map(item => el('li', { class: item.note ? 'rgx-note' : item.end ? 'rgx-ended' : null, 'data-rgs-outcome': item.end?.state === 'refused' ? 'refused' : null }, item.cell ? el('button', { type: 'button', 'data-rgx-go': item.cell.id, 'aria-current': chosen?.cell === item.cell ? 'true' : null }, item.text) : item.text)));
      const actions = text => el('p', { class: 'rgx-actions' }, text ? el('button', { type: 'button', 'data-rgx-copy': text }, 'Copy path') : null, el('button', { type: 'button', 'data-rgx-clear': true }, 'Clear'));
      if (chosen?.cell) { const cell = chosen.cell, items = told(lit);
        body.push(heading(cell.label, [layerOf.get(cell.id).label, cell.kind, cell.address, cell.count > 1 ? `group of ${number(cell.count)}: the trace names these together, so the path is the group's` : ''].filter(Boolean).join(', ')));
        if (cell.text) body.push(el('p', { class: 'rgx-text' }, el('code', {}, cell.text)));
        const go=el('button',{type:'button'},'Trace this element');go.addEventListener('click',()=>review.traceCell(cell.id));body.push(go);
        body.push(list(items), actions(items.map((item, index) => `${index + 1}. ${item.text}`).join('\n'))); }
      else if (chosen?.step) { const step = chosen.step, rule = chosen.rule === undefined ? null : step.rules[chosen.rule], carried = step.own.filter(link => !rule || link.rule === rule);
        const ends = link => [link.from ? cells.get(link.from).label : `${WORD[link.state].toLowerCase()} here`, link.to ? cells.get(link.to).label : `ends: ${WORD[link.state].toLowerCase()}`].join(' → ');
        const about = rule => [`${rule.basis === 'run' ? 'Run rule' : 'Adapter rule'}: ${EFFECT[rule.effect]}`, rule.when, rule.code, rule.general ? `instance of ${rule.general}` : ''].filter(Boolean).join(', ');
        body.push(heading(rule ? rule.label : step.title===step.label?step.label:`${step.label}: ${step.title}`, rule ? `${step.label}, ${about(rule)}, ${rule.count ? `applied to ${number(rule.count)}` : 'unused this run'}` : `${OUTCOME[step.outcome]}${step.reversible ? `, ${TURN[step.reversible]}` : ''}${step.summary ? `. ${step.summary}` : ''}`));
        if (!rule && step.scope) body.push(el('p', {}, `Measured over ${number(step.scope.measured)} ${unitName(step.scope.measured,step.scope.universe)}${step.scope.outside ? `; ${short(step.scope.outside,'element')} of ${step.a.label} are outside it. ${step.scope.reason}` : '.'}${step.totals ? ` ${number(step.totals.carried)} carried, ${number(step.totals.ended)} ended, ${number(step.totals.started)} begun here; ${short(step.totals.links,'link')} in all.` : ''}`));
        if (!rule && step.measures.length) body.push(el('h4', {}, 'Metrics'), gauges(step.measures));
        if (!rule && step.rules.length) body.push(el('h4', {}, step.adapter ? `Rules of ${step.adapter}` : 'Rules'), el('ul', { class: 'rgx-rules' }, ...step.rules.map((rule, index) => el('li', { 'data-rgs-outcome': rule.effect === 'refused' ? 'refused' : null, 'data-rgx-idle': rule.count ? null : true },
          el('button', { type: 'button', 'data-rgx-rule': `${step.id}|${index}` }, el('span', {}, rule.label), el('span', { class: 'rgx-times' }, `${EFFECT[rule.effect]}, ${rule.count ? `×${number(rule.count)}` : 'unused this run'}`))))));
        if (rule) { const items = tracing ? carried.map(link => ({ text: `${ends(link)}${link.count > 1 ? `, ${number(link.count)}` : ''}`, cell: link.from ? cells.get(link.from) : link.to ? cells.get(link.to) : null })) : [];
          if (rule.site) body.push(el('p', {}, 'Written at ', el('button', { type: 'button', 'data-rgx-go': rule.site }, `${layerOf.get(rule.site).label}: ${cells.get(rule.site).label}`)));
          if (items.length) body.push(el('h4', {}, `What it carried here (${number(items.length)} listed)`), list(items));
          body.push(actions(items.length ? [`${rule.label} (${step.label})`, ...items.map((item, index) => `${index + 1}. ${item.text}`)].join('\n') : '')); }
        else body.push(actions('')); }
      else { const chain = scene.layers.filter(layer => layer.place === 'chain').sort((a, b) => a.rank - b.rank);
        body.push(heading(scene.title, scene.summary || chain.map(layer => layer.label).join(' → ')),
          el('p', {}, tracing ? 'Element trace follows listed links between files. Step coverage counts the units each step measured, carried or left out.' : 'This producer supplied counts per rule, not element links; single elements cannot be followed. Select a transformation to read its metrics and rules.'),
          el('ul', { class: 'rgx-steps' }, ...scene.steps.map(step => el('li', { 'data-rgs-outcome': step.outcome }, el('button', { type: 'button', 'data-rgx-step': step.id }, icon(step.outcome, step.outcome), el('span', {}, el('strong', {}, step.label), step.title === step.label ? '' : ` ${step.title}`),
            el('span', { class: 'rgx-times' }, [OUTCOME[step.outcome], step.headline ? `${number(step.headline.value)} of ${number(step.headline.of)} ${unitName(step.headline.of,step.headline.unit)}` : step.totals && step.scope ? `${number(step.totals.carried)} of ${number(step.scope.measured)} ${unitName(step.scope.measured,step.scope.universe)} carried` : '', step.reversible ? TURN[step.reversible].toLowerCase() : ''].filter(Boolean).join(', ')))))));
        if (scene.measures.length) body.push(el('h4', {}, 'The set of transformations'), gauges(scene.measures));
        if ([...cells.values()].some(cell => cell.count > 1)) body.push(el('p', { class: 'rgx-note' }, 'Where a row says ×n, the trace names n elements or units together. The explorer traces that group and does not single out its members.'));
      }
      panel.replaceChildren(...body);
      panel.hidden = !state.details;
      live.textContent = chosen?.cell ? `Tracing ${naming(chosen.cell)}: ${lit.cells.size} rows on the selected path.` : chosen?.step ? `${chosen.rule === undefined ? chosen.step.label : chosen.step.rules[chosen.rule].label}: ${lit.links.size} links selected.` : ''; };


    const ownsAddress=root.dataset.rgxAddress!=='host';
    let lastPart=null;
    const notify=(type,part)=>root.dispatchEvent(new CustomEvent(`rgx-${type}`,{bubbles:true,detail:{part}}));
    function publish(replay=false){
      if(!before)return;
      const part=review.part();
      if(ownsAddress&&(part!==lastPart||replay&&routePart(location.hash,root.id)!==part))history.replaceState(history.state,'',`#${encodeURIComponent(root.id)}~explore${part?'~'+encodeURIComponent(part):''}`);
      if(part===lastPart)return;
      const opening=lastPart===null;lastPart=part;
      if(opening)notify('open',part);
      if(before && lastPart===part)notify('change',part);
    }
    // A single action can change both the selected record and its question.
    function changed(){queueMicrotask(publish)}
    function select(selection){state.selection=selection;review.selection();if(review.spatial())chainView.sync();changed()}
    let review;
    function reviewControls() {
      const history = [], initial = key => ({key, term:'', selected:'', group:null, page:0});
      let position = initial('space'), groups = [], text = false, pending = 0;
      const action = (label, fn, attrs={}) => { const node=el('button',{type:'button',title:label,...attrs},label); node.addEventListener('click',fn); return node; };
      const tool=(label,glyph,fn,attrs={})=>{const b=toolIcon(label,glyph,attrs);b.addEventListener('click',fn);return b;};
      const allAccounts=ledger(scene),allFlows=ruleFlows(scene,cells),allComparisons=comparisons(scene,cells);
      let accounts,matrix,flows,comp,steps,answers;
      function filter() {
        steps=scene.steps.filter(st=>!state.only || st.id===state.only);
        accounts=allAccounts.filter(row=>steps.includes(row.step));matrix=policyMatrix(accounts,cells);
        flows=allFlows.filter(row=>steps.includes(row.step));
        const groups=allComparisons.groups.filter(g=>steps.includes(g.step));
        comp={groups,pairs:groups.reduce((n,g)=>n+g.rows.length,0),changed:groups.reduce((n,g)=>n+(g.fields.length?g.rows.length:0),0)};
        answers=briefs({steps},matrix,comp,flows);
      }
      filter();
      const traceCell=(id,focus=true)=>visit({...initial('trace'),selected:id},false,focus);
      const roomy=()=>!!shell.closest('[data-rg-full],[data-rgx-room]');
      const up=tool('Up','up',back), location=el('nav',{class:'rgx-location','aria-label':'Path'}), alt=tool('Text view','listing',()=>{state.textMode=!text;draw();});
      const ask=tool('Details','record',()=>{state.details=!state.details;selection();if(!spatial())draw();},{'data-rgx-details':true});
      const search=el('input',{type:'search','aria-label':'Find an element',placeholder:'Find…',hidden:!tracing});
      const find=tool('Find an element','find',()=>{const on=!navigation.hasAttribute('data-rgx-finding');finding(on);if(on){packOverview();if(search.hasAttribute('data-rgx-folded'))disclose(true);search.focus({preventScroll:true})}},{class:'rgx-find','aria-expanded':'false',hidden:!tracing});
      const tabs=el('div',{role:'tablist','aria-label':'Chain views'});
      for(const [key,[label,glyph]] of Object.entries(tabNames)) if(tracing || key!=='trace') {
        const b=action('',()=>question(key),{role:'tab',id:`${root.id}~tab-${key}`,'aria-label':label,'aria-controls':`${root.id}~${key==='space'?'overview':'answer'}`,'data-rgx-tab':key});
        b.append(icon(glyph),el('span',{},label),el('small'));tabs.append(b);
      }
      tabs.addEventListener('keydown',e=>{
        const buttons=[...tabs.children],i=buttons.indexOf(e.target),n=buttons.length;
        const next={ArrowRight:(i+1)%n,ArrowLeft:(i+n-1)%n,Home:0,End:n-1}[e.key];
        if(next!=null){e.preventDefault();question(buttons[next].dataset.rgxTab);buttons[next].focus({preventScroll:true});}
      });
      const page=el('section',{class:'rgx-answer',role:'tabpanel',id:`${root.id}~answer`}), groupsBox=el('div',{class:'rgx-clusters',tabindex:-1});
      const detail=panel;detail.classList.add('rgx-detail');
      window.RegenContainScroll(detail,life.signal); window.RegenContainScroll(groupsBox,life.signal);
      const legend=el('div',{class:'rgx-key',role:'group','aria-label':'Highlight an outcome'}), tools=el('div',{class:'rgx-answer-tools'},alt);
      const navigation=shell.querySelector('.rgx-bar');navigation.classList.add('rgx-review-nav');
      const actions=el('div',{class:'rgx-view-tools',id:`${root.id}~tools`},find,search,bars.tools,tools,ask);
      const more=tool('More tools','more',()=>disclose(!shell.hasAttribute('data-rgx-more')),{'class':'rgx-more','aria-expanded':'false','aria-controls':`${actions.id} ${root.id}~selection ${root.id}~filters`});
      function finding(on){
        if(!on)leave(search,find.checkVisibility()?find:more);
        navigation.toggleAttribute('data-rgx-finding',on);find.setAttribute('aria-expanded',String(on));
      }
      function disclose(on){
        if(on&&!shell.hasAttribute('data-rgx-more'))shell.style.setProperty('--rgx-bar-height',`${navigation.offsetHeight}px`);
        if(!on){
          leave(actions.contains(document.activeElement)?document.activeElement.closest('[data-rgx-folded]'):null,more);
          if(shell.hasAttribute('data-rgx-short')){leave(footer,more);leave(card,more)}
        }
        shell.toggleAttribute('data-rgx-more',on);more.setAttribute('aria-expanded',String(on));
      }
      const chips=el('div',{class:'rgx-active'});
      function activeChips(){
        leave(chips);
        chips.replaceChildren();
        const chip=(label,glyph,fn)=>{const b=tool(label,glyph,fn,{'aria-pressed':'true'});chips.append(b)};
        if(state.only)chip(`Show all steps: ${steps[0]?.label}`,'step-filter',()=>bars.steps.querySelector('[data-rgx-filter=""]').click());
        if(state.highlight)chip(`Clear highlight: ${word(state.highlight)}`,'clear-tone',()=>{state.highlight='';highlight();live.textContent='Highlight cleared.'});
        if(state.selection)chip(`Clear selection: ${state.selection.cell?.label||state.selection.title||state.selection.step?.label}`,'erase',()=>{select(null);if(position.selected){position.selected='';update()}});
      }
      navigation.prepend(tabs,chips,more,actions);
      // The hint has its own line. Hover must not refit the board under the pointer.
      const tip=el('span',{class:'rgx-tip','aria-hidden':true});
      function caption(b){if(!b?.captionParts){tip.textContent=b?.title||'';return}
        const [first,...parts]=b.captionParts;tip.textContent=first;
        for(const [i,part] of parts.entries()){const next=document.createTextNode(`, ${part}`);tip.append(next);if(tip.scrollWidth<=tip.clientWidth)continue;
          next.remove();if(i===0&&b.compactBand){const {step,counts,unit}=b.compactBand;tip.append(`, ${step}: `,...[...counts].flatMap(([s,n])=>[icon(MARK[s]),` ${number(n)} `]),unit)}break}}
      function hideTip(){
        tip.removeAttribute('data-hint');
        if(!spatial())tip.textContent=position.key==='find'?'Search names, addresses, text or IDs.':'Scroll within this view. Select a mark for details.';
        else caption(document.activeElement===stage&&stage.querySelector('[data-cursor]')||tabs.querySelector('[aria-selected=true]'));
      }
      function showTip(event){
        const b=event.target.closest('.rgx-bar button[title],.rgx-selection button[title],.fc-travel,.fc-facing,.fc-more-peers,.rgx-listing,.fc-cover,.fc-joint,.fc-tile');
        const destination=b?.matches('.fc-travel,.fc-facing,.fc-more-peers');
        if(destination)tip.style.top=shell.querySelector('.rgx-overview-answer').offsetTop+'px';
        tip.toggleAttribute('data-hint',!!destination);if(b)caption(b);else hideTip();
      }
      shell.addEventListener('focusin',showTip);shell.addEventListener('pointerover',showTip);
      shell.addEventListener('focusout',hideTip);shell.addEventListener('pointerleave',hideTip);
      const path=el('div',{class:'rgx-crumbs'},up,location),card=el('div',{class:'rgx-selection',id:`${root.id}~selection`,hidden:true}), spatial=()=>position.key==='space';
      // Measure the actual labels and host controls; the camera tools fold last.
      function packOverview(){
        if(!dialog.open)return;
        const short=shell.getBoundingClientRect().height<=450,open=shell.hasAttribute('data-rgx-more');
        const low=spatial()?[ask,find,...bars.tools.children,search]:[ask,find,alt,search,...tools.querySelectorAll('.rgx-board-camera button')];
        navigation.setAttribute('data-rgx-measure','');
        if(short&&!open){leave(footer,more);leave(card,more)}
        if(!short)leave(chips);
        shell.toggleAttribute('data-rgx-short',short);
        const css=getComputedStyle(navigation),gap=parseFloat(css.columnGap);
        const width=node=>node.offsetWidth ? node.offsetWidth+gap : 0;
        const candidates=low.filter(node=>width(node));
        let used=width(tabs)+[...chips.children].reduce((sum,b)=>sum+width(b),0)+width(full.button)+width(navigation.querySelector('[data-rgx-close]'))+
          candidates.reduce((sum,node)=>sum+width(node),0)-gap;
        const room=navigation.clientWidth-parseFloat(css.paddingLeft)-parseFloat(css.paddingRight);
        const fold=short || used>room;
        if(fold)used+=width(more);
        for(const node of candidates){
          const away=used>room;if(away&&!open)leave(node,more);
          node.toggleAttribute('data-rgx-folded',away);if(away)used-=width(node);
        }
        if(!fold)leave(more);
        navigation.toggleAttribute('data-rgx-overflow',fold);
        navigation.removeAttribute('data-rgx-measure');
      }
      observed(new ResizeObserver(packOverview)).observe(tabs.firstElementChild);
      observed(new MutationObserver(packOverview)).observe(bars.tools,{subtree:true,attributes:true,attributeFilter:['hidden']});
      observed(new MutationObserver(packOverview)).observe(navigation,{attributes:true,attributeFilter:['data-rgx-finding']});
      const information=el('p',{class:'rgx-listing-note',hidden:true});
      const briefNote=scene.listing && scene.listing.mode!=='complete'?`${number(scene.listing.elements_listed)} of ${short(scene.listing.elements_total,'element')} ${scene.listing.elements_total===1?'is':'are'} shown one by one; the rest are counted in groups.`:'';
      function keyStrip(states) {
        leave(legend);
        legend.replaceChildren(...[...new Set(states)].map(k=>{
          const why=({mapped:'Carried to a result',different:'Recorded text or kind differs',unknown:'The link has no established outcome',remainder:'Not established by the measured and listed counts',outside:'Outside what the step measures',excluded:'Recorded as excluded, not carried',omitted:'Left out of the result',refused:'The transformation refused the input',failed:'The recorded check or link failed',held:'The recorded step check held',unchecked:'No step check was recorded',consumed:'Used by the step without a target element',not_written:'Not written to the target',generated:'Begins at this step',template:'Begins in the template',normalized:'Written anew by the target format'})[k] || word(k);
          return action(word(k),()=>{state.highlight=state.highlight===k?'':k;highlight();live.textContent=state.highlight?`Highlighting ${word(k)}.`:'Highlight cleared.';},{'data-rgx-tone':k,'aria-label':word(k),title:why});
        }));
        for(const b of legend.children)b.replaceChildren(icon(MARK[b.dataset.rgxTone] || 'unchecked'),el('span',{},word(b.dataset.rgxTone)));
        if(briefNote && position.key!=='find')legend.append(tool('About this listing','information',()=>{information.hidden=!information.hidden;information.textContent=briefNote;},{class:'rgx-listing',title:briefNote}));
        legend.hidden=!legend.childElementCount;fitFilters();
        highlight();
      }
      function highlight() {
        for(const b of legend.querySelectorAll('button[data-rgx-tone]'))b.setAttribute('aria-pressed',String(b.dataset.rgxTone===state.highlight));
        for(const n of shell.querySelectorAll('.rgx-board .rgx-mark,.rgx-board [data-rgx-tone],.rgx-board-list [data-rgx-mark],.rgx-stage [data-rgx-state]')) {
          const id=n.dataset.rgxEndpoint,incident=id?[...(into.get(id)||[]),...(out.get(id)||[])]:[];
          const match=(n.dataset.rgxTone || n.dataset.tone || n.dataset.rgxState)===state.highlight || incident.some(l=>l.state===state.highlight);
          n.toggleAttribute('data-rgx-dim',Boolean(state.highlight && !match));
          if(n.closest('.rgx-board-list')){n.toggleAttribute('data-highlighted',Boolean(state.highlight&&match));if(state.highlight&&match)n.setAttribute('aria-description','Highlighted');else n.removeAttribute('aria-description')}
        }
        if(spatial())chainView.tint();activeChips();packOverview();
      }
      function inspect(title,...content) {select({title,content});}
      function leaveDetails(){
        if(!detail.contains(document.activeElement))return;
        if(state.details){detail.focus({preventScroll:true});return}
        const button=card.querySelector('[data-rgx-card-details]');
        leave(detail,ask.checkVisibility()?ask:button?.checkVisibility()?button:more);
      }
      function selection() {
        evidence?.hide();
        const s=state.selection,c=s?.cell,links=c?[...(into.get(c.id)||[]),...(out.get(c.id)||[])]:s?.link?[s.link]:[];
        const ends=c?(out.get(c.id)||[]).filter(l=>!l.to):[],states=new Set((ends.length?ends:links).map(l=>l.state)),rules=new Set(links.map(l=>l.rule)),tone=states.size===1?[...states][0]:'';
        const rule=s?.step?.rules[s.rule] || (rules.size===1?links[0].rule:null);
        const title=c?.label || s?.title || rule?.label || s?.step?.label;
        leave(card);
        card.hidden=!title;card.replaceChildren();
        if(title) {
          const onBoard=spatial()&&c&&!state.textMode;
          const text=onBoard?c.kind:[s?.brief,c?.address,!ends.length&&(tone?word(tone):states.size?short(states.size,'outcome'):''),!ends.length&&rule?.label!==title && rule?.label].filter(Boolean).join(', ');
          card.append(icon(c?kindIcon(c.kind,c.count):rule?'template':'information'),el('span',{},el('strong',{},title),text && `: ${text}`,...(onBoard?[]:[...new Set(ends.map(endLabel))].map(label=>el('span',{class:'fc-card-end'},label)))));
          if(tone)card.append(icon(MARK[tone]));
          const id=c?.id || s?.link?.from || s?.link?.to;
          if(id && tracing && position.selected!==id)card.append(tool('Trace this element','trace-action',()=>traceCell(id)));
          card.append(tool('Details','record',()=>ask.click(),{'data-rgx-card-details':true}),tool('Clear selection','erase',()=>{select(null);if(position.selected){position.selected='';update();}},{'data-rgx-card-clear':true}));
        }
        leaveDetails();
        if(!state.details){detail.hidden=true;}
        else {
          tell();
          if(c && position.key==='trace' && position.selected===c.id)cellDetails(c.id);
          if(s?.content)detail.replaceChildren(el('h3',{},title),...s.content.filter(Boolean).map(x=>typeof x==='string'?el('p',{},x):x));
          if(!detail.querySelector('[data-rgx-close-details]'))detail.prepend(tool('Close details','close',()=>ask.click(),{'data-rgx-close-details':true}));
        }
        for(const n of shell.querySelectorAll('[data-rgx-rule-key]'))n.toggleAttribute('data-rgx-current',n.dataset.rgxRuleKey===`${s?.step?.id}|${s?.rule}`);
        ask.setAttribute('aria-pressed',String(state.details));activeChips();packOverview();
      }
      const focusNote=el('output',{class:'rgx-focus-note',hidden:true});
      const pageBody=el('div',{class:'rgx-answer-body'},groupsBox,detail);
      const footer=el('div',{class:'rgx-footer',id:`${root.id}~filters`},bars.steps,legend);
      page.append(pageBody);navigation.after(tip,path,page);shell.append(card,footer,information);
      function fitFilters(){
        for(const row of [bars.steps,legend]){
          if(!row.clientWidth)continue;
          row.removeAttribute('data-compact');
          if(row.scrollWidth>row.clientWidth)row.setAttribute('data-compact','');
        }
      }
      observed(new ResizeObserver(fitFilters)).observe(footer);
      function update(focus=false) {
        cancelAnimationFrame(pending);search.value=position.term;
        finding(position.key==='find');
        const active=position.key==='find'||position.rows||position.offered?'trace':position.key;
        for(const b of tabs.children){
          const key=b.dataset.rgxTab,on=key===active,brief=answers[key] || '';
          const hint=key==='trace'?'Follow listed links between files':key==='account'?'Counts by measured unit':'';
          b.title=[viewName(key),hint,brief].filter(Boolean).join(': ');
          // A fraction of checks that held is not a coverage fraction.
          b.lastElementChild.textContent=key==='account'?'':brief.match(/^[\d,]+(?: of [\d,]+)?/)?.[0].replace(' of ','/') || '';
          b.setAttribute('aria-selected',String(on));b.tabIndex=on?0:-1;
        }
        hideTip();
        page.setAttribute('aria-labelledby',`${root.id}~tab-${active}`);
        const space=spatial(),tab=tabs.querySelector('[aria-selected=true]'),main=shell.querySelector('.rgx-main');
        leave(space?page:main,tab);leave(space?tools:bars.tools,tab);
        if(!history.length)leave(path,tab);else leave(location);
        leaveDetails();
        shell.toggleAttribute('data-rgx-review',!space);page.hidden=space;tools.hidden=space;bars.tools.hidden=!space;
        path.hidden=!history.length;location.replaceChildren();const owner=space?main:pageBody;if(detail.parentElement!==owner)owner.append(detail);
        groups=position.key==='find' || position.key==='trace' && position.selected?reviewGroups(scene,position.key,position,cells):[];
        selection();
        changed();
        if(space){renderMeasures();keyStrip(steps.flatMap(t=>t.own.map(l=>l.state)));chainView.sync();return;}
        chainView.suspend();
        draw(focus);
      }
      function question(key){disclose(false);history.length=0;position=initial(key);if(key==='trace' && state.selection?.cell)position.selected=state.selection.cell.id;zoomBoard=1;boardScroll.scrollTo(0,0);update();}
      function visit(next,replace=false,focus=true) {
        const inDetails=detail.contains(document.activeElement),link=inDetails&&document.activeElement.dataset.rgxPathCell;
        if(!replace)history.push({...position});position=next;if(next.selected)select({cell:cells.get(next.selected)});zoomBoard=1;update(focus&&!inDetails);
        if(inDetails&&state.details)(link&&detail.querySelector(`[data-rgx-path-cell="${CSS.escape(link)}"]`)||detail).focus({preventScroll:true});
      }
      function back() { if(!history.length)return false;position=history.pop();select(position.selected?{cell:cells.get(position.selected)}:null);update(true);return true; }
      function endpoint(id) {
        const c=cells.get(id); if(!c) return el('span',{class:'rgx-node'},'No listed element');
        const button=action(c.label,()=>{if(position.key==='find'&&history[0]?.key==='space'){select({cell:c});question('space');stage.focus({preventScroll:true})}else traceCell(id)},{class:'rgx-node','data-rgx-endpoint':id});
        button.prepend(icon(kindIcon(c.kind,c.count)));button.append(el('small',{},[layerOf.get(id).label,c.kind,c.address || c.id].filter(Boolean).join(', ')));return button;
      }
      let zoomBoard=1;
      const boardScroll=el('div',{class:'rgx-board-scroll',tabindex:0});
      let adjustBoard;
      // A path heading can replace the mark under a stationary pointer. It belongs to the same board.
      const boardInput=window.RegenViewInput(boardScroll,life.signal,n=>adjustBoard(n),groupsBox);
      // A board is a reading pane, even after a mark has taken focus. Keep
      // pinch, drag and Alt+wheel zoom without turning a wheel scroll into zoom.
      boardScroll.addEventListener('wheel',e=>{
        if(e.altKey&&boardInput.active()&&!e.ctrlKey&&!e.metaKey)return;
        readingWheel(e);
      },{passive:false,signal:life.signal});
      window.RegenContainScroll(shell,life.signal);
      function subBoard(subject,rows,offered) {if(!tracing)return;visit({...initial(position.key),subject,rows,offered});}
      function cellDetails(id) {
        const c=cells.get(id),rows=new Set(groups.flatMap(g=>g.rows.map(r=>r.link))),on=new Set([id]),pathLinks=new Set();
        for(const st of scene.steps)st.links.forEach((l,i)=>{if(!rows.has(l))return;pathLinks.add(st.own[i]);if(l.from)on.add(l.from);if(l.to)on.add(l.to);});
        const items=told({cells:on,links:pathLinks}),size=roomy()?16:8;
        function slice(at) {
          const paging=document.activeElement.dataset.rgxPathPage;
          if(detail.contains(document.activeElement))detail.focus({preventScroll:true});
          detail.replaceChildren(el('h3',{},c.label),el('p',{},[layerOf.get(id).label,c.kind,c.address || c.id].filter(Boolean).join(', ')),el('p',{},c.text || ''),
            el('ol',{class:'rgx-trace-steps',start:at+1},...items.slice(at,at+size).map(p=>{
              if(!p.cell)return el('li',{},p.text);const b=action(p.text,()=>traceCell(p.cell.id),{'data-rgx-path-cell':p.cell.id});b.prepend(icon(kindIcon(p.cell.kind,p.cell.count)));return el('li',{},b);
            })),
            ...[at?action('Previous path entries',()=>slice(at-size),{'data-rgx-path-page':'previous'}):null,at+size<items.length?action(`${number(items.length-at-size)} more path ${items.length-at-size===1?'entry':'entries'}`,()=>slice(at+size),{'data-rgx-path-page':'next'}):null].filter(Boolean));
          detail.prepend(tool('Close details','close',()=>ask.click(),{'data-rgx-close-details':true}));
          if(paging)detail.querySelector(`[data-rgx-path-page="${paging}"]`)?.focus({preventScroll:true});
        }
        slice(0);
      }
      function edgeDetails(e) {
        const {step,rule,rows}=e;
        select({local:true,step,rule:rule?step.rules.indexOf(rule):undefined,link:step.own[step.links.indexOf(rows[0].link)],title:rule?.label || word(e.state),content:[`${step.label}, ${word(e.state)} ×${number(e.count)}`,
          rule && [rule.basis,rule.when,rule.code,rule.general].filter(Boolean).join(', '),
          ...[...new Set(rows.map(r=>r.link.reason).filter(Boolean))],
          ...[...new Set(rows.filter(r=>r.link.same?.length).map(r=>`Found unchanged: ${r.link.same.join(', ')}.`))],
          rows.length>1 && action(`Show ${short(rows.length,'listed link')}`,()=>visit({...initial(position.key),subject:rule?.label || word(e.state),rows,individual:true})),
          ...rows.slice(0,1).flatMap(r=>[r.link.from,r.link.to].filter(Boolean).map(endpoint))]});
      }
      // The drawing and its text alternative share one sequence of labelled
      // marks. Layout coordinates never enter the record or its counts.
      function surface(answer,focus,vertical=groupsBox.clientWidth<600) {
        const heading=el('h3',{tabindex:-1},el('strong',{},position.rows||position.offered?viewName('trace'):viewName(position.key)),el('span',{},answer));
        const drawing=svg('svg',{class:'rgx-board',role:'group','aria-label':answer,'data-rgx-axis':vertical?'down':'across'},svg('title',{},answer));
        const tip=`${root.id}~board-tip`,stop=`${root.id}~board-stop`;
        drawing.append(svg('defs',{},...[[tip,'M0 0 7 4 0 8z'],[stop,'M4 0h3v8H4z']].map(([id,d])=>svg('marker',{id,markerUnits:'userSpaceOnUse',markerWidth:8,markerHeight:8,refX:7,refY:4,orient:'auto'},svg('path',{d,fill:'context-stroke'})))));
        const wire=svg('g'), ink=svg('g');drawing.append(wire,ink);
        const list=el('ol',{class:'rgx-board-list'}),scroll=text?el('div',{class:'rgx-board-scroll'},list):boardScroll;
        const keepFocus=!text&&boardScroll.contains(document.activeElement)&&boardScroll.hasAttribute('data-rg-engaged');
        if(!text)leave(boardScroll,boardScroll);
        if(!text)scroll.replaceChildren(drawing);
        const targets=[], mappings=new Map(),entries=new Map();let width=1,height=1;
        const used=new Set();
        let section=list;
        function label(parent,x,y,value,room,cls,rows=1,hanging=0) {
          let rest=String(value);const t=svg('text',{x,y,class:cls});parent.append(t);
          for(let i=0;i<rows && rest;i++){
            const size=cls==='rgx-sub'?12:13,inset=i?hanging:0,available=Math.max(1,room+inset);
            let line=clip(rest,available,size);
            if(parent.matches('.rgx-step-head,.rgx-artifact,.rgx-zone,.rgx-element,.rgx-chip,.rgx-terminal')){
              line='';
              for(const word of rest.split(/\s+/)){const next=line?`${line} ${word}`:word;if(line && advance(next,size)>available && i+1<rows)break;line=next;}
            }else if(line!==rest && i+1<rows){const part=line.slice(0,-1);line=part.slice(0,part.lastIndexOf(' ')+1).trimEnd() || part || rest[0];}
            if(rest.startsWith(line+':'))line+=':';
            const length=advance(line,size);
            t.append(svg('tspan',{x:x-inset,y:y+15*i,...length>available?{textLength:available,lengthAdjust:'spacingAndGlyphs'}:{}},line));rest=rest.slice(line.length).trimStart();
          }
          return t.childElementCount;
        }
        function box(x,y,w,h,title,sub='',glyph='',fn=null,cls='node',tone='',id=null,changed=[],description='') {
          width=Math.max(width,x+w+12);height=Math.max(height,y+h+12);
          const notes=Array.isArray(sub)?sub:[sub],name=description || [title,...notes].filter(Boolean).join(', '),g=svg('g',{class:`rgx-mark rgx-${cls}`,[cls==='step-head'?'data-rgx-verdict':'data-rgx-tone']:tone || null,'data-rgx-endpoint':typeof id==='string'?id:null,
            'data-rgx-label':title,'data-rgx-current':id && id===position.selected,role:fn?'button':null,tabindex:fn?-1:null,'aria-label':name},svg('title',{},name));
          if(tone && cls!=='step-head')used.add(tone);
          if(typeof id==='string' && cells.get(id)?.count>1)g.append(svg('rect',{class:'rgx-shape',x:x+3,y:y+3,width:w,height:h,rx:4}));
          g.append(svg('rect',{class:'rgx-shape',x,y,width:w,height:h,rx:cls==='zone'?6:4}));
          if(cls==='zone' && tone)g.append(svg('rect',{class:'rgx-zone-band',x:x+1,y:y+1,width:w-2,height:42,rx:4}));
          const segment=cls==='segment';
          if(glyph)g.append(placed(glyph,x+(segment?4:8),y+Math.min(6,(h-16)/2)));
          const left=segment?23:glyph?30:9,rows=cls==='zone'?Math.max(2,Math.ceil(advance(title,13)/(w-left-12))+1):Math.max(1,Math.min(cls==='chip' || cls==='terminal'?3:notes.some(Boolean)?2:4,Math.floor((h-(notes.some(Boolean)?36:20))/15)+1));
          let line=label(g,x+left,y+18,title,w-left-(segment?4:6),'rgx-caption',rows,glyph?left-9:0);
          notes.forEach((note,i)=>{if(!note)return;
            const marked=changed.includes(i),indent=marked?25:9,baseline=y+17+15*line;
            if(marked){const mark=placed(MARK.different,x+6,baseline-13);mark.classList.add('rgx-change');g.append(mark);}
            const room=Math.max(1,Math.floor((y+h-baseline-3)/15)+1-(notes.length-i-1));
            line+=label(g,x+indent,baseline,note,w-indent-6,'rgx-sub',room);
            if(marked)g.lastElementChild.classList.add('rgx-change');
          });
          ink.append(g);
          if(text){
            const entry=fn?action(name,fn):el('strong',{},name);entry.dataset.rgxMark=cls;if(typeof id==='string')entry.dataset.rgxEndpoint=id;if(tone)entry.dataset.tone=tone;if(glyph)entry.prepend(icon(glyph));
            if(['zone','step-head','artifact','policy'].includes(cls)){
              section=el('ol');list.append(el('li',{class:'rgx-text-cluster'},entry,section));
            }else section.append(el('li',{},entry));
            if(id)entries.set(id,entry);
          }
          const target={x,y,w,h,g,id,fn};if(id)mappings.set(id,target);
          if(fn){targets.push(target);g.addEventListener('click',fn);}
          return target;
        }
        function line(d,tone,count=1) {
          if(tone)used.add(tone);wire.append(svg('path',{class:'rgx-connector',d,'data-rgx-tone':tone,'marker-end':`url(#${CSS.escape(END.has(tone)?stop:tip)})`,'stroke-width':count>99?5:count>9?4:count>1?3:2}));
        }
        function finish(edges=[],minWidth=0) {
          width=Math.max(width,minWidth);
          const fitScale=()=>Math.max(1,Math.min(1.6,(scroll.clientWidth-4)/width,(scroll.clientHeight-4)/height));
          const scale=()=>{const s=fitScale()*zoomBoard;set(drawing,{viewBox:`0 0 ${width} ${height}`,width:width*s,height:height*s});};
          const adjust=n=>{zoomBoard=Math.min(3,Math.max(1,n?zoomBoard*n:1));scale();if(!n)scroll.scrollTo(0,0);};
          const camera=el('div',{class:'rgx-board-camera'},tool('Zoom out','minus',()=>adjust(.8)),tool('Zoom in','plus',()=>adjust(1.25)),tool('Fit drawing','fit',()=>adjust(0)));
          const oldCamera=tools.querySelector('.rgx-board-camera');
          leave(oldCamera);oldCamera?.remove();if(alt.parentNode!==tools)tools.append(alt);if(!text)tools.append(camera);
          if(scroll.parentNode===groupsBox)leave(groupsBox.firstElementChild);else leave(groupsBox);
          focusNote.hidden=true;
          if(scroll.parentNode===groupsBox)groupsBox.firstElementChild.replaceWith(heading);else groupsBox.replaceChildren(heading,focusNote,scroll);
          adjustBoard=adjust;keyStrip(used);scale();
          let at=0;
          const rove=(next,focus)=>{if(!targets[next])return;targets[at].g.tabIndex=-1;at=next;const t=targets[at];t.g.tabIndex=0;
            if(focus){t.g.focus({preventScroll:true});const a=t.g.getBoundingClientRect(),b=scroll.getBoundingClientRect();scroll.scrollBy({left:a.left<b.left?a.left-b.left:Math.max(0,a.right-b.right),top:a.top<b.top?a.top-b.top:Math.max(0,a.bottom-b.bottom)});}};
          rove(Math.max(0,targets.findIndex(t=>t.id && t.id===position.selected)),false);
          drawing.addEventListener('focusin',e=>{const i=targets.findIndex(t=>t.g===e.target);if(i>=0)rove(i,false);});
          drawing.addEventListener('keydown',e=>{const t=targets[at];if(!t)return;
            const forward=vertical?'ArrowDown':'ArrowRight',backward=vertical?'ArrowUp':'ArrowLeft';
            if(e.key==='Enter' || e.key===' '){e.preventDefault();t.fn();return;}
            if(!e.key.startsWith('Arrow'))return;e.preventDefault();
            const along=e.key===forward?edges.find(b=>b.from===t.id)?.to:e.key===backward?edges.find(b=>b.to===t.id)?.from:null;
            const next=mappings.get(along);rove(next?targets.indexOf(next):Math.max(0,Math.min(targets.length-1,at+(['ArrowUp','ArrowLeft'].includes(e.key)?-1:1))),true);
          });
          live.textContent=answer;if(focus&&!keepFocus)heading.focus({preventScroll:true});
        }
        function band(x,y,w,h,tone,name,fn) {
          const b=svg('rect',{class:'rgx-band',x,y,width:w,height:h,'data-rgx-tone':tone},svg('title',{},name));
          if(tone==='remainder'){
            const id=root.id+'~ledger-gap';if(!drawing.querySelector('pattern'))drawing.querySelector('defs').append(svg('pattern',{id,width:6,height:6,patternUnits:'userSpaceOnUse'},svg('path',{d:'M-1 1l2-2 M0 6l6-6 M5 7l2-2',stroke:'currentColor'})));
            b.style.fill=`url(#${CSS.escape(id)})`;
          }
          used.add(tone);b.addEventListener('click',fn);ink.append(b);
        }
        return {box,line,finish,mappings,entries,vertical,band};
      }
      function drawPath(focus) {
        const {selected,subject}=position, rows=position.rows || (selected?groups.flatMap(g=>g.rows):[]);
        const offered=position.offered || (!rows.length && !selected?scene.layers.find(f=>f.place==='chain')?.cells.filter(c=>!c.within && !c.whole).map(c=>c.id):[]) || [];
        const board=pathBoard(scene,rows,selected,roomy(),offered,position.individual,cells);
        const answer=subject?`${subject}: ${short(rows.length,'listed link')}, ${short(board.columns.reduce((n,c)=>n+c.clusters.reduce((v,g)=>v+g.all.length,0),0),'element')}.`:selected?board.answer:'Find an element or select a container to follow its listed links.';
        const n=board.columns.length,room=groupsBox.clientWidth-28,byStep=new Map();
        for(const e of board.edges)push(byStep,e.step,e);
        const rails=12+5*Math.max(1,...[...byStep.values()].map(edges=>edges.length)),minGap=108+rails*2,minCol=140;
        // A nonadjacent link needs a rail outside the file columns. Reserve a
        // separate block for each step, including starts without a source.
        const files=board.columns.map(c=>c.file);
        const after=new Map(),before=new Map();
        for(const st of byStep.keys())if(files.includes(st.a))push(after,st.a,st);else push(before,files.includes(st.b)?st.b:null,st);
        const linear=!before.size&&after.size===byStep.size&&
          [...byStep].every(([st,edges])=>files.indexOf(st.b)===files.indexOf(st.a)+1&&
            edges.every(e=>e.rows.every(({link})=>!link.from||layerOf.get(link.from)===st.a)));
        const s=surface(answer,focus,!linear || room<600 || room<n*minCol+(n-1)*minGap),down=s.vertical;
        const ideal=Math.max(126,...board.edges.map(e=>Math.min(260,advance(e.rule?.label || word(e.state),13)+42)));
        const gap=down?Math.min(264,room-24):Math.max(minGap,Math.min(ideal+rails*2,room/Math.max(1,n)*.51,(room-minCol*n)/Math.max(1,n-1)));
        const cw=down?Math.max(minCol,Math.min(420,room-2*rails)):Math.max(minCol,Math.min(360,(room-gap*(n-1))/Math.max(1,n)));
        const chipWidth=down?Math.min(cw,gap):gap-rails*2,chipHeights=new Map();
        for(const e of board.edges){
          const title=e.rule?.label || word(e.state),words=title.split(/\s+/);
          let lines=1,used=0;
          for(const word of words){const w=advance(word,13);if(used && used+w>chipWidth-(lines===1?36:15)){lines++;used=0;}used+=w+advance(' ',13);}
          chipHeights.set(e,28+15*(Math.min(lines,3)-1+Number(e.count!==1)));
        }
        let x=down?12+rails:12,y=12,bottom=y;
        const origins=new Map();
        function stepBlock(st){
          origins.set(st,{x:down?x+(cw-chipWidth)/2:x+cw+rails,y:down?y+72:84});
          if(down)y+=84+byStep.get(st).reduce((sum,e)=>sum+chipHeights.get(e)+8,0);
        }
        for(const {file,clusters} of board.columns) {
          for(const st of before.get(file)||[])stepBlock(st);
          const startY=y+(!down && file.lane?56:0);
          s.box(x,startY,cw,46,file.label,lines(file)[0] || '',file.kind || 'document',null,'artifact');
          let top=startY+52;
          for(const cl of clusters) {
            const head=cl.all.length===1?30:46;
            const nodes=cl.shown.map(c=>{
              const title=`${c.label}${c.count>1?` ×${number(c.count)}`:''}`,value=advance(c.text || '',13)<cw-48?c.text:'';
              const wrap=title.includes(' ') && advance(title,13)>cw-50;
              return {c,title,value,h:28+15*((wrap?1:0)+(value?1:0))};
            });
            const height=head+6+nodes.reduce((h,n)=>h+n.h+5,0)+cl.folds.length*48;
            const members=(list,name)=>{const ids=new Set(list.map(c=>c.id));subBoard(name,rows.filter(r=>ids.has(r.link.from)||ids.has(r.link.to)),[...ids]);};
            const count=`${cl.shown.length}/${number(cl.all.length)}`;
            const zone=s.box(x,top,cw,height,cl.title.split(' › ').at(-1),cl.all.length!==1?count:'','',()=>inspect(cl.title,`${short(cl.all.length,'listed element')} in ${file.label}.`,action('Show these elements',()=>members(cl.all,cl.title))),'zone','',null,[],`${cl.title}, ${cl.shown.length} of ${number(cl.all.length)} shown`);
            zone.h=head-4;zone.id=cl;s.mappings.set(cl,zone);
            let cy=top+head;
            for(const {c,title,value,h} of nodes) {
              s.box(x+7,cy,cw-14,h,title,value,kindIcon(c.kind,c.count),()=>traceCell(c.id),'element','',c.id,[],[naming(c),c.address,c.text].filter(Boolean).join(', '));cy+=h+5;
            }
            for(const fold of cl.folds){
              const label=`${number(fold.members.length)} more${fold.state?` ${word(fold.state).toLowerCase()}`:''}`;
              s.box(x+7,cy,cw-14,40,label,'',MARK[fold.state] || 'data',()=>members(fold.members,label),'fold',fold.state,fold);cy+=48;
            }
            top+=height+8;
          }
          bottom=Math.max(bottom,top);
          if(down)y=top;
          for(const st of after.get(file)||[])stepBlock(st);
          if(!down)x+=cw+gap;
        }
        for(const st of before.get(null)||[])stepBlock(st);
        for(const edge of board.edges) {
          const a=s.mappings.get(edge.from),b=s.mappings.get(edge.to);
          if(!a && !b)continue;
          const origin=origins.get(edge.step),px=origin.x,slot=byStep.get(edge.step).indexOf(edge);
          const h=chipHeights.get(edge),ref=a||b;
          const py=down?origin.y:Math.max(origin.y,ref.y+(ref.h-h)/2),mid=py+h/2;
          origin.y=py+h+8;bottom=Math.max(bottom,origin.y);
          const port=(node,side)=>{const peers=board.edges.filter(e=>e[side]===edge[side]);return node.y+node.h*(1+peers.indexOf(edge))/(1+peers.length);};
          const out=down?x+cw+12+slot*5:px-12-slot*5,into=down?x-12-slot*5:px+chipWidth+5+slot*5;
          if(!slot){const st=edge.step,h=st.headline;s.box(px,down?py-72:12,chipWidth,68,st.label,[OUTCOME[st.outcome],h && `${number(h.value)} of ${number(h.of)} ${unitName(h.of,h.unit)}`].filter(Boolean),st.outcome,null,'step-head',st.outcome);}
          if(a)s.line(`M${a.x+a.w} ${port(a,'from')} H${out} V${mid} H${down?px+chipWidth:px}`,edge.state,edge.count);
          if(b)s.line(`M${down?px:px+chipWidth} ${mid} H${into} V${port(b,'to')} H${b.x}`,edge.state,edge.count);
          const title=edge.rule?.label || word(edge.state);
          const end=(node,fallback)=>typeof node==='string'?cells.get(node).label:node?.title || (node?.members?short(node.members.length,'listed element'):fallback);
          const relation=`${end(edge.from,edge.step.label)} → ${end(edge.to,edge.step.label)}, ${title}, ${word(edge.state)} ×${number(edge.count)}`;
          const chip=s.box(px,py,chipWidth,h,title,edge.count===1?'':`×${number(edge.count)}`,edge.rule?'template':MARK[edge.state] || 'unchecked',()=>edgeDetails(edge),!a || !b?'terminal':'chip',edge.state,null,[],relation);
          chip.g.toggleAttribute('data-rgx-step-match',state.only===edge.step.id);
          if(text)for(const node of [edge.from,edge.to])s.entries.get(node)?.parentElement.append(el('p',{},relation));
        }
        if(board.remaining.length)s.box(12,bottom+10,Math.max(230,cw),44,`${short(board.remaining.length,'more bundle')}, six per step shown at most`,'','none',()=>subBoard('More links',board.remaining.flatMap(e=>e.rows)),'fold');
        s.finish(board.edges,down?x+cw+rails+12:0);
        if(focus && !selected && !subject)(find.offsetWidth?find:search).focus({preventScroll:true});
      }
      const measureQuestion={
        'acceptance.inputs':'Which runs passed?', 'refusal.declared':'Was refusal declared?', 'refusal.no_output':'Was output withheld?',
        'refusal.located':'Was the refusal located?', 'refusal.expected':'Was refusal expected?', 'coverage.scalars':'How many scalar values were carried?',
        'roundtrip.source_restored':'Was the source restored?', 'roundtrip.target_restored':'Was the target restored?', 'normalize.idempotent':'Did normal form stay the same?',
        'congruence.sample':'Did equivalent inputs agree?', 'determinism.repeat':'Did repeat runs agree?', 'injectivity.sample':'Did distinct inputs stay distinct?',
        'agreement.values':'Did the values agree?', 'spec.suite_cases':'How many cases were tested?', 'spec.constructs_tested':'Which constructs were tested?', 'size.record_bytes':'How large was the record?'
      };
      function measures(s,items,x,y,width) {
        const cols=Math.max(1,Math.floor(width/196)),w=width/cols;
        items.forEach((m,i)=>s.box(x+i%cols*w,y+Math.floor(i/cols)*68,w-4,64,measureQuestion[m.id] || titled(m.id),figure(m),'evidence',()=>inspect(titled(m.id),el('div',{class:'rgx-value'},el('span',{},figure(m)),evidence.button(m,true)),m.reason),'measure'));
        return y+Math.ceil(items.length/cols)*68;
      }
      function drawLedger(focus) {
        const rows=accounts,exceptions=rows.filter(r=>r.step.outcome!=='held').map(r=>`${r.step.label}: ${OUTCOME[r.step.outcome].toLowerCase()}`);
        const answer=rows.length===1?rows[0].note:`${answers.account}.${exceptions.length?' '+exceptions.join('; ')+'.':''}`;
        const s=surface(answer,focus),width=Math.max(276,Math.min(1100,groupsBox.clientWidth-28)),stack=width<510;
        const x=12,head=stack?0:Math.min(width*.25,180),aside=62,bar=width-head-2*aside-12;
        const largest=Math.max(1,...allAccounts.map(r=>r.source.filter(p=>p.state!=='outside').reduce((n,p)=>n+p.count,0)));
        let y=10;
        for(const {step,source,begun,extra,rest,note,exact} of rows) {
          const open=p=>{const title=`${step.label}, ${word(p.state)}`;
            if(p.rows.length && tracing)subBoard(title,p.rows);else inspect(title,`${number(p.count)} ${word(p.state).toLowerCase()}.`,p.reason || 'No individual elements are identified for this count.');};
          const name=`${step.label}, ${OUTCOME[step.outcome]}`,route=`${step.a?.label || 'Input'} → ${step.b?.label || OUTCOME[step.outcome]}`;
          const secondary=[...source.filter(p=>p.state==='outside'),...extra,...begun].map(p=>{
            const writing=begun.includes(p),kinds=[...new Set(p.rows.map(r=>cells.get(writing?r.link.to:r.link.from)?.kind).filter(Boolean))];
            const units=kinds.length?`units of ${kinds.join(' and ')}`:'units';
            const label=writing?`Written by this step: ${number(p.count)} ${p.state==='normalized'?unitName(p.count,'units in normal form'):`${unitName(p.count,units)}, ${word(p.state).toLowerCase()}`}`:
              `Outside the ${step.scope?.universe || 'measured source'}: ${number(p.count)} ${unitName(p.count,units)}${p.state==='outside'?'':`, ${word(p.state).toLowerCase()}`}`;
            return {p,writing,label};
          });
          const brief=[note,...secondary.map(v=>v.label)].join(' ');
          s.box(x,y,head || width,32,step.label,'',step.outcome,()=>select({local:true,step,title:name,brief,content:[brief,route,step.summary,step.scope?.reason]}),'step-head',step.outcome,null,[],`${name}, ${brief}`);
          let top=y+(stack?32:0),at=x+head,bottom=top+34;
          if(!step.scope || !step.totals){
            if(step.links.length){const show=()=>tracing?subBoard(step.label,step.links.map(link=>({step,link}))):inspect(step.label,...step.links.map(link=>`${step.rules[link.rule]?.label || word(link.state)}, ${word(link.state)} ×${number(link.count)}`));
              s.box(at,top+(stack?0:32),width-head,36,tracing?'Show listed links':'Show rule counts','','none',show,'fold');}
            const mark=top+(stack?40:72);s.box(x,mark,width,26,'Closure not established','','search',null,'closure');y=mark+36;continue;
          }
          const ends=[];
          function segment(left,w,p,level=0) {
            const count=number(p.count),label=p.reason || `${word(p.state)}, ${count} ${unitName(p.count,step.scope.universe)}`,center=left+w/2;
            const labelWidth=advance(count,13)+28,leftLabel=clamp(center-labelWidth/2,x+head,x+head+bar-labelWidth);
            while((ends[level] ?? -Infinity)>leftLabel-2)level++;
            ends[level]=leftLabel+labelWidth;
            const baseline=top+12+level*26;
            s.band(left,top+(level && p.excess?8:0),w,p.excess?4:8,p.state,label,()=>open(p));
            s.box(leftLabel,baseline,labelWidth,26,count,'',MARK[p.state],()=>open(p),'segment',p.state,null,[],label);
            bottom=Math.max(bottom,baseline+26);
          }
          for(const p of source.filter(p=>p.state!=='outside' && p.count)){
            const w=bar*p.count/largest;segment(at,w,p);at+=w;
          }
          if(rest<0){const w=bar*-rest/largest;segment(at-w,w,{state:'remainder',count:-rest,rows:[],reason:`${number(-rest)} more than measured`,excess:true},1);}
          const counts=[0,0];
          for(const {p,label,writing} of secondary){
            const col=Number(writing),ty=top+28*counts[col]++;
            s.box(x+head+bar+12+col*aside,ty,aside,28,number(p.count),'',MARK[p.state],()=>open(p),'secondary',p.state,null,[],label);
            bottom=Math.max(bottom,ty+28);
          }
          if(!exact){s.box(x,bottom+2,width,26,'Closure not established','','search',null,'closure');bottom+=28}
          y=bottom+8;
        }
        s.finish();
      }
      function drawMatrix(focus) {
        const n=steps.length,answer=`${answers.omitted} for declared exclusions and omissions of the measured source.`;
        const s=surface(answer,focus),room=groupsBox.clientWidth-28,limit=24;
        const left=Math.max(146,Math.min(room*.49,320,Math.max(0,...matrix.map(p=>advance(p.label,13)))+42)),w=Math.max(118,Math.min(820,(room-left)/Math.max(n,1)));
        let y=8;steps.forEach((st,i)=>s.box(left+12+w*i,y,w-3,60,st.label,OUTCOME[st.outcome],st.outcome,null,'step-head',st.outcome));
        const open=(records,name)=>{if(tracing)subBoard(name,records);inspect(name,...[...new Set(records.map(({step,link})=>step.rules[link.rule]?.when || link.reason).filter(Boolean))]);};
        y+=64;
        for(const title of ['Measured source','Outside the measured source','Listed links without source totals']) {
          const primary=title==='Measured source',section=matrix.filter(p=>p.section===title),visible=section.slice(position.page,position.page+limit);
          if(!visible.length && (!primary || section.length))continue;
          s.box(8,y,Math.max(left,room),section.length?32:50,title,section.length?'':'No listed exclusions or omissions','',null,primary?'artifact':'secondary');y+=section.length?36:54;
          for(const p of visible){
            const h=Math.max(44,20+15*Math.ceil(advance(p.label,13)/(left-40)));
            s.box(8,y,left,h,p.label,'',MARK[p.state],()=>open(p.rows,p.label),'policy',p.state);
            steps.forEach((st,i)=>{const c=p.steps.get(st),x=left+12+i*w;
              const name=`${st.label}, ${p.label}: ${c?number(c.count):'none'} ${unitName(c?.count,p.unit)}`;
              const show=c?()=>open(c.rows,name):()=>inspect(name,'No matching link in this listing.');
              const box=s.box(x,y,w-3,h,c?number(c.count):'–','','',show,'matrix-cell','',null,[],name);
              box.g.addEventListener('focus',()=>{focusNote.textContent=name;focusNote.hidden=false;});
              box.g.addEventListener('blur',()=>{focusNote.hidden=true;});
              if(c)s.band(x+7,y+h-10,(w-17)*c.count/c.peak,5,p.state,name,show);
            });y+=h+4;
          }
        }
        if(position.page)s.box(8,y,112,32,'Previous','','',()=>visit({...position,page:Math.max(0,position.page-limit)}),'fold');
        const remaining=[...new Set(matrix.map(p=>p.section))].reduce((n,title)=>n+Math.max(0,matrix.filter(p=>p.section===title).length-position.page-limit),0);
        if(remaining)s.box(128,y,180,32,short(remaining,'more row'),'','',()=>visit({...position,page:position.page+limit}),'fold');
        s.finish();
      }
      function ruleChoice(step,index,rows){const rule=step.rules[index];return {step,rule:index,link:step.own.find(l=>l.at===index),content:[
        `${step.label}, ${short(rule.count,'application')}, ${rule.basis==='run'?'rule recorded by the run':'a rule of the adapter’s table'}`,rule.when,rule.code,rule.general && `Instance of ${rule.general}`,rule.site && endpoint(rule.site),
        rows.length && tracing?action(`Show ${short(rows.length,'listed link')}`,()=>subBoard(rule.label,rows)):null]}}
      function drawRules(focus) {
        const s=surface(`${answers.rules}. Rules count applications; the ends count units on listed links.`,focus);
        const down=s.vertical,w=down?Math.max(122,Math.min(152,(page.clientWidth-40)/2)):Math.max(128,Math.min(340,(groupsBox.clientWidth-116)/3));
        const full=roomy(),specific=position.step,limit=specific?(full?10:5):(full?4:2);
        let y=12;
        for(const {step,fired,idle} of flows) {
          if(specific && step!==specific)continue;
          const go=(idle,page=0)=>visit({...initial('rules'),subject:step.label,step,idle,page});
          const width=down?2*w+20:3*w+84,list=position.idle?idle:fired;
          s.box(12,y,width,45,step.label,`${number(fired.length)} of ${short(step.rules.length,'rule')} fired`,step.outcome,null,'step-head',step.outcome);y+=52;
          for(const r of list.slice(position.page,position.page+limit)) {
            const {rule,rows}=r,index=step.rules.indexOf(rule),open=()=>select(ruleChoice(step,index,rows));
            const a=r.source,b=r.target,rowsHigh=Math.max(1,a.length,b.length);
            const rx=down?12:54+w,ry=down?y+(a.length?76:0):y+32*(rowsHigh-1);
            const tone=rule.effect==='silent'?'not_written':rule.effect;
            const chip=s.box(rx,ry,down?width:w,60,rule.label,rule.count===1?'':`${number(rule.count)} uses`,'template',open,'rule',tone,null,[],`${rule.label}, ${short(rule.count,'application')}`);
            chip.g.dataset.rgxRuleKey=`${step.id}|${index}`;chip.g.toggleAttribute('data-rgx-current',state.selection?.step===step && state.selection?.rule===index);
            for(const [ports,to] of [[a,false],[b,true]])ports.forEach((p,i)=>{
              const x=down?12+(width-ports.length*w-(ports.length-1)*12)/2+i*(w+12):to?96+2*w:12,py=down?(to?ry+76:y):y+32*(rowsHigh-ports.length)+64*i;
              const label=`${p.label} ×${number(p.count)}`;
              s.box(x,py,w,60,p.label,short(p.count,'unit'),to && END.has(p.state)?MARK[p.state] || 'unchecked':kindIcon(p.label),()=>tracing?subBoard(`${step.label}: ${label}`,p.rows):open(),to && END.has(p.state)?'terminal':'kind',p.state);
              const joint=ry+60*(i+1)/(ports.length+1);
              const d=down?`M${x+w/2} ${to?ry+60:py+60} V${to?py:ry}`:
                `M${to?rx+w:x+w} ${to?joint:py+30} h21 V${to?py+30:joint} H${to?x:rx}`;
              s.line(d,p.state,p.count);
            });
            y=down?ry+(b.length?146:70):y+rowsHigh*64+8;
          }
          if(position.page)s.box(12,y,width,30,'Previous rules','','values',()=>go(position.idle,Math.max(0,position.page-limit)),'fold'),y+=36;
          if(position.page+limit<list.length)s.box(12,y,width,30,`${short(list.length-position.page-limit,'more rule')}`,'','none',()=>go(position.idle,position.page+limit),'fold'),y+=36;
          if(!position.idle && idle.length)s.box(12,y,width,30,`${short(idle.length,'rule')} did not fire`,'','unchecked',()=>go(true),'fold'),y+=36;
          y+=12;
        }
        s.finish();
      }
      function drawDifferences(focus) {
        const full=roomy(),limit=full?8:4;
        const answer=comp.changed?`${number(comp.changed)} of ${short(comp.pairs,'listed pair')} differ in recorded text or kind.`:`No difference in recorded text or kind is shown for ${short(comp.pairs,'listed pair')}.`;
        const s=surface(`${answer} Recorded text is cut to 48 characters.`,focus),width=Math.max(284,groupsBox.clientWidth-28);
        let y=8;
        const specific=position.comparison,gs=specific?[specific]:comp.groups.slice(position.page,position.page+limit);
        for(const g of gs) {
          const tone=g.fields.length?'different':'mapped',step=g.step,cap=specific?limit:full?2:1,offset=specific?position.page:0;
          const show=g.rows.slice(offset,offset+cap),more=n=>visit({...initial('difference'),subject:g.title,comparison:g,page:n});
          const ruleName=link=>step.rules[link.rule]?.label || word(link.state),chipWidth=link=>Math.min(260,Math.max(100,advance(ruleName(link),13)+44));
          const sideWidth=(c,chip)=>Math.max(94,Math.min(s.vertical?width-20:(width-chip-48)/2,Math.max(...[c.label,c.kind,c.text || c.address || ''].map(v=>advance(v || '',13)))+42));
          const span=Math.min(width,Math.max(advance(`${step.label}: ${g.title}`,13)+44,...show.map(({a,b,link})=>{
            const chip=chipWidth(link),wa=sideWidth(a,chip),wb=sideWidth(b,chip);
            return s.vertical?Math.max(wa,wb,chip)+16:wa+wb+chip+48;
          })));
          const nodeHeight=92,stride=s.vertical?2*nodeHeight+78:nodeHeight+8;
          s.box(8,y,span,58+show.length*stride,`${step.label}: ${g.title}`,g.rows.length>1?`${show.length}/${number(g.rows.length)}`:'',MARK[tone],null,'zone',tone,null,[],`${step.label}, ${g.title}, ${show.length} of ${short(g.rows.length,'listed pair')} shown`);
          y+=50;
          for(const {link,a,b} of show) {
            const chip=chipWidth(link),changed=['kind','text'].flatMap((field,i)=>g.fields.includes(field)?[i]:[]);
            const side=(c,x,top)=>s.box(x,top,sideWidth(c,chip),nodeHeight,c.label,[c.kind,c.text ?? c.address],kindIcon(c.kind,c.count),()=>traceCell(c.id),'element','',c.id,changed);
            const center=8+span/2,left=side(a,s.vertical?center-sideWidth(a,chip)/2:16,y);
            const cx=s.vertical?center-chip/2:left.x+left.w+16,cy=s.vertical?y+nodeHeight+16:y+(nodeHeight-38)/2;
            s.box(cx,cy,chip,38,ruleName(link),'','template',()=>edgeDetails({state:link.state,count:link.count,step,rule:step.rules[link.rule],rows:[{step,link}]}),'chip',link.state,null,[],`${a.label} → ${b.label}, ${ruleName(link)}, ${word(link.state)} ×${number(link.count)}`);
            const right=side(b,s.vertical?center-sideWidth(b,chip)/2:cx+chip+16,s.vertical?cy+54:y);
            s.line(s.vertical?`M${center} ${y+nodeHeight} V${cy}`:`M${left.x+left.w} ${cy+19} H${cx}`,tone,link.count);
            s.line(s.vertical?`M${center} ${cy+38} V${right.y}`:`M${cx+chip} ${cy+19} H${right.x}`,tone,link.count);
            y+=stride;
          }
          y+=10;
          if(offset)s.box(8,y,100,30,'Previous','','values',()=>more(Math.max(0,offset-cap)),'fold');
          if(offset+cap<g.rows.length)s.box(offset?112:8,y,180,30,`${short(g.rows.length-offset-cap,'more pair')}`,'','none',()=>more(offset+cap),'fold');
          if(offset || offset+cap<g.rows.length)y+=36;
        }
        if(!specific && position.page)s.box(8,y,112,30,'Previous groups','','values',()=>visit({...position,page:Math.max(0,position.page-limit)}),'fold'),y+=36;
        if(!specific && position.page+limit<comp.groups.length)s.box(8,y,180,30,`${short(comp.groups.length-position.page-limit,'more group')}`,'','none',()=>visit({...position,page:position.page+limit}),'fold'),y+=36;
        for(const st of specific?[specific.step]:steps) {
          const ms=st.measures.filter(m=>/^(fidelity|roundtrip)\./.test(m.id));if(!ms.length)continue;
          s.box(8,y,width,32,`${st.label}: recorded comparisons`,'','evidence',null,'artifact');y=measures(s,ms,8,y+34,width);
        }
        s.finish();
      }
      function draw(focus=false) {
        text=state.textMode;
        if(focus)boardScroll.scrollTo(0,0);
        const {key, selected, group, page:offset}=position, chosen=groups[group], size=roomy()?12:6;
        const name=selected?cells.get(selected)?.label:'', title=[viewName(key),name,chosen?.label].filter(Boolean);
        leave(location);
        location.replaceChildren(action(viewName(key),()=>question(key)));
        if(position.subject || chosen)location.append(el('span',{},position.subject || chosen.label));
        if(name)location.append(el('span',{},name));
        page.toggleAttribute('data-rgx-text',text);alt.setAttribute('aria-pressed',String(text));
        const content=[], records=chosen?chosen.rows:groups, start=Math.min(offset,Math.max(0,records.length-1));
        if(key==='trace' || position.rows || position.offered) return drawPath(focus);
        if(key==='account')return drawLedger(focus);
        if(key==='omitted')return drawMatrix(focus);
        if(key==='rules')return drawRules(focus);
        if(key==='difference')return drawDifferences(focus);
        const n=groups.reduce((v,g)=>v+g.rows.length,0);
        const heading=el('h3',{tabindex:-1},el('strong',{},viewName(key)),el('span',{},n?`${number(n)} ${n===1?'match':'matches'} in ${short(groups.length,'artifact')}.`:'No listed element matches.'));
        content.push(heading);
        if(briefNote)content.push(el('p',{},`${briefNote} Members without their own entry cannot be found by name.`));
        for(const [i,g] of (chosen?[chosen]:groups.slice(start,start+size)).entries()){
          const rows=chosen?g.rows.slice(start,start+size):g.rows.slice(0,3),count=g.rows.length;
          const section=el('section',{class:'rgx-cluster'},el('header',{},icon('document'),el('h4',{},g.label),el('small',{},`${number(count)} listed`)),
            el('ol',{},...rows.map(({cell})=>el('li',{},endpoint(cell.id)))));
          if(!chosen && count>rows.length)section.append(action(`${number(count-rows.length)} more in ${g.label}`,()=>visit({...position,group:start+i,page:rows.length})));
          content.push(section);
        }
        if(!n)content.push(el('p',{},'Try part of the name, address, text or identifier.'));
        const turn=delta=>{position.page=Math.max(0,start+delta);draw(true);};
        if(start || start+size<records.length)content.push(el('nav',{'aria-label':'Result pages'},start?action('Previous',()=>turn(-size)):null,start+size<records.length?action('Next',()=>turn(size)):null));
        keyStrip([]);
        leave(tools);leave(groupsBox);
        tools.replaceChildren();
        groupsBox.replaceChildren(...content);live.textContent=`${title.join(' / ')}. ${short(records.length,chosen?'listed record':'group')}.`;
        if(focus) heading.focus({preventScroll:true});
      }
      search.addEventListener('input',()=>{if(position.key!=='find'){history.push({...position});position=initial('find');}position.term=search.value;position.page=0;position.group=null;cancelAnimationFrame(pending);pending=requestAnimationFrame(()=>update());});
      function part(){
        const trace=position.key==='trace'&&position.selected;
        // Board inspections have local text and actions, not the plain step or rule card.
        const s=trace||state.selection?.local?null:state.selection;
        // Element IDs are opaque and can themselves look like a route. A space
        // cannot occur in an ID, so a shadowed place always has a distinct name.
        const placeName=p=>cells.has(p)?`view ${p}`:p;
        let place=trace?(history.length?trace:placeName(`element:${trace}`)):placeName(s?.layer?`file:${s.layer.id}`:s?.cell?`${s.inside?'container':'element'}:${s.cell.id}`:
          s?.step?`step:${s.step.id}${s.outcome?':outcome:'+s.outcome:s.rule===undefined?'':':'+s.rule}`:'');
        // Clearing the card (or selecting a rule) need not turn the current page.
        const page=spatial()&&!s?.cell&&!s?.layer&&chainView.page();
        if(page)place=placeName(`card:${place}|${page.container?'container:'+page.container.id:'file:'+page.layer.id}`);
        if(!spatial()&&!(trace&&history.length))place=placeName(`question:${position.key}${place?'|'+place:''}`);
        const implicit=s?.rule===undefined?stepFilter(s?.step?.id):'';
        return state.only===implicit?place:placeName(`filter:${state.only}${place?'|'+place:''}`);
      }
      function show(part){
        if(part===undefined){update();return}
        let place=part,key='space',only,card;
        const take=()=>{const at=place.indexOf('|'),head=at<0?place:place.slice(0,at);place=at<0?'':place.slice(at+1);return head};
        const literal=()=>{if(!place.startsWith('view '))return cells.get(place);place=place.slice(5)};
        let cell=literal();
        if(!cell&&place.startsWith('filter:')){only=take().slice(7);cell=literal()}
        if(!cell&&place.startsWith('question:')){key=take().slice(9);cell=literal()}
        if(!cell&&place.startsWith('card:'))card=take().slice(5);
        const at=place.indexOf(':'),kind=at<0?'':place.slice(0,at),id=place.slice(at+1);
        const selection=cell?null:stepSelection(card??place,scene.steps),step=selection?.step,rule=selection?.rule,member=cells.get(id);
        if(key!=='find'&&!Object.hasOwn(tabNames,key)||!tracing&&['trace','find'].includes(key)||only&&!scene.steps.some(s=>s.id===only)||
          card!==undefined&&(!['file','container'].includes(kind)||card&&!step)||
          place&&!cell&&(!step||card!==undefined)&&!(tracing&&(kind==='file'&&layers.has(id)||kind==='element'&&member||kind==='container'&&kids.has(id))))return show('');
        chainView.reset();setStepFilter(only??(rule===undefined?step?.id:''),only!==undefined);
        const choice=selection?.outcome?chainView.outcome(step,selection.outcome):rule===undefined?selection:ruleChoice(step,rule,step.links.filter(l=>l.rule===rule).map(link=>({step,link})));
        if(selection?.outcome){if(!choice)return show('');state.details=true}
        const focus=shell.contains(document.activeElement)||dialog.hasAttribute('aria-modal');
        state.selection=choice;
        filter();stepFilters();question('space');
        if(cell)traceCell(place,focus);
        else if(kind==='file')chainView.openLayer(layers.get(id),null,null,focus);
        else if(kind==='container')chainView.openLayer(layerOf.get(id),member,null,focus);
        else if(kind==='element')chainView.openLayer(layerOf.get(id),cells.get(member.within),member,focus);
        if(card!==undefined)select(choice);
        if(key!=='space')question(key);
      }
      function escape(){
        if(navigation.hasAttribute('data-rgx-finding')){
          finding(false);
          if(position.key==='find'&&!back())question('space');
          (find.checkVisibility()?find:more).focus({preventScroll:true});return true;
        }
        if(shell.hasAttribute('data-rgx-more')){disclose(false);more.focus({preventScroll:true});return true}
        return !spatial()&&back();
      }
      return {update,escape,show,part,traceCell,selection,spatial,packOverview,hideTip,release:boardInput.release,filter:()=>{filter();stepFilters();question(position.key);},resize:()=>{if(spatial())packOverview();else draw();}};
    }

    // Keep native scrolling within a reading pane. A fresh gesture at an edge
    // (including a pane with no overflow) belongs to neither camera nor article.
    function readingWheel(e) {
      e.stopPropagation();
      if(e.ctrlKey||e.metaKey)return;
      const pane=e.currentTarget,across=e.shiftKey||Math.abs(e.deltaX)>Math.abs(e.deltaY);
      const delta=across?(e.deltaX||e.deltaY):e.deltaY;
      const at=across?pane.scrollLeft:pane.scrollTop;
      const end=across?pane.scrollWidth-pane.clientWidth:pane.scrollHeight-pane.clientHeight;
      if(delta<0?at<=0:at>=end-1)e.preventDefault();
    }

    function mountChain(){
      const world=el('div',{class:'fc-world'}),lens=el('div',{class:'fc-camera'},world),ink=svg('svg',{class:'fc-ink','aria-hidden':true}),joints=el('div',{class:'fc-joints'});
      stage.append(lens,ink,joints);stage.setAttribute('role','application');
      const input=window.RegenViewInput(stage,life.signal),text=el('section',{class:'fc-listing',hidden:true,tabindex:-1});stage.after(text);window.RegenContainScroll(text,life.signal);

      const help=`Up and Down visit entries. Enter opens one. ${tracing?'Left and Right follow a selected element back or forward. Choose a branch with Up or Down and Enter, or select a highlighted counterpart. Brackets or comma and period page through members. A plain index tick means no link at this step. ':''}Shift with Left or Right turns pages when no element is selected. Escape or Backspace steps out. Home ${single?'opens the comparison':'unfolds the chain'}. After a press, wheel or pinch to enter or leave.`;
      stage.setAttribute('aria-description',help);
      const panels=new Map(scene.layers.map(l=>[l,el('section',{class:'fc-panel','data-panel':l.id})]));world.append(...panels.values());
      const counts=links=>{const sums=new Map();for(const l of links)sums.set(l.state,(sums.get(l.state)||0)+l.count);return sums};
      const accounts=new Map(ledger(scene).map(row=>[row.step,row]));
      const sourceBands=new Map([...accounts].map(([t,row])=>[t,new Map(row.source.filter(p=>p.state!=='outside').map(p=>[p.state,p.count]))]));
      const linkUnit=scene.listing?.mode==='complete'?'units':'listed units';
      const jointGap=scene.steps.reduce((gap,t)=>{const s=stepShare(t);return s?Math.max(gap,32+advance(`${number(s.value)}/${number(s.of)}`,12)):gap},78);
      const bandUnit=(m,unit=linkUnit)=>unitName(m.size===1?m.values().next().value:0,unit);
      const amounts=m=>[...m].map(([s,n])=>`${number(n)} ${word(s).toLowerCase()}`).join(', ');
      const covers=new Map(scene.layers.map(l=>{
        const steps=scene.steps.filter(t=>t.a===l);
        // Multiple transformations do not share a denominator. Name each at its joint.
        return [l,{step:steps.length===1?steps[0]:null,counts:steps.length===1?sourceBands.get(steps[0]):null,facts:steps.map(stepFacts).filter(Boolean).join('; ')}];
      }));
      const band=(m,label)=>el('span',{class:'fc-band',role:label?'img':null,'aria-label':label,title:label,'aria-hidden':label?null:'true'},...[...m].map(([s,n])=>el('i',{'data-rgx-tone':s,style:`flex-grow:${n}`})));
      let size='',phone,slots,D,W,H,plate,pose='strip',step=single,layer=null,motion=0;
      const ports=new Map(),wires=[],slats=[],offsets=new Map(),pathbar=shell.querySelector('.rgx-overview-answer');
      let container=null,chosen=null,seen=null,filter='',entryBox=null,eye=null,arrival='';
      const options=el('div',{class:'fc-options',role:'group','aria-label':'Navigation',hidden:true});stage.append(options);
      options.addEventListener('wheel',readingWheel,{passive:false,signal:life.signal});
      const box=n=>{const r=n.getBoundingClientRect(),f=stage.getBoundingClientRect();return {x:r.x+r.width/2-f.x,y:r.y+r.height/2-f.y,w:r.width,h:r.height}};
      const routes=d=>((d>0?out:into).get((chosen||container)?.id)||[]).filter(l=>d>0?l.to:l.from);
      const endings=()=>chosen?(out.get(chosen.id)||[]).filter(l=>!l.to):[];
      const destination=id=>`${layerOf.get(id).label}: ${naming(cells.get(id))}`;
      const direction=d=>d>0?'forward':'back';
      function arrive(id,via=''){
        const node=ports.get((chosen||container).id)||ports.get(layer.id);
        quitTravel();
        eye=box(node);const frame=stage.getBoundingClientRect();eye.screenX=frame.left+eye.x;eye.screenY=frame.top+eye.y;
        arrival=via;chosen=cells.get(id);layer=layerOf.get(id);container=parent(chosen);setSelection({cell:chosen});
      }
      function choose(label,choices,describe,visit){
        if(choices.length===1)return visit(choices[0]);
        input.release();
        const cancel=el('button',{type:'button'},'Cancel');cancel.onclick=up;
        const buttons=choices.map(choice=>{
          const button=el('button',{type:'button'},describe(choice));
          button.onclick=()=>visit(choice);return button;
        });
        options.replaceChildren(el('strong',{},label),...buttons,cancel);
        options.hidden=false;options.scrollTop=0;buttons[0].focus({preventScroll:true});
      }
      options.addEventListener('keydown',e=>{
        if(e.key==='Backspace'){e.preventDefault();up();return}
        const buttons=options.querySelectorAll('button'),at=Array.prototype.indexOf.call(buttons,e.target);
        const next={ArrowDown:at+1,ArrowUp:at-1,Home:0,End:buttons.length-1}[e.key];
        if(next===undefined)return;
        e.preventDefault();const button=buttons[clamp(next,0,buttons.length-1)];
        button.focus({preventScroll:true});
        options.scrollTop=clamp(options.scrollTop,button.offsetTop+button.offsetHeight-options.clientHeight,button.offsetTop);
      });
      function follow(d){
        if(!chosen&&!container)return turn(d);
        const here=routes(d);
        if(!here.length){live.textContent=[`No listed link ${direction(d)}.`,...endings().map(endLabel)].join(' ');return}
        const target=l=>d>0?l.to:l.from;
        choose(`Follow ${direction(d)}: ${short(here.length,'listed link')}`,here,l=>{
          const id=target(l),c=cells.get(id);
          return `${destination(id)}, ${c.address||id}. ${l.step.label}: ${name(l)}, ${number(l.count)} ${unitName(l.count,linkUnit)}`;
        },l=>arrive(target(l),linkArrival(l,d,layerOf)));
      }
      let cursor=0,asText=false,lastArrival='';
      function quitTravel(){pagedSelection=null;eye=null;arrival='';leave(options);options.hidden=true}

      const parent=k=>cells.get(k?.within), ancestors=k=>{const a=[];for(;k;k=parent(k))a.unshift(k);return a};
      const setSelection=(s,focus=true)=>{if(focus)stage.focus({preventScroll:true});seen=s;select(s)};
      function openLayer(l,c=null,k=null,focus=true){cursor=0;if(!tracing)return;quitTravel();pose='solo';layer=l;container=c;chosen=k;setSelection(k?{cell:k}:c?{cell:c,inside:true}:{layer:l,title:l.label},focus)}
      function openCell(k){if(kids.has(k.id)){entryBox=ports.get(k.id)?.getBoundingClientRect();openLayer(layerOf.get(k.id),k)}else if(k===chosen){shell.querySelector('[data-rgx-details]').click()}else openLayer(layerOf.get(k.id),parent(k),k)}
      function up(){stage.focus({preventScroll:true});if(asText){toggleText();return}if(!options.hidden){options.hidden=true;return}if(pose==='solo'&&chosen)openLayer(layer,container);else if(pose==='solo'&&container)openLayer(layer,parent(container));else if(pose==='solo'&&state.only)review.show(`filter:${state.only}`);else home()}
      function describe(k){return [naming(k),k.address,k.text,k.holds&&`Contains ${short(k.holds.total,'member')}`,...new Set((out.get(k.id)||into.get(k.id)||[]).map(l=>`${word(l.state)} at ${l.step.label}${l.rule?' by '+l.rule.label:''}`))].filter(Boolean).join('; ')}
      const totals=new Map();
      function contentCounts(k,adjacent){
        const file=layerOf.get(k.id);if(adjacent===undefined)adjacent=pose==='spread'?step:scene.steps.find(t=>t.from.includes(file.id));
        if(!totals.has(adjacent))totals.set(adjacent,new Map());const cache=totals.get(adjacent);
        if(!cache.has(k)){
          const links=(adjacent?.b===file?into:out).get(k.id)||[];
          const m=counts(links.filter(l=>l.step===adjacent&&!l.step.links[l.slot].outside_elements));
          for(const child of kids.get(k.id)||[])for(const [s,n] of contentCounts(child,adjacent))m.set(s,n+(m.get(s)||0));
          cache.set(k,m);
        }
        return cache.get(k);
      }
      let windowFrame=0,dragWindow=null,pagedSelection=null;
      function moveWindow(id,value,max){
        pagedSelection=chosen;offsets.set(id,clamp(value,0,max));
        if(!windowFrame)windowFrame=requestAnimationFrame(redrawWindows);
      }
      function indexStrip(p,list,w,id){
        const bar=el('div',{class:'fc-index'}),ticks=el('span',{class:'fc-ticks','aria-hidden':true});
        const range=el('input',{type:'range',min:0,max:list.length-w.limit,value:w.start,'aria-label':'Member window'});
        const label=`${w.start+1}–${w.start+w.limit} of ${list.length}`;
        const [{tones,neutral}]=tickBuckets(w.shown,2,contentCounts);
        const outcomes=[tones.size?`${amounts(tones)} ${bandUnit(tones)}`:'',neutral?`No link at this step: ${neutral}`:''].filter(Boolean).join('; ');
        range.setAttribute('aria-valuetext',`${label}: ${outcomes}`);range.dataset.page=w.limit;
        bar.append(ticks,el('span',{},label),range,el('small',{class:'fc-window-note','aria-hidden':true},outcomes));p.append(bar);
        for(const {start,end,tones,neutral} of tickBuckets(list,ticks.clientWidth,contentCounts)){
          const tick=band(tones),names=[...tones].map(([s,n])=>`${word(s)}: ${number(n)} ${unitName(n,linkUnit)}`);
          if(neutral)names.push(`No link at this step: ${neutral}`);
          tick.title=`${start+1}–${end}: ${names.join('; ')}`;ticks.append(tick);
        }
        ticks.style.setProperty('--start',`${100*w.start/list.length}%`);ticks.style.setProperty('--size',`${100*w.limit/list.length}%`);
        range.oninput=()=>moveWindow(id,+range.value,+range.max);
        range.onpointerdown=e=>{
          e.preventDefault();e.stopPropagation();const r=ticks.getBoundingClientRect();
          stage.setPointerCapture(e.pointerId);
          dragWindow={pointer:e.pointerId,move:x=>moveWindow(id,Math.round((x-r.left)*list.length/Math.max(1,r.width)-w.limit/2),+range.max)};
          dragWindow.move(e.clientX);
        };
      }

      const members=(l,c)=>c?(kids.get(c.id)||[]):l.cells.filter(k=>!k.within);
      function rootPlate(l){let c=members(l,null).find(k=>kids.has(k.id));while(c){const list=members(l,c);if(list.length!==1||!kids.has(list[0].id))break;c=list[0]}return c}
      const title=c=>c.label;
      function localName(c){
        const p=parent(c);
        if(!p||!c.label.startsWith(p.label+'.')&&!c.label.endsWith('…'))return c.label;
        const prefix=p.address?.replace(/\/$/,'')+'/';
        return c.address?.startsWith(prefix)&&c.address.slice(prefix.length)||c.label;
      }
      function drawPath(){
        const levels=[null,...ancestors(container),...(chosen?[chosen]:[])];
        const buttons=levels.map((c,i)=>{
          const label=c?localName(c):layer.label,b=el('button',{type:'button',title:`Go to ${label}`,'aria-current':i===levels.length-1?'location':null},label);
          b.onclick=()=>c&&c===chosen?openLayer(layer,parent(c),c):openLayer(layer,c);return b;
        });
        pathbar.append(...buttons);
        if(buttons.length>2&&(pathbar.scrollWidth>pathbar.clientWidth||buttons.some(b=>b.scrollWidth>b.clientWidth))){
          const fold=el('details',{class:'fc-path-fold'},el('summary',{'aria-label':'Enclosing levels',title:'Enclosing levels'},'…'),el('div'));
          buttons[1].before(fold);
          for(const b of buttons.slice(1,-1)){fold.lastChild.append(b);if(pathbar.scrollWidth<=pathbar.clientWidth&&buttons.at(-1).scrollWidth<=buttons.at(-1).clientWidth)break}
        }
      }
      const breakName=text=>text.split(/(?<=[._/:\-])/u).flatMap((part,i)=>i?[el('wbr'),part]:[part]);
      const units=new Set(scene.steps.flatMap(t=>t.links.filter(l=>l.outside_elements||!l.from).map(l=>l.from||l.to)));
      const accountRow=c=>!c.holds&&(units.has(c.id)||kids.has(c.id)&&kids.get(c.id).every(k=>units.has(k.id)));
      function faceLevel(l){let top=members(l,null),level=null;
        // Outside units belong to the account, not the file's containment tree.
        let inside=top.filter(c=>!accountRow(c));
        while(inside.length===1&&kids.has(inside[0].id)){level=inside[0];top=inside=members(l,level)}
        return {level,top}}
      const miniature=(c,at)=>el('span',{'data-member':c.id},icon(kindIcon(c.kind,c.count)),band(contentCounts(c,at)));
      // Reserve the nest above the page and the index only if another row is needed.
      function plateSize(list,depth,ending){
        const rim=depth*2,travelRoom=matchMedia('(pointer:coarse)').matches?48:32;
        const backRoom=ending&&routes(-1).length?travelRoom:4;
        // Measure the actual outcomes (including their glyphs) before allocating the page.
        const endSide=ending?Math.ceil(ending.getBoundingClientRect().width)+10:0;
        const available=W-2*rim-backRoom-Math.max(endSide,ending&&routes(1).length?travelRoom:4);
        const endBelow=!!ending&&(W<590||available<196);
        const count=list.length,room=endBelow?0:clamp(Math.min((W-880)/520,(H-390)/225),0,1);
        // Spend room on additional members before enlarging a sparse page.
        const large=1+room*.45,preferredW=W*((W<590||endBelow)?.88:.56+room*.08);
        const maxW=ending?Math.min(preferredW,endBelow?W-2*rim-8:available):preferredW;
        const tile=room===0?Math.min(270,list.reduce((w,k)=>Math.max(w,title(k).length*7+36),134)):Math.min(290,list.reduce((w,k)=>Math.max(w,advance(title(k),13)+38,k.text?advance(k.text,12)+38:0,k.holds?advance(`${short(k.holds.total,'member')} ${amounts(contentCounts(k))} ${bandUnit(contentCounts(k))}`,12)+50:0),134));
        const index=matchMedia('(pointer:coarse)').matches?50:32,nest=depth?26+depth*2:0;
        const columns=width=>Math.min(Math.max(1,count),Math.max(1,Math.floor((maxW-12)/width)));
        const pageWidth=(cols,type)=>Math.min(maxW,Math.max(196+room*maxW*.63,cols*Math.max(tile,158)*type+16));
        if(ending)ending.style.setProperty('--end-line','none');
        if(endBelow){
          ending.style.width=pageWidth(columns(tile),1)+'px';
          ending.style.maxHeight=Math.max(24,H-nest-134-(routes(1).length?travelRoom:0)-(routes(-1).length?travelRoom:0)-16)+'px';
        }
        const endRoom=endBelow?ending.offsetHeight+6:0,jointRoom=(W<590||endBelow)&&chosen?travelRoom:7;
        const maxH=Math.min(endRoom?H-nest-(routes(-1).length?jointRoom:3)-(routes(1).length?jointRoom:3)-endRoom-8:H-2*(nest+jointRoom),H*(.82+room*.07),560+room*250);
        const type=[large,1+room*.30,1+room*.15].find(t=>t>1&&(42+Math.ceil(count/columns(Math.max(tile,158)*t))*58)*t<=maxH)||1;
        const heading=42*type,cols=columns(type>1?Math.max(tile,158)*type:tile),rows=Math.max(1,Math.ceil(count/cols)),row=58*type;
        const w=Math.min(pageWidth(cols,type),ending&&!endBelow?Math.max(196,W-2*(rim+endSide+travelRoom)):maxW);
        const paged=heading+rows*row>maxH,shown=paged?Math.max(1,Math.floor((maxH-heading-index)/row)):rows;
        const availableH=Math.min(endBelow?H-nest-endRoom-(routes(-1).length?travelRoom:4)-(routes(1).length?travelRoom:4)-8:H-nest-2*jointRoom,H*.84);
        // Linked values need room to keep their screen position through a turn.
        const h=chosen&&(routes(-1).length||routes(1).length)?Math.min(availableH,maxH,Math.max(heading+shown*row+(paged?index:0),room*H*.47)):availableH;
        return {w,h,cols,capacity:shown*cols,nest,rim,type,endBelow,endRoom,endSide,backRoom};
      }
      function memberPort(id,visible){for(let k=cells.get(id);k;k=parent(k))if(visible.has(k.id))return k.id}
      function page(l,p,c,list,plate,moving=false){
        const outside=new Set();
        if(pose==='spread'&&l===step.b){
          const source=new Map([...panels.get(step.a).querySelectorAll('.fc-tile')].map((b,i)=>[b.dataset.id,i]));
          const target=new Set(list.map(k=>k.id)),rank=new Map();
          for(const link of step.own){const to=memberPort(link.to,target);if(!to||!link.from)continue;
            const from=memberPort(link.from,source);if(from)rank.set(to,Math.min(rank.get(to)??Infinity,source.get(from)));else outside.add(to)}
          for(const id of rank.keys())outside.delete(id);
          const order=id=>rank.get(id)??(outside.has(id)?source.size+1:source.size);
          list=[...list].sort((a,b)=>order(a.id)-order(b.id));
        }
        const header=el('strong',{class:'fc-heading'},c?pose==='solo'?localName(c):`${l.label}: ${title(c)}`:l.label),grid=el('ol',{class:'fc-grid','aria-label':`${l.label}, ${c?title(c):'top level'} members`});
        leave(p);p.replaceChildren(header,grid);ports.set(l.id,header);
        const solo=pose==='solo',id=solo?c?.id||l.id:`${step.id}/${l.id}`,cols=solo?plate.cols:phone?Math.max(1,Math.floor((slots.get(l).w-16)/125)):1;
        const rowSpace=slots.get(l).h-42,indexSpace=matchMedia('(pointer:coarse)').matches?50:32;
        const rows=Math.max(1,Math.floor((rowSpace-(Math.ceil(list.length/cols)*44>rowSpace?indexSpace:0))/44));
        const w=plateWindow(list,offsets.get(id)||0,solo?plate.capacity:cols*rows,moving||pagedSelection===chosen?null:chosen?.id);
        grid.style.setProperty('--cols',cols);
        if(solo){offsets.set(id,w.start);
          const levels=c?[null,...ancestors(parent(c))]:[];
          for(const [j,k] of levels.entries()){
            const label=k?localName(k):l.label,action=`Level ${j+1}: Go to ${label}`,level=levels.length-j;
            const button=el('button',{type:'button',tabindex:'-1',title:action,'aria-label':action},advance(label,12)+12<=plate.w/levels.length?label:String(j+1));
            const frame=el('div',{class:'fc-ancestor'},button);
            frame.style.setProperty('--level',level);button.style.left=`calc(${100*j/levels.length}% + 2px)`;
            frame.onclick=()=>openLayer(l,k);p.insertBefore(frame,header);
          }
        }
        const names=new Set(),duplicates=new Set();for(const k of list){if(names.has(k.label))duplicates.add(k.label);names.add(k.label)}
        for(const k of w.shown){
          const m=contentCounts(k),label=describe(k),detail=k.holds?null:k.count>1?`× ${number(k.count)}`:solo&&k.text!==title(k)?k.text:null;
          const summary=k.holds?el('span',{class:'fc-counts',title:`Contains ${short(k.holds.total,'member')}`},icon(kindIcon(k.kind,k.count)),`${short(k.holds.total,'member')}`,...[...m].flatMap(([s,n])=>[icon(MARK[s]),number(n)]),m.size?' '+bandUnit(m):null):null;
          const btn=el('button',{type:'button',class:'fc-tile','data-id':k.id,title:label,'aria-label':[label,m.size?`${amounts(m)} ${bandUnit(m)}`:''].filter(Boolean).join('; ')},icon(kindIcon(k.kind,k.count)),el('span',{class:'fc-name'},el('strong',{},...breakName(solo?localName(k):title(k))),duplicates.has(k.label)?el('span',{class:'fc-kind'},', '+k.kind):null),detail?el('small',{},detail):null,summary,k.holds&&m.size?band(m):null);
          btn.captionParts=[solo?localName(k):title(k),k.kind,k.holds?`${short(k.holds.total,'member')}`:detail,m.size?`${amounts(m)} ${bandUnit(m)}`:''].filter(Boolean);
          if(outside.has(k.id)){btn.captionParts.push('Source outside this window');btn.dataset.outside='';btn.setAttribute('aria-description','Source outside this window');btn.title+=', Source outside this window'}
          btn.toggleAttribute('data-current',chosen===k);btn.dataset.tones=[...m.keys()].join(' ');btn.onclick=()=>openCell(k);grid.append(el('li',{},btn));ports.set(k.id,btn)}
        if(tracing&&w.limit<list.length)indexStrip(p,list,w,id);
        if(solo){const card=shell.querySelector('.rgx-selection'),restore=card.querySelector('.fc-restore');leave(restore);restore?.remove();
          const at=chosen?list.indexOf(chosen):-1;if(at>=0&&!w.shown.includes(chosen)){
            const restore=el('button',{type:'button',class:'fc-restore'},`Show ${chosen.label}, member ${at+1} of ${list.length}`);
            restore.onclick=()=>{moveWindow(id,at,list.length-w.limit);stage.focus({preventScroll:true})};card.querySelector(':scope > span').append(restore);
          }}
        if(!tracing&&step)grid.replaceChildren(el('li',{},lines(l).join(', ')),el('li',{},step.headline?`${number(step.headline.value)} of ${number(step.headline.of)} ${unitName(step.headline.of,step.headline.unit)}`:OUTCOME[step.outcome]));
      }
      function redrawWindows(){
        windowFrame=0;if(!dialog.open||!review.spatial()||asText||pose==='strip')return;
        const pages=pose==='spread'?[step.a,step.b].filter(Boolean):[layer];
        const oldCursor=entries()[cursor],oldId=oldCursor?.dataset.id,focused=document.activeElement.closest('.fc-index')?.closest('.fc-panel');
        for(const l of pages){
          const p=panels.get(l);for(const n of p.querySelectorAll('.fc-tile'))ports.delete(n.dataset.id);
          const c=pose==='solo'?container:rootPlate(l),list=members(l,c);
          page(l,p,c,list,plate,true);
        }
        if(pose==='spread'){
          ink.replaceChildren();wires.length=0;bindSpread();
        }else if(chosen){
          for(const wire of wires)for(const side of ['a','b']){
            const id=wire[side].dataset.id;if(id&&ports.has(id))wire[side]=ports.get(id);
          }
        }else{
          ink.replaceChildren();wires.length=0;soloWires();
        }
        const buttons=entries();for(const [i,b] of buttons.entries()){b.tabIndex=-1;b.id=`${root.id}~member-${i}`}
        const same=oldId?buttons.findIndex(b=>b.dataset.id===oldId):-1;cursor=same>=0?same:clamp(cursor,0,Math.max(0,buttons.length-1));markCursor();
        focused?.querySelector('.fc-index input')?.focus({preventScroll:true});
        if(oldId&&buttons[cursor]?.dataset.id!==oldId)live.textContent=buttons[cursor]?.title||'';
        paint();fitWords();tint();
      }
      function soloWires(){
        for(const n of panels.get(layer).querySelectorAll('.fc-tile'))for(const link of [...out.get(n.dataset.id)||[],...into.get(n.dataset.id)||[]])
          ribbon(ports.get(link.from),ports.get(link.to),link.state,link.count,`${link.step.label}: ${name(link)}, ${number(link.count)} ${unitName(link.count,linkUnit)}`);
      }
      function ribbon(a,b,state,count,label){if(!a||!b)return;const path=svg('path',{'data-rgx-tone':state,'stroke-width':Math.min(a.matches('.fc-tile')||b.matches('.fc-tile')?3:6,1+Math.log2(1+count)),fill:'none'},svg('title',{},label));ink.append(path);wires.push({a,b,path})}
      function paint(){const r=ink.getBoundingClientRect(),cache=new Map(),bounds=n=>{if(!cache.has(n))cache.set(n,n.getBoundingClientRect());return cache.get(n)};
        const centers=slats.map(({port})=>bounds(port));
        for(const [i,{slat,g}] of slats.entries()){
          slat.style.setProperty('--far',clamp(-g.z/2200,0,.36));
          slat.style.left=clamp(centers[i].x-r.x,14,W-14)+'px';slat.style.top=clamp(centers[i].y-r.y,14,H-14)+'px';
        }
        // Leave grid tiles along their gutters, not across the names on intervening tiles.
        const port=(node,dir)=>{const b=bounds(node),p=node.closest('.fc-panel'),tile=node.matches('.fc-tile');
          const x=b.x-r.x+b.width*(phone?.5:(1+dir)/2),y=b.y-r.y+b.height*(phone?(1+dir)/2:.5);
          if(phone&&node.matches('.fc-heading')){const f=bounds(p),edge=(dir>0?f.bottom:f.top)-r.y;return [f.right-r.x-4,edge,f.right-r.x-4,edge]}
          if(!tile)return [x,y,x,y];
          const face=bounds(p);
          return phone?[b.right-r.x+2,y,b.right-r.x+2,(dir>0?face.bottom:face.top)-r.y]:[x,b.bottom-r.y+2,(dir>0?face.right:face.left)-r.x,b.bottom-r.y+2]};
        for(const {a,b} of wires)for(const node of [a,b])if(node.isConnected){bounds(node);const p=node.closest('.fc-panel');if(p)bounds(p)}
        for(const wire of wires){const a=wire.a.hidden&&wire.a.peerCount||wire.a,b=wire.b.hidden&&wire.b.peerCount||wire.b,path=wire.path;if(!a.isConnected||!b.isConnected||a.hidden||b.hidden){path.removeAttribute('d');continue}const A=bounds(a),B=bounds(b),d=phone?Math.sign(B.y-A.y):Math.sign(B.x-A.x);
          const [u,v,x,y]=port(a,d),[U,V,X,Y]=port(b,-d),m=(x+X)/2,n=(y+Y)/2;
          if(stage.dataset.flight&&[[u,v],[U,V]].some(([x,y])=>x<1||x>W-1||y<1||y>H-1)){path.removeAttribute('d');continue}
          path.setAttribute('d',`M${u} ${v}L${x} ${y}`+(phone?`C${x} ${n} ${X} ${n}`:`C${m} ${y} ${m} ${Y}`)+` ${X} ${Y}L${U} ${V}`)}
      }
      let bindSpread;
      function outcomes(step){
        if(tracing)return endMarks(accounts.get(step),cells,scene.listing?.mode==='complete');
        const groups=new Map();for(const l of step.own)push(groups,l.state,l);
        return [...groups].map(([state,rows])=>{const count=rows.reduce((n,l)=>n+l.count,0);
          return {state,section:'',rows,count,label:`${word(state)}: ${short(count,'rule application')}`}});
      }
      function outcomeChoice(step,{section,state,label,rows,ends}){
        return {step,title:label,outcome:`${section}:${state}`,content:rows?rows.map(l=>`${name(l)}: ${short(l.count,'application')}`):
          ends.map(({link:l})=>el('button',{'data-rgx-go':l.from||l.to},cells.get(l.from||l.to).label))};
      }
      function outcome(step,key){const mark=outcomes(step).find(m=>`${m.section}:${m.state}`===key);return mark&&outcomeChoice(step,mark)}
      function spreadWires(){const spine=el('div',{class:'fc-spine'});joints.append(spine);
        if(!step.b){const g=slots.get(step.a);spine.style.transform=phone?'translateX(-50%)':'translateY(-50%)';spine.style[phone?'top':'left']=(phone?H/2+g.y+g.h/2+6:W/2+g.x+g.w/2+6)+'px'}
        const marks=outcomes(step),choose=mark=>{state.details=true;select(outcomeChoice(step,mark))};
        if(!tracing){const target=ports.get(step.b?.id);
          for(const mark of marks){const {state:tone,count:n,label}=mark,b=el('button',{type:'button',title:label,'aria-label':label,'data-rgx-tone':tone},icon(MARK[tone]),number(n));
            b.onclick=()=>choose(mark);spine.append(b);ribbon(ports.get(step.a.id),b,tone,n,label);if(target&&tone==='mapped')ribbon(b,target,tone,n,label)}return}
        const port=id=>memberPort(id,ports)||layerOf.get(id)?.id;
        const sourceLinks=[],endPorts=new Map();for(const mark of marks){const {section,state:tone,ends,amount,label}=mark;
          const first=amount.split(' ',1)[0],b=el('button',{type:'button','data-rgx-tone':tone,'data-section':section,title:label,'aria-label':label},el('span',{class:'fc-amount'},icon(MARK[tone]),first),amount.slice(first.length));spine.append(b);
          b.onclick=()=>choose(mark);
          for(const {link} of ends)endPorts.set(link,section==='source'?b:null);
        }
        const terminal=[];
        for(const l of step.own){const raw=step.links[l.slot];if(!endPorts.has(raw))sourceLinks.push(l);else if(endPorts.get(raw))terminal.push([l,endPorts.get(raw)])}
        const loose=el('span',{class:'fc-unpaired',title:'No counterpart listed at this step'},'No listed counterpart');spine.append(loose);
        bindSpread=()=>{
          const linked=new Set(step.own.filter(l=>l.from).map(l=>port(l.from)));
          const unmatched=[...panels.get(step.a).querySelectorAll('.fc-tile')].filter(b=>!linked.has(b.dataset.id));
          loose.hidden=!unmatched.length;
          for(const b of unmatched)ribbon(b,loose,null,0,`${b.title}: no counterpart listed at ${step.label}`);
          for(const [l,b] of terminal)ribbon(ports.get(port(l.from)),b,l.state,l.count,`${word(l.state)}, ${number(l.count)} ${unitName(l.count,linkUnit)}`);
          for(const g of foldBundles(sourceLinks,port))ribbon(ports.get(g.a),ports.get(g.b),g.state,g.count,[word(g.state),g.rule?.label,`${number(g.count)} ${unitName(g.count,linkUnit)}`].filter(Boolean).join(', '));
        };bindSpread();
        if(state.rules){const names=[...new Set(step.own.map(l=>l.rule?.label).filter(Boolean))];if(names.length){const b=el('button',{type:'button',title:names.join('; '),'aria-label':'Rules at '+step.label},icon('rule-names'),names.length);b.onclick=()=>{leave(options,b);options.hidden=false;options.replaceChildren(...names.map(n=>el('div',{},n)))};spine.append(b)}}
      }
      function hideTool(button,hidden){if(hidden&&button===document.activeElement)stage.focus({preventScroll:true});button.hidden=hidden}
      function reset(){cursor=0;quitTravel();pose='strip';layer=container=chosen=null;filter=null;seen=null}
      function home(){if(bars.tools.contains(document.activeElement))stage.focus({preventScroll:true});reset();setStepFilter('');state.selection=null;review.filter()}
      function placeEnding(ending,count){
        const g=slots.get(layer),y=H/2+g.y,right=W/2+g.x+g.w/2+ancestors(container).length*2;
        const travel=joints.querySelector('.fc-travel[data-follow="1"]');
        const bottom=phone?Math.max(y+g.h/2,travel?travel.offsetTop+travel.offsetHeight/2:0)+4:0;
        const ceiling=count&&!phone?count.offsetTop-count.offsetHeight/2-4:H-3;
        if(!phone)ending.style.maxWidth=Math.min(Math.max(W*.23,plate.endSide-10),W-right-10)+'px';
        ending.style.maxHeight=Math.max(1,ceiling-bottom-3)+'px';
        const h=ending.offsetHeight;
        ending.style.left=(phone?W/2+g.x:right+6+ending.offsetWidth/2)+'px';
        ending.style.top=(phone?bottom+h/2:clamp(y,h/2+3,ceiling-h/2))+'px';
        ending.tabIndex=ending.scrollHeight>ending.clientHeight?0:-1;
      }
      function fitWords(){const frame=stage.getBoundingClientRect();
        const intersects=(a,b)=>a.left<b.right+2&&a.right+2>b.left&&a.top<b.bottom+2&&a.bottom+2>b.top;
        const inside=r=>r.left>=frame.left+1&&r.right<=frame.right-1&&r.top>=frame.top+1&&r.bottom<=frame.bottom-1;
        const front=[...world.querySelectorAll('.fc-panel:not(.fc-wing),.fc-ancestor')].map(n=>n.getBoundingClientRect());
        for(const p of panels.values()){const r=p.getBoundingClientRect();p.style.visibility=p.classList.contains('fc-wing')&&(!inside(r)||Math.min(r.width,r.height)<20||front.some(b=>intersects(b,r)))?'hidden':''}
        for(const n of joints.querySelectorAll('span.fc-stop')){n.hidden=false;const r=n.getBoundingClientRect();n.hidden=!inside(r)||front.some(b=>intersects(b,r))}
        for(const b of joints.querySelectorAll('.fc-more-peers')){leave(b);b.remove()}
        const fixed=[...joints.querySelectorAll('.fc-stop:not([hidden]),.fc-travel,.fc-joint,.fc-spine button')].map(n=>n.getBoundingClientRect());
        const available=r=>inside(r)&&![...fixed,...front].some(b=>intersects(r,b));
        for(const {slat} of slats){slat.hidden=false;slat.style.marginTop='';slat.querySelector('strong').hidden=false}
        // Reserve the largest possible count beside each travel control before placing names.
        const counters=new Map();
        for(const travel of joints.querySelectorAll('.fc-travel')){
          const d=Number(travel.dataset.follow),more=el('button',{type:'button',class:'fc-more-peers'},`+${number(slats.length)}`);
          joints.append(more);more.style.top=phone?travel.style.top:clamp(travel.offsetTop-travel.offsetHeight/2-more.offsetHeight/2-3,more.offsetHeight/2+2,H-more.offsetHeight/2-2)+'px';
          const x=travel.offsetLeft+(phone?travel.offsetWidth/2+more.offsetWidth/2+3:d*Math.max(0,(more.offsetWidth-travel.offsetWidth)/2));
          more.style.left=clamp(x,more.offsetWidth/2+2,W-more.offsetWidth/2-2)+'px';fixed.push(more.getBoundingClientRect());counters.set(d,more);
        }
        const ending=joints.querySelector('.fc-end-plate');
        if(ending){placeEnding(ending,counters.get(1));fixed.push(ending.getBoundingClientRect())}
        for(const tag of joints.querySelectorAll('.fc-rule')){const b=tag.getBoundingClientRect();tag.hidden=!available(b);if(!tag.hidden)fixed.push(b)}
        const faces=slats.map(({slat})=>slat.getBoundingClientRect());
        for(const [i,{slat}] of slats.entries()){
          let b=faces[i],show=available(b);
          if(!show&&!phone&&H>390){
            for(const dy of [-1,1,-2,2]){slat.style.marginTop=dy*(b.height+4)+'px';b=slat.getBoundingClientRect();if(available(b)){show=true;break}}
            if(!show)slat.style.marginTop='';
          }
          slat.querySelector('strong').hidden=!show;
          slat.hidden=!show;if(show)fixed.push(b);
        }
        for(const travel of joints.querySelectorAll('.fc-travel')){
          const d=Number(travel.dataset.follow),missing=slats.filter(peer=>peer.slat.hidden&&peer.direction===d);
          const more=counters.get(d);if(!missing.length){more.remove();continue}
          const label=`${short(missing.length,'more counterpart')}: ${missing.length===1?destination(missing[0].slat.dataset.id):`choose ${direction(d)}`}`;
          more.ariaLabel=more.title=label;more.textContent=`+${number(missing.length)}`;
          more.onclick=()=>choose(label,missing,peer=>peer.slat.title,peer=>arrive(peer.slat.dataset.id));
          for(const {slat} of missing)slat.peerCount=more;
        }
        for(const tile of world.querySelectorAll('.fc-tile,.fc-cover')){
          const optional=[...tile.querySelectorAll('.fc-mini,.fc-band,.fc-counts,small,.fc-kind,.fc-total')];
          for(const n of optional)n.hidden=false;
          for(const sel of ['.fc-mini','.fc-band','.fc-counts','small','.fc-kind','.fc-total']){
            if(tile.scrollHeight<=tile.clientHeight+(plate?.endBelow?0:1)&&tile.scrollWidth<=tile.clientWidth+1)break;
            const n=tile.querySelector(sel);if(n)n.hidden=true;
          }
        }
        if(pose==='strip'&&world.querySelector('.fc-mini[hidden]'))for(const mini of world.querySelectorAll('.fc-mini'))mini.hidden=true;
        for(const label of world.querySelectorAll('.fc-tile small,.fc-heading')){
          label.style.visibility='';const face=label.closest('.fc-tile,.fc-cover,.fc-panel'),r=face.getBoundingClientRect();
          const range=document.createRange();range.selectNodeContents(label);const b=range.getBoundingClientRect();
          if(b.width&&(b.left<Math.max(frame.left,r.left)-.6||b.right>Math.min(frame.right,r.right)+.6||b.top<Math.max(frame.top,r.top)-.6||b.bottom>Math.min(frame.bottom,r.bottom)+.6||fixed.some(mark=>intersects(b,mark))))label.style.visibility='hidden';
        }
        paint();
      }
      let transition,paintFrame=0;
      function animate(previous,fromPose){cancelAnimationFrame(motion);delete stage.dataset.flight;
        const destination=[pose,step?.id,layer?.id,container?.id,chosen?.id].join('|');
        const running=transition?.destination===destination?transition:null;if(running){previous=running.previous;fromPose=running.fromPose}transition=null;
        if(!previous||still()||fromPose===pose&&!entryBox&&!eye&&![...slots].some(([l,g])=>previous.get(l)?.r!==g.r||previous.get(l)?.t!==g.t)){paint();return}
        const begin=running?.begin??performance.now(),held=eye&&ports.get(chosen?.id)?.cloneNode(true);if(held){held.className='fc-tile fc-held';held.removeAttribute('data-id');held.removeAttribute('id');held.inert=true;held.tabIndex=-1;held.setAttribute('aria-hidden','true');Object.assign(held.style,{left:eye.x+'px',top:eye.y+'px',width:eye.w+'px',height:eye.h+'px'});joints.append(held)}transition={begin,previous,fromPose,destination};stage.dataset.flight=eye?'turn':entryBox?'enter':'fold';function tick(now){const t=clamp((now-begin)/340,0,1),f=t*t*(3-2*t);
          for(const [l,to] of slots){const from=previous.get(l)||to,g={};for(const k of Object.keys(to))g[k]=from[k]+(to[k]-from[k])*f;if(fromPose==='strip'&&pose==='spread'&&(l===step.a||l===step.b))g.r+=(l===step.a?-1:1)*18*Math.sin(Math.PI*t);face(panels.get(l),g)}
          const frame=stage.getBoundingClientRect();for(const p of panels.values()){const r=p.getBoundingClientRect();p.style.visibility=r.left<frame.left||r.top<frame.top||r.right>frame.right||r.bottom>frame.bottom?'hidden':''}
          paint();
          if(t<1)motion=requestAnimationFrame(tick);else {transition=null;delete stage.dataset.flight;held?.remove();paint();fitWords()}}tick(performance.now())
      }
      function face(node,g){Object.assign(node.style,{width:g.w+'px',height:g.h+'px',transform:`translate3d(${g.x}px,${g.y}px,${g.z}px) rotate${phone?'X':'Y'}(${g.r}deg) rotate${phone?'Y':'X'}(${g.t}deg) translate(-50%,-50%)`});node.style.setProperty('--unturn',-g.r+'deg')}
      function pickStep(t){stage.focus({preventScroll:true});if(flat()){full.button.click();return}filter=null;setStepFilter(t.id);review.filter()}
      function stepFacts(t){const m=sourceBands.get(t);return m.size?`${t.label}: ${amounts(m)} ${t.scope&&t.totals?'of '+number(t.scope.measured)+' '+unitName(t.scope.measured,t.scope.universe):bandUnit(m)}`:''}
      function cover(l,p){const {step:t,counts:m,facts}=covers.get(l),{level,top}=faceLevel(l);
        const entries=top.map(c=>`${c.label}, ${number(c.holds?.total??c.count)} ${unitName(c.holds?.total??c.count,c.holds?'members':c.kind||'units')}`);
        const subject=level?level.label:'File',label=[l.label,facts,...lines(l),`${subject}: ${number(top.length)} ${top.length===1?'entry':'entries'}`,entries.join('; ')].filter(Boolean).join(', ');
        const mini=el('span',{class:'fc-mini','aria-hidden':true});
        const b=el(tracing?'button':'div',{type:tracing?'button':null,class:'fc-cover',title:label,'aria-label':label},el('strong',{},l.label),el('span',{class:'fc-total'},lines(l)[0]||''),m?.size?band(m,facts):null,mini);
        const unit=m?bandUnit(m,t?.scope?.universe||linkUnit):linkUnit;
        if(t&&m.size)b.compactBand={step:t.label,counts:m,unit};
        const measured=t&&m.size?`${t.label}: ${amounts(m)} ${unit}`:facts;
        b.captionParts=[l.label,measured,lines(l)[0],`${subject}: ${number(top.length)} ${top.length===1?'entry':'entries'}`].filter(Boolean);
        if(tracing)b.onclick=()=>soloFits()?openLayer(l):full.button.click();p.replaceChildren(b);
        return {mini,top,at:m?.size?t:null,l};
      }
      function fillCovers(faces){
        // Share spare height between ranks before deciding which form the entire chain can carry.
        if(phone&&faces.some(f=>f.mini.clientHeight<21)){
          const ranks=new Map();for(const {l,mini} of faces){const g=slots.get(l);ranks.set(l.rank,Math.min(ranks.get(l.rank)??Infinity,mini.clientHeight-21))}
          const need=[...ranks.values()].reduce((a,n)=>a-Math.min(0,n),0),spare=[...ranks.values()].reduce((a,n)=>a+Math.max(0,n),0);
          if(need&&spare>=need){let shift=0;for(const [rank,room] of [...ranks].sort(([a],[b])=>a-b)){
            const dh=room<0?-room:-need*room/spare;for(const {l} of faces)if(l.rank===rank){const g=slots.get(l);g.h+=dh;g.y+=shift+dh/2;face(panels.get(l),g)}shift+=dh;
          }}
        }
        const h=Math.min(...faces.map(f=>f.mini.clientHeight)),marks=h<29;
        for(const {mini,top,at} of faces){if(h<21)continue;
          const cols=Math.max(1,Math.min(top.length,Math.floor(mini.clientWidth/45))),rows=Math.floor((mini.clientHeight+3)/32);
          mini.toggleAttribute('data-marks',marks);mini.style.setProperty('--cols',cols);
          for(const c of top.slice(0,marks?Math.floor((mini.clientWidth+3)/19):rows*cols))mini.append(miniature(c,at));
        }
      }
      function joint(t){const a=slots.get(t.a),b=t.b&&slots.get(t.b),g=phone?'y':'x',extent=phone?'h':'w';
        const parallel=!b&&scene.steps.some(s=>s!==t&&s.a===t.a&&s.b);
        const across=(phone?a.x:a.y)+(parallel?(phone?a.w:a.h)*.4:0);
        const share=stepShare(t),label=[`${t.label}: ${OUTCOME[t.outcome]}`,share&&`${number(share.value)} of ${number(share.of)} ${unitName(share.of,share.unit)}`,stepFacts(t),accounts.get(t).note].filter(Boolean).join(', ');
        const btn=el('button',{type:'button',class:'fc-joint','data-step':t.id,title:label,'aria-label':label,'data-rgs-outcome':t.outcome},icon(t.outcome),share?`${number(share.value)}/${number(share.of)}`:null);
        btn.captionParts=[t.label,share&&`${number(share.value)}/${number(share.of)} ${unitName(share.of,share.unit)}`,OUTCOME[t.outcome]].filter(Boolean);joints.append(btn);
        const hw=btn.offsetWidth/2,hh=btn.offsetHeight/2,tip=b?(a[g]+a[extent]/2+b[g]-b[extent]/2)/2:a[g]+a[extent]/2+(phone?hh:hw)+3;
        const x=clamp(W/2+(phone?across:tip),hw,W-hw),y=clamp(H/2+(phone?tip:across),hh,H-hh);Object.assign(btn.style,{left:x+'px',top:y+'px'});btn.onclick=()=>pickStep(t);
        for(const l of [...t.from.map(id=>layers.get(id)),t.b].filter(Boolean)){const s=slots.get(l),cx=W/2+s.x,cy=H/2+s.y;
          if(l.place==='support'){const side=phone?Math.sign(a.x-s.x):Math.sign(a.y-s.y);
            const edge=phone?cx+side*s.w/2:cy+side*s.h/2,aisle=edge+side*3;
            ink.append(svg('polyline',{class:'fc-feed',points:phone?`${edge},${cy} ${aisle},${cy} ${aisle},${y} ${x-side*hw},${y}`:`${cx},${edge} ${cx},${aisle} ${x},${aisle} ${x},${y-side*hh}`}))}
          else {const dx=x-cx,dy=y-cy,ratio=Math.min(s.w/2/Math.abs(dx),s.h/2/Math.abs(dy),1),end=Math.min(hw/Math.abs(dx),hh/Math.abs(dy),1);ink.append(svg('line',{x1:cx+dx*ratio,y1:cy+dy*ratio,x2:x-dx*end,y2:y-dy*end}))}}}
      function tint(){for(const wire of ink.querySelectorAll('path:not([data-rgx-tone])'))wire.toggleAttribute('data-rgx-dim',!!state.highlight);for(const n of stage.querySelectorAll('[data-rgx-tone],[data-tones]'))n.toggleAttribute('data-rgx-dim',!!state.highlight&&!(n.dataset.tones??n.dataset.rgxTone).split(' ').includes(state.highlight))}
      const soloFits=()=>!flat()||W>=590&&H>=200;
      const flat=()=>!single&&!shell.closest('[data-rg-full],[data-rgx-room]')&&flatFit(shell.clientWidth,shell.clientHeight);
      function sync(){if(!dialog.open||!review.spatial())return;cancelAnimationFrame(windowFrame);windowFrame=0;
        if(asText!==state.textMode){
          asText=state.textMode;const toggle=bars.tools.querySelector('[data-rgx-chain-text]');
          leave(asText?stage:text,toggle.checkVisibility()?toggle:shell.querySelector('.rgx-more'));
          for(const b of bars.tools.children)if(b!==toggle){if(asText)leave(b,toggle);b.hidden=asText}
          stage.hidden=asText;text.hidden=!asText;text.replaceChildren(...asText?[listing(false)]:[]);toggle.setAttribute('aria-pressed',String(asText));
        }
        if(asText)return;W=stage.clientWidth;H=stage.clientHeight;if(!W||!H)return;
        leave(world);leave(joints);leave(pathbar);leave(options);
        const previous=slots,fromPose=stage.dataset.pose,oldSlats=new Set(slats.map(s=>s.slat.dataset.id));
        if(filter!==state.only){quitTravel();filter=state.only;step=scene.steps.find(t=>t.id===filter)||single;layer=container=chosen=null;seen=state.selection}
        if(seen!==state.selection){quitTravel();seen=state.selection;chosen=seen?.cell||null;if(chosen&&tracing){layer=layerOf.get(chosen.id);container=parent(chosen);pose='solo'}}
        pose=layer&&soloFits()?'solo':flat()?'strip':step?'spread':'strip';
        pathbar.classList.toggle('fc-answer',pose==='spread');
        shell.toggleAttribute('data-rgx-inside',pose==='solo');
        pathbar.textContent=pose==='solo'?'':pose==='spread'?`${step.label}, ${OUTCOME[step.outcome]}, ${accounts.get(step).note}`:`${short(scene.steps.length,'step')}, ${short(scene.layers.length,'artifact')}`;
        if(pose==='solo'||pose==='spread'&&(!single||state.only)){const back=toolIcon('Up','up',{'data-rgx-up':true});pathbar.prepend(back)}
        if(pose==='solo')drawPath();
        H=stage.clientHeight;
        if(size!==`${W}:${H}`){
          const frame=stage.getBoundingClientRect(),[oldW,oldH]=size.split(':').map(Number);
          // The selection row can change the stage height during a turn. Preserve
          // the viewport point for that refit; a different frame starts centred.
          if(eye&&oldW===W&&Math.abs(oldH-H)<48){
            eye.x=clamp(eye.screenX-frame.left,24,W-24);eye.y=clamp(eye.screenY-frame.top,24,H-24);
          }else eye=null;
          entryBox=null;size=`${W}:${H}`;
        }
        joints.replaceChildren();const stops=new Map();let ending=null;
        for(const l of pose==='solo'?endings():[]){
          const label=endLabel(l);if(stops.has(label))continue;
          if(!ending){ending=el('section',{class:'fc-end-plate','aria-label':'Recorded outcomes'});joints.append(ending);
            // Let the browser scroll this region, even when the drawing owns input.
            ending.addEventListener('wheel',readingWheel,{passive:false});
            for(const type of ['keydown','pointerdown'])ending.addEventListener(type,e=>e.stopPropagation())}
          const line=el('div',{'data-rgx-tone':l.state},icon(MARK[l.state]),el('strong',{},...breakName(label)));ending.append(line);stops.set(label,line);
        }
        plate=pose==='solo'?plateSize(members(layer,container),ancestors(container).length,ending):null;
        stage.style.setProperty('--fc-type',plate?.type||1);
        ({slots,phone,D}=foldLayout(scene,W,H,pose,layer,step,plate,jointGap,matchMedia('(pointer:coarse)').matches));camera.distance=D;lens.style.perspective=`${D}px`;stage.dataset.pose=pose;stage.dataset.axis=phone?'vertical':'horizontal';
        if(plate&&!eye)for(const g of slots.values())g.y+=(plate.nest-plate.endRoom)/2*(1-g.z/D);
        ink.replaceChildren();ports.clear();wires.length=slats.length=0;options.hidden=true;
        const marked=counterparts(pose==='solo'?chosen||container:null,out,into,cells);
        // Build the source ports before ranking the facing page, regardless of file order.
        const order=pose==='spread'?[step.a,...scene.layers.filter(l=>l!==step.a)]:scene.layers;
        const coversHere=[];for(const l of order){const p=panels.get(l),wing=pose==='solo'?l!==layer:pose==='spread'&&l!==step.a&&l!==step.b;
          p.classList.remove('fc-edge-on');p.classList.toggle('fc-wing',wing);p.setAttribute('aria-label',`${l.label} contents`);p.setAttribute('aria-hidden',String(wing));p.style.setProperty('--far',clamp(-slots.get(l).z/1200,0,.65));face(p,slots.get(l));
          if(wing){const k=(out.get(container?.id)||[]).map(x=>cells.get(x.to)).concat((into.get(container?.id)||[]).map(x=>cells.get(x.from))).find(k=>k&&layerOf.get(k.id)===l);
            const side=el('div',{class:'fc-wing-marks'}),inside=k&&kids.has(k.id)?k:parent(k)||faceLevel(l).level;
            for(const c of members(l,inside).slice(0,6)){const mark=miniature(c);side.append(mark);if(pose==='solo'&&!chosen&&Math.abs(l.rank-layer.rank)===1)ports.set(c.id,mark)}p.replaceChildren(side);
            const far=phone&&Math.abs(l.rank-(layer||step?.a).rank)>1;p.classList.toggle('fc-edge-on',far);
            const peers=[...marked.ids].filter(id=>chosen&&layerOf.get(id)===l);for(const [i,id] of peers.entries()){const k=cells.get(id),g=slots.get(l);
              // A counterpart is a whole face (glyph, name and backing). Its port stays on the wing.
              const label=`Go to ${destination(id)}, ${k.address||id}`;
              const port=el('i',{class:'fc-port','aria-hidden':true}),slat=el('button',{type:'button',class:'fc-facing','data-id':id,title:label,'aria-label':label},icon(kindIcon(k.kind,k.count)),el('strong',{},title(k)));
              slat.onclick=()=>arrive(id);
              port.style.top=`${(i+1)*100/(peers.length+1)}%`;p.append(port);joints.append(slat);slats.push({port,slat,g,direction:marked.forward.has(id)?1:-1});ports.set(id,slat)}
          }
          else if(pose==='strip')coversHere.push(cover(l,p));
          else {const c=pose==='solo'?container:rootPlate(l);page(l,p,c,members(l,c),plate)}}
        if(coversHere.length)fillCovers(coversHere);
        if(pose==='solo'&&!chosen)soloWires();
        if(pose==='solo'&&chosen){
          const current=ports.get(chosen.id);if(ending||eye&&current){const p=panels.get(layer);
            const delta=eye&&current?travelAnchor(eye,box(current)):{x:0,y:0};
            {
              const room=(matchMedia('(pointer:coarse)').matches?44:28)+2;
              const rect=p.getBoundingClientRect(),top=stage.getBoundingClientRect().top;
              const rim=Math.min(rect.top,...[...p.querySelectorAll('.fc-ancestor')].map(n=>n.getBoundingClientRect().top));
              delta.y=clamp(delta.y,top+(phone&&routes(-1).length?room:2)-rim,top+H-plate.endRoom-(phone&&routes(1).length?room:3)-rect.bottom);
              const left=stage.getBoundingClientRect().left;delta.x=clamp(delta.x,left+plate.rim+(phone?4:plate.backRoom)-rect.left,left+W-plate.rim-(ending&&!phone?plate.endSide:4)-rect.right);
            }
            for(const [l,g] of slots){g.x+=delta.x*(1-g.z/D);g.y+=delta.y*(1-g.z/D);face(panels.get(l),g)}}
          for(const l of marked.edges){let a=ports.get(l.from),b=ports.get(l.to);if(stops.has(endLabel(l))&&l.from===chosen.id&&!l.to)b=stops.get(endLabel(l));
            else if(!l.from||!l.to){const p=panels.get(l.step.a),rect=box(p),stop=el('span',{class:'fc-stop','data-rgx-tone':l.state,title:`${l.step.label}: ${word(l.state)}`},icon(MARK[l.state]));
              joints.append(stop);stop.style.left=(rect.x+(phone?0:rect.w/2+stop.offsetWidth/2+3))+'px';stop.style.top=(rect.y+(phone?rect.h/2+stop.offsetHeight/2+3:0))+'px';if(!l.from)a=stop;else b=stop}
            const label=[word(l.state),l.step.label,name(l),`${number(l.count)} ${unitName(l.count,linkUnit)}`].join(', ');ribbon(a,b,l.state,l.count,label);
            if(state.rules&&a&&b&&l.rule){const u=box(a),v=box(b),tag=el('span',{class:'fc-rule',title:label},l.rule.label);tag.style.left=clamp((u.x+v.x)/2,50,W-50)+'px';tag.style.top=clamp((u.y+v.y)/2-24,16,H-16)+'px';joints.append(tag)}}
        }
        if(pose==='spread')spreadWires();else if(pose==='strip')for(const t of scene.steps)joint(t);
        const unfold=bars.tools.querySelector('[data-rgx-home]');if(unfold)hideTool(unfold,pose==='strip');hideTool(bars.tools.querySelector('[data-rgx-toggle=rules]'),pose==='spread'?!tracing||!step.own.some(l=>l.rule):pose!=='solo'||!marked.edges.size);
        for(const d of [-1,1]){const b=bars.tools.querySelector(`[data-follow="${d}"]`),here=pose==='solo'?routes(d):[],linked=here.length>0,adjacent=pose!=='strip'&&!chosen&&!container&&!!turnTarget(d);hideTool(b,!linked&&!adjacent);
          const target=linked&&(here.length===1?destination(d>0?here[0].to:here[0].from):short(here.length,'listed link'));
          b.title=b.ariaLabel=linked?`Follow ${direction(d)}: ${target}`:`Turn ${direction(d)}`;
          if(linked){const g=slots.get(layer),button=toolIcon(b.title,d>0?'follow-forward':'follow-back',{class:'fc-travel','data-follow':d,tabindex:-1});
            joints.append(button);const rx=button.offsetWidth/2,ry=button.offsetHeight/2;
            button.style.left=clamp(W/2+g.x+(phone?g.w*.25:d*(g.w/2+plate.rim+rx+3)),rx+2,W-rx-2)+'px';
            const joint=joints.getBoundingClientRect(),p=panels.get(layer),edge=d>0?p.getBoundingClientRect().bottom:Math.min(p.getBoundingClientRect().top,...[...p.querySelectorAll('.fc-ancestor')].map(n=>n.getBoundingClientRect().top));
            const offset=phone?edge-joint.top-joint.height/2+d*(ry+2):g.y+g.h*.35;
            button.style.top=`clamp(${ry}px, calc(50% + ${offset}px), calc(100% - ${ry}px))`}
        }
        const message=pose==='solo'?[[layer.label,...ancestors(container).map(localName),chosen?localName(chosen):`${number(members(layer,container).length)} listed`].join(', '),arrival,...new Set(endings().map(endLabel))].filter(Boolean).join('. '):pathbar.textContent;
        if(lastArrival!==message){lastArrival=message;live.textContent=message}
        const buttons=entries();for(const [i,b] of buttons.entries()){b.tabIndex=-1;b.id=`${root.id}~member-${i}`}
        cursor=chosen?Math.max(0,buttons.indexOf(ports.get(chosen.id))):clamp(cursor,0,Math.max(0,buttons.length-1));markCursor();
        hideTool(bars.tools.querySelector('[data-rgx-enter]'),!tracing||flat()&&pose!=='solo');
        bars.tools.querySelector('[data-rgx-chain-text]').setAttribute('aria-pressed',String(asText));
        if(ending)placeEnding(ending);
        if(entryBox&&!still()&&pose==='solo'){const p=panels.get(layer),r=p.getBoundingClientRect(),dx=entryBox.x+entryBox.width/2-r.x-r.width/2,dy=entryBox.y+entryBox.height/2-r.y-r.height/2;
          p.animate([{translate:`${dx}px ${dy}px -70px`,scale:String(Math.min(entryBox.width/r.width,entryBox.height/r.height))},{translate:'0 0 0',scale:'1'}],{duration:260,easing:'ease-out'})}
        animate(previous,fromPose);const refit=!stage.dataset.flight&&stage.clientHeight!==H;
        if(!stage.dataset.flight)fitWords();entryBox=null;tint();
        // The settled grid includes the selection row and the browser's final font metrics.
        cancelAnimationFrame(paintFrame);paintFrame=requestAnimationFrame(()=>{if(!stage.dataset.flight){if(refit)fitWords();else paint()}});
        if(!still())for(const {slat,g} of slats){if(oldSlats.has(slat.dataset.id))continue;const axis=phone?'X':'Y',anim=slat.animate([{transform:`translate(-50%,-50%) rotate${axis}(${g.r}deg)`},{transform:'translate(-50%,-50%)'}],{duration:190,easing:'ease-out'});
          const label=slat.querySelector('strong');label.style.visibility='hidden';anim.onfinish=()=>{label.style.visibility=''}}
      }
      function listing(print){const list=el('div',{},el('h3',{},scene.title));
        const sequence=el('ol',{class:'fc-sequence'});for(const l of scene.layers){
          const item=el('li',{},el('strong',{},l.label),`, ${[...lines(l),covers.get(l).facts].filter(Boolean).join(', ')}`);
          for(const t of scene.steps.filter(t=>t.a===l))item.append(el('div',{},icon(t.outcome),`${t.label}: ${OUTCOME[t.outcome]}${t.headline?', '+number(t.headline.value)+' of '+number(t.headline.of)+' '+unitName(t.headline.of,t.headline.unit):''}`));sequence.append(item)
        }list.append(sequence);
        const group=(label,items)=>{if(print){list.append(el('h4',{},label),...items());return}const d=el('details',{},el('summary',{},label));d.ontoggle=()=>{if(d.open&&d.childElementCount===1)d.append(...items())};list.append(d)};
        for(const l of scene.layers)group(l.label,()=>l.cells.map(k=>el('p',{},`${k.id}: ${describe(k)}`)));
        const includeMetrics=!print||!root.querySelector('[data-rgx-tables]');
        const metrics=items=>includeMetrics?items.map(m=>el('p',{},`${titled(m.id)}: ${figure(m)} (${evidence.words(m)})`,m.reason?`. ${m.reason}`:'')):[];
        for(const t of scene.steps)group(`${t.label}: ${OUTCOME[t.outcome]}`,()=>[el('p',{},t.summary||t.title),...t.own.map(l=>el('p',{},[l.from||'Starts here',l.to||'Ends here',word(l.state),l.rule?.label,number(l.count),l.reason].filter(Boolean).join(', '))),...metrics(t.measures)]);
        if(includeMetrics&&scene.measures.length)group('Set measures',()=>metrics(scene.measures));
        return list}
      function toggleText(){state.textMode=!asText;sync()}
      let paper,session;
      function resume(){
        session=new AbortController();const {signal}=session;
        window.addEventListener('beforeprint',()=>{if(!paper){paper=listing(true);paper.className='fc-print';root.append(paper)}},{signal});
        window.addEventListener('afterprint',()=>{paper?.remove();paper=null},{signal});
        window.addEventListener('keydown',keys,{capture:true,signal});
        window.addEventListener('resize',frameMode,{signal});
      }
      function releaseInput(){input.release();review.release()}
      function pause(){releaseInput();cancelAnimationFrame(paintFrame);session?.abort();paper?.remove();paper=null;dragWindow=null;cancelAnimationFrame(windowFrame);windowFrame=0}
      function entries(){
        if(pose==='strip')return [...scene.layers].sort((a,b)=>Math.abs(a.lane)-Math.abs(b.lane)||a.rank-b.rank).flatMap(l=>[panels.get(l).querySelector('.fc-cover'),...scene.steps.filter(t=>t.a===l).map(t=>joints.querySelector(`[data-step="${CSS.escape(t.id)}"]`))]).filter(Boolean);
        return [...stage.querySelectorAll('.fc-panel:not(.fc-wing) .fc-tile,.fc-spine button')];
      }
      function markCursor(){const bs=entries();for(const [i,b] of bs.entries())b.toggleAttribute('data-cursor',i===cursor);if(bs[cursor])stage.setAttribute('aria-activedescendant',bs[cursor].id);else stage.removeAttribute('aria-activedescendant');if(document.activeElement===stage)review.hideTip()}
      function enter(target){const b=target?.closest('button')||entries()[cursor];if(b&&!b.disabled)b.click()}
      function adjacent(d){if(pose==='solo'){const list=members(layer,container),i=list.indexOf(cells.get(entries()[cursor]?.dataset.id));const k=list[clamp(i+d,0,list.length-1)];if(k){quitTravel();chosen=k;setSelection({cell:k})}}else {cursor=clamp(cursor+d,0,entries().length-1);markCursor();live.textContent=entries()[cursor]?.title||''}}
      function turnTarget(d){const route=[];for(const l of scene.layers.filter(l=>l.place==='chain').sort((a,b)=>a.rank-b.rank)){if(tracing)route.push(l);const t=scene.steps.find(t=>t.a===l);if(t)route.push(t)}const at=route.indexOf(pose==='spread'?step:layer),v=route[at<0?(d>0?0:route.length-1):at+d];return v}
      function turn(d){const v=turnTarget(d);if(v?.cells){if(!flat())openLayer(v)}else if(v){if(v===single)home();else pickStep(v)}}
      function key(e){if(e.target.closest('.fc-options')||e.key==='Tab')return;
        if(['[',']'].includes(e.key)||(!e.altKey&&!e.ctrlKey&&!e.metaKey&&[',','.'].includes(e.key))){
          const input=(e.target.closest('.fc-panel')||entries()[cursor]?.closest('.fc-panel')||stage).querySelector('.fc-index input');
          if(input){e.preventDefault();input.value=+input.value+([']','.'].includes(e.key)?1:-1)*Number(input.dataset.page);input.oninput()}return;
        }
        if(e.altKey||e.ctrlKey||e.metaKey||e.target.matches('.fc-index input'))return;
        const sideways=d=>pose==='solo'&&(chosen||container&&(routes(-1).length||routes(1).length))?follow(d):e.shiftKey?turn(d):adjacent(d);
        const fn={Enter:()=>enter(e.target),' ':()=>enter(e.target),Home:home,Backspace:up,ArrowLeft:()=>sideways(-1),ArrowRight:()=>sideways(1),ArrowDown:()=>adjacent(1),ArrowUp:()=>adjacent(-1),PageUp:()=>enter(),PageDown:up,'+':()=>enter(),'-':up}[e.key];if(fn){e.preventDefault();e.stopPropagation();fn()}}
      stage.addEventListener('keydown',key);
      let wheel=0,when=0,cool=0,drag=null,suppress=false;const fingers=new Map();
      stage.addEventListener('wheel',e=>{if(e.ctrlKey||e.metaKey||e.target.closest('.fc-options')||!input.active())return;e.preventDefault();e.stopPropagation();const now=performance.now();if(now<cool)return;if(now-when>220)wheel=0;when=now;
        const across=Math.abs(e.deltaX)>Math.abs(e.deltaY);wheel+=(across?e.deltaX:e.deltaY)*(e.deltaMode?16:1);if(Math.abs(wheel)>=60){across?turn(Math.sign(wheel)):wheel<0?enter(e.target):up();wheel=0;cool=now+300}},{passive:false});
      const distance=()=>{const [a,b]=fingers.values();return Math.hypot(a.x-b.x,a.y-b.y)};
      stage.addEventListener('pointerdown',e=>{if(e.pointerType!=='touch'&&!e.target.closest('.fc-options,.fc-index')){e.preventDefault();stage.focus({preventScroll:true})}if(!input.active()||e.button>1||e.target.closest('.fc-options,.fc-index'))return;fingers.set(e.pointerId,{x:e.clientX,y:e.clientY});if(fingers.size===1){suppress=false;drag={x:e.clientX,y:e.clientY,t:performance.now(),middle:e.button===1}}else if(drag)drag.pinch=distance()});
      stage.addEventListener('pointermove',e=>{if(dragWindow?.pointer===e.pointerId)dragWindow.move(e.clientX)});
      stage.addEventListener('lostpointercapture',e=>{if(e.target===stage&&dragWindow?.pointer===e.pointerId)dragWindow=null});
      stage.addEventListener('pointermove',e=>{if(!drag||!fingers.has(e.pointerId))return;fingers.set(e.pointerId,{x:e.clientX,y:e.clientY});const dx=e.clientX-drag.x,dy=e.clientY-drag.y;
        if(drag.pinch){if(fingers.size!==2||drag.done)return;const ratio=distance()/drag.pinch;if(ratio>1.2||ratio<.83){suppress=drag.done=true;ratio>1?enter(document.elementFromPoint(e.clientX,e.clientY)):up()}return}
        if(Math.hypot(dx,dy)>5){suppress=true;stage.setPointerCapture(e.pointerId);if(!still()){camera.homed=false;world.style.transform=`translate3d(${clamp(dx*.42,-48,48)}px,${clamp(dy*.42,-32,32)}px,0)`;paint()}}});
      function settle(e){fingers.delete(e.pointerId);if(fingers.size||!drag)return;const d=phone?e.clientY-drag.y:e.clientX-drag.x,flip=!drag.middle&&!drag.pinch&&e.type==='pointerup'&&performance.now()-drag.t<650&&Math.abs(d)>60;drag=null;const from=world.style.transform;camera.homed=true;world.style.transform='';if(flip)turn(d<0?1:-1);else if(from&&!still()){
          const a=world.animate([{transform:from},{transform:'translate3d(0,0,0)'}],{duration:150,easing:'ease-out'});function ease(){paint();if(a.playState==='running')requestAnimationFrame(ease)}requestAnimationFrame(ease)
        }else paint()}
      stage.addEventListener('pointerup',settle);stage.addEventListener('pointercancel',settle);stage.addEventListener('click',e=>{if(e.detail&&suppress){e.stopImmediatePropagation();e.preventDefault();suppress=false}},true);
      return {sync,tint,home,reset,openLayer,outcome,up,releaseInput,page:()=>(pose==='solo'||flat())&&layer&&{layer,container},canStepOut:()=>asText||pose==='solo'||pose==='spread'&&(!single||!!state.only)||!options.hidden,follow,enter,toggleText,resume,pause,help(){leave(options,bars.tools.querySelector('[data-rgx-help]'));options.hidden=!options.hidden;options.textContent=help},refilter(){filter=null},suspend(){size='';transition=null;cancelAnimationFrame(motion);drag=null;fingers.clear();world.style.transform='';camera.homed=true;leave(options);options.hidden=true},resize(){if(size!==`${stage.clientWidth}:${stage.clientHeight}`)sync()}};
    }
    const madeInert=new Set(),surroundings=new MutationObserver(()=>{if(before)frameMode()});
    function modality(on){
      if(on){
        dialog.setAttribute('aria-modal','true');
        for(let node=shell;node.parentElement&&node!==document.body;node=node.parentElement){
          surroundings.observe(node.parentElement,{childList:true});
          for(const sibling of node.parentElement.children)if(sibling!==node&&sibling instanceof HTMLElement&&!sibling.inert){
            sibling.inert=true;madeInert.add(sibling);
          }
        }
        if(!shell.contains(document.activeElement))shell.querySelector('[aria-selected=true]')?.focus({preventScroll:true});
      }else{
        surroundings.disconnect();
        dialog.removeAttribute('aria-modal');
        for(const sibling of madeInert)sibling.inert=false;
        madeInert.clear();
      }
    }
    function frameMode(){
      if(!before)return;
      const expanded=!!shell.closest('[data-rg-full]'),b=dialog.getBoundingClientRect();
      const covers=Math.abs(b.left)<=2&&Math.abs(b.top)<=2&&Math.abs(b.width-document.documentElement.clientWidth)<5&&Math.abs(b.height-innerHeight)<5;
      if(!expanded&&covers)leave(full.button);
      full.button.hidden=!expanded&&covers;
      shell.toggleAttribute('data-rgx-room',full.button.hidden);
      modality(expanded||covers);
    }
    const construct = () => {
      const flip=(label,key,glyph)=>toolIcon(label,glyph,{'aria-pressed':'false','data-rgx-toggle':key});
      bars.tools=el('div',{class:'rgx-overview-tools',role:'group','aria-label':'Overview tools'},
        scene.measures.length || scene.steps.some(s=>s.measures.length)?flip('Measures','measures','measures'):null,
        toolIcon('Navigation help','information',{'data-rgx-help':true}),toolIcon('Text view','listing',{'data-rgx-chain-text':true}),toolIcon('Enter','plus',{'data-rgx-enter':true}),toolIcon('Follow back','follow-back',{'data-follow':-1}),toolIcon('Follow forward','follow-forward',{'data-follow':1}),flip('Rule names','rules','rule-names'),scene.steps.length===1?null:toolIcon('Unfold chain','unfold',{'data-rgx-home':true}));
      stage=el('div',{class:'rgx-stage sx',tabindex:0,role:'group','aria-label':'Chain overview'});
      bars.steps = el('div', {class:'rgx-steps-bar', role:'group', 'aria-label':'Show one step'});
      strip = el('div', { class: 'rgx-strip', role: 'group', 'aria-label': 'Measures by transformation', hidden: true });
      panel = el('div', { class: 'rgx-panel', role: 'region', 'aria-label': 'Selection and path', tabindex: 0 });
      live = el('p', { class: 'rgx-live', role: 'status' });
      reader = root.querySelector('.rgs-reader');
      shell = el('div', { class: 'rgx-frame' },
        el('header', { class: 'rgx-bar' }, root.dataset.rgxReturn?.trim()?el('button',{type:'button','data-rgx-close':true},root.dataset.rgxReturn):toolIcon('Close','close',{'data-rgx-close':true})),
        el('div', { class: 'rgx-main', role:'tabpanel',id:`${root.id}~overview`,'aria-labelledby':`${root.id}~tab-space` }, el('div', { class: 'rgx-view' }, el('nav',{class:'rgx-overview-answer','aria-label':'Containment path'}),stage, strip), panel), live);
      dialog = el('dialog', { class: 'rgx-dialog', 'aria-label':tracing?'Element trace and step coverage':'Step coverage and rules' }, shell);
      (root.querySelector('.rgs-viewport') || root).append(dialog);
      watchRemoval(shell);
      review=reviewControls();
      if(evidence){shell.querySelector('.rgx-tip').after(metricKey);evidence.wire(shell)}
      stepFilters();
      full = reader?.rgFullScreen || window.RegenFullScreen(shell, shell.querySelector('.rgx-bar'),life.signal);
      let frameWidth=0;
      observed(new ResizeObserver(()=>{
        if(!dialog.open)return;
        const b=shell.getBoundingClientRect();
        frameMode();
        review.packOverview();
        if(b.width!==frameWidth){frameWidth=b.width;review.resize();}
      })).observe(shell);
      chainView=mountChain();
      (reader||shell).addEventListener('rg-full-resize',()=>{if(before){frameMode();review.resize()}},{signal:life.signal});
      dialog.addEventListener('click', click);
      dialog.addEventListener('cancel', event => { event.preventDefault(); close(); });
      dialog.addEventListener('close', () => { if (before !== null) close(); });
      observed(new ResizeObserver(()=>chainView.resize())).observe(stage);
    };
    const pressed = (key, on) => dialog.querySelector(`[data-rgx-toggle="${key}"]`)?.setAttribute('aria-pressed', String(on));
    const click = event => { const target = event.target instanceof Element ? event.target : null; if (!target) return;
      // A press beside the dialog's box closes it.
      if (target === dialog) { const box = dialog.getBoundingClientRect(); if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) close(); return; }
      const hit = name => target.closest(`[data-rgx-${name}]`);
      if (hit('close')) return close();
      const follow=target.closest('[data-follow]');if(follow)return chainView.follow(+follow.dataset.follow);
      if(hit('enter'))return chainView.enter();if(hit('help'))return chainView.help();if(hit('chain-text'))return chainView.toggleText();
      if(hit('up'))return chainView.up();
      if(hit('home'))return chainView.home();
      if (hit('clear')) { select(null); panel.focus({ preventScroll: true }); return; }
      if (hit('copy')) { const button = hit('copy'); navigator.clipboard?.writeText(button.dataset.rgxCopy).then(() => { button.textContent = 'Copied'; live.textContent = 'Path copied.'; setTimeout(() => { button.textContent = 'Copy path'; }, 1600); }, () => { live.textContent = 'Copying is not available here; select the list instead.'; }); return; }
      if (hit('go')) return select({ cell: cells.get(hit('go').dataset.rgxGo) });
      if (hit('rule')) { const [id, index] = hit('rule').dataset.rgxRule.split('|'); return select({ local:true, step: scene.steps.find(step => step.id === id), rule: Number(index) }); }
      if (hit('filter')) {chainView.refilter();const key=hit('filter').dataset.rgxFilter;if(review.spatial()&&state.selection)select(null);setStepFilter(state.only===key?'':key,true);review.filter();live.textContent=state.only?`Showing ${scene.steps.find(s=>s.id===key).label} only.`:'Showing all steps.';bars.steps.querySelector(`[data-rgx-filter="${CSS.escape(key)}"]`)?.focus({preventScroll:true});return;}
      if (hit('toggle')) { const key = hit('toggle').dataset.rgxToggle; state[key] = !state[key]; pressed(key, state[key]);
        renderMeasures();chainView.sync();return; }
      if (hit('step')) { const step = scene.steps.find(step => step.id === hit('step').dataset.rgxStep), same = state.selection?.step === step && state.selection.rule === undefined; return select(same ? null : { step }); }
    };
    const keys = event => {
      if(!before||(!shell.contains(event.target)&&!(dialog.hasAttribute('aria-modal')&&event.target===document.body)))return;
      if(event.key==='Tab'&&dialog.hasAttribute('aria-modal')){
        const stops=[...shell.querySelectorAll('button,input,select,a[href],summary,[tabindex]')].filter(n=>n.tabIndex>=0&&!n.disabled&&n.checkVisibility());
        const first=stops[0],last=stops.at(-1);
        if(first&&(event.target===document.body||(event.shiftKey?event.target===first:event.target===last))){event.preventDefault();(event.shiftKey?last:first).focus()}
      }
      if(evidence?.escape(event))return;
      const fold=event.key==='Escape'&&shell.querySelector('.fc-path-fold[open]');
      if(event.key==='Escape'&&event.target.matches('.fc-path-fold summary')&&!fold){event.preventDefault();event.stopImmediatePropagation();chainView.up();return}
      if(fold){event.preventDefault();event.stopImmediatePropagation();fold.open=false;fold.firstChild.focus({preventScroll:true});return}
      if(event.key!=='Escape'||event.ctrlKey||event.metaKey||event.altKey||shell.closest('[data-rg-full]'))return;
      event.preventDefault();event.stopImmediatePropagation();
      chainView.releaseInput();
      if(review.escape())return;
      if(review.spatial()&&chainView.canStepOut())chainView.up();else close();
    };
    const open = part => {
      if(life.signal.aborted)return;
      if(!dialog)construct();
      if(dialog.open){if(before&&part!==undefined){review.show(part);publish(true)}return}
      shell.querySelector('.rgx-bar').insertBefore(full.button,shell.querySelector('[data-rgx-close]'));
      before={url:ownsAddress&&routePart(location.hash,root.id)===null?location.href:null};
      origin=document.activeElement instanceof HTMLElement && document.activeElement!==document.body?document.activeElement:entry;
      dialog.open=true;chainView.resume();frameMode();review.show(part);
      dialog.querySelector('[aria-selected="true"]').focus({preventScroll:true});
      entry.setAttribute('aria-expanded','true');publish();
    };
    const close = (returnToOpener=true) => {
      if(!before)return;
      publish();if(!before)return;
      const was=before,part=lastPart;before=null;lastPart=null;
      const closingUrl=ownsAddress?location.href:null;
      evidence?.close();
      chainView.pause();chainView.suspend();
      full.closeWithin(shell,()=>{
        // Back or Forward can reach a different address during a native full-screen exit.
        modality(false);full.button.hidden=false;
        if(reader?.rgFullScreen)reader.querySelector('.rgs-switch').append(full.button);
        dialog.open=false;
        if(ownsAddress&&returnToOpener&&location.href===closingUrl&&routePart(location.hash,root.id)!==null)history.replaceState(history.state,'',was.url??location.pathname+location.search);
        entry.setAttribute('aria-expanded','false');
        if(returnToOpener)(origin?.isConnected?origin:entry).focus({preventScroll:true});
        notify('close',part);
        if(ownsAddress&&!life.signal.aborted&&!before&&location.href!==closingUrl&&routePart(location.hash,root.id)!==null)route();
      });
    };
    const route=()=>{
      const part=routePart(location.hash,root.id);
      if(part===null){close(false);return}
      if(!before)root.scrollIntoView({block:'start',behavior:'instant'});
      open(part);
    };
    entry.hidden = false; entry.title=tracing?'Trace elements and inspect step coverage':'Inspect step coverage and rules';
    entry.setAttribute('aria-description',entry.title); entry.setAttribute('aria-haspopup', 'dialog'); entry.setAttribute('aria-expanded', 'false');
    function unmount(){if(life.signal.aborted)return;close();life.abort();dialog?.remove();entry.hidden=true;delete root.rgxExplorer}
    // The marker travels with its host through full-screen reparenting. It needs
    // no document-wide observer while the reader is closed.
    function watchRemoval(owner){
      const tag='regen-explorer-lifetime';
      if(!customElements.get(tag))customElements.define(tag,class extends HTMLElement{
        disconnectedCallback(){queueMicrotask(()=>{if(!this.isConnected)this.onRemoval?.()})}
      });
      const marker=el(tag,{hidden:true});marker.onRemoval=unmount;owner.append(marker);
      life.signal.addEventListener('abort',()=>{marker.onRemoval=null;marker.remove()},{once:true});
    }
    watchRemoval(root);
    entry.addEventListener('click', () => open(scene.steps.length===1?'':undefined),{signal:life.signal});
    if(ownsAddress)addEventListener('hashchange',route,{signal:life.signal});
    root.rgxExplorer = { open, close, unmount, state, camera, scene };
    if(ownsAddress)route();
  };
  window.regenExplorer = { mount };
  for(const root of document.querySelectorAll('[data-regen-showcase]'))mount(root);
})();
