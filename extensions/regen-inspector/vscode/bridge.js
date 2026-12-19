// SPDX-License-Identifier: MIT
"use strict";
const http = require("node:http");
const { randomBytes, timingSafeEqual } = require("node:crypto");
const { once } = require("node:events");
const { Refusal, requireThat } = require("./local");

const loopback = "127.0.0.1";
const bodyLimit = request => request.url === "/edit" ? 256 * 1024 : 16 * 1024;
const invalid = "Invalid selection. Reload the page and use the matching ReGen browser extension.";
const oversized = "The request exceeds the size limit. Choose a smaller element.";
const denied = "Pairing refused. Copy a fresh code from VSCodium and reconnect in the browser extension.";

function validOrigin(value) {
  if (typeof value !== "string") return false;
  const match = /^http:\/\/127\.0\.0\.1:([1-9][0-9]{3,4})$/.exec(value);
  return match !== null && Number(match[1]) >= 1024 && Number(match[1]) <= 65535;
}

const pairPath = "/__regen/pair";
const expired = "This link has expired or was used. Copy a new pairing link in VSCodium.";

// A script-free landing document at the editor port. The fragment is never
// sent in a GET or forwarded to the preview. Only the extension can redeem it.
function invitation(response, origins) {
  response.setHeader("Content-Type", "text/html; charset=utf-8");
  response.setHeader("Content-Security-Policy", "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
  response.setHeader("Referrer-Policy", "no-referrer");
  response.setHeader("Cross-Origin-Opener-Policy", "same-origin");
  response.end(`<!doctype html><html lang="en"><meta charset="utf-8"><title>Pair ReGen Dev Inspector</title>
    <h1>Pair ReGen Dev Inspector</h1><p id="status">If the preview does not open, enable the inspector for 127.0.0.1 and choose ReGen: Open Paired Preview in VSCodium.</p>
    <p>Read without pairing</p><ul>${origins.map(origin => `<li><a href="${origin}/">${origin}</a></li>`).join("")}</ul></html>`);
}

function authorizeRequest(request, bearer, ticket) {
  const headers = request.headersDistinct;
  const single = key => headers[key]?.length === 1 ? headers[key][0] : undefined;
  const origin = single("origin");
  // Privileged extension fetches may carry their own Origin, never a page's.
  const extension = /^(?:chrome-extension:\/\/[a-p]{32}|moz-extension:\/\/[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})$/;
  const redeem = request.url === pairPath;
  requireThat(request.method === "POST" && (redeem || ["/selection", "/inspect", "/edit"].includes(request.url)), invalid, 404);
  requireThat(single("host") === `${loopback}:${request.socket.localPort}` &&
    (!headers.origin || extension.test(origin)) && !headers.cookie && !headers.referer &&
    !headers.expect && !headers.upgrade, denied, 403);
  const auth = Buffer.from(single("authorization") || "");
  if (redeem) {
    requireThat(ticket && performance.now() < ticket.until && auth.length === ticket.header.length &&
      timingSafeEqual(auth, ticket.header), expired, 401);
    requireThat(!headers["transfer-encoding"] && single("content-length") === "0", invalid, 400);
  } else {
    requireThat(auth.length === bearer.length && timingSafeEqual(auth, bearer), denied, 401);
  }
  requireThat(single("content-type") === "application/json" && !headers["content-encoding"], invalid, 415);
  requireThat(!headers["content-length"] || Number(single("content-length")) <= bodyLimit(request), oversized, 413);
}

async function selection(request, guides) {
  const bytes = Buffer.allocUnsafe(bodyLimit(request));
  let length = 0;
  for await (const chunk of request.iterator({ destroyOnReturn: false })) {
    requireThat(length + chunk.length <= bodyLimit(request), oversized, 413);
    length += chunk.copy(bytes, length);
  }
  const editing = request.url === "/edit", count = editing ? 15 : 10;
  let data;
  try {
    const text = new TextDecoder("utf-8", {fatal:true}).decode(bytes.subarray(0, length));
    // Count member separators outside strings before JSON.parse drops duplicate
    // names. JSON.parse handles escapes and grammar. Only path may be an array.
    let quoted = false, members = 0, containers = "";
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quoted && c === "\\") i++;
      else if (c === '"') quoted = !quoted;
      else if (!quoted && c === ":") members++;
      else if (!quoted && "{}[]".includes(c)) {
        containers += c;
        if (containers.length > 4) throw Error();
      }
    }
    requireThat(members === count && containers === "{[]}", invalid, 400);
    data = JSON.parse(text);
  } catch {
    throw new Refusal(invalid, 400);
  }
  const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
  requireThat(Object.keys(data).length === count && data.format === "regen" + request.url.replace("/", ".") + "/1" && guides.has(data.origin) &&
    typeof data.pathname === "string" && /^\/[a-zA-Z0-9_./-]*$/.test(data.pathname) &&
    hash(data.sha256) && hash(data.dom_sha256) && Number.isSafeInteger(data.bytes) && data.bytes > 0 &&
    data.bytes <= 32 * 1024 * 1024 && Array.isArray(data.path) && data.path.length > 0 && data.path.length <= 64 &&
    data.path.every(n => Number.isInteger(n) && n >= 0 && n < 100000) &&
    typeof data.tag === "string" && /^[a-zA-Z][a-zA-Z0-9_.:-]{0,255}$/.test(data.tag) &&
    ["content", "template"].includes(data.mode) && ["exact", "owner", "copy"].includes(data.attachment), invalid, 400);
  if (editing) {
    requireThat(data.mode === "content" && typeof data.artifact === "string" &&
      /^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/.test(data.artifact) && hash(data.source_sha256) &&
      Number.isSafeInteger(data.byte_start) && Number.isSafeInteger(data.byte_end) &&
      data.byte_start >= 0 && data.byte_start <= data.byte_end && data.byte_end <= 8 * 1024 * 1024 &&
      typeof data.replacement === "string" && !/[\uD800-\uDFFF]/u.test(data.replacement) &&
      Buffer.byteLength(data.replacement) <= 131072, invalid, 400);
  }
  return data;
}

const originLimit = 16;

function validate(guides) {
  requireThat(guides.size && guides.size <= originLimit && [...guides].every(([origin, guide]) =>
    validOrigin(origin) && typeof guide?.locate === "function"), "Choose 1 to 16 loopback previews and attach again.");
}

async function listen(initial, select) {
  if (typeof initial === "string") initial = new Map([[initial, {locate: select}]]);
  validate(initial);
  let guides = new Map(initial);
  const pending = new Map(), latest = new Map();
  const token = randomBytes(32).toString("hex");
  const bearer = Buffer.from(`Bearer ${token}`);
  let ticket, closed = false, received = 0;
  const server = http.createServer({
    maxHeaderSize: 8192, headersTimeout: 5000, requestTimeout: 8000, connectionsCheckingInterval: 1000
  }, async (request, response) => {
    response.setHeader("Connection", "close");
    response.setHeader("Content-Type", "application/json");
    response.setHeader("Cache-Control", "no-store");
    try {
      if (request.method === "GET" && request.url === pairPath &&
          request.headersDistinct.host?.length === 1 && request.headers.host === `${loopback}:${request.socket.localPort}`) {
        return invitation(response, [...guides.keys()]);
      }
      authorizeRequest(request, bearer, ticket);
      if (request.url === pairPath) {
        // Consume before any await. A concurrent redemption cannot also win.
        ticket = undefined;
        return response.end(pairing());
      }
      const order = ++received, deadline = performance.now() + 10000;
      const snapshot = guides;
      const data = await selection(request, snapshot);
      const guide = snapshot.get(data.origin);
      const cancelled = "Selection cancelled or expired. Select an element again.";
      // A late or invalid request body cannot supersede a newer valid request.
      requireThat(!closed && guides.get(data.origin) === guide && order > (latest.get(data.origin) || 0) &&
        !response.destroyed && performance.now() < deadline, cancelled);
      latest.set(data.origin, order);
      pending.get(data.origin)?.abort();
      const controller = new AbortController();
      pending.set(data.origin, controller);
      const abort = () => controller.abort();
      const timer = setTimeout(abort, deadline - performance.now());
      response.once("close", abort);
      const check = () => requireThat(!controller.signal.aborted && !response.destroyed &&
        performance.now() < deadline, cancelled);
      try {
        const control = {signal: controller.signal, check};
        if (request.url === "/selection") await guide.locate(data, control);
        else {
          const operation = request.url === "/edit" ? guide.edit : guide.inspect;
          requireThat(typeof operation === "function", invalid, 404);
          const result = await operation(data, control);
          const body = JSON.stringify({ok:true, ...result});
          requireThat(Buffer.byteLength(body) <= 131072, oversized, 413);
          return response.end(body);
        }
      } finally {
        clearTimeout(timer);
        response.off("close", abort);
        if (pending.get(data.origin) === controller) pending.delete(data.origin);
      }
      response.end('{"ok":true}');
    } catch (error) {
      const safe = error instanceof Refusal ? error :
        new Refusal("VSCodium could not show the source. Check the workspace and attach again.", 500);
      response.statusCode = safe.status;
      // Local file details belong in the editor only.
      response.end(JSON.stringify({ ok: false, reason: safe.status === 409 && request.url === "/selection"
        ? "Source unavailable. Check the preview and the message in VSCodium." : safe.message }));
    }
  });
  server.maxConnections = originLimit;
  server.maxRequestsPerSocket = 1;
  server.listen(0, loopback);
  await once(server, "listening");
  const { port } = server.address();
  function close() {
    closed = true;
    ticket = undefined;
    for (const controller of pending.values()) controller.abort();
    server.close();
    server.closeAllConnections();
  }
  const address = `http://${loopback}:${port}`;
  if (guides.has(address) || port < 1024) {
    close();
    throw new Refusal("The local port is unavailable. Start the preview and attach again.");
  }
  function update(next) {
    validate(next);
    requireThat(!closed && !next.has(address), "Choose a preview port different from the editor port.");
    ticket = undefined;
    for (const [origin, guide] of guides) {
      if (next.get(origin) === guide) continue;
      pending.get(origin)?.abort();
      latest.delete(origin);
    }
    guides = new Map(next);
  }
  function pairing() {
    const origins = [...guides.keys()];
    return JSON.stringify(origins.length === 1
      ? { format: "regen.pair/1", origin: origins[0], port, token }
      : { format: "regen.pair/2", origins, port, token });
  }
  function link() {
    requireThat(!closed, expired);
    const nonce = randomBytes(32).toString("hex");
    ticket = { header: Buffer.from(`ReGen-Link ${nonce}`), until: performance.now() + 90000 };
    return `http://${loopback}:${port}${pairPath}#${nonce}`;
  }
  return { get pairing() { return pairing(); }, link, update, close };
}

module.exports = { validOrigin, listen, originLimit };
