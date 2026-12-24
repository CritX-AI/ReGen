#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Generate canonical case-fold differences and combining classes for key comparison."""
from pathlib import Path
import json
import unicodedata as u

mapping = {}
classes = {}
for point in range(0x110000):
    if 0xac00 <= point <= 0xd7a3:  # Algorithmic Hangul decomposition
        continue
    ch = chr(point)
    folded = u.normalize("NFD", ch.casefold())
    if folded != ch.lower():
        mapping[ch] = folded
    if u.combining(ch):
        classes[ch] = u.combining(ch)
dest = Path(__file__).resolve().parents[1] / 'crates/regen-formats/contracts/foundation-fold.json'
dest.write_text(json.dumps([u.unidata_version, mapping, classes],ensure_ascii=False)+'\n')
