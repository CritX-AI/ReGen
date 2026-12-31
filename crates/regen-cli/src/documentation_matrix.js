// SPDX-License-Identifier: Apache-2.0
// The native table and numbered notes stand alone. The explorer and top-layer
// tooltip share the table's accessible labels and descriptions.
for (const matrix of document.querySelectorAll('.regen-matrix')) {
  const frame = matrix.querySelector('.rgm-scroll');
  const table = frame?.querySelector('table');
  let current = table?.querySelector('td');
  if (!current || !table.tHead?.rows[0]) continue;
  function references(cell, attribute) {
    const ids = cell.getAttribute(attribute);
    return ids ? ids.split(/\s+/).map(id => document.getElementById(id)).filter(Boolean) : [];
  }
  if (references(current, 'aria-labelledby').length < 3) continue;
  const narrow = matchMedia('screen and (max-width: 52rem)');
  let active;
  // Let a host reader install its own explorer first, including on resize.
  const enhance = () => {
    if (narrow.matches) requestAnimationFrame(exploreMatrix);
  };
  narrow.addEventListener('change', enhance);
  enhance();

  if (!matrix.showPopover) continue;
  const [rows, columns] = table.tHead.rows[0].cells;
  const tip = document.createElement('div');
  tip.className = 'rgm-tip';
  tip.popover = 'manual';
  tip.setAttribute('role', 'tooltip');
  // An overflowing note must not add another Tab stop.
  tip.tabIndex = -1;
  frame.after(tip);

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

  function headerLabel(header) {
    const code = header.querySelector('code');
    return code ? literal(code) : header.textContent;
  }

  function copyContent(source, target) {
    for (const child of source.childNodes) {
      target.append(child.nodeName === 'CODE' ? literal(child) : child.textContent);
    }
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
      coordinate.append(`${label.textContent}: `, headerLabel(value));
      if (group) coordinate.append(` (${group.textContent})`);
      title.append(coordinate);
    }
    tip.replaceChildren(title);
    for (const source of [meaning, ...references(cell, 'aria-describedby')]) {
      const line = document.createElement('div');
      if (source === meaning && matrix.hasAttribute('data-symbols')) line.dataset.rgm = cell.dataset.rgm;
      copyContent(source, line);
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

  // Read the same bounded rows, columns, key and numbered notes as the table.
  function exploreMatrix() {
    hide();
    if (matrix.querySelector('.wr-rgm-mobile, .rgm-mobile')) return;
    const sources = [...table.querySelectorAll('tbody th[scope="row"]')].map(header => ({
      header,
      group: header.closest('tbody').querySelector('th[scope="rowgroup"]')?.textContent,
      cells: [...header.parentElement.querySelectorAll('td[data-rgm]')],
    }));
    const groups = [...table.tHead.querySelectorAll('th[scope="colgroup"]')]
      .flatMap(header => Array(header.colSpan).fill(header.textContent));
    const targets = [...table.tHead.querySelectorAll('th[scope="col"]')].map((header, i) => ({
      header, group: groups[i],
    }));
    if (!sources.length || !targets.length || sources.some(row => row.cells.length !== targets.length)) return;

    function element(tag, className, text) {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text) node.textContent = text;
      if (tag === 'button') node.type = 'button';
      return node;
    }

    const symbolic = matrix.hasAttribute('data-symbols');
    const labels = [...table.tHead.rows[0].cells].map(header => header.textContent);
    const routes = symbolic && labels[0] === 'Source' && labels[1] === 'Target'
      && matrix.querySelector('.rgm-key b[data-rgm="right"] + span')?.textContent === 'Direct'
      && matrix.querySelector('.rgm-key b[data-rgm="right-filled"] + span')?.textContent === 'Chain';
    const axes = routes ? ['Source format', 'Target format'] : labels;
    const explorer = element('div', 'rgm-mobile');
    explorer.setAttribute('role', 'group');
    explorer.setAttribute('aria-label', routes ? 'Format route explorer' : axes.join(' by '));
    const controls = element('div', 'rgm-controls');
    const label = element('label');
    const select = element('select', 'rgm-source');
    label.htmlFor = select.id = matrix.id + '-format';
    const direction = element('button', 'rgm-direction');
    controls.append(label, select, direction);
    explorer.append(controls);

    const filters = element('div', 'rgm-filters');
    const kinds = {
      Available: symbol => symbol !== 'dash',
      Direct: symbol => symbol === 'right',
      Chain: symbol => symbol === 'right-filled',
      All: () => true,
    };
    let filter = routes ? 'Available' : 'All';
    if (routes) {
      filters.setAttribute('role', 'group');
      filters.setAttribute('aria-label', 'Route kind');
      for (const name of Object.keys(kinds)) {
        const button = element('button', '', name);
        button.append(' ', element('span'));
        button.dataset.filter = name;
        button.addEventListener('click', () => {
          filter = name;
          render();
        });
        filters.append(button);
      }
      explorer.append(filters);
    }
    const status = element('div', 'rgm-status');
    status.setAttribute('role', 'status');
    const results = element('div', 'rgm-results');
    explorer.append(status, results);
    let reversed = false;

    function addResult(cell, selected, header, index) {
      const meaning = references(cell, 'aria-labelledby').at(-1);
      const kind = meaning?.textContent ?? cell.textContent;
      const item = element('button', 'rgm-item');
      const glyph = element('b', '', symbolic ? '' : cell.textContent);
      glyph.dataset.rgm = cell.dataset.rgm;
      glyph.setAttribute('aria-hidden', 'true');
      item.append(glyph, headerLabel(header), element('span', '', kind));

      const detail = element('div', 'rgm-detail');
      const [row, column] = reversed ? [header, selected] : [selected, header];
      detail.append(headerLabel(row), routes ? ' to ' : ', ', headerLabel(column), ', ', kind);
      const notes = element('ol');
      for (const source of references(cell, 'aria-describedby')) {
        if (!matrix.contains(source) || !source.matches('li, dd')) continue;
        const note = element('li');
        const number = source.id.match(/(\d+)$/);
        if (number) note.value = Number(number[1]);
        copyContent(source, note);
        notes.append(note);
      }
      if (notes.childElementCount) detail.append(notes);
      detail.id = `${matrix.id}-detail-${index}`;
      detail.hidden = true;
      item.setAttribute('aria-controls', detail.id);
      item.setAttribute('aria-expanded', 'false');
      item.addEventListener('click', () => {
        detail.hidden = !detail.hidden;
        item.setAttribute('aria-expanded', String(!detail.hidden));
      });
      results.append(item, detail);
    }

    function render() {
      const index = select.selectedIndex;
      const selected = (reversed ? targets : sources)[index];
      const formats = reversed ? sources : targets;
      const cells = reversed ? sources.map(row => row.cells[index]) : selected.cells;
      for (const button of filters.children) {
        const name = button.dataset.filter;
        button.lastElementChild.textContent = cells.filter(cell => kinds[name](cell.dataset.rgm)).length;
        button.setAttribute('aria-pressed', String(name === filter));
      }
      results.replaceChildren();
      let count = 0, group;
      formats.forEach((format, i) => {
        if (!kinds[filter](cells[i].dataset.rgm)) return;
        if (format.group && format.group !== group) {
          group = format.group;
          results.append(element('h3', 'rgm-group', group));
        }
        addResult(cells[i], selected.header, format.header, i);
        count++;
      });
      const axis = reversed ? 'source' : 'target';
      status.textContent = routes
        ? `${count} ${axis}${count === 1 ? '' : 's'} ${reversed ? 'to' : 'from'} ${select.value}`
        : `${count} ${count === 1 ? 'entry' : 'entries'} for ${select.value}`;
      if (!count) results.append('No matching routes. Choose another filter or format.');
    }

    function setAxis() {
      const [axis, next] = reversed ? [axes[1], axes[0]] : axes;
      label.textContent = axis;
      direction.textContent = routes ? (reversed ? 'To selected' : 'From selected') : 'Swap axis';
      direction.title = 'Switch to ' + next.toLowerCase();
      direction.setAttribute('aria-label', direction.textContent + '. ' + direction.title);
      const previous = select.value;
      select.replaceChildren();
      let parent = select;
      for (const {header, group} of reversed ? targets : sources) {
        if (group && parent.label !== group) {
          parent = element('optgroup');
          parent.label = group;
          select.append(parent);
        }
        const name = header.textContent;
        parent.append(new Option(name, name, false, name === previous));
      }
      render();
    }

    direction.addEventListener('click', () => {
      reversed = !reversed;
      setAxis();
    });
    select.addEventListener('change', render);
    setAxis();

    const toggle = element('button', 'rgm-table-toggle', 'Show full matrix table');
    frame.id ||= matrix.id + '-table';
    toggle.setAttribute('aria-controls', frame.id);
    toggle.setAttribute('aria-expanded', 'false');
    toggle.addEventListener('click', () => {
      const collapsed = matrix.toggleAttribute('data-rgm-mobile');
      toggle.setAttribute('aria-expanded', String(!collapsed));
      toggle.textContent = collapsed ? 'Show full matrix table' : 'Hide full matrix table';
    });
    explorer.append(toggle);
    frame.before(explorer);
    matrix.setAttribute('data-rgm-mobile', '');
  }
}
