// SPDX-License-Identifier: Apache-2.0
// Term help (regen-terms.js). At build time a glossary's terms became inert marks,
// <span class="regen-term" data-term="ID">, and explicit references became links,
// <a class="regen-term-ref" data-term="ID">. This component reads the glossary data
// (window.RegenTermsData, or a <script type="application/json" id="regen-terms-data">
// block) and the page's data-regen-terms-glossary and data-regen-terms-exclude
// attributes, and offers three modes: off (the default: nothing is marked), hints (a
// quiet dotted underline; hover, focus or a press explains the term) and links (each
// use of a selected term links its glossary entry, with the same explanation). The
// reader filters by experience, familiar domains, single terms and first use. Settings
// live in the guide's Reading options and in localStorage where available; ?terms=MODE
// selects a mode for one view. window.RegenTerms.annotate(element) marks text rendered
// in the browser with the matcher of regen_render::terms. No network, no eval, no
// inline handlers; text is inserted as text, never as HTML.
(function (global) {
  'use strict';
  // ---- The matcher: the rules of regen_render::terms, on UTF-16 offsets. ----
  const WORD = /[\p{Alphabetic}\p{N}_̀-ͯ᪰-᫿᷀-᷿⃐-⃿︠-︯‌‍]/u;
  const isWord = character => WORD.test(character);
  const isSpace = character => {
    const c = character.codePointAt(0);
    return (c >= 9 && c <= 13) || c === 32 || c === 0x85 || c === 0xA0 || c === 0x1680 || (c >= 0x2000 && c <= 0x200A)
      || c === 0x2028 || c === 0x2029 || c === 0x202F || c === 0x205F || c === 0x3000;
  };
  const LISTS = [['plural', 'plural'], ['abbreviations', 'abbreviation'], ['abbreviation_plurals', 'abbreviation_plural'], ['aliases', 'alias']];
  const EXACT = new Set(['abbreviation', 'abbreviation_plural']);
  const ID = /^[a-z0-9][a-z0-9-]{0,63}$/;
  function forms(entry) {
    const all = [['term', entry.term]];
    for (const [list, kind] of LISTS) for (const value of (entry.forms && entry.forms[list]) || []) all.push([kind, value]);
    return all;
  }
  // One trie of case-insensitive keys (each character's lowercase mapping); an exact claim keeps its characters.
  function compile(data) {
    const nodes = [{ edges: new Map(), claims: [] }];
    const insert = (form, claim) => {
      let node = 0;
      for (const character of form) {
        for (const folded of character.toLowerCase()) {
          let next = nodes[node].edges.get(folded);
          if (next === undefined) { next = nodes.length; nodes.push({ edges: new Map(), claims: [] }); nodes[node].edges.set(folded, next); }
          node = next;
        }
      }
      nodes[node].claims.push(claim);
    };
    (data.protected || []).forEach((phrase, index) => insert(phrase, { protected: index, kind: 'term', exact: null }));
    data.entries.forEach((entry, index) => {
      if (entry.match !== 'auto') return;
      for (const [kind, value] of forms(entry)) insert(value, { entry: index, kind, exact: EXACT.has(kind) || entry.case === 'sensitive' ? [...value] : null });
    });
    return { data, nodes, index: new Map(data.entries.map((entry, position) => [entry.id, position])) };
  }
  function applicableOn(compiled, excluded) {
    return compiled.data.entries.map(entry => entry.match === 'auto' && !excluded.has(entry.id));
  }
  function codePoints(text) {
    const points = [];
    for (let at = 0; at < text.length;) { const character = String.fromCodePoint(text.codePointAt(at)); points.push([at, character]); at += character.length; }
    return points;
  }
  function written(points, start, end, exact) {
    let expected = 0;
    for (let index = start; index < end;) {
      if (isSpace(points[index][1])) {
        if (exact[expected++] !== ' ') return false;
        while (index < end && isSpace(points[index][1])) index += 1;
        continue;
      }
      if (exact[expected++] !== points[index][1]) return false;
      index += 1;
    }
    return expected === exact.length;
  }
  function longest(compiled, applicable, points, start) {
    const nodes = compiled.nodes;
    let node = 0, index = start, best = null;
    while (index < points.length) {
      const character = points[index][1];
      if (isSpace(character)) {
        const next = nodes[node].edges.get(' ');
        if (next === undefined) return best;
        node = next;
        while (index < points.length && isSpace(points[index][1])) index += 1;
        continue;
      }
      for (const folded of character.toLowerCase()) {
        const next = nodes[node].edges.get(folded);
        if (next === undefined) return best;
        node = next;
      }
      index += 1;
      const claims = nodes[node].claims;
      const boundary = index === points.length || !isWord(points[index][1]) || !isWord(points[index - 1][1]);
      if (!claims.length || !boundary) continue;
      const accepted = claims.filter(claim => claim.protected !== undefined
        || (applicable[claim.entry] && (!claim.exact || written(points, start, index, claim.exact))));
      if (accepted.length) best = [index, accepted];
    }
    return best;
  }
  // Whether a protected phrase lies inside the span start..end (code point indices), found as the scan finds one.
  function protectedFrom(compiled, points, start, end) {
    const nodes = compiled.nodes;
    let node = 0, index = start;
    while (index < end) {
      const character = points[index][1];
      if (isSpace(character)) {
        const next = nodes[node].edges.get(' ');
        if (next === undefined) return false;
        node = next;
        while (index < end && isSpace(points[index][1])) index += 1;
        continue;
      }
      for (const folded of character.toLowerCase()) {
        const next = nodes[node].edges.get(folded);
        if (next === undefined) return false;
        node = next;
      }
      index += 1;
      const boundary = index === points.length || !isWord(points[index][1]) || !isWord(points[index - 1][1]);
      if (boundary && nodes[node].claims.some(claim => claim.protected !== undefined)) return true;
    }
    return false;
  }
  function shelters(compiled, points, start, end) {
    for (let at = start; at < end; at += 1) {
      const character = points[at][1];
      if (isSpace(character) || (at > 0 && isWord(points[at - 1][1]) && isWord(character))) continue;
      if (protectedFrom(compiled, points, at, end)) return true;
    }
    return false;
  }
  // Leftmost, then longest; a protected phrase, a form holding one or a form two applicable entries claim stays unmarked.
  function scan(compiled, text, applicable, own) {
    const points = codePoints(text);
    const offset = index => (index < points.length ? points[index][0] : text.length);
    const found = [];
    for (let index = 0; index < points.length;) {
      const character = points[index][1];
      if (isSpace(character) || (index > 0 && isWord(points[index - 1][1]) && isWord(character))) { index += 1; continue; }
      const best = longest(compiled, applicable, points, index);
      if (!best) { index += 1; continue; }
      const [end, claims] = best;
      const start = offset(index), stop = offset(end);
      // A protected phrase is never marked, nor a longer form that holds one.
      if (claims.some(claim => claim.protected !== undefined) || shelters(compiled, points, index, end)) found.push({ kind: 'protected', start, end: stop });
      else {
        const entries = [];
        for (const claim of claims) if (!entries.some(([known]) => known === claim.entry)) entries.push([claim.entry, claim.kind]);
        entries.sort((first, second) => first[0] - second[0]);
        const id = entry => compiled.data.entries[entry].id;
        if (own !== undefined && own !== null && entries.some(([entry]) => entry === own)) found.push({ kind: 'own', start, end: stop, id: id(own) });
        else if (entries.length === 1) found.push({ kind: 'term', start, end: stop, id: id(entries[0][0]), form: entries[0][1] });
        else found.push({ kind: 'ambiguous', start, end: stop, ids: entries.map(([entry]) => id(entry)) });
      }
      index = end;
    }
    return found;
  }
  // [[id|display]] starts where [[ is directly followed by an entry id and |; then it must close with ]]
  // and its display text hold a non-space character and no [ ] or |. Any other [[ or ]] is text.
  // referenceAt: null where none starts, false where one starts malformed. references: null when malformed.
  function referenceAt(text, at) {
    if (!text.startsWith('[[', at)) return null;
    let end = at + 2;
    while (end < text.length && /[a-z0-9-]/.test(text[end])) end += 1;
    const id = text.slice(at + 2, end);
    if (!ID.test(id) || text[end] !== '|') return null;
    const close = text.indexOf(']]', end + 1);
    if (close < 0) return false;
    const display = text.slice(end + 1, close);
    if (![...display].some(character => !isSpace(character)) || /[[\]|]/.test(display)) return false;
    return { id, display, length: close + 2 - at };
  }
  function references(text) {
    const pieces = [];
    let cursor = 0, search = 0;
    for (let start = text.indexOf('[[', search); start >= 0; start = text.indexOf('[[', search)) {
      const found = referenceAt(text, start);
      if (found === false) return null;
      if (found === null) { search = start + 1; continue; }
      if (start > cursor) pieces.push({ text: text.slice(cursor, start) });
      pieces.push({ id: found.id, display: found.display });
      cursor = start + found.length;
      search = cursor;
    }
    if (cursor < text.length || !pieces.length) pieces.push({ text: text.slice(cursor) });
    return pieces;
  }
  const escapeText = text => text.replace(/[&<>]/g, character => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[character]);
  const escapeAttribute = text => text.replace(/[&<>"']/g, character => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]);
  // The HTML regen_render::terms::Page::annotate writes for one run of prose; throws where it refuses.
  function annotateHtml(compiled, text, applicable, glossary, own) {
    const pieces = references(text);
    if (!pieces) throw new Error('malformed explicit reference');
    let html = '', changed = false;
    for (const piece of pieces) {
      if (piece.id !== undefined) {
        if (!compiled.index.has(piece.id)) throw new Error(`unknown entry ${piece.id}`);
        changed = true;
        html += `<a class="regen-term-ref" data-term="${piece.id}" href="${escapeAttribute(`${glossary}#${piece.id}`)}">${escapeText(piece.display)}</a>`;
        continue;
      }
      let at = 0;
      for (const found of scan(compiled, piece.text, applicable, own)) {
        if (found.kind !== 'term') continue;
        changed = true;
        html += `${escapeText(piece.text.slice(at, found.start))}<span class="regen-term" data-term="${found.id}">${escapeText(piece.text.slice(found.start, found.end))}</span>`;
        at = found.end;
      }
      html += escapeText(piece.text.slice(at));
    }
    return changed ? html : null;
  }
  const core = { compile, applicableOn, scan, references, annotateHtml, isWord, isSpace };
  const api = { version: 1, core, annotate: () => 0, refresh: () => {}, mode: () => 'off', setMode: () => {} };
  global.RegenTerms = api;
  if (typeof document === 'undefined') return;

  // ---- The page. ----
  function readData() {
    let data = global.RegenTermsData;
    if (!data) {
      const block = document.getElementById('regen-terms-data');
      if (block) { try { data = JSON.parse(block.textContent); } catch { data = null; } }
    }
    return data && data.format === 'regen.glossary-data/1' && Array.isArray(data.entries) ? data : null;
  }
  function start() {
    const data = readData();
    if (!data) return;
    const compiled = compile(data);
    const entries = new Map(data.entries.map(entry => [entry.id, entry]));
    const host = document.querySelector('[data-regen-terms-glossary]');
    const glossary = host ? host.getAttribute('data-regen-terms-glossary') : null;
    const excluded = new Set(((host && host.getAttribute('data-regen-terms-exclude')) || '').split(/\s+/).filter(Boolean));
    const applicable = applicableOn(compiled, excluded);
    const root = document.documentElement;
    const href = id => `${glossary}#${id}`;
    const MODES = ['off', 'hints', 'links'];
    const LEVELS = { new: ['basic', 'intermediate', 'specialist'], some: ['intermediate', 'specialist'], expert: ['specialist'] };
    const KEY = 'regen.terms.v1';
    const defaults = () => ({ mode: 'off', experience: 'new', familiar: [], first: false, terms: {} });
    const domainIds = new Set((data.domains || []).map(domain => domain.id));
    function load() {
      const settings = defaults();
      try {
        const stored = JSON.parse(localStorage.getItem(KEY));
        if (stored && typeof stored === 'object') {
          if (MODES.includes(stored.mode)) settings.mode = stored.mode;
          if (Object.hasOwn(LEVELS, stored.experience)) settings.experience = stored.experience;
          if (Array.isArray(stored.familiar)) settings.familiar = stored.familiar.filter(id => domainIds.has(id));
          if (typeof stored.first === 'boolean') settings.first = stored.first;
          if (stored.terms && typeof stored.terms === 'object') {
            for (const [id, choice] of Object.entries(stored.terms)) if (entries.has(id) && (choice === 'always' || choice === 'never')) settings.terms[id] = choice;
          }
        }
      } catch { /* No storage: the defaults. */ }
      return settings;
    }
    function save() {
      try { localStorage.setItem(KEY, JSON.stringify(settings)); return true; } catch { return false; }
    }
    let settings = load();
    // ?terms=off|hints|links selects a mode for this view; the stored setting stays.
    let override = null;
    try { const asked = new URLSearchParams(location.search).get('terms'); if (MODES.includes(asked)) override = asked; } catch { /* none */ }
    const mode = () => {
      const selected = override || settings.mode;
      return selected === 'links' && glossary === null ? 'hints' : selected;
    };
    function selected(entry) {
      const choice = settings.terms[entry.id];
      if (choice === 'always') return true;
      if (choice === 'never') return false;
      if (!LEVELS[settings.experience].includes(entry.level)) return false;
      return !(entry.domains.length && entry.domains.every(domain => settings.familiar.includes(domain)));
    }
    const display = entry => (entry.qualifier ? `${entry.term} (${entry.qualifier})` : entry.term);
    // A definition read as regen_render::terms::inlines reads it: a code span or a reference,
    // whichever starts first, is taken whole; a reference shows its display text, code as code.
    const codeText = text => { const parts = text.split('`'); return parts.length % 2 ? parts.map((part, index) => (index % 2 ? make('code', { text: part }) : part)).filter(part => part !== '') : [text]; };
    function definitionNodes(text) {
      const nodes = [];
      let start = 0, at = 0;
      while (at < text.length) {
        if (text[at] === '`') {
          const end = text.indexOf('`', at + 1);
          if (end < 0) break;
          if (at > start) nodes.push(text.slice(start, at));
          nodes.push(make('code', { text: text.slice(at + 1, end) }));
          at = end + 1; start = at;
        } else if (referenceAt(text, at)) {
          const found = referenceAt(text, at);
          if (at > start) nodes.push(text.slice(start, at));
          nodes.push(...codeText(found.display));
          at += found.length; start = at;
        } else if (referenceAt(text, at) === false) break;
        else at += 1;
      }
      if (start < text.length) nodes.push(text.slice(start));
      return nodes;
    }

    // Marks: the build's spans and those annotate() adds; each scope counts first uses on its own.
    function decorate(mark, state, focusable, entry) {
      const link = mark.querySelector(':scope > a.regen-term-link');
      if (state === 'links') {
        if (!link) {
          const anchor = document.createElement('a');
          anchor.className = 'regen-term-link';
          anchor.href = href(entry.id);
          anchor.append(...mark.childNodes);
          mark.append(anchor);
        }
      } else if (link) mark.replaceChildren(...link.childNodes);
      if (state === 'off') mark.removeAttribute('data-regen-mark'); else mark.setAttribute('data-regen-mark', state);
      if (state === 'hints' && focusable) { mark.tabIndex = 0; mark.setAttribute('role', 'button'); }
      else { mark.removeAttribute('tabindex'); mark.removeAttribute('role'); }
    }
    function apply() {
      const current = mode();
      root.setAttribute('data-regen-terms', current);
      const seen = new Map();
      for (const element of document.querySelectorAll('.regen-term[data-term], .regen-term-ref[data-term]')) {
        const scope = element.closest('[data-regen-terms-scope]') || document;
        if (!seen.has(scope)) seen.set(scope, new Set());
        const used = seen.get(scope);
        const entry = entries.get(element.getAttribute('data-term'));
        if (element.classList.contains('regen-term-ref')) { if (entry && current !== 'off') used.add(entry.id); continue; }
        let marked = current !== 'off' && !!entry && selected(entry);
        if (marked && settings.first && used.has(entry.id)) marked = false;
        const focusable = marked && !used.has(entry.id);
        if (marked) used.add(entry.id);
        decorate(element, marked ? current : 'off', focusable, entry);
      }
      if (current === 'off') hide();
      choices();
      controls();
    }

    // ---- The explanation: one overlay positioned at the term, in the top layer where supported. ----
    let tip = null, owner = null, pinned = false, hideTimer = 0, showTimer = 0, pointer = 'mouse', point = null, frame = 0;
    function overlay() {
      if (tip) return tip;
      tip = document.createElement('div');
      tip.id = 'regen-terms-tip';
      tip.className = 'regen-terms-tip';
      tip.setAttribute('role', 'tooltip');
      tip.hidden = true;
      if (typeof tip.showPopover === 'function') tip.popover = 'manual';
      tip.addEventListener('pointerenter', () => clearTimeout(hideTimer));
      tip.addEventListener('pointerleave', event => { if (!pinned && !(owner && owner.contains(event.relatedTarget))) later(); });
      document.body.append(tip);
      return tip;
    }
    function fill(element, entry, target, pin) {
      const text = target.textContent.replace(/\s+/g, ' ').trim();
      const abbreviation = [...((entry.forms && entry.forms.abbreviations) || []), ...((entry.forms && entry.forms.abbreviation_plurals) || [])].includes(text);
      const heading = document.createElement('p');
      heading.className = 'regen-terms-tip-term';
      const name = document.createElement('dfn');
      if (abbreviation) { name.textContent = text; heading.append(name, `: ${display(entry)}`); }
      else { name.textContent = display(entry); heading.append(name); }
      const parts = [heading];
      const concept = entry.instance_of ? entries.get(entry.instance_of) : null;
      if (concept) {
        const line = document.createElement('p');
        line.className = 'regen-terms-tip-concept';
        const plural = concept.forms && concept.forms.plural && concept.forms.plural[0];
        line.textContent = plural ? `One of the ${plural}` : `An instance of ${display(concept)}`;
        parts.push(line);
      }
      const definition = document.createElement('p');
      definition.className = 'regen-terms-tip-definition';
      definition.append(...definitionNodes(entry.definition));
      parts.push(definition);
      if (glossary !== null) {
        // The link serves the pointer; on a pinned hint mark a second press on the term follows it,
        // which is the keyboard's way to the entry, so the overlay says so there.
        const open = document.createElement('a');
        open.className = 'regen-terms-tip-open';
        open.href = href(entry.id);
        open.tabIndex = -1;
        open.textContent = 'Open in glossary';
        const line = make('p', { class: 'regen-terms-tip-follow' }, open);
        if (pin && target.matches('.regen-term[data-regen-mark="hints"]')) line.append(make('span', { class: 'regen-terms-tip-again', text: ', or press the term again' }));
        parts.push(line);
      }
      element.replaceChildren(...parts);
    }
    function place() {
      frame = 0;
      if (!tip || tip.hidden || !owner) return;
      const rects = [...owner.getClientRects()];
      if (!rects.length) { hide(); return; }
      const rect = (point && rects.find(box => point.x >= box.left - 1 && point.x <= box.right + 1 && point.y >= box.top - 1 && point.y <= box.bottom + 1)) || rects[0];
      if (rect.bottom < 0 || rect.top > innerHeight) { if (!pinned) hide(); return; }
      const margin = 12, gap = 6, width = tip.offsetWidth, height = tip.offsetHeight;
      const left = Math.max(margin, Math.min(rect.left, innerWidth - width - margin));
      let top = rect.bottom + gap;
      if (top + height > innerHeight - margin && rect.top - gap - height >= margin) top = rect.top - gap - height;
      tip.style.left = `${Math.round(left)}px`;
      tip.style.top = `${Math.round(top)}px`;
    }
    // The element a screen reader focuses: a mark's own link in links mode, else the mark or reference.
    let described = null;
    function show(target, pin) {
      const entry = entries.get(target.getAttribute('data-term'));
      if (!entry || mode() === 'off') return;
      clearTimeout(hideTimer); clearTimeout(showTimer);
      const element = overlay();
      if (described) described.removeAttribute('aria-describedby');
      owner = target;
      pinned = !!pin;
      fill(element, entry, target, pinned);
      element.toggleAttribute('data-pinned', pinned);
      described = target.querySelector(':scope > a.regen-term-link') || target;
      described.setAttribute('aria-describedby', element.id);
      element.hidden = false;
      if (element.popover && !element.matches(':popover-open')) element.showPopover();
      place();
    }
    function hide() {
      clearTimeout(hideTimer); clearTimeout(showTimer);
      if (described) described.removeAttribute('aria-describedby');
      described = null;
      owner = null;
      pinned = false;
      if (!tip || tip.hidden) return;
      if (tip.popover && tip.matches(':popover-open')) tip.hidePopover();
      tip.hidden = true;
    }
    const later = () => { clearTimeout(hideTimer); hideTimer = setTimeout(() => { if (!pinned) hide(); }, 180); };
    // The element that explains: a marked use, its link, or an explicit reference.
    const explained = node => {
      if (!(node instanceof Element) || mode() === 'off') return null;
      const target = node.closest('.regen-term[data-regen-mark], .regen-term-ref[data-term]');
      return target && entries.has(target.getAttribute('data-term')) ? target : null;
    };
    document.addEventListener('pointerdown', event => {
      pointer = event.pointerType || 'mouse';
      if (pinned && tip && !tip.contains(event.target) && !(owner && owner.contains(event.target))) hide();
    }, true);
    document.addEventListener('pointerover', event => {
      if (event.pointerType !== 'mouse') return;
      const target = explained(event.target);
      if (!target) return;
      point = { x: event.clientX, y: event.clientY };
      clearTimeout(hideTimer);
      if (owner === target) return;
      clearTimeout(showTimer);
      showTimer = setTimeout(() => show(target, false), 120);
    });
    document.addEventListener('pointerout', event => {
      if (event.pointerType !== 'mouse') return;
      const target = explained(event.target);
      if (!target || target.contains(event.relatedTarget) || (tip && tip.contains(event.relatedTarget))) return;
      clearTimeout(showTimer);
      if (owner === target && !pinned) later();
    });
    document.addEventListener('focusin', event => {
      const target = explained(event.target);
      if (target) { point = null; show(target, false); }
    });
    // Blur dismisses, unless focus moves into the explanation itself.
    document.addEventListener('focusout', event => {
      if (owner && owner.contains(event.target) && !(tip && tip.contains(event.relatedTarget))) hide();
    });
    // A hint mark is pressed once to explain it, and again, while explained, to open its entry:
    // by Enter or Space, a click or a tap alike. Without a glossary page the second press closes.
    function press(target) {
      if (!(owner === target && pinned)) { show(target, true); return; }
      if (glossary === null) { hide(); return; }
      location.assign(href(target.getAttribute('data-term')));
    }
    document.addEventListener('keydown', event => {
      if (event.key === 'Escape' && tip && !tip.hidden) { hide(); return; }
      const target = explained(event.target);
      if (target && target.matches('.regen-term[role="button"]') && (event.key === 'Enter' || event.key === ' ')) {
        event.preventDefault();
        press(target);
      }
    });
    document.addEventListener('click', event => {
      const target = explained(event.target);
      if (!target) return;
      // A first press by touch or pen explains; the next follows the link.
      if (pointer !== 'mouse' && !(owner === target && pinned)) { event.preventDefault(); show(target, true); return; }
      if (target.matches('.regen-term[data-regen-mark="hints"]')) {
        event.preventDefault();
        press(target);
      }
    });
    const follow = () => { if (tip && !tip.hidden && !frame) frame = requestAnimationFrame(place); };
    addEventListener('scroll', follow, { passive: true, capture: true });
    addEventListener('resize', follow, { passive: true });
    addEventListener('hashchange', hide);

    // ---- Settings: in the Reading options, where the page has them. ----
    const panel = document.querySelector('[data-regen-terms-settings]');
    const form = panel && panel.closest('form');
    const make = (tag, properties, ...children) => {
      const element = document.createElement(tag);
      for (const [name, value] of Object.entries(properties || {})) {
        if (name === 'class') element.className = value; else if (name === 'text') element.textContent = value; else element.setAttribute(name, value);
      }
      element.append(...children);
      return element;
    };
    const select = (name, label, options, icon) => make('label', icon ? { class: 'field', 'data-icon': icon } : { class: 'field' }, label,
      make('span', { class: 'cx-native-select' }, make('select', { class: 'select', name }, ...options.map(([value, text]) => make('option', { value, text })))));
    let status = null;
    if (panel) {
      const domains = (data.domains || []).length ? make('fieldset', { class: 'regen-terms-domains' }, make('legend', { text: 'Topics you know, not marked' }),
        ...data.domains.map(domain => make('label', { class: 'choice' }, make('input', { class: 'input', type: 'checkbox', name: 'regen-terms-familiar', value: domain.id }), ` ${domain.label}`))) : null;
      const onGlossary = glossary === '';
      const caption = make('p', { class: 'caption' });
      if (glossary !== null && !onGlossary) caption.append('Choose single terms in the ', make('a', { href: glossary, text: 'glossary' }), '. ');
      else if (onGlossary) caption.append('Choose single terms beside each entry. ');
      caption.append('Term help stays on this device where storage is available.');
      const filters = make('div', { class: 'regen-terms-filters', 'data-regen-terms-filters': '' },
        select('regen-terms-experience', 'Your experience', [['new', 'New to the subject: mark every term'], ['some', 'Some background: skip basic terms'], ['expert', 'Expert: specialist terms only']]),
        ...(domains ? [domains] : []),
        make('label', { class: 'choice' }, make('input', { class: 'input', type: 'checkbox', name: 'regen-terms-first' }), ' Mark only the first use on a page'),
        caption);
      status = make('p', { class: 'caption', role: 'status', 'aria-live': 'polite' });
      panel.replaceChildren(
        select('regen-terms-mode', 'Term help', [['off', 'Off'], ['hints', 'Hints: explain on hover or focus'], ['links', 'Links: every term opens the glossary']], 'book'),
        filters, status);
      if (glossary === null) panel.querySelector('option[value="links"]').disabled = true;
      panel.hidden = false;
      panel.addEventListener('change', event => {
        // The term settings are the component's own; the reading options never see them.
        event.stopPropagation();
        const field = event.target;
        if (field.name === 'regen-terms-mode') { settings.mode = field.value; override = null; }
        else if (field.name === 'regen-terms-experience') settings.experience = field.value;
        else if (field.name === 'regen-terms-first') settings.first = field.checked;
        else if (field.name === 'regen-terms-familiar') settings.familiar = [...panel.querySelectorAll('input[name="regen-terms-familiar"]:checked')].map(input => input.value);
        const stored = save();
        apply();
        status.textContent = `${mode() === 'off' ? 'Term help is off' : `Term help: ${mode()}`}. ${stored ? 'Kept on this device.' : 'Applied to this page; device storage is unavailable.'}`;
      });
      if (form) form.addEventListener('reset', () => {
        settings = defaults();
        override = null;
        try { localStorage.removeItem(KEY); } catch { /* none */ }
        apply();
      });
    }
    function controls() {
      if (!panel) return;
      const current = override || settings.mode;
      panel.querySelector('select[name="regen-terms-mode"]').value = current === 'links' && glossary === null ? 'hints' : current;
      panel.querySelector('select[name="regen-terms-experience"]').value = settings.experience;
      panel.querySelector('input[name="regen-terms-first"]').checked = settings.first;
      for (const input of panel.querySelectorAll('input[name="regen-terms-familiar"]')) input.checked = settings.familiar.includes(input.value);
      panel.querySelector('[data-regen-terms-filters]').hidden = mode() === 'off';
    }
    // On the glossary page each entry offers its own choice while term help is on.
    function choices() {
      const visible = mode() !== 'off';
      for (const item of document.querySelectorAll('[data-regen-term-entry]')) {
        const id = item.getAttribute('data-regen-term-entry');
        const entry = entries.get(id);
        const term = item.querySelector(':scope > dt');
        if (!entry || !term) continue;
        let choice = term.querySelector(':scope > select.regen-terms-choice');
        if (!choice) {
          if (!visible) continue;
          choice = make('select', { class: 'regen-terms-choice', 'aria-label': `Marking of ${display(entry)}` },
            make('option', { value: '', text: 'Mark as selected' }), make('option', { value: 'always', text: 'Always mark' }), make('option', { value: 'never', text: 'Never mark' }));
          choice.addEventListener('change', () => {
            if (choice.value) settings.terms[id] = choice.value; else delete settings.terms[id];
            save();
            apply();
          });
          term.append(choice);
        }
        choice.hidden = !visible;
        choice.value = settings.terms[id] || '';
      }
    }

    // ---- Text rendered in the browser. ----
    const SKIP = 'a, code, pre, kbd, samp, script, style, textarea, select, option, button, h1, h2, h3, h4, h5, h6, svg, .regen-term, .regen-term-ref, [data-regen-terms-skip]';
    function fragmentFor(text) {
      let pieces = references(text) || [{ text }];
      if (pieces.some(piece => piece.id !== undefined && !entries.has(piece.id))) pieces = [{ text }];
      const fragment = document.createDocumentFragment();
      let count = 0;
      for (const piece of pieces) {
        if (piece.id !== undefined) {
          const anchor = make('a', { class: 'regen-term-ref', 'data-term': piece.id, text: piece.display });
          if (glossary !== null) anchor.href = href(piece.id);
          fragment.append(anchor);
          count += 1;
          continue;
        }
        let at = 0;
        for (const found of scan(compiled, piece.text, applicable)) {
          if (found.kind !== 'term') continue;
          fragment.append(piece.text.slice(at, found.start), make('span', { class: 'regen-term', 'data-term': found.id, text: piece.text.slice(found.start, found.end) }));
          at = found.end;
          count += 1;
        }
        fragment.append(piece.text.slice(at));
      }
      return count ? [fragment, count] : null;
    }
    function annotate(element) {
      if (!(element instanceof Element)) return 0;
      if (!element.closest('[data-regen-terms-scope]')) element.setAttribute('data-regen-terms-scope', '');
      const texts = [];
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const parent = node.parentElement;
        if (parent && !(parent.closest(SKIP) && element.contains(parent.closest(SKIP))) && node.data.trim()) texts.push(node);
      }
      let count = 0;
      for (const node of texts) {
        const result = fragmentFor(node.data);
        if (!result) continue;
        node.replaceWith(result[0]);
        count += result[1];
      }
      apply();
      return count;
    }
    api.annotate = annotate;
    api.refresh = apply;
    api.mode = mode;
    api.setMode = (value, options) => {
      if (!MODES.includes(value)) return;
      if (options && options.store) { settings.mode = value; override = null; save(); } else override = value;
      apply();
    };
    apply();
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();
})(typeof globalThis !== 'undefined' ? globalThis : this);
