# SPDX-License-Identifier: Apache-2.0
"""Explicit build-time patch of a disposable, exactly bound upstream tree.
No installation, dependency resolution, process launch or asset parsing.
"""
import hashlib
import json
import pathlib
import sys
import importlib.util

sys.dont_write_bytecode = True

spec = importlib.util.spec_from_file_location("regen_sass_instrument", pathlib.Path(__file__).with_name("instrument.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
instrument = module.instrument
source_spec = importlib.util.spec_from_file_location(
    "regen_source_tree", pathlib.Path(__file__).parent.parent / "source_tree.py")
source_tree = importlib.util.module_from_spec(source_spec)
source_spec.loader.exec_module(source_tree)


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise ValueError("selected source seam changed")
    return source.replace(old, new, 1)


def main():
    root = source_tree.private_root(pathlib.Path(sys.argv[1]))
    inventory = json.loads(pathlib.Path(sys.argv[2]).read_bytes())
    prefix = "dart-sass@811ecc67bc5ed16d410d76e8bde343d9770f08c0/"
    expected = {entry["id"][len(prefix):]: entry["sha256"] for entry in inventory if entry["id"].startswith(prefix)}
    # These disable execution effects, not source grammar or AST inventory.
    plans = {
        "lib/src/functions/math.dart": [
            ('final _random = math.Random();', 'final _random = math.Random(0);'),
            ('final _randomFunction = _function("random", r"$limit: null", (arguments) {',
             'final _randomFunction = _function("random", r"$limit: null", (arguments) {\n  regenDenyEffect();'),
        ],
        "lib/src/functions/string.dart": [
            ('final _random = math.Random();', 'final _random = math.Random(0);'),
            ('final _uniqueId = _function("unique-id", "", (arguments) {',
             'final _uniqueId = _function("unique-id", "", (arguments) {\n  regenDenyEffect();'),
        ],
        "lib/src/import_cache.dart": [
            ("var sassPath = getEnvironmentVariable('SASS_PATH');", "String? sassPath = null; // ReGen: only supplied importers."),
            ('var loadTime = DateTime.now();', 'var loadTime = DateTime.fromMillisecondsSinceEpoch(0, isUtc: true);'),
        ],
        "lib/src/parse/parser.dart": [
            ("SpanScanner(contents, sourceUrl: url)", "RegenSpanScanner(contents, sourceUrl: url)"),
        ],
    }
    productions = {}
    source_tree.regular_file(root, "lib/src/parse/parser.dart")
    for path in sorted((root / "lib/src/parse").glob("*.dart")):
        plans.setdefault(path.relative_to(root).as_posix(), [])
    result = []
    for relative, replacements in plans.items():
        path = source_tree.regular_file(root, relative)
        original = path.read_bytes()
        digest = hashlib.sha256(original).hexdigest()
        if digest != expected.get(relative):
            raise ValueError(f"unbound/changed upstream source: {relative}")
        text = original.decode("utf-8")
        for old, new in replacements:
            text = replace_once(text, old, new)
        if relative.startswith("lib/src/functions/"):
            text = "import '../parse/regen_observe.dart';\n" + text
        if relative.startswith("lib/src/parse/"):
            text, hooks = instrument(text, relative)
            productions[relative] = hooks
        output = text.encode("utf-8")
        path.write_bytes(output)
        result.append({"path": relative, "upstream_sha256": digest, "instrumented_sha256": hashlib.sha256(output).hexdigest()})
    hook_source = pathlib.Path(__file__).with_name("observe.dart").read_bytes()
    hook_path = source_tree.new_file(root, "lib/src/parse/regen_observe.dart")
    with hook_path.open("xb") as output:
        output.write(hook_source)
    print(json.dumps({"format": "regen.sass-source-patch/1", "members": result,
                      "productions": productions,
                      "observer_sha256": hashlib.sha256(hook_source).hexdigest()}, sort_keys=True))


if __name__ == "__main__":
    main()
