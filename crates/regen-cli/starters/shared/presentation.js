// SPDX-License-Identifier: Apache-2.0
// Optional presentation only. Reading, native disclosures and source links work without it.
(() => {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const forced = matchMedia('(forced-colors: active)');
  const print = matchMedia('print');
  const documentation = document.documentElement.hasAttribute('data-documentation-reading');
  const defaults = { theme: document.documentElement.dataset.theme, spacing: 'standard', focus: false };
  let reading = { ...defaults };
  const key = 'critx.documentation.reading.v1';
  if (documentation) {
    try {
      const value = JSON.parse(sessionStorage.getItem(key));
      if (value && ['system', 'dark', 'light'].includes(value.theme)
          && ['standard', 'relaxed'].includes(value.spacing)
          && typeof value.focus === 'boolean') {
        reading = { theme: value.theme, spacing: value.spacing, focus: value.focus };
        if (reading.theme === 'system') reading.theme = defaults.theme;
      }
    } catch {}
  }
  const refresh = [];
  const updateAll = () => refresh.forEach(update => update());
  const applyReading = () => {
    if (!documentation) return;
    const root = document.documentElement;
    root.dataset.theme = reading.theme;
    root.dataset.readingSpacing = reading.spacing;
    root.dataset.readingFocus = String(reading.focus);
    for (const form of document.querySelectorAll('[data-reading-options] form')) {
      form.elements.theme.value = reading.theme;
      form.elements.spacing.value = reading.spacing;
      if (form.elements.focus) form.elements.focus.checked = reading.focus;
    }
    updateAll();
  };
  const saveReading = () => {
    try { sessionStorage.setItem(key, JSON.stringify(reading)); } catch {}
    applyReading();
  };
  for (const panel of document.querySelectorAll('[data-reading-options]')) {
    const form = panel.querySelector('form');
    if (!documentation || !form) continue;
    panel.hidden = false;
    form.addEventListener('submit', event => event.preventDefault());
    form.addEventListener('change', () => {
      reading = { theme: form.elements.theme.value, spacing: form.elements.spacing.value,
        focus: form.elements.focus?.checked ?? reading.focus };
      saveReading();
    });
    form.addEventListener('reset', event => {
      event.preventDefault();
      reading = { ...defaults };
      try { sessionStorage.removeItem(key); } catch {}
      applyReading();
    });
  }
  applyReading();
  const guideNavigation = document.querySelector('[data-guide-navigation]');
  const narrow = matchMedia('(max-width: 54rem)');
  if (guideNavigation && !narrow.matches) guideNavigation.open = true;
  // Header sheets (marked data-header-sheet): one at a time, closed by Escape or a press outside.
  // The guide navigation is a sheet on narrow screens only; on wide ones it is simply present.
  const sheets = [...document.querySelectorAll('[data-header-sheet]')];
  const sheet = element => element !== guideNavigation || narrow.matches;
  if (sheets.length) {
    if (sheets.includes(guideNavigation)) narrow.addEventListener('change', () => { guideNavigation.open = !narrow.matches; });
    for (const element of sheets) {
      element.addEventListener('toggle', () => {
        if (!element.open || !sheet(element)) return;
        for (const other of sheets) if (other !== element && sheet(other)) other.open = false;
      });
    }
    document.addEventListener('keydown', event => {
      if (event.key !== 'Escape') return;
      for (const element of sheets) {
        if (!element.open || !sheet(element)) continue;
        const inside = element.contains(document.activeElement);
        element.open = false;
        if (inside) element.querySelector('summary')?.focus();
      }
    });
    document.addEventListener('pointerdown', event => {
      for (const element of sheets) {
        if (element.open && sheet(element) && !element.contains(event.target) && !event.target.closest?.('[data-guide-search]')) element.open = false;
      }
    });
  }
  // Where the navigation scrolls on its own, the current page starts in view.
  const currentGuide = guideNavigation?.querySelector('a[aria-current="page"]');
  if (currentGuide && guideNavigation.open && guideNavigation.scrollHeight > guideNavigation.clientHeight + 1) {
    const frame = guideNavigation.getBoundingClientRect();
    const row = currentGuide.getBoundingClientRect();
    if (row.bottom > frame.bottom || row.top < frame.top) guideNavigation.scrollTop += row.top - frame.top - frame.height / 3;
  }
  for (const root of document.querySelectorAll('[data-regen-motion]')) {
    const image = root.querySelector('img[data-motion-src][data-still-src]');
    if (!image || typeof IntersectionObserver !== 'function') continue;
    const still = image.dataset.stillSrc;
    const motion = image.dataset.motionSrc;
    const local = value => {
      if (/^data:image\/svg\+xml;base64,[A-Za-z0-9+/]+={0,2}$/.test(value)) return true;
      try {
        const url = new URL(value, document.baseURI);
        return url.pathname.endsWith('.svg') && (location.protocol === 'file:'
          ? url.protocol === 'file:' : url.origin === location.origin);
      } catch { return false; }
    };
    if (!local(still) || !local(motion)) continue;
    const lead = documentation && root.dataset.regenMotion === 'lead';
    let visible = false;
    const update = () => {
      const allowed = !reduced.matches && !forced.matches && !print.matches;
      const compact = documentation && image.clientWidth < 240 && local(image.dataset.compactSrc || '');
      const playing = allowed && visible && !document.hidden && !compact;
      const light = documentation && document.documentElement.dataset.theme === 'light';
      const next = compact ? (light && local(image.dataset.compactLightSrc || '') ? image.dataset.compactLightSrc : image.dataset.compactSrc)
        : light && local(image.dataset.stillLightSrc || '') && local(image.dataset.motionLightSrc || '')
          ? (playing ? image.dataset.motionLightSrc : image.dataset.stillLightSrc) : (playing ? motion : still);
      if (image.getAttribute('src') !== next) image.setAttribute('src', next);
      root.dataset.motionState = playing ? 'playing' : 'still';
      if (lead) document.documentElement.dataset.ambient = playing ? 'running' : 'paused';
    };
    const observer = new IntersectionObserver(entries => {
      visible = entries.some(entry => entry.isIntersecting);
      update();
    });
    observer.observe(root);
    refresh.push(update);
    update();
  }
  for (const preference of [reduced, forced, print]) preference.addEventListener('change', updateAll);
  document.addEventListener('visibilitychange', updateAll);
  addEventListener('pagehide', () => {
    for (const image of document.querySelectorAll('img[data-motion-src][data-still-src]')) {
      image.setAttribute('src', image.dataset.stillSrc);
    }
  });
  addEventListener('pageshow', updateAll);
  addEventListener('resize', updateAll);

  for (const form of document.querySelectorAll('[data-guide-search]')) {
    const input = form.querySelector('input[type="search"]');
    const nav = form.closest('nav') || guideNavigation?.querySelector('nav');
    const status = form.querySelector('[role="status"]');
    if (!input || !nav || !status) continue;
    const rows = [...nav.querySelectorAll('li')];
    const groups = [...nav.querySelectorAll('details')].map(element => ({ element, open: element.open }));
    form.hidden = false;
    form.addEventListener('submit', event => event.preventDefault());
    const filter = () => {
      const query = input.value.trim().toLocaleLowerCase();
      let matches = 0;
      for (const row of rows) {
        row.hidden = query !== '' && !row.textContent.toLocaleLowerCase().includes(query);
        if (!row.hidden) matches += 1;
      }
      for (const group of groups) {
        group.element.open = query ? !!group.element.querySelector('li:not([hidden])') : group.open;
      }
      for (const label of nav.querySelectorAll('.nav-group')) {
        const list = label.nextElementSibling;
        label.hidden = query !== '' && !!list && !list.querySelector('li:not([hidden])');
      }
      status.textContent = query ? (matches ? `${matches} matching guides or sections` : 'No match. Clear the search or press Escape to show all guides.') : '';
      // A filter outside the navigation opens it, so the matches are on screen.
      if (query && guideNavigation && !form.closest('nav')) guideNavigation.open = true;
    };
    input.addEventListener('input', filter);
    input.addEventListener('keydown', event => {
      if (event.key === 'Escape') { input.value = ''; filter(); }
    });
    document.addEventListener('keydown', event => {
      if (event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey
          && !event.target.closest('input,textarea,select,[contenteditable="true"]')) {
        event.preventDefault();
        if (reading.focus) { reading.focus = false; saveReading(); }
        if (guideNavigation) guideNavigation.open = true;
        input.focus();
      }
    });
  }
  for (const explorer of document.querySelectorAll('[data-source-explorer]')) {
    const controls = explorer.querySelector('.explorer-controls');
    if (!controls) continue;
    controls.hidden = false;
    const stages = [...explorer.querySelectorAll('li > details')];
    controls.querySelector('[data-source-expand]').addEventListener('click', () => stages.forEach(stage => { stage.open = true; }));
    controls.querySelector('[data-source-collapse]').addEventListener('click', () => stages.forEach(stage => { stage.open = false; }));
  }
  const revealFragment = () => {
    let target;
    try { target = document.getElementById(decodeURIComponent(location.hash.slice(1))); } catch { return; }
    if (!target) return;
    if (target.tagName === 'DETAILS') target.open = true;
    for (let parent = target.parentElement; parent; parent = parent.parentElement) {
      if (parent.tagName === 'DETAILS') parent.open = true;
    }
  };
  addEventListener('hashchange', revealFragment);
  revealFragment();
  // The page outline marks the section being read; without scripting it is a plain list.
  const outline = [...document.querySelectorAll('.page-contents a[href^="#"]')];
  if (outline.length && typeof IntersectionObserver === 'function') {
    const targets = new Map();
    for (const link of outline) {
      let target = null;
      try { target = document.getElementById(decodeURIComponent(link.hash.slice(1))); } catch {}
      if (target) targets.set(target, link);
    }
    const seen = new Set();
    const mark = () => {
      const first = [...targets.keys()].find(target => seen.has(target));
      for (const [target, link] of targets) {
        if (target === first) link.setAttribute('aria-current', 'location');
        else link.removeAttribute('aria-current');
      }
    };
    const observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (entry.isIntersecting) seen.add(entry.target); else seen.delete(entry.target);
      }
      mark();
    }, { rootMargin: '0px 0px -60% 0px' });
    for (const target of targets.keys()) observer.observe(target);
  }
  // One page outline: open as a rail on wide screens, a closed disclosure above the article elsewhere.
  const pageContents = document.querySelector('[data-page-contents]');
  if (pageContents) {
    const wide = matchMedia('(min-width: 82rem)');
    const place = () => { pageContents.open = wide.matches; };
    wide.addEventListener('change', place);
    place();
  }
  // Actions answer a fine pointer with a pool of light where it rests; keyboard focus keeps the pool centred.
  if (documentation && matchMedia('(hover: hover) and (pointer: fine)').matches) {
    const actions = '.btn, .page-pager a, .resource-links .resource-link, .explore-entry, .code-tools > button';
    let lit = null;
    let point = null;
    let frame = 0;
    const place = () => {
      frame = 0;
      if (!lit || !point) return;
      const box = lit.getBoundingClientRect();
      if (!box.width || !box.height) return;
      lit.style.setProperty('--light-x', `${Math.round((point.x - box.left) / box.width * 100)}%`);
      lit.style.setProperty('--light-y', `${Math.round((point.y - box.top) / box.height * 100)}%`);
    };
    document.addEventListener('pointermove', event => {
      const still = reduced.matches || forced.matches;
      const target = !still && event.target instanceof Element ? event.target.closest(actions) : null;
      if (lit && lit !== target) { lit.style.removeProperty('--light-x'); lit.style.removeProperty('--light-y'); }
      lit = target;
      point = { x: event.clientX, y: event.clientY };
      if (lit && !frame) frame = requestAnimationFrame(place);
    }, { passive: true });
  }
  // The landing title converts between its reading and machine faces at a seam of light: one pass there and
  // back on arrival, then under a fine pointer. Still without scripting, and where the title wraps.
  const leadTitle = documentation ? document.querySelector('[data-lead-title]') : null;
  const leadText = leadTitle?.querySelector('span');
  if (leadTitle && leadText && leadTitle.dataset.machine) {
    const machine = document.createElement('span');
    machine.className = 'lead-machine';
    machine.setAttribute('aria-hidden', 'true');
    const glyphs = machine.appendChild(document.createElement('span'));
    glyphs.textContent = leadTitle.dataset.machine;
    leadTitle.append(machine);
    const calm = () => reduced.matches || forced.matches || print.matches;
    const fit = () => {
      // The span is a grid item, so its own box is one rectangle however the text wraps: measure the text's line boxes.
      const text = document.createRange(); text.selectNodeContents(leadText);
      const lines = new Set([...text.getClientRects()].map(box => Math.round(box.top))).size;
      const width = text.getBoundingClientRect().width;
      if (lines !== 1 || !width) { delete leadTitle.dataset.seam; leadTitle.style.removeProperty('--machine-size'); return false; }
      leadTitle.style.setProperty('--machine-size', '100px');
      const advance = () => parseFloat(getComputedStyle(glyphs).width);
      const reference = advance();
      if (!reference) return false;
      leadTitle.style.setProperty('--machine-size', `${100 * width / reference}px`);
      // A hinted face can round its advances at the fitted size.
      glyphs.style.transform = `scaleX(${width / advance()})`;
      return true;
    };
    const rest = () => { delete leadTitle.dataset.seam; leadTitle.style.removeProperty('--seam-at'); };
    leadTitle.addEventListener('animationend', event => { if (event.animationName === 'lead-seam-pass') rest(); });
    leadTitle.addEventListener('pointermove', event => {
      if (calm() || event.pointerType !== 'mouse' || leadTitle.dataset.seam === 'pass' || !leadTitle.style.getPropertyValue('--machine-size')) return;
      const box = leadText.getBoundingClientRect();
      leadTitle.dataset.seam = 'held';
      leadTitle.style.setProperty('--seam-at', `${Math.min(100, Math.max(0, (event.clientX - box.left) / box.width * 100)).toFixed(1)}%`);
    }, { passive: true });
    leadTitle.addEventListener('pointerleave', () => { if (leadTitle.dataset.seam === 'held') rest(); });
    refresh.push(() => { if (calm()) rest(); });
    addEventListener('resize', () => { if (!fit()) rest(); });
    document.fonts?.addEventListener('loadingdone', fit);
    (document.fonts?.ready ?? Promise.resolve()).then(() => { if (fit() && !calm() && !document.hidden) leadTitle.dataset.seam = 'pass'; });
  }
  // A short machine word in prose stays whole: a flag or file name does not break at its hyphen.
  if (documentation) {
    for (const code of document.querySelectorAll('main article :is(p, li, dd, dt, summary, figcaption) > code')) {
      if (code.textContent.length <= 32) code.dataset.whole = '';
    }
  }
  // Reference tables: short key columns stay on one line, numeric columns align right, and a table
  // that cannot fit a phone becomes labelled rows. Without scripting a table wraps between words and scrolls.
  const tables = documentation ? [...document.querySelectorAll('main .table-scroll > table')].filter(table => table.tHead?.rows.length && table.tBodies.length) : [];
  if (tables.length) {
    const phone = matchMedia('(max-width: 34rem)');
    const number = /^[+\-−–]?\d[\d.,\u00a0\u202f ]*(?:\s?(?:%|[kMG]i?B|B|ms|s|×))?$/u;
    for (const table of tables) {
      const heads = [...table.tHead.rows[0].cells];
      const rows = [...table.tBodies].flatMap(body => [...body.rows]);
      // Labelled rows change display, so the native roles are restated once.
      table.setAttribute('role', 'table');
      for (const group of [table.tHead, ...table.tBodies]) group.setAttribute('role', 'rowgroup');
      for (const row of table.rows) row.setAttribute('role', 'row');
      for (const head of heads) head.setAttribute('role', 'columnheader');
      heads.forEach((head, column) => {
        const cells = rows.map(row => row.cells[column]).filter(Boolean);
        const label = head.textContent.trim();
        for (const cell of cells) {
          cell.dataset.label = label;
          cell.setAttribute('role', cell.tagName === 'TH' ? 'rowheader' : 'cell');
        }
        // A short machine word in a cell stays whole; only long strings such as digests may break anywhere.
        for (const cell of cells) for (const code of cell.querySelectorAll('code')) if (code.textContent.length <= 24) code.dataset.whole = '';
        if (cells.length > 1 && cells.every(cell => number.test(cell.textContent.trim()))) {
          for (const cell of [head, ...cells]) cell.dataset.numeric = '';
        }
      });
    }
    // The width a heading needs to stand in two balanced lines, from its words as laid out.
    const balanced = head => {
      const walker = document.createTreeWalker(head, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      const words = [];
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        for (const match of node.data.matchAll(/\S+/g)) {
          range.setStart(node, match.index);
          range.setEnd(node, match.index + match[0].length);
          words.push(range.getBoundingClientRect().width);
        }
      }
      if (words.length < 3) return 0;
      const style = getComputedStyle(head);
      const space = parseFloat(style.fontSize) * .26;
      const run = list => list.reduce((sum, width) => sum + width, 0) + space * (list.length - 1);
      let best = Infinity;
      for (let cut = 1; cut < words.length; cut += 1) best = Math.min(best, Math.max(run(words.slice(0, cut)), run(words.slice(cut))));
      return Math.ceil(best + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight)) + 2;
    };
    let fitted = 0;
    const fit = () => {
      if (print.matches) return;
      fitted = innerWidth;
      const heads = tables.flatMap(table => [...table.tHead.rows[0].cells]);
      for (const table of tables) { table.removeAttribute('data-layout'); table.removeAttribute('data-key-column'); }
      for (const head of heads) head.style.removeProperty('min-inline-size');
      const widths = heads.map(balanced);
      heads.forEach((head, index) => { if (widths[index]) head.style.minInlineSize = `${Math.min(widths[index], 240)}px`; });
      const crowded = tables.map(table => table.parentElement.scrollWidth > table.parentElement.clientWidth + 1);
      tables.forEach((table, index) => {
        if (phone.matches && crowded[index]) table.dataset.layout = 'rows';
        else if (!crowded[index]) table.dataset.keyColumn = '';
      });
      // A key column keeps one line only where that leaves the table inside its frame and the column under two fifths of it.
      const loose = tables.map(table => {
        if (!table.hasAttribute('data-key-column')) return false;
        const frame = table.parentElement;
        const key = table.rows[0].cells[0].getBoundingClientRect().width;
        return frame.scrollWidth > frame.clientWidth + 1 || key > Math.min(frame.clientWidth * .4, 304);
      });
      tables.forEach((table, index) => { if (loose[index]) table.removeAttribute('data-key-column'); });
    };
    fit();
    document.fonts?.ready.then(fit);
    addEventListener('resize', () => { if (innerWidth !== fitted) requestAnimationFrame(fit); });
  }
  // Code blocks: a copy control on the block's edge, and a selected or deep-linked line that stays marked.
  const blocks = documentation ? [...document.querySelectorAll('main article pre')].filter(pre =>
    !pre.closest('[data-rge-exploration], [data-rgd], [data-regen-showcase]') && pre.querySelector(':scope > code')) : [];
  if (blocks.length) {
    const write = async value => {
      try { await navigator.clipboard.writeText(value); return true; } catch {}
      const area = document.createElement('textarea');
      area.value = value;
      area.setAttribute('readonly', '');
      area.style.cssText = 'position:fixed;inset:0 auto auto 0;opacity:0';
      document.body.append(area);
      area.select();
      let copied = false;
      try { copied = document.execCommand('copy'); } catch {}
      area.remove();
      return copied;
    };
    // Logical lines as [top, bottom] inside the block's padding box; a wrapped line is one band.
    const bands = (pre, code) => {
      const origin = pre.getBoundingClientRect().top + pre.clientTop;
      const lead = parseFloat(getComputedStyle(pre).lineHeight) || 24;
      const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      const result = [];
      let start = null;
      let last = null;
      const close = (node, offset) => {
        range.setStart(start[0], start[1]);
        range.setEnd(node, offset);
        const boxes = [...range.getClientRects()].filter(box => box.height);
        if (!boxes.length) result.push(null);
        else {
          const top = Math.min(...boxes.map(box => box.top));
          const bottom = Math.max(...boxes.map(box => box.bottom));
          const pad = Math.max(0, (lead - (boxes[0].bottom - boxes[0].top)) / 2);
          result.push([top - pad - origin, bottom + pad - origin]);
        }
      };
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        let from = 0;
        if (!start) start = [node, 0];
        for (let at = node.data.indexOf('\n'); at >= 0; at = node.data.indexOf('\n', from)) {
          close(node, Math.min(at + 1, node.data.length));
          from = at + 1;
          start = [node, from];
        }
        last = node;
      }
      if (start && last && (start[0] !== last || start[1] < last.data.length)) close(last, last.data.length);
      return result;
    };
    const controls = new Map();
    let active = null;
    document.addEventListener('click', event => {
      if (active && !active.pre.contains(event.target)) active.clear();
    }, true);
    blocks.forEach((pre, index) => {
      const code = pre.querySelector(':scope > code');
      if (!pre.id) pre.id = `code-${index + 1}`;
      const tools = document.createElement('span');
      tools.className = 'code-tools';
      const state = document.createElement('span');
      state.dataset.codeState = '';
      state.setAttribute('role', 'status');
      const syntax = document.createElement('span');
      syntax.textContent = code.dataset.syntax || (code.className.match(/(?:^|\s)language-([\w+#.-]+)/) || [])[1] || '';
      const copy = document.createElement('button');
      copy.type = 'button';
      copy.textContent = 'Copy';
      tools.append(state, syntax, copy);
      pre.append(tools);
      pre.dataset.codeTools = '';
      // Prompts are not copied; where a block shows prompts, neither is the output between them.
      const clone = code.cloneNode(true);
      const prompts = clone.querySelectorAll('.tk-prompt');
      prompts.forEach(node => node.replaceWith('\u0001'));
      if (prompts.length) clone.querySelectorAll('.tk-out').forEach(node =>
        node.replaceWith(node.textContent.split('\n').map(() => '\u0002').join('\n')));
      const lines = clone.textContent.replace(/\n$/, '').split('\n');
      if (lines.length > 1) copy.setAttribute('aria-keyshortcuts', 'ArrowUp ArrowDown Escape');
      const clean = value => (value.startsWith('\u0001') ? value.slice(1).trimStart() : value).replace(/[\u0001\u0002]/g, '');
      const whole = lines.filter(value => !/^[\u0002\s]*\u0002[\u0002\s]*$/.test(value)).map(clean).join('\n');
      const language = syntax.textContent.toLowerCase();
      const posix = ['sh', 'shell', 'bash', 'zsh', 'console'].includes(language);
      const escape = posix ? '\\' : ['powershell', 'pwsh', 'ps1'].includes(language) ? '`' : ['cmd', 'bat'].includes(language) ? '^' : '';
      const joins = lines.map(line => {
        let end = line.length;
        while (end && line[end - 1] === escape) end--;
        return (line.length - end) % 2 === 1;
      });
      // The shell highlighter distinguishes here-document operators from literal "<<".
      if (posix) {
        const prefix = document.createRange();
        prefix.selectNodeContents(code);
        for (const token of code.querySelectorAll('.tk-op')) {
          if (!/^\d*<<(?!<)/.test(token.textContent)) continue;
          prefix.setEndBefore(token);
          const before = prefix.toString();
          const first = before.split('\n').length - 1;
          const tail = code.textContent.slice(before.length);
          const doc = /^\d*<<(-?)[ \t]*(?:'([^'\n]+)'|"([^"\n]+)"|\\?([^\s;&|<>()]+))/.exec(tail);
          if (!doc) continue;
          const delimiter = doc[2] ?? doc[3] ?? doc[4];
          const last = lines.findIndex((line, i) => i > first && (doc[1] ? line.replace(/^\t+/, '') : line) === delimiter);
          if (last > first) joins.fill(true, first, last);
        }
      }
      const selection = line => {
        if (line < 0 || line >= lines.length) return null;
        let first = line, last = line;
        while (first && joins[first - 1]) first--;
        while (last + 1 < lines.length && joins[last]) last++;
        return {line, first, last};
      };
      let marked = null;
      let timer = 0;
      let revision = 0;
      const paint = () => {
        if (!marked) {
          pre.style.removeProperty('--mark-top');
          pre.style.removeProperty('--mark-size');
          return;
        }
        const all = bands(pre, code), top = all[marked.first]?.[0], bottom = all[marked.last]?.[1];
        if (top != null && bottom != null) {
          pre.style.setProperty('--mark-top', `${top}px`);
          pre.style.setProperty('--mark-size', `${bottom - top}px`);
        }
      };
      const label = () => !marked ? 'Copy' : marked.first === marked.last ? 'Copy line' : 'Copy command';
      const settle = () => {
        delete state.dataset.error;
        if (marked) pre.dataset.codeMark = 'linked';
        else delete pre.dataset.codeMark;
        paint();
        copy.textContent = label();
        state.textContent = !marked ? '' : marked.first === marked.last ? `Line ${marked.first + 1}` : `Lines ${marked.first + 1} to ${marked.last + 1}`;
      };
      const mark = line => {
        clearTimeout(timer);
        revision++;
        marked = line == null ? null : selection(line);
        active = marked ? control : null;
        settle();
      };
      const clear = () => {
        if (location.hash.startsWith(`#${pre.id}-L`)) history.replaceState(null, '', location.pathname + location.search);
        mark(null);
      };
      const select = line => {
        mark(line);
        history.replaceState(null, '', `#${pre.id}-L${line + 1}`);
      };
      copy.addEventListener('click', async () => {
        clearTimeout(timer);
        const request = ++revision;
        const copied = await write(marked ? lines.slice(marked.first, marked.last + 1).map(clean).join('\n') : whole);
        if (request !== revision) return;
        if (!copied) {
          state.dataset.error = '';
          state.textContent = 'Copy failed: select the text instead';
          return;
        }
        delete state.dataset.error;
        pre.dataset.codeMark = 'copied';
        copy.textContent = 'Copied';
        state.textContent = 'Copied';
        timer = setTimeout(settle, 2200);
      });
      pre.addEventListener('click', event => {
        if (tools.contains(event.target) || !getSelection().isCollapsed) return;
        const all = bands(pre, code);
        if (all.length < 2) return;
        const y = event.clientY - pre.getBoundingClientRect().top - pre.clientTop;
        const line = all.findIndex(band => band && y >= band[0] && y < band[1]);
        if (line < 0) return;
        copy.focus({preventScroll:true});
        if (marked?.line === line) clear();
        else select(line);
      });
      const control = {pre, mark, clear, refresh: () => { if (marked) paint(); }};
      controls.set(pre.id, control);
      pre.addEventListener('keydown', event => {
        if (event.key === 'Escape' && marked) clear();
        else if (lines.length > 1 && ['ArrowDown', 'ArrowUp'].includes(event.key)) {
          event.preventDefault();
          if (active && active !== control) active.clear();
          select(event.key === 'ArrowDown' ? Math.min(lines.length - 1, (marked?.last ?? -1) + 1) : Math.max(0, (marked?.first ?? lines.length) - 1));
        }
      });
    });
    const follow = () => {
      const link = /^#(.+)-L(\d+)$/.exec(location.hash);
      const control = link && controls.get(link[1]);
      if (active && active !== control) active.clear();
      if (!control) return;
      for (let parent = control.pre.parentElement; parent; parent = parent.parentElement) {
        if (parent.tagName === 'DETAILS') parent.open = true;
      }
      control.mark(Number(link[2]) - 1);
      control.pre.scrollIntoView({ block: 'center' });
    };
    addEventListener('hashchange', follow);
    follow();
    let width = innerWidth;
    addEventListener('resize', () => {
      if (innerWidth === width) return;
      width = innerWidth;
      requestAnimationFrame(() => controls.forEach(control => control.refresh()));
    });
  }
  let printDisclosures = null;
  if (documentation) {
    addEventListener('beforeprint', () => {
      // Browsers may announce one print twice; a second record would save the opened state.
      if (printDisclosures) return;
      printDisclosures = [...document.querySelectorAll('main details')].filter(element => !element.closest('[data-rge-exploration], [data-rgd], [data-regen-showcase]')).map(element => [element, element.open]);
      printDisclosures.forEach(([element]) => { element.open = true; });
    });
    addEventListener('afterprint', () => {
      printDisclosures?.forEach(([element, open]) => { element.open = open; });
      printDisclosures = null;
    });
  }
})();
