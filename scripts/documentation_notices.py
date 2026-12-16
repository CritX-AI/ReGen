# SPDX-License-Identifier: Apache-2.0
"""Collect the locked source and runtime notices for the full documentation assembly."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib

from documentation_sources import is_name_link, link_free_tree, reject_link_components

ROOT = Path(__file__).resolve().parents[1]
TOOLCHAIN = tomllib.loads((ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]

NOTICE = re.compile(r"^(licen[cs]e|copying|notice|copyright)(?:$|[-._])", re.IGNORECASE)
LICENSE = re.compile(r"^(licen[cs]e|copying)(?:$|[-._])", re.IGNORECASE)


def version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def json_file(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


def load_json(path):
    if is_name_link(path) or not path.is_file() or path.stat().st_size > 64 * 1024 * 1024:
        raise RuntimeError(f"receipt/config input must be a bounded regular file: {path.name}")
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise RuntimeError("duplicate JSON key")
            result[key] = value
        return result
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def notices(root, explicit=None, require_license=True):
    if is_name_link(root):
        raise RuntimeError(f"license root must not be a symlink or name-surrogate reparse point: {root}")
    root = root.resolve(strict=True)
    selected = set()
    message = "license tree contains symlink or name-surrogate reparse point"
    for path in link_free_tree(root, message, skip=lambda path: path != root and path.name in {".git", "target"}):
        relative = path.relative_to(root)
        if (NOTICE.match(path.name) or path.name.lower().endswith(("-ofl.txt", "-notice.txt", "-notices.txt"))
                or any(part.lower() in {"licenses", "licences", ".licenses"} for part in relative.parts[:-1])):
            if path.is_file():
                selected.add(path)
    if explicit:
        path = root / explicit
        reject_link_components(root, path, message)
        path = path.resolve(strict=True)
        path.relative_to(root)
        selected.add(path)
    result = []
    has_license = False
    for path in sorted(selected):
        if is_name_link(path) or not path.is_file() or not path.read_bytes().strip():
            raise RuntimeError(f"unusable license file: {path.name}")
        path.resolve(strict=True).relative_to(root)
        relative = path.relative_to(root).as_posix()
        result.append((relative, path.read_bytes()))
        if (LICENSE.match(path.name) and path.suffix.lower() not in {".rs", ".py", ".js"}) or (explicit and path == (root / explicit).resolve()):
            has_license = True
    if require_license and not has_license:
        raise RuntimeError(f"no bundled license text for {root.name}; resolve upstream notice availability before packaging")
    return result


def copy_notices(destination, files):
    names = []
    for name, data in files:
        path = destination / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        names.append(name)
    return names


def supplemental_notices(package, entry, notice_root):
    """Bind original notices in an explicit owner root to the published crate revision."""
    notice_root = Path(notice_root)
    crate = Path(package["manifest_path"]).parent
    vcs = load_json(crate / ".cargo_vcs_info.json")
    if vcs["git"]["sha1"] != entry["vcs_commit"] or not entry["files"]:
        raise RuntimeError(f"supplemental license revision mismatch: {package['name']}")
    if entry["license_basis"] == "upstream-declaration-with-standard-terms":
        kinds = {notice.get("kind") for notice in entry["files"]}
        if "MIT" not in [term.strip() for term in (package.get("license") or "").split(" OR ")] or not {"license-declaration", "standard-license-terms"} <= kinds:
            raise RuntimeError("declared-MIT notice supplement lacks its declaration or standard terms")
    result = []
    for notice in entry["files"]:
        relative = Path(notice["path"])
        relative.relative_to("licenses/supplemental")
        path = notice_root / relative
        reject_link_components(notice_root, path, "supplemental notice path contains symlink or name-surrogate reparse point")
        path.resolve(strict=True).relative_to(notice_root.resolve())
        if not path.is_file():
            raise RuntimeError(f"supplemental notice must be a regular repository file: {relative}")
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != notice["sha256"] or not data.strip():
            raise RuntimeError(f"supplemental notice digest mismatch: {relative}")
        result.append((f"upstream/{relative.relative_to('licenses/supplemental').as_posix()}", data))
    return result


def collect_licenses(destination, target, *, environment, selected_only=False, config=None):
    cargo = ["cargo", f"+{TOOLCHAIN}"]
    if config:
        cargo.extend(["--config", str(config)])
    # Cargo emits UTF-8 regardless of the host's legacy Windows code page.
    metadata = json.loads(subprocess.check_output([
        *cargo, "metadata", "--offline", "--locked", "--format-version", "1", "--filter-platform", target,
        "--all-features",
    ], cwd=ROOT, env=environment, encoding="utf-8"))
    packages = []
    tree = subprocess.check_output([
        *cargo, "tree", "--offline", "--locked", "-p", "regen-cli",
        "--target", target, "--edges", "normal,build", "--prefix", "none", "--no-dedupe",
        "--format", "{p}|{f}", "--all-features",
    ], cwd=ROOT, env=environment, encoding="utf-8")
    active = {}
    for line in tree.splitlines():
        identity, separator, features = line.partition("|")
        match = re.match(r"^([A-Za-z0-9_-]+) v([^ ]+)", identity)
        if not separator or not match:
            raise RuntimeError("unrecognized selected Cargo dependency inventory row")
        active[(match[1], match[2])] = sorted(filter(None, features.split(",")))
    supplement = load_json(ROOT / "licenses" / "supplemental.json")
    if supplement.get("format") != 1:
        raise RuntimeError("unknown supplemental notice manifest format")
    supplemental = {(entry["name"], entry["version"]): entry for entry in supplement["packages"]}
    if len(supplemental) != len(supplement["packages"]):
        raise RuntimeError("duplicate supplemental dependency identity")
    identities = set()
    for package in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
        if selected_only and (package["name"], package["version"]) not in active:
            continue
        local = package["source"] is None
        local_path = Path(package["manifest_path"]).resolve().relative_to(ROOT.resolve()) if local else None
        vendored = local and local_path.is_relative_to("vendor")
        if not local and package["source"] not in {"registry+https://github.com/rust-lang/crates.io-index", "sparse+https://index.crates.io/"}:
            raise RuntimeError(f"non-public-registry dependency needs explicit release review: {package['name']}")
        identity = f"{package['name']}-{package['version']}"
        if identity in identities:
            raise RuntimeError(f"ambiguous dependency identity: {identity}")
        identities.add(identity)
        extra = supplemental.get((package["name"], package["version"]))
        if local and not vendored:
            original = notices(Path(package["manifest_path"]).parent, require_license=False)
            original.extend((f"workspace/{name}", (ROOT / name).read_bytes()) for name in ("LICENSE", "NOTICE"))
        else:
            original = notices(Path(package["manifest_path"]).parent, package.get("license_file"), require_license=extra is None)
        if selected_only and local:
            original = [(name, data) for name, data in original if not name.startswith(("tests/", "conformance/tests/"))]
        if extra is not None:
            original.extend(supplemental_notices(package, extra, ROOT))
        paths = copy_notices(destination / "crates" / identity, original)
        if local and package.get("publish") == []:
            if vendored:
                source = "vendored fork"
            elif "tests" in local_path.parts[:-1]:
                source = "workspace test package"
            else:
                source = "workspace helper package"
        else:
            source = f"https://crates.io/crates/{package['name']}/{package['version']}"
        packages.append({
            "name": package["name"],
            "version": package["version"],
            "license": package.get("license"),
            "source": source,
            "selected_cli_dependency": (package["name"], package["version"]) in active,
            "activated_features": active.get((package["name"], package["version"]), []),
            "notices": [f"crates/{identity}/{path}" for path in paths],
            "supplemental_sources": extra["files"] if extra else [],
            "license_basis": extra["license_basis"] if extra else "bundled-upstream-text",
            "notice_source_gap": extra.get("unavailable_source") if extra else None,
        })
    if selected_only and {(p["name"], p["version"]) for p in packages} != active.keys():
        raise RuntimeError("locked metadata does not cover the selected dependency graph")
    if not packages:
        raise RuntimeError("locked dependency inventory is empty")
    sysroot = Path(subprocess.check_output(["rustc", f"+{TOOLCHAIN}", "--print", "sysroot"], env=environment, encoding="utf-8").strip())
    rust_docs = sysroot / "share" / "doc" / "rust"
    runtime_copyright = rust_docs / "COPYRIGHT-library.html"
    runtime_files = [runtime_copyright, *sorted((rust_docs / "licenses").glob("*.txt"))]
    if len(runtime_files) < 2 or any(is_name_link(path) or not path.is_file() or not path.read_bytes().strip() for path in runtime_files):
        raise RuntimeError("selected Rust toolchain lacks original library copyright/license documents")
    rust_notices = copy_notices(destination / "rust", [
        (path.relative_to(rust_docs).as_posix(), path.read_bytes()) for path in runtime_files
    ])
    inventory = {
        "format": 1,
        "package": "regen-cli",
        "version": version(),
        "target": target,
        "profile": "all",
        "scope": ("Locked normal and build dependencies of regen-cli, not binary reachability."
                  if selected_only else "Conservative Cargo metadata closure, including development/inactive packages. selected_cli_dependency marks the resolved normal/build graph, NOT binary reachability or license clearance."),
        "packages": packages,
        "rust": {
            "version": TOOLCHAIN,
            "source": f"https://github.com/rust-lang/rust/tree/{TOOLCHAIN}",
            "notices": [f"rust/{path}" for path in rust_notices],
        },
    }
    json_file(destination / "inventory.json", inventory)
    lines = [
        "THIRD-PARTY NOTICES", "",
        "ReGen's Apache-2.0 grant does not relicense dependencies or the Rust runtime.",
        "Original license, copyright and notice files are included under licenses/.",
        "inventory.json identifies the exact locked package versions and source URLs.",
        "The inventory is conservative, not a list of code proven linked into the executable.",
        "Some upstream distributions declare MIT but omit a full license/copyright file.",
        "Those exact declarations and separate standard MIT terms are retained and explicitly flagged.",
        "This best-effort inventory does not establish license clearance; unresolved source gaps remain disclosed.",
        "System libraries supplied by the operating system are not bundled.", "",
    ]
    for package in packages:
        lines.extend([f"{package['name']} {package['version']}: {package['license'] or 'see license files'}", package["source"]])
        lines.extend(f"  licenses/{path}" for path in package["notices"])
        if package["notice_source_gap"]:
            lines.extend(["  UPSTREAM NOTICE SOURCE GAP: original license or copyright files are unavailable; details below", "  " + package["notice_source_gap"]["reason"]])
        lines.append("")
    lines.extend([f"Rust {TOOLCHAIN}", inventory["rust"]["source"]])
    lines.extend(f"  licenses/{path}" for path in inventory["rust"]["notices"])
    return "\n".join(lines) + "\n"
