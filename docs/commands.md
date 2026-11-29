<!-- SPDX-License-Identifier: Apache-2.0 -->
# Run ReGen: commands, MCP tools and skills

Every operation of ReGen is one function with three ways in: a command for a shell or CI, a tool of `regen mcp` for an agent host, and a skill that tells an agent which to call and how to read the answer. All three return the same record. Select a way in; open the operation for the full table.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "ways-in",
  "title": "Commands, MCP tools and skills",
  "description": "Select a way in; open the operation for the full table.",
  "root": "ways",
  "views": [
    {
      "id": "ways",
      "title": "One operation, three ways in",
      "description": "A command and a tool call the same function and return the same record; a skill tells an agent which to call and how to read the answer.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"in","label":"Ways in"},{"id":"core","label":"The regen executable"},{"id":"out","label":"What comes back"}]},
      "size": "fit",
      "nodes": [
        {"id":"shell","label":"A command","technical":"regen convert …","group":"in","description":"From a shell, a script or CI. Prints one line, or the full record with --json; files go to --output.","data":{"kind":"component","role":"input"}},
        {"id":"mcp","label":"An MCP tool","technical":"regen mcp: 10 tools","group":"in","description":"From an agent host without a shell. regen mcp serves capabilities, convert, rules, model, measure, measure_set, trace, requirement_set, map and source_index on standard input and output, and writes nothing.","data":{"kind":"component","role":"input"}},
        {"id":"skill","label":"A skill","technical":"skills/regen-*","group":"in","child":"skills","description":"A folder an agent loads for a task: which operation, in what order, how to read the record, what to report. Five ship with ReGen.","data":{"kind":"component","role":"external"}},
        {"id":"ops","label":"One operation","technical":"regen capabilities","group":"core","focal":true,"child":"operations","description":"Every function of regen is one operation in one table. regen capabilities lists them for this build with their command and tool, the formats, the conversions and the limits."},
        {"id":"record","label":"The same record","technical":"--json = structuredContent","group":"out","description":"For the same bytes and parameters the record a command prints is the record the tool returns, byte for byte. A refusal is the same failure document on both sides.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"shell-ops","from":"shell","to":"ops","label":"CALLS"},
        {"id":"mcp-ops","from":"mcp","to":"ops","label":"CALLS"},
        {"id":"skill-shell","from":"skill","to":"shell","label":"NAMES"},
        {"id":"skill-mcp","from":"skill","to":"mcp","label":"NAMES"},
        {"id":"ops-record","from":"ops","to":"record","label":"RETURNS"}
      ]
    },
    {
      "id": "operations",
      "title": "The operations",
      "description": "Select an operation for its command and its tool. Writing operations run only as commands.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"tool","label":"Command and tool","description":"Return a record; nothing is installed by the tool."},{"id":"write","label":"Command only","description":"Install files for a person under --output."}]},
      "size": "fit",
      "nodes": [
        {"id":"caps","label":"What this build offers","technical":"regen capabilities","group":"tool","description":"Tool regen_capabilities. The version, the executable's digest, the compiled features, formats, conversions, limits and every operation."},
        {"id":"convert","label":"Convert or normalize","technical":"regen convert | normalize","group":"tool","focal":true,"description":"Tool regen_convert. The result with its three format records; to equal to from normalizes."},
        {"id":"rules","label":"Rule tables and models","technical":"regen rules | model","group":"tool","description":"Tools regen_rules and regen_model. What each kind of value becomes in a conversion, and the kinds a format holds; also checks a table or model you supply."},
        {"id":"measure","label":"Measure","technical":"regen measure [--cases]","group":"tool","description":"Tools regen_measure and regen_measure_set. Counts what one conversion, or a set of up to 256 cases, carried, kept and restored."},
        {"id":"trace","label":"Locate and trace elements","technical":"regen source-index | trace","group":"tool","description":"Tool regen_source_index locates nodes in source bytes. Tool regen_trace follows elements through one conversion or a chain of up to 15."},
        {"id":"imports","label":"Specifications and tool reports","technical":"regen requirement-set | map","group":"tool","description":"Tools regen_requirement_set and regen_map."},
        {"id":"roundtrip","label":"Round trip","technical":"regen roundtrip","group":"write","description":"There and back under the relation you choose; installs both files and the verdict."},
        {"id":"pages","label":"Sites, reports, guides","technical":"regen run | render | documentation","group":"write","description":"Builds pages from data and templates or from Markdown, with regen preview and docs-dev to watch them."},
        {"id":"diagram","label":"Diagrams","technical":"regen diagram","group":"write","description":"Draws a regen.diagram/1 book into one page."}
      ],
      "edges": [
      ]
    },
    {
      "id": "skills",
      "title": "Five skills",
      "description": "An arrow points to the skill a task is handed to.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"s","label":"skills/"}]},
      "size": "fit",
      "nodes": [
        {"id":"conv","label":"regen-convert","technical":"convert, measure, trace","group":"s","focal":true,"description":"Converting, normalizing, measuring and tracing documents; what a conversion loses; a requirement across formats."},
        {"id":"docs","label":"regen-documentation","technical":"sites, reports, guides","group":"s","description":"Building sites, reports, diagrams and Markdown guides, and reading why a build stopped."},
        {"id":"adapter","label":"regen-adapter-engineering","technical":"providers, adapters","group":"s","description":"Implementing or reviewing a provider or adapter and measuring it on a frozen set."},
        {"id":"verify","label":"regen-transformation-verification","technical":"round trip, coverage","group":"s","description":"Verifying a transformation, coverage, loss or round trip against independent expectations."},
        {"id":"logo","label":"regen-logo-studio","technical":"the logo Studio","group":"s","description":"Operating and extending the local logo Studio."}
      ],
      "edges": [
        {"id":"conv-adapter","from":"conv","to":"adapter","label":"NEW FORMAT"},
        {"id":"conv-verify","from":"conv","to":"verify","label":"TO EVIDENCE"},
        {"id":"docs-conv","from":"docs","to":"conv","label":"PAGE DATA"},
        {"id":"adapter-verify","from":"adapter","to":"verify"},
        {"id":"logo-docs","from":"logo","to":"docs"}
      ]
    }
  ]
}
```

## Ask the build what it offers

```sh
regen capabilities
```

The record lists this build's operations with their command and tool, its formats and conversions, and its limits. An operation whose feature is missing is listed with the feature it needs.

## Give an agent the tools

Register the `regen` you built with your agent host; the server writes nothing and needs no configuration:

```json
{
  "mcpServers": {
    "regen": {
      "command": "/absolute/path/to/regen",
      "args": ["mcp", "--root", "/absolute/path/to/project"]
    }
  }
}
```

The skills are folders under [`skills/`](../skills/regen-convert/SKILL.md); copy the ones you want into your agent's skill directory.

## Hand evidence to a reviewer

[Hand a conversion to a reviewer](verify.md#hand-a-conversion-to-a-reviewer) shows how to share the input, output and measurement record from the same run.

## Next

[Command reference](reference.md): every everyday command with its options and exit codes.

The tool arguments, limits and refusals, and the operation table as `regen capabilities` prints it: [Commands, MCP tools and skills](agents/interfaces.md) and [MCP server and adapter loop](agents/mcp.md) in the agent track.
