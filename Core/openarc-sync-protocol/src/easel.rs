//! An Easel's look, shared by the apps and the server: the palette's colors, the paragraph styles' type, an arrow's
//! head, and the Easel as a static web page (`page`). Names are the stored format's (`vibrant`, `lightBlue`, `h1`,
//! `clean`), so the server reads them from a shared document as the apps write them.

pub mod page;

/// The document is this many points wide; a page scales it to its width.
pub const WIDTH: f64 = 1000.0;
/// Shapes are stroked this wide, in Easel points.
pub const STROKE_WIDTH: f64 = 2.5;
/// Captures and link cards have corners this round, in Easel points.
pub const CARD_RADIUS: f64 = 10.0;
/// Text sits this far inside its frame on the left and right, in Easel points.
pub const TEXT_INSET: f64 = 5.0;
/// Each picture a shared Easel carries is at most this large.
pub const SHARE_IMAGE_LIMIT: usize = 1536 * 1024;
/// All the pictures of a shared Easel together are at most this large, so the request fits the server's body limit.
pub const SHARE_IMAGES_LIMIT: usize = 5 * 1024 * 1024;

/// The color as 0xRRGGBB; black and white trade places in dark mode. `None` for a name the format lacks.
pub fn color_rgb(palette: &str, color: &str, dark: bool) -> Option<u32> {
    match color {
        "black" => return Some(if dark { 0xFFFFFF } else { 0x000000 }),
        "white" => return Some(if dark { 0x000000 } else { 0xFFFFFF }),
        "gray" => return Some(0xBBBBBB),
        _ => {}
    }
    let chill = match palette {
        "chill" => true,
        "vibrant" => false,
        _ => return None,
    };
    Some(match (chill, color) {
        (true, "pink") => 0xF2C2AC,
        (true, "red") => 0xD74807,
        (true, "yellow") => 0xC2A12A,
        (true, "lightGreen") => 0xD0D87F,
        (true, "darkGreen") => 0x1D5914,
        (true, "lightBlue") => 0x55A2BD,
        (true, "darkBlue") => 0x3139FB,
        (true, "purple") => 0xA6729D,
        (false, "pink") => 0xFF994E,
        (false, "red") => 0xF53714,
        (false, "yellow") => 0xFFD335,
        (false, "lightGreen") => 0x34E895,
        (false, "darkGreen") => 0x107A00,
        (false, "lightBlue") => 0x00C7F3,
        (false, "darkBlue") => 0x3139FB,
        (false, "purple") => 0xC0009F,
        _ => return None,
    })
}

/// Every color name, in the picker's order.
pub const COLORS: [&str; 11] =
    ["black", "yellow", "pink", "red", "lightGreen", "darkGreen", "white", "gray", "purple", "lightBlue", "darkBlue"];

/// A paragraph style's type: its size in Easel points, its CSS weight, and the line's height as a multiple of the
/// size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    pub size: f64,
    pub weight: u16,
    pub line_height: f64,
}

/// The type of a paragraph style (`ultra`, `h0`, `h1`, `h2`, `body`) in a font (`clean`, `hip`, `fancy`, `mono`).
pub fn font_metrics(font: &str, style: &str) -> Option<FontMetrics> {
    const REGULAR: u16 = 400;
    const BOLD: u16 = 700;
    const HEAVY: u16 = 800;
    const BLACK: u16 = 900;
    let (size, weight) = match (font, style) {
        ("mono", "ultra") => (80., BOLD),
        ("mono", "h0") => (60., BOLD),
        ("mono", "h1") => (44., BOLD),
        ("mono", "h2") => (24., BOLD),
        ("mono", "body") => (15., REGULAR),
        ("fancy", "ultra") => (80., REGULAR),
        ("fancy", "h0") => (60., REGULAR),
        ("fancy", "h1") => (48., REGULAR),
        ("fancy", "h2") => (28., REGULAR),
        ("fancy", "body") => (16., REGULAR),
        ("hip", "ultra") => (80., BLACK),
        ("hip", "h0") => (60., BLACK),
        ("hip", "h1") => (44., BLACK),
        ("hip", "h2") => (21., BOLD),
        ("hip", "body") => (18., REGULAR),
        ("clean", "ultra") => (80., HEAVY),
        ("clean", "h0") => (60., HEAVY),
        ("clean", "h1") => (44., HEAVY),
        ("clean", "h2") => (24., BOLD),
        ("clean", "body") => (15., REGULAR),
        _ => return None,
    };
    let line_height = match font {
        "clean" => 1.2,
        "hip" => 1.28,
        "fancy" => 1.32,
        _ => 1.48,
    };
    Some(FontMetrics { size, weight, line_height })
}

/// An arrow's two head strokes, each from the returned point to `end`, for a drawing `scale` view points to an
/// Easel point: 32 at that scale, at most 0.3 of the arrow, at 45° either side.
pub fn arrow_head(start: (f64, f64), end: (f64, f64), scale: f64) -> [(f64, f64); 2] {
    let (dx, dy) = (start.0 - end.0, start.1 - end.1);
    let length = dx.hypot(dy).max(1.);
    let flare = (32. * scale).min(0.3 * length) / length;
    [std::f64::consts::FRAC_PI_4, -std::f64::consts::FRAC_PI_4].map(|angle| {
        (end.0 + (dx * angle.cos() - dy * angle.sin()) * flare, end.1 + (dx * angle.sin() + dy * angle.cos()) * flare)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_type_by_their_stored_names() {
        assert_eq!(color_rgb("vibrant", "lightBlue", false), Some(0x00C7F3));
        assert_eq!(color_rgb("chill", "black", true), Some(0xFFFFFF));
        assert_eq!(color_rgb("chill", "teal", false), None);
        assert_eq!(font_metrics("hip", "h2"), Some(FontMetrics { size: 21., weight: 700, line_height: 1.28 }));
        assert_eq!(font_metrics("serif", "h2"), None);
        let [left, right] = arrow_head((0., 0.), (100., 0.), 1.);
        assert!((left.0 - right.0).abs() < 1e-9 && (left.1 + right.1).abs() < 1e-9);
    }
}
