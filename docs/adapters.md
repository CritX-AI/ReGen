<!-- SPDX-License-Identifier: Apache-2.0 -->
# Adapters: add a format

A format ReGen does not read joins through an adapter: your converter, measured with the same counts as a built-in conversion and then registered by name. Describe the format first, measure until the counts say what you intend, then register it in process or as a local program. Select a step for its command.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "adapter-loop",
  "title": "Add a format",
  "description": "Select a step for what it does and the command that runs it.",
  "root": "loop",
  "views": [
    {
      "id": "loop",
      "title": "Describe, measure, register",
      "description": "Repeat the measuring step until the counts say what you intend; then register the converter one of two ways.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"describe","label":"Describe"},{"id":"measure","label":"Measure"},{"id":"register","label":"Register"}]},
      "size": "fit",
      "nodes": [
        {"id":"model","label":"Format model","technical":"regen model --check","group":"describe","description":"The kinds of thing your format holds, as regen.format-model/1. Checked against an element list of a real file before any code exists.","data":{"kind":"component","role":"input"}},
        {"id":"rules","label":"Rule table","technical":"regen rules --check","group":"describe","description":"What each kind becomes in the target: carried, refused with a code, or excluded, as regen.adapter-rules/1. Conflicting rules and kinds without a rule are reported first.","data":{"kind":"component","role":"input"}},
        {"id":"candidate","label":"Measure one output","technical":"regen measure --candidate","group":"measure","focal":true,"description":"Your converter runs outside ReGen; its output is measured with the counts of a built-in conversion. A number taken from your own element list is marked declared, one ReGen read itself host.","data":{"kind":"component","role":"backend"}},
        {"id":"cases","label":"Measure a frozen set","technical":"regen measure --cases","group":"measure","description":"Up to 256 cases with expectations, measured together; a refused or missing case stays in the total.","data":{"kind":"component","role":"backend"}},
        {"id":"mcp","label":"The same loop for agents","technical":"regen_measure, regen_measure_set","group":"measure","description":"regen mcp returns the same records to an agent host, so an agent can run the loop on supplied bytes.","data":{"kind":"component","role":"optional"}},
        {"id":"compiled","label":"Compiled provider","technical":"OperationProvider","group":"register","description":"Rust code in your build that implements regen-core's OperationProvider and registers in the ProviderRegistry by name.","data":{"kind":"component","role":"boundary"}},
        {"id":"executable","label":"Executable adapter","technical":"regen.local-executable/2","group":"register","description":"A local program you register with its exact path, arguments and runtime files; ReGen runs it over framed pipes with the executable feature and searches for nothing.","data":{"kind":"component","role":"boundary"}}
      ],
      "edges": [
        {"id":"model-candidate","from":"model","to":"candidate","label":"KINDS"},
        {"id":"rules-candidate","from":"rules","to":"candidate","label":"RULES"},
        {"id":"candidate-cases","from":"candidate","to":"cases","label":"ONE CASE"},
        {"id":"cases-compiled","from":"cases","to":"compiled","label":"READY"},
        {"id":"cases-executable","from":"cases","to":"executable","label":"READY"}
      ]
    }
  ]
}
```

From `examples/transformations/`, with a converter written outside ReGen:

```sh
python3 candidate/ini_to_json.py inputs/ini/service.ini inputs/ini/ini-to-json.rules.json made/service
regen measure --from ini --to json --input inputs/ini/service.ini --candidate inputs/ini/service.json \
  --input-elements inputs/ini/service.elements.json --rules inputs/ini/ini-to-json.rules.json \
  --rule-trace inputs/ini/service.rule-trace.json --source-model inputs/ini/ini.model.json --output ruled
```

```text
Convert: 4 of 5 values, 6 of 7 names, 3 of 3 containers carried; 10 of 10 same value, 14 of 14 same class, 14 of 14 same place, 3 of 3 in order, 2 of 10 same spelling; 10 of 11 rules exercised; elements as listed by examples/transformations/candidate/ini_to_json.py, not read by this build. Installed ruled/regen-metrics.json.
```

The skill [regen-adapter-engineering](../skills/regen-adapter-engineering/SKILL.md) walks an agent through the same loop.

## Next

[Design decisions and trade-offs](decisions.md): see why ReGen refuses a conversion and what each design choice costs.

Registration, worker lifecycle, frames, platform cells and conformance commands: [Executable adapters](agents/adapters.md); the measured loop by starting point: [MCP server and adapter loop](agents/mcp.md), in the agent track.
