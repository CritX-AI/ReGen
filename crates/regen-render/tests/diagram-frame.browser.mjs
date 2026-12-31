// SPDX-License-Identifier: Apache-2.0
// The diagram frame's controls: names, glyphs, fixed slots, focus and announcements.
// Runs in Chromium through Playwright and in Firefox through geckodriver: the page is
// driven by script, keys and the pointer only.
import assert from 'node:assert/strict';

const GLYPHS = ['arrow--left','table-of-contents','list--checked','flow--data','information','maximize','minimize',
  'zoom--out','zoom--in','fit-to-screen','reset','document','close','arrow--right'];

// In the page: every mounted book, audited through the states a reader passes.
async function audit({glyphs, width, theme, only}) {
  if (theme) document.documentElement.dataset.rgdAppearance = theme;
  const problems = [], said = [];
  const frames = () => requestAnimationFrame && new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const fail = (book, message) => problems.push(`${book.id}: ${message}`);
  const visible = e => !!e && e.checkVisibility({visibilityProperty:true});
  const label = e => e.getAttribute('aria-label') || e.textContent.trim();
  const press = e => e.click ? e.click() : e.dispatchEvent(new MouseEvent('click', {bubbles:true, cancelable:true, view:window, detail:1}));
  const rgb = value => { const c = document.createElement('canvas').getContext('2d'); c.fillStyle = value; c.fillRect(0,0,1,1); return [...c.getImageData(0,0,1,1).data].slice(0,3); };
  const luminance = ([r,g,b]) => [r,g,b].map(v => { v/=255; return v <= .03928 ? v/12.92 : ((v+.055)/1.055)**2.4; }).reduce((s,v,i) => s + v*[.2126,.7152,.0722][i], 0);
  const contrast = (a, b) => { const [x,y] = [luminance(rgb(a)), luminance(rgb(b))].sort((m,n) => n-m); return (x+.05)/(y+.05); };
  // One book per call, so that no single evaluation outlives a driver's script timeout.
  for (const book of [...document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')].filter((_, i) => only === undefined || i === only)) {
    book.scrollIntoView({block:'center'}); await frames();
    const outer = book.querySelector(':scope>.rgd-frame'), status = book.querySelector('.rgd-status');
    const view = () => book.querySelector('.rgd-view:not([hidden])') || book.querySelector('.rgd-view');
    const space = () => view().querySelector('.rgv-workspace'), container = () => outer || space();
    const top = outer?.querySelector(':scope>.rgd-location');
    const bottom = () => [...space().querySelectorAll(':scope>.rgv-tools button,:scope>.rgv-tools .rgv-minimap,:scope>.rg-full-control,:scope>.rgd-more>summary')];
    const topControls = () => top ? [...top.querySelectorAll(':scope>button,:scope>.rgd-view-picker>summary,:scope>.rgd-title,:scope>.rgd-case-modes>button')] : [];
    const controls = () => [...topControls(), ...(outer?.dataset.caseMode === 'outline' ? [] : bottom())];
    // What the figure is comes from its native data (its views and kinds), never from the controls the frame drew.
    const many = book.querySelectorAll('.rgd-view').length > 1, assurance = !!book.querySelector('.rgd-case-outline,[data-case-node]');
    // A Key is expected exactly when the book draws a special line style in a fitted view, or is a case.
    const styled = [...book.querySelectorAll('svg.rgd-svg[data-rgd-fitted] path.rgd-connector')].some(path => {
      const edge = [...book.querySelectorAll('[data-detail-edge] pre code')].map(code => JSON.parse(code.textContent)).find(e => e.id === path.dataset.edge);
      return path.hasAttribute('stroke-dasharray') || ['in_context_of', 'challenges', 'read', 'reference', 'trigger'].includes(edge?.relation)
        || (path.closest('svg').dataset.diagram === 'data_flow' && path.classList.contains('rgd-link'));
    });
    const expectKey = assurance || styled || !!book.querySelector('svg[data-diagram="bubble_graph"] path.rgd-connector');
    if ((many || assurance) !== !!top) fail(book, top ? 'a top bar on a figure with one view' : 'no top bar on a figure with several views');
    if (!top && expectKey !== !!space().querySelector('.rgd-about')) fail(book, `Key ${expectKey ? 'missing' : 'unexpected'} in the bottom bar`);
    if (assurance && outer.dataset.caseMode === 'outline') { outer.querySelector('[data-case-control="Diagram"]').click(); await frames(); }
    // Presence, names and order.
    if (top) {
      const names = topControls().map(label);
      const expected = [many ? /^(Up to .+)?$/ : null, /./, assurance ? /^Outline$/ : null, assurance ? /^Diagram$/ : null,
        expectKey ? /^(Case key|Key)$/ : null, /^(Enter|Exit) full screen$/].filter(Boolean);
      if (names.length !== expected.length || !expected.every((pattern, i) => pattern.test(names[i]))) fail(book, `top bar order ${JSON.stringify(names)}`);
      if (many && !top.querySelector(':scope>.rgd-up')) fail(book, 'no slot for the arrow to the parent view');
      for (const child of top.children) if (child.matches('a,input,select') || child.matches('[tabindex]:not([tabindex="-1"]):not(button)')) fail(book, `extra focusable ${child.outerHTML.slice(0,60)}`);
    }
    const lower = bottom().map(label);
    const lowerExpected = ['Zoom out','Zoom in','Fit the whole drawing','Back to the opening view','Minimap',
      ...(top ? [] : [...(expectKey ? ['Key'] : []), 'Enter full screen']), 'Text and settings'];
    if (JSON.stringify(lower) !== JSON.stringify(lowerExpected)) fail(book, `bottom bar ${JSON.stringify(lower)}, expected ${JSON.stringify(lowerExpected)}`);
    // Icons only, from the vendored set; no link color in a bar.
    const link = getComputedStyle(book).getPropertyValue('--rgd-link').trim();
    for (const control of controls()) {
      if (control.matches('.rgv-minimap,.rgd-view-picker>summary,.rgd-title')) continue;
      if (control.textContent.trim()) fail(book, `text in ${label(control)}`);
      const mark = control.querySelector(':scope>svg[data-carbon]');
      if (!mark || !glyphs.includes(mark.dataset.carbon)) fail(book, `no Carbon glyph in ${label(control)}`);
    }
    const linkColor = link && `rgb(${rgb(link).join(', ')})`;
    for (const element of [...(top?.querySelectorAll('*') || []), ...space().querySelector(':scope>.rgv-tools').querySelectorAll('*'), ...bottom()])
      if (visible(element) && getComputedStyle(element).color === linkColor) fail(book, `link color in a bar: ${label(element)}`);
    // Names of the drawing's links.
    for (const anchor of view().querySelectorAll('svg.rgd-svg a')) {
      const name = anchor.getAttribute('aria-label') || '';
      if (!name || name.startsWith('Relationship ')) fail(book, `link named ${JSON.stringify(name)}`);
      if (anchor.dataset.rgdSelectKind === 'edge' && !name.startsWith('Arrow from ')) fail(book, `arrow named ${JSON.stringify(name)}`);
    }
    const childNodes = [...view().querySelectorAll('[data-detail-node]')].filter(detail => detail.querySelector('[data-rgd-child]'));
    for (const detail of childNodes) {
      const target = document.getElementById(detail.querySelector('[data-rgd-child]').getAttribute('href').slice(1));
      const heading = target.querySelector(`#${CSS.escape(target.getAttribute('aria-labelledby'))}`).textContent;
      for (const anchor of view().querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`))
        if (!anchor.getAttribute('aria-label').endsWith(`, opens ${heading}`)) fail(book, `node ${detail.dataset.detailNode} does not say where it opens`);
    }
    // Walk the states and keep every control in its box.
    const slotName = c => c.matches('.rgd-view-picker>summary,.rgd-title') ? 'title' : c.matches('.rgd-up') ? 'up' : (c.getAttribute('aria-label') || '').replace(/^Exit full screen$/, 'Enter full screen');
    // Every control that holds a slot, shown or idle (an idle Up or minimap keeps its box).
    const boxes = () => new Map(controls().filter(c => c.getClientRects().length).map(c => { const r = c.getBoundingClientRect(), f = container().getBoundingClientRect(); return [slotName(c), [r.left - f.left, r.top - f.top, r.width, r.height]]; }));
    const slot = () => book.closest('.rgd-slot').getBoundingClientRect().height;
    const titleLeft = () => top?.querySelector('.rgd-view-picker>summary,.rgd-title')?.getBoundingClientRect().left;
    // The slots the figure must have in every state, from its data: a missing one fails even at rest.
    const expected = () => [...(top ? [...(many ? ['up'] : []), 'title', ...(assurance ? ['Outline', 'Diagram'] : []), ...(expectKey ? [assurance ? 'Case key' : 'Key'] : []), 'Enter full screen'] : []),
      'Zoom out', 'Zoom in', 'Fit the whole drawing', 'Back to the opening view', ...(space().clientWidth < 328 ? [] : ['Minimap']),
      ...(top ? [] : [...(expectKey ? ['Key'] : []), 'Enter full screen']), 'Text and settings'];
    const rest = boxes(), restSlot = slot(), restTitle = titleLeft();
    for (const name of expected()) if (!rest.has(name)) fail(book, `no slot for ${name}`);
    // An idle map keeps its measured slot.
    { const map = space().querySelector(':scope>.rgv-tools .rgv-minimap'), r = map?.getBoundingClientRect();
      if (space().clientWidth >= 328 && (!r || r.width < 32 || r.height < 24)) fail(book, `minimap slot is ${r ? `${r.width}x${r.height}` : 'absent'}`); }
    const steady = async step => {
      await frames(); const now = boxes();
      // The title keeps its left edge and takes the width of the view name.
      for (const [name, box] of now) { const before = rest.get(name); if (before && name !== 'title' && before.some((v, i) => Math.abs(v - box[i]) > .5)) fail(book, `${step} moved ${name}: ${before} to ${box}`); }
      // Every slot the figure must have is still there: a control lost on the way fails.
      for (const name of expected()) if (!now.has(name)) fail(book, `${step} lost ${name}`);
      if (Math.abs(slot() - restSlot) > .5) fail(book, `${step} changed the slot height`);
      if (restTitle !== undefined && Math.abs(titleLeft() - restTitle) > .5) fail(book, `${step} moved the title`);
      if (book.dataset.rgdMotion && matchMedia('(prefers-reduced-motion: reduce)').matches && book.dataset.rgdMotion !== 'static') fail(book, `${step} moved under reduced motion`);
      if (matchMedia('(prefers-reduced-motion: reduce)').matches && document.getAnimations().some(a => a.playState === 'running' && book.contains(a.effect?.target))) fail(book, `${step} left an animation running`);
    };
    const record = () => { const text = status.textContent; said.push(text); return text; };
    // Every message of the live region during an action, read from the mutation records themselves,
    // so a message overwritten in the same task is still seen.
    const listen = async (act, wait = 0) => {
      const heard = [], take = records => { for (const m of records) { if (m.type === 'characterData') heard.push(m.target.data); else for (const n of m.addedNodes) if (n.textContent) heard.push(n.textContent); } };
      const watch = new MutationObserver(take); watch.observe(status, {childList: true, characterData: true, subtree: true});
      await act(); if (wait) await new Promise(r => setTimeout(r, wait)); await frames(); take(watch.takeRecords()); watch.disconnect(); return heard;
    };
    const once = (heard, pattern, what) => { if (heard.length !== 1 || !pattern.test(heard[0])) fail(book, `${what} said ${JSON.stringify(heard)}`); };
    if (many) {
      const picker = book.querySelector('.rgd-view-picker');
      picker.querySelector('summary').click(); await frames();
      const menu = picker.querySelector('.rgd-view-menu');
      if ([...menu.querySelectorAll('.rgd-menu-section')].some(section => visible(section) && section.querySelector('.rgd-breadcrumbs')) || menu.querySelector('p')) fail(book, 'menu at the first view shows a path or a paragraph');
      if (document.activeElement !== menu.querySelector('.rgd-index [aria-current="location"]')) fail(book, 'menu did not focus the current view');
      await steady('views menu');
      // A press outside closes the menu and leaves focus where the press put it, not on the title.
      document.body.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true})); document.body.dispatchEvent(new PointerEvent('pointerup', {bubbles: true}));
      await new Promise(r => setTimeout(r, 30)); await frames();
      if (picker.open || document.activeElement === picker.querySelector('summary')) fail(book, 'an outside press left the menu open or took focus to the title');
    }
    const detail = childNodes[0] || view().querySelector('[data-detail-node]');
    const anchorOf = (v, id) => [...v.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].find(visible);
    const enter = anchorOf(view(), detail.dataset.detailNode);
    const leaf = view().querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
    if (leaf) {
      const anchor = anchorOf(view(), leaf.dataset.detailNode);
      anchor.focus(); once(await listen(async () => press(anchor)), / selected\. Leads to \d+, comes from \d+\./, 'selection');
      record(); await steady('selection');
      if (view().querySelector('.rgd-focus-cue [data-rgd-direction]')) fail(book, 'direction lists over the drawing');
    }
    space().querySelector(':scope>.rgd-more>summary').click(); await frames(); await steady('text and settings');
    if (!document.activeElement?.matches('.rgd-more-body>.rgd-panel-heading')) fail(book, 'Text and settings did not focus its first heading');
    space().querySelector(':scope>.rgd-more>summary').click(); await frames();
    const keyButton = top?.querySelector('.rgd-key') || space().querySelector('.rgd-about');
    if (keyButton && visible(keyButton)) { keyButton.click(); await frames(); await steady('key'); keyButton.click(); await frames(); }
    // Inert camera controls stay focusable and do nothing.
    for (const control of bottom().filter(c => c.getAttribute('aria-disabled') === 'true')) {
      const camera = view().querySelector('.rgv-viewport').regenViewport, before = JSON.stringify(camera.snapshot());
      if (control.tabIndex !== 0 || control.disabled) fail(book, `${label(control)} is not focusable while inert`);
      control.click(); await frames();
      if (JSON.stringify(camera.snapshot()) !== before) fail(book, `${label(control)} acted while inert`);
    }
    if (childNodes[0]) {
      // The fitted child resets the camera. One outward gesture reverses traversal.
      const parent = view(), bubble = enter.querySelector('circle[data-role="bounds"]');
      const destination = document.getElementById(childNodes[0].querySelector('[data-rgd-child]').hash.slice(1));
      if (bubble && enter.closest('svg').dataset.diagram === 'bubble_graph' && destination.querySelector('svg[data-diagram="bubble_graph"]')) {
        const wheel = (element, deltaY) => {
          const r = element.getBoundingClientRect();
          element.dispatchEvent(new WheelEvent('wheel', {bubbles:true, cancelable:true, deltaY, clientX:r.left+r.width/2, clientY:r.top+r.height/2}));
        };
        wheel(bubble,-500); await frames();
        if (view() !== destination || view().querySelector('.rgv-viewport').regenViewport.snapshot().zoom !== 1) fail(book, 'wheel did not enter the fitted child');
        wheel(view().querySelector('.rgv-viewport'),200); await frames();
        if (view() !== parent) fail(book, 'wheel did not return to the parent');
      }
      once(await listen(async () => press(enter)), /\. Level 2 of the path, \d+ box(es)?\.$/, 'into'); record(); await steady('detail view');
      if (document.activeElement !== book.querySelector('.rgd-view-picker>summary')) fail(book, 'into did not focus the title');
      const up = top.querySelector('.rgd-up');
      if (!visible(up) || up.tabIndex !== 0 || !label(up).startsWith('Up to ')) fail(book, 'Up to the parent view is not available at depth one');
      const deeper = [...view().querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
      if (deeper) {
        const second = anchorOf(view(), deeper.dataset.detailNode);
        once(await listen(async () => press(second)), /\. Level 3 of the path, \d+ box(es)?\.$/, 'into depth two'); await steady('depth two');
        const path = book.querySelectorAll('.rgd-breadcrumbs li');
        if (path.length !== 3 || book.querySelector('.rgd-breadcrumbs').closest('.rgd-menu-section').hidden) fail(book, `path at depth two has ${path.length} entries`);
        once(await listen(async () => up.click()), /\. Back at level 2\.$/, 'up'); record();
      }
      once(await listen(async () => up.click()), /\. Back at level 1\.$/, 'up to the first view'); await steady('up');
      const back = anchorOf(view(), detail.dataset.detailNode);
      if (document.activeElement !== back || (!bubble && !back.closest('[data-selected]'))) fail(book, 'Up did not return to the box entered through');
      if (visible(up)) fail(book, 'the arrow to a parent view shows at the first view');
      const entry = anchorOf(view(), detail.dataset.detailNode); entry.focus();
      const inspect = () => entry.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', shiftKey: true, bubbles: true, cancelable: true}));
      if (bubble) {
        once(await listen(inspect), /selected\./, 'Shift+Enter inspects a parent bubble');
        if (view() !== parent || !visible(parent.querySelector('.rgd-focus-cue'))) fail(book, 'Shift+Enter left the parent or hid its details');
        parent.querySelector('[data-rgd-action="clear"]').click();
      } else {
        once(await listen(inspect), /\. Level 2 of the path, \d+ box(es)?\.$/, 'Shift+Enter into the detail view');
        once(await listen(async () => up.click()), /\. Back at level 1\.$/, 'up after Shift+Enter'); await steady('up after Shift+Enter');
      }
    }
    if (many) {
      // A jump from the views menu names the view it shows, once; and once again on the way back.
      const picker = book.querySelector('.rgd-view-picker'), here = () => book.querySelector('.rgd-view:not([hidden])');
      const first = here();
      picker.querySelector('summary').click(); await frames();
      const other = [...picker.querySelectorAll('.rgd-index a')].find(a => a.getAttribute('href') !== `#${first.id}`);
      if (other) {
        once(await listen(async () => other.click()), /^(?!.*(Level \d|Back at level)).+\.$/, 'a jump from the views menu'); await steady('jump');
        if (here() === first) fail(book, 'a jump from the views menu stayed');
        picker.querySelector('summary').click(); await frames();
        const home = [...picker.querySelectorAll('.rgd-index a')].find(a => a.getAttribute('href') === `#${first.id}`);
        if (home) { once(await listen(async () => home.click()), /^(?!.*(Level \d|Back at level)).+\.$/, 'a jump back to the first view'); await steady('jump back'); }
      }
      if (picker.open) { picker.open = false; await frames(); }
    }
    const clear = view().querySelector('[data-rgd-action="clear"]');
    if (visible(clear)) { once(await listen(async () => clear.click()), /^Selection cleared\.$/, 'clear'); record(); await steady('clear'); }
    // A focused minimap that goes idle on 0 hands focus to the canvas.
    { const map = space().querySelector('.rgv-minimap'), zoomIn = bottom().find(c => label(c) === 'Zoom in');
      zoomIn.click(); zoomIn.click(); await frames();
      if (!map.hasAttribute('data-rgv-idle')) { map.focus(); map.dispatchEvent(new KeyboardEvent('keydown', {key: '0', bubbles: true, cancelable: true})); await frames();
        if (!map.hasAttribute('data-rgv-idle') || document.activeElement !== view().querySelector('.rgv-viewport')) fail(book, 'the idle minimap kept focus'); }
      // Panning by keys says nothing; Back to the opening view says so once.
      { const canvas = view().querySelector('.rgv-viewport');
        const heard = await listen(async () => { for (const key of ['ArrowRight', 'ArrowDown']) canvas.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles: true, cancelable: true})); });
        if (heard.length) fail(book, `panning was announced: ${JSON.stringify(heard)}`); }
      once(await listen(async () => bottom().find(c => label(c) === 'Back to the opening view').click()), /^Opening view\.$/, 'Back to the opening view'); }
    // An assurance case announces a change of mode once, even with a saved selection.
    if (assurance) {
      const node = anchorOf(view(), view().querySelector('[data-detail-node]').dataset.detailNode); press(node); await frames();
      once(await listen(async () => outer.querySelector('[data-case-control="Outline"]').click()), /^Outline\.$/, 'the switch to the outline');
      once(await listen(async () => outer.querySelector('[data-case-control="Diagram"]').click()), /^Diagram\.$/, 'the switch back to the diagram with a saved selection');
      view().querySelector('[data-rgd-action="clear"]')?.click(); await frames();
    }
    // Zoom says nothing.
    { const heard = await listen(async () => bottom().find(c => label(c) === 'Zoom in').click()); if (heard.length) fail(book, `zoom was announced: ${JSON.stringify(heard)}`); }
    bottom().find(c => label(c) === 'Back to the opening view').click(); await frames();
    // Focus indicators: at least 2px and 3:1 against the bar ground.
    for (const control of controls().filter(c => visible(c) && c.tabIndex >= 0 && !c.matches('.rgd-title'))) {
      control.focus({focusVisible:true}); const css = getComputedStyle(control);
      if (document.activeElement !== control) { fail(book, `${label(control)} could not take focus`); continue; }
      if ((css.outlineStyle === 'none' || parseFloat(css.outlineWidth) < 2 || contrast(css.outlineColor, getComputedStyle(control.closest('.rgd-location,.rgv-tools') || space()).backgroundColor || '#fff') < 3)) fail(book, `weak focus on ${label(control)}`);
    }
    document.activeElement?.blur();
  }
  return {problems, said};
}

// The tab order equals the visual order for the first book with a top bar.
async function tabWalk(page) {
  const start = await page.evaluate(() => {
    const book = document.querySelector('.rgd-book[data-rgd-mounted]:has(svg[data-diagram="exploded_axonometric"])');
    if (!book) return false;
    const before = document.createElement('button'); before.id = 'rgd-tab-start'; before.textContent = 'start';
    book.closest('.rgd-slot').before(before); before.focus(); window.rgdTabBook = book; return true;
  });
  if (!start) return [];
  const order = [];
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press('Tab');
    const step = await page.evaluate(() => {
      const e = document.activeElement, book = window.rgdTabBook;
      if (!book.closest('.rgd-slot').contains(e)) return null;
      return e.closest('.rgd-location') ? (e.matches('summary') ? 'title' : e.getAttribute('aria-label'))
        : e.matches('.rgv-viewport') ? 'canvas' : e.closest('svg.rgd-svg') ? 'drawing' : e.getAttribute('aria-label') || e.className;
    });
    if (step === null) break;
    order.push(step);
  }
  await page.evaluate(() => document.getElementById('rgd-tab-start')?.remove());
  return order;
}

// With the inspector open, Tab reaches Close and the separator after the drawing and before the bottom
// bar, and Shift+Tab walks the same controls back in reverse.
async function tabWithInspector(page) {
  const ready = await page.evaluate(async () => {
    const book = document.querySelector('.rgd-book[data-rgd-mounted]:has(svg[data-diagram="exploded_axonometric"])');
    if (!book) return false;
    const view = book.querySelector('.rgd-view:not([hidden])'), detail = view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
    if (!detail) return false;
    const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
    anchor.dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true, view: window, detail: 1}));
    anchor.focus(); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    view.querySelector('.rgv-show-details:not([hidden])')?.click();
    anchor.focus({preventScroll:true}); window.rgdTabBook = book; return true;
  });
  if (!ready) return null;
  const name = () => page.evaluate(() => { const e = document.activeElement; return window.rgdTabBook.contains(e) ? (e.getAttribute('aria-label') || e.textContent.trim().slice(0, 40) || e.className) : null; });
  const forward = [];
  for (let i = 0; i < 12; i++) { await page.keyboard.press('Tab'); const n = await name(); if (n === null) break; forward.push(n); if (n === 'Text and settings') break; }
  const back = [];
  for (let i = 0; i < forward.length - 1; i++) { await page.keyboard.press('Shift+Tab'); back.push(await name()); }
  return {forward, back};
}

// Tooltips. Every icon control names itself beside its control when the pointer rests on it: below a
// top-bar control, above a bottom-bar control, beside or above Close details, inside the frame and never
// over the open inspector. A press outside the frame cancels a shown tooltip, and a used control's
// tooltip leaves the canvas. With `all` (the full matrix) every control of the first figure of each kind
// is hovered; otherwise a sample: the first and last control of each bar, the minimap and Close details.
async function tooltipSweep(page, {all = false} = {}) {
  const plan = await page.evaluate(async ({all}) => {
    // The kind of a figure, from its native data: several views or an assurance case read in a frame with a
    // top bar; a figure with one view has a Key in its bottom bar when it draws a special line.
    const kindOf = book => book.querySelector('.rgd-case-outline,[data-case-node]') ? 'assurance' : book.querySelectorAll('.rgd-view').length > 1 ? 'top bar'
      : book.querySelector('.rgd-view .rgd-about') ? 'one view with key' : 'one view';
    const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const plain = document.createElement('div'); plain.id = 'tip-outside'; plain.textContent = 'Outside';
    Object.assign(plain.style, {position: 'fixed', top: '0', left: '0', width: '60px', height: '24px', zIndex: 2147483647, background: '#fff', color: '#000'});
    document.body.append(plain);
    const seen = new Set(), out = [];
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      const kind = kindOf(book); if (seen.has(kind)) continue; seen.add(kind);
      book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      // Where the figure has a detail view, go into it first, so that Up to the parent view is shown.
      const into = [...book.querySelectorAll('.rgd-view:not([hidden]) [data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
      if (into && book.querySelector('.rgd-up')) {
        const way = [...book.querySelectorAll(`.rgd-view:not([hidden]) svg.rgd-svg a.rgd-node[data-node="${CSS.escape(into.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
        way?.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', shiftKey: false, bubbles: true, cancelable: true})); await next();
      }
      const view = book.querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
      // A selection shows Close details; two zoom steps show the minimap.
      const detail = view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
      const anchor = detail && [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
      anchor?.dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true, view: window, detail: 1}));
      space.querySelector('.rgv-show-details:not([hidden])')?.click();
      for (let i = 0; i < 2; i++) space.querySelector('[aria-label="Zoom in"]').click();
      await next();
      const frame = book.querySelector('.rgd-frame') || space;
      const top = [...frame.querySelectorAll(':scope>.rgd-location>button,:scope>.rgd-location summary,:scope>.rgd-location>.rgd-case-modes>button')];
      const lower = [...space.querySelectorAll(':scope>.rgv-tools button,:scope>.rgv-tools .rgv-minimap,:scope>.rg-full-control,:scope>.rgd-more>summary')];
      const close = [...view.querySelectorAll('.rgd-focus-actions>button')];
      const shown = c => c.checkVisibility({visibilityProperty: true});
      const pick = list => all ? list : [list[0], list.at(-1)];
      const map = lower.filter(c => c.matches('.rgv-minimap'));
      const targets = [...new Set([...pick(top.filter(shown)), ...pick(lower.filter(shown)), ...(all ? [] : map), ...close].filter(c => c && shown(c)))];
      targets.forEach((c, i) => { c.dataset.tipProbe = `${kind}-${i}`; });
      out.push({kind, book: book.id, descended: !!(into && book.querySelector('.rgd-up')), targets: targets.map(c => ({probe: c.dataset.tipProbe, bar: top.includes(c) ? 'top' : close.includes(c) ? 'close' : 'bottom',
        name: c.matches('.rgd-view-picker>summary') ? book.querySelector('.rgd-title-text').textContent : c.getAttribute('aria-label')}))});
    }
    return out;
  }, {all});
  const problems = [];
  const hover = async probe => {
    // Centred, so that a page's own sticky header never covers the control the pointer is to rest on.
    const point = await page.evaluate(async probe => {
      const c = document.querySelector(`[data-tip-probe="${probe}"]`);
      c.scrollIntoView({block:'center'}); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      if (c.matches('.rgv-close') && !c.checkVisibility()) c.closest('.rgv-workspace').querySelector('.rgv-show-details:not([hidden])')?.click();
      const r = c.getBoundingClientRect(); return {x:r.left+r.width/2,y:r.top+r.height/2};
    }, probe);
    await page.mouse.move(1, 60); await page.mouse.move(point.x, point.y); await page.evaluate(() => new Promise(r => setTimeout(r, 650)));
    return point;
  };
  const tip = probe => page.evaluate(probe => {
    const c = document.querySelector(`[data-tip-probe="${probe}"]`), book = c.closest('.rgd-book'), container = book.querySelector('.rgd-frame') || c.closest('.rgv-workspace');
    const shown = [...book.querySelectorAll('[role="tooltip"]')].filter(t => t.checkVisibility());
    if (shown.length !== 1) return {count: shown.length};
    const t = shown[0].getBoundingClientRect(), r = c.getBoundingClientRect(), f = container.getBoundingClientRect();
    const dock = c.closest('.rgd-view')?.querySelector('.rgv-context-row')?.getBoundingClientRect();
    return {count: 1, text: shown[0].textContent, inside: t.left >= f.left - .5 && t.right <= f.right + .5 && t.top >= f.top - .5 && t.bottom <= f.bottom + .5,
      below: t.top >= r.bottom - .5, above: t.bottom <= r.top + .5, beside: t.right <= r.left + .5 || t.left >= r.right - .5,
      overDock: !!dock?.width && t.left < dock.right && t.right > dock.left && t.top < dock.bottom && t.bottom > dock.top};
  }, probe);
  for (const {kind, targets} of plan) {
    if (!targets.length) { problems.push(`${kind}: no control to show a tooltip for`); continue; }
    for (const {probe, bar, name} of targets) {
      await hover(probe); const t = await tip(probe), say = what => problems.push(`${kind} ${name}: ${what}`);
      if (t.count !== 1 || t.text !== name) { say(t.count ? `tooltip reads ${JSON.stringify(t.text)}` : 'no tooltip'); continue; }
      if (!t.inside) say('tooltip outside the frame');
      if (bar === 'top' && !t.below) say('tooltip not below its control');
      if (bar === 'bottom' && !t.above) say('tooltip not above its control');
      if (bar === 'close' && !(t.above || t.beside)) say('tooltip neither above nor beside Close details');
      if (bar !== 'close' && t.overDock) say('tooltip over the open inspector');
    }
    // A press outside the frame cancels a shown tooltip.
    const first = targets[0]; await hover(first.probe);
    await page.mouse.move(20, 10); await page.mouse.down(); await page.mouse.up(); await page.evaluate(() => new Promise(r => requestAnimationFrame(r)));
    if ((await tip(first.probe)).count) problems.push(`${kind} ${first.name}: a press outside the frame left its tooltip`);
    // A used control's tooltip leaves the canvas.
    const used = targets.find(t => /^Zoom (in|out)$/.test(t.name)) || targets.find(t => t.bar === 'bottom');
    if (used) {
      const point = await hover(used.probe); await page.mouse.down(); await page.mouse.up();
      const clear = await page.evaluate(() => [...document.querySelectorAll('[role="tooltip"]')].every(tip => {
        if (!tip.checkVisibility()) return true;
        const t = tip.getBoundingClientRect();
        return [...document.querySelectorAll('.rgv-pane')].every(p => { const r = p.getBoundingClientRect(); return t.right <= r.left || t.left >= r.right || t.bottom <= r.top || t.top >= r.bottom; });
      }));
      if (!clear) problems.push(`${kind} ${used.name}: a used control left its tooltip over the canvas`);
    }
  }
  // Every kind that has a detail view showed Up to its parent and named it.
  for (const {kind, targets, descended} of plan) if (descended && !targets.some(t => t.name?.startsWith('Up to '))) problems.push(`${kind}: Up to the parent view was not hovered`);
  // Leave every figure as it was.
  await page.evaluate(() => {
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]')) for (let i = 0; i < 4; i++) { const up = book.querySelector('.rgd-up:not([data-rgd-idle])'); if (!up) break; up.click(); }
    for (const view of document.querySelectorAll('.rgd-book[data-rgd-mounted] .rgd-view:not([hidden])')) { view.querySelector('[data-rgd-action="clear"]')?.click(); view.querySelector('[aria-label="Back to the opening view"]')?.click(); }
    document.getElementById('tip-outside')?.remove();
  });
  return {kinds: plan.map(p => p.kind), checked: plan.reduce((n, p) => n + p.targets.length, 0), problems};
}

export async function diagramFrames(page, url, {width, theme, allTooltips = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const order = await tabWalk(page);
  const problems = [], said = [];
  const count = await page.evaluate(() => document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])').length);
  for (let only = 0; only < count; only++) { const one = await page.evaluate(audit, {glyphs: GLYPHS, width, theme, only}); problems.push(...one.problems); said.push(...one.said); }
  const tooltip = await tooltipSweep(page, {all: allTooltips});
  const walk = await tabWithInspector(page);
  if (walk) {
    const at = n => walk.forward.findIndex(x => x === n || x.startsWith(n));
    assert.ok(at('Close details') >= 0 && at('Resize details') > at('Close details') && at('Zoom out') > at('Resize details'), `inspector tab order ${walk.forward}`);
    assert.deepEqual(walk.back, walk.forward.slice(0, -1).reverse(), 'Shift+Tab does not retrace Tab');
  }
  assert.deepEqual(problems, [], `${url} at ${width}px`);
  assert.deepEqual(tooltip.problems, [], `${url}: tooltips`);
  assert.ok(tooltip.checked > 0, `${url}: no tooltip checked`);
  if (order.length) {
    const want = ['title', 'canvas', 'drawing'];
    assert.ok(want.every(item => order.includes(item)) && order.indexOf('title') < order.indexOf('canvas') && order.indexOf('canvas') < order.indexOf('drawing'), `tab order ${order}`);
    const lower = ['Zoom out','Zoom in','Fit the whole drawing','Back to the opening view'];
    const at = lower.map(name => order.indexOf(name));
    assert.ok(at.every((v, i) => v > order.indexOf('drawing') && (!i || v > at[i-1])) && order.indexOf('Text and settings') > at.at(-1), `bottom bar tab order ${order}`);
    assert.ok(order.indexOf(order.find(item => /full screen$/.test(item))) < order.indexOf('canvas'), `full screen follows the top bar ${order}`);
  }
  return said;
}

// At phone width an assurance case's title keeps at least twelve characters at its deepest
// view (depth two where a case has one).
export async function caseTitleAtDepth(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-case-frame'));
  return page.evaluate(async () => {
    const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const press = e => e.dispatchEvent(new MouseEvent('click', {bubbles:true, cancelable:true, view:window, detail:1}));
    const results = [];
    for (const frame of document.querySelectorAll('.rgd-case-frame')) {
      frame.scrollIntoView(); frame.querySelector('[data-case-control="Diagram"]').click(); await next();
      let depth = 0;
      for (; depth < 2; depth++) {
        const view = frame.querySelector('.rgd-view:not([hidden])');
        const detail = [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
        if (!detail) break;
        press([...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility())); await next();
      }
      const text = frame.querySelector('.rgd-title-text'), box = text.getBoundingClientRect(), range = document.createRange();
      let shown = 0;
      for (let i = 1; i <= text.textContent.length; i++) { range.setStart(text.firstChild, 0); range.setEnd(text.firstChild, i); if (range.getBoundingClientRect().right <= box.right - (text.scrollWidth > text.clientWidth ? 12 : 0) + .5) shown = i; }
      results.push({depth, shown, length: text.textContent.length});
    }
    return results;
  });
}

// All directed neighbours stay reachable from Text and settings.
export async function neighboursInDrawer(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(async () => {
    const next = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const problems = [];
    let checked = 0;
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]')) {
      book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      const view = book.querySelector('.rgd-view:not([hidden])');
      const drawer = view.querySelector('.rgd-more');
      const edges = [...view.querySelectorAll('[data-detail-edge] pre code')].map(e => JSON.parse(e.textContent));
      for (const anchor of view.querySelectorAll('svg a.rgd-node')) {
        const node = anchor.dataset.node;
        if (!anchor.checkVisibility() || view.querySelector(`[data-detail-node="${CSS.escape(node)}"] [data-rgd-child]`)) continue;
        const incident = edges.filter(e => e.from === node || e.to === node);
        if (!incident.length) continue;
        anchor.dispatchEvent(new MouseEvent('click', {bubbles:true,cancelable:true}));
        await next();
        const cue = view.querySelector('.rgd-focus-cue');
        if (drawer.open || cue.querySelector('[data-rgd-direction]')) problems.push(`${node}: relationship list opened over the drawing`);
        if (!view.querySelector('svg [data-relation-focus]')) problems.push(`${node}: no incident edge marked`);
        drawer.querySelector('summary').click(); await next();
        for (const edge of incident) {
          const direction = edge.from === node ? 'to' : 'from';
          const neighbour = direction === 'to' ? edge.to : edge.from;
          const link = drawer.querySelector(`[data-rgd-direction="${direction}"] a[data-rgd-select-id="${CSS.escape(neighbour)}"]`);
          if (!link?.checkVisibility()) problems.push(`${node}: missing ${direction} ${neighbour}`);
        }
        drawer.querySelector('summary').click(); await next();
        checked++;
        break;
      }
    }
    return {checked, problems};
  });
}

// One open panel per figure, and closing never takes focus from where the person went. For the first
// figure of each kind (several views, an assurance case, one view with a Key, one view), inline or in full
// screen, every way a panel opens is walked: the views menu, a Key and Text and settings by a real click on
// their opener and by Enter on it; the complete source of a box by a real double press and by Shift+Enter
// on it; the digest of a cited solution in the inspector by a click and by Enter. Each transition names the
// element that must hold focus afterwards:
// - opened: the panel's landing (the current view in the menu, the Key's or the panel's first heading, the
//   box's record in the complete source, the digest's own summary);
// - Tab from the landing: the next element of the page's tab order, Shift+Tab: the one before it (a
//   scrolling box is a stop where the engine makes it one);
// - Escape: the opener (for the complete source, the box it belongs to); with the opener hidden, the
//   shown drawing's canvas;
// - a press on a plain element outside: nothing in the figure (the page);
// - a press on a focusable element outside: that element;
// - a press on the drawing: the canvas or the box pressed;
// - any other way in, by pointer or by keyboard: that panel opens, this one closes, focus at its landing;
// - focus moved outside the figure: the panel closes and focus stays there;
// - in full screen: the first Escape closes the panel (focus as for Escape, still full screen), the second
//   leaves full screen (focus on the full-screen control). A browser that keeps Escape to itself in full
//   screen (no Keyboard Lock, as in Firefox) leaves at once and the panel closes with it: that is checked
//   once, and the other full-screen transitions there run in the frame's window-filling layer, the full
//   screen of a browser without the Fullscreen API.
// A tooltip shown by the pointer is cancelled by the same outside press.
export async function panelTransitions(page, url, {full = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  await page.evaluate(async () => {
    await document.fonts.ready;
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click();
    }
    // Choose the leaf only after the diagram has replaced the outline and refitted.
    await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  });
  // In the page, once: how each panel of a book is found (a function defined by evaluation, not eval).
  const plan = await page.evaluate(() => {
    window.rgdPanel = (bookId, panel) => {
      const b = document.getElementById(bookId), view = b.querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
      const more = space.querySelector(':scope>.rgd-more'), records = more.querySelector('.rgd-source-records');
      const leafId = b.dataset.rgdLeaf, leaf = leafId && [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(leafId)}"]`)].find(a => a.checkVisibility());
      const digest = view.querySelector('.rgd-focus-cue .rgd-digest');
      return {
        'views menu': () => ({opener: b.querySelector('.rgd-view-picker>summary'), open: !!b.querySelector('.rgd-view-picker')?.open, landing: b.querySelector('.rgd-index [aria-current="location"]')}),
        'Key': () => ({opener: b.querySelector('.rgd-key'), open: !!b.querySelector('.rgd-key-panel') && !b.querySelector('.rgd-key-panel').hidden, landing: [...b.querySelectorAll('.rgd-key-panel .rgd-menu-label')].find(e => e.checkVisibility())}),
        'one-view Key': () => ({opener: space.querySelector('.rgd-about'), open: !!space.querySelector('.rgd-about-panel') && !space.querySelector('.rgd-about-panel').hidden, landing: space.querySelector('.rgd-about-panel>.rgd-panel-heading')}),
        'Text and settings': () => ({opener: more.querySelector(':scope>summary'), open: more.open && !records.open, landing: more.querySelector('.rgd-more-body>.rgd-panel-heading')}),
        'complete source': () => ({opener: leaf, open: more.open && records.open, landing: leafId && view.querySelector(`[data-detail-node="${CSS.escape(leafId)}"]>summary`), back: leaf}),
        'digest': () => ({opener: digest?.querySelector(':scope>summary'), open: !!digest?.open, landing: digest?.querySelector(':scope>summary')}),
      }[panel]();
    };
    window.rgdOpen = bookId => ['views menu', 'Key', 'one-view Key', 'Text and settings', 'complete source', 'digest'].filter(name => { try { return window.rgdPanel(bookId, name).open; } catch { return false; } });
    const kindOf = book => book.querySelector('.rgd-case-outline,[data-case-node]') ? 'assurance' : book.querySelectorAll('.rgd-view').length > 1 ? 'top bar'
      : book.querySelector('.rgd-view .rgd-about') ? 'one view with key' : 'one view';
    const plain = document.createElement('div'), button = document.createElement('button');
    plain.id = 'outside-plain'; plain.textContent = 'Outside'; button.id = 'outside-button'; button.textContent = 'Outside';
    for (const [n, left] of [[plain, 8], [button, 120]]) Object.assign(n.style, {position: 'fixed', top: '4px', left: `${left}px`, width: '100px', height: '32px', zIndex: 2147483647, background: '#fff', color: '#000'});
    document.body.append(plain, button);
    const out = [], kinds = new Set();
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      const kind = kindOf(book); if (kinds.has(kind)) continue; kinds.add(kind);
      const view = book.querySelector('.rgd-view:not([hidden])');
      // A box without a detail view opens its complete source; a cited solution's inspector has a digest.
      // (one whose box is shown inside the canvas, so that a pointer can reach it)
      const pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const reachable = id => [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].some(a => { const r = a.getBoundingClientRect(); return a.checkVisibility() && r.width && r.left >= pane.left && r.right <= pane.right && r.top >= pane.top && r.bottom <= pane.bottom; });
      const leaf = [...view.querySelectorAll('[data-detail-node]')].find(d => !d.querySelector('[data-rgd-child]') && reachable(d.dataset.detailNode))
        || [...view.querySelectorAll('[data-detail-node]')].find(d => !d.querySelector('[data-rgd-child]'));
      if (leaf) book.dataset.rgdLeaf = leaf.dataset.detailNode;
      const cited = [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector(':scope>[data-rgd-evidence]'));
      if (cited) book.dataset.rgdCited = cited.dataset.detailNode;
      const panels = [...(book.querySelector('.rgd-view-picker') ? ['views menu'] : []), ...(book.querySelector('.rgd-key:not([data-rgd-idle])') ? ['Key'] : []),
        ...(view.querySelector('.rgd-about') ? ['one-view Key'] : []), 'Text and settings', ...(cited ? ['digest'] : [])];
      out.push({book: book.id, kind, panels});
    }
    return out;
  });
  const describe = () => page.evaluate(() => { const a = document.activeElement; return a ? `${a.tagName.toLowerCase()}${a.id ? '#' + a.id : ''}.${[...a.classList].join('.')} ${(a.getAttribute('aria-label') || a.textContent || '').trim().slice(0, 30)}` : 'nothing'; });
  const where = (book, panel, target) => page.evaluate(({book, panel, target}) => {
    const b = document.getElementById(book), view = b.querySelector('.rgd-view:not([hidden])'), p = window.rgdPanel(book, panel);
    const a = document.activeElement, canvas = view.querySelector('.rgv-viewport'), pane = view.querySelector('.rgv-pane');
    const holds = {
      opener: a === (p.back || p.opener), landing: !!a && a === p.landing, canvas: a === canvas, drawing: !!a && (a === canvas || canvas.contains(a) || pane.contains(a)),
      page: !a || a === document.body || a === document.documentElement, outside: a === document.getElementById('outside-button'),
      full: !!a && a.matches('.rg-full-control') && b.contains(a), mark: !!a && a.hasAttribute('data-expect'),
    }[target];
    const full = !!(b.querySelector('[data-rg-full="native"],[data-rg-full="layer"]') || b.closest('[data-rg-full="native"],[data-rg-full="layer"]'));
    return {holds, open: window.rgdOpen(book), full, tips: [...b.querySelectorAll('[role="tooltip"]')].filter(t => t.checkVisibility()).length};
  }, {book, panel, target});
  const settle = () => page.evaluate(() => new Promise(r => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(r)), 40)));
  // Where to press: an opener (scrolled into view), an element outside, or a point of the drawing no panel covers.
  const point = (book, panel, what) => page.evaluate(({book, panel, what}) => {
    const b = document.getElementById(book), view = b.querySelector('.rgd-view:not([hidden])');
    if (what === 'canvas') {
      const n = view.querySelector('.rgv-pane'), r = n.getBoundingClientRect();
      for (const [fx, fy] of [[.9, .9], [.1, .9], [.9, .1], [.5, .5], [.1, .1]]) {
        const x = r.left + r.width * fx, y = r.top + r.height * fy, hit = document.elementFromPoint(x, y);
        if (n.contains(hit) && !hit.closest('.rgd-about-panel,.rgd-key-panel,.rgd-view-menu,.rgd-more-body,a')) return {x, y};
      }
      return null;
    }
    const n = what === 'opener' ? window.rgdPanel(book, panel).opener : document.getElementById(what);
    if (!n) return null;
    if (what === 'opener' && panel === 'complete source') {
      // Firefox can leave an SVG link outside the clipped drawing when
      // scrollIntoView moves the article. Pan the actual viewport first.
      const canvas = n.closest('.rgv-viewport'), box = n.getBoundingClientRect(), port = canvas.getBoundingClientRect();
      canvas.scrollBy({left: box.left - port.left + (box.width - port.width) / 2,
        top: box.top - port.top + (box.height - port.height) / 2, behavior:'instant'});
      canvas.scrollIntoView({block:'center', behavior:'instant'});
    } else if (what === 'opener') n.scrollIntoView({block:'nearest', behavior:'instant'});
    const r = n.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2};
  }, {book, panel, what});
  // A cited solution is selected before its digest can open.
  const prepare = async (book, panel) => {
    if (panel !== 'digest') return;
    await page.evaluate(book => {
      const b = document.getElementById(book), view = b.querySelector('.rgd-view:not([hidden])'), id = b.dataset.rgdCited;
      if (!view.querySelector('.rgd-focus-cue .rgd-digest')) {
        const a = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].find(a => a.checkVisibility()) || view.querySelector(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`);
        a.focus(); a.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
      }
      view.querySelector('.rgv-show-details:not([hidden])')?.click();
    }, book);
    await settle();
  };
  const press = async at => { await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up(); await settle(); };
  // Opening by pointer: a click on the opener, or a double press on the box for its complete source.
  const shownOpener = (book, panel) => page.evaluate(({book, panel}) => { const o = window.rgdPanel(book, panel).opener; return !!o && o.checkVisibility({visibilityProperty: true}) && !!o.getClientRects().length; }, {book, panel});
  const openByPointer = async (book, panel) => {
    await prepare(book, panel);
    if (!await shownOpener(book, panel)) return false;
    const at = await point(book, panel, 'opener'); if (!at) return false;
    // An opener an open panel covers cannot be pressed.
    if (!await page.evaluate(({book, panel, at}) => window.rgdPanel(book, panel).opener.contains(document.elementFromPoint(at.x, at.y)), {book, panel, at})) return false;
    if (panel === 'complete source') {
      // A real double press: Playwright's double click, or two presses in a row where the transport has no double click.
      if (page.mouse.dblclick) await page.mouse.dblclick(at.x, at.y);
      else { await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up(); await page.mouse.down(); await page.mouse.up(); }
    } else { await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up(); }
    await settle(); await page.evaluate(() => new Promise(r => setTimeout(r, 60))); return true;
  };
  // Opening by keyboard: focus on the opener, then Enter (Shift+Enter on a box for its complete source).
  const openByKey = async (book, panel) => {
    await prepare(book, panel);
    if (!await shownOpener(book, panel)) return false;
    await page.evaluate(({book, panel}) => window.rgdPanel(book, panel).opener.focus(), {book, panel});
    await page.keyboard.press(panel === 'complete source' ? 'Shift+Enter' : 'Enter'); await settle(); return true;
  };
  const key = async name => { await page.keyboard.press(name); await settle(); };
  // The element the page's tab order puts after (or before) the focused one, marked with data-expect. A
  // scrolling box is a stop of its own in Firefox, and in Chromium when nothing in it can take focus.
  const markTab = back => page.evaluate(back => {
    for (const e of document.querySelectorAll('[data-expect]')) e.removeAttribute('data-expect');
    const gecko = navigator.userAgent.includes('Firefox'), focusable = 'a[href],button,summary,input,select,textarea,[tabindex]';
    const shown = e => !e.closest('[inert],[hidden]') && e.checkVisibility({visibilityProperty: true}) && e.getClientRects().length;
    const scroller = e => { const css = getComputedStyle(e); return (/auto|scroll/.test(css.overflowY) && e.scrollHeight > e.clientHeight + 1) || (/auto|scroll/.test(css.overflowX) && e.scrollWidth > e.clientWidth + 1); };
    const tabbable = [...document.querySelectorAll('*')].filter(e => {
      if (!shown(e) || e.disabled) return false;
      if (e.matches(focusable)) return e.tabIndex >= 0 && !(e.matches('summary') && e.parentElement.tagName !== 'DETAILS');
      return !e.hasAttribute('tabindex') && scroller(e) && (gecko || ![...e.querySelectorAll(focusable)].some(c => c.tabIndex >= 0 && shown(c)));
    });
    const a = document.activeElement;
    const i = back ? tabbable.findLastIndex(e => a.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_PRECEDING)
      : tabbable.findIndex(e => a.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING);
    tabbable[i]?.setAttribute('data-expect', ''); return tabbable[i] ? `${tabbable[i].tagName.toLowerCase()}.${[...tabbable[i].classList].join('.')} ${(tabbable[i].getAttribute('aria-label') || tabbable[i].textContent).trim().slice(0, 30)}` : null;
  }, back);
  const enterFull = async book => {
    const at = await page.evaluate(book => { const c = document.getElementById(book).querySelector('.rg-full-control'); c.scrollIntoView({block: 'center'}); const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, book);
    await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up();
    await page.waitForFunction(id => { const b = document.getElementById(id); return !!(b.querySelector('[data-rg-full="native"],[data-rg-full="layer"]') || b.closest('[data-rg-full="native"],[data-rg-full="layer"]')); }, book);
    await settle();
  };
  const problems = [], kinds = [];
  // Full screen in a browser that keeps Escape to itself: one native check, then the window-filling layer.
  const reserved = full && await page.evaluate(() => !navigator.keyboard?.lock);
  if (reserved) {
    const {book, kind, panels} = plan[0];
    await enterFull(book);
    if (await page.evaluate(id => !!document.getElementById(id).querySelector('[data-rg-full="native"]') || !!document.getElementById(id).closest('[data-rg-full="native"]'), book)) {
      await openByPointer(book, panels[0]); await key('Escape');
      const s = await where(book, panels[0], 'full');
      if (s.full || s.open.length || !s.holds) problems.push(`${kind}, native full screen, ${panels[0]}: Escape kept to the browser: ${s.full ? 'still in full screen' : ''} ${s.open.length ? `open ${s.open}` : ''} ${s.holds ? '' : `focus on ${await describe()}`}`);
    } else await key('Escape');
    await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  }
  for (const {book, kind, panels} of plan) {
    kinds.push(kind);
    const mode = full ? reserved ? 'full screen (layer)' : 'full screen' : 'inline';
    if (full) await enterFull(book);
    const expect = async (panel, step, target, open, fullScreen = full) => {
      const s = await where(book, panel, target);
      const say = what => problems.push(`${kind}, ${mode}, ${panel}: ${step}: ${what}`);
      if (!s.holds) say(`focus is on ${await describe()}, not the ${target}`);
      if (JSON.stringify(s.open) !== JSON.stringify(open)) say(`open panels ${JSON.stringify(s.open)}, expected ${JSON.stringify(open)}`);
      if (s.full !== fullScreen) say(fullScreen ? 'left full screen' : 'still in full screen');
      return s;
    };
    // Close whatever is open, the way a person would, and settle back on a known state.
    const reset = async () => { for (let i = 0; i < 2 && (await where(book, panels[0], 'page')).open.length; i++) await key('Escape'); };
    // Back to a known state between openers: no panel open, nothing selected, the inspector closed; for the
    // digest, whose opener is in the selected solution's text, the solution stays selected.
    const known = async panel => {
      await reset();
      if (panel !== 'digest') await page.evaluate(book => { const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'); const clear = view.querySelector('[data-rgd-action="clear"]'); if (clear && clear.checkVisibility() && view.querySelector('[data-selected]')) clear.click(); }, book);
      await settle();
    };
    for (const panel of panels) {
      await known(panel);
      const others = panels.filter(other => other !== panel);
      const pointerWay = panel === 'complete source' ? 'a double press on its box' : 'a click on its opener';
      const keyWay = panel === 'complete source' ? 'Shift+Enter on its box' : 'Enter on its opener';
      // Opened by pointer (or, where the pointer cannot reach the opener, by keyboard), then Tab and Shift+Tab
      // to the named neighbours, then Escape.
      if (await openByPointer(book, panel)) await expect(panel, pointerWay, 'landing', [panel]);
      else if (await openByKey(book, panel)) { problems.push(`${kind}, ${mode}, ${panel}: the pointer cannot reach its opener from a known state`); await expect(panel, keyWay, 'landing', [panel]); }
      else { problems.push(`${kind}, ${mode}, ${panel}: no opener shown`); continue; }
      const after = await markTab(false); await key('Tab'); await expect(panel, `Tab (to ${after})`, 'mark', [panel]);
      const before = await markTab(true); await key('Shift+Tab'); await expect(panel, `Shift+Tab (to ${before})`, 'mark', [panel]);
      await reset();
      // Opened by keyboard, on its own, then Escape.
      await known(panel);
      if (!await openByKey(book, panel)) problems.push(`${kind}, ${mode}, ${panel}: no opener shown for the keyboard`);
      await expect(panel, keyWay, 'landing', [panel]);
      await key('Escape'); await expect(panel, 'Escape', panel === 'complete source' ? 'opener' : 'opener', []);
      // Presses outside: a plain element, a focusable element (inline only: full screen covers the page), the drawing.
      if (!full) {
        await openByPointer(book, panel); await press(await point(book, panel, 'outside-plain')); await expect(panel, 'a press on a plain element outside', 'page', []);
        await openByPointer(book, panel); await press(await point(book, panel, 'outside-button')); await expect(panel, 'a press on a focusable element outside', 'outside', []);
      }
      await openByPointer(book, panel); const spot = await point(book, panel, 'canvas');
      if (spot) { await press(spot); await expect(panel, 'a press on the drawing', 'drawing', []); } else await reset();
      // Every other way in, by pointer and by keyboard, closes this one.
      // (An opener the open panel hides, such as the inspector's digest under Text and settings, is not a way in.)
      for (const other of others) {
        await openByPointer(book, panel);
        if (await openByPointer(book, other)) await expect(other, `${other === 'complete source' ? 'a double press on a box' : `a click on ${other}`} while ${panel} is open`, 'landing', [other]);
        await reset();
        await openByKey(book, panel);
        if (await openByKey(book, other)) await expect(other, `${other === 'complete source' ? 'Shift+Enter on a box' : `Enter on ${other}`} while ${panel} is open`, 'landing', [other]);
        await reset();
      }
      // Escape with its opener no longer shown goes to the drawing's canvas.
      if (!['complete source', 'digest'].includes(panel)) {
        await openByPointer(book, panel);
        await page.evaluate(({book, panel}) => { window.rgdPanel(book, panel).opener.style.visibility = 'hidden'; }, {book, panel});
        await key('Escape'); await expect(panel, 'Escape with its opener hidden', 'canvas', []);
        await page.evaluate(({book, panel}) => { window.rgdPanel(book, panel).opener.style.visibility = ''; }, {book, panel});
      }
      // Focus moved out of the figure closes the panel and stays there.
      if (!full) { await openByPointer(book, panel); await page.evaluate(() => document.getElementById('outside-button').focus()); await settle(); await expect(panel, 'focus moved outside the figure', 'outside', []); }
      if (full) {
        // Escape dismisses one level at a time: its disclosure, any selection, then full screen.
        await openByKey(book, panel); await key('Escape'); await expect(panel, 'the first Escape in full screen', 'opener', [], true);
        if (await page.evaluate(id=>!!document.getElementById(id).querySelector('.rgd-view:not([hidden]) [data-detail-node][data-selected]'),book)) {
          await key('Escape');
          assert.ok(await page.evaluate(id=>{const b=document.getElementById(id);return b.querySelector('[data-rg-full]') && !b.querySelector('.rgd-view:not([hidden]) [data-detail-node][data-selected]');},book),'Escape must clear the selection without leaving full screen');
        }
        // Native full screen ends asynchronously: wait for its end before asserting where focus went.
        await key('Escape');
        await page.waitForFunction(id => { const b = document.getElementById(id); return !b.querySelector('[data-rg-full]') && !b.closest('[data-rg-full]'); }, book, {timeout: 10000}).catch(() => {});
        await expect(panel, 'the second Escape in full screen', 'full', [], false);
        await enterFull(book);
      }
    }
    if (full) { await key('Escape'); continue; }
    // A tooltip shown by the pointer is cancelled by a press outside the figure.
    const control = 'Text and settings';
    const at = await point(book, control, 'opener'); await page.mouse.move(1, 60); await page.mouse.move(at.x, at.y); await page.evaluate(() => new Promise(r => setTimeout(r, 650)));
    if (!(await where(book, control, 'page')).tips) problems.push(`${kind}, ${mode}: no tooltip on ${control}`);
    await press(await point(book, control, 'outside-plain'));
    if ((await where(book, control, 'page')).tips) problems.push(`${kind}, ${mode}: a press outside left the tooltip`);
  }
  return {kinds, problems};
}

// The case and part inspector keeps its bottom track when resized.
export async function inspectorAtSmallestDock(page, url) {
  const problems = [];
  let checked = 0;
  for (const width of [390,960]) {
    // ArrowDown at the minimum closes the inspector for this page.
    // Start the next width with its original display settings.
    await page.goto(url);
    await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
    const setup = await page.evaluate(async width => {
      const next = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]')) {
        book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
        const view = book.querySelector('.rgd-view:not([hidden])'), slot = book.closest('.rgd-slot');
        if (!view.querySelector('svg:is([data-diagram="assurance_case"],[data-diagram="exploded_axonometric"])')) continue;
        slot.style.width = width + 'px'; slot.style.maxWidth = 'none'; await next();
        const leaf = view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
        if (!leaf) continue;
        const link = [...view.querySelectorAll(`a[data-node="${CSS.escape(leaf.dataset.detailNode)}"]`)].find(a=>a.checkVisibility());
        link.dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true})); await next();
        const grip = view.querySelector('.rgv-separator');
        grip.scrollIntoView({block:'center'}); grip.focus(); await next();
        return view.id;
      }
      return null;
    }, width);
    if (!setup) continue;
    checked++;
    await page.keyboard.press('Home');
    const result = await page.evaluate(async id => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const view = document.getElementById(id), grip = view.querySelector('.rgv-separator');
      const pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const row = grip.parentElement.getBoundingClientRect(), bar = view.querySelector('.rgv-tools').getBoundingClientRect();
      const close = view.querySelector('.rgv-close'), rect = close.getBoundingClientRect();
      return grip.getAttribute('aria-orientation') === 'horizontal' && grip.getAttribute('aria-valuenow') === grip.getAttribute('aria-valuemin')
        && Math.abs(pane.bottom-row.top)<1 && Math.abs(row.bottom-bar.top)<1 && row.width >= pane.width-1
        && rect.top >= row.top && rect.bottom <= row.bottom && close.contains(document.elementFromPoint(rect.x+rect.width/2,rect.y+rect.height/2));
    }, setup);
    if (!result) problems.push(`${width}px: minimum inspector height, position or Close target`);
    await page.keyboard.press('ArrowDown');
    if (!await page.evaluate(id=>document.getElementById(id).querySelector('.rgd-focus-cue').hidden, setup)) problems.push('ArrowDown at minimum did not close the dock');
  }
  return {checked,problems};
}

// Bar hit areas at a given frame width. The width is the workspace's clientWidth (inside its border, without
// a scrollbar), the same number the frame reads for its width class; the check asks for that width and
// asserts it, inline and in full screen. Every control of the bottom bar and of the top bar is hit at its own
// centre, lies inside its bar on both axes, and no two rectangles overlap. Where a map exists both of its
// states are forced and verified (idle after Fit, shown after two zoom steps); the idle map's reserved slot
// is measured like a shown one. Below 328px a frame has no minimap at all and 36px targets; from 328px to
// 391px 40px targets; from 392px 44px. With `full`, the same in full screen for the first book of each kind.
function measureBars({width, only, full}) {
  const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const overlaps = (boxes, problems) => boxes.forEach(([a, r], i) => boxes.slice(i + 1).forEach(([b, q]) => {
    if (Math.min(r.right, q.right) - Math.max(r.left, q.left) > .5 && Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top) > .5)
      problems.push(`${a.getAttribute('aria-label') || a.textContent.trim() || 'control'} overlaps ${b.getAttribute('aria-label') || b.textContent.trim() || 'control'}`);
  }));
  const hit = (c, r) => c.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  return (async () => {
    const results = [];
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      if (only && book.id !== only) continue;
      const slot = book.closest('.rgd-slot');
      if (!full) { slot.style.width = `${width}px`; slot.style.maxWidth = 'none'; }
      book.querySelector('[data-case-control="Diagram"]')?.click();
      if (!full) book.scrollIntoView({block: 'center'});
      await next(); await next();
      const space = book.querySelector('.rgd-view:not([hidden]) .rgv-workspace');
      // Size the slot so that the frame itself is the asked width.
      if (!full) { slot.style.width = `${width + slot.getBoundingClientRect().width - space.clientWidth}px`; await next(); await next(); }
      const map = space.querySelector('.rgv-minimap'), camera = space.querySelector('.rgv-viewport').regenViewport;
      const kind = book.querySelector('.rgd-case-outline,[data-case-node]') ? 'assurance' : book.querySelectorAll('.rgd-view').length > 1 ? 'top bar' : space.querySelector('.rgd-about') ? 'one view with key' : 'one view';
      const frameWidth = space.clientWidth, mapless = frameWidth < 328, least = mapless ? 36 : frameWidth < 392 ? 40 : 44;
      for (const state of mapless ? ['no map'] : ['map idle', 'map shown']) {
        const problems = [];
        if (!mapless) {
          space.querySelector(state === 'map idle' ? '[aria-label="Fit the whole drawing"]' : '[aria-label="Back to the opening view"]').click(); await next();
          if (state === 'map shown') { for (let i = 0; i < 2; i++) space.querySelector('[aria-label="Zoom in"]').click(); await next(); }
          if (map.hasAttribute('data-rgv-idle') !== (state === 'map idle') || map.checkVisibility({visibilityProperty: true}) === (state === 'map idle')) problems.push(`could not force ${state}`);
        }
        if (full && !book.querySelector('[data-rg-full]') && !book.closest('[data-rg-full]')) problems.push('not in full screen');
        if (frameWidth !== width) problems.push(`frame is ${frameWidth}px, not ${width}px`);
        if (space.hasAttribute('data-rgv-mapless') !== mapless || space.hasAttribute('data-rgv-compact') !== frameWidth < 392) problems.push('width class');
        // Below 328px no state shows a map, and none leaves it focusable or its preference offered.
        if (mapless && (map.getClientRects().length || map.checkVisibility() || space.querySelector('[data-rgv-option="minimap"]').closest('label').checkVisibility())) problems.push('minimap or its preference present below 328px');
        const bar = space.querySelector(':scope>.rgv-tools').getBoundingClientRect();
        const controls = [...space.querySelectorAll(':scope>.rgv-tools button:not([hidden]),:scope>.rgv-tools>.rgv-minimap,:scope>.rg-full-control,:scope>.rgd-more>summary')]
          .filter(c => c.checkVisibility({visibilityProperty: true}));
        // The idle map keeps its slot: measured, inside the bar and apart from the others like a shown one.
        if (!mapless && state === 'map idle') controls.push(map);
        const boxes = controls.map(c => [c, c.getBoundingClientRect()]);
        if (!mapless) { const r = map.getBoundingClientRect(), want = frameWidth < 392 ? 40 : 64; if (Math.abs(r.width - want) > .5 || r.height < 24) problems.push(`${state}: minimap slot is ${r.width}x${r.height}, not ${want}px wide`); }
        for (const [c, r] of boxes) {
          const name = c.getAttribute('aria-label') || 'control';
          if (r.left < bar.left - .5 || r.right > bar.right + .5 || r.top < bar.top - .5 || r.bottom > bar.bottom + .5) problems.push(`${name} outside the bar`);
          if (c.checkVisibility({visibilityProperty: true}) && !hit(c, r)) problems.push(`${name} not hit at its centre`);
          if (!c.matches('.rgv-minimap') && (Math.abs(r.width - least) > .5 || Math.abs(r.height - least) > .5)) problems.push(`${name} is ${r.width}px, not ${least}px`);
        }
        overlaps(boxes, problems);
        // The top bar of a book with several views: the same, its title may shrink but not cover a control.
        const top = book.querySelector('.rgd-frame>.rgd-location');
        if (top) {
          const line = top.getBoundingClientRect();
          const tops = [...top.querySelectorAll(':scope>button,:scope>details>summary,:scope>.rgd-case-modes>button,:scope>.rg-full-control,:scope>.rgd-key')]
            .filter(c => c.checkVisibility({visibilityProperty: true})).map(c => [c, c.getBoundingClientRect()]);
          for (const [c, r] of tops) {
            const name = c.getAttribute('aria-label') || c.textContent.trim() || 'control';
            if (r.left < line.left - .5 || r.right > line.right + .5 || r.top < line.top - .5 || r.bottom > line.bottom + .5) problems.push(`top bar: ${name} outside the bar`);
            if (!hit(c, r)) problems.push(`top bar: ${name} not hit at its centre`);
          }
          overlaps(tops, problems);
        }
        results.push({book: book.id, kind, state, problems});
      }
      camera.reset(); await next();
    }
    return results;
  })();
}
export async function bottomBarHitAreas(page, url, width) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(measureBars, {width, only: null, full: false});
}
// Full screen at a viewport `width` wide: the first book of each kind enters by a real click on its
// Enter full screen control and leaves by its Exit full screen control.
export async function fullScreenBarHitAreas(page, url, width) {
  await page.setViewportSize({width, height: 700});
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const books = await page.evaluate(() => {
    const seen = new Map();
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click();
      const space = book.querySelector('.rgd-view:not([hidden]) .rgv-workspace');
      const kind = book.querySelector('.rgd-case-outline,[data-case-node]') ? 'assurance' : book.querySelectorAll('.rgd-view').length > 1 ? 'top bar' : space?.querySelector('.rgd-about') ? 'one view with key' : 'one view';
      if (space && book.querySelector('.rg-full-control') && !seen.has(kind)) seen.set(kind, book.id);
    }
    return [...seen.values()];
  });
  // Where native full screen takes the screen rather than the window (Firefox headless), the widths are
  // checked in the frame's window-filling layer, the full screen of a browser without the Fullscreen API.
  if (await page.evaluate(() => !navigator.keyboard?.lock)) await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  const results = [];
  for (const id of books) {
    const point = await page.evaluate(id => {
      const book = document.getElementById(id), control = book.querySelector('.rg-full-control');
      control.scrollIntoView({block: 'center'}); const r = control.getBoundingClientRect();
      return {x: r.left + r.width / 2, y: r.top + r.height / 2};
    }, id);
    await page.mouse.move(point.x, point.y); await page.mouse.down(); await page.mouse.up();
    await page.waitForFunction(id => { const b = document.getElementById(id); return !!(b.querySelector('[data-rg-full="native"],[data-rg-full="layer"]') || b.closest('[data-rg-full="native"],[data-rg-full="layer"]')); }, id);
    await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
    // The window is sized so that the full-screen frame's workspace is the asked width.
    const inner = () => page.evaluate(id => { const b = document.getElementById(id); b.querySelector('[data-case-control="Diagram"]')?.click(); return [innerWidth, b.querySelector('.rgd-view:not([hidden]) .rgv-workspace').clientWidth]; }, id);
    const [outer, measured] = await inner();
    if (measured !== width) { await page.setViewportSize({width: outer + width - measured, height: 700}); await page.evaluate(() => new Promise(r => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(r)), 50))); }
    results.push(...(await page.evaluate(measureBars, {width, only: id, full: true})).map(r => ({...r, full: true})));
    await page.setViewportSize({width, height: 700});
    await page.evaluate(id => document.getElementById(id).querySelector('.rg-full-control').click(), id);
    await page.waitForFunction(id => !document.getElementById(id).querySelector('[data-rg-full]') && !document.getElementById(id).closest('[data-rg-full]'), id);
  }
  return results;
}

// Each structured or spatial figure opens with the box nearest its drawing's top left inside the canvas.
export async function openingLandmarks(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(() => {
    const corner = new Set(['kanban', 'deployment', 'uml_class', 'database_schema', 'architecture_delta', 'loop', 'exploded_axonometric']), problems = [];
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      const view = book.querySelector('.rgd-view:not([hidden])'), svg = view && [...view.querySelectorAll('svg.rgd-svg')].find(e => getComputedStyle(e).display !== 'none');
      if (!svg || !corner.has(svg.dataset.diagram)) continue;
      const s = svg.getBoundingClientRect(), pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const nodes = [...svg.querySelectorAll('[data-node]')].map(n => [n, n.getBoundingClientRect()]).filter(([, r]) => r.width);
      const [nearest, r] = nodes.sort((a, b) => (a[1].left - s.left + a[1].top - s.top) - (b[1].left - s.left + b[1].top - s.top))[0] || [];
      if (!nearest) continue;
      if (!(r.left < pane.right && r.right > pane.left && r.top < pane.bottom && r.bottom > pane.top)) problems.push(`${book.id} (${svg.dataset.diagram}): ${nearest.dataset.node} starts outside the canvas`);
    }
    return problems;
  });
}

// A real double press leaves the view message last in the live region.
export async function pointerDescent(page, url, {touch = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const target = await page.evaluate(async touch => {
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click();
      const view = book.querySelector('.rgd-view:not([hidden])');
      const detail = [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
      const anchor = detail && [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
      if (!anchor) continue;
      anchor.scrollIntoView({block: 'center', inline: 'center'});
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const status = book.querySelector('.rgd-status'); window.rgdHeard = []; window.rgdTaps = [];
      for (const type of ['pointerdown','pointerup']) document.addEventListener(type, event => {
        if (event.pointerType === 'touch') window.rgdTaps.push([type,event.timeStamp]);
      }, true);
      new MutationObserver(records => { for (const m of records) { if (m.type === 'characterData') window.rgdHeard.push(m.target.data); else for (const n of m.addedNodes) if (n.textContent) window.rgdHeard.push(n.textContent); } })
        .observe(status, {childList: true, characterData: true, subtree: true});
      const r = anchor.getBoundingClientRect(), label = anchor.querySelector('.rgd-name,.rgd-label') || anchor, q = label.getBoundingClientRect();
      return {book: book.id, view: view.id, x: Math.round(q.left + q.width / 2), y: Math.round(q.top + q.height / 2), inside: r.width > 0, selected: detail.hasAttribute('data-selected')};
    }
    return null;
  },touch);
  if (!target) return {checked: 0, problems: []};
  const pause = ms => page.evaluate(ms => new Promise(r => setTimeout(r, ms)), ms);
  if (touch) {
    assert.ok(!target.selected, 'the tap starts on an unselected box');
    const session = await page.context().newCDPSession(page);
    const tap = async ({x,y}) => { await session.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{id: 0,x,y}]}); await session.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []}); };
    try { await tap(target); }
    finally { await session.detach?.(); }
  } else await press(page, target.x, target.y);
  await pause(900);
  const after = await page.evaluate(({book, view}) => ({heard: window.rgdHeard, taps: window.rgdTaps, shown: document.getElementById(book).querySelector('.rgd-view:not([hidden])').id, from: view}), target);
  const problems = [];
  if (touch && after.taps.map(t => t[0]).join() !== 'pointerdown,pointerup') problems.push('incomplete tap');
  if (after.shown === after.from) problems.push('a single press did not enter the child');
  if (after.heard.length !== 1 || !/\. Level 2 of the path, \d+ box(es)?\.$/.test(after.heard[0])) problems.push('unexpected announcement ' + JSON.stringify(after.heard));
  return {checked: 1, problems};
}

// Interrupted and multi-contact taps on the unmodified drawing.
export async function tapsThatAreNotADoubleTap(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const session = await page.context().newCDPSession(page);
  const send = (type, touchPoints) => session.send('Input.dispatchTouchEvent', {type, touchPoints});
  const pause = ms => page.evaluate(ms => new Promise(r => setTimeout(r, ms)), ms);
  // Interruptions on a leaf must not open the full source record.
  const setup = () => page.evaluate(() => {
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click();
      const view = book.querySelector('.rgd-view:not([hidden])'); view.querySelector('.rgv-pane').scrollIntoView({block: 'center'});
      const pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const boxes = [...view.querySelectorAll('svg.rgd-svg a.rgd-node')].filter(a => { const r = a.getBoundingClientRect(); return a.checkVisibility() && r.width > 12 && r.left >= pane.left && r.right <= pane.right && r.top >= pane.top && r.bottom <= pane.bottom; });
      const child = boxes.find(a => !view.querySelector(`[data-detail-node="${CSS.escape(a.dataset.node)}"] [data-rgd-child]`));
      if (!child) continue;
      const centre = a => { const r = a.getBoundingClientRect(); return {x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), edge: Math.round(r.right - 2), mid: Math.round(r.top + r.height / 2)}; };
      return {book: book.id, view: view.id, a: centre(child), aNode: child.dataset.node};
    }
    return null;
  });
  const state = s => page.evaluate(({book, view}) => { const b = document.getElementById(book), v = b.querySelector('.rgd-view:not([hidden])');
    return {shown: v.id, from: view, opened:v.querySelector('.rgd-source-records').open, selected: v.querySelector('[data-detail-node][data-selected]')?.dataset.detailNode || null}; }, s);
  const tap = async (p, id = 0) => { await send('touchStart', [{id, x: p.x, y: p.y}]); await send('touchEnd', []); };
  const cases = [
    ['a release just outside the box', false, async s => { await send('touchStart', [{id: 0, x: s.a.edge, y: s.a.mid}]); await send('touchMove', [{id: 0, x: s.a.edge + 6, y: s.a.mid}]); await send('touchEnd', []); await pause(30); await tap(await page.evaluate(({view, aNode}) => { const r = [...document.getElementById(view).querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(aNode)}"]`)].find(a => a.checkVisibility()).getBoundingClientRect(); return {x: Math.round(r.right - 12), y: Math.round(r.top + r.height / 2)}; }, s)); }, 'a'],
    ['a tap then a drag', false, async s => { await tap(s.a); await pause(60); await send('touchStart', [{id: 0, x: s.a.x, y: s.a.y}]); for (let i = 1; i <= 4; i++) await send('touchMove', [{id: 0, x: s.a.x + 8 * i, y: s.a.y}]); await send('touchEnd', []); }, null],
    // A contact is released alone by a touch end that names it.
    ['a second finger down outside the figure', true, async s => { const out = {id: 1, x: 4, y: 4};
      await send('touchStart', [out]); await send('touchStart', [out, {id: 0, x: s.a.x, y: s.a.y}]); await send('touchEnd', [{id: 0, x: s.a.x, y: s.a.y}]); await pause(60);
      await send('touchStart', [out, {id: 2, x: s.a.x, y: s.a.y}]); await send('touchEnd', [{id: 2, x: s.a.x, y: s.a.y}]); await send('touchEnd', []); }, null],
    // A non-primary contact's tap (the primary one lifted before it ended), then a primary tap on the same box.
    ['a non-primary contact', true, async s => { const out = {id: 1, x: 4, y: 4};
      await send('touchStart', [out]); await send('touchStart', [out, {id: 0, x: s.a.x, y: s.a.y}]); await send('touchEnd', [out]); await send('touchEnd', [{id: 0, x: s.a.x, y: s.a.y}]); await pause(60);
      await tap(s.a, 2); }, 'a'],
  ];
  const problems = [], results = [];
  for (const [name, , act, expected] of cases) {
    await page.goto(url); await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
    const s = await setup(); if (!s) { problems.push(`${name}: no figure with two boxes in view`); continue; }
    await act(s); await pause(700);
    const now = await state(s);
    if (now.opened || now.shown !== now.from) problems.push(`${name}: went into a detail view`);
    if (expected && now.selected !== s.aNode) problems.push(`${name}: ${now.selected ?? 'nothing'} is selected, not ${s.aNode}`);
    results.push(`${name}: ${now.shown === now.from ? 'stayed' : 'went in'}, selected ${now.selected ?? 'nothing'}`);
  }
  await session.detach?.();
  return {results, problems};
}

// A counted second press must not follow another link at the same coordinates.
export async function slowDoubleClick(page, url, {gap, full = null} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const gecko = await page.evaluate(() => navigator.userAgent.includes('Firefox'));
  if (full === 'layer') await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  const book = await page.evaluate(() => [...document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')].find(b => b.querySelectorAll('.rgd-view').length > 1 && !b.querySelector('.rgd-case-outline'))?.id);
  if (!book) return {checked: 0, problems: []};
  if (full) {
    const at = await page.evaluate(id => { const c = document.getElementById(id).querySelector('.rg-full-control'); c.scrollIntoView({block: 'center'}); const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, book);
    await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up();
    await page.waitForFunction(({id, full}) => { const b = document.getElementById(id), f = b.querySelector('[data-rg-full]') || b.closest('[data-rg-full]'); return f && f.dataset.rgFull === full; }, {id: book, full}, {timeout: 10000});
  }
  const t = await page.evaluate(id => {
    const b = document.getElementById(id), view = b.querySelector('.rgd-view:not([hidden])');
    const d = [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
    const a = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(d.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
    if (!b.closest('[data-rg-full]') && !b.querySelector('[data-rg-full]')) a.scrollIntoView({block: 'center', inline: 'center'});
    const status = b.querySelector('.rgd-status'); window.rgdHeard = [];
    new MutationObserver(records => records.forEach(m => window.rgdHeard.push(m.addedNodes[0]?.textContent))).observe(status, {childList:true});
    const l = a.querySelector('.rgd-name,.rgd-label') || a, r = l.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2, from: view.id};
  }, book);
  await page.mouse.move(t.x, t.y);
  if (gecko) { await page.mouse.down(); await page.mouse.up(); await page.evaluate(ms => new Promise(r => setTimeout(r, ms)), gap); await page.mouse.down(); await page.mouse.up(); }
  else { await page.mouse.down({clickCount: 1}); await page.mouse.up({clickCount: 1}); await page.evaluate(ms => new Promise(r => setTimeout(r, ms)), gap); await page.mouse.down({clickCount: 2}); await page.mouse.up({clickCount: 2}); }
  await page.evaluate(() => new Promise(r => setTimeout(r, 300)));
  const after = await page.evaluate(({id, from}) => { const b = document.getElementById(id); return {heard: window.rgdHeard, region: b.querySelector('.rgd-status').textContent, went: b.querySelector('.rgd-view:not([hidden])').id !== from,
    mode: (b.querySelector('[data-rg-full]') || b.closest('[data-rg-full]'))?.dataset.rgFull || null}; }, {id: book, from: t.from});
  const problems = [], level = /\. Level 2 of the path, \d+ box(es)?\.$/;
  if (full && after.mode !== full) problems.push(`unexpected full screen mode ${after.mode}`);
  if (!after.went || !level.test(after.heard[0])) problems.push(`no direct view change for ${gap} ms: ${JSON.stringify(after.heard)}`);
  if (!gecko) {
    if (after.heard.length !== 1 || after.region !== after.heard[0]) problems.push('a counted second click acted in the new view');
    // Chromium's accessibility tree holds the region's latest message; a failed query is a failure.
    const session = await page.context().newCDPSession(page);
    try {
      const {nodes} = await session.send('Accessibility.getFullAXTree'), byId = new Map(nodes.map(n => [n.nodeId, n]));
      const read = n => n.ignored ? '' : [n.role?.value === 'StaticText' ? n.name?.value || '' : '', ...(n.childIds || []).map(id => byId.get(id)).filter(Boolean).map(read)].join('');
      const statuses = nodes.filter(n => !n.ignored && n.role?.value === 'status').map(read);
      if (!statuses.includes(after.region)) problems.push(`the accessibility tree's statuses ${JSON.stringify(statuses)} do not hold ${JSON.stringify(after.region)}`);
    } catch (e) { problems.push(`the accessibility query failed: ${e.message}`); }
    await session.detach?.();
  }
  return {checked: 1, problems, heard: after.heard};
}

// In full screen, native and in the window-filling layer, the figure's live region is inside what stays live:
// in the full-screen subtree, not inert, not hidden from assistive technology, and in Chromium present in the
// accessibility tree as a status with the latest message, after a selection and after a view change. Every
// name or description a control in the full-screen subtree refers to is inside it too.
export async function liveInFullScreen(page, url, {layer = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  if (layer) await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  const books = await page.evaluate(() => {
    const kindOf = book => book.querySelector('.rgd-case-outline,[data-case-node]') ? 'assurance' : book.querySelectorAll('.rgd-view').length > 1 ? 'top bar'
      : book.querySelector('.rgd-view .rgd-about') ? 'one view with key' : 'one view';
    const seen = new Map();
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) { book.querySelector('[data-case-control="Diagram"]')?.click(); if (!seen.has(kindOf(book))) seen.set(kindOf(book), book.id); }
    return [...seen].map(([kind, id]) => ({kind, id}));
  });
  // Chromium's own accessibility tree, where the engine offers it (the Firefox transport does not).
  const gecko = await page.evaluate(() => navigator.userAgent.includes('Firefox'));
  const ax = gecko ? null : await page.context().newCDPSession(page);
  const exposed = async () => {
    if (gecko) return null;
    try {
      // A status's text is in its descendants: gather what each exposed status reads.
      const {nodes} = await ax.send('Accessibility.getFullAXTree'), byId = new Map(nodes.map(n => [n.nodeId, n]));
      const read = n => n.ignored ? '' : [n.role?.value === 'StaticText' ? n.name?.value || '' : '', ...(n.childIds || []).map(id => byId.get(id)).filter(Boolean).map(read)].join('');
      return nodes.filter(n => !n.ignored && n.role?.value === 'status').map(read);
    } catch (e) { return {failed: e.message}; }
  };
  const problems = [];
  for (const {kind, id} of books) {
    const at = await page.evaluate(id => { const c = document.getElementById(id).querySelector('.rg-full-control'); c.scrollIntoView({block: 'center'}); const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, id);
    await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up();
    await page.waitForFunction(id => { const b = document.getElementById(id); return !!(b.querySelector('[data-rg-full="native"],[data-rg-full="layer"]') || b.closest('[data-rg-full="native"],[data-rg-full="layer"]')); }, id);
    for (const step of ['a selection', 'a view change']) {
      const message = await page.evaluate(async ({id, step}) => {
        const b = document.getElementById(id), view = b.querySelector('.rgd-view:not([hidden])');
        const detail = step === 'a view change' ? [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]')) : view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
        if (!detail) return null;
        const a = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
        const status = b.querySelector('.rgd-status'), writes = [];
        const watch = new MutationObserver(records => records.forEach(m => writes.push(m.addedNodes[0]?.textContent))); watch.observe(status, {childList:true});
        a.focus(); a.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', shiftKey: step === 'a view change', bubbles: true, cancelable: true}));
        await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
        watch.disconnect(); return {text: status.textContent, writes};
      }, {id, step});
      if (message === null) continue;
      // One fresh message of the expected kind per action.
      const expected = step === 'a view change' ? /\. Level 2 of the path, \d+ box(es)?\.$/ : / selected\. Leads to \d+, comes from \d+\./;
      if (message.writes.length !== 1 || !expected.test(message.text)) problems.push(`${kind}, ${step}: the region was written ${JSON.stringify(message.writes)}`);
      const s = await page.evaluate(id => {
        const b = document.getElementById(id), full = b.querySelector('[data-rg-full]') || b.closest('[data-rg-full]'), status = b.querySelector('.rgd-status');
        let hidden = false; for (let n = status; n; n = n.parentElement) if (n.inert || n.getAttribute('aria-hidden') === 'true') hidden = true;
        const outside = [...full.querySelectorAll('[aria-labelledby],[aria-describedby],[aria-controls]')].flatMap(e => ['aria-labelledby', 'aria-describedby', 'aria-controls']
          .flatMap(name => (e.getAttribute(name) || '').split(/\s+/).filter(Boolean)).filter(ref => { const t = document.getElementById(ref); return !t || !full.contains(t); }).map(ref => `${e.className || e.tagName} -> ${ref}`));
        return {inside: full.contains(status), hidden, role: status.getAttribute('role'), live: status.getAttribute('aria-live'), outside, mode: full.dataset.rgFull};
      }, id);
      const say = what => problems.push(`${kind}, ${s.mode} full screen, ${step}: ${what}`);
      if (s.mode !== (layer ? 'layer' : 'native')) say(`asked for ${layer ? 'the window-filling' : 'native'} full screen`);
      if (!s.inside) say('the live region is outside the full-screen frame');
      if (s.hidden) say('the live region is inert or hidden from assistive technology');
      if (s.role !== 'status' || s.live !== 'polite') say(`the live region is ${s.role}/${s.live}`);
      if (s.outside.length) say(`references outside the full-screen frame: ${s.outside.join(', ')}`);
      const tree = await exposed();
      if (tree?.failed) say(`the accessibility query failed: ${tree.failed}`);
      else if (tree && !tree.some(entry => entry === message.text)) say(`the accessibility tree has no status reading ${JSON.stringify(message.text)} (${JSON.stringify(tree)})`);
    }
    await page.evaluate(id => { const c = document.getElementById(id).querySelector('.rg-full-control'); c.click(); }, id);
    await page.waitForFunction(id => !document.getElementById(id).querySelector('[data-rg-full]') && !document.getElementById(id).closest('[data-rg-full]'), id);
  }
  await ax?.detach?.();
  return {checked: books.length, problems};
}

// The inspector's heading never pushes Close details out: the box with the longest name is selected at the
// given width, the name wraps in the room left of the control, and a real click at the control's measured
// centre clears the selection. The name stays whole in the heading's text.
export async function closeStaysPut(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const problems = []; let checked = 0;
  const books = await page.evaluate(() => [...document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')].map(b => b.id));
  for (const id of books) {
    const at = await page.evaluate(async id => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      const b = document.getElementById(id); b.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      const view = b.querySelector('.rgd-view:not([hidden])');
      const longest = [...view.querySelectorAll('[data-detail-node]:not(:has([data-rgd-child]))')].sort((x, y) => (y.querySelector('summary')?.textContent.length || 0) - (x.querySelector('summary')?.textContent.length || 0))[0];
      if (!longest) return null;
      const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(longest.dataset.detailNode)}"]`)].find(a => a.checkVisibility()) || view.querySelector(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(longest.dataset.detailNode)}"]`);
      anchor.focus(); anchor.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})); await next(); await next();
      const cue = view.querySelector('.rgd-focus-cue');
      if (cue.hidden) return null;
      view.querySelector('.rgv-show-details:not([hidden])')?.click(); await next();
      cue.scrollIntoView({block: 'nearest'}); await next();
      const close = cue.querySelector('[data-rgd-action="clear"]'), name = cue.querySelector('.rgd-focus-heading>strong');
      const c = close.getBoundingClientRect(), box = cue.getBoundingClientRect(), row = view.querySelector('.rgv-context-row').getBoundingClientRect(), n = name.getBoundingClientRect();
      const inside = (r, q) => r.left >= q.left - .5 && r.right <= q.right + .5 && r.top >= q.top - .5 && r.bottom <= q.bottom + .5;
      return {node: longest.dataset.detailNode, label: longest.querySelector('summary')?.textContent.trim(), name: name.textContent, x: c.left + c.width / 2, y: c.top + c.height / 2,
        whole: inside(c, box) && inside(c, row) && c.width >= 43.5 && c.height >= 43.5, nameOverlaps: n.right > c.left + .5 && n.bottom > c.top + .5 && n.top < c.bottom - .5,
        hit: close.contains(document.elementFromPoint(c.left + c.width / 2, c.top + c.height / 2)), width: Math.round(view.querySelector('.rgv-workspace').clientWidth)};
    }, id);
    if (!at) continue;
    checked++;
    const say = what => problems.push(`${id} ${at.node} at a ${at.width}px frame: ${what}`);
    if (!at.whole) say('Close details is cut or outside the inspector');
    if (at.nameOverlaps) say('the name runs under Close details');
    if (!at.hit) say('Close details is not hit at its centre');
    // An assurance case's heading names the element by its identifier; its statement follows below.
    if (at.label && at.name !== at.label && at.name !== at.node) say(`the heading reads ${JSON.stringify(at.name)}, not the box's name ${JSON.stringify(at.label)}`);
    await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up();
    await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
    if (await page.evaluate(id => !document.getElementById(id).querySelector('.rgd-view:not([hidden]) .rgd-focus-cue').hidden, id)) say('a click at its measured centre did not close the details');
  }
  return {checked, problems};
}

// At both default height and End, preserve 120px for the drawing.
export async function dockLeavesTheDrawing(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const problems = []; let checked = 0;
  for (const height of [300, 360, 440, 560]) {
    const setup = await page.evaluate(async height => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
        book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
        const view = book.querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace'), slot = book.closest('.rgd-slot');
        slot.style.width = '390px'; slot.style.maxWidth = 'none'; space.style.height = `${height}px`; book.scrollIntoView({block: 'center'}); await next();
        const detail = view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))'); if (!detail) continue;
        const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
        if (!anchor) continue;
        anchor.focus(); anchor.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})); await next(); await next();
        if (view.querySelector('.rgd-focus-cue').hidden) continue;
        space.querySelector('.rgv-show-details:not([hidden])')?.click(); await next();
        return {book:book.id, room:space.clientHeight - space.querySelector('.rgv-tools').offsetHeight >= 228,
          pane:view.querySelector('.rgv-pane').clientHeight};
      }
      return null;
    }, height);
    if (!setup) continue;
    checked++;
    const say = what => problems.push(`${setup.book} at a 390 x ${height}px frame: ${what}`);
    if (setup.room && setup.pane < 119.5) say(`the default dock leaves the drawing ${Math.round(setup.pane)}px`);
    await page.evaluate(book => document.getElementById(book).querySelector('.rgd-view:not([hidden]) .rgv-separator').focus(), setup.book);
    await page.keyboard.press('End');
    const pane = await page.evaluate(async book => { await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'); return view.querySelector('.rgv-pane').getBoundingClientRect().height; }, setup.book);
    if (setup.room && pane < 119.5) say(`End leaves the drawing ${Math.round(pane)}px`);
    const contained = await page.evaluate(async book => {
      const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
      space.style.height = '180px'; space.scrollIntoView({block:'center'});
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const d = view.querySelector('.rgv-context-row').getBoundingClientRect(), p = view.querySelector('.rgv-pane').getBoundingClientRect(), bar = space.querySelector('.rgv-tools').getBoundingClientRect();
      const close = view.querySelector('.rgv-close'), c = close.getBoundingClientRect();
      close.focus({preventScroll:true});
      return d.top >= p.bottom-1 && d.bottom <= bar.top+1 && close === document.activeElement && close.contains(document.elementFromPoint(c.x+c.width/2,c.y+c.height/2));
    }, setup.book);
    if (!contained) say('after End and a host height reduction the card or its Close target is clipped');
    await page.goto(url); await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  }
  return {checked,problems};
}

// Every way the browser can open a record (a box's complete source) by itself goes through the panel owner: a
// same-page link, the address at page load, back and forward, and a host setting the address in full screen.
// After each, the complete source is open and owned, so another panel's opener closes it and Escape closes it.
export async function recordLinks(page, url) {
  const ready = async () => { await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]')); await page.evaluate(() => new Promise(r => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(r)), 80))); };
  await page.goto(url); await ready();
  const target = await page.evaluate(() => {
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      if (book.querySelector('.rgd-case-outline')) continue;
      const view = book.querySelector('.rgd-view:not([hidden])'), record = [...view.querySelectorAll('[data-detail-node]')].find(d => d.id);
      if (record) return {book: book.id, record: record.id, peer: book.querySelector('.rgd-view-picker') ? '.rgd-view-picker>summary' : view.querySelector('.rgd-about') ? '.rgd-view:not([hidden]) .rgd-about' : null};
    }
    return null;
  });
  if (!target) return {checked: 0, problems: []};
  const state = () => page.evaluate(({book, record}) => {
    const b = document.getElementById(book), view = b.querySelector('.rgd-view:not([hidden])'), more = view.querySelector('.rgv-workspace>.rgd-more');
    const recordShown = !!document.getElementById(record)?.checkVisibility();
    return {source: more.open && recordShown, menu: !!b.querySelector('.rgd-view-picker')?.open, key: !!view.querySelector('.rgd-about-panel:not([hidden])'),
      full: !!(b.querySelector('[data-rg-full]') || b.closest('[data-rg-full]'))};
  }, target);
  const press = async selector => { const at = await page.evaluate(({book, selector}) => { const e = document.getElementById(book).querySelector(selector) || document.querySelector(selector); e.scrollIntoView({block: 'nearest'}); const r = e.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, {book: target.book, selector}); await page.mouse.move(at.x, at.y); await page.mouse.down(); await page.mouse.up(); await page.evaluate(() => new Promise(r => setTimeout(r, 80))); };
  const problems = [], results = [];
  const after = async (how, {full = false} = {}) => {
    let now = await state();
    if (!now.source) { problems.push(`${how}: the record is not open`); return; }
    if (target.peer && !full) {
      await press(target.peer); now = await state();
      if (now.source || !(now.menu || now.key)) problems.push(`${how}: another panel's opener left ${JSON.stringify(now)}`);
      await page.keyboard.press('Escape'); await page.evaluate(() => new Promise(r => setTimeout(r, 80)));
    } else {
      await page.keyboard.press('Escape'); await page.evaluate(() => new Promise(r => setTimeout(r, 120))); now = await state();
      if (now.source) problems.push(`${how}: Escape left the record open`);
      if (full && !now.full) problems.push(`${how}: the first Escape left full screen`);
    }
    results.push(`${how}: owned`);
  };
  // A same-page link, outside the figure.
  await page.evaluate(record => { const a = document.createElement('a'); a.id = 'record-link'; a.href = `#${record}`; a.textContent = 'record'; Object.assign(a.style, {position: 'fixed', top: '4px', left: '4px', zIndex: 2147483647, background: '#fff'}); document.body.append(a); }, target.record);
  await press('#record-link'); await after('a same-page link');
  // Back to before the link, then forward to it again.
  await page.evaluate(() => history.back()); await page.evaluate(() => new Promise(r => setTimeout(r, 200)));
  await page.evaluate(() => history.forward()); await page.evaluate(() => new Promise(r => setTimeout(r, 300)));
  await after('history back and forward');
  // The address at page load.
  await page.goto(`${url.split('#')[0]}#${target.record}`); await ready(); await after('the address at page load');
  // A host setting the address in full screen (the window-filling form where the browser keeps Escape to itself).
  await page.goto(url.split('#')[0]); await ready();
  if (await page.evaluate(() => !navigator.keyboard?.lock)) await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  await press('.rg-full-control');
  await page.waitForFunction(id => { const b = document.getElementById(id); return !!(b.querySelector('[data-rg-full="native"],[data-rg-full="layer"]') || b.closest('[data-rg-full="native"],[data-rg-full="layer"]')); }, target.book);
  await page.evaluate(record => { location.hash = record; }, target.record); await page.evaluate(() => new Promise(r => setTimeout(r, 200)));
  await after('a host setting the address in full screen', {full: true});
  return {checked: 1, results, problems};
}

export async function assuranceRecordLinks(page,url,mode) {
  if (mode === 'diagram') url = new URL('diagram-host.html',url).href;
  const ready = () => page.waitForFunction(mode => document.querySelector(`.rgd-case-frame[data-case-mode="${mode}"]`),mode);
  await page.goto(url); await ready();
  const id = await page.evaluate(() => document.querySelector('.rgd-case-frame [data-case-node="Sn3"]').dataset.caseAliases.split(' ')[0]);
  const arrived = async how => {
    await page.waitForFunction(({id,mode}) => {
      if (location.hash !== `#${id}`) return false;
      const d = document.getElementById(id), frame = d.closest('.rgd-case-frame');
      return mode === 'diagram' ? d.open && d.checkVisibility() && d.closest('.rgd-more').open
        : frame.querySelector('[data-case-node="Sn3"] .rgd-case-row') === document.activeElement;
    },{id,mode});
    const state = await page.evaluate(id => {
      const d = document.getElementById(id), frame = d.closest('.rgd-case-frame');
      return {more:!!frame.querySelector('.rgd-more[open]'), records:!!frame.querySelector('.rgd-source-records[open]'),
        record:d.open,rowVisible:frame.querySelector('[data-case-node="Sn3"] .rgd-case-row').checkVisibility()};
    },id);
    const drawing = mode === 'diagram';
    assert.deepEqual(state,{more:drawing,records:drawing,record:drawing,rowVisible:!drawing},how);
  };
  await page.goto('about:blank'); await page.goto(`${url}#${id}`); await ready(); await arrived('initial address');
  await page.goto('about:blank'); await page.goto(url); await ready();
  await page.evaluate(id => { const a = document.createElement('a'); a.href=`#${id}`; document.body.append(a); a.click(); },id);
  await arrived('link');
  await page.evaluate(() => history.back()); await page.waitForFunction(() => !location.hash);
  await page.evaluate(() => history.forward()); await arrived('history');
  await page.evaluate(() => history.back()); await page.waitForFunction(() => !location.hash);
  await page.evaluate(id => {location.hash=id;},id); await arrived('host fragment');
  if (mode === 'diagram') {
    const state = await page.evaluate(async () => {
      const f = document.querySelector('.rgd-case-frame'), key = f.querySelector('.rgd-key-panel'), more = f.querySelector('.rgd-view:not([hidden]) .rgd-more');
      f.querySelector('.rgd-key').click();
      const before = !key.hidden && !more.open;
      const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
      await frame(); more.open = true; await frame();
      const moreWon = key.hidden && more.open;
      key.hidden = false; await frame();
      return [before,moreWon,!key.hidden && !more.open];
    });
    assert.deepEqual(state,[true,true,true],'direct openings of Text and settings and Key, inspected at the next frame');
  }
}

// Two ordinary SVG box links into different records of a mounted book. Their
// facing edges stay put while selection reframes the underlying drawing.
async function closeBoxes(page, url, useChild = false) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(useChild => {
    const book = document.querySelector('.rgd-book[data-rgd-mounted]'), view = book.querySelector('.rgd-view:not([hidden])');
    const leaves = [...view.querySelectorAll('[data-detail-node]:not(:has([data-rgd-child]))')];
    const child = useChild ? view.querySelector('[data-detail-node]:has([data-rgd-child])') : leaves[0];
    const other = leaves.find(d => d !== child);
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('class','rgd-svg'); svg.setAttribute('viewBox','0 0 160 60');
    svg.style.cssText = 'position:fixed;top:20px;left:20px;width:160px;height:60px;z-index:10000;background:white';
    for (const [i,record] of [child,other].entries()) {
      const a = document.createElementNS(svg.namespaceURI,'a'), rect = document.createElementNS(svg.namespaceURI,'rect');
      a.dataset.node = record.dataset.detailNode; a.setAttribute('href',`#${record.id}`);
      rect.setAttribute('x', i*80); rect.setAttribute('width',78); rect.setAttribute('height',60);
      a.append(rect); svg.append(a);
    }
    view.append(svg);
    const r = svg.getBoundingClientRect(), a = {x:r.x+71,y:r.y+30}, b = {x:r.x+88,y:a.y};
    return {book:book.id,view:view.id,child:child.querySelector('[data-rgd-child]')?.hash.slice(1),
      first:child.dataset.detailNode,second:other.dataset.detailNode,a,b};
  },useChild);
}

export async function closeBoxGestures(page, url) {
  const s = await closeBoxes(page,url);
  const hit = p => page.evaluate(p => document.elementFromPoint(p.x,p.y)?.closest('a')?.dataset.node,p);
  assert.ok(Math.hypot(s.a.x-s.b.x,s.a.y-s.b.y)<24);
  assert.equal(await hit(s.a),s.first);
  const session = await page.context().newCDPSession(page);
  const tap = async p => { await session.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{id:0,...p}]}); await session.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]}); };
  const selected = () => page.evaluate(id => document.getElementById(id).querySelector('[data-selected][data-detail-node]')?.dataset.detailNode,s.view);
  try { await tap(s.a); assert.equal(await selected(),s.first); assert.equal(await hit(s.b),s.second); await tap(s.b); }
  finally { await session.detach(); }
  assert.equal(await selected(),s.second);
  assert.equal(await page.evaluate(id => document.getElementById(id).hidden,s.view),false);
  for (const which of ['adjacent','moved','empty','far']) {
    const f = await closeBoxes(page,url);
    const result = await page.evaluate(({f,which}) => {
      const v = document.getElementById(f.view), svg = v.lastElementChild;
      const click = (p,detail) => {
        const el = document.elementFromPoint(p.x,p.y);
        const id = el.closest('a')?.dataset.node;
        el.dispatchEvent(new PointerEvent('click',{bubbles:true,cancelable:true,pointerType:'mouse',detail,clientX:p.x,clientY:p.y}));
        return id || null;
      };
      if (which === 'moved') v.closest('.rgd-book').addEventListener('regen:diagram-select', () => {
        svg.firstElementChild.setAttribute('transform','translate(80 0)'); svg.lastElementChild.setAttribute('transform','translate(-80 0)');
      },{once:true});
      const first = click(which === 'empty' ? {...f.a,x:f.a.x+8} : f.a,1);
      const second = click(which === 'moved' ? f.a : which === 'far' ? {...f.b,x:f.b.x+32} : f.b,2);
      const selected=v.querySelector('[data-selected][data-detail-node]')?.dataset.detailNode;
      return {first,second,selected,shown:document.getElementById(f.book).querySelector('.rgd-view:not([hidden])').id,more:v.querySelector('.rgd-more').open};
    },{f,which});
    const chosen=['adjacent','moved'].includes(which)?f.first:f.second;
    assert.deepEqual(result,{first:which==='empty'?null:f.first,second:f.second,selected:chosen,shown:f.view,more:false},which);
  }
}

export async function tapBoundaries(page,url) {
  for (const [gap,interrupt] of [[398,null],[399,null],[400,null],[401,null],[100,'outside'],[100,'key'],[100,'wheel'],[100,'scroll']]) {
    const f = await closeBoxes(page,url,true);
    const state = await page.evaluate(({f,gap,interrupt}) => {
      const point = f.a, box = document.elementFromPoint(point.x,point.y), outside = document.body;
      const fire = (type,time,id,target=box) => {
        const e = new PointerEvent(type,{bubbles:true,cancelable:true,isPrimary:true,pointerId:id,pointerType:'touch',clientX:point.x,clientY:point.y});
        Object.defineProperty(e,'timeStamp',{value:time}); target.dispatchEvent(e);
      };
      fire('pointerdown',10,1); fire('pointerup',20,1);
      if (interrupt === 'outside') { fire('pointerdown',30,2,outside); fire('pointerup',40,2,outside); }
      if (interrupt === 'key') outside.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:'a'}));
      if (interrupt === 'wheel') outside.dispatchEvent(new WheelEvent('wheel',{bubbles:true,deltaY:10}));
      if (interrupt === 'scroll') document.getElementById(f.view).querySelector('.rgd-scroll').dispatchEvent(new Event('scroll'));
      fire('pointerdown',20+gap,3); fire('pointerup',80+gap,3);
      const release = 80+gap;
      const activation = (time,{id,x=point.x,detail=1}={}) => {
        const init = {bubbles:true,cancelable:true,clientX:x,clientY:point.y,detail};
        const e = id === undefined ? new MouseEvent('click',init) : new PointerEvent('click',{...init,pointerType:'touch',pointerId:id});
        Object.defineProperty(e,'timeStamp',{value:time}); return outside.dispatchEvent(e);
      };
      const keyboard = activation(release+1,{detail:0}), distant = activation(release+2,{x:point.x+9});
      const own = gap === 398 ? activation(release+3,{id:3}) : gap === 399 ? activation(release+400) : activation(release+3,{x:point.x+8});
      const once = activation(release+(gap === 399 ? 401 : 4));
      const later = Math.max(1000,release+410);
      fire('pointerdown',later,3,outside); fire('pointerup',later+10,3,outside);
      return {shown:document.getElementById(f.book).querySelector('.rgd-view:not([hidden])').id,keyboard,distant,own,once,next:activation(later+11,{id:3})};
    },{f,gap,interrupt});
    const pair = gap<400 && (!interrupt || interrupt === 'scroll');
    assert.deepEqual(state,{shown:pair?f.child:f.view,keyboard:true,distant:true,own:!pair||gap===399,once:true,next:true},`${gap} ms, ${interrupt}`);
  }
}

export async function arrowPair(page,url,touch) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const result = await page.evaluate(touch => {
    const view = document.querySelector('.rgd-view:not([hidden])');
    const arrow = [...view.querySelectorAll('svg.rgd-svg a[data-rgd-select-id="book-renderer"]')].find(a => a.checkVisibility());
    const record = view.querySelector('[data-detail-edge="book-renderer"]');
    const path = arrow.querySelector('path[data-edge]');
    path.scrollIntoView({block:'center',inline:'center'});
    const point = () => {
      for (const fraction of [.25,.5,.75,.125,.875]) {
        const {x,y} = path.getPointAtLength(path.getTotalLength()*fraction).matrixTransform(path.getScreenCTM());
        if (arrow.contains(document.elementFromPoint(x,y))) return {clientX:x,clientY:y};
      }
    };
    const start = point();
    const press = (count,time) => {
      const at = touch && count === 2 ? point() : start;
      if (!at) return false;
      const hit = document.elementFromPoint(at.clientX,at.clientY);
      const fire = (type,eventTime,opts) => {
        const event = new PointerEvent(type,{bubbles:true,cancelable:true,...at,...opts});
        Object.defineProperty(event,'timeStamp',{value:eventTime}); hit.dispatchEvent(event);
      };
      if (touch) {
        const opts = {pointerType:'touch',pointerId:count,isPrimary:true};
        fire('pointerdown',time,opts); fire('pointerup',time+10,opts);
        fire('click',time+11,{...opts,detail:1});
      } else fire('click',time,{pointerType:'mouse',detail:count});
      return true;
    };
    const first = press(1,10), selected = record.hasAttribute('data-selected'), initiallyOpen = view.querySelector('.rgd-more').open;
    const second = press(2,100);
    return {first,selected,initiallyOpen,second,retained:record.hasAttribute('data-selected') && !view.hidden && !view.querySelector('.rgd-more').open && location.hash === `#${arrow.id}`};
  },touch);
  assert.deepEqual(result,{first:true,selected:true,initiallyOpen:false,second:true,retained:true});
}

export async function nestedSelection(page,url) {
  const f = await closeBoxes(page,url);
  const result = await page.evaluate(f => {
    const book = document.getElementById(f.book), view = document.getElementById(f.view), status = book.querySelector('.rgd-status');
    const watch = new MutationObserver(() => {}); watch.observe(status,{childList:true});
    book.addEventListener('regen:diagram-select', () => view.querySelector('[data-rgd-action="clear"]').click(),{once:true});
    document.elementFromPoint(f.a.x,f.a.y).dispatchEvent(new MouseEvent('click',{bubbles:true,cancelable:true,detail:1}));
    const writes = watch.takeRecords().map(m => m.addedNodes[0]?.textContent); watch.disconnect();
    return {writes,latest:status.textContent,selected:!!view.querySelector('[data-selected]')};
  },f);
  assert.deepEqual(result,{writes:['Selection cleared.'],latest:'Selection cleared.',selected:false});
}

// A real press and a pause that both browser transports offer (the Firefox one has no click or waitForTimeout).
async function press(page, x, y) { await page.mouse.move(x, y); await page.mouse.down(); await page.mouse.up(); }
const pause = (page, ms) => page.evaluate(ms => new Promise(r => setTimeout(r, ms)), ms);

// A leaf selection keeps the page stable. Ordinary diagrams also keep
// their camera. Cases and parts reserve a row and restore it on Close.
export async function selectionKeepsTheDrawing(page, url, {full = false, escape = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const ids = await page.evaluate(() => [...document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')].map(b => b.id));
  const problems = [], measured = []; let checked = 0;
  const next = () => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  for (const id of ids) {
    if (full && checked) break;
    const ready = await page.evaluate(async id => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      const book = document.getElementById(id); book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      (book.querySelector('.rgd-frame') || book.querySelector('.rgv-workspace')).scrollIntoView({block: 'start'}); await next();
      return !!book.querySelector('.rgd-view:not([hidden]) svg.rgd-svg a.rgd-node');
    }, id);
    if (!ready) continue;
    if (full) {
      const at = await page.evaluate(id => { const c = [...document.getElementById(id).querySelectorAll('.rg-full-control')].find(c => c.checkVisibility()); if (!c) return null; const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; }, id);
      if (!at) continue;
      await press(page, at.x, at.y);
      await page.waitForFunction(id => { const b = document.getElementById(id); return !!(b.querySelector('[data-rg-full]') || b.closest('[data-rg-full]')); }, id);
      for (let i = 0; i < 4; i++) await next();
    }
    const target = await page.evaluate(id => {
      const book = document.getElementById(id), view = book.querySelector('.rgd-view:not([hidden])'), pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      // A box whose name is in view, 8px inside the pane: a box larger than the pane is pressed where it shows.
      const inside = a => { const r = (a.querySelector('.rgd-name,.rgd-label') || a).getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2; return r.width > 0 && x >= pane.left + 8 && x <= pane.right - 8 && y >= pane.top + 8 && y <= pane.bottom - 8; };
      const edges = [...view.querySelectorAll('[data-detail-edge] pre code')].map(code => JSON.parse(code.textContent));
      const degree = node => edges.filter(e => e.from === node || e.to === node).length;
      const anchors = [...view.querySelectorAll('svg.rgd-svg a.rgd-node[data-node]')].filter(a => a.checkVisibility() && inside(a)
        && !view.querySelector(`[data-detail-node="${CSS.escape(a.dataset.node)}"] [data-rgd-child]`));
      if (!anchors.length) return null;
      const linked = anchors.filter(a => degree(a.dataset.node)), byEnd = (linked.length ? linked : anchors).sort((a, b) => b.getBoundingClientRect().right - a.getBoundingClientRect().right);
      const pressed = byEnd[0], far = anchors.sort((a, b) => a.getBoundingClientRect().left - b.getBoundingClientRect().left)[0];
      window.rgdKeeps = {pressed, far, view};
      const label = pressed.querySelector('.rgd-name,.rgd-label') || pressed, r = label.getBoundingClientRect();
      return {docked: ['assurance_case','exploded_axonometric'].includes(pressed.closest('svg').dataset.diagram), node: pressed.dataset.node, far: far.dataset.node, x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), width: Math.round(view.querySelector('.rgv-workspace').clientWidth)};
    }, id);
    if (!target) continue;
    const sample = () => page.evaluate(({x, y}) => {
      // The geometry of a drawn element (its box mapped to the screen), not its painted extent: a selected or
      // neighbouring box draws a wider outline, which some engines count in getBoundingClientRect.
      const {pressed, far, view} = window.rgdKeeps, rect = e => {
        if (e instanceof SVGGraphicsElement && e.getScreenCTM()) { const b = e.getBBox(), m = e.getScreenCTM(), p = [[b.x, b.y], [b.x + b.width, b.y + b.height]].map(([x, y]) => new DOMPoint(x, y).matrixTransform(m)); return [p[0].x, p[0].y, p[1].x, p[1].y]; }
        const r = e.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom];
      };
      const cue = view.querySelector('.rgd-focus-cue'), hit = document.elementFromPoint(x, y);
      const covered = !cue.hidden && cue.checkVisibility() && (() => { const c = cue.closest('.rgv-context-row').getBoundingClientRect(), p = (pressed.querySelector('.rgd-name,.rgd-label') || pressed).getBoundingClientRect(); return Math.min(c.right, p.right) - Math.max(c.left, p.left) > 1 && Math.min(c.bottom, p.bottom) - Math.max(c.top, p.top) > 1; })();
      return {pressed: rect(pressed), far: rect(far), pane: rect(view.querySelector('.rgv-pane')), scroll: [scrollX, scrollY], wide: document.documentElement.scrollWidth > innerWidth,
        neighboursCovered: !cue.hidden && cue.checkVisibility() && [...view.querySelectorAll('svg.rgd-svg a.rgd-node:is([data-near-focus],:has([data-near-focus]))')].some(n=>{
          const c=cue.getBoundingClientRect(), r=n.getBoundingClientRect(); return n!==pressed && Math.min(c.right,r.right)-Math.max(c.left,r.left)>1 && Math.min(c.bottom,r.bottom)-Math.max(c.top,r.top)>1;
        }),
        under: hit?.closest('a.rgd-node')?.dataset.node || null, open: !cue.hidden, covered, selected: pressed.hasAttribute('data-selected') || !!view.querySelector(`[data-detail-node="${CSS.escape(pressed.dataset.node)}"][data-selected]`)};
    }, target);
    const say = what => problems.push(`${id} ${target.node} at a ${target.width}px frame${full ? ' in full screen' : ''}: ${what}`);
    const shift = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));
    const before = await sample();
    await press(page, target.x, target.y);
    await pause(page, 600); await next(); await next();
    const selected = await sample();
    if (!selected.selected) { say('the press did not select the box'); continue; }
    checked++;
    if (shift(before.scroll, selected.scroll) > 1) say('selecting scrolled the page');
    if (selected.wide || before.wide) say('the page scrolls horizontally');
    if (!target.docked) {
      if (selected.open) say('ordinary selection opened a panel');
      if (shift(before.pressed, selected.pressed) > 1 || shift(before.far, selected.far) > 1 || shift(before.pane, selected.pane) > 1) say('ordinary selection moved the drawing');
      if (selected.under !== target.node) say('the pressed box left the pointer');
      await page.keyboard.press('Escape'); await next();
      if ((await sample()).selected) say('Escape did not clear the selection');
      measured.push({id,node:target.node,full,before,selected}); continue;
    }
    if (!selected.open || selected.covered) say('the selected part or claim does not have a separate detail track');
    if (escape) {
      const close = await page.evaluate(() => { const c = window.rgdKeeps.view.querySelector('.rgd-focus-cue [data-rgd-action="clear"]'), r = c.getBoundingClientRect(), row = c.closest('.rgv-context-row').getBoundingClientRect();
        return {whole: r.width >= 35.5 && r.height >= 35.5 && r.left >= row.left - .5 && r.right <= row.right + .5 && r.top >= row.top - .5 && r.bottom <= row.bottom + .5, hit: c.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))}; });
      if (!close.whole || !close.hit) say('Close details is not whole and hit at its centre');
      await page.keyboard.press('Escape');
    } else {
      const at = await page.evaluate(() => { const r = window.rgdKeeps.view.querySelector('.rgd-focus-cue [data-rgd-action="clear"]').getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; });
      await press(page, at.x, at.y);
    }
    await pause(page, 400); await next();
    const closed = await sample();
    if (closed.open) say(`${escape ? 'Escape' : 'Close details'} did not close the inspector`);
    if (shift(before.pane, closed.pane) > 1) say('closing did not restore the drawing track');
    if (shift(before.scroll, closed.scroll) > 1) say('closing scrolled the page');
    if (closed.wide) say('the page scrolls horizontally');
    measured.push({id, node: target.node, full, before, selected, closed});
    if (full) break;
  }
  return {checked, problems, measured};
}

// The same for an exploration scene: a real press on the visible anchor nearest the inline end opens the
// scene's selection beside or over the drawing's edge; the anchor, the farthest anchor and the pane keep
// their boxes, the anchor stays under the pointer and uncovered, and Close details leaves them in place.
export async function sceneKeepsTheDrawing(page, url, {full = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rge-exploration .rgv-workspace'));
  const next = () => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  if (full) {
    await page.locator('.rge-exploration .rg-full-control').first().click();
    // Full screen first sets "pending" while the browser is still resizing.
    // Sample hit coordinates only when the selected full-screen mode is active.
    await page.waitForFunction(()=>document.querySelector('.rge-exploration:is([data-rg-full="native"],[data-rg-full="layer"])'));
    await next();
  }
  const target = await page.evaluate(async () => {
    const root = document.querySelector('.rge-exploration'); root.querySelector('.rgv-workspace').scrollIntoView({block: 'start'});
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const pane = root.querySelector('.rgv-pane').getBoundingClientRect();
    const markers = [...root.querySelectorAll('.rgv-pane [data-rge-point]')].filter(m => { const r = m.getBoundingClientRect(); return r.width && r.left >= pane.left && r.right <= pane.right && r.top >= pane.top && r.bottom <= pane.bottom; })
      .sort((a, b) => b.getBoundingClientRect().right - a.getBoundingClientRect().right);
    if (!markers.length) return null;
    window.rgeKeeps = {root, pressed: markers[0], far: markers.at(-1)};
    const r = markers[0].getBoundingClientRect(); return {x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), id: markers[0].getAttribute('href')};
  });
  if (!target) return {checked: 0, problems: ['no visible scene anchor']};
  const sample = () => page.evaluate(({x, y}) => {
    const {root, pressed, far} = window.rgeKeeps, rect = e => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; };
    const dock = root.querySelector('.rgv-context-row'), open = root.querySelector('.rgv-workspace').dataset.rgvContext === 'true' && dock.checkVisibility();
    const d = dock.getBoundingClientRect(), p = pressed.getBoundingClientRect();
    return {pressed: rect(pressed), far: rect(far), pane: rect(root.querySelector('.rgv-pane')), scroll: [scrollX, scrollY], wide: document.documentElement.scrollWidth > innerWidth, open,
      covered: open && Math.min(d.right, p.right) - Math.max(d.left, p.left) > 1 && Math.min(d.bottom, p.bottom) - Math.max(d.top, p.top) > 1,
      under: document.elementFromPoint(x, y)?.closest('[data-rge-point]') === pressed};
  }, target);
  const problems = [], say = what => problems.push(`${target.id}: ${what}`), shift = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));
  const before = await sample();
  await press(page, target.x, target.y); await pause(page, 400); await next();
  const selected = await sample();
  if (!selected.open) say('the press did not open the selection');
  for (const [name, a, b] of [['anchor', before.pressed, selected.pressed], ['farthest anchor', before.far, selected.far], ['pane', before.pane, selected.pane], ['page scroll', before.scroll, selected.scroll]])
    if (shift(a, b) > 1) say(`selecting moved the ${name} by ${shift(a, b).toFixed(1)}px`);
  if (!selected.under) say('the anchor is no longer under the pointer');
  if (selected.covered) say('the selection covers its anchor');
  if (selected.wide) say('the page scrolls horizontally');
  const readDetails = () => page.evaluate(()=>window.rgeKeeps.root.querySelector('.rgv-show-details:not([hidden])')?.click());
  await readDetails();
  const record = await page.evaluate(async () => {
    const {root,pressed} = window.rgeKeeps, card = root.querySelector('.rgv-context-row'), pane = root.querySelector('.rgv-pane');
    const before = pressed.getBoundingClientRect(), next = () => new Promise(r=>requestAnimationFrame(r));
    const more = card.querySelector('[data-rge-full]'); more.click();
    const frames = [];
    for (let i=0;i<4;i++) { const d=card.getBoundingClientRect(); frames.push([d.x,d.y,d.width,d.height]); await next(); }
    const d = card.getBoundingClientRect(), p = pane.getBoundingClientRect(), now = pressed.getBoundingClientRect();
    const world = root.querySelector('[data-rge-canvas]').getBoundingClientRect(), k = root.querySelector('.rgv-viewport').regenViewport.scale();
    const [x,y,w,h] = card.querySelector('[data-rge-crop]').dataset.rgeCrop.split(/\s+/).map(Number);
    const overlap = Math.min(d.right,world.left+(x+w)*k)-Math.max(d.left,world.left+x*k)>1 &&
      Math.min(d.bottom,world.top+(y+h)*k)-Math.max(d.top,world.top+y*k)>1;
    const opened = !!card.querySelector('[data-rge-inspector][open]'), back = [...card.querySelectorAll('button')].find(b=>b.textContent === 'Back to summary');
    back?.click();
    return {frames,opened,overlap,back:!!back && !card.querySelector('[data-rge-inspector][open]'), inside:d.top>=p.top-1 && d.bottom<=p.bottom+1 && d.left>=p.left-1 && d.right<=p.right+1, shift:Math.max(Math.abs(now.x-before.x),Math.abs(now.y-before.y))};
  });
  if (!record.opened || !record.back || !record.inside || record.overlap || record.shift>1 || record.frames.some(f=>shift(f,record.frames[0])>1)) say(`scene record placement: ${JSON.stringify(record)}`);
  const close = await page.evaluate(() => { const c = window.rgeKeeps.root.querySelector('.rge-context .rgv-close'); if (!c?.checkVisibility()) return null; const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; });
  if (close) await press(page, close.x, close.y); else say('Close details is not shown');
  await pause(page, 400); await next();
  const closed = await sample();
  if (closed.open) say('Close details left the scene card open');
  for (const [name, a, b] of [['anchor', before.pressed, closed.pressed], ['farthest anchor', before.far, closed.far], ['pane', before.pane, closed.pane], ['page scroll', before.scroll, closed.scroll]])
    if (shift(a, b) > 1) say(`closing moved the ${name} by ${shift(a, b).toFixed(1)}px`);
  // Close details keeps a camera the reader moved: select again, zoom in once, close.
  await press(page, target.x, target.y); await pause(page, 400); await next();
  await readDetails();
  await page.evaluate(() => window.rgeKeeps.root.querySelector('.rgv-tools [aria-label="Zoom in"],.rgv-zoom button:nth-of-type(2)').click()); await pause(page, 300); await next();
  if (!full) {
    await page.evaluate(()=>window.rgeKeeps.root.querySelector('.rgv-viewport').focus({preventScroll:true}));
    for (let i=0;i<8;i++) await page.keyboard.press('ArrowDown');
    await next();
  }
  const zoomed = await sample(), again = await page.evaluate(() => { const c = window.rgeKeeps.root.querySelector('.rge-context .rgv-close'); if (!c?.checkVisibility()) return null; const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; });
  if (again) { await press(page, again.x, again.y); await pause(page, 400); await next(); const after = await sample();
    if (after.open) say('Close details left the zoomed scene card open');
    if (await page.evaluate(()=>window.rgeKeeps.root.querySelector('[data-rge-status]').textContent) !== 'Selection cleared.') say('closing announced a different camera');
    const focus = await page.evaluate(()=>{
      const {root,pressed} = window.rgeKeeps, host = root.querySelector('.rgv-viewport'), p = host.getBoundingClientRect(), a = pressed.getBoundingClientRect();
      const visible = a.top>=Math.max(p.top,0) && a.bottom<=Math.min(p.bottom,innerHeight) && a.left>=Math.max(p.left,0) && a.right<=Math.min(p.right,innerWidth);
      return document.activeElement === (visible ? pressed : host);
    });
    if (!focus) say('closing did not return focus to a visible anchor or the canvas');
    if (shift(zoomed.pressed, after.pressed) > 1) say(`closing after a zoom moved the anchor by ${shift(zoomed.pressed, after.pressed).toFixed(1)}px`); }
  else say('Close details is not shown after a second selection');
  return {checked: 1, problems, measured: {before, selected, closed}};
}

// Scrolling the article and reaching the toolbar by Tab must not introduce
// a floating panel or relocate the selected element within an ordinary drawing.
export async function paneInsetAfterScrolling(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const start = await page.evaluate(async () => {
    const view = document.querySelector('.rgd-view:not([hidden])');
    const pane = view.querySelector('.rgv-pane');
    const detail = view.querySelector('[data-detail-node]:not(:has([data-rgd-child]))');
    const node = [...pane.querySelectorAll('a[data-node]')].find(a => a.checkVisibility() && a.dataset.node === detail.dataset.detailNode);
    document.body.style.paddingBlock = '100vh';
    pane.scrollIntoView({block:'center'});
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const label = node.querySelector('.rgd-name'), before = label.getBoundingClientRect();
    node.focus({preventScroll:true});
    node.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}));
    return {view:view.id, id:node.dataset.node, x:before.x, y:before.y-pane.getBoundingClientRect().top};
  });
  const problems = [];
  for (const action of ['partial','tab','back']) {
    if (action === 'tab') await page.keyboard.press('Tab');
    const result = await page.evaluate(async ({start,action}) => {
      const view = document.getElementById(start.view), pane = view.querySelector('.rgv-pane');
      if (action === 'partial') scrollBy(0,pane.getBoundingClientRect().top + pane.clientHeight / 3);
      if (action === 'back') pane.scrollIntoView({block:'center'});
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const node = [...pane.querySelectorAll('a[data-node][data-selected]')].find(a=>a.checkVisibility());
      if (node?.dataset.node !== start.id) return 'lost selection';
      const box = node.querySelector('.rgd-name').getBoundingClientRect();
      if (Math.abs(box.x - start.x) > 1 || Math.abs(box.y - pane.getBoundingClientRect().top - start.y) > 1) return 'moved label';
      if (view.querySelector('.rgv-context-row').checkVisibility() || view.querySelector('[data-rgv-offer]')) return 'floating details';
      return '';
    }, {start,action});
    if (result) problems.push(action + ': ' + result);
  }
  return {checked:1,problems};
}

// In full screen a press on the bar's plain text (the figure's title or the scene bar) leaves focus on the page,
// outside the figure. Escape then still reaches the selection: the first clears it, keeps full screen in the mode
// asked for and puts focus back inside the figure, the second leaves full screen. In a diagram, an open panel (the
// Key, or Text and settings) takes the first Escape the same way when focus has moved to the page without a press
// outside it.
// `scene` runs it in an exploration scene, `layer` in the window-filling layer.
export async function escapeAfterPlainChrome(page, url, {scene = false, layer = false} = {}) {
  await page.goto(url);
  await page.waitForFunction(scene => document.querySelector(scene ? '.rge-exploration .rgv-workspace' : '.rgd-book[data-rgd-mounted]'), scene);
  if (layer) await page.evaluate(() => { Element.prototype.requestFullscreen = function () { return Promise.reject(new Error('the window-filling layer')); }; });
  const next = () => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  const control = await page.evaluate(scene => {
    const owner = scene ? document.querySelector('.rge-exploration') : [...document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')].find(b => b.querySelector(':scope>.rgd-frame>.rgd-location'));
    if (!owner) return null;
    window.rgdPlain = {owner};
    const c = [...owner.querySelectorAll('.rg-full-control')].find(c => c.checkVisibility()); c.scrollIntoView({block: 'center'});
    const r = c.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2};
  }, scene);
  if (!control) return {checked: 0, problems: ['no figure with a bar']};
  const mode = layer ? 'layer' : 'native';
  // The mode asked for, never the other one: native full screen on the frame, or the window-filling layer with
  // document.fullscreenElement === null.
  const fullMode = () => page.evaluate(() => {
    const o = window.rgdPlain.owner, f = o.matches('[data-rg-full]') ? o : o.querySelector('[data-rg-full]');
    const fs = document.fullscreenElement;
    return {mode: f?.dataset.rgFull || null, native: !!f && fs === f, none: fs === null};
  });
  const enter = async () => {
    await press(page, control.x, control.y);
    await page.waitForFunction(() => { const o = window.rgdPlain.owner, f = o.matches('[data-rg-full]') ? o : o.querySelector('[data-rg-full]'); return !!f && f.dataset.rgFull !== 'pending'; }, null, {timeout: 10000});
    await next(); await next();
  };
  const inMode = (got, when) => got.mode === mode && (layer ? got.none : got.native) ? [] : [`${when}, full screen is ${JSON.stringify(got)}, not ${mode}`];
  const problems = [];
  await enter();
  problems.push(...inMode(await fullMode(), 'on entering'));
  const target = await page.evaluate(scene => {
    const {owner} = window.rgdPlain, pane = owner.querySelector(scene ? '.rgv-pane' : '.rgd-view:not([hidden]) .rgv-pane').getBoundingClientRect();
    const items = scene ? [...owner.querySelectorAll('.rgv-pane [data-rge-point]')] : [...owner.querySelectorAll('.rgd-view:not([hidden]) svg.rgd-svg a.rgd-node')].map(a => a.querySelector('.rgd-name,.rgd-label') || a);
    for (const item of items) {
      const r = item.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2;
      if (r.width && x > pane.left + 8 && x < pane.right - 8 && y > pane.top + 8 && y < pane.bottom - 8) return {x, y};
    }
    return null;
  }, scene);
  if (!target) return {checked: 0, problems: ['no box to press in full screen']};
  await press(page, target.x, target.y); await pause(page, 400); await next();
  const state = () => page.evaluate(scene => {
    const {owner} = window.rgdPlain, focus = document.activeElement;
    return {selected: scene ? owner.querySelector('.rgv-workspace').dataset.rgvContext === 'true' : !!owner.querySelector('.rgd-view:not([hidden]) [data-selected]'),
      full: !!(owner.matches('[data-rg-full]') || owner.querySelector('[data-rg-full]')), body: focus === document.body, inside: owner.contains(focus) && focus !== owner,
      focus: focus === document.body ? 'body' : `${focus?.localName}.${[...focus?.classList || []].join('.')}${focus?.getAttribute('aria-label') ? ` "${focus.getAttribute('aria-label')}"` : ''}`};
  }, scene);
  if (!(await state()).selected) return {checked: 0, problems: ['the press did not select']};
  // A point of the bar that is plain text or the bar itself, never a control.
  const plain = await page.evaluate(scene => {
    const {owner} = window.rgdPlain, bar = owner.querySelector(scene ? '.rge-scene-bar' : '.rgd-location'), r = bar.getBoundingClientRect();
    for (const fy of [.5, .25, .75]) for (let x = r.left + 2; x < r.right - 2; x += 4) {
      const y = r.top + r.height * fy, hit = document.elementFromPoint(x, y);
      if (hit && bar.contains(hit) && !hit.closest('a,button,summary,input,select,[tabindex],label')) return {x, y, what: hit.className || hit.localName};
    }
    return null;
  }, scene);
  if (!plain) return {checked: 0, problems: ['the bar has no plain point to press']};
  await press(page, plain.x, plain.y); await next();
  const pressed = await state();
  if (!pressed.body) problems.push(`a press on ${plain.what} did not leave focus on the page`);
  if (!pressed.selected || !pressed.full) problems.push(`a press on ${plain.what} changed the selection or full screen`);
  await page.keyboard.press('Escape'); await pause(page, 200); await next();
  const first = await state();
  if (first.selected) problems.push(`the first Escape after a press on ${plain.what} left the selection`);
  if (!first.full) problems.push(`the first Escape after a press on ${plain.what} left full screen`);
  else problems.push(...inMode(await fullMode(), 'after the first Escape'));
  if (!first.inside) problems.push(`the first Escape after a press on ${plain.what} left focus on ${first.focus}, outside the figure`);
  await page.keyboard.press('Escape');
  const leaves = () => page.waitForFunction(() => { const o = window.rgdPlain.owner; return !o.matches('[data-rg-full]') && !o.querySelector('[data-rg-full]') && !document.fullscreenElement; }, null, {timeout: 5000}).then(() => true, () => false);
  if (!await leaves()) problems.push('the second Escape did not leave full screen');
  if (scene) return {checked: 1, problems, measured: {plain, pressed, first}};
  // An open panel (the Key, or Text and settings with the display options) with focus moved to the page by
  // script, so no press outside closes it first.
  await enter();
  problems.push(...inMode(await fullMode(), 'on entering again'));
  const opened = await page.evaluate(() => {
    const {owner} = window.rgdPlain, shown = e => !!e?.checkVisibility();
    const key = [...owner.querySelectorAll('.rgd-key:not([data-rgd-idle]),.rgd-about')].find(shown);
    const more = owner.querySelector('.rgd-view:not([hidden]) .rgd-more > summary');
    const opener = key || (shown(more) ? more : null);
    if (!opener) return null;
    const panel = key ? document.getElementById(key.getAttribute('aria-controls')) : more.parentElement;
    const isOpen = () => key ? key.getAttribute('aria-expanded') === 'true' && !panel.hidden : panel.open;
    opener.click();
    const was = document.activeElement; was?.blur();
    window.rgdPlain.panel = {opener, isOpen};
    return {panel: key ? 'Key' : 'Text and settings', open: isOpen(), body: document.activeElement === document.body, was: was?.className || was?.localName || null};
  });
  if (!opened) problems.push('no panel to open in full screen');
  else {
    if (!opened.open) problems.push(`the panel did not open in full screen: ${JSON.stringify(opened)}`);
    if (!opened.body) problems.push(`focus did not move to the page with the panel open: ${JSON.stringify(opened)}`);
    await page.keyboard.press('Escape'); await pause(page, 200); await next();
    const closed = await page.evaluate(() => { const {owner, panel: {opener, isOpen}} = window.rgdPlain, focus = document.activeElement;
      return {open: isOpen(), inside: owner.contains(focus) && focus !== owner, focus: focus === opener ? 'opener' : focus?.className || focus?.localName || null}; });
    const full = await fullMode();
    if (closed.open) problems.push(`the first Escape with ${opened.panel} open and focus on the page left it open`);
    if (!full.mode) problems.push(`the first Escape with ${opened.panel} open and focus on the page left full screen`);
    else problems.push(...inMode(full, `after the Escape that closed ${opened.panel}`));
    if (!closed.inside) problems.push(`the Escape that closed ${opened.panel} left focus on ${closed.focus}, outside the figure`);
    await page.keyboard.press('Escape');
    if (!await leaves()) problems.push(`the Escape after ${opened.panel} closed did not leave full screen`);
    return {checked: 1, problems, measured: {plain, pressed, first, opened, closed}};
  }
  return {checked: 1, problems, measured: {plain, pressed, first, opened}};
}

// Shift+Enter, a double click or a double tap on a scene anchor asks for its full record. In a crowded frame,
// where an automatic card would cover the anchor's crop and the frame offers Show details instead, the record
// still opens, because the reader asked for it, and Back to summary takes focus.
export async function sceneFullRecordWhenCrowded(page, url, {via = 'Shift+Enter'} = {}) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rge-exploration .rgv-workspace'));
  const next = () => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  const marker = await page.evaluate(async () => {
    const root = document.querySelector('.rge-exploration'), ws = root.querySelector('.rgv-workspace');
    // The anchor's crop takes nearly the whole scene: no corner of the pane leaves it uncovered.
    const m = root.querySelector('.rgv-pane [data-rge-point]'), inspector = document.getElementById(m.hash.slice(1));
    const [w, h] = root.querySelector('[data-rge-canvas]').dataset.rgeCanvas.split(/[\s,]+/).map(Number);
    inspector.dataset.rgeCrop = `0 0 ${w} ${h}`;
    ws.scrollIntoView({block: 'start'}); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    // Magnified around the anchor, the crop fills the pane.
    root.querySelector('.rgv-viewport').regenViewport.restore({zoom: 8, center: m.dataset.rgePoint.split(/[\s,]+/).map(Number)});
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    window.rgeCrowd = {root, ws, m};
    const r = m.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2};
  });
  const problems = [];
  // The frame is crowded: a selection by a press offers Show details. The reader then asks for the record.
  await press(page, marker.x, marker.y); await pause(page, 400); await next();
  const offered = await page.evaluate(() => window.rgeCrowd.ws.dataset.rgvOffer || null);
  if (!offered) problems.push('the crowded selection opened an automatic card rather than offering Show details');
  if (via === 'Shift+Enter') {
    await page.evaluate(() => window.rgeCrowd.m.focus({preventScroll: true}));
    await page.keyboard.press('Shift+Enter');
  } else if (via === 'double click') await page.mouse.dblclick(marker.x, marker.y);
  else {
    const session = await page.context().newCDPSession(page);
    try {
      for (let i = 0; i < 2; i++) {
        await session.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{id: 1, x: marker.x, y: marker.y}]});
        await session.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
        if (!i) await pause(page, 120);
      }
    } finally { await session.detach(); }
  }
  await pause(page, 300); await next();
  const opened = await page.evaluate(() => {
    const {root, ws} = window.rgeCrowd, card = root.querySelector('.rgv-context-row'), record = card.querySelector('[data-rge-inspector][open]');
    const back = [...card.querySelectorAll('button')].find(b => b.textContent === 'Back to summary');
    return {offer: ws.dataset.rgvOffer || null, record: !!record?.checkVisibility(), back: !!back?.checkVisibility(), focus: !!back && document.activeElement === back};
  });
  if (opened.offer || !opened.record) problems.push(`${via} on a crowded anchor did not open its full record: ${JSON.stringify(opened)}`);
  if (!opened.back || !opened.focus) problems.push(`${via} did not focus Back to summary: ${JSON.stringify(opened)}`);
  return {checked: 1, problems, measured: opened};
}

// An anchor reached from outside the scene restores the camera saved with it, which can leave the anchor off
// screen; the camera then moves to reveal it. The card is placed for where the anchor ends up: it does not
// cover the anchor, and it is where the frame places it afresh for that camera. A camera that reveals the
// anchor's crop only by changing its scale (the scroll offsets held at the top left, the zoom eased from 1.25
// to 1) moves the crop on screen just the same, and the card follows it.
export async function sceneCardAfterReveal(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rge-exploration .rgv-workspace'));
  const problems = []; let checked = 0;
  for (const side of ['left', 'right', 'up', 'down']) {
    const result = await page.evaluate(async side => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      const root = document.querySelector('.rge-exploration'), ws = root.querySelector('.rgv-workspace'), host = root.querySelector('.rgv-viewport');
      const m = root.querySelector('.rgv-pane [data-rge-point]'), link = [...root.querySelectorAll(`a[data-rge-go="anchor"][href="${m.getAttribute('href')}"]`)].find(a => !host.contains(a));
      if (!link) return {problem: 'no link to the anchor outside the scene'};
      ws.scrollIntoView({block: 'start'}); await next();
      // Select by a press in the scene, which keeps the camera; zoom in and move the anchor off screen; close.
      m.click(); await next();
      const [px, py] = m.dataset.rgePoint.split(/[\s,]+/).map(Number), [w, h] = root.querySelector('[data-rge-canvas]').dataset.rgeCanvas.split(/[\s,]+/).map(Number);
      const away = {left: [px + w * .45, py], right: [px - w * .45, py], up: [px, py + h * .45], down: [px, py - h * .45]}[side];
      host.regenViewport.restore({zoom: 8, center: away.map((v, i) => Math.min(Math.max(v, 0), [w, h][i]))}); await next();
      const off = () => { const r = m.getBoundingClientRect(), p = host.getBoundingClientRect(); return r.right <= p.left || r.left >= p.right || r.bottom <= p.top || r.top >= p.bottom; };
      if (!off()) { root.querySelector('.rge-context .rgv-close').click(); await next(); return {skip: true}; }
      root.querySelector('.rge-context .rgv-close').click(); await next();
      link.click(); await next();
      const shown = () => {
        const r = m.getBoundingClientRect(), d = ws.querySelector('.rgv-context-row').getBoundingClientRect(), b = ws.querySelector('.rgv-show-details:not([hidden])')?.getBoundingClientRect();
        const cover = q => !!q && Math.min(q.right, r.right) - Math.max(q.left, r.left) > 1 && Math.min(q.bottom, r.bottom) - Math.max(q.top, r.top) > 1;
        return {open: ws.dataset.rgvContext === 'true', offer: ws.dataset.rgvOffer || null, shape: ws.dataset.rgvDockShape || null, x: ws.dataset.rgvDockX || null, y: ws.dataset.rgvDockY || null,
          size: [d.width, d.height].map(Math.round), covers: ws.dataset.rgvOffer === 'edge' ? cover(b) : ws.dataset.rgvOffer ? false : cover(d), off: off()};
      };
      const now = shown();
      host.regenViewport.refresh(); await next();
      const fresh = shown();
      root.querySelector('.rge-context .rgv-close').click(); await next();
      return {now, fresh};
    }, side);
    if (result.skip) continue;
    if (result.problem) { problems.push(result.problem); break; }
    checked++;
    const say = what => problems.push(`${side}: ${what} ${JSON.stringify(result)}`);
    if (!result.now.open || result.now.off) say('the anchor was not revealed with its card');
    if (result.now.covers) say('the card covers the revealed anchor');
    if (JSON.stringify(result.now) !== JSON.stringify(result.fresh)) say('the card is not where the frame places it afresh');
  }
  if (!checked && !problems.length) problems.push('no saved camera left the anchor off screen');
  const scaled = await sceneCardAfterScaleOnlyReveal(page);
  checked += scaled.checked; problems.push(...scaled.problems);
  return {checked, problems, measured: {scaled: scaled.measured}};
}

// The anchor's crop becomes a strip along one edge of the scene, as long as the scene; with the viewport matched to
// the scene's aspect ratio so neither axis recenters on zoom, a camera saved at zoom 1.25 in the top left corner
// shows only part of it, and revealing it eases the zoom to 1 with both scroll offsets 0 and screen translation
// unchanged within 0.5 CSS px. A strip whose card at the saved camera differs from the card the frame places afresh
// for the revealed one isolates the effective-scale comparison in reveal().
async function sceneCardAfterScaleOnlyReveal(page) {
  const strips = [];
  for (const edge of ['right', 'bottom', 'left', 'top']) for (const part of [.25, .4, .55, .7, .8, .9]) strips.push({edge, part});
  const measured = [], problems = [];
  let checked = 0;
  for (const strip of strips) {
    const result = await page.evaluate(async ({edge, part}) => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      const root = document.querySelector('.rge-exploration'), ws = root.querySelector('.rgv-workspace'), host = root.querySelector('.rgv-viewport'), camera = host.regenViewport;
      const surface = root.querySelector('[data-rge-canvas]');
      const m = root.querySelector('.rgv-pane [data-rge-point]'), inspector = document.getElementById(m.hash.slice(1));
      const link = [...root.querySelectorAll(`a[data-rge-go="anchor"][href="${m.getAttribute('href')}"]`)].find(a => !host.contains(a));
      const [w, h] = surface.dataset.rgeCanvas.split(/[\s,]+/).map(Number);
      const crop = {right: [w * (1 - part), 0, w * part, h], bottom: [0, h * (1 - part), w, h * part], left: [0, 0, w * part, h], top: [0, 0, w, h * part]}[edge];
      const original = inspector.dataset.rgeCrop, prevHeight = ws.style.height;
      inspector.dataset.rgeCrop = crop.join(' ');
      // Match the viewport's aspect ratio to the scene so the scaled drawing fills both axes at zoom 1 and 1.25,
      // keeping offset() at the fixed inset without recentering an undersized axis.
      ws.style.height = `${ws.offsetHeight + Math.round(host.clientWidth * h / w) - host.clientHeight}px`;
      await next();
      const close = async () => { root.querySelector('.rge-context .rgv-close').click(); await next(); };
      const pose = () => {
        const sr = surface.getBoundingClientRect(), hr = host.getBoundingClientRect(), s = camera.scale();
        const ox = sr.left - hr.left - host.clientLeft, oy = sr.top - hr.top - host.clientTop;
        const rect = [ox + crop[0] * s, oy + crop[1] * s, ox + (crop[0] + crop[2]) * s, oy + (crop[1] + crop[3]) * s];
        const clipped = rect[0] < -.5 || rect[1] < -.5 || rect[2] > host.clientWidth + .5 || rect[3] > host.clientHeight + .5;
        const fits = rect[0] >= -.5 && rect[1] >= -.5 && rect[2] <= host.clientWidth + .5 && rect[3] <= host.clientHeight + .5;
        return {scroll: [host.scrollLeft, host.scrollTop], origin: [sr.left - hr.left, sr.top - hr.top], zoom: camera.snapshot().zoom, scale: s,
          cropRect: rect.map(v => Math.round(v * 10) / 10), view: [host.clientWidth, host.clientHeight], clipped, fits};
      };
      const shown = () => {
        const r = ws.querySelector('.rgv-context-row').getBoundingClientRect();
        return {open: ws.dataset.rgvContext === 'true', offer: ws.dataset.rgvOffer || null, shape: ws.dataset.rgvDockShape || null, x: ws.dataset.rgvDockX || null, y: ws.dataset.rgvDockY || null, size: [r.width, r.height].map(Math.round)};
      };
      try {
        ws.scrollIntoView({block: 'start'}); await next();
        // Select by a press in the scene, which keeps the camera, and save a camera at the top left with the card
        // the frame places for it.
        m.click(); await next();
        camera.restore({zoom: 1.25, center: [0, 0]}); await next();
        await close(); m.click(); await next();
        const saved = {pose: pose(), card: shown()};
        await close();
        link.click(); await next();
        const revealed = {pose: pose(), card: shown()};
        camera.refresh(); await next();
        const fresh = shown();
        await close();
        return {edge, part, saved, revealed, fresh};
      } finally { inspector.dataset.rgeCrop = original; ws.style.height = prevHeight; await next(); }
    }, strip);
    const {saved, revealed} = result, still = p => p.scroll.every(v => v === 0);
    const shift = Math.hypot(revealed.pose.origin[0] - saved.pose.origin[0], revealed.pose.origin[1] - saved.pose.origin[1]);
    // Only a reveal by effective scale alone (screen translation unchanged within 0.5 CSS px) where the target crop
    // starts clipped outside the viewport and a stale placement would keep a different card.
    const scaleOnly = still(saved.pose) && still(revealed.pose) && shift <= .5 && saved.pose.clipped
      && saved.pose.zoom >= 1.25 - 1e-6 && Math.abs(revealed.pose.scale - saved.pose.scale) > 1e-6
      && Math.abs(revealed.pose.zoom - saved.pose.zoom) < .5;
    const telling = scaleOnly && JSON.stringify(saved.card) !== JSON.stringify(result.fresh);
    measured.push({...result, shift, scaleOnly, telling});
    if (!telling) continue;
    checked++;
    if (!revealed.card.open) problems.push(`scale only, ${strip.edge} ${strip.part}: the anchor was not revealed with its card ${JSON.stringify(result)}`);
    if (!revealed.pose.fits) problems.push(`scale only, ${strip.edge} ${strip.part}: the crop is still clipped outside the viewport after reveal ${JSON.stringify(result)}`);
    if (JSON.stringify(revealed.card) !== JSON.stringify(result.fresh)) problems.push(`scale only, ${strip.edge} ${strip.part}: the card stayed where the saved camera put it, not where the frame places it afresh ${JSON.stringify(result)}`);
    if (checked >= 2) break;
  }
  if (!checked) problems.push(`no saved camera at the top left revealed a crop by its scale alone with a card that moves: ${JSON.stringify(measured)}`);
  return {checked, problems, measured};
}

// A book generated from the Foundation graph and architectural overlay fixtures.
export async function repositoryBubbles(page, url) {
  await page.goto(url);
  const book = page.locator('.rgd-book[data-rgd-mounted]');
  const view = book.locator('.rgd-view:not([hidden])');
  const node = id => view.locator(`svg.rgd-svg a[data-node="${id}"]`);
  const inspector = view.locator('.rgd-focus-cue');
  const path = book.locator('.rgd-breadcrumbs');
  const camera = () => view.locator('.rgv-viewport').evaluate(host => host.regenViewport.snapshot());
  const focused = () => page.evaluate(() => document.activeElement.dataset.node);
  await node('group').waitFor();
  const home = await camera();
  await node('group').press('Enter');
  assert.equal(await path.isVisible(), true);
  assert.equal(await path.locator('li').count(), 2);
  assert.equal(await path.locator('a').evaluate(a => a.tabIndex), 0);
  assert.equal(await path.locator('[aria-current]').textContent(), 'Reading');
  await node('pkg').press('Shift+Enter');
  assert.equal(await inspector.isVisible(), true);
  assert.match(await inspector.innerText(), /17 bytes.*1 symbol/);
  assert.equal(await path.locator('li').count(), 2);
  await page.keyboard.press('Escape');
  assert.equal(await inspector.isVisible(), false);
  await page.keyboard.press('Escape');
  assert.equal(await focused(), 'group');
  assert.deepEqual(await camera(), home);
  await node('group').click();
  await node('pkg').press('Enter');
  await node('module').press('Shift+Enter');
  assert.match(await inspector.innerText(), /src\/lib\.rs.*SHA-256/s);
  assert.match(await inspector.innerText(), /fresh.*current 1c182f/s);
  await page.keyboard.press('Enter');
  assert.equal(await path.locator('li').count(), 4);
  const leaf = view.locator('a[data-node^="-s"]');
  await leaf.press('Enter');
  assert.match(await inspector.innerText(), /src\/lib\.rs:1/);
  await page.keyboard.press('Escape');
  await node('target').click();
  assert.match(await inspector.innerText(), /x86_64-unknown-linux-gnu/);
  await inspector.locator('.rgd-focus-relation').filter({hasText:'ReadsInput'}).click();
  assert.equal(await inspector.getAttribute('data-rgd-selected'), 'edge');
  assert.match(await inspector.innerText(), /target → module/);
  await page.keyboard.press('Alt+ArrowUp');
  assert.equal(await focused(), 'module');
  await page.keyboard.press('Backspace');
  assert.equal(await focused(), 'pkg');
  await node('pkg').press('Enter');
  await page.keyboard.press('Home');
  assert.equal(await path.isVisible(), false);
  assert.equal(await focused(), 'group');
  assert.deepEqual(await camera(), home);
  const wheel = (element, deltaY) => element.evaluate((el, deltaY) => {
    const rect = el.getBoundingClientRect();
    el.dispatchEvent(new WheelEvent('wheel', {bubbles:true,cancelable:true,deltaY,
      clientX:rect.left+rect.width/2,clientY:rect.top+rect.height/2}));
  }, deltaY);
  await wheel(node('group'), -140);
  const before = await camera();
  assert.ok(before.zoom > 1 && before.zoom < 2);
  await wheel(node('group'), -500);
  assert.equal(await path.locator('li').count(), 2);
  await wheel(view.locator('.rgv-viewport'), 200);
  assert.equal(await focused(), 'group');
  const after = await camera();
  assert.equal(after.zoom, before.zoom);
  assert.ok(after.center.every((v,i) => Math.abs(v - before.center[i]) < 2));
}
