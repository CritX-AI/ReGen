// SPDX-License-Identifier: Apache-2.0
import { readFile, writeFile, mkdir, lstat } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { createHash } from 'node:crypto';
export const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
export async function readSelected(root,relative,maximum=4*1048576){
  const path=resolve(root,relative), metadata=await lstat(path);
  if(!metadata.isFile()||metadata.isSymbolicLink()||metadata.size>maximum)throw new Error(`Invalid selected source: ${relative}`);
  return readFile(path);
}
// Custom packs use these output names. The default pack uses the shipped artwork.
export async function assembleBrand(root, target, checkout) {
  const files = root ? [
    ['mark.svg', 'mark.svg'], ['mark-light.svg', 'mark-light.svg'], ['NOTICE.txt', 'NOTICE.txt'],
  ] : [
    ['mark.svg', 'assets/brand/regen-v3-rendezvous.svg'],
    ['mark-light.svg', 'assets/brand/regen-v3-rendezvous-light.svg'],
    ['NOTICE.txt', 'NOTICE'],
  ];
  const inventory = [];
  await mkdir(target);
  for (const [path, source] of files) {
    const bytes = await readSelected(root ?? checkout, source);
    await writeFile(join(target, path), bytes, {flag: 'wx'});
    inventory.push({path, source, bytes: bytes.length, sha256: sha256(bytes)});
  }
  await writeFile(join(target, 'provenance.json'), JSON.stringify({
    format: 'regen.selected-brand-assets/1', files: inventory,
  }, null, 2) + '\n', {flag: 'wx'});
  return inventory;
}
