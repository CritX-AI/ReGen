// SPDX-License-Identifier: Apache-2.0
// The guide build supplies [route, title, [[element, text], ...]] per page.
// Fetch nothing until a search or a link to a match needs the index.
(() => {
  const form = document.querySelector('[data-guide-search]');
  if (!form) return;
  const input = form.querySelector('input'), panel = form.querySelector('#search-results');
  const status = panel.querySelector('[role=status]'), list = panel.querySelector('ol');
  const previous = panel.querySelector('[data-prev]'), next = panel.querySelector('[data-next]');
  const article = document.querySelector('main > article');
  const compact = text => text.replace(/\s+/gu, ' ').trim();
  const pattern = text => new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'iu');
  const pageSize = 8;
  let loading, timer, results = [], start = 0, selected;
  // Only an open live preview hands its current search to the next build.
  const live = window !== window.top && location.pathname.startsWith('/g/');
  const liveKey = `regen.guide.search:${form.dataset.page}`;
  function remember(value) {
    if (!live) return;
    try {
      if (value) sessionStorage.setItem(liveKey, value);
      else sessionStorage.removeItem(liveKey);
    } catch { /* Storage is optional for preview handover. */ }
  }

  function index() {
    return loading ??= new Promise((resolve, reject) => {
      const script = document.createElement('script');
      script.src = form.dataset.searchIndex;
      script.onerror = reject;
      script.onload = () => {
        const pages = window.RegenGuideIndex;
        if (!Array.isArray(pages)) { reject(); return; }
        for (const [, , rows] of pages) for (const row of rows) row[1] = compact(row[1]);
        resolve(pages);
      };
      document.head.append(script);
    });
  }

  // Each passage occurs once. Prefer the whole phrase, then all its words in
  // the same passage. Terms are literal, including CLI punctuation and paths.
  function matcher(q) {
    const phrase = pattern(q), words = [...new Set(q.split(' '))].map(pattern);
    return text => {
      const at = text.search(phrase);
      if (at >= 0) return {at, length:q.length, phrase:true};
      if (words.length < 2 || !words.every(word => word.test(text))) return null;
      const first = words[0].exec(text);
      return {at:first.index, length:first[0].length, phrase:false};
    };
  }

  function close() {
    clearTimeout(timer);
    timer = undefined;
    panel.hidden = true;
    remember('');
  }
  function show(message) {
    panel.hidden = false;
    status.textContent = message;
    previous.hidden = next.hidden = results.length <= pageSize;
    previous.disabled = !start;
    next.disabled = start + pageSize >= results.length;
    list.replaceChildren();
    list.scrollTop = 0;
  }
  function error() {
    results = [];
    show('Search index unavailable. Reopen the complete guide.');
  }
  function display() {
    const end = Math.min(start + pageSize, results.length);
    show(end ? `${start + 1}–${end} of ${results.length} passages` : 'No matches. Try fewer words or check the spelling.');
    for (const {title, section, href, text, at, length, tag} of results.slice(start, end)) {
      const li = document.createElement('li'), a = document.createElement('a');
      a.href = href;
      const path = document.createElement('strong');
      path.textContent = section && title !== section ? `${title} / ${section}` : title;
      const snippet = document.createElement(tag === 'pre' ? 'code' : 'span'), mark = document.createElement('mark');
      const left = Math.max(0, at - 46), right = at + length + 76;
      mark.textContent = text.slice(at, at + length);
      snippet.append((left ? '…' : '') + text.slice(left, at), mark,
        text.slice(at + length, right) + (right < text.length ? '…' : ''));
      a.append(path, snippet);
      li.append(a);
      list.append(li);
    }
  }
  async function search() {
    clearTimeout(timer);
    timer = undefined;
    const q = compact(input.value);
    remember(q);
    start = 0;
    results = [];
    if (!q) { close(); return; }
    const query = new URLSearchParams({find:q}).toString();
    // Live preview routes accept fragments of at most 512 bytes.
    if (query.length > 490) { show('Shorten the search to link directly to a match.'); return; }
    show('Searching…');
    let pages;
    try { pages = await index(); }
    catch { if (!panel.hidden) error(); return; }
    if (panel.hidden || q !== compact(input.value)) return;
    const match = matcher(q), ranks = [[], [], [], []];
    for (const [route, title, rows] of pages) {
      let section = '';
      rows.forEach(([tag, text], row) => {
        const heading = /^h[1-6]$/.test(tag);
        if (heading) section = tag === 'h1' ? '' : text;
        // A navigation title can describe a page whose h1 is just its name.
        if (tag === 'h1' && match(title) && !match(text)) text = title;
        const hit = match(text);
        if (!hit) return;
        const rank = (hit.phrase ? 0 : 2) + (heading ? 0 : 1);
        ranks[rank].push({title, tag, section:heading ? '' : section, text, ...hit,
          href:`${form.dataset.root}${route}#${query}&at=${row}`});
      });
    }
    results = ranks.flat();
    display();
  }

  // Resolve a normalized passage back to real text nodes, including across
  // inline markup. Never wrap or replace source-bound nodes to highlight them.
  function locate(element, text, hit) {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    let raw = '';
    const nodes = [];
    for (let node; (node = walker.nextNode());) {
      if (node.nodeType === Node.ELEMENT_NODE) {
        if (node.localName === 'br') raw += ' ';
        continue;
      }
      if (node.parentElement.closest('script,style,.code-tools')) continue;
      nodes.push([node, raw.length]);
      raw += node.data;
    }
    const normalized = compact(raw), where = normalized.indexOf(text);
    if (where < 0) return null;
    const from = where + hit.at, to = from + hit.length;
    // Skip indentation, then count a run of whitespace as one character.
    let i = raw.length - raw.trimStart().length, begin;
    for (let offset = 0; offset < to; offset++) {
      if (offset === from) begin = i;
      if (/\s/u.test(raw[i++])) while (i < raw.length && /\s/u.test(raw[i])) i++;
    }
    const [a, x] = nodes.findLast(([, base]) => base <= begin);
    const [b, y] = nodes.findLast(([, base]) => base < i);
    const range = new Range();
    range.setStart(a, begin - x);
    range.setEnd(b, i - y);
    return range;
  }
  function clearMark() {
    CSS.highlights?.delete('guide-match');
    const selection = getSelection();
    if (selected && selection?.rangeCount && selection.getRangeAt(0) === selected) selection.removeAllRanges();
    selected = null;
  }
  async function reveal() {
    clearMark();
    const hash = location.hash;
    if (!hash.startsWith('#find=') || hash.length > 512) return;
    const params = new URLSearchParams(hash.slice(1)), q = compact(params.get('find'));
    if (!q || q.length > input.maxLength) return;
    let pages;
    try { pages = await index(); } catch { error(); return; }
    await document.fonts.ready;
    if (location.hash !== hash) return;
    const page = pages.find(([route]) => route === form.dataset.page);
    if (!page) { error(); return; }
    const rows = page[2], match = matcher(q);
    let at = Number(params.get('at'));
    const matches = ([tag, text]) => match(text) || (tag === 'h1' && match(page[1]));
    if (!rows[at] || !matches(rows[at])) at = rows.findIndex(matches);
    if (at >= 0) {
      const [tag, text] = rows[at], hit = match(text) || {at:0, length:text.length};
      let repeat = 0;
      for (let i = 0; i < at; i++) if (rows[i][0] === tag && rows[i][1] === text) repeat++;
      const candidates = tag === 'body' ? [article] : article.querySelectorAll(tag);
      for (const element of candidates) {
        if (element.matches('.rgd-description,.rgd-map-bar')) continue;
        if (!compact(element.textContent).includes(text) && !element.querySelector('br')) continue;
        let range = locate(element, text, hit);
        if (!range || repeat-- > 0) continue;
        document.querySelector('main').focus({preventScroll:true});
        const detail = {target:element};
        if (element.closest('.rgd-book')) {
          element.dispatchEvent(new CustomEvent('regen:reveal-passage', {bubbles:true, detail}));
          if (detail.target !== element) range = locate(detail.target, text, hit);
        }
        for (let owner = detail.target; owner && owner !== article; owner = owner.parentElement) {
          if (owner.localName === 'details' && !owner.querySelector(':scope > summary')?.contains(detail.target)) {
            owner.open = true;
          }
        }
        if (!range?.getClientRects().length) continue;
        if (CSS.highlights) CSS.highlights.set('guide-match', new Highlight(range));
        else {
          const selection = getSelection();
          selection.removeAllRanges();
          selection.addRange(range);
          selected = range;
        }
        input.value = q;
        range.startContainer.parentElement.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'});
        const rect = range.getBoundingClientRect();
        window.scrollBy({top:rect.top + rect.height / 2 - innerHeight / 2, behavior:'instant'});
        return;
      }
    }
    // The target may have moved or been deleted in a subsequent guide build.
    input.value = q;
    search();
  }

  function move(delta) {
    start += delta * pageSize;
    display();
    list.querySelector('a')?.focus();
  }
  previous.onclick = () => move(-1);
  next.onclick = () => move(1);
  form.querySelector('[data-close]').onclick = () => { input.focus(); close(); };
  form.onsubmit = async event => {
    event.preventDefault();
    if (panel.hidden || timer || !results.length) await search();
    if (!panel.hidden) list.querySelector('a')?.click();
  };
  list.addEventListener('click', event => {
    const link = event.target.closest('a');
    if (!link || event.defaultPrevented) return;
    close();
    input.blur();
    if (link.href === location.href) reveal();
  });
  input.addEventListener('input', () => {
    close();
    if (input.value.trim()) timer = setTimeout(() => { timer = undefined; search(); }, 90);
  });
  input.addEventListener('click', () => { if (panel.hidden && input.value) search(); });
  document.addEventListener('pointerdown', e => { if (!form.contains(e.target)) close(); });
  document.addEventListener('focusin', e => { if (!form.contains(e.target)) close(); });
  document.addEventListener('keydown', event => {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === '/' && !event.target.closest('input,textarea,select,[contenteditable=true]')) {
      event.preventDefault();
      input.focus(); input.select();
      if (input.value) search();
    } else if (event.key === 'Escape' && (form.contains(event.target) || !panel.hidden)) {
      event.preventDefault(); input.value = ''; close(); input.focus();
    } else if (!panel.hidden && form.contains(event.target) && ['ArrowDown','ArrowUp'].includes(event.key)) {
      event.preventDefault();
      const links = [...list.querySelectorAll('a')];
      const current = links.indexOf(event.target), forward = event.key === 'ArrowDown';
      const link = current === -1 ? (forward ? links[0] : links.at(-1)) : links[current + (forward ? 1 : -1)];
      if (link) link.focus();
      else if (forward ? !next.disabled : !previous.disabled) move(forward ? 1 : -1);
      else input.focus();
    }
  });
  form.hidden = false;
  addEventListener('hashchange', reveal);
  addEventListener('load', () => {
    if (live) {
      try { input.value = sessionStorage.getItem(liveKey) || ''; } catch { /* Private session. */ }
      if (input.value) { search(); return; }
    }
    reveal();
  }, {once:true});
})();
