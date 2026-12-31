<!-- SPDX-License-Identifier: Apache-2.0 -->
# Explore diagram layouts

Choose among 24 native layouts by the question the diagram needs to answer. A flowchart shows which branch a review takes. A state machine shows which event ends a wait.

## Choose a layout

Follow a link to the layout or its example. In an interactive example, select a node or connection to inspect it, then open **Source JSON**. Each `layout.kind` determines which fields the view accepts; `assurance_case` adds an interactive **Outline** and **Diagram** switcher, **Case key** status and type filtering, dialectical challenge edges, SHA-256 evidence bindings, and multi-case **Map** navigation via `regen gsn`.

| Question | `layout.kind` | Example or method |
| --- | --- | --- |
| Which evidence supports a claim, and which objections remain open? | `assurance_case` | [Bilingual guide](#assurance-case) |
| Which components connect across a boundary? | `architecture` | [Temperature control](#architecture) |
| Which branch follows a decision? | `flowchart` | [Diagram review](#flowchart) |
| Which events change a state or end a wait? | `state_machine` | [Heartbeat timeout](#state-machine) |
| Which parts make up a whole? | `tree` | [ReGen components](#tree) |
| Which services span several phases? | `high_level` | [Publishing stack](#high-level-platform) |
| Who hands which data to whom? | `data_flow` | [Publishing handoffs](#data-flow) |
| What depends on a shared component? | `dependency_graph` | [Package cycle](#dependencies) |
| Which tasks are active or blocked? | `kanban` | [Release readiness](#kanban) |
| Which versions run on each host? | `deployment` | [Documentation service](#deployment) |
| Which classes own operations or reference other classes? | `uml_class` | [Publication objects](#uml-classes) |
| Which columns form a foreign key? | `database_schema` | [Publication storage](#database-schema) |
| Which components or connections changed? | `architecture_delta` | [Adding a work queue](#architecture-delta) |
| What does each cycle contribute to the next? | `loop` | [Shared playbook](#loop) |
| How do physical parts fit together? | `exploded_axonometric` | [Sensor enclosure](#exploded-assembly) |
| Who sends each message and when? | `sequence` | [Request and response](#sequence) |
| Which operation follows or blocks another? | `steps` | [Ordered steps](#steps) |
| Which layer owns each responsibility? | `layer_stack` | [Protocol layers](#layer-stack) |
| Which bits encode each field? | `packet_structure` | [Packet fields](#packet-structure) |
| Which requirements lack a design or test link? | `requirement_traceability` | [Trace rows](#requirement-traceability) |
| Which tasks can slip without delaying completion? | `schedule_network` | [Total float](#schedule-network) |
| How much of each input reaches each outcome? | `sankey` | [Transformation outcomes](#sankey) |
| Which intervals meet a clock or sample limit? | `timing_diagram` | [Timing tracks](#timing-diagram) |
| Which combinations of events lead to a failure? | `fault_tree` | [Gate logic](#fault-tree) |

From a ReGen checkout with `target/` present, render the temperature control example to a dedicated directory:

```sh
regen diagram --input examples/diagrams/graph/architecture.json --output target/architecture
```

Open `target/architecture/index.html` and [follow the monitor into its detail view](diagrams.md#add-a-detail-view). See [Styling diagrams](diagram-styling.md) for color choices and the [support matrix](diagrams.md#support-matrix) for exchange and export options.

## Assurance case

Unlike single-canvas diagrams, an `assurance_case` book acts as an interactive Goal Structuring Notation (GSN) review instrument:

- Switch between **Outline** (collapsible claim-and-evidence hierarchy) and **Diagram** (GSN geometry with docked statement and SHA-256 citation inspector); when `regen gsn` renders a `critx.assurance-set/1` bundle across multiple case files, a third **Map** mode traces away-goal links across the entire argument.
- Open **Case key** in the top bar to filter and highlight goals, strategies, contexts, solutions, undeveloped claims, or open and defeated challenges across every presentation.
- Record dialectical objections (`relation: "challenges"`) against either a claim node or a specific inference edge, and bind each solution to the relative path, kind, and 64-hex SHA-256 digest of the exact inspected bytes.

[Source JSON: assurance case](../examples/diagrams/graph/assurance-case.json). Compare the two route claims with the [site configuration](../examples/site/site.json), [build and challenge a case](assurance-cases.md#argue-a-case), [link separately maintained cases with `regen gsn`](assurance-cases.md#follow-a-claim-into-another-case), or inspect [ReGen’s own release assurance case](qualification.md#read-the-assurance-case).

```regen-include
assurance-case
```

## Architecture

[Source JSON: architecture](../examples/diagrams/graph/architecture.json)

```regen-include
architecture
```

## Flowchart

[Source JSON: flowchart](../examples/diagrams/graph/flowchart.json)

```regen-include
flowchart
```

## State machine

[Source JSON: state machine](../examples/diagrams/graph/state-machine.json)

```regen-include
state-machine
```

## Tree

[Source JSON: tree](../examples/diagrams/graph/tree.json)

```regen-include
tree
```

## High-level platform

[Source JSON: high-level platform](../examples/diagrams/graph/high-level.json)

```regen-include
high-level
```

## Data flow

[Source JSON: data flow](../examples/diagrams/graph/data-flow.json)

```regen-include
data-flow
```

## Dependencies

[Source JSON: dependencies](../examples/diagrams/graph/dependency-graph.json)

```regen-include
dependency-graph
```

## Kanban

[Source JSON: Kanban](../examples/diagrams/structured/kanban.json)

```regen-include
kanban
```

## Deployment

[Source JSON: deployment](../examples/diagrams/structured/deployment.json)

```regen-include
deployment
```

## UML classes

[Source JSON: UML classes](../examples/diagrams/structured/uml-class.json)

```regen-include
uml-class
```

## Database schema

[Source JSON: database schema](../examples/diagrams/structured/database-schema.json)

```regen-include
database-schema
```

## Architecture delta

[Source JSON: architecture delta](../examples/diagrams/spatial/architecture-delta.json)

```regen-include
architecture-delta
```

## Loop

[Source JSON: loop](../examples/diagrams/spatial/loop.json)

```regen-include
loop
```

## Exploded assembly

[Source JSON: exploded assembly](../examples/diagrams/spatial/exploded-axonometric.json)

```regen-include
exploded-axonometric
```

## Sequence

Read messages from top to bottom. Node order places the lifelines. A `participant` can set `actor` to true. Each edge carries a `message_kind` of `sync`, `return` or `async`. The `activate` and `deactivate` flags refer to the receiver and sender respectively. A fragment groups one or two guarded regions by inclusive, one-based message numbers.

See [message order and activation](diagrams.md#keep-message-order-and-activation) for the corresponding PlantUML arrows.

[Source JSON for reading a cached calibration](../examples/diagrams/graph/sequence.json)

```regen-include
sequence
```

## Steps

Use `steps` for three to seven operations. Number the `stage_step` nodes `"01"`, `"02"`, `"03"` and so on in declaration order. Each number sits to the left of its operation. The default `down` direction aligns the numbers in one column. Use `right` for a short horizontal sequence. If you supply edges, link consecutive nodes with `flow`. A downward sequence can also link the last node back to the first.

[Source JSON for a calibration procedure](../examples/diagrams/structured/steps.json)

```regen-include
steps
```

## Layer stack

Use one `layer_band` per level. Its `index` identifies the level and its optional `note` describes the responsibility. Set `axis_label` to the property that changes across bands and `axis_direction` to `down` or `up`. For a network stack the axis might read “Closer to the wire.” The bands express order without connectors.

[Source JSON for the pressure monitoring layers](../examples/diagrams/structured/layer-stack.json)

```regen-include
layer-stack
```

## Packet structure

Set `bits_per_row` to the row width and `source` to the specification reference. Give each `bit_field` an absolute `bit_offset` and a positive `bit_width`. A four-bit version at offset zero occupies bits 0 through 3. The next field starts at offset 4. Include reserved fields explicitly so a reader can account for the full header.

[Source JSON for a pressure telemetry header](../examples/diagrams/structured/packet-structure.json)

```regen-include
packet-structure
```

## Requirement traceability

Read each `trace_row` across the source, requirement, design and verification columns. The node ID and label carry the requirement ID and statement. Use `source_id` and `source_label` for its origin. Supply `satisfied_by_id` and `verified_by_id` only for declared links, with their corresponding labels. An absent ID makes the gap visible. [Generate trace pages](diagrams.md#inspect-requirements-and-verification-links) from requirements or an ADD bundle.

[Source JSON for pressure monitor coverage](../examples/diagrams/structured/requirement-traceability.json)

```regen-include
requirement-traceability
```

## Schedule network

Set one `unit` for the whole view. Give each `schedule_task` a positive decimal `duration` as a string. A directed edge means the predecessor must finish before the successor starts. The forward pass sets earliest starts and finishes. The backward pass starts at project completion and sets latest finishes and starts. Total float equals latest start minus earliest start. Zero float marks a critical task. The [rollout generator](diagrams.md#find-critical-startup-services) uses waves as its unit.

[Source JSON for calibration bench turnaround](../examples/diagrams/spatial/schedule-network.json)

```regen-include
schedule-network
```

## Sankey

A Sankey uses ribbon width to compare quantities. Define ordered `stages`, optionally name a `unit`, and assign every `sankey_node` a `stage`. Each edge carries a positive `quantity` as text. Use `value_text` for throughput. Read all branches against the same source total.

[Import CSV flows](diagrams.md#exchange-quantitative-flows) or [generate a view from metrics](diagrams.md#compare-transformation-outcomes).

[Source JSON for telemetry records after filtering](../examples/diagrams/spatial/sankey.json)

```regen-include
sankey
```

## Timing diagram

Set the shared `duration` and `unit`. Each `timing_track` lists successive `segments` whose `until` values increase up to the duration. Use `low` and `high` for signals, `value` with a label for data, or `idle`, `executing` and `blocked` for execution states. A marker names a position with `at` and can set `deadline` to true. [Measurement declarations](diagrams.md#read-a-declared-measurement-budget) distinguish time budgets from sample counts.

[Source JSON for a sensor acquisition window](../examples/diagrams/spatial/timing-diagram.json)

```regen-include
timing-diagram
```

## Fault tree

Set `top_event` to the ID of the failure under analysis. Give each `fault_event` an `event_kind` such as `intermediate` or `basic`. Other event kinds are `undeveloped`, `conditioning` and `external`. Each intermediate event needs an `and`, `or` or `voting` gate. The gate `{"kind":"voting","at_least":2,"of":3}` requires two of three inputs. Keep the native view when the gate logic matters. A topology export preserves the connections alone.

[Source JSON for a pressure alarm failure](../examples/diagrams/graph/fault-tree.json)

```regen-include
fault-tree
```
