# SPDX-License-Identifier: Apache-2.0
"""Prepare Linux fixtures explicitly. ReGen never calls this script.

Uses the explicitly selected, trusted harness interpreter; does NOT inspect or
execute an unknown provider for metadata, install anything, or alter trust.
No qualification is inferred from creating these local test registrations.
"""
import hashlib
import importlib.util
import json
import os
import pathlib
import shutil
import signal
import resource
import socket
import struct
import sys
import time

MODES = ["identity", "values", "major", "feature", "nonce", "minimum", "missing-output", "early-exit", "nonzero", "duplicate-offset", "overlength", "oversize", "duplicate-key", "banner", "zero-credit", "blocked-output", "noncooperating-child", "escape", "undeclared", "environment", "environment-cleared", "network", "unicode-span", "unicode-split", "unicode-digest", "early-output", "trailing", "no-eof", "reject"]
MODES.append("provider-minima")
MODES.append("cli-json")
MODES += ["inherited-fd", "config-invalid", "config-malformed", "config-unsupported",
    "provenance-valid", "provenance-invocation", "provenance-operation",
    "provenance-artifact", "provenance-digest", "provenance-range", "provenance-unit"]
MODES.append("unicode-crlf")
MODES += ["provenance-output-artifact", "provenance-output-digest",
    "provenance-output-range", "provenance-unit-universe", "stderr-diagnostic"]
MODES += ["mapping-valid", "mapping-cross-source", "mapping-cross-output",
    "mapping-unknown-unit", "mapping-replayed", "mapping-unit-version",
    "mapping-unit-owner", "mapping-dimension-shape"]
MODES += ["mapping-empty", "parser-wire", "parser-forged-phase"]
MODES.append("index-evidence-budget")
MODES += ["oversize-metadata", "oversize-data", "reserved-kind", "gap-offset", "observation-reuse"]
MODES.append("parser-diagnostic")
MODES.append("raw-feature")
MODES += ["streaming-copy", "streaming-abort", "nonstreaming-output"]
MODES += ["common-v1", "common-v2"]
LIMITS = dict(control_bytes=1048576, frame_bytes=1048576, stream_bytes=1073741824,
    input_resource_bytes=1073741824, output_bytes=1073741824, report_bytes=16777216,
    stderr_bytes=65536, spool_bytes=2147483648, memory_bytes=268435456, artifacts=1024,
    resources=1024, outputs=1024, streams=2048, open_streams=16, frames=1048576,
    units=1000000, diagnostics=1024, depth=64, dag_nodes=4096, dag_edges=16384,
    wall_ms=300000, cpu_ms=300000, cancel_grace_ms=5000, kill_grace_ms=2000,
    handshake_ms=5000, credit_bytes=4194304, queue_bytes=8388608,
    expansion_nodes=1000000, alias_depth=32)
CONFIG_SCHEMA = b'{"type":"object","properties":{},"required":[],"additionalProperties":false}'
PROFILE = b"all finite octet sequences; opaque transport conformance, edition 1\n"
MAPPING_RESULTS = b'{"$id":"urn:regen:fixture:mapping-results:1","oneOf":[{"$ref":"urn:regen:contract:common:1#/$defs/DimensionResult"},{"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"}]}'
BOOLEAN_PROFILE = b"false | true; exact ASCII Boolean token; no whitespace or recovery"
INDEX_RESULTS = b'{"$id":"urn:regen:fixture:mapping-results:1","type":"array","items":{"$ref":"urn:regen:contract:common:1#/$defs/UnitRef"}}'

def encode(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode("utf-8")

def digest(data):
    return hashlib.sha256(data).hexdigest()

if len(sys.argv) != 3 or sys.platform != "linux" or not pathlib.Path(sys.argv[2]).is_absolute():
    raise SystemExit("usage: explicit-python prepare.py EMPTY-OUTPUT-DIR ABSOLUTE-ENV-LAUNCHER (Linux only)")
out = pathlib.Path(sys.argv[1]).absolute()
out.mkdir(mode=0o700, parents=True, exist_ok=False)
source = pathlib.Path(__file__).resolve().parent
# Keep every replacement experiment in this disposable fixture tree.
interpreter = out / "python-fixture"
shutil.copyfile(pathlib.Path(sys.executable).resolve(), interpreter)
home = out / "python-home"
stdlib = pathlib.Path(os.__file__).resolve().parent
interpreter.chmod(0o700)
launcher = out / "launcher-fixture"
shutil.copyfile(pathlib.Path(sys.argv[2]).resolve(), launcher)
launcher.chmod(0o700)
for name in ("adapter.py", "fixture_import.py", "fixture-asset.txt"):
    shutil.copyfile(source / name, out / name)
(out / "config.schema.json").write_bytes(CONFIG_SCHEMA)
(out / "opaque-profile.txt").write_bytes(PROFILE)
(out / "mapping-results.schema.json").write_bytes(MAPPING_RESULTS)
(out / "index-results.schema.json").write_bytes(INDEX_RESULTS)
runtime = set()
for loaded in tuple(sys.modules.values()):
    path = getattr(loaded, "__file__", None)
    if path and pathlib.Path(path).is_file():
        runtime.add(pathlib.Path(path).resolve())
        cached = getattr(loaded, "__cached__", None)
        if cached and pathlib.Path(cached).is_file():
            runtime.add(pathlib.Path(cached).resolve())
# Actual libraries already loaded by this known trusted harness interpreter.
# The selected provider imports this same finite standard-library population.
for line in pathlib.Path("/proc/self/maps").read_text().splitlines():
    fields = line.split(None, 5)
    if len(fields) == 6 and fields[5].startswith("/") and pathlib.Path(fields[5]).is_file():
        runtime.add(pathlib.Path(fields[5]).resolve())
cache = pathlib.Path("/etc/ld.so.cache")
if cache.is_file():
    runtime.add(cache.resolve())
# The fixture-preparation script itself is not part of provider execution.
runtime.discard(pathlib.Path(__file__).resolve())
runtime.discard(pathlib.Path(sys.executable).resolve())
# The copied binary must not fall back to its compiled installation prefix.
# Copy the trusted interpreter's actually imported stdlib population at its
# original relative layout; PYTHONHOME is fixed registration argv, not ambient
# environment inheritance. -P/-s/-S/-B disable path/user/site/cache side effects.
for path in tuple(runtime):
    if path.is_relative_to(stdlib):
        copied = home / "lib" / stdlib.name / path.relative_to(stdlib)
        copied.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, copied)
        runtime.remove(path)
        runtime.add(copied)
# Prefix landmark may be frozen and hence absent from the imported population.
landmark = home / "lib" / stdlib.name / "os.py"
if not landmark.exists():
    landmark.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(stdlib / "os.py", landmark)
runtime.add(landmark)
package = digest(launcher.read_bytes())
for mode in MODES:
    config_schema = CONFIG_SCHEMA
    if mode == "config-invalid":
        config_schema = b'{"type":"object","properties":{"x":{"type":"boolean"}},"required":["x"],"additionalProperties":false}'
    if mode == "config-unsupported":
        config_schema = b'{"type":"object","unevaluatedProperties":false}'
    config = {"id":"urn:regen:fixture:config:1","version":"1.0.0","sha256":digest(config_schema)}
    profile = {"id":"opaque-conformance","version":"1.0.0","sha256":digest(PROFILE)}
    media = {"media_type":"text/plain" if mode.startswith("unicode-") else "application/octet-stream","profile":profile}
    operation = {"operation":"transform","inputs":[media],"outputs":[media],"config_schema":config,
        "result_schema":config,"determinism":"pure_deterministic","inverse_relations":[],
        "limits":LIMITS,"required_capabilities":[],"streaming":mode != "nonstreaming-output"}
    if mode.startswith("provenance-"):
        common = source.parents[2] / "regen-core" / "contracts" / "common.schema.json"
        operation["result_schema"] = {"id":"urn:regen:contract:common:1","version":"1.0.0","sha256":digest(common.read_bytes())}
    if mode.startswith("mapping-"):
        common = source.parents[2] / "regen-core" / "contracts" / "common.schema.json"
        common_binding = {"id":"urn:regen:contract:common:1","version":"1.0.0","sha256":digest(common.read_bytes())}
        boolean = {"media_type":"application/x-boolean","profile":{"id":"example-boolean","version":"1.0.0","sha256":digest(BOOLEAN_PROFILE)}}
        report_media = {"media_type":"application/json","profile":common_binding}
        operation.update(operation="compare", inputs=[boolean, report_media],
            outputs=[report_media], config_schema=common_binding,
            result_schema={"id":"urn:regen:fixture:mapping-results:1","version":"1.0.0","sha256":digest(MAPPING_RESULTS)})
    if mode.startswith("parser-"):
        common = source.parents[2] / "regen-core" / "contracts" / "common.schema.json"
        common_binding = {"id":"urn:regen:contract:common:1","version":"1.0.0","sha256":digest(common.read_bytes())}
        boolean = {"media_type":"application/x-boolean","profile":{"id":"example-boolean","version":"1.0.0","sha256":digest(BOOLEAN_PROFILE)}}
        operation.update(operation="parse", inputs=[boolean],
            outputs=[boolean, {"media_type":"application/json","profile":common_binding}],
            config_schema=common_binding, result_schema=common_binding)
    if mode == "index-evidence-budget":
        common = source.parents[2] / "regen-core" / "contracts" / "common.schema.json"
        common_binding = {"id":"urn:regen:contract:common:1","version":"1.0.0","sha256":digest(common.read_bytes())}
        boolean = {"media_type":"application/x-boolean","profile":{"id":"example-boolean","version":"1.0.0","sha256":digest(BOOLEAN_PROFILE)}}
        operation.update(operation="index", inputs=[boolean],
            outputs=[{"media_type":"application/json","profile":common_binding}],
            config_schema=common_binding,
            result_schema={"id":"urn:regen:fixture:mapping-results:1","version":"1.0.0","sha256":digest(INDEX_RESULTS)})
    if mode == "provider-minima":
        operation["limits"] = dict(LIMITS, frame_bytes=4096, credit_bytes=8192)
    if mode == "common-v2":
        operation["limits"] = dict(LIMITS, resources=2048, artifacts=2048, outputs=2048, streams=4096)
    descriptor = {"format":"regen.adapter/1","id":"fixture-identity","version":"1.0.0",
        "package_sha256":package,"contract_major":2 if mode == "common-v2" else 1,"minor_min":0,"minor_max":0,
        "operations":[operation],"license_expression":"Apache-2.0","notices":[],
        "dependencies":[],"targets":["linux-x86_64"]}
    descriptor_path = out / (mode + ".descriptor.json")
    descriptor_bytes = encode(descriptor)
    descriptor_path.write_bytes(descriptor_bytes)
    members = []
    paths = {p: "runtime" for p in runtime}
    paths.update({launcher:"executable",interpreter:"interpreter",out / "adapter.py":"script",out / "fixture_import.py":"import",
        out / "fixture-asset.txt":"asset",descriptor_path:"asset"})
    for path, kind in sorted(paths.items(), key=lambda item: str(item[0])):
        raw = path.read_bytes()
        members.append({"path":str(path),"kind":kind,"bytes":len(raw),"sha256":digest(raw)})
    registration = {"format":"regen.local-executable/2","adapter_id":"fixture-identity","executable":str(launcher),
        "argv":["PYTHONHOME=" + str(home),str(interpreter),"-X","utf8","-P","-s","-S","-B",str(out / "adapter.py"),mode,str(descriptor_path)],"descriptor_sha256":digest(descriptor_bytes),
        "target":"linux-x86_64","isolation":"linux-landlock-seccomp/2","address_space_bytes":268435456,"members":members}
    (out / (mode + ".registration.json")).write_bytes(encode(registration))
(out / "catalog.json").write_bytes(encode([{"adapter_id":"unregistered-fixture","descriptor_sha256":"0" * 64,
    "package_sha256":"1" * 64,"publisher":"fixture-only","signature":"unverified-fixture-signature","qualification":"not_run"}]))
