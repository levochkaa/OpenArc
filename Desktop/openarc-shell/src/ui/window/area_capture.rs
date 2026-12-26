//! Capture… (File ▸ Capture…, ⇧⌘2, the site control center's Capture), as the Mac app's
//! `BrowserAreaCaptureOverlay` and capture card show it. The page turns gray and the person drags out the part to
//! capture, or clicks the element under the pointer, which shows in color in a dark frame; Escape, a click with no
//! element under it or a click beside the page cancels. The engine pictures the part (`capturePictureWithFraction:`,
//! no screen recording), and the card shows it where it was outlined over the gray page, with the Send To menu
//! beside it: Save to Library, Copy, Save…, Send via Messages…, Edit (Preview's Markup, its saves coming back), Retake
//! and New Easel. Both are windows of their own over the page, which covers the browser window's drawing.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    AnyElement, AppContext as _, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, Rgba,
    SharedString, Subscription, Window, WindowHandle, actions, div, img, point, prelude::*, px, rgb, rgba, size, svg,
};

use super::{BrowserWindow, popup_escape};
use crate::ui::settings::ts;
use crate::{
    engine::PageId,
    session::TabId,
    ui::{
        symbols::{Weight, symbol},
        theme,
    },
};

actions!(openarc, [CaptureArea]);

/// Smaller drags count as a click.
const MINIMUM_SIZE: f32 = 4.;
const ELEMENT_FRAME_WIDTH: f32 = 4.;
/// How bright the gray page behind a capture stays.
const BACKDROP_BRIGHTNESS: f32 = 0.75;

fn hint() -> &'static str {
    ts("browser.capture.area_hint")
}

// The card (`BrowserCaptureCardView`).
const MENU_WIDTH: f32 = 273.;
const FRAME_WIDTH: f32 = 4.;
const GAP: f32 = 10.;
const ROW_HEIGHT: f32 = 32.;
const ROW_STRIDE: f32 = 40.;

/// A saved capture's name, without its extension.
fn file_name() -> &'static str {
    ts("browser.capture.file_name")
}

/// The first Capture's note about Shift-Command dragging was shown (`BrowserRootView.captureHintSeenKey`).
const CAPTURE_HINT_SEEN: &str = "browser.capture.hintSeen";

pub(super) fn play_capture_sound() {
    if !crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::SOUND_EFFECTS, true) {
        return;
    }
    #[cfg(target_os = "macos")]
    openarc_native::play_sound(
        "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif",
    );
    #[cfg(any(windows, target_os = "linux"))]
    if !crate::launch::args().iter().any(|arg| arg == "--disable-audio-output") {
        openarc_native::play_capture_sound();
    }
}

fn srgb(red: u8, green: u8, blue: u8) -> Rgba {
    rgb(u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue))
}

fn frame_color() -> Rgba {
    srgb(22, 28, 47)
}

// MARK: - The Send To menu

/// What the capture card's Send To menu does with the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardAction {
    ToggleLibrary,
    Copy,
    Save,
    // Messages and Preview's Markup: the Mac's alone.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    SendMessage,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Edit,
    Retake,
    NewEasel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Item(CardAction),
    Divider,
}

#[cfg(target_os = "macos")]
const LAYOUT: &[Entry] = &[
    Entry::Item(CardAction::ToggleLibrary),
    Entry::Item(CardAction::Copy),
    Entry::Item(CardAction::Save),
    Entry::Item(CardAction::SendMessage),
    Entry::Divider,
    Entry::Item(CardAction::Edit),
    Entry::Item(CardAction::Retake),
    Entry::Divider,
    Entry::Item(CardAction::NewEasel),
];
/// Windows and Linux have neither Messages nor Preview's Markup.
#[cfg(not(target_os = "macos"))]
const LAYOUT: &[Entry] = &[
    Entry::Item(CardAction::ToggleLibrary),
    Entry::Item(CardAction::Copy),
    Entry::Item(CardAction::Save),
    Entry::Divider,
    Entry::Item(CardAction::Retake),
    Entry::Divider,
    Entry::Item(CardAction::NewEasel),
];

/// The Send To menu's rows, its filter and the keyboard selection (`BrowserCaptureCardMenu`).
#[derive(Clone, Debug, Default, PartialEq)]
struct SendToMenu {
    saved_to_library: bool,
    can_save_to_library: bool,
    can_create_easel: bool,
    filter: String,
    selection: Option<CardAction>,
}

impl SendToMenu {
    /// The rows shown: all of them, or the ones whose title holds the typed text.
    fn entries(&self) -> Vec<Entry> {
        let query = self.filter.trim().to_lowercase();
        if query.is_empty() {
            return LAYOUT.to_vec();
        }
        LAYOUT
            .iter()
            .copied()
            .filter(|entry| matches!(entry, Entry::Item(action) if self.title(*action).to_lowercase().contains(&query)))
            .collect()
    }

    fn enabled_actions(&self) -> Vec<CardAction> {
        self.entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Item(action) if self.is_enabled(action) => Some(action),
                _ => None,
            })
            .collect()
    }

    fn title(&self, action: CardAction) -> &'static str {
        match action {
            CardAction::ToggleLibrary if self.saved_to_library => ts("browser.capture.card.saved_to_library"),
            CardAction::ToggleLibrary => ts("browser.capture.card.save_to_library"),
            CardAction::Copy => ts("browser.capture.card.copy"),
            CardAction::Save => ts("browser.capture.card.save"),
            CardAction::SendMessage => ts("browser.capture.card.send_message"),
            CardAction::Edit => ts("browser.capture.card.edit"),
            CardAction::Retake => ts("browser.capture.card.retake"),
            CardAction::NewEasel => ts("browser.capture.card.new_easel"),
        }
    }

    fn symbol(&self, action: CardAction) -> &'static str {
        match action {
            CardAction::ToggleLibrary if self.saved_to_library => "checkmark.circle.fill",
            CardAction::ToggleLibrary => "circle",
            CardAction::Copy => "doc.on.doc.fill",
            CardAction::Save => "square.and.arrow.down.fill",
            CardAction::SendMessage => "message.fill",
            CardAction::Edit => "pencil.circle",
            CardAction::Retake => "arrow.counterclockwise",
            CardAction::NewEasel => "plus",
        }
    }

    fn is_enabled(&self, action: CardAction) -> bool {
        match action {
            CardAction::ToggleLibrary => self.can_save_to_library,
            CardAction::NewEasel => self.can_create_easel,
            _ => true,
        }
    }

    /// Typing keeps the first match selected.
    fn set_filter(&mut self, text: String) {
        self.filter = text;
        let actions = self.enabled_actions();
        if self.selection.is_some_and(|selection| actions.contains(&selection)) {
            return;
        }
        self.selection = if self.filter.is_empty() { None } else { actions.first().copied() };
    }

    fn select(&mut self, action: CardAction) {
        if self.enabled_actions().contains(&action) {
            self.selection = Some(action);
        }
    }

    /// Arrow keys walk the enabled rows and stop at the ends.
    fn move_selection(&mut self, delta: i32) {
        let actions = self.enabled_actions();
        if actions.is_empty() {
            self.selection = None;
            return;
        }
        let Some(index) = self.selection.and_then(|selection| actions.iter().position(|action| *action == selection))
        else {
            self.selection = if delta > 0 { actions.first().copied() } else { actions.last().copied() };
            return;
        };
        let next = (index as i32 + delta).clamp(0, actions.len() as i32 - 1) as usize;
        self.selection = Some(actions[next]);
    }

    fn height(&self) -> f32 {
        let entries = self.entries();
        if entries.is_empty() {
            return 54.;
        }
        let rows: f32 = entries.iter().map(|entry| if matches!(entry, Entry::Item(_)) { ROW_STRIDE } else { 8. }).sum();
        54. + rows - (ROW_STRIDE - ROW_HEIGHT) + 11.
    }
}

/// Where the menu goes: beside the frame on the trailing side, or the leading side when the page has no room there,
/// top-aligned and kept on the page. All in the page's points.
fn menu_frame(picture: Bounds<f32>, height: f32, page: Size2) -> Bounds<f32> {
    let outer_left = picture.origin.x - FRAME_WIDTH;
    let outer_right = picture.origin.x + picture.size.width + FRAME_WIDTH;
    let outer_top = picture.origin.y - FRAME_WIDTH;
    let mut x = outer_right + GAP;
    if x + MENU_WIDTH > page.0 - GAP && outer_left - GAP - MENU_WIDTH >= GAP {
        x = outer_left - GAP - MENU_WIDTH;
    }
    x = x.max(GAP).min(page.0 - GAP - MENU_WIDTH);
    let y = outer_top.max(GAP).min(page.1 - GAP - height);
    Bounds::new(point(x, y), size(MENU_WIDTH, height))
}

/// A page's width and height in points.
type Size2 = (f32, f32);

/// The fraction's part of a page of `page` points, y downward.
fn part_of(fraction: [f64; 4], page: Size2) -> Bounds<f32> {
    let [x, y, width, height] = fraction.map(|value| value as f32);
    Bounds::new(point(x * page.0, y * page.1), size(width * page.0, height * page.1))
}

/// `rect` as fractions of a page of `page` points.
fn fraction_of(rect: Bounds<f32>, page: Size2) -> [f64; 4] {
    if page.0 <= 0. || page.1 <= 0. {
        return [0.; 4];
    }
    [rect.origin.x / page.0, rect.origin.y / page.1, rect.size.width / page.0, rect.size.height / page.1].map(f64::from)
}

/// Finds the element under a point of the page, given as fractions of the page view, and answers with its frame in
/// the same fractions (`BrowserCaptureImaging.elementFrameScript`).
fn element_frame_script(x: f32, y: f32) -> String {
    let (x, y) = (if x.is_finite() { x } else { 0. }, if y.is_finite() { y } else { 0. });
    format!(
        "(function (fx, fy) {{ var w = window.innerWidth, h = window.innerHeight; \
var e = document.elementFromPoint(fx * w, fy * h); if (!e || !w || !h) return ''; \
var r = e.getBoundingClientRect(); return JSON.stringify([r.left / w, r.top / h, r.width / w, r.height / h]); \
}})({x}, {y})"
    )
}

/// The frame from the script's answer, which may come back as the JSON text itself or as that text encoded once more.
fn element_frame(answer: Option<&str>) -> Option<[f64; 4]> {
    let mut text = answer?.trim().to_owned();
    if text.starts_with('"') {
        text = serde_json::from_str::<String>(&text).ok()?;
    }
    let numbers: Vec<f64> = serde_json::from_str(&text).ok()?;
    let [x, y, width, height]: [f64; 4] = numbers.try_into().ok()?;
    ([x, y, width, height].iter().all(|value| value.is_finite()) && width > 0. && height > 0.)
        .then_some([x, y, width, height])
}

/// The page's picture in color and in gray at three quarters of its brightness, both BGRA as GPUI takes them.
fn pictures(png: &[u8]) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let picture = image::load_from_memory(png).ok()?;
    let mut color = picture.to_rgba8();
    let mut gray = color.clone();
    for (colored, grayed) in color.chunks_exact_mut(4).zip(gray.chunks_exact_mut(4)) {
        // Device gray, as the Mac app's backdrop draws the page into a gray context.
        let luma = 0.299 * f32::from(colored[0]) + 0.587 * f32::from(colored[1]) + 0.114 * f32::from(colored[2]);
        let value = (luma * BACKDROP_BRIGHTNESS).round().clamp(0., 255.) as u8;
        grayed[0] = value;
        grayed[1] = value;
        grayed[2] = value;
        colored.swap(0, 2);
    }
    let frame = |picture| Arc::new(RenderImage::new(vec![image::Frame::new(picture)]));
    Some((frame(color), frame(gray)))
}

/// Where a captured image (`picture`, its pixels) sits on a page of `page` points whose top is `page_top` points
/// below the window's, as fractions of the page: at its own size, smaller where the page has no room beside the menu,
/// and centered with the menu across the page and down the window, as the Mac app's `centeredPictureFrame`.
fn centered_fraction(picture: (f32, f32), page: Size2, page_top: f32) -> [f64; 4] {
    if picture.0 <= 0. || picture.1 <= 0. || page.0 <= 0. || page.1 <= 0. {
        return [0.25, 0.25, 0.5, 0.5];
    }
    let room = ((page.0 - MENU_WIDTH - GAP * 3. - FRAME_WIDTH * 2.).max(80.), (page.1 * 0.8).max(80.));
    let fit = (room.0 / picture.0).min(room.1 / picture.1).min(1.);
    let (width, height) = ((picture.0 * fit).round(), (picture.1 * fit).round());
    let total = width + FRAME_WIDTH * 2. + GAP + MENU_WIDTH;
    let x = page.0 / 2. - total / 2. + FRAME_WIDTH;
    let y = ((page.1 - page_top) / 2. - height / 2.).max(GAP + FRAME_WIDTH);
    [f64::from(x / page.0), f64::from(y / page.1), f64::from(width / page.0), f64::from(height / page.1)]
}

fn render_image(png: &[u8]) -> Option<Arc<RenderImage>> {
    let mut picture = image::load_from_memory(png).ok()?.to_rgba8();
    for pixel in picture.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

fn glyph(name: &str, point_size: f32, weight: Weight, color: impl Into<Hsla>) -> AnyElement {
    let symbol = symbol(name, point_size, weight);
    svg().path(symbol.path).w(symbol.size.width).h(symbol.size.height).text_color(color.into()).into_any_element()
}

// MARK: - The overlay

#[derive(Clone, Debug)]
pub(super) enum OverlayEvent {
    /// The part to capture as fractions of the page, or nothing.
    Finish(Option<[f64; 4]>),
    /// The pointer rests at this point of the page, as fractions.
    Hover(f32, f32),
}

/// Capture…'s overlay over the page: the gray page with the outline or the element under the pointer in color.
pub(super) struct AreaCaptureOverlay {
    page: Size2,
    corners: gpui::Corners<Pixels>,
    /// The page as it looks now, in color and in gray.
    pictures: Option<(Arc<RenderImage>, Arc<RenderImage>)>,
    start: Option<Point<f32>>,
    selection: Option<Bounds<f32>>,
    hovered: Option<Bounds<f32>>,
    focus: FocusHandle,
    /// Background and text colors for the first capture tip.
    corner_hint: Option<(Rgba, Rgba)>,
}

impl EventEmitter<OverlayEvent> for AreaCaptureOverlay {}

impl Focusable for AreaCaptureOverlay {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AreaCaptureOverlay {
    fn new(page: Size2, corners: gpui::Corners<Pixels>, cx: &mut Context<Self>) -> Self {
        Self {
            page,
            corners,
            pictures: None,
            start: None,
            selection: None,
            hovered: None,
            focus: cx.focus_handle(),
            corner_hint: None,
        }
    }

    /// Shows the note about Shift-Command dragging, or takes it away.
    fn set_corner_hint(&mut self, hint: Option<(Rgba, Rgba)>, cx: &mut Context<Self>) {
        self.corner_hint = hint;
        cx.notify();
    }

    /// A Shift-Command drag over the page, which the browser window watches: it began at `at`, in the overlay.
    fn press_at(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.start = Some(self.clamped(at));
        self.selection = None;
        cx.notify();
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn drag_to(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(start) = self.start else { return };
        let now = self.clamped(to);
        let origin = point(start.x.min(now.x), start.y.min(now.y));
        self.selection = Some(Bounds::new(origin, size((now.x - start.x).abs(), (now.y - start.y).abs())));
        cx.notify();
    }

    fn set_pictures(&mut self, pictures: (Arc<RenderImage>, Arc<RenderImage>), cx: &mut Context<Self>) {
        self.pictures = Some(pictures);
        cx.notify();
    }

    fn clamped(&self, position: Point<Pixels>) -> Point<f32> {
        point(f32::from(position.x).clamp(0., self.page.0), f32::from(position.y).clamp(0., self.page.1))
    }

    /// The element the page answered with, as fractions; nothing while a drag outlines.
    fn show_hovered(&mut self, fraction: Option<[f64; 4]>, cx: &mut Context<Self>) {
        if self.start.is_some() {
            return;
        }
        let element = fraction
            .map(|fraction| part_of(fraction, self.page))
            .map(|rect| {
                let page = Bounds::new(point(0., 0.), size(self.page.0, self.page.1));
                rect.intersect(&page)
            })
            .filter(|rect| rect.size.width >= MINIMUM_SIZE && rect.size.height >= MINIMUM_SIZE);
        if element != self.hovered {
            self.hovered = element;
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.press_at(event.position, cx);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let point_now = self.clamped(event.position);
        match self.start {
            Some(start) if event.pressed_button == Some(MouseButton::Left) => {
                let origin = point(start.x.min(point_now.x), start.y.min(point_now.y));
                self.selection =
                    Some(Bounds::new(origin, size((point_now.x - start.x).abs(), (point_now.y - start.y).abs())));
                cx.notify();
            }
            _ if self.start.is_none() && self.page.0 > 0. && self.page.1 > 0. => {
                cx.emit(OverlayEvent::Hover(point_now.x / self.page.0, point_now.y / self.page.1));
            }
            _ => {}
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.release(cx);
    }

    /// A drag captures its outline; a click captures the element under it.
    fn release(&mut self, cx: &mut Context<Self>) {
        let pressed = self.start.take();
        let result = match (self.selection, self.hovered) {
            (Some(selection), _) if selection.size.width >= MINIMUM_SIZE && selection.size.height >= MINIMUM_SIZE => {
                Some(fraction_of(selection, self.page))
            }
            (_, Some(hovered)) if pressed.is_some() => Some(fraction_of(hovered, self.page)),
            _ => None,
        };
        cx.emit(OverlayEvent::Finish(result));
    }

    /// The hovered element's dark frame, with a camera on its leading edge.
    fn element_frame(rect: Bounds<f32>) -> AnyElement {
        let width = ELEMENT_FRAME_WIDTH;
        let outer = Bounds::new(
            point(rect.origin.x - width, rect.origin.y - width),
            size(rect.size.width + width * 2., rect.size.height + width * 2.),
        );
        let badge_top = rect.origin.y + (rect.size.height / 2.).min(40.) - 10.;
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(px(outer.origin.x))
                    .top(px(outer.origin.y))
                    .w(px(outer.size.width))
                    .h(px(outer.size.height))
                    .rounded(px(width + 2.))
                    .border(px(width))
                    .border_color(frame_color()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(rect.origin.x - width - 10.))
                    .top(px(badge_top))
                    .size(px(20.))
                    .rounded(px(5.))
                    .bg(frame_color())
                    .child(
                        div()
                            .absolute()
                            .inset(px(0.5))
                            .rounded(px(4.5))
                            .border_1()
                            .border_color(rgba(0xffffffd9))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph("camera", 10., Weight::Semibold, gpui::white())),
                    ),
            )
            .into_any_element()
    }

    /// "Next time, hold ⇧⌘ and drag your mouse to capture any time." on the window's corner, as the Mac app's capture
    /// toast says it the first time Capture starts.
    fn render_corner_hint(&self) -> Option<AnyElement> {
        use crate::ui::settings::strings::t;
        let (fill, ink) = self.corner_hint?;
        let label = |text: SharedString| {
            div()
                .min_w(px(0.))
                .truncate()
                .px(px(2.))
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(ink)
                .whitespace_nowrap()
                .child(text)
        };
        Some(
            div()
                .id("browser.capture-area.keys-hint")
                .absolute()
                // The overlay clips to the page, which can start below a toolbar.
                .max_w(px((self.page.0 - 16.).max(0.)))
                .top(px(8.))
                .right(px(8.))
                .h(px(42.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(12.))
                .bg(fill)
                .child(label(t("browser.capture.toast_hint_leading").into()))
                .child(
                    div()
                        .flex_none()
                        .h(px(24.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .bg(Rgba { a: 0.1, ..ink })
                        .child(label(crate::ui::shortcut_text::from_mac("⇧⌘").into())),
                )
                .child(label(t("browser.capture.toast_hint_trailing").into()))
                .into_any_element(),
        )
    }

    /// "Click or drag to capture a portion of this page" at the page's bottom.
    fn hint(&self) -> AnyElement {
        div()
            .absolute()
            .left(px(0.))
            .w(px(self.page.0))
            .top(px(self.page.1 - 36. - 66.))
            .h(px(66.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("browser.capture-area.hint")
                    .role(gpui::Role::Label)
                    .aria_label(hint())
                    .h(px(66.))
                    .px(px(26.))
                    .flex()
                    .items_center()
                    .rounded(px(14.))
                    .bg(gpui::white())
                    .border_1()
                    .border_color(Rgba { r: 0.8, g: 0.78, b: 0.9, a: 1. })
                    .shadow(vec![gpui::BoxShadow {
                        color: Rgba { r: 0.45, g: 0.35, b: 0.75, a: 0.45 }.into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(40.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(srgb(93, 55, 169))
                    .child(hint()),
            )
            .into_any_element()
    }
}

impl Render for AreaCaptureOverlay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.page;
        let highlight = self.selection.or(self.hovered);
        let mut root = div()
            .id("browser.capture-area")
            .role(gpui::Role::Group)
            .accessibility_id("browser.capture-area")
            .aria_label(crate::ui::settings::strings::t("browser.capture.area"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(OverlayEvent::Finish(None));
                }
            }))
            .relative()
            .w(px(width))
            .h(px(height))
            // The page's corners round it.
            .rounded(theme::CONTENT_RADIUS)
            .overflow_hidden()
            .font_family(theme::ui_font_family())
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up));
        match &self.pictures {
            Some((color, gray)) => {
                root = root.child(img(gray.clone()).absolute().left(px(0.)).top(px(0.)).w(px(width)).h(px(height)));
                if let Some(rect) = highlight {
                    root = root.child(
                        div()
                            .absolute()
                            .left(px(rect.origin.x))
                            .top(px(rect.origin.y))
                            .w(px(rect.size.width))
                            .h(px(rect.size.height))
                            .overflow_hidden()
                            .child(
                                img(color.clone())
                                    .absolute()
                                    .left(px(-rect.origin.x))
                                    .top(px(-rect.origin.y))
                                    .w(px(width))
                                    .h(px(height)),
                            ),
                    );
                }
            }
            None => {
                // Until the page's picture comes, the page dims around the highlight.
                let dim = rgba(0x00000040);
                let shade = |left: f32, top: f32, w: f32, h: f32| {
                    div().absolute().left(px(left)).top(px(top)).w(px(w.max(0.))).h(px(h.max(0.))).bg(dim)
                };
                root = match highlight {
                    Some(rect) => {
                        let right = rect.origin.x + rect.size.width;
                        let bottom = rect.origin.y + rect.size.height;
                        root.child(shade(0., 0., width, rect.origin.y))
                            .child(shade(0., bottom, width, height - bottom))
                            .child(shade(0., rect.origin.y, rect.origin.x, rect.size.height))
                            .child(shade(right, rect.origin.y, width - right, rect.size.height))
                    }
                    None => root.child(shade(0., 0., width, height)),
                };
            }
        }
        if let Some(selection) = self.selection {
            root = root.child(
                div()
                    .absolute()
                    .left(px(selection.origin.x))
                    .top(px(selection.origin.y))
                    .w(px(selection.size.width))
                    .h(px(selection.size.height))
                    .border_1()
                    .border_color(gpui::white()),
            );
        } else if let Some(hovered) = self.hovered {
            root = root.child(Self::element_frame(hovered));
        }
        if self.selection.is_none() {
            root = root.child(self.hint());
        }
        root.children(self.render_corner_hint()).children(cut_corners(self.corners))
    }
}

// MARK: - The card

#[derive(Clone, Debug)]
pub(super) enum CardEvent {
    Action(CardAction),
    Dismiss,
}

/// After a capture: the page turns gray behind the captured picture, which sits in a dark frame with the Send To menu
/// beside it. Escape or a click on the gray page closes it.
pub(super) struct CaptureCard {
    page: Size2,
    corners: gpui::Corners<Pixels>,
    backdrop: Option<Arc<RenderImage>>,
    picture: Arc<RenderImage>,
    picture_frame: Bounds<f32>,
    menu: SendToMenu,
    focus: FocusHandle,
}

impl EventEmitter<CardEvent> for CaptureCard {}

impl Focusable for CaptureCard {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl CaptureCard {
    fn set_saved_to_library(&mut self, saved: bool, cx: &mut Context<Self>) {
        self.menu.saved_to_library = saved;
        cx.notify();
    }

    fn replace_picture(&mut self, picture: Arc<RenderImage>, cx: &mut Context<Self>) {
        self.picture = picture;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "escape" => cx.emit(CardEvent::Dismiss),
            "down" => self.menu.move_selection(1),
            "up" => self.menu.move_selection(-1),
            "enter" => {
                if let Some(selection) = self.menu.selection {
                    cx.emit(CardEvent::Action(selection));
                }
            }
            "backspace" => {
                let mut filter = self.menu.filter.clone();
                filter.pop();
                self.menu.set_filter(filter);
            }
            _ => {
                let modified = keystroke.modifiers.platform || keystroke.modifiers.control;
                match keystroke.key_char.as_deref().filter(|_| !modified) {
                    Some(text) if !text.chars().any(char::is_control) => {
                        let filter = format!("{}{text}", self.menu.filter);
                        self.menu.set_filter(filter);
                    }
                    _ => return,
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn render_menu(&self, frame: Bounds<f32>, cx: &mut Context<Self>) -> AnyElement {
        let text_color = srgb(232, 231, 234);
        let mut panel = div()
            .id("browser.capture-card.menu")
            .role(gpui::Role::Menu)
            .aria_label(crate::ui::settings::strings::t("browser.capture.card.send_to"))
            .absolute()
            .left(px(frame.origin.x))
            .top(px(frame.origin.y))
            .w(px(frame.size.width))
            .h(px(frame.size.height))
            .rounded(px(6.))
            .bg(srgb(18, 15, 44))
            .shadow(card_shadow())
            // Clicks between its rows never reach the gray page.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let field_text = if self.menu.filter.is_empty() {
            div().text_color(srgb(156, 154, 167)).child(crate::ui::settings::strings::t("browser.capture.card.send_to"))
        } else {
            div().text_color(text_color).child(self.menu.filter.clone())
        };
        panel = panel.child(
            div()
                .id("browser.capture-card.field")
                .role(gpui::Role::TextInput)
                .accessibility_id("browser.capture-card.field")
                .aria_label(crate::ui::settings::strings::t("browser.capture.card.send_to"))
                .aria_value(self.menu.filter.clone())
                .absolute()
                .left(px(10.5))
                .top(px(13.))
                .w(px(MENU_WIDTH - 21.))
                .h(px(30.))
                .rounded(px(6.))
                .bg(srgb(35, 32, 59))
                .pl(px(8.5 + 2.))
                .flex()
                .items_center()
                .text_size(px(14.))
                .child(field_text),
        );
        let mut y = 54.;
        for entry in self.menu.entries() {
            match entry {
                Entry::Item(action) => {
                    panel = panel.child(self.render_row(action, y, cx));
                    y += ROW_STRIDE;
                }
                Entry::Divider => {
                    panel = panel.child(
                        div()
                            .absolute()
                            .left(px(10.5))
                            .top(px(y))
                            .w(px(MENU_WIDTH - 21.))
                            .h(px(1.))
                            .bg(srgb(34, 32, 59)),
                    );
                    y += 8.;
                }
            }
        }
        panel.into_any_element()
    }

    fn render_row(&self, action: CardAction, y: f32, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.menu.is_enabled(action);
        let selected = self.menu.selection == Some(action);
        let title = self.menu.title(action);
        let icon_color: Hsla = if selected { gpui::white().opacity(0.6) } else { srgb(88, 86, 106).into() };
        div()
            .id(SharedString::from(format!("browser.capture-card.{action:?}")))
            .role(gpui::Role::MenuItem)
            .aria_label(title)
            .absolute()
            .left(px(10.5))
            .top(px(y))
            .w(px(MENU_WIDTH - 21.))
            .h(px(ROW_HEIGHT))
            .rounded(px(6.))
            .when(selected, |row| row.bg(srgb(49, 57, 251)))
            .opacity(if enabled { 1. } else { 0.35 })
            .child(
                div()
                    .absolute()
                    .left(px(7.))
                    .top(px((ROW_HEIGHT - 16.) / 2.))
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph(self.menu.symbol(action), 13., Weight::Medium, icon_color)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(32.5 + 2.))
                    .top(px((ROW_HEIGHT - 18.) / 2.))
                    .w(px(MENU_WIDTH - 21. - 40.))
                    .h(px(18.))
                    .line_height(px(18.))
                    .text_size(px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(srgb(232, 231, 234))
                    .truncate()
                    .child(title),
            )
            .when(enabled, |row| {
                row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.menu.select(action);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(CardEvent::Action(action))))
            })
            .into_any_element()
    }
}

fn card_shadow() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color: gpui::black().opacity(0.35),
        offset: point(px(0.), px(4.)),
        blur_radius: px(16.),
        spread_radius: px(0.),
        inset: false,
    }]
}

impl Render for CaptureCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.page;
        let picture = self.picture_frame;
        let menu = menu_frame(picture, self.menu.height(), self.page);
        let mut backdrop = div().absolute().inset_0().bg(gpui::black().opacity(1. - BACKDROP_BRIGHTNESS));
        if let Some(gray) = &self.backdrop {
            backdrop = backdrop.child(img(gray.clone()).absolute().inset_0().w(px(width)).h(px(height)));
        }
        div()
            .id("browser.capture-card")
            .role(gpui::Role::Group)
            .accessibility_id("browser.capture-card")
            .aria_label(crate::ui::settings::strings::t("browser.capture.card.accessibility"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .w(px(width))
            .h(px(height))
            .rounded(theme::CONTENT_RADIUS)
            .overflow_hidden()
            .font_family(theme::ui_font_family())
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(CardEvent::Dismiss)))
            .child(backdrop)
            .child(
                div()
                    .absolute()
                    .left(px(picture.origin.x - FRAME_WIDTH))
                    .top(px(picture.origin.y - FRAME_WIDTH))
                    .w(px(picture.size.width + FRAME_WIDTH * 2.))
                    .h(px(picture.size.height + FRAME_WIDTH * 2.))
                    .rounded(px(5.))
                    .bg(frame_color())
                    .shadow(card_shadow())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        img(self.picture.clone())
                            .absolute()
                            .left(px(FRAME_WIDTH))
                            .top(px(FRAME_WIDTH))
                            .w(px(picture.size.width))
                            .h(px(picture.size.height))
                            .rounded(px(2.)),
                    ),
            )
            .child(self.render_menu(menu, cx))
            .children(cut_corners(self.corners))
    }
}

// MARK: - The window's side

struct OpenOverlay {
    handle: WindowHandle<AreaCaptureOverlay>,
    view: Entity<AreaCaptureOverlay>,
    tab: TabId,
    page: PageId,
    frame: Bounds<Pixels>,
    /// A question to the page about the element under the pointer is on its way.
    asking: bool,
    /// The point asked about while another question was on its way.
    next_hover: Option<(f32, f32)>,
    _subscriptions: Vec<Subscription>,
}

struct OpenCard {
    handle: WindowHandle<CaptureCard>,
    view: Entity<CaptureCard>,
    png: Vec<u8>,
    fraction: [f64; 4],
    url: String,
    title: String,
    saved: Option<openarc_core::captures::CoreCapture>,
    /// The picture's file for Messages and Preview, and when Preview last saved it.
    file: Option<(PathBuf, Option<std::time::SystemTime>)>,
    _subscriptions: Vec<Subscription>,
}

/// The window's Capture… overlay and capture card.
#[derive(Default)]
pub(crate) struct AreaCaptureState {
    /// The window they show over, which takes the keys back as they go.
    parent: Option<gpui::AnyWindowHandle>,
    overlay: Option<OpenOverlay>,
    card: Option<OpenCard>,
    /// The gray page from the last overlay, behind the card.
    backdrop: Option<Arc<RenderImage>>,
    /// The Easel whose capture button asked: the outlined part joins it instead of opening in the card.
    easel_target: Option<String>,
    /// A Shift-Command drag over the page: the part goes to the clipboard instead of the card.
    copy_to_clipboard: bool,
    /// Where a Shift-Command press may start a capture in the window (the shown page, while it can be captured),
    /// shared with the window's event watch, which is set up once.
    drag_region: Option<std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>>,
}

impl AreaCaptureState {
    /// Whether the capture card is open (the checks' state).
    pub(crate) fn card_open(&self) -> bool {
        self.card.is_some()
    }

    /// Capture…'s overlay shows over the page.
    pub(crate) fn overlay_open(&self) -> bool {
        self.overlay.is_some()
    }
}

impl BrowserWindow {
    /// The control file's `capture-card`: a press on one of the card's rows, or its picture written to a file.
    pub(super) fn control_capture_card(
        &mut self,
        argument: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(card) = &self.area_capture.card else { return "error: no capture card shows".to_owned() };
        if let Some(path) = argument.strip_prefix("write ") {
            return match std::fs::write(path, &card.png) {
                Ok(()) => "ok".to_owned(),
                Err(error) => format!("error: {error}"),
            };
        }
        let action = match argument {
            "library" => CardAction::ToggleLibrary,
            "copy" => CardAction::Copy,
            "save" => CardAction::Save,
            "retake" => CardAction::Retake,
            "easel" => CardAction::NewEasel,
            _ => return format!("error: no row {argument:?}"),
        };
        self.perform_card_action(action, window, cx);
        "ok".to_owned()
    }
}

/// A window Capture… works in: the browser window's tabs, an installed site's pages (as the Mac app's web-app
/// windows capture through the same content view).
pub(crate) trait AreaCaptureHost: Sized + 'static {
    fn area_capture(&mut self) -> &mut AreaCaptureState;
    fn capture_engine(&self) -> std::rc::Rc<dyn crate::engine::PageEngine>;
    /// The shown page: what tells it apart in the window, and its engine page.
    fn capture_shown(&self) -> Option<(TabId, PageId)>;
    /// The frame of that page in the window.
    fn capture_page_frame(&self, tab: &str, window: &Window) -> Bounds<Pixels>;
    /// The rounding of that page's corners.
    fn capture_page_corners(&self, _tab: &str) -> gpui::Corners<Pixels> {
        gpui::Corners::all(theme::CONTENT_RADIUS)
    }
    /// The address and title of `tab` while it is still the one shown.
    fn capture_shown_page_info(&self, tab: &str) -> Option<(String, String)>;
    /// Whether the card offers Save to Library and New Easel.
    fn capture_card_offers(&self) -> (bool, bool);
    /// The note after Copy, with Save and Share; a window without that note shows none.
    fn capture_copied(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        let _ = (png, cx);
    }
    fn card_image_copied(&mut self, _cx: &mut Context<Self>) {}
    /// New Easel from the card; a window without Easels offers none.
    fn new_easel_with_capture(
        &mut self,
        _png: Vec<u8>,
        _fraction: [f64; 4],
        _url: &str,
        _title: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
    /// The part joins the Easel whose capture button asked; a window without Easels has none.
    fn add_capture_to_easel(
        &mut self,
        _png: Vec<u8>,
        _fraction: [f64; 4],
        _url: &str,
        _title: &str,
        _easel_id: &str,
        _cx: &mut Context<Self>,
    ) {
    }

    /// A page is shown and its engine pictures a part of it.
    fn can_capture_area(&self) -> bool {
        // Chrome's (through DevTools off the Mac), WebKit's or the system's web view's, and Ladybird's pages picture a
        // part of themselves.
        self.capture_shown().is_some_and(|(_, page)| {
            matches!(self.capture_engine().page_engine_name(page), "chrome" | "webkit" | "ladybird")
        })
    }

    /// Capture…: the person outlines part of the shown page, which opens in the capture card.
    fn begin_area_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, page)) = self.capture_shown() else { return };
        self.close_capture_card(cx);
        self.cancel_area_capture(cx);
        self.area_capture().easel_target = None;
        self.area_capture().parent = Some(window.window_handle());
        let frame = self.capture_page_frame(&tab, window);
        let page_size = (f32::from(frame.size.width), f32::from(frame.size.height));
        let corners = self.capture_page_corners(&tab);
        let Some(handle) = open_over_page(frame, window, cx, move |_, cx| {
            cx.new(|cx| AreaCaptureOverlay::new(page_size, corners, cx))
        }) else {
            return;
        };
        let Ok(view) = handle.update(cx, |_, _, cx| cx.entity()) else { return };
        let browser = cx.entity().downgrade();
        handle
            .update(cx, |_, popup, cx| {
                // A click beside the page cancels.
                #[cfg(target_os = "macos")]
                {
                    let async_cx = cx.to_async();
                    crate::platform::dismiss_on_outside_click(popup, move || {
                        async_cx
                            .spawn(async move |cx| {
                                browser.update(cx, |this, cx| this.end_area_capture(cx)).ok();
                            })
                            .detach();
                    });
                }
                // Windows and Linux: a click beside the overlay, in the browser window or another app's, takes the
                // activation from it, as leaving the downloads tray closes it.
                #[cfg(not(target_os = "macos"))]
                {
                    let was_active = std::cell::Cell::new(false);
                    cx.observe_window_activation(popup, move |_, popup, cx| {
                        if popup.is_window_active() {
                            was_active.set(true);
                        } else if was_active.get() {
                            browser.update(cx, |this, cx| this.end_area_capture(cx)).ok();
                        }
                    })
                    .detach();
                }
            })
            .ok();
        let browser = cx.entity().downgrade();
        let owner = window.window_handle().window_id();
        let subscriptions = vec![
            cx.subscribe_in(&view, window, |this, _, event: &OverlayEvent, window, cx| match event {
                OverlayEvent::Finish(Some(fraction)) => this.capture_outlined_part(*fraction, window, cx),
                OverlayEvent::Finish(None) => this.end_area_capture(cx),
                OverlayEvent::Hover(x, y) => this.ask_element_under(*x, *y, cx),
            }),
            cx.intercept_keystrokes(move |event, target, cx| {
                if popup_escape(&event.keystroke, target.window_handle().window_id(), owner, handle.window_id()) {
                    browser.update(cx, |this, cx| this.end_area_capture(cx)).ok();
                    cx.stop_propagation();
                }
            }),
        ];
        self.area_capture().overlay = Some(OpenOverlay {
            handle,
            view,
            tab,
            page,
            frame,
            asking: false,
            next_hover: None,
            _subscriptions: subscriptions,
        });
        // The page as it looks now, for the gray page and the part in color.
        let scale = window.scale_factor();
        let (sender, receiver) = async_channel::bounded(1);
        self.capture_engine().capture_preview(
            page,
            f64::from(f32::from(frame.size.width) * scale),
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let Some(png) = receiver.recv().await.ok().flatten() else { return };
            let Some(pictures) = executor.spawn(async move { pictures(&png) }).await else { return };
            this.update(cx, |this, cx| {
                let state = this.area_capture();
                let Some(view) = state.overlay.as_ref().map(|overlay| overlay.view.clone()) else { return };
                state.backdrop = Some(pictures.1.clone());
                view.update(cx, |overlay, cx| overlay.set_pictures(pictures, cx));
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn ask_element_under(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let Some(overlay) = &mut self.area_capture().overlay else { return };
        if overlay.asking {
            overlay.next_hover = Some((x, y));
            return;
        }
        overlay.asking = true;
        let page = overlay.page;
        let (sender, receiver) = async_channel::bounded(1);
        self.capture_engine().evaluate(
            page,
            &element_frame_script(x, y),
            Box::new(move |answer| {
                sender.try_send(answer).ok();
            }),
        );
        cx.spawn(async move |this, cx| {
            let answer = receiver.recv().await.ok().flatten();
            this.update(cx, |this, cx| {
                let Some(overlay) = &mut this.area_capture().overlay else { return };
                overlay.asking = false;
                let frame = element_frame(answer.as_deref());
                overlay.view.update(cx, |overlay, cx| overlay.show_hovered(frame, cx));
                if let Some((x, y)) = overlay.next_hover.take() {
                    this.ask_element_under(x, y, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel_area_capture(&mut self, cx: &mut Context<Self>) {
        if let Some(overlay) = self.area_capture().overlay.take() {
            let handle = overlay.handle;
            cx.defer(move |cx| {
                handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            });
        }
    }

    /// The overlay goes without a capture; the keys go back to the page.
    fn end_area_capture(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.area_capture().overlay.as_ref().map(|overlay| overlay.page) else { return };
        self.area_capture().easel_target = None;
        self.area_capture().copy_to_clipboard = false;
        self.cancel_area_capture(cx);
        self.reactivate_browser_window(cx);
        self.capture_engine().set_focus(page, true);
    }

    fn reactivate_browser_window(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.area_capture().parent {
            super::activate_after_update(parent, cx);
        }
    }

    /// The overlay goes and the engine pictures the outlined part, which opens in the card.
    fn capture_outlined_part(&mut self, fraction: [f64; 4], window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.area_capture().overlay.as_ref() else { return };
        let (tab, page, frame) = (overlay.tab.clone(), overlay.page, overlay.frame);
        let copy = std::mem::take(&mut self.area_capture().copy_to_clipboard);
        self.cancel_area_capture(cx);
        window.activate_window();
        if fraction[2] <= 0. || fraction[3] <= 0. {
            return;
        }
        let (sender, receiver) = async_channel::bounded(1);
        self.capture_engine().capture_region(
            page,
            fraction,
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(png) = receiver.recv().await.ok().flatten() else {
                log::info!("the part of the page could not be captured");
                return;
            };
            this.update_in(cx, |this, window, cx| {
                // Another tab shown meanwhile refuses.
                let easel = this.area_capture().easel_target.take();
                let Some((url, title)) = this.capture_shown_page_info(&tab) else { return };
                if copy {
                    // A Shift-Command drag: the picture goes to the clipboard, with the sound and the note.
                    let image = gpui::Image::from_bytes(gpui::ImageFormat::PNG, png.clone());
                    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                    play_capture_sound();
                    this.capture_copied(png, cx);
                    return;
                }
                match easel {
                    Some(easel) => this.add_capture_to_easel(png, fraction, &url, &title, &easel, cx),
                    None => this.present_capture_card(png, fraction, frame, window, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn present_capture_card(
        &mut self,
        png: Vec<u8>,
        fraction: [f64; 4],
        frame: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picture) = render_image(&png) else { return };
        let corners = self
            .capture_shown()
            .map_or(gpui::Corners::all(theme::CONTENT_RADIUS), |(tab, _)| self.capture_page_corners(&tab));
        self.close_capture_card(cx);
        let page_size = (f32::from(frame.size.width), f32::from(frame.size.height));
        let (can_save_to_library, can_create_easel) = self.capture_card_offers();
        let menu = SendToMenu { can_save_to_library, can_create_easel, ..SendToMenu::default() };
        let backdrop = self.area_capture().backdrop.clone();
        let picture_frame = part_of(fraction, page_size);
        let (url, title) =
            self.capture_shown().and_then(|(tab, _)| self.capture_shown_page_info(&tab)).unwrap_or_default();
        let Some(handle) = open_over_page(frame, window, cx, move |_, cx| {
            cx.new(|cx| CaptureCard {
                page: page_size,
                corners,
                backdrop,
                picture,
                picture_frame,
                menu,
                focus: cx.focus_handle(),
            })
        }) else {
            return;
        };
        let Ok(view) = handle.update(cx, |_, _, cx| cx.entity()) else { return };
        let browser = cx.entity().downgrade();
        let owner = window.window_handle().window_id();
        let subscriptions = vec![
            cx.subscribe_in(&view, window, |this, _, event: &CardEvent, window, cx| match event {
                CardEvent::Dismiss => this.close_capture_card(cx),
                CardEvent::Action(action) => this.perform_card_action(*action, window, cx),
            }),
            cx.intercept_keystrokes(move |event, target, cx| {
                if popup_escape(&event.keystroke, target.window_handle().window_id(), owner, handle.window_id()) {
                    browser.update(cx, |this, cx| this.close_capture_card(cx)).ok();
                    cx.stop_propagation();
                }
            }),
        ];
        self.area_capture().card = Some(OpenCard {
            handle,
            view,
            png,
            fraction,
            url,
            title,
            saved: None,
            file: None,
            _subscriptions: subscriptions,
        });
        self.schedule_card_edit_watch(cx);
        cx.notify();
    }

    /// Capture Image in a page's menu: the picture opens in the card at its own size (smaller where the page is),
    /// centered over the shown page grayed as Capture… leaves it, as the Mac app presents a captured image.
    fn present_captured_image(&mut self, png: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, page)) = self.capture_shown() else { return };
        let Some((width, height)) =
            image::load_from_memory(&png).ok().map(|picture| (picture.width(), picture.height()))
        else {
            return;
        };
        self.close_capture_card(cx);
        self.cancel_area_capture(cx);
        self.area_capture().easel_target = None;
        self.area_capture().parent = Some(window.window_handle());
        let frame = self.capture_page_frame(&tab, window);
        let fraction = centered_fraction(
            (width as f32, height as f32),
            (f32::from(frame.size.width), f32::from(frame.size.height)),
            f32::from(frame.origin.y),
        );
        let scale = window.scale_factor();
        let (sender, receiver) = async_channel::bounded(1);
        self.capture_engine().capture_preview(
            page,
            f64::from(f32::from(frame.size.width) * scale),
            Box::new(move |preview| {
                sender.try_send(preview).ok();
            }),
        );
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let preview = receiver.recv().await.ok().flatten();
            let gray = match preview {
                Some(preview) => executor.spawn(async move { pictures(&preview) }).await.map(|pictures| pictures.1),
                None => None,
            };
            this.update_in(cx, |this, window, cx| {
                // Another tab shown meanwhile refuses.
                if this.capture_shown().is_none_or(|(shown, _)| shown != tab) {
                    return;
                }
                this.area_capture().backdrop = gray;
                this.present_capture_card(png, fraction, frame, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn close_capture_card(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.area_capture().card.take() else { return };
        let handle = card.handle;
        cx.defer(move |cx| {
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        });
        self.reactivate_browser_window(cx);
        if let Some((_, page)) = self.capture_shown() {
            self.capture_engine().set_focus(page, true);
        }
        cx.notify();
    }

    fn perform_card_action(&mut self, action: CardAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = &mut self.area_capture().card else { return };
        match action {
            CardAction::ToggleLibrary => {
                let Some(directory) = super::media::captures_directory() else { return };
                let store = openarc_core::captures::CoreCaptureStore::new(directory.to_string_lossy().into_owned());
                match card.saved.take() {
                    Some(saved) => store.delete(saved),
                    None => {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0., |duration| duration.as_secs_f64());
                        card.saved = store.save(
                            card.png.clone().into(),
                            openarc_core::captures::CoreCaptureKind::Area,
                            Some(card.url.clone()).filter(|url| !url.is_empty()),
                            Some(card.title.clone()).filter(|title| !title.is_empty()),
                            now,
                        );
                    }
                }
                let saved = card.saved.is_some();
                card.view.update(cx, |card, cx| card.set_saved_to_library(saved, cx));
            }
            CardAction::Copy => {
                // A check's copy on Windows, where the clipboard is the person's own, keeps it off the clipboard.
                if !crate::ui::settings::passwords::check_keeps_clipboard() {
                    let image = gpui::Image::from_bytes(gpui::ImageFormat::PNG, card.png.clone());
                    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                }
                play_capture_sound();
                self.close_capture_card(cx);
                self.card_image_copied(cx);
            }
            CardAction::Save => {
                let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
                let directory = home.map(PathBuf::from).unwrap_or_default().join("Downloads");
                let panel = crate::ui::dialogs::FilePanel { types: &["public.png"], title: "", message: "" };
                let chosen =
                    crate::ui::dialogs::save_path(window, cx, &format!("{}.png", file_name()), &panel, &directory);
                let png = card.png.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let Some(path) = chosen.await else { return };
                    if std::fs::write(&path, &png).is_ok() {
                        this.update(cx, |this, cx| this.close_capture_card(cx)).ok();
                    }
                })
                .detach();
            }
            CardAction::SendMessage => {
                if let Some(path) = card_file(card) {
                    openarc_native::send_message(&path.to_string_lossy());
                }
                self.close_capture_card(cx);
            }
            CardAction::Edit => {
                if let Some(path) = card_file(card) {
                    openarc_native::open_in_preview(&path.to_string_lossy());
                }
            }
            CardAction::Retake => {
                self.close_capture_card(cx);
                self.begin_area_capture(window, cx);
            }
            CardAction::NewEasel => {
                let (png, fraction, url, title) =
                    (card.png.clone(), card.fraction, card.url.clone(), card.title.clone());
                self.close_capture_card(cx);
                self.new_easel_with_capture(png, fraction, &url, &title, window, cx);
            }
        }
    }

    /// While the card shows, what Preview saves comes back into it, and into the Library when it is saved there.
    fn schedule_card_edit_watch(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let open = this
                    .update(cx, |this, cx| {
                        let Some(card) = &mut this.area_capture().card else { return false };
                        let Some((path, seen)) = &card.file else { return true };
                        let modified = std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
                        if modified.is_none() || modified == *seen {
                            return true;
                        }
                        let Ok(data) = std::fs::read(path) else { return true };
                        card.file = Some((path.clone(), modified));
                        let Some(picture) = render_image(&data) else { return true };
                        if data != card.png {
                            card.png = data.clone();
                            card.view.update(cx, |card, cx| card.replace_picture(picture, cx));
                            if let (Some(saved), Some(directory)) =
                                (card.saved.clone(), super::media::captures_directory())
                            {
                                openarc_core::captures::CoreCaptureStore::new(directory.to_string_lossy().into_owned())
                                    .replace_png(data.into(), saved);
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !open {
                    break;
                }
            }
        })
        .detach();
    }
}

impl AreaCaptureHost for BrowserWindow {
    fn card_image_copied(&mut self, cx: &mut Context<Self>) {
        self.show_page_tool_note(crate::ui::settings::t("browser.toast.copied_image"), cx);
    }

    fn capture_copied(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        self.show_page_note(super::page_note::PageNoteKind::Copied(Arc::new(png)), cx);
    }

    fn area_capture(&mut self) -> &mut AreaCaptureState {
        &mut self.area_capture
    }

    fn capture_engine(&self) -> std::rc::Rc<dyn crate::engine::PageEngine> {
        self.engine.clone()
    }

    fn capture_shown(&self) -> Option<(TabId, PageId)> {
        Some((self.session.shown_tab()?.id().to_owned(), self.shown_page()?))
    }

    /// The frame of the tab's page in the window: its pane's under the pane's bar in a Split View, else the content
    /// area's.
    fn capture_page_frame(&self, tab: &str, window: &Window) -> Bounds<Pixels> {
        use openarc_core::sync::model::CoreTabSplitOrientation;
        if let (Some(area), Some(group)) = (self.split_area, self.visible_split()) {
            if let Some(index) = group.tab_ids.iter().position(|pane| pane == tab) {
                let frames = super::split::pane_frames(
                    f32::from(area.size.width),
                    f32::from(area.size.height),
                    f32::from(theme::CONTENT_EDGE_INSET),
                    group.tab_ids.len(),
                    group.orientation == CoreTabSplitOrientation::Vertical,
                    group.fractions.as_deref(),
                );
                let frame = frames[index];
                let bar = self.pane_bar_height(tab);
                return Bounds::new(
                    area.origin + point(px(frame.origin.x), px(frame.origin.y + bar)),
                    size(px(frame.size.width), px((frame.size.height - bar).max(0.))),
                );
            }
        }
        let inset = theme::CONTENT_EDGE_INSET;
        let viewport = window.viewport_size();
        let (left, width) = self.page_frame_at_rest(viewport.width);
        Bounds::new(point(left, self.page_top()), size(width, viewport.height - self.page_top() - inset))
    }

    /// Square at the top under a bar the page meets.
    fn capture_page_corners(&self, tab: &str) -> gpui::Corners<Pixels> {
        let pane = self.visible_split().is_some_and(|group| group.tab_ids.iter().any(|pane| pane == tab));
        let joined = if pane { self.pane_bar_height(tab) > 0. } else { self.page_meets_toolbar() };
        let top = if joined { px(0.) } else { theme::CONTENT_RADIUS };
        gpui::Corners { top_left: top, top_right: top, ..gpui::Corners::all(theme::CONTENT_RADIUS) }
    }

    fn capture_shown_page_info(&self, tab: &str) -> Option<(String, String)> {
        let shown = self.session.shown_tab().filter(|shown| shown.id() == tab)?;
        Some((shown.url().to_owned(), shown.display_title().to_owned()))
    }

    fn capture_card_offers(&self) -> (bool, bool) {
        (!self.windows.incognito && super::media::captures_directory().is_some(), !self.windows.incognito)
    }

    /// New Easel from the card: the picture on a new Easel, linked to its part of the page, as the Mac app's
    /// `sendCaptureToNewEasel(png:)`.
    fn new_easel_with_capture(
        &mut self,
        png: Vec<u8>,
        fraction: [f64; 4],
        url: &str,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let document = crate::easels::new_document(None);
        self.easels.borrow_mut().save(&document);
        self.add_capture_to_easel(png, fraction, url, title, &document.id, cx);
        self.open_easel(&document.id, window, cx);
    }

    /// The picture joins the Easel below what it holds, at most 500 points wide and centered, linked to its part of
    /// the page (`addCapture(png:source:toEaselID:)`); the Easel's editors show it.
    fn add_capture_to_easel(
        &mut self,
        png: Vec<u8>,
        fraction: [f64; 4],
        url: &str,
        title: &str,
        easel_id: &str,
        cx: &mut Context<Self>,
    ) {
        use openarc_core::easels::{CoreEaselCapture, CoreEaselContent, CoreEaselObject, CoreEaselRect, CoreEaselSize};
        let Some(mut document) = self.easels.borrow_mut().document(easel_id) else { return };
        let (width, height) = image::load_from_memory(&png)
            .map(|picture| (f64::from(picture.width()) / 2., f64::from(picture.height()) / 2.))
            .unwrap_or((0., 0.));
        let file_name = self.easels.borrow_mut().add_image(png, easel_id, "png");
        let fitted = openarc_core::easels::fitted(CoreEaselSize { width, height }, 500.);
        // Below the title (35 + 72 points) and whatever else the Easel holds.
        let top = (crate::easels::content_bottom(&document) + 30.).max(35. + 72. + 30.);
        let easel_width = openarc_core::easels::easel_width();
        document.objects.push(CoreEaselObject {
            id: crate::session::new_id(),
            frame: CoreEaselRect {
                x: (easel_width - fitted.width) / 2.,
                y: top,
                width: fitted.width,
                height: fitted.height,
            },
            content: CoreEaselContent::Capture {
                capture: CoreEaselCapture {
                    file_name,
                    url_string: url.to_owned(),
                    title: title.to_owned(),
                    region: CoreEaselRect { x: fraction[0], y: fraction[1], width: fraction[2], height: fraction[3] },
                    is_live: false,
                    captured_at: crate::easels::now(),
                },
            },
        });
        document.modified_at = crate::easels::now();
        self.easels.borrow_mut().save(&document);
        self.reload_easel_editors(easel_id, cx);
    }
}

impl BrowserWindow {
    /// Where the window shows its page; with a title, where a pane of its Split View shows the page of that name.
    pub(crate) fn page_place(&self, title: &str, window: &Window) -> Option<Bounds<Pixels>> {
        let named = |id: &String| self.session.tab(id).is_some_and(|tab| tab.display_title() == title);
        let tab = match self.visible_split() {
            Some(group) if !title.is_empty() => Some(group.tab_ids.iter().find(|id| named(id))?.clone()),
            _ => self.session.shown_tab().map(|tab| tab.id().to_owned()),
        };
        if !title.is_empty() && !tab.as_ref().is_some_and(named) {
            return None;
        }
        Some(self.capture_page_frame(tab.as_deref().unwrap_or_default(), window))
    }

    /// File ▸ Capture…; the first time, a note says how to capture without the menu.
    pub(super) fn capture_area(&mut self, _: &CaptureArea, window: &mut Window, cx: &mut Context<Self>) {
        self.window_handle = Some(window.window_handle());
        self.begin_area_capture(window, cx);
        let Some(overlay) = self.area_capture.overlay.as_ref() else { return };
        if crate::ui::settings::prefs::flag(CAPTURE_HINT_SEEN, false) {
            return;
        }
        crate::ui::settings::prefs::set_flag(CAPTURE_HINT_SEEN, true);
        let view = overlay.view.downgrade();
        let dark = super::Theme::for_browser_window(window, self.is_incognito()).dark;
        let hint = self.page_note_colors(dark);
        view.update(cx, |overlay, cx| overlay.set_corner_hint(Some(hint), cx)).ok();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            view.update(cx, |overlay, cx| overlay.set_corner_hint(None, cx)).ok();
        })
        .detach();
    }

    /// Watches the window for Shift-Command drags over the shown page, once, and keeps where they may start up to
    /// date as the window draws (macOS).
    pub(super) fn watch_capture_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frame = self
            .capture_shown()
            .filter(|_| {
                self.can_capture_area() && self.area_capture.overlay.is_none() && self.area_capture.card.is_none()
            })
            .map(|(tab, _)| self.capture_page_frame(&tab, window));
        if let Some(region) = &self.area_capture.drag_region {
            region.set(frame);
            return;
        }
        let region = std::rc::Rc::new(std::cell::Cell::new(frame));
        self.area_capture.drag_region = Some(region.clone());
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            use openarc_native::page_tools::CaptureDrag;
            let (sender, receiver) = async_channel::unbounded::<(CaptureDrag, Point<Pixels>)>();
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::page_tools::watch_capture_drag(view, move |kind, x, y| {
                    let at = point(px(x as f32), px(y as f32));
                    if kind == CaptureDrag::Press {
                        return region.get().is_some_and(|frame| frame.contains(&at));
                    }
                    sender.try_send((kind, at)).ok();
                    true
                })
            };
            cx.spawn_in(window, async move |this, cx| {
                while let Ok((kind, at)) = receiver.recv().await {
                    if this.update_in(cx, |this, window, cx| this.capture_drag(kind, at, window, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    /// A step of a Shift-Command drag over the page: it captures the outlined part to the clipboard.
    #[cfg(target_os = "macos")]
    fn capture_drag(
        &mut self,
        kind: openarc_native::page_tools::CaptureDrag,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::page_tools::CaptureDrag;
        if kind == CaptureDrag::Begin {
            if !self.can_capture_area() {
                return;
            }
            self.window_handle = Some(window.window_handle());
            self.begin_area_capture(window, cx);
            self.area_capture.copy_to_clipboard = self.area_capture.overlay.is_some();
        }
        let Some(overlay) = self.area_capture.overlay.as_ref() else { return };
        let at = at - overlay.frame.origin;
        overlay.view.update(cx, |overlay, cx| match kind {
            CaptureDrag::Begin => overlay.press_at(at, cx),
            CaptureDrag::Move => overlay.drag_to(at, cx),
            CaptureDrag::End => overlay.release(cx),
            CaptureDrag::Press => {}
        });
    }

    /// The Easel's capture button with a page beside the Easel: that page shows, and the part outlined on it joins
    /// the Easel.
    pub(super) fn begin_easel_capture(
        &mut self,
        easel_id: String,
        page_tab: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_tab(page_tab, window, cx);
        self.begin_area_capture(window, cx);
        if self.area_capture.overlay.is_some() {
            self.area_capture.easel_target = Some(easel_id);
        }
    }
}

/// Cuts what is drawn over the page by the page's own corners: on Windows its window has no frame of the system's to
/// round it.
fn cut_corners(corners: gpui::Corners<Pixels>) -> Option<impl IntoElement> {
    cfg!(windows).then(|| {
        gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| window.erase_outside_corners(bounds, corners))
            .absolute()
            .inset_0()
    })
}

/// A window of its own over the page, which covers the browser window's drawing.
fn open_over_page<T: 'static, V: Render + Focusable + 'static>(
    frame: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut Context<T>,
    build: impl FnOnce(&mut Window, &mut gpui::App) -> Entity<V> + 'static,
) -> Option<WindowHandle<V>> {
    let options = gpui::WindowOptions {
        // On the browser window's display: GPUI places a window on the main one otherwise.
        display_id: window.display(cx).map(|display| display.id()),
        window_bounds: Some(gpui::WindowBounds::Windowed(Bounds::new(
            window.bounds().origin + frame.origin,
            frame.size,
        ))),
        titlebar: None,
        kind: crate::ui::panel_kind(window, frame.origin),
        focus: true,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        ..gpui::WindowOptions::default()
    };
    // Windows and Linux: the page's own window covers the browser window's drawing, so the capture is a pop-up the
    // browser window owns over the page, as the command bar is. On Linux it shows the page's picture, so it needs no
    // clear background; on Windows it is clear at the page's rounded corners.
    #[cfg(target_os = "linux")]
    let options = gpui::WindowOptions { window_background: gpui::WindowBackgroundAppearance::Opaque, ..options };
    let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
    let owner = crate::platform::native_window(window);
    let origin = frame.origin;
    let opened = cx.open_window_sync(options, move |popup, cx| {
        crate::platform::attach_child_window(parent, popup);
        crate::platform::own_popup(popup, owner, origin.x, origin.y);
        // It lies on the page as a part of the browser window: the system's frame would drop a shadow around the page.
        crate::platform::clear_popup_frame(popup);
        let view = build(popup, cx);
        popup.focus(&view.focus_handle(cx), cx);
        view
    });
    match opened {
        Ok(handle) => {
            crate::ui::transient::overlay(window, handle, cx);
            Some(handle)
        }
        Err(error) => {
            log::error!("cannot open the capture window: {error:#}");
            None
        }
    }
}

/// The picture's file for Messages and Preview, one folder per card.
fn card_file(card: &mut OpenCard) -> Option<PathBuf> {
    if let Some((path, _)) = &card.file {
        return Some(path.clone());
    }
    let directory = std::env::temp_dir().join("OpenArc Captures").join(crate::session::new_id());
    let path = directory.join(format!("{}.png", file_name()));
    std::fs::create_dir_all(&directory).ok()?;
    std::fs::write(&path, &card.png).ok()?;
    let modified = std::fs::metadata(&path).and_then(|metadata| metadata.modified()).ok();
    card.file = Some((path.clone(), modified));
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_only_dismisses_a_popup_of_its_own_window() {
        let [owner, popup, other] = [1_u64, 2, 3].map(gpui::WindowId::from);
        let escape = gpui::Keystroke::parse("escape").unwrap();
        assert!(popup_escape(&escape, popup, owner, popup));
        assert!(popup_escape(&escape, owner, owner, popup));
        assert!(!popup_escape(&escape, other, owner, popup));
        for key in ["shift-escape", "enter"] {
            assert!(!popup_escape(&gpui::Keystroke::parse(key).unwrap(), popup, owner, popup));
        }
    }

    #[test]
    fn typing_filters_the_rows_and_keeps_the_first_match_selected() {
        let mut menu = SendToMenu { can_save_to_library: true, can_create_easel: false, ..Default::default() };
        assert_eq!(menu.entries().len(), LAYOUT.len());
        menu.set_filter("sa".into());
        assert_eq!(
            menu.entries(),
            vec![
                Entry::Item(CardAction::ToggleLibrary),
                Entry::Item(CardAction::Save),
                #[cfg(target_os = "macos")]
                Entry::Item(CardAction::SendMessage),
            ]
        );
        assert_eq!(menu.selection, Some(CardAction::ToggleLibrary));
        menu.set_filter("easel".into());
        assert_eq!(menu.selection, None, "New Easel is unavailable");
        menu.set_filter(String::new());
        menu.move_selection(-1);
        assert_eq!(menu.selection, Some(CardAction::Retake));
        menu.move_selection(1);
        assert_eq!(menu.selection, Some(CardAction::Retake), "arrows stop at the last enabled row");
    }

    #[test]
    fn a_captured_image_sits_centered_with_the_menu() {
        let page = (1000., 600.);
        let [x, y, width, height] = centered_fraction((200., 100.), page, 40.);
        let (x, y, width, height) = (x * 1000., y * 600., width * 1000., height * 600.);
        assert!((width - 200.).abs() < 1e-3 && (height - 100.).abs() < 1e-3, "{width} {height}");
        // The picture, its frame, the gap and the menu centered across the page; down the window from its top.
        assert!((x - (500. - (200. + 8. + 10. + 273.) / 2. + 4.)).abs() < 1e-3, "{x}");
        assert!((y - ((600. - 40.) / 2. - 50.)).abs() < 1e-3, "{y}");
        // Too wide beside the menu: it shrinks, keeping its shape.
        let [_, _, width, height] = centered_fraction((4000., 1000.), page, 0.);
        assert!((width * 1000. - 689.).abs() < 1e-3 && (height * 600. - 172.).abs() < 1e-3, "{width} {height}");
    }

    #[test]
    fn the_menu_sits_beside_the_picture_and_stays_on_the_page() {
        let page = (1000., 700.);
        let menu = SendToMenu::default();
        let height = menu.height();
        let actions = if cfg!(target_os = "macos") { 7. } else { 5. };
        assert_eq!(height, 54. + actions * ROW_STRIDE + 2. * 8. - (ROW_STRIDE - ROW_HEIGHT) + 11.);
        let picture = Bounds::new(point(100., 100.), size(200., 100.));
        assert_eq!(
            menu_frame(picture, height, page).origin,
            point(100. + 200. + FRAME_WIDTH + GAP, 100. - FRAME_WIDTH)
        );
        // No room on the trailing side: the leading one.
        let picture = Bounds::new(point(700., 600.), size(250., 80.));
        let frame = menu_frame(picture, height, page);
        assert_eq!(frame.origin.x, 700. - FRAME_WIDTH - GAP - MENU_WIDTH);
        assert_eq!(frame.origin.y, 700. - GAP - height);
    }

    #[test]
    fn the_element_frame_reads_both_answer_forms() {
        assert_eq!(element_frame(Some("[0.1,0.2,0.3,0.4]")), Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(element_frame(Some("\"[0.1,0.2,0.3,0.4]\"")), Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(element_frame(Some("[0.1,0.2,0,0.4]")), None);
        assert_eq!(element_frame(Some("")), None);
        assert!(element_frame_script(0.5, f32::NAN).ends_with("})(0.5, 0)"));
        let page = (400., 300.);
        let rect = part_of([0.25, 0.5, 0.5, 0.25], page);
        assert_eq!(rect, Bounds::new(point(100., 150.), size(200., 75.)));
        assert_eq!(fraction_of(rect, page), [0.25, 0.5, 0.5, 0.25]);
    }
}
