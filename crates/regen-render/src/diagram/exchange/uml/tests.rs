// SPDX-License-Identifier: Apache-2.0
use crate::diagram::{
    Book, Layout, NodeData, Relation, View, default_palette,
    exchange::{
        Imported,
        Notation::{self, Mermaid, PlantUml},
        Origin, read, write,
    },
};
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use std::{cell::Cell, fmt::Write};

type Test = Result<(), Box<dyn std::error::Error>>;
const LIMITS: Limits = Limits::bounded();
const MERMAID: &str = r#"classDiagram
class api["Render API"] {
  <<interface>>
  + render(ctx: Context) Html
}
class Base {
  <<abstract>>
  # title: String
}
class Page {
  - revision: Int
  ~ locale: Locale
  + save(key: Key, mode: Mode) Result
  + close()
}
class Asset
Page ..|> api
Page --|> Base
Asset "1..*" --* "1" Page : owns
Asset "*" --o "0..1" Page : shares
Page "1" --> "2..4" Asset : links
Page ..> Asset : reads
"#;
const PLANT: &str = r#"@startuml
interface "Render API" as api {
  + render(ctx: Context): Html
}
abstract class Base {
  # title: String
}
class Page {
  - revision: Int
  ~ locale: Locale
  + save(key: Key, mode: Mode): Result
  + close()
}
class Asset
Page ..|> api
Page --|> Base
Asset "1..*" --* "1" Page : owns
Asset "*" --o "0..1" Page : shares
Page "1" --> "2..4" Asset : links
Page ..> Asset : reads
@enduml
"#;

fn import(notation: Notation, source: &str) -> regen_core::Result<Imported> {
    read(notation, source.as_bytes(), &LIMITS, &NeverCancel)
}

fn span<'a>(text: &'a str, origins: &[Origin], kind: &str, id: &str) -> Option<&'a str> {
    let mut matching = origins.iter().filter(|o| o.kind == kind && o.id == id);
    let origin = matching.next()?;
    assert!(matching.next().is_none());
    text.get(origin.start..origin.end)
}

#[test]
fn plain_classes_and_original_multiline_spans() -> Test {
    let block = "class Bird {\r\n  +String name\r\n  +fly()\r\n}";
    let source = format!(
        "%% résumé\r\nclassDiagram\r\nclass Animal\r\n  {block}  \r\n Animal <|-- Bird\r\n Bird ..> Animal : été "
    );
    let Imported { mut book, origins } = import(Mermaid, &source)?;
    assert_eq!(origins.len(), 4);
    assert_eq!(span(&source, &origins, "node", "Bird"), Some(block));
    assert_eq!(
        span(&source, &origins, "edge", "edge-1"),
        Some("Animal <|-- Bird")
    );
    assert_eq!(
        span(&source, &origins, "edge", "edge-2"),
        Some("Bird ..> Animal : été")
    );
    let view = book.views.first_mut().ok_or("missing class view")?;
    view.edges.first_mut().ok_or("missing inheritance")?.id = "extends-animal".into();
    let output = write(PlantUml, &book, None, &LIMITS, &NeverCancel)?;
    let text = std::str::from_utf8(&output.bytes)?;
    assert_eq!(
        span(text, &output.origins, "node", "Bird"),
        Some("class Bird {\n  +name: String\n  +fly()\n}")
    );
    assert_eq!(
        span(text, &output.origins, "edge", "extends-animal"),
        Some("Bird --|> Animal")
    );
    assert_eq!(
        span(text, &output.origins, "edge", "edge-2"),
        Some("Bird ..> Animal : été")
    );
    let simple = import(
        PlantUml,
        "' plain\n@startuml\nabstract class Root\nclass Leaf\nLeaf --|> Root\n@enduml",
    )?;
    assert_eq!(
        write(Mermaid, &simple.book, None, &LIMITS, &NeverCancel)?.bytes,
        b"classDiagram\nclass Root {\n  <<abstract>>\n}\nclass Leaf\nLeaf --|> Root\n"
    );
    Ok(())
}

#[test]
fn class_roles_members_and_each_marked_end_survive_both_notations() -> Test {
    let reverse = PLANT
        .split_once("Page ..|>")
        .ok_or("missing relations")?
        .0
        .to_owned()
        + "api <|.. Page\nBase <|-- Page\nPage \"1\" *-- \"1..*\" Asset : owns\nPage \"0..1\" o-- \"*\" Asset : shares\nAsset \"2..4\" <-- \"1\" Page : links\nAsset <.. Page : reads\n@enduml\n";
    for (notation, source) in [
        (Mermaid, MERMAID),
        (PlantUml, PLANT),
        (PlantUml, reverse.as_str()),
    ] {
        let input = import(notation, source)?;
        let [view] = input.book.views.as_slice() else {
            return Err("expected one view".into());
        };
        assert!(matches!(view.layout, Layout::UmlClass {}));
        let [api, base, page, asset] = view.nodes.as_slice() else {
            return Err("expected four declarations".into());
        };
        assert_eq!(
            (api.id.as_str(), api.label.as_str(), asset.id.as_str()),
            ("api", "Render API", "Asset")
        );
        assert!(
            matches!(&api.data, NodeData::Class { interface: true, is_abstract: false, operations, .. } if operations == &["+ render(ctx: Context): Html"])
        );
        assert!(
            matches!(&base.data, NodeData::Class { interface: false, is_abstract: true, attributes, .. } if attributes == &["# title: String"])
        );
        assert!(
            matches!(&page.data, NodeData::Class { interface: false, is_abstract: false, attributes, operations }
            if attributes == &["- revision: Int", "~ locale: Locale"] && operations == &["+ save(key: Key, mode: Mode): Result", "+ close()"])
        );
        let ends: Vec<_> = view
            .edges
            .iter()
            .map(|edge| {
                let counts = edge
                    .multiplicity
                    .as_ref()
                    .map(|m| (m.from.as_str(), m.to.as_str()));
                (
                    edge.from.as_str(),
                    edge.to.as_str(),
                    edge.relation,
                    counts,
                    edge.label.as_str(),
                )
            })
            .collect();
        assert_eq!(
            ends,
            [
                ("Page", "api", Relation::Realization, None, ""),
                ("Page", "Base", Relation::Inheritance, None, ""),
                (
                    "Asset",
                    "Page",
                    Relation::Composition,
                    Some(("1..*", "1")),
                    "owns"
                ),
                (
                    "Asset",
                    "Page",
                    Relation::Aggregation,
                    Some(("*", "0..1")),
                    "shares"
                ),
                (
                    "Page",
                    "Asset",
                    Relation::Association,
                    Some(("1", "2..4")),
                    "links"
                ),
                ("Page", "Asset", Relation::Dependency, None, "reads"),
            ]
        );
        for (target, expected) in [(Mermaid, MERMAID), (PlantUml, PLANT)] {
            let output = write(target, &input.book, Some("diagram"), &LIMITS, &NeverCancel)?;
            assert_eq!(std::str::from_utf8(&output.bytes)?, expected);
            assert_eq!(output.origins.len(), 10);
            assert_eq!(
                span(expected, &output.origins, "edge", "edge-3"),
                Some("Asset \"1..*\" --* \"1\" Page : owns")
            );
        }
    }
    Ok(())
}

#[test]
fn plantuml_arrows_with_class_keywords_do_not_select_classes() -> Test {
    for statements in [
        "interface --> [*]\n[*] --> interface",
        "[*] --> interface\ninterface --> [*]",
    ] {
        let source = format!("@startuml\n{statements}\n@enduml");
        let input = import(PlantUml, &source)?;
        let view = input.book.views.first().ok_or("missing state view")?;
        assert!(matches!(view.layout, Layout::StateMachine { .. }));
        assert!(
            view.edges
                .iter()
                .any(|e| e.from == "interface" && e.to == "end")
        );
    }
    for id in ["interface", "class"] {
        let source = format!("@startuml\n{id} --> B\n@enduml");
        let error = import(PlantUml, &source)
            .err()
            .ok_or("accepted bare arrow")?;
        assert_eq!(error.code, "diagram_exchange_unsupported");
        assert_eq!(error.offset, Some(10));
        assert!(error.message.contains("ambiguous"));
    }
    Ok(())
}

#[test]
fn literal_punctuation_survives_class_and_relationship_labels() -> Test {
    for label in ["-", "1.", "12.", ". Foo", "1.2"] {
        let mermaid = format!("classDiagram\nclass A[\"{label}\"]\nclass B\nA ..> B : {label}\n");
        let plant =
            format!("@startuml\nclass \"{label}\" as A\nclass B\nA ..> B : {label}\n@enduml\n");
        for (from, source, to, expected) in [
            (Mermaid, &mermaid, PlantUml, &plant),
            (PlantUml, &plant, Mermaid, &mermaid),
        ] {
            let input = import(from, source)?;
            let output = write(to, &input.book, None, &LIMITS, &NeverCancel)?;
            assert_eq!(output.bytes, expected.as_bytes());
        }
    }
    Ok(())
}

#[test]
fn first_invalid_relationship_determines_both_cause_and_offset() -> Test {
    let prefix = "classDiagram\nclass A\nclass B\nA --|> B\n  ";
    let cycle = "B --|> A";
    for (other, reason) in [
        ("A ..|> B", "interface"),
        ("A \"4..2\" --> \"1\" B", "multiplicity"),
    ] {
        for (first, last, cause) in [(cycle, other, "cycle"), (other, cycle, reason)] {
            let source = format!("{prefix}{first}\n{last}");
            let error = import(Mermaid, &source).err().ok_or("accepted bad edges")?;
            assert_eq!(error.code, "diagram_exchange");
            assert_eq!(error.offset, Some(prefix.len() as u64));
            assert!(error.message.contains(cause), "{source}: {error}");
        }
    }
    Ok(())
}

#[test]
fn hidden_characters_are_located_in_original_utf8_bytes() -> Test {
    for hidden in [
        '\r', '\u{ad}', '\u{61c}', '\u{200b}', '\u{200f}', '\u{2028}', '\u{202e}', '\u{2060}',
        '\u{206f}', '\u{feff}',
    ] {
        for (notation, prefix, suffix) in [
            (Mermaid, "classDiagram\r\n\tclass A[\"é", "\"]"),
            (PlantUml, "@startuml\r\n\tclass \"é", "\" as A\r\n@enduml"),
        ] {
            let source = format!("{prefix}{hidden}{suffix}");
            let error = import(notation, &source)
                .err()
                .ok_or("accepted hidden text")?;
            assert_eq!(error.disposition, Disposition::InvalidInput);
            assert_eq!(error.code, "diagram_exchange");
            assert_eq!(error.offset, Some(prefix.len() as u64));
            assert!(error.message.contains("control and directional"));
        }
    }
    Ok(())
}

#[test]
fn mixed_types_commands_and_unrepresentable_relationships_are_located() -> Test {
    for bad in [
        "A --> B",
        "A -- B",
        "A \"1\" --* B",
        "A \"1\" *--> \"*\" B",
        "A \"1\" ..> \"1\" B",
        "A \"0..-1\" --o \"1\" B",
        "A \"4..2\" --o \"1\" B",
        "A \"1\" --* \"4294967296\" B",
        "A ..> A",
        "A ..> Missing",
        "A ..> B : <b>link</b>",
        "A ..> B : _label_",
        "A ..> B : - Foo",
        "A ..> B : 1. Foo",
        "A ..> B : unsafe\\n",
        "A ..> B ..> C",
        "A ..|> B",
        "class A",
        "interface B",
        "class o",
        "class callback",
        "state \"Idle\" as S",
        "!include secret",
        "click A call f()",
        "@startuml",
    ] {
        for (notation, header, end) in [
            (Mermaid, "classDiagram", ""),
            (PlantUml, "@startuml", "\n@enduml"),
        ] {
            let prefix = format!("{header}\nclass A\nclass B\n");
            let source = format!("{prefix}{bad}\nA ..> B{end}");
            let error = import(notation, &source)
                .err()
                .ok_or_else(|| format!("accepted {bad}"))?;
            assert_eq!(error.offset, Some(prefix.len() as u64), "{source}: {error}");
            assert!(matches!(
                error.code,
                "diagram_exchange" | "diagram_exchange_unsupported"
            ));
            assert!(!error.message.contains("secret"));
        }
    }
    assert!(!super::recognizes(Mermaid, b"sequenceDiagram\nA->>B: ping"));
    for (notation, source) in [
        (Mermaid, "classDiagram\nA->>B: ping"),
        (PlantUml, "@startuml\nA --> B\n@enduml"),
        (
            PlantUml,
            "@startuml\nclass A\n@enduml\n@startuml\nclass B\n@enduml",
        ),
        (
            PlantUml,
            "@startuml\ninterface Shape\nclass Square\nSquare --|> Shape\n@enduml",
        ),
        (
            PlantUml,
            "@startuml\nclass A\nclass B\nA --|> B\nB --|> A\n@enduml",
        ),
        (PlantUml, "@startuml\nclass A"),
        (Mermaid, "classDiagram\nclass A {\n+id: Key"),
        (Mermaid, "%%{init: {}}%%\nclassDiagram\nclass A"),
        (Mermaid, "classDiagram\nclass A[\"<u>A</u>\"]"),
        (
            Mermaid,
            "classDiagram\nclass A {\n<<interface>>\n<<abstract>>\n}",
        ),
        (Mermaid, "classDiagram\nclass A {\n+run(): Type\n}"),
        (Mermaid, "classDiagram\nclass A {\n+id: Int\n-id: Text\n}"),
        (Mermaid, "classDiagram\nclass A {\n+run(a: X) Result$\n}"),
        (PlantUml, "@startuml\nclass A {\n+ f(): %date()\n}\n@enduml"),
    ] {
        let error = import(notation, source)
            .err()
            .ok_or_else(|| format!("accepted {source}"))?;
        assert!(error.offset.is_some());
        assert!(matches!(
            error.disposition,
            Disposition::InvalidInput | Disposition::Unsupported
        ));
    }
    Ok(())
}

fn refused(book: &Book) {
    for target in [Mermaid, PlantUml] {
        assert!(
            matches!(write(target, book, None, &LIMITS, &NeverCancel), Err(e) if e.disposition == Disposition::Unsupported && e.offset.is_none())
        );
    }
}

#[test]
fn metadata_and_compartments_cannot_disappear_in_text() -> Test {
    let changes: &[fn(&mut View)] = &[
        |v| v.notes.push("details".into()),
        |v| {
            if let Some(n) = v.nodes.first_mut() {
                n.focal = true;
            }
        },
        |v| {
            if let Some(n) = v.nodes.first_mut() {
                n.metadata.assignments.push("team".into());
            }
        },
        |v| {
            if let Some(n) = v.nodes.first_mut() {
                n.technical = "rev".into();
            }
        },
        |v| {
            if let Some(NodeData::Class { is_abstract, .. }) =
                v.nodes.first_mut().map(|n| &mut n.data)
            {
                *is_abstract = true;
            }
        },
        |v| {
            if let Some(NodeData::Class { attributes, .. }) =
                v.nodes.first_mut().map(|n| &mut n.data)
            {
                attributes.push("+ method(): Int".into());
            }
        },
        |v| {
            if let Some(e) = v.edges.first_mut() {
                e.description = "detail".into();
            }
        },
        |v| {
            if let Some(e) = v.edges.first_mut() {
                e.metadata.layer = Some("layer".into());
            }
        },
        |v| {
            if let Some(e) = v.edges.first_mut() {
                e.label = "[[URL]]".into();
            }
        },
    ];
    for change in changes {
        let mut book = import(Mermaid, MERMAID)?.book;
        change(book.views.first_mut().ok_or("missing view")?);
        refused(&book);
    }
    let mut book = import(Mermaid, MERMAID)?.book;
    book.palette = Some(default_palette().clone());
    refused(&book);
    Ok(())
}

#[test]
fn select_a_class_view_without_skipping_validation_of_the_others() -> Test {
    let mut book = import(Mermaid, "graph TB\nA --> B")?.book;
    let mut classes = import(Mermaid, MERMAID)?
        .book
        .views
        .pop()
        .ok_or("missing class view")?;
    classes.id = "details".into();
    book.views.push(classes);
    let select = |book: &Book, view| write(PlantUml, book, view, &LIMITS, &NeverCancel);
    for choice in [None, Some("unknown")] {
        assert!(matches!(select(&book, choice), Err(e) if e.code == "diagram_exchange"));
    }
    assert_eq!(select(&book, Some("details"))?.bytes, PLANT.as_bytes());
    assert!(
        select(&book, Some("diagram"))?
            .bytes
            .ends_with(b"A --> B\n@enduml\n")
    );
    book.views.first_mut().ok_or("missing graph")?.nodes.clear();
    assert!(matches!(select(&book, Some("details")), Err(e) if e.code == "diagram_render"));
    Ok(())
}

struct Stop(Cell<usize>);
impl Cancellation for Stop {
    fn is_cancelled(&self) -> bool {
        let n = self.0.get();
        self.0.set(n.saturating_sub(1));
        n == 0
    }
}

#[test]
fn inclusive_class_budgets_and_cancellation_stop_both_paths() -> Test {
    let mut fields = String::new();
    for i in 0..16 {
        writeln!(fields, "+f{i}: Type")?;
    }
    let full = format!(
        "classDiagram\nclass A {{\n{fields}}}\nclass B\nclass C\nclass D\nclass E\nclass F\nclass G\n{}",
        "A ..> B\n".repeat(8)
    );
    let wide = format!("classDiagram\nclass A {{\n+x: {}\n}}", "T".repeat(156));
    let lines = format!("classDiagram\nclass A\n{}", "\n".repeat(4094));
    let padded = format!("classDiagram\n{}class A\r\n", " ".repeat(4089));
    for (valid, extra) in [
        (&full, format!("{full}class H")),
        (&full, format!("{full}B ..> C")),
        (&full, full.replace('}', "+extra: Type\n}")),
        (&wide, wide.replace("+x", "+xx")),
        (&lines, format!("{lines}\n")),
        (&padded, padded.replace("class A", " class A")),
    ] {
        let input = import(Mermaid, valid)?;
        let output = write(PlantUml, &input.book, None, &LIMITS, &NeverCancel)?;
        assert_eq!(output.origins.len(), input.origins.len());
        assert!(
            matches!(import(Mermaid, &extra), Err(e) if e.disposition == Disposition::LimitExceeded && e.offset.is_some())
        );
    }
    let input = import(Mermaid, MERMAID)?;
    let limits = Limits {
        units: 16,
        dag_nodes: 4,
        dag_edges: 6,
        output_bytes: PLANT.len() as u64,
        ..LIMITS
    };
    let export = |limits: &Limits| write(PlantUml, &input.book, None, limits, &NeverCancel);
    assert_eq!(export(&limits)?.bytes, PLANT.as_bytes());
    for smaller in [
        Limits {
            units: 15,
            ..limits
        },
        Limits {
            dag_nodes: 3,
            ..limits
        },
        Limits {
            dag_edges: 5,
            ..limits
        },
    ] {
        assert!(
            matches!(read(Mermaid, MERMAID.as_bytes(), &smaller, &NeverCancel), Err(e) if e.code == "limit_exceeded")
        );
        assert!(matches!(export(&smaller), Err(e) if e.code == "limit_exceeded"));
    }
    assert!(
        matches!(export(&Limits { output_bytes: limits.output_bytes - 1, ..limits }), Err(e) if e.message.contains("output_bytes"))
    );
    assert!(
        matches!(read(Mermaid, MERMAID.as_bytes(), &LIMITS, &Stop(Cell::new(4))), Err(e) if e.disposition == Disposition::Cancelled)
    );
    assert!(
        matches!(write(PlantUml, &input.book, None, &LIMITS, &Stop(Cell::new(5))), Err(e) if e.disposition == Disposition::Cancelled)
    );
    Ok(())
}
