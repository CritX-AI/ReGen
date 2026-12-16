# Draw a GSN argument or trace linked cases

Use `regen diagram` for an authored view. Use `regen gsn` to construct views, a map and a trace from original cases. Neither command opens the evidence cited by a solution or decides whether a claim holds.

## Draw one argument

1. Start from `examples/diagrams/graph/assurance-case.json` in the matching checkout. Set `layout.kind` to `assurance_case`. Put a short `label` on each node and its full `statement` in `data` beside `kind`. Use `goal`, `strategy`, `solution`, `context`, `assumption`, `justification`, `away_goal` or `module`. Give an away goal a `module` and optionally the target `goal` ID.
2. Direct `supported_by` from the goal to a goal, strategy, solution, away goal or module. A strategy points to goals or away goals. Keep support acyclic. Attach context, assumptions and justifications with `in_context_of` from a goal or strategy. No edge labels or `optional`; use `description` for prose.
3. Direct `challenges` from a goal, away goal or solution to the disputed node or edge ID. Keep IDs distinct. For several supporting goals, challenge the strategy rather than one support link. Leave an open goal or strategy `undeveloped: true` without outgoing support. Only use `defeated` when the argument records that judgment. Use `status` to distinguish `planned`, `in_progress`, `supported`, `challenged`, `unknown` and `not_run`.
4. On a solution, cite the original `evidence` with relative `path`, `sha256` (64 lowercase hex digits without a prefix), `kind` and optional `class`. Keep the original accessible separately. Run `regen diagram --input assurance-case.json --output case` and inspect **Outline**, **Diagram** and **Case key**. In the example, two goals share a solution; the goal about matching instructions remains open.

Each view admits twelve elements, sixteen relations, six support levels and six elements per level including context. A diagram containing only these views admits 128 views and child depth 32. Split with a module or away goal whose `child` names another case view. No topology export.

## Trace a claim into another case

1. Use exact copies of `set.json`, `system.json` and `sensor.json` from `examples/diagrams/gsn/`. The `critx.assurance-set/1` descriptor selects a `root` and 1–32 `cases`. Each `id` must match the original's `case.id`. Bind every portable `key` to the exact `byte_len` and unprefixed lowercase `sha256` including whitespace. A key is a logical identifier, never permission to read that path.
2. Supply one `--source KEY=FILE` per selected `critx.assurance-case/2` original. Keep `case`, `nodes`, `links` and `authority_boundary` intact. The case declares its root goal, revision and modules. An away goal names `away.module` and `away.goal`; each module must be declared and selected. All cases must be reachable from the root without cycles. Solution citations here use `sha256:`-prefixed digests. Allow 1 MiB per JSON input, 16 MiB of originals and 4,096 nodes and links each across the set.

```sh
regen gsn --input set.json --source system/case.json=system.json \
  --source sensor/case.json=sensor.json --output argument --json
```

3. Open `argument/index.html`. Follow `system` goal `G1` through `AG1` into `sensor` goal `G1`. Use **Map** for the whole argument, **Diagram** for focused views and **Outline** for full statements. `diagram-data.json` and `regen-diagram.json` describe the focused views. Rendering that JSON alone cannot recreate the map or cross-case navigation.
4. Match `trace.json` (`regen.gsn-trace/1`) by case and local ID, not by short label. Follow `cases[].mapping` pointers to original nodes and links, then each node's `outputs` or link's `output` to the view. Review `totals`, gaps and `losses`, including shortened text. Repeated drawings are not additional claims. Report `evidence: not_checked` and `completeness: not_assessed` even when the command succeeds.

On `dependency_incomplete` (4), supply the missing binding. On `gsn_binding` (2), recover the named original rather than changing the digest to fit a different file. On `gsn_structure` (2), correct the case or reference and regenerate the intended set. For the full [case and trace contracts](https://regen.critx.ai/guide/agent-diagrams/#linked-case-input), distinguish a local claim point from a linked confidence goal.
