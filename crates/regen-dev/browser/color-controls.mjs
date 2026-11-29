// SPDX-License-Identifier: Apache-2.0
// Input representation only. Palette derivation, rules and authored-state reduction
// remain with the selected native model; callbacks retain their application guards.
const hex = value => typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value);

export function colorInput(value, semanticId) {
  if (!hex(value)) throw new TypeError('A complete six-digit RGB color is required.');
  const input = document.createElement('input');
  input.type = 'color'; input.value = value;
  if (semanticId) input.dataset.semanticId = semanticId;
  return input;
}

export function rgbChannels(value) {
  if (!hex(value)) throw new TypeError('A complete six-digit RGB color is required.');
  return [1, 3, 5].map(start => Number.parseInt(value.slice(start, start + 2), 16));
}

export function paletteSelect(items, semanticId) {
  const select = document.createElement('select');
  if (semanticId) select.dataset.semanticId = semanticId;
  for (const { id, label } of items) {
    const option = document.createElement('option');
    option.value = id; option.textContent = label; select.append(option);
  }
  return select;
}

/** Native color picker plus an exact, editable hex representation. */
export function colorField(label, value, semanticId, onCommit) {
  const root = document.createElement('div'); root.className = 'color-field';
  const heading = document.createElement('label'); heading.textContent = label;
  const picker = colorInput(value, semanticId); picker.id = semanticId;
  heading.htmlFor = picker.id;
  const exact = document.createElement('input'); exact.type = 'text';
  exact.value = value.toUpperCase(); exact.maxLength = 7; exact.spellcheck = false;
  exact.autocomplete = 'off'; exact.setAttribute('aria-label', `${label}, hexadecimal RGB`);
  exact.dataset.semanticId = `${semanticId}-hex`;
  const controls = document.createElement('div'); controls.className = 'color-input-pair';
  controls.append(picker, exact); root.append(heading, controls);
  picker.addEventListener('input', () => {
    exact.value = picker.value.toUpperCase(); exact.setCustomValidity('');
    onCommit?.(exact.value);
  });
  exact.addEventListener('input', () => {
    exact.setCustomValidity(hex(exact.value) ? '' : 'Use # followed by six hexadecimal digits.');
    if (hex(exact.value)) { picker.value = exact.value; onCommit?.(exact.value.toUpperCase()); }
  });
  return { root, picker, exact, set(value) {
    if (!hex(value)) throw new TypeError('A complete six-digit RGB color is required.');
    picker.value = value; exact.value = value.toUpperCase(); exact.setCustomValidity('');
  } };
}
