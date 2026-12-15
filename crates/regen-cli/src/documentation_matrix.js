// SPDX-License-Identifier: Apache-2.0
// The native table and numbered notes stand alone. Project their accessible
// labels and descriptions into one top-layer view, outside the scroll clip.
for (const matrix of document.querySelectorAll('.regen-matrix')) {
  const frame = matrix.querySelector('.rgm-scroll');
  const table = frame.querySelector('table');
  let current = table.querySelector('td');
  function references(cell, attribute) {
    const ids = cell.getAttribute(attribute);
    return ids ? ids.split(/\s+/).map(id => document.getElementById(id)).filter(Boolean) : [];
  }
  if (!matrix.showPopover || references(current, 'aria-labelledby').length < 3) continue;
  const [rows, columns] = table.tHead.rows[0].cells;
  const tip = document.createElement('div');
  tip.className = 'rgm-tip';
  tip.popover = 'manual';
  tip.setAttribute('role', 'tooltip');
  // An overflowing note must not add another Tab stop.
  tip.tabIndex = -1;
  frame.after(tip);
  let active;

  function hide() {
    if (!active) return;
    active.removeAttribute('data-detail');
    active = null;
    tip.hidePopover();
  }

  function place() {
    if (!active) return;
    const cell = active.getBoundingClientRect();
    const axes = rows.getBoundingClientRect();
    const bounds = frame.getBoundingClientRect();
    const width = document.documentElement.clientWidth;
    const height = document.documentElement.clientHeight;
    if (cell.right <= Math.max(axes.right, 0) || cell.left >= Math.min(bounds.right, width)
        || cell.bottom <= Math.max(axes.bottom, 0) || cell.top >= Math.min(bounds.bottom, height)) {
      hide();
      return;
    }
    const below = height - cell.bottom >= cell.top;
    tip.style.maxHeight = `${(below ? height - cell.bottom : cell.top) - 8}px`;
    const left = cell.left + (cell.width - tip.offsetWidth) / 2;
    tip.style.left = `${Math.max(8, Math.min(left, width - tip.offsetWidth - 8))}px`;
    tip.style.top = `${below ? cell.bottom : cell.top - tip.offsetHeight}px`;
  }

  // Project only text and code, never IDs or source-inspection attributes.
  function literal(source) {
    const code = document.createElement('code');
    code.textContent = source.textContent;
    return code;
  }

  function show(cell) {
    if (cell === active) return;
    active?.removeAttribute('data-detail');
    active = cell;
    cell.setAttribute('data-detail', '');
    const labels = references(cell, 'aria-labelledby');
    const meaning = labels.pop();
    const title = document.createElement('strong');
    for (const [label, axis] of [[rows, 'row'], [columns, 'col']]) {
      const coordinate = document.createElement('span');
      const value = labels.find(el => el.scope === axis);
      const group = labels.find(el => el.scope === `${axis}group`);
      coordinate.append(`${label.textContent}: `);
      const code = value.querySelector('code');
      coordinate.append(code ? literal(code) : value.textContent);
      if (group) coordinate.append(` (${group.textContent})`);
      title.append(coordinate);
    }
    tip.replaceChildren(title);
    for (const source of [meaning, ...references(cell, 'aria-describedby')]) {
      const line = document.createElement('div');
      if (source === meaning && matrix.hasAttribute('data-symbols')) line.dataset.rgm = cell.dataset.rgm;
      for (const child of source.childNodes) {
        line.append(child.nodeName === 'CODE' ? literal(child) : child.textContent);
      }
      tip.append(line);
    }
    tip.scrollTop = 0;
    if (!tip.matches(':popover-open')) tip.showPopover();
    place();
  }

  // Rove one Tab stop. Reserve the sticky axes when revealing a cell.
  function reveal() {
    frame.style.scrollPadding = `${rows.offsetHeight}px 0 0 ${rows.offsetWidth}px`;
    current.scrollIntoView({block: 'nearest', inline: 'nearest', behavior: 'instant'});
  }

  frame.tabIndex = -1;
  current.tabIndex = 0;
  frame.addEventListener('focusin', ({target}) => {
    if (!target.matches('td')) return;
    current.tabIndex = -1;
    current = target;
    current.tabIndex = 0;
    if (current.matches(':focus-visible')) reveal();
    show(current);
  });
  document.addEventListener('focusin', ({target}) => {
    if (active && !frame.contains(target) && !tip.contains(target)) hide();
  });
  frame.addEventListener('keydown', event => {
    if (event.target !== current || event.altKey || event.metaKey) return;
    // A row-spanning header is a DOM sibling only in its group's first row.
    const row = current.parentNode;
    const first = row.querySelector('td').cellIndex;
    let r = row.rowIndex, c = current.cellIndex - first;
    switch (event.key) {
      case 'ArrowUp': r--; break;
      case 'ArrowDown': r++; break;
      case 'ArrowLeft': c--; break;
      case 'ArrowRight': c++; break;
      case 'Home': if (event.ctrlKey) r = table.tHead.rows.length; c = 0; break;
      case 'End': if (event.ctrlKey) r = table.rows.length - 1; c = row.cells.length - first - 1; break;
      case 'Enter': case ' ': reveal(); show(current); break;
      default: return;
    }
    event.preventDefault();
    const next = table.rows[r]?.querySelectorAll('td')[c];
    if (next) {
      next.tabIndex = 0;
      next.focus({preventScroll: true});
    }
  });
  // Keyboard scrolling can move another cell under a stationary mouse.
  // Only actual pointer movement should override focus or reopen a dismissed tip.
  frame.addEventListener('pointermove', ({target, pointerType}) => {
    if (pointerType !== 'touch' && target.matches('td')) show(target);
  });
  frame.addEventListener('click', ({target}) => {
    if (!target.matches('td')) return;
    target.tabIndex = 0;
    target.focus({preventScroll: true});
    show(target);
  });
  matrix.addEventListener('pointerout', ({relatedTarget, pointerType}) => {
    if (!active || pointerType === 'touch' || tip.contains(relatedTarget)
        || (frame.contains(relatedTarget) && relatedTarget.matches('td'))) return;
    if (current.matches(':focus-visible')) show(current);
    else hide();
  });
  document.addEventListener('pointerdown', ({target}) => {
    if (!tip.contains(target) && target !== active) hide();
  });
  document.addEventListener('keydown', event => { if (event.key === 'Escape') hide(); });
  document.addEventListener('scroll', place, true);
  window.addEventListener('resize', place);
}
