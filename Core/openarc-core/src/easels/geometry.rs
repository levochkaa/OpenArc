//! The editor's geometry, the same on every platform: the palette's colors, the type's sizes, frames a corner or an
//! arrow's end drags to, alignment guides, what a point hits, and the frames of new shapes and drawings. All in
//! Easel points, the document 1000 wide with y down.

use super::{
    CoreEaselColor, CoreEaselContent, CoreEaselFont, CoreEaselObject, CoreEaselPalette, CoreEaselPoint, CoreEaselRect,
    CoreEaselShape, CoreEaselShapeKind, CoreEaselTextStyle, WIDTH,
};

/// A drag shorter than this either way makes a shape of the default size.
const CLICK: f64 = 4.0;
/// The side of a shape made by a click, and an arrow's length.
pub const DEFAULT_SHAPE_SIZE: f64 = 150.0;
/// The least side a corner drag leaves.
pub const MINIMUM_SIZE: f64 = 8.0;
/// How near an edge or a center snaps to another, by default.
pub const SNAP_DISTANCE: f64 = 5.0;

/// A selected object's corner, or an arrow's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    ArrowStart,
    ArrowEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselFontWeight {
    Regular,
    Bold,
    Heavy,
    Black,
}

/// A paragraph style's type: its size in Easel points, its weight, and the line's height as a multiple of the size.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselFontMetrics {
    pub size: f64,
    pub weight: CoreEaselFontWeight,
    pub line_height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselSize {
    pub width: f64,
    pub height: f64,
}

/// An arrow after one of its ends moved: its new frame and both ends within it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselFramedShape {
    pub frame: CoreEaselRect,
    pub shape: CoreEaselShape,
}

/// How far a moving frame snaps, and the guides it snapped to: vertical lines at x, horizontal ones at y.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselSnap {
    pub offset: CoreEaselPoint,
    pub verticals: Vec<f64>,
    pub horizontals: Vec<f64>,
}

/// A pen stroke's frame and its points, each from 0 to 1 within the frame.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselDrawing {
    pub frame: CoreEaselRect,
    pub points: Vec<CoreEaselPoint>,
}

impl CoreEaselRect {
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.
    }

    pub fn mid_y(&self) -> f64 {
        self.y + self.height / 2.
    }

    /// `CGRect.insetBy`: a negative inset grows the rectangle.
    pub fn inset(&self, dx: f64, dy: f64) -> Self {
        Self { x: self.x + dx, y: self.y + dy, width: self.width - 2. * dx, height: self.height - 2. * dy }
    }

    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..*self }
    }

    /// `CGRect.contains`: the left and top edges in, the right and bottom ones out.
    pub fn contains(&self, point: CoreEaselPoint) -> bool {
        point.x >= self.x && point.x < self.max_x() && point.y >= self.y && point.y < self.max_y()
    }

    /// A point from 0 to 1 within the rectangle, in Easel points.
    pub fn point(&self, unit: CoreEaselPoint) -> CoreEaselPoint {
        CoreEaselPoint { x: self.x + unit.x * self.width, y: self.y + unit.y * self.height }
    }
}

/// The color as 0xRRGGBB. Black and white trade places in dark mode.
#[uniffi::export(name = "core_easel_color_rgb")]
pub fn color_rgb(color: CoreEaselColor, palette: CoreEaselPalette, is_dark: bool) -> u32 {
    use CoreEaselColor::*;
    match color {
        Black => return if is_dark { 0xFFFFFF } else { 0x000000 },
        White => return if is_dark { 0x000000 } else { 0xFFFFFF },
        Gray => return 0xBBBBBB,
        _ => {}
    }
    match (palette, color) {
        (CoreEaselPalette::Chill, Pink) => 0xF2C2AC,
        (CoreEaselPalette::Chill, Red) => 0xD74807,
        (CoreEaselPalette::Chill, Yellow) => 0xC2A12A,
        (CoreEaselPalette::Chill, LightGreen) => 0xD0D87F,
        (CoreEaselPalette::Chill, DarkGreen) => 0x1D5914,
        (CoreEaselPalette::Chill, LightBlue) => 0x55A2BD,
        (CoreEaselPalette::Chill, DarkBlue) => 0x3139FB,
        (CoreEaselPalette::Chill, _) => 0xA6729D,
        (CoreEaselPalette::Vibrant, Pink) => 0xFF994E,
        (CoreEaselPalette::Vibrant, Red) => 0xF53714,
        (CoreEaselPalette::Vibrant, Yellow) => 0xFFD335,
        (CoreEaselPalette::Vibrant, LightGreen) => 0x34E895,
        (CoreEaselPalette::Vibrant, DarkGreen) => 0x107A00,
        (CoreEaselPalette::Vibrant, LightBlue) => 0x00C7F3,
        (CoreEaselPalette::Vibrant, DarkBlue) => 0x3139FB,
        (CoreEaselPalette::Vibrant, _) => 0xC0009F,
    }
}

/// The color picker's two rows.
pub const PICKER_ROWS: [&[CoreEaselColor]; 2] = [
    &[
        CoreEaselColor::Black,
        CoreEaselColor::Yellow,
        CoreEaselColor::Pink,
        CoreEaselColor::Red,
        CoreEaselColor::LightGreen,
        CoreEaselColor::DarkGreen,
    ],
    &[
        CoreEaselColor::White,
        CoreEaselColor::Gray,
        CoreEaselColor::Purple,
        CoreEaselColor::LightBlue,
        CoreEaselColor::DarkBlue,
    ],
];

/// The color a new shape of this kind takes.
#[uniffi::export(name = "core_easel_default_color")]
pub fn default_color(kind: CoreEaselShapeKind) -> CoreEaselColor {
    match kind {
        CoreEaselShapeKind::Rectangle => CoreEaselColor::LightGreen,
        CoreEaselShapeKind::Circle => CoreEaselColor::Red,
        CoreEaselShapeKind::Arrow => CoreEaselColor::LightBlue,
        CoreEaselShapeKind::Freehand => CoreEaselColor::Black,
    }
}

/// The type of a paragraph style in a font.
#[uniffi::export(name = "core_easel_font_metrics")]
pub fn font_metrics(font: CoreEaselFont, style: CoreEaselTextStyle) -> CoreEaselFontMetrics {
    use CoreEaselFont::*;
    use CoreEaselFontWeight::*;
    use CoreEaselTextStyle::*;
    let (size, weight) = match (font, style) {
        (Mono, Ultra) => (80., Bold),
        (Mono, H0) => (60., Bold),
        (Mono, H1) => (44., Bold),
        (Mono, H2) => (24., Bold),
        (Mono, Body) => (15., Regular),
        (Fancy, Ultra) => (80., Regular),
        (Fancy, H0) => (60., Regular),
        (Fancy, H1) => (48., Regular),
        (Fancy, H2) => (28., Regular),
        (Fancy, Body) => (16., Regular),
        (Hip, Ultra) => (80., Black),
        (Hip, H0) => (60., Black),
        (Hip, H1) => (44., Black),
        (Hip, H2) => (21., Bold),
        (Hip, Body) => (18., Regular),
        (Clean, Ultra) => (80., Heavy),
        (Clean, H0) => (60., Heavy),
        (Clean, H1) => (44., Heavy),
        (Clean, H2) => (24., Bold),
        (Clean, Body) => (15., Regular),
    };
    let line_height = match font {
        Clean => 1.2,
        Hip => 1.28,
        Fancy => 1.32,
        Mono => 1.48,
    };
    CoreEaselFontMetrics { size, weight, line_height }
}

const STYLES: [CoreEaselTextStyle; 5] = [
    CoreEaselTextStyle::Ultra,
    CoreEaselTextStyle::H0,
    CoreEaselTextStyle::H1,
    CoreEaselTextStyle::H2,
    CoreEaselTextStyle::Body,
];

/// The next larger or smaller paragraph style; `None` past the end.
pub fn step_style(style: CoreEaselTextStyle, larger: bool) -> Option<CoreEaselTextStyle> {
    let index = STYLES.iter().position(|candidate| *candidate == style)?;
    if larger { index.checked_sub(1).map(|index| STYLES[index]) } else { STYLES.get(index + 1).copied() }
}

/// The font after this one, round to the first.
pub fn next_font(font: CoreEaselFont) -> CoreEaselFont {
    match font {
        CoreEaselFont::Clean => CoreEaselFont::Hip,
        CoreEaselFont::Hip => CoreEaselFont::Fancy,
        CoreEaselFont::Fancy => CoreEaselFont::Mono,
        CoreEaselFont::Mono => CoreEaselFont::Clean,
    }
}

/// The frame after dragging `handle` to `point`, with the opposite corner held; `keeps_aspect` keeps its shape.
#[uniffi::export(name = "core_easel_resized_frame")]
pub fn resized_frame(
    frame: CoreEaselRect,
    handle: CoreEaselHandle,
    point: CoreEaselPoint,
    keeps_aspect: bool,
) -> CoreEaselRect {
    let anchor = match handle {
        CoreEaselHandle::TopLeft => CoreEaselPoint { x: frame.max_x(), y: frame.max_y() },
        CoreEaselHandle::TopRight => CoreEaselPoint { x: frame.x, y: frame.max_y() },
        CoreEaselHandle::BottomLeft => CoreEaselPoint { x: frame.max_x(), y: frame.y },
        CoreEaselHandle::ArrowEnd | CoreEaselHandle::ArrowStart | CoreEaselHandle::BottomRight => {
            CoreEaselPoint { x: frame.x, y: frame.y }
        }
    };
    let mut width = (point.x - anchor.x).abs().max(MINIMUM_SIZE);
    let mut height = (point.y - anchor.y).abs().max(MINIMUM_SIZE);
    if keeps_aspect && frame.width > 0. && frame.height > 0. {
        let ratio = frame.width / frame.height;
        if width / height > ratio {
            height = width / ratio;
        } else {
            width = height * ratio;
        }
    }
    let x = if point.x < anchor.x { anchor.x - width } else { anchor.x };
    let y = if point.y < anchor.y { anchor.y - height } else { anchor.y };
    CoreEaselRect { x, y, width, height }
}

/// An arrow with one end moved to `point`: its new frame and both ends within it.
#[uniffi::export(name = "core_easel_moved_arrow")]
pub fn moved_arrow(
    frame: CoreEaselRect,
    shape: CoreEaselShape,
    handle: CoreEaselHandle,
    point: CoreEaselPoint,
) -> CoreEaselFramedShape {
    let mut start = frame.point(shape.arrow_start);
    let mut end = frame.point(shape.arrow_end);
    if handle == CoreEaselHandle::ArrowStart {
        start = point;
    } else {
        end = point;
    }
    let mut bounds = CoreEaselRect {
        x: start.x.min(end.x),
        y: start.y.min(end.y),
        width: (end.x - start.x).abs(),
        height: (end.y - start.y).abs(),
    };
    if bounds.width < 1. {
        bounds = bounds.inset(-0.5, 0.);
    }
    if bounds.height < 1. {
        bounds = bounds.inset(0., -0.5);
    }
    let unit = |point: CoreEaselPoint| CoreEaselPoint {
        x: (point.x - bounds.x) / bounds.width,
        y: (point.y - bounds.y) / bounds.height,
    };
    let mut moved = shape;
    moved.arrow_start = unit(start);
    moved.arrow_end = unit(end);
    CoreEaselFramedShape { frame: bounds, shape: moved }
}

/// Snaps a moving frame's edges and center to the page's center and to the other frames' edges and centers, within
/// `distance`: the nearest wins, the first of equals.
#[uniffi::export(name = "core_easel_snap_offset")]
pub fn snap_offset(frame: CoreEaselRect, others: Vec<CoreEaselRect>, distance: f64) -> CoreEaselSnap {
    let xs = [frame.x, frame.mid_x(), frame.max_x()];
    let ys = [frame.y, frame.mid_y(), frame.max_y()];
    let mut target_xs = vec![WIDTH / 2.];
    let mut target_ys = Vec::new();
    for other in &others {
        target_xs.extend([other.x, other.mid_x(), other.max_x()]);
        target_ys.extend([other.y, other.mid_y(), other.max_y()]);
    }
    let best = |values: &[f64], targets: &[f64]| {
        let mut result: Option<(f64, f64)> = None;
        for value in values {
            for target in targets.iter().filter(|target| (*target - value).abs() <= distance) {
                if result.is_none_or(|(offset, _)| (target - value).abs() < offset.abs()) {
                    result = Some((target - value, *target));
                }
            }
        }
        result
    };
    let x = best(&xs, &target_xs);
    let y = best(&ys, &target_ys);
    CoreEaselSnap {
        offset: CoreEaselPoint { x: x.map_or(0., |x| x.0), y: y.map_or(0., |y| y.0) },
        verticals: x.map(|x| vec![x.1]).unwrap_or_default(),
        horizontals: y.map(|y| vec![y.1]).unwrap_or_default(),
    }
}

/// How far a point lies from a line through `points`.
#[uniffi::export(name = "core_easel_polyline_distance")]
pub fn polyline_distance(point: CoreEaselPoint, points: Vec<CoreEaselPoint>) -> f64 {
    let Some(first) = points.first() else { return f64::INFINITY };
    if points.len() < 2 {
        return (point.x - first.x).hypot(point.y - first.y);
    }
    let mut best = f64::INFINITY;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let length = dx * dx + dy * dy;
        let t = if length == 0. { 0. } else { (((point.x - a.x) * dx + (point.y - a.y) * dy) / length).clamp(0., 1.) };
        best = best.min((point.x - (a.x + t * dx)).hypot(point.y - (a.y + t * dy)));
    }
    best
}

/// The topmost object under `point`, back to front as listed; lines and drawings count within `tolerance` of their
/// stroke, the rest within half of it around their frame.
#[uniffi::export(name = "core_easel_hit_object")]
pub fn hit_object(point: CoreEaselPoint, objects: Vec<CoreEaselObject>, tolerance: f64) -> Option<String> {
    hit(point, &objects, tolerance).map(str::to_owned)
}

/// [`hit_object`] over borrowed objects.
pub fn hit(point: CoreEaselPoint, objects: &[CoreEaselObject], tolerance: f64) -> Option<&str> {
    objects.iter().rev().find_map(|object| {
        let frame = object.frame;
        let hits = match &object.content {
            CoreEaselContent::Shape { shape }
                if matches!(shape.kind, CoreEaselShapeKind::Arrow | CoreEaselShapeKind::Freehand) =>
            {
                let points = if shape.kind == CoreEaselShapeKind::Arrow {
                    vec![shape.arrow_start, shape.arrow_end]
                } else {
                    shape.points.clone()
                };
                polyline_distance(point, points.into_iter().map(|unit| frame.point(unit)).collect()) <= tolerance
            }
            _ => frame.inset(-tolerance / 2., -tolerance / 2.).contains(point),
        };
        hits.then_some(object.id.as_str())
    })
}

/// A size fitted to `max_width`, its shape kept; a size without area gets a card of `max_width` by 0.6 of it.
#[uniffi::export(name = "core_easel_fitted")]
pub fn fitted(size: CoreEaselSize, max_width: f64) -> CoreEaselSize {
    if size.width <= 0. || size.height <= 0. {
        return CoreEaselSize { width: max_width, height: max_width * 0.6 };
    }
    let width = size.width.min(max_width);
    CoreEaselSize { width, height: width * size.height / size.width }
}

/// A frame kept on the page: at least 20 points of it across, not above the top, and at least a point either way.
#[uniffi::export(name = "core_easel_normalized_frame")]
pub fn normalized_frame(frame: CoreEaselRect) -> CoreEaselRect {
    CoreEaselRect {
        x: frame.x.max(-frame.width + 20.).min(WIDTH - 20.),
        y: frame.y.max(0.),
        width: frame.width.max(1.),
        height: frame.height.max(1.),
    }
}

/// A shape dragged from `start` to `end`; a click makes one of the default size, and an arrow pointing right.
/// `keeps_square` makes the frame square, held at `start`.
#[uniffi::export(name = "core_easel_new_shape")]
pub fn new_shape(
    kind: CoreEaselShapeKind,
    start: CoreEaselPoint,
    end: CoreEaselPoint,
    keeps_square: bool,
) -> CoreEaselFramedShape {
    let mut frame = CoreEaselRect {
        x: start.x.min(end.x),
        y: start.y.min(end.y),
        width: (end.x - start.x).abs(),
        height: (end.y - start.y).abs(),
    };
    let mut shape = CoreEaselShape {
        kind,
        color: default_color(kind),
        points: Vec::new(),
        arrow_start: CoreEaselPoint { x: 0., y: 0. },
        arrow_end: CoreEaselPoint { x: 1., y: 1. },
    };
    let clicked = frame.width < CLICK && frame.height < CLICK;
    if kind == CoreEaselShapeKind::Arrow {
        if clicked {
            frame = CoreEaselRect { x: start.x, y: start.y, width: DEFAULT_SHAPE_SIZE, height: 0. }.inset(0., -1.);
            shape.arrow_start = CoreEaselPoint { x: 0., y: 0.5 };
            shape.arrow_end = CoreEaselPoint { x: 1., y: 0.5 };
        } else {
            shape.arrow_start =
                CoreEaselPoint { x: if start.x <= end.x { 0. } else { 1. }, y: if start.y <= end.y { 0. } else { 1. } };
            shape.arrow_end = CoreEaselPoint { x: 1. - shape.arrow_start.x, y: 1. - shape.arrow_start.y };
            if frame.width < 1. {
                frame = frame.inset(-0.5, 0.);
            }
            if frame.height < 1. {
                frame = frame.inset(0., -0.5);
            }
        }
    } else if clicked {
        let size = DEFAULT_SHAPE_SIZE;
        frame = CoreEaselRect { x: start.x - size / 2., y: start.y - size / 2., width: size, height: size };
    } else if keeps_square {
        let side = frame.width.max(frame.height);
        frame.width = side;
        frame.height = side;
        if end.x < start.x {
            frame.x = start.x - side;
        }
        if end.y < start.y {
            frame.y = start.y - side;
        }
    }
    CoreEaselFramedShape { frame, shape }
}

/// A pen stroke through `points`; `None` for a stroke of one point.
#[uniffi::export(name = "core_easel_drawing")]
pub fn drawing(points: Vec<CoreEaselPoint>) -> Option<CoreEaselDrawing> {
    if points.len() < 2 {
        return None;
    }
    let min_x = points.iter().map(|point| point.x).fold(f64::INFINITY, f64::min);
    let max_x = points.iter().map(|point| point.x).fold(f64::NEG_INFINITY, f64::max);
    let min_y = points.iter().map(|point| point.y).fold(f64::INFINITY, f64::min);
    let max_y = points.iter().map(|point| point.y).fold(f64::NEG_INFINITY, f64::max);
    let frame = CoreEaselRect { x: min_x, y: min_y, width: (max_x - min_x).max(1.), height: (max_y - min_y).max(1.) };
    let points = points
        .iter()
        .map(|point| CoreEaselPoint { x: (point.x - frame.x) / frame.width, y: (point.y - frame.y) / frame.height })
        .collect();
    Some(CoreEaselDrawing { frame, points })
}

/// An arrow's two head strokes, each from the returned point to `end`, for a drawing `scale` view points to an
/// Easel point: 32 at that scale, at most 0.3 of the arrow, at 45° either side.
#[uniffi::export(name = "core_easel_arrow_head")]
pub fn arrow_head(start: CoreEaselPoint, end: CoreEaselPoint, scale: f64) -> Vec<CoreEaselPoint> {
    let (dx, dy) = (start.x - end.x, start.y - end.y);
    let length = dx.hypot(dy).max(1.);
    let flare = (32. * scale).min(0.3 * length) / length;
    [std::f64::consts::FRAC_PI_4, -std::f64::consts::FRAC_PI_4]
        .into_iter()
        .map(|angle| CoreEaselPoint {
            x: end.x + (dx * angle.cos() - dy * angle.sin()) * flare,
            y: end.y + (dx * angle.sin() + dy * angle.cos()) * flare,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> CoreEaselRect {
        CoreEaselRect { x, y, width, height }
    }

    fn point(x: f64, y: f64) -> CoreEaselPoint {
        CoreEaselPoint { x, y }
    }

    #[test]
    fn corners_resize_against_the_opposite_one() {
        let frame = rect(100., 100., 200., 100.);
        assert_eq!(
            resized_frame(frame, CoreEaselHandle::BottomRight, point(400., 300.), false),
            rect(100., 100., 300., 200.)
        );
        assert_eq!(resized_frame(frame, CoreEaselHandle::TopLeft, point(0., 150.), false), rect(0., 150., 300., 50.));
        assert_eq!(
            resized_frame(frame, CoreEaselHandle::BottomRight, point(500., 150.), true),
            rect(100., 100., 400., 200.)
        );
        assert_eq!(
            resized_frame(frame, CoreEaselHandle::BottomRight, point(101., 101.), false),
            rect(100., 100., 8., 8.)
        );
    }

    #[test]
    fn frames_snap_to_the_nearest_edge_or_center() {
        let others = vec![rect(200., 200., 100., 100.)];
        let snap = snap_offset(rect(203., 297., 50., 50.), others.clone(), SNAP_DISTANCE);
        assert_eq!(snap.offset, point(-3., 3.));
        assert_eq!((snap.verticals, snap.horizontals), (vec![200.], vec![300.]));
        assert_eq!(snap_offset(rect(448., 0., 100., 10.), Vec::new(), SNAP_DISTANCE).offset, point(2., 0.));
        let far = snap_offset(rect(700., 700., 10., 10.), others, SNAP_DISTANCE);
        assert_eq!(far.offset, point(0., 0.));
        assert!(far.verticals.is_empty() && far.horizontals.is_empty());
    }

    #[test]
    fn shapes_made_by_a_click_take_the_default_size() {
        let square = new_shape(CoreEaselShapeKind::Rectangle, point(300., 300.), point(301., 301.), false);
        assert_eq!(square.frame, rect(225., 225., 150., 150.));
        assert_eq!(square.shape.color, CoreEaselColor::LightGreen);
        let arrow = new_shape(CoreEaselShapeKind::Arrow, point(100., 100.), point(100., 100.), false);
        assert_eq!(arrow.frame, rect(100., 99., 150., 2.));
        assert_eq!((arrow.shape.arrow_start, arrow.shape.arrow_end), (point(0., 0.5), point(1., 0.5)));
        let back = new_shape(CoreEaselShapeKind::Arrow, point(300., 100.), point(100., 300.), false);
        assert_eq!((back.shape.arrow_start, back.shape.arrow_end), (point(1., 0.), point(0., 1.)));
        let held = new_shape(CoreEaselShapeKind::Circle, point(300., 300.), point(200., 250.), true);
        assert_eq!(held.frame, rect(200., 200., 100., 100.));
    }

    #[test]
    fn arrows_and_drawings_hit_near_their_stroke() {
        let object = |id: &str, frame, kind, points: Vec<CoreEaselPoint>| CoreEaselObject {
            id: id.to_owned(),
            frame,
            content: CoreEaselContent::Shape {
                shape: CoreEaselShape {
                    kind,
                    color: CoreEaselColor::Black,
                    points,
                    arrow_start: point(0., 0.),
                    arrow_end: point(1., 1.),
                },
            },
        };
        let objects = vec![
            object("box", rect(0., 0., 50., 50.), CoreEaselShapeKind::Rectangle, Vec::new()),
            object("arrow", rect(100., 100., 300., 300.), CoreEaselShapeKind::Arrow, Vec::new()),
        ];
        assert_eq!(hit(point(250., 251.), &objects, 4.), Some("arrow"));
        assert_eq!(hit(point(120., 200.), &objects, 4.), None);
        assert_eq!(hit(point(51., 51.), &objects, 4.), Some("box"));
        let drawing = drawing(vec![point(10., 10.), point(30., 50.)]).unwrap();
        assert_eq!(drawing.frame, rect(10., 10., 20., 40.));
        assert_eq!(drawing.points, vec![point(0., 0.), point(1., 1.)]);
        assert!(super::drawing(vec![point(1., 1.)]).is_none());
    }

    #[test]
    fn moving_an_arrow_end_reframes_it() {
        let shape = CoreEaselShape {
            kind: CoreEaselShapeKind::Arrow,
            color: CoreEaselColor::LightBlue,
            points: Vec::new(),
            arrow_start: point(0., 0.),
            arrow_end: point(1., 1.),
        };
        let moved = moved_arrow(rect(100., 100., 100., 100.), shape, CoreEaselHandle::ArrowEnd, point(50., 100.));
        assert_eq!(moved.frame, rect(50., 99.5, 50., 1.));
        assert_eq!((moved.shape.arrow_start, moved.shape.arrow_end), (point(1., 0.5), point(0., 0.5)));
    }

    #[test]
    fn styles_step_and_fonts_cycle() {
        assert_eq!(step_style(CoreEaselTextStyle::Body, true), Some(CoreEaselTextStyle::H2));
        assert_eq!(step_style(CoreEaselTextStyle::Ultra, true), None);
        assert_eq!(step_style(CoreEaselTextStyle::Body, false), None);
        assert_eq!(next_font(CoreEaselFont::Mono), CoreEaselFont::Clean);
        assert_eq!(color_rgb(CoreEaselColor::Black, CoreEaselPalette::Vibrant, true), 0xFFFFFF);
        assert_eq!(color_rgb(CoreEaselColor::Purple, CoreEaselPalette::Chill, false), 0xA6729D);
        assert_eq!(font_metrics(CoreEaselFont::Hip, CoreEaselTextStyle::H2).size, 21.);
    }
}
