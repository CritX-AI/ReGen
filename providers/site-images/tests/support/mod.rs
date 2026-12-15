// SPDX-License-Identifier: Apache-2.0
//! Images generated at test time. No test reads an image from a site.
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};

pub type Outcome = Result<(), Box<dyn std::error::Error>>;

/// A deterministic RGB test pattern: gradients plus a marked top-left corner.
pub fn rgb(width: u32, height: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(usize::try_from(width * height * 3).unwrap_or(0));
    for y in 0..height {
        for x in 0..width {
            let corner = x < width / 4 && y < height / 4;
            data.push(if corner {
                250
            } else {
                u8::try_from(x * 255 / width.max(1)).unwrap_or(0)
            });
            data.push(u8::try_from(y * 255 / height.max(1)).unwrap_or(0));
            data.push(if corner {
                10
            } else {
                u8::try_from((x + y) % 256).unwrap_or(0)
            });
        }
    }
    data
}

pub fn jpeg(width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90).write_image(
        &rgb(width, height),
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}

pub fn png(
    data: &[u8],
    width: u32,
    height: u32,
    color: ExtendedColorType,
) -> Result<Vec<u8>, image::ImageError> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::NoFilter)
        .write_image(data, width, height, color)?;
    Ok(out)
}

pub fn png_rgb(width: u32, height: u32) -> Result<Vec<u8>, image::ImageError> {
    png(&rgb(width, height), width, height, ExtendedColorType::Rgb8)
}

/// RGBA with the left half fully transparent when `transparent`.
pub fn rgba(width: u32, height: u32, transparent: bool) -> Vec<u8> {
    let mut data = Vec::new();
    for (index, pixel) in rgb(width, height).as_chunks::<3>().0.iter().enumerate() {
        data.extend_from_slice(pixel);
        let x = u32::try_from(index).unwrap_or(0) % width;
        data.push(if transparent && x < width / 2 { 0 } else { 255 });
    }
    data
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A little-endian TIFF structure with one Orientation entry.
fn exif(orientation: u16) -> Vec<u8> {
    let mut tiff = b"II*\0".to_vec();
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&orientation.to_le_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff
}

/// Insert an Exif APP1 segment with `orientation` after the JPEG SOI marker.
pub fn jpeg_with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&exif(orientation));
    let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
    out.extend_from_slice(&u16::try_from(payload.len() + 2).unwrap_or(0).to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(jpeg.get(2..).unwrap_or_default());
    out
}

fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(data.len())
        .unwrap_or(0)
        .to_be_bytes()
        .to_vec();
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out
}

pub fn png_with_chunk(png: &[u8], kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let (header, image) = png.split_at(33);
    [header, &chunk(kind, payload), image].concat()
}

pub fn png_with_late_chunk(png: &[u8], kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let (image, end) = png.split_at(png.len() - 12);
    [image, &chunk(kind, payload), end].concat()
}

pub fn png_with_profile(
    png: &[u8],
    space: [u8; 4],
    size: usize,
) -> Result<Vec<u8>, std::io::Error> {
    use std::io::{Error, ErrorKind, Write};
    let length = u32::try_from(size).map_err(Error::other)?;
    let mut profile = vec![0; size];
    profile
        .get_mut(..4)
        .ok_or(ErrorKind::InvalidInput)?
        .copy_from_slice(&length.to_be_bytes());
    profile
        .get_mut(16..20)
        .ok_or(ErrorKind::InvalidInput)?
        .copy_from_slice(&space);
    profile
        .get_mut(36..40)
        .ok_or(ErrorKind::InvalidInput)?
        .copy_from_slice(b"acsp");
    let mut encoder =
        flate2::write::ZlibEncoder::new(b"colour\0\0".to_vec(), flate2::Compression::none());
    encoder.write_all(&profile)?;
    Ok(png_with_chunk(png, *b"iCCP", &encoder.finish()?))
}

/// Insert an eXIf chunk with `orientation` after the PNG IHDR chunk.
pub fn png_with_orientation(png: &[u8], orientation: u16) -> Vec<u8> {
    png_with_chunk(png, *b"eXIf", &exif(orientation))
}

/// Rewrite the PNG IHDR's width and height (with a valid CRC).
pub fn png_with_size(png: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = png.get(16..29).unwrap_or_default().to_vec();
    ihdr.splice(
        0..8,
        width.to_be_bytes().into_iter().chain(height.to_be_bytes()),
    );
    let mut out = png.get(..8).unwrap_or_default().to_vec();
    out.extend_from_slice(&chunk(*b"IHDR", &ihdr));
    out.extend_from_slice(png.get(33..).unwrap_or_default());
    out
}

/// Rewrite the JPEG frame header's width and height.
pub fn jpeg_with_size(jpeg: &[u8], width: u16, height: u16) -> Vec<u8> {
    let mut out = jpeg.to_vec();
    let at = out
        .windows(2)
        .position(|pair| pair == [0xff, 0xc0])
        .unwrap_or(0);
    for (offset, byte) in height
        .to_be_bytes()
        .into_iter()
        .chain(width.to_be_bytes())
        .enumerate()
    {
        if let Some(target) = out.get_mut(at + 5 + offset) {
            *target = byte;
        }
    }
    out
}

/// The recipe document for the given widths and output.
pub fn recipe(names: &[&str], widths: &[u32], output: &serde_json::Value) -> Vec<u8> {
    serde_json::json!({"format": "regen.site-images.recipe/1", "name": "gallery",
        "originals": names, "widths": widths, "output": output})
    .to_string()
    .into_bytes()
}
