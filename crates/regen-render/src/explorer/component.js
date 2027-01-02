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
  const clip = (text, room, size) => { if (advance(text, size) <= room) return text; let kept = '',width=advance('…',size); for (const c of text) { width+=advance(c,size);if (width > room) break; kept += c; } return `${kept.replace(/[.\s…]+$/u,'')}…`; };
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
  const tabNames={space:['Chain overview','panels'],trace:['Element trace','path'],account:['Coverage & exclusions','ledger'],difference:['Differences','compare']};
  // Navigation and element kinds are not verdicts. All paths share a 32-unit view box.
  const symbols={panels:'M3 7l8-2v20l-8 2z M11 5l9 3v20l-9-3 M20 8l9-3v20l-9 3',ledger:'M4 5h24v22H4z M4 12h24 M12 12v15 M4 19h24',sieve:'M3 6h26L19 18v7l-6 3V18z',path:'M5 5h6v6H5z M21 21h6v6h-6z M8 11v10h16',compare:'M4 5h9v22H4z M19 5h9v22h-9z M6 12h5 M21 19h5', 'rules-used':'M4 6h16 M4 15h12 M4 24h9 M21 13l7 5-7 5z', 'trace-action':'M4 26V15h13V6 M11 10l6-5 6 5 M4 21h6v6H4z',
    'follow-forward':'M5 8h8v8h12m-7-7 7 7-7 7','follow-back':'M27 8h-8v8H7m7-7-7 7 7 7',
    up:'M6 6h20 M16 27V12m-7 7 7-7 7 7',measures:'M4 10h24v12H4z M10 10v7m6-7v4m6-4v7',
    find:'M4 7h15 M4 14h9 M4 21h6 M23 22a6 6 0 1 0-1 1l6 6',
    'rule-names':'M4 8h16l8 8-8 8H4z M9 16h7',listing:'M4 7h24 M4 16h24 M4 25h16',
    'step-filter':'M4 8h12v16H4z M20 12l6 4-6 4','clear-tone':'M5 8h22l-9 10v7h-4v-7z M22 23l6 6m0-6-6 6',
    'kind-id':'M9 4L6 28 M22 4l-3 24 M3 12h25 M2 20h25','kind-bool':'M4 9h24v14H4z M9 12v8 M19 12h5v8h-5z','kind-null':'M7 8h18v16H7z M10 21l12-10','kind-expression':'M11 6L3 16l8 10 M21 6l8 10-8 10','kind-number':'M5 10l5-4v21 M16 11c0-7 11-7 11 0l-10 15h11','kind-object':'M12 4H9v9l-4 3 4 3v9h3 M20 4h3v9l4 3-4 3v9h-3','kind-string':'M6 9h7v8l-5 6 M19 9h7v8l-5 6'};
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
      for(const {state,rows:ends} of account[section]){
        if(!ends.length||(!END.has(state)&&section!=='begun'))continue;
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
  // Even columns are artifacts. A joint belongs just before its output,
  // including when another step produces the same file (e.g. a comparison).
  const clamp=(v,lo,hi)=>Math.max(lo,Math.min(hi,v));
  function graphLayout(scene,portrait=false) {
    const nodes=[],files=new Map(),edges=[],slots=new Set();
    function place(data,col,lane){
      while(slots.has(col+'|'+lane))lane++;
      slots.add(col+'|'+lane);
      const n={...data,col,lane,prev:[],next:[]};
      nodes.push(n);return n;
    }
    for(const layer of scene.layers)files.set(layer.id,place({layer},layer.rank*2,layer.lane));
    function join(a,b){a.next.push(b);b.prev.push(a);edges.push({a,b});}
    for(const step of scene.steps){
      const inputs=step.from.map(id=>files.get(id)),dest=files.get(step.to);
      const col=dest?dest.col-1:inputs[0].col+1;
      const n=place({step},col,dest?.lane??inputs[0].lane);
      for(const src of inputs)join(src,n);
      if(dest)join(n,dest);
    }
    const lanes=[...new Set(nodes.map(n=>n.lane))].sort((a,b)=>a-b);
    for(const n of nodes)n.row=lanes.indexOf(n.lane);
    // Stack disconnected pipelines on a phone. Keep their original rank and
    // lane coordinates for keyboard traversal in either orientation.
    const groups=[];
    if(portrait){
      const seen=new Set();
      for(const root of nodes){
        if(seen.has(root))continue;
        const group=new Set([root]);
        for(const n of group){
          seen.add(n);
          for(const other of [...n.prev,...n.next])group.add(other);
        }
        groups.push([...group]);
      }
    }else groups.push(nodes);
    const gap=portrait?20:24;
    let extent=10,breadth=0;
    for(const group of groups){
      const cols=[...new Set(group.map(n=>n.col))].sort((a,b)=>a-b);
      const rows=[...new Set(group.map(n=>n.row))].sort((a,b)=>a-b);
      // Give short branches room for their counts. Four parallel joints
      // still fit across a phone, and a longer row can pan.
      const pitch=portrait?clamp(376/rows.length,94,126):74;
      breadth=Math.max(breadth,rows.length*pitch+10);
      for(const col of cols){
        const step=col%2!==0,w=portrait?pitch-10:step?92:136,h=step?46:60;
        for(const n of group.filter(n=>n.col===col)){
          const axis=5+(rows.indexOf(n.row)+.5)*pitch;
          Object.assign(n,{w,h,pitch,gap,x:portrait?axis:extent+w/2,y:portrait?extent+h/2:axis});
        }
        extent+=(portrait?h:w)+gap;
      }
    }
    if(portrait)for(const group of groups){
      const offset=(breadth-Math.max(...group.map(n=>n.x))-group[0].pitch/2-5)/2;
      for(const n of group)n.x+=offset;
    }
    extent+=10-gap;
    return {nodes,edges,portrait,width:portrait?breadth:extent,height:portrait?extent:breadth};
  }

  // Route long joins through the gutters. A diagonal drawn directly across
  // several ranks can otherwise cross a label in an intervening column.
  function connector(a,b,vertical){
    const [x,y,X,Y]=vertical?[a.y+a.h/2,a.x,b.y-b.h/2,b.x]:[a.x+a.w/2,a.y,b.x-b.w/2,b.y];
    const point=(u,v)=>vertical?v+' '+u:u+' '+v;
    const start='M'+point(x,y),end=point(X,Y);
    if(X-x<=26){
      const mid=(x+X)/2;
      return start+' C'+point(mid,y)+' '+point(mid,Y)+' '+end;
    }
    const rail=y+a.pitch/2*(Y>=y?1:-1),bend=a.gap/2;
    return start+' L'+[point(x+bend,y),point(x+bend,rail),point(X-bend,rail),point(X-bend,Y),end].join(' ');
  }

  function toward(graph,n,key) {
    const sign=key==='ArrowLeft'||key==='ArrowUp'?-1:1;
    const along=key==='ArrowLeft'||key==='ArrowRight';
    const linked=sign>0?n.next:n.prev;
    // The logical axes stay the same when the drawing turns on a phone.
    // Prefer a real edge even across intervening ranks. Up/down prefer
    // siblings of the same kind at a nearby rank over an oblique jump.
    let best=null,score=Infinity;
    for(const other of along?linked:graph.nodes) {
      const cross=Math.abs(other.col-n.col),delta=(other.row-n.row)*sign;
      if(!along&&delta<=0)continue;
      const sibling=n.prev.some(p=>other.prev.includes(p))||n.next.some(p=>other.next.includes(p));
      const cost=along?Math.abs(delta)*10+cross:
        delta+cross*1.6+(cross>delta*2?4:0)+(!!other.layer!==!!n.layer?2:0)-(sibling?.75:0);
      if(cost<score){score=cost;best=other;}
    }
    return best;
  }
  function plateWindow(list,start,cap,id){
    const at=id?list.findIndex(c=>c.id===id):-1,limit=Math.min(cap,list.length);
    if(at>=0)start=clamp(start,at-limit+1,at);start=clamp(start,0,list.length-limit);
    return {start,limit,shown:list.slice(start,start+limit)};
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
  if (typeof document === 'undefined') { if (typeof module !== 'undefined') module.exports = {symbols,tabNames,kindIcon,MARK,graphLayout,toward,plateWindow,reviewGroups,pathBoard,cellMap,ledger,endMarks,stepShare,linkArrival,policyMatrix,ruleFlows,comparisons,routePart,stepSelection}; return; }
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
      const pane=current.closest('.rgx-panel,.rgx-wide').getBoundingClientRect();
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
      const group=b=>b.closest('.rgx-gauges,table');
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
        const pane=b.closest('.rgx-panel');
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
        const rows=[...list.querySelectorAll('button.rgx-evidence')].filter(n=>n.closest('.rgx-gauges,table')===list);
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
    const toolIcon = (label, glyph, attrs={}) => {
      const strokes={unfold:'M8 7h8v10H8z M2 12h5m-2-3-3 3 3 3m12-3h5m-3-3 3 3-3 3',record:'M3 3h18v5H3z M3 12h18v9H3z',erase:'M3 14l10-10 8 8-9 9H9z M7 10l8 8',plus:'M5 12h14m-7-7v14',minus:'M5 12h14',fit:'M3 5v14m18-14v14M6 12h12m-9-3-3 3 3 3m6-6 3 3-3 3',close:'M6 6l12 12M18 6 6 18',more:'M4 12h3m3.5 0h3m3.5 0h3'};
      const mark=strokes[glyph]?svg('svg',{width:16,height:16,viewBox:'0 0 24 24','aria-hidden':true},svg('path',{d:strokes[glyph],fill:'none',stroke:'currentColor','stroke-width':2})):icon(glyph);
      if(mark)mark.dataset.figure=glyph;return el('button',{type:'button',title:label,'aria-label':label,...attrs},mark);
    };

    // The scene with lookups. Nothing here is derived knowledge about the run.
    const cells = new Map(), layerOf = new Map(), layers = new Map(scene.layers.map(layer => [layer.id, layer])), out = new Map(), into = new Map();
    for (const layer of scene.layers) for (const cell of layer.cells) { cells.set(cell.id, cell); layerOf.set(cell.id, layer); }
    for (const step of scene.steps) {
      step.own = step.links.map((link, slot) => ({ step, slot, rule: link.rule === undefined ? null : step.rules[link.rule], at: link.rule === undefined ? null : link.rule, from: link.from || null, to: link.to || null, state: link.state, count: link.count, reason: link.reason, same: link.same || [] }));
      for (const link of step.own) { if (link.from) push(out, link.from, link); if (link.to) push(into, link.to, link); }
      // The two layers a step's links run between: its measured source and its target, where it wrote one.
      step.a = layers.get(step.from[0]); step.b = step.to ? layers.get(step.to) : null;
    }
    const tracing=scene.tracing;
    const naming = cell => `${cell.label}${cell.kind ? `, ${cell.kind}` : ''}${cell.count > 1 ? `, group of ${number(cell.count)}` : ''}`;
    const name = link => link.rule ? link.rule.label : word(link.state).toLowerCase();
    const gauges = measures => el('dl', { class: 'rgx-gauges' }, ...measures.flatMap((measure,i) => { const share = measure.form === 'share' && measure.of ? measure.value / measure.of : null;
      return [el('dt', {}, titled(measure.id), el('code', {}, measure.id)), el('dd', {}, el('div', { class: 'rgx-value' },
        el('span', {}, figure(measure), share !== null ? el('span', { class: 'rgx-meter', 'aria-hidden': 'true' }, el('span', { style: `width:${Math.round(share * 100)}%` })) : null),
        evidence.button(measure,!i)),
        measure.reason ? el('span', { class: 'rgx-why' }, measure.reason) : null,
        measure.parts?.length ? el('details', {}, el('summary', {}, `${measure.parts.length} parts`), el('ul', {}, ...measure.parts.map(part => el('li', {}, `${part.key}: ${[part.value !== undefined ? `${number(part.value)}${part.of !== undefined ? ` of ${number(part.of)}` : ''}` : '', part.word ? part.word.replace(/_/g, ' ') : ''].filter(Boolean).join(', ')}`)))) : null)]; }));
    const ownsAddress=root.dataset.rgxAddress!=='host';
    let lastPart=null;
    const notify=(type,part)=>root.dispatchEvent(new CustomEvent(`rgx-${type}`,{bubbles:true,detail:{part}}));
    function publish(replay=false){
      if(!before)return;
      const part=address();
      if(ownsAddress&&(part!==lastPart||replay&&routePart(location.hash,root.id)!==part))history.replaceState(history.state,'',`#${encodeURIComponent(root.id)}~explore${part?'~'+encodeURIComponent(part):''}`);
      if(part===lastPart)return;
      const opening=lastPart===null;lastPart=part;
      if(opening)notify('open',part);
      if(before && lastPart===part)notify('change',part);
    }
    // A single action can change both the selected record and its question.
    function changed(){queueMicrotask(publish)}
    const state={selection:null,view:'space',only:'',omitted:false};
    const camera={zoom:1,homed:true};
    const accounts=ledger(scene),policies=policyMatrix(accounts,cells),flows=ruleFlows(scene,cells),comp=comparisons(scene,cells);
    let dialog,shell,stage,panel,live,full,reader,before=null,origin=null,search,tabs,toolbar,body,canvas,map,input;
    let active,context,graph,choice,branches=[],index=0,layoutWidth=0,layoutHeight=0;
    const action=(label,fn,attrs={},...children)=>{
      const b=el('button',{type:'button','aria-label':label,...attrs},...children.length?children:[label]);
      b.addEventListener('click',fn);return b;
    };
    const tool=(label,glyph,fn,attrs={})=>{const b=toolIcon(label,glyph,attrs);b.addEventListener('click',fn);return b};
    const focus=node=>node?.focus({preventScroll:true});
    const labelOf=n=>n.layer?.label||n.step.label;
    const locationOf=c=>[c.address||c.id,c.span&&`bytes ${c.span.start}..${c.span.end}`].filter(Boolean).join(' · ');
    const summary=f=>[f.total!=null?number(f.total)+' '+unitName(f.total,f.unit):'',f.bytes!=null?short(f.bytes,'byte'):''].filter(Boolean).join(' · ');
    const head=(title,sub)=>el('header',{class:'rgx-told'},el('h3',{},title),sub&&el('p',{},sub));
    const section=label=>el('h4',{},label);
    const brief=step=>step.from.map(id=>layers.get(id).label).join(' + ')+(step.b?' → '+step.b.label:'');
    const slots=new Map();
    const inspected=()=>state.selection||active;
    const options=(c,d)=> (d>0?out:into).get(c.id)?.filter(l=>d>0?l.to:l.from)||[];
    const peer=(l,d)=>cells.get(d>0?l.to:l.from);
    function branchLink(l,d){
      const c=peer(l,d),file=layerOf.get(c.id);
      return action(`${file.label}, ${c.label}, ${name(l)}`,()=>hop(l,d),{'data-rgx-hop':c.id,title:linkArrival(l,-d,layerOf)},
        icon(d>0?'follow-forward':'follow-back'),el('span',{},file.label,el('small',{},c.label)));
    }
    function elementLink(c,fn){
      return action(naming(c),fn||(()=>openCell(c)),{'data-rgx-endpoint':c.id,class:'rgx-element'},
        el('strong',{},c.label),el('span',{},c.text||c.kind),el('small',{},locationOf(c)));
    }
    function stepLink(s){return action(brief(s),()=>enter({step:s}),{'data-rgx-step':s.id},el('strong',{},s.label),el('small',{},brief(s)))}
    function metricList(list,title){
      return list.length?el('details',{},el('summary',{},title),gauges(list)):null;
    }
    function inspector(){
      evidence?.hide();
      const {step,layer,cell,rule}=inspected()||{},parts=[];
      if(cell){
        const f=layerOf.get(cell.id);
        parts.push(head(cell.label,[f.label,cell.kind].filter(Boolean).join(' · ')),
          el('code',{},locationOf(cell)),cell.text&&el('pre',{},cell.text),
          action('Trace this element',()=>traceCell(cell),{'data-rgx-trace':cell.id}));
        if(cell.count>1)parts.push(el('p',{},`The trace names these ${number(cell.count)} units as a group.`));
        for(const d of [-1,1]){
          const peers=options(cell,d);
          if(peers.length)parts.push(section(d>0?'Downstream':'Upstream'),...peers.map(l=>branchLink(l,d)));
          for(const l of (d>0?out:into).get(cell.id)||[]) {
            if(!l.to||!l.from)parts.push(el('p',{},word(l.state),' · ',l.step.label,' · ',l.reason||name(l)));
          }
        }
        if(context?.step)parts.push(metricList(context.step.measures,'Step metrics'));
      }else if(step){
        const flow=flows.find(f=>f.step===step);
        parts.push(head(step.label,brief(step)),el('p',{},[OUTCOME[step.outcome],TURN[step.reversible]].filter(Boolean).join(' · ')));
        if(step.summary)parts.push(el('p',{},step.summary));
        if(!context&&tracing)parts.push(action('Compare elements',()=>enter({step})));
        if(step.scope)parts.push(el('p',{},accounts.find(a=>a.step===step).note));
        parts.push(metricList(step.measures,'Metrics ('+step.measures.length+')'));
        const rules=(list,title)=>{
          if(!list.length)return;
          const rows=list.map(({rule:r,rows:links})=>{
            const at=step.rules.indexOf(r);
            const detail=el('details',{'data-rgx-rule':at,open:rule===at},el('summary',{},'R'+(at+1)+' · '+r.label,el('b',{},number(r.count))),
              el('p',{},[EFFECT[r.effect],r.when,r.code,r.general].filter(Boolean).join(' · ')));
            if(r.site)detail.append(elementLink(cells.get(r.site)));
            detail.addEventListener('toggle',()=>{
              if(!detail.isConnected||!detail.open)return;
              if(!detail.querySelector('[data-rgx-endpoint]'))paged(detail,links.filter(x=>x.link.from||x.link.to),({link})=>elementLink(cells.get(link.from||link.to)));
              if(context?.step===step){state.selection={step,rule:at};highlight();changed();}
            });
            return detail;
          });
          parts.push(section(title),...rows);
        };
        rules(flow.fired,'Rules exercised');rules(flow.idle,'Unused rules');
        parts.push(el('small',{},step.adapter));
      }else if(layer){
        parts.push(head(layer.label,summary(layer)));
        if(!context&&tracing)parts.push(action('Browse elements',()=>enter({layer})));
        for(const d of [-1,1]){
          const steps=scene.steps.filter(s=>d>0?s.from.includes(layer.id):s.b===layer);
          if(steps.length)parts.push(section(d>0?'Downstream':'Upstream'),...steps.map(stepLink));
        }
        if(!context)parts.push(el('p',{},'Left and right follow connections. Up and down change lanes. Enter opens a file or step.'));
      }
      if(!tracing)parts.push(el('p',{},'This record contains counts only. Individual elements cannot be followed.'));
      if(!context)parts.push(metricList(scene.measures,'Set metrics'));
      panel.replaceChildren(...parts.filter(Boolean));panel.scrollTop=0;
      if(metricKey)panel.append(metricKey);
      if(!cell&&step&&rule!==undefined)reveal(panel,panel.querySelector('details[open]'));
      live.textContent=cell?naming(cell):layer?.label||step?.label||'';
    }

    function reveal(pane,node){
      if(!node)return;
      const a=pane.getBoundingClientRect(),b=node.getBoundingClientRect();
      pane.scrollBy({top:b.top<a.top?b.top-a.top-6:Math.max(0,b.bottom-a.bottom+6),
        left:b.left<a.left?b.left-a.left-6:Math.max(0,b.right-a.right+6),behavior:'instant'});
    }
    function selectNode(n,move=true){
      if(!n)return;
      active=n;state.selection=null;
      for(const [item,b] of slots){
        b.tabIndex=item===n?0:-1;
        b.toggleAttribute('data-rgx-current',item===n);
        b.toggleAttribute('data-linked',n.prev.includes(item)||n.next.includes(item));
      }
      for(const edge of graph.edges)edge.path.toggleAttribute('data-active',edge.a===n||edge.b===n);
      inspector();
      if(move)focus(slots.get(n));
      reveal(canvas,slots.get(n));
    }
    function zoom(factor){
      if(!canvas.clientWidth||!canvas.clientHeight)return;
      const old=camera.zoom,centerX=canvas.scrollLeft+canvas.clientWidth/2,centerY=canvas.scrollTop+canvas.clientHeight/2;
      const fit=Math.min(canvas.clientWidth/graph.width,canvas.clientHeight/graph.height,1.16);
      camera.homed=!factor;
      camera.zoom=factor?clamp(old*factor,Math.min(.45,fit),3):fit;
      const w=graph.width*camera.zoom,h=graph.height*camera.zoom;
      Object.assign(map.style,{width:w+'px',height:h+'px'});
      map.firstChild.style.transform=`scale(${camera.zoom})`;
      canvas.scrollTo(factor?centerX*camera.zoom/old-canvas.clientWidth/2:0,factor?centerY*camera.zoom/old-canvas.clientHeight/2:0);
    }
    function overview(move=true){
      context=null;choice=null;state.selection=null;
      stage.dataset.pose='overview';
      const previous=active;
      const vertical=stage.clientWidth<540;
      graph=graphLayout(scene,vertical);
      const {width,height,nodes,edges}=graph;
      const ink=svg('svg',{class:'rgx-lines',width,height,'aria-hidden':true});
      const surface=el('div',{class:'rgx-graph',style:`width:${width}px;height:${height}px`},ink);
      slots.clear();
      for(const edge of edges){
        const {a,b}=edge;
        const x=vertical?b.x:b.x-b.w/2,y=vertical?b.y-b.h/2:b.y;
        const arrow=svg('polyline',{points:'-6,-3 -1,0 -6,3',transform:`translate(${x} ${y}) rotate(${vertical?90:0})`});
        edge.path=svg('g',{},svg('path',{d:connector(a,b,vertical)}),arrow);
        ink.append(edge.path);
      }
      for(const n of nodes){
        const {step:s,layer:f,x,y,w,h}=n,share=s&&stepShare(s);
        const title=f?`${f.label}, ${summary(f)}`:[s.label,brief(s),share&&`${share.value} of ${share.of} ${share.unit}`].filter(Boolean).join(', ');
        const b=action(title,()=>enter(n),{title,class:f?'rgx-file':'rgx-joint','data-layer':f?.id,'data-step':s?.id,
          'data-rgs-outcome':s?.outcome,'data-rgs-partial':s?.outcome==='held'&&share&&share.value<share.of,
          style:`left:${x-w/2}px;top:${y-h/2}px;width:${w}px;height:${h}px`},
          el('strong',{},labelOf(n)),f&&f.total!=null?el('small',{},short(f.total,'element')):share?el('small',{},`${share.value}/${share.of}`):null);
        b.addEventListener('focus',()=>{if(n!==active)selectNode(n,false)});
        surface.append(b);slots.set(n,b);
      }
      map.replaceChildren(surface);
      stage.replaceChildren(canvas);
      zoom(0);
      const minimum=vertical?Math.min(1,canvas.clientWidth/width):.7;
      if(camera.zoom<minimum){zoom(minimum/camera.zoom);canvas.scrollTo(0,0)}
      const n=nodes.find(n=>previous&&(n.layer&&n.layer===previous.layer||n.step&&n.step===previous.step))||nodes[0];
      selectNode(n,move);
      tools();changed();
    }
    // Keep a bounded window in each artifact. Selecting a link brings both
    // endpoints into their windows before measuring the connecting curve.
    const windows=new Map(),tiles=new Map();
    let ink,linesFrame,scroll,grid;
    function elements(f){
      const section=el('section',{'data-rgx-file':f.id});
      const c=state.selection?.cell;
      const link=c&&context.step?.own.find(l=>l.from===c.id&&layerOf.get(l.to)===f||l.to===c.id&&layerOf.get(l.from)===f);
      const id=layerOf.get(c?.id)===f?c.id:link?.from===c?.id?link?.to:link?.from;
      const {start,limit,shown}=plateWindow(f.cells,windows.get(f)||0,60,id);
      windows.set(f,start);
      const header=el('header',{},el('strong',{},f.label),el('small',{},f.cells.length>limit?
        `${start+1}–${start+limit} of ${f.cells.length}`:summary(f)));
      const page=d=>{windows.set(f,start+d*limit);choose(f.cells[clamp(start+d*limit,0,f.cells.length-1)])};
      if(start)header.append(action('Previous',()=>page(-1)));
      if(start+limit<f.cells.length)header.append(action('Next',()=>page(1)));
      section.append(header);
      for(const row of shown){
        const parent=cells.get(row.within);
        const b=action(naming(row),()=>choose(row),{'data-cell':row.id,title:locationOf(row),tabindex:-1},
          el('span',{},icon(kindIcon(row.kind,row.count)),el('strong',{},row.label)),
          el('small',{},row.kind,row.count>1?' ×'+number(row.count):'',parent?' · '+parent.label:''),
          row.text!=null?el('code',{},row.text):null);
        tiles.set(row.id,b);section.append(b);
      }
      return section;
    }
    function wires(){
      if(!context?.step||!grid?.isConnected||!tracing)return;
      const box=grid.getBoundingClientRect();
      const drawings=[],badges=[],occupied=[];
      const selected=state.selection;
      const endpoints=new Map([...tiles].map(([id,node])=>[id,node.getBoundingClientRect()]));
      const relevant=l=>selected?.cell&&(l.from===selected.cell.id||l.to===selected.cell.id)||selected?.rule!==undefined&&l.at===selected.rule;
      for(const l of [...context.step.own].sort((a,b)=>Number(!!relevant(b))-Number(!!relevant(a)))){
        const a=endpoints.get(l.from),b=endpoints.get(l.to);
        if(!a&&!b||!a&&l.from||!b&&l.to)continue;
        const x=(a?.right??b.left-38)-box.left,X=(b?.left??a.right+38)-box.left;
        const y=(a||b).top+(a||b).height/2-box.top,Y=(b||a).top+(b||a).height/2-box.top;
        const mid=(x+X)/2,cy=(y+Y)/2;
        const line=svg('path',{d:`M${x} ${y} C${mid} ${y} ${mid} ${Y} ${X} ${Y}`,'data-rgx-tone':l.state,'data-active':!!relevant(l)},svg('title',{},name(l)));
        drawings.push(line);
        if(occupied.some(v=>Math.abs(v-cy)<38))continue;
        occupied.push(cy);
        const full=l.rule?.label||word(l.state),short=l.rule?'R'+(l.at+1):word(l.state);
        badges.push(action(full,()=>{if(l.rule)showRule(l.step,l.at);else choose(cells.get(l.from||l.to))},
          {class:'rgx-wire-label',title:full,'data-active':!!relevant(l),style:`top:${cy}px`},
          el('span',{},short),l.rule?el('small',{},clip(full,105,11)):null));
      }
      ink.setAttribute('width',box.width);ink.setAttribute('height',box.height);
      ink.replaceChildren(...drawings.reverse());
      grid.querySelector('.rgx-wire-labels').replaceChildren(...badges);
    }
    function schedule(){cancelAnimationFrame(linesFrame);linesFrame=requestAnimationFrame(wires)}
    function highlight(){
      const {step,cell,rule}=state.selection||{};
      const nearby=new Set();
      for(const l of context?.step?.own||[])if(cell&&(l.from===cell.id||l.to===cell.id)||step&&rule!==undefined&&l.at===rule){
        nearby.add(l.from);nearby.add(l.to);
      }
      for(const [id,b] of tiles){
        b.toggleAttribute('data-rgx-current',cell?.id===id);
        b.toggleAttribute('data-linked',nearby.has(id)&&cell?.id!==id);
        b.tabIndex=cell?.id===id?0:-1;
      }
      schedule();
    }
    function compare(move=true){
      const {layer,step}=context;
      stage.dataset.pose=layer?'artifact':'step';
      const sources=layer?[layer]:step.from.map(id=>layers.get(id));
      tiles.clear();
      ink=svg('svg',{class:'rgx-lines','aria-hidden':true});
      grid=el('div',{class:'rgx-columns'},ink,el('div',{class:'rgx-side'},...sources.map(elements)));
      if(step){
        grid.append(el('div',{class:'rgx-wire-labels'}),step.b?elements(step.b):el('section',{},head(OUTCOME[step.outcome],'No output')));
        if(!tracing)grid=el('div',{class:'rgx-counts'},head(step.label,brief(step)),...step.own.map(l=>
          action(name(l),()=>showRule(step,l.at),{'data-rgx-tone':l.state},name(l),' · ',word(l.state),' ×',number(l.count))));
      }
      scroll=el('div',{class:'rgx-scroll'},grid);
      stage.replaceChildren(scroll);
      highlight();inspector();tools();
      if(move)focus(stage);
      const current=tiles.get(state.selection?.cell?.id);
      if(current){reveal(scroll,current);if(move)focus(current)}
    }
    function showRule(step,rule){
      if(context?.step!==step)enter({step});
      state.selection={step,rule};highlight();inspector();changed();
      focus(panel.querySelector('details[open] summary'));
    }
    function enter(n,cell=null,move=true){
      if(!n)return;
      if(state.view!=='space'){state.view='space';search.value='';syncTabs()}
      active=context=n;choice=null;state.selection=cell?{cell}:null;
      input.release();compare(move);changed();
    }
    function openCell(c){enter({layer:layerOf.get(c.id)},c)}
    function choose(c){
      if(!c)return;
      state.selection={cell:c};choice=null;
      const missing=context.step?.own.some(l=>l.from===c.id&&l.to&&!tiles.has(l.to)||l.to===c.id&&l.from&&!tiles.has(l.from));
      if(!tiles.has(c.id)||missing)compare();
      else {
        highlight();inspector();focus(tiles.get(c.id));reveal(scroll,tiles.get(c.id));
        const other=grid.querySelector('[data-linked]');
        if(other&&Math.abs(other.offsetTop-tiles.get(c.id).offsetTop)<scroll.clientHeight-120)reveal(scroll,other);
      }
      changed();
    }
    function hop(l,d){
      const c=peer(l,d);
      if(context?.step===l.step)choose(c);else enter({step:l.step},c);
    }
    function follow(c,d){
      const list=options(c,d);
      if(list.length<2){if(list.length)hop(list[0],d);else live.textContent='No listed counterpart in that direction.';return}
      choice=d;branches=list;index=0;
      const buttons=list.map(l=>branchLink(l,d));
      panel.replaceChildren(head(d>0?'Downstream':'Upstream','Choose a counterpart'),...buttons);
      focus(buttons[0]);
    }
    function moveElement(key){
      const d=key==='ArrowLeft'||key==='ArrowUp'?-1:1;
      const c=state.selection?.cell;
      if(c&&(key==='ArrowLeft'||key==='ArrowRight'))return follow(c,d);
      const files=context.layer?[context.layer]:[...context.step.from.map(id=>layers.get(id)),context.step.b].filter(Boolean);
      const rows=files.flatMap(f=>f.cells);
      choose(rows[c?clamp(rows.indexOf(c)+d,0,rows.length-1):0]);
    }
    function paged(region,rows,render){
      let start=0;
      function add(){
        const group=rows.slice(start,start+40).map(render);
        start+=group.length;
        region.append(...group);
        if(start<rows.length){
          const more=action('Show more ('+number(rows.length-start)+')',()=>{more.remove();const first=add();focus(first?.matches('button')?first:first?.querySelector('button'))});
          region.append(more);
        }
        return group[0];
      }
      add();
    }

    function traceCell(c){
      context=choice=null;state.view='trace';state.selection={cell:c};syncTabs();draw();focus(stage);
    }
    function traceBoard(){
      const selected=state.selection?.cell?.id;
      const groups=reviewGroups(scene,'trace',{selected,term:search.value},cells);
      if(!selected){
        const rows=groups.flatMap(g=>g.rows.map(r=>({file:g.label,cell:r.cell})));
        stage.append(head(search.value?'Search results':'Choose an element',short(rows.length,'listed element')));
        const list=el('div',{class:'rgx-results'});
        paged(list,rows,({file,cell})=>el('div',{},el('small',{},file),elementLink(cell,()=>traceCell(cell))));
        stage.append(list);return;
      }
      const c=cells.get(selected),rows=groups.flatMap(g=>g.rows);
      const path=pathBoard(scene,rows,selected,true,[],false,cells);
      stage.append(head(layerOf.get(selected).label+' · '+c.label,path.answer),
        action('All elements',()=>{state.selection=null;draw();focus(search)}));
      const board=el('div',{class:'rgx-path'});
      const copy=[];
      for(const group of groups.sort((a,b)=>a.rows[0].step.a.rank-b.rows[0].step.a.rank)){
        const step=group.rows[0].step,track=el('section',{},stepLink(step));
        for(const {link} of group.rows)copy.push([step.label,link.from,step.rules[link.rule]?.label,link.to||word(link.state)].join(' '));
        paged(track,group.rows,({link})=>{
          const end=id=>{
            if(!id)return el('span',{},word(link.state));
            const b=elementLink(cells.get(id),()=>traceCell(cells.get(id)));
            b.toggleAttribute('data-rgx-current',id===selected);return b;
          };
          return el('div',{class:'rgx-hop','data-rgx-tone':link.state},end(link.from),
            el('div',{},icon('follow-forward'),el('strong',{},step.rules[link.rule]?.label||word(link.state)),el('small',{},link.reason)),end(link.to));
        });
        board.append(track);
      }
      if(!rows.length)board.append(elementLink(c));
      stage.append(board,action('Browse in file',()=>openCell(c)));
      if(copy.length)stage.append(action('Copy path',async e=>{
        const b=e.currentTarget;try{await navigator.clipboard.writeText(copy.join('\n'));b.textContent='Copied'}
        catch{live.textContent='Copying is unavailable. Select the path text to copy it.'}
      }));
    }
    function accounting(){
      const filter=action('Exclusions and omissions',()=>{state.omitted=!state.omitted;draw();focus(stage.querySelector('[aria-pressed]'));changed()},{'aria-pressed':String(state.omitted)});
      stage.append(filter);
      let found=0;
      for(const a of accounts){
        const s=a.step,rows=policies.filter(r=>r.steps.has(s));
        if(state.only&&s.id!==state.only||state.omitted&&!rows.length)continue;
        found++;
        const row=el('section',{class:'rgx-ledger'},stepLink(s));
        for(const [key,n] of [[s.scope?'Measured '+(s.a.unit||s.scope.universe):'Measured',s.scope?.measured],['Carried',s.totals?.carried],['Left out',s.scope?a.left:null],['Outside',s.scope?.outside]]){
          row.append(el('div',{},el('small',{},key),el('b',{},n==null?'—':number(n))));
        }
        const note=el('div',{class:'rgx-reasons'},el('p',{},a.note));
        if(s.scope?.outside)note.append(el('p',{},s.scope.reason));
        const describe=(title,links,render)=>{
          if(!tracing){note.append(el('p',{},title));return}
          const details=el('details',{open:state.omitted},el('summary',{},title));
          paged(details,links,render);
          note.append(details);
        };
        for(const r of rows){
          const group=r.steps.get(s);
          const title=[word(r.state),r.label,number(group.count)+' '+r.unit].join(' · ');
          describe(title,group.rows,({link})=>el('div',{},link.reason,elementLink(cells.get(link.from))));
        }
        if(!state.omitted)for(const m of endMarks(a,cells,scene.listing?.mode==='complete').filter(m=>!declared(m.state))){
          describe(m.label,m.ends,({link})=>elementLink(cells.get(link.from||link.to)));
        }
        row.append(note);stage.append(row);
      }
      if(!found)stage.append(el('p',{},'No declared exclusions or omissions in this listing.'));
    }
    function differences(){
      const groups=comp.groups;
      const sections=[];
      for(const step of scene.steps){
        if(state.only&&step.id!==state.only)continue;
        const pairs=groups.filter(g=>g.step===step);
        const changes=step.links.filter(l=>l.to&&!l.from||!l.to&&l.from);
        if(!pairs.length&&!changes.length)continue;
        const same=pairs.flatMap(g=>g.rows).filter(r=>r.link.same?.includes('lexeme')).length;
        const part=el('section',{class:'rgx-diff'},stepLink(step));

        const structural=step.adapter==='html-block-comparison';
        const additions=changes.filter(l=>!l.from);
        if(structural){
          part.append(el('p',{},short(same,'shared block')+' unchanged · '+number(additions.length)+' added · '+number(changes.length-additions.length)+' removed'));
        }
        for(const add of [true,false]){
          const rows=add?additions:changes.filter(l=>l.from);
          if(!rows.length)continue;
          const detail=el('details',{open:structural},el('summary',{},(add?'Added':'Ended')+' ('+number(rows.length)+')'));
          paged(detail,rows,l=>{const c=cells.get(l.to||l.from);return el('div',{},elementLink(c,()=>enter({step},c)),el('small',{},structural?c.kind:l.reason||word(l.state)))});
          part.append(detail);
        }
        for(const g of pairs){
          const heading=structural&&!g.fields.length?'Unchanged blocks':g.title;
          const detail=el('details',{open:!!g.fields.length},el('summary',{},heading+' ('+number(g.rows.length)+')'));
          paged(detail,g.rows,({a,b})=>el('div',{class:'rgx-hop'},elementLink(a,()=>enter({step},a)),icon('follow-forward'),elementLink(b,()=>enter({step},b))));
          part.append(detail);
        }
        sections.push({part,structural});
      }
      stage.append(...sections.sort((a,b)=>Number(b.structural)-Number(a.structural)).map(s=>s.part));
      if(!sections.length)stage.append(el('p',{},'No element differences are listed.'));
    }
    function tools(){
      toolbar.replaceChildren();
      if(state.view==='space'){
        if(context)toolbar.append(tool('Back','up',back,{'data-rgx-up':true}));
        else toolbar.append(tool('Zoom out','minus',()=>zoom(.82)),tool('Zoom in','plus',()=>zoom(1.22)),tool('Fit diagram','fit',()=>zoom(0)));
        if(context)toolbar.append(tool('Chain overview','panels',home,{'data-rgx-home':true}));
      }else if(state.view!=='trace'){
        const filter=el('select',{'aria-label':'Show step'},el('option',{value:''},'All steps'),...scene.steps.map(s=>el('option',{value:s.id},s.label)));
        filter.value=state.only;
        filter.addEventListener('change',()=>{state.only=filter.value;draw();focus(toolbar.firstChild)});
        toolbar.append(filter);
      }
    }
    function syncTabs(){
      for(const b of tabs.children){
        const selected=b.dataset.rgxTab===state.view;
        b.tabIndex=selected?0:-1;b.setAttribute('aria-selected',String(selected));
        if(selected)body.setAttribute('aria-labelledby',b.id);
      }
      shell.dataset.view=state.view;
      panel.hidden=state.view!=='space';
    }
    function draw(move=false){
      evidence?.close();syncTabs();tools();
      if(state.view==='space'){
        if(context)compare(move);else overview(move);
      }else {
        input.release();stage.dataset.pose=state.view;stage.replaceChildren();stage.scrollTop=0;
        if(!tracing&&state.view!=='account')stage.append(el('p',{},'This record contains counts only. No individual element links are available.'));
        else if(state.view==='trace')traceBoard();
        else if(state.view==='account')accounting();
        else differences();
        if(move)focus(stage);
      }
      changed();
    }
    function question(key,move=true){
      state.view=key;
      choice=null;
      if(key!=='trace')search.value='';
      if(key==='space'&&state.selection?.cell&&!context)context={layer:layerOf.get(state.selection.cell.id)};
      if(key!=='space')context=null;
      if(key!=='trace'&&key!=='space')state.selection=null;
      draw(move);
    }
    function home(){
      active=context=null;state.only='';state.omitted=false;state.selection=null;
      question('space');
    }
    function back(){
      if(choice){choice=null;inspector();focus(tiles.get(state.selection.cell.id));return}
      if(state.view==='trace'&&state.selection?.cell){state.selection=null;draw();focus(search);return}
      if(state.view!=='space'){home();return}
      if(state.selection&&context){state.selection=null;compare();changed();return}
      if(context){overview();return}
      close();
    }
    function address(){
      const safe=p=>cells.has(p)?'view '+p:p;
      const s=state.selection;
      if(state.view==='trace'&&s?.cell)return s.cell.id;
      let place=state.view==='space'?s?.cell?'element:'+s.cell.id:context?.step?'step:'+context.step.id+(s?.rule!=null?':'+s.rule:''):context?.layer?'file:'+context.layer.id:'':
        'question:'+(state.view==='account'&&state.omitted?'omitted':state.view);
      if(s?.cell&&context?.step&&state.view==='space')place='card:step:'+context.step.id+'|'+place;
      if(state.only&&['account','difference'].includes(state.view))place='filter:'+state.only+'|'+place;
      return safe(place);
    }
    function show(raw){
      if(raw===undefined){draw();return}
      search.value='';state.selection=active=context=choice=null;state.view='space';state.only='';state.omitted=false;
      let place=raw;
      const take=()=>{const at=place.indexOf('|'),head=at<0?place:place.slice(0,at);place=at<0?'':place.slice(at+1);return head};
      if(!place.startsWith('view ')&&cells.has(place)){state.view='trace';state.selection={cell:cells.get(place)};draw();return}
      place=place.replace(/^view /,'');
      if(place.startsWith('filter:')){
        const id=take().slice(7);state.only=scene.steps.find(s=>s.id===id)?.id||'';
      }
      if(place.startsWith('question:')){
        const key=take().slice(9);
        if(key==='omitted'){state.view='account';state.omitted=true}
        else if(key==='find')state.view='trace';
        else if(Object.hasOwn(tabNames,key))state.view=key;
        else if(key==='rules'&&!place&&scene.steps.length)place='step:'+(state.only||scene.steps[0].id);
      }
      let card=null;
      if(place.startsWith('card:'))card=take().slice(5);
      const selection=stepSelection(card||place,scene.steps);
      const [kind,...rest]=place.split(':'),id=rest.join(':');
      const c=cells.get(place)||(['element','container'].includes(kind)&&cells.get(id));
      if(c){
        state.selection={cell:c};
        if(state.view==='space'){
          const file=layerOf.get(c.id),step=selection?.step;
          context=step&&(step.b===file||step.from.includes(file.id))?{step}:{layer:file};
        }
      }else if(selection){
        context={step:selection.step};state.selection=selection.rule!=null?selection:null;
      }else if(kind==='file'&&layers.has(id))context={layer:layers.get(id)};
      if(state.view==='space')active=context;
      draw();
    }
    const atOverview=()=>!choice&&!context&&state.view==='space';
    function keys(e){
      if(!before||(!shell.contains(e.target)&&!(dialog.hasAttribute('aria-modal')&&e.target===document.body)))return;
      if(e.key==='Tab'&&dialog.hasAttribute('aria-modal')){
        const stops=[...shell.querySelectorAll('button,input,select,a[href],summary,[tabindex]')].filter(n=>n.tabIndex>=0&&!n.disabled&&n.checkVisibility());
        const first=stops[0],last=stops.at(-1);
        if(first&&(e.target===document.body||(e.shiftKey?e.target===first:e.target===last))){e.preventDefault();focus(e.shiftKey?last:first)}
      }
      if(evidence?.escape(e)||e.ctrlKey||e.metaKey||e.altKey)return;
      // When the explorer opened first, leave this Escape for the frame control.
      if(e.key==='Escape'&&atOverview()&&shell.closest('[data-rg-full]'))return;
      const stop=()=>{e.preventDefault();e.stopImmediatePropagation()};
      if(e.key==='Escape'||e.key==='Backspace'&&e.target!==search){stop();input.release();back();return}
      if(e.target.matches('input,select,.rgx-evidence'))return;
      if(e.key==='Home'){stop();home();return}
      if(tabs.contains(e.target)){
        if(e.key==='ArrowDown'){stop();focus(state.view==='space'&&!context?slots.get(active):stage);return}
        if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
          stop();const items=[...tabs.children],b=items[(items.indexOf(e.target)+items.length+(e.key==='ArrowLeft'?-1:1))%items.length];
          question(b.dataset.rgxTab,false);focus(b);
        }
        return;
      }
      if(choice&&['ArrowDown','ArrowUp','Enter'].includes(e.key)){
        stop();if(e.key==='Enter'){const which=[...panel.querySelectorAll('[data-rgx-hop]')].indexOf(e.target);hop(branches[which<0?index:which],choice);return}
        index=(index+branches.length+(e.key==='ArrowDown'?1:-1))%branches.length;
        const b=panel.querySelectorAll('[data-rgx-hop]')[index];focus(b);reveal(panel,b);return;
      }
      if(state.view!=='space'||!stage.contains(e.target))return;
      if(!context&&['PageUp','PageDown','End'].includes(e.key)){stop();canvas.scrollBy(0,e.key==='End'?canvas.scrollHeight:(e.key==='PageUp'?-1:1)*canvas.clientHeight);return}
      if(e.key.startsWith('Arrow')){
        stop();if(context)moveElement(e.key);else selectNode(toward(graph,active,e.key));return;
      }
      if(e.key==='Enter'||e.key===' '&&context&&!e.target.closest('button')){
        if(e.target.closest('.rgx-wire-label,.rgx-counts button,header button'))return;
        stop();if(!context)enter(active);
        else if(state.selection?.cell)traceCell(state.selection.cell);
        else moveElement('ArrowDown');
      }else if(!context&&['+','=','-','0'].includes(e.key)){stop();zoom(e.key==='0'?0:e.key==='-'?.8:1.25)}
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
      if(!expanded&&covers&&!shell.contains(document.activeElement))focus(stage);
      full.button.hidden=!expanded&&covers;
      shell.toggleAttribute('data-rgx-room',full.button.hidden);
      modality(expanded||covers);
    }
    function construct(){
      tabs=el('div',{role:'tablist','aria-label':'Chain views'});
      for(const [key,[title,glyph]] of Object.entries(tabNames)){
        const tab=action(title,()=>question(key),{role:'tab','data-rgx-tab':key,id:root.id+'~tab-'+key,'aria-controls':root.id+'~board',title},icon(glyph),el('span',{},title));
        tabs.append(tab);
      }
      search=el('input',{type:'search',placeholder:'Find…','aria-label':'Find an element',hidden:!tracing});
      search.addEventListener('input',()=>{state.selection=null;question('trace',false)});
      search.addEventListener('keydown',e=>{if(['Enter','ArrowDown'].includes(e.key)){e.preventDefault();const first=stage.querySelector('[data-rgx-endpoint]');if(e.key==='Enter')first?.click();else focus(first)}});
      toolbar=el('div',{class:'rgx-tools'});
      const closeButton=root.dataset.rgxReturn?.trim()?action(root.dataset.rgxReturn,()=>close(),{'data-rgx-close':true}):tool('Close','close',()=>close(),{'data-rgx-close':true});
      const bar=el('header',{class:'rgx-bar'},tabs,search,toolbar,closeButton);
      stage=el('div',{class:'rgx-stage',tabindex:0});
      panel=el('aside',{class:'rgx-panel','aria-label':'Inspector',tabindex:0});
      body=el('div',{class:'rgx-main',role:'tabpanel',id:root.id+'~board'},stage,panel);
      map=el('div',{class:'rgx-map'});
      canvas=el('div',{class:'rgx-canvas',role:'group','aria-label':'Artifact graph',tabindex:-1},map);
      input=window.RegenViewInput(canvas,life.signal,zoom);
      // A wide chain may have horizontal travel only. Once engaged, use
      // vertical wheel motion for zoom and leave Shift+wheel for panning.
      canvas.addEventListener('wheel',e=>{
        if(!e.shiftKey&&canvas.scrollHeight<=canvas.clientHeight+1)input.wheel(e,zoom,true);
      },{capture:true,passive:false,signal:life.signal});
      live=el('p',{class:'rgx-live',role:'status'});
      const listing=scene.listing;
      const note=listing&&listing.mode!=='complete'?`${listing.mode}: ${number(listing.elements_listed)} of ${number(listing.elements_total)} elements listed`:'';
      shell=el('div',{class:'rgx-frame'},bar,note?el('span',{class:'rgx-listing',title:note},note):null,body,live);
      reader=root.querySelector('.rgs-reader');
      dialog=el('dialog',{class:'rgx-dialog','aria-label':scene.title},shell);
      (root.querySelector('.rgs-viewport')||root).append(dialog);
      watchRemoval(shell);evidence?.wire(shell);
      full=reader?.rgFullScreen||window.RegenFullScreen(shell,bar,life.signal);
      // When the reader expanded first, keep the original key for back() until the overview.
      (reader?.rgFullScreen?reader:shell).addEventListener('rg-full-escape',e=>{
        if(before&&!atOverview())e.preventDefault();
      },{signal:life.signal});
      observed(new ResizeObserver(()=>{
        if(!before)return;
        frameMode();
        if(stage.clientWidth===layoutWidth&&stage.clientHeight===layoutHeight)return;
        layoutWidth=stage.clientWidth;layoutHeight=stage.clientHeight;
        if(state.view!=='space')return;
        if(context)schedule();
        else if(graph?.portrait!==(layoutWidth<540))overview(stage.contains(document.activeElement));
        else if(camera.homed)zoom(0);
      })).observe(stage);
      dialog.addEventListener('cancel',e=>{e.preventDefault();back()});
      dialog.addEventListener('close',()=>{if(before)close()});
    }
    const open=partName=>{
      if(life.signal.aborted)return;
      if(!dialog)construct();
      if(dialog.open){if(before&&partName!==undefined){show(partName);publish(true)}return}
      shell.querySelector('.rgx-bar').insertBefore(full.button,shell.querySelector('[data-rgx-close]'));
      before={url:ownsAddress&&routePart(location.hash,root.id)===null?location.href:null};
      origin=document.activeElement instanceof HTMLElement&&document.activeElement!==document.body?document.activeElement:entry;
      dialog.open=true;
      window.addEventListener('keydown',keys,true);
      frameMode();show(partName);
      focus(state.view==='space'&&!context?slots.get(active):stage);
      entry.setAttribute('aria-expanded','true');publish();
    };
    const close = (returnToOpener=true) => {
      if(!before)return;
      publish();if(!before)return;
      const was=before,part=lastPart;before=null;lastPart=null;
      const closingUrl=ownsAddress?location.href:null;
      evidence?.close();
      input.release();window.removeEventListener('keydown',keys,true);cancelAnimationFrame(linesFrame);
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
