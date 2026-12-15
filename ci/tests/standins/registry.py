#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Stand-in for a crate registry on the loopback interface: sparse index, upload and download.

Serves /index/<prefix>/<name>, /api/v1/crates/<name>[/owners], PUT /api/v1/crates/new and
/crates/<name>/<name>-<version>.crate. It checks the upload body against the archive it carries
and refuses unknown dependencies and existing versions, as a registry does. It can answer a rate
limit before admission, accept an upload and drop the reply, and lag its index.
"""
import argparse
import hashlib
import io
import json
import re
import socket
import struct
import tarfile
import threading
import tomllib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import journal


class Registry:
    """Run with `with Registry(...) as registry:`; registry.url is the base address."""

    def __init__(self, token='token', owner='owner', external=()):
        self.token, self.owner = token, owner
        self.external = set(external)  # dependency names the registry knows without holding them
        self.crates = {}  # name -> {version: {'data': bytes, 'row': dict, 'visible_after': int}}
        self.uploads = []  # every admitted upload: (name, version, sha256)
        self.requests = []  # (method, path, status)
        self.rate_limits = 0  # answer this many uploads with 429 before admission
        self.retry_after = '0'
        self.drop = set()  # 'name@version': admit, then close the connection without a reply
        self.lag = 0  # index lookups that miss a newly admitted version
        self.refuse = {}  # 'name@version': (status, detail)
        self.corrupt = set()  # 'name@version': admit, then list and serve other bytes than were sent
        self.rate_limit_body = None  # another body for the 429 answers, instead of the registry's refusal
        self.errors_with_ok = {}  # 'name@version': answer 200 with this error detail and admit nothing
        self.journal = None  # a shared journal (see journal.py) and the caller's log file it observes
        self.observe = None
        self.lock = threading.Lock()
        self.server = None

    def __enter__(self):
        registry = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                registry.get(self)

            def do_PUT(self):
                registry.put(self)

        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.url = f'http://127.0.0.1:{self.server.server_address[1]}'
        return self

    def __exit__(self, *exc):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()

    # Seeding

    def hold(self, name, version, data, deps=()):
        """Make the registry already hold a version, as if uploaded earlier."""
        row = {'name': name, 'vers': version, 'deps': list(deps), 'cksum': hashlib.sha256(data).hexdigest(),
               'features': {}, 'yanked': False, 'v': 2}
        self.crates.setdefault(name, {})[version] = {'data': data, 'row': row, 'visible_after': 0}

    # Responses

    def reply(self, handler, status, body=b'', headers=()):
        with self.lock:
            self.requests.append((handler.command, handler.path, status))
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        handler.send_response(status)
        for key, value in headers:
            handler.send_header(key, value)
        handler.send_header('Content-Length', str(len(body)))
        handler.end_headers()
        handler.wfile.write(body)

    def error(self, handler, status, detail, headers=()):
        self.reply(handler, status, {'errors': [{'detail': detail}]}, headers)

    def record(self, op, target):
        journal.record('registry', op, target, self.journal, self.observe)

    def get(self, handler):
        path = handler.path
        if path.startswith(('/index/', '/crates/')):
            self.record('index' if path.startswith('/index/') else 'download', path)
        found = re.fullmatch(r'/index/(?:1|2|3/.|[^/]{2}/[^/]{2})/([^/]+)', path)
        if found:
            rows = []
            with self.lock:
                for entry in self.crates.get(found[1], {}).values():
                    if entry['visible_after'] > 0:
                        entry['visible_after'] -= 1
                    else:
                        rows.append(json.dumps(entry['row']))
            if not rows:
                return self.reply(handler, 404, b'')
            return self.reply(handler, 200, ('\n'.join(rows) + '\n').encode())
        found = re.fullmatch(r'/api/v1/crates/([^/]+)(/owners)?', path)
        if found:
            versions = self.crates.get(found[1])
            if not versions:
                return self.error(handler, 404, 'Not Found')
            if found[2]:
                return self.reply(handler, 200, {'users': [{'login': self.owner}]})
            return self.reply(handler, 200, {'crate': {'id': found[1]}, 'versions': [{'num': v} for v in versions]})
        found = re.fullmatch(r'/crates/([^/]+)/\1-(.+)\.crate', path)
        if found and found[2] in self.crates.get(found[1], {}):
            return self.reply(handler, 200, self.crates[found[1]][found[2]]['data'])
        return self.error(handler, 404, 'Not Found')

    def put(self, handler):
        if handler.path != '/api/v1/crates/new':
            return self.error(handler, 404, 'Not Found')
        self.record('upload', handler.path)
        body = handler.rfile.read(int(handler.headers['Content-Length']))
        if handler.headers.get('Authorization') != self.token:
            return self.error(handler, 403, 'authentication failed')
        # Cargo Book, Registry Web API, Publish: these headers, then the length-prefixed frame.
        if handler.headers.get('Content-Type') != 'application/octet-stream' or \
                handler.headers.get('Accept') != 'application/json':
            return self.error(handler, 415, 'publish with Content-Type application/octet-stream and Accept application/json')
        try:
            size, = struct.unpack('<I', body[:4])
            meta = json.loads(body[4:4 + size])
            length, = struct.unpack('<I', body[4 + size:8 + size])
            data = body[8 + size:]
            if len(data) != length:
                raise ValueError('archive length differs from its prefix')
            manifest = self.manifest(data, meta)
        except (ValueError, KeyError, struct.error, tarfile.TarError) as error:
            return self.error(handler, 400, f'invalid upload: {error}')
        name, version = meta['name'], meta['vers']
        key = f'{name}@{version}'
        if self.rate_limits > 0:
            self.rate_limits -= 1
            if self.rate_limit_body is not None:
                return self.reply(handler, 429, self.rate_limit_body, [('Retry-After', self.retry_after)])
            return self.error(handler, 429, 'You have published too many new crates in a short period of time. '
                              'Please try again after Thu, 01 Jan 1970 00:00:00 GMT or email help@crates.io '
                              'to have your limit increased.', [('Retry-After', self.retry_after)])
        if key in self.errors_with_ok:
            return self.error(handler, 200, self.errors_with_ok[key])
        if key in self.refuse:
            return self.error(handler, *self.refuse[key])
        if version in self.crates.get(name, {}):
            return self.error(handler, 400, f'crate version `{version}` is already uploaded')
        for dep in meta['deps']:
            if dep['name'] not in self.crates and dep['name'] not in self.external:
                return self.error(handler, 400, f'no known crate named `{dep["name"]}`')
        row = {'name': name, 'vers': version, 'deps': [
            {'name': d['explicit_name_in_toml'] or d['name'], 'req': d['version_req'], 'features': d['features'],
             'optional': d['optional'], 'default_features': d['default_features'], 'target': d['target'],
             'kind': d['kind'], **({'package': d['name']} if d['explicit_name_in_toml'] else {})} for d in meta['deps']],
            'cksum': hashlib.sha256(data).hexdigest(), 'features': meta['features'], 'yanked': False, 'v': 2}
        if key in self.corrupt:
            data = data + b'\0'
            row['cksum'] = hashlib.sha256(data).hexdigest()
        with self.lock:
            self.crates.setdefault(name, {})[version] = {'data': data, 'row': row, 'visible_after': self.lag,
                                                         'manifest': manifest}
            self.uploads.append((name, version, hashlib.sha256(body[8 + size:]).hexdigest()))
        if key in self.drop:
            self.requests.append((handler.command, handler.path, 'dropped'))
            handler.close_connection = True
            handler.connection.shutdown(socket.SHUT_RDWR)
            return None
        return self.reply(handler, 200, {'warnings': {'invalid_categories': [], 'invalid_badges': [], 'other': []}})

    MEMBERS = {'name', 'vers', 'deps', 'features', 'authors', 'description', 'documentation', 'homepage', 'readme',
               'readme_file', 'keywords', 'categories', 'license', 'license_file', 'repository', 'badges', 'links',
               'rust_version'}
    DEP_MEMBERS = {'name', 'version_req', 'features', 'optional', 'default_features', 'target', 'kind', 'registry',
                   'explicit_name_in_toml'}

    @classmethod
    def manifest(cls, data, meta):
        """The upload's metadata must follow the publish reference and say what the archive's manifest says."""
        if set(meta) - cls.MEMBERS or {'name', 'vers', 'deps'} - set(meta):
            raise ValueError(f'metadata members {sorted(set(meta) ^ cls.MEMBERS)} differ from the reference')
        if meta.get('rust_version') is not None and not re.fullmatch(r'\d+(\.\d+){0,2}', meta['rust_version']):
            raise ValueError('rust_version must be a version without an operator')
        for dep in meta['deps']:
            if set(dep) - cls.DEP_MEMBERS or dep.get('kind') not in ('normal', 'build', 'dev'):
                raise ValueError(f'dependency {dep.get("name")} has members or a kind outside the reference')
            if dep.get('registry') is not None:
                raise ValueError(f'dependency {dep["name"]} names another registry')
        for feature in meta.get('features') or {}:
            if not re.fullmatch(r'[A-Za-z0-9_][A-Za-z0-9_+.-]*', feature):
                raise ValueError(f'feature name {feature!r} is not accepted')
        with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
            top = f'{meta["name"]}-{meta["vers"]}'
            manifest = tomllib.loads(archive.extractfile(f'{top}/Cargo.toml').read().decode())
        package = manifest['package']
        if (package['name'], package['version']) != (meta['name'], meta['vers']):
            raise ValueError('metadata name or version differs from the archive manifest')
        tables = [(None, manifest), *manifest.get('target', {}).items()]
        declared = sorted((target or '', kind, alias) for target, table in tables
                          for section, kind in (('dependencies', 'normal'), ('build-dependencies', 'build'),
                                                ('dev-dependencies', 'dev'))
                          for alias in table.get(section, {}))
        sent = sorted((d['target'] or '', d['kind'], d['explicit_name_in_toml'] or d['name']) for d in meta['deps'])
        if declared != sent:
            raise ValueError(f'metadata dependencies {sent} differ from the archive manifest {declared}')
        return manifest


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--token', default='token')
    parser.add_argument('--owner', default='owner')
    args = parser.parse_args()
    with Registry(args.token, args.owner) as running:
        print(running.url, flush=True)
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            pass
