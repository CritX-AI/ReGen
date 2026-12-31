#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Index the wire field constraints used by ReGen. No build-time sibling checkout."""
from pathlib import Path
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT.parent / "critx-foundation/crates"
DEST = ROOT / "crates/regen-formats/contracts/foundation-shapes.json"

# The reader implements the finite lexical languages directly. Refuse changes
# to their population until the native recognizers have been reviewed.
LEXICAL = "repo-key hex format gate note deferred id policy key reason text digest printable nonul utc id ref utc pointer badref badhex badid version badver path control term id hex key printable blank ref printable executable environment repo-id tree".split()
patterns = {}
shapes = []
ids = {}
records = {}


def intern(shape):
    key = json.dumps(shape, sort_keys=True)
    if key not in ids:
        ids[key] = len(shapes)
        shapes.append(shape)
    return ids[key]


def index(d, defs):
    if isinstance(d, bool):
        return intern({} if d else {'not': intern({})})
    shape = {}
    for k, v in d.items():
        if k in ('$schema', '$id', '$defs', '$comment', 'title', 'format'):
            continue
        if k == '$ref':
            name = v.split('/')[-1]
            if name == 'value':
                return intern({'type': 'extension'})
            # Draft 2020-12 applies sibling constraints alongside the reference.
            # The older format-specific properties are checked in protocol.rs.
            if name in ('u64', 'count') and 'minimum' in d:
                return index({**defs[name], 'minimum': d['minimum']}, defs)
            if 'pattern' in d:
                rest = {k: v for k, v in d.items() if k != '$ref'}
                return intern({'allOf': [index(defs[name], defs), index(rest, defs)]})
            return index(defs[name], defs)
        if k == 'properties':
            shape['fields'] = {name: index(rule, defs) for name, rule in v.items()}
        elif k in ('not', 'propertyNames', 'if', 'then', 'else', 'items'):
            shape[k] = index(v, defs)
        elif k == 'additionalProperties':
            shape['extra'] = v if isinstance(v, bool) else index(v, defs)
        elif k in ('oneOf', 'anyOf', 'allOf'):
            shape[k] = [index(x, defs) for x in v]
        elif k == 'pattern':
            shape['lex'] = patterns[v]
        elif k in ('minLength', 'maxLength', 'minimum', 'maximum', 'minItems', 'maxItems',
                   'uniqueItems', 'type', 'required', 'const', 'enum', 'dependentRequired'):
            shape[k] = v
        else:
            raise ValueError(k)
    return intern(shape)


def discover(d):
    if isinstance(d, bool):
        return
    if 'pattern' in d:
        patterns.setdefault(d['pattern'], LEXICAL[len(patterns)] if len(patterns) < len(LEXICAL) else None)
    for k in ('$defs', 'properties'):
        for x in d.get(k, {}).values():
            discover(x)
    for k in ('anyOf', 'oneOf', 'allOf'):
        for x in d.get(k, []):
            discover(x)
    for k in ('items', 'propertyNames', 'not', 'additionalProperties', 'if', 'then', 'else'):
        if isinstance(d.get(k), dict):
            discover(d[k])


def obj(fields):
    return {'type': 'object', 'extra': False, 'fields': {k.rstrip('?'): v for k, v in fields.items()},
            'required': [k for k in fields if not k.endswith('?')]}


def review(defs):
    # The two review records have no packaged schemas. Index their closed
    # product and tagged sum types from the 0.3.0 model.
    types = {'String': intern({'type':'string'}), 'bool':intern({'type':'boolean'}),
             'u64':intern({'type':'integer', 'minimum':0, 'maximum':2**64-1}),
             'Sha256Hex':intern({'type':'string','lex':'hex'}),
             'Key':index(defs['key'],defs), 'Bytes':index(defs['bytes'],defs),
             'RecordRef':index(defs['ref'],defs)}
    def either(*choices):
        return intern({'oneOf':list(choices)})
    def array(t):
        return intern({'type':'array','items':t})
    def variant(**fields):
        return either(*(intern(obj({k:v})) for k,v in fields.items()))
    def snake(word):
        return re.sub('([a-z])([A-Z])',r'\1_\2',word).lower()
    model = (SOURCE / "critx-protocol/src/review/model.rs").read_text()
    for name, words in re.findall(r'words!\((\w+)\s*\{([^}]+)\}', model):
        types[name] = intern({'enum':[snake(w.strip()) for w in words.split(',')]})
    types['SessionProvenance'] = intern({'const':'local-session'})
    text = types['String']
    types['Evidence'] = either(types['RecordRef'],types['Bytes'])
    types['Suggestion'] = variant(disposition=text, replacement=text, insertion=text)
    types['Action'] = either(intern({'const':'accept'}),variant(
        apply=intern(obj(dict(proposal=text,edit=text))), reject=intern(obj(dict(reason=text))),
        defer=intern(obj(dict(reason=text,to=text))), resolve=intern(obj(dict(
            reason=text,support=variant(edit=text,disposition=text))))))
    model = re.sub(r'//.*', '', model)
    objects = dict(re.findall(r'object!\(\s*(\w+)\s*\{([^}]+)\}',model))
    def product(name):
        fields = {}
        for k, t in re.findall(r'(\w+):\s*([\w<>]+)',objects[name]):
            if t.startswith('Option<'):
                k += '?'
                t = t[7:-1]
            fields[k] = array(types[t[4:-1]]) if t.startswith('Vec<') else types[t]
        types[name] = intern(obj(fields))
    product('Span')
    types['Target'] = either(*(intern(obj({'kind':intern({'const':name}),**fields})) for name,fields in [
        ('span',{'span':types['Span']}),('quote',{'quote':text,'section?':text,'occurrence?':types['u64']}),
        ('element',{'id':text,'span':types['Span'],'sha256':types['Sha256Hex']}),('section',{'heading':text})]))
    product('Anchor')
    types['CommentTarget'] = variant(anchor=types['Anchor'],remark=text)
    for name in 'Waiver Scope Subject Unit Observation Judgement Actor AgentRun Origin Remark Comment Proposal Disposition Replacement Edit Review'.split():
        product(name)
    records['critx.review/1'] = types['Review']
    unit = intern(obj({'unit':types['Unit'],'judge':types['bool']}))
    records['critx.review-requirements/1'] = intern(obj({'format':text, 'units':intern(
        {'type':'array','items':unit,'maxItems':65536})}))


# CERT records have their own reader. Append evidence after the existing
# shapes to keep the indices for lifecycle, wire and review records stable.
cert = {'assurance-case', 'assurance-set', 'examination', 'policy', 'test-discovery'}
evidence = {'instrumentation-equivalence', 'target-measurement', 'verification-recipe'}
schemas, declarations, repository = [], [], []
for path in sorted(SOURCE.glob('critx-*/schemas/*.schema.json')):
    name = path.name.removesuffix('.schema.json')
    if name.startswith('repo-'):
        repository.append(json.loads(path.read_bytes()))
    elif name not in cert:
        (declarations if name in evidence else schemas).append(json.loads(path.read_bytes()))
for schema in schemas + declarations + repository:
    discover(schema)
assert len(patterns) == len(LEXICAL)
import hashlib
assert hashlib.sha256(json.dumps(list(patterns)).encode()).hexdigest() == "febe62ed2bb60f042917c5e37d1df0839237713b70b07de26e1cbf12c86ac903"
# Retain the historical ADD field set and its original lexical ceilings.
# RecordRef roles for each version are checked separately in protocol.rs.
bundle = schemas.pop(0)
assert bundle['$id'] == 'critx.add-bundle/2'
legacy = json.loads(json.dumps(bundle).replace('add-bundle/2', 'add-bundle/1')
                    .replace('repo-graph/2', 'repo-graph/1')
                    .replace('repo_graph_overlay', 'repo_graph_forge')
                    .replace('repo-graph-overlay', 'repo-graph-forge')
                    .replace('stale_overlay_notes', 'stale_forged_notes'))
defs = legacy['$defs']
defs['key'] = {'type':'string', 'pattern':next(k for k,v in patterns.items() if v == 'key')}
defs['sha256'] = {'type':'string', 'pattern':defs['sha256']['pattern']}
gate = defs['gate']['properties']
for row in [gate['rule_id'], defs['record']['properties']['format'], legacy['properties']['policy_version']]:
    del row['maxLength']
for row in [gate['evidence'], legacy['properties']['reviews'], legacy['properties']['transformations']]:
    del row['maxItems']
for schema in [legacy, *schemas]:
    if '$id' in schema:
        name = schema['properties']['format']['const']
        records[name] = index(schema, schema.get('$defs', {}))
review(next(s['$defs'] for s in schemas if s.get('$id') == 'critx.plan/1'))
for schema in [*declarations, bundle, *repository]:
    records[schema['$id']] = index(schema, schema['$defs'])
assert len(records) == 28
DEST.write_text('{"records":' + json.dumps(records, sort_keys=True) + ',\n"shapes":[\n' +
                ',\n'.join(json.dumps(s, sort_keys=True) for s in shapes) + '\n]}\n')
