// SPDX-License-Identifier: Apache-2.0
// Explicit script include only. Never use in an editor, dash or stateful shell.
(() => {
  'use strict';
  const script = document.currentScript;
  const scroll = script?.dataset.regenScroll === 'session';
  const notice = document.createElement('p');
  notice.setAttribute('role', 'status');
  notice.setAttribute('aria-live', 'polite');
  notice.textContent = 'Checking installed view…';
  document.body.append(notice);
  const match = location.pathname.match(/^\/g\/([A-Za-z0-9_.-]+)\//);
  if (!match) { notice.textContent = 'Refresh unavailable: open an installed generation URL.'; return; }
  let current = match[1], anchor = null, sequence = -1, lastAdvance = performance.now();
  let lastStatus = null, currentDescriptor = null;
  const key = 'regen.disposable.scroll/1';
  if (scroll) {
    try {
      const saved = sessionStorage.getItem(key);
      sessionStorage.removeItem(key);
      if (saved && saved.length < 128) {
        const point = JSON.parse(saved);
        if (point.path === location.pathname && Number.isFinite(point.y) && point.y >= 0 && point.y <= 1000000) scrollTo(0, point.y);
      }
    } catch { /* storage denied: refresh still works without saved scroll */ }
  }
  const digest = async bytes => [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))].map(v => v.toString(16).padStart(2, '0')).join('');
  async function bytes(path, maximum, mime) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 4000);
    try {
      const response = await fetch(path, { cache: 'no-store', credentials: 'omit', mode: 'same-origin', redirect: 'error', signal: controller.signal });
      if (!response.ok || !response.body) throw Error('unavailable');
      if (mime && response.headers.get('Content-Type')?.split(';')[0].trim() !== mime.split(';')[0].trim()) throw Error('MIME mismatch');
      const reader = response.body.getReader();
      const chunks = []; let length = 0;
      while (true) {
        const part = await reader.read(); if (part.done) break;
        length += part.value.byteLength;
        if (length > maximum) { await reader.cancel(); throw Error('oversized'); }
        chunks.push(part.value);
      }
      const result = new Uint8Array(length); let offset = 0;
      for (const chunk of chunks) { result.set(chunk, offset); offset += chunk.length; }
      return result;
    } finally { clearTimeout(timer); }
  }
  const json = value => JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(value));
  const hex = value => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
  const id = value => typeof value === 'string' && /^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/.test(value);
  async function status() {
    const s = json(await bytes('/__regen/status.json', 262144, 'application/json'));
    const fields = ['format','launch_id','build_epoch','attempt_sequence','event_sequence','latest_attempt','diagnostic','last_installed','disposable','source_sha256'].sort().join();
    if (Object.keys(s).sort().join() !== fields || s.format !== 'regen.disposable-view-status/1' || !s.disposable || !id(s.launch_id) || !id(s.build_epoch) || !Number.isSafeInteger(s.event_sequence) || !Number.isSafeInteger(s.attempt_sequence) || s.event_sequence < 0 || s.attempt_sequence < 0) throw Error('invalid status');
    if (!Array.isArray(s.source_sha256) || s.source_sha256.length > 256 || s.source_sha256.some(v => !hex(v))) throw Error('invalid source bindings');
    return s;
  }
  async function poll() {
    try {
      const s = await status();
      const epoch = `${s.launch_id}/${s.build_epoch}`;
      if (anchor && anchor !== epoch) throw Error('producer restarted; reload manually');
      anchor = epoch;
      if (s.event_sequence < sequence) throw Error('out-of-order status');
      const statusIdentity = JSON.stringify(s);
      if (s.event_sequence === sequence && lastStatus !== statusIdentity) throw Error('same event changed');
      if (s.event_sequence > sequence) { sequence = s.event_sequence; lastAdvance = performance.now(); lastStatus = statusIdentity; }
      if (s.latest_attempt !== 'installed' || !s.last_installed) {
        notice.textContent = 'View is stale: build unavailable, in progress or not admitted. Keeping this page.';
      } else {
        const g = s.last_installed;
        if (!id(g.build_id) || !hex(g.descriptor_sha256) || !hex(g.inventory_sha256) || typeof g.entry !== 'string' || !g.entry.startsWith(`/g/${g.build_id}/`)) throw Error('invalid generation');
        if (Object.keys(g).sort().join() !== ['build_id','descriptor_sha256','inventory_sha256','entry','source_sha256'].sort().join()) throw Error('invalid installed fields');
        if (g.build_id === current && currentDescriptor && currentDescriptor !== g.descriptor_sha256) throw Error('installed identity changed');
        if (g.build_id === current) currentDescriptor = g.descriptor_sha256;
        if (g.build_id !== current) {
          const raw = await bytes(`/g/${g.build_id}/descriptor.json`, 262144, 'application/json');
          if (await digest(raw) !== g.descriptor_sha256) throw Error('descriptor mismatch');
          const d = json(raw);
          if (Object.keys(d).sort().join() !== ['format','build_id','inventory_sha256','resources'].sort().join() || d.format !== 'regen.disposable-generation/1' || d.build_id !== g.build_id || d.inventory_sha256 !== g.inventory_sha256 || !Array.isArray(d.resources) || !d.resources.length || d.resources.length > 256) throw Error('invalid descriptor');
          let total = 0; const paths = new Set();
          for (const r of d.resources) {
            if (Object.keys(r).sort().join() !== ['path','media_type','bytes','sha256'].sort().join() || typeof r.path !== 'string' || r.path.length > 512 || r.path.endsWith('.map') || r.path.split('/').some(p => !/^[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(p)) || paths.has(r.path) || !Number.isSafeInteger(r.bytes) || r.bytes < 0 || !hex(r.sha256)) throw Error('invalid resource');
            if (typeof r.media_type !== 'string' || r.media_type.length > 128) throw Error('invalid MIME');
            paths.add(r.path); total += r.bytes;
            if (total > 8388608) throw Error('resource quota');
            const resource = await bytes(`/g/${g.build_id}/${r.path}`, r.bytes, r.media_type);
            if (resource.length !== r.bytes || await digest(resource) !== r.sha256) throw Error('resource mismatch');
          }
          if (!paths.has(g.entry.slice(`/g/${g.build_id}/`.length))) throw Error('missing entry');
          const again = await status();
          if (again.latest_attempt !== 'installed' || again.launch_id !== s.launch_id || again.build_epoch !== s.build_epoch || again.event_sequence !== s.event_sequence || again.last_installed?.descriptor_sha256 !== g.descriptor_sha256) throw Error('generation changed');
          if (scroll) { try { sessionStorage.setItem(key, JSON.stringify({ path: g.entry, y: Math.max(0, Math.min(scrollY, 1000000)) })); } catch { /* denied */ } }
          location.replace(g.entry); return;
        }
        notice.textContent = performance.now() - lastAdvance > 15000 ? 'Showing the last installed view. Producer freshness is unconfirmed.' : 'Showing the last verified installed view.';
      }
    } catch {
      notice.textContent = 'View is stale: refresh could not be verified. Keeping this page; reload manually after a producer restart.';
    }
    setTimeout(poll, document.hidden ? 5000 : 1000);
  }
  poll();
})();
