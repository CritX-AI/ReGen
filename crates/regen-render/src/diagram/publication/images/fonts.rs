// SPDX-License-Identifier: Apache-2.0
//! The browser receives WOFF2 faces. The rasterizer sees only their matching
//! static TrueType instances, never the host font database.
use crate::{
    check,
    diagram::{html, invalid, text::Text},
};
use regen_core::{Cancellation, Result};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(super) struct Coverage {
    faces: [Ranges; 4],
}
#[derive(Deserialize)]
struct Ranges {
    #[serde(rename = "nonAscii")]
    ranges: Vec<(u32, u32)>,
}
impl Coverage {
    pub(super) fn load() -> Result<Self> {
        serde_json::from_slice(include_bytes!("../../../fonts/diagram-fonts.json"))
            .map_err(|e| invalid(format!("diagram font coverage: {e}")))
    }

    fn covers(&self, face: Face, c: char) -> bool {
        // SVG collapses horizontal tabs and line breaks to spaces.
        if c.is_ascii() {
            return face != Face::Greek && matches!(c, ' '..='~' | '\t' | '\n');
        }
        let [name, prose, mono, greek] = &self.faces;
        let Ranges { ranges } = match face {
            Face::Name => name,
            Face::Prose => prose,
            Face::Mono => mono,
            Face::Greek => greek,
        };
        let point = u32::from(c);
        let i = ranges.partition_point(|&(_, end)| end < point);
        ranges.get(i).is_some_and(|&(start, _)| start <= point)
    }

    // Make the runs explicit: usvg can otherwise replace a whole line for
    // one missing glyph, while a browser replaces just that glyph.
    pub(super) fn line(
        &self,
        preferred: Face,
        text: &str,
        used: &mut Used,
        out: &mut Text,
    ) -> Result<()> {
        let mut current = preferred;
        let mut remaining = text;
        let mut start = 0;
        for (index, c) in text.char_indices() {
            let face = preferred
                .order()
                .into_iter()
                .find(|&f| self.covers(f, c))
                .ok_or_else(|| {
                    invalid(format!(
                        "diagram image fonts lack U+{:04X}; change the label or export editable source",
                        u32::from(c)
                    ))
                })?;
            if face != current {
                let (run, rest) = remaining.split_at(index - start);
                current.run(preferred, run, used, out)?;
                current = face;
                remaining = rest;
                start = index;
            }
        }
        current.run(preferred, remaining, used, out)
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Face {
    Name,
    Prose,
    Mono,
    Greek,
}
pub(super) type Used = BTreeSet<(Face, &'static str)>;

impl Face {
    fn order(self) -> [Self; 4] {
        match self {
            Self::Name => [self, Self::Prose, Self::Mono, Self::Greek],
            Self::Prose => [self, Self::Name, Self::Mono, Self::Greek],
            Self::Mono | Self::Greek => [Self::Mono, Self::Greek, Self::Name, Self::Prose],
        }
    }

    fn family(self) -> &'static str {
        match self {
            Self::Name => "Space Grotesk",
            Self::Prose => "Exo 2",
            Self::Mono => "Terminess Nerd Font Mono",
            Self::Greek => "Terminess Diagram Greek",
        }
    }

    fn weight(self, role: Self) -> &'static str {
        // Both variable families supply the other role's weight. Terminess
        // has one weight, shared by its primary and Greek subsets.
        let instance = match (self, role) {
            (Self::Name | Self::Prose, Self::Name | Self::Prose) => role,
            _ => self,
        };
        match instance {
            Self::Name => "600",
            Self::Prose => "400",
            Self::Mono | Self::Greek => "500",
        }
    }

    pub(super) fn style(self, role: Self, out: &mut Text) -> Result<()> {
        out.raw(" font-family=\"'")?;
        out.raw(self.family())?;
        out.raw("'\" font-weight=\"")?;
        out.raw(self.weight(role))?;
        out.raw("\"")
    }

    fn run(self, role: Self, text: &str, used: &mut Used, out: &mut Text) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        used.insert((self, self.weight(role)));
        if self == role {
            return out.content(text);
        }
        out.raw("<tspan")?;
        self.style(role, out)?;
        out.raw(">")?;
        out.content(text)?;
        out.raw("</tspan>")
    }

    #[cfg(feature = "diagram-png")]
    pub(super) fn ttf(self, weight: &str) -> &'static [u8] {
        match (self, weight) {
            (Self::Name, "400") => include_bytes!("../../../fonts/space-grotesk-prose.ttf"),
            (Self::Prose, "600") => include_bytes!("../../../fonts/exo-2-headings.ttf"),
            (Self::Name, _) => include_bytes!("../../../fonts/space-grotesk-semibold.ttf"),
            (Self::Prose, _) => include_bytes!("../../../fonts/exo-2-regular.ttf"),
            (Self::Mono, _) => {
                include_bytes!("../../../fonts/terminess-nerd-font-mono-regular.ttf")
            }
            (Self::Greek, _) => include_bytes!("../../../fonts/terminess-diagram-greek.ttf"),
        }
    }

    pub(super) fn embed_used(used: &Used, out: &mut Text, cancel: &dyn Cancellation) -> Result<()> {
        // The ordered set groups weights of each variable font together.
        let mut previous = None;
        for &(face, _) in used {
            if Some(face) != previous {
                let shared_notice = face == Self::Greek && previous == Some(Self::Mono);
                face.embed(out, cancel, shared_notice)?;
                previous = Some(face);
            }
        }
        Ok(())
    }

    fn embed(self, out: &mut Text, cancel: &dyn Cancellation, shared_notice: bool) -> Result<()> {
        let (bytes, notice): (&[u8], &str) = match self {
            Self::Name => (
                include_bytes!("../../../fonts/space-grotesk-variable.woff2"),
                include_str!("../../../fonts/space-grotesk-OFL.txt"),
            ),
            Self::Prose => (
                include_bytes!("../../../fonts/exo-2-variable.woff2"),
                include_str!("../../../fonts/exo-2-OFL.txt"),
            ),
            Self::Mono => (
                include_bytes!("../../../fonts/terminess-nerd-font-mono-regular.woff2"),
                include_str!("../../../fonts/terminess-OFL.txt"),
            ),
            Self::Greek => (
                include_bytes!("../../../fonts/terminess-diagram-greek.woff2"),
                include_str!("../../../fonts/terminess-OFL.txt"),
            ),
        };
        if !shared_notice {
            out.raw("<metadata>")?;
            out.content(notice)?;
            if matches!(self, Self::Mono | Self::Greek) {
                out.content(include_str!("../../../fonts/companion-fonts-NOTICES.txt"))?;
                out.content(include_str!("../../../fonts/ibm-plex-sans-OFL.txt"))?;
                out.content(include_str!("../../../fonts/companion-provenance.json"))?;
                out.content(include_str!("../../../fonts/terminess-provenance.json"))?;
            }
            out.raw("</metadata>")?;
        }
        if self == Self::Greek {
            out.raw("<metadata>")?;
            out.content(include_str!("../../../fonts/diagram-fonts.json"))?;
            out.raw("</metadata>")?;
        }
        out.raw("<style>@font-face{font-family:'")?;
        out.raw(self.family())?;
        out.raw("';font-weight:")?;
        out.raw(match self {
            Self::Name | Self::Prose => "400 600",
            Self::Mono | Self::Greek => "500",
        })?;
        out.raw(";src:url(data:font/woff2;base64,")?;
        // Complete base64 triples at every boundary except the last.
        for chunk in bytes.chunks(3 * 4096) {
            check(cancel)?;
            html::base64(out, chunk)?;
        }
        out.raw(") format('woff2')}</style>")
    }
}
