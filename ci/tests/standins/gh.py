#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Stand-in for the hosting provider's command-line client (`gh api` only), backed by a directory.

Keeps releases, release assets, tags and a write journal under $STANDIN_GH_STATE. Usage, error
lines ("gh: Not Found (HTTP 404)") and exit codes follow the real client for the calls listed in
README.md. A rule in fail.json makes one operation fail, lose its reply or interrupt the caller.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import sys
from urllib.parse import parse_qs, unquote, urlsplit

import journal

API = 'https://api.github.com/'
UPLOADS = 'https://uploads.github.com/'


class State:
    """The provider's data in a directory: state.json, blobs/<asset id>, journal.jsonl, fail.json."""

    def __init__(self, root):
        self.root = Path(root)
        self.root.mkdir(parents=True, exist_ok=True)
        (self.root / 'blobs').mkdir(exist_ok=True)
        path = self.root / 'state.json'
        self.data = json.loads(path.read_text()) if path.exists() else {
            'repository': None, 'next_id': 1000, 'releases': {}, 'assets': {}, 'refs': {}}

    def save(self):
        (self.root / 'state.json').write_text(json.dumps(self.data, indent=1))

    def new_id(self):
        self.data['next_id'] += 1
        return self.data['next_id']

    def journal(self, operation, **detail):
        with (self.root / 'journal.jsonl').open('a') as out:
            print(json.dumps({'op': operation, **detail}), file=out)
        journal.record('provider', operation, detail.get('name') or detail.get('release'))

    def writes(self):
        path = self.root / 'journal.jsonl'
        return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []

    # Seeding helpers for tests

    def set_tag(self, tag, commit):
        self.data['refs'][f'tags/{tag}'] = {'type': 'commit', 'sha': commit}

    def add_release(self, tag, name='', body='', draft=True, target='main'):
        release_id = self.new_id()
        self.data['releases'][str(release_id)] = {'id': release_id, 'tag_name': tag, 'name': name, 'body': body,
                                                  'draft': draft, 'prerelease': False, 'target_commitish': target}
        return release_id

    def add_asset(self, release_id, name, content, state='uploaded'):
        asset_id = self.new_id()
        (self.root / 'blobs' / str(asset_id)).write_bytes(content)
        self.data['assets'][str(asset_id)] = {
            'id': asset_id, 'release': int(release_id), 'name': name, 'size': len(content), 'state': state,
            'digest': 'sha256:' + hashlib.sha256(content).hexdigest()}
        return asset_id

    # Views

    def asset_view(self, asset):
        repo = self.data['repository']
        return {key: asset[key] for key in ('id', 'name', 'size', 'state', 'digest')} | {
            'url': f'{API}repos/{repo}/releases/assets/{asset["id"]}', 'content_type': 'application/octet-stream'}

    def release_view(self, release):
        repo = self.data['repository']
        assets = [self.asset_view(a) for a in self.data['assets'].values() if a['release'] == release['id']]
        return release | {'upload_url': f'{UPLOADS}repos/{repo}/releases/{release["id"]}/assets{{?name,label}}',
                          'assets': sorted(assets, key=lambda a: a['id'])}


class Failure(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


def interrupt():
    """Kill the caller, as a lost runner would, then end this process."""
    os.kill(os.getppid(), getattr(signal, 'SIGKILL', signal.SIGTERM))
    sys.exit(137)


def rule_for(state, operation):
    path = state.root / 'fail.json'
    if not path.exists():
        return None
    rules = json.loads(path.read_text())
    for rule in rules:
        if re.fullmatch(rule['op'], operation) and rule.get('times', 1) > 0:
            if rule.get('skip', 0) > 0:
                rule['skip'] -= 1
                path.write_text(json.dumps(rules))
                return None
            rule['times'] = rule.get('times', 1) - 1
            path.write_text(json.dumps(rules))
            return rule
    return None


def apply_rule(state, operation, when):
    """Act on a rule for this operation: 'error' before the write, 'drop' or 'interrupt' after it."""
    rule = state.pending.get(operation) if hasattr(state, 'pending') else None
    if rule is None:
        return
    how = rule.get('how', 'error')
    if when == 'before' and how in ('error', 'interrupt-before'):
        state.journal('failed', target=operation, how=how)
        if how == 'interrupt-before':
            interrupt()
        raise Failure(rule.get('status', 500), rule.get('message', 'Server Error'))
    if when == 'after' and how in ('drop', 'interrupt'):
        state.save()
        if how == 'interrupt':
            interrupt()
        raise Failure(None, rule.get('message', 'connection reset by peer'))


def parse(argv):
    if not argv or argv[0] != 'api':
        raise Failure(None, f'unknown command "{argv[0] if argv else ""}" for "gh" (stand-in implements api only)')
    options = {'method': None, 'headers': {}, 'input': None, 'fields': {}, 'paginate': False, 'slurp': False}
    endpoint = None
    args = iter(argv[1:])
    for arg in args:
        if arg in ('-X', '--method'):
            options['method'] = next(args)
        elif arg in ('-H', '--header'):
            key, _, value = next(args).partition(':')
            options['headers'][key.strip().lower()] = value.strip()
        elif arg == '--input':
            options['input'] = next(args)
        elif arg in ('-f', '--raw-field', '-F', '--field'):
            key, _, value = next(args).partition('=')
            if arg in ('-F', '--field'):
                value = {'true': True, 'false': False, 'null': None}.get(value, int(value) if value.isdigit() else value)
            options['fields'][key] = value
        elif arg == '--paginate':
            options['paginate'] = True
        elif arg == '--slurp':
            options['slurp'] = True
        elif arg.startswith('-'):
            raise Failure(None, f'unknown flag: {arg}')
        elif endpoint is None:
            endpoint = arg
        else:
            raise Failure(None, f'accepts 1 arg(s), received {len([endpoint, arg])}')
    if endpoint is None:
        raise Failure(None, 'accepts 1 arg(s), received 0')
    if options['slurp'] and not options['paginate']:
        raise Failure(None, '`--paginate` required when passing `--slurp`')
    method = options['method'] or ('POST' if options['fields'] or options['input'] else 'GET')
    return method, endpoint, options


def handle(state, method, endpoint, options, body):
    upload = endpoint.startswith(UPLOADS)
    url = urlsplit(endpoint[len(UPLOADS):] if upload else endpoint.removeprefix(API))
    path, query = unquote(url.path).strip('/'), parse_qs(url.query)
    found = re.fullmatch(r'repos/([^/]+/[^/]+)/(.*)', path)
    if not found:
        raise Failure(404, 'Not Found')
    repo, rest = found.groups()
    if state.data['repository'] is None:
        state.data['repository'] = repo
    if repo != state.data['repository']:
        raise Failure(404, 'Not Found')
    releases, assets = state.data['releases'], state.data['assets']
    if upload:
        found = re.fullmatch(r'releases/(\d+)/assets', rest)
        if method != 'POST' or not found or found[1] not in releases or 'name' not in query:
            raise Failure(404, 'Not Found')
        release_id, name = int(found[1]), query['name'][0]
        operation = f'upload:{name}'
        if options['input'] in (None, '-'):
            # The provider requires the body's length; the client knows it only for a file.
            raise Failure(411, 'Length Required: give the asset as a file')
        apply_rule(state, operation, 'before')
        if any(a['release'] == release_id and a['name'] == name for a in assets.values()):
            raise Failure(422, 'Validation Failed: already_exists')
        asset_id = state.add_asset(release_id, name, body)
        state.journal('upload', release=release_id, name=name, sha256=hashlib.sha256(body).hexdigest())
        apply_rule(state, operation, 'after')
        return state.asset_view(assets[str(asset_id)])
    if rest == 'releases' and method == 'GET':
        return sorted((state.release_view(r) for r in releases.values()), key=lambda r: -r['id'])
    if rest == 'releases' and method == 'POST':
        apply_rule(state, 'create-release', 'before')
        fields = options['fields']
        release_id = state.add_release(fields['tag_name'], fields.get('name', ''), fields.get('body', ''),
                                       bool(fields.get('draft', False)), fields.get('target_commitish', 'main'))
        state.journal('create-release', release=release_id, tag=fields['tag_name'], fields=fields)
        apply_rule(state, 'create-release', 'after')
        return state.release_view(releases[str(release_id)])
    found = re.fullmatch(r'releases/(\d+)', rest)
    if found:
        release = releases.get(found[1])
        if release is None:
            raise Failure(404, 'Not Found')
        if method == 'GET':
            return state.release_view(release)
        if method == 'PATCH':
            operation = f'edit-release:{found[1]}'
            apply_rule(state, operation, 'before')
            if options['fields'].get('draft') is False and f'tags/{release["tag_name"]}' not in state.data['refs']:
                raise Failure(422, 'Validation Failed: tag does not exist')
            release.update({k: v for k, v in options['fields'].items()
                            if k in ('draft', 'name', 'body', 'tag_name', 'target_commitish')})
            if (state.pending.get(operation) or {}).get('how') == 'tamper':
                release['body'] = 'edited by another writer'
            state.journal('edit-release', release=release['id'], fields=options['fields'])
            apply_rule(state, operation, 'after')
            return state.release_view(release)
        if method == 'DELETE':
            del releases[found[1]]
            state.journal('delete-release', release=int(found[1]))
            return None
    found = re.fullmatch(r'releases/(\d+)/assets', rest)
    if found and method == 'GET':
        if found[1] not in releases:
            raise Failure(404, 'Not Found')
        return state.release_view(releases[found[1]])['assets']
    found = re.fullmatch(r'releases/assets/(\d+)', rest)
    if found:
        asset = assets.get(found[1])
        if asset is None:
            raise Failure(404, 'Not Found')
        if method == 'DELETE':
            del assets[found[1]]
            state.journal('delete-asset', asset=int(found[1]), name=asset['name'])
            return None
        if options['headers'].get('accept') == 'application/octet-stream':
            journal.record('provider', 'download', asset['name'])
            return (state.root / 'blobs' / found[1]).read_bytes()
        return state.asset_view(asset)
    found = re.fullmatch(r'git/ref/(tags/.+)', rest)
    if found and method == 'GET':
        rule = rule_for(state, f'ref:{found[1]}')
        if rule:
            raise Failure(rule.get('status', 502), rule.get('message', 'Bad Gateway'))
        target = state.data['refs'].get(found[1])
        if target is None:
            raise Failure(404, 'Not Found')
        return {'ref': f'refs/{found[1]}', 'object': target}
    raise Failure(404, 'Not Found')


def main(argv):
    state = State(os.environ['STANDIN_GH_STATE'])
    try:
        method, endpoint, options = parse(argv)
        body = b''
        if options['input'] == '-':
            body = sys.stdin.buffer.read()
        elif options['input']:
            body = Path(options['input']).read_bytes()
        operation = None
        if endpoint.startswith(UPLOADS):
            operation = 'upload:' + parse_qs(urlsplit(endpoint).query).get('name', [''])[0]
        elif method == 'POST':
            operation = 'create-release'
        elif method == 'PATCH':
            operation = 'edit-release:' + endpoint.rstrip('/').rsplit('/', 1)[-1]
        state.pending = {operation: rule_for(state, operation)} if operation else {}
        result = handle(state, method, endpoint, options, body)
        state.save()
    except Failure as failure:
        state.save()
        if failure.status is None:
            print(f'{failure}', file=sys.stderr)
        else:
            print(json.dumps({'message': str(failure)}))
            print(f'gh: {failure} (HTTP {failure.status})', file=sys.stderr)
        return 1
    if isinstance(result, bytes):
        sys.stdout.buffer.write(result)
    elif result is not None:
        print(json.dumps([result] if options['slurp'] else result))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
