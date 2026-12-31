#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Exercise local Foundation golden bytes and the explicitly selected CERT executable."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CERT = ROOT.parent / "critx-cert"
GOLDEN = ROOT.parent / "critx-foundation/crates/critx-protocol/tests/golden"


def run(root, binary, *args, status=0):
    result = subprocess.run([binary, *args], cwd=root, capture_output=True, timeout=60)
    if result.returncode != status:
        raise RuntimeError(f"{binary.name} {args[0]} returned {result.returncode} "
                           f"(expected {status}): {result.stderr[:240]!r} {result.stdout[:240]!r}")
    return json.loads(result.stdout)


def compare(root, regen, name, profile):
    result = root / "canonical"
    run(root, regen, "normalize", "--format", profile, "--input", name,
        "--output", result.name, "--evidence", "none", "--json")
    if (result / "result.json").read_bytes() != (root / name).read_bytes():
        raise ValueError(f"{name} changed during canonicalization")
    return result / "result.json"


def golden_records(root, regen, golden):
    formats = set()
    for folder, stems in [
        ("", "inventory packet attestation derivation disclosure openings trust-pins "
             "assurance-plan profile native-v2 proof add-bundle "
             "verification-recipe target-measurement instrumentation-equivalence"),
        ("lifecycle", "plan run decision profile critic-verdict release-authorization multi-step-allow"),
        ("review", "review-r1"),
    ]:
        for stem in stems.split():
            path = root / "fixture.json"
            shutil.copyfile(golden / folder / f"{stem}.json", path)
            formats.add(json.loads(path.read_bytes())["format"])
            compare(root, regen, path.name, "record")
    # The review requirements reader ships a Rust shape without a golden file.
    path = root / "requirements.json"
    path.write_bytes(b'{"format":"critx.review-requirements/1","units":[]}')
    compare(root, regen, path.name, "record")
    formats.add("critx.review-requirements/1")
    if len(formats) != 24:
        raise ValueError("unexpected record population")
    return len(formats)


def audit(root, regen, cert):
    for name, profile in [("bundle.json", "add-bundle"), ("inventory.json", "inventory")]:
        shutil.copyfile(compare(root, regen, name, profile), root / name)
    run(root, cert, "audit", "inventory.json")
    run(root, cert, "report", "bundle.json", "--reader", "critx.add-bundle/1")
    result = run(root, cert, "verify", "bundle.json", "--input", "inventory.json",
                 "--reader", "critx.add-bundle/1")
    run(root, regen, "convert", "--from", "add-bundle", "--to", "inventory",
        "--input", "bundle.json", "--output", "projected", "--json")
    shutil.copyfile(root / "projected/result.json", root / "projected.json")
    run(root, cert, "audit", "projected.json")
    return len(result["obligations"])


def binders(root, regen, cert):
    readers = run(root, cert, "capabilities")["purposes"]["report"]
    source = b'{"value":"sample"}'
    (root / "input").write_bytes(source)
    run(root, regen, "edit", "--format", "json", "--input", "input", "--output", "edit",
        "--redact", "/value", "--hide-original-digest", "--openings", "vault", "--json")
    wire = json.loads((root / "vault").read_bytes())["wire_openings"]
    disclosure = (root / "edit/disclosure.json").read_bytes()
    if wire["disclosure"] != {"bytes": len(disclosure), "sha256": "sha256:" + sha256(disclosure).hexdigest()}:
        raise ValueError("disclosure binding mismatch")
    (root / "openings.json").write_text(json.dumps(wire, sort_keys=True, separators=(",", ":")))
    outcomes = {}
    for kind in ("disclosure", "derivation", "openings"):
        name = f"{kind}.json"
        reader = f"critx-wire.{kind}/1"
        if kind != "openings":
            shutil.copyfile(root / "edit" / name, root / name)
        compare(root, regen, name, "binder")
        report = run(root, cert, "report", name, "--reader", reader,
                     status=0 if reader in readers else 1)
        if reader in readers:
            outcomes[reader] = "pass"
        elif any("unsupported_format" in item.get("reason", "") for item in report["obligations"]):
            outcomes[reader] = "reader unavailable"
        else:
            raise ValueError(f"unexpected refusal for {reader}")
    return outcomes


def packet_analysis(root, regen, cert):
    """CERT selects the two carriers and reads the private openings alongside the packet."""
    mention = "critx-wire.digest-mention/1"
    disclosure = "critx-wire.disclosure/1"
    derivation = "critx-wire.derivation/1"
    original = json.loads((root / "disclosure.json").read_bytes())["omissions"][0]["occurrence"]
    shutil.copyfile(root / "edit/input", root / "edited.json")

    def occurrence(key, name, kind, reader=None, visibility="public"):
        body = (root / key).read_bytes()
        row = dict(id=name, path=key, kind=kind, role="evidence", disclosure=visibility,
                   bytes=len(body), sha256="sha256:" + sha256(body).hexdigest())
        if reader is None:
            row["opaque"] = True
        else:
            row["reader"] = dict(reader_id=mention if reader == mention else "critx-wire.binder/1", names=[])
            if reader != mention:
                row["format"] = reader
        return row

    rows = [occurrence("input", original, "source", visibility="internal"),
            occurrence("edit/input", original + ".public", "report"),
            occurrence("disclosure.json", "disclosure.json", "policy", disclosure),
            occurrence("derivation.json", "derivation", "derivation", derivation),
            occurrence("edit/edit-trace.json", "edit-trace.json", "record"),
            occurrence("edited.json", "edited", "report", mention)]
    links = [dict(id="origin", source="edited", carrier="derivation", target="disclosure.json",
                  relation="derives_from"),
             dict(id="operation", source="edited", carrier="derivation", target="edit-trace.json",
                  relation="depends_on")]
    packet = dict(format="critx-wire.packet/1", id="local", occurrences=rows, relations=links,
                  roots=[x["id"] for x in rows])
    (root / "manifest.json").write_text(json.dumps(packet, sort_keys=True, separators=(",", ":")))
    compare(root, regen, "manifest.json", "packet")
    files = sorted(["manifest.json", "openings.json"] + [x["path"] for x in rows])
    entries = []
    for key in files:
        body = (root / key).read_bytes()
        entries.append(dict(key=key, byte_len=len(body), sha256=sha256(body).hexdigest()))
    inventory = dict(format="critx.inventory/1", entries=entries)
    (root / "private.json").write_text(json.dumps(inventory, sort_keys=True, separators=(",", ":")))
    compare(root, regen, "private.json", "inventory")
    result = run(root, cert, "analyze", "manifest.json", "--input", "private.json",
                 "--reader", "critx-wire.packet/1", "--packet-openings", "openings.json",
                 "--carrier", "edited.json=" + mention,
                 "--carrier", "derivation.json=" + derivation,
                 "--carrier", "disclosure.json=" + disclosure)
    checks = result["obligations"]
    if (sum(x["criterion"] == "carrier-content" for x in checks) != 3
            or not any(x["criterion"] == "openings" for x in checks)
            or not all(x["outcome"] == "pass" for x in checks)):
        raise ValueError("the packet examination did not check each selected binder")
    return len(checks)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--regen", type=Path, default=ROOT / "target/release/regen")
    parser.add_argument("--cert", type=Path, default=CERT / "target/release/critx-cert")
    parser.add_argument("--bundle", type=Path, default=CERT / "examples/add-bundle")
    parser.add_argument("--golden", type=Path, default=GOLDEN)
    args = parser.parse_args()
    regen, cert = args.regen.resolve(strict=True), args.cert.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="regen-foundation-") as work:
        root = Path(work)
        n = golden_records(root, regen, args.golden)
        sample = shutil.copytree(args.bundle, root / "delivery")
        checked = audit(sample, regen, cert)
        print(json.dumps({"canonical_records": n, "add_obligations": checked,
                          "inventory_audits": 2, "binder_reports": binders(root, regen, cert),
                          "packet_checks": packet_analysis(root, regen, cert)}))


if __name__ == "__main__":
    main()
