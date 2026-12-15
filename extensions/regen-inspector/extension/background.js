// SPDX-License-Identifier: Apache-2.0
// The token lives only in privileged session storage. A document gets a revocable
// session ID, never the bridge address, credentials or response body.
(() => {
  "use strict";
  if (typeof importScripts === "function") importScripts("resolve.js");
  const api = globalThis.browser || globalThis.chrome;
  const hex = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
  const port = value => Number.isInteger(value) && value >= 1024 && value <= 65535;

  function parsePair(text) {
    // None of the four scalar values can contain a comma. Count before parsing
    // so duplicate keys cannot disappear in JSON.parse.
    if (typeof text !== "string" || text.length > 512 || /[\r\n\[\]\\]/.test(text) ||
        text.split(",").length !== 4 || (text.match(/{/g) || []).length !== 1) return null;
    let pair;
    try { pair = JSON.parse(text); } catch { return null; }
    if (pair?.format !== "regen.pair/1" || !hex(pair.token) || !port(pair.port) ||
        typeof pair.origin !== "string") return null;
    const preview = Number(pair.origin.split(":")[2]);
    if (!port(preview) || pair.origin !== `http://127.0.0.1:${preview}` || preview === pair.port) return null;
    return {...pair, id: crypto.randomUUID()};
  }

  let pending, revision = 0;

  // Use only the top document's browser-supplied loopback address. No message
  // may nominate a bridge, an editor path or a destination for the token.
  async function redeem(sender, nonce, current) {
    if (sender.frameId !== 0 || !sender.tab || !hex(nonce) || !sender.url || sender.url.length > 150) return null;
    const url = new URL(sender.url);
    const endpoint = `http://127.0.0.1:${url.port}/__regen/pair`;
    if (!port(Number(url.port)) || ![endpoint, `${endpoint}#${nonce}`].includes(sender.url) ||
        (sender.origin !== undefined && sender.origin !== url.origin) ||
        ![endpoint, `${endpoint}#${nonce}`].includes(sender.tab.url)) return null;
    const before = revision;
    const response = await fetch(endpoint, {
      method: "POST", credentials: "omit", redirect: "error", referrerPolicy: "no-referrer",
      cache: "no-store", signal: AbortSignal.timeout(5000),
      headers: { "Content-Type": "application/json", Authorization: `ReGen-Link ${nonce}` },
    });
    if (response.status !== 200 || response.headers.get("Content-Type") !== "application/json") {
      await response.body?.cancel();
      return null;
    }
    const code = new TextDecoder("utf-8", {fatal: true}).decode(await RegenResolve.bounded(response, 512));
    const pair = parsePair(code);
    if (before !== revision || pair?.port !== Number(url.port)) return null;
    await replace(pair, current);
    return pair.origin;
  }

  async function configure(message, current) {
    if (message.op === "status") return {origin: current?.origin};
    let pair;
    if (message.op === "connect") {
      pair = parsePair(message.code);
      if (!pair) return {invalid: true, origin: current?.origin};
    } else if (message.op !== "disconnect") return null;
    await replace(pair, current);
    return {origin: pair?.origin};
  }

  async function replace(pair, current) {
    revision++;
    if (pair) await api.storage.session.set({pair});
    else await api.storage.session.remove("pair");
    if (current) {
      if (pending?.id === current.id) pending.controller.abort();
      const tabs = await api.tabs.query({url: "http://127.0.0.1/*"});
      for (const tab of tabs) {
        // A tab may have navigated or have no inspector. The session check
        // below revokes old requests independently of UI cleanup.
        api.tabs.sendMessage(tab.id, {revoke: current.id}).catch(() => {});
      }
    }
  }

  async function select(pair, pathname, message, sender) {
    const {sha256, bytes, dom_sha256, path, tag, mode, attachment} = message;
    if (!hex(sha256) || !hex(dom_sha256) || !Number.isInteger(bytes) || bytes < 1 || bytes > 32*1024*1024 ||
        !Array.isArray(path) || !path.length || path.length > 64 ||
        !path.every(index => Number.isInteger(index) && index >= 0 && index < 100000) ||
        typeof tag !== "string" || !/^[a-zA-Z][a-zA-Z0-9._:-]{0,255}$/.test(tag) ||
        !["content", "template"].includes(mode) || !["exact", "owner", "copy"].includes(attachment)) return "invalid";
    const body = JSON.stringify({format: "regen.selection/1", origin: pair.origin, pathname,
      sha256, bytes, dom_sha256, path, tag, mode, attachment});
    if (new TextEncoder().encode(body).length > 16384) return "invalid";
    pending?.controller.abort();
    const controller = new AbortController();
    pending = { id: pair.id, sender, controller };
    const timer = setTimeout(() => controller.abort(), 10000);
    try {
      return await post(pair, body, controller.signal);
    } finally {
      clearTimeout(timer);
      if (pending?.controller === controller) pending = undefined;
    }
  }

  async function post(pair, body, signal) {
    const response = await fetch(`http://127.0.0.1:${pair.port}/selection`, {
      method: "POST", body, credentials: "omit", redirect: "error", referrerPolicy: "no-referrer",
      cache: "no-store", signal,
      headers: {"Content-Type": "application/json", Authorization: `Bearer ${pair.token}`},
    });
    if (response.status !== 200) {
      await response.body?.cancel();
      if ([401, 403].includes(response.status)) return "detached";
      if ([409, 412].includes(response.status)) return "stale";
      if ([404, 422].includes(response.status)) return "missing";
      return response.status >= 500 || response.status === 429 ? null : "invalid";
    }
    const reply = await RegenResolve.bounded(response, 4096);
    return /^\s*\{\s*"ok"\s*:\s*true\s*\}\s*$/.test(new TextDecoder().decode(reply)) ? "opened" : "invalid";
  }

  async function handle(message, sender) {
    if (sender.id !== api.runtime.id || !message) return null;
    const {pair} = await api.storage.session.get("pair");
    if (sender.url === api.runtime.getURL("options.html")) return configure(message, pair);
    if (message.op === "redeem") return redeem(sender, message.nonce, pair);
    if (!pair) return null;
    const denied = message.op === "observe" ? false : null;
    if (!sender.url || sender.url.length > 8192) return denied;
    const frame = new URL(sender.url);
    if (frame.origin !== pair.origin) return null;
    if (!sender.tab?.url || sender.tab.url.length > 8192 || frame.username || frame.password ||
        (sender.origin !== undefined && sender.origin !== pair.origin) ||
        new URL(sender.tab.url).origin !== pair.origin) return denied;
    if (message.op === "observe") return pair.id;
    if (message.id !== pair.id) return null;
    if (message.op === "cancel") {
      const previous = pending?.sender;
      if (pending?.id === pair.id && previous.tab.id === sender.tab.id &&
          previous.frameId === sender.frameId && previous.documentId === sender.documentId) pending.controller.abort();
      return null;
    }
    if (message.op !== "select" || message.pathname !== frame.pathname) return null;
    return select(pair, frame.pathname, message, sender);
  }

  api.runtime.onMessage.addListener((message, sender, respond) => {
    handle(message, sender).then(respond, () => respond(message?.op === "observe" ? false : null));
    return true;
  });
})();
