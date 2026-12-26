//! Where a control is, for `openarc ui wait`, `expect` and `mark`: its size, its place beside others and how far it
//! moved. A check so tells a row that is cut off, a button that slid over another or a page the sidebar covers.

use gpui::{AnyWindowHandle, App, Bounds, Pixels, Point, point, px};
use serde_json::{Value, json};

use super::{Agents, Answer, Params, Read, chosen, located, read, required, text};
use crate::ui::{web_app::WebApp, window::BrowserWindow};

/// How far off still counts as there: a half point's rounding on each side.
const SLACK: f32 = 1.01;
/// Middles are the halves of two rounded heights.
const MIDDLE_SLACK: f32 = 1.51;

pub(super) struct Place {
    pub handle: AnyWindowHandle,
    pub title: String,
    pub bounds: Bounds<Pixels>,
}

/// Whether the target is no control but `page`, `page "Title"`, `window` or `sidebar`.
pub(super) fn is_area(target: &str) -> bool {
    target == "window" || target == "sidebar" || page_title(target).is_some()
}

/// The title in `page "Title"`, empty for `page`.
fn page_title(target: &str) -> Option<&str> {
    let rest = target.strip_prefix("page")?;
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix(' ').map(|title| title.trim_matches('"')) }
}

/// The front browser window of those read.
pub(super) fn browser(reads: &[Read]) -> Option<&Read> {
    reads.iter().find(|read| read.handle.downcast::<BrowserWindow>().is_some())
}

pub(super) fn of(reads: &[Read], target: &str, cx: &mut App) -> Result<Place, String> {
    if !is_area(target) {
        let (window, index) = located(reads, target, cx)?;
        let read = &reads[window];
        let title = read.window.controls[index].title();
        let place = read.nodes[index].2.ok_or_else(|| format!("{title} has no place in its window."))?;
        return Ok(Place { handle: read.handle, title, bounds: place.bounds });
    }
    let app = reads.iter().find_map(|read| Some((read, read.handle.downcast::<WebApp>()?)));
    if let (true, Some((read, handle))) = (target == "page", app) {
        let frame = handle.update(cx, |view, window, _| view.page_frame(window));
        let bounds = frame.map_err(|_| "The window closed.".to_owned())?;
        return Ok(Place { handle: read.handle, title: target.to_owned(), bounds });
    }
    let read = browser(reads).ok_or("OpenArc has no browser window.")?;
    if target == "sidebar" {
        let bounds = under_the_rows(read).ok_or("The sidebar has no empty place.")?;
        return Ok(Place { handle: read.handle, title: "the sidebar's empty place".to_owned(), bounds });
    }
    let bounds = match page_title(target).zip(read.handle.downcast::<BrowserWindow>()) {
        Some((title, handle)) => handle
            .update(cx, |view, window, _| view.page_place(title, window))
            .map_err(|_| "The window closed.".to_owned())?
            .ok_or_else(|| format!("No pane shows {target}."))?,
        None => Bounds { origin: Point::default(), size: read.bounds.size },
    };
    Ok(Place { handle: read.handle, title: target.to_owned(), bounds })
}

/// The sidebar's empty place, between its last row and the Spaces at its bottom.
fn under_the_rows(read: &Read) -> Option<Bounds<Pixels>> {
    const ROWS: [&str; 5] = ["tab.", "split.", "folder.", "new-tab", "space-header."];
    let places = |wanted: &dyn Fn(&str) -> bool| -> Vec<Bounds<Pixels>> {
        let controls = read.window.controls.iter().zip(&read.nodes);
        controls
            .filter(|(control, _)| wanted(&control.id))
            .filter_map(|(_, node)| node.2.as_ref().map(|place| place.bounds))
            .collect()
    };
    let rows = places(&|id| {
        id.strip_prefix("browser.sidebar.").is_some_and(|name| ROWS.iter().any(|row| name.starts_with(row)))
    });
    let dock = places(&|id| id == "browser.sidebar.create-space");
    let row = rows.iter().max_by(|a, b| a.bottom().partial_cmp(&b.bottom()).unwrap_or(std::cmp::Ordering::Equal))?;
    let corner = point(row.right(), dock.first()?.top());
    (corner.y - row.bottom() > px(8.)).then(|| Bounds::from_corners(row.bottom_left(), corner))
}

/// Two numbers of a request, such as `--moved 0,40`.
pub(super) fn pair(params: &Params, key: &str) -> Option<(f32, f32)> {
    match params.get(key)?.as_array()?.as_slice() {
        [x, y] => Some((x.as_f64()? as f32, y.as_f64()? as f32)),
        _ => None,
    }
}

/// The part of a control `--at` names.
pub(super) fn at(params: &Params) -> Option<(f32, f32)> {
    pair(params, "at").map(|(x, y)| (x.clamp(0., 1.), y.clamp(0., 1.)))
}

pub(super) fn share_of(bounds: Bounds<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    // Its last point is still inside.
    let along = |length: Pixels, share: f32| (length * share).min(length - px(1.)).max(px(0.));
    bounds.origin + point(along(bounds.size.width, x), along(bounds.size.height, y))
}

pub(super) fn point_in(bounds: Bounds<Pixels>, params: &Params) -> Point<Pixels> {
    at(params).map_or_else(|| bounds.center(), |at| share_of(bounds, at))
}

pub(super) fn mark(params: &Params, cx: &mut App) -> Answer {
    let target = required(params, "target")?;
    let Place { title, bounds, .. } = of(&chosen(read(cx), params)?, target, cx)?;
    cx.global_mut::<Agents>().service.ui.marks.insert(target.to_owned(), bounds);
    let number = |value: Pixels| f64::from(f32::from(value));
    Ok(json!({
        "target": title,
        "x": number(bounds.left()),
        "y": number(bounds.top()),
        "width": number(bounds.size.width),
        "height": number(bounds.size.height),
    }))
}

/// How far `other`'s window lies from `place`'s on the screen, when one is a panel of the other's (the command bar and
/// the find bar have windows of their own on Windows and Linux). Wayland tells no window where it is.
fn between(reads: &[Read], other: &Place, place: &Place) -> Option<Point<Pixels>> {
    let is_browser = |handle: AnyWindowHandle| handle.downcast::<BrowserWindow>().is_some();
    if is_browser(other.handle) == is_browser(place.handle) || (cfg!(target_os = "linux") && !tells_places()) {
        return None;
    }
    let origin = |handle| reads.iter().find(|read| read.handle == handle).map(|read| read.bounds.origin);
    Some(origin(other.handle)? - origin(place.handle)?)
}

/// Whether the system says where its windows are.
fn tells_places() -> bool {
    #[cfg(target_os = "linux")]
    return crate::WINDOWLESS || !crate::platform::is_wayland();
    #[cfg(not(target_os = "linux"))]
    true
}

/// Fails unless the target is where the request says.
pub(super) fn check(reads: &[Read], target: &str, params: &Params, cx: &mut App) -> Result<(), String> {
    const ASKED: [&str; 8] = ["width", "height", "inside", "left-of", "above", "level-with", "moved", "grew"];
    if !ASKED.iter().any(|key| params.contains_key(*key)) {
        return Ok(());
    }
    let place = of(reads, target, cx)?;
    let mut others = Vec::new();
    for relation in Relation::ALL {
        if let Some(name) = text(params, relation.key()) {
            let mut other = of(reads, name, cx)?;
            if other.handle != place.handle {
                let apart = between(reads, &other, &place)
                    .ok_or_else(|| format!("{} and {} are in two windows.", place.title, other.title))?;
                other.bounds.origin += apart;
            }
            others.push((relation, other));
        }
    }
    let marked = if params.contains_key("moved") || params.contains_key("grew") {
        let marks = &cx.global::<Agents>().service.ui.marks;
        Some(*marks.get(target).ok_or_else(|| format!("ui mark {target} comes first."))?)
    } else {
        None
    };
    let number = |key: &str| params.get(key).and_then(Value::as_f64).map(|value| value as f32);
    for (key, wanted, now) in
        [("wide", number("width"), place.bounds.size.width), ("high", number("height"), place.bounds.size.height)]
    {
        if wanted.is_some_and(|wanted| (f32::from(now) - wanted).abs() > SLACK) {
            return Err(format!("{} is {} {key}.", place.title, f32::from(now)));
        }
    }
    for (relation, other) in others {
        if !relation.holds(place.bounds, other.bounds) {
            let (is, there) = (frame(place.bounds), frame(other.bounds));
            return Err(format!("{} at {is} is not {} {} at {there}.", place.title, relation.words(), other.title));
        }
    }
    let Some(before) = marked else { return Ok(()) };
    let now = place.bounds;
    for (key, word, by) in [
        ("moved", "moved", (now.left() - before.left(), now.top() - before.top())),
        ("grew", "grew", (now.size.width - before.size.width, now.size.height - before.size.height)),
    ] {
        let by = (f32::from(by.0), f32::from(by.1));
        if pair(params, key).is_some_and(|(x, y)| (by.0 - x).abs() > SLACK || (by.1 - y).abs() > SLACK) {
            return Err(format!("{} {word} by {},{}.", place.title, by.0, by.1));
        }
    }
    Ok(())
}

/// `x,y w×h`
fn frame(bounds: Bounds<Pixels>) -> String {
    let [x, y, width, height] =
        [bounds.left(), bounds.top(), bounds.size.width, bounds.size.height].map(|side| f32::from(side).round());
    format!("{x},{y} {width}×{height}")
}

#[derive(Clone, Copy)]
enum Relation {
    Inside,
    LeftOf,
    Above,
    LevelWith,
}

impl Relation {
    const ALL: [Self; 4] = [Self::Inside, Self::LeftOf, Self::Above, Self::LevelWith];

    fn key(self) -> &'static str {
        match self {
            Self::Inside => "inside",
            Self::LeftOf => "left-of",
            Self::Above => "above",
            Self::LevelWith => "level-with",
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::Inside => "inside",
            Self::LeftOf => "left of",
            Self::Above => "above",
            Self::LevelWith => "level with",
        }
    }

    fn holds(self, place: Bounds<Pixels>, other: Bounds<Pixels>) -> bool {
        let slack = px(SLACK);
        match self {
            Self::Inside => {
                place.left() >= other.left() - slack
                    && place.top() >= other.top() - slack
                    && place.right() <= other.right() + slack
                    && place.bottom() <= other.bottom() + slack
            }
            Self::LeftOf => place.right() <= other.left() + slack,
            Self::Above => place.bottom() <= other.top() + slack,
            Self::LevelWith => (place.center().y - other.center().y).abs() <= px(MIDDLE_SLACK),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn the_page_and_the_window_are_areas_and_controls_are_not() {
        for (target, title) in [("page", Some("")), ("page \"A B\"", Some("A B")), ("pages.row", None)] {
            assert_eq!(page_title(target), title, "{target}");
        }
        assert!(is_area("window") && !is_area("window \"Settings\"") && !is_area("button \"page\""));
    }

    #[test]
    fn relations_forgive_a_point_of_rounding() {
        let row = bounds(10., 100., 200., 28.);
        assert!(Relation::Inside.holds(bounds(9.5, 100., 60., 28.5), row));
        assert!(!Relation::Inside.holds(bounds(7., 100., 60., 28.), row));
        assert!(Relation::LeftOf.holds(row, bounds(209.5, 0., 5., 5.)));
        assert!(!Relation::LeftOf.holds(row, bounds(200., 0., 5., 5.)));
        assert!(Relation::Above.holds(row, bounds(0., 128., 5., 5.)));
        assert!(Relation::LevelWith.holds(bounds(20., 107., 14., 14.), row));
        assert!(!Relation::LevelWith.holds(bounds(20., 102., 14., 14.), row));
    }

    #[test]
    fn a_share_of_a_control_stays_inside_it() {
        let row = bounds(10., 100., 200., 28.);
        assert_eq!(share_of(row, (0.5, 0.)), point(px(110.), px(100.)));
        assert_eq!(share_of(row, (1., 1.)), point(px(209.), px(127.)));
    }
}
