# SPDX-License-Identifier: Apache-2.0
"""Prepare source-only private build inputs. Never compiles/resolves/installs.
Every path is an explicit argument; upstream license files remain in each copy.
"""
import argparse
import hashlib
import json
import pathlib
import shutil
import importlib.util
import sys

sys.dont_write_bytecode = True
_source_spec = importlib.util.spec_from_file_location(
    "regen_source_tree", pathlib.Path(__file__).with_name("source_tree.py"))
source_tree = importlib.util.module_from_spec(_source_spec)
_source_spec.loader.exec_module(source_tree)

ESBUILD = "609683d892977362a0f99026cb74b96263d728a9"
SASS = "811ecc67bc5ed16d410d76e8bde343d9770f08c0"
ADAPTER_SOURCES = (
    "esbuild/instrument.go", "esbuild/main.go", "esbuild/observe.go",
    "prepare_sources.py", "source_tree.py", "sass/instrument.py", "sass/main.dart",
    "sass/observe.dart", "sass/prepare.py",
)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def absolute(value):
    path = pathlib.Path(value)
    if not path.is_absolute() or path.resolve() != path:
        raise ValueError("canonical absolute paths required")
    return path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--profiles", required=True)
    parser.add_argument("--dart-closure", required=True)
    parser.add_argument("--esbuild-closure", required=True)
    parser.add_argument("--sass-closure", required=True)
    parser.add_argument("--esbuild-source", required=True)
    parser.add_argument("--sass-source", required=True)
    parser.add_argument("--package-config", required=True)
    parser.add_argument("--destination", required=True)
    args = parser.parse_args()
    profiles_path = absolute(args.profiles)
    dart_closure_path = absolute(args.dart_closure)
    esbuild_closure_path = absolute(args.esbuild_closure)
    sass_closure_path = absolute(args.sass_closure)
    source_receipts = {
        "esbuild": source_tree.load_receipt(esbuild_closure_path),
        "sass": source_tree.load_receipt(sass_closure_path),
    }
    profiles = json.loads(profiles_path.read_bytes())
    closure = json.loads(dart_closure_path.read_bytes())
    source_roots = {"esbuild": absolute(args.esbuild_source), "sass": absolute(args.sass_source)}
    destination = absolute(args.destination)
    if destination.exists():
        raise ValueError("destination must be absent; never overwrite a prior built subject")
    for name, root in source_roots.items():
        source_tree.private_root(root)
        source_tree.verify_tree(root, source_receipts[name])
    bindings = {}
    for profile in profiles["profiles"]:
        if profile["id"] in ("css-pinned-asset-transform", "javascript-pinned-asset-transform"):
            for member in profile["grammar_source_inventory"]:
                previous = bindings.setdefault(member["id"], member)
                if previous != member:
                    raise ValueError("conflicting selected source binding")
    sass_package = next(package for package in closure["packages"] if package["name"] == "sass")
    if pathlib.Path(sass_package["root"]) != source_roots["sass"]:
        raise ValueError("Sass production receipt root differs from selected immutable source")
    for member in sass_package["files"]:
        key = f"dart-sass@{SASS}/{member['path']}"
        value = {"id":key,"bytes":member["bytes"],"sha256":member["sha256"]}
        if key in bindings and bindings[key] != value:
            raise ValueError("Sass source differs between independent grammar and production receipts")
        bindings[key] = value
    for key, member in bindings.items():
        if key.startswith(f"esbuild@{ESBUILD}/"):
            path = source_tree.regular_file(source_roots["esbuild"], key.split("/", 1)[1])
        elif key.startswith(f"dart-sass@{SASS}/"):
            path = source_tree.regular_file(source_roots["sass"], key.split("/", 1)[1])
        else:
            continue
        if path.is_symlink() or path.stat().st_size != member["bytes"] or digest(path) != member["sha256"]:
            raise ValueError(f"changed bound upstream source: {key}")
    source_tree.private_root(destination.parent)
    destination.mkdir(mode=0o700)
    for name, root in source_roots.items():
        copied = destination / name
        shutil.copytree(root, copied, symlinks=True)
        source_tree.verify_tree(copied, source_receipts[name])
    own = pathlib.Path(__file__).resolve().parent
    for origin, relative in [(own / "esbuild/main.go", "esbuild/cmd/regen-assets/main.go"),
                             (own / "esbuild/observe.go", "esbuild/internal/regen_observe/observe.go"),
                             (own / "sass/main.dart", "sass-adapter/main.dart")]:
        target = source_tree.new_file(destination, relative)
        with target.open("xb") as output:
            output.write(origin.read_bytes())
    (destination / "source-bindings.json").write_text(json.dumps(list(bindings.values()), sort_keys=True, indent=2) + "\n")
    # Implementation closure is custody, not extra grammar/hook admission.
    shutil.copyfile(esbuild_closure_path, destination / "esbuild-original-source-receipt.json")
    shutil.copyfile(sass_closure_path, destination / "sass-original-source-receipt.json")
    config_path = absolute(args.package_config)
    package_config = json.loads(config_path.read_bytes())
    for package in package_config["packages"]:
        if package["name"] == "sass":
            package["rootUri"] = (destination / "sass").as_uri() + "/"
        elif not package["rootUri"].startswith("file:"):
            # Resolve only the explicit package config's declared URI base.
            from urllib.parse import urljoin
            package["rootUri"] = urljoin(config_path.as_uri(), package["rootUri"])
    (destination / "package_config.json").write_text(json.dumps(package_config, sort_keys=True, indent=2) + "\n")
    receipt = {"format":"regen.asset-source-preparation/2", "profiles_sha256":digest(profiles_path),
               "dart_production_closure_sha256":digest(dart_closure_path),
               "esbuild_original_source_receipt_sha256":digest(esbuild_closure_path),
               "sass_original_source_receipt_sha256":digest(sass_closure_path),
               "original_package_config_sha256":digest(config_path),
               "runtime_package_config_sha256":digest(destination / "package_config.json"),
               "source_bindings_sha256":digest(destination / "source-bindings.json"),
               "upstream_esbuild":ESBUILD,"upstream_sass":SASS,
               "adapter_sources":[{"path":relative,"sha256":digest(own / relative)} for relative in ADAPTER_SOURCES]}
    (destination / "source-preparation.json").write_text(json.dumps(receipt, sort_keys=True, indent=2) + "\n")
    print(json.dumps(receipt, sort_keys=True))


if __name__ == "__main__":
    main()
