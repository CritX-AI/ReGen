// SPDX-License-Identifier: MIT
"use strict";
const http = require("node:http");
const { randomBytes, timingSafeEqual } = require("node:crypto");
const { once } = require("node:events");
const { Refusal, requireThat } = require("./local");

const loopback = "127.0.0.1";
const bodyLimit = 16 * 1024;
const invalid = "Invalid selection. Reload the page and use the matching ReGen browser extension.";
const oversized = "The selection exceeds 16 KiB. Choose a smaller element.";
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
function invitation(response, origin) {
  response.setHeader("Content-Type", "text/html; charset=utf-8");
  response.setHeader("Content-Security-Policy", "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'");
  response.setHeader("Referrer-Policy", "no-referrer");
  response.setHeader("Cross-Origin-Opener-Policy", "same-origin");
  response.end(`<!doctype html><html lang="en"><meta charset="utf-8"><title>Pair ReGen Dev Inspector</title>
    <h1>Pair ReGen Dev Inspector</h1><p id="status">If the preview does not open, enable the inspector for 127.0.0.1 and choose ReGen: Open Paired Preview in VSCodium.</p>
    <p><a href="${origin}/">Read the preview without pairing</a></p></html>`);
}

function authorizeRequest(request, bearer, ticket) {
  const headers = request.headersDistinct;
  const single = key => headers[key]?.length === 1 ? headers[key][0] : undefined;
  const origin = single("origin");
  // Privileged extension fetches may carry their own Origin, never a page's.
  const extension = /^(?:chrome-extension:\/\/[a-p]{32}|moz-extension:\/\/[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})$/;
  const redeem = request.url === pairPath;
  requireThat(request.method === "POST" && (redeem || request.url === "/selection"), invalid, 404);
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
  requireThat(!headers["content-length"] || Number(single("content-length")) <= bodyLimit, oversized, 413);
}

async function selection(request, origin) {
  const bytes = Buffer.allocUnsafe(bodyLimit);
  let length = 0;
  for await (const chunk of request.iterator({ destroyOnReturn: false })) {
    requireThat(length + chunk.length <= bodyLimit, oversized, 413);
    length += chunk.copy(bytes, length);
  }
  let data;
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, length));
    // The closed envelope has exactly ten member separators and one flat array.
    // Check before JSON.parse loses duplicates. No field admits nested containers.
    requireThat(text.match(/"\s*:/g)?.length === 10 && text.replace(/[^{}[\]]/g, "") === "{[]}", invalid, 400);
    data = JSON.parse(text);
  } catch {
    throw new Refusal(invalid, 400);
  }
  const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
  requireThat(Object.keys(data).length === 10 && data.format === "regen.selection/1" && data.origin === origin &&
    typeof data.pathname === "string" && /^\/[a-zA-Z0-9_./-]*$/.test(data.pathname) &&
    hash(data.sha256) && hash(data.dom_sha256) && Number.isSafeInteger(data.bytes) && data.bytes > 0 &&
    data.bytes <= 32 * 1024 * 1024 && Array.isArray(data.path) && data.path.length > 0 && data.path.length <= 64 &&
    data.path.every(n => Number.isInteger(n) && n >= 0 && n < 100000) &&
    typeof data.tag === "string" && /^[a-zA-Z][a-zA-Z0-9_.:-]{0,255}$/.test(data.tag) &&
    ["content", "template"].includes(data.mode) && ["exact", "owner", "copy"].includes(data.attachment), invalid, 400);
  return data;
}

async function listen(origin, select) {
  requireThat(validOrigin(origin), "Choose a loopback preview origin and attach again.");
  const token = randomBytes(32).toString("hex");
  const bearer = Buffer.from(`Bearer ${token}`);
  let ticket, pending, closed = false, received = 0, latest = 0;
  const server = http.createServer({
    maxHeaderSize: 8192, headersTimeout: 5000, requestTimeout: 8000, connectionsCheckingInterval: 1000
  }, async (request, response) => {
    response.setHeader("Connection", "close");
    response.setHeader("Content-Type", "application/json");
    response.setHeader("Cache-Control", "no-store");
    try {
      if (request.method === "GET" && request.url === pairPath &&
          request.headersDistinct.host?.length === 1 && request.headers.host === `${loopback}:${request.socket.localPort}`) {
        return invitation(response, origin);
      }
      authorizeRequest(request, bearer, ticket);
      if (request.url === pairPath) {
        // Consume before any await. A concurrent redemption cannot also win.
        ticket = undefined;
        return response.end(pairing);
      }
      const order = ++received, deadline = performance.now() + 10000;
      const data = await selection(request, origin);
      const cancelled = "Selection cancelled or expired. Select an element again.";
      // A late or invalid request body cannot supersede a newer valid request.
      requireThat(!closed && order > latest && !response.destroyed && performance.now() < deadline, cancelled);
      latest = order;
      pending?.abort();
      const controller = new AbortController();
      pending = controller;
      const abort = () => controller.abort();
      const timer = setTimeout(abort, deadline - performance.now());
      response.once("close", abort);
      const check = () => requireThat(!controller.signal.aborted && !response.destroyed &&
        performance.now() < deadline, cancelled);
      try {
        await select(data, { signal: controller.signal, check });
      } finally {
        clearTimeout(timer);
        response.off("close", abort);
        if (pending === controller) pending = undefined;
      }
      response.end('{"ok":true}');
    } catch (error) {
      const safe = error instanceof Refusal ? error :
        new Refusal("VSCodium could not show the source. Check the workspace and attach again.", 500);
      response.statusCode = safe.status;
      // Local file details belong in the editor only.
      response.end(JSON.stringify({ ok: false, reason: safe.status === 409
        ? "Source unavailable. Check the preview and the message in VSCodium." : safe.message }));
    }
  });
  server.maxConnections = 8;
  server.maxRequestsPerSocket = 1;
  server.listen(0, loopback);
  await once(server, "listening");
  const { port } = server.address();
  function close() {
    closed = true;
    ticket = undefined;
    pending?.abort();
    server.close();
    server.closeAllConnections();
  }
  if (origin === `http://${loopback}:${port}` || port < 1024) {
    close();
    throw new Refusal("The local port is unavailable. Start the preview and attach again.");
  }
  const pairing = JSON.stringify({ format: "regen.pair/1", origin, port, token });
  function link() {
    requireThat(!closed, expired);
    const nonce = randomBytes(32).toString("hex");
    ticket = { header: Buffer.from(`ReGen-Link ${nonce}`), until: performance.now() + 90000 };
    return `http://${loopback}:${port}${pairPath}#${nonce}`;
  }
  return { pairing, link, close };
}

module.exports = { validOrigin, listen };
