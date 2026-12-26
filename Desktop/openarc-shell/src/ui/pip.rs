//! Picture in Picture's controls (docs/picture-in-picture.md), as the AppKit interface's
//! `BrowserPictureInPictureWindow` draws them. The engine plays the video in a window of its own and posts its state;
//! the shell keeps a clear GPUI window over it with the site's host on top, Back to Tab, Minimize and Close; play,
//! ten seconds either way and the tracks (or a call's microphone, hang-up and camera) in the middle; the seek bar,
//! the time and the sound at the bottom. A drag moves the video window and a fast release throws it into a corner;
//! its edges, a pinch and Command-scroll resize it; two fingers move it.
//!
//! The engine's window and the GPUI window are tied together by `openarc_native::pip` on macOS, and on Windows and
//! Linux by the Chrome engine's embedding table and `openarc_native::overlay` (`pip_native.rs`).

use std::{collections::HashMap, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, FontWeight, Global, MouseButton, Pixels, Point, Role, SharedString,
    Task, Window, WindowHandle, canvas, div, point, prelude::*, px, svg,
};
#[cfg(target_os = "macos")]
use openarc_native::pip::{self as native, Frame, State};
#[cfg(not(target_os = "macos"))]
#[path = "pip_native.rs"]
mod native;
use crate::clock::Instant;
use crate::ui::settings::ts;
#[cfg(not(target_os = "macos"))]
use native::{Frame, State};

/// The handle `native::attach` and `native::detach` take for the controls' window.
fn overlay_view(window: &Window) -> Option<*mut std::ffi::c_void> {
    #[cfg(target_os = "macos")]
    return crate::platform::native_view(window);
    #[cfg(not(target_os = "macos"))]
    return native::overlay_view(window);
}

use super::{
    motion::{Animated, Curve},
    symbols::{Weight, symbol},
    theme,
};

/// How the person left the window, which the tab's model reads when the page reports the video out of Picture in
/// Picture: Back to Tab shows the tab; Minimize leaves it playing behind its mini player; Close pauses it there.
pub use crate::media::PictureInPictureExit as Exit;

/// Minimize and Close spell out their titles from this window width, Back to Tab from the wider one.
const LABELED_WIDTH: f32 = 280.;
const LABELED_BACK_WIDTH: f32 = 400.;
/// Narrower windows get tighter insets.
const COMPACT_WIDTH: f32 = 280.;
/// Controls hide this long after the pointer stops while the video plays.
const IDLE_HIDE: Duration = Duration::from_secs(3);
const FADE: Curve = Curve::EaseInOut(0.2);
/// The band along the edges that resizes the window.
const RESIZE_BAND: f32 = 6.;
const ICON_WIDTH: f32 = 14.;
const BAR_KEY: f32 = 28.;
const TITLE_GAP: f32 = 6.;
/// A pressed key shrinks to this share of its size, about its middle, on CSS's ease over 0.3 s.
const PRESSED_SCALE: f32 = 0.95;
const PRESS: Curve = Curve::Bezier { duration: 0.3, x1: 0.25, y1: 0.1, x2: 0.25, y2: 1. };

/// Where the window goes: it follows a drag inside the screen, giving way at the edges, and a throw carries it into
/// the corner it was thrown toward. Points from the primary screen's top left, y down.
mod snapping {
    use super::Rect;

    /// The gap between the window and the screen's edges.
    pub const MARGIN: f64 = 10.;
    /// Past the screen's edge, the window follows this share of the pointer.
    pub const RUBBER_BAND: f64 = 0.35;
    /// A release at least this fast, in points per second, is a throw.
    pub const THROW_SPEED: f64 = 350.;
    /// A throw goes to a corner within this angle of its direction.
    pub const THROW_ANGLE: f64 = std::f64::consts::FRAC_PI_4;
    /// Release speed measured over the last moments of the drag, in seconds.
    pub const VELOCITY_WINDOW: f64 = 0.08;
    /// The smallest window, before it takes the video's shape.
    pub const MINIMUM_SIZE: (f64, f64) = (224., 126.);
    /// The widest window, as a share of the screen's width.
    pub const MAXIMUM_WIDTH_SHARE: f64 = 0.617;
    /// Past a limit a pinch moves the window this share of the way.
    pub const PINCH_GIVE: f64 = 0.1;

    pub fn velocity(samples: &[(f64, (f64, f64))]) -> (f64, f64) {
        let (Some(first), Some(last)) = (samples.first(), samples.last()) else { return (0., 0.) };
        let elapsed = last.0 - first.0;
        if elapsed <= 0.005 {
            return (0., 0.);
        }
        ((last.1.0 - first.1.0) / elapsed, (last.1.1 - first.1.1) / elapsed)
    }

    /// The origin of a window of `size` kept inside the screen; with `rubber_band`, a window pushed past the edge
    /// follows part of the way.
    pub fn origin(origin: (f64, f64), size: (f64, f64), visible: Rect, rubber_band: bool) -> (f64, f64) {
        let bounds = visible.inset(MARGIN);
        let clamp = |value: f64, low: f64, high: f64| {
            let high = high.max(low);
            if value < low {
                if rubber_band { low - (low - value) * RUBBER_BAND } else { low }
            } else if value > high {
                if rubber_band { high + (value - high) * RUBBER_BAND } else { high }
            } else {
                value
            }
        };
        (clamp(origin.0, bounds.x, bounds.right() - size.0), clamp(origin.1, bounds.y, bounds.bottom() - size.1))
    }

    pub fn corners(size: (f64, f64), visible: Rect) -> [(f64, f64); 4] {
        let bounds = visible.inset(MARGIN);
        let right = bounds.x.max(bounds.right() - size.0);
        let bottom = bounds.y.max(bounds.bottom() - size.1);
        [(bounds.x, bounds.y), (right, bounds.y), (bounds.x, bottom), (right, bottom)]
    }

    /// Where a window let go at `frame` with `velocity` comes to rest.
    pub fn resting_origin(frame: Rect, velocity: (f64, f64), visible: Rect, reduce_motion: bool) -> (f64, f64) {
        let resting = origin((frame.x, frame.y), (frame.width, frame.height), visible, false);
        let speed = velocity.0.hypot(velocity.1);
        if reduce_motion || speed <= THROW_SPEED {
            return resting;
        }
        let direction = velocity.1.atan2(velocity.0);
        corners((frame.width, frame.height), visible)
            .into_iter()
            .filter_map(|corner| {
                let (dx, dy) = (corner.0 - frame.x, corner.1 - frame.y);
                if dx.hypot(dy) <= 1. {
                    return None;
                }
                let mut angle = (dy.atan2(dx) - direction).abs();
                if angle > std::f64::consts::PI {
                    angle = 2. * std::f64::consts::PI - angle;
                }
                (angle < THROW_ANGLE).then_some((corner, angle))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(resting, |(corner, _)| corner)
    }

    /// The narrowest and widest the window can be for a video of `ratio`.
    pub fn width_limits(ratio: f64, visible: Rect) -> (f64, f64) {
        let ratio = ratio.max(0.1);
        let minimum = MINIMUM_SIZE.0.max(MINIMUM_SIZE.1 * ratio);
        let maximum = minimum.max((visible.width * MAXIMUM_WIDTH_SHARE).min((visible.height - 2. * MARGIN) * ratio));
        (minimum, maximum)
    }

    pub fn damped_width(width: f64, limits: (f64, f64)) -> f64 {
        if width < limits.0 {
            limits.0 - (limits.0 - width) * PINCH_GIVE
        } else if width > limits.1 {
            limits.1 + (width - limits.1) * PINCH_GIVE
        } else {
            width
        }
    }

    /// A window resized from `edges` by `delta`, keeping the video's shape, the opposite edges and the size limits.
    pub fn resized_frame(frame: Rect, edges: super::Edges, delta: (f64, f64), ratio: f64, visible: Rect) -> Rect {
        let ratio = ratio.max(0.1);
        let width_change = if edges.left() {
            -delta.0
        } else if edges.right() {
            delta.0
        } else {
            0.
        };
        let height_change = if edges.top() {
            -delta.1
        } else if edges.bottom() {
            delta.1
        } else {
            0.
        };
        // A corner follows whichever side moved more; an edge follows its own.
        let width = if !edges.left() && !edges.right() {
            frame.width + height_change * ratio
        } else if !edges.top() && !edges.bottom() {
            frame.width + width_change
        } else {
            frame.width + width_change.max(height_change * ratio)
        };
        let limits = width_limits(ratio, visible);
        let new_width = width.clamp(limits.0, limits.1).round();
        let new_height = (new_width / ratio).round();
        Rect {
            x: if edges.left() { frame.right() - new_width } else { frame.x },
            y: if edges.top() { frame.bottom() - new_height } else { frame.y },
            width: new_width,
            height: new_height,
        }
    }
}

/// A rectangle in points from the primary screen's top left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn from_frame(frame: Frame) -> Self {
        Self { x: frame.0, y: frame.1, width: frame.2, height: frame.3 }
    }

    fn frame(self) -> Frame {
        (self.x, self.y, self.width, self.height)
    }

    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn inset(self, by: f64) -> Self {
        Self { x: self.x + by, y: self.y + by, width: self.width - 2. * by, height: self.height - 2. * by }
    }

    /// Where `point` lies in the rectangle, as shares of its size.
    fn anchor(self, point: (f64, f64)) -> (f64, f64) {
        (
            ((point.0 - self.x) / self.width.max(1.)).clamp(0., 1.),
            ((point.1 - self.y) / self.height.max(1.)).clamp(0., 1.),
        )
    }

    /// A window `width` wide with `anchor` of it at `point`.
    fn around(width: f64, ratio: f64, anchor: (f64, f64), point: (f64, f64)) -> Self {
        let height = width / ratio.max(0.1);
        Self { x: point.0 - anchor.0 * width, y: point.1 - anchor.1 * height, width, height }
    }
}

/// The edges a resize moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges(u8);

impl Edges {
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const TOP: u8 = 4;
    const BOTTOM: u8 = 8;

    fn left(self) -> bool {
        self.0 & Self::LEFT != 0
    }

    fn right(self) -> bool {
        self.0 & Self::RIGHT != 0
    }

    fn top(self) -> bool {
        self.0 & Self::TOP != 0
    }

    fn bottom(self) -> bool {
        self.0 & Self::BOTTOM != 0
    }

    fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The edges under `position` in a window of `size`.
    fn at(position: Point<Pixels>, size: gpui::Size<Pixels>) -> Self {
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let mut edges = 0;
        if x < RESIZE_BAND {
            edges |= Self::LEFT;
        } else if x > width - RESIZE_BAND {
            edges |= Self::RIGHT;
        }
        if y < RESIZE_BAND {
            edges |= Self::TOP;
        } else if y > height - RESIZE_BAND {
            edges |= Self::BOTTOM;
        }
        Self(edges)
    }

    fn cursor(self) -> CursorStyle {
        match (self.top(), self.bottom(), self.left(), self.right()) {
            (true, _, true, _) | (_, true, _, true) => CursorStyle::ResizeUpLeftDownRight,
            (true, _, _, true) | (_, true, true, _) => CursorStyle::ResizeUpRightDownLeft,
            (true, _, _, _) | (_, true, _, _) => CursorStyle::ResizeUpDown,
            _ => CursorStyle::ResizeLeftRight,
        }
    }
}

/// `1:30:46 / 3:59:59`, or minutes and seconds under an hour.
fn time_text(position: f64, duration: f64) -> String {
    let hours = duration >= 3600.;
    format!("{} / {}", clock(position, hours), clock(duration, hours))
}

fn clock(seconds: f64, hours: bool) -> String {
    let total = seconds.max(0.).floor() as u64;
    if hours {
        format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// The site as the bar shows it: its host without `www.`.
fn display_host(source_title: &str) -> String {
    use openarc_core::web::display::{host_display_string, url_host};

    let title = source_title.trim();
    host_display_string(url_host(title).unwrap_or_else(|| title.to_owned()))
}

/// The video windows with controls, by the engine window's address.
#[derive(Default)]
struct Overlays(HashMap<usize, WindowHandle<PipOverlay>>);

impl Global for Overlays {}

/// Starts putting the controls over every video window the engine opens. Once, at launch.
pub fn start(cx: &mut App) {
    let (sender, receiver) = async_channel::unbounded::<(usize, State)>();
    native::observe(move |window, state| {
        sender.try_send((window, state)).ok();
    });
    cx.set_global(Overlays::default());
    cx.spawn(async move |cx| {
        while let Ok((window, state)) = receiver.recv().await {
            cx.update(|cx| changed(window, state, cx));
        }
    })
    .detach();
}

/// Each shown video window with controls, for the control file: the site's host, playing or paused, and whether
/// the controls are attached over it, as `<host> <playing|paused> <attached|detached>`. The engine keeps a window it
/// hid for the page's next Picture in Picture; such a window is left out.
pub fn describe(cx: &App) -> Vec<String> {
    let Some(overlays) = cx.try_global::<Overlays>() else { return Vec::new() };
    overlays
        .0
        .values()
        .filter_map(|handle| {
            handle
                .read_with(cx, |overlay, _| {
                    if !overlay.state.visible {
                        return None;
                    }
                    Some(format!(
                        "{} {} {}",
                        display_host(&overlay.state.source_title),
                        if overlay.state.playing { "playing" } else { "paused" },
                        if overlay.attached { "attached" } else { "detached" }
                    ))
                })
                .ok()
                .flatten()
        })
        .collect()
}

/// A press on a key of the newest video window's controls, for the control file: `command` as the keys send it
/// (`playPause`, `seekBy` with a value, `backToTab`, `minimize`, `close`…). Whether a window took it.
pub fn press(command: &str, value: Option<f64>, cx: &mut App) -> bool {
    let Some(handle) = cx
        .try_global::<Overlays>()
        .and_then(|overlays| overlays.0.iter().max_by_key(|(video, _)| **video).map(|(_, handle)| *handle))
    else {
        return false;
    };
    handle.update(cx, |overlay, _, _| overlay.send(command, value)).is_ok()
}

/// The newest video window's frame (x, y, width, height), for the control file.
pub fn newest_frame(cx: &App) -> Option<Frame> {
    let video = *cx.try_global::<Overlays>()?.0.keys().max()?;
    native::frames(video).map(|(frame, _)| frame)
}

/// Moves the newest video window by `dx`, `dy` as a drag let go there does, kept inside its screen (the control
/// file's `pip-move`). Whether a window moved.
pub fn move_newest(dx: f64, dy: f64, cx: &mut App) -> bool {
    let Some(video) = cx.try_global::<Overlays>().and_then(|overlays| overlays.0.keys().max().copied()) else {
        return false;
    };
    let Some((frame, visible)) = native::frames(video) else { return false };
    let (frame, visible) = (Rect::from_frame(frame), Rect::from_frame(visible));
    let (x, y) = snapping::origin((frame.x + dx, frame.y + dy), (frame.width, frame.height), visible, false);
    native::set_frame(video, Rect { x, y, ..frame }.frame(), false);
    true
}

/// Chromium can keep a hidden video window for reuse. Its separate GPUI window would keep the
/// application running after the browser closes. A visible video's own prompt only borrows the controls' place.
fn needs_overlay(state: &State, existing: bool) -> bool {
    state.visible && !state.closed && (existing || !state.prompt_shown)
}

fn is_call(state: &State) -> bool {
    state.microphone || state.camera || state.hang_up
}

fn can_seek(state: &State) -> bool {
    !state.live && state.duration > 0. && !is_call(state)
}

// A site's name can stay in the top bar on its own. A permission prompt,
// on the other hand, takes the place of the whole controls window.
fn playing_with_controls(state: &State, controls_shown: bool) -> bool {
    controls_shown && state.visible && !state.prompt_shown && state.playing && !state.ended
}

fn needs_clock(state: &State, controls_shown: bool) -> bool {
    playing_with_controls(state, controls_shown) && can_seek(state) && state.rate > 0.
}

fn changed(video: usize, state: State, cx: &mut App) {
    let existing = cx.global::<Overlays>().0.get(&video).copied();
    if !needs_overlay(&state, existing.is_some()) {
        cx.global_mut::<Overlays>().0.remove(&video);
        if let Some(handle) = existing {
            handle
                .update(cx, |overlay, window, cx| {
                    overlay.motion = None;
                    if let Some(view) = overlay_view(window) {
                        // SAFETY: the overlay's own live window, on the main thread.
                        unsafe { native::detach(video, view, true) };
                    }
                    let _ = cx;
                    window.remove_window();
                })
                .ok();
        }
        return;
    }
    if let Some(handle) = existing {
        handle.update(cx, |overlay, window, cx| overlay.set_state(state, window, cx)).ok();
        return;
    }
    let Some((frame, _)) = native::frames(video) else { return };
    let frame = Rect::from_frame(frame);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(Bounds::new(
            point(px(frame.x as f32), px(frame.y as f32)),
            gpui::size(px(frame.width as f32), px(frame.height as f32)),
        ))),
        titlebar: None,
        kind: gpui::WindowKind::PopUp,
        focus: false,
        // macOS shows it as the video window's child once attached; Windows and Linux at once, where it opens over
        // the video window.
        show: cfg!(not(target_os = "macos")),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        ..gpui::WindowOptions::default()
    };
    let opened = cx.open_window_sync(options, move |_, cx| cx.new(|_| PipOverlay::new(video)));
    let Ok(handle) = opened else { return };
    cx.global_mut::<Overlays>().0.insert(video, handle);
    // Windows and Linux: no child windows move along with the video window, so the controls follow it each frame,
    // from outside any update of their window (moving a window sends it messages at once).
    #[cfg(not(target_os = "macos"))]
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            // The engine may have reused the same video id for a new overlay between frames.
            let current = cx.update(|cx| {
                cx.global::<Overlays>().0.get(&video).is_some_and(|live| live.window_id() == handle.window_id())
            });
            if !current || !native::follow(video) {
                break;
            }
        }
    })
    .detach();
    // The engine hides its own controls for good.
    native::send(video, "attach", None);
    handle.update(cx, |overlay, window, cx| overlay.set_state(state, window, cx)).ok();
}

/// A press on the video itself: a drag moves the window, a press on its edge resizes it.
struct Press {
    start: (f64, f64),
    dragging: bool,
    edges: Edges,
}

/// What a move or resize started from.
#[derive(Default)]
struct Gesture {
    frame: Rect,
    mouse: (f64, f64),
    samples: Vec<(f64, (f64, f64))>,
    /// Where in the window a pinch or a Command-scroll holds still, as shares of its size.
    anchor: (f64, f64),
    past_limit: bool,
}

/// The controls over one video window.
pub struct PipOverlay {
    video: usize,
    state: State,
    /// When the state arrived, for where playback is now.
    received: Instant,
    attached: bool,
    controls_shown: bool,
    controls: Animated,
    top: Animated,
    pointer_inside: bool,
    /// The window changed size under a resize with the pointer in it: as AppKit's tracking area, made again for the
    /// new size while the button was down, the pointer leaving goes unnoticed until it comes back in.
    exit_unseen: bool,
    mouse: Point<Pixels>,
    press: Option<Press>,
    gesture: Gesture,
    pinch_scale: f64,
    scrolling: Option<(f64, f64)>,
    last_scroll_resize: Option<Instant>,
    motion: Option<Task<()>>,
    idle_hide: Option<Task<()>>,
    clock: Option<Task<()>>,
    progress_drag: Option<f64>,
    volume_drag: bool,
    last_seek: Option<Instant>,
    /// The visible controls' places, from the last layout: a press there is theirs.
    control_rects: Vec<Bounds<Pixels>>,
    /// X11's visible shapes and corner radii are separate from hit testing. The clock is not a button.
    #[cfg(target_os = "linux")]
    shapes: Option<Vec<(Bounds<Pixels>, f32)>>,
    /// The keys' places, from the last layout, by id.
    key_rects: Vec<(&'static str, Bounds<Pixels>)>,
    /// The key the left button went down on, and its place: it shows pressed while the pointer stays on it.
    pressed_key: Option<(&'static str, Bounds<Pixels>)>,
    /// Each key's size against its own, which a press shrinks.
    key_scales: HashMap<&'static str, Animated>,
    progress_rect: Option<Bounds<Pixels>>,
    volume_rect: Option<Bounds<Pixels>>,
    epoch: Instant,
}

impl PipOverlay {
    fn new(video: usize) -> Self {
        Self {
            video,
            state: State { playback_controls: true, ..State::default() },
            received: Instant::now(),
            attached: false,
            controls_shown: false,
            controls: Animated::new(0.),
            top: Animated::new(0.),
            pointer_inside: false,
            exit_unseen: false,
            mouse: point(px(-1.), px(-1.)),
            press: None,
            gesture: Gesture::default(),
            pinch_scale: 1.,
            scrolling: None,
            last_scroll_resize: None,
            motion: None,
            idle_hide: None,
            clock: None,
            progress_drag: None,
            volume_drag: false,
            last_seek: None,
            control_rects: Vec::new(),
            #[cfg(target_os = "linux")]
            // Query the X server once per overlay. Composited windows never need a shape.
            shapes: (!openarc_native::x11_compositing()).then(Vec::new),
            key_rects: Vec::new(),
            pressed_key: None,
            key_scales: HashMap::new(),
            progress_rect: None,
            volume_rect: None,
            epoch: Instant::now(),
        }
    }

    fn seconds(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// Where playback is now, carried on from the last report.
    fn position(&self) -> f64 {
        if !can_seek(&self.state) {
            return 0.;
        }
        let elapsed = if self.state.playing {
            (self.received.elapsed().as_secs_f64() + self.state.position_age) * self.state.rate.max(0.)
        } else {
            0.
        };
        (self.state.position + elapsed).clamp(0., self.state.duration)
    }

    fn ratio(&self) -> f64 {
        let (width, height) = self.state.natural_size;
        if width > 0. && height > 0. {
            return width / height;
        }
        native::frames(self.video).map_or(16. / 9., |(frame, _)| frame.2 / frame.3.max(1.))
    }

    fn set_state(&mut self, state: State, window: &mut Window, cx: &mut Context<Self>) {
        let appeared = state.visible && !self.state.visible;
        let was_attached = self.attached;
        self.state = state;
        self.received = Instant::now();
        // The engine's own prompt is in the window: the controls step aside for it.
        let shows = self.state.visible && !self.state.prompt_shown;
        if let Some(view) = overlay_view(window) {
            if shows {
                // SAFETY: the overlay's own live window, on the main thread.
                unsafe { native::attach(self.video, view) };
            } else if self.attached {
                // SAFETY: as above.
                unsafe { native::detach(self.video, view, false) };
            }
        }
        self.attached = shows;
        if appeared {
            self.show_controls_briefly(cx);
            native::send(self.video, "refresh", None);
        }
        if !playing_with_controls(&self.state, self.controls_shown) {
            self.idle_hide = None;
        } else if self.idle_hide.is_none() {
            // Resuming playback or dismissing a prompt can leave the mouse stationary.
            self.schedule_idle_hide(cx);
        }
        self.update_clock(cx);
        self.apply_visibility(false);
        if self.attached || was_attached {
            cx.notify();
        }
    }

    fn send(&mut self, command: &str, value: Option<f64>) {
        let exit = match command {
            "backToTab" => Some(Exit::BackToTab),
            "minimize" => Some(Exit::Minimize),
            "close" => Some(Exit::Close),
            _ => None,
        };
        if let Some(exit) = exit {
            crate::media::record_picture_in_picture_exit(exit);
        }
        native::send(self.video, command, value);
    }

    // Visibility

    fn show_controls_briefly(&mut self, cx: &mut Context<Self>) {
        self.set_controls_shown(true, cx);
        self.schedule_idle_hide(cx);
    }

    fn pointer_moved(&mut self, cx: &mut Context<Self>) {
        self.set_controls_shown(true, cx);
        self.schedule_idle_hide(cx);
    }

    fn pointer_over_control(&self) -> bool {
        self.pointer_inside
            && self
                .control_rects
                .iter()
                .chain(self.progress_rect.iter())
                .chain(self.volume_rect.iter())
                .any(|rect| rect.contains(&self.mouse))
    }

    fn schedule_idle_hide(&mut self, cx: &mut Context<Self>) {
        if !playing_with_controls(&self.state, self.controls_shown) {
            return;
        }
        self.idle_hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE_HIDE).await;
            this.update(cx, |this, cx| {
                this.idle_hide = None;
                if !this.state.playing
                    || this.press.as_ref().is_some_and(|press| press.dragging || !press.edges.is_empty())
                    || this.progress_drag.is_some()
                    || this.volume_drag
                    || this.pointer_over_control()
                {
                    return;
                }
                this.set_controls_shown(false, cx);
                if this.pointer_inside {
                    native::hide_cursor();
                }
            })
            .ok();
        }));
    }

    fn set_controls_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown == self.controls_shown {
            return;
        }
        self.controls_shown = shown;
        if !shown {
            self.idle_hide = None;
        }
        self.update_clock(cx);
        self.apply_visibility(true);
        cx.notify();
    }

    fn apply_visibility(&mut self, animated: bool) {
        let prompt = self.state.prompt_shown;
        let controls = if self.controls_shown && !prompt { 1. } else { 0. };
        let top = if (self.controls_shown || self.state.title_required) && !prompt { 1. } else { 0. };
        if animated {
            self.controls.set(controls, FADE);
            self.top.set(top, FADE);
        } else {
            if prompt || self.controls.target() != controls {
                self.controls.jump(controls);
            }
            if prompt || self.top.target() != top {
                self.top.jump(top);
            }
        }
    }

    /// The time ticks four times a second while the controls show an advancing seekable video.
    fn update_clock(&mut self, cx: &mut Context<Self>) {
        if !needs_clock(&self.state, self.controls_shown) {
            self.clock = None;
            return;
        }
        if self.clock.is_some() {
            return;
        }
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
    }

    // Playback

    fn toggle_play(&mut self) {
        if self.state.ended {
            self.send("seekTo", Some(0.));
        }
        self.send("playPause", None);
    }

    fn seek_by(&mut self, seconds: f64) {
        if can_seek(&self.state) {
            self.send("seekBy", Some(seconds));
        }
    }

    fn progress_changed(&mut self, value: f64, ended: bool) {
        if !can_seek(&self.state) {
            return;
        }
        self.progress_drag = (!ended).then_some(value);
        // Seeking on every step of a drag would flood the page; it goes on release and at most ten times a second
        // along the way.
        if !ended && self.last_seek.is_some_and(|last| last.elapsed() < Duration::from_millis(100)) {
            return;
        }
        self.last_seek = Some(Instant::now());
        let seconds = value * self.state.duration;
        self.send("seekTo", Some(seconds));
        if ended {
            // Until the engine reports the new place, the bar stays where it was let go.
            self.state.position = seconds;
            self.state.position_age = 0.;
            self.received = Instant::now();
        }
    }

    // Moving and resizing

    fn visible_frame(&self) -> Option<(Rect, Rect)> {
        native::frames(self.video).map(|(frame, visible)| (Rect::from_frame(frame), Rect::from_frame(visible)))
    }

    fn set_frame(&self, frame: Rect, animate: bool) {
        native::set_frame(self.video, frame.frame(), animate);
    }

    fn drag_began(&mut self, mouse: (f64, f64), time: f64) {
        self.motion = None;
        let Some((frame, _)) = self.visible_frame() else { return };
        self.gesture.frame = frame;
        self.gesture.mouse = mouse;
        self.gesture.samples = vec![(time, mouse)];
    }

    fn drag_moved(&mut self, mouse: (f64, f64), time: f64) {
        let Some((frame, visible)) = self.visible_frame() else { return };
        let origin = (
            self.gesture.frame.x + mouse.0 - self.gesture.mouse.0,
            self.gesture.frame.y + mouse.1 - self.gesture.mouse.1,
        );
        let (x, y) = snapping::origin(origin, (frame.width, frame.height), visible, true);
        self.set_frame(Rect { x, y, ..frame }, false);
        self.gesture.samples.push((time, mouse));
        self.gesture.samples.retain(|(at, _)| time - at <= snapping::VELOCITY_WINDOW);
    }

    fn drag_ended(&mut self, mouse: (f64, f64), time: f64, cx: &mut Context<Self>) {
        self.gesture.samples.push((time, mouse));
        self.gesture.samples.retain(|(at, _)| time - at <= snapping::VELOCITY_WINDOW);
        let Some((frame, visible)) = self.visible_frame() else { return };
        let velocity = snapping::velocity(&self.gesture.samples);
        let reduce_motion = super::motion::reduce_motion();
        let target = snapping::resting_origin(frame, velocity, visible, reduce_motion);
        if target == (frame.x, frame.y) {
            return;
        }
        if reduce_motion {
            self.set_frame(Rect { x: target.0, y: target.1, ..frame }, false);
            return;
        }
        self.throw(frame, target, velocity, cx);
    }

    /// Carries a let-go window to where it rests on a spring (response 0.9, damping 0.9) that starts at the speed of
    /// the throw.
    fn throw(&mut self, frame: Rect, target: (f64, f64), velocity: (f64, f64), cx: &mut Context<Self>) {
        const RESPONSE: f64 = 0.9;
        const DAMPING: f64 = 0.9;
        let omega = 2. * std::f64::consts::PI / RESPONSE;
        let stiffness = omega * omega;
        let friction = 2. * DAMPING * omega;
        let video = self.video;
        self.motion = Some(cx.spawn(async move |this, cx| {
            let (mut position, mut speed) = ((frame.x, frame.y), velocity);
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_secs_f64(1. / 120.)).await;
                let now = Instant::now();
                let mut remaining = now.duration_since(last).as_secs_f64().min(1. / 20.);
                last = now;
                // Small steps keep the spring stable at any frame rate.
                while remaining > 0. {
                    let step = remaining.min(1. / 240.);
                    remaining -= step;
                    speed.0 += (-stiffness * (position.0 - target.0) - friction * speed.0) * step;
                    speed.1 += (-stiffness * (position.1 - target.1) - friction * speed.1) * step;
                    position.0 += speed.0 * step;
                    position.1 += speed.1 * step;
                }
                let settled = (position.0 - target.0).hypot(position.1 - target.1) < 0.5 && speed.0.hypot(speed.1) < 8.;
                let at = if settled { target } else { (position.0.round(), position.1.round()) };
                let Some((current, _)) = native::frames(video) else { break };
                native::set_frame(video, (at.0, at.1, current.2, current.3), false);
                if settled {
                    this.update(cx, |this, _| this.motion = None).ok();
                    break;
                }
            }
        }));
    }

    fn resize(&mut self, edges: Edges, mouse: (f64, f64)) {
        let Some((_, visible)) = self.visible_frame() else { return };
        let start = self.gesture.frame;
        let (width, height) = self.state.natural_size;
        let ratio = if width > 0. && height > 0. { width / height } else { start.width / start.height.max(1.) };
        let delta = (mouse.0 - self.gesture.mouse.0, mouse.1 - self.gesture.mouse.1);
        self.set_frame(snapping::resized_frame(start, edges, delta, ratio, visible), false);
    }

    /// A pinch scales the window around the pointer; past its smallest or largest size it gives way a little, with a
    /// tap, and settles back when the fingers lift.
    fn pinch(&mut self, phase: gpui::TouchPhase, scale: f64, at: (f64, f64)) {
        let Some((frame, visible)) = self.visible_frame() else { return };
        let ratio = self.ratio();
        match phase {
            gpui::TouchPhase::Started => {
                self.motion = None;
                self.gesture.frame = frame;
                self.gesture.anchor = frame.anchor(at);
                self.gesture.past_limit = false;
            }
            gpui::TouchPhase::Moved => {
                let limits = snapping::width_limits(ratio, visible);
                let wanted = self.gesture.frame.width * scale;
                let past = wanted < limits.0 || wanted > limits.1;
                if past && !self.gesture.past_limit {
                    openarc_native::haptic_alignment();
                }
                self.gesture.past_limit = past;
                let width = snapping::damped_width(wanted, limits);
                self.set_frame(Rect::around(width, ratio, self.gesture.anchor, at), false);
            }
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                let limits = snapping::width_limits(ratio, visible);
                let width = frame.width.clamp(limits.0, limits.1).round();
                let mut settled = Rect::around(width, ratio, self.gesture.anchor, at);
                (settled.x, settled.y) =
                    snapping::origin((settled.x, settled.y), (settled.width, settled.height), visible, false);
                if settled != frame {
                    self.set_frame(settled, !super::motion::reduce_motion());
                }
            }
        }
    }

    /// Two fingers move the window and can throw it into a corner, as a drag does; Command with a scroll resizes it
    /// a step at a time around the pointer.
    fn scroll(&mut self, event: &gpui::ScrollEvent, at: (f64, f64), cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(16.));
        let (dx, dy) = (f32::from(delta.x) as f64, f32::from(delta.y) as f64);
        if event.modifiers.secondary(cx) {
            if dy == 0. || self.last_scroll_resize.is_some_and(|last| last.elapsed() < Duration::from_millis(50)) {
                return;
            }
            self.last_scroll_resize = Some(Instant::now());
            self.motion = None;
            let Some((frame, visible)) = self.visible_frame() else { return };
            let ratio = self.ratio();
            let limits = snapping::width_limits(ratio, visible);
            let width = (frame.width * if dy > 0. { 1.1 } else { 0.9 }).clamp(limits.0, limits.1);
            let mut resized = Rect::around(width.round(), ratio, frame.anchor(at), at);
            (resized.x, resized.y) =
                snapping::origin((resized.x, resized.y), (resized.width, resized.height), visible, false);
            self.set_frame(resized, false);
            return;
        }
        if !event.delta.precise() {
            return;
        }
        // The window follows the fingers, whichever way scrolling is set.
        let sign = if openarc_native::defaults_bool("com.apple.swipescrolldirection", true) { 1. } else { -1. };
        let time = self.seconds();
        match event.touch_phase {
            gpui::TouchPhase::Started => {
                self.drag_began((0., 0.), time);
                self.scrolling = Some((sign * dx, sign * dy));
                self.drag_moved((sign * dx, sign * dy), time);
                native::hide_cursor();
            }
            gpui::TouchPhase::Moved => {
                // Momentum after the fingers lift comes with no gesture under way: the throw is already going.
                let Some(offset) = self.scrolling.as_mut() else { return };
                offset.0 += sign * dx;
                offset.1 += sign * dy;
                let offset = *offset;
                self.drag_moved(offset, time);
            }
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                if let Some(offset) = self.scrolling.take() {
                    self.drag_ended(offset, time, cx);
                }
            }
        }
    }

    /// Shows a key pressed or let go, shrinking or growing back.
    fn set_key_pressed(&mut self, id: &'static str, pressed: bool, cx: &mut Context<Self>) {
        let scale = self.key_scales.entry(id).or_insert_with(|| Animated::new(1.));
        let target = if pressed { PRESSED_SCALE } else { 1. };
        if scale.target() != target {
            if crate::ui::motion::reduce_motion() {
                scale.jump(target);
            } else {
                scale.set(target, PRESS);
            }
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&(id, rect)) = self.key_rects.iter().find(|(_, rect)| rect.contains(&event.position)) {
            self.pressed_key = Some((id, rect));
            self.set_key_pressed(id, true, cx);
        }
        if let Some(rect) = self.progress_rect.filter(|rect| rect.contains(&event.position)) {
            self.progress_changed(slider_value(rect, event.position.x), false);
            cx.notify();
            return;
        }
        if let Some(rect) = self.volume_rect.filter(|rect| rect.contains(&event.position)) {
            self.volume_drag = true;
            self.send("setVolume", Some(slider_value(rect, event.position.x)));
            cx.notify();
            return;
        }
        if self.control_rects.iter().any(|rect| rect.contains(&event.position)) {
            return;
        }
        // A click shows the controls, as a move of the pointer does.
        self.pointer_moved(cx);
        let start = native::mouse_location();
        let edges = Edges::at(event.position, window.viewport_size());
        self.press = Some(Press { start, dragging: false, edges });
        if !edges.is_empty() {
            self.motion = None;
            if let Some((frame, _)) = self.visible_frame() {
                self.gesture.frame = frame;
                self.gesture.mouse = start;
            }
        }
    }

    fn mouse_moved(&mut self, event: &gpui::MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.mouse = event.position;
        // A pressed key lets go while the pointer is off it, and presses again when it comes back.
        if let Some((id, rect)) = self.pressed_key {
            let inside = event.pressed_button == Some(MouseButton::Left) && rect.contains(&event.position);
            self.set_key_pressed(id, inside, cx);
        }
        if event.pressed_button == Some(MouseButton::Left) {
            if let Some(rect) = self.progress_rect.filter(|_| self.progress_drag.is_some()) {
                self.progress_changed(slider_value(rect, event.position.x), false);
                cx.notify();
                return;
            }
            if let Some(rect) = self.volume_rect.filter(|_| self.volume_drag) {
                self.send("setVolume", Some(slider_value(rect, event.position.x)));
                cx.notify();
                return;
            }
            let mouse = native::mouse_location();
            let time = self.seconds();
            if let Some(press) = self.press.as_mut() {
                if !press.edges.is_empty() {
                    let edges = press.edges;
                    self.resize(edges, mouse);
                    sync_size(window, cx);
                    return;
                }
                if !press.dragging {
                    if (mouse.0 - press.start.0).hypot(mouse.1 - press.start.1) <= 3. {
                        return;
                    }
                    press.dragging = true;
                    let start = press.start;
                    // The controls step aside while the window moves.
                    self.set_controls_shown(false, cx);
                    self.drag_began(start, time);
                }
                self.drag_moved(mouse, time);
                return;
            }
        }
        // The window is the first responder of its panel and hears every move while that is key; AppKit's
        // overlay hears only those inside its tracking area, and a move out is the pointer leaving.
        let viewport = window.viewport_size();
        if !Bounds::new(point(px(0.), px(0.)), viewport).contains(&event.position) {
            if self.pointer_inside {
                self.pointer_left(cx);
            }
            return;
        }
        self.exit_unseen = false;
        self.pointer_inside = true;
        self.pointer_moved(cx);
        cx.notify();
    }

    fn mouse_up(&mut self, event: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.pressed_key.take() {
            self.set_key_pressed(id, false, cx);
        }
        if self.progress_drag.is_some() {
            if let Some(rect) = self.progress_rect {
                self.progress_changed(slider_value(rect, event.position.x), true);
            }
            self.progress_drag = None;
            self.finish_control_drag(event.position, window, cx);
            cx.notify();
            return;
        }
        if self.volume_drag {
            self.volume_drag = false;
            self.finish_control_drag(event.position, window, cx);
            cx.notify();
            return;
        }
        let Some(press) = self.press.take() else { return };
        if !press.edges.is_empty() {
            self.resize(press.edges, native::mouse_location());
            sync_size(window, cx);
            let resized = self.visible_frame().is_some_and(|(frame, _)| {
                (frame.width, frame.height) != (self.gesture.frame.width, self.gesture.frame.height)
            });
            self.exit_unseen = resized && self.pointer_inside;
            self.schedule_idle_hide(cx);
            return;
        }
        if press.dragging {
            let time = self.seconds();
            self.drag_ended(native::mouse_location(), time, cx);
            self.pointer_moved(cx);
            return;
        }
        // A double click on the video goes back to the tab.
        if event.click_count == 2 {
            self.send("backToTab", None);
        }
    }

    /// Whether the pointer is over the window now. GPUI works hover out again each frame from where the pointer last
    /// moved in the window, which a pointer gone out of it without a move there leaves inside: AppKit's tracking area
    /// goes by the pointer itself.
    fn pointer_within(&self) -> bool {
        let (x, y) = native::mouse_location();
        native::frames(self.video)
            .is_some_and(|(frame, _)| x >= frame.0 && x < frame.0 + frame.2 && y >= frame.1 && y < frame.1 + frame.3)
    }

    fn finish_control_drag(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if !self.pointer_inside || !Bounds::new(point(px(0.), px(0.)), window.viewport_size()).contains(&position) {
            self.pointer_inside = false;
            self.mouse = point(px(-1.), px(-1.));
            self.set_controls_shown(false, cx);
        } else {
            self.schedule_idle_hide(cx);
        }
    }

    fn pointer_left(&mut self, cx: &mut Context<Self>) {
        self.pointer_inside = false;
        self.mouse = point(px(-1.), px(-1.));
        if self.exit_unseen {
            return;
        }
        if self.press.as_ref().is_some_and(|press| press.dragging) || self.progress_drag.is_some() || self.volume_drag {
            return;
        }
        self.set_controls_shown(false, cx);
        cx.notify();
    }
}

/// The controls' window follows the video window's size, and a size changed from inside the shell's own event handling
/// reaches GPUI's resize notice while the window is busy, which drops it: the window takes its size again, so the
/// controls lay out for it on the next frame, as AppKit's lay out as their view resizes.
fn sync_size(window: &mut Window, cx: &mut App) {
    if window.viewport_size() != window.bounds().size {
        window.bounds_changed(cx);
    }
}

/// A slider's value under `x`: its track runs 4 pt in from each end.
fn slider_value(rect: Bounds<Pixels>, x: Pixels) -> f64 {
    let width = (f32::from(rect.size.width) - 8.).max(1.);
    ((f32::from(x - rect.origin.x) - 4.) / width).clamp(0., 1.) as f64
}

/// A control's look.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    /// A rounded key in the top bar, or a spelled-out one.
    Bar,
    /// A round key: play, pause and the call's controls.
    Round { size: f32, point_size: f32 },
    /// An icon without a key.
    Plain { size: f32, point_size: f32 },
}

impl Style {
    fn point_size(self) -> f32 {
        match self {
            Style::Bar => 13.,
            Style::Round { point_size, .. } | Style::Plain { point_size, .. } => point_size,
        }
    }

    /// The key's fill at rest and hovered or pressed, white at these alphas.
    fn alphas(self) -> (f32, f32) {
        match self {
            Style::Bar => (0.1, 0.15),
            Style::Round { .. } => (0.18, 0.25),
            Style::Plain { .. } => (0., 0.12),
        }
    }
}

/// One control to draw.
struct Key {
    id: &'static str,
    symbol: &'static str,
    title: &'static str,
    style: Style,
    shows_title: bool,
    compact: bool,
    enabled: bool,
    /// A fill of its own instead of the white key (hang up's red).
    fill: Option<gpui::Rgba>,
    command: Command,
}

#[derive(Clone, Copy)]
enum Command {
    Send(&'static str),
    PlayPause,
    SeekBy(f64),
}

fn key_white(alpha: f32) -> gpui::Rgba {
    gpui::Rgba { r: 0.98, g: 0.984, b: 1., a: alpha }
}

fn white(alpha: f32) -> gpui::Rgba {
    gpui::Rgba { r: 1., g: 1., b: 1., a: alpha }
}

fn text_width(text: &str, size: f32, weight: FontWeight, window: &mut Window) -> f32 {
    measured_width(text, size, gpui::Font { weight, ..gpui::font(theme::ui_font_family()) }, window)
}

fn measured_width(text: &str, size: f32, font: gpui::Font, window: &mut Window) -> f32 {
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(SharedString::from(text.to_owned()), px(size), &[run], None).width)
}

impl Key {
    fn padding(&self) -> f32 {
        if self.compact { 8. } else { 10. }
    }

    fn size(&self, window: &mut Window) -> (f32, f32) {
        match self.style {
            Style::Bar if self.shows_title => {
                // A label's cell keeps 2 pt on each side of its text.
                let text = text_width(self.title, 12., FontWeight::MEDIUM, window) + 0.1 * self.title.len() as f32 + 4.;
                ((self.padding() + ICON_WIDTH + TITLE_GAP + text + self.padding()).ceil(), BAR_KEY)
            }
            Style::Bar => (BAR_KEY, BAR_KEY),
            Style::Round { size, .. } | Style::Plain { size, .. } => (size, size),
        }
    }
}

/// Reserve the site's name before optional button labels. Back loses its
/// label first, then Minimize and Close together, including in longer locales.
fn top_bar_widths(available: f32, [back, minimize, close]: [f32; 3]) -> [f32; 3] {
    if back + minimize + close <= available {
        [back, minimize, close]
    } else if BAR_KEY + minimize + close <= available {
        [BAR_KEY, minimize, close]
    } else {
        [BAR_KEY; 3]
    }
}

impl Render for PipOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let controls = self.controls.value();
        let top = self.top.value();
        if self.controls.is_running() || self.top.is_running() {
            window.request_animation_frame();
        }
        self.control_rects.clear();
        #[cfg(target_os = "linux")]
        if let Some(shapes) = &mut self.shapes {
            shapes.clear();
        }
        self.key_rects.clear();
        self.progress_rect = None;
        self.volume_rect = None;

        let mut root = div()
            .id("browser.picture-in-picture")
            .role(Role::Group)
            .aria_label(crate::ui::settings::strings::t("browser.context.picture_in_picture"))
            .size_full()
            .relative()
            .overflow_hidden()
            // A clear window lets clicks through; a trace of color keeps them on the controls.
            .bg(gpui::Rgba { r: 0., g: 0., b: 0., a: 0.01 })
            .font_family(theme::ui_font_family())
            .text_color(gpui::white());
        let edges = if self.press.is_none() { Edges::at(self.mouse, viewport) } else { Edges::default() };
        if self.pointer_inside && !edges.is_empty() {
            root = root.cursor(edges.cursor());
        }
        root = root
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    if !this.pointer_within() {
                        return;
                    }
                    this.exit_unseen = false;
                    this.pointer_inside = true;
                    this.pointer_moved(cx);
                } else {
                    this.pointer_left(cx);
                }
            }))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
                let at = native::mouse_location();
                this.scroll(event, at, cx);
                sync_size(window, cx);
            }))
            .on_pinch(cx.listener(|this, event: &gpui::PinchEvent, window, cx| {
                let at = native::mouse_location();
                match event.phase {
                    gpui::TouchPhase::Started => {
                        this.pinch_scale = 1. + event.delta as f64;
                        this.set_controls_shown(false, cx);
                        this.pinch(gpui::TouchPhase::Started, 1., at);
                        this.pinch(gpui::TouchPhase::Moved, this.pinch_scale, at);
                    }
                    gpui::TouchPhase::Moved => {
                        this.pinch_scale *= 1. + event.delta as f64;
                        this.pinch(gpui::TouchPhase::Moved, this.pinch_scale, at);
                    }
                    gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                        this.pinch(gpui::TouchPhase::Ended, this.pinch_scale, at);
                        this.pinch_scale = 1.;
                    }
                }
                sync_size(window, cx);
            }));

        // Presses, moves and releases anywhere in the window, after the controls under the pointer had theirs.
        let entity = cx.entity().downgrade();
        root = root.child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let down = entity.clone();
                    window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
                            down.update(cx, |this, cx| this.mouse_down(event, window, cx)).ok();
                        }
                    });
                    let moved = entity.clone();
                    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            moved.update(cx, |this, cx| this.mouse_moved(event, window, cx)).ok();
                        }
                    });
                    let up = entity.clone();
                    window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
                            up.update(cx, |this, cx| this.mouse_up(event, window, cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        );

        // The video dims under the controls.
        root = root.child(div().absolute().left_0().top_0().size_full().bg(gpui::Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.33 * controls,
        }));

        // Keep the required top bar legible over light videos once the full dim fades.
        if top > controls {
            let shadow = gpui::Rgba { r: 0., g: 0., b: 0., a: 0.65 * (top - controls) };
            root = root.child(div().absolute().left_0().top_0().w_full().h(px(72.)).bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(shadow, 0.4),
                gpui::linear_color_stop(gpui::transparent_black(), 1.),
            )));
        }

        // Faded controls stay laid out and take presses, as AppKit's stay in their window at no opacity: assistive
        // technology still lists and presses them.
        let bar = self.render_top_bar(width, window, cx);
        #[cfg(target_os = "linux")]
        let bar_shapes = self.shapes.as_ref().map_or(0, Vec::len);
        let mut layer = self.render_middle(width, height, window, cx);
        layer.extend(self.render_bottom(width, height, window, cx));
        #[cfg(target_os = "linux")]
        if let Some(shapes) = &mut self.shapes {
            if controls <= 0.01 {
                shapes.truncate(if top > 0.01 { bar_shapes } else { 0 });
            } else {
                shapes.extend(self.progress_rect.into_iter().chain(self.volume_rect).map(|r| (r, 5.)));
            }
            if crate::platform::x11_shape::clip(window, shapes) {
                // XShape cuts out the corners. Paint under the controls only, never over the whole video.
                root = root.children(shapes.iter().map(|(rect, _)| {
                    div()
                        .absolute()
                        .left(rect.origin.x)
                        .top(rect.origin.y)
                        .w(rect.size.width)
                        .h(rect.size.height)
                        .bg(gpui::rgb(0x252b34))
                }));
            }
        }
        root = root.child(div().absolute().left_0().top_0().size_full().opacity(top).children(bar));
        root.child(div().absolute().left_0().top_0().size_full().opacity(controls).children(layer))
    }
}

impl PipOverlay {
    fn render_key(&mut self, key: Key, origin: (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (width, height) = key.size(window);
        let rect = Bounds::new(point(px(origin.0), px(origin.1)), gpui::size(px(width), px(height)));
        self.control_rects.push(rect);
        self.key_rects.push((key.id, rect));
        let radius = match key.style {
            Style::Bar => 6.,
            _ => height / 2.,
        };
        // A press shrinks the key about its middle: its frame, corners, symbol and title.
        let scale = self.key_scales.get(key.id).map_or(1., Animated::value);
        if self.key_scales.get(key.id).is_some_and(Animated::is_running) {
            window.request_animation_frame();
        }
        #[cfg(target_os = "linux")]
        if let Some(shapes) = &mut self.shapes {
            // Without a compositor the opaque X11 backdrop must follow the painted key.
            shapes.push((Bounds::centered_at(rect.center(), rect.size.map(|v| v * scale)), radius * scale));
        }
        let frame = div()
            .absolute()
            .left(rect.origin.x)
            .top(rect.origin.y)
            .w(rect.size.width)
            .h(rect.size.height)
            .scale_content(scale);
        let (rest, active) = key.style.alphas();
        let (rest, hover, pressed) = match key.fill {
            Some(fill) => (fill, gpui::Rgba { a: 0.9, ..fill }, gpui::Rgba { a: 0.75, ..fill }),
            None => (key_white(rest), key_white(active), key_white(active)),
        };
        let icon = symbol(key.symbol, key.style.point_size(), Weight::Semibold);
        let icon_element =
            svg().path(icon.path.clone()).w(icon.size.width).h(icon.size.height).flex_none().text_color(gpui::white());
        let mut button = div()
            .id(key.id)
            .role(Role::Button)
            .accessibility_id(SharedString::from(format!("browser.picture-in-picture.{}", key.id)))
            .aria_label(key.title)
            .size_full()
            .rounded(px(radius))
            .bg(rest)
            .flex()
            .items_center();
        if key.shows_title {
            button = button
                .child(div().w(px(key.padding())).flex_none())
                .child(div().w(px(ICON_WIDTH)).flex().justify_center().flex_none().child(icon_element))
                .child(div().w(px(TITLE_GAP)).flex_none())
                .child(
                    div()
                        .pl(px(2.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(key.title),
                );
        } else {
            button = button.justify_center().child(icon_element);
        }
        if !key.enabled {
            return frame.child(button.opacity(0.4)).into_any_element();
        }
        let command = key.command;
        let run = move |this: &mut Self, cx: &mut Context<Self>| {
            match command {
                Command::Send(command) => this.send(command, None),
                Command::PlayPause => this.toggle_play(),
                Command::SeekBy(seconds) => this.seek_by(seconds),
            }
            cx.notify();
        };
        let entity = cx.entity().downgrade();
        frame
            .child(
                button
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
                    // A press from assistive technology works the key alone, as a button's does: no click goes through the
                    // window, so the pointer's idle timer is left as it was.
                    .on_a11y_action(gpui::accesskit::Action::Click, move |_, _, cx| {
                        entity.update(cx, |this, cx| run(this, cx)).ok();
                    }),
            )
            .into_any_element()
    }

    fn render_top_bar(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let compact = width < COMPACT_WIDTH;
        let inset = if compact { 12. } else { 16. };
        let gap = 8.;
        let bar = |id, symbol, title, shows_title, command| Key {
            id,
            symbol,
            title,
            style: Style::Bar,
            shows_title,
            compact,
            enabled: true,
            fill: None,
            command: Command::Send(command),
        };
        let mut close = bar("close", "xmark", ts("browser.picture_in_picture.close"), width >= LABELED_WIDTH, "close");
        let mut minimize =
            bar("minimize", "minus", ts("browser.picture_in_picture.minimize"), width >= LABELED_WIDTH, "minimize");
        // The site's name sits in the middle, between the buttons. When it does not fit, Back to Tab gives up its
        // title first: the arrow and the name go back too.
        let host = display_host(&self.state.source_title);
        let site_width = (8. + text_width(&host, 13., FontWeight::SEMIBOLD, window) + 4. + 8.).ceil();
        let mut back = bar(
            "back",
            "arrow.up.left",
            ts("browser.picture_in_picture.back_to_tab"),
            width >= LABELED_BACK_WIDTH,
            "backToTab",
        );
        let [back_width, minimize_width, close_width] = top_bar_widths(
            width - 2. * inset - 3. * gap - site_width,
            [back.size(window).0, minimize.size(window).0, close.size(window).0],
        );
        back.shows_title = back_width > BAR_KEY;
        minimize.shows_title = minimize_width > BAR_KEY;
        close.shows_title = close_width > BAR_KEY;
        let close_x = width - inset - close_width;
        let minimize_x = close_x - gap - minimize_width;
        let right = minimize_x - gap;
        let left = inset + back_width + gap;
        let shown_width = site_width.min((right - left).max(0.));
        let centered = (width - shown_width) / 2.;
        let site_x = centered.max(left).min(right - shown_width).round();
        let site_y = inset + (BAR_KEY - 24.) / 2.;

        let mut elements = vec![
            self.render_key(back, (inset, inset), window, cx),
            self.render_key(minimize, (minimize_x, inset), window, cx),
            self.render_key(close, (close_x, inset), window, cx),
        ];
        if shown_width >= 40. {
            let rect = Bounds::new(point(px(site_x), px(site_y)), gpui::size(px(shown_width), px(24.)));
            self.control_rects.push(rect);
            #[cfg(target_os = "linux")]
            if let Some(shapes) = &mut self.shapes {
                shapes.push((rect, 6.));
            }
            elements.push(
                div()
                    .id("site")
                    .role(Role::Button)
                    .accessibility_id("browser.picture-in-picture.site")
                    .aria_label(crate::ui::settings::strings::t("browser.picture_in_picture.back_to_tab"))
                    .absolute()
                    .left(px(site_x))
                    .top(px(site_y))
                    .w(px(shown_width))
                    .h(px(24.))
                    // 8 pt and the 2 pt a label's cell keeps on each side.
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|style| style.bg(white(0.12)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(host),
                    )
                    .on_click(cx.listener(|this, _, _, _| this.send("backToTab", None)))
                    .on_a11y_action(gpui::accesskit::Action::Click, {
                        let entity = cx.entity().downgrade();
                        move |_, _, cx| {
                            entity.update(cx, |this, _| this.send("backToTab", None)).ok();
                        }
                    })
                    .into_any_element(),
            );
        }
        elements
    }

    fn render_middle(
        &mut self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let center = (width / 2., height / 2.);
        let call = is_call(&self.state);
        let playback = !call && self.state.playback_controls;
        let sliding = self.progress_drag.is_some();
        let roomy = width >= 300.;
        // The middle grows with the window.
        let large = width >= 600.;
        let normal = width >= 400.;
        let seek_style =
            Style::Plain { size: if large { 48. } else { 36. }, point_size: if large { 28. } else { 20. } };
        let seek_offset = if large { 96. } else { 64. };
        let playing = self.state.playing && !self.state.ended;
        let state = &self.state;
        let key = |id, symbol, title, style, command| Key {
            id,
            symbol,
            title,
            style,
            shows_title: false,
            compact: false,
            enabled: true,
            fill: None,
            command,
        };
        let mut placed: Vec<(Key, f32)> = Vec::new();
        if playback && state.play_pause && !sliding {
            placed.push((
                key(
                    "play",
                    if state.ended {
                        "arrow.counterclockwise"
                    } else if playing {
                        "pause.fill"
                    } else {
                        "play.fill"
                    },
                    if playing { ts("browser.mini_player.pause") } else { ts("browser.mini_player.play") },
                    Style::Round {
                        size: if large {
                            75.
                        } else if normal {
                            50.
                        } else {
                            48.
                        },
                        point_size: if large { 32. } else { 22. },
                    },
                    Command::PlayPause,
                ),
                0.,
            ));
        }
        if playback && can_seek(&self.state) && !sliding {
            placed.push((
                key(
                    "replay",
                    "gobackward.10",
                    ts("browser.picture_in_picture.replay_10"),
                    seek_style,
                    Command::SeekBy(-10.),
                ),
                -seek_offset,
            ));
            placed.push((
                key(
                    "forward",
                    "goforward.10",
                    ts("browser.picture_in_picture.forward_10"),
                    seek_style,
                    Command::SeekBy(10.),
                ),
                seek_offset,
            ));
        }
        if playback && (state.previous_track || state.next_track) && roomy {
            let track = Style::Plain { size: 32., point_size: 15. };
            let mut previous = key(
                "previous",
                "backward.end.fill",
                ts("browser.mini_player.previous_track"),
                track,
                Command::Send("previousTrack"),
            );
            previous.enabled = state.previous_track;
            let mut next = key(
                "next",
                "forward.end.fill",
                ts("browser.mini_player.next_track"),
                track,
                Command::Send("nextTrack"),
            );
            next.enabled = state.next_track;
            placed.push((previous, -seek_offset - 52.));
            placed.push((next, seek_offset + 52.));
        }
        if call && state.hang_up {
            let mut hang_up = key(
                "hang-up",
                "phone.down.fill",
                ts("browser.picture_in_picture.leave_call"),
                Style::Round { size: 48., point_size: 20. },
                Command::Send("hangUp"),
            );
            hang_up.fill = Some(gpui::Rgba { r: 1., g: 59. / 255., b: 48. / 255., a: 1. });
            placed.push((hang_up, 0.));
        }
        if call && state.microphone {
            placed.push((
                key(
                    "microphone",
                    if state.microphone_muted { "mic.slash.fill" } else { "mic.fill" },
                    if state.microphone_muted {
                        ts("browser.mini_player.unmute_microphone")
                    } else {
                        ts("browser.mini_player.mute_microphone")
                    },
                    Style::Round { size: 40., point_size: 17. },
                    Command::Send("toggleMicrophone"),
                ),
                -64.,
            ));
        }
        if call && state.camera {
            placed.push((
                key(
                    "camera",
                    if state.camera_on { "video.fill" } else { "video.slash.fill" },
                    if state.camera_on {
                        ts("browser.mini_player.turn_off_camera")
                    } else {
                        ts("browser.mini_player.turn_on_camera")
                    },
                    Style::Round { size: 40., point_size: 17. },
                    Command::Send("toggleCamera"),
                ),
                64.,
            ));
        }
        placed
            .into_iter()
            .map(|(key, dx)| {
                let (w, h) = key.size(window);
                let origin = ((center.0 + dx - w / 2.).round(), (center.1 - h / 2.).round());
                self.render_key(key, origin, window, cx)
            })
            .collect()
    }

    fn render_bottom(
        &mut self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let inset = 12.;
        let row_height = 28.;
        let row_y = height - 8. - row_height;
        let call = is_call(&self.state);
        let mut elements = Vec::new();
        // Sound on the right: the speaker, and the level beside it when there is room.
        let volume = self.state.volume.unwrap_or(1.);
        let mute_x = width - inset + 6. - 28.;
        let volume_width = if width >= 340. { 64. } else { 0. };
        let mut right_edge = width - inset;
        if self.state.mute_control {
            let muted = self.state.muted || volume == 0.;
            let mute = Key {
                id: "mute",
                symbol: if muted {
                    "speaker.slash.fill"
                } else if volume < 0.5 {
                    "speaker.wave.1.fill"
                } else {
                    "speaker.wave.2.fill"
                },
                title: if self.state.muted {
                    ts("browser.picture_in_picture.unmute")
                } else {
                    ts("browser.picture_in_picture.mute")
                },
                style: Style::Plain { size: 28., point_size: 14. },
                shows_title: false,
                compact: false,
                enabled: true,
                fill: None,
                command: Command::Send("toggleMute"),
            };
            elements.push(self.render_key(mute, (mute_x, row_y), window, cx));
            right_edge = mute_x;
            if volume_width > 0. {
                let rect = Bounds::new(
                    point(px(mute_x - volume_width), px(row_y + (row_height - 20.) / 2.)),
                    gpui::size(px(volume_width), px(20.)),
                );
                self.volume_rect = Some(rect);
                right_edge = mute_x - volume_width;
                let value = if self.state.muted { 0. } else { volume };
                let active = self.volume_drag;
                elements.push(self.render_slider("volume", ts("browser.mini_player.volume"), rect, value, active));
            }
        }
        let can_seek = can_seek(&self.state);
        if !call && (can_seek || self.state.live) {
            let text = if self.state.live {
                "LIVE".to_owned()
            } else {
                let position = self.progress_drag.map_or_else(|| self.position(), |value| value * self.state.duration);
                time_text(position, self.state.duration)
            };
            let features = gpui::FontFeatures::new([(gpui::FontFeatureTag::expect_valid(*b"tnum"), 1)]);
            let available = (right_edge - inset - 8.).max(0.);
            #[cfg(target_os = "linux")]
            if let Some(shapes) = &mut self.shapes
                && available > 0.
            {
                let font = gpui::Font {
                    weight: FontWeight::MEDIUM,
                    features: features.clone(),
                    ..gpui::font(theme::ui_font_family())
                };
                let width = (measured_width(&text, 12., font, window).ceil() + 4.).min(available);
                let origin = point(px(inset - 4.), px(row_y + (row_height - 20.) / 2.));
                shapes.push((Bounds::new(origin, gpui::size(px(width + 8.), px(20.))), 6.));
            }
            elements.push(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(row_y + (row_height - 16.) / 2.))
                    .w(px(available))
                    .h(px(16.))
                    // A label's cell draws its text 2 pt in.
                    .pl(px(2.))
                    .line_height(px(16.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(features)
                    .text_color(white(0.92))
                    .child(text)
                    .into_any_element(),
            );
        }
        let progress =
            Bounds::new(point(px(inset - 4.), px(row_y - 18.)), gpui::size(px(width - 2. * inset + 8.), px(20.)));
        if !call && can_seek {
            self.progress_rect = Some(progress);
            let value = self.progress_drag.unwrap_or_else(|| self.position() / self.state.duration);
            let active = self.progress_drag.is_some();
            elements.push(self.render_slider(
                "progress",
                ts("browser.picture_in_picture.progress"),
                progress,
                value,
                active,
            ));
        }
        if self.state.skip_ad {
            let skip_y = (if call || !can_seek { row_y } else { row_y - 18. }) - 8. - 28.;
            let skip = Key {
                id: "skip-ad",
                symbol: "forward.fill",
                title: ts("browser.picture_in_picture.skip_ad"),
                style: Style::Bar,
                shows_title: false,
                compact: false,
                enabled: true,
                fill: None,
                command: Command::Send("skipAd"),
            };
            elements.push(self.render_key(skip, (width - inset - 28., skip_y), window, cx));
        }
        elements
    }

    /// A thin white bar over the video: the part played is solid, the knob shows while the pointer is on the bar.
    fn render_slider(
        &self,
        id: &'static str,
        label: &'static str,
        rect: Bounds<Pixels>,
        value: f64,
        active: bool,
    ) -> AnyElement {
        let hovered = active || (self.pointer_inside && rect.contains(&self.mouse));
        let thick = if hovered { 5. } else { 3. };
        let inset = 4.;
        let width = (f32::from(rect.size.width) - 2. * inset).max(0.);
        let height = f32::from(rect.size.height);
        let value = value.clamp(0., 1.) as f32;
        let y = (height - thick) / 2.;
        let knob = 11.;
        let mut slider = div()
            .id(id)
            .role(Role::Slider)
            .accessibility_id(SharedString::from(format!("browser.picture-in-picture.{id}")))
            .aria_label(label)
            .absolute()
            .left(rect.origin.x)
            .top(rect.origin.y)
            .w(rect.size.width)
            .h(rect.size.height)
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(y))
                    .w(px(width))
                    .h(px(thick))
                    .rounded(px(thick / 2.))
                    .bg(white(0.3)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(y))
                    .w(px(width * value))
                    .h(px(thick))
                    .rounded(px(thick / 2.))
                    .bg(gpui::white()),
            );
        if hovered {
            slider = slider.child(
                div()
                    .absolute()
                    .left(px(inset + width * value - knob / 2.))
                    .top(px((height - knob) / 2.))
                    .size(px(knob))
                    .rounded_full()
                    .bg(gpui::white())
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.3),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            );
        }
        slider.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0., y: 25., width: 1728., height: 1059. };

    #[test]
    fn hidden_video_releases_the_overlay_and_reopening_waits_for_the_prompt() {
        let mut state = State { visible: true, ..State::default() };
        assert!(needs_overlay(&state, false));
        state.visible = false;
        assert!(!needs_overlay(&state, true));
        assert!(!needs_overlay(&state, false));
        state.visible = true;
        state.prompt_shown = true;
        assert!(!needs_overlay(&state, false));
        assert!(needs_overlay(&state, true));
        state.prompt_shown = false;
        assert!(needs_overlay(&state, false));
        state.closed = true;
        assert!(!needs_overlay(&state, true));
    }

    #[test]
    fn the_site_takes_priority_over_top_bar_captions() {
        let labels = [108., 97., 78.];
        assert_eq!(top_bar_widths(283., labels), labels);
        assert_eq!(top_bar_widths(203., labels), [BAR_KEY, 97., 78.]);
        // A 373 pt player with a required 118 pt origin and three 8 pt gaps.
        assert_eq!(top_bar_widths(373. - 32. - 24. - 118., [BAR_KEY, 97., 78.]), [BAR_KEY; 3]);
        assert_eq!(top_bar_widths(0., labels), [BAR_KEY; 3]);
        assert_eq!(top_bar_widths(900., [BAR_KEY; 3]), [BAR_KEY; 3]);
    }

    #[test]
    fn an_origin_label_keeps_neither_playback_controls_nor_the_clock_alive() {
        let mut state =
            State { visible: true, playing: true, title_required: true, duration: 120., rate: 1., ..State::default() };
        assert!(playing_with_controls(&state, true));
        assert!(needs_clock(&state, true));
        assert!(!needs_clock(&state, false));
        state.playing = false;
        assert!(!playing_with_controls(&state, true));
        state.playing = true;
        state.prompt_shown = true;
        assert!(!playing_with_controls(&state, true));
        assert!(!needs_clock(&state, true));
        state.prompt_shown = false;
        assert!(playing_with_controls(&state, true));
        state.live = true;
        assert!(!needs_clock(&state, true));
        state.live = false;
        state.microphone = true;
        assert!(!needs_clock(&state, true));
        state.microphone = false;
        state.ended = true;
        assert!(!needs_clock(&state, true));
        state.ended = false;
        state.rate = 0.;
        assert!(!needs_clock(&state, true));
        state.rate = 1.;
        state.duration = 0.;
        assert!(!needs_clock(&state, true));
    }

    #[test]
    fn a_drag_past_the_edge_gives_way() {
        let origin = snapping::origin((-100., 300.), (400., 225.), SCREEN, true);
        assert_eq!(origin, (10. - 110. * 0.35, 300.));
        assert_eq!(snapping::origin((-100., 300.), (400., 225.), SCREEN, false), (10., 300.));
    }

    #[test]
    fn a_fast_throw_goes_to_the_corner_it_points_at() {
        let frame = Rect { x: 600., y: 400., width: 400., height: 225. };
        // Right and down, y growing downward.
        let target = snapping::resting_origin(frame, (900., 700.), SCREEN, false);
        assert_eq!(target, (1728. - 10. - 400., 25. + 1059. - 10. - 225.));
        // A slow release stays.
        assert_eq!(snapping::resting_origin(frame, (100., 100.), SCREEN, false), (600., 400.));
        assert_eq!(snapping::resting_origin(frame, (900., 700.), SCREEN, true), (600., 400.));
    }

    #[test]
    fn a_resize_from_the_top_keeps_the_bottom() {
        let frame = Rect { x: 600., y: 400., width: 400., height: 225. };
        let resized = snapping::resized_frame(frame, Edges(Edges::TOP), (0., -45.), 16. / 9., SCREEN);
        assert_eq!(resized.width, 480.);
        assert_eq!(resized.height, 270.);
        assert_eq!(resized.bottom(), frame.bottom());
        assert_eq!(resized.x, frame.x);
        let smaller = snapping::resized_frame(frame, Edges(Edges::LEFT), (300., 0.), 16. / 9., SCREEN);
        assert_eq!(smaller.width, 224.);
        assert_eq!(smaller.right(), frame.right());
    }

    #[test]
    fn widths_stay_between_the_limits() {
        let limits = snapping::width_limits(16. / 9., SCREEN);
        assert_eq!(limits.0, 224.);
        assert!((limits.1 - 1728. * 0.617).abs() < 0.001);
        assert_eq!(snapping::damped_width(limits.0 - 100., limits), limits.0 - 10.);
    }

    #[test]
    fn the_time_shows_hours_only_for_long_videos() {
        assert_eq!(time_text(90., 300.), "1:30 / 5:00");
        assert_eq!(time_text(5446., 14399.), "1:30:46 / 3:59:59");
    }

    #[test]
    fn the_host_drops_www() {
        assert_eq!(display_host("http://[::1]:47731/A.html"), "::1");
        assert_eq!(display_host("https://www.example.com/watch?v=1"), "example.com");
        assert_eq!(display_host("openarc-parity.localhost:47731"), "openarc-parity.localhost:47731");
        assert_eq!(display_host("www.video.org"), "video.org");
    }
}
