#!/usr/bin/python
# SPDX-License-Identifier: Apache-2.0
"""Derive the Terminess subset that ReGen's documentation loads for machine text.

The subset is an OFL Modified Version of Terminess Nerd Font Mono: glyphs outside the
declared ranges and the observed extra codepoints are removed; outlines, names, hinting
and layout features of the kept glyphs are unchanged. It is written with its coverage
sidecar, its fallback sidecar (the named codepoints no Terminess build draws, checked
absent from the complete master), its provenance record, the OFL text and the component
notices into crates/regen-render/src/fonts/.

Run with an interpreter that has fontTools and brotli (the system /usr/bin/python):

    /usr/bin/python scripts/terminess_subset.py [--check]

--check rebuilds into memory and compares with the committed files.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "examples/documentation/newbrand/fonts/terminess-nerd-font-mono-regular.woff2"
DESTINATION = ROOT / "crates/regen-render/src/fonts"
FONT = "terminess-nerd-font-mono-regular.woff2"
SIDECAR = "terminess-nerd-font-mono-regular.coverage.json"
FALLBACK_SIDECAR = "terminess-nerd-font-mono-regular.fallback.json"
# The complete master: the recorded lossless WOFF2 conversion of the upstream TTF
# (companion-provenance.json). Absence from it is what admits a codepoint to the fallback.
MASTER_SHA256 = "da0c3f304fa909ff063101893dfd8691113d920df3e2ec7814a8a214ea3d64ed"
MASTER_TTF_SHA256 = "1f0b30594e217a4771770dbdcae90ecbf1620b8b15429d01a23481865cce4de8"
PROVENANCE = "terminess-provenance.json"
COMPANION = DESTINATION / "companion-provenance.json"
PYFTSUBSET = "/usr/bin/pyftsubset"
# The declared repertoire: Basic Latin, Latin-1 Supplement, Latin Extended-A, General
# Punctuation, the euro sign, Arrows, Mathematical Operators, Box Drawing, Block Elements,
# Geometric Shapes and the check marks.
RANGES = (
    ("Basic Latin", 0x0020, 0x007E),
    ("Latin-1 Supplement", 0x00A0, 0x00FF),
    ("Latin Extended-A", 0x0100, 0x017F),
    ("General Punctuation", 0x2000, 0x206F),
    ("Euro sign", 0x20AC, 0x20AC),
    ("Arrows", 0x2190, 0x21FF),
    ("Mathematical Operators", 0x2200, 0x22FF),
    ("Box Drawing", 0x2500, 0x257F),
    ("Block Elements", 0x2580, 0x259F),
    ("Geometric Shapes", 0x25A0, 0x25FF),
    ("Check marks", 0x2713, 0x2717),
)
# Codepoints observed in monospace content of the three documentation trees beyond the
# ranges above, which the source font draws. Codepoints it does not draw cannot be added
# and are reported by the monospace check instead.
EXTRA = (0x0394, 0x207B)
# Codepoints in machine text of the documentation trees that the complete master does not
# draw, so no subset can: they may fall back to the next face of the monospace stack and
# are listed by name. Each is verified absent from the master on every build.
FALLBACK = (
    (0x23CE, "rustdoc's keyboard help (api/help.html)"),
    (0x24D8, "rustdoc's notable-traits marker in API item pages"),
)
OPTIONS = ("--flavor=woff2", "--layout-features=*", "--name-IDs=*", "--name-languages=*",
           "--name-legacy", "--notdef-glyph", "--notdef-outline", "--no-recalc-timestamp",
           # Keep the embedded bitmap strikes that render Terminess pixel-exact at its sizes.
           "--drop-tables-=EBDT,EBLC")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def requested():
    points = {point for _, first, last in RANGES for point in range(first, last + 1)}
    return sorted(points | set(EXTRA))


def ranges(points):
    result = []
    for point in sorted(points):
        if result and result[-1][1] == point - 1:
            result[-1][1] = point
        else:
            result.append([point, point])
    return [[f"U+{first:04X}", f"U+{last:04X}"] for first, last in result]


def build():
    from fontTools import version as fonttools_version
    from fontTools.ttLib import TTFont
    source = SOURCE.read_bytes()
    if sha256(source) != MASTER_SHA256:
        raise SystemExit(f"{SOURCE.name} is not the recorded master (sha256 {sha256(source)}, expected {MASTER_SHA256})")
    # Scratch stays in the worktree's ignored target/, never in a RAM-backed /tmp.
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="terminess-subset-", dir=ROOT / "target") as work:
        unicodes = ",".join(f"U+{point:04X}" for point in requested())
        output = Path(work) / FONT
        subprocess.run([PYFTSUBSET, str(SOURCE), f"--unicodes={unicodes}", f"--output-file={output}", *OPTIONS],
                       check=True, timeout=300)
        font = output.read_bytes()
        covered = set(TTFont(output).getBestCmap())
    available = set(TTFont(SOURCE).getBestCmap())
    wanted = set(requested())
    sidecar = {
        "format": "regen.font-coverage/1",
        "file": FONT,
        "family": "Terminess Nerd Font Mono",
        "sha256": sha256(font),
        "bytes": len(font),
        "source": {"file": "examples/documentation/newbrand/fonts/" + SOURCE.name, "sha256": sha256(source),
                   "bytes": len(source)},
        "requested_ranges": [{"name": name, "first": f"U+{first:04X}", "last": f"U+{last:04X}"} for name, first, last in RANGES],
        "observed_extra": [f"U+{point:04X}" for point in EXTRA],
        "absent_in_source": ranges(wanted - available),
        "covered_ranges": ranges(covered),
        "codepoints": len(covered),
        "tool": {"name": "fontTools pyftsubset", "version": fonttools_version, "options": list(OPTIONS)},
        "modification": "OFL Modified Version: subset to the requested codepoints; kept glyph outlines, embedded bitmaps, hinting, names and layout features unchanged; the FontForge-private BDF and PfEd tables, which no browser reads, are not carried; no Reserved Font Name is used.",
    }
    if covered - wanted:
        # Layout closure may keep glyphs, never mapped codepoints outside the request.
        raise SystemExit(f"subset maps codepoints outside the request: {ranges(covered - wanted)}")
    drawn = sorted(point for point, _ in FALLBACK if point in available or point in covered)
    if drawn:
        raise SystemExit(f"the fallback list names codepoints Terminess draws: {ranges(drawn)}")
    if [point for point, _ in FALLBACK] != sorted({point for point, _ in FALLBACK}):
        raise SystemExit("the fallback list is not sorted and distinct")
    return (font, (json.dumps(sidecar, indent=2) + "\n").encode(), provenance(sidecar),
            (json.dumps(fallback(sidecar), indent=2, ensure_ascii=False) + "\n").encode())


def fallback(sidecar):
    """The named codepoints no Terminess build draws, bound to the master that lacks them."""
    return {
        "format": "regen.font-fallback/1",
        "family": "Terminess Nerd Font Mono",
        "subset": {"file": FONT, "sha256": sidecar["sha256"]},
        "master": {"file": sidecar["source"]["file"], "sha256": sidecar["source"]["sha256"],
                   "bytes": sidecar["source"]["bytes"], "upstream_ttf_sha256": MASTER_TTF_SHA256},
        "rule": "Each codepoint below is absent from the complete master, so no Terminess subset can draw it. "
                "Where one appears in machine text it is drawn by the next face of the monospace stack "
                "(installed Terminus, then the system monospace). Every other character of machine text "
                "must be drawn by the subset.",
        "codepoints": [{"codepoint": f"U+{point:04X}", "character": chr(point),
                        "name": unicodedata.name(chr(point)), "seen": seen} for point, seen in FALLBACK],
    }


def provenance(sidecar):
    """The companion record of the source font, restated for its subset."""
    companion = json.loads(COMPANION.read_text(encoding="utf-8"))
    original = next(font for font in companion["fonts"] if font["file"] == "fonts/" + SOURCE.name)
    record = {
        "schema": "regen-font-provenance/1",
        "file": FONT,
        "sha256": sidecar["sha256"],
        "bytes": sidecar["bytes"],
        "cssFamily": original["cssFamily"],
        "internalFamily": original["internalFamily"],
        "license": "OFL-1.1 (terminess-OFL.txt), with the retained component notices in companion-fonts-NOTICES.txt",
        "reservedFontNames": original["reservedFontNames"],
        "reservedFontNameUse": "none: the subset keeps the internal family Terminess Nerd Font Mono, which is not a Reserved Font Name",
        "modifiedVersion": True,
        "modifications": sidecar["modification"] + " Coverage: " + SIDECAR + ".",
        "derivedFrom": {"file": sidecar["source"]["file"], "sha256": sidecar["source"]["sha256"],
                        "bytes": sidecar["source"]["bytes"], "modifications": original["modifications"],
                        "upstream": original["source"], "provenance": "crates/regen-render/src/fonts/companion-provenance.json"},
        "upstreams": {"nerdFonts": companion["upstreams"]["nerdFonts"]},
        "tool": sidecar["tool"],
        "coverage": SIDECAR,
    }
    return (json.dumps(record, indent=2) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--check", action="store_true", help="compare a fresh build with the committed files")
    arguments = parser.parse_args()
    font, sidecar, record, fallback_list = build()
    outputs = [(FONT, font), (SIDECAR, sidecar), (PROVENANCE, record), (FALLBACK_SIDECAR, fallback_list)]
    if arguments.check:
        differing = [name for name, data in outputs
                     if not (DESTINATION / name).is_file() or (DESTINATION / name).read_bytes() != data]
        recorded = json.loads(COMPANION.read_text(encoding="utf-8")).get("modifiedVersions", [])
        if not any(entry.get("sha256") == sha256(font) and entry.get("bytes") == len(font) for entry in recorded):
            differing.append(COMPANION.name + " (modifiedVersions)")
        if differing:
            print("terminess subset differs from a fresh build: " + ", ".join(differing), file=sys.stderr)
            return 1
        print("terminess subset reproduces")
        return 0
    DESTINATION.mkdir(parents=True, exist_ok=True)
    for name, data in outputs:
        (DESTINATION / name).write_bytes(data)
    print(json.dumps({"file": FONT, "sha256": sha256(font), "bytes": len(font)}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
