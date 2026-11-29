// SPDX-License-Identifier: Apache-2.0
// The native links remain the text-only route. With script, read the same
// ledger entry in the figure without following its fragment through the page.
for (const figure of document.querySelectorAll('[data-ledger-figure]')) {
  const panel = document.createElement('section'), close = document.createElement('button'), body = document.createElement('div');
  panel.hidden = true; panel.setAttribute('aria-label', 'Selected record'); close.type = 'button'; close.textContent = 'Close';
  panel.append(close, body); figure.append(panel);
  const track = figure.querySelector('.diagram-track'), first = track?.querySelector('svg a');
  if (first && track.scrollWidth > track.clientWidth) {
    track.scrollLeft = first.getBoundingClientRect().left - track.getBoundingClientRect().left - 12;
  }
  let origin;
  function dismiss() { panel.hidden = true; body.replaceChildren(); origin?.removeAttribute('aria-current'); origin?.focus({preventScroll:true}); }
  close.addEventListener('click', dismiss);
  figure.addEventListener('keydown', event => { if (event.key === 'Escape' && !panel.hidden) { event.preventDefault(); dismiss(); } });
  figure.addEventListener('click', event => {
    const link = event.target.closest('a'); if (!link || event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const id = link.getAttribute('href').split('#')[1], record = document.getElementById(id);
    if (!record?.matches('.occurrences > li,.edges > li,.packet')) return;
    event.preventDefault();
    if (!panel.contains(link)) { origin?.removeAttribute('aria-current'); origin = link; origin.setAttribute('aria-current','true'); }
    body.replaceChildren(...Array.from(record.children, child => child.cloneNode(true)));
    for (const item of body.querySelectorAll('[id]')) item.removeAttribute('id');
    panel.hidden = false; panel.scrollTop = 0; close.focus({preventScroll:true});
  });
  // Supply the accessible name without a browser tooltip over the drawing.
  for (const title of figure.querySelectorAll('svg a > title,svg path > title,svg g > title')) {
    title.parentElement.setAttribute('aria-label',title.textContent); title.remove();
  }
}
