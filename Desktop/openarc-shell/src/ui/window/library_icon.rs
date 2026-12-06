//! The Library's section icons, as the AppKit interface's `BrowserLibrarySectionIcon` draws them: parts on a
//! 128-unit square, outlines in the section's text color over fills that show only while the section is chosen. A
//! section that becomes the shown one plays its icon's motion: each part dips, leaps and settles on its own
//! keyframes, drawn as pictures at 120 a second.
//!
//! The parts are drawn here with tiny-skia, the way Core Graphics draws AppKit's, into images GPUI shows.

use std::{cell::RefCell, collections::HashMap, f32::consts::PI, sync::Arc};

use gpui::{RenderImage, Rgba};
use resvg::tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};

use super::library::LibrarySection;

/// The drawing's square in points, inside a canvas with room for parts that leave it.
const DRAWING_SIZE: f32 = 28.;
pub const CANVAS: f32 = 40.;
/// The motion runs from its first frame to its last at this many frames a second, and is drawn at this many
/// pictures a second.
const FRAMES_PER_SECOND: f32 = 102.;
const PICTURES_PER_SECOND: f32 = 120.;
const UNITS: f32 = 128.;
/// Space a part that stands in front leaves around itself in what it covers.
const GAP: f32 = 6.;
const STROKE: f32 = 7.7;

/// The icon's two colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// Outlines and solid marks.
    pub outline: Rgba,
    /// What fills the outlines while the section is chosen.
    pub fill: Rgba,
}

/// How long a section's motion runs, in seconds.
pub fn duration(section: LibrarySection) -> f32 {
    let icon = icon(section);
    (icon.last_frame - icon.first_frame) / FRAMES_PER_SECOND
}

/// How many pictures the motion has after its first; the last one is the icon at rest.
pub fn picture_count(section: LibrarySection) -> usize {
    ((duration(section) * PICTURES_PER_SECOND).round() as usize).max(1)
}

/// The picture shown `elapsed` seconds into the motion, as a keyframe animation that steps through evenly spaced
/// pictures shows it; `None` once it is over.
pub fn picture_at(section: LibrarySection, elapsed: f32) -> Option<usize> {
    let count = picture_count(section);
    let length = duration(section);
    if elapsed >= length {
        return None;
    }
    Some(((elapsed.max(0.) / length * (count + 1) as f32) as usize).min(count))
}

type Key = (LibrarySection, bool, [u32; 8], u32, Option<usize>);

thread_local! {
    static IMAGES: RefCell<HashMap<Key, Option<Arc<RenderImage>>>> = RefCell::default();
}

/// The icon at rest (`picture` `None`) or one picture of its motion, `CANVAS` points a side at `scale` pixels a
/// point.
pub fn image(
    section: LibrarySection,
    selected: bool,
    colors: Colors,
    scale: f32,
    picture: Option<usize>,
) -> Option<Arc<RenderImage>> {
    let bits = |color: Rgba| [color.r.to_bits(), color.g.to_bits(), color.b.to_bits(), color.a.to_bits()];
    let (outline, fill) = (bits(colors.outline), bits(colors.fill));
    let key: Key = (
        section,
        selected,
        [outline[0], outline[1], outline[2], outline[3], fill[0], fill[1], fill[2], fill[3]],
        scale.to_bits(),
        picture,
    );
    if let Some(known) = IMAGES.with(|images| images.borrow().get(&key).cloned()) {
        return known;
    }
    let icon = icon(section);
    let frame = match picture {
        Some(index) => {
            icon.first_frame + (icon.last_frame - icon.first_frame) * index as f32 / picture_count(section) as f32
        }
        None => icon.last_frame,
    };
    let image = draw(&icon, frame, selected, colors, scale).map(|pixmap| render_image(&pixmap));
    IMAGES.with(|images| images.borrow_mut().insert(key, image.clone()));
    image
}

fn render_image(pixmap: &Pixmap) -> Arc<RenderImage> {
    // GPUI takes BGRA with straight alpha.
    let mut bytes = Vec::with_capacity(pixmap.pixels().len() * 4);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        bytes.extend_from_slice(&[color.blue(), color.green(), color.red(), color.alpha()]);
    }
    let buffer = image::RgbaImage::from_raw(pixmap.width(), pixmap.height(), bytes).expect("a whole picture");
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

fn paint(color: Rgba) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba(color.r, color.g, color.b, color.a).unwrap_or(Color::BLACK));
    paint.anti_alias = true;
    paint
}

fn round_stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

fn draw(icon: &Icon, frame: f32, selected: bool, colors: Colors, scale: f32) -> Option<Pixmap> {
    let side = (CANVAS * scale).round() as u32;
    let mut pixmap = Pixmap::new(side, side)?;
    let mut layer = Pixmap::new(side, side)?;
    let inset = (CANVAS - DRAWING_SIZE) / 2.;
    // Units count from the top left, as the drawing does.
    let base = Transform::from_scale(scale, scale)
        .pre_translate(inset, inset)
        .pre_scale(DRAWING_SIZE / UNITS, DRAWING_SIZE / UNITS);
    let mut transforms: Vec<Transform> = Vec::new();
    for part in &icon.parts {
        let local = part.transform(frame);
        let transform = match part.parent {
            Some(parent) => transforms[parent].pre_concat(local),
            None => local,
        };
        transforms.push(transform);
        let opacity = part.opacity.value(frame);
        if opacity <= 0.001 {
            continue;
        }
        let marks = (part.marks)(frame);
        let transform = base.pre_concat(transform);
        if part.stands_in_front {
            // What lies under the part and a little around it is cleared first.
            let mut clear = paint(Rgba { r: 0., g: 0., b: 0., a: 1. });
            clear.blend_mode = BlendMode::Clear;
            for mark in &marks {
                pixmap.stroke_path(
                    &mark.path,
                    &clear,
                    &round_stroke(mark.width.unwrap_or(0.) + GAP * 2.),
                    transform,
                    None,
                );
                pixmap.fill_path(&mark.path, &clear, FillRule::Winding, transform, None);
            }
        }
        layer.fill(Color::TRANSPARENT);
        if selected {
            for mark in marks.iter().filter(|mark| mark.ink == Ink::Fill) {
                layer.fill_path(&mark.path, &paint(colors.fill), FillRule::Winding, transform, None);
            }
        }
        for mark in marks.iter().filter(|mark| mark.ink == Ink::Outline) {
            match mark.width {
                Some(width) => {
                    layer.stroke_path(&mark.path, &paint(colors.outline), &round_stroke(width), transform, None)
                }
                None => layer.fill_path(
                    &mark.path,
                    &paint(colors.outline),
                    if mark.even_odd { FillRule::EvenOdd } else { FillRule::Winding },
                    transform,
                    None,
                ),
            }
        }
        let layer_paint = PixmapPaint { opacity: opacity.min(1.), ..PixmapPaint::default() };
        pixmap.draw_pixmap(0, 0, layer.as_ref(), &layer_paint, Transform::identity(), None);
    }
    Some(pixmap)
}

// MARK: Drawing parts

struct Icon {
    parts: Vec<Part>,
    first_frame: f32,
    last_frame: f32,
}

impl Icon {
    fn new(parts: Vec<Part>) -> Self {
        Self { parts, first_frame: 1., last_frame: 35. }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ink {
    Outline,
    Fill,
}

struct Mark {
    path: Path,
    ink: Ink,
    /// Stroked this wide; filled when `None`.
    width: Option<f32>,
    even_odd: bool,
}

impl Mark {
    fn filled(path: Path) -> Self {
        Self { path, ink: Ink::Outline, width: None, even_odd: false }
    }

    fn stroked(path: Path, width: f32) -> Self {
        Self { path, ink: Ink::Outline, width: Some(width), even_odd: false }
    }

    fn fill(path: Path) -> Self {
        Self { path, ink: Ink::Fill, width: None, even_odd: false }
    }

    fn even_odd(path: Path) -> Self {
        Self { path, ink: Ink::Outline, width: None, even_odd: true }
    }
}

struct Part {
    /// The part it moves with, earlier in the list.
    parent: Option<usize>,
    anchor: (f32, f32),
    x: Track,
    y: Track,
    rotation: Track,
    scale: Track,
    scale_x: Track,
    opacity: Track,
    /// Clears what it covers, so a part behind it shows only around it.
    stands_in_front: bool,
    marks: Box<dyn Fn(f32) -> Vec<Mark>>,
}

impl Part {
    fn new(anchor: (f32, f32), x: Track, y: Track, marks: impl Fn(f32) -> Vec<Mark> + 'static) -> Self {
        Self {
            parent: None,
            anchor,
            x,
            y,
            rotation: Track::constant(0.),
            scale: Track::constant(1.),
            scale_x: Track::constant(1.),
            opacity: Track::constant(1.),
            stands_in_front: false,
            marks: Box::new(marks),
        }
    }

    fn parent(mut self, parent: usize) -> Self {
        self.parent = Some(parent);
        self
    }

    fn rotation(mut self, rotation: Track) -> Self {
        self.rotation = rotation;
        self
    }

    fn scale(mut self, scale: Track) -> Self {
        self.scale = scale;
        self
    }

    fn scale_x(mut self, scale_x: Track) -> Self {
        self.scale_x = scale_x;
        self
    }

    fn opacity(mut self, opacity: Track) -> Self {
        self.opacity = opacity;
        self
    }

    fn in_front(mut self) -> Self {
        self.stands_in_front = true;
        self
    }

    /// Moves the anchor to the origin, scales, turns, then moves it to (x, y).
    fn transform(&self, frame: f32) -> Transform {
        let scale = self.scale.value(frame);
        Transform::from_translate(self.x.value(frame), self.y.value(frame))
            .pre_rotate(self.rotation.value(frame))
            .pre_scale(scale * self.scale_x.value(frame), scale)
            .pre_translate(-self.anchor.0, -self.anchor.1)
    }
}

/// A value over the motion's frames. Each key eases into the next along a cubic curve through (0, 0), its two
/// handles and (1, 1); before the first key and after the last the value holds.
struct Track {
    keys: Vec<(f32, f32, [f32; 4])>,
}

const EASE: [f32; 4] = [0.33, 0., 0.67, 1.];

fn key(frame: f32, value: f32) -> (f32, f32, [f32; 4]) {
    (frame, value, EASE)
}

fn eased(frame: f32, value: f32, handles: [f32; 4]) -> (f32, f32, [f32; 4]) {
    (frame, value, handles)
}

impl Track {
    fn constant(value: f32) -> Self {
        Self { keys: vec![(0., value, EASE)] }
    }

    fn keys(keys: Vec<(f32, f32, [f32; 4])>) -> Self {
        Self { keys }
    }

    fn ease(x: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
        let bezier = |t: f32, a: f32, b: f32| {
            let u = 1. - t;
            3. * u * u * t * a + 3. * u * t * t * b + t * t * t
        };
        // The curve's time for `x`, by bisection: x grows with t for handles inside 0...1.
        let (mut low, mut high) = (0f32, 1f32);
        for _ in 0..32 {
            let middle = (low + high) / 2.;
            if bezier(middle, x1, x2) < x {
                low = middle;
            } else {
                high = middle;
            }
        }
        bezier((low + high) / 2., y1, y2)
    }

    fn value(&self, frame: f32) -> f32 {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else { return 0. };
        if frame <= first.0 {
            return first.1;
        }
        if frame >= last.0 {
            return last.1;
        }
        let index = self.keys.iter().rposition(|key| key.0 <= frame).unwrap_or(0);
        let (from, to) = (self.keys[index], self.keys[index + 1]);
        let progress = (frame - from.0) / (to.0 - from.0);
        from.1 + (to.1 - from.1) * Self::ease(progress, from.2)
    }
}

// MARK: Paths

/// A rounded rectangle, its radius kept within half its sides, as Core Graphics draws one.
fn rounded_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Path {
    let mut builder = PathBuilder::new();
    push_rounded_rect(&mut builder, x, y, width, height, radius);
    builder.finish().expect("a rectangle")
}

fn push_rounded_rect(builder: &mut PathBuilder, x: f32, y: f32, width: f32, height: f32, radius: f32) {
    let radius = radius.min(width / 2.).min(height / 2.).max(0.);
    let k = radius * 0.552_284_8;
    let (right, bottom) = (x + width, y + height);
    builder.move_to(x + radius, y);
    builder.line_to(right - radius, y);
    builder.cubic_to(right - radius + k, y, right, y + radius - k, right, y + radius);
    builder.line_to(right, bottom - radius);
    builder.cubic_to(right, bottom - radius + k, right - radius + k, bottom, right - radius, bottom);
    builder.line_to(x + radius, bottom);
    builder.cubic_to(x + radius - k, bottom, x, bottom - radius + k, x, bottom - radius);
    builder.line_to(x, y + radius);
    builder.cubic_to(x, y + radius - k, x + radius - k, y, x + radius, y);
    builder.close();
}

fn ellipse(x: f32, y: f32, width: f32, height: f32) -> Path {
    PathBuilder::from_oval(Rect::from_xywh(x, y, width, height).expect("a rectangle")).expect("an oval")
}

/// A rounded rectangle's outline: its stroke runs half a stroke inside the rectangle.
fn frame_mark(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Mark {
    let inset = STROKE / 2.;
    Mark::stroked(rounded_rect(x + inset, y + inset, width - STROKE, height - STROKE, radius - inset), STROKE)
}

fn fill_mark(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Mark {
    Mark::fill(rounded_rect(x, y, width, height, radius))
}

/// An arc around `center` from `start` to `end` radians, the angle growing, added as cubic pieces of at most a
/// quarter turn.
fn push_arc(builder: &mut PathBuilder, center: (f32, f32), radius: f32, start: f32, end: f32) {
    let pieces = ((end - start).abs() / (PI / 2.)).ceil().max(1.) as usize;
    let step = (end - start) / pieces as f32;
    let k = 4. / 3. * (step / 4.).tan();
    for piece in 0..pieces {
        let (a, b) = (start + step * piece as f32, start + step * (piece + 1) as f32);
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        builder.cubic_to(
            center.0 + radius * (ca - k * sa),
            center.1 + radius * (sa + k * ca),
            center.0 + radius * (cb + k * sb),
            center.1 + radius * (sb - k * cb),
            center.0 + radius * cb,
            center.1 + radius * sb,
        );
    }
}

/// A four-pointed star with curved sides.
fn sparkle(size: f32) -> Path {
    let center = size / 2.;
    let radius = size / 2.;
    let pinch = radius * 0.22;
    let mut builder = PathBuilder::new();
    builder.move_to(center, center - radius);
    for index in 1..=4 {
        let angle = index as f32 * PI / 2. - PI / 2.;
        let middle = angle - PI / 4.;
        builder.quad_to(
            center + middle.cos() * pinch,
            center + middle.sin() * pinch,
            center + angle.cos() * radius,
            center + angle.sin() * radius,
        );
    }
    builder.close();
    builder.finish().expect("a star")
}

// MARK: Icons

fn icon(section: LibrarySection) -> Icon {
    match section {
        LibrarySection::Media => media(),
        LibrarySection::Downloads => downloads(),
        LibrarySection::Easels => easels(),
        LibrarySection::Spaces => spaces(),
        LibrarySection::Boosts => boosts(),
        LibrarySection::Archive => archive(),
        LibrarySection::Mobile => mobile(),
    }
}

/// A ring that dips and leaps, with an arrow that is pressed short and springs back.
fn downloads() -> Icon {
    Icon::new(vec![
        Part::new(
            (47.8, 47.8),
            Track::constant(63.8),
            Track::keys(vec![
                eased(1., 63.81, [0.333, 0., 0.713, 2.314]),
                eased(11., 66.31, [0.227, 0.149, 0.359, 0.965]),
                eased(19., 52.35, [0.481, -0.04, 0.833, 0.893]),
                eased(30., 64.66, [0.167, -0.703, 0.833, 0.833]),
                key(35., 63.81),
            ]),
            |_| {
                vec![
                    Mark::fill(ellipse(6., 6., 95.6 - 12., 95.6 - 12.)),
                    Mark::stroked(ellipse(4., 4., 95.6 - 8., 95.6 - 8.), 8.),
                ]
            },
        ),
        Part::new(
            (19.3, 23.65),
            Track::constant(63.86),
            Track::keys(vec![
                eased(1., 63.6, [0.333, 0., 0.7, 1.28]),
                eased(11., 73.6, [0.44, 0.2, 0.44, 0.97]),
                eased(21., 52.77, [0.45, -0.03, 0.83, 0.9]),
                eased(30., 64.26, [0.17, -0.98, 0.83, 0.83]),
                key(35., 63.6),
            ]),
            |frame| {
                let linear = [0.17, 0.17, 0.83, 0.83];
                let top = Track::keys(vec![
                    eased(1., 4., linear),
                    eased(11., 16., linear),
                    eased(21., 5.9, linear),
                    key(35., 4.),
                ])
                .value(frame);
                let reach =
                    Track::keys(vec![eased(1., 15.3, linear), eased(11., 14.1, linear), key(21., 15.3)]).value(frame);
                let tip = (19.3, 43.3);
                let mut builder = PathBuilder::new();
                builder.move_to(tip.0, top);
                builder.line_to(tip.0, tip.1);
                builder.move_to(tip.0 - reach, tip.1 - reach);
                builder.line_to(tip.0, tip.1);
                builder.line_to(tip.0 + reach, tip.1 - reach);
                vec![Mark::stroked(builder.finish().expect("an arrow"), 8.)]
            },
        ),
    ])
}

/// A picture in front of another: the back one tips and swings, the front one rocks, and the sun rises out of the
/// front one.
fn media() -> Icon {
    let photo = (0., 0., 92.5, 72.9);
    let fill = (7.7, 7.6, 77.2, 57.6);
    Icon::new(vec![
        Part::new(
            (46.27, 36.45),
            Track::keys(vec![
                eased(1., 54.8, [0.2, 0., 0.83, 1.]),
                eased(11., 57.3, [0.3, 0., 0.7, 1.]),
                eased(13., 57.3, [0.32, 0., 0.83, 1.]),
                key(35., 54.8),
            ]),
            Track::keys(vec![
                eased(1., 57.74, [0.21, 0., 0.83, 1.]),
                eased(11., 65.24, [0.3, 0., 0.7, 1.]),
                eased(13., 65.24, [0.34, 0., 0.79, 0.8]),
                eased(22., 47.8, [0.3, -0.73, 0.7, 1.4]),
                key(35., 57.74),
            ]),
            move |_| {
                vec![fill_mark(fill.0, fill.1, fill.2, fill.3, 8.), frame_mark(photo.0, photo.1, photo.2, photo.3, 16.)]
            },
        )
        .rotation(Track::keys(vec![
            key(1., -7.),
            key(11., 3.),
            eased(22., -18.58, [0.3, 0., 0.81, 1.]),
            eased(28., -3.21, [0.16, 0., 0.79, 1.]),
            key(35., -7.),
        ])),
        Part::new(
            (46.27, 36.45),
            Track::keys(vec![
                eased(11., 78.83, [0.2, 0.96, 0.66, 1.]),
                eased(20., 75.83, [0.43, 0., 0.64, 1.]),
                key(31., 78.83),
            ]),
            Track::keys(vec![
                eased(1., 77.74, [0.23, 0., 0.7, 1.]),
                eased(11., 80.74, [0.25, 0., 0.67, 1.]),
                eased(20., 62.61, [0.4, 0., 0.66, 1.]),
                eased(22., 62.61, [0.28, 0., 0.72, 1.]),
                key(31., 77.74),
            ]),
            move |_| {
                // Hills along the picture's bottom edge.
                let mut hills = PathBuilder::new();
                hills.move_to(4., 69.);
                hills.line_to(4., 60.);
                hills.quad_to(27., 42., 31., 44.);
                hills.line_to(44., 55.);
                hills.quad_to(63., 39., 67., 42.);
                hills.line_to(88.5, 60.);
                hills.line_to(88.5, 69.);
                hills.close();
                vec![
                    fill_mark(fill.0, fill.1, fill.2, fill.3, 8.),
                    frame_mark(photo.0, photo.1, photo.2, photo.3, 16.),
                    Mark::filled(hills.finish().expect("hills")),
                ]
            },
        )
        .rotation(Track::keys(vec![
            key(1., 0.),
            eased(11., 0., [0.26, 0., 0.76, 1.43]),
            eased(20., 9.32, [0.29, 0.63, 0.38, 1.]),
            key(31., 0.),
        ]))
        .in_front(),
        Part::new(
            (9.9, 10.),
            Track::keys(vec![
                eased(13., 64.76, [0.14, 0.36, 0.61, 0.92]),
                eased(20., 61.74, [0.14, -0.06, 0.35, 1.]),
                key(35., 64.76),
            ]),
            Track::keys(vec![
                eased(1., 67.89, [0.32, 0., 0.67, 1.]),
                eased(11., 73.61, [0.32, 0., 0.66, 1.]),
                eased(13., 73.61, [0.09, 0.35, 0.76, 0.72]),
                eased(20., 51.97, [0.21, -0.71, 0.45, 1.]),
                key(35., 67.89),
            ]),
            |_| vec![Mark::filled(ellipse(0., 0., 19.8, 20.))],
        ),
    ])
}

/// A board that sinks and tips, with its stroke drawn tight and let go.
fn easels() -> Icon {
    Icon::new(vec![
        Part::new(
            (46.71, 43.15),
            Track::constant(63.98),
            Track::keys(vec![key(1., 66.23), key(11., 71.23), key(18., 60.27), key(35., 66.23)]),
            |_| {
                let mut outline = PathBuilder::new();
                push_rounded_rect(&mut outline, 0., 0., 93.4, 86.3, 16.);
                push_rounded_rect(&mut outline, 7.5, 21.4, 78.4, 57.4, 9.);
                vec![fill_mark(7.5, 21.4, 78.4, 57.4, 9.), Mark::even_odd(outline.finish().expect("a board"))]
            },
        )
        .rotation(Track::keys(vec![key(1., 0.), key(11., 6.07), key(18., -3.46), key(35., 0.)])),
        Part::new((22., 22.), Track::constant(44.73), Track::constant(50.92), |_| {
            // A scribble that doubles back on itself twice, rising to the right.
            let mut path = PathBuilder::new();
            path.move_to(26.5, 36.5);
            for (x, y) in [(8.5, 14.), (33.5, 27.), (26., 7.), (34., 11.), (37.5, 6.)] {
                path.line_to(x, y);
            }
            vec![Mark::stroked(path.finish().expect("a scribble"), 7.5)]
        })
        .parent(0)
        .scale(Track::keys(vec![
            eased(1., 0.9, [0.37, 1.25, 0.67, 1.]),
            eased(11., 0.7, [0.28, 0.27, 0.67, 1.]),
            key(18., 0.9),
        ])),
    ])
}

/// Two cards: the front one tips back and over, the one behind swings the other way.
fn spaces() -> Icon {
    let card = (73.3, 93.5);
    // The card behind is a little larger.
    let back = (78., 98.);
    Icon::new(vec![
        Part::new(
            (41.76, 50.08),
            Track::keys(vec![key(1., 51.59), key(13., 56.59), key(23., 51.59), key(35., 51.59)]),
            Track::keys(vec![key(1., 61.39), key(13., 71.89), key(23., 55.22), key(35., 61.39)]),
            move |_| {
                // Drawn tipped a little more than the part turns.
                let tilt =
                    Transform::from_translate(40.4, 48.8).pre_rotate(-8.).pre_translate(-back.0 / 2., -back.1 / 2.);
                let inset = STROKE / 2.;
                vec![
                    Mark::fill(rounded_rect(3.5, 3.5, back.0 - 7., back.1 - 7., 11.).transform(tilt).expect("a card")),
                    Mark::stroked(
                        rounded_rect(inset, inset, back.0 - STROKE, back.1 - STROKE, 11.)
                            .transform(tilt)
                            .expect("a card"),
                        STROKE,
                    ),
                ]
            },
        )
        .rotation(Track::keys(vec![key(1., -9.5), key(13., 14.), key(23., -19.83), key(35., -9.5)])),
        Part::new(
            (36.63, 46.73),
            Track::constant(76.91),
            Track::keys(vec![key(1., 75.98), key(11., 78.23), key(19., 55.76), key(35., 75.98)]),
            move |_| vec![fill_mark(3.5, 3.5, card.0 - 7., card.1 - 7., 11.), frame_mark(0., 0., card.0, card.1, 15.)],
        )
        .rotation(Track::keys(vec![key(1., 0.), key(11., -5.), key(19., 28.96), key(35., 0.)]))
        .in_front(),
    ])
}

/// A lid pressed onto its box that flies up and drops back, the box hopping after it.
fn archive() -> Icon {
    let (box_width, box_height) = (79.7, 60.7);
    // The box's sides and bottom, open at the top.
    let body = move || {
        let inset = STROKE / 2.;
        let radius = 12.;
        let (right, bottom) = (box_width - inset, box_height - inset);
        let mut path = PathBuilder::new();
        path.move_to(inset, 0.);
        path.line_to(inset, bottom - radius);
        push_arc(&mut path, (inset + radius, bottom - radius), radius, PI, PI / 2.);
        path.line_to(right - radius, bottom);
        push_arc(&mut path, (right - radius, bottom - radius), radius, PI / 2., 0.);
        path.line_to(right, 0.);
        path.finish().expect("a box")
    };
    let lid = (93.7, 25.6);
    Icon::new(vec![
        Part::new(
            (46.85, 12.82),
            Track::constant(63.98),
            Track::keys(vec![
                eased(1., 37.15, [0.21, 0., 0.56, 1.]),
                eased(11., 45.44, [0.38, 0., 0.55, 1.]),
                eased(22., 17.08, [0.73, 0., 0.63, 1.]),
                key(35., 37.15),
            ]),
            move |_| vec![fill_mark(7.55, 5.83, 78.6, 11.6, 4.), frame_mark(0., 0., lid.0, lid.1, 8.)],
        )
        .rotation(Track::keys(vec![
            eased(11., 0., [0.6, 0., 0.65, 1.27]),
            eased(22., -5.57, [0.43, 0.14, 0.38, 1.]),
            eased(29., 3., [0.41, 0., 0.49, 1.]),
            key(35., 0.),
        ])),
        Part::new(
            (39.87, 30.33),
            Track::constant(63.98),
            Track::keys(vec![
                eased(11., 79.05, [0.15, 0.41, 0.34, 1.]),
                eased(21., 63.25, [0.33, 0., 0.62, 0.55]),
                key(27., 79.05),
            ]),
            move |_| vec![fill_mark(7.55, 0., 64.6, 54.3, 6.), Mark::stroked(body(), STROKE)],
        ),
        // The box's back rim, seen while the lid is up.
        Part::new((39.87, 30.33), Track::constant(39.87), Track::constant(24.7), move |_| {
            vec![Mark::stroked(body(), STROKE)]
        })
        .parent(1)
        .rotation(Track::constant(180.))
        .opacity(Track::keys(vec![
            eased(14., 0.07, [0.17, 0.17, 0.83, 0.83]),
            eased(17., 1., [0.17, 0.17, 0.83, 0.83]),
            eased(33., 1., [0.17, 0.17, 0.83, 0.83]),
            key(35., 0.),
        ])),
        Part::new(
            (0., 0.),
            Track::constant(64.),
            Track::keys(vec![
                eased(1., 65., [0.38, 0., 0.44, 1.]),
                eased(11., 74.04, [0.43, 0., 0.73, -0.57]),
                eased(16., 72.42, [0.34, 0.28, 0.7, 0.79]),
                eased(21., 61.03, [0.22, -1.27, 0.34, 1.22]),
                key(35., 65.),
            ]),
            |frame| {
                // The handle bends into a smile while the lid presses down.
                let bend = Track::keys(vec![key(1., 0.), key(11., 2.5), key(21., 0.)]).value(frame);
                let mut path = PathBuilder::new();
                path.move_to(-16.4, -0.2);
                path.quad_to(-0.25, -0.2 + bend * 2., 15.9, -0.2);
                vec![Mark::stroked(path.finish().expect("a handle"), 8.)]
            },
        )
        .scale_x(Track::constant(0.9)),
    ])
}

/// A phone that buzzes: it shakes side to side between two pairs of ripples.
fn mobile() -> Icon {
    let ripple = |side: f32| {
        Part::new(
            (0., 0.),
            Track::constant(64. + side * 42.),
            Track::keys(vec![key(1., 66.), key(8., 69.), key(14., 60.), key(26., 62.), key(35., 64.)]),
            move |_| {
                let mut path = PathBuilder::new();
                for radius in [9f32, 17.] {
                    let start = if side > 0. { -0.75 } else { PI - 0.75 };
                    let center = (-side * 14., 0.);
                    path.move_to(center.0 + start.cos() * radius, center.1 + start.sin() * radius);
                    push_arc(&mut path, center, radius, start, start + 1.5);
                }
                vec![Mark::stroked(path.finish().expect("ripples"), 6.5)]
            },
        )
        .scale(Track::keys(vec![key(8., 0.6), key(14., 1.1), key(28., 1.)]))
        .opacity(Track::keys(vec![key(8., 0.), key(11., 1.), key(25., 1.), key(32., 0.)]))
    };
    Icon::new(vec![
        Part::new(
            (28., 46.),
            Track::constant(64.),
            Track::keys(vec![key(1., 64.), key(8., 69.), key(14., 58.), key(24., 62.), key(35., 64.)]),
            |_| {
                vec![
                    fill_mark(3.5, 3.5, 49., 85., 12.),
                    frame_mark(0., 0., 56., 92., 15.),
                    // The island at the top of the screen.
                    Mark::filled(rounded_rect(20., 10.4, 16., 5.2, 2.6)),
                ]
            },
        )
        .rotation(Track::keys(vec![
            key(1., 0.),
            eased(8., 0., [0.3, 0., 0.7, 1.]),
            key(11., -12.),
            key(14., 11.),
            key(17., -9.),
            key(20., 7.),
            key(23., -4.),
            key(26., 2.),
            key(30., 0.),
        ])),
        ripple(1.),
        ripple(-1.),
    ])
}

/// A brush over a tilted card: the card sways, the brush swings a stroke, and the two sparkles blink out and back
/// one after the other.
fn boosts() -> Icon {
    // The brush along its own axis, handle end at the anchor, bristles toward +x.
    let axis = Transform::from_translate(15., 70.).pre_rotate(-50.);
    let star_ease = [0.29, 0., 0.83, 1.11];
    let blink = [0.17, 0.17, 0.83, 0.83];
    let mut icon = Icon::new(vec![
        Part::new(
            (44., 44.),
            Track::constant(61.89),
            Track::keys(vec![
                eased(6., 63.14, [0.35, 0., 0.69, 1.]),
                eased(17., 68.14, [0.32, 0., 0.59, 1.]),
                eased(29.37, 55.14, [0.4, 0., 0.54, 1.]),
                key(39.37, 63.14),
            ]),
            |_| vec![fill_mark(0., 0., 88., 88., 22.), frame_mark(0., 0., 88., 88., 22.)],
        )
        .rotation(Track::keys(vec![
            eased(6., -15., [0.46, 0., 0.74, 1.]),
            eased(17., -23., [0.23, 0., 0.83, 0.96]),
            eased(29., -5.4, [0.17, -0.06, 0.83, 0.83]),
            key(39., -15.),
        ]))
        .scale(Track::constant(1.1)),
        Part::new(
            (15., 70.),
            Track::constant(18.25),
            Track::keys(vec![
                eased(1., 109.5, [0.6, 0.94, 0.83, 1.29]),
                eased(15., 112., [0.33, 0.05, 0.67, 1.]),
                eased(22., 97.96, [0.33, 0., 0.48, 1.]),
                key(34., 109.5),
            ]),
            move |_| {
                // A handle with a hole near its end and a band where the bristles start.
                let mut solid = PathBuilder::new();
                push_rounded_rect(&mut solid, -13., -10.5, 39., 21., 10.5);
                solid.push_oval(Rect::from_xywh(-7.5, -4., 8., 8.).expect("a hole"));
                push_rounded_rect(&mut solid, 23., -16., 9., 32., 3.);
                let solid = solid.finish().and_then(|path| path.transform(axis)).expect("a handle");
                // The bristles fan out to a flat end.
                let mut head = PathBuilder::new();
                head.move_to(32., -14.);
                head.line_to(58., -20.);
                head.quad_to(64., -21., 64., -14.);
                head.line_to(64., 14.);
                head.quad_to(64., 21., 58., 20.);
                head.line_to(32., 14.);
                head.close();
                let head = head.finish().and_then(|path| path.transform(axis)).expect("bristles");
                let mut paint = PathBuilder::new();
                paint.move_to(43., -7.);
                paint.quad_to(51., -4., 52., 7.);
                let paint = paint.finish().and_then(|path| path.transform(axis)).expect("paint");
                vec![
                    Mark::fill(head.clone()),
                    Mark::stroked(head, 6.5),
                    Mark::stroked(paint, 6.),
                    Mark::even_odd(solid),
                ]
            },
        )
        .rotation(Track::keys(vec![
            eased(1., 0., [0.66, 0., 0.73, 1.17]),
            eased(14., 11.95, [0.29, 0.06, 0.69, 0.91]),
            eased(25., -16.56, [0.44, -0.27, 0.53, 1.]),
            key(39., 0.),
        ]))
        .scale(Track::constant(1.1))
        .in_front(),
        Part::new(
            (12., 12.),
            Track::constant(85.),
            Track::keys(vec![
                eased(9., 50.17, star_ease),
                eased(17.19, 61.23, [0.17, 0.06, 0.64, 1.]),
                eased(28., 33.34, [0.45, 0., 0.63, 1.]),
                key(40., 50.17),
            ]),
            |_| vec![Mark::filled(sparkle(24.))],
        )
        .scale(Track::keys(vec![
            eased(15., 0.943, blink),
            eased(19., 0., blink),
            eased(24., 0., blink),
            key(28., 0.943),
        ])),
        Part::new(
            (8., 8.),
            Track::constant(68.),
            Track::keys(vec![
                eased(12., 37.08, [0.29, 0., 0.83, 1.16]),
                eased(20.19, 44.63, [0.17, 0.07, 0.64, 1.]),
                eased(31., 20.25, [0.45, 0., 0.63, 1.]),
                key(42., 37.08),
            ]),
            |_| vec![Mark::filled(sparkle(16.))],
        )
        .scale(Track::keys(vec![
            eased(25., 0.943, blink),
            eased(29., 0., blink),
            eased(34., 0., blink),
            key(38., 0.943),
        ])),
    ]);
    icon.last_frame = 45.;
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_at_rest_and_in_motion() {
        let colors =
            Colors { outline: Rgba { r: 1., g: 1., b: 1., a: 0.62 }, fill: Rgba { r: 0., g: 0., b: 0., a: 1. } };
        for section in LibrarySection::ALL {
            for selected in [false, true] {
                assert!(image(section, selected, colors, 2., None).is_some());
            }
            let count = picture_count(section);
            assert!(count > 30, "{section:?} has {count} pictures");
            assert!(image(section, true, colors, 2., Some(count / 2)).is_some());
        }
        // Boosts run longer: 44 frames at 102 a second.
        assert!((duration(LibrarySection::Boosts) - 44. / 102.).abs() < 1e-4);
        assert_eq!(picture_at(LibrarySection::Media, 0.), Some(0));
        assert_eq!(picture_at(LibrarySection::Media, 1.), None);
    }

    #[test]
    fn tracks_hold_before_their_first_key_and_after_their_last() {
        let track = Track::keys(vec![key(1., 0.), key(11., 10.)]);
        assert_eq!(track.value(0.), 0.);
        assert_eq!(track.value(20.), 10.);
        assert!((track.value(6.) - 5.).abs() < 0.5);
    }
}
