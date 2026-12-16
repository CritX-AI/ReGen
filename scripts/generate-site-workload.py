#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Write a deterministic content site in a new directory for clean and edit timings."""
import argparse
import json
from pathlib import Path


SHELL = '''<!doctype html><html lang="{{ language.code }}"><head><title>{{ page.title }}</title></head><body>
<nav>{% for link in site.menu %}<a href="{{ link.url }}">{{ link.title }}</a>{% endfor %}</nav>
<main id="content"><h1>{{ page.title }}</h1><p>{{ page.description }}</p>
{% for section in page.sections %}<section><h2>{{ section }}</h2>
{% for paragraph in shared.paragraphs %}<p>{{ paragraph }}</p>{% endfor %}</section>{% endfor %}
<a href="{{ page.next }}#content">Next</a>
{% for other in alternates %}<a hreflang="{{ other.code }}" href="{{ other.path }}">{{ other.name }}</a>{% endfor %}
</main></body></html>'''


def generate(root, pages, *, bilingual=True):
    if pages < 2 or (bilingual and pages % 2):
        raise ValueError('use at least two pages, and an even count for a bilingual site')
    root.mkdir()

    def write(name, value):
        (root / name).write_text(json.dumps(value, separators=(',', ':')) + '\n', encoding='utf-8')

    (root / 'page.html').write_text(SHELL, encoding='utf-8')
    write('regen.project.json', dict(format='regen.project/1', kind='site', config='site.json', input=None, template=None, resources={}, output='out'))
    # Each page renders to about 24.8 KB of HTML, a typical content page.
    paragraph = 'The inspection describes the source, the method used to measure it and the resulting observation. '
    write('shared.json', dict(paragraphs=[paragraph * 4 + str(i) for i in range(10)]))
    config = dict(format='regen.site-config/1', site_id='example', site=dict(title='Field guide', base_url='https://example.org', default_language='en'), languages=[], pages=[], assets=[], adapted_origins=[], shared='shared.json', mode='deployed')
    locales = [('en', 'English'), ('de', 'Deutsch')] if bilingual else [('en', 'English')]
    count = pages // len(locales)
    for code, name in locales:
        prefix = '/' if code == 'en' else '/de/'

        def slug(i):
            return f'{code}-{i}' if i else ''

        def path(i):
            return prefix + (slug(i) + '/' if i else '')

        locale = code + '.json'
        config['languages'].append(dict(code=code, name=name, direction='ltr', data=locale))
        write(locale, dict(menu=[dict(title=f'Section {i}', url=path(i)) for i in range(min(count, 5))]))
        for i in range(count):
            data = f'{code}-{i}.json'
            config['pages'].append(dict(language=code, translation_id=f'article-{i}', slug=slug(i), template='page.html', data=data))
            write(data, dict(title=f'{code} article {i}', description=f'Notes on article {i}.', next=path((i + 1) % count), sections=[f'{code} topic {i}.{k}' for k in range(6)]))
    write('site.json', config)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('pages', type=int)
    parser.add_argument('--single-language', action='store_true', help='generate one locale to admit odd page counts')
    args = parser.parse_args()
    generate(args.directory, args.pages, bilingual=not args.single_language)
