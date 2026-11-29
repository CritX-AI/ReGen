// SPDX-License-Identifier: Apache-2.0
import { createHash } from 'node:crypto';
import { open, realpath, lstat } from 'node:fs/promises';
import { isAbsolute } from 'node:path';

export class Failure extends Error {
  constructor(code, disposition = 'invalid_input') { super(code); this.code = code; this.disposition = disposition; }
}
export function need(condition, code, disposition) { if (!condition) throw new Failure(code, disposition); }
export const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
export const encode = value => Buffer.from(JSON.stringify(value));
export function closed(value, keys, code = 'closed_object') {
  need(value !== null && typeof value === 'object' && !Array.isArray(value), code);
  need(Object.keys(value).length === keys.length && keys.every(k => Object.hasOwn(value, k)), code);
  return value;
}
export function uint(value, max = Number.MAX_SAFE_INTEGER, min = 0) {
  need(Number.isSafeInteger(value) && value >= min && value <= max, 'unsigned_integer'); return value;
}
export function text(value, max = 4096) {
  need(typeof value === 'string' && Buffer.byteLength(value) <= max && !value.includes('\0'), 'bounded_string'); return value;
}
// Controls, config and CDP are untrusted. JSON.parse alone accepts duplicate keys.
// Validate tokens/duplicates/depth first; the second pass uses the native parser.
export function decode(bytes, maxBytes, maxDepth = 32, maxNodes = 20000) {
  need(bytes.length <= maxBytes, 'json_bytes', 'limit_exceeded');
  let s;
  try { s = new TextDecoder('utf-8', { fatal: true }).decode(bytes); } catch { throw new Failure('json_utf8'); }
  let p = 0, nodes = 0;
  const ws = () => { while (p < s.length && /[\t\r\n ]/.test(s[p])) p++; };
  function string() {
    const start = p++; let escaped = false;
    for (; p < s.length; p++) {
      const c = s[p];
      if (!escaped && c === '"') { p++; try { return JSON.parse(s.slice(start, p)); } catch { break; } }
      if (!escaped && c.charCodeAt(0) < 32) break;
      if (!escaped && c === '\\') escaped = true; else escaped = false;
    }
    throw new Failure('json_string');
  }
  function value(depth) {
    need(++nodes <= maxNodes && depth <= maxDepth, 'json_structure', 'limit_exceeded'); ws();
    if (s[p] === '"') { string(); return; }
    if (s[p] === '{') {
      p++; ws(); const keys = new Set(); if (s[p] === '}') { p++; return; }
      for (;;) {
        need(s[p] === '"', 'json_key'); const key = string();
        need(!keys.has(key), 'json_duplicate_key'); keys.add(key); ws(); need(s[p++] === ':', 'json_colon');
        value(depth + 1); ws(); const c = s[p++]; if (c === '}') return; need(c === ',', 'json_object'); ws();
      }
    }
    if (s[p] === '[') {
      p++; ws(); if (s[p] === ']') { p++; return; }
      for (;;) { value(depth + 1); ws(); const c = s[p++]; if (c === ']') return; need(c === ',', 'json_array'); }
    }
    const match = /^(?:true|false|null|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/.exec(s.slice(p));
    need(match, 'json_token'); p += match[0].length;
  }
  value(0); ws(); need(p === s.length, 'json_trailing');
  try { return JSON.parse(s); } catch { throw new Failure('json_invalid'); }
}
export async function boundFile(path, maximum) {
  need(isAbsolute(path) && await realpath(path) === path, 'canonical_file');
  const stat = await lstat(path); need(stat.isFile() && !stat.isSymbolicLink() && stat.size <= maximum, 'regular_file_bound');
  const handle = await open(path, 'r');
  try {
    const bytes = Buffer.alloc(stat.size); let offset = 0;
    while (offset < bytes.length) {
      const read = await handle.read(bytes, offset, bytes.length - offset, null); if (!read.bytesRead) break; offset += read.bytesRead;
    }
    const extra = await handle.read(Buffer.alloc(1), 0, 1, null);
    need(offset === bytes.length && extra.bytesRead === 0, 'bounded_file_changed');
    return bytes;
  } finally { await handle.close(); }
}
export async function fileIdentity(path, maximum = 1073741824, signal = undefined) {
  if (signal?.aborted) throw signal.reason;
  need(isAbsolute(path) && await realpath(path) === path, 'canonical_member');
  const stat = await lstat(path); need(stat.isFile() && !stat.isSymbolicLink() && stat.size <= maximum, 'member_bound');
  const handle = await open(path, 'r'); const hash = createHash('sha256'); let bytes = 0;
  try {
    const buffer = Buffer.alloc(65536);
    for (;;) {
      if (signal?.aborted) throw signal.reason;
      const read = await handle.read(buffer, 0, buffer.length, null); if (!read.bytesRead) break;
      bytes += read.bytesRead; need(bytes <= maximum, 'member_growth'); hash.update(buffer.subarray(0, read.bytesRead));
    }
  } finally { await handle.close(); }
  need(bytes === stat.size, 'member_changed'); return { bytes, sha256: hash.digest('hex') };
}
