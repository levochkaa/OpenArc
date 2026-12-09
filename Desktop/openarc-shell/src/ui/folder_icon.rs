//! A folder row's icon, as the AppKit interface's `BrowserFolderIconView` draws it: a back panel with a tab and a
//! front panel, hinged at their bottom left, which swing open in perspective while the folder is expanded and lie
//! flat while it is closed; shades darken them as they open.
//!
//! GPUI has no 3D transforms, so the panels' outlines are projected here, with the same matrices, and drawn as an
//! SVG image; the motion picks the nearest of a few drawn steps.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use gpui::{App, RenderImage, Rgba, SharedString};

/// The icon's side in points.
pub const SIDE: f32 = 17.;
/// Room around the icon the open panels reach into: the image is `SIDE + 2 * MARGIN` across.
pub const MARGIN: f32 = 4.;
/// Drawn steps between flat (0) and open (1): fine enough that the swing's slow end moves on every frame, as the
/// AppKit icon's transform does, instead of holding a step and jumping to the last.
const STEPS: f32 = 96.;

type Matrix = [[f64; 4]; 4];

const FLAT: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., -1. / 350.], [0., 0., 0., 1.]];
const BACK_TILTED: Matrix = [
    [0.848048, 0., -0.529919, 0.00151406],
    [0.248782, 0.882948, 0.398134, -0.00113753],
    [0.467891, -0.469472, 0.748782, -0.00213938],
    [3., 0., 0., 1.],
];
const FRONT_TILTED: Matrix = [
    [0.848048, 0., -0.529919, 0.00151406],
    [-0.26496, 0.866025, -0.424024, 0.0012115],
    [0.458924, 0.5, 0.734431, -0.00209837],
    [3., 0., 0., 1.],
];

fn mix(from: &Matrix, to: &Matrix, t: f64) -> Matrix {
    let mut out = [[0.; 4]; 4];
    for row in 0..4 {
        for column in 0..4 {
            out[row][column] = from[row][column] + (to[row][column] - from[row][column]) * t;
        }
    }
    out
}

/// A point of a panel `height` tall, hinged at its bottom left at the icon's bottom left.
fn project(matrix: &Matrix, height: f64, x: f64, y: f64) -> (f64, f64) {
    let (x, y) = (x, y - height);
    let px = x * matrix[0][0] + y * matrix[1][0] + matrix[3][0];
    let py = x * matrix[0][1] + y * matrix[1][1] + matrix[3][1];
    let pw = x * matrix[0][3] + y * matrix[1][3] + matrix[3][3];
    (px / pw, py / pw + SIDE as f64)
}

/// A path's commands, in the panel's own coordinates.
enum Segment {
    Move(f64, f64),
    Line(f64, f64),
    Curve(f64, f64, f64, f64, f64, f64),
}

fn back_path() -> Vec<Segment> {
    use Segment::*;
    vec![
        Move(2., 0.),
        Line(7., 0.),
        Line(10., 2.),
        Line(15., 2.),
        Curve(16.1046, 2., 17., 2.89543, 17., 4.),
        Line(17., 15.),
        Curve(17., 16.1046, 16.1046, 17., 15., 17.),
        Line(2., 17.),
        Curve(0.895431, 17., 0., 16.1046, 0., 15.),
        Line(0., 2.),
        Curve(0., 0.895431, 0.895431, 0., 2., 0.),
    ]
}

/// A rectangle 17 × 13 with corners of 2.
fn front_path() -> Vec<Segment> {
    use Segment::*;
    let (w, h, r, k) = (17., 13., 2., 2. * 0.447715);
    vec![
        Move(r, 0.),
        Line(w - r, 0.),
        Curve(w - k, 0., w, k, w, r),
        Line(w, h - r),
        Curve(w, h - k, w - k, h, w - r, h),
        Line(r, h),
        Curve(k, h, 0., h - k, 0., h - r),
        Line(0., r),
        Curve(0., k, k, 0., r, 0.),
    ]
}

fn svg_path(segments: &[Segment], matrix: &Matrix, height: f64) -> String {
    let point = |x: f64, y: f64| {
        let (x, y) = project(matrix, height, x, y);
        format!("{x:.3} {y:.3}")
    };
    let mut out = String::new();
    for segment in segments {
        match *segment {
            Segment::Move(x, y) => out += &format!("M{} ", point(x, y)),
            Segment::Line(x, y) => out += &format!("L{} ", point(x, y)),
            Segment::Curve(a, b, c, d, e, f) => out += &format!("C{} {} {} ", point(a, b), point(c, d), point(e, f)),
        }
    }
    out + "Z"
}

fn css(color: Rgba) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        (color.r * 255.).round(),
        (color.g * 255.).round(),
        (color.b * 255.).round(),
        color.a
    )
}

/// Three dots across the front panel's middle, 2.5 across and 4 apart, which swing with it.
fn dots_svg(matrix: &Matrix, fill: &str) -> String {
    [-4., 0., 4.]
        .iter()
        .map(|offset| {
            let (x, y) = project(matrix, 13., SIDE as f64 / 2. + offset, 6.5);
            format!(r#"<circle cx="{x:.3}" cy="{y:.3}" r="1.25" fill="{fill}"/>"#)
        })
        .collect()
}

fn draw(step: u32, dots: bool, stroke: Rgba, back: Rgba, front: Rgba) -> String {
    let t = step as f64 / STEPS as f64;
    let back_matrix = mix(&FLAT, &BACK_TILTED, t);
    let front_matrix = mix(&FLAT, &FRONT_TILTED, t);
    let back_d = svg_path(&back_path(), &back_matrix, 17.);
    let front_d = svg_path(&front_path(), &front_matrix, 13.);
    // The shades: the back's from 20 % to full as it opens, the front's from none.
    let back_shade = 0.2 + 0.8 * t;
    let front_shade = t;
    let (s, b, f) = (css(stroke), css(back), css(front));
    let dots = if dots { dots_svg(&front_matrix, &s) } else { String::new() };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="25" height="25" viewBox="-4 -4 25 25"><defs><linearGradient id="bs" x1="0" y1="0" x2="0.6" y2="1"><stop offset="0" stop-color="black" stop-opacity="0"/><stop offset="1" stop-color="black" stop-opacity="0.36"/></linearGradient><linearGradient id="fs" x1="0.1" y1="0" x2="0.9" y2="1"><stop offset="0" stop-color="black" stop-opacity="0"/><stop offset="1" stop-color="black" stop-opacity="0.15"/></linearGradient></defs><path d="{back_d}" fill="{b}" stroke="{s}" stroke-width="1.5"/><path d="{back_d}" fill="url(#bs)" opacity="{back_shade:.3}"/><path d="{front_d}" fill="{f}" stroke="{s}" stroke-width="1.5"/><path d="{front_d}" fill="url(#fs)" opacity="{front_shade:.3}"/>{dots}</svg>"#
    )
}

fn cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The icon open by `openness` (0 flat, 1 open), with `dots` on its front, as an image asset path.
pub fn icon(openness: f32, dots: bool, stroke: Rgba, back: Rgba, front: Rgba) -> SharedString {
    let step = (openness.clamp(0., 1.) * STEPS).round() as u32;
    let key = format!("{step}-{}-{}-{}-{}", u8::from(dots), css(stroke), css(back), css(front))
        .replace(['(', ')', ',', ' '], "_");
    let path = format!("folder-icon/{key}.svg");
    let mut cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.entry(path.clone()).or_insert_with(|| draw(step, dots, stroke, back, front));
    path.into()
}

/// The icon open by `openness`, drawn now: an image asset loads on a background task and shows nothing until it
/// arrives, so each new step of the swing would leave a frame without the icon.
pub fn image(openness: f32, dots: bool, stroke: Rgba, back: Rgba, front: Rgba, cx: &App) -> Option<Arc<RenderImage>> {
    thread_local! {
        static DRAWN: RefCell<HashMap<SharedString, Arc<RenderImage>>> = RefCell::default();
    }
    let path = icon(openness, dots, stroke, back, front);
    if let Some(image) = DRAWN.with(|drawn| drawn.borrow().get(&path).cloned()) {
        return Some(image);
    }
    let image = cx.svg_renderer().render_single_frame(&load(&path)?, 1.).ok()?;
    DRAWN.with(|drawn| drawn.borrow_mut().insert(path, image.clone()));
    Some(image)
}

/// Where a folder's own icon sits on the front panel open by `openness`, as `BrowserFolderIconView.iconFrame` places it
/// (11 × 8 points, 2.5 down the panel): its box in the icon's square, as x, y, width and height. The panel's
/// projection moves its corners; the box holds them.
pub fn own_icon_box(openness: f32) -> (f32, f32, f32, f32) {
    let matrix = mix(&FLAT, &FRONT_TILTED, f64::from(openness.clamp(0., 1.)));
    let (left, top) = ((SIDE as f64 - 11.) / 2., 6.5 - 4.);
    let corners = [(left, top), (left + 11., top), (left, top + 8.), (left + 11., top + 8.)]
        .map(|(x, y)| project(&matrix, 13., x, y));
    let (min_x, max_x) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), (x, _)| (a.min(*x), b.max(*x)));
    let (min_y, max_y) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), (_, y)| (a.min(*y), b.max(*y)));
    (min_x as f32, min_y as f32, (max_x - min_x) as f32, (max_y - min_y) as f32)
}

/// The SVG of an icon `icon` made, for the asset source.
pub fn load(path: &str) -> Option<Vec<u8>> {
    let cache = cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.get(path).map(|svg| svg.clone().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_panel_keeps_its_outline() {
        // At z = 0 the flat transform's perspective does nothing: the back panel's corners stay where they are.
        let (x, y) = project(&FLAT, 17., 17., 17.);
        assert!((x - 17.).abs() < 1e-9 && (y - 17.).abs() < 1e-9);
        let (x, y) = project(&FLAT, 13., 0., 0.);
        assert!(x.abs() < 1e-9 && (y - 4.).abs() < 1e-9);
    }

    #[test]
    fn opening_swings_the_front_panel() {
        let (_, flat_top) = project(&FRONT_TILTED, 13., 8., 0.);
        assert!(flat_top > 4., "the open front panel's top comes down: {flat_top}");
        let white = Rgba { r: 1., g: 1., b: 1., a: 1. };
        let path = icon(1., false, white, white, white);
        assert!(load(&path).is_some_and(|svg| svg.starts_with(b"<svg")));
    }

    #[test]
    fn a_closed_folder_showing_its_tabs_has_three_dots() {
        let white = Rgba { r: 1., g: 1., b: 1., a: 1. };
        let count = |dots| {
            let svg = load(&icon(0., dots, white, white, white)).unwrap_or_default();
            String::from_utf8_lossy(&svg).matches("<circle").count()
        };
        assert_eq!((count(true), count(false)), (3, 0));
        // Flat, they sit across the front panel's middle: 6.5 down its 13, which starts 4 below the icon's top.
        let (x, y) = project(&FLAT, 13., SIDE as f64 / 2. - 4., 6.5);
        assert!((x - 4.5).abs() < 1e-9 && (y - 10.5).abs() < 1e-9);
    }
}
