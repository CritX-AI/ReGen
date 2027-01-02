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
// Presentation only: outcomes, assessments, the figure and artifact bytes are native output.
(() => {
  'use strict';
  // Coverage explorer: a component of its own beside this file (explorer in place of showcase in its name).
  // It is fetched once, and only where a showcase carries a scene; it mounts itself and reveals its entry.
  const beside = document.currentScript?.src || '';
  if (!window.regenExplorer && document.querySelector('[data-regen-showcase] script[data-rgx-scene]') && /showcase[^/]*\.js(?:[?#].*)?$/.test(beside)) {
    const sibling = type => beside.replace(/showcase(?=[^/]*$)/, 'explorer').replace(/\.js(?=$|[?#])/, `.${type}`);
    const sheet = document.createElement('link'), script = document.createElement('script');
    sheet.rel = 'stylesheet'; sheet.href = sibling('css'); script.src = sibling('js'); script.defer = true; document.head.append(sheet, script);
  }
  const is = (element, selector) => { try { return element.matches(selector); } catch { return false; } };
  for (const root of document.querySelectorAll('[data-regen-showcase]')) {
    const store = root.querySelector('[data-rgs-records]'), sheet = root.querySelector('dialog[data-rgs-detail]');
    if (!store || !sheet) continue;
    const part = name => root.querySelector(`[data-rgs-part="${name}"]`);
    const header = part('header'), results = part('results'), viewport = part('drawing');
    const reader = viewport.closest('.rgs-reader'), layout = header.closest('.rgs-layout');
    if (results) {
      // Keep the tally in place when the host adds reading notes after it.
      const summary = header.querySelector('.rgs-coverage:last-child'), slot = results.parentElement;
      const arrange = () => {
        // Native full screen can resize the background page. Keep its return slot intact.
        if (reader.hasAttribute('data-rg-full')) return;
        const band = getComputedStyle(layout).getPropertyValue('--rgs-layout').trim() === 'band';
        if (layout.hasAttribute('data-rgs-band') === band) return;
        // Move the interactive results between slots in reading order. Both
        // the drawing and its levels keep their authored DOM addresses.
        const focus = results.contains(document.activeElement) ? document.activeElement : null;
        if (band) header.after(results);
        else slot.append(results);
        if (summary) (band ? results : header).append(summary);
        layout.toggleAttribute('data-rgs-band',band);
        focus?.focus({preventScroll:true});
      };
      arrange();
      // Moving the result panel changes the observed layout's height. Wait
      // until the next frame before changing the grid inside its resize pass.
      new ResizeObserver(() => requestAnimationFrame(arrange)).observe(layout);
      reader.addEventListener('rg-full-resize',arrange);
    }
    const order = [...store.children], records = new Map(order.map(record => [record.dataset.rgsRecord, record]));
    const trace = root.querySelector('[data-rgs-trace]');
    let tracing = false, focused = null, selected = null, origin = null, trail = [], step = null;
    // Fit the column as a whole. Remember the width of overflowing claims
    // while the shorter actions are visible, so their fit cannot undo the switch.
    const labels = new Map();
    const needsActions = () => {
      let available = Infinity, required = 0;
      for (const [target, label] of labels) {
        const width = target.clientWidth;
        if (width > 0) available = Math.min(available, width);
        if (width > 0 && target.textContent === label.full && target.scrollWidth > width) {
          label.required = target.scrollWidth;
        }
        required = Math.max(required, label.required);
      }
      return available < required;
    };
    const showLabels = compact => {
      let changed = false;
      for (const [target, label] of labels) {
        if (!compact) label.required = 0;
        const text = compact ? label.action : label.full;
        if (target.textContent === text) continue;
        const button = target.parentElement;
        target.textContent = text;
        changed = true;
        if (compact) button.setAttribute('aria-label', `${text}: ${button.title}`);
        else button.removeAttribute('aria-label');
      }
      return changed;
    };
    const fitLabels = entries => {
      const nowrap = getComputedStyle(entries[0].target).whiteSpace === 'nowrap';
      const compact = nowrap && needsActions();
      const changed = showLabels(compact);
      // Restoring claims can cross a font or padding breakpoint without
      // resizing the grid cells. Measure them again before the next paint.
      if (changed && !compact && nowrap && needsActions()) showLabels(true);
    };
    // Result rows are links without script and buttons with it.
    for (const link of root.querySelectorAll('a.rgs-result')) {
      const button = document.createElement('button'); button.type = 'button'; button.className = link.className;
      for (const { name, value } of [...link.attributes]) if (name.startsWith('data-') || name.startsWith('aria-')) button.setAttribute(name, value);
      const title = link.querySelector('.rgs-result-title');
      const said = link.querySelector('.rgs-said').textContent;
      // Only standalone counts add information. A visual fraction repeats the spoken measure.
      const count = link.querySelector('.rgs-count:not([aria-hidden])');
      button.title = `${title.textContent}${count ? `: ${count.textContent}` : ''}${said ? ` — ${said}` : ''}`;
      const action = records.get(link.dataset.rgsSelect).dataset.rgsVerb;
      if (!count && action && action.length < title.textContent.length) {
        labels.set(title, {full:title.textContent, action, required:0});
      }
      button.append(...link.childNodes); link.replaceWith(button);
    }
    if (labels.size) {
      const observer = new ResizeObserver(fitLabels);
      for (const label of labels.keys()) observer.observe(label);
    }
    // One detail sheet above the page, used only while raw bytes are traced.
    const paths={close:'M6 6l12 12M18 6 6 18',back:'M20 12H4m7-7-7 7 7 7',info:'M12 10v7m0-10v1M22 12a10 10 0 1 0-20 0 10 10 0 1 0 20 0',rules:'M4 4h16v16H4zM4 9h16M9 9v11'};
    const symbol=(node,label,key)=>{node.title=label;node.setAttribute('aria-label',label);
      const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('width','16');svg.setAttribute('height','16');svg.setAttribute('aria-hidden','true');
      const path=document.createElementNS(svg.namespaceURI,'path');path.setAttribute('d',paths[key]);path.setAttribute('fill','none');path.setAttribute('stroke','currentColor');path.setAttribute('stroke-width','2');svg.append(path);node.replaceChildren(svg);return node;};
    const control = (label, name, key) => { const button = document.createElement('button'); button.type = 'button'; button.className = name; return symbol(button,label,key); };
    // Chromium checks containment before dispatching the wheel. A child can change
    // the scroll range without resizing any of the dialog's existing boxes.
    const watchFit = (dialog, sync, ...boxes) => {
      const life = new AbortController();
      const size = new ResizeObserver(sync), changes = new MutationObserver(sync);
      for (const box of [dialog, ...boxes]) size.observe(box, {box:'border-box'});
      changes.observe(dialog, {childList:true, subtree:true});
      life.signal.addEventListener('abort', () => { size.disconnect(); changes.disconnect(); }, {once:true});
      return life;
    };
    let sheetFit, overFit;
    const infoFor = (owner, label, sync) => {
      const button = control(label, 'rgs-info', 'info');
      button.setAttribute('aria-expanded', 'false');
      button.onclick = () => {
        button.setAttribute('aria-expanded', String(owner.toggleAttribute('data-rgs-info')));
        sync();
      };
      return button;
    };
    const sheetBody = document.createElement('div'); sheetBody.className = 'rgs-sheet-body';
    const syncSheetFit = () => sheet.toggleAttribute('data-rg-chain',
      sheetBody.scrollHeight <= sheetBody.clientHeight && sheet.scrollHeight <= sheet.clientHeight);
    const bar = document.createElement('div'); bar.className = 'rgs-sheet-bar';
    const sheetInfo = infoFor(sheet, 'Record information', syncSheetFit);
    const back = control('Back', 'rgs-back','back'), close = control('Close', 'rgs-close','close'); back.hidden = true;
    const status = document.createElement('p'); status.className = 'rgs-status'; status.setAttribute('role', 'status');
    const tabs = document.createElement('nav'); tabs.className = 'rgs-sheet-tabs'; tabs.setAttribute('aria-label', 'Records');
    for (const item of order) {
      const pill = document.createElement('button'); pill.type = 'button'; pill.className = 'rgs-sheet-tab';
      pill.dataset.rgsSelect = item.dataset.rgsRecord;
      pill.dataset.rgsKind = item.dataset.rgsRecord.startsWith('artifact:') ? 'artifact' : 'relation';
      pill.textContent = item.querySelector('h3')?.textContent?.trim() || item.id;
      tabs.append(pill);
    }
    bar.append(back,status,sheetInfo,close); sheet.append(bar, tabs, sheetBody);
    const triggers = () => [...root.querySelectorAll('[data-rgs-select]')].filter(item => !item.closest('[data-rgs-record],.rgs-sheet-tabs'));
    const shown = element => !!element && element.getClientRects().length > 0;
    const chips = () => [...root.querySelectorAll('a.rgs-chip')].filter(shown);
    const rove = current => { const all = chips(), stop = all.includes(current) ? current : all.find(chip => chip.getAttribute('aria-current')) || all.find(chip => chip.hasAttribute('data-rgs-entry')) || all[0];
      for (const chip of root.querySelectorAll('a.rgs-chip')) chip.setAttribute('tabindex', chip === stop ? '0' : '-1'); };
    // One overlay above the page: the selected transformation's sentence, its models and rules where it
    // has a view, and its adapter's rules one step further. What lies under it keeps its box. The path of
    // open levels is the breadcrumb; each entry remembers what opened it, so going back returns there.
    const over = root.querySelector('dialog[data-rgs-over]'), levelHome = part('levels'), flow = viewport.querySelector('.rgs-flow');
    window.RegenContainScroll(sheet); if (over) window.RegenContainScroll(over);
    if (flow) {
      const flows = flow.parentElement;
      const syncFlow = () => {
        flows.toggleAttribute('data-rgs-more-above', flow.scrollTop > 4);
        flows.toggleAttribute('data-rgs-more-below', flow.scrollTop + flow.clientHeight < flow.scrollHeight - 4);
        flows.toggleAttribute('data-rgs-engaged', flow.hasAttribute('data-rg-engaged'));
      };
      flow.addEventListener('scroll', syncFlow, {passive:true});
      const mid = flow.querySelector('svg[data-rgs-arrangement="mid"]');
      const size = new ResizeObserver(() => {
        // Use the unzoomed width so zoom still magnifies the labels.
        if (mid?.clientWidth) mid.style.setProperty('--rgs-fit', mid.clientWidth / mid.viewBox.baseVal.width);
        syncFlow();
      });
      size.observe(flow);
      for (const svg of flow.querySelectorAll('svg.rgs-svg')) size.observe(svg);
      // Zoom changes the scroll range without resizing the SVG.
      new MutationObserver(syncFlow).observe(flow, {attributeFilter:['data-rg-engaged','style']});
      let zoom = 1;
      flow.tabIndex = 0;
      window.RegenViewInput(flow, undefined, factor => {
        zoom = factor ? Math.min(4,Math.max(1,zoom*factor)) : 1;
        flow.style.setProperty('--rgs-zoom',zoom);
      });
    }
    const home = [...root.querySelectorAll('[data-rgs-level]')], levels = new Map(home.map(level => [level.id, level]));
    const overBar = document.createElement('div'); overBar.className = 'rgs-over-bar';
    const path = document.createElement('nav'); path.className = 'rgs-crumbs'; path.setAttribute('aria-label', 'Lineage level'); path.append(document.createElement('ol'));
    const syncOverFit = () => over.toggleAttribute('data-rg-chain', over.scrollHeight <= over.clientHeight);
    const stageInfo = infoFor(over, 'Stage information', syncOverFit);
    const shutOver = control('Close', 'rgs-over-close','close'), verdict=document.createElement('span'), told = document.createElement('p'), stage = document.createElement('div');
    verdict.className='rgs-verdict';told.className = 'rgs-step'; stage.className = 'rgs-over-body'; overBar.append(path,verdict,stageInfo,shutOver);
    if (over) over.append(overBar, told, stage);
    const switchBar = part('tools');
    if (switchBar) {
      reader.rgFullScreen = window.RegenFullScreen(reader, switchBar);
      reader.addEventListener('rg-full-resize', () => {
        if (!reader.isConnected || !shown(reader) || getComputedStyle(reader).visibility === 'hidden') root.rgxExplorer?.close();
      });
    }
    let opened = [], origins = [];
    const edgeOf = key => [...root.querySelectorAll(`a.rgs-edge[data-rgs-select="${key}"]`)].find(shown) || null;
    const rules = level => [...([...level.querySelectorAll('svg.rgs-map')].find(shown)?.querySelectorAll('a.rgs-rule') || [])];
    // One sentence under a level: the hovered, focused or selected rule, else what the level shows.
    const tell = level => { const key = level.rgsPeek ?? level.dataset.rgsPicked ?? 'summary';
      for (const item of level.querySelectorAll('[data-rgs-tell]')) item.toggleAttribute('data-rgs-on', item.dataset.rgsTell === key); };
    const roveRules = (level, current) => { const all = rules(level), stop = all.includes(current) ? current : all.find(rule => rule.getAttribute('aria-current')) || all[0];
      for (const rule of level.querySelectorAll('a.rgs-rule')) rule.setAttribute('tabindex', rule === stop ? '0' : '-1'); };
    const pick = (level, key) => { if (key === null || level.dataset.rgsPicked === key) delete level.dataset.rgsPicked; else level.dataset.rgsPicked = key;
      for (const rule of level.querySelectorAll('a.rgs-rule')) { if (rule.dataset.rgsRule === level.dataset.rgsPicked) rule.setAttribute('aria-current', 'true'); else rule.removeAttribute('aria-current'); }
      tell(level); };
    const crumb = (label, id) => { const item = document.createElement('li'), node = document.createElement(id === null ? 'span' : 'a');
      if (id === null) { node.setAttribute('aria-current', 'location'); node.tabIndex = -1; } else { node.href = `#${id || root.id}`; node.dataset.rgsInto = id; }
      if(id==='')symbol(node,'Back to the lineage','back');else node.textContent=label;item.append(node); return item; };
    const render = () => { const top = opened.at(-1) || null, record = records.get(step), title = record.querySelector('h3');
      for (const item of home) { item.toggleAttribute('data-rgs-on', item === top); if (item !== top) { item.rgsPeek = null; pick(item, null); } }
      levelHome?.append(...home); stage.replaceChildren(...(top ? [top] : []));
      const fields = record.querySelectorAll('h4, .rgs-facts, .rgs-parts');
      if (!top?.dataset.rgsParent) {
        stage.append(...Array.from(fields, field => field.cloneNode(true)));
      }
      path.firstElementChild.replaceChildren(crumb('Lineage', ''), ...(top ? opened.map(level => crumb(level.dataset.rgsTitle, level === top ? null : level.id)) : [crumb(record.dataset.rgsVerb || title.textContent, null)]));
      over.removeAttribute('data-rgs-info');stageInfo.setAttribute('aria-expanded','false');
      overBar.querySelector('.rgs-into')?.remove();
      const jump=top?.querySelector('.rgs-level-bar>.rgs-into');
      if(jump){const link=jump.cloneNode(false);symbol(link,jump.textContent,'rules');stageInfo.before(link);}
      const rows = root.querySelectorAll(`.rgs-result[data-rgs-select="${step}"]`);
      const result = rows.length === 1 ? rows[0] : null;
      verdict.title = result?.title || title.textContent;
      verdict.replaceChildren(...[title.querySelector('svg'),result?.querySelector('.rgs-count')].filter(Boolean).map(n=>n.cloneNode(true)));
      verdict.setAttribute('aria-label',verdict.title);verdict.setAttribute('role','img');
      // The step's sentence: outcome, claim, what the producer found, the words its row leaves out, then what was left out.
      const name = document.createElement('strong'), text = document.createElement('span'); name.textContent = title.textContent;
      text.append(name, ` ${record.querySelector('.rgs-summary').textContent}`);
      if (record.dataset.rgsOutcome !== 'unchecked') { const said = document.createElement('span'); said.className = 'rgs-assessed';
        said.textContent = [record.querySelector('.rgs-line .rgs-word'), record.querySelector('.rgs-assessed')].filter(Boolean).map(part => part.textContent).join('. '); text.append(said); }
      const omitted = record.querySelector('.rgs-omitted'); if (omitted) { const less = document.createElement('span'); less.className = 'rgs-omitted'; less.textContent = omitted.textContent; text.append(less); }
      told.dataset.rgsOutcome = record.dataset.rgsOutcome;
      told.toggleAttribute('data-rgs-partial', record.hasAttribute('data-rgs-partial'));
      told.replaceChildren(...[title.querySelector('svg')?.cloneNode(true)].filter(Boolean), text);
      over.setAttribute('aria-label', top ? top.dataset.rgsTitle : title.textContent); root.toggleAttribute('data-rgs-inside', !!top);
      if (top) { tell(top); roveRules(top); }
      history.replaceState(history.state, '', top ? `#${encodeURIComponent(top.id)}` : location.pathname + location.search);
      over.scrollTop = 0; over.open = true; if (top) roveRules(top);
      overFit ??= watchFit(over, syncOverFit, overBar, told, stage);
      syncOverFit();
    };
    const hideOver = () => { if (!step) return; step = null; opened = []; origins = [];
      overFit.abort(); overFit = null;
      for (const item of home) { item.removeAttribute('data-rgs-on'); item.rgsPeek = null; pick(item, null); }
      levelHome?.append(...home); root.removeAttribute('data-rgs-inside');
      over.open = false;
      history.replaceState(history.state, '', location.pathname + location.search); };
    // A transformation's sentence in the overlay, with its view where it has one.
    const showStep = key => { const into = [...root.querySelectorAll(`a.rgs-edge[data-rgs-select="${key}"]`)].map(edge => levels.get(edge.dataset.rgsInto)).find(Boolean);
      step = key; opened = into ? [into] : []; origins = into ? [null] : []; mark(); rove(); render();
      path.querySelector('a').focus({ preventScroll: true }); };
    const enter = (id, from = null) => { const next = levels.get(id); if (!next) return false;
      if (selected) tracingTo(false);
      const at = opened.indexOf(next);
      if (at >= 0) { opened.length = at + 1; origins.length = at + 1; }
      else {
        // A level opened from the one on show extends the path; any other entry takes the declared path.
        if (!(step && from && opened.length && (opened.at(-1).contains(from) || overBar.contains(from)))) { opened = []; origins = [];
          for (let above = levels.get(next.dataset.rgsParent); above; above = levels.get(above.dataset.rgsParent)) { opened.unshift(above); origins.unshift(null); }
          const first = opened[0] || next, owner = [...root.querySelectorAll('a.rgs-edge[data-rgs-into]')].find(edge => edge.dataset.rgsInto === first.id);
          if (!owner) return false;
          if (from && !from.closest('[data-rgs-record]') && !over.contains(from)) origin = from; else if (step !== owner.dataset.rgsSelect) origin = null;
          step = focused = owner.dataset.rgsSelect; }
        opened.push(next); origins.push(from && over.contains(from) ? from : null);
      }
      mark(); rove(); render(); path.querySelector('a').focus({ preventScroll: true }); return true; };
    // Back one level; from a transformation, or with `all`, the overlay closes and focus returns to what opened it.
    const leave = (all = false) => { if (!step) return;
      if (all || opened.length < 2) { clear(); return; }
      opened.pop(); const from = origins.pop(); render();
      (shown(from) && over.contains(from) ? from : overBar.querySelector('.rgs-into') || path.querySelector('a')).focus({ preventScroll: true }); };
    const glance = (event, on) => { const top = opened.at(-1); if (!top) return;
      const rule = on && event.target instanceof Element ? event.target.closest('a.rgs-rule') : null;
      top.rgsPeek = rule && top.contains(rule) ? rule.dataset.rgsRule : null; tell(top); };
    // Selection lights one transformation, or one artifact with what it takes part in; the rest recedes.
    const mark = () => {
      const lit = new Set(focused ? [focused] : []);
      if (focused) for (const edge of root.querySelectorAll('a.rgs-edge')) {
        const ends = [...edge.dataset.rgsFrom.split(' '), edge.dataset.rgsTo].filter(Boolean).map(key => `artifact:${key}`);
        if (edge.dataset.rgsSelect === focused) ends.forEach(key => lit.add(key));
        else if (ends.includes(focused)) { lit.add(edge.dataset.rgsSelect); ends.forEach(key => lit.add(key)); }
      }
      root.toggleAttribute('data-rgs-focused', !!focused);
      for (const item of triggers()) {
        const current = item.dataset.rgsSelect === focused;
        item.toggleAttribute('data-rgs-lit', lit.has(item.dataset.rgsSelect));
        if (current) item.setAttribute('aria-current', 'true'); else item.removeAttribute('aria-current');
        if (tracing) { item.setAttribute('aria-controls', sheet.id); item.setAttribute('aria-expanded', String(current && !!selected)); }
        else if (over && item.dataset.rgsSelect.startsWith('relation:')) { item.setAttribute('aria-controls', over.id); item.setAttribute('aria-expanded', String(current && !!step)); }
        else { item.removeAttribute('aria-controls'); item.removeAttribute('aria-expanded'); }
      }
    };
    const autoOpened = new Set();
    const syncTabs = key => {
      tabs.hidden = !key;
      for (const pill of tabs.querySelectorAll('.rgs-sheet-tab')) {
        const active = pill.dataset.rgsSelect === key;
        if (active) {
          pill.setAttribute('aria-current', 'location');
          tabs.scrollLeft = pill.offsetLeft - (tabs.clientWidth - pill.offsetWidth) / 2;
        } else pill.removeAttribute('aria-current');
      }
    };
    const closeRecord = () => {
      sheetFit.abort(); sheetFit = null;
      sheet.open = false;
      for (const d of autoOpened) d.open = false;
      autoOpened.clear();
      syncTabs(null);
      store.append(...order); selected = null; trail = []; sheetBody.replaceChildren();
      history.replaceState(history.state, '', location.pathname + location.search);
    };
    const open = key => {
      const next = records.get(key); if (!next) return;
      sheetFit?.abort();
      for (const d of autoOpened) d.open = false;
      autoOpened.clear();
      store.append(...order); selected = next;
      if (key.startsWith('artifact:')) {
        for (const d of next.querySelectorAll('details')) if (!d.open) { d.open = true; autoOpened.add(d); }
      }
      sheetBody.replaceChildren(next); back.hidden = !trail.length;
      sheet.removeAttribute('data-rgs-info');sheetInfo.setAttribute('aria-expanded','false');
      const title = next.querySelector('h3').textContent; sheet.setAttribute('aria-label', title); status.textContent = title;
      sheet.scrollTop = 0; sheetBody.scrollTop = 0;
      mark(); sheet.open = true; syncTabs(key);
      history.replaceState(history.state, '', `#${encodeURIComponent(next.id)}`);
      next.querySelector('h3').focus({preventScroll:true});
      sheetFit = watchFit(sheet, syncSheetFit, bar, tabs, sheetBody, next);
      syncSheetFit();
    };
    const select = (key, { from = null, inside = false } = {}) => {
      if (!records.has(key)) return;
      if (inside) { if (selected) trail.push(selected.dataset.rgsRecord); }
      else {
        // The same choice again releases it while nothing else is open.
        if (!tracing && focused === key) { clear(); return; }
        focused = key; trail = []; if (from) origin = from;
      }
      // While raw bytes are traced a selection opens its record; otherwise a transformation opens the overlay and an artifact lights the figure.
      if (!tracing && over && key.startsWith('relation:')) { showStep(key); return; }
      hideOver(); mark(); rove();
      if (tracing) open(key);
    };
    const clear = ({ refocus = true } = {}) => {
      if (!focused && !selected && !step) return;
      const key = step, fallback = selected ? trace : null;
      hideOver(); focused = null; tracingTo(false); rove();
      if (refocus) (shown(origin) ? origin : key ? edgeOf(key) : fallback)?.focus({ preventScroll: true });
      origin = null;
    };
    const tracingTo = on => {
      if (on && !focused) {
        focused = (root.querySelector('a.rgs-chip[data-rgs-entry]') || root.querySelector('a.rgs-chip'))?.dataset.rgsSelect || order[0]?.dataset.rgsRecord;
        if (!focused) return;
        origin = trace;
      }
      tracing = on; trace?.setAttribute('aria-pressed', String(on));
      if (on) { hideOver(); open(focused); }
      else { if (selected) closeRecord(); mark(); }
    };
    // Arrow keys follow a transformation in that direction first, then the nearest chip.
    const toward = (chip, arrow) => {
      const direction = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] }[arrow], drawing = chip.ownerSVGElement;
      const at = item => item.dataset.rgsAt.split(',').map(Number), id = item => item.dataset.rgsSelect.slice(9), here = at(chip), linked = new Set();
      for (const edge of drawing.querySelectorAll('a.rgs-edge')) {
        const sources = edge.dataset.rgsFrom.split(' ');
        if (sources.includes(id(chip))) linked.add(edge.dataset.rgsTo); if (edge.dataset.rgsTo === id(chip)) sources.forEach(source => linked.add(source));
      }
      let best = null;
      for (const other of drawing.querySelectorAll('a.rgs-chip')) {
        if (other === chip) continue;
        const point = at(other), delta = [point[0] - here[0], point[1] - here[1]];
        const along = delta[0] * direction[0] + delta[1] * direction[1], across = Math.abs(delta[0] * direction[1] - delta[1] * direction[0]);
        if (along <= 1 || across > along * 2.5) continue;
        const cost = along + 2 * across + (linked.has(id(other)) ? 0 : 1e6);
        if (!best || cost < best.cost) best = { chip: other, cost };
      }
      return best?.chip;
    };
    root.addEventListener('click', event => {
      const target = event.target instanceof Element ? event.target : null; if (!target || event.defaultPrevented) return;
      if (target.closest('.rgs-close,.rgs-over-close')) { clear(); return; }
      if (target.closest('.rgs-back')) { const key = trail.pop(); if (key) open(key); return; }
      if (trace && target.closest('[data-rgs-trace]')) { if (tracing) clear(); else tracingTo(true); return; }
      const plain = event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey;
      // Inside the overlay or a record, a link or a grouped rule opens a level; the first breadcrumb closes the overlay.
      const into = target.closest('[data-rgs-into]');
      if (into && plain && over && !into.matches('a.rgs-edge')) { event.preventDefault(); if (into.dataset.rgsInto) enter(into.dataset.rgsInto, into); else leave(true); return; }
      const rule = target.closest('a.rgs-rule');
      if (rule && plain) { event.preventDefault(); pick(rule.closest('[data-rgs-level]'), rule.dataset.rgsRule); return; }
      const item = target.closest('[data-rgs-select]');
      if (!item || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      if (item.classList.contains('rgs-sheet-tab')) {
        focused = item.dataset.rgsSelect; trail = [];
        open(focused); rove();
        return;
      }
      const inside = !!item.closest('[data-rgs-record]');
      select(item.dataset.rgsSelect, { from: inside ? null : item, inside });
    });
    root.addEventListener('dblclick', event => {
      const chip = event.target instanceof Element ? event.target.closest('a.rgs-chip[data-rgs-select]') : null;
      if (!chip || event.defaultPrevented) return;
      event.preventDefault();
      origin = chip; focused = chip.dataset.rgsSelect; trail = [];
      tracingTo(true);
    });
    root.addEventListener('focusin', event => { const chip = event.target instanceof Element ? event.target.closest('a.rgs-chip') : null; if (chip) rove(chip);
      const rule = event.target instanceof Element ? event.target.closest('a.rgs-rule') : null; if (rule) roveRules(rule.closest('[data-rgs-level]'), rule); glance(event, true); });
    root.addEventListener('focusout', event => glance(event, false));
    root.addEventListener('pointerover', event => glance(event, true));
    root.addEventListener('pointerleave', event => glance(event, false));
    // A press elsewhere on the page closes the overlay and leaves focus where the reader put it.
    document.addEventListener('pointerdown', event => { const target = event.target instanceof Element ? event.target : null;
      if (step && target && target !== document.documentElement && !is(over, ':modal') && !over.contains(target) && !target.closest('[data-rgs-select],[data-rgs-into],[data-rgs-trace],.rg-full-control')) clear({ refocus: false }); });
    // A modal sheet reports Escape as cancel: back one level, like the key elsewhere. Should the browser close it anyway, the selection goes with it.
    over?.addEventListener('cancel', event => { event.preventDefault(); leave(); });
    over?.addEventListener('close', () => { if (step && !over.open && !is(over, ':popover-open')) clear(); });
    addEventListener('beforeprint', () => clear({refocus:false}));
    reader.addEventListener('rg-full-escape', event => {
      if ((sheet.open || step || focused) && !reader.querySelector('.rgx-dialog[open]')) event.preventDefault();
    });
    // A modal sheet reports Escape as cancel; otherwise the page listens.
    sheet.addEventListener('cancel', event => { event.preventDefault(); clear(); });
    document.addEventListener('keydown', event => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented) return;
      const owner = event.target.closest?.('[data-regen-showcase]');
      if (owner && owner !== root) return;
      if (event.key === 'Tab' && !event.shiftKey && origin?.closest('.rgs-results')) {
        const active = sheet.open ? sheet : over?.open ? over : null;
        if (active && [...active.querySelectorAll('a,button,summary')].filter(el=>shown(el) && el.tabIndex>=0).at(-1)===event.target) clear();
      }
      // Escape goes back one level before it releases a selection.
      // Handling the key here also keeps a modal sheet from closing itself; its cancel event covers other close requests.
      if (event.key === 'Escape' && sheet.open) { event.preventDefault(); clear(); return; }
      if (event.key === 'Escape' && step) { event.preventDefault(); leave(); return; }
      const rule = event.target instanceof Element && root.contains(event.target) ? event.target.closest('a.rgs-rule') : null;
      if (rule && event.key.startsWith('Arrow') && !event.shiftKey) { event.preventDefault();
        const all = rules(rule.closest('[data-rgs-level]')); all[all.indexOf(rule) + (event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : -1)]?.focus({ preventScroll: true }); return; }
      if (event.key === 'Escape' && focused) { event.preventDefault(); clear(); }
    });
    flow?.addEventListener('keydown', event => {
      const chip=event.target.closest('a.rgs-chip');
      if (chip && event.key === 'Enter' && event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        origin = chip; focused = chip.dataset.rgsSelect; trail = [];
        tracingTo(true);
        return;
      }
      if (!chip || !event.key.startsWith('Arrow') || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return;
      event.preventDefault();
      const next = toward(chip, event.key); if (!next) return;
      next.focus({ preventScroll: true }); if (focused) select(next.dataset.rgsSelect, { from: next });
    });
    addEventListener('resize', () => { if (opened.length) roveRules(opened.at(-1)); });
    // A link to a record asks for its bytes: bring the showcase into view, then trace.
    const route = () => {
      let id; try { id = decodeURIComponent(location.hash.slice(1)); } catch { return; }
      // A link to a level opens it in the overlay; a link to a record asks for its bytes.
      if (over && levels.has(id)) { if (step && opened.at(-1)?.id === id) return; viewport.scrollIntoView({ block: 'nearest', behavior: 'instant' }); enter(id); return; }
      if (!id) { if (step || selected || focused) clear({ refocus: false }); return; }
      const record = order.find(item => item.id === id); if (!record) return;
      viewport.scrollIntoView({ block: 'nearest', behavior: 'instant' });
      origin = null; focused = record.dataset.rgsRecord; trail = []; tracingTo(true);
    };
    root.classList.add('rgs-scripted'); store.hidden = true; if (trace) trace.hidden = false;
    for (const item of root.querySelectorAll('[data-rgs-traced]')) item.hidden = true;
    tracingTo(false); rove(); route(); addEventListener('hashchange', route);
  }
})();
