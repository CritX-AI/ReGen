// SPDX-License-Identifier: Apache-2.0
//! Write generated, photograph-like JPEG originals for measurements:
//! `generate OUT_DIR COUNT WIDTH HEIGHT [QUALITY]`. The pixels are smooth
//! gradients with deterministic fine noise, so the files carry about as many
//! bytes per pixel as camera pictures; nothing comes from a real site.
use std::io::Write;

use image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [out, count, width, height, rest @ ..] = arguments.as_slice() else {
        return Err("usage: generate OUT_DIR COUNT WIDTH HEIGHT [QUALITY]".into());
    };
    let (count, width, height): (u32, u32, u32) = (count.parse()?, width.parse()?, height.parse()?);
    let quality: u8 = rest.first().map_or(Ok(90), |q| q.parse())?;
    std::fs::create_dir_all(out)?;
    let mut pixels = vec![0u8; usize::try_from(u64::from(width) * u64::from(height) * 3)?];
    for index in 0..count {
        let mut state =
            0x9e37_79b9_7f4a_7c15u64 ^ u64::from(index).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        for (offset, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let offset = u64::try_from(offset)?;
            let (x, y) = (offset % u64::from(width), offset / u64::from(width));
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let noise = state.to_le_bytes();
            let base = [
                x * 200 / u64::from(width) + u64::from(index % 40),
                y * 180 / u64::from(height) + 20,
                (x + y) * 120 / u64::from(width + height) + 60,
            ];
            for ((sample, value), grain) in pixel.iter_mut().zip(base).zip(noise) {
                *sample = u8::try_from((value + u64::from(grain % 24)).min(255))?;
            }
        }
        let mut encoded = Vec::new();
        JpegEncoder::new_with_quality(&mut encoded, quality).write_image(
            &pixels,
            width,
            height,
            ExtendedColorType::Rgb8,
        )?;
        let path = std::path::Path::new(out).join(format!("generated-{index:04}.jpg"));
        std::fs::File::create(path)?.write_all(&encoded)?;
    }
    Ok(())
}
