// SPDX-License-Identifier: Apache-2.0
// Local orchestration and explicit file I/O only. Rust owns diagram validation, geometry and palette results.
import { LocalStudioModel } from './local-studio.mjs';
import { colorField, paletteSelect } from './color-controls.mjs';
import { InertPreview } from './crates/regen-dev/browser/preview.mjs';
import { assert, artifact, digest, strictPayload } from './crates/regen-state/browser/bundle.mjs';
const $ = id => document.getElementById(id);
// The reader's camera icons, so that the Studio's bar and a published figure use the same signs: unchanged
// Carbon Design System bodies (Apache-2.0), the same strings as regen_render::icons and its provenance record.
const CAMERA_GLYPHS = Object.freeze({
  'zoom--out': '<path d="M8 12H18V14H8z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>',
  'zoom--in': '<path d="M18 12 14 12 14 8 12 8 12 12 8 12 8 14 12 14 12 18 14 18 14 14 18 14 18 12z"/><path d="M21.4479,20A10.856,10.856,0,0,0,24,13,11,11,0,1,0,13,24a10.856,10.856,0,0,0,7-2.5521L27.5859,29,29,27.5859ZM13,22a9,9,0,1,1,9-9A9.01,9.01,0,0,1,13,22Z"/>',
  'fit-to-screen': '<path d="M22 16 24 16 24 8 16 8 16 10 22 10 22 16z"/><path d="M8 24 16 24 16 22 10 22 10 16 8 16 8 24z"/><path d="M26,28H6a2.0023,2.0023,0,0,1-2-2V6A2.0023,2.0023,0,0,1,6,4H26a2.0023,2.0023,0,0,1,2,2V26A2.0023,2.0023,0,0,1,26,28ZM6,6V26H26.0012L26,6Z"/>',
  'reset': '<path d="M18,28A12,12,0,1,0,6,16v6.2L2.4,18.6,1,20l6,6,6-6-1.4-1.4L8,22.2V16H8A10,10,0,1,1,18,26Z"/>',
});
const cameraGlyph = name => {
  const mark = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  for (const [attribute, value] of Object.entries({class:'rgd-glyph', 'data-carbon':name, viewBox:'0 0 32 32', width:20, height:20, fill:'currentColor', 'aria-hidden':'true', focusable:'false'})) mark.setAttribute(attribute, value);
  mark.innerHTML = CAMERA_GLYPHS[name]; return mark;
};
const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const copy = value => structuredClone(value);
let model, projection, draft, context, baseControl, overrideControl;
let busy = false, exclusive = false, invalid = false, rulesDirty = false, changed = false;
let paletteInvalid = false, sourceBaseline = '';
let pendingPalette = null, pendingContext = null, inputTimer = null, inputEpoch = 0;
let exportProduct = null, nativeProducts = null, animation = null;
let overrideDraftKey = null, sourceDirty = false, structureDirty = false, structureDraft = null;
let samples = [];
const tones = new Map();
const previewCameras = new Map();
let dockOpen = true;
let previewCamera = null, previewView = null, previewBook = null, previewSelectionKey = null;
let previewFocus = null;
let previewPick = null, pendingPreviewDetail = null, previewDetailOrigin = null, previewClick = null, previewDeepAt = -Infinity;
let viewTrail = [], pendingNavigation = null, projectedNavigation = null, navigationFocus = null, resetPath = false, motionContext = null;

function motion() {
  animation?.cancel(); animation = null;
  $('navigation-cue')?.remove();
  if (reduced.matches || document.hidden || !$('navigation-motion').checked) return;
  const surface = $('preview-frame').parentElement, world = projection.mapping.viewport;
  if (!surface.animate) return;
  const boxes = world.selection_boxes;
  const left = boxes.length ? Math.min(...boxes.map(box => box[0])) : 0;
  const top = boxes.length ? Math.min(...boxes.map(box => box[1])) : 0;
  const right = boxes.length ? Math.max(...boxes.map(box => box[0] + box[2])) : world.width * 100;
  const bottom = boxes.length ? Math.max(...boxes.map(box => box[1] + box[3])) : world.height * 100;
  const cue = document.createElement('div'); cue.id = 'navigation-cue';
  cue.className = 'studio-navigation-cue'; cue.setAttribute('aria-hidden', 'true');
  // A reader cue over native hundredth-pixel bounds; never diagram geometry or export content.
  Object.assign(cue.style, { left: `${left / world.width}%`, top: `${top / world.height}%`,
    width: `${(right - left) / world.width}%`, height: `${(bottom - top) / world.height}%` });
  surface.append(cue);
  animation = cue.animate([{ opacity: .8, outlineOffset: '5px' }, { opacity: 0, outlineOffset: '1px' }],
    { duration: 180, easing: 'cubic-bezier(.16,1,.3,1)' });
  const current = animation;
  const finish = () => { cue.remove(); if (animation === current) animation = null; };
  animation.onfinish = finish; animation.oncancel = finish;
}
function clearError() {
  invalid = paletteInvalid;
  if (!paletteInvalid) { $('error').hidden = true; $('error-text').textContent = ''; }
}
function fail(error, scope = 'general') {
  if (scope === 'palette') paletteInvalid = true;
  invalid = true; $('error-text').textContent = `${error?.message || error} Correct the input or restore the valid controls.`;
  $('error').hidden = false; syncAvailability();
}
function unapplied() { return sourceDirty || structureDirty || rulesDirty || overrideDraftKey !== null; }
function syncAvailability() {
  $('navigation-motion').disabled = reduced.matches;
  const ready = !!model && !!draft && !!exportProduct;
  const pending = busy || exclusive || !!pendingPalette || !!pendingContext || inputTimer !== null;
  $('palette-controls').disabled = !ready || exclusive;
  $('preview-controls').disabled = !ready || pending || invalid || unapplied();
  document.querySelectorAll('#preview-stage .rgv-options input,#preview-stage .rgv-options select,#preview-stage .rgv-close').forEach(input => { input.disabled = $('preview-controls').disabled; });
  for (const name of ['export-source', 'export-svg', 'export-html', 'export-palette', 'export-study']) $(name).disabled = !ready || pending || invalid || unapplied();
  for (const name of ['import-palette', 'import-diagram', 'import-study']) $(name).disabled = !ready || pending || paletteInvalid || unapplied();
  $('sample-controls').disabled = !ready || pending || invalid || unapplied() || !samples.length;
  $('replacement-confirmation').hidden = !changed;
  document.querySelectorAll('[data-open-sample]').forEach(button => { button.disabled = $('sample-controls').disabled || (changed && !$('confirm-replacement').checked); });
  document.querySelectorAll('#view-navigation button').forEach(button => { button.disabled = $('preview-controls').disabled; });
  $('structure-controls').disabled = !ready || pending || sourceDirty || (invalid && !structureDirty);
  $('source-controls').disabled = !ready || pending || structureDirty || (invalid && !sourceDirty);
  for (const name of ['apply-source', 'apply-structure']) $(name).disabled = pending || paletteInvalid || rulesDirty || overrideDraftKey !== null;
  $('restore-source').disabled = !sourceDirty || pending;
  $('restore-structure').disabled = !structureDirty || pending;
  $('discard-inputs').disabled = !ready || busy || exclusive;
  $('discard-inputs').hidden = !(invalid || unapplied());
  $('preview-state').hidden = !(invalid || unapplied());
  updateOverrideAvailability();
}
function setValue(element, value) { if (element.value !== String(value)) element.value = String(value); }
function options(element, choices, selected) {
  const expected = choices.map(choice => [choice.id, choice.label]);
  if (element.options.length !== expected.length || expected.some(([id, label], index) => element.options[index]?.value !== id || element.options[index]?.textContent !== label)) {
    const built = paletteSelect(choices);
    element.replaceChildren(...[...built.options]);
  }
  if (selected !== undefined) setValue(element, selected);
}
function chosenElement() { return context?.selection || null; }
function matchingOverride() {
  const selected = chosenElement();
  return selected && draft?.manual.find(item => item.view === context.view && item.target === selected.kind && item.id === selected.id);
}
function updateOverrideAvailability() {
  const selected = chosenElement(), ready = !!model && !exclusive && !!selected;
  $('apply-override').disabled = !ready;
  $('remove-override').disabled = !ready || !matchingOverride();
  const item = projection?.controls.elements.find(item => selected && item.kind === selected.kind && item.id === selected.id);
  $('override-target').textContent = item ? `${item.label}, ${item.kind}, ${item.id}` : 'No element selected.';
  if (overrideControl) { overrideControl.picker.disabled = !ready; overrideControl.exact.disabled = !ready; }
}
function overrideTargetKey() {
  const selected = chosenElement();
  return selected ? JSON.stringify([context.view, selected.kind, selected.id]) : null;
}
function modeOf(design) { return design.kind === 'harmony' ? design.scheme : design.kind; }
function currentBase(palette) {
  if (palette.design.kind === 'harmony') return palette.design.base;
  if (palette.design.kind === 'seeded') return palette.design.base[0];
  return palette.design.colors[0];
}
function integer(id) {
  const input = $(id), number = input.valueAsNumber;
  assert(input.checkValidity() && Number.isSafeInteger(number), `${input.closest('label')?.childNodes[0]?.textContent.trim() || id} needs a whole number within the displayed range.`);
  return number;
}
function updateDesignVisibility() {
  const kind = $('design-select').value;
  $('count-field').hidden = ['literal', 'seeded'].includes(kind);
  $('spread-field').hidden = !['analogous', 'split_complementary'].includes(kind);
  $('seed-fields').hidden = kind !== 'seeded';
  $('literal-fields').hidden = kind !== 'literal';
  for (const [field, controls] of [['count-field', ['color-count']], ['spread-field', ['color-spread']],
    ['seed-fields', ['palette-seed', 'seed-amplitude']], ['literal-fields', ['literal-colors']]]) {
    for (const id of controls) { $(id).disabled = $(field).hidden; $(id).required = !$(field).hidden; }
  }
  if (baseControl) baseControl.root.querySelector('label').textContent = kind === 'literal' ? 'First color' : 'Base color';
  $('mapping-hint').hidden = !['selection', 'vicinity'].includes($('color-by').value);
}
function marshalDesign(palette) {
  const kind = $('design-select').value;
  const base = baseControl.exact.value;
  assert(baseControl.exact.checkValidity() && /^#[0-9a-f]{6}$/i.test(base), 'Complete the six-digit base color.');
  if (kind === 'literal') return { kind: 'literal', colors: $('literal-colors').value.split(/\s+/).filter(Boolean) };
  if (kind === 'seeded') {
    const basis = palette.design.kind === 'seeded' ? [...palette.design.base]
      : palette.design.kind === 'literal' ? [...palette.design.colors] : projection.controls.swatches.map(item => item.color);
    basis[0] = base;
    return { kind: 'seeded', base: basis, seed: $('palette-seed').value, amplitude: integer('seed-amplitude') };
  }
  const spread = ['analogous', 'split_complementary'].includes(kind) ? integer('color-spread')
    : palette.design.kind === 'harmony' ? palette.design.spread : 0;
  return { kind: 'harmony', base, scheme: kind, count: integer('color-count'), spread };
}
function setTone(palette, slot, color) {
  const existing = palette.swatches.find(item => item.slot === slot);
  if (existing) existing.color = color;
  else palette.swatches.push({ slot, color, label: null });
}
function editPalette(change, delayed = true) {
  if (!model || !draft || exclusive) return;
  inputEpoch += 1; changed = true; $('confirm-replacement').checked = false;
  clearTimeout(inputTimer); inputTimer = null; pendingPalette = null;
  try {
    assert([...$('palette-controls').querySelectorAll('input,textarea,select')].every(input => input.checkValidity()),
      'Complete the highlighted input before applying another palette change.');
    const next = copy(draft); change(next); draft = next; paletteInvalid = false; clearError();
    if (delayed) inputTimer = setTimeout(() => { inputTimer = null; pendingPalette = copy(draft); drain(); }, 160);
    else { pendingPalette = copy(draft); drain(); }
    syncAvailability();
  } catch (error) { fail(error, 'palette'); }
}
function designChanged() {
  updateDesignVisibility();
  editPalette(palette => { palette.design = marshalDesign(palette); palette.tint = integer('color-tint'); });
}
function synchronizeControls() {
  const palette = draft, design = palette.design;
  setValue($('palette-title'), palette.title);
  options($('design-select'), projection.controls.schemes, modeOf(design));
  options($('color-by'), projection.controls.dimensions, palette.by);
  const base = currentBase(palette);
  if (!baseControl) {
    baseControl = colorField('Base color', base, 'base-tone', value => editPalette(next => {
      if ($('design-select').value === 'literal') {
        const colors = $('literal-colors').value.split(/\s+/).filter(Boolean); colors[0] = value;
        $('literal-colors').value = colors.join('\n'); next.design = { kind: 'literal', colors };
      } else next.design = marshalDesign(next);
    }));
    $('base-color').replaceChildren(baseControl.root);
  } else baseControl.set(base);
  setValue($('color-count'), design.count ?? projection.controls.swatches.length);
  setValue($('color-spread'), design.spread ?? 60);
  setValue($('color-tint'), palette.tint); $('tint-value').textContent = `${palette.tint}%`;
  if (design.kind === 'seeded') { setValue($('palette-seed'), design.seed); setValue($('seed-amplitude'), design.amplitude); }
  setValue($('literal-colors'), (design.kind === 'literal' ? design.colors : projection.controls.swatches.map(item => item.color)).join('\n'));
  if (!rulesDirty) setValue($('rules'), JSON.stringify(palette.rules, null, 2));
  if (!rulesDirty) $('rules').removeAttribute('aria-invalid');
  const paletteStrip = document.createDocumentFragment();
  const used = new Set();
  for (const swatch of projection.controls.swatches) {
    assert(/^#[0-9a-f]{6}$/i.test(swatch.color), 'Native swatch is not a literal RGB color.');
    const tile = document.createElement('span'); tile.style.backgroundColor = swatch.color;
    tile.title = `${swatch.label}: ${swatch.color}`; tile.setAttribute('aria-label', tile.title); paletteStrip.append(tile);
    used.add(swatch.slot);
    let control = tones.get(swatch.slot);
    if (!control) {
      control = colorField(swatch.label, swatch.color, `tone-${swatch.slot}`, value => editPalette(next => setTone(next, swatch.slot, value)));
      tones.set(swatch.slot, control); $('swatch-controls').append(control.root);
    } else { control.set(swatch.color); control.root.querySelector('label').textContent = swatch.label; }
  }
  for (const [slot, control] of tones) if (!used.has(slot)) { control.root.remove(); tones.delete(slot); }
  $('palette-strip').replaceChildren(paletteStrip);
  $('clear-swatches').disabled = palette.swatches.length === 0;
  const override = matchingOverride();
  const proposed = override?.paint.kind === 'color' ? override.paint.color
    : override?.paint.kind === 'slot' ? projection.controls.swatches.find(item => item.slot === override.paint.slot)?.color : base;
  if (overrideDraftKey !== null && overrideDraftKey !== overrideTargetKey()) overrideDraftKey = null;
  if (!overrideControl) {
    overrideControl = colorField('Override with', proposed || base, 'element-tone');
    overrideControl.root.addEventListener('input', () => {
      overrideDraftKey = overrideTargetKey();
      syncAvailability();
    });
    $('override-color').replaceChildren(overrideControl.root);
  } else if (overrideDraftKey === null) overrideControl.set(proposed || base);
  updateDesignVisibility(); updateOverrideAvailability();
}

const structureIds = ['view-title', 'view-description', 'view-size', 'view-direction', 'element-label', 'element-description', 'element-technical'];
function structureValues() { return Object.fromEntries(structureIds.map(id => [id, $(id).value])); }
function synchronizeSource() {
  const text = model.state.book_json;
  if (!sourceDirty) {
    setValue($('diagram-source'), text);
    sourceBaseline = $('diagram-source').value; // Textareas normalize CRLF; admitted source does not.
    $('diagram-source').removeAttribute('aria-invalid');
  }
  if (structureDirty) return;
  // Read admitted source, never a browser-derived projection or renderer default.
  const book = JSON.parse(text), view = book.views.find(item => item.id === context.view);
  const selected = context.selection;
  const element = selected ? (selected.kind === 'node' ? view.nodes : view.edges || []).find(item => item.id === selected.id) : null;
  const direction = ['architecture', 'flowchart', 'state_machine', 'tree'].includes(view.layout.kind);
  const snapshotEdge = selected?.kind === 'edge' && view.layout.kind === 'architecture_delta';
  setValue($('view-title'), view.title); setValue($('view-description'), view.description);
  setValue($('view-size'), view.size ?? 'doc_inline'); setValue($('view-direction'), view.layout.direction ?? 'down');
  $('direction-field').hidden = !direction;
  $('selected-fields').hidden = !element;
  $('element-label').closest('label').hidden = snapshotEdge;
  $('technical-field').hidden = selected?.kind !== 'node';
  setValue($('element-label'), element?.label ?? '');
  setValue($('element-description'), element?.description ?? '');
  setValue($('element-technical'), selected?.kind === 'node' ? element.technical ?? '' : '');
  $('structure-context').textContent = `${view.layout.kind}, ${view.id}${element ? `, ${selected.kind} ${element.id}` : '. Select an element to edit its text.'}${snapshotEdge ? ' Edit before/after relationship labels in full JSON.' : ''}`;
  structureDraft = { book, view, element, direction, snapshotEdge, values: structureValues() };
}
async function replaceBook(text, keepReading = false) {
  const previous = context;
  if (text === model.state.book_json) {
    if (!keepReading) {
      await model.projectContext({ format: 'regen.diagram-view/1', view: JSON.parse(text).root, selection: null, appearance: previous.appearance });
      resetPath = true;
    }
    return;
  }
  const admitted = strictPayload(encoder.encode(text), 262144);
  const view = keepReading && admitted.views.find(item => item.id === previous.view) || admitted.views.find(item => item.id === admitted.root);
  const selection = keepReading && previous.selection;
  const exists = selection && (selection.kind === 'node' ? view.nodes : view.edges || []).some(item => item.id === selection.id);
  await model.replaceBook(text, { format: 'regen.diagram-view/1', view: view.id, selection: exists ? selection : null,
    appearance: previous.appearance, ...(keepReading ? { presentation: previous.presentation } : {}) });
  resetPath = true;
}
async function applyBookDraft(fromFields) {
  if (!model || busy || exclusive || paletteInvalid || pendingPalette || pendingContext || inputTimer !== null || rulesDirty || overrideDraftKey !== null) return;
  if (!fromFields && !sourceDirty) return;
  exclusive = true; inputEpoch += 1; clearError(); syncAvailability();
  try {
    let text = $('diagram-source').value;
    if (fromFields) {
      const { book, view, element, direction, snapshotEdge, values } = structureDraft;
      const next = structureValues();
      if (JSON.stringify(next) === JSON.stringify(values)) {
        structureDirty = false; return;
      }
      const assign = (target, key, id) => { if (next[id] !== values[id]) target[key] = next[id]; };
      // Clone before marshalling so a refused draft never becomes the restoration baseline.
      const authored = copy(book), editedView = authored.views.find(item => item.id === view.id);
      assign(editedView, 'title', 'view-title'); assign(editedView, 'description', 'view-description'); assign(editedView, 'size', 'view-size');
      if (direction) assign(editedView.layout, 'direction', 'view-direction');
      if (element) {
        const editedElement = (context.selection.kind === 'node' ? editedView.nodes : editedView.edges).find(item => item.id === element.id);
        if (!snapshotEdge) assign(editedElement, 'label', 'element-label');
        assign(editedElement, 'description', 'element-description');
        if (context.selection.kind === 'node') assign(editedElement, 'technical', 'element-technical');
      }
      text = JSON.stringify(authored, null, 2) + '\n';
    }
    if (text !== model.state.book_json) {
      await replaceBook(text, true); changed = true; $('confirm-replacement').checked = false;
    }
    sourceDirty = false; structureDirty = false; await installProjection(model.projection);
  } catch (error) {
    if (!fromFields) $('diagram-source').setAttribute('aria-invalid', 'true');
    fail(error);
  } finally { exclusive = false; syncAvailability(); }
}
function admitSamples() {
  const manifest = model.manifest, seen = new Set();
  const kinds = new Set(['architecture','flowchart','state_machine','tree','high_level','data_flow','kanban','deployment','dependency_graph','uml_class','database_schema','architecture_delta','loop','exploded_axonometric']);
  const bound = ref => ref && Object.keys(ref).sort().join(',') === 'bytes,path,sha256'
    && Number.isSafeInteger(ref.bytes) && ref.bytes > 0 && ref.bytes <= 4194304
    && typeof ref.sha256 === 'string' && /^[a-f0-9]{64}$/.test(ref.sha256)
    && manifest.files.some(file => file.path === ref.path && file.bytes === ref.bytes && file.sha256 === ref.sha256);
  assert(Array.isArray(manifest.samples) && manifest.samples.length === 15, 'Finite packaged diagram gallery required.');
  for (const sample of manifest.samples) {
    assert(Object.keys(sample).sort().join(',') === 'bytes,description,id,kind,label,path,previews,sha256,view_count'
      && typeof sample.id === 'string' && /^[a-z0-9-]{1,80}$/.test(sample.id) && !seen.has(sample.id)
      && typeof sample.label === 'string' && sample.label.length > 0 && sample.label.length <= 300
      && typeof sample.description === 'string' && sample.description.length <= 4096
      && typeof sample.path === 'string' && /^examples\/(?:[a-z0-9-]+\/)?[a-z0-9-]+\.json$/.test(sample.path)
      && Number.isSafeInteger(sample.bytes) && sample.bytes > 0 && sample.bytes <= 262144
      && typeof sample.sha256 === 'string' && /^[a-f0-9]{64}$/.test(sample.sha256)
      && kinds.has(sample.kind) && Number.isSafeInteger(sample.view_count) && sample.view_count >= 1 && sample.view_count <= 32
      && sample.previews && Object.keys(sample.previews).sort().join(',') === 'dark,light'
      && ['light','dark'].every(appearance => bound(sample.previews[appearance]) && sample.previews[appearance].path === `previews/${sample.id}-${appearance}.svg`)
      && manifest.files.some(file => file.path === sample.path && file.bytes === sample.bytes && file.sha256 === sample.sha256), 'Invalid packaged example metadata or byte binding.');
    seen.add(sample.id);
  }
  const cards = [...document.querySelectorAll('[data-sample-card]')];
  assert(cards.length === manifest.samples.length, 'Complete server-assembled diagram gallery required.');
  for (const sample of manifest.samples) {
    const card = cards.find(card => card.dataset.sampleCard === sample.id);
    assert(card && card.querySelector('[data-open-sample]')?.dataset.openSample === sample.id
      && card.querySelector('img')?.getAttribute('src') === sample.previews.light.path
      && card.querySelector('source')?.getAttribute('srcset') === sample.previews.dark.path
      && card.querySelector('a[download]')?.getAttribute('href') === sample.path, 'Gallery markup must use bound native products.');
  }
  samples = manifest.samples;
  syncGalleryAppearance();
}
function syncGalleryAppearance() {
  document.querySelectorAll('[data-sample-card] source').forEach(source => {
    source.media = $('appearance').value === 'dark' ? 'all' : 'not all';
  });
}
function childView() {
  if (context?.selection?.kind !== 'node') return null;
  const book = JSON.parse(model.state.book_json), view = book.views.find(view => view.id === context.view);
  const child = view.nodes.find(node => node.id === context.selection.id)?.child;
  return book.views.find(view => view.id === child) || null;
}
function synchronizeNavigation() {
  const book = JSON.parse(model.state.book_json), child = childView();
  $('explore-child').hidden = !child;
  $('explore-child').textContent = child ? `Open ${child.title}` : 'Open child view';
  $('view-up').hidden = !viewTrail.length;
  $('view-up').textContent = viewTrail.length ? `Back to ${book.views.find(view => view.id === viewTrail.at(-1).view).title}` : 'Back to parent';
  const crumbs = [...viewTrail, context].map((frame, index) => {
    const item = document.createElement('li'), title = book.views.find(view => view.id === frame.view).title;
    if (index === viewTrail.length) {
      const current = document.createElement('span'); current.textContent = title; current.tabIndex = -1; current.setAttribute('aria-current', 'page'); item.append(current);
    } else {
      const button = document.createElement('button'); button.type = 'button'; button.textContent = title; button.dataset.viewAncestor = String(index);
      button.addEventListener('click', () => navigateAncestor(index)); item.append(button);
    }
    return item;
  });
  $('view-breadcrumbs').replaceChildren(...crumbs);
}
function canNavigate() {
  return model && !exclusive && !busy && !invalid && !unapplied() && inputTimer === null && !pendingPalette && !pendingContext;
}
function navigateContext(requested, trail, focus) {
  if (!canNavigate()) return;
  inputEpoch += 1;
  pendingContext = { ...requested, appearance: context.appearance };
  pendingNavigation = { trail, focus };
  drain(); syncAvailability();
}
function navigateAncestor(index) {
  if (!canNavigate() || !viewTrail[index]) return;
  navigateContext(viewTrail[index], viewTrail.slice(0, index), 'explore-child');
}
function exploreChild() {
  if (!canNavigate()) return;
  const child = childView(); if (!child) return;
  const parent = { ...copy(context), presentation: previewCamera.options() };
  const saved = previewCameras.get(child.id);
  navigateContext({ format: 'regen.diagram-view/1', view: child.id, selection: null,
    ...(saved ? { presentation: saved.options } : {}) }, [...viewTrail, parent], 'view-up');
}
function openPreviewDetail() {
  if (!pendingPreviewDetail || busy || exclusive) return;
  const requested = pendingPreviewDetail; pendingPreviewDetail = null;
  if (!canNavigate() || model.state.book_json !== requested.book || context.view !== requested.view
    || context.selection?.kind !== 'node' || context.selection.id !== requested.node) return;
  previewDeepAt=performance.now();previewClick=null;
  if (childView()) exploreChild();
  else {
    previewDetailOrigin = [scrollX,scrollY];
    $('preview-source-records').open = true;
    $('preview-source-records').querySelector('summary').focus();
  }
}
function requestPreviewDetail() {
  if (!previewPick || performance.now()-previewPick.time > 600 || performance.now()-previewDeepAt < 600) return false;
  pendingPreviewDetail = previewPick; openPreviewDetail(); return true;
}
async function sampleSource(sample) {
  const url = new URL(sample.path, new URL('./studio-manifest.json', location.href));
  assert(url.origin === location.origin, 'Diagram examples must be same-origin.');
  const response = await fetch(url, { credentials: 'omit', redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(10000) });
  const length = response.headers.get('content-length');
  assert(response.ok && length !== null && Number(length) === sample.bytes, 'Packaged example byte length mismatch.');
  const reader = response.body.getReader(), bytes = new Uint8Array(sample.bytes); let offset = 0;
  try {
    while (true) {
      const { done, value } = await reader.read(); if (done) break;
      assert(value.length <= bytes.length - offset, 'Packaged example exceeds its byte bound.');
      bytes.set(value, offset); offset += value.length;
    }
  } finally { await reader.cancel().catch(() => {}); }
  assert(offset === sample.bytes && await digest(bytes) === sample.sha256, 'Packaged example source identity mismatch.');
  return decoder.decode(bytes);
}
async function verifyProjection(next) {
  assert(next?.format === 'regen.diagram-studio-projection/1' && next.configuration?.palette
    && Array.isArray(next.products) && next.products.length === 3, 'Complete native palette projection required.');
  const resolved = new Map();
  for (const [id, value, mime] of [['diagram-palette-config', next.export_json, 'application/json'], ['diagram-palette-preview', next.preview_html, 'text/html'], ['diagram-palette-viewport', next.preview_svg, 'image/svg+xml']]) {
    assert(typeof value === 'string', 'Native product text required.');
    const ref = next.products.find(item => item.id === id); artifact(ref);
    const bytes = encoder.encode(value);
    assert(ref.media_type === mime && ref.bytes === bytes.length && await digest(bytes) === ref.sha256, 'Native palette product identity mismatch.');
    resolved.set(id, { artifact: ref, bytes });
  }
  const world = next.mapping?.viewport;
  assert(world && ['width','height'].every(key=>Number.isSafeInteger(world[key]) && world[key]>=160 && world[key]<=8192)
    && world.box_unit==='hundredth_px' && Array.isArray(world.targets) && world.targets.length<=21
    && Array.isArray(world.selection_boxes), 'Complete native viewport geometry required.');
  for(const boxes of [world.selection_boxes,...world.targets.map(target=>target.boxes)]){
    assert(Array.isArray(boxes) && boxes.length<=64 && boxes.every(box=>Array.isArray(box) && box.length===4
      && box.every(value=>Number.isSafeInteger(value) && value>=0) && box[0]+box[2]<=world.width*100 && box[1]+box[3]<=world.height*100), 'Native viewport bounds exceed its world.');
  }
  assert(world.targets.length===next.controls.elements.filter(element=>element.kind==='node').length
    && world.targets.every(target=>next.controls.elements.some(element=>element.kind==='node' && element.id===target.node)), 'Native viewport target population mismatch.');
  return resolved;
}
async function installProjection(next, epoch = inputEpoch) {
  const products = await verifyProjection(next);
  if (epoch !== inputEpoch || pendingPalette) return;
  const nextMotionContext = JSON.stringify([model.state.book_json, next.mapping.view, next.mapping.selection]);
  const cue = motionContext !== null && motionContext !== nextMotionContext;
  motionContext = nextMotionContext;
  if (resetPath || previewBook !== model.state.book_json) { viewTrail = []; projectedNavigation = null; resetPath = false; }
  const navigation = projectedNavigation; projectedNavigation = null;
  if (navigation) viewTrail = navigation.trail;
  const preview = InertPreview.diagramImage(products.get('diagram-palette-viewport')); preview.id = 'preview-frame';
  const sourcePreview = InertPreview.diagram(products.get('diagram-palette-preview'));
  sourcePreview.title = 'Complete native diagram preview and source records';
  projection = next; nativeProducts = products; exportProduct = products.get('diagram-palette-config');
  context = { format: 'regen.diagram-view/1', view: next.mapping.view,
    selection: next.mapping.selection, appearance: next.mapping.appearance };
  context.presentation = next.mapping.viewport.options;
  draft = copy(next.configuration.palette);
  const selectedView = next.controls.views.find(item => item.id === context.view);
  options($('view-select'), next.controls.views, context.view);
  options($('element-select'), [{ id: '', label: 'Whole view' }, ...next.controls.elements.map(item => ({ id: JSON.stringify({ kind: item.kind, id: item.id }), label: `${item.label}, ${item.kind}` }))], context.selection ? JSON.stringify(context.selection) : '');
  setValue($('appearance'), context.appearance); document.documentElement.dataset.theme = context.appearance;
  syncGalleryAppearance();
  const selected = next.controls.elements.find(item => context.selection && item.kind === context.selection.kind && item.id === context.selection.id);
  $('preview-context').textContent = selected ? `${selectedView?.label || context.view}, ${selected.label}` : selectedView?.label || context.view;
  $('mapping-record').textContent = JSON.stringify({ palette: next.mapping.palette_title, by: next.mapping.by,
    view: next.mapping.view, selection: next.mapping.selection, elements: next.mapping.elements,
    paints: next.mapping.paints, reasons: next.mapping.reasons, unmatched_manual: next.mapping.unmatched_manual }, null, 2);
  $('native-identity').textContent = JSON.stringify({ model: model.identity, authored_revision: next.revision,
    configuration: exportProduct.artifact, preview: products.get('diagram-palette-preview').artifact,
    viewport: products.get('diagram-palette-viewport').artifact, geometry: next.mapping.viewport }, null, 2);
  installCamera(preview, next, selected, selectedView, navigation?.pressed);
  $('preview-source').replaceChildren(sourcePreview);
  synchronizeControls(); synchronizeSource(); synchronizeNavigation();
  if (cue) motion();
  if (navigation?.focus) navigationFocus = navigation.focus;
}

function installCamera(preview, next, selected, selectedView, pressed) {
  const focusedOption = previewFocus?.option || document.activeElement?.dataset.rgvOption;
  const focusKind = previewFocus?.kind || (document.activeElement?.matches('.rgv-minimap') ? 'minimap' : document.activeElement?.id==='preview-camera' ? 'canvas' : null);
  previewFocus=null;
  const optionsOpen = !!$('preview-stage').querySelector('.rgv-options[open]');
  if(previewBook!==model.state.book_json){previewCameras.clear();previewBook=model.state.book_json;dockOpen=true;}
  else if(previewCamera) previewCameras.set(previewView,{camera:previewCamera.snapshot(),options:previewCamera.options(),selectionKey:previewSelectionKey});
  if(next.mapping.selection || next.mapping.view!==previewView)dockOpen=true;
  previewCamera?.destroy();
  const root = document.createElement('div'), host = document.createElement('div'), surface = document.createElement('div');
  host.className='studio-camera'; host.id='preview-camera'; surface.className='rgv-frame'; surface.append(preview);
  host.append(surface); root.append(host); $('preview-stage').replaceChildren(root);
  const native = next.mapping.viewport, px = boxes => boxes.map(box=>box.map(value=>value/100));
  surface.style.aspectRatio=`${native.width}/${native.height}`;
  const pane = document.createElement('section'); pane.className='studio-viewport-context'; pane.tabIndex=-1;
  const close = document.createElement('button'); pane.prepend(close);
  const toggleDock = open => {dockOpen=open; previewCamera.context(open);};
  close.addEventListener('click', () => {
    if(!next.mapping.selection){toggleDock(false);root.querySelector('.rgv-separator').focus({preventScroll:true});return;}
    dockOpen=true;
    previewFocus = {kind:'canvas'};
    $('element-select').value = '';
    readingChanged();
  });
  const targets = native.targets.map(target=>({node:target.node,boxes:px(target.boxes)}));
  const heading = document.createElement('h3'); heading.textContent=selected?.label || selectedView?.label || next.mapping.view; pane.append(heading);
  const book = JSON.parse(model.state.book_json), view = book.views.find(view=>view.id===next.mapping.view);
  $('preview-description').textContent = book.description;
  const selection = next.mapping.selection;
  const element = selection ? (selection.kind==='node' ? view.nodes : view.edges || []).find(item=>item.id===selection.id) : null;
  const description = document.createElement('p'); description.textContent=element?.description || (!selection ? view.description : '') || '';
  description.hidden=!description.textContent; pane.append(description);
  // The inspector's action reads as the reader's: Open and the child's title; a leaf keeps More detail for its record.
  const opens = childView(), full = document.createElement('button'); full.type='button'; full.textContent=opens ? `Open ${opens.title}` : 'More detail';
  full.addEventListener('click',()=>{
    if (childView()) exploreChild();
    else { previewDetailOrigin=[scrollX,scrollY];$('preview-source-records').open=true;$('preview-source-records').querySelector('summary').focus(); }
  }); pane.append(full);
  let mounting=true;
  previewView=next.mapping.view;
  previewCamera=window.RegenViewport.mount(host,{
    surface,world:[0,0,native.width,native.height],options:native.options,
    minimapImage:preview.nativeImageSource,pickSurface:true,fullScreen:false,controls:{ownBar:true,glyph:cameraGlyph},
    onOptions:options=>{pane.hidden=!options.inspector;if(!mounting){previewFocus={option:document.activeElement?.dataset.rgvOption};readingChanged(options);}},
    onPick:([x,y],_radius,origin)=>{
      if($('preview-controls').disabled)return false;
      const target=targets.find(target=>target.boxes.some(([left,top,width,height])=>x>=left && x<=left+width && y>=top && y<=top+height));
      if(!target)return false;
      previewPick=origin==='canvas' ? {book:model.state.book_json,view:next.mapping.view,node:target.node,time:performance.now()} : null;
      previewFocus={kind:origin};
      $('element-select').value=JSON.stringify({kind:'node',id:target.node});readingChanged(undefined,origin==='canvas');return true;
    }
  });
  mounting=false; previewCamera.inspect(pane, close, toggleDock);
  previewCamera.context(dockOpen);
  const saved=previewCameras.get(previewView);
  previewSelectionKey=JSON.stringify([next.mapping.selection,native.selection_boxes]);
  // A press on the preview selects what is under the pointer and keeps the reader's camera, as in a reader.
  if(saved)previewCamera.restore(saved.camera);
  // As in the reader: a selected arrow protects its endpoints, a selected box its directly connected boxes.
  // A change view's arrow names its endpoints before and after the change.
  const endpoints = edge => edge.before || edge.after ? [edge.before, edge.after].filter(Boolean).flatMap(value => [value.from, value.to]) : [edge.from, edge.to];
  const neighbours = new Set((view.edges || []).flatMap(edge => {
    const nodes = endpoints(edge);
    if (selection?.kind === 'edge') return edge.id === selection.id ? nodes : [];
    return selection?.kind === 'node' && nodes.includes(selection.id) ? nodes.filter(node => node !== selection.id) : [];
  }));
  previewCamera.selection(px(native.selection_boxes),{reframe:!pressed,around:targets.filter(t=>neighbours.has(t.node)).flatMap(t=>t.boxes),others:targets.flatMap(t=>t.boxes)});
  // Palette/appearance projections must not undo an intentional reader camera.
  if(saved && (pressed || !next.mapping.selection || saved.selectionKey===previewSelectionKey))previewCamera.restore(saved.camera);
  root.querySelector('.rgv-options').open=optionsOpen;
  if(focusedOption)root.querySelector(`[data-rgv-option=\"${focusedOption}\"]`)?.focus({preventScroll:true});
  else if(focusKind==='minimap')root.querySelector('.rgv-minimap').focus({preventScroll:true});
  else if(focusKind==='canvas')host.focus({preventScroll:true});
  pane.addEventListener('keydown',event=>{if(event.key==='Enter' && event.target===pane){event.preventDefault();full.click();}});
}
async function drain() {
  if (busy || exclusive || !model) return;
  busy = true; syncAvailability();
  let paletteOperation = false;
  try {
    while (pendingPalette || pendingContext) {
      const epoch = inputEpoch;
      let navigation = null;
      paletteOperation = !!pendingPalette;
      if (pendingPalette) {
        const palette = pendingPalette; pendingPalette = null;
        await model.apply({ kind: 'set_palette', palette });
      } else {
        const requested = pendingContext; navigation = pendingNavigation; pendingContext = null; pendingNavigation = null;
        await model.projectContext(requested);
        projectedNavigation = navigation;
      }
      if (epoch === inputEpoch && !pendingPalette && !pendingContext && inputTimer === null) {
        clearError(); await installProjection(model.projection, epoch);
      }
    }
  } catch (error) {
    pendingPalette = null; pendingContext = null; pendingNavigation = null; clearTimeout(inputTimer); inputTimer = null;
    fail(error, paletteOperation ? 'palette' : 'general');
  } finally {
    busy = false; syncAvailability();
    if (navigationFocus) {
      const target = $(navigationFocus); navigationFocus = null;
      const focus = target.hidden ? $('view-breadcrumbs').querySelector('[aria-current]') : target;
      focus?.focus({ preventScroll: true });
      $('view-navigation').scrollIntoView({ block: 'start', behavior: 'instant' });
    }
    openPreviewDetail();
  }
}
function readingChanged(presentation, pressed = false) {
  if (!canNavigate()) {
    if (context) {
      setValue($('view-select'), context.view); setValue($('element-select'), context.selection ? JSON.stringify(context.selection) : ''); setValue($('appearance'), context.appearance);
    }
    return;
  }
  inputEpoch += 1;
  const view=$('view-select').value;
  const options=presentation || (view===previewView && previewCamera ? previewCamera.options() : previewCameras.get(view)?.options);
  pendingContext = { format: 'regen.diagram-view/1', view,
    selection: $('element-select').value ? JSON.parse($('element-select').value) : null, appearance: $('appearance').value,
    ...(options ? {presentation:options} : {}) };
  pendingNavigation = { trail: view === context.view ? viewTrail : [], focus: null, pressed };
  drain(); syncAvailability();
}
async function readFile(input, maximum) {
  const file = input.files?.[0]; assert(file && file.size > 0 && file.size <= maximum, `Choose a JSON file no larger than ${Math.floor(maximum / 1024)} KiB.`);
  const bytes = new Uint8Array(await file.arrayBuffer()); assert(bytes.length === file.size, 'File changed while being read.');
  return bytes;
}
async function runExclusive(operation) {
  if (!model || busy || exclusive || paletteInvalid || pendingPalette || pendingContext || inputTimer !== null || unapplied()) return;
  exclusive = true; inputEpoch += 1; clearError(); syncAvailability();
  try { await operation(); changed = true; $('confirm-replacement').checked = false; await installProjection(model.projection); }
  catch (error) { fail(error); }
  finally { exclusive = false; syncAvailability(); }
}
function download(bytes, name, mime) {
  assert(model && !busy && !exclusive && !invalid && !unapplied() && !pendingPalette && !pendingContext && inputTimer === null, 'Finish or restore the pending inputs before exporting.');
  const blob = new Blob([bytes], { type: mime }), url = URL.createObjectURL(blob), link = document.createElement('a');
  link.href = url; link.download = name; link.referrerPolicy = 'no-referrer'; document.body.append(link); link.click(); link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
function exportName(suffix) { return `regen-${draft.id}.${suffix}.json`; }


$('confirm-replacement').addEventListener('change', syncAvailability);
$('diagram-gallery').addEventListener('toggle', () => {
  $('confirm-replacement').checked = false; syncAvailability();
});
$('sample-controls').addEventListener('click', event => {
  const button = event.target.closest('[data-open-sample]');
  if (!button || button.disabled || (changed && !$('confirm-replacement').checked)) return;
  runExclusive(async () => {
    const sample = samples.find(item => item.id === button.dataset.openSample);
    assert(sample, 'Choose a packaged diagram card.');
    await replaceBook(await sampleSource(sample));
    $('diagram-gallery').open = false;
    $('preview-heading').tabIndex = -1; $('preview-heading').focus({ preventScroll: true });
    $('view-navigation').scrollIntoView({ block: 'start', behavior: 'instant' });
  });
});
$('explore-child').addEventListener('click', exploreChild);
$('view-up').addEventListener('click', () => navigateAncestor(viewTrail.length - 1));
$('structure-controls').addEventListener('input', () => {
  structureDirty = JSON.stringify(structureValues()) !== JSON.stringify(structureDraft.values);
  syncAvailability();
});
$('diagram-source').addEventListener('input', () => {
  sourceDirty = $('diagram-source').value !== sourceBaseline;
  $('diagram-source').removeAttribute('aria-invalid');
  syncAvailability();
});
$('apply-structure').addEventListener('click', () => applyBookDraft(true));
$('apply-source').addEventListener('click', () => applyBookDraft(false));
for (const kind of ['source', 'structure']) $(`restore-${kind}`).addEventListener('click', async () => {
  if (busy || exclusive) return;
  if (kind === 'source') sourceDirty = false; else structureDirty = false;
  clearError(); synchronizeSource();
  syncAvailability();
});
$('export-source').addEventListener('click', () => { try { download(encoder.encode(model.state.book_json), `regen-${JSON.parse(model.state.book_json).id}.diagram.json`, 'application/json'); } catch (error) { fail(error); } });
for (const [kind, product, mime] of [['svg', 'diagram-palette-viewport', 'image/svg+xml'], ['html', 'diagram-palette-preview', 'text/html']]) {
  $(`export-${kind}`).addEventListener('click', () => { try { download(nativeProducts.get(product).bytes, `regen-${context.view}.selected-view.${kind}`, mime); } catch (error) { fail(error); } });
}
$('palette-title').addEventListener('input', () => editPalette(palette => { palette.title = $('palette-title').value; }));
$('design-select').addEventListener('change', designChanged);
for (const id of ['color-count', 'color-spread', 'palette-seed', 'seed-amplitude', 'literal-colors']) $(id).addEventListener('input', designChanged);
$('color-tint').addEventListener('input', () => { $('tint-value').textContent = `${$('color-tint').value}%`; editPalette(palette => { palette.tint = integer('color-tint'); }); });
$('color-by').addEventListener('change', () => { updateDesignVisibility(); editPalette(palette => { palette.by = $('color-by').value; }, false); });
$('clear-swatches').addEventListener('click', () => editPalette(palette => { palette.swatches = []; }, false));
$('rules').addEventListener('input', () => { rulesDirty = true; $('rules').setAttribute('aria-invalid', 'false'); syncAvailability(); });
$('apply-rules').addEventListener('click', () => {
  try { const values = strictPayload(encoder.encode($('rules').value), 65536); assert(Array.isArray(values), 'Rules must be an array.'); editPalette(palette => { palette.rules = values; rulesDirty = false; }, false); }
  catch (error) { $('rules').setAttribute('aria-invalid', 'true'); fail(error); }
});
$('example-rule').addEventListener('click', () => {
  const color = projection.controls.swatches[0].color;
  $('rules').value = JSON.stringify([{ id: 'authored-blocked', label: 'Authored blocked state', target: 'node',
    when: { op: 'eq', field: 'state', value: 'blocked' }, paint: { kind: 'color', color } }], null, 2);
  rulesDirty = true; syncAvailability();
});
$('apply-override').addEventListener('click', () => editPalette(palette => {
  const selected = chosenElement(); assert(selected, 'Choose a preview element.');
  const color = overrideControl.exact.value; assert(overrideControl.exact.checkValidity(), 'Complete the override color.');
  palette.manual = palette.manual.filter(item => !(item.view === context.view && item.target === selected.kind && item.id === selected.id));
  palette.manual.push({ view: context.view, target: selected.kind, id: selected.id, paint: { kind: 'color', color } });
  overrideDraftKey = null;
}, false));
$('remove-override').addEventListener('click', () => editPalette(palette => {
  const selected = chosenElement(); assert(selected, 'Choose a preview element.');
  palette.manual = palette.manual.filter(item => !(item.view === context.view && item.target === selected.kind && item.id === selected.id));
  overrideDraftKey = null;
}, false));
$('view-select').addEventListener('change', () => { $('element-select').value = ''; readingChanged(); });
$('element-select').addEventListener('change', () => readingChanged());
$('appearance').addEventListener('change', () => readingChanged());
$('preview-return').addEventListener('click',()=>{
  $('preview-source-records').open=false;$('preview-camera')?.focus({preventScroll:true});
  if(previewDetailOrigin)scrollTo({left:previewDetailOrigin[0],top:previewDetailOrigin[1],behavior:'instant'});
  previewDetailOrigin=null;
});
$('preview-source-records').addEventListener('keydown',event=>{if(event.key==='Escape'){event.preventDefault();$('preview-return').click();}});
let previewTouch=null, previewTap=null, suppressPreviewTap=null;
// Native selection replaces the preview subtree. Recognize a second activation
// at the stable host, including when the browser can no longer emit dblclick.
$('preview-stage').addEventListener('click',event=>{
  if(event.defaultPrevented)return;
  if(suppressPreviewTap && performance.now()-suppressPreviewTap.time<600
    && Math.hypot(event.clientX-suppressPreviewTap.x,event.clientY-suppressPreviewTap.y)<24){
    suppressPreviewTap=null;event.preventDefault();event.stopPropagation();return;
  }
  if(event.target.closest('#preview-camera') && previewClick && performance.now()-previewClick.time<400
    && Math.hypot(event.clientX-previewClick.x,event.clientY-previewClick.y)<24
    && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
    event.preventDefault();event.stopPropagation();pendingPreviewDetail=previewClick;previewClick=null;openPreviewDetail();
  }
},true);
$('preview-stage').addEventListener('click',event=>{
  if(!event.defaultPrevented && event.target.closest('#preview-camera') && previewPick && performance.now()-previewPick.time<100){
    previewClick={...previewPick,x:event.clientX,y:event.clientY,time:performance.now()};
  }
});
$('preview-stage').addEventListener('dblclick',event=>{
  if(event.target.closest('#preview-camera') && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey && requestPreviewDetail())event.preventDefault();
});
$('preview-stage').addEventListener('keydown',event=>{
  if(event.key==='Enter' && event.shiftKey && event.target.closest('#preview-camera') && context?.selection?.kind==='node') {
    event.preventDefault();pendingPreviewDetail={book:model.state.book_json,view:context.view,node:context.selection.id};openPreviewDetail();
  }
});
$('preview-stage').addEventListener('pointerdown',event=>{
  if(event.pointerType!=='touch')return;
  if(previewTouch){previewTouch=null;previewTap=null;return;}
  previewTouch=event.target.closest('#preview-camera')?{id:event.pointerId,x:event.clientX,y:event.clientY}:null;
});
$('preview-stage').addEventListener('pointermove',event=>{
  if(previewTouch?.id===event.pointerId && Math.hypot(event.clientX-previewTouch.x,event.clientY-previewTouch.y)>8){previewTouch=null;previewTap=null;}
});
$('preview-stage').addEventListener('pointerup',event=>{
  if(previewTouch?.id!==event.pointerId)return;
  const tap=previewTouch;previewTouch=null;
  if(previewTap && performance.now()-previewTap.time<400 && Math.hypot(tap.x-previewTap.x,tap.y-previewTap.y)<24){
    suppressPreviewTap={...tap,time:performance.now()};previewTap=null;requestPreviewDetail();
  }else previewTap={...tap,time:performance.now()};
});
for(const type of ['pointercancel','lostpointercapture'])$('preview-stage').addEventListener(type,()=>{previewTouch=null;previewTap=null;});
$('discard-inputs').addEventListener('click', async () => {
  if (!model || busy || exclusive) return;
  clearTimeout(inputTimer); inputTimer = null; pendingPalette = null; pendingContext = null; rulesDirty = false; overrideDraftKey = null; sourceDirty = false; structureDirty = false; paletteInvalid = false;
  inputEpoch += 1; clearError();
  try { await installProjection(model.projection); }
  catch (error) { fail(error); }
  syncAvailability();
});
$('import-palette').addEventListener('change', () => runExclusive(async () => {
  const bytes = await readFile($('import-palette'), 1048576), configuration = strictPayload(bytes, 1048576);
  assert(configuration.format === 'regen.diagram-config/1', 'Choose an exported regen.diagram-config/1 palette.');
  await model.apply({ kind: 'set_configuration', configuration }); $('import-palette').value = '';
}));
$('import-diagram').addEventListener('change', () => runExclusive(async () => {
  const bytes = await readFile($('import-diagram'), 262144);
  await replaceBook(decoder.decode(bytes)); $('import-diagram').value = '';
}));
$('import-study').addEventListener('change', () => runExclusive(async () => {
  await model.importState(await readFile($('import-study'), 1048576)); resetPath = true; $('import-study').value = '';
}));
$('export-palette').addEventListener('click', () => { try { download(exportProduct.bytes, exportName('palette'), 'application/json'); } catch (error) { fail(error); } });
$('export-study').addEventListener('click', () => { try { download(model.exportState(), exportName('study'), 'application/json'); } catch (error) { fail(error); } });
$('palette-controls').addEventListener('input', event => {
  if (!(event.target instanceof HTMLInputElement) || event.target.checkValidity()) return;
  inputEpoch += 1; clearTimeout(inputTimer); inputTimer = null; pendingPalette = null; invalid = true; paletteInvalid = true;
  syncAvailability();
});
addEventListener('beforeunload', event => { if (changed || unapplied() || pendingPalette) { event.preventDefault(); event.returnValue = ''; } });
addEventListener('pagehide', event => {
  animation?.cancel(); animation = null;
  if (!event.persisted) { clearTimeout(inputTimer); inputTimer = null; model?.close(); }
});
addEventListener('pageshow', event => { if (event.persisted) { syncAvailability(); drain(); } });
addEventListener('visibilitychange', () => { if (document.hidden) animation?.finish(); });
reduced.addEventListener('change', () => { if (reduced.matches) animation?.finish(); syncAvailability(); });
$('navigation-motion').addEventListener('change', () => { if (!$('navigation-motion').checked) animation?.finish(); });
addEventListener('beforeprint', () => animation?.finish());
try {
  model = await LocalStudioModel.open('./studio-manifest.json', { packageFormat: 'regen.diagram-studio-package/1', modelId: 'regen.diagram-palette-studio' });
  projection = model.projection; admitSamples();
  await model.projectContext({ format: 'regen.diagram-view/1', view: projection.mapping.view, selection: null, appearance: $('appearance').value });
  await installProjection(model.projection); syncAvailability();
} catch {
  model?.close(); model = null;
  $('error-text').textContent = 'The diagram model could not start; reload the page to try again.';
  $('error').hidden = false; syncAvailability();
}
