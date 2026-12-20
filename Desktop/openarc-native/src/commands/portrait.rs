//! In-memory renderer for the Portrait card on Windows and Linux. Match the geometry in
//! openarc_native_commands_mac.m for both the preview and the exported PNG.

use super::PortraitBackdrop;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Point, Shader,
    SpreadMode, Transform,
};

fn hue(h: f64, s: f64, v: f64) -> Color {
    let component = |n: f64| {
        let k = (n + h * 6.).rem_euclid(6.);
        (v * (1. - s * k.min(4. - k).clamp(0., 1.))) as f32
    };
    Color::from_rgba(component(5.), component(3.), component(1.), 1.).unwrap_or(Color::BLACK)
}

fn gradient(colors: &[Color], start: (f32, f32), end: (f32, f32)) -> Option<Shader<'static>> {
    let stops =
        colors.iter().enumerate().map(|(i, &c)| GradientStop::new(i as f32 / (colors.len() - 1) as f32, c)).collect();
    LinearGradient::new(
        Point::from_xy(start.0, start.1),
        Point::from_xy(end.0, end.1),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    let r = radius.min(w.min(h) * 0.5);
    let k = r * 0.5522848;
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - r + k, y, right, y + r - k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - r + k, right - r + k, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + r - k, bottom, x, bottom - r + k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

fn fill(image: &mut Pixmap, path: &Path, shader: Shader<'_>, transform: Transform) {
    image.fill_path(path, &Paint { shader, ..Default::default() }, FillRule::Winding, transform, None);
}

pub(super) fn slider(value: f64, width: f64, scale: f64) -> Option<Vec<u8>> {
    if !(65.0..=1024.).contains(&width) || !(0.25..=8.).contains(&scale) || !value.is_finite() {
        return None;
    }
    let mut image = Pixmap::new((width * scale).round() as u32, (30. * scale).round() as u32)?;
    let t = Transform::from_scale(scale as f32, scale as f32);
    let width = width as f32;
    let rainbow: Vec<_> = (0..=10).map(|i| hue(i as f64 / 10., 0.6, 1.)).collect();
    fill(&mut image, &rounded(32., 7., width - 64., 12., 6.)?, gradient(&rainbow, (32., 13.), (width - 32., 13.))?, t);
    let knob = 32. + (width - 64.) * value.clamp(0., 1.) as f32;
    for (x, r, color) in
        [(12., 8., Color::from_rgba8(64, 64, 64, 255)), (width - 12., 8., Color::BLACK), (knob, 12., Color::WHITE)]
    {
        fill(&mut image, &PathBuilder::from_circle(x, 13., r)?, Shader::SolidColor(color), t);
    }
    image.encode_png().ok()
}

#[cfg(windows)]
fn desktop_picture() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    let mut path = [0u16; 260];
    // SAFETY: the system writes at most the supplied number of UTF-16 units.
    if unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, path.as_mut_ptr().cast(), 0) } == 0 {
        return None;
    }
    String::from_utf16(&path[..path.iter().position(|&v| v == 0)?]).ok()
}

#[cfg(target_os = "linux")]
fn desktop_picture() -> Option<String> {
    let setting = |key: &str| {
        let output =
            std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.background", key]).output().ok()?;
        let value = std::str::from_utf8(&output.stdout).ok()?.trim().trim_matches('\'').strip_prefix("file://")?;
        value.starts_with('/').then(|| value.replace("%20", " "))
    };
    setting("picture-uri").or_else(|| setting("picture-uri-dark"))
}

fn wallpaper() -> Option<Pixmap> {
    #[cfg(not(target_os = "macos"))]
    {
        let bytes = crate::file_previews::read_local(&desktop_picture()?, 32 * 1024 * 1024)?;
        let picture = crate::file_previews::decode(&bytes, image::guess_format(&bytes).ok()?)?.into_rgb8();
        let mut pixels = Pixmap::new(picture.width(), picture.height())?;
        for (out, p) in pixels.pixels_mut().iter_mut().zip(picture.pixels()) {
            *out = tiny_skia::PremultipliedColorU8::from_rgba(p[0], p[1], p[2], 255)?;
        }
        Some(pixels)
    }
    #[cfg(target_os = "macos")]
    None
}

fn background(image: &mut Pixmap, page: &Pixmap, choice: PortraitBackdrop) -> Option<()> {
    let (w, h) = (image.width() as f32, image.height() as f32);
    if choice == PortraitBackdrop::Wallpaper
        && let Some(photo) = wallpaper()
    {
        let scale = (w / photo.width() as f32).max(h / photo.height() as f32);
        let t = Transform::from_scale(scale, scale)
            .post_translate((w - photo.width() as f32 * scale) / 2., (h - photo.height() as f32 * scale) / 2.);
        image.draw_pixmap(
            0,
            0,
            photo.as_ref(),
            &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
            t,
            None,
        );
        return Some(());
    }
    let colors = if let PortraitBackdrop::Hue(hue_value) = choice {
        [hue(hue_value, 0.3, 0.95), hue(hue_value, 0.5, 0.68)]
    } else {
        let base = match choice {
            PortraitBackdrop::Black => [0.; 3],
            PortraitBackdrop::SiteColor => {
                let rows = (page.height() * 3 / 100).max(1);
                let strip = &page.data()[..(rows * page.width()) as usize * 4];
                let mut sum = [0u64; 3];
                for pixel in strip.chunks_exact(4) {
                    for i in 0..3 {
                        sum[i] += pixel[i] as u64;
                    }
                }
                sum.map(|s| s as f32 / (strip.len() / 4) as f32 / 255.)
            }
            _ => [0.25; 3],
        };
        [base, base.map(|v| v * 0.8 + 0.2)].map(|[r, g, b]| Color::from_rgba(r, g, b, 1.).unwrap_or(Color::BLACK))
    };
    let (sin, cos) = 35f32.to_radians().sin_cos();
    let len = (w * cos + h * sin) / 2.;
    let shader = gradient(&colors, (w / 2. - len * cos, h / 2. - len * sin), (w / 2. + len * cos, h / 2. + len * sin))?;
    image.fill_rect(
        tiny_skia::Rect::from_xywh(0., 0., w, h)?,
        &Paint { shader, ..Default::default() },
        Transform::identity(),
        None,
    );
    Some(())
}

pub(super) fn compose(
    bytes: &[u8],
    backdrop: PortraitBackdrop,
    watermark: bool,
    canvas: Option<(f64, f64)>,
) -> Option<Vec<u8>> {
    let page = Pixmap::decode_png(bytes).ok()?;
    let width = (page.width() as f64 * 1.33).clamp(960., 8192.);
    let (w, h) = canvas.unwrap_or((width, width * 128. / 240.));
    if !(1.0..=8192.).contains(&w) || !(1.0..=8192.).contains(&h) {
        return None;
    }
    let mut out = Pixmap::new(w.round() as u32, h.round() as u32)?;
    background(&mut out, &page, backdrop)?;
    let (w, h) = (out.width() as f32, out.height() as f32);
    let scale = (w * 0.58 / page.width() as f32).min(h * 0.76 / page.height() as f32);
    let (pw, ph) = (page.width() as f32 * scale, page.height() as f32 * scale);
    let (x, y) = ((w - pw) / 2., (h - ph) / 2.);
    let (inset, radius) = (w * 0.0085, w * 0.02);
    fill(
        &mut out,
        &rounded(x - inset, y - inset, pw + 2. * inset, ph + 2. * inset, radius + inset)?,
        Shader::SolidColor(Color::from_rgba8(255, 255, 255, 102)),
        Transform::identity(),
    );
    let mut mask = Mask::new(out.width(), out.height())?;
    mask.fill_path(&rounded(x, y, pw, ph, radius)?, FillRule::Winding, true, Transform::identity());
    let paint = PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, page.as_ref(), &paint, Transform::from_scale(scale, scale).post_translate(x, y), Some(&mask));
    if watermark {
        draw_mark(&mut out)?;
    }
    out.encode_png().ok()
}

// The bundled face keeps the mark independent of the desktop's installed fonts.
fn draw_mark(out: &mut Pixmap) -> Option<()> {
    struct Outline(PathBuilder, f32);
    impl ttf_parser::OutlineBuilder for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            self.0.move_to(self.1 + x, -y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.0.line_to(self.1 + x, -y);
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.0.quad_to(self.1 + x1, -y1, self.1 + x, -y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.0.cubic_to(self.1 + x1, -y1, self.1 + x2, -y2, self.1 + x, -y);
        }
        fn close(&mut self) {
            self.0.close();
        }
    }
    let mut face =
        ttf_parser::Face::parse(include_bytes!("../../../../Sources/Browser/Resources/Fonts/Inter.ttf"), 0).ok()?;
    face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), 600.);
    let mut glyphs = Outline(PathBuilder::new(), 0.);
    for letter in "OpenArc".chars() {
        let glyph = face.glyph_index(letter)?;
        face.outline_glyph(glyph, &mut glyphs)?;
        glyphs.1 += face.glyph_hor_advance(glyph)? as f32;
    }
    let path = glyphs.0.finish()?;
    let w = out.width() as f32;
    let size = (w * 0.016).max(10.);
    let scale = size / face.units_per_em() as f32;
    let t = Transform::from_scale(scale, scale).post_translate(
        w * 0.98 - path.bounds().right() * scale,
        out.height() as f32 - w * 0.02 - path.bounds().bottom() * scale,
    );
    fill(out, &path, Shader::SolidColor(Color::from_rgba8(0, 0, 0, 85)), t.post_translate(0., size * 0.08));
    fill(out, &path, Shader::SolidColor(Color::from_rgba8(255, 255, 255, 204)), t);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use PortraitBackdrop::*;

    #[test]
    fn portrait_keeps_the_page_and_changes_only_the_backdrop_and_mark() {
        let mut page = Pixmap::new(400, 200).unwrap();
        page.fill(Color::from_rgba8(255, 0, 0, 255));
        let png = page.encode_png().unwrap();
        let render = |choice, mark| Pixmap::decode_png(&compose(&png, choice, mark, None).unwrap()).unwrap();
        let site = render(SiteColor, false);
        assert_eq!((site.width(), site.height()), (960, 512));
        assert_eq!(site.pixel(480, 256), page.pixel(1, 1));
        assert_eq!(site.pixel(0, 0).unwrap().red(), 255);
        let black = render(Black, false);
        assert!(black.pixel(0, 0).unwrap().red() < 5);
        let marked = render(Black, true);
        assert_eq!(&black.data()[..960 * 450 * 4], &marked.data()[..960 * 450 * 4]);
        assert_ne!(black.data(), marked.data());
        assert_ne!(render(Hue(0.5), false).data(), render(Gray, false).data());
        assert!(compose(b"not PNG", Gray, false, None).is_none());
    }

    #[test]
    fn portrait_slider_retains_transparency_and_scales_the_knob() {
        for scale in [1., 1.5, 2.] {
            let s = Pixmap::decode_png(&slider(0.5, 240., scale).unwrap()).unwrap();
            assert_eq!(s.width(), (240. * scale) as u32);
            assert_eq!(s.pixel(0, 0).unwrap().alpha(), 0);
            assert_eq!(s.pixel((120. * scale) as u32, (13. * scale) as u32).unwrap().green(), 255);
            assert_eq!(s.pixel((228. * scale) as u32, (13. * scale) as u32).unwrap().red(), 0);
        }
    }
}
