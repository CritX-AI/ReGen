// SPDX-License-Identifier: Apache-2.0
use super::{Format, FrameBox, Path, Vertex, XY, geometry};
use crate::diagram::text::Text;
use regen_core::Result;
use std::collections::BTreeMap;

pub(super) struct Writer {
    format: Format,
    colors: BTreeMap<String, String>,
    out: Text,
}

pub(super) fn latex(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        match c {
            '\\' => s.push_str(r"\textbackslash{}"),
            '{' | '}' | '%' | '$' | '&' | '#' | '_' => {
                s.push('\\');
                s.push(c);
            }
            '^' => s.push_str(r"\textasciicircum{}"),
            '~' => s.push_str(r"\textasciitilde{}"),
            // Avoid ligatures and active punctuation in the surrounding document language.
            '"' => s.push_str(r"\textquotedbl{}"),
            '\'' => s.push_str(r"\textquotesingle{}"),
            '`' => s.push_str(r"\textasciigrave{}"),
            '<' => s.push_str(r"\textless{}"),
            '>' => s.push_str(r"\textgreater{}"),
            '|' => s.push_str(r"\textbar{}"),
            '!' | '?' | ':' | ';' | '-' | '[' | ']' => {
                s.push_str(r"\char");
                s.push_str(&u32::from(c).to_string());
                s.push_str("{}");
            }
            '\n' | '\t' => s.push(' '),
            _ => s.push(c),
        }
    }
    s
}
pub(super) fn typst(text: &str) -> String {
    let mut s = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' | '"' => {
                s.push('\\');
                s.push(c);
            }
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}
fn marker(url: &str, format: Format) -> &'static str {
    let suffix = url.trim_end_matches(')');
    let (tikz, cetz) = if suffix.ends_with("-filled-diamond") {
        ("Diamond", "diamond")
    } else if suffix.ends_with("-diamond") {
        ("Diamond[open]", "diamond")
    } else if suffix.ends_with("-triangle") {
        ("Triangle[open]", "triangle")
    } else if suffix.ends_with("-open") {
        ("Straight Barb", "straight")
    } else if suffix.ends_with("-arrow") {
        ("Triangle", "triangle")
    } else {
        ("", "")
    };
    match format {
        Format::Tikz => tikz,
        Format::Cetz => cetz,
    }
}
impl Writer {
    pub fn new(format: Format, width: f64, maximum: u64) -> Result<Self> {
        let mut w = Self {
            format,
            colors: BTreeMap::new(),
            out: Text::new(maximum),
        };
        let cm = width * 0.75 * 2.54 / 72.;
        w.comment(&format!(
            "Layout width at 9 pt node names: {cm:.1} cm.{}",
            if cm > 8.5 {
                " Wider than an 8.5 cm text column."
            } else {
                ""
            }
        ))?;
        w.out.raw(match format {
            Format::Tikz => include_str!("preamble.tex"),
            Format::Cetz => include_str!("preamble.typ"),
        })?;
        for (role, size) in [
            ("name", 12.),
            ("group", 14.),
            ("prose", 12.),
            ("technical", 9.),
            ("label", 8.),
        ] {
            w.out.raw(&match format {
                Format::Tikz if role=="name"=>String::from("\\tikzset{rg-name/.style={font=\\rgNameFont}}\n"),
                Format::Tikz=>format!("\\tikzset{{rg-{role}/.style={{font=\\fontsize{{{size}\\rgUnit}}{{{:.1}\\rgUnit}}\\selectfont}}}}\n",size*1.2),
                Format::Cetz=>format!("  let size-{role} = {size} * unit\n"),
            })?;
        }
        Ok(w)
    }
    pub fn color(&mut self, name: &str, value: &str) -> Result<()> {
        if let Some(other) = self.colors.get(value) {
            return self.out.raw(&match self.format {
                Format::Tikz => format!("\\colorlet{{{name}}}{{{other}}}\n"),
                Format::Cetz => format!("  let {name} = {other}\n"),
            });
        }
        let hex = value.trim_start_matches('#');
        self.out.raw(&match self.format {
            Format::Tikz => format!("\\definecolor{{{name}}}{{HTML}}{{{hex}}}\n"),
            Format::Cetz => format!("  let {name} = rgb(\"{hex}\")\n"),
        })?;
        self.colors.insert(value.into(), name.into());
        Ok(())
    }
    pub fn style(&mut self, name: &str, palette: &str, edge: bool, ribbon: bool) -> Result<()> {
        let fill = if edge {
            "none".into()
        } else {
            format!("{palette}-fill")
        };
        let stroke = format!("{palette}-stroke");
        if edge && ribbon && self.format == Format::Tikz {
            self.out
                .raw(&format!("\\colorlet{{{name}-ribbon}}{{{stroke}}}\n"))?;
        }
        let ink = format!("{palette}-ink");
        self.out.raw(&match self.format {
            Format::Tikz=>format!("\\tikzset{{{name}/.style={{draw={stroke},fill={fill}}},{name}-text/.style={{text={ink}}}}}\n"),
            Format::Cetz=>format!("  let {name} = (stroke: {stroke} + 0.35pt, fill: {fill})\n  let {name}-text = (fill: {ink},)\n"),
        })
    }
    pub fn coord(&self, (x, y): XY, origin: Option<(&str, &FrameBox)>) -> String {
        let Some((name, bounds)) = origin else {
            return format!("({x:.3},{:.3})", -y);
        };
        let t = bounds.fraction(y);
        // Inside the title area, positions spread out; at either margin they
        // keep a fixed inset. The frame centre stays fixed for asymmetric titles.
        let left = bounds.cx - bounds.width / 2.;
        let half = if x < bounds.cx {
            bounds.cx - bounds.left
        } else {
            bounds.left + bounds.title_width - bounds.cx
        };
        let u = (0.5 + (x - bounds.cx) / (2. * half.max(1.))).clamp(0., 1.);
        let dx = x - left - u * bounds.width;
        let dy = bounds.cy + (t - 0.5) * bounds.height - y;
        match self.format {
            Format::Tikz => format!("([rg port={{{name}}}{{{u:.5}}}{{{t:.5}}}]{dx:.3},{dy:.3})"),
            Format::Cetz => format!(
                "port(\"{name}\", {:.4}%, {:.4}%, {dx:.3}, {dy:.3})",
                u * 100.,
                t * 100.
            ),
        }
    }
    pub fn relative(&self, a: &str, b: &str, dx: f64, dy: f64) -> String {
        match self.format {
            Format::Tikz => format!("($({a}.center)!0.5!({b}.center)+({dx:.3},{dy:.3})$)"),
            Format::Cetz => {
                format!("(to: (\"{a}.center\", 50%, \"{b}.center\"), rel: ({dx:.3},{dy:.3}))")
            }
        }
    }
    pub fn frame(
        &mut self,
        n: &str,
        b: &FrameBox,
        anchor: &str,
        label: &str,
        style: &str,
    ) -> Result<()> {
        let pos = self.coord((b.cx, b.cy), None);
        let (w, height, available) = (b.width, b.height, b.bottom - b.top);
        let inset = w - b.title_width;
        let (tex, typ) = match anchor {
            "middle" => ("\\centering", "center"),
            "end" => ("\\raggedleft", "right"),
            _ => ("\\raggedright", "left"),
        };
        self.out.raw(&match self.format {
            Format::Tikz=>format!("\\rgFrame{{{n}}}{{{pos}}}{{{w:.2}}}{{{height:.2}}}{{{inset:.2}}}{{{available:.2}}}{{{tex}}}{{{}}}\n",latex(label)),
            Format::Cetz=>format!("  let width-{n} = {w:.2}\n  let title-{n} = box(width: (width-{n} - {inset:.2}) * unit, align({typ}, text(size: size-name, ..{style}-text, {})))\n  let growth-{n} = calc.max(0pt, measure(title-{n}).height - {available:.2} * unit)\n  frame(\"{n}\", {pos}, width-{n}, {height:.2} * unit + growth-{n})\n",typst(label)),
        })
    }
    pub fn title(&mut self, n: &str, p: &str, style: &str) -> Result<()> {
        self.out.raw(&match self.format {
            Format::Tikz => format!(
                "\\node[{style}-text,anchor=north west] at {p} {{\\csname title-{n}\\endcsname}};\n"
            ),
            Format::Cetz => {
                format!("  content({p}, title-{n}, anchor: \"north-west\", padding: 0pt)\n")
            }
        })
    }
    pub fn comment(&mut self, text: &str) -> Result<()> {
        self.out.raw(if self.format == Format::Tikz {
            "% "
        } else {
            "  // "
        })?;
        self.out
            .raw(&text.replace(['\r', '\n'], " ").replace('^', "U+005E"))?;
        self.out.raw("\n")
    }
    pub fn label(
        &mut self,
        pos: &str,
        text: &str,
        class: &str,
        anchor: &str,
        style: &str,
    ) -> Result<()> {
        let role = match class {
            "rgd-name" => "name",
            "rgd-technical" => "technical",
            "rgd-group" => "group",
            "rgd-label" => "label",
            _ => "prose",
        };
        let (tikz, cetz) = match anchor {
            "middle" => ("base", "base"),
            "end" => ("base east", "base-east"),
            _ => ("base west", "base-west"),
        };
        let line = match self.format {
            Format::Tikz => format!(
                "\\node[rg-{role},{style}-text,anchor={tikz}] at {pos} {{{}}};\n",
                latex(text)
            ),
            Format::Cetz => format!(
                "  content({pos}, anchor: \"{cetz}\", text(size: size-{role}, ..{style}-text, {}))\n",
                typst(text)
            ),
        };
        self.out.raw(&line)
    }
    pub fn rect(
        &mut self,
        a: &str,
        b: &str,
        radius: f64,
        style: &str,
        class: &str,
        dashed: bool,
    ) -> Result<()> {
        let (tikz, cetz) = match class {
            "rgd-label-mask" => (",draw=none,fill=white", ", stroke: none, fill: white"),
            "rgd-gsn-claim-square" => (",fill=black", ", fill: black"),
            "rgd-terminal" => (",fill=none", ", fill: none"),
            _ => ("", ""),
        };
        let (dash, pattern) = if dashed {
            (
                ",dashed",
                format!(
                    ", stroke: (paint: {style}.stroke.paint, thickness: 0.35pt, dash: \"dashed\")"
                ),
            )
        } else {
            ("", String::new())
        };
        self.out.raw(&match self.format {
            Format::Tikz => {
                format!("\\path[{style}{tikz}{dash},rounded corners={radius:.3}\\rgUnit] {a} rectangle {b};\n")
            }
            Format::Cetz => format!("  rect({a}, {b}, ..{style}{cetz}{pattern}, radius: {radius:.3})\n"),
        })
    }
    pub fn preview_circle(&mut self, center: &str, radius: f64, style: &str) -> Result<()> {
        self.out.raw(&match self.format {
            Format::Tikz => format!("\\path[{style},opacity=.2] {center} circle [radius={radius:.3}\\rgUnit];\n"),
            Format::Cetz => format!("  circle({center}, radius: {radius:.3}, fill: none, stroke: {style}.stroke.paint.transparentize(75%) + 0.35pt)\n"),
        })
    }

    pub fn ellipse(
        &mut self,
        c: &str,
        x: f64,
        y: f64,
        style: &str,
        frame: Option<&str>,
    ) -> Result<()> {
        let (tx, ty, cx, cy) = frame.map_or_else(
            || {
                (
                    format!("{x:.3}\\rgUnit"),
                    String::new(),
                    format!("{x:.3}"),
                    String::new(),
                )
            },
            |n| {
                (
                    format!(".5*\\csname width-{n}\\endcsname"),
                    format!("+.5*\\csname growth-{n}\\endcsname"),
                    format!("width-{n} / 2"),
                    format!(" + growth-{n} / unit / 2"),
                )
            },
        );
        self.out.raw(&match self.format {
            Format::Tikz => {
                format!("\\path[{style}] {c} ellipse [x radius={{{tx}}},y radius={{{y:.3}\\rgUnit{ty}}}];\n")
            }
            Format::Cetz => format!("  circle({c}, radius: ({cx},{y:.3}{cy}), ..{style})\n"),
        })
    }
    pub fn line(
        &mut self,
        points: &[String],
        closed: bool,
        style: &str,
        start: &str,
        end: &str,
        dashed: bool,
    ) -> Result<()> {
        let path = Path {
            closed,
            vertices: points
                .iter()
                .map(|p| Vertex {
                    point: p.clone(),
                    controls: None,
                })
                .collect(),
        };
        self.path(&path, style, start, end, dashed, false)
    }

    pub(super) fn path(
        &mut self,
        path: &Path<String>,
        style: &str,
        start: &str,
        end: &str,
        dashed: bool,
        ribbon: bool,
    ) -> Result<()> {
        use std::fmt::Write as _;
        let (first, rest) = path.vertices.split_first().ok_or_else(geometry)?;
        let closed = path.closed;
        let (a, b) = (marker(start, self.format), marker(end, self.format));
        let line = match self.format {
            Format::Tikz => {
                let arrows = if a.is_empty() && b.is_empty() {
                    String::new()
                } else {
                    format!(",arrows={{{a}-{b}}}")
                };
                let pattern = if dashed { ",dashed" } else { "" };
                let fill = if ribbon {
                    format!(",draw=none,fill={style}-ribbon,fill opacity=.32")
                } else if closed {
                    String::new()
                } else {
                    ",fill=none".into()
                };
                let mut shape = first.point.clone();
                for v in rest {
                    if let Some([a, b]) = &v.controls {
                        let _ = write!(shape, " .. controls {a} and {b} .. {}", v.point);
                    } else {
                        let _ = write!(shape, " -- {}", v.point);
                    }
                }
                if closed {
                    shape.push_str(" -- cycle");
                }
                format!("\\path[{style}{arrows}{pattern}{fill}] {shape};\n")
            }
            Format::Cetz => {
                let mut options = String::new();
                if !a.is_empty() || !b.is_empty() {
                    options.push_str(", mark: (");
                    for (side, symbol, url) in [("start", a, start), ("end", b, end)] {
                        if !symbol.is_empty() {
                            options.push_str(side);
                            options.push_str(": (symbol: \"");
                            options.push_str(symbol);
                            options.push_str("\",");
                            if url.ends_with("-triangle)")
                                || (url.ends_with("-diamond)")
                                    && !url.ends_with("-filled-diamond)"))
                            {
                                options.push_str(" fill: white,");
                            } else if symbol != "straight" {
                                options.push_str(" fill: ");
                                options.push_str(style);
                                options.push_str(".stroke.paint,");
                            }
                            options.push_str("), ");
                        }
                    }
                    options.push(')');
                }
                if dashed {
                    options.push_str(", stroke: (paint: ");
                    options.push_str(style);
                    options.push_str(".stroke.paint, thickness: 0.35pt, dash: \"dashed\")");
                }
                if closed {
                    options.push_str(", close: true");
                } else {
                    options.push_str(", fill: none");
                }
                if path.vertices.iter().any(|v| v.controls.is_some()) {
                    let mut body = String::new();
                    let mut from = first.point.as_str();
                    for v in rest {
                        if let Some([a, b]) = &v.controls {
                            let _ = write!(body, "bezier({from}, {}, {a}, {b}); ", v.point);
                        } else {
                            let _ = write!(body, "line({from}, {}); ", v.point);
                        }
                        from = "()";
                    }
                    if ribbon {
                        format!(
                            "  merge-path({{ {body}}}, stroke: none, fill: {style}.stroke.paint.transparentize(68%){options})\n"
                        )
                    } else {
                        format!("  merge-path({{ {body}}}, ..{style}{options})\n")
                    }
                } else {
                    let points = path
                        .vertices
                        .iter()
                        .map(|v| v.point.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("  line({points}, ..{style}{options})\n")
                }
            }
        };
        self.out.raw(&line)
    }
    pub fn arc(
        &mut self,
        first: &str,
        mid: &str,
        last: &str,
        sweep: f64,
        style: &str,
    ) -> Result<()> {
        self.out.raw(&match self.format {
            Format::Tikz => format!(
                "\\draw[{style},-Triangle] {first} to[bend left={:.2}] {last};\n",
                sweep / 2.
            ),
            Format::Cetz => format!(
                "  arc-through({first}, {mid}, {last}, ..{style}, mark: (end: (symbol: \"triangle\", fill: {style}.stroke.paint)))\n"
            ),
        })
    }
    pub fn finish(mut self) -> Result<Vec<u8>> {
        self.out.raw(match self.format {
            Format::Tikz => "\\end{tikzpicture}\n\\endgroup\n",
            Format::Cetz => "})\n",
        })?;
        Ok(self.out.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_are_text_not_host_code() {
        assert_eq!(
            latex("\\end{tikzpicture}^^25$%&#_~\t"),
            r"\textbackslash{}end\{tikzpicture\}\textasciicircum{}\textasciicircum{}25\$\%\&\#\_\textasciitilde{} "
        );
        assert_eq!(latex("<>|"), r"\textless{}\textgreater{}\textbar{}");
        assert_eq!(
            typst("\"\\\n\t#[]$@*_<a>///* */`"),
            r#""\"\\\n\t#[]$@*_<a>///* */`""#
        );
    }
}
