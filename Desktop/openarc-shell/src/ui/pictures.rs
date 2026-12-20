//! Image attachments shared by notes and Easels. Keep orientation before encoding to PNG.
use gpui::{ClipboardEntry, ClipboardItem};
use std::path::Path;

pub fn file(path: &Path, limit: u32) -> Option<Vec<u8>> {
    if !path.is_file() {
        return None;
    }
    #[cfg(target_os = "macos")]
    return openarc_native::thumbnail_png(path.to_str()?, limit as i32);
    #[cfg(not(target_os = "macos"))]
    {
        if !super::window::media::is_picture(path) {
            return None;
        }
        encode(&std::fs::read(path).ok()?, limit)
    }
}

fn encode(bytes: &[u8], limit: u32) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width().max(image.height()) > limit { image.thumbnail(limit, limit) } else { image };
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

pub fn clipboard(item: &ClipboardItem, limit: u32) -> Vec<Vec<u8>> {
    let mut pictures = Vec::new();
    for entry in item.entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => {
                pictures.extend(paths.paths().iter().filter_map(|p| file(p, limit)))
            }
            ClipboardEntry::Image(image) => pictures.extend(
                openarc_native::thumbnail_data_png(&image.bytes, limit as i32).or_else(|| encode(&image.bytes, limit)),
            ),
            _ => {}
        }
    }
    pictures
}

#[cfg(test)]
mod tests {
    #[test]
    fn imports_jpeg_at_the_editors_limit() {
        let mut data = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 16).write_to(&mut data, image::ImageFormat::Jpeg).unwrap();
        let bytes = data.into_inner();
        let png = openarc_native::thumbnail_data_png(&bytes, 16).or_else(|| super::encode(&bytes, 16)).unwrap();
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!((image.width(), image.height()), (16, 8));
    }
}
