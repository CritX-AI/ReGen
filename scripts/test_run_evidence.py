# SPDX-License-Identifier: Apache-2.0
"""Conformance of the small frozen vectors. Not an archive reader for user input."""
from collections import Counter
from copy import deepcopy
import hashlib
import io
import json
from pathlib import Path
import re
import struct
import tempfile
import unittest
import warnings
import zipfile
import zlib

import run_fixture

CONTRACTS = Path(__file__).resolve().parents[1] / 'crates/regen-core/contracts'
FIXTURES = CONTRACTS / 'fixtures/run'
SCHEMAS_BY_NAME = {name: json.loads((CONTRACTS / f'{name}.schema.json').read_bytes())
                   for name in ('common', 'common-v2', 'run-summary', 'run-evidence', 'run')}
SCHEMAS = {schema['$id']: schema for schema in SCHEMAS_BY_NAME.values()}
FORMAT_ROLES = {'output-inventory', 'dispositions', 'provenance', 'source-unit-table', 'output-unit-table'}
UNIVERSES = ('source_bytes', 'lexical_trivia', 'syntax', 'typed_values', 'domain_obligations', 'program_branches')


class Invalid(ValueError):
    pass


def need(ok, reason):
    if not ok:
        raise Invalid(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def compact(value):
    # The frozen controls have ASCII field names, strings and safe integers, no floats.
    return json.dumps(value, separators=(',', ':'), sort_keys=True, ensure_ascii=False, allow_nan=False).encode()


# The private keys by which the reference reader's JSON library reads an object as a number or
# parses a string again; a document holding one as a literal key is refused.
RESERVED = {'$serde_json::private::Number', '$serde_json::private::RawValue'}


def unique_fields(items):
    need(not RESERVED & {k for k, _ in items}, 'reserved serde key')
    result = dict(items)
    need(len(result) == len(items), 'duplicate control field')
    return result


def schema(value, doc, rule=None):
    """Only the Draft 2020-12 keywords used by these tests. Fail on additions."""
    if rule is None:
        rule = doc
    if isinstance(rule, bool):
        need(rule, 'schema rejects item')
        return
    known = ('$id $schema $comment $ref $defs type properties required additionalProperties maxProperties const enum '
             'items prefixItems minItems maxItems uniqueItems minimum maximum minLength maxLength pattern '
             'oneOf if then else not').split()
    if set(rule).difference(known):
        raise RuntimeError(f'unimplemented schema keyword: {set(rule).difference(known)}')

    def matches(sub):
        try:
            schema(value, doc, sub)
            return True
        except Invalid:
            return False

    if '$ref' in rule:
        uri, name = rule['$ref'].split('#/$defs/')
        owner = SCHEMAS[uri] if uri else doc
        schema(value, owner, owner['$defs'][name])
    if 'type' in rule:
        types = {'object': dict, 'array': list, 'integer': int, 'string': str, 'null': type(None), 'boolean': bool}
        need(type(value) is types[rule['type']], 'schema type')
    if 'enum' in rule:
        need(value in rule['enum'], 'schema enum')
    if 'const' in rule:
        need(type(value) is type(rule['const']) and value == rule['const'], 'schema constant')
    if isinstance(value, dict):
        fields = rule.get('properties', {})
        need(len(value) <= rule.get('maxProperties', len(value)), 'object size')
        extra = rule.get('additionalProperties', True)
        if extra is False:
            need(value.keys() <= fields.keys(), 'unknown control field')
        elif isinstance(extra, dict):
            for key in value.keys() - fields.keys():
                schema(value[key], doc, extra)
        need(value.keys() >= set(rule.get('required', [])), 'missing control field')
        for k in fields.keys() & value.keys():
            schema(value[k], doc, fields[k])
    if isinstance(value, list):
        need(rule.get('minItems', 0) <= len(value) <= rule.get('maxItems', len(value)), 'array length')
        if rule.get('uniqueItems'):
            need(len(set(map(compact, value))) == len(value), 'duplicate array item')
        prefix = rule.get('prefixItems', [])
        for i, item in enumerate(value):
            schema(item, doc, prefix[i] if i < len(prefix) else rule.get('items', True))
    if isinstance(value, str):
        need(rule.get('minLength', 0) <= len(value) <= rule.get('maxLength', len(value)), 'string length')
        if 'pattern' in rule:
            # These contracts use anchored ECMA patterns ($ is the actual end, even after LF).
            pattern = rule['pattern']
            if not (pattern.startswith('^') and pattern.endswith('$')):
                raise RuntimeError(f'unimplemented unanchored pattern: {pattern}')
            need(re.fullmatch(pattern, value) is not None, 'string pattern')
    if type(value) is int:
        need(rule.get('minimum', value) <= value <= rule.get('maximum', value), 'integer range')
    if 'oneOf' in rule:
        need(sum(matches(s) for s in rule['oneOf']) == 1, 'schema alternative')
    if 'not' in rule:
        need(not matches(rule['not']), 'forbidden field or value')
    if 'if' in rule:
        schema(value, doc, rule.get('then' if matches(rule['if']) else 'else', True))


# The run-record operation IDs of the contract page's table.
OPERATIONS = {'regen.' + n for n in (
    'capabilities convert normalize rules model measure measure-time explore measure-set trace roundtrip '
    'requirement-set map source-index select operate render site serve documentation documentation-assembly '
    'diagram graph verify-inventory recover identity build executable editor-session evidence-list '
    'evidence-read evidence-unpack').split()}


def control(raw, name):
    need(not raw.startswith(b'\xef\xbb\xbf'), 'noncanonical control')
    if name == 'run-summary':
        need(len(raw) <= 4096, 'summary byte limit')
    doc = json.loads(raw.decode('utf-8'), object_pairs_hook=unique_fields)
    if name != 'run-summary':
        need(compact(doc) == raw, 'noncanonical control')
    # The current summary schema also admits the frozen version 1 record.
    schema(doc, SCHEMAS_BY_NAME[name])
    if name == 'run-summary':
        for counts in doc['counts'].values():
            if counts != 'not_measured':
                need(sum(n for k, n in counts.items() if k != 'denominator') == counts['denominator'],
                     'summary denominator')
    return doc


def ordered(rows, *keys):
    pairs = [tuple(row[k] for k in keys) for row in rows]
    need(pairs == sorted(set(pairs)), 'wrong order or duplicate key: ' + ','.join(keys))
    return dict(zip(pairs, rows))


def member_layout(rows):
    ordered(rows, 'stage', 'path')
    for r in rows:
        path, stage = r['path'], r['stage']
        if stage == 'main':
            parts = path.split('/')
            grammar = SCHEMAS['urn:regen:run-evidence:1']['$defs']['stage']['pattern']
            need(not any(re.fullmatch(grammar, '/'.join(parts[:i])) for i in range(1, min(6, len(parts)))),
                 'stage prefix')
        else:
            need(path.startswith(stage + '/'), 'stage prefix')
    need([(r['stage'], r['path']) for r in rows if r['role'] == 'run'] == [('main', 'run.json')], 'run role')


def portable(names):
    files, dirs = set(), {}
    for path in names:
        parts = path.split('/')
        need(0 < len(path) <= 4096 and all(re.fullmatch(r'[A-Za-z0-9._@+-]+', p) and not p.endswith('.')
             and not re.fullmatch(r'(?i:con|prn|aux|nul|com[0-9]|lpt[0-9])', p.split('.')[0])
             for p in parts), 'nonportable path')
        for i in range(1, len(parts)):
            prefix = '/'.join(parts[:i]); key = prefix.lower()
            need(key not in files and dirs.setdefault(key, prefix) == prefix, 'path collision')
        key = path.lower()
        need(key not in files and key not in dirs, 'path collision')
        files.add(key)


def check_headers(raw):
    """Check raw fields before zipfile interprets offsets, names or ZIP64 extensions."""
    need(len(raw) <= 2**31, 'archive byte limit')
    need(len(raw) >= 22 and raw[-22:-18] == b'PK\x05\x06', 'end record not at EOF')
    disk, start, n, total, size, central, comment = struct.unpack_from('<4H2IH', raw, len(raw) - 18)
    need(disk == start == 0, 'multiple disks')
    need(comment == 0, 'archive comment')
    if central + size != len(raw)-22:
        need(size != 0xffffffff and central != 0xffffffff and raw[-42:-38] != b'PK\x06\x07', 'ZIP64')
    need(n == total <= 65534, 'raw entry count')
    need(central + size == len(raw) - 22, 'central directory extent')
    off, cd, expanded = 0, central, 0
    names = []
    for _ in range(total):
        need(cd + 46 <= len(raw)-22 and raw[cd:cd+4] == b'PK\x01\x02', 'central header')
        (made, needed, flags, method, time, date, crc, packed, length, namesize, extra, note,
         disk, internal, external, offset) = struct.unpack_from('<6H3I5H2I', raw, cd+4)
        need(max(length, packed, offset) != 0xffffffff, 'ZIP64')
        need((made, needed) == (0x0314, 20), 'central version')
        need(flags == 0, 'central flags')
        need(method == 8, 'method is not DEFLATE')
        need((time, date) == (0, 33), 'central timestamp')
        need(not (extra or note), 'central extra or comment')
        need(disk == 0, 'multiple disks')
        need((internal, external) == (0, 0o100644 << 16), 'entry attributes')
        name = raw[cd+46:cd+46+namesize]
        need(name.isascii(), 'nonportable path')
        names.append(name.decode('ascii'))
        cd += 46 + namesize
        need(off == offset and raw[off:off+4] == b'PK\x03\x04', 'local order or offset')
        need(struct.unpack_from('<5H3I2H', raw, off+4) ==
             (20, 0, 8, 0, 33, crc, packed, length, namesize, 0), 'local header mismatch')
        off += 30
        need(raw[off:off+namesize] == name, 'local name mismatch')
        off += namesize
        expanded += length
        need(expanded <= 2**31, 'expanded byte limit')
        stream = zlib.decompressobj(-15)
        try:
            data = stream.decompress(raw[off:off+packed], length+1)
        except zlib.error as exc:
            raise Invalid('malformed DEFLATE') from exc
        need(len(data) == length and stream.eof and not stream.unused_data and not stream.unconsumed_tail,
             'DEFLATE extent')
        need(zlib.crc32(data) == crc, 'stream CRC')
        off += packed
    need(off == central and cd == len(raw)-22, 'entry extents')
    need(len(set(names)) == n, 'duplicate name')
    portable(names)
    return names


def qualified(stage, key):
    return key if stage == 'main' else f'{stage}/{key}'


def compact_rows(stage, read):
    """Resolve the compact format used by the frozen conversion, in its own stage."""
    def member(name):
        return json.loads(read(qualified(stage, f'format-{name}.json')))

    def units(name):
        doc = member(name + '-units')
        index = {}
        for universe, occurrence, span, path in doc[3:]:
            key = f'0/{universe}/{occurrence}'
            need(key not in index, 'unit population')
            need(span is None or 0 <= span[0] <= span[1] <= doc[1]['bytes'], 'unit span')
            index[key] = (path, span)
        return index

    src, dst = units('source'), units('output')
    dispositions, provenance = member('dispositions'), member('provenance')
    need([r[0] for r in dispositions[5:]] == list(src), 'disposition population')
    joined = []
    for owner, outcome, targets, policy, reason in dispositions[5:]:
        need(all(t in dst for t in targets), 'target index')
        need(0 <= reason < len(dispositions[4]), 'disposition reason')
        joined.append((src[owner], outcome, [dst[t] for t in targets], policy, dispositions[4][reason]))
    for owner, sources, _, op, reason in provenance[7:]:
        need(owner in dst, 'edge owner')
        need(0 <= op < len(provenance[5]) and 0 <= reason < len(provenance[6]), 'edge dictionary index')
        for source in sources:
            if isinstance(source, str):
                need(source in src, 'edge source index')
            else:
                artifact, start, end, _ = source
                need(0 <= artifact < len(provenance[3]) and 0 <= start <= end <= provenance[3][artifact]['bytes'],
                     'edge span')
    return joined


def actual_checks(run, index, roles, read):
    checks = ordered(run['checks'], 'stage', 'id')
    need(list(map(list, checks)) == run['selection']['checks'], 'selected checks differ from entries')
    for c in checks.values():
        need(tuple(c['checker']) in index, 'unbound checker')
        if ref := c['observation']:
            need(roles.get((c['stage'], ref['path'])) == 'native-observation', 'observation stage or role')
            # A followed document is read strictly: a repeated object name makes a pointer ambiguous.
            def unique(pairs):
                need(not RESERVED & {k for k, _ in pairs}, 'reserved serde key')
                need(len({k for k, _ in pairs}) == len(pairs), 'repeated observation name')
                return dict(pairs)
            target = json.loads(read(ref['path']), object_pairs_hook=unique)
            for token in ref['pointer'].split('/')[1:]:
                token = token.replace('~1', '/').replace('~0', '~')
                if isinstance(target, list):
                    need(re.fullmatch(r'0|[1-9][0-9]*', token) and int(token) < len(target), 'bad pointer')
                    token = int(token)
                else:
                    need(isinstance(target, dict) and token in target, 'bad pointer')
                target = target[token]
            node, = json.loads(read(ref['path']))['nodes']
            validators = {(v['role'], qualified(c['stage'], v['id'])) for v in node['format_validators']
                          if v['id'] == c['id']}
            need(tuple(c['checker']) in validators, 'native checker key')
            need(target == 'actual_inputs_and_outputs_checked_by_registered_parser' and c['outcome'] == 'passed'
                 and ref['pointer'] == '/nodes/0/format_validity', 'native result')
    return checks


def archive(path):
    need(path.stat().st_size <= 2**31, 'archive byte limit')
    names = check_headers(path.read_bytes())
    with zipfile.ZipFile(path) as z:
        need(names[:1] == ['manifest.json'], 'manifest not first')
        m = control(z.read('manifest.json'), 'run-evidence'); rows = m['members']
        member_layout(rows)
        expected = ['manifest.json', *(r['path'] for r in rows)]
        need(not set(expected).difference(names), 'missing member')
        need(not set(names).difference(expected), 'extra member')
        need(names == expected, 'archive member order')
        for r in rows:
            data = z.read(r['path'])  # also checks CRC
            need(len(data) == r['bytes'], 'member length')
            need(sha(data) == r['sha256'], 'member digest')
        run = control(z.read('run.json'), 'run'); select = run['selection']
        need(m['operation'] in OPERATIONS, 'unknown operation')
        need(m['operation'] == run['operation'] and m['evidence'] == select['evidence'], 'selection mismatch')
        index = ordered(run['bindings'], 'role', 'key')
        for side in ('inputs', 'outputs'):
            for k, b in ordered(m[side], 'role', 'key').items():
                need(index.get(k) == b, 'binding mismatch')
        checks = actual_checks(run, index, {(r['stage'], r['path']): r['role'] for r in rows}, z.read)
        # The pinned conversion completed one stage and declared both format validators.
        need(Counter(r['role'] for r in rows) == Counter(FORMAT_ROLES | {'native-observation', 'run'}), 'format roles')
        native = json.loads(z.read('native-observation.json')); node, = native['nodes']
        for x in native['closure']:
            b = index.get((x['role'], x['id']))
            need(b and (b['bytes'], b['sha256']) == (x['bytes'], x['sha256']), 'native closure mismatch')
        digests = {b['sha256'] for b in index.values()}
        native_digests = set(re.findall(r'"([0-9a-f]{64})"', json.dumps(native)))
        need(native_digests <= digests and json.loads(z.read('format-provenance.json'))[2] in digests,
             'unbound native identity')
        params = dict(select['parameters'])
        options = params.pop('options', [])
        need(params == {k: native['convenience'][k] for k in params}, 'parameter mismatch')
        need([n for n, _ in options] == sorted({n for n, _ in options}), 'option order or duplicate')
        for _, text in options:
            try:
                value = json.loads(text, object_pairs_hook=unique_fields)
            except ValueError as exc:
                raise Invalid('noncanonical option') from exc
            need(compact(value).decode() == text, 'noncanonical option')
        need(options == [['source', '["source","input"]']], 'effective options')
        compact_rows('main', z.read)
        need({(c['id'], *c['checker']) for c in checks.values()} ==
             {(v['id'], v['role'], v['id']) for v in node['format_validators']}, 'native selection')
        need(m['producer'] == {'version': node['implementation']['version'],
                               'sha256': node['implementation']['package_sha256']}, 'producer identity')
        # A retained member is the one its stage's records bind under its role.
        for r in rows:
            same = [b for (role, _), b in index.items() if role == r['role']]
            need(not same or any((b['bytes'], b['sha256']) == (r['bytes'], r['sha256']) for b in same),
                 'retained member binding')
        return m


def header_cases(directory, sparse=True):
    """Write each altered container of the small vector; yield its case, reason and path.

    The archive-length case needs a file one byte over 2 GiB. With sparse=False it is not
    written (the path is None): a reader in another language checks that limit on its own,
    without relying on sparse files."""
    original = (FIXTURES / 's.zip').read_bytes()
    end = len(original) - 22
    cd, = struct.unpack_from('<I', original, end+16)
    nlen, = struct.unpack_from('<H', original, 26)
    data = 30 + nlen
    packed, = struct.unpack_from('<I', original, 18)
    cd2 = cd + 46 + nlen
    # (offset, unsigned little-endian width, replacement), relative to the original archive.
    cases = {
        'made by': ('central version', [(cd+4, 2, 0x0315)]),
        'creator OS': ('central version', [(cd+4, 2, 20)]),
        'central needed': ('central version', [(cd+6, 2, 21)]),
        'local needed': ('local header mismatch', [(4, 2, 21)]),
        'encrypted': ('central flags', [(6, 2, 1), (cd+8, 2, 1)]),
        'descriptor flag': ('central flags', [(6, 2, 8), (cd+8, 2, 8)]),
        'other flags': ('central flags', [(6, 2, 2048), (cd+8, 2, 2048)]),
        'local flags': ('local header mismatch', [(6, 2, 8)]),
        'local method': ('local header mismatch', [(8, 2, 0)]),
        'DOS time': ('central timestamp', [(10, 2, 1), (cd+12, 2, 1)]),
        'DOS date': ('central timestamp', [(12, 2, 34), (cd+14, 2, 34)]),
        'local time': ('local header mismatch', [(10, 2, 2)]),
        'local date': ('local header mismatch', [(12, 2, 34)]),
        'local CRC': ('local header mismatch', [(14, 4, 0)]),
        'stream CRC': ('stream CRC', [(14, 4, 0), (cd+16, 4, 0)]),
        'local compressed length': ('local header mismatch', [(18, 4, 0)]),
        'local logical length': ('local header mismatch', [(22, 4, 0)]),
        'local name length': ('local header mismatch', [(26, 2, 2)]),
        'local extra': ('local header mismatch', [(28, 2, 1)]),
        'local name': ('local name mismatch', [(30, 1, ord('M'))]),
        'truncated stream': ('DEFLATE extent', [(18, 4, packed-1), (cd+20, 4, packed-1)]),
        'surplus compressed data': ('DEFLATE extent', [(18, 4, packed+1), (cd+20, 4, packed+1)]),
        'malformed stream': ('malformed DEFLATE', [(data, 1, 7)]),
        'expanded length': ('DEFLATE extent', [(22, 4, 42), (cd+24, 4, 42)]),
        'expanded cap': ('expanded byte limit', [(22, 4, 2**31+1), (cd+24, 4, 2**31+1)]),
        'ZIP64 length': ('ZIP64', [(cd+24, 4, 0xffffffff)]),
        'entry extra': ('central extra or comment', [(cd+30, 2, 1)]),
        'entry comment': ('central extra or comment', [(cd+32, 2, 1)]),
        'entry disk': ('multiple disks', [(cd+34, 2, 1)]),
        'internal attributes': ('entry attributes', [(cd+36, 2, 1)]),
        'external low bits': ('entry attributes', [(cd+38, 4, (0o100644 << 16) | 1)]),
        'symlink entry': ('entry attributes', [(cd+38, 4, 0o120777 << 16)]),
        'directory entry': ('entry attributes', [(cd+38, 4, 0o40755 << 16)]),
        'overlapping offsets': ('local order or offset', [(cd2+42, 4, 0)]),
        'offset gap': ('local order or offset', [(cd2+42, 4, data+packed+1)]),
        'local signature': ('local order or offset', [(0, 4, 0)]),
        'central signature': ('central header', [(cd, 4, 0)]),
        'end disk': ('multiple disks', [(end+4, 2, 1)]),
        'directory disk': ('multiple disks', [(end+6, 2, 1)]),
        'disk count': ('raw entry count', [(end+8, 2, 1)]),
        'raw count limit': ('raw entry count', [(end+8, 2, 65535), (end+10, 2, 65535)]),
        'unaccounted entry': ('entry extents', [(end+8, 2, 7), (end+10, 2, 7)]),
        'central size': ('central directory extent', [(end+12, 4, 0)]),
        'archive comment': ('archive comment', [(end+20, 2, 1)]),
        'prefix': ('local order or offset', [(end+16, 4, cd+1)]),
        'padding': ('entry extents', [(end+16, 4, cd+1)]),
        'central order': ('local order or offset', []),
        'ZIP64 end records': ('ZIP64', []),
        'archive cap': ('archive byte limit', []),
    }
    for n, (case, (reason, patches)) in enumerate(cases.items()):
        raw = bytearray(original)
        for at, width, value in patches:
            raw[at:at+width] = value.to_bytes(width, 'little')
        if case == 'prefix': raw[:0] = b'x'
        if case == 'padding': raw[cd:cd] = b'x'
        if case == 'central order':
            size = 46 + struct.unpack_from('<H', raw, cd2+28)[0]
            raw[cd:cd2+size] = raw[cd2:cd2+size] + raw[cd:cd2]
        if case == 'ZIP64 end records':
            raw[end:end] = (struct.pack('<4sQ2H2I4Q', b'PK\x06\x06', 44, 45, 45, 0, 0, 8, 8, end-cd, cd)
                            + struct.pack('<4sIQI', b'PK\x06\x07', 0, end, 1))
        if case == 'archive cap' and not sparse:
            yield case, reason, None
            continue
        path = directory / f'header-{n:02}.zip'
        path.write_bytes(raw)
        if case == 'archive cap':
            with path.open('ab') as f: f.truncate(2**31+1)
        yield case, reason, path


def structure_cases(directory):
    """Write each altered member or control of the small vector; yield its case, reason and path."""
    with zipfile.ZipFile(FIXTURES / 's.zip') as z:
        original = [(i, z.read(i)) for i in z.infolist()]
    cases = {'digest':'member digest', 'missing':'missing member', 'extra':'extra member',
             'duplicate':'duplicate name', 'escape':'nonportable path', 'stored':'method is not DEFLATE',
             'trailer':'end record not at EOF', 'field':'unknown control field', 'unchecked':'selected checks differ',
             'unsorted':'wrong order', 'unbound':'unbound checker', 'pointer':'bad pointer', 'role':'format roles',
             'repeated field':'duplicate control field', 'newline':'noncanonical control', 'physical order':'archive member order',
             'inventory substituted':'retained member binding', 'observation repeated name':'repeated observation name'}
    aliases = {'case alias': 'Format-inventory.json', 'device alias': 'sub/NuL.txt',
               'file-directory conflict': 'format-inventory.json/x', 'absolute name': '/outside',
               'empty component': 'sub//x', 'dot component': 'sub/./x', 'trailing dot': 'sub./x',
               'invalid punctuation': 'a:b', 'too long': 'x'*4097}
    cases.update({k: 'path collision' if k in ('case alias', 'file-directory conflict') else 'nonportable path'
                  for k in aliases})
    cases.update({'wrong tag':'schema constant', 'default origin':'schema enum', 'named option':'forbidden field',
                  'bad option spelling':'string pattern', 'noncanonical option':'noncanonical option',
                  'duplicate option':'option order or duplicate', 'unknown option':'effective options',
                  'path option':'effective options', 'selection':'selection mismatch', 'binding':'binding mismatch',
                  'invalid outcome':'schema enum', 'wrong outcome':'native result', 'observation stage':'observation stage',
                  'null observation':'schema constant', 'bad observation path':'schema alternative',
                  'member length':'member length', 'invalid stage':'string pattern', 'misplaced stage':'stage prefix',
                  'manifest not first':'manifest not first', 'extra run':'run role', 'archive file comment':'end record not at EOF',
                  'real entry extra':'central extra or comment', 'real entry comment':'central extra or comment',
                  'missing slot':'missing control field', 'producer':'producer identity'})
    # Further ways of breaking a guaranteed rule, one each.
    cases.update({'run newline': 'noncanonical control', 'run repeated field': 'duplicate control field', 'manifest bom': 'noncanonical control', 'reordered keys': 'noncanonical control', 'manifest field': 'unknown control field', 'manifest missing field': 'missing control field', 'outputs unsorted': 'wrong order', 'bindings unsorted': 'wrong order', 'checks unsorted': 'wrong order', 'unknown phase': 'string pattern', 'root claims a stage': 'stage prefix', 'check stage grammar': 'string pattern', 'no run': 'run role', 'run elsewhere': 'run role', 'unknown operation': 'unknown operation', 'options unsorted': 'option order or duplicate', 'empty options': 'array length', 'empty slot': 'string length', 'output digest': 'binding mismatch', 'input length': 'binding mismatch', 'unselected check': 'selected checks differ', 'observation role': 'observation stage', 'missing observation member': 'observation stage', 'pointer syntax': 'schema alternative',
                  'observation reparsed': 'reserved serde key', 'control marker': 'reserved serde key',
                  'run role at another path': 'run role'})
    # Rebind each changed native member so that it reaches the compact join, not a stale digest.
    row_cases = {
        'missing disposition': ('dispositions', lambda d: d.pop(), 'disposition population'),
        'wrong target': ('dispositions', lambda d: d[-1][2].append('0/3/9000'), 'target index'),
        'bad reason': ('dispositions', lambda d: d[5].__setitem__(4, -1), 'disposition reason'),
        'invalid span': ('source-units', lambda d: d[3].__setitem__(2, [0, 43]), 'unit span'),
        'wrong edge owner': ('provenance', lambda d: d[7].__setitem__(0, '1/0/0'), 'edge owner'),
        'wrong edge source': ('provenance', lambda d: d[7].__setitem__(1, ['1/0/0']), 'edge source index'),
        'wrong edge index': ('provenance', lambda d: d[7].__setitem__(3, -1), 'edge dictionary index'),
        'invalid edge span': ('provenance', lambda d: d[7][1][0].__setitem__(2, 43), 'edge span'),
        # Well-typed indices one past their dictionary, so that the dictionary bound refuses them.
        'reason past dictionary': ('dispositions', lambda d: d[5].__setitem__(4, len(d[4])), 'disposition reason'),
        'operation past dictionary': ('provenance', lambda d: d[7].__setitem__(3, len(d[5])), 'edge dictionary index'),
        'edge reason past dictionary': ('provenance', lambda d: d[7].__setitem__(4, len(d[6])), 'edge dictionary index'),
    }
    cases.update({k: reason for k, (_, _, reason) in row_cases.items()})
    for n, (case, reason) in enumerate(cases.items()):
        items = deepcopy(original); m = json.loads(items[0][1]); run = json.loads(items[-1][1])
        if case == 'digest': m['members'][0]['sha256'] = '0'*64
        if case == 'missing': items.pop(1)
        if case in ('extra', 'duplicate', 'escape'):
            info = deepcopy(items[1][0]); info.filename = {'extra':'extra.json','duplicate':info.filename,'escape':'../outside'}[case]
            items.append((info, items[1][1]))
        if case in aliases:
            info = deepcopy(items[1][0]); info.filename = aliases[case]
            items.append((info, items[1][1]))
        if case == 'stored': items[1][0].compress_type = zipfile.ZIP_STORED
        if case == 'inventory substituted':
            # Only the manifest row follows; the run, the receipt and the outputs still bind the original.
            i = next(i for i, (info, _) in enumerate(items) if info.filename == 'format-inventory.json')
            items[i] = items[i][0], b'{}'
            m['members'][i-1].update(bytes=2, sha256=sha(b'{}'))
        if case == 'field': run['selection']['parameters']['surprise'] = 1
        if case == 'unchecked': run['checks'].pop()
        if case == 'unsorted': m['members'].reverse()
        if case == 'physical order': items[1], items[2] = items[2], items[1]
        if case == 'unbound': run['checks'][0]['checker'][1] = 'absent'
        if case == 'pointer': run['checks'][0]['observation']['pointer'] = '/nodes/1'
        if case == 'role': m['members'][0]['role'] = 'output-inventory'
        p = run['selection']['parameters']
        if case == 'missing slot': del p['conversion']
        if case == 'wrong tag': m['format'] = 'regen.run/1'
        if case == 'default origin': run['selection']['origin'] = 'default'
        if case == 'named option': p['options'][0][0] = 'request_id'
        if case == 'bad option spelling': p['options'][0][0] = 'needs-config'
        if case == 'noncanonical option': p['options'][0][1] = '["source", "input"]'
        if case == 'duplicate option': p['options'] *= 2
        if case == 'unknown option': p['options'][0][0] = 'other'
        if case == 'path option': p['options'][0][1] = '"/tmp/input"'
        if case == 'selection': run['operation'] = 'regen.normalize'
        if case == 'binding': m['inputs'][0]['key'] = 'absent'
        if case == 'invalid outcome': run['checks'][0]['outcome'] = 'ok'
        if case == 'wrong outcome': run['checks'][0]['outcome'] = 'refused'
        if case == 'observation stage': run['checks'][0]['observation']['path'] = 'inverse/native-observation.json'
        if case == 'bad observation path': run['checks'][0]['observation']['path'] = 'a/../native.json'
        if case == 'null observation': run['checks'][0]['observation'] = None
        if case == 'producer': m['producer']['sha256'] = '0'*64
        if case == 'observation repeated name':
            # The followed name appears twice with the same value; only the manifest row follows.
            i = next(i for i, (info, _) in enumerate(items) if info.filename == 'native-observation.json')
            pair = b'"format_validity":"actual_inputs_and_outputs_checked_by_registered_parser"'
            body = items[i][1].replace(pair, pair + b',' + pair)
            items[i] = items[i][0], body
            m['members'][i-1].update(bytes=len(body), sha256=sha(body))
        if case == 'member length': m['members'][0]['bytes'] += 1
        if case == 'observation reparsed':
            # The literal document holds only the private key; its string is the receipt.
            i = next(i for i, (info, _) in enumerate(items) if info.filename == 'native-observation.json')
            body = compact({'$serde_json::private::RawValue': items[i][1].decode()})
            items[i] = items[i][0], body
            m['members'][i-1].update(bytes=len(body), sha256=sha(body))
        if case == 'control marker':
            m['producer'] = {'$serde_json::private::RawValue': compact(m['producer']).decode()}
        if case == 'run role at another path':
            # run.json stays readable under another role; a row of role run names another path.
            info = deepcopy(items[-1][0]); info.filename = 'zz-run.json'
            items.append((info, items[-1][1]))
            m['members'][-1]['role'] = 'primary'
            m['members'].append(dict(m['members'][-1], path='zz-run.json', role='run'))
        if case == 'manifest field': m['surprise'] = 1
        if case == 'manifest missing field': del m['producer']
        if case == 'outputs unsorted': m['outputs'].reverse()
        if case == 'bindings unsorted': run['bindings'].reverse()
        if case == 'checks unsorted':
            run['checks'].reverse(); run['selection']['checks'].reverse()
        if case == 'unknown phase': m['members'][0]['stage'] = 'case/0/sideways'
        if case == 'pointer syntax': run['checks'][0]['observation']['pointer'] = 'nodes/0/format_validity'
        if case == 'root claims a stage':
            info = deepcopy(items[1][0]); info.filename = 'case/0/main/' + info.filename
            items[1] = (info, items[1][1]); m['members'][0]['path'] = info.filename
        if case == 'check stage grammar':
            run['checks'][0]['stage'] = run['selection']['checks'][0][0] = 'case/01/main'
        if case == 'no run':
            del m['members'][-1]; items.pop()
        if case == 'run elsewhere':
            info = deepcopy(items[-1][0]); info.filename = 'zz-run.json'
            items[-1] = (info, items[-1][1]); m['members'][-1]['path'] = 'zz-run.json'
        if case == 'unknown operation': m['operation'] = run['operation'] = 'regen.nothing'
        if case == 'options unsorted': p['options'] = [p['options'][0], ['loss', '"x"']]
        if case == 'empty options': p['options'] = []
        if case == 'empty slot': p['conversion'] = ''
        if case == 'output digest': m['outputs'][0]['sha256'] = '0'*64
        if case == 'input length': m['inputs'][0]['bytes'] += 1
        if case == 'unselected check': run['selection']['checks'].pop()
        if case == 'observation role': run['checks'][0]['observation']['path'] = 'format-inventory.json'
        if case == 'missing observation member': run['checks'][0]['observation']['path'] = 'other.json'
        if case == 'invalid stage': m['members'][0]['stage'] = 'case/01/main'
        if case == 'misplaced stage': m['members'][0]['stage'] = 'forward'
        if case == 'extra run': m['members'][0]['role'] = 'run'
        if case == 'real entry extra': items[0][0].extra = struct.pack('<HH', 42, 0)
        if case == 'real entry comment': items[0][0].comment = b'note'
        if case in row_cases:
            suffix, mutate, _ = row_cases[case]
            i = next(i for i, (info, _) in enumerate(items) if info.filename == f'format-{suffix}.json')
            data = json.loads(items[i][1]); mutate(data); body = compact(data)
            items[i] = items[i][0], body
            m['members'][i-1].update(bytes=len(body), sha256=sha(body))
        if run != json.loads(original[-1][1]) or case in ('run newline', 'run repeated field'):
            body = compact(run)
            if case == 'run newline': body += b'\n'
            if case == 'run repeated field': body = b'{"bindings":[],' + body[1:]
            items[-1] = (items[-1][0], body)
            m['members'][-1].update(bytes=len(body), sha256=sha(body))
        manifest = compact(m)
        if case == 'repeated field': manifest = b'{"evidence":"complete",' + manifest[1:]
        if case == 'newline': manifest += b'\n'
        if case == 'manifest bom': manifest = b'\xef\xbb\xbf' + manifest
        if case == 'reordered keys':
            manifest = json.dumps(dict(reversed(list(m.items()))), separators=(',', ':')).encode()
        items[0] = (items[0][0], manifest)
        path = directory / f'member-{n:02}.zip'
        if case == 'manifest not first': items[0], items[1] = items[1], items[0]
        with warnings.catch_warnings(), zipfile.ZipFile(path, 'w') as z:
            warnings.filterwarnings('ignore', 'Duplicate name:', UserWarning)
            if case == 'archive file comment': z.comment = b'note'
            for info, data in items:
                z.writestr(info, data)
        if case == 'trailer':
            with path.open('ab') as f: f.write(b'x')
        yield case, reason, path


class GuideSelection(unittest.TestCase):
    def test_component_guide(self):
        contract = CONTRACTS.parents[1] / 'regen-cli/contracts/guide-selection.schema.json'
        doc = json.loads(contract.read_bytes())
        page = {'source': 'intro.md', 'title': 'Introduction', 'slug': '', 'id': 'intro'}
        selection = {'format': 'regen.guide-selection/1', 'pages': [page] * 97,
                     'supplementary_roots': [], 'excluded_components': [],
                     'use_components': ['kit/panel'], 'asset_addresses': 'content',
                     'minify': {'html': False, 'css': True, 'js': True}}
        schema(selection, doc)
        for include in [{'source': 'ids.md'}, {'template': 'table.tera', 'data': 'rules.json'}]:
            definitions = {'page': 'intro', 'kind': 'first-cell'}
            schema(dict(selection, includes={'ids': dict(include, defines=definitions)}), doc)
            with self.assertRaises(Invalid):
                schema(dict(selection, includes={'ids': dict(include, defines=dict(definitions, kind='missing'))}), doc)
        includes = {f'part-{i}': {'source': 'ids.md'} for i in range(256)}
        schema(dict(selection, includes=includes), doc)
        with self.assertRaises(Invalid):
            schema(dict(selection, includes=dict(includes, extra={'source':'ids.md'})), doc)
        with self.assertRaises(Invalid):
            schema(dict(selection, pages=[page] * 262145), doc)


class RunEvidence(unittest.TestCase):
    def test_frozen_conversion(self):
        path = FIXTURES / 's.zip'
        # Both files model explicit retention of a frozen 2.0.0 conversion. Neither is a 2.1 run.
        self.assertEqual((path.stat().st_size, sha(path.read_bytes())),
                         (12925, 'e5729a3fbed58d2c309a138c9906e97bc1d159dcdedb4b4b3560dea6055d4d0f'))
        bodies, summary = run_fixture.documents()
        with zipfile.ZipFile(path) as z:
            self.assertEqual(z.namelist(), list(bodies))
            for name, body in bodies.items():
                self.assertEqual(z.read(name), body, name)
            # Compare entire archives under the same encoder. The whole-file pin also checks
            # the reference DEFLATE streams on systems using a different zlib.
            actual, expected = io.BytesIO(), io.BytesIO()
            run_fixture.pack(actual, bodies)
            with zipfile.ZipFile(expected, 'w') as other:
                for info in z.infolist():
                    other.writestr(info, z.read(info), compresslevel=9)
            self.assertEqual(actual.getvalue(), expected.getvalue())
        self.assertEqual((FIXTURES / 's-summary.json').read_bytes(), summary)
        m = archive(path)
        raw = (FIXTURES / 's-summary.json').read_bytes(); s = control(raw, 'run-summary')
        self.assertEqual((s['producer'], s['operation']), (m['producer'], m['operation']))
        for side in ('inputs', 'outputs'):
            tuples = [[b[k] for k in ('role','key','bytes','sha256')] for b in m[side]]
            self.assertEqual(s[side]['set_sha256'], sha(compact(tuples)))
            self.assertEqual((s[side]['count'], s[side]['bytes']), (len(tuples), sum(t[2] for t in tuples)))
            if len(tuples) == 1:
                self.assertEqual(s[side]['sha256'], tuples[0][3])
        with zipfile.ZipFile(path) as z:
            rows = json.loads(z.read('format-dispositions.json'))[5:]
            units = json.loads(z.read('format-source-units.json'))[3:]
        self.assertEqual([r[0] for r in rows], [f'0/{universe}/{occ}' for universe, occ, _, _ in units])
        for i, u in enumerate(UNIVERSES):
            counts = Counter(r[1] for r in rows if int(r[0].split('/')[1]) == i)
            if not counts:
                self.assertEqual(s['counts'][u], 'not_measured')
            else:
                self.assertEqual(s['counts'][u]['denominator'], sum(counts.values()))
                self.assertEqual(counts, Counter({k:v for k,v in s['counts'][u].items() if k != 'denominator'}))
        control(raw.ljust(4096), 'run-summary')
        with self.assertRaisesRegex(Invalid, 'summary byte limit'):
            control(raw.ljust(4097), 'run-summary')
        s['counts']['source_bytes']['denominator'] += 1
        with self.assertRaisesRegex(Invalid, 'summary denominator'):
            control(compact(s), 'run-summary')

    def test_stage_layout(self):
        # Stage coordinates are a projection of one frozen member, not extra executions.
        with zipfile.ZipFile(FIXTURES / 's.zip') as z:
            m = json.loads(z.read('manifest.json'))
        row, run = m['members'][0], m['members'][-1]
        stages = ['case/0/layer/10/forward', 'case/0/layer/2/inverse', 'layer/0/preformat']
        m['members'] = [dict(row, stage=s, path=f"{s}/{row['path']}") for s in stages] + [run]
        schema(m, SCHEMAS['urn:regen:run-evidence:1']); member_layout(m['members'])
        for bad in ('case/00/main', 'layer/1/case/0/main', 'case/-1/forward', 'case/1', 'forward/0', 'other', 'main\n'):
            with self.subTest(stage=bad), self.assertRaisesRegex(Invalid, 'string pattern'):
                schema(bad, SCHEMAS['urn:regen:run-evidence:1'], {'$ref':'#/$defs/stage'})
        with self.assertRaisesRegex(Invalid, 'stage prefix'):
            member_layout([dict(row, stage=stages[0]), run])
        with self.assertRaisesRegex(Invalid, 'wrong order'):
            member_layout([m['members'][1], m['members'][0], run])
        # Identical logical paths and validator IDs in two stages must not cross-resolve.
        original, _ = run_fixture.documents()
        projected, roles, index, checks = {}, {}, {}, []
        for stage in stages[:2]:
            for name in run_fixture.ROLES:
                body = json.loads(original[name])
                if name == 'format-dispositions.json':
                    body[4][body[5][-1]] = stage + ' reason'
                if name == 'format-source-units.json':
                    body[3][3] = [stage]
                projected[qualified(stage, name)] = compact(body)
                roles[stage, qualified(stage, name)] = run_fixture.ROLES[name]
            for c in json.loads(original['run.json'])['checks']:
                c['stage'] = stage
                c['checker'][1] = qualified(stage, c['id'])
                c['observation']['path'] = qualified(stage, c['observation']['path'])
                index[tuple(c['checker'])] = True
                checks.append(c)
        run = dict(checks=checks, selection={'checks': [[c['stage'], c['id']] for c in checks]})
        actual_checks(run, index, roles, projected.__getitem__)
        for stage in stages[:2]:
            joined = compact_rows(stage, projected.__getitem__)
            self.assertEqual((joined[0][0][0], joined[0][-1]), ([stage], stage + ' reason'))
        checks.reverse()
        with self.assertRaisesRegex(Invalid, 'wrong order'):
            actual_checks(run, index, roles, projected.__getitem__)
        checks.reverse()
        checks[0]['checker'] = checks[2]['checker']
        with self.assertRaisesRegex(Invalid, 'native checker key'):
            actual_checks(run, index, roles, projected.__getitem__)
        checks[0]['observation'] = checks[2]['observation']
        with self.assertRaisesRegex(Invalid, 'observation stage'):
            actual_checks(run, index, roles, projected.__getitem__)

    def test_schema_boundaries(self):
        manifest = SCHEMAS['urn:regen:run-evidence:1']
        path = manifest['$defs']['path']
        for name in ('.', '..', '../outside', 'a/./b', 'name.', 'a./b', 'x/', '/x', 'a//b'):
            with self.subTest(path=name), self.assertRaisesRegex(Invalid, 'string pattern'):
                schema(name, manifest, path)
        for name in ('.x', '..x/a.b', 'a/_'):
            schema(name, manifest, path)

    def test_site_processing_schema(self):
        contract = json.loads((CONTRACTS.parent.parent / 'regen-render/contracts'
                               / 'site-processing.schema.json').read_bytes())
        before = b'/**/ a { color: red }'
        after = before[5:]
        asset = {
            'path': 'mount/assets/site.css', 'processor': 'css',
            'input': {'bytes': len(before), 'sha256': sha(before)},
            'delivered': {'bytes': len(after), 'sha256': sha(after)},
            'edits': [{'start': 0, 'end': 5, 'replacement': ''}],
            'derived': {'key': sha(b'key'), 'inputs': [sha(before)], 'recipe': 'css'},
        }
        record = {'format': 'regen.site-processing/1',
                  'package_sha256': sha(b'package'), 'products': []}
        schema(record, contract)
        page = {
            'path': 'mount/index.html', 'processor': 'html',
            'input': {'bytes': 10, 'sha256': sha(b'<p>  x</p>')},
            'delivered': {'bytes': 9, 'sha256': sha(b'<p> x</p>')},
            'edits': [{'start': 3, 'end': 5, 'replacement': ' '}],
        }
        schema(record | {'products': [asset, page]}, contract)
        for field, value in (
            ('path', '../site.css'), ('processor', 'image'),
            ('input', {'bytes': -1, 'sha256': sha(before)}),
            ('delivered', {'bytes': len(after), 'sha256': 'x' * 64}),
            ('edits', [{'start': 0, 'end': 5}]),
            ('edits', [{'start': 0, 'end': 5, 'replacement': []}]),
            ('derived', {'key': sha(b'key'), 'inputs': ['not a digest'], 'recipe': 'css'}),
            ('unexpected', None),
        ):
            with self.subTest(field=field, value=value), self.assertRaises(Invalid):
                schema(record | {'products': [asset | {field: value}]}, contract)

    def test_header_refusals(self):
        with tempfile.TemporaryDirectory() as tmp:
            for case, reason, path in header_cases(Path(tmp)):
                with self.subTest(case=case), self.assertRaisesRegex(Invalid, reason):
                    archive(path)
                path.unlink()

    def test_refusals(self):
        with tempfile.TemporaryDirectory() as tmp:
            for case, reason, path in structure_cases(Path(tmp)):
                with self.subTest(case=case), self.assertRaisesRegex(Invalid, reason):
                    archive(path)


if __name__ == '__main__':
    # `--write DIR` writes every altered archive into DIR with `cases.tsv` (case, reason, file),
    # for a reader in another language to compare its refusals with these reasons.
    import sys
    if sys.argv[1:2] == ['--write'] and len(sys.argv) == 3:
        out = Path(sys.argv[2])
        with (out / 'cases.tsv').open('w', encoding='utf-8', newline='\n') as table:
            for case, reason, path in [*header_cases(out, sparse=False), *structure_cases(out)]:
                table.write(f'{case}\t{reason}\t{path.name if path else "-"}\n')
    else:
        unittest.main()
