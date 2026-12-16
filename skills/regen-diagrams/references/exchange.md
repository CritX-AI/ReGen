# Exchange one portable view

Use `--from mermaid` or `--from plantuml`. Both readers and writers cover the four subsets below. ReGen parses the supplied text locally; it does not run either upstream renderer. A related notation such as a Mermaid mind map, sequence diagram or ER diagram is not a supported import.

## Directed graphs and decisions

1. In Mermaid start with `flowchart LR` or `graph LR`; `TD` and `TB` also work. Declare rectangles separately or inline: `A[Read] -->|valid| B[Write]`. A bare ID labels itself. An explicit shape may label a previous implicit reference. Separate a bare `x` or `o` from its arrow.
2. In PlantUML put `@startuml` and `@enduml` on separate lines around one diagram. Optionally put `left to right direction` or `top to bottom direction` before the declarations. Declare each endpoint first, for example `rectangle "Read" as A` and `rectangle "Write" as B`, then `A --> B : valid`.
3. Rectangles alone give `architecture`. To select `flowchart`, use a decision or terminator. Mermaid uses `Q{Ready?}` and `S([Begin])`; PlantUML uses `hexagon "Ready?" as Q <<decision>>` and `usecase "Begin" as S <<terminator>>`. An unmarked shape does not express that role. Use one start terminator without incoming arrows, steps as rectangles and terminators at the ends. Give each decision two or three exits with distinct labels. No merge symbol.

## Flat states

Start Mermaid with `stateDiagram-v2`. In PlantUML use the same wrapper as for graphs. Set direction once, before the first declaration or arrow: Mermaid `direction LR` or `direction TB`, PlantUML as above. Default: down. Begin the PlantUML body with a state declaration or a `[*]` transition to avoid a sequence ambiguity.

```text
@startuml
state "In review" as Review
[*] --> Review
Review --> Done : approve
Done --> [*]
@enduml
```

Declare a named state before use or use a bare ID. Exactly one initial arrow goes from `[*]` to a regular state. Every state must be reachable and have a path to the common final `[*]`. An absent event becomes `ε` in the native model and exports without a label. ReGen does not execute events or guards.

## UML classes

Start with `classDiagram` in Mermaid or the PlantUML wrapper with a class declaration first. Declare every class before referencing it. Mermaid uses `class Page` or `class Page["Book page"]`. PlantUML uses `class`, `interface` or `abstract class`, optionally with `"Book page" as Page`. Open a body with ` {` after the declaration; close with `}` alone. Mermaid uses `<<interface>>` or `<<abstract>>` first inside the body.

Prefix each member with `+`, `-`, `#` or `~`. A field is `name: Type` or `Type name`, normalized to the first form. Name each method parameter, optionally with its type. Write `+render(ctx: Context) Html` in Mermaid and `+render(ctx: Context): Html` in PlantUML. Member names and types start with an ASCII letter, then letters, digits or underscores. No generics, overloaded names or doubled underscores.

| Relationship | Marker at target | Reversed |
| --- | --- | --- |
| Association | `-->` | `<--` |
| Dependency | `..>` | `<..` |
| Inheritance | `--\|>` | `<\|--` |
| Realization | `..\|>` | `<\|..` |
| Aggregation | `--o` | `o--` |
| Composition | `--*` | `*--` |

Association, aggregation and composition require quoted multiplicities at both ends; omit both for the others. Use `*`, a nonnegative integer, `n..m` or `n..*`, up to 12 bytes, unsigned 32-bit integers without leading zeros. Space the tokens and add ` : label` if needed. In `Page "1" *-- "1..*" Section : owns`, the diamond belongs to `Page`. The writer puts the marker at the target, so compare endpoints and counts rather than line order alone.

## Lexical and size limits

- One statement per UTF-8 line, LF or CRLF, final newline optional. Only Mermaid graph statements admit a trailing semicolon. Plain whole-line comments outside class bodies start with `%%` or `'` respectively. Avoid braces, `@`, backslashes, block comment markers and `!` commands in comments. No directives, includes, markup, styles, links, nesting, chains, branching shorthand or self-loops. Use `-->` for non-class edges. Declare each node at most once.
- IDs: `[A-Za-z][A-Za-z0-9_]{0,63}`. Reserve lowercase `v` and `call`, plus these names ignoring case: `graph flowchart subgraph end direction LR RL TD TB BT BR style linkStyle interpolate class classDef default click href accTitle accDescr stateDiagram state rectangle as scale note title caption mainframe hide remove restore skinparam legend header footer newpage namespace constructor prototype toString valueOf hasOwnProperty`. States also reserve `start root root_start root_end` ignoring case. Classes also reserve lowercase `o` and, ignoring case, `classDiagram cssClass callback link interface abstract show url`.
- Labels: 1–80 Unicode scalar values for nodes, 1–14 for supplied edge labels. Use letters, numbers, single internal ASCII spaces and `.,?-_`. No `--`, `__`, `..`, standalone `ε` or embedded `direction TB`, `TD`, `BT`, `LR` or `RL` directives in any case. Graph arrows also accept `TCP:443`-style labels: ASCII protocol starting with a letter then letters or digits, decimal port 1–65535. Class and relationship labels cannot begin with a list marker; underscores must sit between letters or digits.
- At most 1 MiB per source or exported text, 4,096 input lines of 4,096 bytes excluding line endings, nine nodes including boundaries, twelve edges and at most twice as many transitions as nodes. Classes: seven classes, eight relationships, 16 fields and 16 operations per class, 160 bytes per member before and after normalization. Native layout and caller limits also apply.

## Inspect the result

- `--to regen` installs `diagram-data.json`, an exact native copy or the validated import, with projection `book`. Omit `--view`. Text imports use diagram `exchange`, view `diagram`.
- `--to mermaid` installs `diagram.mmd`; `--to plantuml` installs `diagram.puml`. Choose one `--view ID` when several exist. No `--config` for any source output. Strict projections are `portable-graph`, `flowchart`, `flat-state-machine` and `uml-class`. Use ungrouped `backend` components, flowchart starts, steps, decisions and ends, `phase` states with boundaries `start`/`Start` and `end`/`End`, or the class roles above. Use plain required flow edges outside classes. Keep node and edge IDs distinct. Palettes, view notes, groups, stages, children, focal flags, technical fields, element descriptions and metadata require native source. Edge IDs may change on reimport.
- `--projection topology` is an explicit native-to-text reduction. Use it for linked trees, high-level platforms, data flows, dependencies, deployments, schemas, deltas or loops, or to simplify an otherwise editable view. It keeps rectangles and directed connections, not roles or layout. Reimport yields `architecture`. No assurance cases, boards, exploded assemblies, palettes, empty edge sets, self-loops or unsafe labels. Delta links can occur twice, before and after; the result is a union, not one snapshot.
- Text inputs and source outputs add `diagram-exchange.json` (`regen.diagram-exchange/1`), bound under `exchange` in the `--json` report. Check `source` and `target.files` lengths and digests, `projection`, `view`, `normalization`, `aliases` and `omitted_from_text` as applicable. `origins` uses half-open UTF-8 byte ranges for text, not native JSON or geometry. Match kind, original ID and occurrence. A node range can overlap its introducing edge. Rendering uses `presentation`; it cannot recover comments, formatting or the original text.
