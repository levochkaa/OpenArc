//! The chrome's symbols. On macOS they are the system's SF Symbols, drawn by AppKit at the size and weight the
//! AppKit interface asks for, so both interfaces show the same glyphs. Their license keeps them on Apple's systems:
//! on Windows and Linux a Tabler Icons glyph (MIT, `assets/symbols`, written by `script/gpui_shell/symbols.py`) stands
//! in for each symbol the shell draws, its stroke as heavy as the symbol's weight; the shell's own icons stand in for
//! the rest.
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
        // The Return key on an alert's default button: a hooked arrow pointing back.
        "drawn.return" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="11" viewBox="0 0 13 11"><path d="M10.8 0.5a0.8 0.8 0 0 1 0.8 0.8v4.3c0 1.6-0.9 2.5-2.4 2.5H3.4l1.4 1.4a0.75 0.75 0 0 1-1.06 1.06L0.95 7.8a0.75 0.75 0 0 1 0-1.06L3.74 3.95a0.75 0.75 0 0 1 1.06 1.06L3.4 6.4h5.8c0.6 0 0.8-0.2 0.8-0.8V1.3a0.8 0.8 0 0 1 0.8-0.8z"/></svg>"#
        }
        "drawn.minus" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><rect x="0" y="6" width="14" height="2" rx="1"/></svg>"#
        }
        // The caption buttons' (`caption`), as thin as Windows draws its own.
        "drawn.caption-minimize" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><rect x="0" y="4.5" width="10" height="1"/></svg>"#
        }
        "drawn.caption-maximize" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" rx="1" fill="none" stroke="black"/></svg>"#
        }
        "drawn.caption-restore" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><g fill="none" stroke="black"><rect x="0.5" y="2.5" width="7" height="7" rx="1"/><path d="M2.5 2.5V1.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1"/></g></svg>"#
        }
        "drawn.caption-close" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><path d="M0.4 0.4l9.2 9.2M9.6 0.4l-9.2 9.2" fill="none" stroke="black"/></svg>"#
        }
        "drawn.slash" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="15" viewBox="0 0 4 15"><line x1="1" y1="14" x2="3" y2="1" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#
        }
        "space.dot" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4"/></svg>"#
        }
        // BrowserAISearchProvider.commandBarLogo, from Simple Icons and Lobe Icons (see Credits.html).
        "drawn.ask-chatgpt" => include_str!("../../assets/ai-search/chatgpt.svg"),
        "drawn.ask-claude" => include_str!("../../assets/ai-search/claude.svg"),
        "drawn.ask-gemini" => include_str!("../../assets/ai-search/gemini.svg"),
        "drawn.ask-deepseek" => include_str!("../../assets/ai-search/deepseek.svg"),
        "drawn.ask-perplexity" => include_str!("../../assets/ai-search/perplexity.svg"),
        "drawn.translation" => include_str!("../../../../Sources/Browser/Resources/TranslationBubble.svg"),
        // Site controls, as the AppKit interface's `BrowserNativeBarGlyph.siteControls` draws it: two sliders in a
        // rounded square, the bars stopping at hollow ring knobs.
        "drawn.site-controls" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><defs><mask id="gaps"><rect width="16" height="16" fill="white"/><circle cx="9.8" cy="5.5" r="2.35" fill="black"/><circle cx="6.2" cy="10.5" r="2.35" fill="black"/></mask></defs><rect x="0.75" y="0.75" width="14.5" height="14.5" rx="4.6" fill="none" stroke="black" stroke-width="1.5"/><g mask="url(#gaps)" stroke="black" stroke-width="1.5" stroke-linecap="round"><line x1="4.2" y1="5.5" x2="11.8" y2="5.5"/><line x1="4.2" y1="10.5" x2="11.8" y2="10.5"/></g><circle cx="9.8" cy="5.5" r="1.6" fill="none" stroke="black" stroke-width="1.5"/><circle cx="6.2" cy="10.5" r="1.6" fill="none" stroke="black" stroke-width="1.5"/></svg>"#
        }
        // Refined three-state sidebar toggle glyphs: wide rounded window silhouette with an inset rounded pill
        // (expanded), slim bar (icon-only rail), or clean open frame (hidden), mirrored for a right-hand sidebar.
        "drawn.sidebar-left-expanded" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16"><rect x="1" y="2.25" width="16" height="11.5" rx="3" fill="none" stroke="black" stroke-width="1.4"/><rect x="3.2" y="4.35" width="4.8" height="7.3" rx="1.35" fill="black"/></svg>"#
        }
        "drawn.sidebar-left-rail" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16"><rect x="1" y="2.25" width="16" height="11.5" rx="3" fill="none" stroke="black" stroke-width="1.4"/><rect x="3.2" y="4.35" width="2.1" height="7.3" rx="1.05" fill="black"/></svg>"#
        }
        "drawn.sidebar-left-hidden" | "drawn.sidebar-right-hidden" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16"><rect x="1" y="2.25" width="16" height="11.5" rx="3" fill="none" stroke="black" stroke-width="1.4"/></svg>"#
        }
        "drawn.sidebar-right-expanded" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16"><g transform="translate(18 0) scale(-1 1)"><rect x="1" y="2.25" width="16" height="11.5" rx="3" fill="none" stroke="black" stroke-width="1.4"/><rect x="3.2" y="4.35" width="4.8" height="7.3" rx="1.35" fill="black"/></g></svg>"#
        }
        "drawn.sidebar-right-rail" => {
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="16" viewBox="0 0 18 16"><g transform="translate(18 0) scale(-1 1)"><rect x="1" y="2.25" width="16" height="11.5" rx="3" fill="none" stroke="black" stroke-width="1.4"/><rect x="3.2" y="4.35" width="2.1" height="7.3" rx="1.05" fill="black"/></g></svg>"#
        }
        _ => return None,
    };
    let (width, height) = match name {
        "space.dot" => (8., 8.),
        "drawn.translation" | "drawn.site-controls" => (16., 16.),
        name if name.starts_with("drawn.sidebar-") => (18., 16.),
        "drawn.slash" => (4., 15.),
        "drawn.return" => (13., 11.),
        name if name.starts_with("drawn.caption-") => (10., 10.),
        _ => (14., 14.),
    };
    Some(Entry { svg: svg.as_bytes().to_vec(), size: size(px(width), px(height)) })
}

/// The symbol `name` at `point_size` and `weight`.
pub fn symbol(name: &str, point_size: f32, weight: Weight) -> Symbol {
    cached_symbol(name, point_size, weight, None)
}

/// Match the system's pixel alignment for small fixed-size symbols.
pub fn display_symbol(name: &str, point_size: f32, weight: Weight, scale: f32) -> Symbol {
    cached_symbol(name, point_size, weight, Some(scale))
}

fn cached_symbol(name: &str, point_size: f32, weight: Weight, scale: Option<f32>) -> Symbol {
    let mut key = format!("{name}/{point_size}/{}", weight.name());
    if let Some(scale) = scale {
        key.push_str(&format!("@{scale}x"));
    }
    let mut cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry =
        cache.entry(key.clone()).or_insert_with(|| drawn(name).or_else(|| draw(name, point_size, weight, scale)));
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
    cache.entry(key).or_insert_with(|| drawn(name).or_else(|| draw(name, 14., Weight::Regular, None))).is_some()
}

/// The SVG of a symbol `symbol` made, for the asset source.
pub fn load(path: &str) -> Option<Vec<u8>> {
    let key = path.strip_prefix("symbols/")?.strip_suffix(".svg")?;
    let cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.get(key)?.as_ref().map(|entry| entry.svg.clone())
}

#[cfg(target_os = "macos")]
fn draw(name: &str, point_size: f32, weight: Weight, scale: Option<f32>) -> Option<Entry> {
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
            let image = openarc_native::symbol_image(
                name,
                point_size as f64,
                weight.raw(),
                scale.map(f64::from).unwrap_or(SCALE),
            )?;
            (image.width, image.height, image.png)
        }
    };
    let image = openarc_native::SymbolImage { png, width, height };
    // GPUI supersamples SVGs. Keep each native pixel intact through that pass.
    let sampling = if scale.is_some() { r#" image-rendering="optimizeSpeed""# } else { "" };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><image{sampling} width="{width}" height="{height}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{}"/></svg>"#,
        base64(&image.png)
    );
    Some(Entry { svg: svg.into_bytes(), size: size(px(width as f32), px(height as f32)) })
}

#[cfg(not(target_os = "macos"))]
fn draw(name: &str, point_size: f32, weight: Weight, _scale: Option<f32>) -> Option<Entry> {
    let (svg, side) = stand_in_svg(name.trim_start_matches("toolbar:"), point_size, weight, "black")?;
    Some(Entry { svg: svg.into_bytes(), size: size(px(side), px(side)) })
}

/// The Tabler glyphs standing in for SF Symbols: by symbol name, whether the glyph is filled and its SVG elements on
/// Tabler's 24-unit grid.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn stand_ins() -> &'static HashMap<&'static str, (bool, &'static str)> {
    static TABLE: OnceLock<HashMap<&'static str, (bool, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../assets/symbols/symbols.txt")
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(4, '\t');
                let (name, kind, _glyph, elements) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
                Some((name, (kind == "f", elements)))
            })
            .collect()
    })
}

/// The glyph standing in for `name`: its own, else the one of the nearest symbol it extends (`heart.circle.fill`
/// takes `heart`'s), as a symbol's variants keep its subject.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn stand_in(name: &str) -> Option<(bool, &'static str)> {
    let mut name = name;
    loop {
        if let Some(found) = stand_ins().get(name) {
            return Some(*found);
        }
        name = &name[..name.rfind('.')?];
    }
}

/// The stand-in for the symbol `name` at `point_size` and `weight`, as an SVG in `color` and its side in points. The
/// side is 1.2 times the point size, so a glyph across Tabler's 18 middle units comes out as wide as the symbol
/// (a circle is 1.1 times the point size); an outline glyph's stroke follows the symbol's weight, 8.2 % of the point
/// size at the regular weight, as SF Symbols draws it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn stand_in_svg(name: &str, point_size: f32, weight: Weight, color: &str) -> Option<(String, f32)> {
    let (filled, elements) = stand_in(name)?;
    let side = point_size * 1.2;
    let paint = if filled {
        format!(r#"fill="{color}" stroke="none""#)
    } else {
        let stroke = match weight {
            Weight::Light => 1.1,
            Weight::Regular => 1.45,
            Weight::Medium => 1.7,
            Weight::Semibold => 1.95,
            Weight::Bold => 2.2,
            Weight::Heavy => 2.6,
        };
        format!(
            r#"fill="none" stroke="{color}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round""#
        )
    };
    // Tabler marks the dots of an outline glyph with `currentColor`.
    let elements = elements.replace("currentColor", color);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="1.5 1.5 21 21" {paint}>{elements}</svg>"#
    );
    Some((svg, side))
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

#[cfg(test)]
mod stand_in_tests {
    use super::*;

    #[test]
    fn every_stand_in_draws() {
        assert!(stand_ins().len() > 300);
        for name in stand_ins().keys() {
            let (svg, side) = stand_in_svg(name, 13., Weight::Regular, "black").unwrap();
            assert_eq!(side, 13. * 1.2);
            let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(tree.root().has_children(), "{name} draws nothing");
        }
    }

    #[test]
    fn a_variant_takes_its_subjects_glyph() {
        assert_eq!(stand_in("heart.circle.fill"), stand_in("heart"));
        assert_eq!(stand_in("star.fill").map(|(filled, _)| filled), Some(true));
        assert_eq!(stand_in("star").map(|(filled, _)| filled), Some(false));
        assert!(stand_in("no").is_none());
    }

    #[test]
    fn the_weight_sets_the_stroke() {
        let regular = stand_in_svg("star", 13., Weight::Regular, "black").unwrap().0;
        let bold = stand_in_svg("star", 13., Weight::Bold, "black").unwrap().0;
        assert!(regular.contains(r#"stroke-width="1.45""#) && bold.contains(r#"stroke-width="2.2""#));
        assert!(stand_in_svg("star.fill", 13., Weight::Bold, "#fff").unwrap().0.contains(r##"fill="#fff""##));
    }
}

/// Every SF Symbol name in the shell's and the core's sources has a stand-in for Windows and Linux, and every
/// stand-in is a symbol: the system tells which of the sources' words are symbols.
#[cfg(all(test, target_os = "macos"))]
mod stand_in_coverage {
    use std::path::Path;

    use super::*;

    /// Words in the sources that name other things (keys, commands, settings), though a symbol of the name exists.
    const NOT_SYMBOLS: &[&str] = &[
        "a", "abc", "abs", "ac", "alt", "app", "bag", "bandage", "baseball", "case", "cat", "control", "display",
        "divide", "document", "dog", "drop", "escape", "figure", "fish", "flag", "grid", "info", "k", "kph", "leaf",
        "left", "level", "lock", "mail", "map", "message", "mph", "number", "numbers", "option", "person", "pi",
        "power", "receipt", "return", "right", "safari", "shift", "smoke", "space", "sum", "swift", "table", "target",
        "textbox", "tree", "triangle", "volume",
    ];

    fn words(folder: &Path, found: &mut std::collections::BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                words(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("ui/symbols.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                for (index, literal) in text.split('"').enumerate() {
                    let symbol_like = !literal.is_empty()
                        && literal.split('.').all(|part| {
                            !part.is_empty()
                                && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                        })
                        && literal.as_bytes()[0].is_ascii_lowercase();
                    if index % 2 == 1 && symbol_like {
                        found.insert(literal.to_owned());
                    }
                }
            }
        }
    }

    #[test]
    fn every_symbol_in_the_sources_has_a_stand_in() {
        let shell = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut found = std::collections::BTreeSet::new();
        words(&shell.join("src"), &mut found);
        words(&shell.join("../openarc-native/src"), &mut found);
        words(&shell.join("../../Core/openarc-core/src"), &mut found);
        let missing: Vec<_> = found
            .iter()
            .filter(|word| !NOT_SYMBOLS.contains(&word.as_str()) && !stand_ins().contains_key(word.as_str()))
            .filter(|word| openarc_native::symbol_image(word, 13., 0., 1.).is_some())
            .collect();
        assert!(missing.is_empty(), "symbols without a stand-in off the Mac: {missing:?}");
    }

    #[test]
    fn every_stand_in_is_a_symbol() {
        let unknown: Vec<_> =
            stand_ins().keys().filter(|name| openarc_native::symbol_image(name, 13., 0., 1.).is_none()).collect();
        assert!(unknown.is_empty(), "not symbols: {unknown:?}");
    }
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
    fn display_symbols_cache_each_backing_scale_separately() {
        let share = |scale| display_symbol("square.and.arrow.up", 13., Weight::Semibold, scale);
        let first = share(1.);
        let retina = share(2.);
        assert_ne!(first.path, retina.path);
        assert_eq!(first.path, share(1.).path);
        assert_ne!(load(&first.path), load(&retina.path));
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
