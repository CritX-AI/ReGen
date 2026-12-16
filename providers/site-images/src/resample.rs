// SPDX-License-Identifier: Apache-2.0
//! Separable Lanczos3 resampling that keeps only a window of rows.
//!
//! The rule, for an axis of `src` samples resized to `dst`: `scale = src /
//! dst`, `filterscale = max(scale, 1)`, `support = 3 * filterscale`. Output
//! sample `i` has the centre `(i + 0.5) * scale`; it takes the source samples
//! `j` from `max(floor(centre - support + 0.5), 0)` to
//! `min(floor(centre + support + 0.5), src)` (exclusive), each weighted by
//! `lanczos3((j - centre + 0.5) / filterscale)`, where `lanczos3(x) =
//! sinc(x) * sinc(x / 3)` for `|x| < 3` and 0 otherwise; the weights are
//! normalized to sum 1. Weights are computed in `f64` with the helper's own
//! sine (plain arithmetic, the same on every platform) and stored as `f32`.
//! Rows are resampled horizontally first, then each output row is the
//! weighted sum of the window of horizontally resampled rows it needs.
//! Sums are `f32`, accumulated in index order. A channel value is clamped to
//! 0 to 255 and rounded half away from zero.

/// One axis: for each output sample the first source sample, the count and
/// the offset of its weights in `weights`.
#[derive(Debug)]
pub struct Axis {
    pub taps: Vec<(usize, usize, usize)>,
    pub weights: Vec<f32>,
    /// The largest count over all output samples.
    pub window: usize,
}

/// `sin(pi * t)` from plain `f64` arithmetic, for `|t| < 4`.
fn sin_pi(t: f64) -> f64 {
    // Reduce to [-1, 1) by the period 2, then to [-1/2, 1/2] by symmetry.
    let mut u = t - 2.0 * (t * 0.5).floor();
    if u >= 1.0 {
        u -= 2.0;
    }
    if u > 0.5 {
        u = 1.0 - u;
    } else if u < -0.5 {
        u = -1.0 - u;
    }
    let x = std::f64::consts::PI * u;
    let x2 = x * x;
    // Taylor series to x^19; |x| <= pi / 2 keeps the error below 1e-15.
    let mut term = x;
    let mut sum = x;
    let mut n = 1.0;
    for _ in 0..9 {
        term *= -x2 / ((n + 1.0) * (n + 2.0));
        sum += term;
        n += 2.0;
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        sin_pi(x) / (std::f64::consts::PI * x)
    }
}

/// The Lanczos3 kernel.
#[must_use]
pub fn lanczos3(x: f64) -> f64 {
    if x.abs() < 3.0 {
        sinc(x) * sinc(x / 3.0)
    } else {
        0.0
    }
}

/// Exact conversion of an index or a dimension to `f64`; dimensions are at
/// most 2^16 here, far inside the exact range.
fn real(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// `floor(value)` as an index, clamped to `0..=limit`.
fn index(value: f64, limit: usize) -> usize {
    if value <= 0.0 {
        return 0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a non-negative whole number no larger than a dimension"
    )]
    let index = value.floor().min(real(limit)) as usize;
    index
}

impl Axis {
    /// The taps for resizing `src` samples to `dst` samples (`1 <= dst <= src`).
    #[must_use]
    pub fn new(src: usize, dst: usize) -> Self {
        let scale = real(src) / real(dst);
        let filterscale = scale.max(1.0);
        let support = 3.0 * filterscale;
        let mut taps = Vec::with_capacity(dst);
        let mut weights = Vec::new();
        let mut window = 0;
        let mut row = Vec::new();
        for i in 0..dst {
            let centre = (real(i) + 0.5) * scale;
            let first = index(centre - support + 0.5, src);
            let end = index(centre + support + 0.5, src).max(first + 1).min(src);
            row.clear();
            let mut sum = 0.0;
            for j in first..end {
                let weight = lanczos3((real(j) - centre + 0.5) / filterscale);
                sum += weight;
                row.push(weight);
            }
            let offset = weights.len();
            if sum == 0.0 {
                // Cannot happen for Lanczos3 with this support; keep a defined value.
                weights.extend(row.iter().map(|_| 0.0));
            } else {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "weights are stored as f32 by the stated rule"
                )]
                weights.extend(row.iter().map(|weight| (weight / sum) as f32));
            }
            window = window.max(end - first);
            taps.push((first, end - first, offset));
        }
        Self {
            taps,
            weights,
            window,
        }
    }
}

/// Clamp to 0 to 255 and round half away from zero.
#[must_use]
pub fn to_u8(value: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole number from 0 to 255 after clamping and rounding"
    )]
    let byte = value.clamp(0.0, 255.0).round() as u8;
    byte
}

/// Resample one row of `channels`-interleaved samples horizontally.
fn horizontal(axis: &Axis, channels: usize, row: &[f32], out: &mut [f32]) {
    for (pixel, &(first, count, offset)) in out.chunks_exact_mut(channels).zip(&axis.taps) {
        pixel.fill(0.0);
        let source = row
            .get(first * channels..(first + count) * channels)
            .unwrap_or_default();
        let weights = axis.weights.get(offset..offset + count).unwrap_or_default();
        for (sample, weight) in source.chunks_exact(channels).zip(weights) {
            for (acc, value) in pixel.iter_mut().zip(sample) {
                *acc += value * weight;
            }
        }
    }
}

/// Resample a whole image. `fetch(y, row)` fills one source row of
/// `src_width * channels` samples; `emit(row)` receives each output row of
/// `dst_width * channels` samples. At most `vertical.window` horizontally
/// resampled rows are held at a time.
pub fn resample(
    channels: usize,
    src: (usize, usize),
    dst: (usize, usize),
    mut fetch: impl FnMut(usize, &mut [f32]),
    mut emit: impl FnMut(&[f32]),
) {
    let horizontal_axis = Axis::new(src.0, dst.0);
    let vertical = Axis::new(src.1, dst.1);
    let width = dst.0 * channels;
    let ring = vertical.window.max(1);
    let mut rows = vec![0.0f32; ring * width];
    let mut held: Vec<Option<usize>> = vec![None; ring];
    let mut source = vec![0.0f32; src.0 * channels];
    let mut out = vec![0.0f32; width];
    for &(first, count, offset) in &vertical.taps {
        for y in first..first + count {
            let slot = y % ring;
            if held.get(slot).copied().flatten() != Some(y) {
                fetch(y, &mut source);
                if let Some(target) = rows.get_mut(slot * width..(slot + 1) * width) {
                    horizontal(&horizontal_axis, channels, &source, target);
                }
                if let Some(entry) = held.get_mut(slot) {
                    *entry = Some(y);
                }
            }
        }
        out.fill(0.0);
        let weights = vertical
            .weights
            .get(offset..offset + count)
            .unwrap_or_default();
        for (y, weight) in (first..first + count).zip(weights) {
            let slot = y % ring;
            let row = rows
                .get(slot * width..(slot + 1) * width)
                .unwrap_or_default();
            for (acc, value) in out.iter_mut().zip(row) {
                *acc += value * weight;
            }
        }
        emit(&out);
    }
}

/// Bytes `resample` holds for the given sizes, for working-memory admission.
#[must_use]
pub fn working_bytes(channels: usize, src: (usize, usize), dst: (usize, usize)) -> u64 {
    use std::num::Saturating;

    let window = |source: usize, target: usize| {
        let radius = (3 * source as u128).div_ceil(target.max(1) as u128);
        Saturating(u64::try_from(2 * radius + 2).unwrap_or(u64::MAX))
    };
    let vertical = window(src.1, dst.1);
    let horizontal = window(src.0, dst.0);
    let count = |n| Saturating(u64::try_from(n).unwrap_or(u64::MAX));
    let (width, height) = (count(dst.0), count(dst.1));
    let samples = (vertical * width + count(src.0) + width) * count(channels)
        + width * horizontal
        + height * vertical;
    (samples * Saturating(4) + (width + height) * Saturating(24)).0
}
