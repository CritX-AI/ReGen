// SPDX-License-Identifier: Apache-2.0
//! Making the variants of one original.
//!
//! Per original: the format by its signature; the frame size from the file's
//! own header; the stated limits checked; the orientation read; the widths
//! capped at the oriented width (the recipe's widths are already sorted and
//! distinct, capping can only repeat the original's width, which is kept
//! once); the working memory estimated and admitted; one decode; each
//! variant resampled from the decoded pixels and encoded. The original's
//! bytes are only read.
//!
//! Height rule: a variant of width `w` of an oriented original of `W x H`
//! pixels is `max(1, floor((2 * H * w + W) / (2 * W)))` pixels high, that is
//! `H * w / W` rounded half up. A variant as wide as the original keeps its
//! pixels without resampling.
//!
//! Colour: 16-bit samples become 8-bit (`round(v / 257)`); grey stays grey;
//! an alpha channel whose pixels are all opaque is dropped; transparency is
//! kept for PNG output, resampled with premultiplied alpha, and for JPEG
//! output is either flattened onto the recipe's explicit background or the
//! original is refused. An embedded ICC profile is carried into every variant
//! only if its colour space matches the encoded samples; other metadata
//! (Exif, including any location, XMP, text) is not forwarded.
use std::io::{Cursor, Write};
use std::num::Saturating;

use image::{
    ExtendedColorType, ImageDecoder, ImageEncoder,
    codecs::{
        jpeg::{JpegDecoder, JpegEncoder},
        png::{CompressionType, FilterType, PngDecoder, PngEncoder},
    },
    metadata::Orientation,
};
use sha2::{Digest, Sha256};

use crate::{
    recipe::{Output, VariantSpec, hex},
    refusal::Refusal,
    resample,
    scan::{self, Format},
};

/// The stated limits for one original. Each is checked before the memory
/// it protects is allocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of one original file.
    pub original_bytes: u64,
    /// Width and height of an original, in pixels.
    pub dimension: u32,
    /// Pixels of an original (width times height).
    pub pixels: u64,
    /// Bytes of an original's decoded pixels.
    pub decoded_bytes: u64,
    /// Bytes of one encoded variant.
    pub encoded_bytes: u64,
    /// Bytes of an embedded ICC profile carried into the variants.
    pub icc_bytes: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            original_bytes: 256 * 1024 * 1024,
            dimension: 32_768,
            pixels: 50_000_000,
            decoded_bytes: 200 * 1024 * 1024,
            encoded_bytes: 64 * 1024 * 1024,
            icc_bytes: 1024 * 1024,
        }
    }
}

/// One made variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub width: u32,
    pub height: u32,
    pub media_type: &'static str,
    pub sha256: String,
    pub data: Vec<u8>,
}

/// The variants of one original, in ascending width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Width and height with the orientation applied.
    pub width: u32,
    pub height: u32,
    pub variants: Vec<Variant>,
}

/// What an original looks like before its pixels are decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    /// Samples per pixel after decoding.
    pub channels: u32,
    /// Bytes per sample after decoding.
    pub sample_bytes: u32,
    pub progressive: bool,
    coefficient_bytes: u64,
    profile_charge: u64,
    png_profile: Option<(usize, usize)>,
}

fn png_header(bytes: &[u8], icc_limit: u64) -> Result<Header, Refusal> {
    let field = |at: usize| -> Option<u32> {
        let slice: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(slice))
    };
    if bytes.get(12..16) != Some(b"IHDR".as_slice()) {
        return Err(Refusal::input(
            if bytes.len() < 16 {
                "truncated"
            } else {
                "malformed"
            },
            "the PNG file does not begin with its image header",
            "export the original again from its source",
        ));
    }
    let (Some(width), Some(height), Some(depth), Some(color)) = (
        field(16),
        field(20),
        bytes.get(24).copied(),
        bytes.get(25).copied(),
    ) else {
        return Err(Refusal::input(
            "truncated",
            "the PNG file ends inside its image header",
            "copy or export the original again completely",
        ));
    };
    let metadata = crate::png_metadata::scan(bytes)?;
    let channels = match color {
        0 => 1 + u32::from(metadata.trns),
        2 => 3 + u32::from(metadata.trns),
        4 => 2,
        3 | 6 => 4,
        _ => {
            return Err(Refusal::input(
                "malformed",
                format!("the PNG image header names colour type {color}"),
                "export the original again from its source",
            ));
        }
    };
    if width == 0 || height == 0 {
        return Err(Refusal::input(
            "malformed",
            "the PNG image header gives a width or height of zero",
            "export the original again from its source",
        ));
    }
    Ok(Header {
        format: Format::Png,
        width,
        height,
        channels,
        sample_bytes: if depth == 16 { 2 } else { 1 },
        progressive: false,
        coefficient_bytes: 0,
        profile_charge: if metadata.profile.is_some() {
            icc_limit
        } else {
            0
        },
        png_profile: metadata.profile,
    })
}

/// Read the header and check the limits that need no decoder.
///
/// # Errors
/// A refusal naming the format problem or the limit.
pub fn header(bytes: &[u8], limits: &Limits) -> Result<Header, Refusal> {
    let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if length > limits.original_bytes {
        return Err(Refusal::limit(
            "original_bytes",
            length,
            limits.original_bytes,
            "the original file is larger than the helper reads",
            "reduce the original's file size or split it out of the recipe",
        ));
    }
    let header = match scan::format(bytes)? {
        Format::Png => png_header(bytes, limits.icc_bytes)?,
        Format::Jpeg => {
            let frame = scan::jpeg(bytes)?;
            if frame.icc_bytes > limits.icc_bytes {
                return Err(icc_limit(frame.icc_bytes, limits.icc_bytes));
            }
            Header {
                format: Format::Jpeg,
                width: frame.width,
                height: frame.height,
                channels: if frame.components == 1 { 1 } else { 3 },
                sample_bytes: 1,
                progressive: frame.progressive,
                coefficient_bytes: if frame.progressive || frame.separate_scans {
                    frame.coefficient_bytes
                } else {
                    0
                },
                profile_charge: frame.icc_bytes,
                png_profile: None,
            }
        }
    };
    let side = header.width.max(header.height);
    if side > limits.dimension {
        return Err(Refusal::limit(
            "dimension",
            u64::from(side),
            u64::from(limits.dimension),
            format!(
                "the original declares {} x {} pixels",
                header.width, header.height
            ),
            "scale the original down before adding it to the recipe",
        ));
    }
    let pixels = u64::from(header.width) * u64::from(header.height);
    if pixels > limits.pixels {
        return Err(Refusal::limit(
            "pixels",
            pixels,
            limits.pixels,
            format!(
                "the original declares {} x {} pixels",
                header.width, header.height
            ),
            "scale the original down before adding it to the recipe",
        ));
    }
    let decoded = decoded_bytes(&header);
    if decoded > limits.decoded_bytes {
        return Err(Refusal::limit(
            "decoded_bytes",
            decoded,
            limits.decoded_bytes,
            "the original's decoded pixels would need more memory than allowed",
            "scale the original down, or save it with 8-bit samples",
        ));
    }
    Ok(header)
}

fn oriented(orientation: Orientation, width: u32, height: u32) -> (u32, u32) {
    match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    }
}

/// Width and height of each variant of an oriented original.
#[must_use]
pub fn targets(widths: &[u32], width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut targets: Vec<(u32, u32)> = Vec::new();
    for &requested in widths {
        let target = requested.min(width);
        if targets.last().is_some_and(|(last, _)| *last == target) {
            continue;
        }
        let numerator = 2 * u64::from(height) * u64::from(target) + u64::from(width);
        let target_height = (numerator / (2 * u64::from(width))).max(1);
        targets.push((target, u32::try_from(target_height).unwrap_or(u32::MAX)));
    }
    targets
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
    /// Colour channels only (alpha absent or all opaque).
    Opaque,
    /// Keep alpha (PNG output with transparency).
    Alpha,
    /// Flatten onto a background into RGB.
    Flatten([f32; 3]),
}

struct Pixels<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    channels: usize,
    orientation: Orientation,
}
impl Pixels<'_> {
    fn has_alpha(&self) -> bool {
        self.channels == 2 || self.channels == 4
    }
    fn color_channels(&self) -> usize {
        if self.has_alpha() {
            self.channels - 1
        } else {
            self.channels
        }
    }
    /// Index of the raw pixel shown at oriented `(x, y)`.
    fn index(&self, x: usize, y: usize) -> usize {
        let (w, h) = (self.width, self.height);
        let (rx, ry) = match self.orientation {
            Orientation::NoTransforms => (x, y),
            Orientation::FlipHorizontal => (w - 1 - x, y),
            Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
            Orientation::FlipVertical => (x, h - 1 - y),
            Orientation::Rotate90FlipH => (y, x),
            Orientation::Rotate90 => (y, h - 1 - x),
            Orientation::Rotate270FlipH => (w - 1 - y, h - 1 - x),
            Orientation::Rotate270 => (w - 1 - y, x),
        };
        ry * w + rx
    }
    fn pixel(&self, x: usize, y: usize) -> &[u8] {
        let at = self.index(x, y) * self.channels;
        self.data.get(at..at + self.channels).unwrap_or_default()
    }
    /// One oriented row as working samples for `plan`.
    fn row(&self, y: usize, oriented_width: usize, plan: Plan, out: &mut [f32]) {
        let color = self.color_channels();
        let stride = match plan {
            Plan::Opaque => color,
            Plan::Alpha => self.channels,
            Plan::Flatten(_) => 3,
        };
        for (x, target) in (0..oriented_width).zip(out.chunks_exact_mut(stride)) {
            let pixel = self.pixel(x, y);
            let alpha = if self.has_alpha() {
                pixel.get(color).map_or(255.0, |a| f32::from(*a))
            } else {
                255.0
            };
            match plan {
                Plan::Opaque => {
                    for (sample, value) in target.iter_mut().zip(pixel) {
                        *sample = f32::from(*value);
                    }
                }
                Plan::Alpha => {
                    for (sample, value) in target.iter_mut().zip(pixel).take(color) {
                        *sample = f32::from(*value) * alpha / 255.0;
                    }
                    if let Some(last) = target.last_mut() {
                        *last = alpha;
                    }
                }
                Plan::Flatten(background) => {
                    for (index, (sample, back)) in target.iter_mut().zip(background).enumerate() {
                        let value = pixel
                            .get(if color == 1 { 0 } else { index })
                            .map_or(0.0, |v| f32::from(*v));
                        *sample = (value * alpha + back * (255.0 - alpha)) / 255.0;
                    }
                }
            }
        }
    }
}

/// Convert working samples to output bytes, undoing premultiplication.
fn store(samples: &[f32], plan: Plan, stride: usize, out: &mut Vec<u8>) {
    if plan == Plan::Alpha {
        for pixel in samples.chunks_exact(stride) {
            let alpha = pixel.last().copied().unwrap_or(0.0).clamp(0.0, 255.0);
            let (colour, _) = pixel.split_at(stride - 1);
            for value in colour {
                out.push(if alpha > 0.0 {
                    resample::to_u8(value * 255.0 / alpha)
                } else {
                    0
                });
            }
            out.push(resample::to_u8(alpha));
        }
    } else {
        out.extend(samples.iter().map(|value| resample::to_u8(*value)));
    }
}

pub(crate) fn icc_limit(observed: u64, allowed: u64) -> Refusal {
    Refusal::limit(
        "icc_bytes",
        observed,
        allowed,
        "the original's embedded colour profile is too large",
        "convert the original to sRGB with a compact profile",
    )
}

pub(crate) fn reserve_bounded(data: &mut Vec<u8>, count: usize, limit: u64) -> std::io::Result<()> {
    let needed = data
        .len()
        .checked_add(count)
        .ok_or_else(|| std::io::Error::other("size overflow"))?;
    if needed > data.capacity() {
        let capacity = data
            .capacity()
            .saturating_mul(2)
            .max(needed)
            .min(usize::try_from(limit).unwrap_or(usize::MAX));
        data.try_reserve_exact(capacity - data.len())
            .map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// A writer that refuses to grow beyond a stated number of bytes.
pub(crate) struct Bounded {
    data: Vec<u8>,
    limit: u64,
    exceeded: Option<u64>,
}
impl Bounded {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            data: Vec::new(),
            limit,
            exceeded: None,
        }
    }
    pub(crate) fn finish(self) -> Result<Vec<u8>, u64> {
        self.exceeded.map_or(Ok(self.data), Err)
    }
}
impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let total = self.data.len().saturating_add(bytes.len());
        if u64::try_from(total).unwrap_or(u64::MAX) > self.limit {
            self.exceeded.get_or_insert(total as u64);
            return Err(std::io::Error::other("encoded output limit"));
        }
        reserve_bounded(&mut self.data, bytes.len(), self.limit)?;
        self.data.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn malformed(error: &image::ImageError) -> Refusal {
    let text = error.to_string();
    let truncated = matches!(error, image::ImageError::IoError(io) if io.kind() == std::io::ErrorKind::UnexpectedEof)
        || text.contains("EOF")
        || text.contains("eof")
        || text.contains("unexpected end");
    if truncated {
        Refusal::input(
            "truncated",
            format!("the image data ends early: {text}"),
            "copy or export the original again completely",
        )
    } else {
        Refusal::input(
            "malformed",
            format!("the image cannot be decoded: {text}"),
            "export the original again from its source",
        )
    }
}

fn codec_error(error: &image::ImageError, allowance: u64) -> Refusal {
    if matches!(error, image::ImageError::Limits(_)) {
        Refusal {
            kind: crate::refusal::Kind::Limit,
            code: "working_memory",
            limit: Some("working_memory"),
            observed: None, // The codec does not return the attempted allocation.
            allowed: Some(allowance),
            message: "the decoder exhausted its scratch allowance".into(),
            remedy: "scale the original down or remove unnecessary metadata",
        }
    } else {
        malformed(error)
    }
}

struct CodecDecoder<'a> {
    image: Box<dyn ImageDecoder + 'a>,
    allowance: u64,
}

impl<'a> CodecDecoder<'a> {
    fn png(bytes: &'a [u8], dimension: u32, allowance: u64) -> Result<Self, Refusal> {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(dimension);
        limits.max_image_height = Some(dimension);
        limits.max_alloc = Some(allowance);
        let image = PngDecoder::with_metadata_policy(Cursor::new(bytes), limits, true)
            .map_err(|e| codec_error(&e, allowance))?;
        Ok(Self {
            image: Box::new(image),
            allowance,
        })
    }

    fn read(self, data: &mut [u8]) -> Result<(), Refusal> {
        self.image
            .read_image_boxed(data)
            .map_err(|e| codec_error(&e, self.allowance))
    }
}

/// The helper that makes variants by one specification.
#[derive(Clone, Debug)]
pub struct Engine {
    pub spec: VariantSpec,
    pub limits: Limits,
    /// Variants of one original made at the same time.
    pub workers: usize,
}

// Codec tables, row buffers and compressed metadata coexist with the frame.
fn decoded_bytes(header: &Header) -> u64 {
    (u64::from(header.width) * u64::from(header.height))
        .saturating_mul(u64::from(header.channels) * u64::from(header.sample_bytes))
}

fn decoder_scratch(header: &Header, input: u64) -> u64 {
    let row = u64::from(header.width);
    (1024 * 1024 + 1024 * row)
        .saturating_add(input.saturating_mul(4))
        .saturating_add(header.coefficient_bytes)
        .saturating_add(header.profile_charge.saturating_mul(3))
}

pub(crate) fn admit(needed: u64, allowed: u64) -> Result<(), Refusal> {
    if needed <= allowed {
        return Ok(());
    }
    Err(Refusal::limit(
        "working_memory",
        needed,
        allowed,
        "making this original's variants would exceed the helper's working memory",
        "give the helper more memory or scale the original down",
    ))
}

// Both the original with its decoded pixels and the decoder scratch are
// nonzero. Checking their sum distinguishes overflow from an exact u64::MAX.
fn admit_peak(base: u64, scratch: u64, budget: u64) -> Result<(), Refusal> {
    let Some(needed) = base.checked_add(scratch) else {
        return Err(Refusal {
            kind: crate::refusal::Kind::Limit,
            code: "working_memory",
            limit: Some("working_memory"),
            observed: None,
            allowed: Some(budget),
            message: "the working memory estimate exceeds the largest possible budget".into(),
            remedy: "lower the ICC profile limit, reduce the variant widths or scale the original down",
        });
    };
    admit(needed, budget)
}

/// Bytes allocated when making the variants of an original of `header` into
/// `targets`, with `workers` variants made at the same time. Estimates above
/// `u64::MAX` return `u64::MAX`; [`Engine::make`] refuses them at any budget.
#[must_use]
pub fn working_memory(
    header: &Header,
    original_bytes: u64,
    oriented: (u32, u32),
    targets: &[(u32, u32)],
    workers: usize,
    output: Output,
) -> u64 {
    let scratch = decoder_scratch(header, original_bytes)
        .max(variant_scratch(header, oriented, targets, workers, output));
    original_bytes
        .saturating_add(decoded_bytes(header))
        .saturating_add(scratch)
}

fn variant_scratch(
    header: &Header,
    oriented: (u32, u32),
    targets: &[(u32, u32)],
    workers: usize,
    output: Output,
) -> u64 {
    let mut retained = Saturating(0);
    let profile = Saturating(header.profile_charge);
    let channels = u64::from(header.channels.max(3));
    let mut per_variant: Vec<_> = targets
        .iter()
        .map(|&(width, height)| {
            let raw = Saturating(u64::from(width) * u64::from(height)) * Saturating(channels);
            let resampling = resample::working_bytes(
                usize::try_from(channels).unwrap_or(4),
                (
                    usize::try_from(oriented.0).unwrap_or(usize::MAX),
                    usize::try_from(oriented.1).unwrap_or(usize::MAX),
                ),
                (
                    usize::try_from(width).unwrap_or(usize::MAX),
                    usize::try_from(height).unwrap_or(usize::MAX),
                ),
            );
            // At most 64 entropy symbols per 8x8 JPEG block, each up to
            // 32 bits including magnitude, doubled for byte stuffing.
            let encoded = match output {
                Output::Jpeg { .. } => {
                    Saturating(u64::from(width.div_ceil(8)) * u64::from(height.div_ceil(8)))
                        * Saturating(channels)
                        * Saturating(512)
                }
                Output::Png => Saturating(2) * (raw + Saturating(u64::from(height))),
            } + Saturating(2) * profile
                + Saturating(65536);
            retained += Saturating(2) * encoded;
            // Include overlapping allocations when a bounded writer grows,
            // profile compression, streaming deflate state and filter rows.
            raw + Saturating(2) * Saturating(resampling)
                + encoded
                + Saturating(3) * profile
                + Saturating(1024 * 1024 + 32 * u64::from(width))
        })
        .collect();
    per_variant.sort_unstable_by(|a, b| b.cmp(a));
    let parallel = per_variant
        .into_iter()
        .take(workers.max(1))
        .fold(Saturating(0), std::ops::Add::add);
    (profile + retained + parallel).0
}

impl Engine {
    #[must_use]
    pub fn new(spec: VariantSpec) -> Self {
        Self {
            spec,
            limits: Limits::default(),
            workers: 1,
        }
    }

    /// Make every variant of one original within `budget` bytes of working
    /// memory (see [`working_memory`]).
    ///
    /// # Errors
    /// A refusal naming the problem, the limit and the remedy.
    pub fn make(&self, bytes: &[u8], budget: u64) -> Result<Made, Refusal> {
        self.make_declared(bytes, budget, &|_| Ok(u64::MAX))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the per-original steps read best in their stated order"
    )]
    pub(crate) fn make_declared(
        &self,
        bytes: &[u8],
        budget: u64,
        declared: &(impl Fn(u32) -> Result<u64, Refusal> + Sync),
    ) -> Result<Made, Refusal> {
        let header = header(bytes, &self.limits)?;
        let input = bytes.len() as u64;
        let scratch = decoder_scratch(&header, input);
        let base = input.saturating_add(decoded_bytes(&header));
        admit_peak(base, scratch, budget)?;
        let png_icc = header
            .png_profile
            .map(|range| crate::png_metadata::inflate(bytes, range, self.limits.icc_bytes))
            .transpose()?;
        let mut decoder = match header.format {
            Format::Jpeg => CodecDecoder {
                image: Box::new(JpegDecoder::new(Cursor::new(bytes)).map_err(|e| malformed(&e))?),
                allowance: scratch,
            },
            Format::Png => {
                // PNG's counter covers buffered chunks and rows, not every
                // allocation (nor our profile and pixel buffers).
                let codec_allowance = 2 * input + 256 * 1024 + 128 * u64::from(header.width);
                CodecDecoder::png(bytes, self.limits.dimension, codec_allowance)?
            }
        };
        let (width, height) = decoder.image.dimensions();
        if (width, height) != (header.width, header.height) {
            return Err(Refusal::input(
                "malformed",
                "the decoder reads other dimensions than the file's header declares",
                "export the original again from its source",
            ));
        }
        let orientation = decoder.image.orientation().map_err(|e| malformed(&e))?;
        let icc = match header.format {
            Format::Png => png_icc,
            Format::Jpeg if header.profile_charge != 0 => {
                let profile = decoder.image.icc_profile().map_err(|e| malformed(&e))?;
                if profile.as_ref().map_or(0, |p| p.len() as u64) != header.profile_charge {
                    return Err(Refusal::input(
                        "malformed",
                        "incomplete JPEG colour profile",
                        "export the original again with a complete profile",
                    ));
                }
                profile
            }
            Format::Jpeg => None,
        };
        let (oriented_width, oriented_height) = oriented(orientation, width, height);
        let targets = targets(&self.spec.widths, oriented_width, oriented_height);
        let total = decoder.image.total_bytes();
        if total > self.limits.decoded_bytes {
            return Err(Refusal::limit(
                "decoded_bytes",
                total,
                self.limits.decoded_bytes,
                "the original's decoded pixels would need more memory than allowed",
                "scale the original down, or save it with 8-bit samples",
            ));
        }
        let variant_scratch = variant_scratch(
            &header,
            (oriented_width, oriented_height),
            &targets,
            self.workers,
            self.spec.output,
        );
        admit_peak(base, variant_scratch, budget)?;
        let color = decoder.image.color_type();
        let channels = usize::from(color.channel_count());
        let sample_bytes = usize::from(color.bytes_per_pixel()) / channels.max(1);
        let length = usize::try_from(total).unwrap_or(usize::MAX);
        let mut data = Vec::new();
        data.try_reserve_exact(length).map_err(|_error| {
            Refusal::limit(
                "working_memory",
                total,
                budget,
                "the decoded pixels could not be allocated",
                "give the helper more memory or scale the original down",
            )
        })?;
        data.resize(length, 0);
        decoder.read(&mut data)?;
        let transparent = color.has_alpha()
            && data
                .chunks_exact(channels * sample_bytes)
                .any(|pixel| pixel.iter().rev().take(sample_bytes).any(|b| *b != 255));
        if sample_bytes == 2 {
            // Native-endian 16-bit samples to 8 bits, rounding v / 257, in place.
            let samples = data.len() / 2;
            for index in 0..samples {
                let pair = [
                    data.get(2 * index).copied().unwrap_or(0),
                    data.get(2 * index + 1).copied().unwrap_or(0),
                ];
                let value = u32::from(u16::from_ne_bytes(pair));
                if let Some(target) = data.get_mut(index) {
                    *target = u8::try_from((value * 255 + 32_895) >> 16).unwrap_or(u8::MAX);
                }
            }
            data.truncate(samples);
        } else if sample_bytes != 1 {
            return Err(Refusal::input(
                "unsupported_samples",
                format!("the original's samples are {color:?}"),
                "save the original with 8-bit or 16-bit integer samples",
            ));
        }
        let pixels = Pixels {
            data: &data,
            width: usize::try_from(width).unwrap_or(usize::MAX),
            height: usize::try_from(height).unwrap_or(usize::MAX),
            channels,
            orientation,
        };
        let plan = match (transparent, self.spec.output) {
            (false, _) => Plan::Opaque,
            (true, Output::Png) => Plan::Alpha,
            (
                true,
                Output::Jpeg {
                    background: Some([r, g, b]),
                    ..
                },
            ) => Plan::Flatten([f32::from(r), f32::from(g), f32::from(b)]),
            (
                true,
                Output::Jpeg {
                    background: None, ..
                },
            ) => {
                return Err(Refusal::input(
                    "transparency",
                    "the original has transparent pixels and JPEG cannot keep them",
                    "make PNG variants, or give the recipe's JPEG output an explicit \"background\" colour to flatten onto",
                ));
            }
        };
        if let Some(profile) = &icc {
            let gray = pixels.color_channels() == 1 && !matches!(plan, Plan::Flatten(_));
            let expected = if gray { b"GRAY" } else { b"RGB " };
            if profile.get(16..20) != Some(expected) {
                return Err(Refusal::input(
                    "icc_colour_space",
                    "the colour profile does not describe the variant's encoded samples",
                    "keep the original colour space or convert the original to RGB with a matching profile",
                ));
            }
        }
        let made = self.encode_all(&pixels, plan, &targets, icc.as_deref(), declared)?;
        Ok(Made {
            width: oriented_width,
            height: oriented_height,
            variants: made,
        })
    }

    fn encode_all(
        &self,
        pixels: &Pixels<'_>,
        plan: Plan,
        targets: &[(u32, u32)],
        icc: Option<&[u8]>,
        declared: &(impl Fn(u32) -> Result<u64, Refusal> + Sync),
    ) -> Result<Vec<Variant>, Refusal> {
        let mut made = Vec::with_capacity(targets.len());
        for group in targets.chunks(self.workers.max(1)) {
            let results: Vec<Result<Variant, Refusal>> = if group.len() == 1 {
                group
                    .iter()
                    .map(|target| self.variant(pixels, plan, *target, icc, declared(target.0)?))
                    .collect()
            } else {
                std::thread::scope(|scope| {
                    let handles: Vec<_> = group
                        .iter()
                        .map(|target| {
                            scope.spawn(move || {
                                self.variant(pixels, plan, *target, icc, declared(target.0)?)
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|handle| {
                            handle.join().unwrap_or_else(|_| {
                                Err(Refusal::input(
                                    "internal",
                                    "a variant worker stopped unexpectedly",
                                    "report this to the ReGen maintainers with the original",
                                ))
                            })
                        })
                        .collect()
                })
            };
            for result in results {
                made.push(result?);
            }
        }
        Ok(made)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "resampling and encoding one variant, in order"
    )]
    fn variant(
        &self,
        pixels: &Pixels<'_>,
        plan: Plan,
        (width, height): (u32, u32),
        icc: Option<&[u8]>,
        declared: u64,
    ) -> Result<Variant, Refusal> {
        let source = match pixels.orientation {
            Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH => (pixels.height, pixels.width),
            _ => (pixels.width, pixels.height),
        };
        let stride = match plan {
            Plan::Opaque => pixels.color_channels(),
            Plan::Alpha => pixels.channels,
            Plan::Flatten(_) => 3,
        };
        let target = (
            usize::try_from(width).unwrap_or(usize::MAX),
            usize::try_from(height).unwrap_or(usize::MAX),
        );
        let length = target.0 * target.1 * stride;
        let mut out = Vec::new();
        out.try_reserve_exact(length).map_err(|_error| {
            Refusal::limit(
                "working_memory",
                u64::try_from(length).unwrap_or(u64::MAX),
                0,
                "a variant's pixels could not be allocated",
                "give the helper more memory",
            )
        })?;
        if target == source {
            let mut row = vec![0.0f32; source.0 * stride];
            for y in 0..source.1 {
                if plan == Plan::Alpha {
                    // Without resampling the samples are copied as they are.
                    for x in 0..source.0 {
                        out.extend_from_slice(pixels.pixel(x, y));
                    }
                } else {
                    pixels.row(y, source.0, plan, &mut row);
                    store(&row, plan, stride, &mut out);
                }
            }
        } else {
            resample::resample(
                stride,
                source,
                target,
                |y, samples| pixels.row(y, source.0, plan, samples),
                |samples| store(samples, plan, stride, &mut out),
            );
        }
        let color = match (stride, self.spec.output) {
            (1, _) => ExtendedColorType::L8,
            (2, _) => ExtendedColorType::La8,
            (4, _) => ExtendedColorType::Rgba8,
            _ => ExtendedColorType::Rgb8,
        };
        let limit = self.limits.encoded_bytes.min(declared);
        let mut writer = Bounded::new(limit);
        let encoded = match self.spec.output {
            Output::Jpeg { quality, .. } => {
                let mut encoder = JpegEncoder::new_with_quality(&mut writer, quality);
                if let Some(icc) = icc {
                    let _ = encoder.set_icc_profile(icc.to_vec());
                }
                encoder.write_image(&out, width, height, color)
            }
            Output::Png => {
                let mut encoder = PngEncoder::new_with_quality(
                    &mut writer,
                    CompressionType::Default,
                    FilterType::Adaptive,
                );
                if let Some(icc) = icc {
                    let _ = encoder.set_icc_profile(icc.to_vec());
                }
                encoder.write_image(&out, width, height, color)
            }
        };
        drop(out);
        if let Some(attempted) = writer.exceeded {
            return Err(Refusal::limit(
                if declared < self.limits.encoded_bytes {
                    "declared_output_bytes"
                } else {
                    "encoded_bytes"
                },
                attempted,
                limit,
                format!("the {width} pixel wide variant encodes to more bytes than allowed"),
                "lower the widths or quality, or increase the output declaration if it is the limiting quantity",
            ));
        }
        encoded.map_err(|error| {
            Refusal::input(
                "encoding",
                format!("the {width} pixel wide variant could not be encoded: {error}"),
                "report this to the ReGen maintainers with the original",
            )
        })?;
        let sha256 = hex(&Sha256::digest(&writer.data));
        Ok(Variant {
            width,
            height,
            media_type: self.spec.output.media_type(),
            sha256,
            data: writer.data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CodecDecoder, Engine, ExtendedColorType, ImageEncoder, Output, PngEncoder, VariantSpec,
    };

    #[test]
    fn png_keeps_alpha_when_only_the_last_gray_pixel_is_translucent()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(
            &[255, 255, 255, 255, 0, 0, 1, 1],
            2,
            1,
            ExtendedColorType::La16,
        )?;
        let engine = Engine::new(VariantSpec {
            widths: vec![2],
            output: Output::Png,
        });
        let made = engine.make(&png, 32 * 1024 * 1024)?;
        let [variant] = made.variants.as_slice() else {
            return Err("expected one PNG variant".into());
        };
        assert_eq!(
            crate::scan::format(&variant.data)?.media_type(),
            "image/png"
        );
        let decoded = image::load_from_memory(&variant.data)?;
        assert_eq!(decoded.as_bytes(), [255, 255, 0, 1]);
        Ok(())
    }

    #[test]
    fn png_profile_charge_cannot_wrap_into_the_working_memory_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut png = Vec::new();
        let mut encoder = PngEncoder::new(&mut png);
        let mut profile = vec![0; 16];
        profile.extend_from_slice(b"GRAY");
        encoder.set_icc_profile(profile)?;
        encoder.write_image(&[0], 1, 1, ExtendedColorType::L8)?;
        let mut engine = Engine::new(VariantSpec {
            widths: vec![1],
            output: Output::Png,
        });
        // The first limit overflows the decoder charge; the second fits
        // during decode but overflows when retaining the encoded variant.
        for limit in [u64::MAX, u64::MAX / 4] {
            engine.limits.icc_bytes = limit;
            let header = super::header(&png, &engine.limits)?;
            let estimate =
                super::working_memory(&header, png.len() as u64, (1, 1), &[(1, 1)], 1, Output::Png);
            assert_eq!(estimate, u64::MAX);
            for budget in [32 * 1024 * 1024, u64::MAX] {
                let Err(refusal) = engine.make(&png, budget) else {
                    return Err("admitted an overflowing PNG profile charge".into());
                };
                assert_eq!(
                    (refusal.code, refusal.allowed),
                    ("working_memory", Some(budget))
                );
            }
        }
        Ok(())
    }

    #[test]
    fn late_png_limit_reports_the_configured_decoder_allowance()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut png = Vec::new();
        PngEncoder::new(&mut png).write_image(&[0], 1, 1, ExtendedColorType::L8)?;
        let end = png.split_off(png.len() - 12);
        let length = 65_536u32;
        png.extend(length.to_be_bytes());
        let start = png.len();
        png.extend(b"eXIf");
        png.resize(png.len() + length as usize, 0);
        let mut crc = flate2::Crc::new();
        crc.update(png.get(start..).ok_or("missing eXIf chunk")?);
        png.extend(crc.sum().to_be_bytes());
        png.extend(end);

        let allowance = 8192;
        let decoder = CodecDecoder::png(&png, 32, allowance)?;
        let Err(refusal) = decoder.read(&mut [0]) else {
            return Err("the decoder read a late chunk beyond its limit".into());
        };
        assert_eq!(
            (refusal.code, refusal.observed, refusal.allowed),
            ("working_memory", None, Some(allowance))
        );
        Ok(())
    }
}
