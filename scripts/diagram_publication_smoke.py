#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Export the teaching books and guide figures. Compile installed targets when available.

Refuses compiler failures, figure warnings, missing characters and overfull boxes.
Use a new --output directory to retain independently includable sources and PDFs.
Set TYPST_PACKAGE_CACHE_PATH and XDG_CACHE_HOME to select compiler caches.
"""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def books():
    examples = ROOT / "examples/diagrams"
    for path in sorted(examples.rglob("*.json")):
        yield path.stem, path.read_bytes(), None
    for name in ("diagrams", "assurance-cases", "qualification"):
        page = (ROOT / f"docs/{name}.md").read_text(encoding="utf-8")
        for source in re.findall(r"^```regen-diagram\n(.*?)\n```", page, re.M | re.S):
            book = json.loads(source)
            yield "guide-" + book["id"], source.encode(), book["root"] if name == "qualification" else None
    literal = r'''\end{tikzpicture} ^^25 $&#%_~ "#[x]" $x$ @x `*` /* */ < > |'''
    yield "literal-text", json.dumps({
        "format": "regen.diagram/1", "id": "literals", "title": "Literal labels",
        "description": "Text from both document languages.", "root": "main",
        "views": [{"id": "main", "title": "Literal labels", "description": "For print.",
                   "size": "fit", "layout": {"kind": "architecture"},
                   "nodes": [{"id": "literal", "label": literal,
                              "description": "Inspector only: " + literal}]}],
    }).encode(), None


def compile_figure(tool, figure, tikz):
    args = ["--keep-logs", "preview.tex"] if tikz else ["compile", "preview.typ", "cetz.pdf"]
    run = subprocess.run([tool, *args], cwd=figure, capture_output=True, text=True)
    console = run.stdout + run.stderr
    if run.returncode:
        raise RuntimeError(f"{figure}: {console}")
    # Tectonic's transcript also contains class startup notices (for example
    # standalone reports that shell escape is disabled). Check figure warnings
    # from the input onwards, but never ignore glyph loss or overflow anywhere.
    diagnostics = (figure / "preview.log").read_text(errors="replace") if tikz else console
    figure_log = diagnostics.split("(figure.tex", 1)[-1] if tikz else diagnostics
    issues = [line for line in diagnostics.splitlines()
              if re.search(r"Missing character:|Overfull \\[hv]box", line, re.I)]
    issues.extend(line for line in figure_log.splitlines() if re.search(r"\bwarning\b", line, re.I))
    if issues:
        raise RuntimeError(f"{figure}: " + "\n".join(issues))
    if tikz:
        (figure / "preview.pdf").rename(figure / "tikz.pdf")


def export(binary, output):
    compilers = {tool: shutil.which(tool) for tool in ("typst", "tectonic")}
    for tool, path in compilers.items():
        if not path:
            print(f"{tool}: not run (compiler not found)")
    counts = dict(sources=0, typst=0, tectonic=0)
    with tempfile.TemporaryDirectory(prefix="regen-figures-") as temp:
        work = Path(temp)
        for name, source, selected in books():
            (work / "book.json").write_bytes(source)
            # Use the installed directory, not the authored ID (which can contain '/').
            for fmt, ext, tool in [("tikz", "tex", "tectonic"), ("cetz", "typ", "typst")]:
                cmd = [binary, "diagram", "--root", work, "--input", "book.json", "--output", "export", "--to", fmt]
                subprocess.run(cmd + (["--view", selected] if selected else []), check=True, stdout=subprocess.DEVNULL)
                for directory in sorted((work / "export").iterdir()):
                    figure = output / name / directory.name
                    figure.mkdir(parents=True, exist_ok=True)
                    for part in ("figure", "preview"):
                        file = f"{part}.{ext}"
                        shutil.copyfile(directory / file, figure / file)
                    counts["sources"] += 1
                    if compilers[tool]:
                        compile_figure(compilers[tool], figure, fmt == "tikz")
                        counts[tool] += 1
    print(json.dumps(counts))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if args.output:
        args.output.mkdir()
        export(binary, args.output)
    else:
        with tempfile.TemporaryDirectory(prefix="regen-publication-") as temp:
            export(binary, Path(temp))


if __name__ == "__main__":
    main()
