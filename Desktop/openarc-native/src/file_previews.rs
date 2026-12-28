//! Passive download previews. Never ask a file association, thumbnail provider or external program to inspect a
//! download. Icons use only a category. Only a small set of raster formats reaches a decoder, on a worker.

use std::io::{Cursor, Read};

use image::{DynamicImage, ImageFormat, ImageReader, Limits};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

#[cfg(test)]
mod tests;

const MAX_DIMENSION: u32 = 8192;
#[cfg(any(windows, target_os = "linux"))]
const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Image,
    Video,
    Audio,
    Archive,
    Document,
    Unknown,
}

impl Kind {
    fn of(extension: &str) -> Self {
        match extension.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "heif" | "tif" | "tiff" | "avif" | "jxl"
            | "ico" | "svg" => Self::Image,
            "mov" | "mp4" | "webm" | "avi" | "mkv" | "m4v" => Self::Video,
            "mp3" | "m4a" | "aac" | "ogg" | "wav" | "flac" | "opus" => Self::Audio,
            "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" => Self::Archive,
            "txt" | "md" | "pdf" | "rtf" | "doc" | "docx" | "xls" | "xlsx" | "csv" | "odt" | "ppt" | "pptx" => {
                Self::Document
            }
            _ => Self::Unknown,
        }
    }
}

pub(super) fn pixels(points: f64, scale: f64) -> Option<u32> {
    let side = (points * scale).ceil();
    (points > 0. && scale > 0. && (1.0..=512.).contains(&side)).then_some(side as u32)
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn icon_png(extension: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    icon(extension, points, scale, platform::icon)
}

fn icon(
    extension: &str,
    points: f64,
    scale: f64,
    mut load: impl FnMut(Kind, u32) -> Option<DynamicImage>,
) -> Option<Vec<u8>> {
    let side = pixels(points, scale)?;
    let kind = Kind::of(extension);
    match load(kind, side) {
        Some(icon) => png(&icon),
        None if kind != Kind::Unknown => png(&load(Kind::Unknown, side)?),
        None => None,
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn thumbnail_png(path: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    thumbnail(path, points, scale, |path| read_local(path, MAX_BYTES))
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn read_local(path: &str, limit: u64) -> Option<Vec<u8>> {
    let file = platform::open_local(path)?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    bounded_read(file, limit)
}

// Check the length again while reading: a file can grow after metadata().
fn bounded_read(reader: impl Read, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn thumbnail(path: &str, points: f64, scale: f64, read: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let side = pixels(points, scale)?;
    let extension = std::path::Path::new(path).extension()?.to_str()?;
    let format = match extension.to_ascii_lowercase().as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "webp" => ImageFormat::WebP,
        _ => return None,
    };
    let image = decode(&read(path)?, format)?;
    png(&image.thumbnail(side, side))
}

pub(super) fn decode(bytes: &[u8], format: ImageFormat) -> Option<DynamicImage> {
    if image::guess_format(bytes).ok()? != format {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    (image.width() != 0 && image.height() != 0).then_some(image)
}

pub(super) fn png(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    image.write_to(&mut output, ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

#[cfg(any(target_os = "linux", test))]
fn linux_path(path: &str) -> bool {
    path.starts_with('/') && !path.contains('\0') && !path[1..].split('/').any(|part| matches!(part, "" | "." | ".."))
}

#[cfg(any(windows, test))]
fn windows_path(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
        && path[3..]
            .split(['/', '\\'])
            .all(|part| !part.is_empty() && !part.ends_with([' ', '.']) && !part.contains([':', '\0']))
}

#[cfg(any(windows, test))]
fn local_disk(device: &str) -> bool {
    device
        .strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit()))
}

/// GDI draws premultiplied BGRA. PNG stores straight RGBA. Skip icons without usable alpha.
#[cfg(any(windows, test))]
pub(super) fn stock_bitmap(side: u32, pixels: Vec<u8>) -> Option<DynamicImage> {
    let mut image = image::RgbaImage::from_raw(side, side, pixels)?;
    let mut visible = false;
    for pixel in image.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        visible |= alpha != 0;
        pixel.0.swap(0, 2);
        for channel in &mut pixel.0[..3] {
            *channel = (u32::from(*channel) * 255 + alpha / 2).checked_div(alpha).unwrap_or(0).min(255) as u8;
        }
    }
    visible.then_some(DynamicImage::ImageRgba8(image))
}
