#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
import tempfile
import unittest
from pathlib import Path

from documentation import check_map_order, check_reading_order


class MapOrder(unittest.TestCase):
    def test_stations_follow_the_reading_table_within_their_groups(self):
        pages = [{"slug": "", "title": "What ReGen does", "source": "README.md"},
                 {"slug": "map", "title": "Guide map", "source": "docs/map.md"}]
        home = '<a href="../index.html">What ReGen does</a>'
        reference = '<a href="index.html">Guide map</a>'
        with tempfile.TemporaryDirectory() as temp:
            stage = Path(temp)
            page = stage / 'guide/map/index.html'
            page.parent.mkdir(parents=True)
            (stage / 'guide/index.html').write_text(
                '<html data-guide-group="transform">'
                '<p class="nav-group" id="nav-transform">Transform</p><ul><li><a href="index.html">What ReGen does</a></li></ul>'
                '<p class="nav-group" id="nav-lookup">Look up</p><ul><li><a href="map/index.html">Guide map</a></li></ul>'
                '<table aria-label="Reference table: Read the guide in order">'
                '<tr><td>Transform</td><td><a href="index.html">What ReGen does</a></td></tr>'
                '<tr><td>Look up</td><td><a href="map/index.html">Guide map</a></td></tr></table>'
                '<nav class="page-pager"><a href="map/index.html">Guide map</a></nav>'
                '<h2 id="next">Next</h2><p><a href="map/index.html">Guide map</a></p>', encoding='utf-8')
            landing = stage / 'index.html'
            entry = '<a class="explore-entry" href="guide/map/index.html"><span data-guide-group="{}">Map</span></a>'
            landing.write_text(entry.format('transform'), encoding='utf-8')
            with self.assertRaisesRegex(RuntimeError, "destination page's guide group"):
                check_reading_order(stage, pages)
            landing.write_text(entry.format('lookup'), encoding='utf-8')
            for trunk, district in [(home, reference), (home, ''), (home + reference, ''), (home + home, reference)]:
                with self.subTest(trunk=trunk, district=district):
                    page.write_text(f'<html data-guide-group="lookup"><nav class="route-map"><h2 id="map-transform">Transform</h2>'
                                    f'<ol><li>{trunk}</li></ol><h2 id="map-lookup">Look up</h2>'
                                    f'<ul><li>{district}</li></ul></nav><nav class="page-pager">{home}</nav>', encoding='utf-8')
                    rows = check_reading_order(stage, pages)
                    if (trunk, district) == (home, reference):
                        check_map_order(stage, rows)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'station in its group'):
                            check_map_order(stage, rows)
