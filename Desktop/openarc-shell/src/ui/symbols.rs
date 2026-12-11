//! The chrome's symbols. On macOS they are the system's SF Symbols, drawn by AppKit at the size and weight the
//! AppKit interface asks for, so both interfaces show the same glyphs; elsewhere the shell's own icons stand in.
//!
//! A symbol reaches GPUI as an SVG asset (`symbols/…`) holding the symbol's picture: GPUI draws an SVG as a
//! mask in the element's text color and can turn it, as the chrome's buttons do when pressed.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use gpui::{Pixels, SharedString, Size, px, size};

/// `NSFontWeight` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Light,
    Regular,
    Medium,
    Semibold,
    Bold,
    Heavy,
}

impl Weight {
    /// The weight macOS draws symbols at.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn raw(self) -> f64 {
        match self {
            Weight::Light => -0.4,
            Weight::Regular => 0.,
            Weight::Medium => 0.23,
            Weight::Semibold => 0.3,
            Weight::Bold => 0.4,
            Weight::Heavy => 0.56,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Weight::Light => "light",
            Weight::Regular => "regular",
            Weight::Medium => "medium",
            Weight::Semibold => "semibold",
            Weight::Bold => "bold",
            Weight::Heavy => "heavy",
        }
    }
}

/// A symbol to draw: its asset path and its size in points.
#[derive(Clone, Debug)]
pub struct Symbol {
    pub path: SharedString,
    pub size: Size<Pixels>,
}

/// Pixels a point the symbols are drawn at: enough for every Retina screen and the press scales.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SCALE: f64 = 3.;

struct Entry {
    svg: Vec<u8>,
    size: Size<Pixels>,
}

fn cache() -> &'static Mutex<HashMap<String, Option<Entry>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Entry>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The chrome's own glyphs (`BrowserNativeBarGlyph`), drawn the same on every system: a plus and a cross of two
/// 14 × 2 pt rounded bars, and the 8 pt dot of a Space without an icon.
fn drawn(name: &str) -> Option<Entry> {
    let svg = match name {
        "drawn.plus" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><rect x="0" y="6" width="14" height="2" rx="1"/><rect x="6" y="0" width="2" height="14" rx="1"/></svg>"#
        }
        "drawn.xmark" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><g transform="rotate(45 7 7)"><rect x="0" y="6" width="14" height="2" rx="1"/><rect x="6" y="0" width="2" height="14" rx="1"/></g></svg>"#
        }
        // Nothing: a button whose picture another view draws.
        "drawn.blank" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><rect width="14" height="14" fill-opacity="0"/></svg>"#
        }
        "drawn.minus" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><rect x="0" y="6" width="14" height="2" rx="1"/></svg>"#
        }
        "drawn.slash" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="15" viewBox="0 0 4 15"><line x1="1" y1="14" x2="3" y2="1" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#
        }
        "space.dot" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4"/></svg>"#
        }
        // Site controls, as the AppKit interface's `BrowserNativeBarGlyph.siteControls` draws it: two sliders in a
        // rounded square, the bars stopping at hollow ring knobs.
        "drawn.site-controls" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><defs><mask id="gaps"><rect width="16" height="16" fill="white"/><circle cx="9.8" cy="5.5" r="2.35" fill="black"/><circle cx="6.2" cy="10.5" r="2.35" fill="black"/></mask></defs><rect x="0.75" y="0.75" width="14.5" height="14.5" rx="4.6" fill="none" stroke="black" stroke-width="1.5"/><g mask="url(#gaps)" stroke="black" stroke-width="1.5" stroke-linecap="round"><line x1="4.2" y1="5.5" x2="11.8" y2="5.5"/><line x1="4.2" y1="10.5" x2="11.8" y2="10.5"/></g><circle cx="9.8" cy="5.5" r="1.6" fill="none" stroke="black" stroke-width="1.5"/><circle cx="6.2" cy="10.5" r="1.6" fill="none" stroke="black" stroke-width="1.5"/></svg>"#
        }
        _ => return None,
    };
    let (width, height) = match name {
        "space.dot" => (8., 8.),
        "drawn.site-controls" => (16., 16.),
        "drawn.slash" => (4., 15.),
        _ => (14., 14.),
    };
    Some(Entry { svg: svg.as_bytes().to_vec(), size: size(px(width), px(height)) })
}

/// The symbol `name` at `point_size` and `weight`.
pub fn symbol(name: &str, point_size: f32, weight: Weight) -> Symbol {
    let key = format!("{name}/{point_size}/{}", weight.name());
    let mut cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry = cache.entry(key.clone()).or_insert_with(|| drawn(name).or_else(|| draw(name, point_size, weight)));
    match entry {
        Some(entry) => Symbol { path: format!("symbols/{key}.svg").into(), size: entry.size },
        None => Symbol {
            path: crate::ui::assets::icon(fallback(name.trim_start_matches("toolbar:"))),
            size: size(px(point_size + 2.), px(point_size + 2.)),
        },
    }
}

/// Whether the shell can draw an icon name another browser gave: an emoji (`emoji:…`), or a symbol the system or
/// the shell has (`BrowserIconImage.isValid`).
pub fn exists(name: &str) -> bool {
    if name.starts_with("emoji:") {
        return name.len() > "emoji:".len();
    }
    let key = format!("{name}/14/{}", Weight::Regular.name());
    let mut cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.entry(key).or_insert_with(|| drawn(name).or_else(|| draw(name, 14., Weight::Regular))).is_some()
}

/// The SVG of a symbol `symbol` made, for the asset source.
pub fn load(path: &str) -> Option<Vec<u8>> {
    let key = path.strip_prefix("symbols/")?.strip_suffix(".svg")?;
    let cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.get(key)?.as_ref().map(|entry| entry.svg.clone())
}

#[cfg(target_os = "macos")]
fn draw(name: &str, point_size: f32, weight: Weight) -> Option<Entry> {
    // `toolbar:<name>`: the symbol as a toolbar item draws its image, at the medium symbol scale, and at 2 pixels a
    // point, as on the Retina screens AppKit draws it for: SF Symbols sets a large symbol's glyph narrower at 3 (a
    // 20 pt gear 21 pt wide, 22 pt at 2).
    let (width, height, png) = match name.strip_prefix("toolbar:") {
        Some(name) => {
            let (png, width, height) =
                openarc_native::settings::scaled_symbol_image(name, point_size as f64, weight.raw(), 2, 2.)?;
            (width, height, png)
        }
        None => {
            let image = openarc_native::symbol_image(name, point_size as f64, weight.raw(), SCALE)?;
            (image.width, image.height, image.png)
        }
    };
    let image = openarc_native::SymbolImage { png, width, height };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><image width="{width}" height="{height}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{}"/></svg>"#,
        base64(&image.png)
    );
    Some(Entry { svg: svg.into_bytes(), size: size(px(width as f32), px(height as f32)) })
}

#[cfg(not(target_os = "macos"))]
fn draw(_name: &str, _point_size: f32, _weight: Weight) -> Option<Entry> {
    None
}

/// The shell's own icon for a symbol, where the system has none.
fn fallback(name: &str) -> &'static str {
    match name {
        "arrow.backward" | "arrow.left" => "back",
        "arrow.forward" | "arrow.right" => "forward",
        "arrow.clockwise" => "reload",
        "xmark" => "close",
        "sidebar.left" | "sidebar.right" => "sidebar",
        "plus" => "plus",
        "magnifyingglass" => "search",
        "folder" => "folder",
        "chevron.right" => "chevron",
        "chevron.down" => "chevron-down",
        "globe" => "globe",
        "photo.on.rectangle" => "media",
        "arrow.down.circle" => "download",
        "scribble.variable" => "easel",
        "square.on.square" => "spaces",
        "paintbrush.pointed" => "boost",
        "archivebox" => "archive",
        "iphone" => "phone",
        "doc" => "document",
        "line.3.horizontal.decrease.circle" => "filter",
        "ellipsis" => "more",
        "pencil" => "pencil",
        "arrow.up.and.down.and.arrow.left.and.right" => "move",
        "text.bubble" | "bubble.left.and.text.bubble.right" => "chat",
        "clock.arrow.circlepath" => "history",
        "slider.horizontal.3" => "sliders",
        "square.and.pencil" => "compose",
        "mic" => "mic",
        "arrow.up.circle.fill" => "send",
        "stop.circle.fill" => "stop-circle",
        "bolt" => "bolt",
        "bolt.fill" => "bolt-fill",
        "checkmark" => "checkmark",
        "checkmark.circle" => "check-circle",
        "circle.dotted" => "dotted-circle",
        "exclamationmark.circle" => "alert-circle",
        "exclamationmark.triangle" => "warning",
        "info.circle" => "info",
        // The mini player's controls.
        "play.fill" => "play-fill",
        "pause.fill" => "pause-fill",
        "backward.end.fill" => "backward-end-fill",
        "forward.end.fill" => "forward-end-fill",
        "speaker.wave.2.fill" => "speaker-fill",
        "speaker.slash.fill" => "speaker-slash-fill",
        "mic.fill" => "mic-fill",
        "mic.slash.fill" => "mic-slash-fill",
        "video.fill" => "video-fill",
        "video.slash.fill" => "video-slash-fill",
        "pip.enter" => "pip-enter",
        _ => "space",
    }
}

#[cfg(target_os = "macos")]
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (i, byte)| value | (*byte as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(value >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_like_the_standard() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn system_symbols_have_their_size() {
        let reload = symbol("arrow.clockwise", 15.5, Weight::Regular);
        assert!(reload.path.starts_with("symbols/"));
        assert!(reload.size.width > px(10.) && reload.size.width < px(24.));
        assert!(load(&reload.path).is_some_and(|svg| svg.starts_with(b"<svg")));
        assert!(symbol("no.such.symbol.anywhere", 14., Weight::Regular).path.starts_with("icons/"));
    }
}
