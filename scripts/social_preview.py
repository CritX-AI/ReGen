#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Frame the built landing header as a 1200 × 630 sharing image, without its controls."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile


def capture(guide, chromium, output):
    landing = (guide / 'index.html').read_text(encoding='utf-8')
    header = re.search(r'<header\b.*?</header>', landing, re.S)[0]
    styles = ''.join(re.findall(r'<link rel="stylesheet"[^>]*>', landing))
    styles = styles.replace('href="guide/', 'href="' + (guide.resolve() / 'guide').as_uri() + '/')
    header = header.replace('="guide/', '="' + (guide.resolve() / 'guide').as_uri() + '/')
    css = '''html,body {margin:0; padding:0; width:1200px; height:630px; overflow:hidden}
    .cx-ui .lead-plate {box-sizing:border-box; width:1200px; height:630px; padding:0; margin:0; --lead-mark:640px}
    .lead-plate .corporate-mark,.lead-plate .repository-link,.lead-plate::after {display:none}'''
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        frame = root / 'frame.html'
        frame.write_text('<!doctype html><html class="cx-brand cx-type" data-documentation-reading data-context="mineral" data-identity="regen" data-theme="dark"><meta charset="utf-8">' + styles + '<style>' + css + '</style><body class="cx-ui">' + header, encoding='utf-8')
        subprocess.run([chromium, '--headless', '--disable-gpu', '--disable-extensions', '--disable-background-networking',
                        '--host-resolver-rules=MAP * ~NOTFOUND', '--allow-file-access-from-files', '--hide-scrollbars',
                        '--user-data-dir=' + str(root / 'profile'), '--window-size=1200,630', '--virtual-time-budget=2000',
                        '--screenshot=' + str(output.resolve()), frame.as_uri()], check=True, timeout=60)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('guide', type=Path)
    parser.add_argument('chromium')
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    capture(args.guide, args.chromium, args.output)
