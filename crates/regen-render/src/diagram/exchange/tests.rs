// SPDX-License-Identifier: Apache-2.0
//! Exercise both public exchange paths against explicit graph and refusal expectations.
use super::{
    Book, Cancellation, Direction, Disposition, Imported, Layout, Limits, NodeData, Notation,
    Notation::{Mermaid, PlantUml},
    Origin, Result, Role, StateBand, View, read, write, write_topology,
};
use crate::diagram::{Config, Relation, default_palette, publication, render_fragment};
use regen_core::{Error, NeverCancel, contracts::DiagnosticPhase};
use std::cell::Cell;

type Test = Result<(), Box<dyn std::error::Error>>;
const LIMITS: Limits = Limits::bounded();
const PIPELINE: [(Notation, &str); 2] = [
    (
        Mermaid,
        "flowchart LR\n    src[\"Read input\"] -->|valid| model[\"Typed view\"]\n    model -->|emit| dest[\"Write output\"]\n",
    ),
    (
        PlantUml,
        "@startuml\nleft to right direction\nrectangle \"Read input\" as src\nrectangle \"Typed view\" as model\nrectangle \"Write output\" as dest\nsrc --> model : valid\nmodel --> dest : emit\n@enduml\n",
    ),
];
const CYCLE: [(Notation, &str); 2] = [
    (
        Mermaid,
        "stateDiagram-v2\n[*] --> Idle\nIdle --> Active : start\nActive --> Idle : reset\nActive --> [*] : done\n",
    ),
    (
        PlantUml,
        "@startuml\n[*] --> Idle\nIdle --> Active : start\nActive --> Idle : reset\nActive --> [*] : done\n@enduml\n",
    ),
];

fn import(notation: Notation, source: &str) -> Result<Imported> {
    read(notation, source.as_bytes(), &LIMITS, &NeverCancel)
}

fn edges(view: &View) -> Vec<(&str, &str, &str)> {
    view.edges
        .iter()
        .map(|edge| (edge.from.as_str(), edge.to.as_str(), edge.label.as_str()))
        .collect()
}

fn sample(book: &Book, state: bool) -> Test {
    let [view] = book.views.as_slice() else {
        return Err("expected one view".into());
    };
    let nodes: Vec<_> = view
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.label.as_str()))
        .collect();
    if state {
        assert!(matches!(
            view.layout,
            Layout::StateMachine {
                direction: Direction::Down
            }
        ));
        assert!(
            view.nodes
                .iter()
                .any(|n| n.id == "start" && matches!(n.data, NodeData::Start {}))
        );
        assert!(
            view.nodes
                .iter()
                .any(|n| n.id == "end" && matches!(n.data, NodeData::End {}))
        );
        assert!(nodes.contains(&("Idle", "Idle")) && nodes.contains(&("Active", "Active")));
        assert_eq!(nodes.len(), 4);
        assert_eq!(
            edges(view),
            [
                ("start", "Idle", "ε"),
                ("Idle", "Active", "start"),
                ("Active", "Idle", "reset"),
                ("Active", "end", "done")
            ]
        );
    } else {
        assert!(
            matches!(view.layout, Layout::Architecture { direction: Direction::Right, ref groups } if groups.is_empty())
        );
        assert_eq!(
            nodes,
            [
                ("src", "Read input"),
                ("model", "Typed view"),
                ("dest", "Write output")
            ]
        );
        assert_eq!(
            edges(view),
            [("src", "model", "valid"), ("model", "dest", "emit")]
        );
    }
    Ok(())
}

#[test]
fn pipeline_and_cycle_retain_graph_semantics_in_both_directions() -> Test {
    for (inputs, state) in [(PIPELINE, false), (CYCLE, true)] {
        for (notation, source) in inputs {
            let input = import(notation, source)?;
            sample(&input.book, state)?;
            for target in [Mermaid, PlantUml] {
                let output = write(target, &input.book, None, &LIMITS, &NeverCancel)?;
                let again = read(target, &output.bytes, &LIMITS, &NeverCancel)?;
                sample(&again.book, state)?;
                assert_eq!(
                    write(target, &again.book, None, &LIMITS, &NeverCancel)?.bytes,
                    output.bytes
                );
            }
        }
    }
    Ok(())
}

fn span<'a>(text: &'a str, origins: &[Origin], kind: &str, id: &str) -> Option<&'a str> {
    let mut found = origins.iter().filter(|o| o.kind == kind && o.id == id);
    let range = found.next()?;
    assert!(found.next().is_none(), "duplicate {kind} origin for {id}");
    text.get(range.start..range.end)
}

const BRANCH: &str = "flowchart LR\nS([Départ]) --> work[Read]\nwork --> Q\nQ{Ready?} -->|yes| F([Done])\nQ -->|skip| F\nQ -->|no| H([Hold])\n";

#[test]
fn flow_roles_survive_late_declarations_parallel_exits_and_both_writers() -> Test {
    let source = import(Mermaid, BRANCH)?;
    assert_eq!(
        span(BRANCH, &source.origins, "node", "Q"),
        Some("Q{Ready?}")
    );
    assert_eq!(
        span(BRANCH, &source.origins, "node", "F"),
        Some("F([Done])")
    );
    for (notation, first, decision) in [
        (Mermaid, "S([\"Départ\"])", "Q{\"Ready?\"}"),
        (
            PlantUml,
            "usecase \"Départ\" as S <<terminator>>",
            "hexagon \"Ready?\" as Q <<decision>>",
        ),
    ] {
        let written = write(notation, &source.book, None, &LIMITS, &NeverCancel)?;
        let text = std::str::from_utf8(&written.bytes)?;
        assert_eq!(span(text, &written.origins, "node", "S"), Some(first));
        assert_eq!(span(text, &written.origins, "node", "Q"), Some(decision));
        let input = import(notation, text)?;
        let view = input.book.views.first().ok_or("missing flowchart")?;
        assert!(matches!(
            view.layout,
            Layout::Flowchart {
                direction: Direction::Right
            }
        ));
        let [start, step, choice, finish, hold] = view.nodes.as_slice() else {
            return Err("expected five flowchart nodes".into());
        };
        assert!(matches!(start.data, NodeData::Start {}) && start.label == "Départ");
        assert!(matches!(step.data, NodeData::Step {}) && step.label == "Read");
        assert!(matches!(choice.data, NodeData::Decision {}) && choice.label == "Ready?");
        assert!(matches!(finish.data, NodeData::End {}) && finish.label == "Done");
        assert!(matches!(hold.data, NodeData::End {}) && hold.label == "Hold");
        assert_eq!(
            edges(view),
            [
                ("S", "work", ""),
                ("work", "Q", ""),
                ("Q", "F", "yes"),
                ("Q", "F", "skip"),
                ("Q", "H", "no"),
            ]
        );
        assert_eq!(
            write(notation, &input.book, None, &LIMITS, &NeverCancel)?.bytes,
            written.bytes
        );
    }
    Ok(())
}

#[test]
fn plantuml_stereotype_gaps_preserve_roles_ids_and_declaration_spans() -> Test {
    for gap in ["\t", "  ", " \t "] {
        let start = format!("usecase \"Begin\" as S{gap}<<terminator>>");
        let choice = format!("hexagon \"Ready?\" as Q{gap}<<decision>>");
        let source = format!(
            "@startuml\n  {start}\n{choice}\nusecase \"Done\" as F <<terminator>>\nS --> Q\nQ --> F : yes\nQ --> F : no\n@enduml"
        );
        let input = import(PlantUml, &source)?;
        for (id, statement) in [("S", start.as_str()), ("Q", choice.as_str())] {
            assert_eq!(span(&source, &input.origins, "node", id), Some(statement));
        }
        let output = write(Mermaid, &input.book, None, &LIMITS, &NeverCancel)?;
        assert_eq!(
            output.bytes,
            b"flowchart TB\nS([\"Begin\"])\nQ{\"Ready?\"}\nF([\"Done\"])\nS --> Q\nQ -->|yes| F\nQ -->|no| F\n"
        );
    }
    Ok(())
}

#[test]
fn shapes_require_valid_native_flow_instead_of_falling_back_to_a_graph() -> Test {
    for source in [
        "graph LR\nA{Decision} --> B",
        "flowchart TD\nA([Start]) --> B[End]",
        "flowchart TD\nA([Start]) --> Q{Check}\nQ -->|yes| B([End])",
        "flowchart TD\nA([Start]) --> Q{Check}\nQ -->|yes| B([End])\nQ -->|YES| C([Stop])",
        "flowchart TD\nA([Start]) --> Q{Check}\nQ -->|yes| B([End])\nQ --> C([Stop])",
        "flowchart TD\nA([Start]) --> B([Next])\nB --> C([Stop])",
        "flowchart TD\nA([Start]) --> B([Stop])\nC([Restart]) --> B",
        "flowchart TD\nA([Start]) --> B[Step]\nB --> C([Stop])\nB --> D([Other])",
        "flowchart TD\nA([Start]) --> B([Stop])\nC[Unreachable] --> B",
    ] {
        let error = refusal(Mermaid, source)?;
        assert_eq!(error.disposition, Disposition::InvalidInput, "{source}");
        assert_eq!(error.code, "diagram_render");
        assert_eq!(error.offset, Some(source.len() as u64), "{source}");
    }
    let input = import(
        Mermaid,
        "graph TD\nS([Begin]) --> work\nwork --> Z([Finish])",
    )?;
    let view = input.book.views.first().ok_or("missing view")?;
    assert!(matches!(
        view.nodes.as_slice(),
        [
            _,
            super::Node {
                data: NodeData::Step {},
                ..
            },
            _
        ]
    ));
    Ok(())
}

#[test]
fn byte_origins_distinguish_parallel_edges_and_late_declarations() -> Test {
    let source = "%% café\r\ngraph TD;\r\n  A[Entrée] -->|déjà| B;\r\n B[Sortie]\r\nA -->|déjà| B\r\nB --> C";
    let Imported { mut book, origins } = import(Mermaid, source)?;
    assert_eq!(origins.len(), 6);
    for (id, text) in [("A", "A[Entrée]"), ("B", "B[Sortie]"), ("C", "C")] {
        assert_eq!(span(source, &origins, "node", id), Some(text));
    }
    assert_eq!(
        span(source, &origins, "edge", "edge-1"),
        Some("A[Entrée] -->|déjà| B")
    );
    assert_eq!(
        span(source, &origins, "edge", "edge-2"),
        Some("A -->|déjà| B")
    );
    let view = book.views.first_mut().ok_or("expected one view")?;
    assert!(matches!(
        view.layout,
        Layout::Architecture {
            direction: Direction::Down,
            ..
        }
    ));
    view.edges.first_mut().ok_or("missing edge")?.id = "native-edge".into();
    let output = write(PlantUml, &book, None, &LIMITS, &NeverCancel)?;
    let text = std::str::from_utf8(&output.bytes)?;
    assert_eq!(
        text,
        "@startuml\ntop to bottom direction\nrectangle \"Entrée\" as A\nrectangle \"Sortie\" as B\nrectangle \"C\" as C\nA --> B : déjà\nA --> B : déjà\nB --> C\n@enduml\n"
    );
    assert_eq!(
        span(text, &output.origins, "node", "B"),
        Some("rectangle \"Sortie\" as B")
    );
    for id in ["native-edge", "edge-2"] {
        assert_eq!(
            span(text, &output.origins, "edge", id),
            Some("A --> B : déjà")
        );
    }
    let starts: Vec<_> = output
        .origins
        .iter()
        .filter(|o| o.kind == "edge")
        .map(|o| o.start)
        .collect();
    assert!(matches!(starts.as_slice(), [a, b, c] if a < b && b < c));
    let input = import(PlantUml, text)?;
    assert_eq!(
        edges(input.book.views.first().ok_or("missing view")?),
        [("A", "B", "déjà"), ("A", "B", "déjà"), ("B", "C", "")]
    );
    Ok(())
}

#[test]
fn shared_final_and_absent_events_have_exact_origins() -> Test {
    let source = "@startuml\n' machine\nleft to right direction\nstate \"Prêt\" as Ready\n[*] --> Ready\nReady --> Busy\nReady --> [*] : stop\nBusy --> [*]\n@enduml";
    let input = import(PlantUml, source)?;
    let view = input.book.views.first().ok_or("missing state view")?;
    assert!(matches!(
        view.layout,
        Layout::StateMachine {
            direction: Direction::Right
        }
    ));
    assert_eq!(
        edges(view),
        [
            ("start", "Ready", "ε"),
            ("Ready", "Busy", "ε"),
            ("Ready", "end", "stop"),
            ("Busy", "end", "ε")
        ]
    );
    let output = write(Mermaid, &input.book, None, &LIMITS, &NeverCancel)?;
    let text = std::str::from_utf8(&output.bytes)?;
    assert_eq!(
        text,
        "stateDiagram-v2\ndirection LR\nstate \"Prêt\" as Ready\nstate \"Busy\" as Busy\n[*] --> Ready\nReady --> Busy\nReady --> [*] : stop\nBusy --> [*]\n"
    );
    for (body, origins) in [(source, &input.origins), (text, &output.origins)] {
        assert_eq!(origins.len(), 8);
        for id in ["start", "end"] {
            assert_eq!(span(body, origins, "node", id), Some("[*]"));
        }
        let last = origins
            .iter()
            .find(|o| o.id == "end")
            .ok_or("missing final origin")?;
        assert_eq!(Some(last.start), body.find("[*] : stop"));
    }
    let restored = import(Mermaid, text)?;
    assert_eq!(
        edges(restored.book.views.first().ok_or("missing view")?),
        edges(view)
    );
    Ok(())
}

fn refusal(notation: Notation, text: &str) -> Result<Error, &'static str> {
    import(notation, text)
        .err()
        .ok_or("unexpected diagram acceptance")
}

#[test]
fn command_names_cannot_consume_edges_in_either_target() -> Test {
    for id in [
        "caption",
        "mainframe",
        "MainFrame",
        "remove",
        "REMOVE",
        "restore",
        "call",
    ] {
        for (notation, source) in [
            (Mermaid, format!("graph LR\n{id} --> B")),
            (
                PlantUml,
                format!("@startuml\nrectangle {id}\nrectangle B\n{id} --> B\n@enduml"),
            ),
            (
                Mermaid,
                format!("stateDiagram-v2\n[*] --> {id}\n{id} --> [*]"),
            ),
            (
                PlantUml,
                format!("@startuml\n[*] --> {id}\n{id} --> [*]\n@enduml"),
            ),
        ] {
            let error = refusal(notation, &source)?;
            assert_eq!(error.code, "diagram_exchange_unsupported", "{source}");
            assert!(error.message.contains("reserved"));
        }
        let mut book = import(Mermaid, "graph LR\nA --> B")?.book;
        let view = book.views.first_mut().ok_or("missing graph")?;
        id.clone_into(&mut view.nodes.first_mut().ok_or("missing source")?.id);
        id.clone_into(&mut view.edges.first_mut().ok_or("missing edge")?.from);
        refused(&book);
    }

    let source = "graph LR\nshow --> toLocaleString\nisPrototypeOf --> propertyIsEnumerable\nCall --> captioned";
    let input = import(Mermaid, source)?;
    for target in [Mermaid, PlantUml] {
        let written = write(target, &input.book, None, &LIMITS, &NeverCancel)?;
        let restored = read(target, &written.bytes, &LIMITS, &NeverCancel)?;
        assert_eq!(
            edges(restored.book.views.first().ok_or("missing graph")?),
            [
                ("show", "toLocaleString", ""),
                ("isPrototypeOf", "propertyIsEnumerable", ""),
                ("Call", "captioned", "")
            ]
        );
    }
    Ok(())
}

#[test]
fn only_lone_unseparated_flow_sources_conflict_with_link_markers() -> Test {
    for id in ["o", "x"] {
        let source = format!("graph LR\n  {id}-->B");
        let error = refusal(Mermaid, &source)?;
        assert_eq!(error.code, "diagram_exchange_unsupported");
        assert_eq!(error.offset, Some(11));
        let machine = import(
            Mermaid,
            &format!("stateDiagram-v2\n[*] --> {id}\n{id}-->B\nB --> [*]"),
        )?;
        assert_eq!(
            edges(machine.book.views.first().ok_or("missing machine")?),
            [("start", id, "ε"), (id, "B", "ε"), ("B", "end", "ε")]
        );
    }
    for (statement, id) in [
        ("o --> B", "o"),
        ("x\t-->B", "x"),
        ("O-->B", "O"),
        ("X-->B", "X"),
        ("foo-->B", "foo"),
        ("foo --> B", "foo"),
        ("box-->B", "box"),
        ("A_o-->B", "A_o"),
        ("A1x-->B", "A1x"),
        ("foo[Foo]-->B", "foo"),
        ("x[Box]-->B", "x"),
    ] {
        let input = import(Mermaid, &format!("flowchart LR\n{statement}"))?;
        assert_eq!(
            edges(input.book.views.first().ok_or("missing graph")?),
            [(id, "B", "")]
        );
    }
    Ok(())
}

#[test]
fn direction_gaps_follow_each_notation_without_changing_the_axis() -> Test {
    for (notation, statement, expected) in [
        (Mermaid, "direction  LR", Direction::Right),
        (Mermaid, "direction\tTB", Direction::Down),
        (PlantUml, "left to right \t direction", Direction::Right),
        (PlantUml, "top to bottom  direction", Direction::Down),
    ] {
        let (header, end) = match notation {
            Mermaid => ("stateDiagram-v2", ""),
            PlantUml => ("@startuml", "@enduml"),
        };
        let source = format!("{header}\n  {statement}\t\n[*] --> A\nA --> [*]\n{end}");
        let input = import(notation, &source)?;
        let view = input.book.views.first().ok_or("missing machine")?;
        assert!(matches!(view.layout, Layout::StateMachine { direction } if direction == expected));
        assert_eq!(
            span(&source, &input.origins, "edge", "edge-1"),
            Some("[*] --> A")
        );
    }
    for statement in [
        "left\tto right direction",
        "top to  bottom direction",
        "left to right direction extra",
    ] {
        let source = format!("@startuml\n{statement}\nrectangle A\n@enduml");
        let error = refusal(PlantUml, &source)?;
        assert_eq!(error.code, "diagram_exchange_unsupported");
        assert_eq!(error.offset, Some(10));
    }
    Ok(())
}

#[test]
fn closed_but_unsupported_forms_locate_the_declaration_or_endpoint() -> Test {
    for (notation, source, needle) in [
        (Mermaid, "graph LR\n  A[Read]:::cls", "A[Read]"),
        (Mermaid, "graph LR\nA --> B[Write] & C", "B[Write]"),
        (
            PlantUml,
            "@startuml\nrectangle \"Read input\"\n@enduml",
            "rectangle",
        ),
        (PlantUml, "@startuml\nstate \"Idle\"\n@enduml", "state"),
        (PlantUml, "@startuml\nstate \"Idle\" {\n}\n@enduml", "state"),
        (
            PlantUml,
            "@startuml\nusecase \"Go\" as S<<terminator>>\n@enduml",
            "usecase",
        ),
        (
            PlantUml,
            "@startuml\nhexagon \"Ask\" as Q<<decision>>\n@enduml",
            "hexagon",
        ),
        (
            PlantUml,
            "@startuml\nhexagon \"Ask\" as Q\u{a0}<<decision>>\n@enduml",
            "hexagon",
        ),
    ] {
        let error = refusal(notation, source)?;
        assert_eq!(error.disposition, Disposition::Unsupported, "{source}");
        assert_eq!(error.code, "diagram_exchange_unsupported");
        assert_eq!(error.offset, source.find(needle).map(|i| i as u64));
    }
    Ok(())
}

#[test]
fn unsafe_or_unsupported_statements_never_become_nodes_or_comments() -> Test {
    for (notation, sources) in [
        (
            Mermaid,
            &[
                "---\ntitle: Secret\n---\nflowchart LR\nA",
                "%%{init: {}}%%\nflowchart LR\nA",
                "flowchart LR\nA\nclick A \"https://Secret\"",
                "flowchart LR\nA --> B --> C",
                "graph LR\nA & B --> C",
                "graph LR\nA{{Hexagon}} --> B",
                "graph LR\nA((Circle))",
                "graph LR\nA{Ready?}:::active",
                "graph LR\nS([<b>Start</b>])",
                "graph LR\nA -->|HTTPS:0| B",
                "graph LR\nA -->|TLS:65536| B",
                "graph LR\nA[<script>Secret</script>]",
                "graph LR\nA[\"two  spaces\"]",
                "graph LR\nA[direction LR]",
                "graph LR\nA[\" wrapped \"]",
                "graph LR\nend",
                "graph LR\nA --> A",
                "graph LR\nA -->|ε| B",
                "graph LR\nA -->|x:y| B",
                "stateDiagram-v2\n[*] --> A : ε\nA --> [*]",
                "stateDiagram-v2\nA : details",
                "stateDiagram-v2\nstate \"L\" as A {",
                "stateDiagram-v2\n[*] --> root_start",
                "stateDiagram-v2\n[*] --> A\nA --> [*] : go[guard]",
            ][..],
        ),
        (
            PlantUml,
            &[
                "@startuml Secret\n@enduml",
                "@startuml\n!include Secret\n@enduml",
                "@startuml\n/' block '/\n@enduml",
                "@startuml\nA --> B\n@enduml",
                "@startuml\nrectangle A\nstate \"Busy\" as B\n@enduml",
                "@startuml\nrectangle A\nA --> [*]\n@enduml",
                "@startuml\nrectangle A\n@enduml\n@startuml",
                "@startuml\nrectangle \"[[https://Secret]]\" as A\n@enduml",
                "@startuml\nrectangle \"A\\nB\" as A\n@enduml",
                "@startuml\nusecase \"Actor\" as A\n@enduml",
                "@startuml\nhexagon \"Test\" as A <<other>>\n@enduml",
                "@startuml\nusecase \"Go\" as A <<terminator>>\nstate \"Wait\" as B\n@enduml",
                "@startuml\nrectangle \"%date()\" as A\n@enduml",
                "@startuml\nrectangle A\nrectangle B\nA -> B\n@enduml",
            ][..],
        ),
    ] {
        for source in sources {
            let error = refusal(notation, source)?;
            assert_eq!(
                error.disposition,
                Disposition::Unsupported,
                "{source}: {error}"
            );
            assert_eq!(error.code, "diagram_exchange_unsupported");
            assert!(
                error.offset.is_some() && !error.message.contains("Secret"),
                "{source}: {error}"
            );
        }
    }
    Ok(())
}

#[test]
fn malformed_inputs_locate_the_failing_token_or_end_of_input() -> Test {
    for (notation, source, needle) in [
        (Mermaid, "flowchart TB\nA -->", ""),
        (Mermaid, "flowchart TB\nA -->|open", "|open"),
        (Mermaid, "graph LR\nA --> B[Write", "B[Write"),
        (Mermaid, "graph LR\nA --> Q{Ready?", "Q{Ready?"),
        (Mermaid, "graph LR\nS([Begin] --> Q", "S([Begin]"),
        (Mermaid, "graph LR\nA[First]\nA{Second}", "A{Second}"),
        (Mermaid, "stateDiagram-v2\nstate \"Idle\"", "state \"Idle\""),
        (PlantUml, "@startuml\nrectangle \"Read input", "rectangle"),
        (PlantUml, "@startuml\nstate \"Idle\" as\n@enduml", "state"),
        (Mermaid, "flowchart TB\nA[First]\nA[Second]", "A[Second]"),
        (Mermaid, "flowchart TB\nA[é\u{202e}X]", "\u{202e}"),
        (Mermaid, "%% hidden\rtext\nflowchart TB\nA", "\r"),
        (
            Mermaid,
            "stateDiagram-v2\n[*] --> A\n[*] --> B\nA --> [*]",
            "[*] --> B",
        ),
        (
            Mermaid,
            "stateDiagram-v2\n[*] --> A\nA --> [*]\nA --> B",
            "B",
        ),
        (Mermaid, "stateDiagram-v2\n[*] --> A", ""),
        (Mermaid, "stateDiagram-v2\n[*] --> [*]", "[*]"),
        (PlantUml, "@startuml\nrectangle A\nA --> B\n@enduml", "B"),
        (
            PlantUml,
            "@startuml\nusecase \"Départ\" as S <<terminator>>\nhexagon \"Test\" as Q <<decision>>\nusecase \"Done\" as F <<terminator>>\nS --> Q\nQ --> F : yes\n  @enduml\n",
            "@enduml",
        ),
        (
            PlantUml,
            "@startuml\nrectangle A\nleft to right direction\n@enduml",
            "left",
        ),
        (PlantUml, "@startuml\nrectangle A", ""),
    ] {
        let error = refusal(notation, source)?;
        let offset = if needle.is_empty() {
            source.len()
        } else {
            source.find(needle).ok_or("missing location")?
        };
        assert_eq!(
            error.disposition,
            Disposition::InvalidInput,
            "{source}: {error}"
        );
        assert_eq!(error.phase, DiagnosticPhase::Input);
        assert_eq!(error.offset, Some(offset as u64), "{source}: {error}");
    }
    let error = read(Mermaid, b"graph LR\nA\xff", &LIMITS, &NeverCancel)
        .err()
        .ok_or("accepted invalid UTF-8")?;
    assert_eq!(error.offset, Some(10));
    Ok(())
}

#[test]
fn inclusive_text_and_population_limits_precede_expansion() -> Test {
    let full = format!(
        "graph LR\n{}[{}] -->|{}| Z",
        "A".repeat(64),
        "é".repeat(80),
        "é".repeat(14)
    );
    let nine = format!(
        "graph LR\nA\nB\nC\nD\nE\nF\nG\nH\nI\n{}",
        "A --> B\n".repeat(12)
    );
    let transitions = format!("stateDiagram-v2\n[*] --> A\n{}", "A --> [*]\n".repeat(5));
    let lines = format!("graph LR\nA\n{}", "\n".repeat(4094));
    let wide = format!("graph LR\n{}A\r\n", " ".repeat(4095));
    let mib = format!(
        "{}graph LR\nA\n%%{}\n",
        format!("%%{}\n", "c".repeat(4093)).repeat(255),
        "c".repeat(4082)
    );
    assert_eq!(mib.len(), 1 << 20);
    for (accepted, over, quantity) in [
        (&full, full.replace("\nA", "\nAA"), "node ID bytes"),
        (&full, full.replace('[', "[é"), "label characters"),
        (&full, full.replace("-->|", "-->|é"), "label characters"),
        (&nine, format!("{nine}J"), "nodes"),
        (&nine, format!("{nine}A --> B"), "edges"),
        (
            &transitions,
            format!("{transitions}A --> [*]"),
            "transitions",
        ),
        (&lines, format!("{lines}\n"), "lines"),
        (&wide, wide.replace('A', " A"), "line bytes"),
        (&mib, format!("{mib}\n"), "input bytes"),
    ] {
        let book = import(Mermaid, accepted)?.book;
        let output = write(PlantUml, &book, None, &LIMITS, &NeverCancel)?;
        let restored = read(PlantUml, &output.bytes, &LIMITS, &NeverCancel)?;
        assert_eq!(
            edges(book.views.first().ok_or("missing view")?),
            edges(restored.book.views.first().ok_or("missing view")?)
        );
        let error = refusal(Mermaid, &over)?;
        assert_eq!(
            error.disposition,
            Disposition::LimitExceeded,
            "{quantity}: {error}"
        );
        assert!(error.offset.is_some() && error.message.contains(quantity));
        assert!(error.message.contains("fixed") && !error.message.contains("Limits."));
        if quantity == "input bytes" {
            assert_eq!(error.offset, Some(1 << 20));
            assert!(error.message.contains("1048577") && error.message.contains("1048576"));
        }
    }
    Ok(())
}

#[test]
fn native_projection_requires_an_unambiguous_valid_view_and_validates_the_rest() -> Test {
    let mut book = import(Mermaid, "graph TB\nA --> B")?.book;
    let mut other = import(Mermaid, "graph LR\nX --> Y")?
        .book
        .views
        .pop()
        .ok_or("missing other view")?;
    other.id = "another".into();
    book.views.push(other);
    for choice in [None, Some("missing")] {
        assert!(
            matches!(write(Mermaid, &book, choice, &LIMITS, &NeverCancel), Err(e) if e.disposition == Disposition::InvalidInput)
        );
    }
    assert_eq!(
        write(Mermaid, &book, Some("another"), &LIMITS, &NeverCancel)?.bytes,
        b"flowchart LR\nX[\"X\"]\nY[\"Y\"]\nX --> Y\n"
    );
    book.views
        .first_mut()
        .and_then(|v| v.edges.first_mut())
        .ok_or("missing edge")?
        .to = "dangling".into();
    assert!(
        matches!(write(PlantUml, &book, Some("another"), &LIMITS, &NeverCancel), Err(e) if e.code == "diagram_render")
    );
    Ok(())
}

fn refused(book: &Book) {
    for notation in [Mermaid, PlantUml] {
        assert!(
            matches!(write(notation, book, None, &LIMITS, &NeverCancel), Err(e) if e.disposition == Disposition::Unsupported && e.offset.is_none())
        );
    }
}

#[test]
fn structured_or_active_native_fields_are_never_silently_discarded() -> Test {
    let graph = || import(Mermaid, "graph TB\nA --> B").map(|input| input.book);
    let mut book = graph()?;
    book.views
        .first_mut()
        .ok_or("missing view")?
        .notes
        .push("note".into());
    refused(&book);
    let mut book = graph()?;
    book.views.first_mut().ok_or("missing view")?.layout = Layout::Flowchart {
        direction: Direction::Down,
    };
    refused(&book);
    let node_edits: &[fn(&mut super::Node)] = &[
        |n| n.data = NodeData::Decision {},
        |n| n.data = NodeData::Component { role: Role::Store },
        |n| n.description = "detail".into(),
        |n| n.focal = true,
        |n| n.child = Some("other".into()),
        |n| n.label = "<b>bad</b>".into(),
        |n| n.id = "bad-id".into(),
        |n| n.technical = "version".into(),
        |n| n.group = Some("zone".into()),
        |n| n.metadata.assignments.push("owner".into()),
    ];
    for edit in node_edits {
        let mut book = graph()?;
        edit(
            book.views
                .first_mut()
                .and_then(|v| v.nodes.first_mut())
                .ok_or("missing node")?,
        );
        refused(&book);
    }
    let edge_edits: &[fn(&mut super::Edge)] = &[
        |e| e.relation = Relation::Trigger,
        |e| e.optional = true,
        |e| e.metadata.layer = Some("layer".into()),
        |e| e.label = "go\n!include".into(),
        |e| e.to.clone_from(&e.from),
        |e| e.description = "detail".into(),
        |e| e.to_field = Some("column".into()),
    ];
    for edit in edge_edits {
        let mut book = graph()?;
        edit(
            book.views
                .first_mut()
                .and_then(|v| v.edges.first_mut())
                .ok_or("missing edge")?,
        );
        refused(&book);
    }
    Ok(())
}

#[test]
fn palette_state_bands_and_named_boundaries_require_native_output() -> Test {
    let mut book = import(Mermaid, "stateDiagram-v2\n[*] --> A\nA --> [*]")?.book;
    book.palette = Some(default_palette().clone());
    refused(&book);
    book.palette = None;
    let nodes = &mut book.views.first_mut().ok_or("missing view")?.nodes;
    nodes
        .iter_mut()
        .find(|n| n.id == "A")
        .ok_or("missing state")?
        .data = NodeData::State {
        band: StateBand::Wait,
    };
    refused(&book);
    let nodes = &mut book.views.first_mut().ok_or("missing view")?.nodes;
    nodes
        .iter_mut()
        .find(|n| n.id == "A")
        .ok_or("missing state")?
        .data = NodeData::State {
        band: StateBand::Phase,
    };
    nodes
        .iter_mut()
        .find(|n| n.id == "end")
        .ok_or("missing end")?
        .label = "Delivered".into();
    refused(&book);
    Ok(())
}

struct StopAfter(Cell<usize>);
impl Cancellation for StopAfter {
    fn is_cancelled(&self) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        left == 0
    }
}

fn capacity_error(error: &Error, setting: &str) {
    assert_eq!(error.code, "limit_exceeded");
    assert!(error.message.contains(&format!("raise Limits.{setting}")));
    assert!(!error.message.contains("fixed"));
}

#[test]
fn memory_share_bounds_both_text_paths_before_the_last_byte() -> Test {
    let mut book = import(Mermaid, "graph TB\nA\nB\nC\nD\nE\nF\nG\nH\nI")?.book;
    for node in &mut book.views.first_mut().ok_or("missing graph")?.nodes {
        node.label = "名".repeat(80);
    }
    let bytes = write(PlantUml, &book, None, &LIMITS, &NeverCancel)?.bytes;
    let size = bytes.len() as u64;
    let mut limits = Limits {
        memory_bytes: size * 32,
        ..LIMITS
    };
    let input = read(PlantUml, &bytes, &limits, &NeverCancel)?;
    assert_eq!(
        write(PlantUml, &input.book, None, &limits, &NeverCancel)?.bytes,
        bytes
    );
    limits.memory_bytes -= 1;
    let input_error = read(PlantUml, &bytes, &limits, &NeverCancel)
        .err()
        .ok_or("read past memory share")?;
    let output_error = write(PlantUml, &book, None, &limits, &NeverCancel)
        .err()
        .ok_or("wrote past memory share")?;
    assert_eq!(input_error.offset, Some(size - 1));
    assert_eq!(output_error.offset, None);
    for error in [input_error, output_error] {
        capacity_error(&error, "memory_bytes");
        assert!(error.message.contains("memory_bytes / 32"));
        assert!(error.message.contains(&(size - 1).to_string()));
    }
    Ok(())
}

#[test]
fn smaller_capacity_and_cancellation_stop_both_paths() -> Test {
    let source = b"flowchart TB\nA --> B\nB --> C\n";
    let mut limits = Limits {
        control_bytes: source.len() as u64,
        memory_bytes: 65_536,
        units: 5,
        dag_nodes: 3,
        dag_edges: 2,
        ..LIMITS
    };
    let input = read(Mermaid, source, &limits, &NeverCancel)?;
    let one_short = limits.control_bytes - 1;
    for (setting, smaller) in [
        (
            "control_bytes",
            Limits {
                control_bytes: one_short,
                ..limits
            },
        ),
        (
            "input_resource_bytes",
            Limits {
                input_resource_bytes: one_short,
                ..limits
            },
        ),
        (
            "memory_bytes",
            Limits {
                memory_bytes: 65_535,
                ..limits
            },
        ),
        ("units", Limits { units: 4, ..limits }),
        (
            "dag_nodes",
            Limits {
                dag_nodes: 2,
                ..limits
            },
        ),
        (
            "dag_edges",
            Limits {
                dag_edges: 1,
                ..limits
            },
        ),
    ] {
        let error = read(Mermaid, source, &smaller, &NeverCancel)
            .err()
            .ok_or("read past selected capacity")?;
        capacity_error(&error, setting);
        if matches!(setting, "control_bytes" | "input_resource_bytes") {
            assert_eq!(error.offset, Some(one_short));
        }
    }
    let output = write(PlantUml, &input.book, None, &limits, &NeverCancel)?;
    limits.output_bytes = output.bytes.len() as u64;
    assert_eq!(
        write(PlantUml, &input.book, None, &limits, &NeverCancel)?.bytes,
        output.bytes
    );
    limits.output_bytes -= 1;
    let error = write(PlantUml, &input.book, None, &limits, &NeverCancel)
        .err()
        .ok_or("wrote past output capacity")?;
    capacity_error(&error, "output_bytes");
    assert!(error.message.contains(&limits.output_bytes.to_string()));
    for steps in [0, 3] {
        assert!(
            matches!(read(Mermaid, source, &LIMITS, &StopAfter(Cell::new(steps))), Err(e) if e.disposition == Disposition::Cancelled)
        );
        assert!(
            matches!(write(PlantUml, &input.book, None, &LIMITS, &StopAfter(Cell::new(steps))), Err(e) if e.disposition == Disposition::Cancelled)
        );
    }
    Ok(())
}

fn gallery(bytes: &[u8]) -> Result<Book> {
    crate::diagram::decode(bytes, &LIMITS, &NeverCancel)
}

#[test]
fn topology_preserves_real_links_but_does_not_claim_native_roles() -> Test {
    let sources: &[&[u8]] = &[
        include_bytes!("../../../../../examples/diagrams/graph/architecture.json"),
        include_bytes!("../../../../../examples/diagrams/graph/tree.json"),
        include_bytes!("../../../../../examples/diagrams/graph/flowchart.json"),
        include_bytes!("../../../../../examples/diagrams/graph/state-machine.json"),
        include_bytes!("../../../../../examples/diagrams/graph/data-flow.json"),
        include_bytes!("../../../../../examples/diagrams/graph/high-level.json"),
        include_bytes!("../../../../../examples/diagrams/graph/dependency-graph.json"),
        include_bytes!("../../../../../examples/diagrams/structured/deployment.json"),
        include_bytes!("../../../../../examples/diagrams/structured/database-schema.json"),
        include_bytes!("../../../../../examples/diagrams/structured/uml-class.json"),
        include_bytes!("../../../../../examples/diagrams/spatial/loop.json"),
    ];
    for source in sources {
        let book = gallery(source)?;
        for view in &book.views {
            for notation in [Mermaid, PlantUml] {
                let choice = Some(view.id.as_str());
                let graph = write_topology(notation, &book, choice, &LIMITS, &NeverCancel)?;
                let text = std::str::from_utf8(&graph.written.bytes)?;
                let restored = import(notation, text)?;
                let actual = restored.book.views.first().ok_or("missing graph")?;
                assert!(matches!(actual.layout, Layout::Architecture { .. }));
                let original = |id: &str| {
                    graph
                        .aliases
                        .iter()
                        .find(|(_, emitted)| emitted == id)
                        .map(|(native, _)| native.as_str())
                };
                assert_eq!(actual.nodes.len(), view.nodes.len());
                for (n, expected) in actual.nodes.iter().zip(&view.nodes) {
                    assert_eq!(original(&n.id).unwrap_or(&n.id), expected.id);
                    assert_eq!(n.label, expected.label);
                    let line = span(text, &graph.written.origins, "node", &expected.id)
                        .ok_or("missing node origin")?;
                    assert!(line.contains(&n.id) && line.contains(&n.label));
                }
                assert_eq!(actual.edges.len(), view.edges.len());
                for (e, expected) in actual.edges.iter().zip(&view.edges) {
                    assert_eq!(original(&e.from).unwrap_or(&e.from), expected.from);
                    assert_eq!(original(&e.to).unwrap_or(&e.to), expected.to);
                    assert_eq!(e.label, expected.label);
                    let line = span(text, &graph.written.origins, "edge", &expected.id)
                        .ok_or("missing edge origin")?;
                    assert!(
                        line.starts_with(&e.from)
                            && line.contains(&e.to)
                            && line.contains(&e.label)
                    );
                }
                assert!(graph.omitted.iter().any(|item| item.contains("layout")));
                if matches!(view.layout, Layout::Flowchart { .. }) {
                    assert!(graph.omitted.iter().any(|item| item.contains("shapes")));
                    assert!(write(notation, &book, choice, &LIMITS, &NeverCancel).is_err());
                }
            }
        }
    }
    Ok(())
}

#[test]
fn aliases_leave_later_ids_free_and_state_boundaries_become_named_vertices() -> Test {
    let input = import(
        Mermaid,
        "stateDiagram-v2\n[*] --> node1\nnode1 --> [*] : done",
    )?;
    let graph = write_topology(Mermaid, &input.book, None, &LIMITS, &NeverCancel)?;
    assert_eq!(graph.aliases, [("end".into(), "node2".into())]);
    let text = std::str::from_utf8(&graph.written.bytes)?;
    assert_eq!(
        span(text, &graph.written.origins, "node", "end"),
        Some("node2[\"End\"]")
    );
    assert_eq!(
        span(text, &graph.written.origins, "edge", "edge-1"),
        Some("start --> node1")
    );
    assert!(graph.omitted.iter().any(|item| item.contains('ε')));

    let mut book = gallery(include_bytes!(
        "../../../../../examples/diagrams/graph/publication-ids.json"
    ))?;
    let view = book.views.first_mut().ok_or("missing graph")?;
    let [_, middle, _] = view.nodes.as_mut_slice() else {
        return Err("missing middle node".into());
    };
    middle.id = "node1".into();
    let [first, second] = view.edges.as_mut_slice() else {
        return Err("missing edges".into());
    };
    first.to.clone_from(&middle.id);
    second.from.clone_from(&middle.id);
    second.id = "node2".into();
    let graph = write_topology(PlantUml, &book, None, &LIMITS, &NeverCancel)?;
    assert_eq!(
        graph.aliases,
        [
            ("api.v2".into(), "node3".into()),
            ("api:v2/next".into(), "node4".into())
        ]
    );
    let text = std::str::from_utf8(&graph.written.bytes)?;
    assert_eq!(
        span(text, &graph.written.origins, "edge", "node2"),
        Some("node1 --> node4 : FORWARD")
    );
    Ok(())
}

#[test]
fn delta_keeps_both_endpoints_of_a_rewire_and_charges_every_occurrence() -> Test {
    let mut book = gallery(include_bytes!(
        "../../../../../examples/diagrams/spatial/architecture-delta.json"
    ))?;
    let graph = write_topology(Mermaid, &book, None, &LIMITS, &NeverCancel)?;
    let text = std::str::from_utf8(&graph.written.bytes)?;
    let occurrences: Vec<_> = graph
        .written
        .origins
        .iter()
        .filter(|o| o.kind == "edge")
        .map(|o| (o.id.as_str(), text.get(o.start..o.end)))
        .collect();
    assert_eq!(
        occurrences,
        [
            ("request", Some("storefront -->|CREATE| api")),
            ("request", Some("storefront -->|CREATE| api")),
            ("submission", Some("api -->|SUBMIT| dispatcher")),
            ("submission", Some("api -->|SUBMIT| queue")),
            ("legacy-work", Some("dispatcher -->|DISPATCH| worker")),
            ("queued-work", Some("queue -->|CONSUME| worker")),
            ("persist", Some("worker -->|WRITE| orders")),
            ("persist", Some("worker -->|WRITE| orders")),
        ]
    );
    assert!(graph.omitted.iter().any(|item| item.contains("snapshot")));
    for (limits, setting) in [
        (
            Limits {
                dag_edges: 7,
                ..LIMITS
            },
            "dag_edges",
        ),
        (
            Limits {
                units: 13,
                ..LIMITS
            },
            "units",
        ),
        (
            Limits {
                output_bytes: text.len() as u64 - 1,
                ..LIMITS
            },
            "output_bytes",
        ),
    ] {
        let error = write_topology(Mermaid, &book, None, &limits, &NeverCancel)
            .err()
            .ok_or("accepted undersized budget")?;
        capacity_error(&error, setting);
    }
    assert!(
        matches!(write_topology(PlantUml, &book, None, &LIMITS, &StopAfter(Cell::new(8))),
        Err(e) if e.disposition == Disposition::Cancelled)
    );
    let view = book.views.first_mut().ok_or("missing delta")?;
    let edge = view.edges.get_mut(1).ok_or("missing submission")?;
    edge.after.as_mut().ok_or("missing rewire")?.relation = Relation::SupportedBy;
    let error = write_topology(Mermaid, &book, None, &LIMITS, &NeverCancel)
        .err()
        .ok_or("projected a GSN relationship")?;
    assert_eq!(error.code, "diagram_exchange_unsupported");
    assert!(error.message.starts_with("views[0].edges[1]: GSN"));
    Ok(())
}

#[test]
fn projection_rejects_non_graphs_collisions_and_unsafe_labels() -> Test {
    let sources: &[&[u8]] = &[
        include_bytes!("../../../../../examples/diagrams/graph/assurance-case.json"),
        include_bytes!("../../../../../examples/diagrams/structured/kanban.json"),
        include_bytes!("../../../../../examples/diagrams/spatial/exploded-axonometric.json"),
    ];
    for source in sources {
        let book = gallery(source)?;
        assert!(
            matches!(write_topology(Mermaid, &book, Some(&book.root), &LIMITS, &NeverCancel),
            Err(e) if e.disposition == Disposition::Unsupported)
        );
    }
    let project = |book: &Book| write_topology(PlantUml, book, None, &LIMITS, &NeverCancel);
    assert!(matches!(project(&import(Mermaid, "graph LR\nA")?.book),
        Err(e) if e.disposition == Disposition::Unsupported));
    let edits: &[fn(&mut super::Edge)] = &[
        |e| e.from = "unknown".into(),
        |e| e.label = "x\n!include".into(),
    ];
    for edit in edits {
        let mut book = import(Mermaid, "graph LR\nA --> B")?.book;
        edit(
            book.views
                .first_mut()
                .and_then(|v| v.edges.first_mut())
                .ok_or("missing edge")?,
        );
        assert!(
            matches!(project(&book), Err(e) if matches!(e.disposition, Disposition::InvalidInput | Disposition::Unsupported))
        );
    }
    Ok(())
}

#[test]
fn topology_refusals_locate_the_selected_view_and_native_element() -> Test {
    type Edit = fn(&mut super::Edge);
    let source = include_bytes!("../../../../../examples/diagrams/graph/architecture.json");
    let refuse = |book: &Book| {
        let choice = Some("monitor-detail");
        write_topology(PlantUml, book, choice, &LIMITS, &NeverCancel)
            .err()
            .ok_or("accepted an unrepresentable element")
    };
    let mut book = gallery(source)?;
    let view = book.views.get_mut(1).ok_or("missing detail view")?;
    view.nodes.get_mut(2).ok_or("missing node")?.label = "[[bad]]".into();
    let error = refuse(&book)?;
    assert_eq!(error.code, "diagram_exchange_unsupported");
    assert!(error.message.starts_with("views[1].nodes[2]: "));
    assert_eq!(error.offset, None);

    let edits: &[(Edit, &str)] = &[
        (|e| e.id.clone_from(&e.from), "diagram_exchange"),
        (|e| e.to.clone_from(&e.from), "diagram_exchange_unsupported"),
        (
            |e| e.label = "[[bad]]".into(),
            "diagram_exchange_unsupported",
        ),
    ];
    for (edit, code) in edits {
        let mut book = gallery(source)?;
        let view = book.views.get_mut(1).ok_or("missing detail view")?;
        edit(view.edges.get_mut(1).ok_or("missing edge")?);
        let error = refuse(&book)?;
        assert_eq!(error.code, *code);
        assert!(error.message.starts_with("views[1].edges[1]: "));
        assert_eq!(error.offset, None);
    }
    Ok(())
}

#[test]
fn native_consumers_keep_the_absence_marker_as_text() -> Test {
    let config: Config =
        serde_json::from_str(r#"{"format":"regen.diagram-config/1","theme":"critx-ai-2026"}"#)?;
    for (notation, source) in CYCLE {
        let input = import(notation, source)?;
        let bytes = serde_json::to_vec(&input.book)?;
        let html = render_fragment(&bytes, "exchange", None, &LIMITS, &NeverCancel)?;
        assert!(std::str::from_utf8(&html)?.contains('ε'));
        for format in [publication::Format::Tikz, publication::Format::Cetz] {
            let figures = publication::render(&bytes, &config, format, &LIMITS, &NeverCancel)?;
            let figure = figures.first().ok_or("missing figure")?;
            // Native drawings uppercase all edge labels; U+0395 is Greek capital epsilon.
            let source = std::str::from_utf8(&figure.source)?;
            assert!(source.contains('\u{0395}') && source.contains("RESET"));
        }
    }
    Ok(())
}

fn typed_round_trip(input: &Imported, to: Notation) -> Result<String, Box<dyn std::error::Error>> {
    let output = write(to, &input.book, None, &LIMITS, &NeverCancel)?;
    let text = std::str::from_utf8(&output.bytes)?;
    let view = input.book.views.first().ok_or("missing view")?;
    assert_eq!(output.origins.len(), view.nodes.len() + view.edges.len());
    for (kind, id) in view
        .nodes
        .iter()
        .map(|n| ("node", &n.id))
        .chain(view.edges.iter().map(|e| ("edge", &e.id)))
    {
        assert!(span(text, &output.origins, kind, id).is_some_and(|s| !s.is_empty()));
    }
    let restored = import(to, text)?;
    assert_eq!(
        serde_json::to_value(&restored.book)?,
        serde_json::to_value(&input.book)?
    );
    Ok(text.into())
}

#[test]
fn sequence_keeps_message_order_activity_fragments_and_implicit_origins() -> Test {
    use crate::diagram::{FragmentOperator, MessageKind};
    let text = "sequenceDiagram\r\nactor A as André\r\nparticipant B as Queue\r\nA->B: submit\r\nactivate B\r\nB-->-A: received\r\nalt ready\r\nB--)C: notify\r\nelse busy\r\nA->>C: wait\r\nend\r\nloop retry\r\nC-)A: update\r\nend\r\n";
    let input = import(Mermaid, text)?;
    let view = input.book.views.first().ok_or("missing view")?;
    let Layout::Sequence { fragments } = &view.layout else {
        return Err("sequence".into());
    };
    assert_eq!(
        span(text, &input.origins, "node", "A"),
        Some("actor A as André")
    );
    assert_eq!(span(text, &input.origins, "node", "C"), Some("C"));
    assert_eq!(
        span(text, &input.origins, "edge", "edge-1"),
        Some("A->B: submit\r\nactivate B")
    );
    assert_eq!(fragments.len(), 2);
    let branch = fragments.first().ok_or("missing alt")?;
    assert_eq!(branch.operator, FragmentOperator::Alt);
    assert_eq!(
        branch
            .regions
            .iter()
            .map(|r| (r.start_message, r.end_message))
            .collect::<Vec<_>>(),
        [(3, 3), (4, 4)]
    );
    assert!(
        view.edges
            .first()
            .is_some_and(|e| e.activate && e.message_kind == Some(MessageKind::Sync))
    );
    assert!(
        view.edges
            .get(1)
            .is_some_and(|e| e.deactivate && e.message_kind == Some(MessageKind::Return))
    );
    assert_eq!(
        view.edges.last().and_then(|e| e.message_kind),
        Some(MessageKind::Async)
    );
    let plant = typed_round_trip(&input, PlantUml)?;
    assert!(
        plant.contains("actor \"André\" as A")
            && plant.contains("A -> B ++ : submit")
            && plant.contains("B --> A -- : received")
    );
    let mermaid = typed_round_trip(&input, Mermaid)?;
    assert!(mermaid.contains("A->>+B: submit") && mermaid.contains("B-->>-A: received"));
    let implicit = import(
        PlantUml,
        "@startuml\nClient -> Server : ping\nactivate Server\nopt ready\nServer --> Client : pong\ndeactivate Server\nend\n@enduml",
    )?;
    assert!(
        typed_round_trip(&implicit, Mermaid)?.contains("opt ready\nServer-->>-Client: pong\nend")
    );
    Ok(())
}

#[test]
fn entity_cardinalities_reverse_columns_without_reversing_the_verb() -> Test {
    use crate::diagram::DeleteAction;
    for relation in [
        "A ||--o{ B",
        "A ||--|{ B",
        "A ||--|| B",
        "B }o--o{ A",
        "B }o--|| A",
        "B }|--|| A",
    ] {
        let text = format!(
            "erDiagram\n{relation} : owns\nA[\"Dépôt\"] {{ int id PK }}\nB {{\nint id PK\nint a_id FK\ntext code UK\n}}"
        );
        let input = import(Mermaid, &text)?;
        let edge = input
            .book
            .views
            .first()
            .and_then(|v| v.edges.first())
            .ok_or("missing FK")?;
        assert_eq!(edge.relation, Relation::ForeignKey);
        assert_eq!(edge.on_delete, Some(DeleteAction::NoAction));
        assert_eq!((edge.from.as_str(), edge.to.as_str()), ("B", "A"));
        assert_eq!(
            (edge.from_field.as_deref(), edge.to_field.as_deref()),
            (Some("a_id"), Some("id"))
        );
        assert_eq!(
            span(&text, &input.origins, "node", "A"),
            Some("A[\"Dépôt\"] { int id PK }")
        );
        let plant = typed_round_trip(&input, PlantUml)?;
        assert!(plant.contains("* id : int") && plant.contains("a_id : int <<FK>>"));
        assert!(typed_round_trip(&input, Mermaid)?.contains(&format!("{relation} : owns")));
    }
    let source = "erDiagram\nA { int id PK }\nB {\nint id PK\nint a\nint b\nint c\nint d\nint e\nint f\nint g\nint h FK\n}\nB }o--|| A : joins";
    let input = import(Mermaid, source)?;
    let last = input
        .book
        .views
        .first()
        .and_then(|v| v.nodes.last())
        .ok_or("table")?;
    assert!(
        matches!(&last.data,NodeData::Table {visible,columns,..} if columns.len()==9 && visible.len()==8 && visible.iter().any(|s|s=="h"))
    );
    typed_round_trip(&input, PlantUml)?;
    Ok(())
}

#[test]
fn sankey_preserves_csv_tokens_and_ranks_out_of_order_flows() -> Test {
    let text = "sankey\r\n%% totals\r\n\r\n\"Café, \"\"A\"\"\",Sink,1.50e1\r\nSource,\"Café, \"\"A\"\"\",15\r\n";
    let input = import(Mermaid, text)?;
    let view = input.book.views.first().ok_or("missing view")?;
    assert!(matches!(&view.layout,Layout::Sankey { stages,.. } if stages.len()==3));
    let middle = view.nodes.first().ok_or("middle")?;
    assert_eq!(middle.stage.as_deref(), Some("stage-2"));
    assert!(matches!(&middle.data,NodeData::SankeyNode{value_text} if value_text=="15"));
    assert_eq!(
        span(text, &input.origins, "node", &middle.id),
        Some("\"Café, \"\"A\"\"\"")
    );
    assert_eq!(
        span(text, &input.origins, "edge", "edge-1"),
        Some("\"Café, \"\"A\"\"\",Sink,1.50e1")
    );
    assert!(
        typed_round_trip(&input, Mermaid)?
            .starts_with("sankey-beta\n\"Café, \"\"A\"\"\",Sink,1.50e1\n")
    );
    assert!(
        matches!(write(PlantUml,&input.book,None,&LIMITS,&NeverCancel),
        Err(e) if e.code=="diagram_exchange_unsupported" && e.message.contains("--projection topology"))
    );
    let plain = import(Mermaid, "sankey-beta\nSource,Target,7")?;
    let reduced = write_topology(PlantUml, &plain.book, None, &LIMITS, &NeverCancel)?;
    assert!(reduced.omitted.iter().any(|s| s.contains("quantities")));
    assert!(std::str::from_utf8(&reduced.written.bytes)?.contains(" --> "));
    let multiline = import(Mermaid, "sankey-beta\n\"one\r\ntwo\",last,\"2.0\"")?;
    assert!(typed_round_trip(&multiline, Mermaid)?.contains("\"one\ntwo\",last,2.0"));
    Ok(())
}

#[test]
fn typed_subsets_refuse_unsafe_ambiguous_and_over_budget_inputs() -> Test {
    for source in [
        "sequenceDiagram\nA->>B: <script>",
        "sequenceDiagram\n%%{init: true}%%\nA->>B: send",
        "sequenceDiagram\nalt open\nelse closed\nA->>B: send\nend",
        "sequenceDiagram\nloop wait\nopt retry\nA->>B: send\nend\nend",
        "sequenceDiagram\nopt ok\nA->>B: send",
        "sequenceDiagram\nA->>B: send\nactivate A",
        "sequenceDiagram\nA->B: x\nC->D: y\nE->F: z\nF->G: w",
        "erDiagram\nA { int id PK }\nB { int id PK }\nA ||--o{ B : owns",
        "erDiagram\nA { int id PK }\nB {\nint k FK\nint m FK\n}\nA ||--o{ B : owns",
        "erDiagram\nA { int id FK }",
        "erDiagram\nA { int id PK }\n!include external",
        "sankey-beta\nA,B,0",
        "sankey\nA,B,NaN",
        "sankey\nA,B,1e500",
        "sankey\nA,B,1\nB,A,2",
        "sankey\nA,B,2,3",
        "sankey\nA,\"B,1",
        "sankey\nA,<b>,3",
        "sankey\nA,B,1\nB,C,1\nC,D,1\nD,E,1",
    ] {
        let error = refusal(Mermaid, source)?;
        assert!(error.offset.is_some(), "{source}: {error}");
    }
    for source in [
        "@startuml\nparticipant A\n!include x\nA -> B : read\n@enduml",
        "@startuml\nentity A { * id : int }\n!include x\n@enduml",
        "@startuml\nA -> B : hello\n@enduml\nparticipant C",
    ] {
        refusal(PlantUml, source)?;
    }
    for text in [
        "sequenceDiagram\nA->>B: test",
        "erDiagram\nA { int id PK }",
        "sankey\nA,B,1",
    ] {
        let limits = Limits { units: 1, ..LIMITS };
        assert!(read(Mermaid, text.as_bytes(), &limits, &NeverCancel).is_err());
        let input = import(Mermaid, text)?;
        let limits = Limits {
            output_bytes: 4,
            ..LIMITS
        };
        assert!(write(Mermaid, &input.book, None, &limits, &NeverCancel).is_err());
    }
    Ok(())
}
