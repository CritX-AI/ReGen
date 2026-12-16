#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Write a deterministic site whose assets total a chosen size, for clean and edit timings.

The site has a few pages and `files` assets of `size` bytes each (the last one
takes the remainder), written in pieces so that no file is held in memory whole.
"""
import argparse
import hashlib
import json
from pathlib import Path

SHELL = '''<!doctype html><html lang="{{ language.code }}"><head><title>{{ page.title }}</title>
<link rel="stylesheet" href="{{ assets['style.css'] }}"></head><body><main id="content"><h1>{{ page.title }}</h1>
<p>{{ page.description }}</p>{% for name in page.media %}<a href="{{ assets[name] }}">{{ name }}</a>{% endfor %}
</main></body></html>'''
BLOCK = 1 << 20


def write_bytes(path, length, seed):
    """Fill `path` with `length` deterministic bytes, one megabyte at a time."""
    block = hashlib.shake_256(f'regen-asset-{seed}'.encode()).digest(BLOCK)
    with open(path, 'wb') as out:
        left = length
        while left:
            n = min(left, BLOCK)
            out.write(block[:n])
            left -= n


def generate(root, total, files, pages=4):
    if files < 1 or total < files:
        raise ValueError('use at least one asset and at least one byte per asset')
    root.mkdir()

    def write(name, value):
        (root / name).write_text(json.dumps(value, separators=(',', ':')) + '\n', encoding='utf-8')

    (root / 'page.html').write_text(SHELL, encoding='utf-8')
    (root / 'style.css').write_text('body{font-family:sans-serif}\n', encoding='utf-8')
    (root / 'media').mkdir()
    size = total // files
    names = []
    for i in range(files):
        name = f'media/clip-{i:04}.bin'
        write_bytes(root / name, size if i + 1 < files else total - size * (files - 1), i)
        names.append(name)
    write('regen.project.json', dict(format='regen.project/1', kind='site', config='site.json', input=None, template=None, resources={}, output='out'))
    write('en.json', dict(title='Media', description='Media library'))
    write('shared.json', dict(title='Media', description='Media library'))
    assets = [dict(resource='style.css', destination='assets/style.css')] + [dict(resource=n, destination='assets/' + n) for n in names]
    config = dict(format='regen.site-config/1', site_id='media', site=dict(title='Media', base_url='https://example.org', default_language='en'),
                  languages=[dict(code='en', name='English', direction='ltr', data='en.json')], pages=[], assets=assets, adapted_origins=[],
                  shared='shared.json', mode='deployed')
    for i in range(pages):
        data = f'page-{i}.json'
        config['pages'].append(dict(language='en', translation_id=f'page-{i}', slug=f'page-{i}' if i else '', template='page.html', data=data))
        write(data, dict(title=f'Page {i}', description=f'Clips {i}.', media=names[i::pages][:16]))
    write('site.json', config)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('bytes', type=int, help='total bytes of the generated assets')
    parser.add_argument('files', type=int, help='number of generated assets')
    parser.add_argument('--pages', type=int, default=4)
    args = parser.parse_args()
    generate(args.directory, args.bytes, args.files, args.pages)
