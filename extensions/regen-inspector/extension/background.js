// SPDX-License-Identifier: Apache-2.0
// The token lives only in privileged session storage. A document gets a revocable
// session ID, never the bridge address, credentials or local filesystem paths.
(() => {
  "use strict";
  if (typeof importScripts === "function") importScripts("resolve.js");
  const api = globalThis.browser || globalThis.chrome;
  const hex = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
  const port = value => Number.isInteger(value) && value >= 1024 && value <= 65535;

  const codeLimit = 1024, originLimit = 16;
  function parsePair(text) {
    // Four member names and at most one flat array. Count before JSON.parse
    // drops duplicates. No valid field needs escapes or container characters.
    if (typeof text !== "string" || text.length > codeLimit || /[\r\n\\]/.test(text) ||
        text.match(/"\s*:/g)?.length !== 4 || !["{}", "{[]}"].includes(text.replace(/[^{}[\]]/g, ""))) return null;
    let pair;
    try { pair = JSON.parse(text); } catch { return null; }
    if (!pair || Object.keys(pair).length !== 4 || !hex(pair.token) || !port(pair.port)) return null;
    const origins = pair.format === "regen.pair/1" ? [pair.origin] :
      pair.format === "regen.pair/2" ? pair.origins : null;
    if (!Array.isArray(origins) || !origins.length || origins.length > originLimit ||
        new Set(origins).size !== origins.length) return null;
    for (const origin of origins) {
      if (typeof origin !== "string") return null;
      const preview = Number(origin.split(":")[2]);
      if (!port(preview) || origin !== `http://127.0.0.1:${preview}` || preview === pair.port) return null;
    }
    return {format: pair.format, origins, port: pair.port, token: pair.token};
  }

  const pending = new Map();
  let writes = Promise.resolve(), revision = 0;

  // Use only the top document's browser-supplied loopback address. No message
  // may nominate a bridge, an editor path or a destination for the token.
  async function redeem(sender, nonce) {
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
    const code = new TextDecoder("utf-8", {fatal: true}).decode(await RegenResolve.bounded(response, codeLimit));
    const pair = parsePair(code);
    if (pair?.port !== Number(url.port)) return null;
    const result = await update(pair, before);
    return result && !result.invalid ? pair.origins[0] : null;
  }

  async function readPairs() {
    return (await api.storage.session.get("pairs")).pairs || {};
  }

  function status(pairs) {
    const origins = Object.keys(pairs).sort();
    return {origins, origin: origins[0]};
  }

  // Serialize read-modify-write across tabs. Unlink also cancels redemptions
  // still waiting for a response from the editor.
  function update(pair, before) {
    const result = writes.then(async () => {
      if (before !== undefined && before !== revision) return null;
      const current = await readPairs();
      const pairs = pair ? {...current} : {};
      if (pair) {
        const {format, origins, port, token} = pair;
        for (const origin of origins) {
          const old = current[origin];
          // A refreshed link can include unchanged siblings with open tabs.
          const id = old?.port === port && old.token === token ? old.id : crypto.randomUUID();
          pairs[origin] = {format, origin, port, token, id};
        }
        if (Object.keys(pairs).length > originLimit) return {...status(current), invalid: true, full: true};
        await api.storage.session.set({pairs});
      } else {
        revision++;
        await api.storage.session.remove("pairs");
      }
      const revoked = new Map();
      for (const old of Object.values(current)) {
        if (pairs[old.origin]?.id === old.id) continue;
        pending.get(old.id)?.controller.abort();
        revoked.set(old.origin, old.id);
      }
      if (revoked.size) {
        const tabs = await api.tabs.query({url: "http://127.0.0.1/*"});
        for (const tab of tabs) {
          const revoke = tab.url && revoked.get(new URL(tab.url).origin);
          if (revoke) api.tabs.sendMessage(tab.id, {revoke}).catch(() => {});
        }
      }
      return status(pairs);
    });
    writes = result.catch(() => {});
    return result;
  }

  async function select(pair, pathname, message, sender) {
    const {sha256, bytes, dom_sha256, path, tag, mode, attachment} = message;
    if (!hex(sha256) || !hex(dom_sha256) || !Number.isInteger(bytes) || bytes < 1 || bytes > 32*1024*1024 ||
        !Array.isArray(path) || !path.length || path.length > 64 ||
        !path.every(index => Number.isInteger(index) && index >= 0 && index < 100000) ||
        typeof tag !== "string" || !/^[a-zA-Z][a-zA-Z0-9._:-]{0,255}$/.test(tag) ||
        !["content", "template"].includes(mode) || !["exact", "owner", "copy"].includes(attachment)) return "invalid";
    const editing = message.op === "save";
    const route = editing ? "edit" : message.op === "inspect" ? "inspect" : "selection";
    const envelope = {format:"regen." + route + "/1", origin:pair.origin, pathname,
      sha256, bytes, dom_sha256, path, tag, mode, attachment};
    if (editing) {
      const {artifact, source_sha256, byte_start, byte_end, replacement} = message;
      if (mode !== "content" || !identity(artifact) || !hex(source_sha256) || !span(byte_start, byte_end) ||
          typeof replacement !== "string" || replacement.length > 131072 || /[\uD800-\uDFFF]/u.test(replacement) ||
          size(replacement) > 131072) return {ok:false, status:400};
      Object.assign(envelope, {artifact, source_sha256, byte_start, byte_end, replacement});
    }
    const body = JSON.stringify(envelope);
    if (size(body) > (editing ? 262144 : 16384)) return route === "selection" ? "invalid" : {ok:false, status:413};
    pending.get(pair.id)?.controller.abort();
    const controller = new AbortController();
    pending.set(pair.id, {sender, controller});
    const timer = setTimeout(() => controller.abort(), 10000);
    try {
      return await post(pair, body, controller.signal, route);
    } finally {
      clearTimeout(timer);
      if (pending.get(pair.id)?.controller === controller) pending.delete(pair.id);
    }
  }

  const size = value => new TextEncoder().encode(value).length;
  const identity = value => typeof value === "string" && /^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/.test(value);
  const span = (start, end) => Number.isSafeInteger(start) && Number.isSafeInteger(end) &&
    start >= 0 && start <= end && end <= 8*1024*1024;
  function validResult(data, route) {
    const count = Object.keys(data).length;
    const generation = typeof data.live === "boolean" && identity(data.generation);
    if (route === "edit") return count === 5 && generation && data.saved === true && hex(data.sha256);
    const line = n => Number.isSafeInteger(n) && n > 0;
    if (typeof data.file !== "string" || !data.file || /^(?:\/|[a-z]:)|[\\\p{Cc}]/iu.test(data.file) ||
        !(data.pointer === null || typeof data.pointer === "string") ||
        !(data.line === null || line(data.line)) || typeof data.editable !== "boolean" ||
        !(data.editable ? data.readOnlyReason === null : typeof data.readOnlyReason === "string")) return false;
    if (count === 6) return !data.editable;
    return count === 17 && generation && line(data.line) && line(data.endLine) && data.endLine >= data.line &&
      identity(data.artifact) && hex(data.sourceSha256) && span(data.byteStart, data.byteEnd) &&
      typeof data.sourceSlice === "string" && size(data.sourceSlice) === data.byteEnd - data.byteStart &&
      data.byteEnd - data.byteStart <= 65536 && typeof data.valueKind === "string" &&
      ["json","jsonl","yaml","toml","unchanged-span","commonmark"].includes(data.sourceFormat) &&
      ["text","attribute","markdown","content","template"].includes(data.role);
  }

  async function result(response, route) {
    const failed = {ok:false, status:response.status};
    if (response.headers.get("Content-Type") !== "application/json") {
      await response.body?.cancel();
      return failed;
    }
    const bytes = await RegenResolve.bounded({ok:true, body:response.body}, 131072);
    const text = new TextDecoder("utf-8", {fatal:true}).decode(bytes);
    const data = JSON.parse(text);
    // The bridge emits compact JSON. Round-tripping also rejects duplicate names.
    if (!data || JSON.stringify(data) !== text) return failed;
    if (response.status !== 200) {
      if (data.ok === false && Object.keys(data).length === 2 && typeof data.reason === "string" &&
          data.reason.length <= 512) failed.reason = data.reason;
      return failed;
    }
    return data.ok === true && validResult(data, route) ? data : failed;
  }

  async function post(pair, body, signal, route) {
    const response = await fetch(`http://127.0.0.1:${pair.port}/${route}`, {
      method: "POST", body, credentials: "omit", redirect: "error", referrerPolicy: "no-referrer",
      cache: "no-store", signal,
      headers: {"Content-Type": "application/json", Authorization: `Bearer ${pair.token}`},
    });
    if (route !== "selection") return result(response, route).catch(() => ({ok:false, status:response.status}));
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
    const options = sender.url === api.runtime.getURL("options.html");
    if (options && message.op === "disconnect") return update(null);
    if (!options && message.op === "redeem") return redeem(sender, message.nonce);
    if (options && message.op === "connect") {
      const pair = parsePair(message.code);
      if (pair) return update(pair);
    }
    await writes;
    const pairs = await readPairs();
    if (options) {
      if (message.op === "status") return status(pairs);
      return message.op === "connect" ? {...status(pairs), invalid: true} : null;
    }
    const denied = message.op === "observe" ? false : null;
    if (!sender.url || sender.url.length > 8192) return denied;
    const frame = new URL(sender.url);
    const pair = pairs[frame.origin];
    if (!pair || frame.origin !== pair.origin) return null;
    if (!sender.tab?.url || sender.tab.url.length > 8192 || frame.username || frame.password ||
        (sender.origin !== undefined && sender.origin !== pair.origin) ||
        new URL(sender.tab.url).origin !== pair.origin) return denied;
    if (message.op === "observe") return pair.id;
    if (message.id !== pair.id) return null;
    if (message.op === "cancel") {
      const request = pending.get(pair.id);
      const previous = request?.sender;
      if (request && previous.tab.id === sender.tab.id &&
          previous.frameId === sender.frameId && previous.documentId === sender.documentId) request.controller.abort();
      return null;
    }
    if (!["select","inspect","save"].includes(message.op) || message.pathname !== frame.pathname) return null;
    if (message.op !== "select" && Object.keys(message).length !== (message.op === "save" ? 15 : 10)) return null;
    return select(pair, frame.pathname, message, sender);
  }

  api.runtime.onMessage.addListener((message, sender, respond) => {
    handle(message, sender).then(respond, () => respond(message?.op === "observe" ? false : null));
    return true;
  });
})();
