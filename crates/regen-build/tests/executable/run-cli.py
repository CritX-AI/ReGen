# SPDX-License-Identifier: Apache-2.0
"""Execute only a caller-prepared disposable CLI conformance case; no shell."""
import hashlib
import json
import pathlib
import subprocess
import sys

if len(sys.argv) != 2:
    raise SystemExit("usage: explicit-python run-cli.py FIXTURE-DIR")
root = pathlib.Path(sys.argv[1]).resolve(strict=True)
argv = json.loads((root / "cli-arguments.json").read_bytes())
assert pathlib.Path(argv[0]).is_absolute()
assert pathlib.Path(argv[argv.index("--root") + 1]) == root
assert hashlib.sha256(pathlib.Path(argv[0]).read_bytes()).digest() == hashlib.sha256((root / "host-package.bin").read_bytes()).digest()
result = subprocess.run(argv, check=True, capture_output=True)
report = json.loads(result.stdout)
(root / "cli-result.json").write_bytes(result.stdout)
assert (root / "cli-output" / "result.json").read_bytes() == (root / "cli-input.bytes").read_bytes() == b'{"enabled":false,"items":[],"value":null}'
assert report["executable_process"]["exit_code"] == 0
assert report["executable_process"]["stdout_eof"] is True
transport = report["executable_transport"]
registration = pathlib.Path(argv[argv.index("--registration") + 1])
descriptor = pathlib.Path(argv[argv.index("--adapter-descriptor") + 1])
transport_registration = registration if registration.is_absolute() else root / registration
transport_descriptor = descriptor if descriptor.is_absolute() else root / descriptor
assert transport["format"] == "regen.transport-observation/1"
assert transport["registered_manifest_sha256"] == hashlib.sha256(transport_registration.read_bytes()).hexdigest()
assert transport["descriptor_sha256"] == hashlib.sha256(transport_descriptor.read_bytes()).hexdigest()
assert transport["invocation_sha256"] == report["executable_process"]["invocation_sha256"]
assert transport["request_id"] == argv[argv.index("--request") + 1]
assert transport["rejection"] is None
assert report["installation"]["synchronized"] is True
(root / "cli-inventory.json").write_text(json.dumps(report["inventory"], separators=(",", ":")), encoding="utf-8")
verified = subprocess.run([argv[0], "verify-inventory", "--root", str(root), "--inventory", "cli-inventory.json", "--source", "result=cli-output/result.json", "--json"], check=True, capture_output=True)
(root / "cli-verification.json").write_bytes(verified.stdout)
print(json.dumps({"cli_result":"cli-result.json","inventory_verification":"cli-verification.json","actual_output_sha256":hashlib.sha256((root / "cli-output" / "result.json").read_bytes()).hexdigest(),"native_process":report["executable_process"],"native_transport":transport,"qualification":"requires_parent_assessment"}, separators=(",", ":")))
