// SPDX-License-Identifier: Apache-2.0
use super::{Budget, ImageFormat, MIB, render_images, svg::charge_line};
use crate::{
    diagram::{
        Appearance, Background, Config,
        canvas::DrawMode,
        decode, default_palette, draw,
        exchange::{self, Notation},
        palette::Design,
        publication::{self, Figure, Format, frame::attr},
        render_fragment,
        text::Text,
    },
    html::{DomNode, NodeValue, drawing_tree},
};
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use std::{cell::Cell, collections::BTreeSet, error::Error, fs, path::Path};

type Test = Result<(), Box<dyn Error>>;
const LINKED: &[u8] = include_bytes!("../../../../../../examples/diagrams/graph/architecture.json");
const DELTA: &[u8] =
    include_bytes!("../../../../../../examples/diagrams/spatial/architecture-delta.json");
const FORMATS: &[ImageFormat] = &[
    ImageFormat::Svg,
    #[cfg(feature = "diagram-png")]
    ImageFormat::Png,
];

fn config() -> Config {
    Config {
        format: "regen.diagram-config/1".into(),
        theme: "critx-ai-2026".into(),
        appearance: Appearance::System,
        background: Background::Transparent,
        view: None,
        palette: None,
    }
}

fn single(label: &str) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::json!({
        "format":"regen.diagram/1", "id":"sheet", "title":"Labels", "description":"Native drawing.",
        "root":"fig.1:v/main", "views":[{
            "id":"fig.1:v/main", "title":"</title><script>alert(1)</script>",
            "description":"<image href='file:///not-a-resource'/> & labels", "size":"doc_inline",
            "layout":{"kind":"architecture"}, "nodes":[{"id":"sensor", "label":label}]
        }]
    }))
}

fn one(bytes: &[u8], cfg: &Config, format: ImageFormat) -> Result<Figure, Box<dyn Error>> {
    let mut figures = render_images(bytes, cfg, format, &Limits::bounded(), &NeverCancel)?;
    assert_eq!(figures.len(), 1);
    figures.pop().ok_or_else(|| "missing image".into())
}

// Only positioned tspans start a new line. A font change within a line
// must preserve every character in order, including intervening spaces.
fn line(dom: &DomNode) -> String {
    let mut result = String::new();
    for child in &dom.children {
        match &child.value {
            NodeValue::Text { text } => result.push_str(text),
            NodeValue::Element { local, .. } if local == "tspan" && attr(child, "x").is_empty() => {
                result.push_str(&line(child));
            }
            _ => (),
        }
    }
    result
}

// Compare actual primitives (including turns, transforms and individual lines),
// not just a count of endpoints or a second layout of the graph's topology.
fn geometry<'a>(dom: &'a DomNode, trace: &mut Vec<(Vec<&'a str>, String)>) {
    if let NodeValue::Element { local, .. } = &dom.value {
        let tag = local.as_str();
        if tag == "defs" || (tag == "tspan" && attr(dom, "x").is_empty()) {
            return;
        }
        if tag == "g" && !attr(dom, "transform").is_empty() {
            trace.push((vec![tag, attr(dom, "transform")], String::new()));
        }
        if matches!(
            tag,
            "rect" | "path" | "ellipse" | "line" | "circle" | "text" | "tspan"
        ) && attr(dom, "width") != "100%"
        {
            let mut item = vec![tag];
            for k in [
                "x",
                "y",
                "width",
                "height",
                "cx",
                "cy",
                "r",
                "rx",
                "ry",
                "x1",
                "y1",
                "x2",
                "y2",
                "d",
                "text-anchor",
            ] {
                item.push(attr(dom, k));
            }
            for k in ["marker-start", "marker-end"] {
                item.push(if attr(dom, k).is_empty() {
                    "plain"
                } else {
                    "marked"
                });
            }
            trace.push((item, line(dom)));
        }
    }
    for child in &dom.children {
        geometry(child, trace);
    }
}

#[test]
fn gallery_retains_native_shapes_text_and_routes_in_every_layout() -> Test {
    let limits = Limits::bounded();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/diagrams");
    let mut layouts = BTreeSet::new();
    for dir in ["graph", "structured", "spatial"] {
        for entry in fs::read_dir(root.join(dir))? {
            let bytes = fs::read(entry?.path())?;
            let book = decode(&bytes, &limits, &NeverCancel)?;
            let images = render_images(&bytes, &config(), ImageFormat::Svg, &limits, &NeverCancel)?;
            assert_eq!(images.len(), book.views.len());
            #[cfg(feature = "diagram-png")]
            let pngs = render_images(&bytes, &config(), ImageFormat::Png, &limits, &NeverCancel)?;
            for (image, view) in images.iter().zip(&book.views) {
                layouts.insert(view.layout.kind());
                let svg = std::str::from_utf8(&image.source)?;
                assert!(!svg.contains(r#"<rect width="100%""#), "{}", view.id);
                for forbidden in [
                    "<script",
                    "<a ",
                    "<foreignObject",
                    "<image",
                    "data-rgd-",
                    "var(--",
                    "context-stroke",
                    "@import",
                ] {
                    assert!(!svg.contains(forbidden), "{}: {forbidden}", view.id);
                }
                let native = draw(view, &view.id, &limits, &NeverCancel, DrawMode::INTERACTIVE)?;
                let original = drawing_tree(&native.svg, &limits, &NeverCancel)?;
                let standalone = drawing_tree(&image.source, &limits, &NeverCancel)?;
                let (mut expected, mut actual) = (Vec::new(), Vec::new());
                geometry(&original, &mut expected);
                geometry(&standalone, &mut actual);
                assert_eq!(actual, expected, "{}", view.id);
                let w = native.geometry.get("width").ok_or("missing native width")?;
                let h = native
                    .geometry
                    .get("height")
                    .ok_or("missing native height")?;
                assert!(svg.contains(&format!(r#"viewBox="0 0 {w} {h}""#)));
                #[cfg(feature = "diagram-png")]
                {
                    let png = pngs
                        .iter()
                        .find(|p| p.directory == image.directory)
                        .ok_or("missing PNG")?;
                    let (info, rgba) = decoded(&png.source)?;
                    assert_eq!(
                        (w.as_u64(), h.as_u64()),
                        (Some(u64::from(info.width)), Some(u64::from(info.height)))
                    );
                    let pixels = rgba.as_chunks::<4>().0;
                    assert_eq!(pixels.first(), Some(&[0; 4]), "{}", view.id);
                    assert!(
                        pixels.iter().filter(|[_, _, _, a]| *a == 255).count() > 1000,
                        "{}: blank image",
                        view.id
                    );
                }
            }
        }
    }
    assert_eq!(layouts.len(), 24);
    Ok(())
}

#[test]
fn standalone_text_is_inert_and_colors_are_resolved_without_a_reader() -> Test {
    let bytes = single("Café & <A> \"test\"")?;
    let mut cfg = config();
    let figure = one(&bytes, &cfg, ImageFormat::Svg)?;
    assert_eq!(figure.directory, "view-1-figQ2E1Q3AvQ2Fmain");
    let svg = std::str::from_utf8(&figure.source)?;
    assert!(svg.contains("&lt;/title&gt;&lt;script&gt;") && svg.contains("&lt;image href="));
    assert!(!svg.contains("<script") && !svg.contains("<image"));
    assert!(svg.contains("Café &amp; &lt;A&gt; \"test\"</text>"));
    assert!(svg.contains("url(data:font/woff2;base64,") && svg.contains("SIL OPEN FONT LICENSE"));
    assert!(!svg.contains(r#"<rect width="100%""#));
    cfg.appearance = Appearance::Light;
    assert_eq!(one(&bytes, &cfg, ImageFormat::Svg)?.source, figure.source);
    let mut selected = default_palette().clone();
    selected.design = Design::Literal {
        colors: vec!["#780012".into()],
    };
    cfg.palette = Some(selected);
    let colored = one(&bytes, &cfg, ImageFormat::Svg)?;
    assert!(std::str::from_utf8(&colored.source)?.contains("stroke=\"#780012\""));
    cfg.appearance = Appearance::Dark;
    let dark = one(&bytes, &cfg, ImageFormat::Svg)?;
    let dark = std::str::from_utf8(&dark.source)?;
    assert!(!dark.contains(r#"<rect width="100%""#));
    assert!(!dark.contains("stroke=\"#780012\""));
    Ok(())
}

#[test]
fn only_missing_runs_change_family_and_keep_the_weight_of_the_line() -> Test {
    fn find<'a>(node: &'a DomNode, label: &str) -> Option<&'a DomNode> {
        if matches!(&node.value, NodeValue::Element { local, .. } if local == "text" || local == "tspan")
            && line(node) == label
        {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, label))
    }
    let bytes = single("Alarm сигнал")?;
    for (input, label, family, weight, missing, fallback) in [
        (
            bytes.as_slice(),
            "Alarm сигнал",
            "'Space Grotesk'",
            "600",
            "сигнал",
            "'Exo 2'",
        ),
        (
            DELTA,
            "CHANGED api: version v1 → v2;",
            "'Exo 2'",
            "400",
            "→",
            "'Space Grotesk'",
        ),
    ] {
        let svg = one(input, &config(), ImageFormat::Svg)?;
        let dom = drawing_tree(&svg.source, &Limits::bounded(), &NeverCancel)?;
        let parent = find(&dom, label).ok_or("missing line")?;
        assert_eq!(attr(parent, "font-family"), family);
        assert_eq!(attr(parent, "font-weight"), weight);
        let run = find(parent, missing).ok_or("missing fallback run")?;
        assert_eq!(attr(run, "font-family"), fallback);
        assert_eq!(attr(run, "font-weight"), weight);
        assert!(attr(run, "x").is_empty() && attr(run, "y").is_empty());
    }
    #[cfg(feature = "diagram-png")]
    {
        let png = one(&bytes, &config(), ImageFormat::Png)?;
        let other = one(&single("Alarm сигнол")?, &config(), ImageFormat::Png)?;
        assert!(decoded(&png.source)?.1 != decoded(&other.source)?.1);
    }
    Ok(())
}

#[cfg(feature = "diagram-png")]
#[test]
fn shaped_glyphs_keep_the_role_weight_even_if_another_face_covers_the_line() -> Test {
    use super::{
        fonts::{Coverage, Face, Used},
        raster,
    };
    use resvg::usvg;

    // Both families are present at both weights in this scene. The full
    // regular Exo face could cover the heading and semibold Space the prose.
    let fonts = Coverage::load()?;
    let mut used = Used::new();
    let mut out = Text::new(MIB);
    out.raw(r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="80">"#)?;
    let lines = [
        (Face::Name, "Alarm сигнал", 600),
        (Face::Prose, "a → b", 400),
    ];
    for (face, label, _) in lines {
        out.raw("<text")?;
        face.style(face, &mut out)?;
        out.raw(">")?;
        fonts.line(face, label, &mut used, &mut out)?;
        out.raw("</text>")?;
    }
    out.raw("</svg>")?;
    let tree = raster::shape(&out.finish(), used, &NeverCancel)?;
    assert_eq!(tree.root().children().len(), lines.len());
    for (node, (_, label, weight)) in tree.root().children().iter().zip(lines) {
        let usvg::Node::Text(text) = node else {
            return Err("missing shaped text".into());
        };
        let mut actual = String::new();
        for glyph in text
            .layouted()
            .iter()
            .flat_map(|span| &span.positioned_glyphs)
        {
            let face = tree.fontdb().face(glyph.font).ok_or("missing glyph face")?;
            assert_eq!(face.weight.0, weight, "{label}: {}", glyph.text);
            assert_ne!(glyph.id.0, 0);
            actual.push_str(&glyph.text);
        }
        assert_eq!(actual, label);
    }
    Ok(())
}

#[test]
fn blank_optional_values_do_not_create_empty_glyph_runs() -> Test {
    fn visible(node: &DomNode) {
        if matches!(&node.value, NodeValue::Element { local, .. } if local == "text" || local == "tspan")
            && !attr(node, "x").is_empty()
        {
            assert!(
                line(node)
                    .chars()
                    .any(|c| !c.is_whitespace() && c != '\u{ad}')
            );
        }
        for child in &node.children {
            visible(child);
        }
    }
    for (source, fields) in [
        (
            LINKED,
            [
                "/views/0/nodes/0/technical",
                "/views/0/edges/0/label",
                "/views/0/edges/1/label",
                "/views/0/edges/2/label",
            ],
        ),
        (
            DELTA,
            [
                "/views/0/nodes/1/data/before/version",
                "/views/0/nodes/1/data/after/version",
                "/views/0/edges/0/before/label",
                "/views/0/edges/0/after/label",
            ],
        ),
    ] {
        let mut book: serde_json::Value = serde_json::from_slice(source)?;
        for (path, blank) in
            fields
                .into_iter()
                .zip([" \t\n", "\u{a0}", "\u{2000}\u{200a}", "\u{ad}"])
        {
            let (parent, key) = path.rsplit_once('/').ok_or("missing field name")?;
            book.pointer_mut(parent).ok_or("missing field parent")?[key] = blank.into();
        }
        let bytes = serde_json::to_vec(&book)?;
        let mut cfg = config();
        cfg.view = Some(
            book.get("root")
                .and_then(serde_json::Value::as_str)
                .ok_or("missing root")?
                .into(),
        );
        let svg = one(&bytes, &cfg, ImageFormat::Svg)?;
        visible(&drawing_tree(
            &svg.source,
            &Limits::bounded(),
            &NeverCancel,
        )?);
        #[cfg(feature = "diagram-png")]
        {
            let png = one(&bytes, &cfg, ImageFormat::Png)?;
            let (info, _) = decoded(&png.source)?;
            assert!(
                std::str::from_utf8(&svg.source)?
                    .contains(&format!("viewBox=\"0 0 {} {}\"", info.width, info.height))
            );
        }
    }
    Ok(())
}

#[test]
fn narrow_flags_keep_visible_names_and_ranges_on_both_row_sizes() -> Test {
    for bits in [8, 32] {
        let bytes = serde_json::to_vec(&serde_json::json!({
            "format":"regen.diagram/1","id":"header","title":"Header","description":"Protocol fields.",
            "root":"flags","views":[{"id":"flags","title":"Flags","description":"Protocol fields.",
            "size":"fit","layout":{"kind":"packet_structure","bits_per_row":bits},
            "nodes":[
                {"id":"v","label":"V","data":{"kind":"bit_field","bit_offset":0,"bit_width":1}},
                {"id":"mode","label":"Mode","data":{"kind":"bit_field","bit_offset":1,"bit_width":2}},
                {"id":"rest","label":"Reserved","data":{"kind":"bit_field","bit_offset":3,"bit_width":bits-3}}]}]
        }))?;
        let svg = one(&bytes, &config(), ImageFormat::Svg)?;
        let dom = drawing_tree(&svg.source, &Limits::bounded(), &NeverCancel)?;
        let mut trace = Vec::new();
        geometry(&dom, &mut trace);
        for label in ["V", "Mode", "0–0 / 1b", "1–2 / 2b"] {
            assert_eq!(
                trace.iter().filter(|(_, s)| s == label).count(),
                1,
                "{bits} bits: {label}"
            );
        }
    }
    Ok(())
}

#[test]
fn flow_columns_share_one_pitch_from_two_to_four_stages() -> Test {
    let limits = Limits::bounded();
    let mut source = String::from("sankey-beta\nRequirements,Mapped,12");
    for extra in ["", "\nMapped,Implemented,12", "\nImplemented,Verified,12"] {
        source.push_str(extra);
        let input = exchange::read(Notation::Mermaid, source.as_bytes(), &limits, &NeverCancel)?;
        let [view] = input.book.views.as_slice() else {
            return Err("missing flow view".into());
        };
        let drawing = draw(view, "flows", &limits, &NeverCancel, DrawMode::INTERACTIVE)?;
        let columns = drawing
            .geometry
            .get("nodes")
            .and_then(serde_json::Value::as_array)
            .ok_or("missing flow bars")?
            .iter()
            .map(|n| {
                n.pointer("/bounds/x")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or("missing bar position")
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(columns.len(), source.lines().count());
        assert!(columns.array_windows().all(|[left, right]| left < right));
        assert!(
            columns
                .array_windows()
                .all(|[left, mid, right]| mid - left == right - mid)
        );
        let bytes = serde_json::to_vec(&input.book)?;
        for appearance in [Appearance::Light, Appearance::Dark] {
            let svg = one(
                &bytes,
                &Config {
                    appearance,
                    ..config()
                },
                ImageFormat::Svg,
            )?;
            assert_eq!(
                std::str::from_utf8(&svg.source)?
                    .matches(">12</text>")
                    .count(),
                columns.len()
            );
        }
    }
    Ok(())
}

#[test]
fn technical_labels_keep_case_punctuation_and_units() -> Test {
    let source = serde_json::to_vec(&serde_json::json!({
        "format":"regen.diagram/1","id":"types","title":"Inventory","description":"Protocol trace.",
        "root":"wire","views":[{"id":"wire","title":"Wire format","description":"Protocol trace.",
        "size":"fit","layout":{"kind":"architecture"},
        "nodes":[
            {"id":"source","label":"critx.inventory/1","technical":"sha256:4a8f…"},
            {"id":"field","label":"packet::header_id","technical":"[31:16]"},
            {"id":"host","label":"service-01","technical":"127.0.0.1:8244"}],
        "edges":[{"id":"read","from":"source","to":"field","label":"--from"},
                 {"id":"wait","from":"field","to":"host","label":"µs/ms"}]}]
    }))?;
    let svg = one(&source, &config(), ImageFormat::Svg)?;
    let dom = drawing_tree(&svg.source, &Limits::bounded(), &NeverCancel)?;
    let mut trace = Vec::new();
    geometry(&dom, &mut trace);
    for label in [
        "critx.inventory/1",
        "sha256:4a8f…",
        "packet::header_id",
        "[31:16]",
        "service-01",
        "127.0.0.1:8244",
        "--from",
        "µs/ms",
    ] {
        assert!(
            trace.iter().any(|(_, text)| text == label),
            "missing {label}"
        );
    }
    Ok(())
}

#[test]
fn plantuml_absent_event_survives_every_native_render_target() -> Test {
    let source = b"@startuml\n[*] --> Idle\nIdle --> [*] : done\n@enduml\n";
    let limits = Limits::bounded();
    let input = exchange::read(Notation::PlantUml, source, &limits, &NeverCancel)?;
    let bytes = serde_json::to_vec(&input.book)?;
    let html = render_fragment(&bytes, "cycle", None, &limits, &NeverCancel)?;
    let html = std::str::from_utf8(&html)?;
    assert!(html.contains(">ε</text>") && html.contains(">done</text>"));
    for appearance in [Appearance::Light, Appearance::Dark] {
        let cfg = Config {
            appearance,
            ..config()
        };
        for format in [Format::Tikz, Format::Cetz] {
            let figures = publication::render(&bytes, &cfg, format, &limits, &NeverCancel)?;
            let [figure] = figures.as_slice() else {
                return Err("expected one state view".into());
            };
            let text = std::str::from_utf8(&figure.source)?;
            assert!(text.contains('ε') && text.contains("done") && text.contains("Idle"));
        }
        let svg = one(&bytes, &cfg, ImageFormat::Svg)?;
        let dom = drawing_tree(&svg.source, &limits, &NeverCancel)?;
        let mut trace = Vec::new();
        geometry(&dom, &mut trace);
        for expected in ["Idle", "ε", "done"] {
            assert_eq!(trace.iter().filter(|(_, s)| s == expected).count(), 1);
        }
        #[cfg(feature = "diagram-png")]
        {
            // Lambda has the same advance and changes only the first event.
            // A missing outline or a common replacement glyph would fail here.
            let alternate = exchange::read(
                Notation::PlantUml,
                "@startuml\n[*] --> Idle : λ\nIdle --> [*] : done\n@enduml\n".as_bytes(),
                &limits,
                &NeverCancel,
            )?;
            let other = serde_json::to_vec(&alternate.book)?;
            let (info, pixels) = decoded(&one(&bytes, &cfg, ImageFormat::Png)?.source)?;
            let second = one(&other, &cfg, ImageFormat::Png)?;
            let [x, y] = position(&trace, "ε")?;
            assert!(
                changed_pixels(&info, &pixels, &second, x - 8.0..x + 8.0, y - 12.0..y + 3.0)? > 5
            );
        }
    }
    Ok(())
}

#[test]
fn greek_labels_keep_both_cases_and_refuse_missing_glyphs() -> Test {
    for label in ["ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ", "αβγδεζηθικλμνξοπρςστυφχψω"]
    {
        let source = single(label)?;
        let svg = one(&source, &config(), ImageFormat::Svg)?;
        let dom = drawing_tree(&svg.source, &Limits::bounded(), &NeverCancel)?;
        let mut trace = Vec::new();
        geometry(&dom, &mut trace);
        assert!(trace.iter().any(|(_, s)| s == label));
        #[cfg(feature = "diagram-png")]
        {
            let [x, y] = position(&trace, label)?;
            let (info, pixels) = decoded(&one(&source, &config(), ImageFormat::Png)?.source)?;
            let mut ink = 0;
            for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let i = u32::try_from(i)?;
                if (x..x + 150.0).contains(&f64::from(i % info.width))
                    && (y - 10.0..y).contains(&f64::from(i / info.width))
                    && matches!(p, [0..=140, 0..=140, 0..=140, 255])
                {
                    ink += 1;
                }
            }
            assert!(ink > 100, "missing Greek glyphs");
        }
    }
    for &format in FORMATS {
        let error = render_images(
            &single("ε一")?,
            &config(),
            format,
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or("accepted an absent glyph")?;
        assert!(error.message.contains("U+4E00"));
    }
    Ok(())
}

struct Stop(Cell<usize>, usize);
impl Cancellation for Stop {
    fn is_cancelled(&self) -> bool {
        let n = self.0.get();
        self.0.set(n + 1);
        n >= self.1
    }
}

#[test]
fn selection_reuses_the_original_ordinal_and_total_limits_are_inclusive() -> Test {
    for &format in FORMATS {
        let mut cfg = config();
        let mut limits = Limits::bounded();
        let polls = Stop(Cell::new(0), usize::MAX);
        let all = render_images(LINKED, &cfg, format, &limits, &polls)?;
        let [first, child] = all.as_slice() else {
            return Err("expected both views".into());
        };
        assert_eq!(first.directory, "view-1-overview");
        assert_eq!(child.directory, "view-2-monitor-detail");
        for threshold in [0, polls.0.get().saturating_sub(3)] {
            let stopped = Stop(Cell::new(0), threshold);
            let result = render_images(LINKED, &cfg, format, &limits, &stopped);
            assert_eq!(
                result.err().ok_or("returned cancelled images")?.disposition,
                Disposition::Cancelled
            );
        }
        limits.output_bytes = (first.source.len() + child.source.len()) as u64;
        let repeat = render_images(LINKED, &cfg, format, &limits, &NeverCancel)?;
        assert!(
            all.iter()
                .map(|f| &f.source)
                .eq(repeat.iter().map(|f| &f.source))
        );
        limits.output_bytes -= 1;
        let result = render_images(LINKED, &cfg, format, &limits, &NeverCancel);
        let error = result.err().ok_or("accepted partial set")?;
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert!(error.message.contains("raise output_bytes"));
        assert!(!error.message.contains("memory_bytes"));
        assert!(
            error.message.contains(&format!(
                "observed {}, allowed {}",
                child.source.len(),
                child.source.len() - 1
            )),
            "{error}"
        );
        limits.outputs = 1;
        limits.output_bytes += 1;
        let result = render_images(LINKED, &cfg, format, &limits, &NeverCancel);
        assert_eq!(
            result.err().ok_or("exceeded image count")?.disposition,
            Disposition::LimitExceeded
        );
        cfg.view = Some("monitor-detail".into());
        let selected = render_images(LINKED, &cfg, format, &limits, &NeverCancel)?;
        let [only] = selected.as_slice() else {
            return Err("expected selected child".into());
        };
        assert_eq!(
            (&only.directory, &only.source),
            (&child.directory, &child.source)
        );
    }
    Ok(())
}

#[test]
fn fixed_text_limits_report_the_scope_and_the_first_excess() -> Test {
    let (mut view, mut left) = (0, 131_072);
    charge_line(512, &mut view, &mut left)?;
    let line = charge_line(513, &mut view, &mut left)
        .err()
        .ok_or("oversized line")?;
    for _ in 1..32 {
        charge_line(512, &mut view, &mut left)?;
    }
    let page = charge_line(1, &mut view, &mut left)
        .err()
        .ok_or("oversized scene")?;
    for _ in 1..8 {
        view = 0;
        for _ in 0..32 {
            charge_line(512, &mut view, &mut left)?;
        }
    }
    view = 0;
    let total = charge_line(1, &mut view, &mut left)
        .err()
        .ok_or("oversized set")?;
    for (error, observed, bound) in [
        (line, "513 scalars", "512 per line"),
        (page, "16385 scalars", "16384 per view"),
        (total, "131073 scalars", "131072 per call"),
    ] {
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert!(error.message.contains(observed) && error.message.contains(bound));
        assert!(!error.to_string().contains("raise"));
    }
    Ok(())
}

#[test]
fn byte_refusals_name_only_the_effective_bound() -> Test {
    let mut limits = Limits::bounded();
    limits.output_bytes = MIB;
    limits.memory_bytes = 32 * MIB;
    let mut budget = Budget::new(&limits);
    for (remaining, expected, scope) in [(32 * MIB, MIB, "per view"), (27, 27, "per call")] {
        budget.scenes = remaining;
        let bound = budget.scene_limit(limits.memory_bytes, true);
        let mut out = Text::bounded(bound.maximum, bound.description);
        out.raw(&"a".repeat(usize::try_from(expected)?))?;
        let error = out.raw("b").err().ok_or("exceeded fixed scene limit")?;
        assert!(error.message.contains(scope) && !error.to_string().contains("raise"));
        assert!(
            error
                .message
                .contains(&format!("observed {}, allowed {expected}", expected + 1))
        );
    }
    let bytes = single("Pressure")?;
    for &format in FORMATS {
        let small = Limits {
            output_bytes: 1,
            ..limits
        };
        let error = render_images(&bytes, &config(), format, &small, &NeverCancel)
            .err()
            .ok_or("accepted an incomplete header")?;
        assert!(error.message.contains("observed") && error.message.contains("allowed 1"));
        assert!(
            error.message.contains("raise output_bytes") && !error.message.contains("memory_bytes")
        );
    }
    let svg = one(&bytes, &config(), ImageFormat::Svg)?;
    let len = svg.source.len() as u64;
    let opaque = Config {
        background: Background::Paper,
        ..config()
    };
    let capped = Limits {
        output_bytes: len,
        ..limits
    };
    let error = render_images(&bytes, &opaque, ImageFormat::Svg, &capped, &NeverCancel)
        .err()
        .ok_or("paper exceeded the transparent image budget")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(error.message.contains("raise output_bytes"));
    limits.memory_bytes = 32 * len;
    let exact = render_images(&bytes, &config(), ImageFormat::Svg, &limits, &NeverCancel)?;
    assert_eq!(exact.first().map(|f| &f.source), Some(&svg.source));
    limits.memory_bytes -= 1;
    let tied = Limits {
        output_bytes: len - 1,
        ..limits
    };
    let both = render_images(&bytes, &config(), ImageFormat::Svg, &tied, &NeverCancel)
        .err()
        .ok_or("exceeded tied limits")?;
    assert!(both.message.contains("memory_bytes") && both.message.contains("output_bytes"));
    let error = render_images(&bytes, &config(), ImageFormat::Svg, &limits, &NeverCancel)
        .err()
        .ok_or("exceeded memory allowance")?;
    assert!(
        error.message.contains("raise memory_bytes") && !error.message.contains("output_bytes")
    );
    assert!(
        error
            .message
            .contains(&format!("observed {len}, allowed {}", len - 1))
    );
    Ok(())
}

#[test]
fn malformed_sources_unsupported_text_and_invalid_selections_fail_closed() -> Test {
    for &format in FORMATS {
        let mut cfg = config();
        let refuse = |bytes: &[u8], cfg: &Config| {
            render_images(bytes, cfg, format, &Limits::bounded(), &NeverCancel)
                .err()
                .map(|e| e.disposition)
        };
        for input in [
            b"{".as_slice(),
            &single("not XML \u{ffff}")?,
            &single("unavailable \u{4e00}")?,
        ] {
            assert_eq!(refuse(input, &cfg), Some(Disposition::InvalidInput));
        }
        cfg.view = Some("unknown".into());
        assert_eq!(refuse(LINKED, &cfg), Some(Disposition::InvalidInput));
        cfg.view = None;
        cfg.theme = "./theme".into();
        assert_eq!(refuse(LINKED, &cfg), Some(Disposition::InvalidInput));
    }
    Ok(())
}

#[cfg(feature = "diagram-png")]
fn decoded(bytes: &[u8]) -> Result<(png::OutputInfo, Vec<u8>), Box<dyn Error>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("PNG dimensions")?];
    let info = reader.next_frame(&mut data)?;
    reader.finish()?;
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Ok((info, data))
}

#[cfg(feature = "diagram-png")]
fn position(trace: &[(Vec<&str>, String)], label: &str) -> Result<[f64; 2], Box<dyn Error>> {
    let [x, y] = trace
        .iter()
        .find_map(|(item, text)| match item.as_slice() {
            ["text", x, y, ..] if text == label => Some([x, y]),
            _ => None,
        })
        .ok_or("missing label position")?;
    Ok([x.parse()?, y.parse()?])
}

#[cfg(feature = "diagram-png")]
fn changed_pixels(
    info: &png::OutputInfo,
    first: &[u8],
    second: &Figure,
    x: std::ops::Range<f64>,
    y: std::ops::Range<f64>,
) -> Result<usize, Box<dyn Error>> {
    let (other, second) = decoded(&second.source)?;
    assert_eq!((info.width, info.height), (other.width, other.height));
    let mut changed = 0;
    for (i, (left, right)) in first
        .as_chunks::<4>()
        .0
        .iter()
        .zip(second.as_chunks::<4>().0)
        .enumerate()
    {
        if left != right {
            let i = u32::try_from(i)?;
            assert!(
                x.contains(&f64::from(i % info.width)) && y.contains(&f64::from(i / info.width))
            );
            changed += 1;
        }
    }
    Ok(changed)
}

#[cfg(feature = "diagram-png")]
#[test]
fn raster_changes_inside_the_label_and_not_the_surrounding_frame() -> Test {
    let mut cfg = config();
    cfg.appearance = Appearance::Dark;
    let first = one(&single("MWWM")?, &cfg, ImageFormat::Png)?;
    let second = one(&single("WMMW")?, &cfg, ImageFormat::Png)?;
    let (info, pixels) = decoded(&first.source)?;
    assert_eq!((info.width, info.height), (960, 600));
    assert_eq!(pixels.get(..4), Some([0; 4].as_slice()));
    // A compact drawing includes its own margin inside the preset. The
    // native baseline, not the midpoint of the sheet, locates the four glyphs.
    let svg = one(&single("MWWM")?, &cfg, ImageFormat::Svg)?;
    let dom = drawing_tree(&svg.source, &Limits::bounded(), &NeverCancel)?;
    let mut trace = Vec::new();
    geometry(&dom, &mut trace);
    let [x, y] = position(&trace, "MWWM")?;
    let changed = changed_pixels(
        &info,
        &pixels,
        &second,
        x - 1.0..x + 48.0,
        y - 12.0..y + 3.0,
    )?;
    assert!(changed > 40, "labels must change the rendered glyphs");
    Ok(())
}

#[cfg(feature = "diagram-png")]
#[test]
fn straight_alpha_composites_like_the_same_drawing_on_paper() -> Test {
    let source = single("Pressure")?;
    for (appearance, paper) in [
        (Appearance::System, [236_u8, 235, 240]),
        (Appearance::Dark, [16, 18, 22]),
    ] {
        let mut cfg = Config {
            appearance,
            ..config()
        };
        let (info, transparent) = decoded(&one(&source, &cfg, ImageFormat::Png)?.source)?;
        cfg.background = Background::Paper;
        let (other, opaque) = decoded(&one(&source, &cfg, ImageFormat::Png)?.source)?;
        assert_eq!((info.width, info.height), (other.width, other.height));
        let mut antialiased = false;
        for (&[ink @ .., alpha], &[actual @ .., opacity]) in transparent
            .as_chunks::<4>()
            .0
            .iter()
            .zip(opaque.as_chunks::<4>().0)
        {
            assert_eq!(opacity, 255);
            if alpha == 0 {
                assert_eq!(actual, paper);
            } else if alpha < 255 {
                antialiased = true;
                // Coverage and the composited sample are rounded separately.
                let a = u16::from(alpha);
                for ((fg, bg), result) in ink.into_iter().zip(paper).zip(actual) {
                    let mix = (u16::from(fg) * a + u16::from(bg) * (255 - a) + 127) / 255;
                    assert!(mix.abs_diff(u16::from(result)) <= 2);
                }
            }
        }
        assert!(antialiased);
    }
    Ok(())
}

#[cfg(feature = "diagram-png")]
#[test]
fn raster_charges_peak_and_cumulative_pixels_before_allocating() -> Test {
    use super::Size;
    let mut limits = Limits::bounded();
    let mut budget = Budget::new(&limits);
    for (width, height) in [(8193, 160), (160, 8193), (4096, 4097)] {
        let error = budget
            .charge_pixels(Size { width, height })
            .err()
            .ok_or("accepted oversized canvas")?;
        assert_eq!(error.disposition, Disposition::LimitExceeded);
    }
    for _ in 0..4 {
        budget.charge_pixels(Size {
            width: 8192,
            height: 2048,
        })?;
    }
    assert!(
        budget
            .charge_pixels(Size {
                width: 160,
                height: 160
            })
            .is_err()
    );
    limits.memory_bytes = 12 * MIB;
    let result = render_images(
        &single("Label")?,
        &config(),
        ImageFormat::Png,
        &limits,
        &NeverCancel,
    );
    let error = result.err().ok_or("did not charge the pixel buffer")?;
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert!(error.message.contains("memory_bytes"));
    Ok(())
}
