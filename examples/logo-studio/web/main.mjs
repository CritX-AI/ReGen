// SPDX-License-Identifier: Apache-2.0
import { mountViewTailoring } from './view-tailoring.mjs';

const $ = (id) => document.getElementById(id);
const geometryKeys = ['weight', 'aperture', 'cut', 'twist'];
const contexts = ['mark', 'avatar', 'signature'];
const snapshotCards = new Map();
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const systemTheme = window.matchMedia('(prefers-color-scheme: light)');
let model;
let busy = false;
let disposed = false;
let motionTimer;

function showError(error, title = 'Change not accepted.') {
  $('error-title').textContent = title;
  $('error-message').textContent = `${error instanceof Error ? error.message : String(error)} Correct the draft or choose a valid authored JSON file and try again. The accepted state is available in Readback.`;
  $('operation-error').hidden = false;
}
function clearError() { $('operation-error').hidden = true; }
$('dismiss-error').addEventListener('click', clearError);

function applyTheme() {
  const choice = $('theme').value;
  const theme = choice === 'system' ? (systemTheme.matches ? 'light' : 'dark') : choice;
  document.documentElement.dataset.theme = theme;
  document.documentElement.classList.toggle('dark', theme === 'dark');
}
$('theme').addEventListener('change', applyTheme);
systemTheme.addEventListener('change', applyTheme);
applyTheme();

function updateEmpty() {
  const filtered = Boolean(tailoring.state.filter.trim());
  $('empty-title').textContent = filtered ? 'No matching snapshots' : 'No snapshots yet';
  $('empty-description').textContent = filtered
    ? 'Try a shorter ID, context or revision. Your snapshots and authored drafts are still here.'
    : 'Capture the current study to keep an inspectable vector and its exact model revisions.';
  document.querySelector('[data-view-reset]').hidden = !filtered;
}
const tailoring = mountViewTailoring(document, { onChange: updateEmpty });

function finishMotion() {
  clearTimeout(motionTimer);
  $('preview-plane').removeAttribute('data-playing');
  $('play-light').textContent = 'Play light study';
}
function motionAvailability() {
  finishMotion();
  $('play-light').disabled = reducedMotion.matches || !model;
  $('motion-note').textContent = reducedMotion.matches
    ? 'Reduced motion is active. The vector and its surrounding light remain static.'
    : 'A finite light pass surrounds the still vector. Exported SVG stays static.';
}
$('play-light').addEventListener('click', () => {
  if ($('preview-plane').hasAttribute('data-playing')) { finishMotion(); return; }
  if (reducedMotion.matches || document.hidden) return;
  $('preview-plane').setAttribute('data-playing', '');
  $('play-light').textContent = 'Stop light study';
  motionTimer = setTimeout(finishMotion, 3600);
});
reducedMotion.addEventListener('change', motionAvailability);
document.addEventListener('visibilitychange', () => { if (document.hidden) finishMotion(); });

// Keep the model's exact SVG bytes in an inert, isolated image document. This
// avoids cross-preview gradient-ID collisions without rewriting model output.
// Imported bytes are never treated as markup or image content by this page.
const vectorImages = new Map();
function releaseVector(target) {
  const previous = vectorImages.get(target);
  if (previous) URL.revokeObjectURL(previous.url);
  vectorImages.delete(target);
}
function putModelSvg(target, svg) {
  if (vectorImages.get(target)?.svg === svg) return;
  releaseVector(target);
  const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml;charset=utf-8' }));
  const image = document.createElement('img');
  image.alt = '';
  image.src = url;
  image.addEventListener('error', () => {
    target.replaceChildren(document.createTextNode('Vector image could not display. Export the exact SVG or inspect Readback.'));
  }, { once: true });
  vectorImages.set(target, { url, svg });
  target.replaceChildren(image);
}
function currentMark() {
  const context = $('preview-context').value;
  const mark = model.projection.marks.find((candidate) => candidate.context === context);
  if (!mark) throw new Error(`The model did not return the ${context} projection.`);
  return mark;
}
function renderHero() {
  const mark = currentMark();
  putModelSvg($('hero-vector'), mark.svg);
  $('hero-vector').setAttribute('aria-label', `${model.state.name}, ${mark.context} preview`);
  $('preview-plane').dataset.previewContext = mark.context;
  $('preview-context-label').textContent = `${mark.context[0].toUpperCase()}${mark.context.slice(1)} / scalable vector`;
}
$('preview-context').addEventListener('change', () => { if (model) renderHero(); });

function updateDraftOutputs() {
  for (const key of geometryKeys) $(`${key}-value`).textContent = $(key).value;
  for (let index = 0; index < 4; index += 1) $(`color-${index}-value`).textContent = $(`color-${index}`).value.toUpperCase();
}
for (const form of document.querySelectorAll('.controls form')) {
  form.addEventListener('input', () => {
    for (const control of form.querySelectorAll('[aria-invalid]')) control.removeAttribute('aria-invalid');
    updateDraftOutputs();
  });
}
function syncDrafts(groups) {
  const state = model.state;
  if (groups.includes('name')) $('study-name').value = state.name;
  if (groups.includes('geometry')) for (const key of geometryKeys) $(key).value = state.geometry[key];
  if (groups.includes('colors')) state.colors.forEach((color, index) => { $(`color-${index}`).value = color; });
  if (groups.includes('mapping')) state.mapping.forEach((value, index) => { $(`map-${index}`).value = String(value); });
  updateDraftOutputs();
}
function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}
function download(bytes, type, name) {
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  const anchor = element('a');
  anchor.href = url;
  anchor.download = name;
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
function fileName(name) { return String(name).replace(/[^a-zA-Z0-9_-]+/gu, '-').replace(/^-+|-+$/gu, '').slice(0, 64) || 'cut-aperture'; }
function snapshotCard(snapshot) {
  const article = element('article', 'snapshot');
  article.dataset.viewItem = '';
  const art = element('div', 'snapshot-art');
  art.dataset.context = snapshot.context;
  art.setAttribute('role', 'img');
  art.setAttribute('aria-label', `${snapshot.id}, ${snapshot.context} snapshot`);
  putModelSvg(art, snapshot.svg);
  const body = element('div', 'snapshot-copy');
  const title = element('h3', '', snapshot.id);
  const status = element('p', 'snapshot-state');
  const revisions = element('p');
  revisions.dataset.viewDetail = '';
  revisions.textContent = `Authored ${snapshot.authored_revision}, geometry ${snapshot.geometry_revision}, palette ${snapshot.palette_revision}`;
  const details = element('details', 'snapshot-details');
  details.dataset.viewDetail = '';
  details.append(element('summary', '', 'Inspect captured SVG'));
  const code = element('pre', '', snapshot.svg);
  code.tabIndex = 0;
  details.append(code);
  body.append(title, status, revisions, details);
  const actions = element('div', 'snapshot-actions');
  const select = element('button', 'btn btn-secondary', 'Select snapshot');
  select.type = 'button';
  select.dataset.model = '';
  select.addEventListener('click', () => runOperation(`Selected snapshot ${snapshot.id}.`, () => model.select(snapshot.id)));
  const save = element('button', 'btn btn-ghost', 'Export SVG');
  save.type = 'button';
  save.addEventListener('click', () => download(snapshot.svg, 'image/svg+xml;charset=utf-8', `${fileName(snapshot.id)}-${snapshot.context}.svg`));
  actions.append(select, save);
  article.append(art, body, actions);
  return { article, art, status, select, svg: snapshot.svg };
}
function renderSnapshots() {
  const snapshots = model.snapshots.snapshots;
  const ids = new Set(snapshots.map((snapshot) => snapshot.id));
  for (const [id, card] of snapshotCards) {
    if (!ids.has(id)) { releaseVector(card.art); card.article.remove(); snapshotCards.delete(id); }
  }
  for (const snapshot of snapshots) {
    let card = snapshotCards.get(snapshot.id);
    // IDs identify captured vectors. Replacing one, if permitted by the model,
    // deliberately replaces only that item's readback, not the entire list.
    if (card && card.svg !== snapshot.svg) { releaseVector(card.art); card.article.remove(); snapshotCards.delete(snapshot.id); card = null; }
    if (!card) {
      card = snapshotCard(snapshot);
      snapshotCards.set(snapshot.id, card);
      $('snapshot-list').append(card.article);
    }
    card.article.dataset.selection = snapshot.selection;
    card.article.dataset.viewSearch = `${snapshot.id} ${snapshot.context} ${snapshot.selection} authored ${snapshot.authored_revision} geometry ${snapshot.geometry_revision} palette ${snapshot.palette_revision}`;
    card.status.textContent = `${snapshot.context}, ${snapshot.selection === 'selected' ? 'Selected locally' : 'Preview, not selected'}`;
    card.select.setAttribute('aria-pressed', String(snapshot.selection === 'selected'));
  }
  tailoring.refresh();
  updateEmpty();
}
function renderAccepted() {
  const state = model.state;
  const projection = model.projection;
  $('preview-name').textContent = state.name;
  $('preview-revision').textContent = `Authored revision ${projection.authored_revision}`;
  renderHero();
  for (const context of contexts) {
    const mark = projection.marks.find((candidate) => candidate.context === context);
    if (!mark) throw new Error(`The model did not return the ${context} projection.`);
    putModelSvg(document.querySelector(`[data-context-svg="${context}"]`), mark.svg);
  }
  $('authored-revision').textContent = String(state.revision);
  $('geometry-revision').textContent = String(state.geometry_revision);
  $('palette-revision').textContent = String(state.palette_revision);
  $('snapshot-revision').textContent = String(model.snapshots.revision);
  $('state-readback').textContent = new TextDecoder('utf-8', { fatal: true }).decode(model.exportState());
  $('projection-readback').textContent = JSON.stringify(projection, null, 2);
  $('snapshots-readback').textContent = JSON.stringify(model.snapshots, null, 2);
  renderSnapshots();
}
let pendingFocus;
function setBusy(value) {
  if (value) pendingFocus = document.activeElement?.closest('[data-model]') ? document.activeElement : undefined;
  busy = value;
  $('workspace').setAttribute('aria-busy', String(value));
  for (const control of document.querySelectorAll('[data-model]')) control.disabled = value || !model;
  if (!value) {
    if (pendingFocus?.isConnected && !pendingFocus.matches(':disabled') && (document.activeElement === document.body || document.activeElement === pendingFocus)) pendingFocus.focus({ preventScroll: true });
    pendingFocus = undefined;
  }
}
async function runOperation(message, action, groups = [], form) {
  if (!model || busy || disposed) return;
  setBusy(true);
  clearError();
  $('operation-status').textContent = 'Waiting for the model to accept the operation…';
  let accepted = false;
  try {
    const result = await action();
    accepted = true;
    renderAccepted();
    syncDrafts(groups);
    if (form) for (const control of form.querySelectorAll('[aria-invalid]')) control.removeAttribute('aria-invalid');
    $('operation-status').textContent = groups.length && result?.changed === false
      ? 'No authored change. Original bytes and snapshots retained.' : message;
  } catch (error) {
    showError(error, accepted ? 'Accepted state could not be displayed.' : 'Change not accepted.');
    if (!accepted && form) for (const control of form.querySelectorAll('input, select')) control.setAttribute('aria-invalid', 'true');
    $('operation-status').textContent = accepted
      ? 'The model accepted the operation, but the view could not refresh. Export the authored state before leaving.'
      : 'Operation rejected. Draft values retained; accepted state preserved.';
  } finally { setBusy(false); }
}
function bindForm(id, groups, message, command) {
  const form = $(id);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    runOperation(message, () => model.apply(command()), groups, form);
  });
}
bindForm('name-form', ['name'], 'Study renamed.', () => ({ kind: 'rename', name: $('study-name').value }));
bindForm('shape-form', ['geometry'], 'Shape accepted. All contexts updated by the model.', () => ({ kind: 'geometry', geometry: Object.fromEntries(geometryKeys.map((key) => [key, Number($(key).value)])) }));
bindForm('color-form', ['colors'], 'Palette accepted. Authored colors updated.', () => ({ kind: 'palette', colors: Array.from({ length: 4 }, (_, index) => $(`color-${index}`).value.toUpperCase()) }));
bindForm('mapping-form', ['mapping'], 'Placement accepted. Segment mapping updated.', () => ({ kind: 'mapping', mapping: Array.from({ length: 4 }, (_, index) => Number($(`map-${index}`).value)) }));
$('capture-form').addEventListener('submit', (event) => {
  event.preventDefault();
  const id = $('snapshot-id').value;
  const context = $('capture-context').value;
  runOperation(`Captured ${id} as a ${context} preview. It has not been selected automatically.`, () => model.capture(id, context), [], $('capture-form'));
});
$('capture-form').addEventListener('input', () => {
  for (const control of $('capture-form').querySelectorAll('[aria-invalid]')) control.removeAttribute('aria-invalid');
});
$('export-state').addEventListener('click', () => {
  if (!model || busy) return;
  try {
    download(model.exportState(), 'application/json;charset=utf-8', `${fileName(model.state.name)}.logo-state.json`);
    $('operation-status').textContent = 'Authored JSON prepared for download. Snapshot history is separate.';
  } catch (error) { showError(error, 'Export failed.'); }
});
$('download-svg').addEventListener('click', () => {
  if (!model || busy) return;
  try { const mark = currentMark(); download(mark.svg, 'image/svg+xml;charset=utf-8', `${fileName(model.state.name)}-${mark.context}.svg`); }
  catch (error) { showError(error, 'Export failed.'); }
});
$('import-state').addEventListener('change', () => {
  const file = $('import-state').files[0];
  if (!file) return;
  runOperation(`Imported ${file.name}. Authored controls now reflect the accepted file.`, async () => {
    if (file.size > 1048576) throw new Error('The authored JSON exceeds the 1 MiB import bound.');
    return model.importState(new Uint8Array(await file.arrayBuffer()));
  }, ['name', 'geometry', 'colors', 'mapping'])
    .finally(() => { $('import-state').value = ''; });
});
$('reset-state').addEventListener('click', () => runOperation('Study reset to model defaults. Export before leaving to retain your work.', () => model.reset(), ['name', 'geometry', 'colors', 'mapping']));

async function openModel() {
  try {
    const { LocalStudioModel } = await import('./local-studio.mjs');
    model = await LocalStudioModel.open('./studio-manifest.json', {packageFormat:'regen.logo-studio-package/1',modelId:'regen.logo.cut-aperture'});
    if (disposed) { model.close?.(); return; }
    renderAccepted();
    syncDrafts(['name', 'geometry', 'colors', 'mapping']);
    $('boot-notice').hidden = true;
    setBusy(false);
    for (const control of document.querySelectorAll('[data-presentation]')) control.disabled = false;
    motionAvailability();
    $('operation-status').textContent = 'Model ready. Authored state is in page memory only.';
  } catch (error) {
    model?.close?.();
    model = undefined;
    setBusy(false);
    $('boot-notice').hidden = false;
    $('boot-notice').replaceChildren(element('strong', '', 'The local model could not open. '), document.createTextNode(`${error instanceof Error ? error.message : String(error)} Package the real brand/model bundle and serve the output over HTTP. `));
    const recovery = element('a', '', 'Open local setup');
    recovery.href = '#local-setup';
    $('boot-notice').append(recovery);
    $('operation-status').textContent = 'Editing is unavailable. No replacement geometry or mock state has been generated.';
    // View-only controls remain useful even when model loading fails.
    $('theme').disabled = false;
  }
}
window.addEventListener('pagehide', (event) => {
  finishMotion();
  if (event.persisted) return;
  disposed = true;
  tailoring.dispose();
  for (const target of vectorImages.keys()) releaseVector(target);
  model?.close?.();
});
await openModel();
