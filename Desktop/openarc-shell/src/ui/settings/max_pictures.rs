//! Settings ▸ Max's pictures on Windows and Linux, where AppKit cannot draw them: the same scenes as the Mac app's
//! `BrowserMaxFeaturePicture` and the pane's banner, with the symbols' stand-ins (`symbols::stand_in_svg`). The shapes
//! are an SVG drawn into a picture; the words are GPUI text over it, in the window's font.

use gpui::{AnyElement, FontWeight, Rgba, div, prelude::*, px};

use super::SettingsWindow;
use crate::ui::symbols::{Weight, stand_in_svg};

/// Pixels a point the pictures are drawn at: sharp on every scale factor up to 300 %.
const SCALE: f32 = 3.;

type Color = [f32; 4];

const INK: Color = [0.11, 0.11, 0.16, 1.];
const GRAY: Color = [0.55, 0.56, 0.62, 1.];
const LINE: Color = [0.84, 0.85, 0.89, 1.];
const BLUE: Color = [0.25, 0.3, 0.93, 1.];
const WHITE: Color = [1., 1., 1., 1.];
const BRAND_BLUE: Color = [0x31 as f32 / 255., 0x39 as f32 / 255., 0xfb as f32 / 255., 1.];
const CREAM: Color = [0xff as f32 / 255., 0xfa as f32 / 255., 0xdd as f32 / 255., 1.];

fn alpha(color: Color, alpha: f32) -> Color {
    [color[0], color[1], color[2], alpha]
}

/// SVG attributes painting with `color`: `fill` or `stroke`, and its opacity.
fn paint(kind: &str, color: Color) -> String {
    let byte = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    format!(r#"{kind}="rgb({},{},{})" {kind}-opacity="{}""#, byte(color[0]), byte(color[1]), byte(color[2]), color[3])
}

fn rgba(color: Color) -> Rgba {
    Rgba { r: color[0], g: color[1], b: color[2], a: color[3] }
}

/// A rectangle as the Mac code gives it: origin and size, in points from the picture's top left.
#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn max_x(self) -> f32 {
        self.x + self.w
    }

    fn max_y(self) -> f32 {
        self.y + self.h
    }

    fn mid_x(self) -> f32 {
        self.x + self.w / 2.
    }

    fn mid_y(self) -> f32 {
        self.y + self.h / 2.
    }
}

/// Words drawn over the picture, at their top left, cut with an ellipsis past `width`.
#[derive(Clone)]
struct Words {
    text: String,
    size: f32,
    weight: FontWeight,
    color: Color,
    x: f32,
    y: f32,
    width: f32,
    struck: bool,
}

impl Words {
    fn new(text: &str, size: f32, weight: FontWeight, color: Color, x: f32, y: f32, width: f32) -> Self {
        Self { text: text.to_owned(), size, weight, color, x, y, width: width.max(0.), struck: false }
    }

    fn element(&self) -> AnyElement {
        div()
            .absolute()
            .left(px(self.x))
            .top(px(self.y))
            .w(px(self.width))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(self.size))
            .line_height(px(self.size * 1.25))
            .font_weight(self.weight)
            .text_color(rgba(self.color))
            .when(self.struck, |words| words.line_through())
            .child(self.text.clone())
            .into_any_element()
    }
}

/// An SVG scene being drawn, and the words over it.
struct Scene {
    svg: String,
    words: Vec<Words>,
    /// Elements GPUI lays out over the picture, as the Ask AI chip, as wide as its name.
    overlays: Vec<AnyElement>,
}

impl Scene {
    fn new() -> Self {
        Self { svg: String::new(), words: Vec::new(), overlays: Vec::new() }
    }

    fn rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" {}/>"#,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            paint("fill", color)
        ));
    }

    fn oval(&mut self, rect: Rect, color: Color) {
        self.svg.push_str(&format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" {}/>"#,
            rect.mid_x(),
            rect.mid_y(),
            rect.w / 2.,
            rect.h / 2.,
            paint("fill", color)
        ));
    }

    /// A symbol's stand-in centered in `rect`, as the Mac code centers the symbol's image.
    fn symbol(&mut self, name: &str, size: f32, weight: Weight, color: Color, rect: Rect) {
        let [red, green, blue, opacity] = color.map(|value| value.clamp(0., 1.));
        let paint = format!(
            "#{:02x}{:02x}{:02x}",
            (red * 255.).round() as u8,
            (green * 255.).round() as u8,
            (blue * 255.).round() as u8
        );
        let Some((svg, side)) = stand_in_svg(name, size, weight, &paint) else { return };
        // The stand-in is a whole `<svg>`: placed as a nested one.
        let placed = svg.replacen(
            "<svg ",
            &format!(r#"<svg x="{}" y="{}" opacity="{opacity}" "#, rect.mid_x() - side / 2., rect.mid_y() - side / 2.),
            1,
        );
        self.svg.push_str(&placed);
    }

    fn words(&mut self, words: Words) {
        self.words.push(words);
    }

    /// The scene in a `width` × `height` SVG, clipped to `clip` with `radius` corners.
    fn document(&self, width: f32, height: f32, under: &str, clip: Rect, radius: f32) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><defs><clipPath id="tile"><rect x="{}" y="{}" width="{}" height="{}" rx="{radius}"/></clipPath></defs>{under}<g clip-path="url(#tile)">{}</g></svg>"#,
            clip.x, clip.y, clip.w, clip.h, self.svg
        )
    }
}

/// The SVG drawn into a PNG at `SCALE` pixels a point; `grain` adds the brand's white grain (7 % at most, as the
/// welcome's blue field) where the picture is `grain`'s color.
fn rasterize(svg: &str, width: f32, height: f32, grain: Option<Color>) -> Option<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default()).ok()?;
    let (pixels_wide, pixels_high) = ((width * SCALE).ceil() as u32, (height * SCALE).ceil() as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pixels_wide, pixels_high)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(SCALE, SCALE), &mut pixmap.as_mut());
    let mut image = image::load_from_memory(&pixmap.encode_png().ok()?).ok()?.into_rgba8();
    if let Some(field) = grain {
        let field = field.map(|value| (value * 255.).round() as i32);
        let mut state: u32 = 0x9e37_79b9;
        for pixel in image.pixels_mut() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let near = (0..3).all(|channel| (pixel.0[channel] as i32 - field[channel]).abs() <= 2);
            if near && pixel.0[3] == 255 {
                let amount = (state % 19) as f32 / 255.;
                for channel in 0..3 {
                    pixel.0[channel] = (pixel.0[channel] as f32 * (1. - amount) + 255. * amount).round() as u8;
                }
            }
        }
    }
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// A feature's picture, `askAI`'s command bar in the assistant's `color`, or the `badge` before Enable Max, `width` ×
/// `height` points (`oa_settings_max_picture_png`'s scenes).
pub(super) fn picture(
    view: &mut SettingsWindow,
    feature: &str,
    words: &[&str],
    color: [f64; 3],
    width: f32,
    height: f32,
) -> gpui::Div {
    let color = [color[0] as f32, color[1] as f32, color[2] as f32, 1.];
    let bounds = Rect::new(0., 0., width, height);
    let mut scene = Scene::new();
    let (svg, key) = if feature == "badge" {
        scene.symbol("sparkles", 13., Weight::Semibold, WHITE, bounds);
        (
            scene.document(width, height, "", bounds, 6.).replace(
                "<g clip-path",
                &format!(
                    r#"<rect width="{width}" height="{height}" rx="6" {}/><g clip-path"#,
                    paint("fill", BRAND_BLUE)
                ),
            ),
            "badge".to_owned(),
        )
    } else {
        let tile = Rect::new(3., 3., width - 6., height - 6.);
        let background = match feature {
            "askAI" => [0, 1, 2].map(|channel| color[channel] + (1. - color[channel]) * 0.55),
            "tidyTabs" => [0.85, 0.82, 0.96],
            "instantLinks" => [0.93, 0.95, 0.97],
            "fiveSecondPreviews" => [0.8, 0.78, 0.96],
            "askOnPage" => [0.98, 0.84, 0.62],
            "tidyTabTitles" => [0.6, 0.43, 0.58],
            _ => [BRAND_BLUE[0], BRAND_BLUE[1], BRAND_BLUE[2]],
        };
        scene.rounded(tile, 0., [background[0], background[1], background[2], 1.]);
        draw_scene(&mut scene, feature, words, color, tile);
        let frame = format!(r#"<rect width="{width}" height="{height}" rx="9" fill="white"/>"#);
        (scene.document(width, height, &frame, tile, 6.5), format!("{feature}:{}:{color:?}", words.join("|")))
    };
    let picture =
        view.picture(&format!("max-picture-drawn:{key}:{width}x{height}"), || rasterize(&svg, width, height, None));
    div()
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(height))
        .children(picture.map(|picture| gpui::img(picture).absolute().size_full()))
        .child(
            div()
                .absolute()
                .left(px(3.))
                .top(px(3.))
                .w(px(width - 6.))
                .h(px(height - 6.))
                .overflow_hidden()
                .children(scene.overlays)
                .children(scene.words.iter().map(|words| {
                    // The words are laid out in the picture's points; the clip starts at the tile.
                    let mut moved = words.clone();
                    moved.x -= 3.;
                    moved.y -= 3.;
                    moved.element()
                })),
        )
}

fn draw_scene(scene: &mut Scene, feature: &str, words: &[&str], color: Color, tile: Rect) {
    let word = |index: usize| words.get(index).copied().unwrap_or_default();
    match feature {
        // The Today divider: a wavy line, the brush and Close.
        "tidyTabs" => {
            let mid_y = tile.mid_y();
            let mut path = format!("M{} {mid_y}", tile.x + 4.);
            let mut x = tile.x + 4.;
            while x < tile.x + 50. {
                x += 1.;
                let y = mid_y + ((x - tile.x) / 7. * 2. * std::f32::consts::PI).sin() * 2.;
                path.push_str(&format!(" L{x} {y}"));
            }
            scene.svg.push_str(&format!(
                r#"<path d="{path}" fill="none" {} stroke-width="1.4" stroke-linecap="round"/>"#,
                paint("stroke", [0.55, 0.5, 0.78, 1.])
            ));
            let shade = [0.42, 0.38, 0.62, 1.];
            scene.symbol(
                "paintbrush.pointed.fill",
                11.,
                Weight::Semibold,
                shade,
                Rect::new(tile.x + 54., mid_y - 8., 16., 16.),
            );
            scene.symbol("xmark", 9., Weight::Bold, shade, Rect::new(tile.x + 72., mid_y - 8., 14., 16.));
        }
        // A blank tab finding the top result: its toolbar, a spinner and grey lines.
        "instantLinks" => {
            scene.rounded(Rect::new(tile.x, tile.y, tile.w, 10.), 0., [0.47, 0.66, 0.79, 1.]);
            scene.symbol("rays", 8., Weight::Regular, GRAY, Rect::new(tile.x + 5., tile.y + 16., 10., 10.));
            scene.words(Words::new(word(0), 6.5, FontWeight::MEDIUM, INK, tile.x + 17., tile.y + 16., tile.w - 20.));
            scene.rounded(Rect::new(tile.x + 6., tile.y + 32., tile.w - 12., 6.), 2., LINE);
            scene.rounded(Rect::new(tile.x + 6., tile.y + 43., tile.w - 12., 6.), 2., LINE);
        }
        // A preview card: a picture of the page over a few summary lines.
        "fiveSecondPreviews" => {
            let card = Rect::new(tile.x + 10., tile.y + 5., tile.w - 20., tile.h + 6.);
            scene.rounded(card, 3., WHITE);
            let picture = Rect::new(card.x + 3., card.y + 3., card.w - 6., 22.);
            let (cos, sin) = (20f32.to_radians().cos(), 20f32.to_radians().sin());
            scene.svg.push_str(&format!(
                r#"<defs><linearGradient id="page" x1="0" y1="0" x2="{cos}" y2="{sin}"><stop offset="0" stop-color="rgb(92,69,51)"/><stop offset="0.5" stop-color="rgb(199,158,107)"/><stop offset="1" stop-color="rgb(77,61,51)"/></linearGradient></defs><rect x="{}" y="{}" width="{}" height="{}" fill="url(#page)"/>"#,
                picture.x, picture.y, picture.w, picture.h
            ));
            for (index, width) in [0.92, 0.8, 0.88].into_iter().enumerate() {
                let y = picture.max_y() + 5. + index as f32 * 6.;
                scene.oval(Rect::new(card.x + 4., y + 0.5, 2., 2.), alpha(INK, 0.75));
                scene.rounded(Rect::new(card.x + 9., y, (card.w - 13.) * width, 3.), 0., LINE);
            }
        }
        // Find with a question and the answer under it.
        "askOnPage" => {
            let bar = Rect::new(tile.x + 6., tile.y + 8., tile.w - 12., 14.);
            scene.rounded(bar, 4., INK);
            scene.symbol(
                "magnifyingglass",
                6.5,
                Weight::Semibold,
                alpha(WHITE, 0.7),
                Rect::new(bar.x + 3., bar.y + 2., 10., 10.),
            );
            scene.words(Words::new(word(0), 6.5, FontWeight::MEDIUM, WHITE, bar.x + 14., bar.y + 3., bar.w - 16.));
            let answer = Rect::new(bar.x, bar.max_y() + 3., bar.w, 24.);
            scene.rounded(answer, 4., INK);
            scene.symbol(
                "sparkles",
                6.,
                Weight::Semibold,
                alpha(WHITE, 0.6),
                Rect::new(answer.x + 3., answer.y + 3., 8., 8.),
            );
            scene.rounded(Rect::new(answer.x + 6., answer.y + 12., answer.w - 12., 3.), 0., alpha(WHITE, 0.55));
            scene.rounded(Rect::new(answer.x + 6., answer.y + 18., (answer.w - 12.) * 0.6, 3.), 0., alpha(WHITE, 0.55));
        }
        // A pinned tab with its tidier title and how to rename it, sparkling.
        "tidyTabTitles" => {
            let pill = Rect::new(tile.x + 5., tile.mid_y() - 9., tile.w - 10., 18.);
            scene.rounded(pill, 4., WHITE);
            scene.rounded(Rect::new(pill.x + 4., pill.mid_y() - 3., 7., 6.), 1.5, [0.45, 0.18, 0.36, 1.]);
            scene.words(Words::new(word(0), 5.8, FontWeight::BOLD, BLUE, pill.x + 14., pill.y + 2., pill.w - 16.));
            scene.words(Words::new(
                word(1),
                5.,
                FontWeight::MEDIUM,
                alpha(BLUE, 0.75),
                pill.x + 14.,
                pill.y + 10.,
                pill.w - 16.,
            ));
            for (x, y) in [(0.15, 0.2), (0.42, 0.12), (0.78, 0.18), (0.88, 0.82), (0.3, 0.86), (0.6, 0.9)] {
                let (x, y) = (tile.x + tile.w * x, tile.y + tile.h * y);
                scene.oval(Rect::new(x - 0.8, y - 0.8, 1.6, 1.6), alpha(WHITE, 0.85));
            }
        }
        // Tidy Downloads' card: the new name and the old one struck through.
        "tidyDownloads" => {
            let card = Rect::new(tile.x + 6., tile.mid_y() - 14., tile.w - 12., 28.);
            scene.rounded(card, 4., WHITE);
            scene.words(Words::new(word(0), 4.6, FontWeight::MEDIUM, BLUE, card.x + 4., card.y + 3., card.w - 22.));
            scene.symbol(
                "arrow.uturn.backward",
                4.5,
                Weight::Bold,
                GRAY,
                Rect::new(card.max_x() - 15., card.y + 3., 6., 6.),
            );
            scene.symbol("xmark", 4.5, Weight::Bold, GRAY, Rect::new(card.max_x() - 8., card.y + 3., 6., 6.));
            scene.words(Words::new(word(1), 7., FontWeight::SEMIBOLD, INK, card.x + 4., card.y + 10., card.w - 8.));
            let mut old =
                Words::new("387404876.pdf", 5., FontWeight::NORMAL, GRAY, card.x + 4., card.y + 19., card.w - 8.);
            old.struck = true;
            scene.words(old);
        }
        // The command bar asking the chosen assistant: its name on a chip of its color, then the question.
        "askAI" => {
            let bar = Rect::new(tile.x + 6., tile.mid_y() - 9., tile.w + 10., 18.);
            scene.rounded(bar, 5., WHITE);
            scene.symbol("magnifyingglass", 7., Weight::Semibold, INK, Rect::new(bar.x + 4., bar.y + 4., 10., 10.));
            scene.overlays.push(
                div()
                    .absolute()
                    .left(px(bar.x + 16. - 3.))
                    .top(px(bar.y + 4. - 3.))
                    .w(px(bar.max_x() - bar.x - 16.))
                    .h(px(10.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex_none()
                            .h(px(10.))
                            .px(px(4.))
                            .rounded(px(5.))
                            .bg(rgba(color))
                            .text_size(px(5.5))
                            .line_height(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(WHITE))
                            .child(word(1).to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(6.))
                            .line_height(px(10.))
                            .text_color(rgba(GRAY))
                            .child(word(0).to_owned()),
                    )
                    .into_any_element(),
            );
        }
        _ => {}
    }
}

/// The pane's banner, `width` × `height` points on the window's `background`: the brand's blue field with a wavy
/// bottom edge, grain and sparkles, and the pane's title in cream (`oa_settings_max_banner_png`).
pub(super) fn banner(view: &mut SettingsWindow, title: &str, width: f32, height: f32, background: Rgba) -> AnyElement {
    const WAVE_DEPTH: f32 = 4.;
    const WAVE_LENGTH: f32 = 14.;
    let field_bottom = height - WAVE_DEPTH * 2.;
    let mut field = format!("M0 0 L{width} 0 L{width} {field_bottom}");
    let (mut x, mut up) = (width, true);
    while x > 0. {
        let next = (x - WAVE_LENGTH / 2.).max(0.);
        let control = field_bottom + if up { -WAVE_DEPTH } else { WAVE_DEPTH };
        field.push_str(&format!(
            " C{} {control} {} {control} {next} {field_bottom}",
            x - WAVE_LENGTH / 6.,
            next + WAVE_LENGTH / 6.
        ));
        x = next;
        up = !up;
    }
    field.push_str(" Z");
    let mut scene = Scene::new();
    for (x, y, size) in [
        (0.06, 0.22, 18.),
        (0.2, 0.68, 26.),
        (0.31, 0.2, 13.),
        (0.69, 0.18, 20.),
        (0.8, 0.62, 24.),
        (0.93, 0.3, 15.),
        (0.5, 0.84, 11.),
    ] {
        let center = (width * x, (height - 8.) * y);
        scene.symbol("sparkle", size, Weight::Bold, alpha(CREAM, 0.55), Rect::new(center.0, center.1, 0., 0.));
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><defs><clipPath id="field"><path d="{field}"/></clipPath><clipPath id="card"><rect width="{width}" height="{height}" rx="10"/></clipPath></defs><g clip-path="url(#card)"><rect width="{width}" height="{height}" {}/><g clip-path="url(#field)"><rect width="{width}" height="{height}" {}/>{}</g></g></svg>"#,
        paint("fill", [background.r, background.g, background.b, 1.]),
        paint("fill", BRAND_BLUE),
        scene.svg
    );
    let key = format!("max-banner-drawn:{width}x{height}:{background:?}");
    let picture = view.picture(&key, || rasterize(&svg, width, height, Some(BRAND_BLUE)));
    div()
        .relative()
        .w_full()
        .h(px(height))
        .children(picture.map(|picture| gpui::img(picture).absolute().size_full()))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .h(px(field_bottom))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(56.))
                .line_height(px(64.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgba(CREAM))
                .child(title.to_owned()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_draws() {
        for feature in
            ["tidyTabs", "instantLinks", "fiveSecondPreviews", "askOnPage", "tidyTabTitles", "tidyDownloads", "askAI"]
        {
            let mut scene = Scene::new();
            let tile = Rect::new(3., 3., 90., 58.);
            draw_scene(&mut scene, feature, &["Ask", "ChatGPT"], [0.4, 0.6, 0.5, 1.], tile);
            let svg = scene.document(96., 64., "", tile, 6.5);
            assert!(rasterize(&svg, 96., 64., None).is_some(), "{feature}");
        }
    }

    #[test]
    fn a_symbol_sits_centered_in_its_place() {
        let mut scene = Scene::new();
        scene.symbol("xmark", 10., Weight::Bold, INK, Rect::new(10., 20., 20., 20.));
        // A side of 12 points centered on (20, 30).
        assert!(scene.svg.starts_with(r#"<svg x="14" y="24""#), "{}", scene.svg);
    }

    #[test]
    fn colors_carry_their_opacity() {
        assert_eq!(paint("fill", alpha(WHITE, 0.5)), r#"fill="rgb(255,255,255)" fill-opacity="0.5""#);
    }
}
