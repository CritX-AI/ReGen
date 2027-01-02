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
  // Unchanged Carbon Design System bodies (Apache-2.0), the same strings as
  // regen_render::icons; icons.provenance.json records their source and digests.
  const GLYPHS = Object.freeze({
    'arrow--left': '<path d="M14 26 15.41 24.59 7.83 17 28 17 28 15 7.83 15 15.41 7.41 14 6 4 16 14 26z"/>',
    'arrow--right': '<path d="M18 6 16.57 7.393 24.15 15 4 15 4 17 24.15 17 16.57 24.573 18 26 28 16 18 6z"/>',
    'table-of-contents': '<path d="M4 6H22V8H4z"/><path d="M4 12H22V14H4z"/><path d="M4 18H22V20H4z"/><path d="M4 24H22V26H4z"/><path d="M26 6H28V8H26z"/><path d="M26 12H28V14H26z"/><path d="M26 18H28V20H26z"/><path d="M26 24H28V26H26z"/>',
    'list--checked': '<path d="M16 22H30V24H16z"/><path d="M14 19.4 12.6 18 6 24.6 3.4 22 2 23.4 6 27.4z"/><path d="M16 8H30V10H16z"/><path d="M14 5.4 12.6 4 6 10.6 3.4 8 2 9.4 6 13.4z"/>',
    'flow--data': '<path d="M20,23H11.86a4.17,4.17,0,0,0-.43-1L22,11.43A3.86,3.86,0,0,0,24,12a4,4,0,1,0-3.86-5H11.86a4,4,0,1,0,0,2h8.28a4.17,4.17,0,0,0,.43,1L10,20.57A3.86,3.86,0,0,0,8,20a4,4,0,1,0,3.86,5H20v3h8V20H20ZM8,10a2,2,0,1,1,2-2A2,2,0,0,1,8,10ZM24,6a2,2,0,1,1-2,2A2,2,0,0,1,24,6ZM8,26a2,2,0,1,1,2-2A2,2,0,0,1,8,26Zm14-4h4v4H22Z"/>',
    'information': '<path d="M17 22 17 14 13 14 13 16 15 16 15 22 12 22 12 24 20 24 20 22 17 22z"/><path d="M16,8a1.5,1.5,0,1,0,1.5,1.5A1.5,1.5,0,0,0,16,8Z"/><path d="M16,30A14,14,0,1,1,30,16,14,14,0,0,1,16,30ZM16,4A12,12,0,1,0,28,16,12,12,0,0,0,16,4Z"/>',
    'maximize': '<path d="M20 2 20 4 26.586 4 18 12.582 19.414 14 28 5.414 28 12 30 12 30 2 20 2z"/><path d="M14 19.416 12.592 18 4 26.586 4 20 2 20 2 30 12 30 12 28 5.414 28 14 19.416z"/>',
    'minimize': '<path d="M4 18 4 20 10.586 20 2 28.582 3.414 30 12 21.414 12 28 14 28 14 18 4 18z"/><path d="M30 3.416 28.592 2 20 10.586 20 4 18 4 18 14 28 14 28 12 21.414 12 30 3.416z"/>',
    'zoom--out': '<path d="M8 12H18V14H8z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>',
    'zoom--in': '<path d="M18 12 14 12 14 8 12 8 12 12 8 12 8 14 12 14 12 18 14 18 14 14 18 14 18 12z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>',
    'fit-to-screen': '<path d="M22 16 24 16 24 8 16 8 16 10 22 10 22 16z"/><path d="M8 24 16 24 16 22 10 22 10 16 8 16 8 24z"/><path d="M26,28H6a2.0023,2.0023,0,0,1-2-2V6A2.0023,2.0023,0,0,1,6,4H26a2.0023,2.0023,0,0,1,2,2V26A2.0023,2.0023,0,0,1,26,28ZM6,6V26H26.0012L26,6Z"/>',
    'reset': '<path d="M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z"/>',
    'document': '<path d="M25.7,9.3l-7-7C18.5,2.1,18.3,2,18,2H8C6.9,2,6,2.9,6,4v24c0,1.1,0.9,2,2,2h16c1.1,0,2-0.9,2-2V10C26,9.7,25.9,9.5,25.7,9.3&#9;z M18,4.4l5.6,5.6H18V4.4z M24,28H8V4h8v6c0,1.1,0.9,2,2,2h6V28z"/><path d="M10 22H22V24H10z"/><path d="M10 16H22V18H10z"/>',
    'close': '<path d="M17.4141 16 24 9.4141 22.5859 8 16 14.5859 9.4143 8 8 9.4141 14.5859 16 8 22.5859 9.4143 24 16 17.4141 22.5859 24 24 22.5859 17.4141 16z"/>',
  });
  const glyph = (name, size = 20) => {
    const mark = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    for (const [attribute, value] of Object.entries({class:'rgd-glyph', 'data-carbon':name, viewBox:'0 0 32 32', width:size, height:size, fill:'currentColor', 'aria-hidden':'true', focusable:'false'})) mark.setAttribute(attribute, value);
    mark.innerHTML = GLYPHS[name]; return mark;
  };
  // An icon-only control: its name is its accessible name; the frame's tooltip shows it.
  function icon(control, name, carbon) {
    control.setAttribute('aria-label', name); control.removeAttribute('title');
    control.replaceChildren(glyph(carbon));
  }
  // A view may carry several drawings of itself; the page's width picks one.
  const drawings = view => [...view.querySelectorAll('svg.rgd-svg')];
  const shown = view => {
    const all = drawings(view);
    return all.length === 1 || view.hidden ? all[0] : all.find(drawing => getComputedStyle(drawing).display !== 'none') || all[0];
  };
  const live = (view, objects) => { const drawing = shown(view); return (objects || []).filter(object => drawing.contains(object)); };
  // Window and document listeners end with their book: a page that redraws a book in place
  // unmounts the old one, so no listener outlives the drawing it serves.
  const lifetimes = new WeakMap();
  // The standalone map owns no layout or case model. Its anchors identify
  // native records; navigation, search and the camera use those same records.
  function mountMap(map, options, signal, navigate, save, rows) {
    const host = map.querySelector('.rgd-map-scroll'), surface = host.querySelector('svg');
    const bar = map.querySelector('.rgd-map-bar'), summary = bar.querySelector('span');
    const boxes = [...surface.querySelectorAll('[data-map-box]')], links = [...surface.querySelectorAll('[data-map-link]')];
    const entries = [...boxes,...links], world = surface.getAttribute('viewBox');
    let visible = entries, root = boxes[0], scope = '', parents = [], last;
    const anchor = item => item.querySelector('a') || item;
    const record = item => document.getElementById(anchor(item).getAttribute('href').slice(1));
    const auxiliary = item => ['join','confidence'].includes(item.dataset.mapLink);
    const detail = item => auxiliary(item) ? record(record(item)) : record(item);
    const id = item => anchor(item).dataset.node || detail(item).dataset.detailEdge;
    const names = new Map(boxes.map(item => [id(item),anchor(item)]));
    const outlineRows = new Map(rows.map(row => [row.dataset.caseNode,row]));
    const box = item => {
      if (item.dataset.mapBox) return item.dataset.mapBox.split(' ').map(Number);
      const path = item.querySelector('path'), tip = path.getPointAtLength(path.getTotalLength());
      return [tip.x-12,tip.y-12,24,24];
    };
    const byId = new Map(entries.map(item => [item.id,item]));
    const statement = item => detail(item).querySelector('[data-rgd-statement]')?.textContent || anchor(item).getAttribute('aria-label');
    const searchable = entries.filter(item => !auxiliary(item)).map(item => ({item,id:id(item).toLowerCase(),body:statement(item).toLowerCase()}));
    const input = document.createElement('input'); input.type = 'search'; input.placeholder = 'Find ID or statement';
    input.setAttribute('aria-label',input.placeholder);
    const result = text('span',''); result.setAttribute('role','status');
    const find = text('div','','rgd-map-find'); find.setAttribute('role','search'); bar.append(find);
    const button = (label, action, carbon) => {
      const control = text('button',label); control.type = 'button';
      if (carbon) { icon(control,label,carbon); control.title = label; }
      control.addEventListener('click',action,{signal}); return control;
    };
    const previous = button('Previous match',() => search(-1),'arrow--left');
    const next = button('Next match',() => search(1),'arrow--right');
    find.append(input,result,previous,next);
    const cases = new Map([...surface.querySelectorAll('[data-map-case]')].map(zone => [zone.dataset.mapCase,zone]));
    const title = bar.querySelector('strong'), bookTitle = title.textContent, totals = summary.textContent;
    const picker = document.createElement('select'), headings = text('nav','','rgd-map-headings');
    const up = button('Up',goUp); up.prepend(glyph('arrow--left')); up.className = 'rgd-map-up'; up.hidden = true;
    if (cases.size > 1) {
      bar.prepend(up);
      headings.setAttribute('aria-label','Open a case'); bar.append(headings);
      for (const [product] of cases) {
        const heading = button(product,() => openCase(product));
        heading.dataset.openCase = product;
        heading.append(glyph('arrow--right',16)); headings.append(heading);
      }
      picker.setAttribute('aria-label','Locate a case');
      picker.append(new Option(`${cases.size} cases`,''));
      for (const [product,zone] of cases) picker.append(new Option(product,zone.dataset.mapRoot));
      picker.addEventListener('change',() => {
        if (picker.value) choose(byId.get(`argument-map-node-${picker.value}`),true,true);
        picker.value = '';
      },{signal});
      find.before(picker);
    }
    const readout = text('div','','rgd-map-readout'), caption = text('div',''), name = text('strong',''), words = text('p','');
    caption.append(name,words); caption.setAttribute('aria-live','polite');
    let current, matches = [], match = -1;
    const locate = button('Locate',() => choose(current,true,true));
    const inspect = button('Inspect',() => navigate('diagram'));
    readout.append(caption,locate,inspect); map.append(readout);
    host.setAttribute('data-rgv-direct','');
    // Keep the short IDs until the 12-unit node labels reach 10 screen pixels.
    const scale = () => surface.toggleAttribute('data-overview',camera.scale() < (scope ? 10 / 12 : .5));
    let presentation = {surface,world:world.split(' ').map(Number)};
    const camera = window.RegenViewport.mount(host, {
      ...presentation,
      options:{...options,inspector:false,minimap:true,labels:'full',relations:true},
      controls:{glyph}, fullScreen:false, reading:{scale:0,present:() => presentation,
        landmarks:() => boxes.filter(item => !item.hasAttribute('hidden')).map(box)},
      onReset:before => {
        save(location.href,true,before); parents = []; present('','');
        show(root,false,false); camera.reset(); scale(); save(`#${root.id}`);
      }, onCamera:scale
    });
    const tools = map.querySelector('.rgv-tools');
    tools.querySelector('.rgv-options').remove(); tools.querySelector('output').hidden = false;
    tools.append(text('span','Drag to pan. Wheel or pinch to zoom.','rgd-map-hint'));
    const resize = new ResizeObserver(scale); resize.observe(host);
    signal.addEventListener('abort',() => { resize.disconnect(); camera.destroy(); },{once:true});
    for (const item of entries) anchor(item).setAttribute('tabindex','-1');
    // Exchange native coordinates, never infer a layout or ancestry from IDs.
    function swap(item) {
      if (item.dataset.mapBox) {
        const {mapBox,localBox} = item.dataset;
        item.dataset.localBox = mapBox; item.dataset.mapBox = localBox;
        item.setAttribute('transform',`translate(${localBox.split(' ',2).join(' ')})`);
      } else for (const path of item.querySelectorAll('[data-local-d]')) {
        const d = path.getAttribute('d');
        path.setAttribute('d',path.dataset.localD); path.dataset.localD = d;
      }
    }
    function draw(previous,product) {
      const zone = cases.get(product);
      for (const item of entries) {
        const owner = item.dataset.mapOwner;
        if (owner && (owner === previous || owner === product)) swap(item);
        item.toggleAttribute('hidden',!!zone && owner !== product);
        if (item.dataset.mapBox) {
          const row = outlineRows.get(id(item));
          anchor(item).toggleAttribute('data-case-match',!item.hasAttribute('hidden') && row.hasAttribute('data-case-match'));
        }
      }
      const frame = zone?.dataset.mapWorld || world;
      surface.setAttribute('viewBox',frame);
      surface.toggleAttribute('data-isolated',!!zone);
      for (const element of surface.querySelectorAll('[data-map-case],[data-map-heading]')) element.toggleAttribute('hidden',!!zone);
      return frame;
    }
    function present(product,query) {
      const zone = cases.get(product);
      if (scope !== product) {
        const frame = draw(scope,product);
        scope = product;
        visible = zone ? entries.filter(item => item.dataset.mapOwner === product) : entries;
        root = zone ? byId.get(`argument-map-node-${zone.dataset.mapRoot}`) : boxes[0];
        presentation = {surface,world:frame.split(' ').map(Number),key:scope};
        title.textContent = scope || bookTitle;
        host.setAttribute('aria-label',scope || 'Whole argument');
        picker.hidden = !!zone;
        const nodes = visible.filter(item => item.dataset.mapBox).length;
        const relations = visible.length - nodes - visible.filter(auxiliary).length;
        summary.textContent = zone ? `${nodes} ${nodes===1?'node':'nodes'}, ${relations} ${relations===1?'relation':'relations'}` : totals;
      }
      up.hidden = !zone;
      up.title = `Up to ${parents.at(-1)?.scope || 'all cases'}`;
      up.setAttribute('aria-label',up.title);
      const children = zone?.dataset.mapChildren.split(' ').filter(Boolean);
      headings.hidden = children?.length === 0;
      for (const heading of headings.children) heading.hidden = !!children && !children.includes(heading.dataset.openCase);
      input.value = query; filter();
    }
    function position(held) {
      return {scope,address:current?.id,query:input.value,camera:held ?? (map.hidden ? last : (last = camera.snapshot()))};
    }
    function openCase(product) {
      save(location.href,true);
      parents.push(position());
      present(product,''); camera.refresh();
      show(root,false,false); camera.reset(); scale(); up.focus({preventScroll:true});
      save(`#argument-map-case-${scope}`);
    }
    function goUp() {
      save(location.href,true);
      const child = scope, prior = parents.pop();
      present(prior.scope,prior.query); camera.refresh();
      show(byId.get(prior.address),!prior.camera.home,false,prior.camera); scale();
      const heading = headings.querySelector(`[data-open-case="${CSS.escape(child)}"]`);
      heading.focus({preventScroll:true}); heading.scrollIntoView({block:'nearest',inline:'nearest'});
      save(`#${current.id}`);
    }
    function setCurrent(item) {
      if (current) {
        anchor(current).removeAttribute('data-selected'); anchor(current).setAttribute('tabindex','-1');
      }
      current = item;
    }
    function show(item, zoom, focus, held) {
      setCurrent(item);
      const link = anchor(item), source = detail(item);
      link.setAttribute('tabindex','0');
      link.toggleAttribute('data-selected',!!scope || item !== root || zoom);
      for (const neighbor of surface.querySelectorAll('[data-near-focus],[data-relation-focus]')) {
        neighbor.removeAttribute('data-near-focus'); neighbor.removeAttribute('data-relation-focus');
      }
      if (item !== root || zoom) {
        const selected = auxiliary(item) ? item.dataset.to : id(item);
        for (const edge of links) {
          if (edge.hasAttribute('hidden')) continue;
          const {from,to} = edge.dataset;
          if (item !== edge && selected !== from && selected !== to) continue;
          edge.dataset.relationFocus = '';
          for (const end of [from,to]) names.get(end)?.setAttribute('data-near-focus','');
        }
      }
      const label = source.dataset.detailNode || source.dataset.detailEdge;
      name.textContent = item.dataset.mapLink ? link.getAttribute('aria-label') : `${label}  /  ${source.dataset.rgdType}`;
      words.textContent = item.dataset.mapLink ? (source.dataset.detailNode ? statement(item) : `${label}. ${source.querySelector('[data-rgd-case-marks]')?.textContent || ''}`) : statement(item);
      caption.scrollTop = 0;
      const target = box(item);
      camera.selection(!scope && item === root && !zoom ? [] : [target],{reframe:false});
      if (held) {
        // The restored statement can change the space left for the drawing.
        camera.refresh(); camera.restore(held);
      } else if (zoom) camera.focus([target],{nativeScale:true,fitBounds:true});
      if (focus) link.focus({preventScroll:true});
    }
    function choose(item,zoom,focus) {
      save(location.href,true); show(item,zoom,focus);
      save(`#${item.id}`);
    }
    function search(direction) {
      if (!matches.length) return;
      match = (match + direction + matches.length) % matches.length;
      result.textContent = `${match+1} / ${matches.length}`;
      choose(matches[match],true,false);
    }
    function filter() {
      const term = input.value.trim().toLowerCase();
      matches = term ? searchable.filter(entry => !entry.item.hasAttribute('hidden') &&
        (entry.id.includes(term) || entry.body.includes(term))).map(entry => entry.item) : [];
      match = Math.max(0,matches.findIndex(item => id(item).toLowerCase() === term)) - 1;
      previous.disabled = next.disabled = !matches.length;
      result.textContent = !term ? '' : matches.length ? `${matches.length} found` : 'No matches';
      summary.hidden = !!term;
    }
    input.addEventListener('input',filter,{signal}); filter();
    input.addEventListener('keydown',event => {
      if (event.key === 'Enter') { event.preventDefault(); search(event.shiftKey ? -1 : 1); }
    },{signal});
    function pick(event) {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      const heading = event.target.closest('[data-map-heading]');
      if (heading) { event.preventDefault(); openCase(heading.dataset.mapHeading); return; }
      const item = event.target.closest('[data-map-box],[data-map-link]');
      if (!item) return;
      event.preventDefault(); choose(item,true,true);
    }
    function step(event) {
      if (event.target === host || event.altKey || event.ctrlKey || event.metaKey) return;
      const heading = event.target.closest('[data-map-heading]');
      if (heading) {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault(); openCase(heading.dataset.mapHeading);
        }
        return;
      }
      if (['+','=','-','0'].includes(event.key)) {
        const index = event.key === '-' ? 0 : event.key === '0' ? 2 : 1;
        tools.querySelectorAll('.rgv-zoom button')[index].click();
      } else if (event.key === 'Enter') navigate('diagram');
      else if (event.key === 'Home') choose(root,true,true);
      else if (event.key.startsWith('Arrow')) {
        const step = ['ArrowUp','ArrowLeft'].includes(event.key) ? -1 : 1;
        show(visible[(visible.indexOf(current)+step+visible.length)%visible.length],true,true);
        save(`#${current.id}`,true);
      } else return;
      event.preventDefault(); event.stopPropagation();
    }
    // Keep an unmoved middle click on a case link out of the viewport's
    // pan handler. A drag transfers pointer capture to the host instead.
    function keepCaseLink(event) {
      if (event.button === 1 && event.target.closest('[data-map-heading]')) event.stopPropagation();
    }
    surface.addEventListener('auxclick',keepCaseLink,{signal});
    host.addEventListener('click',pick,{signal});
    host.addEventListener('keydown',step,{signal});
    return {
      get current() { return current; },
      get detail() { return detail(current); },
      snapshot:held => ({...position(held),parents}),
      // Print the whole drawing without navigating or changing the viewport's
      // presentation, search cursor or traversal path.
      print() {
        const product = scope;
        if (product) draw(product,'');
        const marks = [];
        for (const attr of ['data-selected','data-near-focus','data-relation-focus','data-case-match']) {
          for (const element of surface.querySelectorAll(`[${attr}]`)) {
            marks.push([element,attr]); element.removeAttribute(attr);
          }
        }
        return () => {
          for (const [element,attr] of marks) element.setAttribute(attr,'');
          if (product) draw('',product);
        };
      },
      restore(saved,address) {
        const heading = document.getElementById(address)?.dataset.mapHeading;
        parents = saved?.parents || [];
        if (heading && !parents.length) parents.push({scope:'',address:boxes[0].id,query:'',camera:{home:true,zoom:1,center:[0,0]}});
        present(heading || saved?.scope || '',saved?.query || '');
        setCurrent(byId.get(saved?.address) || root);
        last = saved?.camera;
      },
      enter(address, focus, held = null) {
        const item = byId.get(address) || root;
        if (item.hasAttribute('hidden')) { parents = []; present('',''); held = null; }
        camera.refresh();
        show(item,held ? !held.home : item !== root,focus,held);
        if (!held && item === root) camera.reset();
        scale();
      },
      resume(address) { this.enter(address,true,address === current.id ? last : null); }
    };
  }
  function mount(book) {
    if (book.hasAttribute('data-rgd-mounted')) return;
    const views = [...book.querySelectorAll(':scope > .rgd-view')];
    if (!views.length) return;
    const lifetime = new AbortController(), signal = lifetime.signal; lifetimes.set(book, lifetime);
    const byId = new Map(views.map(view => [view.id, view]));
    const cameras = new Map();
    signal.addEventListener('abort', () => { for (const camera of cameras.values()) camera.destroy(); }, {once:true});
    const status = book.querySelector('.rgd-status');
    let picker, locationName, titleText, up, path, pathSection, keyButton, keyPanel, openKey = () => {};
    // One open panel per book: the views menu, a Key, Text and settings or a disclosure of the inspector.
    // Opening one closes the other. A press outside the open panel and its opener, another control that
    // opens a panel, or focus leaving the book closes it and leaves focus where the person put it. Escape
    // closes it and returns focus to its opener while that is shown, otherwise to the shown drawing's canvas.
    // In full screen the first Escape closes the panel and the next one leaves full screen.
    let openPanel = null;
    const tipHiders = new Set();
    const shownControl = control => !!control?.isConnected && control.checkVisibility({visibilityProperty:true}) && !control.closest('[inert]');
    const panels = {
      opened(panel) { if (openPanel && openPanel !== panel) { const was = openPanel; openPanel = null; was.close(); } openPanel = panel; },
      closed(panel) { if (openPanel === panel) openPanel = null; },
      dismiss(how) {
        const panel = openPanel; if (!panel) return false;
        openPanel = null; panel.close(); for (const hide of tipHiders) hide();
        if (how === 'escape') {
          const canvas = [...book.querySelectorAll('.rgd-view:not([hidden]) .rgv-viewport')].find(shownControl);
          (shownControl(panel.opener) ? panel.opener : canvas)?.focus({preventScroll:true});
        }
        return true;
      },
      escape(event) { if (openPanel && !openPanel.parts()[0]?.isConnected) openPanel = null;
        if (event.key !== 'Escape' || !openPanel || event.target?.closest?.('.rgd-source-records[open]')) return; event.preventDefault(); event.stopPropagation(); panels.dismiss('escape'); },
    };
    // Native reveal and host edits bypass our openers. Observe only panel state,
    // at the microtask checkpoint before paint (toggle is a later task).
    const panelChanges = new WeakMap();
    const opened = new MutationObserver(changes => {
      if (printState) return;
      for (const {target} of changes) {
        if (target.isConnected) panelChanges.get(target)();
      }
    });
    const watchPanel = (el, attribute, sync) => {
      panelChanges.set(el, sync); opened.observe(el, {attributeFilter:[attribute]});
    };
    const watchKey = (panel, opener, open) => watchPanel(panel, 'hidden', () => {
      if (opener.getAttribute('aria-expanded') !== String(!panel.hidden)) open(!panel.hidden, false);
    });
    signal.addEventListener('abort', () => opened.disconnect(), {once:true});
    const pressOutside = event => { if (openPanel && !openPanel.parts().some(part => part?.contains(event.target))) panels.dismiss('outside'); };
    document.addEventListener('pointerdown', pressOutside, {signal, capture:true});
    book.addEventListener('focusout', event => {
      const next = event.relatedTarget;
      if (openPanel && next instanceof Node && !book.contains(next) && !openPanel.parts().some(part => part?.contains(next))) panels.dismiss('outside');
    }, {signal});
    book.addEventListener('keydown', panels.escape, {signal, capture:true});
    // Open the disclosures around an element of a view; Text and settings opens through its owner.
    const openAround = (view, node) => {
      for (let parent = node; parent && parent !== book; parent = parent.parentElement) {
        if (parent.tagName !== 'DETAILS') continue;
        if (view && parent === cues.get(view)?.more) cues.get(view).openMore(); else parent.open = true;
      }
    };
    // Full screen asks first: an open panel takes the Escape that would leave it. A browser that keeps
    // Escape to itself in full screen (Firefox) leaves at once; the open panel closes with it.
    book.addEventListener('rg-full-escape', event => {
      if (!openPanel && !(!active.hidden && selections.has(active))) return;
      event.preventDefault();
      // Focus on the page (after a press on the bar's plain text) keeps the key from the book: close here.
      if (book.contains(document.activeElement)) return;
      if (openPanel) panels.dismiss('escape'); else active.querySelector('[data-rgd-action="clear"]')?.click();
    }, {signal, capture:true});
    // Keep a selection carried into full screen. A browser dismissal also closes
    // a selection made there, before the frame restores focus to its control.
    let entrySelections;
    book.addEventListener('rg-full-resize', event => {
      if (event.target.hasAttribute('data-rg-full')) entrySelections = new Map(selections);
      else {
        entrySelections = undefined;
        if (openPanel) panels.dismiss('outside');
      }
    }, {signal, capture:true});
    book.addEventListener('rg-full-dismiss', () => {
      const selected = selections.get(active);
      if (!openPanel && caseMode === 'diagram' && selected && key(selected) !== key(entrySelections?.get(active))) {
        active.querySelector('[data-rgd-action="clear"]')?.click();
      }
    }, {signal, capture:true});
    // A book with several views, or an assurance case, reads in one frame with a top bar.
    const barred = !!book.querySelector(':scope > .rgd-index');
    const lineKeys = new Map();
    const colorTable = book.querySelector(':scope > template[data-rgd-colors]')?.content.textContent;
    // Bound UTF-16 code units by the largest native byte budget, product_maximum(&SiteCapacity::LARGEST.limits()).
    if (colorTable === undefined || colorTable.length > 268435456) throw new Error('Missing or oversized native color table.');
    const colors = JSON.parse(colorTable);
    if (colors.format !== 'regen.diagram-colors/1' || !Array.isArray(colors.styles) || !colors.styles.length || colors.styles.length > 2048
      || !Array.isArray(colors.views) || colors.views.length !== views.length) throw new Error('Invalid native color table.');
    for (const style of colors.styles) for (const appearance of ['light', 'dark']) {
      if (!record(style[appearance]) || !['fill', 'stroke', 'text', 'label'].every(role => /^#[0-9a-f]{6}$/i.test(style[appearance][role]))) throw new Error('Invalid native paint.');
    }
    const bindings = new Map();
    for (const view of views) {
      const palette = colors.views.find(item => item.id === view.dataset.rgdView);
      if (!palette || !Array.isArray(palette.elements) || palette.elements.length > 96 || !Array.isArray(palette.frames)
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
    const map = book.querySelector(':scope > .rgd-map');
    const startInOutline = outline && !book.closest('[data-rgd-case-start=diagram]');
    let reader, caseMode = map ? 'map' : startInOutline ? 'outline' : 'diagram';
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
    // A host listener can start another action synchronously. Its status takes
    // precedence over any message still to be published by the enclosing action.
    let revision = 0;
    const announce = (message, since = revision) => {
      if (status && since === revision) { ++revision; status.textContent = message; }
    };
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
    let lastTraversal = -Infinity, wheelDirection = 0;
    const isBubble = view => shown(view)?.dataset.diagram === 'bubble_graph';
    // Remember the way in separately from a selection. Going up restores the
    // old frame and keyboard stop without opening the inspector again.
    const entrances = new Map();
    function enterView(destination, direction = 'jump', index = null, through = null) {
      saveNavigation(location.href, true);
      if (direction === 'forward' && through && isBubble(active)) {
        entrances.set(active, {selection:through, camera:cameras.get(active).snapshot()});
      }
      if (isBubble(active) && selections.has(active)) clear(active, {reframe:false});
      if (direction === 'jump') entrances.clear();
      trail = direction === 'back' ? trail.slice(0, index + 1) : direction === 'forward' ? [...trail, destination] : [destination];
      show(destination, true, direction);
      if (isBubble(destination)) {
        const previous = direction === 'back' && entrances.get(destination);
        const camera = cameras.get(destination);
        if (!previous || !camera.restore(previous.camera)) camera.reset();
      }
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
    function saveNavigation(url, replace = false, mapCamera) {
      const previous = history.state; let next = previous;
      if (previous === null || record(previous)) {
        const paths = record(previous?.regenDiagramTrails) ? previous.regenDiagramTrails : {};
        const focus = record(previous?.regenDiagramFocus) ? previous.regenDiagramFocus : {};
        next = { ...previous, ...(reader ? {regenCaseMode:caseMode,regenMap:reader.snapshot(mapCamera)} : {}),
          regenDiagramTrails: { ...paths, [book.id]: trail.map(view => view.id) },
          regenDiagramCameras: { ...(record(previous?.regenDiagramCameras) ? previous.regenDiagramCameras : {}), [book.id]: views.map(view => ({ view: view.id, camera: cameras.get(view)?.snapshot() })) },
          regenDiagramFocus: { ...focus, [book.id]: [...selections].map(([view, selected]) => ({ view: view.id, selection: selected })) } };
      }
      history[replace ? 'replaceState' : 'pushState'](next, '', url);
    }
    function savedTrail(view) {
      const ids = history.state?.regenDiagramTrails?.[book.id];
      if (!Array.isArray(ids) || !ids.length || ids.length > views.length) return undefined;
      const candidates = ids.map(id => byId.get(id));
      if (candidates.at(-1) !== view || candidates.some(candidate => !candidate)) return undefined;
      return candidates.every((candidate, index) => index === 0 || [...candidates[index - 1].querySelectorAll('[data-rgd-child]')]
        .some(link => link.getAttribute('href') === `#${candidate.id}`)) ? candidates : undefined;
    }
    // The arrow to the parent view keeps its slot at the first view, hidden, unnamed and out of the tab order, so the title never moves.
    function idleUp(idle) {
      if (!up) return;
      up.toggleAttribute('data-rgd-idle', idle); up.tabIndex = idle ? -1 : 0;
      if (idle) up.setAttribute('aria-hidden', 'true'); else up.removeAttribute('aria-hidden');
    }
    function crumbs() {
      if (!titleText) return;
      titleText.textContent = title(active);
      if (!picker) return;
      idleUp(trail.length < 2 || caseMode === 'outline');
      if (trail.length > 1) up.setAttribute('aria-label', `Up to ${title(trail.at(-2))}`); else up.removeAttribute('aria-label');
      pathSection.hidden = trail.length < (isBubble(active) ? 2 : 3);
      path.replaceChildren();
      trail.forEach((view, index) => {
        const current = index === trail.length - 1, item = document.createElement('li');
        const label = text(current ? 'span' : 'a', title(view));
        if (current) label.setAttribute('aria-current', 'location');
        else { label.href = `#${view.id}`; label.dataset.rgdTrailIndex = String(index); }
        item.append(label); if (!current) item.append(glyph('arrow--right', 14)); path.append(item);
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
      const since = revision;
      active = view;
      view.querySelectorAll('[data-rgd-dim]').forEach(edge => edge.removeAttribute('data-rgd-dim'));
      views.forEach(candidate => { candidate.hidden = caseMode !== 'diagram' || candidate !== view; candidate.inert = candidate.hidden; });
      for (const list of roleKeys) list.toggleAttribute('data-current', list.dataset.rgdKeyView === view.dataset.rgdView);
      book.querySelectorAll('[data-rgd-view-link]').forEach(anchor => {
        if (anchor.getAttribute('href') === `#${view.id}`) anchor.setAttribute('aria-current', 'location'); else anchor.removeAttribute('aria-current');
      });
      crumbs(); paint(view, selections.get(view) || null);
      cameras.get(view)?.refresh();
      refreshSelection(view);
      book.dispatchEvent(new CustomEvent('regen:diagram-view', { bubbles: true, detail: { view: view.dataset.rgdView } }));
      emitSelection(view);
      syncKey(view);
      if (!focus) return;
      // Going up returns to the box the reader entered through; any other step to the title.
      const entered = entrances.get(view)?.selection || selections.get(view);
      const through = direction === 'back' && entered?.kind === 'node' && graphAnchor(view, bindings.get(view).objects.get(key(entered)));
      if (through && caseMode === 'diagram') { rove(view, through); through.focus({ preventScroll: true }); }
      else (locationName || viewHeading(view))?.focus({ preventScroll: true });
      transition(view, direction);
      const count = nodeIds(view).length;
      announce(direction === 'forward' ? `${title(view)}. Level ${trail.length} of the path, ${count} ${count === 1 ? 'box' : 'boxes'}.`
        : direction === 'back' ? `${title(view)}. Back at level ${trail.length}.` : `${title(view)}.`, since);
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
      row.append(link);
      if (edge.label && !outline && selections.get(view)?.kind === 'node') {
        const arrow = elementLink(view, {kind:'edge', id:edge.id}, edge.label);
        arrow.className = 'rgd-focus-relation';
        arrow.setAttribute('aria-label', `Inspect arrow: ${edge.label}, ${label}`);
        row.append(arrow);
      } else if (relation) link.append(text('span', relation, 'rgd-focus-relation'));
      return row;
    }
    // Structured and spatial layouts read from their top left corner.
    const fromCorner = new Set(['kanban', 'deployment', 'uml_class', 'database_schema', 'architecture_delta', 'loop', 'exploded_axonometric']);
    function corner(view) {
      const offered = contentFrame(view), content = Array.isArray(offered[0]) ? offered.at(-1) : offered;
      return [content[0], content[1], 1, 1];
    }
    // A line sample of 40 px beside each meaning, painted like the drawn connector.
    function lineSample(path) {
      const ns = 'http://www.w3.org/2000/svg', sample = document.createElementNS(ns, 'svg'), line = document.createElementNS(ns, 'line');
      for (const [name, value] of Object.entries({class:'rgd-line-sample', viewBox:'0 0 40 12', width:40, height:12, 'aria-hidden':'true', focusable:'false'})) sample.setAttribute(name, value);
      const css = getComputedStyle(path);
      for (const [name, value] of Object.entries({x1:1, y1:6, x2:39, y2:6, stroke:css.stroke, 'stroke-width':Math.max(1.5, parseFloat(css.strokeWidth) || 1.5), 'stroke-dasharray':css.strokeDasharray === 'none' ? '' : css.strokeDasharray})) if (value !== '') line.setAttribute(name, value);
      sample.append(line); return sample;
    }
    function keyList(view, styles) {
      const list = text('ul', '', 'rgd-about-key'); list.dataset.rgdKeyFor = view.id; list.setAttribute('aria-label', 'Line styles');
      for (const [label, path] of styles) { const row = text('li', ''); row.append(lineSample(path), text('span', label)); list.append(row); }
      return list;
    }
    function childOf(view, selection) {
      if (selection?.kind !== 'node') return null;
      const link = bindings.get(view).details.get(key(selection))?.querySelector('[data-rgd-child]');
      return link && byId.get(link.getAttribute('href').slice(1));
    }
    function traverse(view, scale, event) {
      if (view !== active || caseMode !== 'diagram') return false;
      // Let the rest of a wheel gesture settle at the newly opened level.
      const direction = Math.sign(event.deltaY);
      if (direction === wheelDirection && performance.now() - lastTraversal < 300) return true;
      if (direction > 0 && scale < .78 && trail.length > 1) {
        lastTraversal = performance.now(); wheelDirection = direction;
        enterView(trail.at(-2), 'back', trail.length - 2);
        return true;
      }
      if (scale <= 2 || direction >= 0) return false;
      // The wheel's focal point stays on the same bubble as the camera zooms.
      // A leaf or empty space must never open a different bubble in the centre.
      for (const circle of shown(view).querySelectorAll('a[data-node] > circle[data-role="bounds"]')) {
        const box = circle.getBoundingClientRect();
        if (Math.hypot(event.clientX - box.left - box.width/2, event.clientY - box.top - box.height/2) > box.width/2) continue;
        const selection = {kind:'node', id:circle.parentElement.dataset.node};
        if (!childOf(view, selection)) return false;
        lastTraversal = performance.now(); wheelDirection = direction;
        return deepDetail({view, selection});
      }
      return false;
    }
    function makeTools(view) {
      let beforeMore = null;
      const binding = bindings.get(view), sub = `h${Math.min(6, Number(viewHeading(view)?.tagName.slice(1) || 3) + 1)}`;
      // Bubble records, case statements and part descriptions have a permanent place below the drawing.
      const world = shown(view), layout = world.dataset.diagram, bubbles = layout === 'bubble_graph';
      const docked = bubbles || layout === 'assurance_case' || layout === 'exploded_axonometric' || !!world.querySelector('[data-part]');
      const inspectable = () => docked && selections.has(view) && (bubbles || !childOf(view, selections.get(view)));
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
      relations.hidden = true;
      // Text, source and settings remain available independently of the line key.
      const more = document.createElement('details'); more.className = 'rgd-more';
      const summary = text('summary', ''); icon(summary, 'Text and settings', 'document');
      more.append(summary);
      // Keep the full notation descriptions available in the text alternative.
      const lines = view.querySelector(':scope > .rgd-line-key'); if (lines) more.append(lines);
      heading.append(name, meta, actions);
      const copy = text('div', '', 'rgd-focus-copy');
      copy.append(statement, description, evidence);
      cue.append(heading, copy); view.querySelector('figure').after(more);
      cue.hidden = true;
      cues.set(view, { cue, name, meta, statement, description, evidence, relations, lists, copy, more, inspectable });
      // Every drawing of the view gets its own anchor identities; the first keeps the plain ones.
      const childTitle = id => { const target = childOf(view, {kind:'node',id}); return target ? title(target) : ''; };
      const nodeName = id => binding.labels.get(`node:${id}`) || binding.labels.get(`edge:${id}`) || id;
      drawings(view).forEach((drawing, index) => {
        const stem = index ? `${view.id}-a${index}` : view.id; drawing.id = `${stem}-world`;
        for (const title of drawing.querySelectorAll('a > title,g > title:not([id])')) {
          title.parentElement.setAttribute('aria-label',title.textContent); if (!bubbles) title.remove();
        }
        for (const [identity, objects] of binding.objects) {
          const anchor = objects.find(object => drawing.contains(object))?.closest('a'); if (anchor) anchor.id = `${stem}-select-${identity.replace(':', '-')}`;
        }
        // Names say what a link does and to what: an arrow by its ends, a box by where it leads.
        for (const anchor of drawing.querySelectorAll('a[data-rgd-select-kind="edge"]')) {
          const edge = binding.edges.get(anchor.dataset.rgdSelectId); if (!edge) continue;
          const [from, to] = pairs(edge)[0];
          anchor.setAttribute('aria-label', `Arrow from ${nodeName(from)} to ${nodeName(to)}${edge.label ? `: ${edge.label}` : ''}`);
        }
        for (const anchor of drawing.querySelectorAll('a.rgd-node[data-node]')) {
          const child = childTitle(anchor.dataset.node), named = anchor.getAttribute('aria-label') || nodeName(anchor.dataset.node);
          if (child && !named.endsWith(`, opens ${child}`)) anchor.setAttribute('aria-label', `${named}, opens ${child}`);
          if (bubbles) {
            const dim = hovering => {
              for (const [id, edge] of binding.edges) {
                const unrelated = hovering && !endpoints(edge).includes(anchor.dataset.node);
                for (const item of binding.objects.get(`edge:${id}`) || []) item.toggleAttribute('data-rgd-dim', unrelated);
              }
            };
            anchor.addEventListener('pointerenter', () => dim(true), {signal});
            anchor.addEventListener('pointerleave', () => dim(false), {signal});
          }
        }
      });
      for (const anchor of view.querySelectorAll('svg.rgd-svg a.rgd-node')) {
        const shortcuts = childOf(view, {kind:'node', id:anchor.dataset.node})
          ? 'ArrowRight ArrowLeft ArrowDown ArrowUp Enter Shift+Enter'
          : 'ArrowRight ArrowLeft ArrowDown ArrowUp Enter';
        anchor.setAttribute('aria-keyshortcuts', bubbles ? shortcuts + ' Escape Backspace Alt+ArrowUp Home' : shortcuts);
      }
      rove(view, entry(view));
      const box = drawing => drawing.getAttribute('viewBox').split(/\s+/).map(Number);
      const fitted = () => shown(view).hasAttribute('data-rgd-fitted');
      const options = JSON.parse(view.dataset.rgvOptions || '{}');
      const scroll = view.querySelector('.rgd-scroll'); scroll.setAttribute('aria-label', `${title(view)}, drawing`);
      cameras.set(view, window.RegenViewport.mount(scroll, {
        surface: world, world: box(world), options, controls: {glyph, inspector:docked},
        reading: {
          traverse: bubbles ? (scale, event) => traverse(view, scale, event) : null,
          canGoUp: () => view === active && trail.length > 1,
          frame: () => contentFrame(view),
          anchor: () => outline ? caseAnchor(view) : fromCorner.has(world.dataset.diagram) ? corner(view) : nodeBoxes(view, entries(view)[0])[0] || null,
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
          requestAnimationFrame(() => refreshSelection(view));
        },
        onOptions: options => { cue.hidden = !options.inspector || !inspectable(); },
        onReset: () => {
          const since = revision;
          if (!selections.has(view)) { announce('Opening view.'); return; }
          clear(view, { reframe: false }); saveNavigation(`#${view.id}`); announce('Opening view.', since);
        },
        onPick: ([x,y]) => {
          for (const objects of binding.objects.values()) {
            const node = objects.find(object=>object.hasAttribute('data-node')); if (!node) continue;
            if (!boxes(view,objects).some(([left,top,width,height])=>x>=left && x<=left+width && y>=top && y<=top+height)) continue;
            const selection = {kind:'node',id:node.dataset.node};
            if (bubbles && !boxes(view,objects).some(([left,top,w,h])=>Math.hypot(x-left-w/2,y-top-h/2)<=w/2)) continue;
            if (childOf(view, selection)) return deepDetail({view, selection});
            select(view,selection,{animate:false});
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
      const workspace = view.querySelector('.rgv-workspace');
      const styles = new Map();
      // Families with a key on the canvas need no second one. Fitted views
      // use the actual connector stroke and the native relationship record.
      if (bubbles || world.hasAttribute('data-rgd-fitted')) for (const path of world.querySelectorAll('path.rgd-connector')) {
        const edge = binding.edges.get(path.closest('[data-edge]')?.dataset.edge), dashed = path.hasAttribute('stroke-dasharray');
        if (bubbles) {
          const label = edge?.optional ? 'Optional' : {dependency:'Observed read, import or dependency', reference:'Declared overlay link or input',
            realization:'Implementation, verification or GSN evidence', association:'Stale binding'}[edge?.relation];
          if (label && !styles.has(label)) styles.set(label, path);
          continue;
        }
        const label = {in_context_of:'Hollow arrow: context', challenges:'Open dashed arrow: challenge',
          read:'Light dashed line: read', reference:'Light dashed line: reference', trigger:'Dashed line: trigger'}[edge?.relation]
          || (dashed ? path.classList.contains('rgd-accent') ? 'Dashed return: cycle' : 'Dashed line: optional'
          : layout === 'data_flow' && path.classList.contains('rgd-link') ? 'Colored line: handover' : '');
        if (label && !styles.has(label)) styles.set(label, path);
      }
      lineKeys.set(view, styles);
      // A book with a top bar has one Key there; a figure without one keeps it in its bottom bar.
      if (styles.size && !barred) {
        const about = text('button','', 'rgd-about'); about.type='button'; icon(about, 'Key', 'information');
        // The Key panel has a heading that takes focus when it opens, as the top bar's Key does.
        const panel = text('div', '', 'rgd-about-panel'), keyHeading = text('div', 'Key', 'rgd-menu-label rgd-panel-heading');
        keyHeading.setAttribute('role', 'heading'); keyHeading.setAttribute('aria-level', sub.slice(1)); keyHeading.tabIndex = -1;
        const list = keyList(view, styles); panel.append(keyHeading, list);
        panel.id=`${view.id}-line-styles`; panel.hidden=true; panel.setAttribute('role', 'group'); panel.setAttribute('aria-label', 'Key');
        about.setAttribute('aria-controls',panel.id);
        const owned = {opener:about, parts:() => [panel, about], close:() => open(false)};
        const open = value => {
          if (value) { list.replaceChildren(...keyList(view, styles).childNodes); panels.opened(owned); } else panels.closed(owned);
          panel.hidden=!value; about.setAttribute('aria-expanded',String(value));
        };
        open(false); about.addEventListener('click',()=>{ const value = panel.hidden; open(value); if (value) keyHeading.focus({preventScroll:true}); },{signal});
        watchKey(panel, about, open);
        view.querySelector('.rgv-tools').append(about); cameras.get(view).overlay(panel);
      }
      cameras.get(view).inspect(cue, clearButton); idle(view); icon(clearButton, 'Close details', 'close');
      // The text alternative follows the bottom bar's controls, last in reading order.
      workspace.append(more);
      const records = document.createElement('details'); records.className = 'rgd-source-records';
      records.append(text('summary', 'Complete component and relationship source'));
      const returnButton = text('button', 'Return to canvas'); returnButton.type = 'button'; returnButton.dataset.rgdAction = 'return'; records.append(returnButton);
      for (const source of view.querySelectorAll(':scope > .rgd-details,:scope > .rgd-relations')) records.append(source);
      const colorKey = view.querySelector(':scope > .rgd-color-key'), rows = new Map();
      if (!colorKey) throw new Error('Native color key is absent.');
      if (bubbles) copy.append(relations); else more.append(relations);
      more.append(colorKey, view.querySelector('.rgv-options'), records);
      const boundary = book.querySelector(':scope > .rgd-boundary-note'); if (boundary) { more.append(text('p', boundary.textContent, 'rgd-boundary-note')); boundary.hidden = true; }
      const body = document.createElement('div'); body.className = 'rgd-more-body'; body.setAttribute('role', 'region'); body.setAttribute('aria-label', 'Text and settings');
      // Opening the panel puts focus on its first heading.
      const bodyHeading = text('div', 'Text and settings', 'rgd-menu-label rgd-panel-heading'); bodyHeading.setAttribute('role', 'heading'); bodyHeading.setAttribute('aria-level', sub.slice(1)); bodyHeading.tabIndex = -1;
      body.append(bodyHeading, ...[...more.children].slice(1)); more.append(body);
      window.RegenContainScroll(body,signal);
      const camera = cameras.get(view);
      const ownedMore = {opener:summary, parts:() => [more], close:() => closeMore()};
      const closeMore = () => {
        panels.closed(ownedMore);
        more.open = records.open = false;
        camera.refresh();
        if (beforeMore) camera.restore(beforeMore);
        beforeMore = null;
      };
      // Every way into Text and settings (its summary, the complete source of a selected element, a link into
      // it) opens it here, through the one owner of the open panel.
      const openMore = () => {
        panels.opened(ownedMore);
        if (more.open) return;
        const before = camera.snapshot(), selected = selections.get(view);
        more.open = true; camera.refresh();
        camera.focus(selected ? boxes(view, binding.objects.get(key(selected))) : [[...before.center,0,0]]);
        beforeMore = before;
      };
      Object.assign(cues.get(view), {closeMore, openMore});
      // An outline has no drawing disclosure, even if fragment reveal opens one.
      const moreToggled = () => {
        if (more.open && outline && caseMode === 'outline') { closeMore(); return; }
        if (!more.open) { panels.closed(ownedMore); return; }
        if (beforeMore === null) { beforeMore = camera.snapshot(); camera.refresh(); }
        panels.opened(ownedMore);
      };
      watchPanel(more, 'open', moreToggled);
      const toggleMore = event => {
        event.preventDefault();
        if (more.open) { closeMore(); summary.focus({preventScroll:true}); return; }
        openMore();
        body.scrollTop = 0; bodyHeading.focus({preventScroll:true});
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
    function refreshSelection(view) {
      const current = selections.get(view);
      if (!current) return;
      const around = boxes(view,[...shown(view).querySelectorAll('[data-near-focus]:not([data-selected])')]);
      cameras.get(view)?.selection(boxes(view,bindings.get(view).objects.get(key(current))), {reframe:false,around});
    }
    function graphAnchor(view, objects) {
      for (const object of live(view, objects)) { const anchor = object.closest('a'); if (anchor) return anchor; }
      return null;
    }
    function select(view, selection, { details = false, animate = true, reframe = true, inspect, silent = false } = {}) {
      const since = revision;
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
      const opening = inspect === undefined && (isBubble(view) || uprightCase(view)) && !cameras.get(view).options().inspector;
      if (opening || inspect !== undefined) cameras.get(view).showInspector(opening || inspect);
      cue.cue.hidden = !cue.inspectable() || !cameras.get(view).options().inspector; cue.cue.dataset.rgdSelected = selection.kind; cue.name.textContent = binding.labels.get(identity);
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
        const firstDd = cue.evidence.querySelector('dd');
        if (firstDd) firstDd.dataset.rgdEvidencePath = firstDd.textContent.trim();
        const digest=cue.evidence.querySelector('dd:nth-of-type(2) code'), disclosure=document.createElement('details');
        if (digest) {
          disclosure.className='rgd-digest'; disclosure.append(text('summary',digest.textContent.slice(0,12)+'…'));
          digest.replaceWith(disclosure); disclosure.append(digest);
          const ownedDigest = {opener:disclosure.firstChild, parts:() => [disclosure], close:() => { disclosure.open = false; }};
          watchPanel(disclosure, 'open', () => disclosure.open ? panels.opened(ownedDigest) : panels.closed(ownedDigest));
        }
      }
      const description = detail.querySelector(':scope > [data-rgd-description]')?.textContent || '';
      cue.description.textContent = description; cue.description.hidden = !description || (!!outline && description === said);
      if (description) window.RegenTerms?.annotate?.(cue.description);
      const opens = childOf(view, selection);
      for (const { group, list } of Object.values(cue.lists)) group.hidden = !list.children.length;
      cue.relations.hidden = !related.size;
      view.querySelectorAll('[data-rgd-action="clear"]').forEach(button => { button.disabled = false; button.hidden = false; });
      if (selection.kind === 'node') rove(view, graphAnchor(view, binding.objects.get(identity)));
      const near = [...related].filter(item => item.startsWith('node:')).flatMap(item => boxes(view, binding.objects.get(item)));
      cameras.get(view).context(cue.inspectable());
      cue.cue.scrollTop = cue.copy.scrollTop = 0;
      cameras.get(view).selection(boxes(view, binding.objects.get(identity)), {reframe: reframe || !cue.cue.hidden, around: near});
      emitSelection(view);
      if (revision !== since) return;
      if (opening && !cue.cue.hidden && !isBubble(view)) cue.name.focus({preventScroll:true});
      if (details) {
        const request = new CustomEvent('regen:diagram-detail', {bubbles:true, cancelable:true,
          detail:{view:view.dataset.rgdView,node:selection.kind==='node'?selection.id:null,edge:selection.kind==='edge'?selection.id:null}});
        if (!book.dispatchEvent(request)) return;
        openAround(view, detail);
        const summary = detail.querySelector('summary') || detail; summary.focus({ preventScroll: true });
        const drawer = summary.closest('.rgd-more-body');
        drawer.scrollTop += summary.getBoundingClientRect().top - drawer.getBoundingClientRect().top;
      }
      if (animate && (details || !cue.cue.hidden)) transition(details ? detail : cue.cue, details ? 'record' : 'focus');
      if (!silent) announce(`${binding.labels.get(identity)} selected. Leads to ${cue.lists.to.list.children.length}, comes from ${cue.lists.from.list.children.length}.${opens ? ` Opens ${title(opens)}.` : ''}`, since);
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
      cue.relations.hidden = true;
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
      if (!Array.isArray(saved) || saved.length > views.length) return;
      const expected = new Map(saved.filter(item => record(item) && byId.has(item.view) && bindings.get(byId.get(item.view)).frames.has(key(item.selection))).map(item => [item.view, item.selection]));
      for (const view of views) {
        const selected = expected.get(view.id);
        if (selected) select(view, selected, { animate: false, reframe:false });
        else if (selections.has(view)) clear(view, {reframe:false});
      }
    }
    function restoreCameras() {
      const restored = new Set(), positions = history.state?.regenDiagramCameras?.[book.id];
      if (Array.isArray(positions) && positions.length <= views.length) for (const item of positions) if (record(item) && byId.has(item.view)) {
        const view = byId.get(item.view); if (cameras.get(view)?.restore(item.camera)) restored.add(view);
      }
      return restored;
    }
    function routeHash(focus = false) {
      let id; try { id = decodeURIComponent(location.hash.slice(1)); } catch { return; }
      if (reader) {
        const target = document.getElementById(id), saved = history.state?.regenMap;
        reader.restore(saved,id);
        if (!id || !target || map.contains(target)) {
          changeCaseMode('map',false); show(active);
          reader.enter(id,focus,saved?.camera); return;
        }
        if (!outline.contains(target) && !target.closest('.rgd-view')) return;
        const mode = outline.contains(target) || history.state?.regenCaseMode === 'outline' ? 'outline' : 'diagram';
        changeCaseMode(mode,false);
      }
      restoreFocus(); const restoredCameras = restoreCameras();
      if (!id) {
        const saved = history.state?.regenDiagramTrails?.[book.id];
        const initial = views.find(view=>view.dataset.rgdView===book.dataset.rgdInitial) || views[0];
        const view = Array.isArray(saved) ? byId.get(saved.at(-1)) || initial : initial;
        trail = savedTrail(view) || [view]; show(view,focus,'back'); return;
      }
      const target = document.getElementById(id); if (!target || !book.contains(target)) return;
      if (outline && outline.contains(target)) {
        if (caseMode !== 'outline') { changeCaseMode('outline', false); show(active); }
        const row = target.closest('[data-case-node]'); if (row) chooseRow(row,true,false);
        return;
      }
      const view = target.closest('.rgd-view'); if (!view || !bindings.has(view)) return;
      const previousDepth = trail.length, restored = savedTrail(view);
      if (restored) trail = restored; else if (active !== view) trail = [view];
      if (active !== view || reader) show(view, focus, trail.length < previousDepth ? 'back' : 'forward'); else crumbs();
      const detail = target.closest('[data-detail-node],[data-detail-edge]'), canvas = graphSelection(target);
      let selection = canvas?.selection || (detail ? detail.dataset.detailNode ? { kind: 'node', id: detail.dataset.detailNode } : { kind: 'edge', id: detail.dataset.detailEdge } : null);
      if (caseMode === 'outline') {
        if (selection?.kind === 'edge') changeCaseMode('diagram');
        else {
          // A host may open every disclosure above a fragment. The source
          // record belongs to the drawing, not to the outline reading path.
          cues.get(view).closeMore();
          if (detail?.matches('details')) detail.open = false;
          selection ||= {kind:'node',id:nodeIds(view)[0]};
          const row = caseRow(view,selection.id);
          if (!detail && !canvas && row) { const branch = rowHead(row).closest('details'); if (branch && row.contains(branch)) branch.open=true; }
          select(view, selection, {animate:false, reframe:false});
          revealRow(row,true);
          return;
        }
      }
      if (selection && outline && (!detail || canvas)) openCaseDrawing(view, selection);
      // A record's address opens the record (the complete source) through the owner, a drawing's address selects.
      else if (selection) select(view, selection, { animate: focus, reframe:!restoredCameras.has(view), details: !!detail && !canvas });
      else openAround(target.closest('.rgd-view'), target.parentElement);
    }
    // Hide the focused canvases in one write phase before
    // mounting cameras; show() refreshes the selected one when it becomes visible.
    if (outline) for (const view of views) view.hidden = true;
    for (const view of views) { makeTools(view); paint(view, null); }
    const index = book.querySelector(':scope > .rgd-index');
    const viewText = [];
    // Full screen shows maximize, and minimize while it fills the window.
    function fullGlyphs(control, frame) {
      if (!control) return;
      const sync = () => { icon(control, control.getAttribute('aria-label'), frame.hasAttribute('data-rg-full') ? 'minimize' : 'maximize'); };
      sync(); frame.addEventListener('rg-full-resize', sync, {signal});
    }
    // One book-level key in the top bar: the shown view's line styles, and an assurance case's key.
    function syncKey(view) {
      if (!keyPanel) return;
      for (const section of keyPanel.querySelectorAll('[data-rgd-key-for]')) section.hidden = section.dataset.rgdKeyFor !== (caseMode === 'map' ? map.id : view.id);
      const idle = !caseKey && !lineKeys.get(view)?.size;
      if (idle) openKey(false, false);
      keyButton.toggleAttribute('data-rgd-idle', idle); keyButton.tabIndex = idle ? -1 : 0;
      if (idle) keyButton.setAttribute('aria-hidden', 'true'); else keyButton.removeAttribute('aria-hidden');
    }
    function makeKey(bar, frame) {
      const shown = views.filter(view => lineKeys.get(view)?.size);
      if (!shown.length && !caseKey) return;
      keyButton = text('button', '', 'rgd-key'); keyButton.type = 'button'; icon(keyButton, caseKey ? 'Case key' : 'Key', 'information');
      keyPanel = text('div', '', 'rgd-key-panel'); keyPanel.id = `${book.id}-key`; keyPanel.hidden = true; keyPanel.tabIndex = -1;
      keyPanel.setAttribute('role', 'group'); keyPanel.setAttribute('aria-label', keyButton.getAttribute('aria-label'));
      keyButton.setAttribute('aria-controls', keyPanel.id); keyButton.setAttribute('aria-expanded', 'false');
      for (const view of shown) {
        const section = text('section', '', 'rgd-key-lines'); section.dataset.rgdKeyFor = view.id;
        const label = text('div', 'Line styles', 'rgd-menu-label'); label.tabIndex = -1;
        // Defer reading computed paint for the whole argument's hidden views.
        const list = map ? text('ul','','rgd-about-key') : keyList(view,lineKeys.get(view));
        section.append(label, list); keyPanel.append(section);
      }
      if (map) {
        const lines = text('section','','rgd-key-lines'); lines.dataset.rgdKeyFor = map.id;
        lines.append(text('div','Map','rgd-menu-label'),text('p','Filled arrows show support, hollow arrows give context. Dashed arrows challenge a node or relation. Heavy lines join cases; dotted lines lead to confidence arguments.'));
        keyPanel.append(lines);
      }
      if (caseKey) {
        const label = text('div', 'Case key', 'rgd-menu-label'); label.tabIndex = -1;
        caseKey.open = true; caseKey.querySelector(':scope > summary').tabIndex = -1; keyPanel.append(label, caseKey);
      }
      const ownedKey = {opener:keyButton, parts:() => [keyPanel, keyButton], close:() => openKey(false, false)};
      openKey = (value, focus = true) => {
        if (value) {
          panels.opened(ownedKey);
          // Paint each sample like its connector in the current appearance.
          if (caseMode !== 'map' && lineKeys.get(active)?.size) {
            keyPanel.querySelector(`[data-rgd-key-for="${CSS.escape(active.id)}"] ul`).replaceWith(keyList(active,lineKeys.get(active)));
          }
        }
        else panels.closed(ownedKey);
        keyPanel.hidden = !value; keyButton.setAttribute('aria-expanded', String(value));
        if (value && focus) ([...keyPanel.querySelectorAll('.rgd-menu-label')].find(item => item.checkVisibility()) || keyPanel).focus({preventScroll:true});
      };
      keyButton.addEventListener('click', () => openKey(keyPanel.hidden), {signal});
      watchKey(keyPanel, keyButton, openKey);
      bar.append(keyButton); frame.append(keyPanel);
    }
    // Icon-only controls name themselves beside the control: below the top bar, above the bottom bar.
    function tooltips(container) {
      const tip = text('span', '', 'rgd-tool-tip'); tip.setAttribute('role', 'tooltip'); tip.hidden = true; container.append(tip);
      let timer = 0, quiet = null;
      const controls = '.rgd-location>button,.rgd-location summary,.rgd-case-modes>button,.rgv-tools button,.rgv-tools .rgv-minimap,.rgv-workspace>.rg-full-control,.rgd-more>summary,.rgd-focus-actions>button';
      const owner = event => event.target instanceof Element ? event.target.closest(controls) : null;
      const hide = () => { clearTimeout(timer); tip.hidden = true; };
      // A press anywhere outside the frame cancels its tooltip, as it closes an open panel.
      tipHiders.add(hide); signal.addEventListener('abort', () => tipHiders.delete(hide), {once:true});
      document.addEventListener('pointerdown', event => { if (!container.contains(event.target)) hide(); }, {signal, capture:true});
      const show = control => {
        if (!control.checkVisibility({visibilityProperty:true}) || control.matches('[aria-expanded="true"],[open]>summary')) return;
        tip.textContent = control.matches('.rgd-view-picker>summary') ? titleText.textContent : control.getAttribute('aria-label') || '';
        if (!tip.textContent) return hide();
        tip.hidden = false;
        const area = container.getBoundingClientRect(), place = control.getBoundingClientRect(), below = !!control.closest('.rgd-location');
        let left = Math.max(4, Math.min(place.left - area.left + place.width / 2 - tip.offsetWidth / 2, area.width - tip.offsetWidth - 4));
        // A bottom drawer leaves room for its tooltips above its top edge.
        const own = control.closest('.rgv-context-row');
        let top = own ? own.getBoundingClientRect().top - area.top - tip.offsetHeight - 4 : below ? place.bottom - area.top + 4 : place.top - area.top - tip.offsetHeight - 4;
        for (const dock of own ? [] : container.querySelectorAll('.rgv-context-row,.rgd-more[open] .rgd-more-body')) {
          const d = dock.getBoundingClientRect();
          if (!d.width || !d.height || left + area.left + tip.offsetWidth <= d.left || left + area.left >= d.right ||
              top + area.top >= d.bottom || top + area.top + tip.offsetHeight <= d.top) continue;
          if (dock.matches('.rgv-context-row') || d.width >= area.width - 4) {
            top = Math.max(4, d.top - area.top - tip.offsetHeight - 4);
          } else {
            left = Math.max(4, d.left - area.left - tip.offsetWidth - 4);
          }
        }
        tip.style.inset = `${top}px auto auto ${left}px`;
      };
      const hover = event => {
        const control = owner(event); if (!control || control === quiet || event.pointerType === 'touch') return;
        clearTimeout(timer); timer = setTimeout(() => show(control), 500);
      };
      const leave = event => {
        const control = owner(event); if (!control || control.contains(event.relatedTarget)) return;
        hide(); if (control === quiet) quiet = null;
      };
      container.addEventListener('pointerover', hover, {signal}); container.addEventListener('pointerout', leave, {signal});
      container.addEventListener('focusin', event => { const control = owner(event); if (control?.matches(':focus-visible')) show(control); else hide(); }, {signal});
      container.addEventListener('focusout', hide, {signal});
      container.addEventListener('pointerdown', event => { quiet = owner(event); hide(); }, {signal, capture:true});
      container.addEventListener('click', hide, {signal, capture:true});
      container.addEventListener('keydown', event => { if (event.key === 'Escape' || event.key === 'Enter' || event.key === ' ') hide(); }, {signal, capture:true});
    }
    let syncBranches = () => {};
    if (index) {
      const frame = text('figure', '', 'rgd-frame'), bar = text('div', '', 'rgd-location');
      index.before(frame); frame.append(bar);
      if (views.length > 1) {
        up = text('button', '', 'rgd-up'); up.type = 'button'; up.append(glyph('arrow--left'));
        up.addEventListener('click', () => { if (trail.length > 1 && caseMode === 'diagram') enterView(trail.at(-2), 'back', trail.length - 2); }, {signal});
        picker = text('details', '', 'rgd-view-picker'); locationName = text('summary', '');
        titleText = text('span', '', 'rgd-title-text'); locationName.append(titleText, glyph('table-of-contents', 16));
        const hint = text('span', 'Views and path'); hint.id = `${book.id}-views-hint`; hint.hidden = true;
        locationName.setAttribute('aria-describedby', hint.id);
        const menu = text('div', '', 'rgd-view-menu');
        const nav = text('nav', '', 'rgd-breadcrumbs'); nav.setAttribute('aria-label', 'Exploration path');
        path = document.createElement('ol'); nav.append(path);
        pathSection = text('section', '', 'rgd-menu-section'); pathSection.append(text('div', 'Path', 'rgd-menu-label'), nav);
        const all = text('section', '', 'rgd-menu-section'); all.append(text('div', 'All views', 'rgd-menu-label'), index);
        if (views.every(isBubble)) {
          pathSection.classList.add('rgd-bubble-path');
          pathSection.replaceChildren(nav);
          bar.after(pathSection);
        } else menu.append(pathSection);
        menu.append(all); picker.append(locationName, menu);
        bar.append(up, picker, hint);
        // Opening the menu puts focus on the current view; arrow keys move in the list.
        const ownedMenu = {opener:locationName, parts:() => [picker], close:() => { picker.open = false; }};
        watchPanel(picker, 'open', () => {
          if (!picker.open) return panels.closed(ownedMenu);
          panels.opened(ownedMenu);
          index.querySelector('[aria-current="location"]')?.focus({preventScroll:true});
        });
        const moveInMenu = event => {
          if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
          const items = [...menu.querySelectorAll('a,[aria-current="location"]')].filter(item => item.checkVisibility());
          const at = items.indexOf(document.activeElement), last = items.length - 1;
          const next = event.key === 'Home' ? 0 : event.key === 'End' ? last : event.key === 'ArrowDown' ? Math.min(last, at + 1) : Math.max(0, at - 1);
          event.preventDefault(); items[next]?.focus({preventScroll:true});
        };
        menu.addEventListener('keydown', moveInMenu, {signal});
      } else {
        // One view: its title is plain text in the same place, not a menu.
        const plain = text('div', '', 'rgd-title'); titleText = text('span', '', 'rgd-title-text'); plain.append(titleText); bar.append(plain);
        index.hidden = true;
      }
      if (outline) {
        frame.classList.add('rgd-case-frame');
        const modes=text('div','','rgd-case-modes');
        modes.setAttribute('role','group'); modes.setAttribute('aria-label','Case presentation'); bar.append(modes);
        if (map) {
          const button = text('button','Map'); button.type = 'button'; button.dataset.caseControl = 'Map';
          button.setAttribute('aria-label','Map'); modes.append(button);
          frame.append(map);
          reader = mountMap(map,JSON.parse(active.dataset.rgvOptions),signal,navigateCase,saveNavigation,rows);
        }
        frame.append(outline);
        for (const [name,carbon] of [['Outline','list--checked'],['Diagram','flow--data']]) {
          const button=document.createElement('button'); button.type='button'; icon(button,name,carbon);
          button.dataset.caseControl=name; modes.append(button);
        }
        // Opening or closing every branch is the outline's first row, not a bar control.
        const branches = text('div', '', 'rgd-case-branches'), toggle = text('button', 'Open all'); toggle.type = 'button';
        branches.append(toggle); outline.prepend(branches);
        syncBranches = () => { toggle.textContent = toggle.dataset.caseControl = [...outline.querySelectorAll('details')].some(d => !d.open) ? 'Open all' : 'Close all'; };
        outline.addEventListener('toggle', () => syncBranches(), {capture:true, signal}); syncBranches();
        for (const entry of caseKey.querySelectorAll('[data-case-key]')) {
          const button=document.createElement('button'); button.type='button';
          Object.assign(button.dataset,entry.dataset); button.setAttribute('aria-pressed','false');
          button.append(...entry.childNodes); entry.replaceWith(button);
        }
        for (const head of outline.querySelectorAll('div.rgd-case-row')) {
          head.tabIndex=0; head.setAttribute('role','button');
        }
        const pressControl = event => {
          const control=event.target.closest('[data-case-control]')?.dataset.caseControl;
          if (control==='Outline' || control==='Diagram' || control==='Map') { navigateCase(control.toLowerCase()); return; }
          if (control) { for (const d of outline.querySelectorAll('details')) d.open=control==='Open all'; syncBranches(); return; }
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
      makeKey(bar, frame);
      fullGlyphs(window.RegenFullScreen(frame, bar, signal).button, frame);
      if (outline) changeCaseMode(caseMode,false);
      for (const view of views) {
        const drawing = view.querySelector('figure'), about = view.querySelector('.rgd-more-body');
        // The bar names the view; the text panel repeats neither the title nor the other ways in.
        const parents = [...view.querySelectorAll(':scope > .rgd-parents')]; for (const item of parents) item.hidden = true;
        const lead = [...view.querySelectorAll(':scope > p:not(.rgd-parents)')];
        const tail = [...view.querySelectorAll(':scope > .rgd-notes,:scope > .rgd-change-ledger')];
        viewText.push({about, lead, tail, parents, workspace:view.querySelector('.rgv-workspace')});
        about.querySelector(':scope > .rgd-panel-heading').after(...lead, ...tail);
        drawing.replaceWith(...drawing.childNodes); frame.append(view);
      }
      tooltips(frame);
      // The live region sits inside what full screen keeps live (the rest of the page becomes inert there).
      if (status) frame.append(status);
      // An assurance case read as its outline shows no drawing frame to take a width class from: the frame
      // takes it from its own width, so the top bar keeps the same sizes in Outline and in Diagram.
      const widthClass = new ResizeObserver(() => { const width = frame.clientWidth; frame.toggleAttribute('data-rgd-compact', width < 392); frame.toggleAttribute('data-rgd-mapless', width < 328); });
      widthClass.observe(frame); signal.addEventListener('abort', () => widthClass.disconnect(), {once:true});
    } else {
      // A one-view figure keeps its heading, description and notes around the frame: moving
      // them into Text and settings would resize the frame within its reserved slot.
      const view = views[0], workspace = view.querySelector('.rgv-workspace');
      view.querySelector('.rgd-more-body > .rgd-panel-heading').after(text('p', book.querySelector(':scope > .rgd-description').textContent));
      fullGlyphs(cameras.get(view).fullScreen, workspace);
      tooltips(workspace);
      if (status) workspace.append(status);
    }
    function chooseRow(row,focus,save=true) {
      const aliases=row.dataset.caseAliases.split(' '), id=row.dataset.caseNode;
      const activeAlias=`${active.id}-node-${id}`;
      const destination=aliases.find(alias=>document.getElementById(alias).closest('.rgd-view').querySelector('[data-detail-node]')?.dataset.detailNode===id);
      const detail=document.getElementById(destination || (aliases.includes(activeAlias)?activeAlias:aliases[0]));
      const view=detail.closest('.rgd-view'); if (active!==view) { trail=[view];show(view); }
      const selected = {kind:'node',id};
      if (caseMode === 'diagram') openCaseDrawing(view,selected);
      else { select(view,selected,{animate:false,reframe:false}); revealRow(row,focus); }
      if (save) saveNavigation(`#${detail.id}`);
    }
    function openCaseDrawing(view, selected, silent = false) {
      cues.get(view).closeMore();
      if (selected) select(view,selected,{animate:false,reframe:false,inspect:!uprightCase(view),silent});
      const area = caseAnchor(view);
      if (area) cameras.get(view).focus([area], {nativeScale:true,fitBounds:true});
      const anchor = selected && graphAnchor(view,bindings.get(view).objects.get(key(selected)));
      (anchor || entry(view) || view.querySelector('.rgd-scroll'))?.focus({preventScroll:true});
    }
    function navigateCase(mode) {
      if (!reader) return changeCaseMode(mode);
      saveNavigation(location.href,true);
      if (mode === caseMode) return;
      if (mode === 'map') {
        const selected = selections.get(active);
        const address = selected ? `argument-map-${selected.kind}-${selected.id}` : reader.current.id;
        changeCaseMode(mode,false); show(active);
        reader.resume(address); saveNavigation(`#${address}`); return;
      }
      if (caseMode === 'map') {
        const detail = reader.detail, view = detail.closest('.rgd-view');
        trail = [view]; active = view;
        const edge = detail.dataset.detailEdge;
        const choice = edge && mode === 'diagram' ? {kind:'edge',id:edge} :
          {kind:'node',id:edge ? bindings.get(view).edges.get(edge).from : detail.dataset.detailNode};
        selections.set(view,choice);
      }
      changeCaseMode(mode);
      const selected = selections.get(active);
      saveNavigation(selected ? selectionHref(active,selected) : `#${active.id}`);
    }
    function changeCaseMode(mode, focus=true) {
      caseMode=mode; const list=mode==='outline', frame=outline.parentElement;
      frame.dataset.caseMode=mode; outline.hidden=!list; idleUp(mode!=='diagram' || trail.length<2);
      if (map) map.hidden=mode!=='map';
      frame.querySelectorAll('.rgd-case-modes>[data-case-control]').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.caseControl.toLowerCase()===mode)));
      if (!focus) return;
      const since = revision, selected = selections.get(active);
      show(active);
      if (list) {
        const node = selected?.kind === 'edge' ? bindings.get(active).edges.get(selected.id).from : selected?.id;
        const row = caseRow(active,node || nodeIds(active)[0]);
        markRow(row); revealRow(row,true);
      } else openCaseDrawing(active,selected,true);
      announce(list ? 'Outline.' : 'Diagram.', since);
    }
    function highlight(button) {
      const value=button.getAttribute('aria-pressed')==='true'?null:button.dataset.caseKey;
      caseKey.querySelectorAll('button').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.caseKey===value)));
      let first=null;
      for (const row of rows) {
        const match=row.dataset.caseType===value || row.dataset.caseStates.split('|').includes(value);
        const box = map && document.getElementById(`argument-map-node-${row.dataset.caseNode}`);
        const visible = !box?.hasAttribute('hidden');
        row.toggleAttribute('data-case-match',match);
        if (match && (caseMode !== 'map' || visible)) {first ||= row; if (caseMode==='outline') revealRow(row,false);}
        if (box) box.querySelector('a').toggleAttribute('data-case-match',match && visible);
        for (const alias of row.dataset.caseAliases.split(' ')) {
          const view=document.getElementById(alias).closest('.rgd-view');
          for (const node of bindings.get(view).objects.get(`node:${row.dataset.caseNode}`)) node.toggleAttribute('data-case-match',match);
        }
      }
      openKey(false,false);
      if (first && caseMode==='outline') rowHead(first).scrollIntoView({block:'nearest'});
      if (first && caseMode==='map') {
        const address = `argument-map-node-${first.dataset.caseNode}`;
        saveNavigation(location.href,true);
        reader.enter(address,false);
        saveNavigation(`#${address}`);
      }
      if (first && caseMode==='diagram' && !active.querySelector('[data-case-match]')) chooseRow(first,false);
      keyButton.focus({preventScroll:true});
    }
    let firstClick = null, touch = null, lastTap = null, suppressTap = null;
    // Use the browser's count, not a second timer or the dblclick target. The
    // inspector can move the drawing between clicks, even out from under the pointer.
    const countClick = event => {
      if (suppressTap && event.timeStamp - suppressTap.time < 400 &&
          ((event.pointerType === 'touch' && event.pointerId === suppressTap.id) ||
           (event.detail > 0 && !event.button && Math.hypot(event.clientX-suppressTap.x,event.clientY-suppressTap.y) <= 8))) {
        suppressTap = null; event.preventDefault(); event.stopImmediatePropagation(); return;
      }
      if (event.pointerType === 'touch') return;
      const first = firstClick; firstClick = null;
      if (event.button || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      if (event.detail === 1 && book.contains(event.target)) {
        const hit = graphSelection(event.target);
        if (hit) firstClick = {...hit,x:event.clientX,y:event.clientY};
      } else if (event.detail === 2 && first && Math.hypot(event.clientX-first.x,event.clientY-first.y) < 24) {
        event.preventDefault(); event.stopPropagation();
        if (first.view === active) {
          if (!deepDetail(first) && cues.get(first.view).inspectable() && !cameras.get(first.view).options().inspector)
            select(first.view, first.selection, {reframe:false, inspect:true});
        }
      }
    };
    document.addEventListener('click', countClick, {signal, capture:true});
    book.addEventListener('click', event => {
      const target = event.target instanceof Element ? event.target : null; if (!target) return;
      if (event.defaultPrevented) return;
      const direct = target.closest('a'), anchor = direct || boxOf(target);
      if (anchor && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0) {
        const href = anchor.getAttribute('href');
        if (href?.startsWith('#')) {
          const destination = byId.get(href.slice(1));
          if (destination) {
            event.preventDefault();
            const direction = anchor.hasAttribute('data-rgd-trail-index') ? 'back' : anchor.hasAttribute('data-rgd-child') ? 'forward' : 'jump';
            if (outline && caseMode === 'outline') changeCaseMode('diagram', false);
            enterView(destination, direction, Number(anchor.dataset.rgdTrailIndex)); return;
          }
          const node = anchor.closest('svg [data-node]'), edge = anchor.closest('svg [data-edge],svg [data-edge-label]');
          const selection = anchor.dataset.rgdSelectKind ? { kind: anchor.dataset.rgdSelectKind, id: anchor.dataset.rgdSelectId }
            : node ? { kind: 'node', id: node.dataset.node } : edge ? { kind: 'edge', id: edge.dataset.edge || edge.dataset.edgeLabel } : null;
          if (selection) {
            event.preventDefault(); const view = anchor.closest('.rgd-view');
            if (node && childOf(view, selection)) {
              deepDetail({view, selection});
              return;
            }
            if (anchor.closest('.rgd-more')) cues.get(view).closeMore();
            // Ordinary selections keep their position under the pointer.
            select(view, selection, {reframe: !anchor.closest('svg')});
            if (!direct) anchor.focus({ preventScroll: true });
            else if (!anchor.closest('svg')) graphAnchor(view, bindings.get(view).objects.get(key(selection)))?.focus({ preventScroll: true });
            if (selections.get(view) === selection) saveNavigation(selectionHref(view, selection));
            return;
          }
        }
      }
      const button = target.closest('button[data-rgd-action]'); if (!button || button.disabled) return;
      const view = button.closest('.rgd-view'), svg = view && shown(view); if (!view || !svg) return;
      const action = button.dataset.rgdAction;
      const since = revision;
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
      if (action === 'reset') { reset(view); transition(svg.parentElement, 'overview'); announce('Opening view.', since); return; }
      if (action === 'clear') {
        const selected = selections.get(view), anchor = selected && graphAnchor(view, bindings.get(view).objects.get(key(selected)));
        if (uprightCase(view)) cameras.get(view).showInspector(false);
        // Closing the details leaves the drawing where the reader left it.
        clear(view, {reframe:false}); transition(svg.parentElement, 'overview'); saveNavigation(`#${view.id}`);
        (anchor || view.querySelector('.rgd-scroll'))?.focus({ preventScroll: true }); if (selected) announce('Selection cleared.', since); return;
      }
    }, {signal});
    function graphSelection(target) {
      if (map && map.contains(target)) return null;
      const object = target instanceof Element ? target.closest('svg.rgd-svg [data-node],svg.rgd-svg [data-edge],svg.rgd-svg [data-edge-label],svg.rgd-svg a[data-rgd-select-kind][data-rgd-select-id]') : null;
      if (!object) return null;
      const selection = object.dataset.rgdSelectKind ? {kind:object.dataset.rgdSelectKind,id:object.dataset.rgdSelectId}
        : object.dataset.node ? {kind:'node',id:object.dataset.node} : {kind:'edge',id:object.dataset.edge || object.dataset.edgeLabel};
      return { view: object.closest('.rgd-view'), selection };
    }
    function deepDetail(selected) {
      if (!selected) return false;
      const child = childOf(selected.view, selected.selection);
      if (!child) return false;
      if (isBubble(selected.view)) {
        enterView(child, 'forward', null, selected.selection);
        return true;
      }
      if (key(selections.get(selected.view)) !== key(selected.selection)) {
        const since = revision;
        select(selected.view, selected.selection, {animate:false, reframe:false, silent:true});
        if (revision !== since) return false;
      }
      enterView(child, 'forward');
      return true;
    }
    book.addEventListener('focusin', event => {
      const anchor = event.target instanceof Element ? event.target.closest('svg.rgd-svg a') : null;
      if (anchor && !map?.contains(anchor)) rove(anchor.closest('.rgd-view'), anchor);
    }, {signal});
    book.addEventListener('keydown', event => {
      const selected = graphSelection(event.target);
      if (isBubble(active) && trail.length > 1 && !openPanel && !event.ctrlKey && !event.metaKey && !event.shiftKey &&
          !event.target.closest('input,textarea,select,[contenteditable],[role="separator"]') &&
          (event.altKey ? event.key === 'ArrowUp' : ['Home','Backspace'].includes(event.key))) {
        event.preventDefault();
        const index = event.key === 'Home' ? 0 : trail.length - 2;
        enterView(trail[index], 'back', index);
      } else if (event.key === 'Enter' && selected && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        if (childOf(selected.view, selected.selection) && !(event.shiftKey && isBubble(selected.view))) deepDetail(selected);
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
        else if (caseMode === 'diagram' && selections.has(view || active) && (isBubble(active) || event.target.closest('.rgv-workspace') || event.target.closest('[data-rg-full]'))) {
          event.preventDefault(); (view || active).querySelector('[data-rgd-action="clear"]')?.click();
        }
        else if (trail.length > 1 && caseMode === 'diagram') { event.preventDefault(); enterView(trail.at(-2), 'back', trail.length - 2); }
      }
    }, {signal});
    // Both taps must start and end on the same link within 8 px per contact, with no other contact down
    // anywhere on the page meanwhile. The second must start within 400 ms of the first's end.
    // Contacts are counted by pointer and by touch events: a finger the browser took for scrolling gets a
    // pointercancel but stays on the screen, and its touch events still count it.
    const contacts = new Set(); let fingers = 0;
    const crowded = () => contacts.size > 1 || fingers > 1;
    // Captions paint above the paths. Both ends of a tap and the resulting
    // click must resolve to the same link, even if the second tap hits the line.
    function boxOf(target) {
      if (!(target instanceof Element)) return null;
      const link = target.closest('svg.rgd-svg a');
      if (link || !target.closest('svg.rgd-svg [data-edge-label]')) return link;
      const hit = graphSelection(target);
      return hit && bindings.has(hit.view) ? graphAnchor(hit.view, bindings.get(hit.view).objects.get(key(hit.selection))) : null;
    }
    const cancelTap = () => { touch = null; lastTap = null; };
    const contactDown = event => {
      const previous = lastTap; cancelTap(); suppressTap = null;
      if (event.pointerType !== 'touch') return;
      contacts.add(event.pointerId);
      if (!event.isPrimary || crowded() || !book.contains(event.target)) return;
      const object = boxOf(event.target), hit = graphSelection(object);
      if (hit) touch = {...hit, object, id:event.pointerId, x:event.clientX, y:event.clientY,
        second:previous?.object === object && event.timeStamp - previous.time < 400};
      // A compatibility mousedown after pointerup would blur the record
      // opened by the second tap before the suppressed click arrives.
      if (touch?.second) event.preventDefault();
    };
    const contactUp = event => { contacts.delete(event.pointerId); };
    const fingersNow = event => { fingers = event.touches.length; if (crowded()) { touch = null; lastTap = null; } };
    document.addEventListener('pointerdown', contactDown, {signal, capture:true});
    for (const type of ['pointerup', 'pointercancel']) document.addEventListener(type, contactUp, {signal, capture:true});
    for (const type of ['touchstart', 'touchend', 'touchcancel']) document.addEventListener(type, fingersNow, {signal, capture:true, passive:true});
    // Opening the inspector can scroll the drawing, so cancel on input, not on scroll events.
    for (const type of ['keydown', 'wheel']) window.addEventListener(type, cancelTap, {signal, capture:true, passive:true});
    book.addEventListener('pointermove', event => {
      if (touch && touch.id === event.pointerId && Math.hypot(event.clientX-touch.x,event.clientY-touch.y)>8) { touch = null; lastTap = null; }
    }, {signal});
    book.addEventListener('pointerup', event => {
      if (!touch || touch.id !== event.pointerId) return;
      const tap = touch; touch = null;
      // The tap ends where it began (capture keeps the event's target, so the point decides).
      const ended = boxOf(document.elementFromPoint(event.clientX, event.clientY));
      if (!tap.object || !tap.selection || ended !== tap.object || Math.hypot(event.clientX-tap.x,event.clientY-tap.y) > 8) { lastTap = null; return; }
      if (tap.second) {
        // Some browsers deliver the ensuing click without the touch pointer's identity.
        suppressTap = {id:event.pointerId,x:event.clientX,y:event.clientY,time:event.timeStamp};
        if (tap.view === active && !deepDetail(tap) && cues.get(tap.view).inspectable() && !cameras.get(tap.view).options().inspector)
          select(tap.view, tap.selection, {reframe:false, inspect:true});
      } else lastTap = {object:tap.object,time:event.timeStamp};
    }, {signal});
    book.addEventListener('pointercancel',cancelTap,{signal});
    // A capture lost during a contact cancels it; Firefox also reports the touch's implicit capture lost after
    // its pointerup, which must not forget the finished tap that may start a double tap.
    book.addEventListener('lostpointercapture', event => { if (touch && touch.id === event.pointerId) cancelTap(); }, {signal});
    document.addEventListener('visibilitychange', cancelTap, { signal });
    const owner = book.querySelector(':scope > .rgd-frame') || book;
    const removal = new MutationObserver(()=>{if(!owner.isConnected)unmount(book);});
    for(let ancestor=owner.parentNode;ancestor;ancestor=ancestor.parentNode)removal.observe(ancestor,{childList:true});
    signal.addEventListener('abort',()=>removal.disconnect(),{once:true});
    // A guide search can land inside a different view. Open it through the
    // same controls as fragment navigation without replacing the search URL.
    book.addEventListener('regen:reveal-passage', event => {
      const target = event.target, view = target.closest('.rgd-view');
      if (view && bindings.has(view)) {
        if (outline && caseMode !== 'diagram') changeCaseMode('diagram', false);
        if (active !== view) trail = [view];
        if (active !== view || view.hidden) show(view);
        if (titleText && target === viewHeading(view)) event.detail.target = titleText;
      } else if (outline?.contains(target) && caseMode !== 'outline') {
        changeCaseMode('outline', false);
        show(active);
      }
      openAround(view, target.closest('summary')?.parentElement?.parentElement ?? target.parentElement);
    }, {signal});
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
      if (event.navigationType !== 'traverse' || !event.canIntercept || !event.destination.sameDocument) return;
      const destination = new URL(event.destination.url).hash.slice(1);
      if ((byId.has(location.hash.slice(1)) && byId.has(destination)) ||
          (map && map.contains(document.getElementById(destination))))
        event.intercept({scroll:'manual', focusReset:'manual'});
    }
    window.navigation?.addEventListener('navigate', keepLayerInPlace, {signal});
    addEventListener('hashchange', () => routeHash(true), { signal }); addEventListener('popstate', () => routeHash(true), { signal });
    addEventListener('visibilitychange', () => { if (document.hidden) settle(); }, { signal }); reduced.addEventListener('change', () => { if (reduced.matches) settle(); }, { signal });
    const beforePrint = () => {
      if (printState) return;
      const focused = document.activeElement;
      const focus = viewText.some(({lead, tail}) => [...lead, ...tail].some(node => node.contains(focused))) ? focused : null;
      for (const {workspace, lead, tail, parents} of viewText) { workspace.before(...lead); workspace.after(...tail); for (const item of parents) item.hidden = false; }
      settle(); printState = { focus, restoreMap:reader?.print(), details: [...book.querySelectorAll('details')].map(detail => [detail, detail.open]), views: views.map(view => [view, selections.get(view) || null]) };
      printState.details.forEach(([detail]) => { detail.open = true; }); views.forEach(view => { paint(view, null); view.inert = false; });
    };
    const afterPrint = () => {
      if (!printState) return;
      for (const {about, lead, tail, parents} of viewText) { about.querySelector(':scope > .rgd-panel-heading').after(...lead, ...tail); for (const item of parents) item.hidden = true; }
      printState.details.forEach(([detail, open]) => { detail.open = open; });
      printState.views.forEach(([view, selection]) => { paint(view, selection); view.inert = view.hidden; });
      printState.restoreMap?.();
      printState.focus?.focus({preventScroll:true}); printState = undefined;
    };
    addEventListener('beforeprint', beforePrint, { signal }); addEventListener('afterprint', afterPrint, { signal });
    if (reader) matchMedia('print').addEventListener('change', event => event.matches ? beforePrint() : afterPrint(), { signal });
  }
  function guarded(book) {
    try { mount(book); }
    catch (error) {
      for (const view of book.querySelectorAll('.rgd-view[hidden]')) { view.hidden = false; view.inert = false; }
      const message = text('p', `Interactive controls unavailable: ${error.message} The complete static diagrams remain below.`, 'rgd-error');
      message.setAttribute('role', 'status'); book.prepend(message);
    }
  }
  function start() { document.querySelectorAll('[data-rgd]').forEach(guarded); }
  // A live page inserts a newly rendered book and mounts it; it unmounts the book it replaces.
  function unmount(book) { lifetimes.get(book)?.abort(); lifetimes.delete(book); }
  window.RegenDiagram = Object.freeze({ mount: guarded, unmount });
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true }); else start();
})();
