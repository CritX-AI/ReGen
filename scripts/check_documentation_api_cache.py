#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare the keyed API cache with a cold build through the real Cargo route.

Runs the API build of scripts/documentation.py three times under WORK (a new
directory; in a checkout only below target/): a cold build without the cache,
a first cached build (expected: recreated and stored) and a second cached
build (expected: reused, Cargo not run). Each cached tree must equal the cold
tree byte for byte. rustdoc writes the build directory into the source links
of build-script-generated code, so the cold build uses the build directory
the cache will use, which is then removed: the same inputs, from nothing. Every
build runs through the producer's api_producer (in the public scope: cargo check,
then rustdoc one crate at a time with every crate's directory present) and every
tree passes finish_api_tree, as the assembly's tree does, before it is compared;
the result names the scope. Prints one JSON line with the outcomes and the result and
exits non-zero on any difference. Run it under the machine's validation guard;
it runs `cargo doc` twice, offline and locked.

    python3 scripts/check_documentation_api_cache.py target/api-cache-check [--api-scope private|public]
"""
import argparse
import json
from pathlib import Path
import shutil
import sys

import documentation
import documentation_cache


def tree(root):
    return {path.relative_to(root).as_posix(): path.read_bytes() for path in sorted(root.rglob("*")) if path.is_file()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n", 1)[0], allow_abbrev=False)
    parser.add_argument("work", type=Path)
    parser.add_argument("--api-scope", choices=sorted(documentation.API_SCOPES), default="private")
    args = parser.parse_args(argv)
    work = args.work.absolute()
    try:
        relative = work.resolve().relative_to(documentation.ROOT)
    except ValueError:
        relative = None
    if relative is not None and (not relative.parts or relative.parts[0] != "target"):
        raise SystemExit("an in-checkout work directory must be below target/")
    work.mkdir(parents=True)
    scope = documentation.API_SCOPES[args.api_scope]
    environment = documentation.producer_environment()
    if scope["cfg"]:
        environment["RUSTDOCFLAGS"] += f" --cfg {scope['cfg']}"

    def command(target):
        return ["cargo", f"+{documentation.TOOLCHAIN}", "doc", "--locked", "--offline", "--workspace", "--all-features",
                *scope["cargo"], "--target-dir", str(target)]

    runs = []

    def run(arguments, *, environment):
        runs.append(arguments)
        documentation.run(arguments, environment=environment)

    _, names, api_targets = documentation.pages()

    def producer(target):
        return documentation.api_producer(scope, target_dir=target, names=names, api_targets=api_targets, run=run)

    cold_target = work / "cold-target"
    build_dir = documentation_cache.ApiCache(work / "cache").build_dir
    producer(cold_target)(command(cold_target), environment=dict(environment, CARGO_BUILD_BUILD_DIR=str(build_dir)))
    removed = [documentation.finish_api_tree(cold_target / "doc", scope)]
    cold = tree(cold_target / "doc")
    shutil.rmtree(build_dir)
    outcomes, equal = [], []
    for index in (1, 2):
        target, destination = work / f"cached-target-{index}", work / f"cached-api-{index}"
        before = len(runs)
        outcome = documentation_cache.api(work / "cache", root=documentation.ROOT, toolchain=documentation.TOOLCHAIN,
                                          command=command(target), environment=environment, run=producer(target),
                                          target_dir=target, destination=destination)
        outcome["cargo_ran"] = len(runs) > before
        removed.append(documentation.finish_api_tree(destination, scope))
        outcomes.append(outcome)
        equal.append(tree(destination) == cold)
    expected = [("recreated", True, True), ("reused", False, False)]
    observed = [(o["outcome"], o["cargo_ran"], o["stored"]) for o in outcomes]
    passed = all(equal) and observed == expected and outcomes[0]["key_sha256"] == outcomes[1]["key_sha256"]
    print(json.dumps({"format": "regen.documentation-api-cache-check/1", "api_scope": args.api_scope,
                      "cold_files": len(cold), "outcomes": outcomes, "source_anchors_removed": removed, "equal_to_cold": equal,
                      "result": "passed" if passed else "failed"}, sort_keys=True))
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
