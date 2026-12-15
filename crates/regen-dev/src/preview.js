// SPDX-License-Identifier: Apache-2.0
// A read-only transport shell. It never patches generated documents or requests builds.
(() => {
  const state = document.getElementById('state');
  const open = document.getElementById('open');
  const empty = document.getElementById('empty');
  const diagnostic = document.getElementById('diagnostic');
  const options = { cache: 'no-store', mode: 'same-origin', redirect: 'error', credentials: 'omit' };
  const id = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
  let session, livePrefix, installed, frame, missing, timer, request;
  let stopped = false;

  function message(kind, value) {
    document.body.dataset.state = kind;
    if (state.textContent !== value) state.textContent = value;
  }

  function stop(kind, value) {
    stopped = true;
    open.hidden = true;
    message(kind, value);
  }

  function entryUrl(path, build) {
    if (typeof path !== 'string' || path.length > (livePrefix ? 4097 : 768)
        || !path.startsWith(`/g/${build}/`) || /[?#%\\]/.test(path)) {
      throw new Error('Invalid generation entry');
    }
    const url = new URL(path, location.origin);
    if (url.origin !== location.origin || url.pathname !== path) throw new Error('Invalid generation URL');
    return url;
  }

  async function status(signal) {
    const response = await fetch('/__regen/status.json', { ...options, signal });
    const length = Number(response.headers.get('Content-Length'));
    if (!response.ok || !Number.isSafeInteger(length) || length < 1 || length > 262144) {
      throw new Error('Native status unavailable');
    }
    const value = await response.json();
    const managed = value.format === 'regen.service-status/1' && value.kind === 'development';
    const launch = managed ? value.session_id : value.launch_id;
    const epoch = managed ? launch : value.build_epoch;
    if ((!managed && value.format !== 'regen.disposable-view-status/1')
        || typeof launch !== 'string' || !id.test(launch) || typeof epoch !== 'string' || !id.test(epoch)) {
      throw new Error('Unknown native session');
    }
    const identity = `${value.format}:${launch}:${epoch}`;
    if (session && session !== identity) {
      stop('disconnected', 'Preview session changed. Reopen the URL printed by the CLI.');
      return;
    }
    session = identity;
    livePrefix = managed ? `/__regen/preview/${launch}/` : null;
    if (diagnostic.textContent !== value.diagnostic) diagnostic.textContent = value.diagnostic;
    if (value.latest_attempt === 'uncertain') {
      stop('uncertain', 'Installation or publication is uncertain. Check the CLI recovery record before continuing.');
      return;
    }
    const next = value.last_installed;
    if (!next && (installed || value.latest_attempt === 'installed')) throw new Error('Missing installed build');
    if (next) {
      if (typeof next.build_id !== 'string' || !id.test(next.build_id)
          || !/^[0-9a-f]{64}$/.test(next.inventory_sha256)
          || (managed && (next.build_id !== value.generation || next.build_id !== value.last_good
              || !next.build_id.startsWith(`${launch}-`)))) throw new Error('Invalid generation');
      entryUrl(next.entry, next.build_id);
      if (installed?.build_id === next.build_id && !sameBuild(installed, next)) {
        stop('disconnected', 'The displayed build identity changed. Reopen the URL printed by the CLI.');
        return;
      }
    }
    return value;
  }

  function sameBuild(a, b) {
    return a.build_id === b?.build_id && a.entry === b.entry
      && a.inventory_sha256 === b.inventory_sha256 && a.descriptor_sha256 === b.descriptor_sha256;
  }

  function pageUrl(element, build) {
    const url = new URL(element.contentWindow.location.href);
    if (url.origin !== location.origin || url.search || url.hash.length > 512) {
      throw new Error('Unexpected page location');
    }
    entryUrl(url.pathname, build);
    return url;
  }

  function usable(element) {
    const navigation = element.contentWindow.performance.getEntriesByType('navigation')[0];
    return element.contentDocument?.contentType === 'text/html' && !(navigation?.responseStatus >= 400);
  }

  function syncPage() {
    if (stopped || !frame) return;
    const page = pageUrl(frame, installed.build_id);
    if (!usable(frame)) throw new Error('Generated page unavailable');
    if (page.href !== missing) missing = null;
    if (open.href !== page.href) open.href = page.href;
    open.hidden = false;
    if (livePrefix) {
      const route = page.pathname.slice(`/g/${installed.build_id}/`.length);
      const target = page.pathname === installed.entry && !page.hash ? '/' : livePrefix + route + page.hash;
      if (location.pathname + location.hash !== target) history.replaceState(null, '', target);
    }
  }

  // Keep the live frame on a generated page. A source or an external link
  // belongs in its own tab; do not rewrite the document or its anchor tags.
  function openResource(event) {
    if (!event.isTrusted || event.defaultPrevented || event.button || event.ctrlKey || event.altKey
        || event.metaKey || event.shiftKey) return;
    const link = event.target.closest?.('a[href]');
    if (!link || link.hasAttribute('download') || (link.target && link.target !== '_self')) return;
    const url = new URL(link.getAttribute('href'), link.baseURI);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return;
    if (url.origin === location.origin && url.pathname.startsWith(`/g/${installed.build_id}/`)
        && !url.search && (url.pathname.endsWith('/') || url.pathname.endsWith('.html'))) return;
    event.preventDefault();
    window.open(url.href, '_blank', 'noopener,noreferrer');
  }

  function observePage() {
    frame.contentWindow.addEventListener('hashchange', navigated);
    if (livePrefix) frame.contentDocument.addEventListener('click', openResource);
  }

  function navigated(event) {
    try {
      syncPage();
      if (event.type === 'load') observePage();
    } catch {
      // A script or a non-HTML navigation can still leave the generated tree.
      // The shell URL retains the last readable page for the next poll.
      frame?.remove();
      frame = null;
      open.hidden = true;
      message('disconnected', 'This page is unavailable. Returning to the preview.');
    }
  }

  async function destination(next, previous, signal) {
    let path = next.entry;
    if (previous) {
      path = `/g/${next.build_id}/` + previous.pathname.slice(`/g/${installed.build_id}/`.length);
    } else if (livePrefix && location.pathname !== '/') {
      if (!location.pathname.startsWith(livePrefix)) throw new Error('Wrong preview session');
      const route = location.pathname.slice(livePrefix.length);
      if (route) path = `/g/${next.build_id}/` + route;
    }
    if (livePrefix && path.endsWith('/')) path += 'index.html';
    let url = entryUrl(path, next.build_id);
    const head = { ...options, method: 'HEAD', signal };
    let response = await fetch(url, head);
    const removed = response.status === 404 && path !== next.entry;
    if (removed) {
      url = entryUrl(next.entry, next.build_id);
      response = await fetch(url, head);
    }
    if (!response.ok || response.headers.get('Content-Type')?.split(';')[0] !== 'text/html') {
      throw new Error('Installed page unavailable');
    }
    const fragment = previous ? previous.hash : location.hash;
    if (fragment.length > 512) throw new Error('Preview fragment too long');
    if (!removed) url.hash = fragment;
    return { url, removed };
  }

  // Load at the final viewport size, out of sight and out of the tab order.
  // An iframe load event alone also fires for HTTP errors and failed navigation.
  function load(candidate, url, signal) {
    return new Promise((resolve, reject) => {
      signal.throwIfAborted();
      signal.addEventListener('abort', () => reject(signal.reason), { once: true });
      candidate.addEventListener('load', () => {
        if (!candidate.contentDocument) reject(new Error('Frame unavailable'));
        else candidate.contentDocument.fonts.ready.then(resolve, reject);
      }, { once: true });
      candidate.title = 'Generated project preview';
      candidate.inert = true;
      candidate.src = url.href;
      empty.before(candidate);
    });
  }

  async function follow(next, signal) {
    const previous = frame && pageUrl(frame, installed.build_id);
    const source = frame?.contentDocument;
    const { url, removed } = await destination(next, previous, signal);
    const candidate = document.createElement('iframe');
    try {
      await load(candidate, url, signal);
      const latest = await status(signal);
      if (!latest || !sameBuild(next, latest.last_installed)) return;
      if (frame && (source !== frame.contentDocument || previous.href !== frame.contentWindow.location.href)) return;
      if (pageUrl(candidate, next.build_id).href !== url.href || !usable(candidate)) {
        throw new Error('The requested page did not load');
      }
      // Sample at handover: the reader may still be scrolling while assets load.
      if (frame && !removed) {
        const { scrollX, scrollY } = frame.contentWindow;
        candidate.contentWindow.scrollTo({ left: scrollX, top: scrollY, behavior: 'instant' });
      }
      const focused = frame && document.activeElement === frame;
      frame?.remove();
      frame = candidate;
      frame.id = 'preview';
      frame.inert = false;
      empty.hidden = true;
      installed = next;
      missing = removed ? url.href : null;
      document.getElementById('generation').textContent = next.build_id;
      document.getElementById('inventory').textContent = next.inventory_sha256;
      observePage();
      frame.addEventListener('load', navigated);
      if (focused) frame.focus({ preventScroll: true });
      return latest;
    } finally {
      if (candidate !== frame) candidate.remove();
    }
  }

  function describe(value, loading) {
    if (value.latest_attempt === 'failed') {
      const retained = !loading && installed ? ' Showing the last successful build.' : '';
      const fallback = missing ? ' The page is missing, so the preview shows the home page.' : '';
      message('failed', `Build failed.${retained}${fallback} Check the CLI, fix the source and save again.`);
    } else if (value.latest_attempt === 'cancelled') {
      message('disconnected', 'Build cancelled. Check the CLI before continuing.');
    } else if (loading) {
      message('started', 'Loading the latest successful build.');
    } else if (value.latest_attempt !== 'installed' || !installed) {
      const reading = missing ? 'The requested page is missing. Showing the home page.' : 'You can keep reading this version.';
      message('started', installed ? `Building. ${reading}` : 'Waiting for the first successful build.');
    } else if (missing) {
      message('missing', 'This build no longer has the requested page. Showing the preview home page.');
    } else {
      message('installed', value.diagnostic === 'installed_without_compaction'
        ? 'Current build. Preview does not compact HTML, CSS or JavaScript.'
        : 'Current build. Save a source file to update this preview.');
    }
  }

  async function poll() {
    if (stopped || request) return;
    clearTimeout(timer);
    const controller = new AbortController();
    request = controller;
    const deadline = setTimeout(() => controller.abort(), 15000);
    try {
      let value = await status(request.signal);
      if (!value) return;
      const next = value.last_installed;
      if (next && (!frame || next.build_id !== installed?.build_id)) {
        describe(value, true);
        value = await follow(next, request.signal);
        if (!value) return;
      }
      syncPage();
      describe(value, false);
    } catch {
      open.hidden = true;
      message('disconnected', 'Could not load the latest preview. Check the CLI. This tab will retry automatically.');
    } finally {
      clearTimeout(deadline);
      request = null;
      if (!stopped) timer = setTimeout(poll, document.hidden ? 2000 : 500);
    }
  }
  document.addEventListener('visibilitychange', () => { if (!document.hidden) poll(); });
  addEventListener('pagehide', () => { clearTimeout(timer); request?.abort(); });
  addEventListener('pageshow', event => { if (event.persisted) poll(); });
  poll();
})();
