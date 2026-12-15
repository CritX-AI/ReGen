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
  const style = document.createElement("style");
  style.textContent = `:host{all:initial;color-scheme:inherit}
    .box{position:fixed;z-index:2147483647;pointer-events:none;display:none;box-sizing:border-box;border:2px solid Highlight;background:transparent;color:HighlightText}
    .box.unavailable{border-color:GrayText}
    .label{position:fixed;inline-size:max-content;padding:3px 6px;max-inline-size:min(36rem,85vw);overflow-wrap:anywhere;background:Canvas;color:CanvasText;border:1px solid Highlight;font:14px/1.5 system-ui,sans-serif}
    .unavailable .label{border-color:GrayText}
    @media(forced-colors:active){.box{forced-color-adjust:auto}}`;
  const overlay = document.createElement("div");
  const label = document.createElement("span");
  overlay.className = "box";
  label.className = "label";
  label.setAttribute("role", "status");
  overlay.append(label);
  shadow.append(style, overlay);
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

  function show(element, text, unavailable) {
    if (!element) { overlay.style.display = "none"; return; }
    const box = element.getBoundingClientRect();
    overlay.className = unavailable ? "box unavailable" : "box";
    Object.assign(overlay.style, {display: "block", left: box.left+"px", top: box.top+"px", width: box.width+"px", height: box.height+"px"});
    label.textContent = text;
    const size = label.getBoundingClientRect();
    const above = box.top - size.height - 2;
    const top = above >= 8 ? above : box.top + box.height + 2;
    Object.assign(label.style, {left: Math.max(8, Math.min(box.left, innerWidth-size.width-8))+"px",
      top: Math.max(8, Math.min(top, innerHeight-size.height-8))+"px"});
  }
  const replies = {
    opened: "Opened in VSCodium.",
    missing: "No source opened. Check the mapping or select the element again.",
    stale: "Source unavailable or changed. Check VSCodium, or rebuild and reload the preview.",
    detached: "Session expired. Pair the preview again.",
    invalid: "Selection unavailable. Check the paired preview and reload.",
  };
  function cancel() {
    if (!pending) return;
    pending = undefined;
    sequence++;
    api.runtime.sendMessage({op: "cancel", id}).catch(() => {});
    show(null);
  }
  async function open(element, mode, name) {
    const request = ++sequence;
    pending = undefined;
    clearTimeout(timer);
    let message;
    try { message = selection(element, mode); } catch { message = null; }
    let result = "stale";
    if (message) {
      show(element, name + ": Check VSCodium for the source or a choice of locations.", false);
      pending = {element, message};
      result = await api.runtime.sendMessage(message).catch(() => null);
    } else {
      api.runtime.sendMessage({op: "cancel", id}).catch(() => {});
    }
    if (disposed || request !== sequence) return;
    pending = undefined;
    show(element, name + ": " + (replies[result] || "Opening not confirmed. Check VSCodium and the preview connection."), result !== "opened");
    timer = setTimeout(() => show(null), 4500);
  }
  function inspect(event) {
    const mode = resolve.modifierAction(event, settings), element = event.target;
    if (!event.isTrusted || !mode || element?.nodeType !== 1 || element === host ||
        (event.button !== undefined && event.button !== 0) || event.isComposing) return;
    if (event.composedPath && event.composedPath()[0] !== element) return;
    if (event.type === "keydown" && (!["Enter", " "].includes(event.key) ||
        element !== document.activeElement ||
        (element === document.body && !element.hasAttribute("tabindex") && !element.isContentEditable))) return;
    if (event.type !== "mousemove" && event.type !== "focusin") {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
    const name = mode === "content" ? "Content" : "Template";
    if (id) {
      if (event.type === "click" || (event.type === "keydown" && !event.repeat)) open(element, mode, name);
      return;
    }
    let found;
    try { found = localTarget(element, mode); }
    catch {
      show(element, `${name}: Cannot trace this element. Select a shallower element or reload the page.`, true);
      return;
    }
    const basis = found.basis === "observed-copy" ? " (observed exact text copy)" : "";
    const location = value => value.length > 160 ? `${value.slice(0, 76)}…${value.slice(-76)}` : value;
    const detail = found.count ? `${found.count} contributors. Pair with VSCodium to choose one.` :
      found.reason ? `${found.reason}. Reload the preview or select another element.` :
      `${location(found.source)}${found.pointer ? "#"+location(found.pointer) : ""} · bytes ${found.start}–${found.end}`;
    show(element, name + basis + ": " + detail, found.reason);
  }
  const listeners = [];
  function on(type, listener) { addEventListener(type, listener, true); listeners.push([type, listener]); }
  if (!id) {
    on("mousemove", inspect);
    on("focusin", inspect);
    on("keyup", () => show(null));
  }
  for (const type of ["mousedown", "mouseup", "click", "keydown"]) on(type, inspect);
  for (const type of ["blur", "scroll"]) on(type, () => show(null));
  function revoke(message) { if (message.revoke === id) dispose(); }
  function dispose() {
    cancel();
    disposed = true;
    clearTimeout(timer);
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
