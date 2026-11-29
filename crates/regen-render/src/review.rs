// SPDX-License-Identifier: Apache-2.0
//! Presentation only. The caller supplies attributed notes and their resolved locations;
//! these templates neither read review records nor make or save review decisions.
#[path = "review_page/draft.rs"]
mod draft;
#[path = "review_page/page.rs"]
mod page;
pub use draft::Changed;
pub use page::render;

/// One unannotated studio block, in document order. Byte offsets are half-open;
/// source lines are one-based and inclusive. `section` is absent in the preamble.
#[derive(Debug)]
pub struct RenderedBlock<'a> {
    pub id: &'a str,
    pub kind: &'static str,
    pub bytes: std::ops::Range<usize>,
    pub lines: (usize, usize),
    pub section: Option<&'a str>,
    pub html: String,
}

/// Render Markdown draft blocks with the static page's link, raw HTML
/// and image policy. Returns the counts of policy substitutions. Discard partial
/// output on cancellation; this function owns no session or review state.
pub fn render_blocks(
    markdown: &str,
    cancel: &dyn regen_core::Cancellation,
    mut emit: impl FnMut(RenderedBlock<'_>),
) -> regen_core::Result<Changed> {
    let draft = draft::Draft::parse(markdown, cancel)?;
    let mut changed = Changed::default();
    let marks = std::collections::BTreeMap::new();
    for (i, block) in draft.blocks.iter().enumerate() {
        crate::check(cancel)?;
        emit(RenderedBlock {
            id: &block.id,
            kind: block.kind,
            bytes: block.bytes.clone(),
            lines: draft.lines(&block.bytes),
            section: block.section.map(|s| draft.sections[s].number.as_str()),
            html: draft.block_html(i, &marks, &[], &mut changed),
        });
    }
    Ok(changed)
}

/// Studio shell and assets. Its server supplies the controller and the review state.
pub const STUDIO_HTML: &str = include_str!("review_page/studio/studio.html");
pub const STUDIO_CSS: &str = include_str!("review_page/studio/studio.css");
/// Font files and their license texts, relative to the shell’s `/fonts/` route.
pub const STUDIO_FONTS: &[(&str, &[u8])] = &[
    ("exo-2-OFL.txt", include_bytes!("fonts/exo-2-OFL.txt")),
    (
        "space-grotesk-OFL.txt",
        include_bytes!("fonts/space-grotesk-OFL.txt"),
    ),
    (
        "exo-2-variable.woff2",
        include_bytes!("fonts/exo-2-variable.woff2"),
    ),
    (
        "exo-2-italic-variable.woff2",
        include_bytes!("fonts/exo-2-italic-variable.woff2"),
    ),
    (
        "space-grotesk-variable.woff2",
        include_bytes!("fonts/space-grotesk-variable.woff2"),
    ),
];

const MAX_BLOCKS: usize = 65_536;

#[derive(Debug)]
pub struct Page<'a> {
    pub title: &'a str,
    pub provenance: &'a str,
    pub markdown: &'a str,
    pub notes: &'a [Note<'a>],
}

#[derive(Debug)]
pub struct Note<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub severity: &'a str,
    pub origin: &'a str,
    pub markdown: &'a str,
    pub location: Location<'a>,
}

#[derive(Debug)]
pub enum Location<'a> {
    /// Half-open byte range in the supplied Markdown. Never search for an alternative.
    Span(std::ops::Range<usize>),
    Unplaced(&'a str),
}
