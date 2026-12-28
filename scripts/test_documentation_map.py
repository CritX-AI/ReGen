#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
import tempfile
import unittest
from pathlib import Path

from documentation import check_map_order, check_reading_order


class MapOrder(unittest.TestCase):
    def test_stations_follow_the_reading_table_within_their_groups(self):
        pages = [{"slug": "", "title": "What ReGen does", "id": "home"},
                 {"slug": "map", "title": "Guide map", "id": "map"}]
        home = ('<li><a\n  href="../index.html"\n  aria-describedby="outcome-home">What ReGen does</a\n>'
                '<span class="map-outcome"\n  id="outcome-home">Your first file</span></li>')
        reference = ('<li><a href="index.html" aria-describedby="outcome-map">Guide map</a>'
                     '<span class="map-outcome" id="outcome-map">Tasks &amp; examples</span></li>')
        with tempfile.TemporaryDirectory() as temp:
            stage = Path(temp)
            page = stage / 'guide/map/index.html'
            page.parent.mkdir(parents=True)
            index = stage / 'guide/index.html'
            guide = (
                '<html data-guide-group="transform"><nav aria-label="Documentation">'
                '<p class="nav-group" id="nav-transform">Transform</p><ul><li><a\n href="index.html">What ReGen does</a\n></li></ul>'
                '<p class="nav-group" id="nav-lookup">Look up</p><ul><li><a href="map/index.html">Guide map</a></li></ul>'
                '</nav><nav class="page-tools">'
                '<span class="source-tools">'
                '<a href="#file"><span>Source file</span></a>'
                '<a href="#path"><span>Source path</span></a></span></nav>'
                '<table aria-label="Reference table: Read the guide in order">'
                '<tr><td>Transform</td><td><a href="index.html">What ReGen does</a></td><td>Your first <code>file</code></td></tr>'
                '<tr><td>Look up</td><td><a href="map/index.html">Guide map</a></td><td>Tasks &amp; examples</td></tr></table>')
            index.write_text(guide, encoding='utf-8')
            landing = stage / 'index.html'
            first = '<a class="explore-entry" href="guide/index.html"><span data-guide-group="transform">Home</span></a>'
            entry = ('<a\n  class="explore-entry explore-entry--wide"\n  href="guide/map/index.html"\n>'
                     '<span\n data-guide-group="lookup">Map</span\n></a>')
            for invalid in (entry.replace('lookup', 'transform'), entry.replace('data-guide-group="lookup"', ''),
                            entry.replace('map/index.html', 'missing/index.html')):
                with self.subTest(invalid=invalid):
                    landing.write_text(first + invalid, encoding='utf-8')
                    with self.assertRaisesRegex(RuntimeError, "destination page's guide group"):
                        check_reading_order(stage, pages)
            landing.write_text(first + entry, encoding='utf-8')
            for trunk, district in [(home, reference), (home, ''), (home + reference, ''), (home + home, reference),
                                    (home, reference.replace('Tasks &amp; examples', 'Different task')),
                                    (home, reference.replace('id="outcome-map"', 'id="outcome-home"'))]:
                with self.subTest(trunk=trunk, district=district):
                    page.write_text('<html data-guide-group="lookup"><nav class="page-tools">'
                                    '<span class="source-tools">'
                                    '<a href="#file"><span>Source file</span></a>'
                                    '<a href="#path"><span>Source path</span></a></span></nav>'
                                    f'<nav class="route-map"><h2 id="map-transform">Transform</h2>'
                                    f'<ol>{trunk}</ol><h2 id="map-lookup">Look up</h2>'
                                    f'<ul>{district}</ul></nav>', encoding='utf-8')
                    rows = check_reading_order(stage, pages)
                    if (trunk, district) == (home, reference):
                        check_map_order(stage, rows)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'station in its group'):
                            check_map_order(stage, rows)
            extra = stage / 'guide/extra/index.html'
            extra.parent.mkdir()
            extra.write_text('<h1>Extra tool</h1>', encoding='utf-8')
            self.assertEqual(check_reading_order(stage, pages), rows)
            tool = '<ul class="guide-tools"><li><a href="extra/index.html">Open Extra tool</a></li></ul>'
            index.write_text(guide.replace('</nav>', tool + '</nav>'), encoding='utf-8')
            with self.assertRaisesRegex(RuntimeError, 'only reader pages'):
                check_reading_order(stage, pages)
