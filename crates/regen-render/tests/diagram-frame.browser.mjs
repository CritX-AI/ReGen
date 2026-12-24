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
    const expectKey = assurance || styled;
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
      // The title keeps its left edge; its width follows the view's name.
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
    // A press on the drawing is announced once a double press can no longer follow (500 ms), so a listen
    // after a press waits that long.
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
    // Select an entry that has a child view where there is one, else the first box.
    const detail = childNodes[0] || view().querySelector('[data-detail-node]');
    const anchorOf = (v, id) => [...v.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].find(visible);
    const enter = anchorOf(view(), detail.dataset.detailNode);
    enter.focus(); once(await listen(async () => press(enter), 650), / selected\. Leads to \d+, comes from \d+\./, 'selection'); record(); await steady('selection');
    space().querySelector('.rgv-show-details:not([hidden])')?.click(); await frames();
    const action = view().querySelector('.rgd-focus-next a');
    if (!!childNodes[0] !== visible(action) || (action && visible(action) && !label(action).startsWith('Open '))) fail(book, 'inspector action');
    if (action && visible(action)) {
      const open = view().querySelector('.rgd-focus-next a').getBoundingClientRect(), cue = view().querySelector('.rgd-focus-cue').getBoundingClientRect();
      if (open.bottom > cue.bottom + .5) fail(book, 'Open is cut by the inspector');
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
    if (childNodes[0] && action) {
      // Every message the live region shows during the step is observed, so an overwrite is seen.
      once(await listen(async () => action.click()), /\. Level 2 of the path, \d+ box(es)?\.$/, 'into'); record(); await steady('detail view');
      if (document.activeElement !== book.querySelector('.rgd-view-picker>summary')) fail(book, 'into did not focus the title');
      const up = top.querySelector('.rgd-up');
      if (!visible(up) || up.tabIndex !== 0 || !label(up).startsWith('Up to ')) fail(book, 'Up to the parent view is not available at depth one');
      const deeper = [...view().querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
      if (deeper) {
        const second = anchorOf(view(), deeper.dataset.detailNode); press(second); await frames();
        once(await listen(async () => view().querySelector('.rgd-focus-next a').click()), /\. Level 3 of the path, \d+ box(es)?\.$/, 'into depth two'); await steady('depth two');
        const path = book.querySelectorAll('.rgd-breadcrumbs li');
        if (path.length !== 3 || book.querySelector('.rgd-breadcrumbs').closest('.rgd-menu-section').hidden) fail(book, `path at depth two has ${path.length} entries`);
        once(await listen(async () => up.click()), /\. Back at level 2\.$/, 'up'); record();
      }
      once(await listen(async () => up.click()), /\. Back at level 1\.$/, 'up to the first view'); await steady('up');
      const back = anchorOf(view(), detail.dataset.detailNode);
      if (document.activeElement !== back || !back.closest('[data-selected]')) fail(book, 'Up to the parent view did not return to the selected box entered through');
      if (visible(up)) fail(book, 'the arrow to a parent view shows at the first view');
      // Shift+Enter on a box with a detail view goes into it with one message, not a selection on the way.
      const entry = anchorOf(view(), detail.dataset.detailNode); entry.focus();
      once(await listen(async () => entry.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', shiftKey: true, bubbles: true, cancelable: true}))), /\. Level 2 of the path, \d+ box(es)?\.$/, 'Shift+Enter into the detail view');
      once(await listen(async () => up.click()), /\. Back at level 1\.$/, 'up after Shift+Enter'); await steady('up after Shift+Enter');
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
    const book = document.querySelector('.rgd-book[data-rgd-mounted] .rgd-frame:not(.rgd-case-frame)')?.closest('.rgd-book');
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

// With the inspector open, Tab reaches Close and the Open action after the drawing and before the bottom
// bar, and Shift+Tab walks the same controls back in reverse.
async function tabWithInspector(page) {
  const ready = await page.evaluate(async () => {
    const book = document.querySelector('.rgd-book[data-rgd-mounted] .rgd-frame:not(.rgd-case-frame)')?.closest('.rgd-book');
    if (!book) return false;
    const view = book.querySelector('.rgd-view:not([hidden])'), detail = [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]'));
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
        way?.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', shiftKey: true, bubbles: true, cancelable: true})); await next();
      }
      const view = book.querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
      // A selection shows Close details; two zoom steps show the minimap.
      const detail = view.querySelector('[data-detail-node]');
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
    // An inspector beside the drawing is kept clear; one below it sits right above the bottom bar, where a
    // bottom-bar control's name may cover its lower edge while the pointer rests there.
    const beside = c.closest('.rgv-workspace')?.dataset.rgvNarrow === 'false' || book.querySelector('.rgd-view:not([hidden]) .rgv-workspace')?.dataset.rgvNarrow === 'false';
    const dock = beside ? c.closest('.rgd-view')?.querySelector('.rgv-context-row')?.getBoundingClientRect() : null;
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
    assert.ok(at('Close details') >= 0 && at('Open ') > at('Close details') && at('Zoom out') > at('Open '), `inspector tab order ${walk.forward}`);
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
        view.querySelector('.rgd-focus-next a').click(); await next();
      }
      const text = frame.querySelector('.rgd-title-text'), box = text.getBoundingClientRect(), range = document.createRange();
      let shown = 0;
      for (let i = 1; i <= text.textContent.length; i++) { range.setStart(text.firstChild, 0); range.setEnd(text.firstChild, i); if (range.getBoundingClientRect().right <= box.right - (text.scrollWidth > text.clientWidth ? 12 : 0) + .5) shown = i; }
      results.push({depth, shown, length: text.textContent.length});
    }
    return results;
  });
}

// Selecting a box that has neighbours opens the inspector with its Open action whole and its first
// Leads to or Comes from row inside the visible list, without any resize: at rest, with a long
// description, in a short row frame, a short column frame and at the 880px column threshold.
// When the room under the heading is less than the Open action and one neighbour row (142px), the
// list may start under the fold: Open stays whole and the first row is reached by keyboard.
export async function inspectorShowsTheFirstNeighbour(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(async () => {
    const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const settle = async element => { for (let i = 0, last = ''; i < 30; i++) { await next(); const now = JSON.stringify(element.getBoundingClientRect()); if (now === last) break; last = now; } };
    const within = (a, b) => a.top >= b.top - .5 && a.bottom <= b.bottom + .5;
    const problems = []; let checked = 0;
    const scenarios = [['at rest', null, null, false], ['long description', null, null, true], ['short row frame', 390, 340, false], ['short column frame', 960, 340, false], ['880px column', 882, null, false]];
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      const view = book.querySelector('.rgd-view:not([hidden])');
      const edges = [...view.querySelectorAll('[data-detail-edge] pre code')].map(code => JSON.parse(code.textContent));
      const degree = new Map();
      for (const edge of edges) for (const end of [edge.from, edge.to]) if (end) degree.set(end, (degree.get(end) || 0) + 1);
      // The box with the most neighbours, preferring one that opens a detail view.
      const ids = [...degree.keys()].filter(id => view.querySelector(`[data-detail-node="${CSS.escape(id)}"]`));
      const child = id => !!view.querySelector(`[data-detail-node="${CSS.escape(id)}"] [data-rgd-child]`);
      ids.sort((a, b) => (child(b) - child(a)) || (degree.get(b) - degree.get(a)));
      const id = ids[0]; if (!id) continue;
      const slot = book.closest('.rgd-slot'), space = view.querySelector('.rgv-workspace');
      const detail = view.querySelector(`[data-detail-node="${CSS.escape(id)}"] > [data-rgd-description]`), original = detail?.textContent;
      for (const [name, width, height, long] of scenarios) {
        slot.style.width = width ? `${width}px` : ''; slot.style.maxWidth = width ? 'none' : '';
        space.style.height = height ? `${height}px` : '';
        if (detail) detail.textContent = long ? `${original} `.repeat(30) : original;
        book.scrollIntoView({block: 'center'}); await next();
        const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].find(a => a.checkVisibility());
        anchor.scrollIntoView({block:'nearest',inline:'nearest'}); await next();
        anchor.dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true, view: window, detail: 1}));
        const cue = view.querySelector('.rgd-focus-cue'), card = cue.closest('.rgv-context-row'), first = card.getBoundingClientRect();
        for (let frame=0; frame<3; frame++) {
          await new Promise(r=>requestAnimationFrame(r)); const r=card.getBoundingClientRect();
          if (['x','y','width','height'].some(k=>Math.abs(first[k]-r[k])>1)) {
            problems.push(`${book.id} ${id} (${name}): placement changed after the first frame`); break;
          }
        }
        space.querySelector('.rgv-show-details:not([hidden])')?.click(); await settle(cue);
        const list = view.querySelector('.rgd-focus-links'), row = view.querySelector('.rgd-focus-relations section:not([hidden]) li'), open = view.querySelector('.rgd-focus-next:not([hidden]) a');
        const c = cue.getBoundingClientRect(), say = what => problems.push(`${book.id} ${id} (${name}): ${what}`);
        // A view whose reader options keep the inspector closed has nothing to check here.
        if (cue.hidden) { view.querySelector('[data-rgd-action="clear"]')?.click(); await next(); continue; }
        checked++;
        if (child(id) && !open) say('Open is missing for a box with a detail view');
        // Where the inspector keeps to the room the selected box leaves, smaller than its smallest size, the box
        // stays uncovered and the heading whole; Open and the rows scroll into that room.
        const dock = view.querySelector('.rgv-context-row').getBoundingClientRect(), least = +(view.querySelector('.rgv-separator')?.dataset.rgvMin || 0);
        const capped = space.style.getPropertyValue('--rgv-dock-cap') && (space.dataset.rgvDockShape === 'row' ? dock.height : dock.width) < least - 1;
        if (capped) {
          const b = anchor.getBoundingClientRect(), h = view.querySelector('.rgd-focus-heading>strong').getBoundingClientRect();
          if (Math.min(dock.right, b.right) - Math.max(dock.left, b.left) > 1 && Math.min(dock.bottom, b.bottom) - Math.max(dock.top, b.top) > 1) say('the inspector covers the selected box');
          if (!within(h, c)) say('the heading is not whole');
          if (open) open.focus();
        }
        if (!capped && open && !within(open.getBoundingClientRect(), c)) say('Open is not whole');
        if (!row) { say('no neighbour row'); continue; }
        // The room under the heading holds the Open action (58px) and one neighbour row with its heading (84px).
        const room = view.querySelector('.rgd-focus-columns').getBoundingClientRect().height, need = (open ? 58 : 0) + 84;
        if (room >= need) { if (!within(row.getBoundingClientRect(), list.getBoundingClientRect()) || !within(row.getBoundingClientRect(), c)) say(`first row outside the visible list with ${Math.round(room)}px under the heading`); }
        else {
          const link = row.querySelector('a'); link.focus(); await next();
          const l = list.getBoundingClientRect(), q = link.getBoundingClientRect();
          if (document.activeElement !== link || !(q.top < l.bottom && q.bottom > l.top) || l.height < 1) say(`first row not reachable by keyboard with ${Math.round(room)}px under the heading`);
          const x = (q.left + q.right) / 2, y = (Math.max(q.top,l.top,c.top) + Math.min(q.bottom,l.bottom,c.bottom)) / 2;
          if (!link.contains(document.elementFromPoint(x,y))) say('first neighbour is not reachable by pointer');
        }
        if (!anchor.getBoundingClientRect().height || anchor.getBoundingClientRect().bottom < view.querySelector('.rgv-pane').getBoundingClientRect().top) say('the selected box left the drawing');
        view.querySelector('[data-rgd-action="clear"]')?.click(); await next();
      }
      slot.style.width = slot.style.maxWidth = space.style.height = ''; if (detail) detail.textContent = original;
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
        ...(view.querySelector('.rgd-about') ? ['one-view Key'] : []), 'Text and settings', ...(leaf ? ['complete source'] : []), ...(cited ? ['digest'] : [])];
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

// The inspector at the smallest dock its separator allows, in narrow (390px) and wide (960px) frames:
// plain, with a wrapped Open label, with many neighbours, each reached by a real drag; then by real keys with a
// wrapped Open in a workspace just tall enough for the drawing (120px) and that dock, where the separator's
// minimum is the one it reports (aria-valuemin), shrinking stops there and the next step closes the dock.
// Open is required where the box has a detail view and must be whole; real Tab from Open reaches the first
// neighbour, which is then inside the visible panel. In a row frame too short for both, the inspector covers
// the drawing (data-rgv-dock-over) and the same holds there.
export async function inspectorAtSmallestDock(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const problems = []; let checked = 0;
  const shapes = new Set();
  const variants = [[390, 'plain'], [390, 'wrapped Open'], [390, 'many neighbours'], [390, 'short, wrapped Open, keys'], [390, 'too short, wrapped Open'],
    [960, 'plain'], [960, 'wrapped Open'], [960, 'many neighbours'], [960, 'short, wrapped Open, keys']];
  const next = () => page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  for (const [width, variant] of variants) {
    const setup = await page.evaluate(async ({width, variant}) => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
        book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
        const view = book.querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
        const nodes = [...view.querySelectorAll('[data-detail-node]')].filter(n => n.querySelector('[data-rgd-child]'));
        const edges = [...view.querySelectorAll('[data-detail-edge] pre code')].map(code => JSON.parse(code.textContent));
        const degree = id => edges.filter(e => e.from === id || e.to === id).length;
        const id = nodes.map(n => n.dataset.detailNode).filter(id => degree(id)).sort((a, b) => degree(b) - degree(a))[0];
        if (!id) continue;
        const slot = book.closest('.rgd-slot'); slot.style.width = `${width}px`; slot.style.maxWidth = 'none';
        book.scrollIntoView({block: 'center'}); await next();
        const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(id)}"]`)].find(a => a.checkVisibility());
        anchor.dispatchEvent(new MouseEvent('click', {bubbles: true, cancelable: true, view: window, detail: 1})); await next(); await next();
        const open = view.querySelector('.rgd-focus-next:not([hidden]) a'), first = view.querySelector('.rgd-focus-relations section:not([hidden]) li');
        if (variant.includes('wrapped Open') && open) open.firstChild.textContent = `Open ${'a long detail view title '.repeat(4)}`;
        if (variant === 'many neighbours' && first) for (let i = 0; i < 24; i++) first.parentElement.append(first.cloneNode(true));
        await next(); await next();
        const grip = view.querySelector('.rgv-separator'), narrow = space.dataset.rgvNarrow === 'true', bar = space.querySelector(':scope>.rgv-tools').offsetHeight;
        // A workspace just tall enough for a 120px drawing beside the smallest dock, or too short for both.
        if (variant.startsWith('short')) { space.style.height = `${narrow ? +grip.dataset.rgvMin + bar + 124 : 340}px`; await next(); await next(); }
        if (variant.startsWith('too short')) { space.style.height = '300px'; await next(); await next(); }
        space.querySelector('.rgv-show-details:not([hidden])')?.click(); await next();
        const dock = view.querySelector('.rgv-context-row'), g = grip.getBoundingClientRect(), d = dock.getBoundingClientRect();
        // Even a wide frame can place a row above the selection. Measure the axis of the placed grip.
        const row = g.width > g.height, min = +grip.dataset.rgvMin;
        return {book: book.id, id, narrow, row, orientation: grip.getAttribute('aria-orientation'), min, valuemin: +grip.getAttribute('aria-valuemin'), max: +grip.getAttribute('aria-valuemax'), now: +grip.getAttribute('aria-valuenow'), over: row && view.querySelector('.rgv-pane').clientHeight - 120 < min, edge: space.dataset.rgvDockSide, capped: !!space.style.getPropertyValue('--rgv-dock-cap'),
          size: row ? d.height : d.width, x: g.left + g.width / 2, y: g.top + g.height / 2, hasOpen: !!open};
      }
      return null;
    }, {width, variant});
    if (!setup) { problems.push(`${width}px ${variant}: no box with a detail view and neighbours`); continue; }
    const shape = setup.row ? 'row' : 'column';
    const say = what => problems.push(`${setup.book} ${setup.id} (${width}px, ${shape}, ${variant}): ${what}`);
    if ((width === 390) !== setup.narrow) say('unexpected frame width class');
    if (setup.orientation !== (setup.row ? 'horizontal' : 'vertical')) say('separator orientation does not match the grip');
    if (!setup.hasOpen) { say('Open is missing for a box with a detail view'); continue; }
    if (setup.valuemin !== Math.min(setup.min,Math.round(setup.size)) || setup.now < setup.valuemin || setup.now > setup.max) say(`invalid separator range ${setup.valuemin} <= ${setup.now} <= ${setup.max}`);
    if (variant.startsWith('too short') && !setup.over && !setup.capped) say('short-frame fixture did not exercise constrained placement');
    // The dock lies over the drawing's edge that leaves the box in view; the arrow and the drag pointing out
    // of the drawing shrink it.
    const away = ['left', 'top'].includes(setup.edge) ? -1 : 1;
    const keys = variant.endsWith('keys'), shrink = setup.row ? (away > 0 ? 'ArrowDown' : 'ArrowUp') : (away > 0 ? 'ArrowRight' : 'ArrowLeft');
    if (keys) {
      // Real keys on the focused separator, 16px a step, until the dock stops at its minimum.
      await page.evaluate(book => document.getElementById(book).querySelector('.rgd-view:not([hidden]) .rgv-separator').focus(), setup.book);
      // A dock that opened smaller than its smallest size, beside the selected box, takes that size on Home.
      if (setup.size < setup.min - .5) await page.keyboard.press('Home');
      for (let i = 0; i < 80; i++) {
        const size = await page.evaluate(({book, row}) => { const d = document.getElementById(book).querySelector('.rgd-view:not([hidden]) .rgv-context-row').getBoundingClientRect(); return row ? d.height : d.width; }, setup);
        if (size <= setup.min + .5) break;
        await page.keyboard.press(shrink);
      }
      await next();
    } else if (!setup.over) {
      // Drag the grip by exactly the distance to the minimum, in small steps.
      const shift = Math.floor(setup.size - setup.min) * away, steps = 8;
      await page.mouse.move(setup.x, setup.y); await page.mouse.down();
      for (let i = 1; i <= steps; i++) await page.mouse.move(setup.x + (setup.row ? 0 : shift * i / steps), setup.y + (setup.row ? shift * i / steps : 0));
      await page.mouse.up();
    }
    const after = await page.evaluate(async ({book, min, row, over}) => {
      const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); await next(); await next();
      const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])');
      const cue = view.querySelector('.rgd-focus-cue'), dock = view.querySelector('.rgv-context-row'), columns = view.querySelector('.rgd-focus-columns');
      const open = view.querySelector('.rgd-focus-next:not([hidden]) a'), pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const d = dock.getBoundingClientRect(), size = row ? d.height : d.width;
      const within = (a, b) => a.top >= b.top - .5 && a.bottom <= b.bottom + .5 && a.left >= b.left - .5 && a.right <= b.right + .5;
      const out = [];
      if (cue.hidden) out.push('the inspector closed'); else {
        if (!over && Math.abs(size - min) > 2) out.push(`dock is ${Math.round(size)}px, not its minimum ${Math.round(min)}px`);
        const reported = +dock.querySelector('.rgv-separator').getAttribute('aria-valuenow');
        if (reported !== Math.round(size)) out.push(`separator reports ${reported}px for a ${size}px dock`);
        if (!over && row && pane.height - d.height < 119.5) out.push(`the dock leaves ${Math.round(pane.height - d.height)}px of the drawing uncovered`);
        // Below its smallest size, beside the selected box, Open may scroll into the panel's room with the rows.
        const below = size < min - 1 && !!dock.closest('.rgv-workspace').style.getPropertyValue('--rgv-dock-cap');
        if (!open || !below && (!within(open.getBoundingClientRect(), columns.getBoundingClientRect()) || !within(open.getBoundingClientRect(), cue.getBoundingClientRect()))) out.push('Open is not whole');
        open?.focus();
      }
      return out;
    }, setup);
    after.forEach(say); if (after.length) continue;
    if (!setup.over) shapes.add(shape);
    checked++;
    // Real Tab from Open, then perhaps past the evidence links, to the first neighbour.
    let reached = null;
    for (let i = 0; i < 4 && !reached; i++) {
      await page.keyboard.press('Tab');
      reached = await page.evaluate(book => {
        const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'), a = document.activeElement;
        const first = view.querySelector('.rgd-focus-relations section:not([hidden]) li a');
        if (!view.contains(a) || !a.closest('.rgd-focus-cue')) return 'left the inspector';
        if (a !== first) return null;
        const r = a.getBoundingClientRect(), list = view.querySelector('.rgd-focus-links').getBoundingClientRect(), cols = view.querySelector('.rgd-focus-columns').getBoundingClientRect();
        const inside = b => r.top >= b.top - 1 && r.bottom <= b.bottom + 1;
        return inside(list) && inside(cols) ? 'visible' : `not scrolled into view (row ${Math.round(r.top)} to ${Math.round(r.bottom)}, list ${Math.round(list.top)} to ${Math.round(list.bottom)}, panel ${Math.round(cols.top)} to ${Math.round(cols.bottom)})`;
      }, setup.book);
    }
    if (reached !== 'visible') say(`first neighbour by Tab: ${reached || 'not reached'}`);
    if (keys) {
      // At the minimum, one more step closes the dock.
      await page.evaluate(book => document.getElementById(book).querySelector('.rgd-view:not([hidden]) .rgv-separator').focus(), setup.book);
      await page.keyboard.press(shrink); await next();
      const closed = await page.evaluate(book => { const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'); return view.querySelector('.rgd-focus-cue').hidden || view.querySelector('.rgv-workspace').dataset.rgvContext === 'false'; }, setup.book);
      if (!closed) say('one step below the minimum did not close the dock');
    }
    await page.goto(url); await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  }
  for (const shape of ['row', 'column']) if (!shapes.has(shape)) problems.push(`no ${shape} dock resized to its minimum`);
  return {checked, problems};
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
    assert.ok(!target.selected, 'the touch pair starts on an unselected box');
    const session = await page.context().newCDPSession(page);
    const tap = async ({x,y}) => { await session.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{id: 0,x,y}]}); await session.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []}); };
    try { await tap(target); await tap(target); }
    finally { await session.detach?.(); }
  } else if (page.mouse.dblclick) await page.mouse.dblclick(target.x, target.y);
  else { await page.mouse.move(target.x, target.y); await page.mouse.down(); await page.mouse.up(); await page.mouse.down(); await page.mouse.up(); }
  await pause(900);
  const after = await page.evaluate(({book, view}) => ({heard: window.rgdHeard, taps: window.rgdTaps, shown: document.getElementById(book).querySelector('.rgd-view:not([hidden])').id, from: view}), target);
  const problems = [];
  // A double tap is two taps within 400 ms; a driver that cannot deliver them that fast has not made one.
  if (touch && after.taps.map(t => t[0]).join() !== 'pointerdown,pointerup,pointerdown,pointerup') return {checked: 0, skipped: `incomplete touch sequence ${JSON.stringify(after.taps)}`, problems};
  if (touch && after.taps[2][1] - after.taps[1][1] >= 400) return {checked: 0, skipped: 'the second contact started at least 400 ms after release', problems};
  if (after.shown === after.from) problems.push(`a double ${touch ? 'tap' : 'click'} did not go into the detail view`);
  // Each action says one thing: the first press its selection, the double press the view, which the region
  // then holds.
  const view = /\. Level 2 of the path, \d+ box(es)?\.$/, chosen = / selected\. Leads to \d+, comes from \d+\./;
  if (after.heard.length !== 2 || !chosen.test(after.heard[0]) || !view.test(after.heard[1])) problems.push(`a double ${touch ? 'tap' : 'click'} said ${JSON.stringify(after.heard)}`);
  return {checked: 1, problems};
}

// Interrupted and multi-contact taps on the unmodified drawing.
export async function tapsThatAreNotADoubleTap(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  const session = await page.context().newCDPSession(page);
  const send = (type, touchPoints) => session.send('Input.dispatchTouchEvent', {type, touchPoints});
  const pause = ms => page.evaluate(ms => new Promise(r => setTimeout(r, ms)), ms);
  // Each interruption starts on a visible box with a child view.
  const setup = () => page.evaluate(() => {
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click();
      const view = book.querySelector('.rgd-view:not([hidden])'); view.querySelector('.rgv-pane').scrollIntoView({block: 'center'});
      const pane = view.querySelector('.rgv-pane').getBoundingClientRect();
      const boxes = [...view.querySelectorAll('svg.rgd-svg a.rgd-node')].filter(a => { const r = a.getBoundingClientRect(); return a.checkVisibility() && r.width > 12 && r.left >= pane.left && r.right <= pane.right && r.top >= pane.top && r.bottom <= pane.bottom; });
      const child = boxes.find(a => view.querySelector(`[data-detail-node="${CSS.escape(a.dataset.node)}"] [data-rgd-child]`));
      if (!child) continue;
      const centre = a => { const r = a.getBoundingClientRect(); return {x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), edge: Math.round(r.right - 2), mid: Math.round(r.top + r.height / 2)}; };
      return {book: book.id, view: view.id, a: centre(child), aNode: child.dataset.node};
    }
    return null;
  });
  const state = s => page.evaluate(({book, view}) => { const b = document.getElementById(book), v = b.querySelector('.rgd-view:not([hidden])');
    return {shown: v.id, from: view, selected: v.querySelector('[data-detail-node][data-selected]')?.dataset.detailNode || null}; }, s);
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
    if (now.shown !== now.from) problems.push(`${name}: went into a detail view`);
    if (expected && now.selected !== s.aNode) problems.push(`${name}: ${now.selected ?? 'nothing'} is selected, not ${s.aNode}`);
    results.push(`${name}: ${now.shown === now.from ? 'stayed' : 'went in'}, selected ${now.selected ?? 'nothing'}`);
  }
  await session.detach?.();
  return {results, problems};
}

// A double click whose second click comes 550 or 900 ms after the first, as on a system with a slower double-
// click setting (Chromium: the second press carries click count 2, the browser's own report of a double
// click). The first click says its selection, the second the view, and the region then holds the view; in full
// screen (the form named) the accessibility tree holds that status. In Firefox the engine decides by its own
// interval: two clicks that far apart are two single clicks, each saying one thing.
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
  const problems = [], chosen = / selected\. Leads to \d+, comes from \d+\./, level = /\. Level 2 of the path, \d+ box(es)?\.$/;
  if (full && after.mode !== full) problems.push(`not in ${full} full screen (${after.mode})`);
  if (gecko) {
    // Two single clicks: the first says its selection; the second says what it hit (the box again, the canvas
    // where the first click's selection moved the box away, which clears the selection, or nothing where it
    // moved the page under the pointer), never a view.
    if (after.went || !after.heard.length || after.heard.length > 2 || !chosen.test(after.heard[0]) || (after.heard.length === 2 && !(chosen.test(after.heard[1]) || after.heard[1] === 'Selection cleared.'))) problems.push(`two clicks ${gap} ms apart said ${JSON.stringify(after.heard)}${after.went ? ' and went into the view' : ''}`);
  } else {
    if (!after.went || after.heard.length !== 2 || !chosen.test(after.heard[0]) || !level.test(after.heard[1]) || after.region !== after.heard[1]) problems.push(`a double click ${gap} ms apart said ${JSON.stringify(after.heard)}${after.went ? '' : ' and stayed'}`);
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
        const detail = step === 'a view change' ? [...view.querySelectorAll('[data-detail-node]')].find(d => d.querySelector('[data-rgd-child]')) : view.querySelector('[data-detail-node]');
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
      const longest = [...view.querySelectorAll('[data-detail-node]')].sort((x, y) => (y.querySelector('summary')?.textContent.length || 0) - (x.querySelector('summary')?.textContent.length || 0))[0];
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

// The dock over the drawing's bottom edge leaves 120px of the drawing uncovered at every size the separator
// allows, at the default size and at End, in frames of several heights; where that cannot hold the inspector
// covers the drawing or keeps to the room beside the selected box (whose own checks are above). A column beside the drawing keeps 16rem of the page's root font size, also when a host changes it.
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
        const detail = view.querySelector('[data-detail-node]'); if (!detail) continue;
        const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
        if (!anchor) continue;
        anchor.focus(); anchor.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})); await next(); await next();
        if (view.querySelector('.rgd-focus-cue').hidden) continue;
        space.querySelector('.rgv-show-details:not([hidden])')?.click(); await next();
        // The dock lies over the drawing: what it leaves uncovered is the drawing the reader keeps.
        const paneHeight = view.querySelector('.rgv-pane').clientHeight;
        return {book: book.id, room: paneHeight - +view.querySelector('.rgv-separator').dataset.rgvMin >= 120,
          pane: paneHeight - view.querySelector('.rgv-context-row').getBoundingClientRect().height};
      }
      return null;
    }, height);
    if (!setup) continue;
    checked++;
    const say = what => problems.push(`${setup.book} at a 390 x ${height}px frame: ${what}`);
    if (setup.room && setup.pane < 119.5) say(`the default dock leaves the drawing ${Math.round(setup.pane)}px`);
    await page.evaluate(book => document.getElementById(book).querySelector('.rgd-view:not([hidden]) .rgv-separator').focus(), setup.book);
    await page.keyboard.press('End');
    const pane = await page.evaluate(async book => { await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'); return view.querySelector('.rgv-pane').getBoundingClientRect().height - view.querySelector('.rgv-context-row').getBoundingClientRect().height; }, setup.book);
    if (setup.room && pane < 119.5) say(`End leaves the drawing ${Math.round(pane)}px`);
    const contained = await page.evaluate(async book => {
      const view = document.getElementById(book).querySelector('.rgd-view:not([hidden])'), space = view.querySelector('.rgv-workspace');
      space.style.height = '180px'; space.scrollIntoView({block:'center'});
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const d = view.querySelector('.rgv-context-row').getBoundingClientRect(), p = view.querySelector('.rgv-pane').getBoundingClientRect(), bar = space.querySelector('.rgv-tools').getBoundingClientRect();
      const close = view.querySelector('.rgv-close'), c = close.getBoundingClientRect();
      close.focus({preventScroll:true});
      return d.top >= p.top-1 && d.bottom <= Math.min(p.bottom,bar.top)+1 && close === document.activeElement && close.contains(document.elementFromPoint(c.x+c.width/2,c.y+c.height/2));
    }, setup.book);
    if (!contained) say('after End and a host height reduction the card or its Close target is clipped');
    await page.goto(url); await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  }
  // The column's minimum follows the root font size.
  const column = await page.evaluate(async () => {
    const next = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    document.documentElement.style.fontSize = '20px';
    for (const book of document.querySelectorAll('.rgd-book[data-rgd-mounted]:not([data-rgd-preview])')) {
      book.querySelector('[data-case-control="Diagram"]')?.click(); await next();
      const view = book.querySelector('.rgd-view:not([hidden])'), slot = book.closest('.rgd-slot');
      slot.style.width = '1200px'; slot.style.maxWidth = 'none'; book.scrollIntoView({block: 'center'}); await next();
      const detail = view.querySelector('[data-detail-node]'); if (!detail) continue;
      const anchor = [...view.querySelectorAll(`svg.rgd-svg a.rgd-node[data-node="${CSS.escape(detail.dataset.detailNode)}"]`)].find(a => a.checkVisibility());
      if (!anchor) continue;
      anchor.focus(); anchor.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true})); await next(); await next();
      view.querySelector('.rgv-show-details:not([hidden])')?.click(); await next();
      const grip = view.querySelector('.rgv-separator');
      // The panel may take a row's shape in a wide frame; the column's minimum is checked where it is a column.
      if (view.querySelector('.rgv-workspace').dataset.rgvNarrow !== 'false' || !grip || grip.getAttribute('aria-orientation') !== 'vertical') continue;
      grip.focus(); grip.dispatchEvent(new KeyboardEvent('keydown',{key:'Home',bubbles:true,cancelable:true}));
      return {book: book.id, width: grip.parentElement.getBoundingClientRect().width, valuemin: +grip.getAttribute('aria-valuemin')};
    }
    return null;
  });
  if (column && (Math.abs(column.width - 320) > 1 || column.valuemin !== 320)) problems.push(`${column.book}: at Home the column is ${column.width}px (reported minimum ${column.valuemin}), not 320px`);
  return {checked, column: !!column, problems};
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
async function closeBoxes(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => document.querySelector('.rgd-book[data-rgd-mounted]'));
  return page.evaluate(() => {
    const book = document.querySelector('.rgd-book[data-rgd-mounted]'), view = book.querySelector('.rgd-view:not([hidden])');
    const child = view.querySelector('[data-detail-node]:has([data-rgd-child])');
    const other = [...view.querySelectorAll('[data-detail-node]')].find(d => d !== child);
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
    return {book:book.id,view:view.id,child:child.querySelector('[data-rgd-child]').hash.slice(1),
      first:child.dataset.detailNode,second:other.dataset.detailNode,a,b};
  });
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
      return {first,second,shown:document.getElementById(f.book).querySelector('.rgd-view:not([hidden])').id,more:v.querySelector('.rgd-more').open};
    },{f,which});
    assert.deepEqual(result,{first:which==='empty'?null:f.first,second:f.second,shown:['empty','far'].includes(which)?f.view:f.child,more:false},which);
  }
}

export async function tapBoundaries(page,url) {
  for (const [gap,interrupt] of [[398,null],[399,null],[400,null],[401,null],[100,'outside'],[100,'key'],[100,'wheel'],[100,'scroll']]) {
    const f = await closeBoxes(page,url);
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
    return {first,selected,initiallyOpen,second,opened:record.closest('.rgd-source-records').open && view.querySelector('.rgd-more').open && location.hash === `#${record.id}`};
  },touch);
  assert.deepEqual(result,{first:true,selected:true,initiallyOpen:false,second:true,opened:true});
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

// Selecting a box, and opening or closing its inspector, changes neither the position nor the size of the
// drawing. In each book of the page (an assurance case in Diagram), inline or in full screen, at the page's
// width: the visible box nearest the inline end that has a neighbour (where a dock beside the drawing would
// open) and the visible box farthest from it are measured, the first is selected by a real press at the
// centre of its name, and both are measured again; then Close details is pressed at its centre and both are
// measured a third time. A shift of more than one CSS pixel on any edge fails. The box pressed must still be
// under the pointer, the inspector must not cover it, and the page must not scroll in either direction.
// With `escape` the inspector is closed by Escape instead, and Close details must be whole and hit at its
// centre: the one obvious way back to the drawing.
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
      const anchors = [...view.querySelectorAll('svg.rgd-svg a.rgd-node[data-node]')].filter(a => a.checkVisibility() && inside(a));
      if (!anchors.length) return null;
      const linked = anchors.filter(a => degree(a.dataset.node)), byEnd = (linked.length ? linked : anchors).sort((a, b) => b.getBoundingClientRect().right - a.getBoundingClientRect().right);
      const pressed = byEnd[0], far = anchors.sort((a, b) => a.getBoundingClientRect().left - b.getBoundingClientRect().left)[0];
      window.rgdKeeps = {pressed, far, view};
      const label = pressed.querySelector('.rgd-name,.rgd-label') || pressed, r = label.getBoundingClientRect();
      return {node: pressed.dataset.node, far: far.dataset.node, x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2), width: Math.round(view.querySelector('.rgv-workspace').clientWidth)};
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
    if (shift(before.pressed, selected.pressed) > 1) say(`selecting moved the pressed box by ${shift(before.pressed, selected.pressed).toFixed(1)}px`);
    if (shift(before.far, selected.far) > 1) say(`selecting moved ${target.far} by ${shift(before.far, selected.far).toFixed(1)}px`);
    if (shift(before.pane, selected.pane) > 1) say('selecting resized the drawing\'s pane');
    if (shift(before.scroll, selected.scroll) > 1) say('selecting scrolled the page');
    if (selected.under !== target.node) say(`after selecting, ${selected.under || 'no box'} is under the pointer`);
    if (selected.covered) say('the inspector covers the selected box');
    if (selected.neighboursCovered) say('the automatically opened inspector covers a direct neighbour');
    if (selected.wide || before.wide) say('the page scrolls horizontally');
    if (!selected.open) { measured.push({id, node: target.node, full, before, selected}); continue; }
    const offer = await page.evaluate(()=>window.rgdKeeps.view.querySelector('.rgv-workspace').dataset.rgvOffer || null);
    if (offer==='edge' && !await page.evaluate(()=>{
      const b=window.rgdKeeps.view.querySelector('.rgv-show-details'), r=b.getBoundingClientRect(), range=document.createRange();
      range.selectNodeContents(b); const text=range.getBoundingClientRect();
      return text.top>=r.top && text.bottom<=r.bottom && text.left>=r.left && text.right<=r.right && b.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
    })) say('Show details is clipped or cannot be hit');
    if (offer) {
      if (full && await page.evaluate(()=>!!navigator.keyboard?.lock || !!document.querySelector('[data-rg-full="layer"]'))) {
        await page.keyboard.press('Escape'); await next();
        const cleared = await sample();
        if (cleared.selected || shift(before.pressed,cleared.pressed)>1 || !await page.evaluate(()=>!!document.querySelector('[data-rg-full]'))) say('Escape on Show details changed the camera or left full screen instead of clearing the selection');
        await press(page,target.x,target.y); await next();
      }
      if (offer === 'options') {
        await page.evaluate(()=>{const v=window.rgdKeeps.view; v.querySelector('.rgd-more>summary').click(); v.querySelector('.rgv-options>summary').click();});
      }
      const button = page.locator('.rgd-view:not([hidden]) .rgv-show-details').filter({visible:true}).first();
      if (escape) await button.press('Enter'); else await button.click();
      await next();
      if (!await page.evaluate(()=>window.rgdKeeps.view.querySelector('.rgv-close').checkVisibility())) say('Show details did not open the inspector');
    }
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
    if (shift(before.pressed, closed.pressed) > 1) say(`closing moved the pressed box by ${shift(before.pressed, closed.pressed).toFixed(1)}px`);
    if (shift(before.far, closed.far) > 1) say(`closing moved ${target.far} by ${shift(before.far, closed.far).toFixed(1)}px`);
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

// A card placed while an inline figure of ordinary height is partly scrolled off the window lies in the part on
// screen. Once the article brings the whole figure back, the card returns to the pane's own edge: the pane inset
// is the one a selection in the whole figure gets, and the placement is the one the frame chooses afresh. The
// reader's focus stays on the selected box throughout, so nothing holds the card where it was. The same holds
// when the reader has moved focus to Zoom in on the toolbar and turns the wheel over the article: only the scroll
// that reveals a control reached by Tab keeps the card in place.
function isTransportClosed(page, err) {
  if (typeof page.isClosed === 'function') return page.isClosed();
  const msg = String(err?.message || err || '');
  return /^(no such window|invalid session id):/.test(msg) || err?.cause?.code === 'ECONNREFUSED';
}

export async function paneInsetAfterScrolling(page, url) {
  await page.goto(url);
  const mounted = await page.evaluate((ms = 1500) => new Promise(resolve => {
    const deadline = performance.now() + ms;
    let settled = false, timer = 0;
    const finish = value => {
      if (settled) return;
      settled = true;
      if (timer) {
        const id = timer;
        timer = 0;
        try { clearTimeout(id); } catch {}
      }
      resolve(value);
    };
    const check = () => {
      if (settled) return;
      timer = 0;
      const remaining = deadline - performance.now();
      if (remaining <= 0) {
        finish({timedOut: true, timeoutStage: 'outer_mount'});
        return;
      }
      if (document.querySelector('.rgd-book[data-rgd-mounted]')) {
        finish({timedOut: false, timeoutStage: null});
        return;
      }
      timer = setTimeout(check, Math.min(25, Math.max(1, Math.ceil(remaining))));
    };
    check();
  }), 1500);
  if (mounted.timedOut) return {checked: 0, problems: ['outer setup timed out during outer_mount'], measured: {mounted}};
  let ranToolbar = false;
  try {
    const prepared = await page.evaluate(async () => {
      const safeFmt = err => {
        if (typeof err === 'string') return err;
        let stack = null, text = null;
        try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
        try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
        if (stack) {
          try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
          catch { return text ? `${text}\n${stack}` : stack; }
        }
        if (text !== null) return text;
        try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
        return '[unformattable cleanup error]';
      };
      const origRaf = window.requestAnimationFrame, origCaf = window.cancelAnimationFrame;
      const boundRaf = origRaf.bind(window), boundCaf = origCaf.bind(window);
      const activeRafs = new Set(), activeTimers = new Set();
      const cancelAllPendingFrames = () => {
        const rafIds = [...activeRafs], timerIds = [...activeTimers];
        activeRafs.clear();
        activeTimers.clear();
        let hasErr = false, firstErr = null;
        for (const id of rafIds) {
          try { boundCaf(id); } catch (err) { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } }
        }
        for (const id of timerIds) {
          try { clearTimeout(id); } catch (err) { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } }
        }
        if (hasErr) throw firstErr;
      };
      const boundedTwoFrames = (stage, ms = 1500) => new Promise(resolve => {
        let settled = false, raf1 = 0, raf2 = 0, timer = 0;
        const cancel = () => {
          let hasErr = false, firstErr = null;
          const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
          if (timer) {
            const id = timer; timer = 0; activeTimers.delete(id);
            try { clearTimeout(id); } catch (err) { record(err); }
          }
          if (raf1) {
            const id = raf1; raf1 = 0; activeRafs.delete(id);
            try { boundCaf(id); } catch (err) { record(err); }
          }
          if (raf2) {
            const id = raf2; raf2 = 0; activeRafs.delete(id);
            try { boundCaf(id); } catch (err) { record(err); }
          }
          if (hasErr) throw firstErr;
        };
        const finish = value => {
          if (settled) return;
          settled = true;
          let hasCancelErr = false, cancelError = null;
          const recordCancelErr = err => { if (!hasCancelErr) { cancelError = safeFmt(err); hasCancelErr = true; } };
          try {
            try { cancel(); } catch (err) { recordCancelErr(err); }
            if (value.timedOut) {
              try { cancelAllPendingFrames(); } catch (err) { recordCancelErr(err); }
            }
          } finally {
            resolve(hasCancelErr ? {...value, cancelStage: stage, cancelError} : value);
          }
        };
        timer = setTimeout(() => {
          if (settled) return;
          activeTimers.delete(timer);
          timer = 0;
          finish({timedOut: true, timeoutStage: stage});
        }, ms);
        activeTimers.add(timer);
        raf1 = boundRaf(() => {
          if (settled) return;
          activeRafs.delete(raf1);
          raf1 = 0;
          raf2 = boundRaf(() => {
            if (settled) return;
            activeRafs.delete(raf2);
            raf2 = 0;
            finish({timedOut: false, timeoutStage: null});
          });
          activeRafs.add(raf2);
        });
        activeRafs.add(raf1);
      });
      window.rgdInset = {safeFmt, origRaf, origCaf, boundRaf, boundCaf, activeRafs, activeTimers, cancelAllPendingFrames, boundedTwoFrames};
      const ws = [...document.querySelectorAll('.rgd-view:not([hidden]) .rgv-workspace')].find(w => w.checkVisibility());
      const host = ws.querySelector('.rgv-viewport'), pane = ws.querySelector('.rgv-pane');
      const pageTop = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) || 0;
      if (host.clientHeight > innerHeight - pageTop - 96) return {problem: `the pane is ${host.clientHeight}px high in a ${innerHeight}px window`};
      // Room for the article to scroll the figure partly off the window.
      const room = document.createElement('div'); room.style.height = `${innerHeight}px`; document.body.append(room);
      ws.scrollIntoView({block: 'center'});
      let wait = await boundedTwoFrames('outer_setup_center');
      if (wait.timedOut || wait.cancelError != null) return wait;
      const select = within => {
        const a = [...pane.querySelectorAll('svg.rgd-svg a.rgd-node')].find(a => { const r = (a.querySelector('.rgd-name') || a).getBoundingClientRect(); return r.width && within(r); });
        if (!a) return null;
        a.focus({preventScroll: true}); a.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
        return a;
      };
      const p = pane.getBoundingClientRect();
      if (!select(r => r.top >= p.top && r.bottom <= p.bottom)) return {problem: 'no box to select in the whole figure'};
      wait = await boundedTwoFrames('outer_setup_whole_select');
      if (wait.timedOut || wait.cancelError != null) return wait;
      const base = ws.style.getPropertyValue('--rgv-pane-inset');
      ws.querySelector('.rgd-focus-cue [data-rgd-action="clear"]').click();
      wait = await boundedTwoFrames('outer_setup_clear');
      if (wait.timedOut || wait.cancelError != null) return wait;
      // A third of the pane above the window; the box selected is in the part on screen.
      scrollBy(0, p.top - pageTop + p.height / 3);
      wait = await boundedTwoFrames('outer_setup_clip');
      if (wait.timedOut || wait.cancelError != null) return wait;
      const cut = pane.getBoundingClientRect();
      if (cut.top > pageTop - p.height / 4) return {problem: `the article did not scroll the pane partly off the window (top ${cut.top})`};
      const box = select(r => r.top >= Math.max(cut.top, pageTop) + 8 && r.bottom <= Math.min(cut.bottom, innerHeight) - 8);
      if (!box) return {problem: 'no box to select in the part on screen'};
      wait = await boundedTwoFrames('outer_setup_select');
      if (wait.timedOut || wait.cancelError != null) return wait;
      Object.assign(window.rgdInset, {ws, host, pane, box});
      return {timedOut: false, timeoutStage: null, base, partial: ws.style.getPropertyValue('--rgv-pane-inset'), top: cut.top};
    });
    const prepProblems = [];
    if (prepared.problem !== null && prepared.problem !== undefined) prepProblems.push(prepared.problem);
    if (prepared.timedOut) prepProblems.push(`outer setup timed out during ${prepared.timeoutStage}${prepared.cancelError != null ? `; cancel error: ${prepared.cancelError}` : ''}`);
    else if (prepared.cancelError != null) prepProblems.push(`outer setup cancel error during ${prepared.cancelStage}: ${prepared.cancelError}`);
    if (prepProblems.length) return {checked: 0, problems: prepProblems, measured: {prepared}};
    const problems = [];
    if (prepared.partial === prepared.base) problems.push(`the card in the partly shown pane kept the whole pane's inset ${prepared.base}`);
    const scrolledBack = await page.evaluate(async () => {
      const {ws, boundedTwoFrames} = window.rgdInset;
      ws.scrollIntoView({block: 'center'});
      let wait = await boundedTwoFrames('outer_scroll_back_1');
      if (wait.timedOut || wait.cancelError != null) return wait;
      wait = await boundedTwoFrames('outer_scroll_back_2');
      if (wait.timedOut || wait.cancelError != null) return wait;
      return {timedOut: false, timeoutStage: null};
    });
    if (scrolledBack.timedOut) {
      problems.push(`outer scroll-back timed out during ${scrolledBack.timeoutStage}${scrolledBack.cancelError != null ? `; cancel error: ${scrolledBack.cancelError}` : ''}`);
      return {checked: 1, problems, measured: {prepared, scrolledBack}};
    }
    if (scrolledBack.cancelError != null) {
      problems.push(`outer scroll-back cancel error during ${scrolledBack.cancelStage}: ${scrolledBack.cancelError}`);
      return {checked: 1, problems, measured: {prepared, scrolledBack}};
    }
    const back = await page.evaluate(async () => {
      const {ws, host, pane, box, boundedTwoFrames} = window.rgdInset, row = ws.querySelector('.rgv-context-row');
      const shown = () => {
        const r = row.getBoundingClientRect(), p = pane.getBoundingClientRect();
        const cue = row.querySelector('.rgd-focus-cue');
        const cr = cue?.getBoundingClientRect();
        const ix0 = Math.max(r.left, p.left), iy0 = Math.max(r.top, p.top);
        const ix1 = Math.min(r.right, p.right), iy1 = Math.min(r.bottom, p.bottom);
        const cueInDock = Boolean(cr && ix1 > ix0 && iy1 > iy0 && Math.min(cr.right, ix1) > Math.max(cr.left, ix0) && Math.min(cr.bottom, iy1) > Math.max(cr.top, iy0));
        const btnEl = ws.querySelector('.rgv-show-details:not([hidden])');
        const button = btnEl?.checkVisibility({visibilityProperty: true, opacityProperty: true}) ? btnEl.getBoundingClientRect() : null;
        return {inset: ws.style.getPropertyValue('--rgv-pane-inset'), offer: ws.dataset.rgvOffer || null, side: ws.dataset.rgvDockY || null,
          cardVisible: row.checkVisibility({visibilityProperty: true, opacityProperty: true}) && r.width > 0 && r.height > 0,
          cueVisible: Boolean(cue && cue.checkVisibility({visibilityProperty: true, opacityProperty: true}) && cr.width > 0 && cr.height > 0),
          cueInDock,
          card: [r.left - p.left, r.top - p.top, p.right - r.right, p.bottom - r.bottom].map(Math.round),
          button: button && button.width > 0 && button.height > 0 ? [button.left - p.left, button.top - p.top, button.width, button.height, p.right - button.right, p.bottom - button.bottom].map(Math.round) : null,
          focus: document.activeElement === box, whole: p.top >= 0 && p.bottom <= innerHeight};
      };
      const now = shown();
      host.regenViewport.refresh();
      const wait = await boundedTwoFrames('outer_refresh');
      if (wait.timedOut || wait.cancelError != null) return {...wait, now, fresh: null};
      return {timedOut: false, timeoutStage: null, now, fresh: shown()};
    });
    if (back.timedOut) {
      problems.push(`outer refresh timed out during ${back.timeoutStage}${back.cancelError != null ? `; cancel error: ${back.cancelError}` : ''}`);
      return {checked: 1, problems, measured: {prepared, back}};
    }
    if (back.cancelError != null) {
      problems.push(`outer refresh cancel error during ${back.cancelStage}: ${back.cancelError}`);
      return {checked: 1, problems, measured: {prepared, back}};
    }
    if (!back.now.whole) problems.push('the figure did not come back whole into the window');
    if (!back.now.focus) problems.push('focus left the selected box');
    if (back.now.inset !== prepared.base) problems.push(`back in view, the pane inset is ${back.now.inset}, not the whole pane's ${prepared.base}`);
    if (!back.now.offer) {
      if (!back.now.cardVisible) problems.push('back in view, the docked card is hidden or has zero size');
      if (!back.now.cueVisible) problems.push('back in view, the docked inspector cue is hidden or has zero size');
      if (!back.now.cueInDock) problems.push('back in view, the docked inspector cue does not overlap the visible dock shell');
      if (back.now.side === 'top' && Math.abs(back.now.card[1]) > 1) problems.push(`back in view, the top-docked card is ${back.now.card[1]}px from the pane's top edge`);
      else if (back.now.side === 'bottom' && Math.abs(back.now.card[3]) > 1) problems.push(`back in view, the bottom-docked card is ${back.now.card[3]}px from the pane's bottom edge`);
      else if (back.now.side !== 'top' && back.now.side !== 'bottom') problems.push(`back in view, unexpected dock vertical side ${back.now.side}`);
    } else if (back.now.offer === 'edge') {
      const b = back.now.button;
      if (!b || b[2] <= 0 || b[3] <= 0 || b[0] < -1 || b[1] < -1 || b[4] < -1 || b[5] < -1) {
        problems.push(`back in view with edge offer, Show details is missing or outside the pane (${JSON.stringify(b)})`);
      }
    }
    if (JSON.stringify(back.now) !== JSON.stringify(back.fresh)) problems.push(`back in view, the card is not where the frame places it afresh: ${JSON.stringify(back.now)} against ${JSON.stringify(back.fresh)}`);
    ranToolbar = true;
    const tools = await paneInsetWithToolbarFocus(page, prepared.base);
    problems.push(...tools.problems.map(problem => problem === '' ? '' : `with Zoom in focused, ${problem}`));
    return {checked: 1, problems, measured: {prepared, back, tools: tools.measured}};
  } finally {
    if (!ranToolbar && (typeof page.isClosed !== 'function' || !page.isClosed())) {
      let cleanupRes;
      try {
        cleanupRes = await page.evaluate(() => {
          const fallbackFmt = err => {
            if (typeof err === 'string') return err;
            let stack = null, text = null;
            try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
            try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
            if (stack) {
              try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
              catch { return text ? `${text}\n${stack}` : stack; }
            }
            if (text !== null) return text;
            try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
            return '[unformattable cleanup error]';
          };
          const safeFmt = err => {
            try {
              if (typeof window.rgdInset?.safeFmt === 'function') {
                const out = window.rgdInset.safeFmt(err);
                if (typeof out === 'string') return out;
              }
            } catch {}
            return fallbackFmt(err);
          };
          let hasErr = false, cleanupError = null;
          try {
            const state = window.rgdInset;
            if (state) {
              try { state.cancelAllPendingFrames?.(); } catch (err) { if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; } }
              delete window.rgdInset;
            }
          } catch (err) {
            if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
          }
          return {cleanupError: hasErr ? cleanupError : null};
        });
      } catch (err) {
        if (!isTransportClosed(page, err)) throw err;
      }
      if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
    }
  }
}

// The second half of paneInsetAfterScrolling: the card is placed in the partly shown figure again, focus moves to
// Zoom in via a real Tab press so the two-frame hold is armed and retains the partial inset on immediate article
// scroll, while standalone Shift and wheel clear it immediately; prevented (both delayed and same-handler
// preventDefault() + focus()) or already-consumed Tab transitions and options-only fallback (CSS-hidden footer)
// do not arm the hold or schedule hold rAFs; and trusted wheel input brings the pane back whole.
async function paneInsetWithToolbarFocus(page, base) {
  try {
    const waitTwoFrames = stage => page.evaluate(stage => window.rgdInset.boundedTwoFrames(stage), stage);
    const hasProblem = res => res && res.problem !== null && res.problem !== undefined;
    const waitIssue = (label, res, detail = res) => {
      if (res.timedOut) return `${label} timed out during ${res.timeoutStage}${res.cancelError != null ? `; cancel error: ${res.cancelError}` : ''} (${JSON.stringify(detail)})`;
      if (res.cancelError != null) return `${label} cancel error during ${res.cancelStage || res.timeoutStage || 'cleanup'}: ${res.cancelError} (${JSON.stringify(detail)})`;
      return null;
    };
    const setupClipped = checkLabel => page.evaluate(async checkLabel => {
      const {ws, pane, boundedTwoFrames} = window.rgdInset, pageTop = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) || 0;
      ws.querySelector('.rgd-focus-cue [data-rgd-action="clear"]')?.click();
      let wait = await boundedTwoFrames(`${checkLabel}:setup_clear`);
      if (wait.timedOut || wait.cancelError != null) return wait;
      ws.scrollIntoView({block: 'center'});
      wait = await boundedTwoFrames(`${checkLabel}:setup_center`);
      if (wait.timedOut || wait.cancelError != null) return wait;
      const p = pane.getBoundingClientRect();
      scrollBy(0, p.top - pageTop + p.height / 3);
      wait = await boundedTwoFrames(`${checkLabel}:setup_clip`);
      if (wait.timedOut || wait.cancelError != null) return wait;
      const cut = pane.getBoundingClientRect();
      if (cut.top > pageTop - p.height / 4) return {problem: `the article did not scroll the pane partly off the window (top ${cut.top})`};
      const box = [...pane.querySelectorAll('svg.rgd-svg a.rgd-node')].find(a => { const r = (a.querySelector('.rgd-name') || a).getBoundingClientRect(); return r.width && r.top >= Math.max(cut.top, pageTop) + 8 && r.bottom <= Math.min(cut.bottom, innerHeight) - 8; });
      if (!box) return {problem: 'no box to select in the part on screen'};
      box.focus({preventScroll: true}); box.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
      wait = await boundedTwoFrames(`${checkLabel}:setup_select`);
      if (wait.timedOut || wait.cancelError != null) return wait;
      const tools = ws.querySelector('.rgv-tools');
      const zoomOut = tools?.querySelector('[aria-label="Zoom out"]'), zoomIn = tools?.querySelector('[aria-label="Zoom in"]');
      if (!zoomOut?.checkVisibility() || !zoomIn?.checkVisibility()) return {problem: 'Zoom controls are not shown'};
      zoomOut.focus({preventScroll: true});
      wait = await boundedTwoFrames(`${checkLabel}:setup_focus`);
      if (wait.timedOut || wait.cancelError != null) return wait;
      let patch = window.rgdInset.patch;
      if (!patch?.isConnected) {
        // A small patch fixed to the window's corner: the wheel over it scrolls the article, not the drawing.
        patch = document.createElement('div'); patch.style.cssText = 'position:fixed;left:0;bottom:0;width:40px;height:40px;z-index:2147483647';
        window.rgdInset.patch = patch;
        document.body.append(patch);
      }
      Object.assign(window.rgdInset, {tools, zoomOut, zoomIn, patch, pageTop});
      return {timedOut: false, timeoutStage: null, partial: ws.style.getPropertyValue('--rgv-pane-inset'), top: cut.top, at: [20, innerHeight - 20]};
    }, checkLabel);
    const armedTabThen = async kind => {
      const clipped = await setupClipped(kind);
      if (hasProblem(clipped) || clipped.timedOut || clipped.cancelError != null) return clipped;
      try {
        await page.evaluate(kind => {
          const {ws, pane, tools, zoomIn, patch, pageTop, safeFmt, boundRaf, boundCaf, activeRafs, activeTimers} = window.rgdInset;
          window.rgdInset.armed = new Promise(resolve => {
            let done = false, observedEvent = false, measRaf1 = 0, measRaf2 = 0, timer = 0;
            const cancelMeasure = () => {
              let hasErr = false, firstErr = null;
              const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
              if (measRaf1) { const id = measRaf1; measRaf1 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
              if (measRaf2) { const id = measRaf2; measRaf2 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
              if (hasErr) throw firstErr;
            };
            const twoFrames = () => new Promise(r => {
              measRaf1 = boundRaf(() => {
                if (done) return;
                activeRafs.delete(measRaf1);
                measRaf1 = 0;
                measRaf2 = boundRaf(() => {
                  if (done) return;
                  activeRafs.delete(measRaf2);
                  measRaf2 = 0;
                  r();
                });
                activeRafs.add(measRaf2);
              });
              activeRafs.add(measRaf1);
            });
            const cleanup = () => {
              let hasErr = false, firstErr = null;
              const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
              if (timer) { const id = timer; timer = 0; activeTimers.delete(id); try { clearTimeout(id); } catch (err) { record(err); } }
              try { cancelMeasure(); } catch (err) { record(err); }
              try { tools.removeEventListener('focusin', onFocusin); } catch (err) { record(err); }
              if (hasErr) throw firstErr;
            };
            const finish = value => {
              if (done) return;
              done = true;
              let hasCancelErr = false, cancelError = null;
              try { cleanup(); } catch (err) { cancelError = safeFmt(err); hasCancelErr = true; }
              finally { resolve(hasCancelErr ? {...value, cancelStage: `${kind}:cleanup`, cancelError} : value); }
            };
            const onFocusin = () => {
              if (done || observedEvent) return;
              observedEvent = true;
              tools.removeEventListener('focusin', onFocusin);
              queueMicrotask(async () => {
                if (done) return;
                try {
                  const focused = document.activeElement === zoomIn;
                  if (kind === 'shift') zoomIn.dispatchEvent(new KeyboardEvent('keydown', {key: 'Shift', bubbles: true, cancelable: true}));
                  else if (kind === 'wheel') {
                    const p = pane.getBoundingClientRect();
                    const delta = Math.round(p.top - (pageTop + (innerHeight - pageTop - p.height) / 2));
                    patch.dispatchEvent(new WheelEvent('wheel', {deltaY: delta, bubbles: true, cancelable: true}));
                  }
                  ws.scrollIntoView({block: 'center'});
                  await twoFrames();
                  if (done) return;
                  const p = pane.getBoundingClientRect();
                  finish({timedOut: false, timeoutStage: null, reachedToolbar: true, focused, inset: ws.style.getPropertyValue('--rgv-pane-inset'), whole: p.top >= pageTop && p.bottom <= innerHeight});
                } catch (err) {
                  finish({timedOut: false, timeoutStage: null, reachedToolbar: true, focused: false, problem: safeFmt(err)});
                }
              });
            };
            timer = setTimeout(() => {
              if (done) return;
              activeTimers.delete(timer);
              timer = 0;
              finish({timedOut: true, timeoutStage: observedEvent ? 'measurement_frames' : 'event_wait', reachedToolbar: observedEvent});
            }, 1500);
            activeTimers.add(timer);
            window.rgdInset.cleanupArmed = cleanup;
            tools.addEventListener('focusin', onFocusin);
          });
        }, kind);
        await page.keyboard.press('Tab');
        const result = await page.evaluate(async () => {
          const pending = window.rgdInset.armed;
          delete window.rgdInset.armed;
          return await pending;
        });
        return {...clipped, ...result};
      } finally {
        let cleanupRes;
        try {
          cleanupRes = await page.evaluate(() => {
            const fallbackFmt = err => {
              if (typeof err === 'string') return err;
              let stack = null, text = null;
              try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
              try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
              if (stack) {
                try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
                catch { return text ? `${text}\n${stack}` : stack; }
              }
              if (text !== null) return text;
              try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
              return '[unformattable cleanup error]';
            };
            const safeFmt = err => {
              try {
                if (typeof window.rgdInset?.safeFmt === 'function') {
                  const out = window.rgdInset.safeFmt(err);
                  if (typeof out === 'string') return out;
                }
              } catch {}
              return fallbackFmt(err);
            };
            let hasErr = false, cleanupError = null;
            try {
              window.rgdInset?.cleanupArmed?.();
              if (window.rgdInset) {
                delete window.rgdInset.armed;
                delete window.rgdInset.cleanupArmed;
              }
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            return {cleanupError: hasErr ? cleanupError : null};
          });
        } catch (err) {
          if (!isTransportClosed(page, err)) throw err;
        }
        if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
      }
    };
    const problems = [];
    const collectStageIssues = (label, res) => {
      let failed = false;
      if (hasProblem(res)) {
        problems.push(res.problem);
        failed = true;
      }
      const issue = waitIssue(label, res);
      if (issue) {
        problems.push(issue);
        failed = true;
      }
      return failed;
    };
    const afterHold = await armedTabThen('hold');
    if (collectStageIssues('Tab for hold check', afterHold)) return {problems, measured: {afterHold}};
    if (afterHold.partial === base) problems.push(`before hold check, the partly shown pane kept the whole pane's inset ${base}`);
    if (!afterHold.reachedToolbar) problems.push(`Tab for hold check did not reach the toolbar (${JSON.stringify(afterHold)})`);
    else {
      if (!afterHold.focused) problems.push('Tab for hold check did not reach Zoom in');
      if (!afterHold.whole) problems.push('scroll during hold check did not bring the figure back whole into the window');
      if (afterHold.inset !== afterHold.partial) problems.push(`without a canceling event, the armed Tab hold did not retain the partial inset ${afterHold.partial} (got ${afterHold.inset})`);
    }
    const afterPreventedTab = await (async () => {
      const clipped = await setupClipped('prevented_tab');
      if (hasProblem(clipped) || clipped.timedOut || clipped.cancelError != null) return clipped;
      try {
        await page.evaluate(() => {
          const {zoomOut} = window.rgdInset;
          const onKeydown = e => {
            if (e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); }
          };
          window.rgdInset.cleanupPrevented = () => {
            zoomOut.removeEventListener('keydown', onKeydown);
            window.rgdInset?.cancelAllPendingFrames?.();
          };
          zoomOut.addEventListener('keydown', onKeydown, {once: true});
        });
        await page.keyboard.press('Tab');
        const postKey = await waitTwoFrames('prevented_tab:post_key');
        if (postKey.timedOut || postKey.cancelError != null) return {...clipped, ...postKey};
        const result = await page.evaluate(async () => {
          const {ws, pane, zoomOut, zoomIn, pageTop, boundedTwoFrames} = window.rgdInset;
          const stayedOnOut = document.activeElement === zoomOut;
          zoomIn.focus({preventScroll: true});
          const focused = document.activeElement === zoomIn;
          ws.scrollIntoView({block: 'center'});
          const wait = await boundedTwoFrames('prevented_tab:post_scroll');
          if (wait.timedOut || wait.cancelError != null) return wait;
          const p = pane.getBoundingClientRect();
          return {timedOut: false, timeoutStage: null, stayedOnOut, focused, inset: ws.style.getPropertyValue('--rgv-pane-inset'), whole: p.top >= pageTop && p.bottom <= innerHeight};
        });
        return {...clipped, ...result};
      } finally {
        let cleanupRes;
        try {
          cleanupRes = await page.evaluate(() => {
            const fallbackFmt = err => {
              if (typeof err === 'string') return err;
              let stack = null, text = null;
              try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
              try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
              if (stack) {
                try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
                catch { return text ? `${text}\n${stack}` : stack; }
              }
              if (text !== null) return text;
              try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
              return '[unformattable cleanup error]';
            };
            const safeFmt = err => {
              try {
                if (typeof window.rgdInset?.safeFmt === 'function') {
                  const out = window.rgdInset.safeFmt(err);
                  if (typeof out === 'string') return out;
                }
              } catch {}
              return fallbackFmt(err);
            };
            let hasErr = false, cleanupError = null;
            try {
              window.rgdInset?.cleanupPrevented?.();
              if (window.rgdInset) delete window.rgdInset.cleanupPrevented;
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            return {cleanupError: hasErr ? cleanupError : null};
          });
        } catch (err) {
          if (!isTransportClosed(page, err)) throw err;
        }
        if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
      }
    })();
    if (collectStageIssues('prevented-Tab check', afterPreventedTab)) return {problems, measured: {afterHold, afterPreventedTab}};
    if (afterPreventedTab.partial === base) problems.push(`before prevented-Tab check, the partly shown pane kept the whole pane's inset ${base}`);
    if (!afterPreventedTab.stayedOnOut) problems.push('prevented Tab moved focus off Zoom out');
    if (!afterPreventedTab.focused) problems.push('programmatic focus after prevented Tab did not reach Zoom in');
    if (!afterPreventedTab.whole) problems.push('scroll after prevented Tab did not bring the figure back whole into the window');
    if (afterPreventedTab.inset !== base) problems.push(`programmatic Zoom in focus after a prevented/expired Tab suppressed article scroll reset (inset stayed ${afterPreventedTab.inset}, not ${base})`);
    const afterSameHandlerPreventedTab = await (async () => {
      const clipped = await setupClipped('same_handler_prevented_tab');
      if (hasProblem(clipped) || clipped.timedOut || clipped.cancelError != null) return clipped;
      try {
        await page.evaluate(() => {
          const {ws, pane, zoomOut, zoomIn, pageTop, safeFmt, boundRaf, boundCaf, activeRafs, activeTimers} = window.rgdInset;
          window.rgdInset.sameHandler = new Promise(resolve => {
            let done = false, observedEvent = false, measRaf1 = 0, measRaf2 = 0, timer = 0;
            const cancelMeasure = () => {
              let hasErr = false, firstErr = null;
              const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
              if (measRaf1) { const id = measRaf1; measRaf1 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
              if (measRaf2) { const id = measRaf2; measRaf2 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
              if (hasErr) throw firstErr;
            };
            const cleanup = () => {
              let hasErr = false, firstErr = null;
              const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
              if (timer) { const id = timer; timer = 0; activeTimers.delete(id); try { clearTimeout(id); } catch (err) { record(err); } }
              try { cancelMeasure(); } catch (err) { record(err); }
              try { zoomOut.removeEventListener('keydown', onKeydown); } catch (err) { record(err); }
              if (hasErr) throw firstErr;
            };
            const finish = value => {
              if (done) return;
              done = true;
              let hasCancelErr = false, cancelError = null;
              try { cleanup(); } catch (err) { cancelError = safeFmt(err); hasCancelErr = true; }
              finally { resolve(hasCancelErr ? {...value, cancelStage: 'same_handler_prevented_tab:cleanup', cancelError} : value); }
            };
            const onKeydown = e => {
              if (e.key !== 'Tab') return;
              if (done || observedEvent) return;
              observedEvent = true;
              zoomOut.removeEventListener('keydown', onKeydown);
              try {
                e.preventDefault();
                zoomIn.focus({preventScroll: true});
                const focused = document.activeElement === zoomIn;
                ws.scrollIntoView({block: 'center'});
                measRaf1 = boundRaf(() => {
                  if (done) return;
                  activeRafs.delete(measRaf1);
                  measRaf1 = 0;
                  try {
                    measRaf2 = boundRaf(() => {
                      if (done) return;
                      activeRafs.delete(measRaf2);
                      measRaf2 = 0;
                      try {
                        const p = pane.getBoundingClientRect();
                        finish({timedOut: false, timeoutStage: null, handled: true, focused, inset: ws.style.getPropertyValue('--rgv-pane-inset'), whole: p.top >= pageTop && p.bottom <= innerHeight});
                      } catch (err) {
                        finish({timedOut: false, timeoutStage: null, handled: true, focused: false, problem: safeFmt(err)});
                      }
                    });
                    activeRafs.add(measRaf2);
                  } catch (err) {
                    finish({timedOut: false, timeoutStage: null, handled: true, focused: false, problem: safeFmt(err)});
                  }
                });
                activeRafs.add(measRaf1);
              } catch (err) {
                finish({timedOut: false, timeoutStage: null, handled: true, focused: false, problem: safeFmt(err)});
              }
            };
            timer = setTimeout(() => {
              if (done) return;
              activeTimers.delete(timer);
              timer = 0;
              finish({timedOut: true, timeoutStage: observedEvent ? 'measurement_frames' : 'event_wait', handled: observedEvent});
            }, 1500);
            activeTimers.add(timer);
            window.rgdInset.cleanupSameHandler = cleanup;
            zoomOut.addEventListener('keydown', onKeydown);
          });
        });
        await page.keyboard.press('Tab');
        const result = await page.evaluate(async () => {
          const pending = window.rgdInset.sameHandler;
          delete window.rgdInset.sameHandler;
          return await pending;
        });
        return {...clipped, ...result};
      } finally {
        let cleanupRes;
        try {
          cleanupRes = await page.evaluate(() => {
            const fallbackFmt = err => {
              if (typeof err === 'string') return err;
              let stack = null, text = null;
              try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
              try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
              if (stack) {
                try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
                catch { return text ? `${text}\n${stack}` : stack; }
              }
              if (text !== null) return text;
              try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
              return '[unformattable cleanup error]';
            };
            const safeFmt = err => {
              try {
                if (typeof window.rgdInset?.safeFmt === 'function') {
                  const out = window.rgdInset.safeFmt(err);
                  if (typeof out === 'string') return out;
                }
              } catch {}
              return fallbackFmt(err);
            };
            let hasErr = false, cleanupError = null;
            try {
              window.rgdInset?.cleanupSameHandler?.();
              if (window.rgdInset) {
                delete window.rgdInset.sameHandler;
                delete window.rgdInset.cleanupSameHandler;
              }
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            return {cleanupError: hasErr ? cleanupError : null};
          });
        } catch (err) {
          if (!isTransportClosed(page, err)) throw err;
        }
        if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
      }
    })();
    if (collectStageIssues('same-handler prevented-Tab check', afterSameHandlerPreventedTab)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab}};
    if (afterSameHandlerPreventedTab.partial === base) problems.push(`before same-handler prevented-Tab check, the partly shown pane kept the whole pane's inset ${base}`);
    if (!afterSameHandlerPreventedTab.handled) problems.push(`same-handler prevented-Tab check did not observe Tab on Zoom out (${JSON.stringify(afterSameHandlerPreventedTab)})`);
    else {
      if (!afterSameHandlerPreventedTab.focused) problems.push('same-handler preventDefault() + focus() did not reach Zoom in');
      if (!afterSameHandlerPreventedTab.whole) problems.push('scroll after same-handler prevented Tab did not bring the figure back whole into the window');
      if (afterSameHandlerPreventedTab.inset !== base) problems.push(`same-handler preventDefault() + Zoom in focus armed the Tab hold and suppressed article scroll reset (inset stayed ${afterSameHandlerPreventedTab.inset}, not ${base})`);
    }
    const afterStoppedFocusin = await (async () => {
      const clipped = await setupClipped('stopped_focusin');
      if (hasProblem(clipped) || clipped.timedOut || clipped.cancelError != null) return clipped;
      try {
        await page.evaluate(() => {
          const {ws, pane, zoomIn, patch, pageTop, safeFmt, boundRaf, boundCaf, activeRafs, activeTimers} = window.rgdInset;
          const b1 = document.createElement('button'), b2 = document.createElement('button');
          b1.type = 'button'; b2.type = 'button'; b1.textContent = '1'; b2.textContent = '2';
          let cleanup = () => {
            b1.remove(); b2.remove();
            if (window.rgdInset) delete window.rgdInset.decoys;
          };
          window.rgdInset.decoys = [b1, b2];
          window.rgdInset.cleanupStopped = () => cleanup();
          try {
            patch.append(b1, b2);
            b1.getBoundingClientRect();
            b2.getBoundingClientRect();
            b1.focus({preventScroll: true});
            window.rgdInset.stopped = new Promise(resolve => {
              let done = false, observedEvent = false, measRaf1 = 0, measRaf2 = 0, timer = 0;
              const cancelMeasure = () => {
                let hasErr = false, firstErr = null;
                const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
                if (measRaf1) { const id = measRaf1; measRaf1 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
                if (measRaf2) { const id = measRaf2; measRaf2 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
                if (hasErr) throw firstErr;
              };
              const twoFrames = () => new Promise(r => {
                measRaf1 = boundRaf(() => {
                  if (done) return;
                  activeRafs.delete(measRaf1);
                  measRaf1 = 0;
                  measRaf2 = boundRaf(() => {
                    if (done) return;
                    activeRafs.delete(measRaf2);
                    measRaf2 = 0;
                    r();
                  });
                  activeRafs.add(measRaf2);
                });
                activeRafs.add(measRaf1);
              });
              cleanup = () => {
                let hasErr = false, firstErr = null;
                const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
                if (timer) { const id = timer; timer = 0; activeTimers.delete(id); try { clearTimeout(id); } catch (err) { record(err); } }
                try { cancelMeasure(); } catch (err) { record(err); }
                try { b2.removeEventListener('focusin', onFocusin); } catch (err) { record(err); }
                try { b1.remove(); b2.remove(); if (window.rgdInset) delete window.rgdInset.decoys; } catch (err) { record(err); }
                if (hasErr) throw firstErr;
              };
              const finish = value => {
                if (done) return;
                done = true;
                let hasCancelErr = false, cancelError = null;
                try { cleanup(); } catch (err) { cancelError = safeFmt(err); hasCancelErr = true; }
                finally { resolve(hasCancelErr ? {...value, cancelStage: 'stopped_focusin:cleanup', cancelError} : value); }
              };
              const onFocusin = e => {
                e.stopPropagation();
                if (done || observedEvent) return;
                observedEvent = true;
                b2.removeEventListener('focusin', onFocusin);
                queueMicrotask(async () => {
                  if (done) return;
                  try {
                    const reachedDecoy = document.activeElement === b2;
                    zoomIn.focus({preventScroll: true});
                    const focused = document.activeElement === zoomIn;
                    ws.scrollIntoView({block: 'center'});
                    await twoFrames();
                    if (done) return;
                    const p = pane.getBoundingClientRect();
                    finish({timedOut: false, timeoutStage: null, reachedDecoy, focused, inset: ws.style.getPropertyValue('--rgv-pane-inset'), whole: p.top >= pageTop && p.bottom <= innerHeight});
                  } catch (err) {
                    finish({timedOut: false, timeoutStage: null, reachedDecoy: false, focused: false, problem: safeFmt(err)});
                  }
                });
              };
              timer = setTimeout(() => {
                if (done) return;
                activeTimers.delete(timer);
                timer = 0;
                finish({timedOut: true, timeoutStage: observedEvent ? 'measurement_frames' : 'event_wait', reachedDecoy: observedEvent});
              }, 1500);
              activeTimers.add(timer);
              b2.addEventListener('focusin', onFocusin);
            });
          } catch (err) {
            cleanup();
            throw err;
          }
        });
        await page.keyboard.press('Tab');
        const result = await page.evaluate(async () => {
          const pending = window.rgdInset.stopped;
          delete window.rgdInset.stopped;
          return await pending;
        });
        return {...clipped, ...result};
      } finally {
        let cleanupRes;
        try {
          cleanupRes = await page.evaluate(() => {
            const fallbackFmt = err => {
              if (typeof err === 'string') return err;
              let stack = null, text = null;
              try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
              try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
              if (stack) {
                try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
                catch { return text ? `${text}\n${stack}` : stack; }
              }
              if (text !== null) return text;
              try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
              return '[unformattable cleanup error]';
            };
            const safeFmt = err => {
              try {
                if (typeof window.rgdInset?.safeFmt === 'function') {
                  const out = window.rgdInset.safeFmt(err);
                  if (typeof out === 'string') return out;
                }
              } catch {}
              return fallbackFmt(err);
            };
            let hasErr = false, cleanupError = null;
            try {
              window.rgdInset?.cleanupStopped?.();
              if (window.rgdInset) {
                delete window.rgdInset.stopped;
                delete window.rgdInset.cleanupStopped;
                delete window.rgdInset.decoys;
              }
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            return {cleanupError: hasErr ? cleanupError : null};
          });
        } catch (err) {
          if (!isTransportClosed(page, err)) throw err;
        }
        if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
      }
    })();
    if (collectStageIssues('stopped-focusin check', afterStoppedFocusin)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin}};
    if (!afterStoppedFocusin.reachedDecoy) problems.push(`Tab in stopped-focusin check did not reach the decoy control (${JSON.stringify(afterStoppedFocusin)})`);
    else {
      if (!afterStoppedFocusin.focused) problems.push('programmatic focus after stopped focusin did not reach Zoom in');
      if (!afterStoppedFocusin.whole) problems.push('scroll after stopped focusin did not bring the figure back whole into the window');
      if (afterStoppedFocusin.inset !== base) problems.push(`stopPropagation on an earlier focusin left Tab armed for programmatic Zoom in focus (inset stayed ${afterStoppedFocusin.inset}, not ${base})`);
    }
    const afterOptionsFallback = await (async () => {
      const clipped = await setupClipped('options_fallback');
      if (hasProblem(clipped) || clipped.timedOut || clipped.cancelError != null) return clipped;
      try {
        await page.evaluate(() => {
          const {ws, pane, tools, zoomOut, zoomIn, pageTop, safeFmt, boundRaf, boundCaf, activeRafs, activeTimers} = window.rgdInset, footer = ws.querySelector('.rgv-context-row');
          const optionsOrigRaf = window.requestAnimationFrame, optionsOrigCaf = window.cancelAnimationFrame;
          let restored = false;
          const restoreRaf = () => {
            if (restored) return;
            restored = true;
            window.requestAnimationFrame = optionsOrigRaf;
            window.cancelAnimationFrame = optionsOrigCaf;
          };
          let observer = null, offerRestored = false, viewportUpdatedOffer = false;
          const hadOffer = Object.hasOwn(ws.dataset, 'rgvOffer'), prevOffer = ws.dataset.rgvOffer;
          const didForceOffer = prevOffer !== 'options';
          const restoreOffer = () => {
            if (offerRestored) return;
            offerRestored = true;
            if (observer) {
              if (observer.takeRecords().length) viewportUpdatedOffer = true;
              observer.disconnect();
              observer = null;
            }
            if (didForceOffer && !viewportUpdatedOffer) {
              if (hadOffer) ws.dataset.rgvOffer = prevOffer;
              else delete ws.dataset.rgvOffer;
            }
          };
          let cleanup = () => {
            restoreRaf();
            restoreOffer();
          };
          window.rgdInset.optionsOrigRaf = optionsOrigRaf;
          window.rgdInset.optionsOrigCaf = optionsOrigCaf;
          window.rgdInset.restoreRaf = restoreRaf;
          window.rgdInset.restoreOffer = restoreOffer;
          window.rgdInset.cleanupOptions = () => cleanup();
          try {
            if (didForceOffer) ws.dataset.rgvOffer = 'options';
            observer = new MutationObserver(() => { viewportUpdatedOffer = true; });
            observer.observe(ws, {attributes: true, attributeFilter: ['data-rgv-offer']});
            const pending = new Set();
            let scheduledRafs = 0, canceledRafs = 0, executedRafs = 0;
            window.requestAnimationFrame = cb => {
              scheduledRafs++;
              const id = boundRaf(ts => { pending.delete(id); executedRafs++; return cb(ts); });
              pending.add(id);
              return id;
            };
            window.cancelAnimationFrame = id => {
              if (pending.delete(id)) canceledRafs++;
              return boundCaf(id);
            };
            window.rgdInset.options = new Promise(resolve => {
              let done = false, observedEvent = false, measRaf1 = 0, measRaf2 = 0, timer = 0;
              let sampledBeforeTab = false, offerBeforeTab = null, footerHidden = null, footerRects = null, insetBeforeTab = null;
              const channel = new MessageChannel();
              const closeChannel = () => {
                channel.port1.onmessage = null;
                channel.port1.close();
                channel.port2.close();
              };
              const cancelMeasure = () => {
                let hasErr = false, firstErr = null;
                const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
                if (measRaf1) { const id = measRaf1; measRaf1 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
                if (measRaf2) { const id = measRaf2; measRaf2 = 0; activeRafs.delete(id); try { boundCaf(id); } catch (err) { record(err); } }
                if (hasErr) throw firstErr;
              };
              const twoFrames = () => new Promise(r => {
                measRaf1 = boundRaf(() => {
                  if (done) return;
                  activeRafs.delete(measRaf1);
                  measRaf1 = 0;
                  measRaf2 = boundRaf(() => {
                    if (done) return;
                    activeRafs.delete(measRaf2);
                    measRaf2 = 0;
                    r();
                  });
                  activeRafs.add(measRaf2);
                });
                activeRafs.add(measRaf1);
              });
              cleanup = () => {
                let hasErr = false, firstErr = null;
                const record = err => { if (!hasErr) { firstErr = safeFmt(err); hasErr = true; } };
                if (timer) { const id = timer; timer = 0; activeTimers.delete(id); try { clearTimeout(id); } catch (err) { record(err); } }
                try { cancelMeasure(); } catch (err) { record(err); }
                try { zoomOut.removeEventListener('keydown', onTabKeydown, true); } catch (err) { record(err); }
                try { window.removeEventListener('focusin', onFocusin, false); } catch (err) { record(err); }
                try { closeChannel(); } catch (err) { record(err); }
                try { restoreRaf(); } catch (err) { record(err); }
                try { restoreOffer(); } catch (err) { record(err); }
                if (hasErr) throw firstErr;
              };
              const finish = value => {
                if (done) return;
                done = true;
                let hasCancelErr = false, cancelError = null;
                try { cleanup(); } catch (err) { cancelError = safeFmt(err); hasCancelErr = true; }
                finally { resolve(hasCancelErr ? {...value, cancelStage: 'options_fallback:cleanup', cancelError} : value); }
              };
              const onTabKeydown = e => {
                if (e.key !== 'Tab' || !e.isTrusted || done || sampledBeforeTab) return;
                sampledBeforeTab = true;
                zoomOut.removeEventListener('keydown', onTabKeydown, true);
                try {
                  offerBeforeTab = ws.dataset.rgvOffer || null;
                  footerHidden = footer.hidden;
                  footerRects = footer.getClientRects().length;
                  insetBeforeTab = ws.style.getPropertyValue('--rgv-pane-inset');
                } catch (err) {
                  finish({timedOut: false, timeoutStage: null, reachedToolbar: false, focused: false, sampledBeforeTab, offerBeforeTab, footerHidden, footerRects, insetBeforeTab, scheduledRafs, canceledRafs, executedRafs, pendingRafs: pending.size, problem: safeFmt(err)});
                }
              };
              channel.port1.onmessage = async () => {
                closeChannel();
                if (done) return;
                try {
                  const focused = document.activeElement === zoomIn, pendingRafs = pending.size;
                  const counts = {scheduledRafs, canceledRafs, executedRafs, pendingRafs};
                  restoreRaf();
                  ws.scrollIntoView({block: 'center'});
                  await twoFrames();
                  if (done) return;
                  const p = pane.getBoundingClientRect();
                  const inset = ws.style.getPropertyValue('--rgv-pane-inset');
                  restoreOffer();
                  finish({timedOut: false, timeoutStage: null, reachedToolbar: true, focused, sampledBeforeTab, offerBeforeTab, footerHidden, footerRects, insetBeforeTab, ...counts, inset, whole: p.top >= pageTop && p.bottom <= innerHeight});
                } catch (err) {
                  finish({timedOut: false, timeoutStage: null, reachedToolbar: true, focused: false, sampledBeforeTab, offerBeforeTab, footerHidden, footerRects, insetBeforeTab, scheduledRafs, canceledRafs, executedRafs, pendingRafs: pending.size, problem: safeFmt(err)});
                } finally {
                  restoreRaf();
                }
              };
              const onFocusin = e => {
                if (!(e.target instanceof Node) || !tools.contains(e.target)) return;
                if (done || observedEvent) return;
                observedEvent = true;
                window.removeEventListener('focusin', onFocusin, false);
                channel.port2.postMessage(null);
              };
              timer = setTimeout(() => {
                if (done) return;
                activeTimers.delete(timer);
                timer = 0;
                finish({timedOut: true, timeoutStage: observedEvent ? 'measurement_frames' : 'event_wait', reachedToolbar: observedEvent, sampledBeforeTab, offerBeforeTab, footerHidden, footerRects, insetBeforeTab, scheduledRafs, canceledRafs, executedRafs, pendingRafs: pending.size});
              }, 1500);
              activeTimers.add(timer);
              zoomOut.addEventListener('keydown', onTabKeydown, true);
              window.addEventListener('focusin', onFocusin, false);
            });
          } catch (err) {
            cleanup();
            throw err;
          }
        });
        await page.keyboard.press('Tab');
        const result = await page.evaluate(async () => {
          const pending = window.rgdInset.options;
          delete window.rgdInset.options;
          return await pending;
        });
        return {...clipped, ...result};
      } finally {
        let cleanupRes;
        try {
          cleanupRes = await page.evaluate(() => {
            const fallbackFmt = err => {
              if (typeof err === 'string') return err;
              let stack = null, text = null;
              try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
              try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
              if (stack) {
                try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
                catch { return text ? `${text}\n${stack}` : stack; }
              }
              if (text !== null) return text;
              try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
              return '[unformattable cleanup error]';
            };
            const safeFmt = err => {
              try {
                if (typeof window.rgdInset?.safeFmt === 'function') {
                  const out = window.rgdInset.safeFmt(err);
                  if (typeof out === 'string') return out;
                }
              } catch {}
              return fallbackFmt(err);
            };
            let hasErr = false, cleanupError = null, checked = false, restored = false;
            try {
              const state = window.rgdInset;
              if (!state) return {checked: false, cleanupError: null};
              for (const fn of [state.cleanupOptions, state.restoreRaf]) {
                try { fn?.(); } catch (err) { if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; } }
              }
              checked = typeof state.optionsOrigRaf === 'function' && typeof state.optionsOrigCaf === 'function';
              restored = !checked || (window.requestAnimationFrame === state.optionsOrigRaf && window.cancelAnimationFrame === state.optionsOrigCaf);
              delete state.options;
              delete state.cleanupOptions;
              delete state.restoreRaf;
              delete state.restoreOffer;
              delete state.optionsOrigRaf;
              delete state.optionsOrigCaf;
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            return {checked, restored, cleanupError: hasErr ? cleanupError : null};
          });
        } catch (err) {
          if (!isTransportClosed(page, err)) throw err;
        }
        if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
        if (cleanupRes?.checked && !cleanupRes.restored) {
          throw new Error('afterOptionsFallback failed to restore original requestAnimationFrame/cancelAnimationFrame');
        }
      }
    })();
    if (collectStageIssues('options-fallback check', afterOptionsFallback)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback}};
    if (!afterOptionsFallback.reachedToolbar) problems.push(`Tab in options-fallback check did not reach the toolbar (${JSON.stringify(afterOptionsFallback)})`);
    else {
      if (!afterOptionsFallback.sampledBeforeTab || afterOptionsFallback.offerBeforeTab !== 'options') {
        problems.push(`options-fallback check did not sample live options offer on trusted Tab keydown (${JSON.stringify(afterOptionsFallback)})`);
      }
      if (afterOptionsFallback.footerHidden !== false || afterOptionsFallback.footerRects !== 0) {
        problems.push(`options-fallback check did not enter CSS-hidden footer state (${JSON.stringify(afterOptionsFallback)})`);
      }
      if (!afterOptionsFallback.insetBeforeTab || afterOptionsFallback.insetBeforeTab === base) {
        problems.push(`before Tab in options-fallback check, the partly shown pane had inset ${afterOptionsFallback.insetBeforeTab || '<empty>'} (expected non-base inset distinct from ${base})`);
      }
      if (!afterOptionsFallback.focused) problems.push('Tab in options-fallback check did not reach Zoom in');
      if (afterOptionsFallback.scheduledRafs > 1 || afterOptionsFallback.canceledRafs !== afterOptionsFallback.scheduledRafs || afterOptionsFallback.executedRafs !== 0 || afterOptionsFallback.pendingRafs !== 0) {
        problems.push(`Tab into toolbar during options-only fallback had unexpected rAF activity (${JSON.stringify({scheduledRafs: afterOptionsFallback.scheduledRafs, canceledRafs: afterOptionsFallback.canceledRafs, executedRafs: afterOptionsFallback.executedRafs, pendingRafs: afterOptionsFallback.pendingRafs})})`);
      }
      if (!afterOptionsFallback.whole) problems.push('scroll in options-fallback check did not bring the figure back whole into the window');
      if (afterOptionsFallback.inset !== base) problems.push(`Tab into toolbar during options-only fallback suppressed article scroll reset (inset stayed ${afterOptionsFallback.inset}, not ${base})`);
    }
    const afterShift = await armedTabThen('shift');
    if (collectStageIssues('Tab before Shift', afterShift)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift}};
    if (afterShift.partial === base) problems.push(`before Shift, the partly shown pane kept the whole pane's inset ${base}`);
    if (!afterShift.reachedToolbar) problems.push(`Tab before Shift did not reach the toolbar (${JSON.stringify(afterShift)})`);
    else {
      if (!afterShift.focused) problems.push('Tab before Shift did not reach Zoom in');
      if (!afterShift.whole) problems.push('scroll after Shift did not bring the figure back whole into the window');
      if (afterShift.inset !== base) problems.push(`after standalone Shift cleared the Tab hold, the pane inset stayed ${afterShift.inset}, not ${base}`);
    }
    const afterWheel = await armedTabThen('wheel');
    if (collectStageIssues('Tab before immediate wheel', afterWheel)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel}};
    if (afterWheel.partial === base) problems.push(`before immediate wheel, the partly shown pane kept the whole pane's inset ${base}`);
    if (!afterWheel.reachedToolbar) problems.push(`Tab before immediate wheel did not reach the toolbar (${JSON.stringify(afterWheel)})`);
    else {
      if (!afterWheel.focused) problems.push('Tab before immediate wheel did not reach Zoom in');
      if (!afterWheel.whole) problems.push('scroll after immediate wheel did not bring the figure back whole into the window');
      if (afterWheel.inset !== base) problems.push(`after an immediate wheel cleared the armed Tab hold, the pane inset stayed ${afterWheel.inset}, not ${base}`);
    }
    const clipped = await setupClipped('wheel_back');
    if (collectStageIssues('wheel-back setup', clipped)) return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel, clipped}};
    if (clipped.partial === base) problems.push(`the card in the partly shown pane kept the whole pane's inset ${base}`);
    await page.mouse.move(...clipped.at);
    // Real Tab arms the hold on Zoom in, and the real wheel over the article starts immediately with no frame wait.
    await page.keyboard.press('Tab');
    const wheels = [];
    for (let i = 0; i < 12; i++) {
      const place = await page.evaluate(() => {
        const {pane, pageTop} = window.rgdInset, p = pane.getBoundingClientRect();
        return {top: p.top, bottom: p.bottom, whole: p.top >= pageTop && p.bottom <= innerHeight, delta: Math.round(p.top - (pageTop + (innerHeight - pageTop - p.height) / 2))};
      });
      if (place.whole) break;
      wheels.push(place.delta);
      await page.mouse.wheel(0, place.delta);
      await pause(page, 150);
      const stepWait = await waitTwoFrames(`wheel_step_${i}`);
      const stepIssue = waitIssue('wheel-back loop', stepWait, {wheels, ...stepWait});
      if (stepIssue) {
        problems.push(stepIssue);
        return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel, clipped, wheels, stepWait}};
      }
    }
    const settleWait = await waitTwoFrames('wheel_settle');
    const settleIssue = waitIssue('wheel-back settle', settleWait, {wheels, ...settleWait});
    if (settleIssue) {
      problems.push(settleIssue);
      return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel, clipped, wheels, settleWait}};
    }
    if (wheels.length < 1) problems.push('expected at least one wheel step after Tab into Zoom in to bring the clipped pane back into view');
    const back = await page.evaluate(async () => {
      const {ws, pane, zoomIn, pageTop, boundedTwoFrames} = window.rgdInset, row = ws.querySelector('.rgv-context-row');
      const shown = () => {
        const r = row.getBoundingClientRect(), p = pane.getBoundingClientRect();
        const cue = row.querySelector('.rgd-focus-cue');
        const cr = cue?.getBoundingClientRect();
        const ix0 = Math.max(r.left, p.left), iy0 = Math.max(r.top, p.top);
        const ix1 = Math.min(r.right, p.right), iy1 = Math.min(r.bottom, p.bottom);
        const cueInDock = Boolean(cr && ix1 > ix0 && iy1 > iy0 && Math.min(cr.right, ix1) > Math.max(cr.left, ix0) && Math.min(cr.bottom, iy1) > Math.max(cr.top, iy0));
        const btnEl = ws.querySelector('.rgv-show-details:not([hidden])');
        const button = btnEl?.checkVisibility({visibilityProperty: true, opacityProperty: true}) ? btnEl.getBoundingClientRect() : null;
        return {inset: ws.style.getPropertyValue('--rgv-pane-inset'), offer: ws.dataset.rgvOffer || null, side: ws.dataset.rgvDockY || null,
          cardVisible: row.checkVisibility({visibilityProperty: true, opacityProperty: true}) && r.width > 0 && r.height > 0,
          cueVisible: Boolean(cue && cue.checkVisibility({visibilityProperty: true, opacityProperty: true}) && cr.width > 0 && cr.height > 0),
          cueInDock,
          card: [r.left - p.left, r.top - p.top, p.right - r.right, p.bottom - r.bottom].map(Math.round),
          button: button && button.width > 0 && button.height > 0 ? [button.left - p.left, button.top - p.top, button.width, button.height, p.right - button.right, p.bottom - button.bottom].map(Math.round) : null,
          focus: document.activeElement === zoomIn, whole: p.top >= pageTop && p.bottom <= innerHeight};
      };
      const now = shown();
      ws.querySelector('.rgv-viewport').regenViewport.refresh();
      const wait = await boundedTwoFrames('wheel_refresh');
      if (wait.timedOut || wait.cancelError != null) return {...wait, now, fresh: null};
      const fresh = shown();
      return {timedOut: false, timeoutStage: null, now, fresh};
    });
    const backIssue = waitIssue('wheel-back refresh', back);
    if (backIssue) {
      problems.push(backIssue);
      return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel, clipped, wheels, back}};
    }
    if (!back.now.whole) problems.push(`the wheel did not bring the figure back whole into the window (${JSON.stringify(wheels)})`);
    if (!back.now.focus) problems.push('focus left Zoom in');
    if (back.now.inset !== base) problems.push(`back in view, the pane inset is ${back.now.inset}, not the whole pane's ${base}`);
    if (!back.now.offer) {
      if (!back.now.cardVisible) problems.push('back in view, the docked card is hidden or has zero size');
      if (!back.now.cueVisible) problems.push('back in view, the docked inspector cue is hidden or has zero size');
      if (!back.now.cueInDock) problems.push('back in view, the docked inspector cue does not overlap the visible dock shell');
      if (back.now.side === 'top' && Math.abs(back.now.card[1]) > 1) problems.push(`back in view, the top-docked card is ${back.now.card[1]}px from the pane's top edge`);
      else if (back.now.side === 'bottom' && Math.abs(back.now.card[3]) > 1) problems.push(`back in view, the bottom-docked card is ${back.now.card[3]}px from the pane's bottom edge`);
      else if (back.now.side !== 'top' && back.now.side !== 'bottom') problems.push(`back in view, unexpected dock vertical side ${back.now.side}`);
    } else if (back.now.offer === 'edge') {
      const b = back.now.button;
      if (!b || b[2] <= 0 || b[3] <= 0 || b[0] < -1 || b[1] < -1 || b[4] < -1 || b[5] < -1) {
        problems.push(`back in view with edge offer, Show details is missing or outside the pane (${JSON.stringify(b)})`);
      }
    }
    if (JSON.stringify(back.now) !== JSON.stringify(back.fresh)) problems.push(`back in view, the card is not where the frame places it afresh: ${JSON.stringify(back.now)} against ${JSON.stringify(back.fresh)}`);
    return {problems, measured: {afterHold, afterPreventedTab, afterSameHandlerPreventedTab, afterStoppedFocusin, afterOptionsFallback, afterShift, afterWheel, clipped, wheels, back}};
  } finally {
    if (typeof page.isClosed !== 'function' || !page.isClosed()) {
      let cleanupRes;
      try {
        cleanupRes = await page.evaluate(() => {
          const fallbackFmt = err => {
            if (typeof err === 'string') return err;
            let stack = null, text = null;
            try { if (err && typeof err === 'object') { const s = err.stack; if (typeof s === 'string' && s) stack = s; } } catch {}
            try { const t = String(err); if (typeof t === 'string') text = t; } catch {}
            if (stack) {
              try { return text && !stack.includes(text) ? `${text}\n${stack}` : stack; }
              catch { return text ? `${text}\n${stack}` : stack; }
            }
            if (text !== null) return text;
            try { const tag = Object.prototype.toString.call(err); if (typeof tag === 'string') return tag; } catch {}
            return '[unformattable cleanup error]';
          };
          const safeFmt = err => {
            try {
              if (typeof window.rgdInset?.safeFmt === 'function') {
                const out = window.rgdInset.safeFmt(err);
                if (typeof out === 'string') return out;
              }
            } catch {}
            return fallbackFmt(err);
          };
          let hasErr = false, cleanupError = null;
          try {
            const state = window.rgdInset;
            if (!state) return {cleanupError: null};
            for (const fn of [state.cleanupArmed, state.cleanupPrevented, state.cleanupSameHandler, state.cleanupStopped, state.cleanupOptions, state.restoreRaf, state.restoreOffer, state.cancelAllPendingFrames]) {
              try { fn?.(); } catch (err) { if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; } }
            }
            try {
              if (state.decoys) for (const b of state.decoys) b.remove();
              state.patch?.querySelectorAll('button').forEach(btn => btn.remove());
              state.patch?.remove();
            } catch (err) {
              if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
            }
            delete window.rgdInset;
          } catch (err) {
            if (!hasErr) { cleanupError = safeFmt(err); hasErr = true; }
          }
          return {cleanupError: hasErr ? cleanupError : null};
        });
      } catch (err) {
        if (!isTransportClosed(page, err)) throw err;
      }
      if (cleanupRes && cleanupRes.cleanupError !== null && cleanupRes.cleanupError !== undefined) throw new Error(cleanupRes.cleanupError);
    }
  }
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
