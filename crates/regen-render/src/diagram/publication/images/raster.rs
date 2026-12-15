// SPDX-License-Identifier: Apache-2.0
use super::{ByteLimit, MIB, Scene, Size, fonts::Used};
use crate::{
    check,
    diagram::{Background, invalid},
};
use regen_core::{BoundedBytes, Cancellation, Error, Result};
use resvg::{tiny_skia, usvg};
use std::{
    io::{self, Write},
    sync::Arc,
};

// The native model and previous outputs (including spare Vec capacity) retain
// at most half the budget. Charge XML and path storage separately from shaped
// glyphs: a short repeated character can expand into many outline points. The
// closed scene has no filters, opacity layers, images or external resources.
// During streaming encoding the tree is gone; a further eighth stays available
// for a result-buffer reallocation. Fixed scratch includes font records and rows.
fn admit(size: Size, markup: u64, labels: u64, memory: u64) -> Result<()> {
    // The caller has bounded pixels, markup and label scalars before this point.
    let canvas = 4 * size.pixels() + 4 * MIB;
    let peak = canvas + 64 * markup + 16_384 * labels;
    for (stage, observed, allowed) in [
        ("canvas", canvas, 3 * (memory / 8)),
        ("canvas, SVG and glyphs", peak, memory / 2),
    ] {
        if observed > allowed {
            return Err(Error::limit(format!(
                "diagram PNG {stage}: {observed} bytes required, {allowed} allowed; split the view or raise memory_bytes"
            )));
        }
    }
    Ok(())
}

pub(super) fn shape(svg: &[u8], faces: Used, cancel: &dyn Cancellation) -> Result<usvg::Tree> {
    let mut options = usvg::Options {
        // usvg shapes the entire chunk for each span. A second fallback
        // search could replace even the explicitly assigned glyphs with
        // another loaded weight that happens to cover the whole chunk.
        font_resolver: usvg::FontResolver {
            select_fallback: Box::new(|_, _, _| None),
            ..usvg::FontResolver::default()
        },
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    for (face, weight) in faces {
        check(cancel)?;
        let source = usvg::fontdb::Source::Binary(Arc::new(face.ttf(weight)));
        if options.fontdb_mut().load_font_source(source).is_empty() {
            return Err(invalid("cannot load a bundled diagram face"));
        }
    }
    check(cancel)?;
    let source = std::str::from_utf8(svg).map_err(|e| invalid(format!("diagram SVG: {e}")))?;
    usvg::Tree::from_str(source, &options).map_err(|e| invalid(format!("diagram SVG: {e}")))
}

pub(super) fn encode(
    scene: Scene,
    size: Size,
    background: Background,
    memory: u64,
    limit: ByteLimit,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    admit(size, scene.svg.len() as u64, scene.labels, memory)?;
    let tree = shape(&scene.svg, scene.faces, cancel)?;
    drop(scene.svg);
    if text_count(tree.root(), cancel)? != scene.lines {
        return Err(invalid(
            "diagram PNG lost a label during shaping; export SVG or change the label",
        ));
    }
    check(cancel)?;
    let mut pixels = tiny_skia::Pixmap::new(size.width, size.height).ok_or_else(|| {
        invalid(format!(
            "invalid diagram PNG canvas: {} by {} pixels",
            size.width, size.height
        ))
    })?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixels.as_mut(),
    );
    drop(tree);
    check(cancel)?;
    compress(pixels, background, limit, cancel)
}

// usvg treats unmatched fonts and missing glyphs as warnings. A publication
// must not silently omit a line or print a replacement box in its place.
fn text_count(group: &usvg::Group, cancel: &dyn Cancellation) -> Result<usize> {
    let mut count = 0;
    for node in group.children() {
        check(cancel)?;
        match node {
            usvg::Node::Text(text) => {
                if text.flattened().children().is_empty()
                    || text
                        .layouted()
                        .iter()
                        .flat_map(|span| &span.positioned_glyphs)
                        .any(|glyph| glyph.id.0 == 0)
                {
                    return Err(invalid(
                        "diagram PNG cannot draw a label; change the label or export SVG",
                    ));
                }
                count += 1;
            }
            usvg::Node::Group(child) => count += text_count(child, cancel)?,
            usvg::Node::Path(_) => (),
            usvg::Node::Image(_) => {
                return Err(invalid("unexpected image in native diagram geometry"));
            }
        }
    }
    Ok(count)
}

// png can flush its last IDAT in Drop. Keep even a failed final write sticky
// so a smaller IEND can never turn a truncated image into a successful result.
struct Sink {
    output: BoundedBytes,
    failure: Option<String>,
}
impl Write for Sink {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.flush()?;
        self.output
            .write(data)
            .inspect_err(|e| self.failure = Some(e.to_string()))
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(error) = &self.failure {
            Err(io::Error::other(error.clone()))
        } else {
            Ok(())
        }
    }
}

fn compress(
    pixels: tiny_skia::Pixmap,
    background: Background,
    limit: ByteLimit,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut sink = Sink {
        output: BoundedBytes::new(limit.maximum),
        failure: None,
    };
    let (width, height) = (pixels.width(), pixels.height());
    let mut encoder = png::Encoder::new(&mut sink, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let error = |e| match e {
        png::EncodingError::IoError(e) => Error::limit(format!("{}: {e}", limit.description)),
        png::EncodingError::LimitsExceeded => Error::limit(format!(
            "diagram PNG encoder limit at {width} by {height} pixels; split the view"
        )),
        _ => invalid(format!("diagram PNG encoding: {e}")),
    };
    let mut writer = encoder.write_header().map_err(error)?;
    let mut stream = writer.stream_writer().map_err(error)?;
    // PNG stores straight RGBA. Take ownership of the premultiplied bytes
    // before converting in place; no additional canvas or uncancellable pass.
    let mut rgba = pixels.take();
    for block in rgba.chunks_mut(64 * 1024) {
        check(cancel)?;
        if background == Background::Transparent {
            for [r, g, b, a] in block.as_chunks_mut::<4>().0 {
                if matches!(*a, 1..=254) {
                    let alpha = u16::from(*a);
                    for channel in [r, g, b] {
                        let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
                        *channel = u8::try_from(straight)
                            .map_err(|e| invalid(format!("diagram PNG channel: {e}")))?;
                    }
                }
            }
        }
        stream.write_all(block).map_err(|e| error(e.into()))?;
    }
    stream.finish().map_err(error)?;
    writer.finish().map_err(error)?;
    Ok(sink.output.into_bytes())
}
