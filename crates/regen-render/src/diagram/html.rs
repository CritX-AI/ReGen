// SPDX-License-Identifier: Apache-2.0
use super::{text::Text, *};
use serde_json::Value;

fn link(out: &mut Text, target: &str, label: &str, attribute: &str) -> Result<()> {
    out.raw("<a ")?;
    out.raw(attribute)?;
    out.raw(" href=\"#")?;
    out.escaped(target)?;
    out.raw("\">")?;
    out.escaped(label)?;
    out.raw("</a>")
}
/// The words of a caption, for telling whether another line already says them.
/// A note's text, escaped, with each span between a pair of backticks as inline code.
/// A backtick without its pair stays text, as Markdown keeps it.
fn note_text(out: &mut Text, note: &str) -> Result<()> {
    let mut rest = note;
    while let Some(open) = rest.find('`') {
        let Some(length) = rest[open + 1..].find('`') else {
            break;
        };
        if length == 0 {
            // An empty pair encloses nothing: it stays text and the scan goes on after it.
            out.escaped(&rest[..open + 2])?;
            rest = &rest[open + 2..];
            continue;
        }
        out.escaped(&rest[..open])?;
        out.raw("<code>")?;
        out.escaped(&rest[open + 1..open + 1 + length])?;
        out.raw("</code>")?;
        rest = &rest[open + 2 + length..];
    }
    out.escaped(rest)
}
fn words(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// A caption is written only when it adds something to the lines a reader has just read.
fn adds(text: &str, said: &[&str]) -> bool {
    let own = words(text);
    !own.is_empty() && said.iter().all(|other| words(other) != own)
}
fn json_detail(out: &mut Text, value: &impl Serialize) -> Result<()> {
    let bytes = crate::json(value, 1_048_576)?;
    out.raw("<pre tabindex=\"0\"><code>")?;
    // Element text: quotes stay literal, which keeps a JSON record a third smaller.
    out.content(std::str::from_utf8(&bytes).map_err(|_| invalid("detail UTF-8"))?)?;
    out.raw("</code></pre>")
}
fn description(out: &mut Text, text: &str, notes: &[String]) -> Result<()> {
    if text.is_empty() && notes.is_empty() {
        return Ok(());
    }
    out.raw("<p data-rgd-description>")?;
    out.escaped(text)?;
    for (i, note) in notes.iter().enumerate() {
        if i > 0 || !text.is_empty() {
            out.raw(" ")?;
        }
        note_text(out, note)?;
    }
    out.raw("</p>")
}

fn line_key(out: &mut Text, view: &View) -> Result<()> {
    let styles = graph_layout::line_styles(view)?;
    if !styles.is_empty() {
        out.raw("<ul class=\"rgd-line-key\" aria-label=\"Line styles\">")?;
        for style in styles {
            out.raw("<li>")?;
            out.raw(style)?;
            out.raw("</li>")?;
        }
        out.raw("</ul>")?;
    }
    Ok(())
}

/// Keep the text equivalent and element bookmarks even without an inspector.
fn transcript(out: &mut Text, view: &View, prefix: &str, drawing: &mut Drawing) -> Result<()> {
    out.raw("<div class=\"rgd-transcript\">")?;
    let details = layout_details(out, view, drawing.readings.take())?;
    for (i, node) in view.nodes.iter().enumerate() {
        out.raw(&format!(
            "<p id=\"{prefix}-node-{}\" data-detail-node=\"{}\">",
            node.id, node.id
        ))?;
        out.escaped(node_type(node))?;
        out.raw(" ")?;
        if node.id != node.label {
            out.escaped(&node.id)?;
            out.raw(" ")?;
        }
        out.escaped(&node.label)?;
        for text in [
            Some(&node.technical),
            details.nodes.get(i),
            Some(&node.description),
        ]
        .into_iter()
        .flatten()
        .chain(&node.notes)
        .filter(|s| !s.is_empty())
        {
            out.raw(" ")?;
            out.escaped(text)?;
        }
        out.raw("</p>")?;
    }
    for (i, edge) in view.edges.iter().enumerate() {
        out.raw(&format!(
            "<p id=\"{prefix}-edge-{}\" data-detail-edge=\"{}\">",
            edge.id, edge.id
        ))?;
        let verb = if edge.relation == Relation::Blocked {
            "stops before"
        } else {
            "to"
        };
        out.escaped(&format!("{} {verb} {}. {}", edge.from, edge.to, edge.label))?;
        for text in details
            .edges
            .get(i)
            .into_iter()
            .chain([&edge.description])
            .chain(&edge.notes)
            .filter(|s| !s.is_empty())
        {
            out.raw(" ")?;
            out.escaped(text)?;
        }
        out.raw("</p>")?;
    }
    out.raw("</div>")
}

fn view_frame<'a>(
    colors: &'a palette::CompiledPalette,
    view: &View,
    selection: Option<&palette::Selection>,
) -> Result<(&'a palette::ViewColors, &'a palette::Frame)> {
    let entries = colors
        .views
        .iter()
        .find(|v| v.id == view.id)
        .ok_or_else(|| invalid("palette view closure"))?;
    let frame = entries
        .frames
        .iter()
        .find(|f| f.selection.as_ref() == selection)
        .ok_or_else(|| invalid("palette selection closure"))?;
    Ok((entries, frame))
}

/// Keep all responsive arrangements for embeds and standalone pages. A
/// preview captures just the widest one, matching the geometry receipt.
fn drawings(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: canvas::DrawMode<'_>,
    responsive: bool,
) -> Result<Vec<Drawing>> {
    if responsive && graph_layout::supports(&view.layout) {
        graph_layout::draw_all(view, prefix, limits, cancel, mode)
    } else {
        Ok(vec![draw(view, prefix, limits, cancel, mode)?])
    }
}

/// A rendered fragment: its bytes, its views and the optional preview bytes.
type Fragment = (Vec<u8>, Vec<Value>, Option<Vec<u8>>);
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: the independent inputs of one rendered fragment"
)]
pub(super) fn fragment(
    book: &Book,
    scope: &str,
    selected: &str,
    colors: &palette::CompiledPalette,
    preview: Option<(&PreviewContext, Background)>,
    confidence: Option<&case_outline::Confidence>,
    presentation: &crate::viewport::Context,
    level: u8,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Fragment> {
    // Zero means a standalone document: its own h1 names the book, and the
    // output contains no host attachments. Otherwise nest under the host heading.
    let embedded = level != 0;
    let level = (level.max(1) + 1).min(6);
    let (title, section) = (format!("h{level}"), format!("h{}", (level + 1).min(6)));
    if !book.views.iter().any(|v| v.id == selected) {
        return Err(invalid("selected diagram view does not exist"));
    }
    if embedded && preview.is_none() && !book.is_interactive() {
        return static_fragment(book, scope, colors, limits, cancel);
    }
    let mut out = Text::new(limits.output_bytes.min(limits.memory_bytes / 32));
    let mut observations = Vec::new();
    let mut image = None;
    if preview.is_none() {
        out.raw("<div class=\"rgd-slot\" role=\"figure\"><div class=\"rgd-extent\" id=\"")?;
        out.escaped(scope)?;
        out.raw("-extent\">")?;
    }
    out.raw("<section class=\"rgd-book\" data-rgd data-rgd-initial=\"")?;
    out.escaped(selected)?;
    out.raw("\" id=\"")?;
    out.escaped(scope)?;
    out.raw("\" aria-describedby=\"")?;
    out.escaped(scope)?;
    out.raw("-description\"")?;
    // The book is a landmark of its own only when no view already carries its
    // title, so landmark names stay unique on a page.
    if book.views.iter().all(|view| view.title != book.title) {
        out.raw(" aria-label=\"")?;
        out.escaped(&book.title)?;
        out.raw("\"")?;
    }
    if preview.is_some() {
        out.raw(" data-rgd-preview")?;
    }
    out.raw("><p class=\"rgd-description\" id=\"")?;
    out.escaped(scope)?;
    out.raw("-description\">")?;
    out.content(&book.description)?;
    out.raw("</p>")?;
    let mut said: Vec<&str> = std::iter::once(book.title.as_str())
        .chain(book.views.iter().map(|view| view.title.as_str()))
        .collect();
    let budget_description = adds(&book.description, &said);
    said.push(&book.description);
    let case = preview.is_none()
        && book
            .views
            .iter()
            .all(|v| matches!(v.layout, Layout::AssuranceCase {}));
    if let Some(points) = confidence {
        out = gsn::map::render(out, book, colors, points, cancel)?;
    }
    let sources = if case && embedded {
        case_outline::sources(book)
    } else {
        case_outline::Sources::new()
    };
    if case {
        case_outline::render(&mut out, book, scope, colors, &sources, confidence)?;
    }
    if preview.is_none() && (book.views.len() > 1 || case) {
        out.raw("<nav class=\"rgd-index\" aria-label=\"Diagram views\"><ul>")?;
        for view in &book.views {
            out.raw("<li>")?;
            link(
                &mut out,
                &format!("{scope}-view-{}", view.id),
                &view.title,
                "data-rgd-view-link",
            )?;
            out.raw("</li>")?;
        }
        out.raw("</ul></nav>")?;
    }
    if preview.is_none() {
        out.raw("<p class=\"rgd-status\" role=\"status\" aria-live=\"polite\"></p>")?;
    }
    palette_markup(
        &mut out,
        scope,
        colors,
        preview.is_none(),
        product_maximum(limits),
    )?;
    if preview.is_none() {
        out.raw("<template data-rgv-context>")?;
        out.content(&serde_json::to_string(presentation).map_err(|e| invalid(e.to_string()))?)?;
        out.raw("</template>")?;
    }
    let mut keys = Vec::new();
    let mut slot_heights = Vec::new();
    for view in &book.views {
        if preview.is_some() && view.id != selected {
            continue;
        }
        crate::check(cancel)?;
        let prefix = format!("{scope}-view-{}", view.id);
        let selection = preview.and_then(|(context, _)| context.selection.as_ref());
        let (view_colors, frame) = view_frame(colors, view, selection)?;
        let mode = canvas::DrawMode {
            views: &book.views,
            preview: preview.is_some(),
            colors: Some((view_colors, frame)),
            arrangement: 0,
            fitted: false,
        };
        let mut drawings = drawings(view, &prefix, limits, cancel, mode, preview.is_none())?;
        let alternates = drawings.split_off(1);
        let mut drawing = drawings.remove(0);
        out.raw("<section class=\"rgd-view\" data-rgd-view=\"")?;
        out.escaped(&view.id)?;
        out.raw("\" data-rgv-options=\"")?;
        let options = serde_json::to_string(&presentation.resolve(&view.id))
            .map_err(|e| invalid(e.to_string()))?;
        out.escaped(&options)?;
        out.raw("\" id=\"")?;
        out.escaped(&prefix)?;
        out.raw("\" aria-labelledby=\"")?;
        out.escaped(&prefix)?;
        out.raw("-heading\"><")?;
        out.raw(&title)?;
        out.raw(" tabindex=\"-1\" id=\"")?;
        out.escaped(&prefix)?;
        out.raw("-heading\">")?;
        out.escaped(&view.title)?;
        out.raw("</")?;
        out.raw(&title)?;
        out.raw(">")?;
        // A static preview keeps its description; a page drops one that repeats a title or the line before it.
        if preview.is_some() || adds(&view.description, &said) {
            out.raw("<p>")?;
            out.escaped(&view.description)?;
            out.raw("</p>")?;
        }
        let parents: Vec<_> = book
            .views
            .iter()
            .filter(|v| v.nodes.iter().any(|n| n.child.as_deref() == Some(&view.id)))
            .collect();
        if preview.is_none() && !parents.is_empty() {
            out.raw("<p class=\"rgd-parents\">Also reached from: ")?;
            for (i, parent) in parents.iter().enumerate() {
                if i > 0 {
                    out.raw(", ")?;
                }
                link(
                    &mut out,
                    &format!("{scope}-view-{}", parent.id),
                    &parent.title,
                    "data-rgd-view-link",
                )?;
            }
            out.raw("</p>")?;
        }
        // Each canvas is a landmark named after its own view, so names stay unique on a page.
        out.raw("<figure><div class=\"rgd-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"")?;
        out.escaped(&view.title)?;
        out.raw(" canvas\">")?;
        out.raw(svg_text(&drawing.svg)?)?;
        for alternate in &alternates {
            out.raw(svg_text(&alternate.svg)?)?;
        }
        out.raw("</div>")?;
        if preview.is_none() {
            // All views share one slot. Select each view's height at the same width as its SVG.
            let var = format!("--rgd-frame-{}", slot_heights.len());
            slot_heights.push(format!("var({var})"));
            out.raw("<style>")?;
            for index in (0..=alternates.len()).rev() {
                let frame = if index == 0 {
                    &drawing
                } else {
                    &alternates[index - 1]
                };
                let width = frame.geometry["width"]
                    .as_u64()
                    .ok_or_else(|| invalid("frame width"))?;
                let height = frame.geometry["height"]
                    .as_u64()
                    .ok_or_else(|| invalid("frame height"))?;
                let rule = format!("[id=\"{scope}-extent\"]{{{var}:{}px}}", height * 4 / 3);
                if index == alternates.len() {
                    out.raw(&rule)?;
                } else {
                    out.raw(&format!(
                        "@container rgd-slot (min-width:{}px){{{rule}}}",
                        width + 2
                    ))?;
                }
            }
            out.raw("</style>")?;
        }
        arrangement_rules(&mut out, &prefix, &drawing, &alternates)?;
        if let Some(key) = role_key(view, colors.by, view_colors, frame) {
            out.raw(&key)?;
            keys.push((&view.id, key));
        }
        // A page's figure is named by its canvas and needs no caption; the boundary of what a
        // diagram states closes the book once. A static preview stands alone and says both.
        if preview.is_some() {
            out.raw("<figcaption>Static view with explicit reader selection. Complete authored component and relationship records are below. Supplied source is not execution evidence or permission.</figcaption>")?;
        }
        out.raw("</figure>")?;
        // A line style other than the plain arrow is explained once, in words.
        line_key(&mut out, view)?;
        color_key(
            &mut out,
            view,
            &prefix,
            colors,
            view_colors,
            frame,
            preview.is_none(),
        )?;
        if !view.notes.is_empty() {
            out.raw("<ul class=\"rgd-notes\">")?;
            for note in &view.notes {
                out.raw("<li>")?;
                if case && let Some((_, label, url)) = case_outline::source_note(note) {
                    if embedded {
                        out.raw("<a href=\"")?;
                        out.escaped(url)?;
                        out.raw("\">")?;
                    }
                    out.escaped(label)?;
                    if embedded {
                        out.raw("</a>")?;
                    } else {
                        out.raw(" (citation only; the source file is not included)")?;
                    }
                } else {
                    note_text(&mut out, note)?;
                }
                out.raw("</li>")?;
            }
            out.raw("</ul>")?;
        }
        if let Some(delta) = drawing.geometry.get("delta")
            && let Some(changes) = delta.get("changes").and_then(Value::as_array)
        {
            out.raw(&format!(
                "<section class=\"rgd-change-ledger\"><{section}>Computed changes</{section}>"
            ))?;
            if changes.is_empty() {
                out.raw("<p>No semantic changes between the supplied snapshots.</p>")?;
            } else {
                out.raw("<ol>")?;
                for change in changes {
                    out.raw("<li><strong>")?;
                    out.escaped(change.get("change").and_then(Value::as_str).unwrap_or(""))?;
                    out.raw("</strong> ")?;
                    out.escaped(change.get("summary").and_then(Value::as_str).unwrap_or(""))?;
                    out.raw("<details><summary>Exact comparison</summary>")?;
                    json_detail(&mut out, change)?;
                    out.raw("</details></li>")?;
                }
                out.raw("</ol>")?;
            }
            out.raw("</section>")?;
        }
        out.raw(&format!("<section class=\"rgd-details\" aria-label=\"Components and full records\"><{section}>Components and details</{section}>"))?;
        let details = layout_details(&mut out, view, drawing.readings.take())?;
        for (i, node) in view.nodes.iter().enumerate() {
            out.raw("<details class=\"rgd-node-detail\" id=\"")?;
            out.escaped(&format!("{prefix}-node-{}", node.id))?;
            out.raw("\" data-detail-node=\"")?;
            out.escaped(&node.id)?;
            out.raw("\" data-rgd-type=\"")?;
            out.raw(node_type(node))?;
            out.raw("\"><summary>")?;
            out.escaped(&node.label)?;
            out.raw("</summary>")?;
            description(&mut out, &node.description, &node.notes)?;
            if !node.technical.is_empty() && node.data.case().is_none() {
                out.raw("<p data-rgd-technical><code>")?;
                out.escaped(&node.technical)?;
                out.raw("</code></p>")?;
            }
            if let Some(statement) = details.nodes.get(i) {
                out.raw("<p data-rgd-statement>")?;
                out.escaped(statement)?;
                out.raw("</p>")?;
            }
            if let Some(element) = node.data.case() {
                case_detail(&mut out, element, &sources)?;
            }
            if let Some(child) = node.child.as_ref().filter(|_| preview.is_none()) {
                let target = book
                    .views
                    .iter()
                    .find(|v| &v.id == child)
                    .ok_or_else(|| invalid("child closure"))?;
                out.raw("<p>")?;
                link(
                    &mut out,
                    &format!("{scope}-view-{child}"),
                    &format!("Open \u{201c}{}\u{201d}", target.title),
                    "data-rgd-child",
                )?;
                out.raw("</p>")?;
            }
            out.raw("<details><summary>Full authored record</summary>")?;
            json_detail(&mut out, node)?;
            out.raw("</details></details>")?;
        }
        out.raw("</section>")?;
        if !view.edges.is_empty() {
            out.raw("<details class=\"rgd-relations\"><summary>Relationships and exact endpoints</summary><ol>")?;
            for (i, edge) in view.edges.iter().enumerate() {
                out.raw("<li id=\"")?;
                out.escaped(&format!("{prefix}-edge-{}", edge.id))?;
                out.raw("\" data-detail-edge=\"")?;
                out.escaped(&edge.id)?;
                out.raw("\" data-rgd-type=\"")?;
                out.raw(relation_type(edge))?;
                out.raw("\"><strong>")?;
                out.escaped(&edge.id)?;
                out.raw("</strong>")?;
                if !edge.label.is_empty() {
                    out.raw(": ")?;
                    out.escaped(&edge.label)?;
                }
                if let Some(detail) = details.edges.get(i) {
                    out.raw("<p data-rgd-statement>")?;
                    out.escaped(&format!("{} to {}. {detail}", edge.from, edge.to))?;
                    out.raw("</p>")?;
                } else if edge.relation == Relation::Blocked {
                    out.raw("<p data-rgd-statement>")?;
                    out.escaped(&format!(
                        "The route from {} stops before {}.",
                        edge.from, edge.to
                    ))?;
                    out.raw("</p>")?;
                }
                description(&mut out, &edge.description, &edge.notes)?;
                if edge.relation == Relation::Challenges
                    || edge.defeated
                    || edge.claim_point.is_some()
                {
                    // What a challenge targets, whether the relation is defeated, and its claim point.
                    let mut marks = Vec::new();
                    if edge.relation == Relation::Challenges {
                        let kind = if view.edges.iter().any(|other| other.id == edge.to) {
                            "relationship"
                        } else {
                            "element"
                        };
                        marks.push(format!("Challenges {kind} {}", edge.to));
                    }
                    if edge.defeated {
                        marks.push("Defeated".to_owned());
                    }
                    if let Some(identifier) = &edge.claim_point {
                        marks.push(format!("Claim point {identifier}"));
                    }
                    out.raw("<p data-rgd-case-marks>")?;
                    out.escaped(&marks.join(", "))?;
                    out.raw("</p>")?;
                }
                out.raw("<details><summary>Full relationship record</summary>")?;
                json_detail(&mut out, edge)?;
                out.raw("</details></li>")?;
            }
            out.raw("</ol></details>")?;
        }
        out.raw("</section>")?;
        if let Some((context, background)) = preview {
            image = Some(preview_image(
                book,
                Some((context, background)),
                colors,
                &drawing,
                &presentation.resolve(&view.id),
                limits,
            )?);
        }
        observations
            .push(json!({"id":view.id,"kind":view.layout.kind(),"geometry":drawing.geometry}));
    }
    out.raw("<p class=\"rgd-boundary-note\">Authored presentation and local reader selection; not observed runtime state, execution evidence, or permission.</p></section>")?;
    if preview.is_none() {
        out.raw(&format!(
            "<style>[id=\"{scope}-extent\"]{{--rgd-frame:max({})}}</style>",
            slot_heights.join(",")
        ))?;
        out.raw("<div class=\"rgd-budget\" aria-hidden=\"true\">")?;
        if budget_description {
            out.raw("<div><div><p>")?;
            out.content(&book.description)?;
            out.raw("</p></div></div>")?;
        }
        out.raw("</div></div>")?;
        if !keys.is_empty() {
            out.raw(&format!(
                "<div class=\"rgd-key-shelf\" id=\"{scope}-keys\">"
            ))?;
            for (id, key) in keys {
                out.raw("<div data-rgd-key-view=\"")?;
                out.escaped(id)?;
                out.raw(if id == selected {
                    "\" data-current>"
                } else {
                    "\">"
                })?;
                out.raw(&key)?;
                out.raw("</div>")?;
            }
            out.raw("</div>")?;
        }
        out.raw("</div>")?;
    }
    Ok((out.finish(), observations, image))
}
fn svg_text(svg: &[u8]) -> Result<&str> {
    let Ok(text) = std::str::from_utf8(svg) else {
        return Err(invalid("SVG UTF-8"));
    };
    Ok(text)
}

/// A static embed has no viewport, selectable links or reader state. When an
/// author disables interaction on a book, keep all views in source order.
fn static_fragment(
    book: &Book,
    scope: &str,
    colors: &palette::CompiledPalette,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Fragment> {
    let mut out = Text::new(limits.output_bytes.min(limits.memory_bytes / 32));
    out.raw(&format!(
        "<figure class=\"rgd-static\" id=\"{scope}\"><figcaption><strong>"
    ))?;
    out.escaped(&book.title)?;
    out.raw("</strong>")?;
    if adds(&book.description, &[&book.title]) {
        out.raw("<p>")?;
        out.escaped(&book.description)?;
        out.raw("</p>")?;
    }
    out.raw("</figcaption>")?;
    palette_markup(&mut out, scope, colors, false, product_maximum(limits))?;
    for view in &book.views {
        crate::check(cancel)?;
        let prefix = format!("{scope}-view-{}", view.id);
        let (entries, frame) = view_frame(colors, view, None)?;
        let mode = canvas::DrawMode {
            views: &book.views,
            preview: true,
            colors: Some((entries, frame)),
            arrangement: 0,
            fitted: false,
        };
        let mut drawings = drawings(view, &prefix, limits, cancel, mode, true)?;
        out.raw(&format!("<div class=\"rgd-static-view\" id=\"{prefix}\">"))?;
        if book.views.len() > 1 && adds(&view.title, &[&book.title]) {
            out.raw("<strong>")?;
            out.escaped(&view.title)?;
            out.raw("</strong>")?;
        }
        if adds(
            &view.description,
            &[&book.title, &book.description, &view.title],
        ) {
            out.raw("<p>")?;
            out.escaped(&view.description)?;
            out.raw("</p>")?;
        }
        for drawing in &drawings {
            out.raw(svg_text(&drawing.svg)?)?;
        }
        let (drawing, alternates) = drawings
            .split_first_mut()
            .ok_or_else(|| invalid("missing drawing"))?;
        arrangement_rules(&mut out, &prefix, drawing, alternates)?;
        if let Some(key) = role_key(view, colors.by, entries, frame) {
            out.raw(&key)?;
        }
        line_key(&mut out, view)?;
        for note in &view.notes {
            out.raw("<p>")?;
            note_text(&mut out, note)?;
            out.raw("</p>")?;
        }
        transcript(&mut out, view, &prefix, drawing)?;
        out.raw("</div>")?;
    }
    out.raw("</figure>")?;
    // Only standalone documents publish a geometry receipt.
    Ok((out.finish(), Vec::new(), None))
}

/// Scoped rules that show one arrangement of a view: the widest whose native
/// width fits the figure, else the narrowest. They are plain container
/// queries, so the choice also holds without script and in print. A drawing is
/// never enlarged past a third over its native size.
fn arrangement_rules(
    out: &mut Text,
    prefix: &str,
    primary: &Drawing,
    alternates: &[Drawing],
) -> Result<()> {
    let width = |drawing: &Drawing| {
        drawing.geometry["width"]
            .as_u64()
            .ok_or_else(|| invalid("arrangement width"))
    };
    let mut widths = vec![width(primary)?];
    for alternate in alternates {
        widths.push(width(alternate)?);
    }
    if !primary.fitted && alternates.is_empty() {
        return Ok(());
    }
    let select =
        |index: usize| format!("[id=\"{prefix}\"] .rgd-svg[data-rgd-arrangement=\"{index}\"]");
    out.raw("<style>")?;
    for (index, width) in widths.iter().enumerate() {
        out.raw(&format!(
            "{}{{max-width:min(100%,{}px);margin-inline:auto",
            select(index),
            width * 4 / 3
        ))?;
        if index + 1 < widths.len() {
            out.raw(";display:none")?;
        }
        out.raw("}")?;
    }
    // Later rules win, so the widest fitting arrangement is the one left on show.
    for index in (0..widths.len().saturating_sub(1)).rev() {
        out.raw(&format!(
            "@container rgd-figure (min-width:{}px){{{}{{display:block}}{}{{display:none}}}}",
            widths[index] + 2,
            select(index),
            select(index + 1)
        ))?;
    }
    out.raw("</style>")
}
/// The statement, status, marks and evidence binding of an assurance-case
/// element, in the order the inspector shows them.
fn case_detail(
    out: &mut Text,
    element: CaseElement<'_>,
    sources: &case_outline::Sources<'_>,
) -> Result<()> {
    out.raw("<p data-rgd-statement>")?;
    out.escaped(element.statement)?;
    out.raw("</p>")?;
    let mut marks = Vec::new();
    if let Some(status) = element.status {
        marks.push(format!("Status: {}", status.label()));
    }
    if let Some(module) = element.module {
        marks.push(format!("Module: {module}"));
    }
    if element.undeveloped {
        marks.push("Undeveloped".to_owned());
    }
    if element.uninstantiated {
        marks.push("Uninstantiated".to_owned());
    }
    if element.defeated {
        marks.push("Defeated".to_owned());
    }
    if let Some(identifier) = element.claim_point {
        marks.push(format!("Claim point {identifier}"));
    }
    if !marks.is_empty() {
        out.raw("<p data-rgd-case-marks")?;
        if let Some(status) = element.status {
            out.raw(" data-rgd-status=\"")?;
            out.raw(match status {
                CaseStatus::Planned => "planned",
                CaseStatus::InProgress => "in_progress",
                CaseStatus::Supported => "supported",
                CaseStatus::Challenged => "challenged",
                CaseStatus::Unknown => "unknown",
                CaseStatus::NotRun => "not_run",
            })?;
            out.raw("\"")?;
        }
        out.raw(">")?;
        out.escaped(&marks.join(", "))?;
        out.raw("</p>")?;
    }
    if let Some(evidence) = element.evidence {
        out.raw("<dl class=\"rgd-evidence\" data-rgd-evidence><dt>Evidence</dt><dd>")?;
        let source = sources.get(evidence.path.as_str()).copied();
        case_outline::citation(out, &evidence.path, source)?;
        out.raw("</dd><dt>SHA-256</dt><dd><code>")?;
        out.escaped(&evidence.sha256)?;
        out.raw("</code></dd><dt>Kind</dt><dd>")?;
        out.escaped(&evidence.kind.replace('_', " "))?;
        if let Some(class) = &evidence.class {
            out.raw("</dd><dt>Class</dt><dd>")?;
            out.escaped(&class.replace('_', " "))?;
        }
        out.raw("</dd></dl>")?;
    }
    Ok(())
}
/// Reader-facing kind for the inspector. Authored records keep the exact value.
pub(super) fn node_type(node: &Node) -> &'static str {
    match &node.data {
        NodeData::Component { role } => match role {
            Role::Backend => "Component",
            Role::Input => "Input",
            Role::Store => "Store",
            Role::External => "External",
            Role::Optional => "Optional",
            Role::Boundary => "Boundary",
        },
        NodeData::Start {} => "Start",
        NodeData::End {} => "End",
        NodeData::Step {} => "Step",
        NodeData::Decision {} => "Decision",
        NodeData::Merge {} => "Merge",
        NodeData::State { .. } => "State",
        NodeData::Class {
            interface: true, ..
        } => "Interface",
        NodeData::Class { .. } => "Class",
        NodeData::Table { .. } => "Table",
        NodeData::Host { .. } => "Host",
        NodeData::Card { .. } => "Card",
        NodeData::Part { .. } => "Part",
        NodeData::Delta { .. } => "Changed component",
        NodeData::Participant { actor: true } => "Actor",
        NodeData::Participant { actor: false } => "Service",
        NodeData::StageStep { .. } => "Numbered step",
        NodeData::LayerBand { .. } => "Layer",
        NodeData::BitField { .. } => "Bit field",
        NodeData::TraceRow { .. } => "Requirement",
        NodeData::ScheduleTask { .. } => "Schedule task",
        NodeData::SankeyNode { .. } => "Flow quantity",
        NodeData::TimingTrack { .. } => "Timing track",
        NodeData::FaultEvent { .. } => "Fault event",
        data => data
            .case()
            .map_or("Component", |element| element.kind.label()),
    }
}
pub(super) fn relation_type(edge: &Edge) -> &'static str {
    match edge
        .after
        .as_ref()
        .or(edge.before.as_ref())
        .map_or(edge.relation, |state| state.relation)
    {
        Relation::Flow => "Flow",
        Relation::Dependency => "Dependency",
        Relation::Reference => "Reference",
        Relation::Trigger => "Trigger",
        Relation::Read => "Read",
        Relation::Association => "Association",
        Relation::Inheritance => "Inheritance",
        Relation::Realization => "Realization",
        Relation::Composition => "Composition",
        Relation::Aggregation => "Aggregation",
        Relation::ForeignKey => "Foreign key",
        Relation::SupportedBy => "Supported by",
        Relation::InContextOf => "In context of",
        Relation::Challenges => "Challenges",
        Relation::Blocked => "Blocked",
    }
}
pub(super) fn base64(out: &mut Text, bytes: &[u8]) -> Result<()> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        let encoded = [
            ALPHABET[(a >> 2) as usize],
            ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize],
            if chunk.len() > 1 {
                ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize]
            } else {
                b'='
            },
            if chunk.len() > 2 {
                ALPHABET[(c & 63) as usize]
            } else {
                b'='
            },
        ];
        out.raw(std::str::from_utf8(&encoded).map_err(|_| invalid("font encoding"))?)?;
    }
    Ok(())
}
#[derive(Clone, Copy)]
pub(super) enum Page {
    Preview,
    Interactive {
        argument: bool,
        scripts: [&'static str; 2],
    },
}
pub(super) fn document(
    book: &Book,
    config: &Config,
    fragment: &[u8],
    maximum: u64,
    page: Page,
) -> Result<Vec<u8>> {
    let interactive = !matches!(page, Page::Preview);
    let mut out = Text::new(maximum);
    out.raw("<!doctype html><html lang=\"en\" data-rgd-appearance=\"")?;
    out.raw(match config.appearance {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    })?;
    out.raw("\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src ")?;
    out.raw(if interactive {
        "'unsafe-inline'"
    } else {
        "'none'"
    })?;
    out.raw("; font-src data:; img-src data:; base-uri 'none'; form-action 'none'\"><title>")?;
    out.escaped(&book.title)?;
    out.raw(": ReGen diagram</title><style>")?;
    font_styles(&mut out)?;
    out.raw(crate::viewport::COMPONENT_CSS)?;
    out.raw(COMPONENT_CSS)?;
    out.raw("</style></head><body class=\"rgd-document")?;
    if !interactive {
        out.raw(" rgd-preview-document")?;
    } else if matches!(page, Page::Interactive { argument: true, .. }) {
        out.raw(" rgd-argument")?;
    }
    out.raw("\">")?;
    if interactive {
        out.raw("<a class=\"rgd-skip\" href=\"#diagram-main\">Skip to diagram</a>")?;
    }
    out.raw("<main id=\"diagram-main\">")?;
    if interactive {
        out.raw("<header><h1>")?;
        out.escaped(&book.title)?;
        out.raw("</h1><p>")?;
        out.content(&book.description)?;
        out.raw("</p></header>")?;
    }
    out.raw(std::str::from_utf8(fragment).map_err(|_| invalid("fragment UTF-8"))?)?;
    out.raw("<footer>")?;
    if interactive {
        out.raw("<nav aria-label=\"Exact diagram artifacts\">")?;
        if matches!(page, Page::Interactive { argument: true, .. }) {
            out.raw("<a href=\"diagram-data.json\">Diagram source</a><a href=\"trace.json\">Case trace</a>")?;
        } else {
            out.raw("<a href=\"diagram-data.json\">Exact source JSON</a>")?;
        }
        out.raw("<a href=\"regen-diagram.json\">Native rendering receipt</a></nav>")?;
    }
    out.raw("<details><summary>Rendering and font information</summary><p>Space Grotesk and Exo 2 are embedded local SIL Open Font License masters. Technical text uses the platform monospace fallback. Geometry is generated from authored descriptions, not measured runtime state.</p>")?;
    for (family, notice) in FONT_NOTICES {
        out.raw("<details><summary>")?;
        out.escaped(family)?;
        out.raw(" copyright and license</summary><pre>")?;
        out.content(notice)?;
        out.raw("</pre></details>")?;
    }
    out.raw("</details></footer></main>")?;
    if let Page::Interactive { scripts, .. } = page {
        out.raw("<script>")?;
        for script in scripts {
            out.raw(script)?;
        }
        out.raw("</script>")?;
    }
    out.raw("</body></html>")?;
    Ok(out.finish())
}

fn font_styles(out: &mut Text) -> Result<()> {
    for (family, style, bytes) in FONTS {
        out.raw("@font-face{font-family:'")?;
        out.raw(family)?;
        out.raw("';font-style:")?;
        out.raw(style)?;
        out.raw(";font-weight:100 900;font-display:swap;src:url(data:font/woff2;base64,")?;
        base64(out, bytes)?;
        out.raw(") format('woff2')}")?;
    }
    Ok(())
}

pub(super) fn preview_image(
    book: &Book,
    standalone: Option<(&PreviewContext, Background)>,
    colors: &palette::CompiledPalette,
    drawing: &Drawing,
    options: &crate::viewport::Presentation,
    limits: &Limits,
) -> Result<Vec<u8>> {
    let width = drawing.geometry["width"]
        .as_u64()
        .ok_or_else(|| invalid("native preview width"))?;
    let height = drawing.geometry["height"]
        .as_u64()
        .ok_or_else(|| invalid("native preview height"))?;
    let mut out = Text::new(limits.output_bytes.min(limits.memory_bytes / 32));
    out.raw(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\""))?;
    if let Some((context, _)) = standalone {
        out.raw(if context.appearance == Appearance::Dark {
            " data-rgd-appearance=\"dark\""
        } else {
            " data-rgd-appearance=\"light\""
        })?;
    }
    out.raw(" aria-label=\"")?;
    out.escaped(&book.title)?;
    out.raw("\"><desc>")?;
    out.escaped(&book.description)?;
    out.raw("</desc>")?;
    if let Some((_, background)) = standalone {
        out.raw("<style>")?;
        font_styles(&mut out)?;
        out.escaped(COMPONENT_CSS)?;
        out.escaped(crate::viewport::COMPONENT_CSS)?;
        out.raw("</style>")?;
        background.write_svg(&mut out, "var(--rgd-paper)")?;
    }
    out.raw("<g class=\"rgd-book\" data-rgd-preview=\"\" id=\"")?;
    out.escaped(&book.id)?;
    out.raw("\" data-rgv-labels=\"")?;
    out.raw(
        if options.labels == Some(crate::viewport::Labels::Compact) {
            "compact"
        } else {
            "full"
        },
    )?;
    out.raw("\" data-rgv-relations=\"")?;
    out.raw(if options.relations == Some(false) {
        "false"
    } else {
        "true"
    })?;
    out.raw("\">")?;
    palette_markup(&mut out, &book.id, colors, false, product_maximum(limits))?;
    out.raw(std::str::from_utf8(&drawing.svg).map_err(|_| invalid("preview SVG UTF-8"))?)?;
    out.raw("</g></svg>")?;
    Ok(out.finish())
}

/// A role can stand for a paint only if that paint is shared by all its boxes
/// and stays true on selection. Other palettes keep the full per-element key.
fn role_key(
    view: &View,
    by: palette::Dimension,
    entries: &palette::ViewColors,
    frame: &palette::Frame,
) -> Option<String> {
    use std::fmt::Write as _;
    if by != palette::Dimension::Type || !graph_layout::supports(&view.layout) {
        return None;
    }
    let mut roles = [
        (Role::Input, "Input", None),
        (Role::Backend, "Work", None),
        (Role::Store, "Stored", None),
        (Role::External, "Outside", None),
        (Role::Boundary, "Interface", None),
        (Role::Optional, "Optional", None),
    ];
    for (node, &paint) in view.nodes.iter().zip(&frame.paints) {
        let NodeData::Component { role } = node.data else {
            return None;
        };
        let (_, _, slot) = roles.iter_mut().find(|r| r.0 == role)?;
        if slot.replace(paint).is_some_and(|old| old != paint) {
            return None;
        }
    }
    let paints = frame.paints.get(..view.nodes.len())?;
    if roles.iter().filter(|r| r.2.is_some()).count() < 2
        || entries.frames.iter().any(|f| !f.paints.starts_with(paints))
    {
        return None;
    }
    let mut key =
        String::from("<ul class=\"rgd-role-key\" role=\"list\" aria-label=\"Box roles\">");
    for (role, label, paint) in roles {
        if let Some(paint) = paint {
            let path = canvas::role_path(role);
            let outline = match role {
                Role::Store => "round",
                Role::Boundary | Role::Optional | Role::External => "dashed",
                _ => "solid",
            };
            write!(key, "<li><svg aria-hidden=\"true\" viewBox=\"-3 -3 20 20\" data-outline=\"{outline}\" data-rgd-paint=\"{paint}\"><path d=\"{path}\"/></svg>{label}</li>").ok()?;
        }
    }
    key.push_str("</ul>");
    Some(key)
}

fn color_key(
    out: &mut Text,
    view: &View,
    prefix: &str,
    colors: &palette::CompiledPalette,
    entries: &palette::ViewColors,
    frame: &palette::Frame,
    links: bool,
) -> Result<()> {
    out.raw("<details class=\"rgd-color-key\"><summary>Color key: ")?;
    out.escaped(colors.by.field())?;
    out.raw("</summary><p>")?;
    out.escaped(&colors.palette_title)?;
    out.raw("</p><ul>")?;
    for (index, element) in entries.elements.iter().enumerate() {
        let kind = if element.kind == palette::Target::Node {
            "node"
        } else {
            "edge"
        };
        let label = if element.kind == palette::Target::Node {
            view.nodes
                .iter()
                .find(|n| n.id == element.id)
                .map(|n| n.label.as_str())
        } else {
            view.edges.iter().find(|e| e.id == element.id).map(|e| {
                if e.label.is_empty() {
                    e.id.as_str()
                } else {
                    e.label.as_str()
                }
            })
        }
        .ok_or_else(|| invalid("palette key element closure"))?;
        out.raw("<li data-rgd-color-kind=\"")?;
        out.raw(kind)?;
        out.raw("\" data-rgd-color-id=\"")?;
        out.escaped(&element.id)?;
        out.raw("\"><span class=\"rgd-color-sample\" aria-hidden=\"true\" data-rgd-paint=\"")?;
        out.raw(&frame.paints[index].to_string())?;
        out.raw("\"></span>")?;
        if links {
            out.raw("<a data-rgd-select-kind=\"")?;
            out.raw(kind)?;
            out.raw("\" data-rgd-select-id=\"")?;
            out.escaped(&element.id)?;
            out.raw("\" href=\"#")?;
            out.escaped(&format!("{prefix}-{kind}-{}", element.id))?;
            out.raw("\">")?;
            out.escaped(label)?;
            out.raw("</a>")?;
        } else {
            out.raw("<span>")?;
            out.escaped(label)?;
            out.raw("</span>")?;
        }
        out.raw("<span class=\"rgd-color-reason\">")?;
        out.escaped(
            frame
                .explanations
                .get(index)
                .ok_or_else(|| invalid("palette key explanation closure"))?,
        )?;
        out.raw("</span></li>")?;
    }
    out.raw("</ul></details>")
}

// Stream the presentation table without copying the machine record.
fn reader_colors(colors: &palette::CompiledPalette, maximum: u64) -> Result<Vec<u8>> {
    #[derive(serde::Serialize)]
    struct ReaderFrame<'a> {
        selection: &'a Option<palette::Selection>,
        paints: &'a [usize],
        explanations: &'a [String],
    }
    #[derive(serde::Serialize)]
    struct ReaderView<'a> {
        id: &'a str,
        elements: &'a [palette::Element],
        #[serde(serialize_with = "frames")]
        frames: &'a [palette::Frame],
    }
    fn frames<S: serde::Serializer>(
        rows: &[palette::Frame],
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        s.collect_seq(rows.iter().map(|f| ReaderFrame {
            selection: &f.selection,
            paints: &f.paints,
            explanations: &f.explanations,
        }))
    }
    fn views<S: serde::Serializer>(
        rows: &[palette::ViewColors],
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        s.collect_seq(rows.iter().map(|v| ReaderView {
            id: &v.id,
            elements: &v.elements,
            frames: &v.frames,
        }))
    }
    #[derive(serde::Serialize)]
    struct Table<'a> {
        format: &'a str,
        styles: &'a [palette::Style],
        #[serde(serialize_with = "views")]
        views: &'a [palette::ViewColors],
    }
    crate::json(
        &Table {
            format: colors.format,
            styles: &colors.styles,
            views: &colors.views,
        },
        maximum,
    )
}

fn palette_markup(
    out: &mut Text,
    scope: &str,
    colors: &palette::CompiledPalette,
    table: bool,
    maximum: u64,
) -> Result<()> {
    if table {
        out.raw("<template data-rgd-colors>")?;
        let bytes = reader_colors(colors, maximum)?;
        out.content(std::str::from_utf8(&bytes).map_err(|_| invalid("palette table UTF-8"))?)?;
        out.raw("</template>")?;
    }
    out.raw("<style>")?;
    let root = format!("[id=\"{scope}\"]");
    let variables = |p: &palette::Paint, priority: &str| {
        format!(
            "--rgd-paint-fill:{}{priority};--rgd-paint-stroke:{}{priority};--rgd-paint-text:{}{priority};--rgd-paint-label:{}{priority};",
            p.fill, p.stroke, p.text, p.label
        )
    };
    for (index, style) in colors.styles.iter().enumerate() {
        let selector = format!(":is({root},[id=\"{scope}-keys\"]) [data-rgd-paint=\"{index}\"]");
        out.raw(&format!("{selector}{{{}}}", variables(&style.light, "")))?;
        out.raw(&format!("@media(prefers-color-scheme:dark){{:root:not([data-theme=\"light\"]):not([data-rgd-appearance=\"light\"]) {selector}{{{}}}}}",variables(&style.dark,"")))?;
        out.raw(&format!(":root[data-theme=\"dark\"] {selector},:root[data-rgd-appearance=\"dark\"] {selector}{{{}}}",variables(&style.dark,"")))?;
        out.raw(&format!(
            "@media print{{{selector}{{{}}}}}",
            variables(&style.light, "!important")
        ))?;
    }
    // Explicit shape selectors leave connector geometry, marker grammar and focal width intact.
    for shape in [
        "[data-role=\"bounds\"]",
        "[data-role=\"silhouette\"]",
        "[data-part] > path:not([data-role=\"trace\"])",
    ] {
        out.raw(&format!("{root} [data-node][data-rgd-paint] {shape}{{fill:var(--rgd-paint-fill);stroke:var(--rgd-paint-stroke)}}"))?;
    }
    out.raw(&format!(
        "{root} [data-node][data-rgd-paint] text{{fill:var(--rgd-paint-text);opacity:1}}"
    ))?;
    out.raw(&format!("{root} [data-node][data-rgd-paint] [data-role=\"label\"] text{{fill:var(--rgd-paint-label)}}"))?;
    out.raw(&format!("{root} [data-node][data-rgd-paint] [data-role=\"leader\"]{{stroke:var(--rgd-paint-stroke)}}{root} [data-node][data-rgd-paint] [data-role=\"label\"] circle{{fill:var(--rgd-paint-stroke)}}"))?;
    out.raw(&format!("{root} [data-edge][data-rgd-paint],{root} [data-edge][data-rgd-paint] path{{stroke:var(--rgd-paint-stroke)}}"))?;
    out.raw(&format!(
        "{root} [data-edge-label][data-rgd-paint] text{{fill:var(--rgd-paint-label);opacity:1}}"
    ))?;
    out.raw(&format!(
        "{root}[data-rgd-preview] [data-node]{{cursor:default}}"
    ))?;
    out.raw("</style>")
}

#[derive(Default)]
struct LayoutDetails {
    nodes: Vec<String>,
    edges: Vec<String>,
}

fn sequence_details(
    view: &View,
    fragments: &[SequenceFragment],
    lines: &mut Vec<String>,
    edges: &mut Vec<String>,
) {
    lines.push("Messages run from top to bottom. Dashed vertical lines mark lifelines. A dashed message with a filled arrow is a return, and an open arrow marks an asynchronous message.".into());
    for f in fragments {
        for r in &f.regions {
            lines.push(format!(
                "{} [{}] covers messages {} through {}.",
                systems_layout::operator(f.operator),
                r.guard,
                r.start_message,
                r.end_message
            ));
        }
    }
    for (i, e) in view.edges.iter().enumerate() {
        let kind = match e.message_kind.unwrap_or_default() {
            MessageKind::Sync => "Synchronous call",
            MessageKind::Return => "Return",
            MessageKind::Async => "Asynchronous message",
        };
        let mut summary = format!("Message {}. {kind}.", i + 1);
        if e.deactivate {
            summary.push_str(" Closes the sender activation.");
        }
        if e.activate {
            summary.push_str(" Activates the receiver.");
        }
        edges.push(summary);
    }
}

fn step_details(
    view: &View,
    direction: Direction,
    lines: &mut Vec<String>,
    edges: &mut Vec<String>,
) -> Result<()> {
    lines.push(
        if direction == Direction::Down {
            "Steps run from top to bottom."
        } else {
            "Steps run from left to right."
        }
        .into(),
    );
    let first = view
        .nodes
        .first()
        .ok_or_else(|| invalid("missing first step"))?;
    for e in &view.edges {
        edges.push(
            if e.to == first.id {
                "Return to the first step."
            } else {
                "Next step."
            }
            .into(),
        );
    }
    Ok(())
}

fn layout_details(
    out: &mut Text,
    view: &View,
    readings: Option<analysis_layout::Readings>,
) -> Result<LayoutDetails> {
    let mut details = LayoutDetails::default();
    let mut lines = Vec::new();
    match &view.layout {
        Layout::BubbleGraph { metric } => {
            let unit = if metric.is_empty() {
                "Weight"
            } else {
                metric.as_str()
            };
            details.nodes = view
                .nodes
                .iter()
                .map(|node| format!("{unit}: {}", bubble_layout::weight(node)))
                .collect();
        }
        Layout::Sequence { fragments } => {
            sequence_details(view, fragments, &mut lines, &mut details.edges);
        }
        Layout::Steps { direction } => {
            step_details(view, *direction, &mut lines, &mut details.edges)?;
        }
        Layout::LayerStack {
            axis_label,
            axis_direction,
        } => {
            if !axis_label.is_empty() {
                lines.push(format!(
                    "The {} arrow points {}.",
                    axis_label,
                    if *axis_direction == LayerAxisDirection::Down {
                        "downward"
                    } else {
                        "upward"
                    }
                ));
            }
        }
        Layout::PacketStructure {
            bits_per_row,
            source,
        } => {
            lines.push(format!(
                "{bits_per_row} bits per row. Field ranges include both endpoints. {source}"
            ));
        }
        Layout::RequirementTraceability {} => {
            lines.push(
                "Each requirement lists its source, design element and verification link.".into(),
            );
        }
        Layout::ScheduleNetwork { .. } | Layout::Sankey { .. } => {
            let metrics = readings.ok_or_else(|| invalid("missing computed readings"))?;
            lines.push(metrics.heading);
            details.nodes = metrics.nodes;
            details.edges = metrics.edges;
            if matches!(view.layout, Layout::ScheduleNetwork { .. }) {
                lines.push("Solid lines connect critical tasks when the predecessor finishes as the successor starts. Dashed lines show the other dependencies.".into());
            }
        }
        Layout::TimingDiagram {
            duration,
            unit,
            markers,
        } => {
            lines.push(format!("Time runs from 0 to {duration} {unit}."));
            lines.extend(markers.iter().map(|m| analysis_layout::marker_tag(m, unit)));
        }
        Layout::FaultTree { top_event } => {
            lines.push(format!(
                "Top event {top_event}. Each gate combines the child events below it."
            ));
            details.edges = view
                .edges
                .iter()
                .map(|_| "The child is an input to the parent gate.".to_string())
                .collect();
        }
        _ => return Ok(details),
    }
    for line in lines {
        out.raw("<p>")?;
        out.escaped(&line)?;
        out.raw("</p>")?;
    }
    if !details.nodes.is_empty() {
        return Ok(details);
    }
    for node in &view.nodes {
        details.nodes.push(node_summary(view, node)?);
    }
    Ok(details)
}

fn node_summary(view: &View, node: &Node) -> Result<String> {
    use std::fmt::Write as _;
    let summary = match &node.data {
        NodeData::Participant { .. } => format!(
            "{} lifeline {}. Sends {} messages and receives {}.",
            node_type(node),
            node.id,
            view.edges.iter().filter(|e| e.from == node.id).count(),
            view.edges.iter().filter(|e| e.to == node.id).count()
        ),
        NodeData::StageStep { number } => format!("Step {number} of {}.", view.nodes.len()),
        NodeData::LayerBand { index, note } => format!("Layer {index}. {note}"),
        NodeData::BitField {
            bit_offset,
            bit_width,
        } => format!(
            "Bits {}",
            systems_layout::bit_range(*bit_offset, *bit_width)
        ),
        NodeData::TraceRow { .. } => {
            let mut fields = Vec::new();
            for (((id, name), heading), missing) in systems_layout::cells(node)?
                .into_iter()
                .zip(systems_layout::HEADINGS)
                .zip(systems_layout::MISSING)
            {
                let text = if let Some(id) = id {
                    format!("{id} {name}")
                } else {
                    missing.to_owned()
                };
                fields.push(format!("{} {}", heading, text.trim_end()));
            }
            fields.join(". ")
        }
        NodeData::TimingTrack { segments } => {
            let Layout::TimingDiagram { unit, .. } = &view.layout else {
                return Err(invalid("missing time unit"));
            };
            let mut previous = 0;
            let mut intervals = Vec::new();
            for s in segments {
                let extra = if s.label.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", s.label)
                };
                intervals.push(format!(
                    "{previous}–{} {unit} {:?}{extra}",
                    s.until, s.state
                ));
                previous = s.until;
            }
            intervals.join(", ")
        }
        NodeData::FaultEvent { event_kind, gate } => {
            let mut summary = format!("{event_kind:?} event {}.", node.id);
            if let Some(gate) = gate {
                let children = view
                    .edges
                    .iter()
                    .filter(|e| e.from == node.id)
                    .map(|e| e.to.as_str())
                    .collect::<Vec<_>>();
                let gate = match gate {
                    FaultGate::Voting { at_least, of } => {
                        format!("Voting gate, at least {at_least} of {of}")
                    }
                    _ => format!("{} gate", analysis_layout::gate_label(*gate)),
                };
                let _ = write!(summary, " {gate} with inputs {}.", children.join(", "));
            }
            summary
        }
        _ => return Err(invalid("missing layout detail")),
    };
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, capacity::SiteCapacity, contracts::Disposition};

    #[test]
    fn reader_colors_obeys_the_selected_product_limit() -> Result<(), Box<dyn std::error::Error>> {
        let limits = SiteCapacity::LargeV2.limits();
        let nodes: Vec<_> = (0..28)
            .map(|n| json!({"id":format!("n{n}"),"label":"File"}))
            .collect();
        let views: Vec<_> = (0..160)
            .map(|i| {
                json!({
                    "id":format!("v{i}"),"title":"Files","description":"Files by size.",
                    "layout":{"kind":"bubble_graph"},"nodes":nodes
                })
            })
            .collect();
        let book: Book = serde_json::from_value(json!({
            "format":"regen.diagram/1","id":"repo","root":"v0",
            "title":"Repository","description":"File sizes.","views":views
        }))?;
        let colors = compile(&book, default_palette(), &limits, &NeverCancel)?;
        let size = u64::try_from(reader_colors(&colors, product_maximum(&limits))?.len())?;
        assert!(size > 4 << 20);
        assert!(reader_colors(&colors, size).is_ok());
        assert_eq!(
            reader_colors(&colors, size - 1)
                .err()
                .map(|e| e.disposition),
            Some(Disposition::LimitExceeded)
        );
        Ok(())
    }
}
