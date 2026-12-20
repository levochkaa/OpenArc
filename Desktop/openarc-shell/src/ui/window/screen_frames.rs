//! Window frames as the Mac app keeps them, in Cocoa's screen coordinates: from the primary display's bottom left, y
//! up. GPUI on the Mac places a window by its bounds from its display's top left; elsewhere its bounds are the
//! screen's own.
//!
//! A profile's first window keeps its frame between launches where the Mac app's `setFrameAutosaveName` keeps it, the
//! defaults key `NSWindow Frame OpenArc Window <profile>[ <runtime suffix>]`, so both interfaces open it where either
//! left it.

use gpui::{App, Bounds, DisplayId, Pixels, PlatformDisplay, Point, Window, point, px, size};

/// A display, as the frames need it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    id: DisplayId,
    /// Where it lies among the displays, from the primary display's top left, y down.
    area: Bounds<Pixels>,
    /// What a window's bounds on it count from, in the same coordinates: its top left on the Mac, the primary display's
    /// elsewhere.
    origin: Point<Pixels>,
    /// Its area without the menu bar and the Dock, in its windows' coordinates.
    visible: Bounds<Pixels>,
}

fn screen(display: &dyn PlatformDisplay) -> Screen {
    let id = display.id();
    let frame = u32::try_from(u64::from(id)).ok().and_then(openarc_native::display_frame);
    match frame {
        Some([x, y, width, height]) => {
            let origin = point(px(x as f32), px(y as f32));
            Screen {
                id,
                area: Bounds { origin, size: size(px(width as f32), px(height as f32)) },
                origin,
                visible: display.visible_bounds(),
            }
        }
        None => Screen { id, area: display.bounds(), origin: point(px(0.), px(0.)), visible: display.visible_bounds() },
    }
}

/// The displays, and the primary one's height, which turns y over.
struct Screens {
    list: Vec<Screen>,
    primary_height: f32,
}

impl Screens {
    fn current(cx: &App) -> Self {
        Self {
            list: cx.displays().iter().map(|display| screen(display.as_ref())).collect(),
            primary_height: cx.primary_display().map_or(0., |display| f32::from(display.bounds().size.height)),
        }
    }

    /// `bounds` of a window on `screen` as Cocoa's `[x, y, width, height]`.
    fn to_cocoa(&self, bounds: Bounds<Pixels>, screen: &Screen) -> [f32; 4] {
        to_cocoa(bounds, screen.origin, self.primary_height)
    }

    /// The display a Cocoa frame lies on most, and the frame in its windows' coordinates; none on no display.
    fn from_cocoa(&self, frame: [f32; 4]) -> Option<(DisplayId, Bounds<Pixels>)> {
        let (index, bounds) = from_cocoa(frame, &self.list, self.primary_height)?;
        Some((self.list[index].id, bounds))
    }
}

fn to_cocoa(bounds: Bounds<Pixels>, origin: Point<Pixels>, primary_height: f32) -> [f32; 4] {
    let x = f32::from(origin.x + bounds.origin.x);
    let top = f32::from(origin.y + bounds.origin.y);
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    [x, primary_height - top - height, width, height]
}

fn from_cocoa(frame: [f32; 4], screens: &[Screen], primary_height: f32) -> Option<(usize, Bounds<Pixels>)> {
    let [x, y, width, height] = frame;
    if width <= 0. || height <= 0. {
        return None;
    }
    let global = Bounds { origin: point(px(x), px(primary_height - y - height)), size: size(px(width), px(height)) };
    let overlap = |area: Bounds<Pixels>| {
        let shared = global.intersect(&area);
        f32::from(shared.size.width).max(0.) * f32::from(shared.size.height).max(0.)
    };
    let (index, screen) = screens
        .iter()
        .enumerate()
        .map(|(index, screen)| (index, screen, overlap(screen.area)))
        .filter(|(_, _, shared)| *shared > 0.)
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(index, screen, _)| (index, screen))?;
    let bounds = Bounds { origin: global.origin - screen.origin, size: global.size };
    // Repair frames saved by a larger display or by the previous oversized first launch.
    // Preserve intentional placement across adjacent displays when the frame still fits.
    let visible = super::windows::client_area(screen.visible);
    if bounds.size.width > visible.size.width
        || bounds.size.height > visible.size.height
        || (cfg!(windows) && bounds.top() < visible.top())
    {
        return Some((index, super::windows::centered_in(visible, bounds.size)));
    }
    Some((index, bounds))
}

/// A point of `window` (from its top left) among all the displays: from the primary display's top left, y down.
pub(super) fn global_point(window: &Window, local: Point<Pixels>, cx: &App) -> Point<Pixels> {
    let origin = window.display(cx).map_or(point(px(0.), px(0.)), |display| screen(display.as_ref()).origin);
    origin + window.bounds().origin + local
}

/// A global point ([`global_point`]) from `window`'s top left.
pub(super) fn local_point(window: &Window, global: Point<Pixels>, cx: &App) -> Point<Pixels> {
    global - global_point(window, point(px(0.), px(0.)), cx)
}

/// The display a global point lies on: its id, the point in its windows' coordinates and its visible area there.
pub(super) fn display_at(global: Point<Pixels>, cx: &App) -> Option<(DisplayId, Point<Pixels>, Bounds<Pixels>)> {
    Screens::current(cx)
        .list
        .into_iter()
        .find(|screen| screen.area.contains(&global))
        .map(|screen| (screen.id, global - screen.origin, screen.visible))
}

/// A window's frame as `NSStringFromRect` writes it, for the record of the windows besides the first.
pub(super) fn rect_string(window: &Window, cx: &App) -> Option<String> {
    let screens = Screens::current(cx);
    let display = window.display(cx)?;
    let [x, y, width, height] = screens.to_cocoa(window.bounds(), &screen(display.as_ref()));
    Some(format_rect([x, y, width, height]))
}

fn format_rect([x, y, width, height]: [f32; 4]) -> String {
    format!("{{{{{x}, {y}}}, {{{width}, {height}}}}}")
}

/// The display and bounds of a frame `NSStringFromRect` wrote; none when it lies on no display.
pub(super) fn from_rect_string(text: &str, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    Screens::current(cx).from_cocoa(parse_rect(text)?)
}

fn parse_rect(text: &str) -> Option<[f32; 4]> {
    let numbers: Vec<f32> = text
        .split(|character: char| !(character.is_ascii_digit() || matches!(character, '.' | '-' | 'e')))
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [x, y, width, height] = numbers[..] else { return None };
    Some([x, y, width, height])
}

/// The defaults key of a profile's first window's frame; a check's own runtime keeps its own.
fn autosave_key(profile: &str, suffix: Option<&str>) -> String {
    match suffix {
        Some(suffix) => format!("NSWindow Frame OpenArc Window {profile} {suffix}"),
        None => format!("NSWindow Frame OpenArc Window {profile}"),
    }
}

fn first_window_key(profile: &str) -> String {
    autosave_key(profile, crate::session::runtime_suffix(crate::launch::args()).as_deref())
}

/// `NSWindow`'s saved frame: the window's frame, then its screen's visible area, in whole points.
fn saved_text(frame: [f32; 4], visible: [f32; 4]) -> String {
    let mut text = String::new();
    for value in frame.into_iter().chain(visible) {
        text.push_str(&format!("{} ", value.round() as i64));
    }
    text
}

/// The window's frame from a saved one; what follows it (the screen, a tiling state) does not move it.
fn parse_saved(text: &str) -> Option<[f32; 4]> {
    let numbers: Vec<f32> = text.split_whitespace().take(4).map(str::parse).collect::<Result<_, _>>().ok()?;
    let [x, y, width, height] = numbers[..] else { return None };
    Some([x, y, width, height])
}

/// Where the profile's first window was left, on the display it lies on; none before one was kept, or when it lies
/// on no display now.
pub(super) fn saved_first_frame(profile: &str, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    let text = openarc_native::defaults_string(None, &first_window_key(profile))?;
    Screens::current(cx).from_cocoa(parse_saved(&text)?)
}

/// Whether the profile's first window was left maximized (Windows, Linux), to open so again.
pub(super) fn saved_first_maximized(profile: &str) -> bool {
    !cfg!(target_os = "macos") && openarc_native::defaults_string(None, &maximized_key(profile)).as_deref() == Some("1")
}

fn maximized_key(profile: &str) -> String {
    format!("{} Maximized", first_window_key(profile))
}

/// The bounds a window opened with comes back to: on the Mac its frame; elsewhere the place it has when neither
/// maximized nor minimized, as the system keeps it, and whether it is maximized now. GPUI's own `bounds` there start
/// at the window's content, below its title bar, and a window opened with them would sit lower at every launch.
fn kept_bounds(window: &Window) -> (Bounds<Pixels>, bool) {
    if cfg!(target_os = "macos") {
        return (window.bounds(), false);
    }
    match window.window_bounds() {
        gpui::WindowBounds::Maximized(bounds) => (bounds, true),
        gpui::WindowBounds::Windowed(bounds) | gpui::WindowBounds::Fullscreen(bounds) => (bounds, false),
    }
}

/// Keeps the frame of the profile's first window, as AppKit saves it on every move and resize. A full-screen window
/// keeps the frame it had before.
pub(super) fn save_first_frame(profile: &str, window: &Window, cx: &App) -> Option<String> {
    if window.is_fullscreen() {
        return None;
    }
    let screens = Screens::current(cx);
    let display = screen(window.display(cx)?.as_ref());
    let (bounds, maximized) = kept_bounds(window);
    let text = saved_text(screens.to_cocoa(bounds, &display), screens.to_cocoa(display.visible, &display));
    openarc_native::settings::set_defaults_string(&first_window_key(profile), Some(&text));
    if !cfg!(target_os = "macos") {
        openarc_native::settings::set_defaults_string(&maximized_key(profile), maximized.then_some("1"));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
    }

    /// A 2560 x 1440 primary display with a 30 pt menu bar, and a 1600 x 1000 one right of it, its top 200 pt lower.
    fn screens() -> Vec<Screen> {
        vec![
            Screen {
                id: DisplayId::new(1),
                area: rect(0., 0., 2560., 1440.),
                origin: point(px(0.), px(0.)),
                visible: rect(0., 30., 2560., 1410.),
            },
            Screen {
                id: DisplayId::new(2),
                area: rect(2560., 200., 1600., 1000.),
                origin: point(px(2560.), px(200.)),
                visible: rect(0., 0., 1600., 1000.),
            },
        ]
    }

    #[test]
    fn the_first_windows_key_is_the_mac_apps() {
        assert_eq!(autosave_key("Default", None), "NSWindow Frame OpenArc Window Default");
        assert_eq!(autosave_key("Default", Some("parity-gpui")), "NSWindow Frame OpenArc Window Default parity-gpui");
    }

    #[test]
    fn a_saved_frame_reads_as_the_mac_app_writes_it() {
        let screens = screens();
        // Centered at 1360 x 860 on the primary display: 600 pt in, 412 pt over the bottom, 168 pt under the top.
        let saved = saved_text(
            to_cocoa(rect(600., 168., 1360., 860.), screens[0].origin, 1440.),
            to_cocoa(screens[0].visible, screens[0].origin, 1440.),
        );
        assert_eq!(saved, "600 412 1360 860 0 0 2560 1410 ");
        let frame = parse_saved(&saved).unwrap();
        assert_eq!(from_cocoa(frame, &screens, 1440.), Some((0, rect(600., 168., 1360., 860.))));
        // A tiled window's state after the frames changes nothing.
        let tiled = r#"0 0 2560 1410 0 0 2560 1410 {"tilingState":{"tilingPosition":9}}"#;
        assert_eq!(parse_saved(tiled), Some([0., 0., 2560., 1410.]));
        assert_eq!(parse_saved("600 412"), None);
    }

    #[test]
    fn a_frame_lands_on_the_display_it_lies_on_most() {
        let screens = screens();
        // 100 pt into the second display, 50 pt under its top: Cocoa's y counts up from the primary's bottom.
        let bounds = rect(100., 50., 1200., 800.);
        let frame = to_cocoa(bounds, screens[1].origin, 1440.);
        assert_eq!(frame, [2660., 390., 1200., 800.]);
        assert_eq!(from_cocoa(frame, &screens, 1440.), Some((1, bounds)));
        // Off every display, it is left out.
        assert_eq!(from_cocoa([5000., 0., 800., 600.], &screens, 1440.), None);
        assert_eq!(from_cocoa([0., 0., 0., 600.], &screens, 1440.), None);
    }

    #[test]
    fn restore_an_oversized_window_with_the_title_bar_visible() {
        let mut screen = screens()[0];
        screen.area = rect(0., 0., 800., 600.);
        screen.visible = rect(0., 0., 800., 552.);
        let saved = to_cocoa(rect(-280., -77., 1360., 860.), screen.origin, 600.);
        assert_eq!(from_cocoa(saved, &[screen], 600.), Some((0, super::super::windows::client_area(screen.visible))));
    }

    #[test]
    fn a_rect_reads_back_as_written() {
        let text = format_rect(to_cocoa(rect(120., 80., 1360., 860.), point(px(0.), px(0.)), 1117.));
        assert_eq!(text, "{{120, 177}, {1360, 860}}");
        assert_eq!(parse_rect(&text), Some([120., 177., 1360., 860.]));
        assert_eq!(parse_rect("{{40.5, 60}, {900, 700}}"), Some([40.5, 60., 900., 700.]));
    }
}
