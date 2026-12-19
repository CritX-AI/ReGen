# SPDX-License-Identifier: Apache-2.0
"""Prepare one explicit disposable JSON CLI conformance case; not an adapter SDK.

Run only after prepare.py, supplying an absolute already-built ReGen binary.
This explicitly renews only cli-json fixture registration; no provider is run.
"""
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys

if len(sys.argv) != 3 or not pathlib.Path(sys.argv[2]).is_absolute():
    raise SystemExit("usage: explicit-python prepare-cli.py FIXTURE-DIR ABSOLUTE-REGEN-BINARY")
root = pathlib.Path(sys.argv[1]).resolve(strict=True)
binary = pathlib.Path(sys.argv[2]).resolve(strict=True)

def encode(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode("utf-8")

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def invoke(*args):
    result = subprocess.run([str(binary), *args, "--root", str(root), "--json"], check=True, capture_output=True)
    return json.loads(result.stdout)

shutil.copyfile(binary, root / "host-package.bin")
metadata = invoke("compiled-descriptor", "--package", "host-package.bin")
(root / "host-descriptor.json").write_bytes(metadata["descriptor_utf8"].encode("utf-8"))
(root / "host-runtime.json").write_bytes(encode({"isolation":"trusted_in_process","qualification":"not_run","custody":"explicit_local_fixture_not_independently_qualified"}))
host = invoke("identity", "--package", "host-package.bin", "--descriptor", "host-descriptor.json", "--runtime-closure", "host-runtime.json")
builtin = json.loads(metadata["descriptor_utf8"])
parser = next(op for op in builtin["operations"] if op["operation"] == "parse")
media = next(m for m in parser["inputs"] if m["media_type"] == "application/json")
profile = media["profile"]
common_raw = metadata["common_schema_utf8"].encode("utf-8")
common = {"id":"urn:regen:contract:common:1","version":"1.0.0","sha256":digest(common_raw)}
descriptor_path = root / "cli-json.descriptor.json"
descriptor = json.loads(descriptor_path.read_bytes())
descriptor["operations"][0]["inputs"] = [media]
descriptor["operations"][0]["outputs"] = [media]
descriptor_raw = encode(descriptor)
descriptor_path.write_bytes(descriptor_raw)
registration_path = root / "cli-json.registration.json"
registration = json.loads(registration_path.read_bytes())
registration["descriptor_sha256"] = digest(descriptor_raw)
for member in registration["members"]:
    if pathlib.Path(member["path"]) == descriptor_path:
        member["bytes"] = len(descriptor_raw)
        member["sha256"] = digest(descriptor_raw)
registration_path.write_bytes(encode(registration))
external = invoke("executable-identity", "--registration", "cli-json.registration.json", "--adapter-descriptor", "cli-json.descriptor.json")
assert external["address_space_bytes"] == registration["address_space_bytes"]
assert external["native_memory_control"] == "linux-rlimit-as-and-private-data/1"
assert external["execution"] == "not_run" and external["native_controls"] == "not_launched"

def implementation(identity):
    return {k:identity[k] for k in ("adapter_id","version","package_sha256","descriptor_sha256","runtime_closure")}

sources = []
resources = []
def artifact(ident, role, raw, binding, media_type="application/json", resource=True, kind="data"):
    filename = ident + ".bytes"
    (root / filename).write_bytes(raw)
    value = {"id":ident,"role":role,"media_type":media_type,"profile":binding,"bytes":len(raw),"sha256":digest(raw),"display_name":None}
    sources.append((ident, filename))
    if resource:
        resources.append({"logical_id":ident,"artifact":value,"kind":kind,"base":None})
    return value

input_artifact = artifact("cli-input", "input", b'{"enabled":false,"items":[],"value":null}', profile, resource=False)
config_binding = descriptor["operations"][0]["config_schema"]
config = artifact("cli-config", "configuration", b"{}", config_binding)
parser_config = artifact("cli-parser-config", "parser-configuration", encode({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}), common)
artifact("cli-config-schema", "schema", (root / "config.schema.json").read_bytes(), config_binding, kind="schema")
artifact("cli-common-schema", "schema", common_raw, common, kind="schema")
artifact("cli-profiles", "profile-catalog", metadata["profiles_catalog_utf8"].encode("utf-8"), common, kind="schema")
extractor = {"implementation":implementation(host),"operation":"parse","profile":profile,"config":{"artifact":parser_config,"schema":common}}
policy = {"dimensions":["format_validity"],"equivalence":{"id":profile,"object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":[]},"inverse_mode":"primary_output_only","inverse":None,"comparator":None,"extractor":extractor,"expected_relation":None,"isolation":"trusted_in_process","payload_disclosure_required":False}
artifact("cli-policy", "evaluation-policy", encode(policy), common)
artifact("cli-validator", "format-validator", encode(extractor), common)
artifact("cli-declaration", "output-declaration", encode({"id":"result","role":"primary","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":1024}), common)
resource_set = {"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources}
body = json.dumps(resource_set, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8") + b"\n"
resource_set["closure_sha256"] = digest(b"regen.resources/1\n" + body)
operation = {"implementation":implementation(external),"operation":"transform","profile":profile,"config":{"artifact":config,"schema":config_binding}}
node = {"id":"cli-executable","kind":"adapter","operation":operation,"inputs":[{"artifact_id":"cli-input","role":"input"}],"resources":resource_set,"outputs":[{"role":"primary","kind":"primary_required","minimum":1,"maximum":1,"media_profiles":[media]}],"depends_on":[]}
plan = {"format":"regen.build-plan/1","inputs":[input_artifact],"nodes":[node],"destinations":[{"artifact_id":"result","relative_path":"result.json"}],"limits":descriptor["operations"][0]["limits"]}
(root / "cli-plan.json").write_bytes(encode(plan))
arguments = [str(binary),"executable-build","--root",str(root),"--plan","cli-plan.json","--request","cli-conformance","--package","host-package.bin","--descriptor","host-descriptor.json","--runtime-closure","host-runtime.json","--registration","cli-json.registration.json","--adapter-descriptor","cli-json.descriptor.json","--adapter","fixture-identity","--output","cli-output","--json"]
for ident, filename in sources:
    arguments.extend(["--source", ident + "=" + filename])
(root / "cli-arguments.json").write_bytes(encode(arguments))
# Print a JSON argv vector, not shell text. A parent may execute this exact vector.
print(json.dumps({"prepared":"not_executed","argv":arguments,"expected_output_sha256":input_artifact["sha256"],"qualification":"not_run"}, separators=(",", ":")))
