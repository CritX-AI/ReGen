// SPDX-License-Identifier: Apache-2.0
//! Publication images use the unselected native drawing, never the reader page.
use super::{Config, Figure, Native, figures, geometry};
use crate::check;
use regen_core::{Cancellation, Error, Result, contracts::Limits};

mod fonts;
#[cfg(feature = "diagram-png")]
mod raster;
mod svg;
#[cfg(test)]
mod tests;

/// Standalone, noninteractive image of a view at its native dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Svg,
    #[cfg(feature = "diagram-png")]
    Png,
}

const MIB: u64 = 1 << 20;
const MAX_LABELS: u64 = 16_384;
const TOTAL_LABELS: u64 = 131_072;

/// Render `config.view` or all views in source order. The directory retains the
/// view's original ordinal. System appearance resolves to light; dark is explicit.
/// Both images have a transparent canvas unless `config.background` selects paper.
/// Each CSS pixel becomes one PNG pixel. SVG embeds the faces it uses.
///
/// # Errors
/// Refuses invalid input, unknown views, missing glyphs, cancellation and limit
/// overruns without returning a partial set. The native maximum is 8192 per axis.
/// PNG permits 16,777,216 pixels per view and 67,108,864 per call. Each SVG scene
/// permits 1 MiB and 16,384 visible text scalars (32 MiB and 131,072 per call),
/// with at most 512 scalars per line. Images require at least 1 MiB of memory.
/// `outputs`, `output_bytes`, one eighth of `memory_bytes` for the combined
/// results, and the working memory available for each view can lower these limits.
pub fn render_images(
    source: &[u8],
    config: &Config,
    format: ImageFormat,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<Figure>> {
    check(cancel)?;
    limits.validate_parser_budget()?;
    if limits.memory_bytes < MIB {
        return Err(Error::limit(format!(
            "diagram images require at least {MIB} bytes; raise memory_bytes from {}",
            limits.memory_bytes
        )));
    }
    // Native model, palette and layout get a quarter; the detached drawing
    // tree gets a separate quarter and dies before rasterization. Internal
    // markup is workspace, not a charge against the encoded result length.
    let work = Limits {
        memory_bytes: limits.memory_bytes / 4,
        output_bytes: (limits.memory_bytes / 32).min(limits.stream_bytes),
        ..*limits
    };
    let mut budget = Budget::new(limits);
    let fonts = fonts::Coverage::load()?;
    figures(source, config, &work, cancel, |native| {
        budget.outputs = budget.outputs.checked_sub(1).ok_or_else(|| {
            Error::limit(format!(
                "diagram images: observed {}, allowed {}; select one view or raise outputs",
                limits.outputs + 1,
                limits.outputs
            ))
        })?;
        let size = Size::from_drawing(&native)?;
        #[cfg(feature = "diagram-png")]
        if format == ImageFormat::Png {
            budget.charge_pixels(size)?;
        }
        let embed = format == ImageFormat::Svg;
        let mut writer = svg::Writer::new(
            budget.scene_limit(limits.memory_bytes, embed),
            &native,
            config,
            &fonts,
            cancel,
        );
        let dom = crate::html::drawing_tree(&native.drawing.svg, &work, cancel)?;
        writer.draw(&dom, size, &mut budget.labels)?;
        let scene = writer.finish(embed)?;
        drop(dom);
        drop(native);
        // Both sinks refuse the first write beyond the remaining allowance.
        budget.scenes -= scene.svg.len() as u64;
        check(cancel)?;
        let bytes = match format {
            ImageFormat::Svg => scene.svg,
            #[cfg(feature = "diagram-png")]
            ImageFormat::Png => raster::encode(
                scene,
                size,
                config.background,
                limits.memory_bytes,
                budget.output,
                cancel,
            )?,
        };
        budget.output.maximum -= bytes.len() as u64;
        Ok(bytes)
    })
}

#[derive(Clone, Copy)]
struct ByteLimit {
    maximum: u64,
    description: &'static str,
}

struct Budget {
    outputs: u64,
    output: ByteLimit,
    scenes: u64,
    labels: u64,
    #[cfg(feature = "diagram-png")]
    pixels: u64,
}

impl Budget {
    fn new(limits: &Limits) -> Self {
        Self {
            outputs: limits.outputs,
            output: ByteLimit {
                maximum: limits.output_bytes.min(limits.memory_bytes / 8),
                description: match limits.output_bytes.cmp(&(limits.memory_bytes / 8)) {
                    std::cmp::Ordering::Less => {
                        "diagram image bytes remaining (select one view or raise output_bytes)"
                    }
                    std::cmp::Ordering::Greater => {
                        "diagram image bytes remaining (select one view or raise memory_bytes)"
                    }
                    std::cmp::Ordering::Equal => {
                        "diagram image bytes remaining (select one view or raise output_bytes and memory_bytes)"
                    }
                },
            },
            scenes: 32 * MIB,
            labels: TOTAL_LABELS,
            #[cfg(feature = "diagram-png")]
            pixels: 67_108_864,
        }
    }

    fn scene_limit(&self, memory: u64, embed: bool) -> ByteLimit {
        // Prefer fixed guidance on ties: raising a setting cannot help.
        let fixed = if self.scenes < MIB {
            ByteLimit {
                maximum: self.scenes,
                description: "diagram scene bytes remaining (fixed 33554432 per call; select fewer views)",
            }
        } else {
            ByteLimit {
                maximum: MIB,
                description: "diagram scene bytes (fixed per view; split the view)",
            }
        };
        let workspace = memory / 32;
        if embed && self.output.maximum < fixed.maximum && self.output.maximum < workspace {
            return self.output;
        }
        if workspace < fixed.maximum {
            return ByteLimit {
                maximum: workspace,
                description: if embed && self.output.maximum == workspace {
                    "diagram scene and remaining output bytes (split the view or raise memory_bytes and check output_bytes)"
                } else {
                    "diagram scene bytes (split the view or raise memory_bytes)"
                },
            };
        }
        fixed
    }
}

#[derive(Clone, Copy)]
struct Size {
    width: u32,
    height: u32,
}
impl Size {
    fn from_drawing(native: &Native<'_>) -> Result<Self> {
        let axis = |key: &str| {
            native
                .drawing
                .geometry
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(geometry)
        };
        Ok(Self {
            width: axis("width")?,
            height: axis("height")?,
        })
    }

    #[cfg(feature = "diagram-png")]
    fn pixels(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

#[cfg(feature = "diagram-png")]
impl Budget {
    fn charge_pixels(&mut self, size: Size) -> Result<()> {
        if size.width > 8192 || size.height > 8192 || size.pixels() > 16_777_216 {
            return Err(Error::limit(format!(
                "diagram PNG: {} by {} ({} pixels), fixed limits 8192 per axis and 16777216 pixels; split the view",
                size.width,
                size.height,
                size.pixels()
            )));
        }
        self.pixels = self.pixels.checked_sub(size.pixels()).ok_or_else(|| {
            Error::limit(format!(
                "diagram PNG pixels: observed {}, fixed limit 67108864 per call; select fewer views",
                67_108_864 - self.pixels + size.pixels()
            ))
        })?;
        Ok(())
    }
}

struct Scene {
    svg: Vec<u8>,
    #[cfg(feature = "diagram-png")]
    labels: u64,
    #[cfg(feature = "diagram-png")]
    lines: usize,
    #[cfg(feature = "diagram-png")]
    faces: fonts::Used,
}
