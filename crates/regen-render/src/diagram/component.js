/* SPDX-License-Identifier: Apache-2.0
 * Read-only exploration. Rust supplies all paint frames; this controller never
 * derives colors, evaluates palette rules or calls a workflow/model backend.
 */
(() => {
  'use strict';
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const staticMotion = new URL(location.href).searchParams.get('motion') === 'static';
  const record = value => value !== null && typeof value === 'object' && !Array.isArray(value);
  const key = selection => selection ? `${selection.kind}:${selection.id}` : '';
  const text = (tag, value, className) => { const element = document.createElement(tag); element.textContent = value; if (className) element.className = className; return element; };
  function icon(control, name, path) {
    control.setAttribute('aria-label', name); control.title = name;
    control.innerHTML = `<svg class="rgd-control-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="${path}"/></svg>`;
  }
  // A view may carry several drawings of itself; the page's width picks one.
  const drawings = view => [...view.querySelectorAll('svg.rgd-svg')];
  const shown = view => { const all = drawings(view); return all.find(drawing => getComputedStyle(drawing).display !== 'none') || all[0]; };
  const live = (view, objects) => { const drawing = shown(view); return (objects || []).filter(object => drawing.contains(object)); };
  // Window and document listeners end with their book: a page that redraws a book in place
  // unmounts the old one, so no listener outlives the drawing it serves.
  const lifetimes = new WeakMap();
  function mount(book) {
    if (book.hasAttribute('data-rgd-mounted')) return;
    const views = [...book.querySelectorAll(':scope > .rgd-view')];
    if (!views.length) return;
    const lifetime = new AbortController(), signal = lifetime.signal; lifetimes.set(book, lifetime);
    const byId = new Map(views.map(view => [view.id, view]));
    const cameras = new Map();
    signal.addEventListener('abort', () => { for (const camera of cameras.values()) camera.destroy(); }, {once:true});
    const status = book.querySelector('.rgd-status');
    let picker, locationName, up, path;
    const template = book.querySelector(':scope > template[data-rgd-colors]');
    if (!template || template.content.textContent.length > 1048576) throw new Error('Missing or oversized native color table.');
    const colors = JSON.parse(template.content.textContent);
    if (colors.format !== 'regen.diagram-colors/1' || !Array.isArray(colors.styles) || !colors.styles.length || colors.styles.length > 2048
      || !Array.isArray(colors.views) || colors.views.length !== views.length) throw new Error('Invalid native color table.');
    for (const style of colors.styles) for (const appearance of ['light', 'dark']) {
      if (!record(style[appearance]) || !['fill', 'stroke', 'text', 'label'].every(role => /^#[0-9a-f]{6}$/i.test(style[appearance][role]))) throw new Error('Invalid native paint.');
    }
    const bindings = new Map();
    for (const view of views) {
      const palette = colors.views.find(item => item.id === view.dataset.rgdView);
      if (!palette || !Array.isArray(palette.elements) || palette.elements.length > 28 || !Array.isArray(palette.frames)
        || palette.frames.length !== palette.elements.length + 1) throw new Error('Incomplete native selection frames.');
      const frames = new Map(), elements = new Set(palette.elements.map(element => key(element)));
      if (elements.size !== palette.elements.length || palette.elements.some(element => !['node', 'edge'].includes(element.kind))) throw new Error('Invalid native element table.');
      for (const frame of palette.frames) {
        const identity = key(frame.selection);
        if ((identity && !elements.has(identity)) || frames.has(identity) || frame.paints.length !== palette.elements.length
          || frame.explanations.length !== palette.elements.length || frame.paints.some(index => !Number.isInteger(index) || index < 0 || index >= colors.styles.length)
          || frame.explanations.some(reason => typeof reason !== 'string' || reason.length > 32768)) throw new Error('Invalid native selection frame.');
        frames.set(identity, frame);
      }
      if (!frames.has('')) throw new Error('Native initial paint frame is absent.');
      const objects = new Map(), details = new Map(), labels = new Map(), edges = new Map();
      for (const node of view.querySelectorAll('svg [data-node]')) {
        const identity = `node:${node.dataset.node}`; if (!objects.has(identity)) objects.set(identity, []); objects.get(identity).push(node);
      }
      for (const edge of view.querySelectorAll('svg [data-edge],svg [data-edge-label]')) {
        const identity = `edge:${edge.dataset.edge || edge.dataset.edgeLabel}`; if (!objects.has(identity)) objects.set(identity, []); objects.get(identity).push(edge);
      }
      for (const detail of view.querySelectorAll('[data-detail-node]')) {
        const identity = `node:${detail.dataset.detailNode}`; details.set(identity, detail); labels.set(identity, detail.querySelector('summary')?.textContent || detail.dataset.detailNode);
      }
      for (const detail of view.querySelectorAll('[data-detail-edge]')) {
        const identity = `edge:${detail.dataset.detailEdge}`; details.set(identity, detail);
        const payload = detail.querySelector('pre code')?.textContent;
        if (!payload || payload.length > 65536) throw new Error('Missing or oversized relationship record.');
        const value = JSON.parse(payload); edges.set(value.id, value); labels.set(identity, value.label || value.id);
      }
      if (palette.elements.some(element => !objects.has(key(element)) || !details.has(key(element)))) throw new Error('Native selection target is absent.');
      bindings.set(view, { palette, frames, objects, details, labels, edges });
    }
    let active = views.find(view => view.dataset.rgdView === book.dataset.rgdInitial) || views[0];
    const outline = book.querySelector(':scope > .rgd-case-outline'), caseKey = book.querySelector(':scope > .rgd-case-key');
    const aliases = new Map(), rows = outline ? [...outline.querySelectorAll('[data-case-node]')] : [];
    for (const row of rows) for (const alias of row.dataset.caseAliases.split(' ')) aliases.set(alias, row);
    let caseMode = outline ? 'outline' : 'diagram';
    const caseRow = (view, id) => aliases.get(`${view.id}-node-${id}`);
    const rowHead = row => row.querySelector('.rgd-case-row');
    function markRow(current) {
      for (const row of rows) {
        row.toggleAttribute('data-case-selected', row === current);
        if (row === current) rowHead(row).setAttribute('aria-current','true');
        else rowHead(row).removeAttribute('aria-current');
      }
    }
    function revealRow(row, focus) {
      if (!row) return;
      for (let p = outline.parentElement; p; p = p.parentElement) if (p.tagName === 'DETAILS') p.open = true;
      for (let p = row.parentElement; p && p !== outline; p = p.parentElement) if (p.tagName === 'DETAILS') p.open = true;
      if (focus) { const head = rowHead(row); head.focus({preventScroll:true}); head.scrollIntoView({block:'nearest'}); }
    }
    let trail = [active], animation = null, printState;
    const selections = new Map(), cues = new Map(), colorRows = new Map();
    let cameraSave = null;
    const announce = message => { if (status) status.textContent = message; };
    const viewHeading = view => view.querySelector(`#${CSS.escape(view.getAttribute('aria-labelledby'))}`);
    const title = view => viewHeading(view)?.textContent || view.dataset.rgdView;
    function emitSelection(view) {
      if (view !== active) return;
      const selection = selections.get(view);
      book.dispatchEvent(new CustomEvent('regen:diagram-select', { bubbles: true, detail: {view:view.dataset.rgdView,node:selection?.kind==='node'?selection.id:null,edge:selection?.kind==='edge'?selection.id:null} }));
    }
    function selectionHref(view, selection) {
      return `#${graphAnchor(view, bindings.get(view).objects.get(key(selection)))?.id || view.id}`;
    }
    function enterView(destination, direction = 'jump', index = null) {
      saveNavigation(location.href, true);
      trail = direction === 'back' ? trail.slice(0, index + 1) : direction === 'forward' ? [...trail, destination] : [destination];
      show(destination, true, direction);
      if (picker) picker.open = false;
      saveNavigation(`#${destination.id}`);
    }
    function transition(view, direction) {
      animation?.cancel(); animation = null; book.dataset.rgdNavigation = direction;
      if (reduced.matches || staticMotion || document.hidden || !view.animate) { book.dataset.rgdMotion = 'static'; return; }
      book.dataset.rgdMotion = 'moving';
      const clip = direction === 'back' ? 'inset(0 6px 0 0)' : direction === 'forward' ? 'inset(0 0 0 6px)' : 'inset(0)';
      animation = view.animate([{ opacity: .88, clipPath: clip }, { opacity: 1, clipPath: 'inset(0)' }],
        { duration: 180, easing: 'cubic-bezier(.16,1,.3,1)' });
      animation.onfinish = () => { animation = null; book.dataset.rgdMotion = 'settled'; };
    }
    function settle() { animation?.finish(); animation = null; book.dataset.rgdMotion = 'static'; }
    function saveNavigation(url, replace = false) {
      const previous = history.state; let next = previous;
      if (previous === null || record(previous)) {
        const paths = record(previous?.regenDiagramTrails) ? previous.regenDiagramTrails : {};
        const focus = record(previous?.regenDiagramFocus) ? previous.regenDiagramFocus : {};
        next = { ...previous, regenDiagramTrails: { ...paths, [book.id]: trail.map(view => view.id) },
          regenDiagramCameras: { ...(record(previous?.regenDiagramCameras) ? previous.regenDiagramCameras : {}), [book.id]: views.map(view => ({ view: view.id, camera: cameras.get(view)?.snapshot() })) },
          regenDiagramFocus: { ...focus, [book.id]: [...selections].map(([view, selected]) => ({ view: view.id, selection: selected })) } };
      }
      history[replace ? 'replaceState' : 'pushState'](next, '', url);
    }
    function savedTrail(view) {
      const ids = history.state?.regenDiagramTrails?.[book.id];
      if (!Array.isArray(ids) || !ids.length || ids.length > 6) return undefined;
      const candidates = ids.map(id => byId.get(id));
      if (candidates.at(-1) !== view || candidates.some(candidate => !candidate)) return undefined;
      return candidates.every((candidate, index) => index === 0 || [...candidates[index - 1].querySelectorAll('[data-rgd-child]')]
        .some(link => link.getAttribute('href') === `#${candidate.id}`)) ? candidates : undefined;
    }
    function crumbs() {
      if (!picker) return;
      locationName.textContent = title(active);
      locationName.setAttribute('aria-label', `${title(active)}: exploration path and views`);
      up.hidden = trail.length < 2;
      if (!up.hidden) {
        up.href = `#${trail.at(-2).id}`; up.dataset.rgdTrailIndex = String(trail.length - 2);
        up.setAttribute('aria-label', `Up to ${title(trail.at(-2))}`);
      }
      path.replaceChildren();
      trail.forEach((view, index) => {
        const current = index === trail.length - 1, item = document.createElement('li');
        const label = text(current ? 'span' : 'a', title(view));
        if (current) label.setAttribute('aria-current', 'location');
        else { label.href = `#${view.id}`; label.dataset.rgdTrailIndex = String(index); }
        item.append(label); path.append(item);
      });
    }
    function paint(view, selection) {
      const binding = bindings.get(view), frame = binding.frames.get(key(selection));
      if (!frame) throw new Error('Selection has no native paint frame.');
      binding.palette.elements.forEach((element, index) => {
        for (const object of binding.objects.get(key(element))) object.dataset.rgdPaint = String(frame.paints[index]);
      });
      const rows = colorRows.get(view);
      if (rows) binding.palette.elements.forEach((element, index) => {
        const row = rows.get(key(element)); row.sample.dataset.rgdPaint = String(frame.paints[index]); row.reason.textContent = frame.explanations[index];
      });
    }
    function endpoints(edge) {
      return edge.before || edge.after ? [edge.before, edge.after].filter(Boolean).flatMap(value => [value.from, value.to]) : [edge.from, edge.to];
    }
    const roleKeys = book.closest('.rgd-slot').querySelectorAll(':scope > .rgd-key-shelf > [data-rgd-key-view]');
    function show(view, focus = false, direction = 'jump') {
      active = view;
      views.forEach(candidate => { candidate.hidden = caseMode === 'outline' || candidate !== view; candidate.inert = candidate.hidden; });
      for (const list of roleKeys) list.toggleAttribute('data-current', list.dataset.rgdKeyView === view.dataset.rgdView);
      book.querySelectorAll('[data-rgd-view-link]').forEach(anchor => {
        if (anchor.getAttribute('href') === `#${view.id}`) anchor.setAttribute('aria-current', 'location'); else anchor.removeAttribute('aria-current');
      });
      crumbs(); paint(view, selections.get(view) || null);
      cameras.get(view)?.refresh();
      const selection = selections.get(view); if (selection) cameras.get(view)?.selection(boxes(view, bindings.get(view).objects.get(key(selection))), {reframe:false});
      book.dispatchEvent(new CustomEvent('regen:diagram-view', { bubbles: true, detail: { view: view.dataset.rgdView } }));
      emitSelection(view);
      if (focus) { (locationName || viewHeading(view))?.focus({ preventScroll: true }); transition(view, direction); }
      announce(`${title(view)}. ${bindings.get(view).palette.elements.length} components and relationships.`);
    }
    function elementLink(view, selection, label) {
      const detail = bindings.get(view).details.get(key(selection)), anchor = text('a', label);
      anchor.href = `#${detail.id}`; anchor.dataset.rgdSelectKind = selection.kind; anchor.dataset.rgdSelectId = selection.id;
      return anchor;
    }
    function pairs(edge) {
      return edge.before || edge.after ? [edge.before, edge.after].filter(Boolean).map(value => [value.from, value.to]) : [[edge.from, edge.to]];
    }
    function nodeIds(view) { return bindings.get(view).palette.elements.filter(element => element.kind === 'node').map(element => element.id); }
    // Entry components have no incoming relationship; they open the reading order.
    function entries(view) {
      const targets = new Set([...bindings.get(view).edges.values()].flatMap(edge => pairs(edge).map(pair => pair[1])));
      const ids = nodeIds(view), open = ids.filter(id => !targets.has(id));
      return [...open, ...ids.filter(id => targets.has(id))];
    }
    function nodeBoxes(view, id) { return boxes(view, bindings.get(view).objects.get(`node:${id}`)); }
    // Opening frame: drawn components, relationships and zones. A distant legend
    // strip stays reachable through Fit view without shrinking the names.
    function contentFrame(view) {
      const world = shown(view), geometry = world.querySelector(':scope > g[id]'), size = world.viewBox.baseVal;
      if (world.hasAttribute('data-rgd-fitted')) return [size.x, size.y, size.width, size.height];
      const parts = [...geometry.children], rule = parts.findLast(part => part.matches('line.rgd-rule') && Math.abs(Number(part.getAttribute('y1')) - (size.height - 64)) < 1);
      const drawn = boxes(view, rule ? parts.slice(0, parts.indexOf(rule)) : parts);
      if (!drawn.length) return [size.x, size.y, size.width, size.height];
      const left = Math.min(...drawn.map(b=>b[0])), top = Math.min(...drawn.map(b=>b[1])), right = Math.max(...drawn.map(b=>b[0]+b[2])), bottom = Math.max(...drawn.map(b=>b[1]+b[3]));
      const framed = (x, y, r, b) => { const fx = Math.max(size.x, x - 20), fy = Math.max(size.y, y - 20); return [fx, fy, Math.min(size.x + size.width, r + 20) - fx, Math.min(size.y + size.height, b + 20) - fy]; };
      const content = framed(left, top, right, bottom);
      return rule ? [framed(Math.min(left, 40), top, Math.max(right, size.width - 40), size.height - 32), content] : [content];
    }
    function rove(view, anchor) {
      if (!anchor) return;
      for (const item of view.querySelectorAll('svg.rgd-svg a')) item.setAttribute('tabindex', item === anchor ? '0' : '-1');
    }
    // The component the keyboard enters first: the selection, else the entry.
    function entry(view) {
      const binding = bindings.get(view), selection = selections.get(view);
      return graphAnchor(view, binding.objects.get(selection?.kind === 'node' ? key(selection) : `node:${entries(view)[0]}`));
    }
    // One neighbour by name; the relation's own label, where it has one, reads beside it.
    function relationRow(view, node, edge) {
      const binding = bindings.get(view), row = document.createElement('li');
      // A GSN challenge may point at a relationship instead of an element.
      const target = !binding.details.has(`node:${node}`) && binding.details.has(`edge:${node}`) ? { kind: 'edge', id: node } : { kind: 'node', id: node };
      const label = binding.labels.get(key(target));
      const link = elementLink(view, target, outline ? node : label);
      if (outline) {
        const detail = binding.details.get(key(target)), edgeTarget = binding.edges.get(target.id);
        const statement = detail.querySelector('[data-rgd-statement]')?.textContent || detail.querySelector('[data-rgd-description]')?.textContent
          || (edgeTarget && !edgeTarget.label ? `${edgeTarget.from} → ${edgeTarget.to}` : label);
        link.append(text('span', statement, 'rgd-focus-target'));
        link.title = statement; link.setAttribute('aria-label', `${node}: ${statement}`);
      }
      // A GSN relation carries no label; its kind reads beside the neighbour instead.
      const relation = edge.label || ({ supported_by: 'supported by', in_context_of: 'in context of', challenges: 'challenges' })[edge.relation];
      if (relation) link.append(text('span', relation, 'rgd-focus-relation'));
      row.append(link);
      return row;
    }
    function makeTools(view) {
      let beforeMore = null;
      const binding = bindings.get(view), sub = `h${Math.min(6, Number(viewHeading(view)?.tagName.slice(1) || 3) + 1)}`;
      // Each detail panel is a landmark named after its own view, so names stay unique on a page.
      // It holds the name and kind, the short description, the neighbours by name and the one authored link.
      const cue = document.createElement('section'); cue.className = 'rgd-focus-cue'; cue.setAttribute('aria-label', `${title(view)} inspector`);
      const heading = document.createElement('div'); heading.className = 'rgd-focus-heading';
      const name = text('strong', ''); name.tabIndex = -1; const actions = document.createElement('div'); actions.className = 'rgd-focus-actions';
      const clearButton = text('button', ''); clearButton.type = 'button'; clearButton.dataset.rgdAction = 'clear'; actions.append(clearButton);
      const meta = text('p', '', 'rgd-focus-meta'), description = text('p', '', 'rgd-focus-description');
      // An assurance-case element adds its statement and the file its Solution cites.
      const statement = text('p', '', 'rgd-focus-statement'), evidence = document.createElement('dl'); evidence.className = 'rgd-focus-evidence';
      const lists = {};
      const relations = document.createElement('div'); relations.className = 'rgd-focus-relations';
      for (const [direction, label] of [['to', 'Leads to'], ['from', 'Comes from']]) {
        const group = document.createElement('section'); group.dataset.rgdDirection = direction;
        const list = document.createElement('ul'); group.append(text(sub, label), list); relations.append(group); lists[direction] = { group, list };
      }
      const explore = text('p', '', 'rgd-focus-next');
      // Text, source and settings remain available independently of the line key.
      const more = document.createElement('details'); more.className = 'rgd-more';
      const summary = text('summary', ''); icon(summary, 'Diagram text and settings', 'M4 5h16M4 10h16M4 15h10M4 20h10');
      more.append(summary);
      // Keep the full notation descriptions available in the text alternative.
      const lines = view.querySelector(':scope > .rgd-line-key'); if (lines) more.append(lines);
      heading.append(name, meta, actions);
      const bodyText=text('div','','rgd-focus-copy'), related=text('div','','rgd-focus-links'), columns=text('div','','rgd-focus-columns');
      bodyText.append(statement,description,explore); related.append(evidence,relations); columns.append(bodyText,related);
      cue.append(heading, columns); view.querySelector('figure').after(more);
      cue.hidden = true;
      cues.set(view, { cue, name, meta, statement, description, evidence, relations, lists, explore, more });
      // Every drawing of the view gets its own anchor identities; the first keeps the plain ones.
      drawings(view).forEach((drawing, index) => {
        const stem = index ? `${view.id}-a${index}` : view.id; drawing.id = `${stem}-world`;
        for (const title of drawing.querySelectorAll('a > title,g > title:not([id])')) {
          title.parentElement.setAttribute('aria-label',title.textContent); title.remove();
        }
        for (const [identity, objects] of binding.objects) {
          const anchor = objects.find(object => drawing.contains(object))?.closest('a'); if (anchor) anchor.id = `${stem}-select-${identity.replace(':', '-')}`;
        }
      });
      for (const anchor of view.querySelectorAll('svg.rgd-svg a.rgd-node')) anchor.setAttribute('aria-keyshortcuts', 'ArrowRight ArrowLeft ArrowDown ArrowUp Enter Shift+Enter');
      rove(view, entry(view));
      const world = shown(view), box = drawing => drawing.getAttribute('viewBox').split(/\s+/).map(Number);
      const fitted = () => shown(view).hasAttribute('data-rgd-fitted');
      const options = JSON.parse(view.dataset.rgvOptions || '{}');
      cameras.set(view, window.RegenViewport.mount(view.querySelector('.rgd-scroll'), {
        surface: world, world: box(world), options,
        reading: {
          frame: () => contentFrame(view),
          anchor: () => outline ? caseAnchor(view) : nodeBoxes(view, entries(view)[0])[0] || null,
          landmarks: () => nodeIds(view).flatMap(id => nodeBoxes(view, id)),
          // A fitted drawing carries its own margin and reads at its native size:
          // names at 12px and labels at 11px, enlarged by up to a third in a wide column.
          pad: () => fitted() ? 0 : 16, legible: () => fitted() ? .999 : .85, maximum: 4/3,
          present: () => { const drawing = shown(view); return {surface: drawing, world: box(drawing)}; },
        },
        // The page chose another drawing: keep keyboard entry, selection and inspector with it.
        onPresent: () => {
          const focused = view.contains(document.activeElement) && document.activeElement.closest('svg.rgd-svg');
          rove(view, entry(view)); if (focused) entry(view)?.focus({ preventScroll: true });
          const selection = selections.get(view);
          requestAnimationFrame(() => { if (selection) cameras.get(view)?.selection(boxes(view, binding.objects.get(key(selection))), {reframe:false}); });
        },
        onOptions: options => { cue.hidden = !options.inspector || !selections.has(view); },
        onReset: () => {
          if (!selections.has(view)) { announce('Opening view restored.'); return; }
          clear(view, { reframe: false }); saveNavigation(`#${view.id}`); announce('Selection cleared; opening view restored.');
        },
        onPick: ([x,y]) => {
          for (const objects of binding.objects.values()) {
            const node = objects.find(object=>object.hasAttribute('data-node')); if (!node) continue;
            if (!boxes(view,objects).some(([left,top,width,height])=>x>=left && x<=left+width && y>=top && y<=top+height)) continue;
            const selection = {kind:'node',id:node.dataset.node}; select(view,selection,{animate:false});
            saveNavigation(selectionHref(view, selection)); return true;
          }
          return false;
        },
        onCamera: () => {
          beforeMore = null;
          if (!book.hasAttribute('data-rgd-mounted') || cameraSave !== null) return;
          cameraSave = requestAnimationFrame(() => { cameraSave = null; saveNavigation(location.href, true); });
        }
      }));
      // Every drawing joins the camera's stage, in its authored order: widest first.
      const stage = world.parentElement; for (const drawing of drawings(view)) stage.append(drawing);
      const tip=text('span','','rgd-tool-tip'); tip.hidden=true; tip.setAttribute('role','tooltip'); cameras.get(view).overlay(tip);
      const labelTool = event => {
        const owner=event.target.closest('button[aria-label],summary[aria-label]');
        const focused=(event.type==='focusin'?event.target:document.activeElement)?.closest('[data-node]');
        const node=event.target.closest('[data-node]') || (controls.contains(focused)?focused:null);
        const mark=node?.querySelector('[data-rgd-state]');
        tip.textContent=owner?.getAttribute('aria-label') || mark?.dataset.rgdState || ''; tip.hidden=!tip.textContent;
        if(mark){
          const pane=tip.parentElement.getBoundingClientRect(), rect=mark.getBoundingClientRect();
          tip.style.inset=`${Math.max(4,Math.min(rect.top-pane.top-tip.offsetHeight-3,pane.height-tip.offsetHeight-4))}px auto auto ${Math.max(4,Math.min(rect.left-pane.left,pane.width-tip.offsetWidth-4))}px`;
        }else tip.style.removeProperty('inset');
      };
      const controls=view.querySelector('.rgv-canvas');
      for(const type of ['focusin','pointerover']) controls.addEventListener(type,labelTool,{signal});
      controls.addEventListener('focusout',()=>{tip.hidden=true;},{signal});
      controls.addEventListener('pointerleave',()=>{if(!controls.contains(document.activeElement)) tip.hidden=true;},{signal});
      const labels = new Set();
      const layout = world.dataset.diagram;
      // Families with a key on the canvas need no second one. Fitted views
      // use the actual connector stroke and the native relationship record.
      if (world.hasAttribute('data-rgd-fitted')) for (const path of world.querySelectorAll('path.rgd-connector')) {
        const edge = binding.edges.get(path.dataset.edge), dashed = path.hasAttribute('stroke-dasharray');
        const label = {in_context_of:'Hollow arrow: context', challenges:'Open dashed arrow: challenge',
          read:'Light dashed line: read', reference:'Light dashed line: reference', trigger:'Dashed line: trigger'}[edge?.relation];
        if (label) labels.add(label);
        else if (dashed) labels.add(path.classList.contains('rgd-accent') ? 'Dashed return: cycle' : 'Dashed line: optional');
        else if (layout === 'data_flow' && path.classList.contains('rgd-link')) labels.add('Coloured line: handover');
      }
      if (labels.size) {
        const about = text('button','', 'rgd-about'); about.type='button';
        icon(about, 'About this diagram', 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18Zm0-10v6m0-10v1');
        const panel = text('ul','','rgd-about-key'); panel.id=`${view.id}-line-styles`; panel.hidden=true;
        panel.setAttribute('aria-label','Line styles'); about.setAttribute('aria-controls',panel.id);
        for (const label of labels) panel.append(text('li',label));
        const open = value => {panel.hidden=!value; about.setAttribute('aria-expanded',String(value));};
        open(false); about.addEventListener('click',()=>open(panel.hidden),{signal});
        document.addEventListener('pointerdown',event=>{if(!panel.hidden && !panel.contains(event.target) && !about.contains(event.target)) open(false);},{signal});
        view.addEventListener('keydown',event=>{if(event.key==='Escape' && !panel.hidden){event.preventDefault();event.stopPropagation();open(false);about.focus({preventScroll:true});}},{signal});
        view.querySelector('.rgv-tools').append(about); cameras.get(view).overlay(panel);
      }
      cameras.get(view).inspect(cue, clearButton); idle(view);
      view.querySelector('.rgv-canvas').append(more);
      more.append(view.querySelector('.rgv-options'));
      const records = document.createElement('details'); records.className = 'rgd-source-records';
      records.append(text('summary', 'Complete component and relationship source'));
      const returnButton = text('button', 'Return to canvas'); returnButton.type = 'button'; returnButton.dataset.rgdAction = 'return'; records.append(returnButton);
      for (const source of view.querySelectorAll(':scope > .rgd-details,:scope > .rgd-relations')) records.append(source);
      const colorKey = view.querySelector(':scope > .rgd-color-key'), rows = new Map();
      if (!colorKey) throw new Error('Native color key is absent.');
      more.append(colorKey, records);
      const boundary = book.querySelector(':scope > .rgd-boundary-note'); if (boundary) { more.append(text('p', boundary.textContent, 'rgd-boundary-note')); boundary.hidden = true; }
      const body = document.createElement('div'); body.className = 'rgd-more-body';
      body.append(...[...more.children].slice(1)); more.append(body);
      window.RegenContainScroll(body,signal);
      const camera = cameras.get(view);
      const closeMore = () => {
        more.open = records.open = false;
        camera.refresh();
        if (beforeMore) camera.restore(beforeMore);
        beforeMore = null;
      };
      cues.get(view).closeMore = closeMore;
      const toggleMore = event => {
        event.preventDefault();
        if (more.open) { closeMore(); summary.focus({preventScroll:true}); return; }
        const before = camera.snapshot(), selected = selections.get(view);
        more.open = true; camera.refresh();
        camera.focus(selected ? boxes(view, binding.objects.get(key(selected))) : [[...before.center,0,0]]);
        beforeMore = before;
        const heading = viewHeading(view);
        body.scrollTop = 0; (body.contains(heading) ? heading : records.querySelector('summary'))?.focus({preventScroll:true});
      };
      summary.addEventListener('click', toggleMore, {signal});
      const toggleSource = event => {
        event.preventDefault(); records.open = !records.open;
        if (records.open) { body.scrollTop = 0; returnButton.dataset.fromMore = ''; returnButton.focus({preventScroll:true}); }
        else delete returnButton.dataset.fromMore;
      };
      records.querySelector('summary').addEventListener('click', toggleSource, {signal});
      for (const item of colorKey.querySelectorAll('[data-rgd-color-kind]')) {
        const identity = `${item.dataset.rgdColorKind}:${item.dataset.rgdColorId}`;
        const sample = item.querySelector('.rgd-color-sample'), reason = item.querySelector('.rgd-color-reason');
        if (!sample || !reason || rows.has(identity)) throw new Error('Native color key is incomplete.');
        rows.set(identity, { sample, reason });
      }
      if (binding.palette.elements.some(element => !rows.has(key(element)))) throw new Error('Native color key has no element row.');
      colorRows.set(view, rows);
    }
    function uprightCase(view) {
      const frame = outline && view.closest('.rgd-case-frame:not([data-rg-full])');
      return frame && frame.clientHeight > frame.clientWidth && caseMode === 'diagram';
    }
    function caseAnchor(view) {
      const selection = selections.get(view), host = view.querySelector('.rgd-scroll');
      const id = selection?.id || nodeIds(view)[0], binding = bindings.get(view);
      const own = boxes(view, binding.objects.get(selection ? key(selection) : `node:${id}`))[0];
      if (!own) return null;
      if (!selection) return [own[0], shown(view).viewBox.baseVal.y, own[2], host.clientHeight];
      // Spend spare track space toward the parent first, then other support.
      // Clip the context, never shrink the selected element to fit a distant goal.
      const support = [...binding.edges.values()].filter(e => e.relation === 'supported_by');
      const parents = support.filter(e => e.to === id).map(e => e.from);
      const nearby = new Set([...parents, ...support.filter(e => e.from === id || parents.includes(e.from)).map(e => e.to)]);
      const area = [...own], room = [host.clientWidth - 16, host.clientHeight - 16];
      for (const next of nearby) {
        const b = nodeBoxes(view,next)[0]; if (!b) continue;
        for (const axis of [0,1]) {
          const length = axis + 2, spare = Math.max(0, room[axis] - area[length]);
          const before = Math.min(spare, Math.max(0, area[axis] - b[axis]));
          const after = Math.min(spare - before, Math.max(0, b[axis]+b[length] - area[axis]-area[length]));
          area[axis] -= before; area[length] += before + after;
        }
      }
      return area;
    }
    function boxes(view, objects) {
      const svg = shown(view), inverse = svg.getScreenCTM()?.inverse(); if (!inverse) return [];
      return (objects || []).filter(element => svg.contains(element) && element.getBBox && element.getScreenCTM()).map(element => {
        const box = element.getBBox(), matrix = inverse.multiply(element.getScreenCTM());
        const points = [[box.x,box.y],[box.x+box.width,box.y],[box.x,box.y+box.height],[box.x+box.width,box.y+box.height]].map(([x,y]) => new DOMPoint(x,y).matrixTransform(matrix));
        const x = Math.min(...points.map(p=>p.x)), y = Math.min(...points.map(p=>p.y));
        return [x,y,Math.max(...points.map(p=>p.x))-x,Math.max(...points.map(p=>p.y))-y];
      }).filter(box => box[2] || box[3]);
    }
    function graphAnchor(view, objects) {
      for (const object of live(view, objects)) { const anchor = object.closest('a'); if (anchor) return anchor; }
      return null;
    }
    function select(view, selection, { details = false, animate = true, reframe = true, inspect } = {}) {
      const binding = bindings.get(view), identity = key(selection), detail = binding.details.get(identity);
      if (!detail) return;
      selections.set(view, selection);
      view.querySelectorAll('[data-selected],[data-near-focus],[data-relation-focus]').forEach(item => {
        item.removeAttribute('data-selected'); item.removeAttribute('data-near-focus'); item.removeAttribute('data-relation-focus');
      });
      for (const object of binding.objects.get(identity)) object.dataset.selected = '';
      detail.dataset.selected = ''; paint(view, selection);
      const related = new Set(), cue = cues.get(view);
      for (const { list } of Object.values(cue.lists)) list.replaceChildren();
      for (const [id, edge] of binding.edges) {
        const nodes = endpoints(edge);
        // A challenge to the selected relationship also reads as one of its relations.
        const challenging = selection.kind === 'edge' && edge.relation === 'challenges' && edge.to === selection.id;
        if (challenging) {
          related.add(`edge:${id}`); related.add(`node:${edge.from}`);
          for (const object of binding.objects.get(`edge:${id}`) || []) object.dataset.relationFocus = '';
          cue.lists.from.list.append(relationRow(view, edge.from, edge));
          continue;
        }
        if (!((selection.kind === 'node' && nodes.includes(selection.id)) || (selection.kind === 'edge' && id === selection.id))) continue;
        related.add(`edge:${id}`);
        for (const object of binding.objects.get(`edge:${id}`) || []) object.dataset.relationFocus = '';
        for (const node of nodes) {
          related.add(`node:${node}`);
          for (const object of binding.objects.get(`node:${node}`) || []) object.dataset.nearFocus = '';
        }
        if (!binding.details.has(`edge:${id}`)) continue;
        for (const [from, to] of pairs(edge)) {
          if (selection.kind === 'edge') { cue.lists.from.list.append(relationRow(view, from, edge)); cue.lists.to.list.append(relationRow(view, to, edge)); }
          else { if (from === selection.id) cue.lists.to.list.append(relationRow(view, to, edge)); if (to === selection.id) cue.lists.from.list.append(relationRow(view, from, edge)); }
        }
      }
      related.delete(identity);
      const opening = inspect === undefined && uprightCase(view) && !cameras.get(view).options().inspector;
      if (opening || inspect !== undefined) cameras.get(view).showInspector(opening || inspect);
      cue.cue.hidden = !cameras.get(view).options().inspector; cue.cue.dataset.rgdSelected = selection.kind; cue.name.textContent = binding.labels.get(identity);
      const technical = detail.querySelector(':scope > [data-rgd-technical]')?.textContent || '';
      const marks = detail.querySelector(':scope > [data-rgd-case-marks]')?.textContent || '';
      cue.meta.textContent = [detail.dataset.rgdType, marks, technical].filter(Boolean).join(', '); cue.meta.hidden = !cue.meta.textContent;
      if (outline) {
        const row = selection.kind === 'node' && caseRow(view,selection.id);
        markRow(row);
        if (row) {
          const meta = row.querySelector('.rgd-case-meta').cloneNode(true);
          cue.name.textContent = selection.id; meta.querySelector('strong')?.remove();
          cue.meta.replaceChildren(meta); cue.meta.dataset.rgdPaint=row.dataset.rgdPaint; cue.meta.hidden=false;
        } else delete cue.meta.dataset.rgdPaint;
      }
      const said = detail.querySelector(':scope > [data-rgd-statement]')?.textContent || '';
      cue.statement.textContent = said; cue.statement.hidden = !said;
      // Where the page carries term help, its terms are marked in the statement as in the prose.
      if (said) window.RegenTerms?.annotate?.(cue.statement);
      const cited = detail.querySelector(':scope > [data-rgd-evidence]');
      cue.evidence.replaceChildren(...(cited ? [...cited.children].map(child => child.cloneNode(true)) : [])); cue.evidence.hidden = !cited;
      if (cited) {
        const digest=cue.evidence.querySelector('dd:nth-of-type(2) code'), disclosure=document.createElement('details');
        disclosure.className='rgd-digest'; disclosure.append(text('summary',digest.textContent.slice(0,12)+'…'));
        digest.replaceWith(disclosure); disclosure.append(digest);
      }
      const description = detail.querySelector(':scope > [data-rgd-description]')?.textContent || '';
      cue.description.textContent = description; cue.description.hidden = !description || (!!outline && description === said);
      if (description) window.RegenTerms?.annotate?.(cue.description);
      // The one authored link is the panel's call to action.
      cue.explore.replaceChildren(); const child = detail.querySelector('[data-rgd-child]');
      cue.explore.hidden = !child; if (child) cue.explore.append(child.cloneNode(true));
      for (const { group, list } of Object.values(cue.lists)) group.hidden = !list.children.length;
      cue.relations.hidden = !related.size;
      view.querySelectorAll('[data-rgd-action="clear"]').forEach(button => { button.disabled = false; button.hidden = false; });
      if (selection.kind === 'node') rove(view, graphAnchor(view, binding.objects.get(identity)));
      const near = [...related].filter(item => item.startsWith('node:')).flatMap(item => boxes(view, binding.objects.get(item)));
      cameras.get(view).context(true);
      cameras.get(view).selection(boxes(view, binding.objects.get(identity)), {reframe, around: near});
      emitSelection(view);
      if (opening) {
        const object = graphAnchor(view,binding.objects.get(identity)), host = view.querySelector('.rgd-scroll');
        if (object) host.scrollTop += Math.max(0, object.getBoundingClientRect().bottom + 8 - cue.cue.getBoundingClientRect().top);
        cue.name.focus({preventScroll:true});
      }
      if (details) {
        const request = new CustomEvent('regen:diagram-detail', {bubbles:true, cancelable:true,
          detail:{view:view.dataset.rgdView,node:selection.kind==='node'?selection.id:null,edge:selection.kind==='edge'?selection.id:null}});
        if (!book.dispatchEvent(request)) return;
        for (let parent = detail; parent && parent !== book; parent = parent.parentElement) if (parent.tagName === 'DETAILS') parent.open = true;
        const summary = detail.querySelector('summary') || detail; summary.focus({ preventScroll: true });
        const drawer = summary.closest('.rgd-more-body');
        drawer.scrollTop += summary.getBoundingClientRect().top - drawer.getBoundingClientRect().top;
      }
      if (animate) transition(details ? detail : cue.cue, details ? 'record' : 'focus');
      announce(`${binding.labels.get(identity)} selected. Leads to ${cue.lists.to.list.children.length}, comes from ${cue.lists.from.list.children.length}.`);
    }
    function reset(view) { cameras.get(view)?.reset(); }
    function clear(view, {reframe = true} = {}) {
      if (outline && view === active) markRow(null);
      selections.delete(view); paint(view, null); if (reframe) reset(view);
      view.querySelectorAll('[data-selected],[data-near-focus],[data-relation-focus]').forEach(item => { item.removeAttribute('data-selected'); item.removeAttribute('data-near-focus'); item.removeAttribute('data-relation-focus'); });
      idle(view); cameras.get(view)?.selection([], {reframe:false});
      emitSelection(view);
    }
    function idle(view) {
      const cue = cues.get(view); delete cue.cue.dataset.rgdSelected; cue.cue.hidden = true; cameras.get(view).context(false);
      cue.name.textContent = ''; cue.meta.hidden = true; cue.description.textContent = ''; cue.description.hidden = true;
      cue.relations.hidden = true; cue.explore.replaceChildren(); cue.explore.hidden = true;
      view.querySelectorAll('[data-rgd-action="clear"]').forEach(button => { button.disabled = true; button.hidden = true; });
    }
    // Arrow keys follow a declared relationship in that direction first, then
    // the nearest component, so every component stays reachable.
    function step(view, selection, arrow) {
      const binding = bindings.get(view), direction = {ArrowRight:[1,0],ArrowLeft:[-1,0],ArrowDown:[0,1],ArrowUp:[0,-1]}[arrow];
      const middle = id => { const area = nodeBoxes(view, id); if (!area.length) return null;
        const left = Math.min(...area.map(b=>b[0])), top = Math.min(...area.map(b=>b[1]));
        return [(left + Math.max(...area.map(b=>b[0]+b[2]))) / 2, (top + Math.max(...area.map(b=>b[1]+b[3]))) / 2]; };
      const edge = selection.kind === 'edge' ? binding.edges.get(selection.id) : null;
      const from = edge ? endpoints(edge).map(middle).filter(Boolean) : [middle(selection.id)].filter(Boolean);
      if (!from.length) return null;
      const origin = [from.reduce((sum, point) => sum + point[0], 0) / from.length, from.reduce((sum, point) => sum + point[1], 0) / from.length];
      const linked = new Set();
      for (const candidate of binding.edges.values()) { const nodes = endpoints(candidate);
        if (edge ? candidate === edge : nodes.includes(selection.id)) nodes.forEach(node => linked.add(node)); }
      let best = null;
      for (const id of nodeIds(view)) {
        if (!edge && id === selection.id) continue;
        const point = middle(id); if (!point) continue;
        const delta = [point[0]-origin[0], point[1]-origin[1]], along = delta[0]*direction[0] + delta[1]*direction[1], across = Math.abs(delta[0]*direction[1] - delta[1]*direction[0]);
        if (along <= 1 || across > along * 2.5) continue;
        const cost = along + 2 * across + (linked.has(id) ? 0 : 1e6);
        if (!best || cost < best.cost) best = { id, cost };
      }
      return best ? { kind: 'node', id: best.id } : null;
    }
    function restoreFocus() {
      const saved = history.state?.regenDiagramFocus?.[book.id];
      if (!Array.isArray(saved) || saved.length > 32) return;
      const expected = new Map(saved.filter(item => record(item) && byId.has(item.view) && bindings.get(byId.get(item.view)).frames.has(key(item.selection))).map(item => [item.view, item.selection]));
      for (const view of views) { const selected = expected.get(view.id); if (selected) select(view, selected, { animate: false, reframe:false }); else clear(view, {reframe:false}); }
    }
    function restoreCameras() {
      const restored = new Set(), positions = history.state?.regenDiagramCameras?.[book.id];
      if (Array.isArray(positions) && positions.length <= 32) for (const item of positions) if (record(item) && byId.has(item.view)) {
        const view = byId.get(item.view); if (cameras.get(view)?.restore(item.camera)) restored.add(view);
      }
      return restored;
    }
    function routeHash(focus = false) {
      restoreFocus(); const restoredCameras = restoreCameras();
      let id; try { id = decodeURIComponent(location.hash.slice(1)); } catch { return; }
      if (!id) {
        const saved = history.state?.regenDiagramTrails?.[book.id];
        const initial = views.find(view=>view.dataset.rgdView===book.dataset.rgdInitial) || views[0];
        const view = Array.isArray(saved) ? byId.get(saved.at(-1)) || initial : initial;
        trail = savedTrail(view) || [view]; show(view,focus,'back'); return;
      }
      const target = document.getElementById(id); if (!target || !book.contains(target)) return;
      if (outline && outline.contains(target)) {
        const row = target.closest('[data-case-node]'); if (row) chooseRow(row,true);
        return;
      }
      const view = target.closest('.rgd-view'); if (!view || !bindings.has(view)) return;
      const previousDepth = trail.length, restored = savedTrail(view);
      if (restored) trail = restored; else if (active !== view) trail = [view];
      if (active !== view) show(view, focus, trail.length < previousDepth ? 'back' : 'forward'); else crumbs();
      const detail = target.closest('[data-detail-node],[data-detail-edge]'), canvas = graphSelection(target);
      let selection = canvas?.selection || (detail ? detail.dataset.detailNode ? { kind: 'node', id: detail.dataset.detailNode } : { kind: 'edge', id: detail.dataset.detailEdge } : null);
      if (caseMode === 'outline') {
        if (selection?.kind === 'edge') changeCaseMode('diagram');
        else {
          // A host may open every disclosure above a fragment. The source
          // record belongs to the drawing, not to the outline reading path.
          cues.get(view).closeMore();
          selection ||= {kind:'node',id:nodeIds(view)[0]};
          const row = caseRow(view,selection.id);
          if (!detail && !canvas && row) { const branch = rowHead(row).closest('details'); if (branch && row.contains(branch)) branch.open=true; }
          revealRow(row,true);
        }
      }
      if (selection && outline && caseMode === 'diagram') openCaseDrawing(view, selection);
      else if (selection) select(view, selection, { animate: focus, reframe:!restoredCameras.has(view) });
      else for (let parent = target.parentElement; parent && parent !== book; parent = parent.parentElement) if (parent.tagName === 'DETAILS') parent.open = true;
    }
    for (const view of views) { makeTools(view); paint(view, null); }
    const index = book.querySelector(':scope > .rgd-index');
    const viewText = [];
    const description = book.querySelector(':scope > .rgd-description');
    if (index) {
      const frame = text('figure', '', 'rgd-frame'), bar = text('div', '', 'rgd-location');
      picker = text('details', '', 'rgd-view-picker'); locationName = text('summary', '');
      up = text('a', 'Up'); const menu = text('div', '', 'rgd-view-menu');
      const nav = text('nav', '', 'rgd-breadcrumbs'); nav.setAttribute('aria-label', 'Exploration path');
      path = document.createElement('ol'); nav.append(path);
      menu.append(text('p', description.textContent));
      index.before(frame); menu.append(nav, index); picker.append(locationName, menu);
      bar.append(up, picker); frame.append(bar);
      if (outline) {
        frame.classList.add('rgd-case-frame'); frame.append(outline);
        const icons = {
          Outline:'M8 5h12M8 12h12M8 19h12M3 5h1M3 12h1M3 19h1',
          Diagram:'M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4H6v4m6-4h6v4',
          'Open all':'m6 4 6 5 6-5M6 14l6 5 6-5',
          'Close all':'m6 10 6-5 6 5m-12 10 6-5 6 5'
        };
        const modes=text('div','','rgd-case-modes');
        modes.setAttribute('role','group'); modes.setAttribute('aria-label','Case presentation'); bar.append(modes);
        for (const [name,path] of Object.entries(icons)) {
          const button=document.createElement('button'); button.type='button'; icon(button,name,path);
          button.dataset.caseControl=name; (name==='Outline' || name==='Diagram' ? modes : bar).append(button);
        }
        for (const entry of caseKey.querySelectorAll('[data-case-key]')) {
          const button=document.createElement('button'); button.type='button';
          Object.assign(button.dataset,entry.dataset); button.setAttribute('aria-pressed','false');
          button.append(...entry.childNodes); entry.replaceWith(button);
        }
        for (const head of outline.querySelectorAll('div.rgd-case-row')) {
          head.tabIndex=0; head.setAttribute('role','button');
        }
        bar.prepend(caseKey); changeCaseMode('outline',false);
        const pressControl = event => {
          const control=event.target.closest('[data-case-control]')?.dataset.caseControl;
          if (control==='Outline' || control==='Diagram') { changeCaseMode(control.toLowerCase()); return; }
          if (control) { for (const d of outline.querySelectorAll('details')) d.open=control==='Open all'; return; }
          const keyButton=event.target.closest('[data-case-key]');
          if (keyButton) { highlight(keyButton); return; }
          const ref=event.target.closest('[data-case-ref]'), head=event.target.closest('.rgd-case-row');
          if (ref) { event.preventDefault(); chooseRow(document.getElementById(ref.hash.slice(1)).closest('[data-case-node]'),true); }
          else if (head) chooseRow(head.closest('[data-case-node]'),false);
        };
        frame.addEventListener('click',pressControl,{signal});
        const pressRow = event => {
          if (event.target.matches('[role="button"]') && ['Enter',' '].includes(event.key)) {event.preventDefault();event.target.click();}
        };
        outline.addEventListener('keydown',pressRow,{signal});
      }
      window.RegenFullScreen(frame, bar, signal);
      for (const view of views) {
        const drawing = view.querySelector('figure'), about = view.querySelector('.rgd-more-body');
        const lead = [...view.querySelectorAll(':scope > [id$="-heading"],:scope > p')];
        const tail = [...view.querySelectorAll(':scope > .rgd-notes,:scope > .rgd-change-ledger')];
        viewText.push({about, lead, tail, workspace:view.querySelector('.rgv-workspace')});
        about.prepend(...lead, ...tail);
        drawing.replaceWith(...drawing.childNodes); frame.append(view);
      }
    } else {
      views[0].querySelector('.rgd-more-body').prepend(text('p', description.textContent));
    }
    function chooseRow(row,focus) {
      const aliases=row.dataset.caseAliases.split(' '), id=row.dataset.caseNode;
      const activeAlias=`${active.id}-node-${id}`;
      const destination=aliases.find(alias=>document.getElementById(alias).closest('.rgd-view').querySelector('[data-detail-node]')?.dataset.detailNode===id);
      const detail=document.getElementById(destination || (aliases.includes(activeAlias)?activeAlias:aliases[0]));
      const view=detail.closest('.rgd-view'); if (active!==view) { trail=[view];show(view); }
      const selected = {kind:'node',id};
      if (caseMode === 'diagram') openCaseDrawing(view,selected);
      else { select(view,selected,{animate:false,reframe:false}); revealRow(row,focus); }
      saveNavigation(`#${detail.id}`);
    }
    function openCaseDrawing(view, selected) {
      cues.get(view).closeMore();
      if (selected) select(view,selected,{animate:false,reframe:false,inspect:!uprightCase(view)});
      const area = caseAnchor(view);
      if (area) cameras.get(view).focus([area], {nativeScale:true,fitBounds:true});
      const anchor = selected && graphAnchor(view,bindings.get(view).objects.get(key(selected)));
      (anchor || entry(view) || view.querySelector('.rgd-scroll'))?.focus({preventScroll:true});
    }
    function changeCaseMode(mode, focus=true) {
      caseMode=mode; const list=mode==='outline', frame=outline.parentElement;
      frame.dataset.caseMode=mode; outline.hidden=!list; picker.hidden=list || views.length===1; up.hidden=list || trail.length<2;
      frame.querySelectorAll('[data-case-control]').forEach(b=>{
        const name=b.dataset.caseControl.toLowerCase();
        if (['outline','diagram'].includes(name)) b.setAttribute('aria-pressed',String(name===mode)); else b.hidden=!list;
      });
      if (!focus) return;
      show(active); const selected=selections.get(active);
      if (list) revealRow(caseRow(active,selected?.id || nodeIds(active)[0]),true);
      else openCaseDrawing(active,selected);
    }
    function highlight(button) {
      const value=button.getAttribute('aria-pressed')==='true'?null:button.dataset.caseKey;
      caseKey.querySelectorAll('button').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.caseKey===value)));
      let first=null;
      for (const row of rows) {
        const match=row.dataset.caseType===value || row.dataset.caseStates.split('|').includes(value);
        row.toggleAttribute('data-case-match',match); if (match) {first ||= row; if (caseMode==='outline') revealRow(row,false);}
        for (const alias of row.dataset.caseAliases.split(' ')) {
          const view=document.getElementById(alias).closest('.rgd-view');
          for (const node of bindings.get(view).objects.get(`node:${row.dataset.caseNode}`)) node.toggleAttribute('data-case-match',match);
        }
      }
      caseKey.open=false;
      if (first && caseMode==='outline') rowHead(first).scrollIntoView({block:'nearest'});
      if (first && caseMode==='diagram' && !active.querySelector('[data-case-match]')) chooseRow(first,false);
      caseKey.querySelector('summary').focus({preventScroll:true});
    }
    let lastClick = null, deepAt = -Infinity, touch = null, lastTap = null, suppressTap = null;
    book.addEventListener('click', event => {
      const target = event.target instanceof Element ? event.target : null; if (!target) return;
      if (event.defaultPrevented) return;
      if (event.detail > 1 && lastClick && performance.now() - lastClick.time < 600
        && target.closest('.rgd-view') === lastClick.view
        && Math.hypot(event.clientX-lastClick.x,event.clientY-lastClick.y) < 24) { event.preventDefault(); return; }
      const anchor = target.closest('a');
      if (anchor && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0) {
        const href = anchor.getAttribute('href');
        if (href?.startsWith('#')) {
          const destination = byId.get(href.slice(1));
          if (destination) {
            event.preventDefault();
            const direction = anchor.hasAttribute('data-rgd-trail-index') ? 'back' : anchor.hasAttribute('data-rgd-child') ? 'forward' : 'jump';
            enterView(destination, direction, Number(anchor.dataset.rgdTrailIndex)); return;
          }
          const node = anchor.closest('svg [data-node]'), edge = anchor.closest('svg [data-edge],svg [data-edge-label]');
          const selection = anchor.dataset.rgdSelectKind ? { kind: anchor.dataset.rgdSelectKind, id: anchor.dataset.rgdSelectId }
            : node ? { kind: 'node', id: node.dataset.node } : edge ? { kind: 'edge', id: edge.dataset.edge || edge.dataset.edgeLabel } : null;
          if (selection) {
            event.preventDefault(); const view = anchor.closest('.rgd-view');
            if (anchor.closest('svg')) lastClick = {view,selection,time:performance.now(),x:event.clientX,y:event.clientY};
            // Selecting rebuilds the inspector lists, so note where the link was first.
            const inspecting = !!anchor.closest('.rgd-focus-cue');
            if (anchor.closest('.rgd-more')) cues.get(view).closeMore();
            select(view, selection);
            // Following a relationship keeps reading in the panel; other links return to the canvas.
            if (inspecting) cues.get(view).name.focus({ preventScroll: true });
            else if (!anchor.closest('svg')) graphAnchor(view, bindings.get(view).objects.get(key(selection)))?.focus({ preventScroll: true });
            saveNavigation(selectionHref(view, selection)); return;
          }
        }
      }
      const button = target.closest('button[data-rgd-action]'); if (!button || button.disabled) return;
      const view = button.closest('.rgd-view'), svg = view && shown(view); if (!view || !svg) return;
      const action = button.dataset.rgdAction;
      if (action === 'return') {
        cues.get(view).closeMore();
        if (button.hasAttribute('data-from-more')) {
          delete button.dataset.fromMore;
          cues.get(view).more.querySelector('summary').focus({preventScroll:true}); return;
        }
        const selected = selections.get(view), objects = bindings.get(view).objects.get(key(selected));
        cameras.get(view).reveal(boxes(view, objects)); (graphAnchor(view, objects) || view.querySelector('.rgd-scroll'))?.focus({ preventScroll: true });
        saveNavigation(selected ? selectionHref(view, selected) : `#${view.id}`); return;
      }
      if (action === 'reset') { reset(view); transition(svg.parentElement, 'overview'); announce('Opening view restored.'); return; }
      if (action === 'clear') {
        const selected = selections.get(view), anchor = selected && graphAnchor(view, bindings.get(view).objects.get(key(selected)));
        if (uprightCase(view)) cameras.get(view).showInspector(false);
        clear(view, {reframe:!uprightCase(view)}); transition(svg.parentElement, 'overview'); saveNavigation(`#${view.id}`);
        (anchor || view.querySelector('.rgd-scroll'))?.focus({ preventScroll: true }); announce('Selection cleared; opening view restored.'); return;
      }
    }, {signal});
    function graphSelection(target) {
      const object = target instanceof Element ? target.closest('svg.rgd-svg [data-node],svg.rgd-svg [data-edge],svg.rgd-svg [data-edge-label],svg.rgd-svg a[data-rgd-select-kind][data-rgd-select-id]') : null;
      if (!object) return null;
      const selection = object.dataset.rgdSelectKind ? {kind:object.dataset.rgdSelectKind,id:object.dataset.rgdSelectId}
        : object.dataset.node ? {kind:'node',id:object.dataset.node} : {kind:'edge',id:object.dataset.edge || object.dataset.edgeLabel};
      return { view: object.closest('.rgd-view'), selection };
    }
    function deepDetail(selected) {
      if (!selected) return false;
      const detail = bindings.get(selected.view).details.get(key(selected.selection));
      const child = detail.querySelector('[data-rgd-child]');
      if (child) {
        select(selected.view, selected.selection, {animate:false, reframe:false});
        enterView(byId.get(child.getAttribute('href').slice(1)), 'forward');
      } else {
        select(selected.view, selected.selection, {details:true, reframe:false});
        saveNavigation(`#${detail.id}`);
      }
      deepAt = performance.now(); lastClick = null; lastTap = null;
      return true;
    }
    book.addEventListener('dblclick', event => {
      if (performance.now() - deepAt < 600 || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      const target = event.target instanceof Element ? event.target : null;
      const prior = lastClick && performance.now()-lastClick.time < 600 && target?.closest('.rgd-view') === lastClick.view
        && Math.hypot(event.clientX-lastClick.x,event.clientY-lastClick.y) < 24 ? lastClick : null;
      if (deepDetail(prior || graphSelection(target))) event.preventDefault();
    }, {signal});
    book.addEventListener('focusin', event => {
      const anchor = event.target instanceof Element ? event.target.closest('svg.rgd-svg a') : null;
      if (anchor) rove(anchor.closest('.rgd-view'), anchor);
    }, {signal});
    book.addEventListener('keydown', event => {
      const selected = graphSelection(event.target);
      if (event.key === 'Enter' && selected && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        if (event.shiftKey) deepDetail(selected);
        else { select(selected.view, selected.selection); saveNavigation(selectionHref(selected.view, selected.selection)); }
      } else if (selected && event.key.startsWith('Arrow') && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
        const next = step(selected.view, selected.selection, event.key); event.preventDefault();
        if (!next) return;
        select(selected.view, next, { animate: false });
        graphAnchor(selected.view, bindings.get(selected.view).objects.get(key(next)))?.focus({ preventScroll: true });
        saveNavigation(selectionHref(selected.view, next), true);
      } else if (event.key === 'Escape') {
        const records = event.target.closest('.rgd-source-records[open]'), view = event.target.closest('.rgd-view');
        if (records) { event.preventDefault(); records.querySelector('[data-rgd-action="return"]').click(); }
        else if (view && cues.get(view).more.open) { event.preventDefault(); cues.get(view).more.querySelector('summary').click(); }
        else if (view && selections.has(view) && event.target.closest('.rgv-workspace')) { event.preventDefault(); view.querySelector('[data-rgd-action="clear"]')?.click(); }
        else if (picker?.open) { event.preventDefault(); picker.open = false; locationName.focus({preventScroll:true}); }
        else if (trail.length > 1) { event.preventDefault(); enterView(trail.at(-2), 'back', trail.length - 2); }
      }
    }, {signal});
    book.addEventListener('pointerdown', event => {
      if (event.pointerType !== 'touch') return;
      if (touch) { touch = null; lastTap = null; return; }
      const view = event.target.closest('.rgd-view');
      touch = view ? {id:event.pointerId,view,selection:graphSelection(event.target)?.selection,x:event.clientX,y:event.clientY} : null;
    }, {signal});
    book.addEventListener('pointermove', event => {
      if (touch && touch.id === event.pointerId && Math.hypot(event.clientX-touch.x,event.clientY-touch.y)>8) { touch = null; lastTap = null; }
    }, {signal});
    book.addEventListener('pointerup', event => {
      if (!touch || touch.id !== event.pointerId) return;
      const tap = touch; touch = null;
      if (lastTap && lastTap.view === tap.view && performance.now()-lastTap.time < 400
        && Math.hypot(tap.x-lastTap.x,tap.y-lastTap.y)<24) {
        suppressTap = {x:tap.x,y:tap.y,time:performance.now()};
        deepDetail(lastTap);
      } else lastTap = tap.selection ? {...tap,time:performance.now()} : null;
    }, {signal});
    const cancelTap = () => { touch = null; lastTap = null; };
    for (const type of ['pointercancel','lostpointercapture']) book.addEventListener(type,cancelTap,{signal});
    document.addEventListener('visibilitychange', cancelTap, { signal });
    book.addEventListener('click', event => {
      if (suppressTap && performance.now()-suppressTap.time < 600 && Math.hypot(event.clientX-suppressTap.x,event.clientY-suppressTap.y)<24) {
        suppressTap = null; event.preventDefault(); event.stopImmediatePropagation();
      }
    },{capture:true,signal});
    const owner = book.querySelector(':scope > .rgd-frame') || book;
    const removal = new MutationObserver(()=>{if(!owner.isConnected)unmount(book);});
    for(let ancestor=owner.parentNode;ancestor;ancestor=ancestor.parentNode)removal.observe(ancestor,{childList:true});
    signal.addEventListener('abort',()=>removal.disconnect(),{once:true});
    book.dataset.rgdMounted = ''; show(active); routeHash(); saveNavigation(location.href, true);
    // Initial fragment navigation can move focus after DOMContentLoaded.
    if (outline && location.hash && document.readyState !== 'complete') {
      const initial = location.hash;
      const focusArrival = () => {
        const row = outline.querySelector('[data-case-selected]');
        if (location.hash === initial && caseMode === 'outline' && row && document.activeElement === document.body) revealRow(row,true);
      };
      window.addEventListener('pageshow', focusArrival, {once:true,signal});
    }
    // A history step between layers restores the view, not the fragment's page position.
    function keepLayerInPlace(event) {
      if (event.navigationType === 'traverse' && event.canIntercept && event.destination.sameDocument &&
          byId.has(location.hash.slice(1)) && byId.has(new URL(event.destination.url).hash.slice(1)))
        event.intercept({scroll:'manual', focusReset:'manual'});
    }
    window.navigation?.addEventListener('navigate', keepLayerInPlace, {signal});
    addEventListener('hashchange', () => routeHash(true), { signal }); addEventListener('popstate', () => routeHash(true), { signal });
    addEventListener('visibilitychange', () => { if (document.hidden) settle(); }, { signal }); reduced.addEventListener('change', () => { if (reduced.matches) settle(); }, { signal });
    const beforePrint = () => {
      if (printState) return;
      const focused = document.activeElement;
      const focus = viewText.some(({lead, tail}) => [...lead, ...tail].some(node => node.contains(focused))) ? focused : null;
      for (const {workspace, lead, tail} of viewText) { workspace.before(...lead); workspace.after(...tail); }
      settle(); printState = { focus, details: [...book.querySelectorAll('details')].map(detail => [detail, detail.open]), views: views.map(view => [view, selections.get(view) || null]) };
      printState.details.forEach(([detail]) => { detail.open = true; }); views.forEach(view => { paint(view, null); view.inert = false; });
    };
    const afterPrint = () => {
      if (!printState) return;
      for (const {about, lead, tail} of viewText) about.prepend(...lead, ...tail);
      printState.details.forEach(([detail, open]) => { detail.open = open; });
      printState.views.forEach(([view, selection]) => { paint(view, selection); view.inert = view.hidden; });
      printState.focus?.focus({preventScroll:true}); printState = undefined;
    };
    addEventListener('beforeprint', beforePrint, { signal }); addEventListener('afterprint', afterPrint, { signal });
  }
  function guarded(book) {
    try { mount(book); }
    catch (error) { const message = text('p', `Interactive controls unavailable: ${error.message} The complete static diagrams remain below.`, 'rgd-error'); message.setAttribute('role', 'status'); book.prepend(message); }
  }
  function start() { document.querySelectorAll('[data-rgd]').forEach(guarded); }
  // A live page inserts a newly rendered book and mounts it; it unmounts the book it replaces.
  function unmount(book) { lifetimes.get(book)?.abort(); lifetimes.delete(book); }
  window.RegenDiagram = Object.freeze({ mount: guarded, unmount });
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true }); else start();
})();
