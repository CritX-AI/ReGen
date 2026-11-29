// SPDX-License-Identifier: Apache-2.0
// A read-only transport shell. It never patches generated documents or requests builds.
(() => {
  const frame = document.getElementById('preview');
  const state = document.getElementById('state');
  const open = document.getElementById('open');
  let launch = null, epoch = null, installed = null, stopped = false, timer = null;
  const message = (kind, value) => { document.body.dataset.state = kind; state.textContent = value; };
  const entryUrl = value => {
    if (typeof value !== 'string' || value.length > 768 || !value.startsWith('/g/') || /[?#%\\]/.test(value)) throw new Error('Invalid generation entry');
    const url = new URL(value, location.origin);
    if (url.origin !== location.origin || url.pathname !== value) throw new Error('Invalid generation entry');
    return url;
  };
  async function currentPage(next, signal) {
    const fallback = entryUrl(next.entry);
    let selected = fallback, fragment = '';
    if (installed) {
      let current = null;
      try { current = new URL(frame.contentWindow.location.href); } catch {}
      const oldPrefix = `/g/${installed.build_id}/`;
      if (current && current.origin === location.origin && current.pathname.startsWith(oldPrefix)) {
        selected = entryUrl(`/g/${next.build_id}/${current.pathname.slice(oldPrefix.length)}`);
        if (current.hash.length <= 512) fragment = current.hash;
      }
    }
    const options = { method: 'HEAD', cache: 'no-store', redirect: 'error', credentials: 'omit', signal };
    let response = await fetch(selected, options);
    if (response.status === 404 && selected.pathname !== fallback.pathname) {
      selected = fallback; fragment = '';
      response = await fetch(selected, options);
    }
    if (!response.ok) throw new Error('Installed entry unavailable');
    selected.hash = fragment;
    return selected;
  }
  async function poll() {
    if (stopped) return;
    if (document.hidden) { timer = setTimeout(poll, 750); return; }
    const controller = new AbortController();
    const deadline = setTimeout(() => controller.abort(), 6000);
    try {
      const response = await fetch('/__regen/status.json', { cache: 'no-store', redirect: 'error', credentials: 'omit', signal: controller.signal });
      if (!response.ok) throw new Error('Native view unavailable');
      const length = Number(response.headers.get('Content-Length'));
      if (!Number.isSafeInteger(length) || length < 1 || length > 262144) throw new Error('Native status bound');
      const payload = await response.json();
      const status = payload.format === 'regen.service-status/1' && payload.kind === 'development'
        ? { ...payload, format: 'regen.disposable-view-status/1', launch_id: payload.session_id, build_epoch: payload.session_id }
        : payload;
      if (status.format !== 'regen.disposable-view-status/1' || typeof status.launch_id !== 'string' || typeof status.build_epoch !== 'string') throw new Error('Unknown native status');
      if (launch === null) { launch = status.launch_id; epoch = status.build_epoch; }
      if (launch !== status.launch_id || epoch !== status.build_epoch) {
        stopped = true;
        message('disconnected', 'Preview session changed. Reopen the URL printed by your CLI; this page will not adopt another session.');
        open.hidden = true;
        return;
      }
      document.getElementById('diagnostic').textContent = status.diagnostic;
      if (status.latest_attempt === 'uncertain') {
        message('uncertain', 'Installation or publication is uncertain. Inspect the CLI recovery record before continuing.');
        open.hidden = true;
        stopped = true;
        return;
      }
      const next = status.last_installed;
      if (next && (!installed || installed.build_id !== next.build_id) && status.latest_attempt === 'installed') {
        if (!/^[A-Za-z0-9._-]+$/.test(next.build_id)) throw new Error('Invalid generation identity');
        const selected = await currentPage(next, controller.signal);
        frame.src = selected.href;
        frame.hidden = false;
        document.getElementById('empty').hidden = true;
        open.href = selected.href;
        open.hidden = false;
        installed = next;
        document.getElementById('generation').textContent = next.build_id;
        document.getElementById('inventory').textContent = next.inventory_sha256;
      }
      if (status.latest_attempt === 'failed') message('failed', installed ? 'Build failed. The last successful preview is retained; fix the source and save again.' : 'Build failed. Inspect the CLI diagnostic and fix the source.');
      else if (status.latest_attempt === 'installed') message('installed', 'Current build. Save a source file to update this preview.');
      else if (status.latest_attempt === 'cancelled') message('disconnected', 'Build cancelled. The last successful preview is retained.');
      else message('started', installed ? 'Building. The last successful preview remains visible.' : 'Waiting for the first successful build.');
    } catch {
      message('disconnected', 'Preview connection unavailable. The displayed page is retained; check the CLI before continuing.');
    } finally {
      clearTimeout(deadline);
      if (!stopped) timer = setTimeout(poll, 500);
    }
  }
  addEventListener('pagehide', () => { stopped = true; clearTimeout(timer); });
  poll();
})();
