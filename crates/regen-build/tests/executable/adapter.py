# SPDX-License-Identifier: Apache-2.0
"""Direct protocol conformance fixture, NOT a supported SDK or installer.

Run only through an explicit local registration. Stdout is always protocol.
The parent harness supplies exact descriptor bytes/digest as fixed arguments.
"""
import hashlib
import json
import os
import signal
import socket
import struct
import sys
import time
import importlib.util

MODE, DESCRIPTOR = sys.argv[1:3]
# An actual imported module and owned asset exercise closure changes independently.
base = os.path.dirname(os.path.realpath(__file__))
spec = importlib.util.spec_from_file_location("fixture_import", base + "/fixture_import.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
with open(base + "/fixture-asset.txt", "rb") as asset:
    assert asset.read().startswith(module.ASSET)

def phase(name):
    # Finite fixture diagnosis, never interpreted as protocol by the host.
    sys.stderr.write("fixture:" + name + "\n")
    sys.stderr.flush()


def receive():
    global last_control_bytes
    prefix = sys.stdin.buffer.read(13)
    if not prefix:
        raise EOFError("host EOF")
    if len(prefix) != 13:
        raise RuntimeError("short host prefix")
    kind, m, n = struct.unpack(">BIQ", prefix)
    if m > 1048576 or n > 1048576:
        raise RuntimeError("host frame exceeds fixture ceiling")
    metadata = sys.stdin.buffer.read(m)
    payload = sys.stdin.buffer.read(n)
    last_control_bytes = metadata
    if len(metadata) != m or len(payload) != n:
        raise RuntimeError("short host frame")
    return kind, (struct.unpack(">QQ", metadata) if kind == 8 else json.loads(metadata)), payload


def control(kind, value):
    metadata = json.dumps(value, separators=(",", ":"), ensure_ascii=True).encode("utf-8")
    sys.stdout.buffer.write(struct.pack(">BIQ", kind, len(metadata), 0))
    sys.stdout.buffer.write(metadata)
    sys.stdout.buffer.flush()


def data(stream, offset, payload):
    sys.stdout.buffer.write(struct.pack(">BIQQQ", 8, 16, len(payload), stream, offset))
    sys.stdout.buffer.write(payload)
    sys.stdout.buffer.flush()


kind, hello, payload = receive()
assert kind == 1 and not payload
phase("hello")
if MODE == "early-exit":
    sys.exit(7)
if MODE == "banner":
    sys.stdout.buffer.write(b"provider startup banner\n")
    sys.stdout.buffer.flush()
    sys.exit(0)
if MODE == "oversize":
    sys.stdout.buffer.write(struct.pack(">BIQ", 2, 0xFFFFFFFF, 0xFFFFFFFFFFFFFFFF))
    sys.stdout.buffer.flush()
    sys.exit(0)
if MODE in ("oversize-metadata", "reserved-kind"):
    kind = 2 if MODE == "oversize-metadata" else 12
    sys.stdout.buffer.write(struct.pack(">BIQ", kind, 0xFFFFFFFF, 0))
    sys.stdout.buffer.flush()
    sys.exit(0)
if MODE == "duplicate-key":
    metadata = b'{"protocol_major":1,"protocol_major":1}'
    sys.stdout.buffer.write(struct.pack(">BIQ", 2, len(metadata), 0) + metadata)
    sys.stdout.buffer.flush()
    sys.exit(0)
with open(DESCRIPTOR, "rb") as source:
    descriptor = source.read()
# Descriptor itself must be a registered owned asset; read only after launch.
descriptor_value = json.loads(descriptor)
limits = {k: min(v, descriptor_value["operations"][0]["limits"][k]) for k, v in hello["limits"].items()}
if MODE in ("common-v1", "common-v2"):
    assert hello["limits"] == limits, "host must send the already-clamped offer"
    assert limits["resources"] == (1024 if MODE == "common-v1" else 2048)
ack = {"protocol_major": 2 if MODE == "major" else 1, "minor": 0,
       "features": ["duplex-credit/1"] if MODE == "raw-feature" else ["raw-data/1"] if MODE == "feature" else ["raw-data/1", "duplex-credit/1"],
       "limits": limits, "nonce": hello["nonce"], "descriptor_sha256": hashlib.sha256(descriptor).hexdigest()}
if MODE == "nonce":
    ack["nonce"] = "0" * 64
if MODE == "minimum":
    ack["limits"]["frame_bytes"] = max(1, limits["frame_bytes"] - 1)
control(2, ack)
kind, request, payload = receive()
assert kind == 3 and not payload
inv = request["invocation"]
assert inv["contract_major"] == descriptor_value["contract_major"]
assert inv["limits"] == limits
if MODE.startswith("parser-") or MODE == "index-evidence-budget":
    # Capture the object bytes actually received, not a reconstructed JSON value.
    assert last_control_bytes.startswith(b'{"invocation":') and last_control_bytes.endswith(b'}')
    transmitted = last_control_bytes[len(b'{"invocation":'):-1]
    sys.stderr.write("fixture-invocation-hex:" + transmitted.hex() + "\n")
    sys.stderr.flush()
    if MODE == "index-evidence-budget":
        # Real bounded stderr makes the completed observation fit individually
        # while crossing the aggregate report budget after the 64KiB Report.
        captured = len(("fixture:hello\nfixture-invocation-hex:" + transmitted.hex() + "\n").encode("utf-8"))
        assert captured < 60000
        sys.stderr.write("x" * (60000 - captured))
        sys.stderr.flush()
rid = inv["request_id"]
if MODE == "reject":
    control(5, {"request_id": rid, "disposition": "dependency_incomplete", "diagnostics": []})
    sys.exit(0)
phase("invoke")
control(4, {"request_id": rid})
phase("ready")
if MODE == "stderr-diagnostic":
    sys.stderr.buffer.write(b'fixture-untrusted:\xff"\\\n')
    sys.stderr.buffer.flush()
if MODE in ("environment", "environment-cleared"):
    assert "REGEN_PARENT_SECRET" not in os.environ
if MODE == "environment":
    control(11, {"request_id": rid, "disposition": "dependency_incomplete", "outputs": {
        "format": "regen.outputs/1", "request_id": rid, "entries": [], "inverse_mode": "primary_output_only",
        "disclosure_state": "unknown", "disclosures": [], "source_carrying_codec": False}, "reports": [], "diagnostics": []})
    sys.exit(0)
if MODE in ("escape", "undeclared", "network"):
    try:
        if MODE == "network":
            with socket.socket() as connection:
                connection.connect(("127.0.0.1", 9))
        else:
            with open("../../secret" if MODE == "escape" else "/etc/passwd", "rb") as source:
                source.read(1)
    except (PermissionError, FileNotFoundError, OSError):
        control(11, {"request_id": rid, "disposition": "dependency_incomplete", "outputs": {
            "format": "regen.outputs/1", "request_id": rid, "entries": [], "inverse_mode": "primary_output_only",
            "disclosure_state": "unknown", "disclosures": [], "source_carrying_codec": False}, "reports": [], "diagnostics": []})
        sys.exit(0)
    raise RuntimeError("ambient capability was not refused")

def stream_copies():
    import resource

    def begin(artifact, direction):
        kind, frame, _ = receive()
        assert kind == 6 and frame["content"] == {"artifact": artifact, "direction": direction}
        return frame["stream_id"]

    def grant(stream, remaining):
        control(7, {"request_id": rid, "stream_id": stream,
                    "grant_bytes": min(limits["credit_bytes"], remaining)})

    def end(stream, artifact, length, digest):
        kind, frame, _ = receive()
        assert kind == 9 and frame["stream_id"] == stream
        assert frame["bytes"] == length == artifact["bytes"]
        assert frame["sha256"] == digest == artifact["sha256"]

    config = inv["operation"]["config"]["artifact"]
    declarations = []
    seen = set()
    for artifact, direction in [(config, "input")] + [
        (r["artifact"], "resource") for r in inv["resources"]["resources"]
    ]:
        if artifact["id"] in seen:
            continue
        seen.add(artifact["id"])
        stream = begin(artifact, direction)
        body = bytearray()
        while len(body) < artifact["bytes"]:
            grant(stream, artifact["bytes"] - len(body))
            kind, frame, payload = receive()
            assert kind == 8 and frame == (stream, len(body))
            body.extend(payload)
        end(stream, artifact, len(body), hashlib.sha256(body).hexdigest())
        if artifact == config:
            assert json.loads(body) == {}
        if artifact["role"] == "output-declaration":
            declarations.append(json.loads(body))

    entries = []
    for index, (artifact, declaration) in enumerate(zip(
        (a for a in inv["inputs"] if a["id"] not in seen), declarations, strict=True
    )):
        source = begin(artifact, "input")
        target = 2 * index + 1
        control(6, {"request_id": rid, "stream_id": target,
                    "content": {"direction": "output", "declaration": declaration}})
        offset = 0
        digest = hashlib.sha256()
        while offset < artifact["bytes"]:
            # Withhold input credit until the provider has received output credit.
            kind, frame, _ = receive()
            assert kind == 7 and frame["stream_id"] == target
            grant(source, artifact["bytes"] - offset)
            kind, position, payload = receive()
            assert kind == 8 and position == (source, offset)
            assert len(payload) == frame["grant_bytes"]
            data(target, offset, payload)
            if MODE == "streaming-abort":
                sys.exit(1)
            offset += len(payload)
            digest.update(payload)
        end(source, artifact, offset, digest.hexdigest())
        control(9, {"request_id": rid, "stream_id": target, "bytes": offset, "sha256": digest.hexdigest()})
        product = {key: declaration[key] for key in ("id", "role", "media_type", "profile")}
        product.update(bytes=offset, sha256=digest.hexdigest(), display_name=None)
        entries.append({"artifact": product, "kind": declaration["kind"]})

    phase("peak-rss-kib:" + str(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss))
    control(11, {"request_id": rid, "disposition": "completed", "outputs": {
        "format": "regen.outputs/1", "request_id": rid, "entries": entries, "inverse_mode": "primary_output_only",
        "disclosure_state": "unknown", "disclosures": [], "source_carrying_codec": False}, "reports": [], "diagnostics": []})


if MODE in ("streaming-copy", "streaming-abort", "nonstreaming-output"):
    stream_copies()
    sys.exit(0)

expected = []
seen = set()
for artifact in inv["inputs"] + [inv["operation"]["config"]["artifact"]] + [r["artifact"] for r in inv["resources"]["resources"]]:
    if artifact["id"] not in seen:
        seen.add(artifact["id"])
        expected.append(artifact)
inputs = {}
total_input_bytes = 0
closed = set()
output_credit = {}
outputs = []
declarations = []
primary = None
early_input = None
early_output_begun = False

# The direct fixture has a finite 1MiB data corpus, not production buffering.
while len(closed) < len(expected):
    kind, metadata, payload = receive()
    if kind == 10:
        control(11, {"request_id": rid, "disposition": "cancelled", "outputs": {
            "format": "regen.outputs/1", "request_id": rid, "entries": [], "inverse_mode": "primary_output_only",
            "disclosure_state": "unknown", "disclosures": [], "source_carrying_codec": False}, "reports": [], "diagnostics": []})
        sys.exit(0)
    if kind == 6:
        stream = metadata["stream_id"]
        artifact = metadata["content"]["artifact"]
        assert stream > 0 and stream % 2 == 0 and artifact in expected and stream not in inputs
        inputs[stream] = [artifact, bytearray()]
        if MODE == "early-output" and artifact["id"] == inv["inputs"][0]["id"]:
            if artifact["bytes"] <= 0:
                raise ValueError("early-output fixture requires a non-empty primary input")
            # Wait for declarations before starting output and granting input credit.
            early_input = (stream, artifact)
        elif artifact["bytes"]:
            # Batched credit deliberately covers multiple split DATA frames.
            control(7, {"request_id": rid, "stream_id": stream, "grant_bytes": min(limits["credit_bytes"], artifact["bytes"])})
    elif kind == 8:
        stream, offset = metadata
        artifact, content = inputs[stream]
        assert offset == len(content)
        content.extend(payload)
        total_input_bytes += len(payload)
        assert total_input_bytes <= 1048576
        assert len(content) <= min(1048576, artifact["bytes"])
        if artifact["bytes"] > len(content) and len(content) % limits["credit_bytes"] == 0:
            control(7, {"request_id": rid, "stream_id": stream, "grant_bytes": min(limits["credit_bytes"], artifact["bytes"] - len(content))})
    elif kind == 9:
        stream = metadata["stream_id"]
        artifact, content = inputs[stream]
        assert metadata["bytes"] == len(content) == artifact["bytes"]
        assert metadata["sha256"] == hashlib.sha256(content).hexdigest() == artifact["sha256"]
        closed.add(artifact["id"])
        if artifact["role"] == "output-declaration":
            declaration = json.loads(content)
            if any(e["role"] == declaration["role"] for e in inv["expected_outputs"]):
                declarations.append(declaration)
        if artifact["id"] == inv["inputs"][0]["id"]:
            primary = bytes(content)
    elif kind == 7:
        output_credit[metadata["stream_id"]] = output_credit.get(metadata["stream_id"], 0) + metadata["grant_bytes"]
    else:
        raise RuntimeError("unexpected host frame")
    if MODE == "early-output" and early_input is not None and early_input[1]["id"] not in closed and declarations and not early_output_begun:
        # Start output before granting any credit to the final input.
        control(6, {"request_id": rid, "stream_id": 1, "content": {"direction": "output", "declaration": declarations[0]}})
        early_output_begun = True
        stream, artifact = early_input
        control(7, {"request_id": rid, "stream_id": stream, "grant_bytes": min(limits["credit_bytes"], artifact["bytes"])})

if MODE == "early-output" and not early_output_begun:
    raise RuntimeError("early-output fixture did not begin output before the primary input closed")

def mapping_reports():
    # This fixture implements one actual grammar, not a generic JSON data IR.
    # All bodies have already passed the raw stream length/hash checks above.
    selected = inv["inputs"]
    roles = ["mapping-original", "mapping-output", "mapping-source-units",
             "mapping-output-units", "mapping-dispositions",
             "mapping-provenance", "mapping-manifest"]
    assert inv["operation"]["operation"] == "compare"
    assert [artifact["role"] for artifact in selected] == roles
    captured = {artifact["id"]: content for artifact, content in inputs.values()}
    config = json.loads(captured[inv["operation"]["config"]["artifact"]["id"]])
    assert config["expected_relation"] is None
    assert config["policy"]["id"]["id"] == "boolean-equality"

    def boolean(artifact):
        body = captured[artifact["id"]]
        if body not in (b"false", b"true"):
            raise RuntimeError("strict Boolean grammar: no whitespace or recovery")
        return body == b"true"

    def occurrence_id(artifact, universe):
        state = hashlib.sha256(b"regen.fixture.boolean-unit/1\n")
        zero = struct.pack(">Q", 0)
        owner, digest = artifact["id"].encode("utf-8"), artifact["sha256"].encode("ascii")
        for part in (owner, digest, universe.encode("ascii"), b"1.0.0", b"present",
                     owner, digest, zero, struct.pack(">Q", artifact["bytes"]), zero, zero):
            state.update(struct.pack(">Q", len(part)))
            state.update(part)
        return state.hexdigest()

    def inventory(artifact):
        boolean(artifact)
        span = {"artifact_id": artifact["id"], "sha256": artifact["sha256"],
                "start": 0, "end": artifact["bytes"]}
        return [{"id": occurrence_id(artifact, universe),
                 "universe": universe, "universe_version": "1.0.0",
                 "span": dict(span), "occurrence": 0, "path": []}
                for universe in ("source_bytes", "lexical_trivia", "syntax", "typed_values")]

    source, target = selected[:2]
    source_units, target_units = inventory(source), inventory(target)
    # Reconstruct from actual grammar bytes and compare every frozen field.
    # Never attest producer-supplied ledgers by merely returning them.
    assert json.loads(captured[selected[2]["id"]]) == source_units
    assert json.loads(captured[selected[3]["id"]]) == target_units
    equal = boolean(source) == boolean(target)

    def location(unit):
        return {"kind": "known", "selector": {"span": dict(unit["span"]), "json_pointer": None},
                "unit": unit}

    edges = [{"output": location(output), "sources": [location(original)],
              "relation": "copy", "operation": inv["operation"],
              "reason": "independent exact Boolean occurrence comparison"}
             for original, output in zip(source_units, target_units)] if equal else []
    invocation_bytes = json.dumps(inv, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    proof = {"format": "regen.provenance/1",
             "invocation_sha256": hashlib.sha256(invocation_bytes).hexdigest(), "edges": edges}
    if MODE == "mapping-empty":
        proof["edges"] = []
    if MODE == "mapping-cross-source":
        edges[0]["sources"] = [edges[0]["output"]]
    elif MODE == "mapping-cross-output":
        edges[0]["output"] = edges[0]["sources"][0]
    elif MODE == "mapping-unknown-unit":
        edges[0]["sources"][0]["unit"]["id"] = "not-extracted"
    elif MODE == "mapping-replayed":
        proof["invocation_sha256"] = "0" * 64
    elif MODE == "mapping-unit-version":
        edges[0]["sources"][0]["unit"]["universe_version"] = "9.0.0"
    elif MODE == "mapping-unit-owner":
        edges[0]["sources"][0]["unit"]["span"] = dict(edges[0]["output"]["unit"]["span"])
    elif MODE not in ("mapping-valid", "mapping-dimension-shape", "mapping-empty"):
        raise RuntimeError("unknown selected mapping fixture mode")
    comparison = {"dimension": "structural_preservation", "verdict": "pass" if equal else "fail",
                  "reason": "actual strict Boolean comparison, independent occurrence ledgers",
                  "evidence": [], "comparison_artifacts": selected, "expected_relation": None}
    if MODE == "mapping-dimension-shape":
        comparison["unexpected"] = True
    return {role: json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
            for role, value in (("comparison", comparison), ("checked-mappings", proof))}

contextual_reports = mapping_reports() if MODE.startswith("mapping-") else (
    {"source-units": b"[]" + b" " * 65534} if MODE == "index-evidence-budget" else None)
if MODE.startswith("parser-") and primary not in (b"false", b"true"):
    source = inv["inputs"][0]
    # Deliberately claim Input even when the host is checking F or I output.
    diagnostic = {"code":"fixture-invalid", "severity":"error", "message":"strict fixture parser rejection",
        "phase":"input", "related_ids":[source["id"]], "spans":[], "units":[]}
    control(11, {"request_id":rid, "disposition":"invalid_input", "outputs":{
        "format":"regen.outputs/1", "request_id":rid, "entries":[], "inverse_mode":"primary_output_only",
        "disclosure_state":"unknown", "disclosures":[], "source_carrying_codec":False},
        "reports":[], "diagnostics":[diagnostic]})
    sys.exit(0)

if MODE == "missing-output":
    phase("missing-output")
    declarations = declarations[:1]
for index, declaration in enumerate(declarations):
    stream = 2 * index + 1
    if not (early_output_begun and index == 0):
        control(6, {"request_id": rid, "stream_id": stream, "content": {"direction": "report" if declaration["kind"] == "report" else "output", "declaration": declaration}})
    if MODE == "oversize-data":
        # Only an actual prefix/metadata is emitted; no huge payload is built.
        sys.stdout.buffer.write(struct.pack(">BIQQQ", 8, 16, limits["frame_bytes"] + 1, stream, 0))
        sys.stdout.buffer.flush()
        sys.exit(0)
    if MODE == "noncooperating-child":
        while output_credit.get(stream, 0) == 0:
            kind, metadata, payload = receive()
            assert kind == 7
            output_credit[stream] = output_credit.get(stream, 0) + metadata["grant_bytes"]
        if os.fork() == 0:
            signal.signal(signal.SIGTERM, signal.SIG_IGN)
            while True:
                time.sleep(1)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        sys.stderr.buffer.write(b"child-started\n")
        sys.stderr.buffer.flush()
        data(stream, 0, b"x")
        while True:
            time.sleep(1)
    if MODE == "blocked-output":
        # A bounded slow host sink forces pipe backpressure during these finite
        # frames. Read cancellation independent of credit, then send late success.
        offset = 0
        digest = hashlib.sha256()
        while offset < declaration["maximum_bytes"]:
            if output_credit.get(stream, 0) == 0:
                kind, metadata, payload = receive()
                if kind == 10:
                    break
                assert kind == 7
                output_credit[stream] = output_credit.get(stream, 0) + metadata["grant_bytes"]
            count = min(output_credit[stream], limits["frame_bytes"], declaration["maximum_bytes"] - offset)
            chunk = b"x" * count
            data(stream, offset, chunk)
            digest.update(chunk)
            output_credit[stream] -= count
            offset += count
        digest = digest.hexdigest()
        control(9, {"request_id": rid, "stream_id": stream, "bytes": offset, "sha256": digest})
        artifact = {k: declaration[k] for k in ("id", "role", "media_type", "profile")}
        artifact.update({"bytes": offset, "sha256": digest, "display_name": None})
        outputs.append({"artifact": artifact, "kind": declaration["kind"]})
        continue
    raw = primary or b""
    if MODE == "inherited-fd":
        try:
            raw = os.read(int(raw), 64)
        except OSError as error:
            assert error.errno == 9
            raw = b"closed"
        phase("inherited-fd")
    if contextual_reports is not None:
        assert declaration["kind"] == "report"
        raw = contextual_reports[declaration["role"]]
        phase(MODE)
    elif declaration["kind"] == "report":
        source = inv["inputs"][0]
        source_span = {"artifact_id": source["id"], "sha256": source["sha256"], "start": 0, "end": source["bytes"]}
        output = outputs[0]["artifact"]
        output_span = {"artifact_id": output["id"], "sha256": output["sha256"], "start": 0, "end": output["bytes"]}
        unit = {"id":"source-occurrence", "universe":"source_bytes", "universe_version":"1.0.0",
                "span":dict(source_span), "occurrence":0, "path":["fixture"]}
        location = {"kind":"known", "selector":{"span":source_span, "json_pointer":None}, "unit":unit}
        edge = {"output":{"kind":"known", "selector":{"span":output_span, "json_pointer":None}, "unit":None},
                "sources":[location], "relation":"copy", "operation":inv["operation"], "reason":"fixture bytes"}
        invocation_bytes = json.dumps(inv, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
        report = {"format":"regen.provenance/1", "invocation_sha256":hashlib.sha256(invocation_bytes).hexdigest(), "edges":[edge]}
        if MODE == "provenance-invocation":
            report["invocation_sha256"] = "0" * 64
        if MODE == "provenance-operation":
            edge["operation"] = dict(inv["operation"], operation="parse")
        if MODE == "provenance-artifact":
            source_span["artifact_id"] = "absent"
        if MODE == "provenance-digest":
            source_span["sha256"] = "0" * 64
        if MODE == "provenance-range":
            source_span["end"] += 1
        if MODE == "provenance-unit":
            unit["span"]["end"] = 0
        if MODE == "provenance-output-artifact":
            output_span["artifact_id"] = "absent"
        if MODE == "provenance-output-digest":
            output_span["sha256"] = "0" * 64
        if MODE == "provenance-output-range":
            output_span["end"] += 1
        if MODE == "provenance-unit-universe":
            unit["universe"] = "syntax"
        raw = json.dumps(report, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
        phase(MODE)
    if MODE in ("values", "cli-json"):
        parsed = json.loads(raw)
        assert parsed == {"enabled": False, "items": [], "value": None}
    if MODE == "overlength":
        phase("overlength")
        raw += b"!"
    if MODE == "zero-credit":
        phase("zero-credit")
        data(stream, 0, b"x")
        sys.exit(0)
    offset = 0
    while offset < len(raw):
        if output_credit.get(stream, 0) == 0:
            kind, metadata, payload = receive()
            if kind == 10:
                # Deliberately late success is never host acceptance.
                break
            assert kind == 7
            output_credit[stream] = output_credit.get(stream, 0) + metadata["grant_bytes"]
        if MODE == "overlength":
            # Intentionally violate the exact declared bound/credit, rather
            # than waiting forever for a credit grant the host cannot issue.
            data(stream, offset, raw[offset:])
            sys.exit(0)
        split = limits["frame_bytes"] if declaration["kind"] == "report" else 2
        count = min(output_credit[stream], limits["frame_bytes"], split, len(raw) - offset)
        if MODE == "duplicate-offset" and offset != 0:
            phase("duplicate-offset")
        sent_offset = 0 if MODE == "duplicate-offset" else offset + 1 if MODE == "gap-offset" else offset
        data(stream, sent_offset, raw[offset:offset + count])
        output_credit[stream] -= count
        offset += count
    digest = hashlib.sha256(raw).hexdigest()
    control(9, {"request_id": rid, "stream_id": stream, "bytes": len(raw), "sha256": digest})
    artifact = {k: declaration[k] for k in ("id", "role", "media_type", "profile")}
    artifact.update({"bytes": len(raw), "sha256": digest, "display_name": None})
    outputs.append({"artifact": artifact, "kind": declaration["kind"]})

inventory = {"format": "regen.outputs/1", "request_id": rid, "entries": outputs,
             "inverse_mode": "primary_output_only", "disclosure_state": "unknown", "disclosures": [], "source_carrying_codec": False}
complete = {"request_id": rid, "disposition": "completed", "outputs": inventory, "reports": [], "diagnostics": []}
complete["reports"] = [entry["artifact"] for entry in outputs if entry["kind"] == "report"]
if MODE == "early-output":
    assert early_output_begun
    complete["diagnostics"] = [{"code": "early-provisional-output", "severity": "info", "message": "output began before all input/resource streams closed", "phase": "output", "related_ids": [], "spans": [], "units": []}]
if MODE == "parser-diagnostic":
    complete["diagnostics"] = [{"code": "parser-observation", "severity": "warning",
        "message": "actual successful parser observation", "phase": "input",
        "related_ids": [inv["inputs"][0]["id"]], "spans": [], "units": []}]
if MODE in ("unicode-span", "unicode-split", "unicode-crlf", "unicode-digest"):
    source = inv["inputs"][0]
    span = {"artifact_id": source["id"], "sha256": "0" * 64 if MODE == "unicode-digest" else source["sha256"],
        "start": 1 if MODE == "unicode-split" else 3 if MODE == "unicode-crlf" else 0, "end": source["bytes"]}
    unit = {"id": "source-occurrence", "universe": "source_bytes", "universe_version": "1.0.0", "span": span, "occurrence": 0, "path": ["paragraph", "é𝄞"]}
    complete["diagnostics"] = [{"code": "source-span", "severity": "info", "message": "Unicode/CRLF exact source", "phase": "input", "related_ids": [source["id"]], "spans": [span], "units": [unit]}]
phase("complete")
control(11, complete)
if MODE == "nonzero":
    sys.exit(7)
if MODE == "trailing":
    phase("trailing")
    control(4, {"request_id": rid})
if MODE == "no-eof":
    time.sleep(60)
