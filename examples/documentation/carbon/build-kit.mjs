// SPDX-License-Identifier: Apache-2.0
// Builds ReGen's curated Carbon symbols for the documentation shell.
//
//   node examples/documentation/carbon/build-kit.mjs           write
//   node examples/documentation/carbon/build-kit.mjs --check   verify, write nothing
//
// symbols-source.json is the explicit source. This script writes carbon.svg,
// binds its digest and the notice digests in provenance.json, and writes the
// same unchanged geometry into ../docs.css, between its carbon markers, as one
// mask image per symbol. A mask adds no page elements and no external
// reference, so the guide stays small and also works from a file URL.
import { readFile, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';

const check = process.argv.includes('--check');
const root = new URL('./', import.meta.url);
const stylesheet = '../../../libraries/regen-docs/docs.css';
const templates = [
  '../../../libraries/regen-docs/templates/page.html',
  '../../../libraries/regen-docs/templates/guide-map.html',
  '../../../libraries/regen-docs/templates/landing.html',
  '../../../libraries/regen-docs/templates/skill.html',
  '../api.html',
  '../../../docs/guide-navigation.json',
];
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
const sourceBytes = await readFile(new URL('symbols-source.json', root));
const source = JSON.parse(sourceBytes);
const ids = source.symbols.map(symbol => symbol.id);
if (new Set(ids).size !== ids.length) throw new Error('Duplicate Carbon symbol ID.');
if (ids.some(id => !/^carbon-[a-z0-9-]+$/.test(id))) throw new Error('Symbol IDs are carbon-<name> in lower case.');

const escapeXML = value => String(value).replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('\t', '&#9;').replaceAll('\n', '&#10;').replaceAll('\r', '&#13;');
const attributes = attrs => Object.entries(attrs ?? {}).map(([name, value]) => ` ${name}="${escapeXML(value)}"`).join('');
function childXML(node) {
  const content = (node.text ? escapeXML(node.text) : '') + (node.content ?? []).map(childXML).join('');
  return content ? `<${node.elem}${attributes(node.attrs)}>${content}</${node.elem}>` : `<${node.elem}${attributes(node.attrs)}/>`;
}
const children = symbol => symbol.content.map(childXML).join('');
const notice = `Carbon Design System curated vectors. Copyright IBM Corp. 2016, 2023.
  Licensed under Apache-2.0; see LICENSE.txt, NOTICE.txt and provenance.json.
  Generated from symbols-source.json; exact published child geometry retained.
  MODIFIED by Jan Toennemann <jt@critx.ai>: standalone wrappers converted to named SVG symbols.
  Upstream commit ${source.upstream_commit}. No IBM endorsement or certification.`;
const sprite = `<svg xmlns="http://www.w3.org/2000/svg">
  <!-- ${notice} -->
${source.symbols.map(symbol => `  <symbol${attributes({ id: symbol.id, viewBox: symbol.viewBox, fill: symbol.fill })}>${children(symbol)}</symbol>`).join('\n')}
</svg>
`;
// A mask image is the symbol's children inside a standalone wrapper with the
// same viewBox, percent-encoded for a CSS url(). Decoding returns the XML above.
const encode = xml => xml.replace(/[%#<>"'\\\u0000-\u001f\u007f-￿]/g, character => [...new TextEncoder().encode(character)].map(byte => `%${byte.toString(16).toUpperCase().padStart(2, '0')}`).join(''));
const image = symbol => `url("data:image/svg+xml,${encode(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="${escapeXML(symbol.viewBox)}">${children(symbol)}</svg>`)}")`;

const changed = [];
async function emit(name, next) {
  const url = new URL(name, root);
  const previous = await readFile(url, 'utf8').catch(() => null);
  if (previous === next) return;
  changed.push(name);
  if (!check) await writeFile(url, next);
}

const license = await readFile(new URL('LICENSE.txt', root));
const attribution = await readFile(new URL('NOTICE.txt', root));
const provenance = JSON.parse(await readFile(new URL('provenance.json', root), 'utf8'));
if (sha256(license) !== provenance.license.sha256) throw new Error('LICENSE.txt differs from the pinned upstream LICENSE.');
const recorded = provenance.sources.map(entry => entry.symbol_id);
if (recorded.length !== ids.length || ids.some(id => !recorded.includes(id))) throw new Error('provenance.json sources and symbols-source.json disagree.');
provenance.sha256 = sha256(sprite);
provenance.license.local_attribution_sha256 = sha256(attribution);
provenance.curated_source = { file: 'symbols-source.json', sha256: sha256(sourceBytes), generator: 'build-kit.mjs', symbols: ids.length };
await emit('carbon.svg', sprite);
await emit('provenance.json', JSON.stringify(provenance, null, 2) + '\n');

// The stylesheet carries every curated symbol; each must be used somewhere.
const begin = '/* carbon:begin', end = '/* carbon:end */';
const css = await readFile(new URL(stylesheet, root), 'utf8');
const start = css.indexOf(begin), stop = css.indexOf(end);
if (start < 0 || stop < start) throw new Error(`${stylesheet} has no carbon markers.`);
const authored = css.slice(0, start) + css.slice(stop + end.length);
const names = ids.map(id => id.slice('carbon-'.length));
const block = `${begin} generated by carbon/build-kit.mjs from carbon/symbols-source.json; do not edit between the markers.
   ${notice.replaceAll('\n  ', '\n   ')} */
:root {
${source.symbols.map(symbol => `  --${symbol.id}: ${image(symbol)};`).join('\n')}
}
${names.map(name => `[data-icon="${name}"], [data-icon-end="${name}"] { --cx-icon: var(--carbon-${name}); }`).join('\n')}
${end}`;
await emit(stylesheet, css.slice(0, start) + block + css.slice(stop + end.length));

const used = new Set([...authored.matchAll(/var\(--carbon-([a-z0-9-]+)\)/g)].map(match => match[1]));
for (const name of templates) {
  const text = await readFile(new URL(name, root), 'utf8');
  const pattern = name.endsWith('.json')
    ? /"icon"\s*:\s*"([a-z0-9-]+)"/g
    : /data-icon(?:-end)?="([a-z0-9-]+)"/g;
  for (const match of text.matchAll(pattern)) {
    if (!names.includes(match[1])) throw new Error(`${name} references unknown symbol: ${match[1]}`);
    used.add(match[1]);
  }
}
const unknown = [...used].filter(name => !names.includes(name));
if (unknown.length) throw new Error(`${stylesheet} references unknown symbols: ${unknown.join(', ')}`);
const unused = names.filter(name => !used.has(name));
if (unused.length) throw new Error(`Curated symbols nothing uses: ${unused.join(', ')}. Remove them from symbols-source.json and provenance.json.`);

if (check && changed.length) {
  console.error(`Out of date: ${changed.join(', ')}. Run build-kit.mjs.`);
  process.exit(1);
}
console.log(check ? `Carbon kit is current: ${ids.length} symbols.` : `Carbon kit: ${ids.length} symbols; wrote ${changed.length ? changed.join(', ') : 'nothing new'}.`);
