// SPDX-License-Identifier: Apache-2.0
// Optional presentation only. Reading, native disclosures and source links work without it.
(() => {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const forced = matchMedia('(forced-colors: active)');
  const print = matchMedia('print');
  const documentation = document.documentElement.hasAttribute('data-documentation-reading');
  const defaults = { theme: document.documentElement.dataset.theme, spacing: 'standard', focus: false, motion: true };
  const key = 'critx.documentation.reading.v1';
  const loadReading = fallback => {
    if (documentation) {
      try {
        const value = JSON.parse(sessionStorage.getItem(key));
        if (value && ['system', 'dark', 'light'].includes(value.theme)
            && ['standard', 'relaxed'].includes(value.spacing)
            && typeof value.focus === 'boolean') {
          return { theme: value.theme === 'system' ? defaults.theme : value.theme,
            spacing: value.spacing, focus: value.focus, motion: value.motion !== false };
        }
      } catch { if (fallback) return fallback; }
    }
    return { ...defaults };
  };
  let reading = loadReading();
  const motionChoice = document.querySelector('.motion-choice input[name="motion"]');
  const refresh = [];
  const updateAll = () => refresh.forEach(update => update());
  const applyReading = () => {
    if (!documentation) return;
    const root = document.documentElement;
    if (root.dataset.theme !== reading.theme) root.dataset.theme = reading.theme;
    if (root.dataset.readingSpacing !== reading.spacing) root.dataset.readingSpacing = reading.spacing;
    if (root.dataset.readingFocus !== String(reading.focus)) root.dataset.readingFocus = String(reading.focus);
    if (motionChoice) motionChoice.checked = reading.motion;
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
        focus: form.elements.focus?.checked ?? reading.focus, motion: motionChoice?.checked ?? reading.motion };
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
  // Header sheets and the assurance menu close on Escape or a press outside.
  // The guide navigation is a sheet on narrow screens only; on wide ones it is simply present.
  const sheets = [...document.querySelectorAll('[data-header-sheet], .doc-assurance-menu')];
  const isSheet = element => element !== guideNavigation || narrow.matches;
  if (sheets.length) {
    if (sheets.includes(guideNavigation)) narrow.addEventListener('change', () => { guideNavigation.open = !narrow.matches; });
    for (const element of sheets) {
      element.addEventListener('toggle', () => {
        if (!element.open || !isSheet(element)) return;
        for (const other of sheets) if (other !== element && isSheet(other)) other.open = false;
      });
    }
    document.addEventListener('keydown', event => {
      if (event.key !== 'Escape') return;
      for (const element of sheets) {
        if (!element.open || !isSheet(element)) continue;
        const inside = element.contains(document.activeElement);
        element.open = false;
        if (inside) element.querySelector('summary')?.focus();
      }
    });
    document.addEventListener('pointerdown', event => {
      for (const element of sheets) {
        if (!element.open || !isSheet(element) || element.contains(event.target)) continue;
        if (element.matches('.doc-assurance-menu') || !event.target.closest?.('[data-guide-search]')) element.open = false;
      }
    });
  }
  // Move the original drawing so definitions stay unique and its text remains selectable.
  if (documentation && typeof HTMLDialogElement !== 'undefined') {
    for (const figure of document.querySelectorAll('figure.guide-svg-embed')) {
      const drawing = figure.querySelector(':scope > svg');
      if (!(drawing?.viewBox.baseVal.width > 780)) continue;
      const expand = document.createElement('button');
      expand.type = 'button';
      expand.className = 'btn btn-secondary guide-expand';
      expand.dataset.regenIgnore = '';
      expand.setAttribute('aria-haspopup', 'dialog');
      expand.textContent = 'Expand';
      figure.append(expand);
      expand.addEventListener('click', () => {
        const dialog = document.createElement('dialog');
        dialog.className = 'guide-lightbox';
        dialog.dataset.regenIgnore = '';
        dialog.setAttribute('aria-label', drawing.getAttribute('aria-label') || 'Expanded figure');
        const close = document.createElement('button');
        close.type = 'button';
        close.className = 'btn btn-secondary';
        close.textContent = 'Close';
        close.addEventListener('click', () => dialog.close());
        dialog.addEventListener('click', event => {
          if (event.target !== dialog) return;
          const box = dialog.getBoundingClientRect();
          if (event.clientX < box.left || event.clientX > box.right ||
              event.clientY < box.top || event.clientY > box.bottom) dialog.close();
        });
        dialog.addEventListener('close', () => {
          figure.prepend(drawing);
          dialog.remove();
          expand.focus({ preventScroll: true });
        });
        dialog.append(close, drawing);
        document.body.append(dialog);
        dialog.showModal();
      });
    }
  }
  // Where the navigation scrolls on its own, the current page starts in view.
  const currentGuide = guideNavigation?.querySelector('a[aria-current="page"]');
  if (currentGuide && guideNavigation.open && guideNavigation.scrollHeight > guideNavigation.clientHeight + 1) {
    const frame = guideNavigation.getBoundingClientRect();
    const row = currentGuide.getBoundingClientRect();
    if (row.bottom > frame.bottom || row.top < frame.top) guideNavigation.scrollTop += row.top - frame.top - frame.height / 3;
  }
  // Paint on a private sheet, not on the inspected nodes. Even a reverted
  // attribute or a temporary child would invalidate an exact source selection.
  const sheet = 'adoptedStyleSheets' in document ? new CSSStyleSheet() : null;
  if (sheet) document.adoptedStyleSheets.push(sheet);
  const rule = selector => sheet.cssRules[sheet.insertRule(`${selector} {}`)].style;
  if (sheet && motionChoice) rule('.motion-choice').setProperty('--motion-control', 'inline-flex');
  let away = false;
  const active = () => reading.motion && !reduced.matches && !forced.matches && !print.matches && !document.hidden && !away;
  const watch = (element, update) => {
    let visible = false;
    const refreshElement = () => update(visible && active());
    refresh.push(refreshElement);
    const observer = new IntersectionObserver(entries => {
      visible = entries[entries.length - 1].isIntersecting;
      refreshElement();
    });
    observer.observe(element);
    refreshElement();
  };
  const mark = document.querySelector('[data-regen-motion] picture > img[data-motion-src][data-still-src]');
  if (mark && sheet && typeof IntersectionObserver === 'function') {
    const art = value => {
      if (!value) return null;
      if (/^data:image\/svg\+xml;base64,[A-Za-z0-9+/]+={0,2}$/.test(value)) return `url("${value}")`;
      try {
        const url = new URL(value, document.baseURI);
        if (url.pathname.endsWith('.svg') && (location.protocol === 'file:'
            ? url.protocol === 'file:' : url.origin === location.origin)) {
          return `url("${url.href.replace(/["\\]/g, '\\$&')}")`;
        }
      } catch {}
      return null;
    };
    const still = art(mark.dataset.stillSrc), motion = art(mark.dataset.motionSrc);
    const stillLight = art(mark.dataset.stillLightSrc), motionLight = art(mark.dataset.motionLightSrc);
    const compact = art(mark.dataset.compactSrc), compactLight = art(mark.dataset.compactLightSrc);
    const plate = rule('[data-regen-motion]');
    // The standalone starters have no documentation stylesheet.
    if (!documentation) {
      const picture = rule('.product-mark picture');
      picture.backgroundImage = 'var(--mark-art, none)';
      picture.backgroundOrigin = 'content-box';
      picture.backgroundSize = 'contain';
      picture.backgroundPosition = 'center';
      picture.backgroundRepeat = 'no-repeat';
      rule('.product-mark img').opacity = 'var(--mark-still, 1)';
    }
    let previous;
    if (still && motion) watch(mark, visible => {
      const small = compact && mark.clientWidth < 96;
      const playing = visible && !small;
      const light = reading.theme === 'light';
      const next = small ? (light && compactLight ? compactLight : compact)
        : light && stillLight && motionLight ? (playing ? motionLight : stillLight) : (playing ? motion : still);
      if (previous === next) return;
      previous = next;
      plate.setProperty('--mark-art', next === still ? 'none' : next);
      plate.setProperty('--mark-still', next === still ? '1' : '0');
      plate.setProperty('--ambient', playing ? 'running' : 'paused');
    });
  }
  for (const preference of [reduced, forced, print]) preference.addEventListener('change', updateAll);
  document.addEventListener('visibilitychange', updateAll);
  addEventListener('pagehide', () => { away = true; updateAll(); });
  const restoreReading = () => {
    reading = loadReading(reading);
    applyReading();
  };
  addEventListener('pageshow', event => {
    away = false;
    if (event.persisted && documentation) restoreReading();
    else updateAll();
  });
  // A new live frame may already be loading when the visible one saves.
  if (documentation) addEventListener('storage', event => {
    if (event.key === key && event.storageArea === sessionStorage) restoreReading();
  });
  addEventListener('resize', updateAll);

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
        // Mark the list item so the link itself stays an exact source target.
        const item = link.parentElement;
        if (target === first) {
          if (!item.hasAttribute('aria-current')) item.setAttribute('aria-current', 'location');
        } else item.removeAttribute('aria-current');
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
  // At most one geometry read per frame, even when the pointer crosses child elements.
  const fine = matchMedia('(hover: hover) and (pointer: fine)');
  const follow = (element, place, clear) => {
    let point, frame;
    const draw = () => {
      frame = null;
      place(point);
    };
    const reset = () => {
      if (frame) cancelAnimationFrame(frame);
      frame = null;
      clear();
    };
    element.addEventListener('pointermove', event => {
      if (event.pointerType !== 'mouse' || !fine.matches || !active()) return;
      point = event;
      if (!frame) frame = requestAnimationFrame(draw);
    }, { passive: true });
    element.addEventListener('pointerleave', reset);
    fine.addEventListener('change', reset);
    refresh.push(() => { if (!active()) reset(); });
  };
  if (documentation && sheet) {
    const actions = '.btn, .resource-links .resource-link, .explore-entry, .code-tools > button';
    const light = rule(`:is(${actions}):hover:not(:focus-visible)`);
    follow(document, event => {
      const target = event.target.closest?.(actions);
      if (!target) return;
      const box = target.getBoundingClientRect();
      if (!box.width || !box.height) return;
      light.setProperty('--light-x', `${Math.round((event.clientX - box.left) / box.width * 100)}%`);
      light.setProperty('--light-y', `${Math.round((event.clientY - box.top) / box.height * 100)}%`);
    }, () => { light.cssText = ''; });
  }
  // Repeat only on a visible single line. The machine face
  // comes from generated content; the reading text stays the only text node.
  const leadTitle = documentation && document.querySelector('[data-lead-title]');
  const glyphs = leadTitle && leadTitle.querySelector('.lead-machine > [data-machine]');
  if (glyphs && sheet && typeof IntersectionObserver === 'function') {
    const title = rule('[data-lead-title]');
    const text = document.createRange();
    text.selectNodeContents(leadTitle.firstElementChild);
    let ready = false, visible = false, fitted = false, passing = false, timer;
    const mask = 'linear-gradient(to right, black var(--seam-at), transparent 0)';
    const reveal = () => {
      title.setProperty('--reading-mask', mask);
      title.setProperty('--machine-display', 'block');
      title.setProperty('--seam-display', 'block');
    };
    const rest = () => {
      passing = false;
      title.removeProperty('--reading-mask');
      title.removeProperty('--machine-display');
      title.removeProperty('--seam-pass');
      title.removeProperty('--seam-display');
    };
    const sweep = () => {
      timer = undefined;
      if (!visible || !fitted || !active()) return;
      passing = true;
      reveal();
      title.setProperty('--seam-pass', 'lead-seam-pass');
    };
    const stop = () => {
      clearTimeout(timer);
      timer = undefined;
      fitted = passing = false;
      title.cssText = '';
    };
    const fit = () => {
      if (!ready || !visible) return;
      // Measure the text's line boxes, not the containing grid item's single rectangle.
      const lines = new Set([...text.getClientRects()].map(box => Math.round(box.top))).size;
      const width = text.getBoundingClientRect().width;
      fitted = false;
      if (lines === 1 && width) {
        title.setProperty('--machine-display', 'block');
        title.setProperty('--machine-size', '100px');
        const advance = () => parseFloat(getComputedStyle(glyphs).width);
        const reference = advance();
        if (reference) {
          title.setProperty('--machine-size', `${100 * width / reference}px`);
          // A hinted face can round its advances at the fitted size.
          title.setProperty('--machine-scale', String(width / advance()));
          if (!passing) title.removeProperty('--machine-display');
          fitted = true;
        }
      }
      if (!fitted) stop();
      else if (!passing && timer === undefined) sweep();
    };
    watch(leadTitle, playing => {
      if (visible === playing) return;
      visible = playing;
      if (visible) fit();
      else stop();
    });
    leadTitle.addEventListener('animationend', event => {
      if (event.animationName !== 'lead-seam-pass' || !passing) return;
      rest();
      // 2.8 seconds of travel, 0.5 seconds of lead-in, 3.7 seconds at rest.
      timer = setTimeout(sweep, 3700);
    });
    addEventListener('resize', fit);
    document.fonts?.addEventListener('loadingdone', fit);
    (document.fonts?.ready ?? Promise.resolve()).then(() => { ready = true; fit(); });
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
      tools.setAttribute('data-regen-ignore', '');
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
