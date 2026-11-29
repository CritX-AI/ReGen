// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::BoundedBytes;
use std::io::Write;
struct Out<'a> {
    bytes: BoundedBytes,
    cancel: &'a dyn Cancellation,
    scope: &'a str,
    heading_level: u8,
}
impl Out<'_> {
    fn raw(&mut self, value: &str) -> Result<()> {
        crate::check(self.cancel)?;
        self.bytes
            .write_all(value.as_bytes())
            .map_err(|e| Error::limit(e.to_string()))
    }
    fn text(&mut self, value: &str) -> Result<()> {
        let mut start = 0;
        for (at, c) in value.char_indices() {
            let replacement = match c {
                '&' => "&amp;",
                '<' => "&lt;",
                '>' => "&gt;",
                '"' => "&quot;",
                '\'' => "&#39;",
                _ => continue,
            };
            self.raw(&value[start..at])?;
            self.raw(replacement)?;
            start = at + c.len_utf8();
        }
        self.raw(&value[start..])
    }
    fn target(&mut self, kind: &str, id: &str) -> Result<()> {
        self.text(self.scope)?;
        self.raw("-")?;
        self.raw(kind)?;
        self.raw("-")?;
        self.text(id)
    }
    fn paragraph(&mut self, value: &str) -> Result<()> {
        self.raw("<p>")?;
        self.text(value)?;
        self.raw("</p>")
    }
    fn field(&mut self, label: &str, value: &str) -> Result<()> {
        self.raw("<dt>")?;
        self.text(label)?;
        self.raw("</dt><dd>")?;
        self.text(value)?;
        self.raw("</dd>")
    }
    fn heading(&mut self, offset: u8, title: &str, focusable: bool) -> Result<()> {
        let index = usize::from(self.heading_level + offset - 1);
        self.raw(["<h1", "<h2", "<h3", "<h4", "<h5", "<h6"][index])?;
        self.raw(" data-rge-heading class=\"")?;
        self.raw(["rge-title", "rge-heading", "rge-state-title"][usize::from(offset)])?;
        self.raw("\"")?;
        if focusable {
            self.raw(" tabindex=\"-1\"")?;
        }
        self.raw(">")?;
        self.text(title)?;
        self.raw(["</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>"][index])
    }
    fn link(&mut self, link: Option<&Link>) -> Result<()> {
        if let Some(link) = link {
            self.raw("<p><a class=\"rge-technical\" href=\"")?;
            self.text(&link.href)?;
            self.raw("\">")?;
            self.text(&link.label)?;
            self.raw("</a></p>")?;
        }
        Ok(())
    }
    fn reference(&mut self, kind: &str, id: &str, label: &str) -> Result<()> {
        self.raw("<a href=\"#")?;
        self.target(kind, id)?;
        self.raw("\" data-rge-go=\"")?;
        self.raw(kind)?;
        self.raw("\">")?;
        self.text(label)?;
        self.raw("</a>")
    }
    fn context(
        &mut self,
        phase: Option<&str>,
        anchor: Option<&str>,
        layer: Option<&str>,
        step: Option<usize>,
    ) -> Result<()> {
        if let Some(phase) = phase {
            self.raw(" data-rge-phase=\"")?;
            self.text(phase)?;
            self.raw("\"")?;
        }
        if let Some(anchor) = anchor {
            self.raw(" data-rge-anchor=\"")?;
            self.text(anchor)?;
            self.raw("\"")?;
        }
        if let Some(layer) = layer {
            self.raw(" data-rge-selected-layer=\"")?;
            self.text(layer)?;
            self.raw("\"")?;
        }
        if let Some(step) = step {
            self.raw(&format!(" data-rge-step=\"{step}\""))?;
        }
        Ok(())
    }
    fn image(&mut self, svg: &str, label: &str) -> Result<()> {
        self.raw("<img class=\"rge-image\" data-rge-scene alt=\"")?;
        self.text(label)?;
        self.raw("\" src=\"data:image/svg+xml,")?;
        // Percent encoding keeps source SVG outside both HTML and script contexts.
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for byte in svg.bytes() {
            let encoded = [b'%', HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]];
            let bytes = if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~')
            {
                std::slice::from_ref(&byte)
            } else {
                &encoded
            };
            self.bytes
                .write_all(bytes)
                .map_err(|e| Error::limit(e.to_string()))?;
        }
        self.raw("\">")
    }
}
fn variant(scene: &Scene, phase: Option<&str>, layer: Option<&str>, step: Option<usize>) -> String {
    let end = scene.svg.rfind("</svg>").unwrap_or(scene.svg.len());
    let mut value = String::with_capacity(scene.svg.len() + 512);
    value.push_str(&scene.svg[..end]);
    value.push_str("<style>*{animation:none!important;transition:none!important}[data-phase],[data-book-act],[data-risk-layer]{display:none!important}");
    if let Some(phase) = phase {
        value.push_str(&format!(
            "[data-phase=\"{phase}\"]{{display:inline!important}}"
        ));
    }
    if let Some(layer) = layer {
        value.push_str(&format!(
            "[data-risk-layer=\"{layer}\"]{{display:inline!important}}"
        ));
    }
    if let Some(step) = step {
        value.push_str(&format!(
            "[data-book-act=\"{step}\"]{{display:inline!important}}"
        ));
    }
    value.push_str("</style>");
    value.push_str(&scene.svg[end..]);
    value
}
pub(super) fn render(
    book: &Book,
    scope: &str,
    context: &crate::viewport::Context,
    heading_level: u8,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut out = Out {
        bytes: BoundedBytes::new(limits.output_bytes.min(limits.memory_bytes / 4)),
        cancel,
        scope,
        heading_level,
    };
    out.raw("<section class=\"rge-exploration\" data-rge-exploration data-rge-heading-level=\"")?;
    out.raw(["1", "2", "3", "4"][usize::from(heading_level - 1)])?;
    out.raw("\" id=\"")?;
    out.text(scope)?;
    out.raw("\" aria-label=\"")?;
    out.text(&book.title)?;
    out.raw("\"><header>")?;
    out.heading(0, &book.title, false)?;
    out.paragraph(&book.summary)?;
    out.raw("<p class=\"rge-boundary\"><strong>Boundary: </strong>")?;
    out.text(&book.boundary)?;
    out.raw("</p></header>")?;
    out.raw("<template data-rgv-context>")?;
    out.text(&serde_json::to_string(context).map_err(|e| invalid(e.to_string()))?)?;
    out.raw("</template>")?;
    out.raw("<div class=\"rge-tools\" hidden data-rge-tools><button type=\"button\" data-rge-back>Back</button><button type=\"button\" data-rge-forward>Forward</button><button type=\"button\" data-rge-overview>Whole scene</button><button type=\"button\" data-rge-transcript>Read complete transcript</button><span role=\"status\" aria-live=\"polite\" data-rge-status></span></div>")?;
    out.raw(if book.scene.is_some() {
        "<div class=\"rge-reader rge-with-scene\">"
    } else {
        "<div class=\"rge-reader\">"
    })?;
    if let Some(scene) = &book.scene {
        out.raw("<div class=\"rge-visual\">")?;
        out.raw(&format!(
            "<figure class=\"rge-scene\" style=\"--rge-ratio:{};--rge-width:{}px;--rge-height:{}px\">",
            scene.height / scene.width,
            scene.width,
            scene.height
        ))?;
        out.raw("<div class=\"rge-viewport\" tabindex=\"0\" aria-label=\"Illustration; detailed records follow\"><div class=\"rge-stage\" data-rge-canvas=\"")?;
        out.raw(&format!("{} {}", scene.width, scene.height))?;
        out.raw("\" data-rgv-options=\"")?;
        out.text(
            &serde_json::to_string(&context.resolve("scene"))
                .map_err(|e| invalid(e.to_string()))?,
        )?;
        out.raw("\">")?;
        let phase = book
            .moments
            .first()
            .and_then(|v| v.phase.as_deref())
            .or_else(|| scene.phases.first().map(|v| v.id.as_str()));
        let layer = book.moments.first().and_then(|v| v.layer.as_deref());
        out.image(&variant(scene, phase, layer, Some(0)), &scene.label)?;
        for (index, anchor) in scene.anchors.iter().enumerate() {
            out.raw("<a class=\"rge-anchor\" data-rge-go=\"anchor\" data-rge-point=\"")?;
            out.raw(&format!("{} {}", anchor.point[0], anchor.point[1]))?;
            out.raw("\" style=\"")?;
            out.raw(&format!(
                "left:{}%;top:{}%",
                anchor.point[0] / scene.width * 100.0,
                anchor.point[1] / scene.height * 100.0
            ))?;
            out.raw("\" href=\"#")?;
            out.target("anchor", &anchor.id)?;
            out.raw("\" aria-label=\"")?;
            out.text(&anchor.label)?;
            out.raw("\">")?;
            out.text(&(index + 1).to_string())?;
            out.raw("<span class=\"rge-anchor-name\">")?;
            out.text(&anchor.label)?;
            out.raw("</span></a>")?;
        }
        out.raw("</div></div><figcaption>")?;
        out.text(&scene.label)?;
        out.raw("</figcaption></figure>")?;
        if !scene.anchors.is_empty() || !scene.layers.is_empty() {
            out.raw("<details class=\"rge-scene-options\"><summary>Scene anchors and overlays</summary>")?;
        }
        if !scene.anchors.is_empty() {
            out.raw("<nav class=\"rge-anchor-list\" aria-label=\"Physical scene anchors\"><ol>")?;
            for anchor in &scene.anchors {
                out.raw("<li>")?;
                out.reference("anchor", &anchor.id, &anchor.label)?;
                out.raw("</li>")?;
            }
            out.raw("</ol></nav>")?;
        }
        if !scene.layers.is_empty() {
            out.raw("<div data-rge-scene-tools hidden><label>Qualitative overlay <select data-rge-layer-picker><option value=\"\">Base scene: no overlay</option>")?;
            for layer in &scene.layers {
                out.raw("<option value=\"")?;
                out.text(&layer.id)?;
                out.raw("\">")?;
                out.text(&layer.label)?;
                out.raw("</option>")?;
            }
            out.raw("</select></label></div>")?;
        }
        if !scene.anchors.is_empty() || !scene.layers.is_empty() {
            out.raw("</details>")?;
        }
        out.raw("</div>")?;
    }
    out.raw("<div class=\"rge-reading\"><div class=\"rge-story\">")?;
    for (index, moment) in book.moments.iter().enumerate() {
        out.raw("<article data-rge-moment id=\"")?;
        out.target("moment", &moment.id)?;
        out.raw("\"")?;
        out.context(
            moment.phase.as_deref(),
            moment.anchor.as_deref(),
            moment.layer.as_deref(),
            Some(index),
        )?;
        out.raw(">")?;
        out.heading(1, &moment.title, true)?;
        out.paragraph(&moment.brief)?;
        out.raw("<nav class=\"rge-sequence\" aria-label=\"Adjacent story moments\">")?;
        if index > 0 {
            out.reference("moment", &book.moments[index - 1].id, "Previous moment")?;
        }
        if let Some(next) = book.moments.get(index + 1) {
            out.reference("moment", &next.id, "Next moment")?;
        }
        out.raw("</nav>")?;
        out.raw("<p class=\"rge-clue\"><strong>Clue: </strong>")?;
        out.text(&moment.clue)?;
        out.raw("</p><details><summary>Read the detail</summary>")?;
        out.paragraph(&moment.detail)?;
        out.link(moment.technical.as_ref())?;
        out.raw("</details>")?;
        if let Some(anchor) = &moment.anchor {
            out.reference("anchor", anchor, "Inspect this part of the scene")?;
        }
        if let Some(exercise) = &moment.exercise {
            out.reference("exercise", exercise, "Try the teaching prompt")?;
        }
        out.raw("</article>")?;
    }
    out.raw("</div>")?;
    if let Some(graph) = &book.investigation {
        out.raw("<details class=\"rge-investigation\" data-rge-start=\"")?;
        out.target("node", &graph.start)?;
        out.raw("\"><summary>")?;
        out.text(&graph.title)?;
        out.raw("</summary><div data-rge-investigation-intro>")?;
        out.paragraph(&graph.intro)?;
        out.reference("node", &graph.start, "Start or restart the investigation")?;
        out.raw("<p>Choices explore authored consequences. They do not execute a system, grant approval or measure competence.</p></div>")?;
        for node in &graph.nodes {
            out.raw("<article data-rge-node id=\"")?;
            out.target("node", &node.id)?;
            out.raw("\"")?;
            out.context(
                node.phase.as_deref(),
                node.anchor.as_deref(),
                node.layer.as_deref(),
                None,
            )?;
            out.raw(">")?;
            out.heading(1, &node.title, true)?;
            out.paragraph(&node.narrative)?;
            out.raw("<p class=\"rge-gap\"><strong>Evidence gap: </strong>")?;
            out.text(&node.gap)?;
            out.raw("</p><details><summary>Consequences and risk record</summary><dl>")?;
            for (label, value) in [
                ("Consequence", &node.consequence),
                ("Mitigation", &node.mitigation),
                ("Hazard", &node.risk.hazard),
                ("Exposure", &node.risk.exposure),
                ("Barrier", &node.risk.barrier),
                ("Evidence", &node.risk.evidence),
            ] {
                out.field(label, value)?;
            }
            out.raw("</dl>")?;
            out.link(node.technical.as_ref())?;
            out.raw("</details><ul class=\"rge-choices\">")?;
            for option in &node.options {
                out.raw("<li>")?;
                out.reference("node", &option.next, &option.label)?;
                out.raw(" <span class=\"rge-kind\">(")?;
                out.text(&option.kind)?;
                out.raw(")</span></li>")?;
            }
            out.raw("</ul></article>")?;
        }
        if let Some(moment) = book.moments.first() {
            out.raw("<a class=\"rge-return-story\" data-rge-return-story data-rge-go=\"moment\" href=\"#")?;
            out.target("moment", &moment.id)?;
            out.raw("\">Return to story</a>")?;
        }
        out.raw("</details>")?;
    }
    if !book.moments.is_empty() {
        out.raw("<details class=\"rge-index\"><summary>All story moments (")?;
        out.text(&book.moments.len().to_string())?;
        out.raw(")</summary><nav aria-label=\"Story moments\"><ol>")?;
        for moment in &book.moments {
            out.raw("<li>")?;
            out.reference("moment", &moment.id, &moment.title)?;
            out.raw("</li>")?;
        }
        out.raw("</ol></nav></details>")?;
    }
    out.raw("</div></div>")?;
    if let Some(scene) = &book.scene {
        out.raw("<details class=\"rge-records\"><summary>Scene phases, anchors and original identity</summary><dl>")?;
        out.field("Original relative path", &scene.source.path)?;
        out.field("Original SHA-256", &scene.source.sha256)?;
        out.field("Original bytes", &scene.source.bytes.to_string())?;
        out.raw("</dl><p>The digest binds supplied bytes, not authenticity or reuse rights. Crops and anchor coordinates are illustrative, not measurements.</p>")?;
        for phase in &scene.phases {
            out.raw("<details data-rge-phase-record=\"")?;
            out.text(&phase.id)?;
            out.raw("\"><summary>")?;
            out.text(&phase.label)?;
            out.raw(": static phase illustration</summary>")?;
            out.image(&variant(scene, Some(&phase.id), None, None), &phase.label)?;
            out.raw("</details>")?;
        }
        for layer in &scene.layers {
            out.raw("<details id=\"")?;
            out.target("layer", &layer.id)?;
            out.raw("\" data-rge-layer=\"")?;
            out.text(&layer.id)?;
            out.raw("\"><summary>")?;
            out.text(&layer.label)?;
            out.raw(": qualitative overlay</summary>")?;
            out.image(
                &variant(
                    scene,
                    scene.phases.first().map(|v| v.id.as_str()),
                    Some(&layer.id),
                    None,
                ),
                &layer.label,
            )?;
            out.raw("</details>")?;
        }
        for anchor in &scene.anchors {
            out.raw("<details data-rge-inspector=\"")?;
            out.text(&anchor.id)?;
            out.raw("\" id=\"")?;
            out.target("anchor", &anchor.id)?;
            out.raw("\" data-rge-crop=\"")?;
            out.raw(&format!(
                "{} {} {} {}",
                anchor.crop[0], anchor.crop[1], anchor.crop[2], anchor.crop[3]
            ))?;
            out.raw("\"><summary>")?;
            out.text(&anchor.label)?;
            out.raw("</summary><p>Illustrative point: ")?;
            out.text(&format!(
                "{}, {}; crop: {:?}",
                anchor.point[0], anchor.point[1], anchor.crop
            ))?;
            out.raw("</p>")?;
            for state in &anchor.states {
                out.raw("<section data-rge-state=\"")?;
                out.text(&state.phase)?;
                out.raw("\">")?;
                out.heading(2, &state.title, false)?;
                out.paragraph(&state.body)?;
                out.raw("<dl>")?;
                out.field("Phase", &state.phase)?;
                out.field("Observation", &state.observation)?;
                out.field("Uncertainty", &state.uncertainty)?;
                out.raw("</dl>")?;
                if let (Some(next), Some(label)) = (&state.next_anchor, &state.next_label) {
                    out.reference("anchor", next, label)?;
                }
                out.link(state.technical.as_ref())?;
                out.raw("</section>")?;
            }
            out.raw("</details>")?;
        }
        out.raw("</details>")?;
    }
    if !book.exercises.is_empty() {
        out.raw("<details class=\"rge-exercises\"><summary>Teaching prompts and complete feedback</summary><p>The indications below belong to these authored exercises. They are not a competence score, assurance conclusion or approval.</p>")?;
    }
    for exercise in &book.exercises {
        out.raw("<section id=\"")?;
        out.target("exercise", &exercise.id)?;
        out.raw("\">")?;
        out.heading(1, &exercise.title, true)?;
        out.paragraph(&exercise.prompt)?;
        for answer in &exercise.choices {
            out.raw("<details class=\"rge-answer\"><summary>")?;
            out.text(&answer.label)?;
            out.raw("</summary>")?;
            out.paragraph(&answer.feedback)?;
            let indication = match answer.indication {
                Indication::Appropriate => "appropriate",
                Indication::Adequate => "adequate",
            };
            out.raw("<p><strong>Authored teaching indication: </strong>")?;
            if !answer.selected {
                out.raw("not ")?;
            }
            out.text(indication)?;
            out.raw(" for this prompt.</p></details>")?;
        }
        out.raw("</section>")?;
    }
    if !book.exercises.is_empty() {
        out.raw("</details>")?;
    }
    if !book.comparisons.is_empty() {
        out.raw("<details><summary>Comparison records</summary>")?;
    }
    for comparison in &book.comparisons {
        out.raw("<section>")?;
        out.heading(1, &comparison.title, false)?;
        out.raw("<dl>")?;
        for field in &comparison.fields {
            out.field(&field.label, &field.value)?;
        }
        out.raw("</dl></section>")?;
    }
    if !book.comparisons.is_empty() {
        out.raw("</details>")?;
    }
    out.raw("</section>")?;
    crate::check(cancel)?;
    Ok(out.bytes.into_bytes())
}
