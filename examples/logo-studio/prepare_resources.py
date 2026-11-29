#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Bind explicitly supplied inert data. This is not a model, renderer or service.

Usage: prepare_resources.py ABSOLUTE_DESCRIPTOR ABSOLUTE_OUTPUT_DIRECTORY
Existing output files are never replaced. No source discovery or default palette.
"""
import hashlib
import json
import os
from pathlib import Path
import sys

TEMPLATE_POLICY = b'{"context":"plain_text","trusted_safe":false,"environment":{},"attributes":"deny"}'
SVG_POLICY = b'{"format":"regen.four-part-svg-static/1","namespace":"http://www.w3.org/2000/svg","active_content":"reject","references":"local-prefix-exact","xml_qualification":"independent-required"}'
CSS_POLICY = b'{"format":"regen.four-part-css/1","grammar":"one-identity-rule-four-physical-rules","active_content":"reject","coverage":"display-record-only"}'
SOURCE_POLICY = b'{"format":"regen.four-part-inert-source/1","execution":"never","distribution":"not-granted"}'

def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON field")
        result[key] = value
    return result

def parse(raw):
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("nonfinite JSON")))

def closed(value, fields):
    if not isinstance(value, dict) or set(value) != set(fields):
        raise ValueError("closed preparation object required")

def dump(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def binding(identifier, raw):
    return {"id": identifier, "version": "1.0.0", "sha256": digest(raw)}

def artifact(identifier, mime, profile, raw):
    return {"id": identifier, "role": "model-resource", "media_type": mime,
            "profile": profile, "bytes": len(raw), "sha256": digest(raw), "display_name": None}

def prepare(descriptor_path, output):
    if not descriptor_path.is_absolute() or not output.is_absolute():
        raise ValueError("absolute explicit input and output paths required")
    descriptor_raw = descriptor_path.read_bytes()
    descriptor = parse(descriptor_raw)
    closed(descriptor, ["format", "classification", "title", "specimen", "svg_namespace", "views", "material", "files"])
    if descriptor["format"] != "regen.four-part-preparation/1":
        raise ValueError("wrong preparation format")
    root = descriptor_path.parent
    def source(path, maximum=1048576):
        path = Path(path)
        raw = (path if path.is_absolute() else root / path).read_bytes()
        if len(raw) > maximum:
            raise ValueError("model-specific resource ceiling")
        return raw
    payloads = []
    def add(identifier, filename, raw, mime, kind="data", profile=None):
        if any(item[0]["logical_id"] == identifier or item[1] == filename for item in payloads):
            raise ValueError("duplicate prepared resource identity/path")
        ref = artifact(identifier, mime, profile or binding("regen.four-part-inert-source", SOURCE_POLICY), raw)
        entry = {"logical_id": identifier, "artifact": ref, "kind": kind, "base": None,
                 "path": str(output / filename)}
        payloads.append((entry, filename, raw))
        return ref
    repository = Path(__file__).resolve().parents[2]
    schema_root = repository / "crates/regen-state/contracts/four-part"
    specimen_schema = (schema_root / "specimen.schema.json").read_bytes()
    recipe_schema = (schema_root / "recipe.schema.json").read_bytes()
    specimen_profile = binding("urn:regen:four-part:specimen:1", specimen_schema)
    recipe_profile = binding("urn:regen:four-part:recipe:1", recipe_schema)
    add("four-part-specimen-schema", "specimen.schema.json", specimen_schema, "application/json", "schema", specimen_profile)
    add("four-part-recipe-schema", "recipe.schema.json", recipe_schema, "application/json", "schema", recipe_profile)
    files = descriptor["files"]
    closed(files, ["svg_template", "css_template", "source_map", "sources"])
    originals = []
    for index, item in enumerate(files["sources"]):
        closed(item, ["id", "path", "media_type"])
        originals.append(add(item["id"], f"source-{index:02d}.source", source(item["path"], 8388608), item["media_type"]))
    svg = source(files["svg_template"])
    css = source(files["css_template"])
    svg_ref = add("four-part-svg-template", Path(files["svg_template"]).name, svg, "text/plain", "template")
    css_ref = add("four-part-css-template", Path(files["css_template"]).name, css, "text/plain", "template")
    map_input = parse(source(files["source_map"]))
    closed(map_input, ["format", "sources", "spans"])
    if map_input["format"] != "regen.four-part-source-map-input/1":
        raise ValueError("wrong source-map input format")
    by_id = {ref["id"]: ref for ref in originals}
    origin_map = {"format": "regen.four-part-source-map/1", "sources": [by_id[key] for key in map_input["sources"]], "spans": map_input["spans"]}
    map_ref = add("four-part-source-map", "source-map.json", dump(origin_map), "application/json")
    policies = {}
    for name, raw in [("template", TEMPLATE_POLICY), ("svg", SVG_POLICY), ("css", CSS_POLICY)]:
        policies[name] = add("four-part-" + name + "-policy", name + "-policy.json", raw, "application/json")
    specimen = {"format": "regen.four-part-specimen/1", **descriptor["specimen"],
                "source_bindings": originals, "source_map": "four-part-source-map"}
    specimen_raw = dump(specimen)
    specimen_ref = add(specimen["id"], "specimen.json", specimen_raw, "application/json", profile=specimen_profile)
    def resource(ref):
        return {"logical_id": ref["id"], "binding": binding(ref["id"], next(raw for entry, _, raw in payloads if entry["artifact"] is ref))}
    recipe = {"format": "regen.four-part-projection-recipe/1", "specimen": binding(specimen["id"], specimen_raw),
              "svg_template": resource(svg_ref), "css_template": resource(css_ref),
              "template_policy": resource(policies["template"]), "svg_namespace": descriptor["svg_namespace"],
              "views": descriptor["views"], "material": descriptor["material"], "source_map": resource(map_ref),
              "svg_policy": resource(policies["svg"]), "css_policy": resource(policies["css"])}
    recipe_raw = dump(recipe)
    recipe_id = specimen["id"] + "-recipe"
    add(recipe_id, "projection-recipe.json", recipe_raw, "application/json", profile=recipe_profile)
    preset = next(p for p in specimen["palettes"] if p["id"] == specimen["default_palette"])
    initial = {"format": "regen.four-part-state/1", "revision": 0,
               "specimen": binding(specimen["id"], specimen_raw), "recipe": binding(recipe_id, recipe_raw),
               "title": descriptor["title"], "mapping": specimen["default_mapping"],
               "palette": {"kind": "literal", "colors": preset["colors"]}}
    if len(payloads) + 11 > 32 or sum(len(raw) for _, _, raw in payloads) > 8388608:
        raise ValueError("complete model resource population ceiling")
    inventory = {"format": "regen.four-part-resource-inventory/1", "resources": [entry for entry, _, _ in payloads]}
    outputs = [(name, raw) for _, name, raw in payloads] + [("initial-state.json", dump(initial)), ("resource-inventory.json", dump(inventory))]
    if len({name for name, _ in outputs}) != len(outputs):
        raise ValueError("duplicate prepared output filename")
    output.mkdir(mode=0o700, parents=False, exist_ok=True)
    if any((output / name).exists() or (output / name).is_symlink() for name, _ in outputs):
        raise ValueError("prepared output already exists; never overwrite evidence")
    for name, raw in outputs:
        descriptor_fd = os.open(output / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(descriptor_fd, "wb") as stream:
            stream.write(raw)
    return {"format": "regen.four-part-preparation-result/1", "classification": descriptor["classification"],
            "descriptor_sha256": digest(descriptor_raw), "initial_state": str(output / "initial-state.json"),
            "resource_inventory": str(output / "resource-inventory.json"),
            "resources": [{"id": entry["artifact"]["id"], "sha256": entry["artifact"]["sha256"], "bytes": len(raw)} for entry, _, raw in payloads],
            "qualification": "not-executed"}

if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    print(json.dumps(prepare(Path(sys.argv[1]), Path(sys.argv[2])), ensure_ascii=False, indent=2))
