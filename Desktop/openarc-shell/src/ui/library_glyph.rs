//! The sidebar Library button's picture, as the AppKit interface's `BrowserLibraryButtonGlyph` draws it: a box
//! with a star, a dot and a triangle poking out of it. While the pointer is on the button the star stands up from
//! lying flat and glows, and the dot and then the triangle duck into the box and pop back out (0.6 s); when the
//! pointer leaves, the star settles flat again (0.3 s). The button's press pulls the picture in with it.
//!
//! Each frame is drawn with tiny-skia into an image GPUI shows over the button.

use std::{f32::consts::PI, sync::Arc, time::Instant};

use gpui::{RenderImage, Rgba, Window};
use resvg::tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

/// The picture's square in points, centered on the button.
pub const SIDE: f32 = 32.;
const HOVER_DURATION: f32 = 0.6;
const LEAVE_DURATION: f32 = 0.3;
/// The star's glow: a blur of this radius in its pressed color.
const GLOW_RADIUS: f32 = 2.5;

/// A part's place: moved, scaled and turned (degrees) about its own origin.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
    turn: f32,
}

impl Pose {
    const IDENTITY: Pose = Pose { x: 0., y: 0., scale_x: 1., scale_y: 1., turn: 0. };
    /// Lying flat on the box.
    const STAR_REST: Pose = Pose { scale_y: 0.55, ..Pose::IDENTITY };
    const STAR_RAISED: Pose = Pose { x: 0., y: -1.2, scale_x: 1.2, scale_y: 1.2, turn: -6. };

    fn scaled(scale: f32, turn: f32) -> Pose {
        Pose { scale_x: scale, scale_y: scale, turn, ..Pose::IDENTITY }
    }

    fn mix(self, to: Pose, t: f32) -> Pose {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        Pose {
            x: lerp(self.x, to.x),
            y: lerp(self.y, to.y),
            scale_x: lerp(self.scale_x, to.scale_x),
            scale_y: lerp(self.scale_y, to.scale_y),
            turn: lerp(self.turn, to.turn),
        }
    }

    fn transform(self) -> Transform {
        Transform::from_translate(self.x, self.y).pre_scale(self.scale_x, self.scale_y).pre_rotate(self.turn)
    }
}

/// What the picture shows at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    star: Pose,
    glow: f32,
    dot: Pose,
    triangle: Pose,
}

impl Frame {
    const REST: Frame = Frame { star: Pose::STAR_REST, glow: 0., dot: Pose::IDENTITY, triangle: Pose::IDENTITY };
}

/// Every key eases into the next on timing (0.3, 0, 0.2, 1).
fn keyframes<T: Copy>(t: f32, times: &[f32], values: &[T], mix: impl Fn(T, T, f32) -> T) -> T {
    let t = t.clamp(0., 1.);
    let index = times.iter().rposition(|time| *time <= t).unwrap_or(0).min(times.len() - 2);
    let span = (times[index + 1] - times[index]).max(f32::EPSILON);
    let progress = ((t - times[index]) / span).clamp(0., 1.);
    let eased = crate::ui::motion::Curve::Bezier { duration: 1., x1: 0.3, y1: 0., x2: 0.2, y2: 1. }
        .value(f64::from(progress)) as f32;
    mix(values[index], values[index + 1], eased)
}

/// The hover's motion `t` (0 to 1) in, from `start`.
fn hover_frame(start: Frame, t: f32) -> Frame {
    let star = keyframes(
        t,
        &[0., 0.4, 0.65, 1.],
        &[
            start.star,
            Pose { y: -1.6, ..Pose::scaled(1.32, -10.) },
            Pose { y: -1., ..Pose::scaled(1.15, 0.) },
            Pose::STAR_RAISED,
        ],
        Pose::mix,
    );
    let glow = keyframes(t, &[0., 0.4, 1.], &[start.glow, 0.9, 0.45], |a, b, t| a + (b - a) * t);
    // The dot and the triangle duck into the box and pop back out, one after the other.
    let pop = |delay: f32, turn: f32| {
        let hidden = Pose::scaled(0.01, turn);
        keyframes(
            t,
            &[0., 0.1 + delay, 0.25 + delay, 0.55 + delay, 0.8, 1.],
            &[Pose::IDENTITY, Pose::IDENTITY, hidden, hidden, Pose::scaled(1.25, 0.), Pose::IDENTITY],
            Pose::mix,
        )
    };
    Frame { star, glow, dot: pop(0., 0.), triangle: pop(0.05, 90.) }
}

/// Leaving's motion `t` in, from `start`.
fn leave_frame(start: Frame, t: f32) -> Frame {
    let to = |from: Pose, rest: Pose| keyframes(t, &[0., 1.], &[from, rest], Pose::mix);
    Frame {
        star: to(start.star, Pose::STAR_REST),
        glow: keyframes(t, &[0., 1.], &[start.glow, 0.], |a, b, t| a + (b - a) * t),
        dot: to(start.dot, Pose::IDENTITY),
        triangle: to(start.triangle, Pose::IDENTITY),
    }
}

/// The picture's state in a window: hovered or not, since when, and from what it showed then.
pub struct LibraryGlyph {
    hovered: bool,
    since: Option<Instant>,
    from: Frame,
    /// The last image made, with what it shows, and the one before it, dropped once replaced.
    image: Option<(Frame, Rgba, f32, Arc<RenderImage>)>,
}

impl Default for LibraryGlyph {
    fn default() -> Self {
        Self { hovered: false, since: None, from: Frame::REST, image: None }
    }
}

impl LibraryGlyph {
    fn frame(&self) -> (Frame, bool) {
        let Some(since) = self.since else {
            return (if self.hovered { hover_frame(self.from, 1.) } else { self.from }, false);
        };
        let elapsed = since.elapsed().as_secs_f32();
        if self.hovered {
            (hover_frame(self.from, elapsed / HOVER_DURATION), elapsed < HOVER_DURATION)
        } else {
            (leave_frame(self.from, elapsed / LEAVE_DURATION), elapsed < LEAVE_DURATION)
        }
    }

    /// The pointer came onto the button or left it.
    pub fn set_hovered(&mut self, hovered: bool) {
        if hovered == self.hovered {
            return;
        }
        let (now, _) = self.frame();
        self.hovered = hovered;
        if crate::ui::motion::reduce_motion() {
            self.since = None;
            self.from = if hovered { Frame { star: Pose::STAR_RAISED, ..Frame::REST } } else { Frame::REST };
            return;
        }
        self.from = now;
        self.since = Some(Instant::now());
    }

    /// The picture now, `SIDE` points a side, in `color`, pulled in to `press_scale`; asks for the next frame
    /// while it moves.
    pub fn image(
        &mut self,
        color: Rgba,
        glow: Rgba,
        press_scale: f32,
        window: &mut Window,
    ) -> Option<Arc<RenderImage>> {
        let (frame, moving) = self.frame();
        if moving {
            window.request_animation_frame();
        } else if self.since.take().is_some() {
            self.from = frame;
        }
        let scale = window.scale_factor();
        if let Some((shown, shown_color, shown_scale, image)) = &self.image
            && *shown == frame
            && *shown_color == color
            && *shown_scale == press_scale * scale
        {
            return Some(image.clone());
        }
        let image = draw(frame, color, glow, press_scale, scale)?;
        if let Some((_, _, _, old)) = self.image.replace((frame, color, press_scale * scale, image.clone())) {
            window.drop_image(old).ok();
        }
        Some(image)
    }
}

fn paint(color: Rgba) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba(color.r, color.g, color.b, color.a).unwrap_or(Color::BLACK));
    paint.anti_alias = true;
    paint
}

/// A box open at the top, with a handle slot near its rim.
fn box_path() -> Path {
    let (x, y, width, height) = (-5.9f32, -1.25f32, 13f32, 9.75f32);
    let (right, bottom) = (x + width, y + height);
    let (small, large) = (0.8f32, 2.6f32);
    let k = 0.552_284_8;
    let mut path = PathBuilder::new();
    path.move_to(x + small, y);
    path.line_to(right - small, y);
    path.cubic_to(right - small + small * k, y, right, y + small - small * k, right, y + small);
    path.line_to(right, bottom - large);
    path.cubic_to(right, bottom - large + large * k, right - large + large * k, bottom, right - large, bottom);
    path.line_to(x + large, bottom);
    path.cubic_to(x + large - large * k, bottom, x, bottom - large + large * k, x, bottom - large);
    path.line_to(x, y + small);
    path.cubic_to(x, y + small - small * k, x + small - small * k, y, x + small, y);
    path.close();
    // The slot, rounded at its ends.
    let (sx, sy, sw, sh, r) = (x + width / 2. - 2.2, y + 1.2, 4.4f32, 1.6f32, 0.8f32);
    path.move_to(sx + r, sy);
    path.line_to(sx + sw - r, sy);
    path.cubic_to(sx + sw - r + r * k, sy, sx + sw, sy + r - r * k, sx + sw, sy + r);
    path.cubic_to(sx + sw, sy + r + r * k, sx + sw - r + r * k, sy + sh, sx + sw - r, sy + sh);
    path.line_to(sx + r, sy + sh);
    path.cubic_to(sx + r - r * k, sy + sh, sx, sy + r + r * k, sx, sy + r);
    path.cubic_to(sx, sy + r - r * k, sx + r - r * k, sy, sx + r, sy);
    path.close();
    path.finish().expect("a box")
}

fn star_path() -> Path {
    let (center_x, center_y, outer, inner) = (0f32, -3.8f32, 4.2f32, 2.1f32);
    let mut path = PathBuilder::new();
    for index in 0..10 {
        let radius = if index % 2 == 0 { outer } else { inner };
        let angle = index as f32 * PI / 5. - PI / 2.;
        let (x, y) = (center_x + angle.cos() * radius, center_y + angle.sin() * radius);
        if index == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    path.finish().expect("a star")
}

/// Pointing right, around its middle.
fn triangle_path() -> Path {
    let side = 3.6f32;
    let height = side * 3f32.sqrt() / 2.;
    let mut path = PathBuilder::new();
    path.move_to(-height / 3., -side / 2.);
    path.line_to(height * 2. / 3., 0.);
    path.line_to(-height / 3., side / 2.);
    path.close();
    path.finish().expect("a triangle")
}

fn draw(frame: Frame, color: Rgba, glow: Rgba, press_scale: f32, scale: f32) -> Option<Arc<RenderImage>> {
    let pixels = (SIDE * scale).round() as u32;
    let mut pixmap = Pixmap::new(pixels, pixels)?;
    // The picture's middle sits 0.6 pt left of and half a point below the button's.
    let base = Transform::from_scale(scale, scale)
        .pre_translate(SIDE / 2. - 0.6, SIDE / 2. - 0.5)
        .pre_scale(press_scale, press_scale);
    let fill = paint(color);
    let outline = Stroke { width: 0.8, line_join: LineJoin::Round, line_cap: LineCap::Butt, ..Stroke::default() };
    pixmap.fill_path(&box_path(), &fill, FillRule::EvenOdd, base, None);
    let star = star_path();
    let star_transform = base.pre_translate(-3.1, -2.4).pre_concat(frame.star.transform());
    if frame.glow > 0.001 {
        // A blurred copy of the star in the glow's color, under it.
        let mut shadow = Pixmap::new(pixels, pixels)?;
        let shade = paint(Rgba { a: glow.a * frame.glow, ..glow });
        shadow.fill_path(&star, &shade, FillRule::Winding, star_transform, None);
        shadow.stroke_path(&star, &shade, &outline, star_transform, None);
        blur(&mut shadow, GLOW_RADIUS / 2. * scale);
        pixmap.draw_pixmap(0, 0, shadow.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    pixmap.fill_path(&star, &fill, FillRule::Winding, star_transform, None);
    pixmap.stroke_path(&star, &fill, &outline, star_transform, None);
    let dot = PathBuilder::from_oval(Rect::from_xywh(-1.1, -1.1, 2.2, 2.2)?)?;
    pixmap.fill_path(
        &dot,
        &fill,
        FillRule::Winding,
        base.pre_translate(1.6, -7.1).pre_concat(frame.dot.transform()),
        None,
    );
    let triangle = triangle_path();
    let triangle_transform = base.pre_translate(4.75, -4.).pre_concat(frame.triangle.transform());
    pixmap.fill_path(&triangle, &fill, FillRule::Winding, triangle_transform, None);
    pixmap.stroke_path(&triangle, &fill, &outline, triangle_transform, None);
    // GPUI takes BGRA with straight alpha.
    let mut bytes = Vec::with_capacity(pixmap.pixels().len() * 4);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        bytes.extend_from_slice(&[color.blue(), color.green(), color.red(), color.alpha()]);
    }
    let buffer = image::RgbaImage::from_raw(pixels, pixels, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// A Gaussian blur of deviation `sigma` pixels, as three box blurs each way.
fn blur(pixmap: &mut Pixmap, sigma: f32) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    // Box widths whose three passes approach the Gaussian.
    let ideal = (12. * sigma * sigma / 3. + 1.).sqrt();
    let radius = (((ideal - 1.) / 2.).floor().max(0.)) as usize;
    if radius == 0 {
        return;
    }
    let mut channels: Vec<[f32; 4]> = pixmap
        .pixels()
        .iter()
        .map(|pixel| [pixel.red() as f32, pixel.green() as f32, pixel.blue() as f32, pixel.alpha() as f32])
        .collect();
    let mut scratch = channels.clone();
    for _ in 0..3 {
        for (count, step, lines, line_step) in [(width, 1, height, width), (height, width, width, 1)] {
            for line in 0..lines {
                let start = line * line_step;
                for index in 0..count {
                    let mut sum = [0f32; 4];
                    let low = index.saturating_sub(radius);
                    let high = (index + radius).min(count - 1);
                    for other in low..=high {
                        let value = channels[start + other * step];
                        for channel in 0..4 {
                            sum[channel] += value[channel];
                        }
                    }
                    let span = (2 * radius + 1) as f32;
                    scratch[start + index * step] = sum.map(|value| value / span);
                }
            }
            std::mem::swap(&mut channels, &mut scratch);
        }
    }
    for (pixel, value) in pixmap.pixels_mut().iter_mut().zip(channels) {
        let [r, g, b, a] = value.map(|value| value.round().clamp(0., 255.) as u8);
        if let Some(color) = resvg::tiny_skia::PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a) {
            *pixel = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_star_stands_up_on_hover_and_lies_down_after() {
        let start = Frame::REST;
        assert_eq!(hover_frame(start, 0.), start);
        let raised = hover_frame(start, 1.);
        assert_eq!(raised.star, Pose::STAR_RAISED);
        assert!((raised.glow - 0.45).abs() < 1e-4);
        assert_eq!(raised.dot, Pose::IDENTITY);
        // Halfway the dot is inside the box.
        assert!(hover_frame(start, 0.4).dot.scale_x < 0.05);
        assert_eq!(leave_frame(raised, 1.), Frame::REST);
    }

    #[test]
    fn the_picture_draws() {
        let white = Rgba { r: 1., g: 1., b: 1., a: 0.6 };
        assert!(draw(hover_frame(Frame::REST, 0.5), white, white, 1., 2.).is_some());
    }
}
