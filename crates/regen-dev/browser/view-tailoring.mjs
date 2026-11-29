// SPDX-License-Identifier: Apache-2.0
/** Presentation-only filtering, density, detail visibility and native chapter navigation.
 * No storage, network, model commands, tab ownership or replacement of item DOM.
 * Each scope emits a bubbling `viewtailoring:change` CustomEvent with a state copy.
 */
export function mountViewTailoring(root = document, { initial = {}, onChange } = {}) {
  const document = root.ownerDocument || root;
  const window = document.defaultView;
  const scope = root.matches?.('[data-view-scope]') ? root : root.querySelector('[data-view-scope]') || root;
  const query = (selector) => [...scope.querySelectorAll(selector)];
  const filterControl = scope.querySelector('[data-view-filter]');
  const densityControl = scope.querySelector('[data-view-density]');
  const detailsControl = scope.querySelector('[data-view-details]');
  const state = {
    filter: initial.filter ?? filterControl?.value ?? '',
    density: initial.density ?? densityControl?.value ?? 'comfortable',
    details: initial.details ?? detailsControl?.checked ?? true,
  };
  const listeners = [];
  let disposed = false;
  const listen = (element, type, handler) => {
    if (!element) return;
    element.addEventListener(type, handler);
    listeners.push(() => element.removeEventListener(type, handler));
  };
  const current = () => ({ ...state });
  const narrow = window?.matchMedia?.('(max-width: 800px)');
  const disclosures = [...root.querySelectorAll('details[data-view-disclosure]')];
  function adaptDisclosures() {
    for (const disclosure of disclosures) {
      const restoreFocus = narrow.matches && disclosure.contains(document.activeElement);
      disclosure.open = !narrow.matches;
      if (restoreFocus) disclosure.querySelector('summary')?.focus({ preventScroll: true });
    }
  }
  if (narrow && disclosures.length) {
    adaptDisclosures();
    listen(narrow, 'change', adaptDisclosures);
  }
  function navigate() {
    const hash = window?.location.hash;
    for (const link of root.querySelectorAll('[data-view-nav] a[href]')) {
      const destination = new URL(link.href, document.baseURI);
      const location = window?.location;
      const samePage = location && destination.origin === location.origin && destination.pathname === location.pathname && destination.search === location.search;
      if (samePage && destination.hash && destination.hash === hash) link.setAttribute('aria-current', 'location');
      else link.removeAttribute('aria-current');
    }
  }
  function refresh() {
    if (disposed) return;
    const terms = state.filter.trim().toLocaleLowerCase().split(/\s+/u).filter(Boolean);
    const items = query('[data-view-item]');
    let visible = 0;
    for (const item of items) {
      const text = (item.dataset.viewSearch ?? item.textContent).toLocaleLowerCase();
      item.hidden = !terms.every((term) => text.includes(term));
      if (!item.hidden) visible += 1;
    }
    for (const empty of query('[data-view-empty]')) empty.hidden = visible !== 0;
    for (const count of query('[data-view-count]')) count.textContent = `${visible} of ${items.length}`;
    for (const detail of query('[data-view-detail]')) detail.hidden = !state.details;
    scope.dataset.viewDensity = state.density;
    if (filterControl && filterControl.value !== state.filter) filterControl.value = state.filter;
    if (densityControl) densityControl.value = state.density;
    if (detailsControl) detailsControl.checked = state.details;
    navigate();
  }
  function setState(patch) {
    if (disposed) return;
    if ('filter' in patch) state.filter = String(patch.filter);
    if ('density' in patch) state.density = patch.density === 'compact' ? 'compact' : 'comfortable';
    if ('details' in patch) state.details = Boolean(patch.details);
    refresh();
    const detail = current();
    scope.dispatchEvent(new window.CustomEvent('viewtailoring:change', { bubbles: true, detail }));
    onChange?.(detail);
  }
  listen(filterControl, 'input', () => setState({ filter: filterControl.value }));
  listen(densityControl, 'change', () => setState({ density: densityControl.value }));
  listen(detailsControl, 'change', () => setState({ details: detailsControl.checked }));
  for (const reset of query('[data-view-reset]')) listen(reset, 'click', () => setState({ filter: '' }));
  listen(window, 'hashchange', navigate);
  refresh();
  return { get state() { return current(); }, refresh, setState, dispose() { disposed = true; for (const remove of listeners) remove(); } };
}
