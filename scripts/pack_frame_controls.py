#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pack the shared frame control into the standalone showcase and explorer assets.

These classic-script resources are also copied verbatim by source-backed hosts.
The viewport owns the implementation. No build or loader runs in the browser.
"""
import argparse
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / 'crates/regen-render/src'
MARK = '/* Shared frame control */'


def pack(check=False):
    for extension in ('js', 'css'):
        name = f'component.{extension}'
        _, shared = (SRC / 'viewport' / name).read_text(encoding='utf-8').split(MARK)
        for reader in ('showcase', 'explorer'):
            path = SRC / reader / name
            source = path.read_text(encoding='utf-8')
            # The entry points run immediately; install their dependency first.
            license_line, body = source.split('\n', 1)
            if body.startswith(MARK):
                body = body.split('/* End shared frame control */\n', 1)[1]
            packed = f'{license_line}\n{MARK}{shared}/* End shared frame control */\n{body}'
            if check:
                if packed != source:
                    raise SystemExit(f'{path}: run scripts/pack_frame_controls.py')
            else:
                path.write_text(packed, encoding='utf-8')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    pack(check=args.check and not args.write)
