// SPDX-License-Identifier: Apache-2.0
// The browser matcher of regen-terms.js (crates/regen-render/src/terms/component.js) against
// the shared vectors, vectors.json, which tests/terms.rs holds equal to what
// regen_render::terms computes for the same inputs. Run with Node 22 and no package:
//   node --test crates/regen-render/tests/terms/component.test.mjs
// The component loads without a document, so only its matcher is defined here.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const source = readFileSync(new URL('../../src/terms/component.js', import.meta.url), 'utf8');
const vectors = JSON.parse(readFileSync(new URL('vectors.json', import.meta.url), 'utf8'));
const context = {};
runInNewContext(source, context, { filename: 'component.js' });
const { core } = context.RegenTerms;
// Values made in the component's realm, as plain values of this one.
const plain = value => JSON.parse(JSON.stringify(value));
// UTF-16 offsets as Unicode scalar offsets, the unit of the vectors.
const scalar = (text, unit) => [...text.slice(0, unit)].length;

test('the component defines its matcher and nothing that executes text', () => {
  assert.equal(context.RegenTerms.version, 1);
  assert.equal(vectors.data.format, 'regen.glossary-data/1');
  assert.doesNotMatch(source, /\beval\s*\(|new Function|innerHTML|outerHTML|insertAdjacentHTML|document\.write|\bfetch\s*\(|XMLHttpRequest|importScripts|setAttribute\(\s*['"]on/);
});

for (const [index, vector] of vectors.cases.entries()) {
  test(`case ${index} on ${vector.page}: ${JSON.stringify(vector.text).slice(0, 56)}`, () => {
    const compiled = core.compile(vectors.data);
    const applicable = core.applicableOn(compiled, new Set(vector.excluded));
    const own = vector.own === undefined ? undefined : compiled.index.get(vector.own);
    const found = plain(core.scan(compiled, vector.text, applicable, own)).map(item => {
      const converted = { ...item, start: scalar(vector.text, item.start), end: scalar(vector.text, item.end) };
      return converted;
    });
    assert.deepEqual(found, vector.found);
    let html = null;
    let error = false;
    try { html = core.annotateHtml(compiled, vector.text, applicable, 'glossary.html', own); } catch { error = true; }
    assert.equal(error, vector.error);
    if (!error) assert.equal(html, vector.html);
  });
}

for (const [index, vector] of vectors.references.entries()) {
  test(`references ${index}: ${JSON.stringify(vector.text)}`, () => {
    assert.deepEqual(plain(core.references(vector.text)), vector.pieces);
  });
}
