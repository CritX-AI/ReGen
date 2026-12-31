// SPDX-License-Identifier: Apache-2.0
// Loopback-only inspector. The page never supplies a bridge or a source path.
(async () => {
  "use strict";
  const resolve = globalThis.RegenResolve;
  const api = globalThis.browser || globalThis.chrome;
  function localFrame() {
    try {
      let view = document.defaultView;
      const origin = view.location.origin;
      while (view.parent !== view) {
        view = view.parent;
        if (view.location.origin !== origin) return false;
      }
      return true;
    } catch { return false; }
  }
  if (!localFrame()) return;
  if (location.pathname === "/__regen/pair" && document.defaultView === document.defaultView.parent &&
      /^http:\/\/127\.0\.0\.1:[0-9]+$/.test(location.origin) && /^#[0-9a-f]{64}$/.test(location.hash)) {
    const nonce = location.hash.slice(1);
    if (document.readyState === "loading") {
      await new Promise(done => document.addEventListener("DOMContentLoaded", done, {once:true}));
    }
    if (location.hash !== `#${nonce}` || location.search) return;
    const reply = api.runtime.sendMessage({op:"redeem", nonce}).catch(() => null);
    globalThis.history.replaceState(null, "", location.pathname);
    const origin = await reply;
    if (typeof origin === "string" && /^http:\/\/127\.0\.0\.1:[0-9]+$/.test(origin)) {
      location.replace(origin + "/");
    } else {
      const status = document.getElementById("status");
      if (status) status.textContent = "Pairing failed. Links expire after 90 seconds and work once. Choose ReGen: Open Paired Preview in VSCodium to try again.";
    }
    return;
  }
  let pending;
  const history = resolve.observe(document, MutationObserver, () => {
    if (!pending) return;
    try {
      const current = selection(pending.element, pending.message.mode);
      if (current && current.attachment === pending.message.attachment &&
          JSON.stringify(current.path) === JSON.stringify(pending.message.path)) return;
    } catch { /* An over-depth or detached target no longer has a path. */ }
    cancel();
  });
  const url = document.URL.split("#", 1)[0];
  const sameDocument = () => document.URL.split("#", 1)[0] === url;
  const positions = new WeakMap();
  let loaded, session;
  const preview = document.defaultView.location.origin.startsWith("http://127.0.0.1:");
  const pairing = preview ? api.runtime.sendMessage({op: "observe"}).then(id => session = id, () => false) : null;
  // Capture the parser's DOM before deferred guide scripts change presentation.
  // The background may still be waking up when a small page finishes parsing.
  if (document.readyState === "loading") {
    document.addEventListener("readystatechange", () => {
      if (preview && session !== null && document.readyState === "interactive") {
        loaded = resolve.domHash(document, positions).catch(() => null);
      }
    }, {once: true});
    await new Promise(done => document.addEventListener("DOMContentLoaded", done, {once: true}));
  }
  const id = await pairing;
  if (id === false || !localFrame()) { history.disconnect(); return; }

  async function observePage() {
    const dom_sha256 = await loaded;
    if (!dom_sha256 || !sameDocument()) return null;
    const response = await fetch(url, {cache: "no-store", redirect: "error", credentials: "omit",
      mode: "same-origin", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(10000)});
    if (response.status !== 200 || !/^text\/html(?:;|$)/i.test(response.headers.get("Content-Type"))) return null;
    const bytes = await resolve.bounded(response, 32*1024*1024);
    const html = new TextDecoder("utf-8", {fatal: true}).decode(bytes);
    const original = new DOMParser().parseFromString(html, "text/html");
    if (await resolve.domHash(original) !== dom_sha256) return null;
    return {original, observation: {id, pathname: new URL(url).pathname, sha256: await resolve.hash(bytes),
      bytes: bytes.length, dom_sha256}};
  }

  let binding, markerChanged = false;
  const attached = new WeakMap(), owners = new WeakMap();
  if (id) {
    if (document.contentType !== "text/html") { history.disconnect(); return; }
    binding = await observePage().catch(() => null);
  } else {
    try { binding = await resolve.load(document); }
    catch {
      // Browser exceptions can contain the document URL, including its query.
      console.warn("ReGen: source labels unavailable. Check the local report, rebuild with --evidence complete and reload.");
    }
    if (!binding) { history.disconnect(); return; }
    markerChanged = history.tainted(binding.marker);
    for (const path of JSON.parse(binding.page.paths())) {
      let live = document, original = binding.original;
      for (const index of path) { live = live?.childNodes[index]; original = original?.childNodes[index]; }
      if (live?.nodeType !== 1 || original?.nodeType !== 1) continue;
      if (live.isEqualNode(original) && !history.tainted(live)) attached.set(live, {original, path: JSON.stringify(path)});
      if (resolve.sameHeader(live, original)) owners.set(live, original);
    }
  }
  let settings = resolve.DEFAULTS, disposed = false, sequence = 0, timer, warned = false;
  const refresh = () => api.storage.sync.get(["content", "template"]).then(value => {
    settings = resolve.settingsFrom(value);
  }, () => {
    if (!warned) console.warn("ReGen: shortcuts could not be loaded. Current keys remain active; check extension storage and reload.");
    warned = true;
  });
  await refresh();
  // Recheck after the last asynchronous setup step, before installing any UI.
  if (id && await api.runtime.sendMessage({op: "observe"}).catch(() => null) !== id) {
    history.disconnect();
    return;
  }
  const host = document.createElement("div");
  host.setAttribute("data-regen-inspector", "");
  const shadow = host.attachShadow({mode: "closed"});
  const ui = globalThis.RegenWysiwyg;
  const overlay = document.createElement("div");
  const bar = document.createElement("div");
  overlay.className = "box";
  bar.className = "bar";
  overlay.hidden = bar.hidden = true;
  shadow.append(overlay, bar);
  history.isolate(host);
  document.documentElement.append(host);
  api.storage.onChanged.addListener(refresh);

  function unchanged(element, original) {
    if (element !== document.documentElement) return element.isEqualNode(original);
    // The inspector itself is the sole extra child, outside the authored tree.
    const children = element.childNodes;
    return resolve.sameHeader(element, original) && children.length === original.childNodes.length + 1 &&
      element.lastChild === host && Array.prototype.every.call(original.childNodes, (node, i) => children[i].isEqualNode(node));
  }

  function localTarget(element, mode) {
    const marker = binding.marker;
    if (!marker.isConnected || marker.data !== binding.markerValue || history.tainted(marker) ||
        JSON.stringify(resolve.path(marker)) !== binding.markerPath) markerChanged = true;
    const snapshot = attached.get(element);
    const exact = snapshot && !history.tainted(element) && snapshot.path === JSON.stringify(resolve.path(element)) && unchanged(element, snapshot.original);
    const owner = !exact && history.owner(element);
    const original = owner && owners.get(owner);
    const copy = original && history.continuation(owner, original, element);
    const attachment = exact ? "exact" : copy ? (owner === element ? "owner" : "copy") : "changed";
    return resolve.target(binding.page, copy ? owner : element, mode, attachment, markerChanged);
  }

  function selection(element, mode) {
    if (!binding || !localFrame() || !sameDocument() || !element.isConnected) return null;
    const owner = history.owner(element) || element;
    const path = resolve.path(owner);
    let original = binding.original, live = document;
    for (const index of path) {
      original = original.childNodes[index];
      live = live.childNodes[index];
      if (!original || positions.get(live) !== index) return null;
    }
    if (live !== owner) return null;
    let attachment = "exact";
    if (element !== owner || history.tainted(owner) || !unchanged(owner, original)) {
      if (!history.continuation(owner, original, element)) return null;
      attachment = owner === element ? "owner" : "copy";
    }
    return {op: "select", ...binding.observation, path, tag: owner.localName, mode, attachment};
  }

  host.style.cssText = "all:initial!important;position:fixed!important;inset:0 auto auto 0!important;z-index:2147483647!important";
  const lightTokens = `--base:#f5f7fa; --ink:#181c23; --field:#eef2fa; --edge:#7888a6;
      --action:#4069b8; --hover:#365693; --on-action:#f5f7fa; --alert:#a9513a; --edit:#1b6e53;`;
  const darkTokens = `--base:#181c23; --ink:#f5f7fa; --field:#1e2430; --edge:#677796;
      --action:#7ca5f4; --hover:#9abaf6; --on-action:#080b0f; --alert:#e78f78; --edit:#63c7a3;`;
  const cssText = `
    :host {color-scheme:light dark}
    .bar,.box {
      ${lightTokens}
      position:fixed; box-sizing:border-box; color:var(--ink);
      font:14px/1.35 "IBM Plex Sans",system-ui,sans-serif; font-variant-numeric:tabular-nums;
    }
    [hidden] {display:none!important}
    .box {pointer-events:none; outline:2px solid var(--action); outline-offset:1px}
    .box.editing {outline-color:var(--edit)}
    .bar {width:max-content; max-width:calc(100vw - 16px); border:1px solid var(--edge);
      border-radius:5px; background:var(--base); padding:5px; overflow-wrap:anywhere}
    .row,.group,.trail,button {display:flex; align-items:center; gap:4px}
    .row,.group,.trail {flex-wrap:wrap}
    .row {gap:6px 12px; justify-content:space-between}
    .group {margin-inline-start:auto}
    .row+.row {border-top:1px solid var(--edge); padding-top:5px; margin-top:5px}
    .trail,.file,.trail button {font:13px/1.4 ui-monospace,"IBM Plex Mono",monospace; font-variant-numeric:tabular-nums}
    .file,.trail span,.status {padding:2px 5px}
    .file {font-weight:600; max-width:min(38ch,80vw); overflow:hidden; white-space:nowrap; text-overflow:ellipsis; direction:rtl; text-align:left}
    .trail {gap:2px}
    .trail span,.badge {font-weight:600; color:var(--edit)}
    button,input {box-sizing:border-box; padding:4px 8px; min-height:30px; background:var(--field);
      border:1px solid var(--edge); border-radius:3px; font:inherit; color:inherit; caret-color:var(--action)}
    button {justify-content:center; cursor:pointer; font-weight:500; text-underline-offset:.15em}
    .trail button {background:transparent; border-color:transparent; padding-inline:4px}
    button.primary {background:var(--action); border-color:var(--action); color:var(--on-action)}
    .editing button.primary {background:var(--edit); border-color:var(--edit)}
    button:hover:not(:disabled) {background:var(--hover); border-color:var(--hover); color:var(--on-action)}
    button:active:not(:disabled) {text-decoration:underline}
    button:disabled {cursor:wait; color:GrayText; border-style:dashed}
    input {flex:1; min-width:8ch; width:24ch; max-width:100%}
    :focus-visible {outline:2px solid var(--action); outline-offset:1px}
    ::selection {background:var(--action);color:var(--on-action)}
    .status {max-width:65ch; margin-top:3px}
    .status:empty {display:none}
    .error {color:var(--alert)}
    .format {justify-content:flex-start}
    .format button {min-width:32px}
    @media(prefers-color-scheme:dark) {
      .bar,.box {${darkTokens}}
    }
    :where(.bar,.box)[data-theme="light"] {${lightTokens}}
    :where(.bar,.box)[data-theme="dark"] {${darkTokens}}
    @media(forced-colors:active) {
      .bar,.box {--action:Highlight; --edit:Highlight; --edge:CanvasText; --alert:CanvasText}
      .box,.box.editing,:focus-visible {outline-color:Highlight}
      .error {text-decoration:underline}
    }`;

  let adopted = false;
  try {
    if (typeof CSSStyleSheet === "function" && shadow.adoptedStyleSheets) {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(cssText);
      shadow.adoptedStyleSheets = [sheet];
      adopted = true;
    }
  } catch {
    // Firefox 128 ESR Xray wrappers can throw on either access.
  }
  if (!adopted) {
    const style = document.createElement("style");
    style.textContent = cssText;
    shadow.prepend(style);
  }

  const icons = {
    Close:"M3 3l8 8M3 11l8-8", Edit:"M2 12l.6-3L10 1.6l2.4 2.4L5 11.4zM8 3.6L10.4 6",
    Open:"M7 2h5v5M12 2L5 9M5 3H2v9h9V9", Save:"M1.5 7.5L5 11l7.5-8",
    Bold:"M4 2h4a2.5 2.5 0 010 5H4h4.5a2.5 2.5 0 010 5H4z",
    Italic:"M6 2h6M2 12h6M9 2L5 12", Code:"M4 3L1 7l3 4M10 3l3 4-3 4M8 2L6 12",
    Strikethrough:"M10.5 3C8 1 3.5 1.5 3.5 4c0 1.4 1.5 2 3.5 3s3.5 1.5 3.5 3c0 2.5-5 3-7.5 1M1 7h12",
    Link:"M6 4l1.5-1.5a3 3 0 014.2 4.2L10 8M4 6L2.3 7.5a3 3 0 004.2 4.2L8 10M5 9l4-4",
    next:"M5 3l4 4-4 4"
  };
  function icon(name) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    const path = document.createElementNS(svg.namespaceURI, "path");
    for (const [key,value] of Object.entries({width:14,height:14,fill:"none",stroke:"currentColor",
      "stroke-width":1.5,"stroke-linecap":"round","stroke-linejoin":"round","aria-hidden":true})) svg.setAttribute(key,value);
    path.setAttribute("d", icons[name]);
    svg.append(path);
    return svg;
  }
  function part(parent, className, text = "", tag = "div") {
    const item = document.createElement(tag);
    item.className = className;
    item.textContent = text;
    parent.append(item);
    return item;
  }
  function button(parent, text, action, glyph, compact = false) {
    const item = part(parent, "", compact ? "" : text, "button");
    item.type = "button";
    if (glyph) item.prepend(icon(glyph));
    if (compact) {
      item.title = text;
      item.setAttribute("aria-label", text);
    }
    item.addEventListener("mousedown", event => event.preventDefault());
    item.addEventListener("click", event => {
      if (event.isTrusted && !saving) action();
    });
    return item;
  }

  let selected, editing, saving = false, status, linkRow, savedRange;
  const resize = new ResizeObserver(position);
  const theme = new MutationObserver(position);
  function position() {
    if (!selected) return;
    const value = document.documentElement.getAttribute("data-theme");
    for (const item of [overlay, bar]) {
      if (value === "light" || value === "dark") item.dataset.theme = value;
      else delete item.dataset.theme;
    }
    const box = selected.element.getBoundingClientRect();
    Object.assign(overlay.style, {left:box.left+"px", top:box.top+"px", width:box.width+"px", height:box.height+"px"});
    const {width,height} = bar.getBoundingClientRect();
    bar.style.left = Math.max(8, Math.min(box.left, innerWidth-width-8))+"px";
    const preferred = box.top < height + 8 ? box.bottom + 4 : box.top - height - 4;
    bar.style.top = Math.max(8, Math.min(preferred, innerHeight - height - 8)) + "px";
  }
  function notice(text, error = false) {
    status.textContent = text;
    status.classList.toggle("error", error);
    position();
  }
  function render(note = "") {
    const {element, descriptor:d, mode} = selected;
    bar.replaceChildren();
    bar.classList.toggle("editing", !!editing);
    overlay.classList.toggle("editing", !!editing);
    bar.hidden = overlay.hidden = false;
    const top = part(bar, "row");
    const file = part(top, "file");
    file.title = d ? d.file + (d.line ? ":"+d.line : "") + (d.pointer ? "#"+d.pointer : "") : selected.label || "Checking source…";
    part(file, "", file.title, "bdi");
    const trail = part(top, "trail");
    trail.title = ui.elementHierarchy(element, document, true).map(step => step.label).join(" › ");
    for (const step of ui.elementHierarchy(element, document)) {
      if (trail.childNodes.length) trail.append(icon("next"));
      if (!editing && step.element && step.element !== element) button(trail, step.label, () => select(step.element));
      else part(trail, "", step.label, "span");
    }
    const actions = part(top, "group");
    if (editing) {
      if (editing.plain) part(actions, "badge", d.role === "markdown" ? "Code" : "Plain text");
      button(actions, "Approve & Save", save, "Save").className = "primary";
      button(actions, "Discard", close);
      if (!editing.plain) {
        const tools = part(bar, "row format");
        for (const [name, tag] of Object.entries({Bold:"strong", Italic:"em", Code:"code", Strikethrough:"del", Link:"a"})) {
          button(tools, name, () => format(tag), name, true);
        }
        linkRow = part(bar, "row");
        linkRow.hidden = true;
      }
    } else {
      if (selected.editable) button(actions, "Edit", begin, "Edit").className = "primary";
      if (id && mode === "content") button(actions, "Open in VSCodium", reveal, "Open");
      button(actions, "Close", close, "Close", true);
    }
    status = part(bar, "status", note);
    status.setAttribute("role", "status");
    position();
  }

  function cancel() {
    sequence++;
    if (pending) api.runtime.sendMessage({op:"cancel", id}).catch(() => {});
    pending = undefined;
  }
  function close() {
    if (saving) return;
    cancel();
    clearTimeout(timer);
    if (editing) finish(false);
    resize.disconnect();
    theme.disconnect();
    selected = null;
    bar.hidden = overlay.hidden = true;
  }
  async function send(op) {
    const {element, mode} = selected;
    const request = ++sequence;
    const message = selection(element, mode);
    if (!message) return null;
    pending = {element, message};
    const reply = await api.runtime.sendMessage({...message, op}).catch(() => null);
    if (disposed || request !== sequence) return null;
    pending = undefined;
    return reply;
  }
  async function reveal() {
    const current = selected;
    notice("Opening source in VSCodium…");
    const result = await send("select").catch(() => null);
    if (selected !== current || editing) return;
    notice(result === "opened" ? "Opened in VSCodium." : "Source unavailable. Check VSCodium or reload the preview.", result !== "opened");
    if (current.mode === "template") timer = setTimeout(close, 4500);
  }
  async function select(element, mode = "content", point = null, hover = false) {
    if (editing) return notice("Unsaved changes — Save or Discard first", true);
    close();
    if (mode === "content" && element.matches("pre code, pre code *")) element = element.closest("pre");
    const current = selected = {element, mode, hover};
    theme.observe(document.documentElement, {attributes:true, attributeFilter:["data-theme"]});
    resize.observe(element);
    resize.observe(bar);
    try {
      render();
      if (!id) {
        const found = localTarget(element, mode);
        current.label = found.reason || (found.count ? found.count+" contributors" :
          found.source + (found.pointer ? "#"+found.pointer : "") + ": bytes "+found.start+"–"+found.end);
        return render("Pair with VSCodium to edit and save");
      }
      if (mode === "template") {
        current.label = "Template";
        render();
        return reveal();
      }
      const d = await send("inspect");
      if (current !== selected) return;
      if (!d?.ok) throw Error();
      current.descriptor = d;
      current.editable = ui.canEditDescriptor(d, element);
      render(d.readOnlyReason || (current.editable ? "Double-click inside the box or choose Edit." :
        "Select a text block or open in VSCodium."));
      if (point && current.editable) begin(point);
    } catch {
      if (current !== selected) return;
      current.label = "Source unavailable";
      try { render("Check the pairing or reload the preview."); } catch { close(); }
    }
  }
  function caretAt(element, point) {
    if (point) {
      const position = document.caretPositionFromPoint?.(point.x, point.y);
      if (position && element.contains(position.offsetNode)) {
        const range = document.createRange();
        range.setStart(position.offsetNode, position.offset);
        range.collapse(true);
        return range;
      }
      const range = document.caretRangeFromPoint?.(point.x, point.y);
      if (range && element.contains(range.commonAncestorContainer)) return range;
    }
    const end = document.createRange();
    end.selectNodeContents(element.localName === "pre" ? element.querySelector("code") || element : element);
    end.collapse(false);
    return end;
  }

  function begin(point) {
    const {element, descriptor:d} = selected;
    if (editing || !selected.editable) return;
    let message;
    try { message = selection(element, "content"); } catch { /* detached */ }
    if (!message || !ui.canEditDescriptor(d, element)) return notice("Selection changed. Select it again.", true);
    cancel();
    const plain = d.role !== "markdown" || ["pre","code"].includes(element.localName);
    const original = document.createDocumentFragment();
    const copy = element.cloneNode(true);
    editing = {original, message, plain, attributes:Array.from(element.attributes, a => a.cloneNode()),
      descriptor:{...d}};
    history.pause(element);
    while (element.firstChild) original.append(element.firstChild);
    while (copy.firstChild) element.append(copy.firstChild);
    try {
      editing.bindings = ui.prepareEditBindings(element, d);
      editing.baseline = ui.serializeEditedElement(element, d, editing.bindings);
    } catch (error) {
      finish(false);
      return notice(error.message, true);
    }
    element.contentEditable = "true";
    element.style.setProperty("outline", "none", "important");
    element.focus({preventScroll:true});
    focusRange(caretAt(element, point));
    render();
  }

  function finish(saved) {
    const {element} = selected;
    const {original, attributes} = editing;
    const href = element.getAttribute("href");
    if (!saved) element.replaceChildren(original);
    for (const attr of Array.from(element.attributes)) element.removeAttributeNode(attr);
    for (const attr of attributes) element.setAttributeNodeNS(attr);
    if (saved && element.localName === "a") {
      if (href === null) element.removeAttribute("href");
      else element.setAttribute("href", href);
    }
    history.resume(saved);
    savedRange = editing = null;
  }

  function rangeInside() {
    const sel = getSelection();
    if (!sel.rangeCount) return null;
    const range = sel.getRangeAt(0);
    return selected.element.contains(range.commonAncestorContainer) ? range : null;
  }
  function focusRange(range) {
    selected.element.focus({preventScroll:true});
    const sel = getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
    savedRange = range.cloneRange();
  }
  function insert(text) {
    const range = rangeInside();
    if (!range || (text !== null && text.length > 131072)) return notice("Select a smaller range inside the edit.", true);
    const node = text === null ? document.createElement("br") : document.createTextNode(text);
    range.deleteContents();
    range.insertNode(node);
    range.setStartAfter(node);
    range.collapse(true);
    focusRange(range);
    position();
  }
  function format(tag) {
    if (editing.plain || saving) return;
    const range = rangeInside() || savedRange;
    const {element} = selected;
    if (!range || !element.contains(range.commonAncestorContainer)) return notice("Select text inside the box.", true);
    const container = range.commonAncestorContainer;
    const parent = container.nodeType === 1 ? container : container.parentElement;
    const existing = parent.closest(tag);
    const match = element.contains(existing) ? existing : null;
    function apply(url) {
      if (match) {
        if (url) match.setAttribute("href", url);
        else if (match === element) {
          if (tag !== "a") return notice("Edit the surrounding text to remove this formatting.", true);
          editing.descriptor.removeLink = true;
          element.removeAttribute("href");
        } else {
          const first = match.firstChild, last = match.lastChild;
          const contents = document.createDocumentFragment();
          while (match.firstChild) contents.append(match.firstChild);
          match.replaceWith(contents);
          if (first) { range.setStartBefore(first); range.setEndAfter(last); }
        }
      } else {
        const node = document.createElement(tag);
        if (url) node.setAttribute("href", url);
        if (range.collapsed && url) node.textContent = url;
        else node.append(range.extractContents());
        range.insertNode(node);
        range.selectNodeContents(node);
      }
      linkRow.hidden = true;
      focusRange(range);
      notice("");
    }
    if (tag !== "a") {
      if (!match && range.collapsed) return notice("Select text to format.");
      return apply();
    }
    linkRow.replaceChildren();
    linkRow.hidden = false;
    const input = part(linkRow, "", "", "input");
    input.placeholder = "https://…";
    input.setAttribute("aria-label", "Link address");
    input.maxLength = 8192;
    input.value = match?.getAttribute("href") || "";
    const commit = () => {
      const url = input.value.trim();
      if (!url || !ui.safeLink(url)) return notice("Enter a relative address or an HTTP, HTTPS, mail or phone link.", true);
      apply(url);
    };
    button(linkRow, "Apply", commit);
    button(linkRow, "Remove", () => apply()).disabled = !match;
    input.addEventListener("keydown", event => {
      if (event.isTrusted && event.key === "Enter" && !event.isComposing && !saving) commit();
    });
    input.focus();
    input.select();
    position();
  }

  const scrollKey = "regen.inspector.scroll";
  function rememberScroll(path) {
    try { sessionStorage.setItem(scrollKey, JSON.stringify({path, x:scrollX, y:scrollY})); } catch {}
  }
  if (window === window.top) {
    try {
      const value = sessionStorage.getItem(scrollKey);
      if (value && value.length < 8192) {
        const {path,x,y} = JSON.parse(value);
        if (path === location.pathname && Number.isFinite(x) && Number.isFinite(y)) {
          sessionStorage.removeItem(scrollKey);
          requestAnimationFrame(() => scrollTo(x,y));
        }
      }
    } catch { /* Storage can be disabled. */ }
  }
  async function refreshSnapshot({live, generation}) {
    if (window !== window.top || typeof generation !== "string" || !generation) return;
    const prefix = "/g/" + generation + "/";
    if (live && !location.pathname.startsWith(prefix)) return;
    const timeout = 12000;
    const until = performance.now() + timeout;
    const signal = AbortSignal.timeout(timeout);
    const expired = () => signal.aborted || performance.now() >= until;
    for (;;) {
      const remaining = until - performance.now();
      if (remaining <= 0) return;
      await new Promise(done => setTimeout(done, Math.min(350, remaining)));
      if (disposed || expired()) return;
      try {
        const response = await fetch(location.origin + "/__regen/status.json",
          {signal, credentials:"omit", cache:"no-store", redirect:"error", referrerPolicy:"no-referrer"});
        if (response.status !== 200) {
          try { await response.body?.cancel(); } catch { /* The stream may have closed. */ }
          if (!live && response.status === 404) return;
          continue;
        }
        const data = JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(await resolve.bounded(response,16384)));
        const next = data.last_installed?.build_id;
        if (data.latest_attempt !== "installed" || typeof next !== "string" || next === generation ||
            !/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/.test(next)) continue;
        if (editing || disposed || expired() || !sameDocument()) return;
        if (live) {
          const url = new URL(location.href);
          url.pathname = "/g/" + next + "/" + location.pathname.slice(prefix.length);
          rememberScroll(url.pathname);
          location.replace(url.href);
        } else {
          // Replacing the same URL with a fragment can just scroll the old document.
          rememberScroll(location.pathname);
          location.reload();
        }
        return;
      } catch { /* A rebuild may temporarily interrupt the status read. */ }
    }
  }

  async function save() {
    if (!editing || saving) return;
    const {element} = selected;
    const {message, descriptor:d} = editing;
    let replacement;
    try { replacement = ui.serializeEditedElement(element, d, editing.bindings); }
    catch (error) { return notice(error.message, true); }
    // Keep source spellings that the rendered DOM cannot distinguish on a no-op save.
    if (replacement === editing.baseline) replacement = d.sourceSlice;
    if (new TextEncoder().encode(replacement).length > 131072) return notice("The edit exceeds 128 KiB.", true);
    if (!sameDocument() || !localFrame() || !element.isConnected || history.tainted(element) ||
        JSON.stringify(resolve.path(element)) !== JSON.stringify(message.path)) {
      return notice("The preview changed. Discard and select again.", true);
    }
    saving = true;
    element.contentEditable = "false";
    for (const control of bar.querySelectorAll("input,button")) control.disabled = true;
    notice("Saving…");
    const result = await api.runtime.sendMessage({...message, op:"save", artifact:d.artifact,
      source_sha256:d.sourceSha256, byte_start:d.byteStart, byte_end:d.byteEnd, replacement}).catch(() => null);
    saving = false;
    if (disposed) return;
    if (!result?.ok || !result.saved) {
      element.contentEditable = "true";
      render();
      notice(result?.reason || "Save failed. Check the pairing and the source in VSCodium.", true);
      element.focus({preventScroll:true});
      return;
    }
    const changed = replacement !== d.sourceSlice;
    finish(changed);
    selected.editable = !changed;
    render("Saved to disk");
    if (changed) void refreshSnapshot(result);
  }
  function stop(event) {
    event.preventDefault();
    event.stopImmediatePropagation();
  }
  function inspect(event) {
    const element = event.target;
    if (!event.isTrusted || event.isComposing || (event.button !== undefined && event.button !== 0)) return;
    const key = event.key?.toLowerCase();
    const shortcut = event.ctrlKey || event.metaKey;
    if (selected && key === "escape") {
      stop(event);
      return close();
    }
    if (editing && shortcut && ["s","enter"].includes(key)) {
      stop(event);
      return save();
    }
    if (element?.nodeType !== 1 || element === host || event.composedPath()[0] !== element) return;
    const inside = selected?.element.contains(element);
    const mode = resolve.modifierAction(event, settings);
    if (editing && inside && key) {
      if (shortcut && key === "a") {
        stop(event);
        const range = document.createRange();
        range.selectNodeContents(element.closest("pre")?.querySelector("code") || selected.element);
        return focusRange(range);
      }
      const tag = shortcut && {b:"strong",i:"em",e:"code",k:"a"}[key];
      if (tag) { stop(event); return format(tag); }
      if (key === "enter") {
        stop(event);
        if (saving || (editing.descriptor.role === "markdown" && ui.markdownContext(selected.element).singleLine)) return;
        insert(editing.plain ? "\n" : null);
        return;
      }
      return;
    }
    if (event.type === "mousedown" && event.detail >= 2 && !editing && !mode &&
        inside && selected.mode === "content" && selected.editable) {
      event.preventDefault();
    }
    if (event.type === "dblclick" && ((inside && selected.mode === "content") || mode === "content")) {
      if (editing) return;
      stop(event);
      const point = {x:event.clientX, y:event.clientY};
      if (inside && selected.editable) return begin(point);
      const child = element.closest("p,td,th,li,pre") || element;
      const target = inside && selected.element.contains(child) ? child : element;
      if (inside && target === selected.element) {
        if (!id) return notice("Pair with VSCodium to edit and save.", true);
        return notice(selected.descriptor?.readOnlyReason ||
          "This element cannot be edited inline — choose Open in VSCodium.", true);
      }
      return select(target, "content", point);
    }
    if (!mode) {
      if (inside && event.type === "click" && element.closest("a")) stop(event);
      if (selected?.hover && event.type === "mousemove") close();
      return;
    }
    if (event.type === "keydown" && (!["enter"," "].includes(key) || event.repeat ||
        element !== document.activeElement || (element === document.body && !element.hasAttribute("tabindex")))) return;
    if (event.type === "mousemove" || event.type === "focusin") {
      if (!selected || (selected.hover && selected.element !== element)) select(element, mode, null, true);
      return;
    }
    stop(event);
    if (event.type === "click" || key) {
      if (editing) return notice("Unsaved changes — Save or Discard first", true);
      if (event.detail === 2 && mode === "content" && inside) return;
      select(element, mode);
    }
  }

  const listeners = [];
  function on(type, listener) { addEventListener(type, listener, true); listeners.push([type, listener]); }
  if (!id) {
    on("mousemove", inspect);
    on("focusin", inspect);
    on("keyup", () => { if (selected?.hover) close(); });
  }
  for (const type of ["mousedown","mouseup","click","dblclick","keydown"]) on(type, inspect);
  for (const type of ["resize","scroll","input"]) on(type, position);
  on("paste", event => {
    if (!editing || !selected.element.contains(event.target)) return;
    stop(event);
    if (!saving && event.isTrusted && event.clipboardData) insert(event.clipboardData.getData("text/plain"));
  });
  on("drop", event => { if (editing && selected.element.contains(event.target)) stop(event); });
  on("beforeinput", event => {
    if (!editing || !selected.element.contains(event.target)) return;
    if (saving || event.inputType.startsWith("format") || ["insertParagraph","insertLineBreak","insertFromDrop",
      "insertOrderedList","insertUnorderedList","insertFromPaste"].includes(event.inputType)) stop(event);
  });
  function revoke(message) { if (message.revoke === id) dispose(); }
  function dispose() {
    disposed = true;
    saving = false;
    close();
    history.disconnect();
    binding?.page?.free();
    api.storage.onChanged.removeListener(refresh);
    if (id) api.runtime.onMessage.removeListener(revoke);
    for (const [type, listener] of listeners) removeEventListener(type, listener, true);
    host.remove();
  }
  if (id) api.runtime.onMessage.addListener(revoke);
  on("pagehide", dispose);
})();
