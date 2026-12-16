<!-- SPDX-License-Identifier: Apache-2.0 -->
# Explore diagram layouts

Choose a diagram by the question you need to answer. For example, a flowchart shows which branch a review takes; a state machine shows which event ends a wait.

## Choose a layout

Follow an example link, select a node or connection to inspect it, then open **Source JSON** to adapt the example. Start with the source for your chosen layout. Each `layout.kind` has its own fields.

| Question | `layout.kind` | Example |
| --- | --- | --- |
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
| Which evidence supports a claim? | `assurance_case` | [Bilingual guide](#assurance-case) |

From a ReGen checkout with `target/` present, render the temperature control example to a dedicated directory:

```sh
regen diagram --input examples/diagrams/graph/architecture.json --output target/architecture
```

Open `target/architecture/index.html` and [follow the monitor into its detail view](diagrams.md#add-a-detail-view). See [Styling diagrams](diagram-styling.md) for color choices and the [support matrix](diagrams.md#support-matrix) for exchange and export options.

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

## Assurance case

Follow the support arrows in **Diagram** view. Switch to **Outline** to read the claims and evidence as a hierarchy.

[Source JSON: assurance case](../examples/diagrams/graph/assurance-case.json). Compare the two route claims with the [site configuration](../examples/site/site.json), then [challenge the argument](assurance-cases.md#argue-a-case).

```regen-include
assurance-case
```
