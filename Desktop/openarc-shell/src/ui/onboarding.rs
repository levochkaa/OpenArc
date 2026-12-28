//! The first-run welcome and Import from Another Browser…, as the AppKit interface's `BrowserOnboardingWindowController`
//! shows them: an 820 pt window with blue bookends (Welcome, You're all set) and cream working steps (import, the
//! sidebar's side, the default browser), its look from DESIGN.md. Every step can be skipped. It opens at launch while
//! `browser.settings.onboardingCompleted` is off and the session is new, or with `--show-onboarding`; closing it marks
//! it done. Import from Another Browser… shows its import step alone.

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, FontWeight, Global, InteractiveElement, IntoElement,
    ParentElement, Render, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, point, prelude::FluentBuilder, px, size, svg,
};
use openarc_core::import::{CoreImportEngine, CoreImportItem, CoreImportSource, sources::CoreDetectedImport};

use super::settings::{
    appearance,
    drawings::{self, Drawing, Paint, Toolbar},
    prefs, t, tf,
};
use super::window::{BrowserWindow, CloseTab, CloseWindow, windows};
use crate::ui::{
    symbols::{self, Weight},
    theme,
};

gpui::actions!(openarc, [ImportFromBrowser]);

const WIDTH: f32 = 820.;
const MINIMUM_HEIGHT: f32 = 560.;
const RESULT_WIDTH: f32 = 680.;
const RESULT_FONT_SIZE: f32 = 13.;
const RESULT_WEIGHT: FontWeight = FontWeight::MEDIUM;
const IMPORT_GAP: f32 = 24.;
/// How to export from Safari, over what to import from it.
const HINT_WIDTH: f32 = 600.;
const HINT_FONT_SIZE: f32 = 13.;
const BUTTON_HEIGHT: f32 = 36.;
/// The picture cards: two or three of them across the 724 pt between the margins.
const CARD_GAP: f32 = 16.;
const LOOK_CARD: f32 = 354.;
/// A row of a small picture with a title beside it.
const OPTION_HEIGHT: f32 = 60. + 2. * CARD_INSET;
/// The name over a row of choices.
const ROW_NAME: f32 = 16.;
const ROW_NAME_GAP: f32 = 8.;
/// The look step without its rows of choices.
const LOOK_HEIGHT: f32 = 504.;
const BLOCKER_CARD: f32 = 230.;
/// The tile around a card's picture, whose corners run along the tile's own.
const CARD_INSET: f32 = 5.;
const CARD_PICTURE_RADIUS: f32 = 9.;

/// A profile can outlive its app, leaving no installed icon for the tile.
fn browser_initials(name: &str) -> String {
    let mut initials = name.split_whitespace().filter_map(|word| word.chars().next());
    match (initials.next(), initials.next()) {
        (Some(first), Some(second)) => format!("{first}{second}"),
        _ => name.chars().take(2).collect(),
    }
}

fn result_height(lines: usize) -> f32 {
    IMPORT_GAP + lines.max(1) as f32 * super::settings::controls::line_height(RESULT_FONT_SIZE)
}

fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.,
        g: ((hex >> 8) & 0xff) as f32 / 255.,
        b: (hex & 0xff) as f32 / 255.,
        a: 1.,
    }
}

/// `BrowserOnboardingPalette` (DESIGN.md).
mod palette {
    pub const BRAND_BLUE: u32 = 0x3139fb;
    pub const CREAM: u32 = 0xfffadd;
    pub const PAPER: u32 = 0xfffcec;
    pub const INK: u32 = 0x1b1d3a;
    pub const MUTED: u32 = 0x5b5b6b;
    pub const ACTION_RED: u32 = 0xe5262b;
    pub const TILE: u32 = 0xf3efd6;
    pub const TILE_HOVER: u32 = 0xece7cb;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Welcome,
    Import,
    /// After an import with history: its most visited sites offered as Favorites and pinned tabs.
    TopSites,
    /// The built-in blocker: ads, trackers and cookie banners, each kept blocked or let through.
    Blocker,
    /// A color for the Space the window shows.
    Theme,
    Look,
    DefaultBrowser,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
enum ImportState {
    Choosing,
    Running,
    Finished(String),
}

#[derive(Default)]
struct OpenWindow(Option<WindowHandle<Onboarding>>);

impl Global for OpenWindow {}

pub(super) fn is_open(cx: &App) -> bool {
    cx.try_global::<OpenWindow>().is_some_and(|open| open.0.is_some())
}

/// Decide before creating any visible browser windows: forced with `--show-onboarding`, or not done yet and the
/// session new (`is_new`: a tab at most). An existing session marks it done without showing it.
pub fn should_open_at_launch(is_new: bool) -> bool {
    // Nobody reads a welcome on a display nobody sees; a later launch in a window still shows it.
    if crate::headless::enabled() {
        return false;
    }
    let forced = crate::launch::args().into_iter().any(|argument| argument == "--show-onboarding");
    if !forced && prefs::flag(prefs::key::ONBOARDING_COMPLETED, false) {
        return false;
    }
    if is_new || forced {
        true
    } else {
        prefs::set_flag(prefs::key::ONBOARDING_COMPLETED, true);
        false
    }
}

pub fn install(cx: &mut App) {
    cx.on_action(|_: &ImportFromBrowser, cx| cx.defer(open_import));
}

/// Help ▸ Welcome to OpenArc…: the welcome from its first step.
pub fn open_welcome(cx: &mut App) {
    open(false, None, windows::onboarding_window(cx), cx);
}

/// OpenArc ▸ Import from Another Browser…: the welcome's import step on its own.
pub fn open_import(cx: &mut App) {
    if let Some(target) = windows::onboarding_window(cx) {
        open_import_from(target, None, cx);
    }
}

/// The import alone, the browser named chosen when it has data here (Settings' import rows), as the Mac app's
/// `BrowserOnboardingWindow(importOnly:initialSource:)`.
pub fn open_import_from(target: WindowHandle<BrowserWindow>, source: Option<CoreImportSource>, cx: &mut App) {
    if windows::import_profile(target, cx).is_some() {
        open(true, source, Some(target), cx);
    }
}

fn open(
    import_only: bool,
    source: Option<CoreImportSource>,
    target: Option<WindowHandle<BrowserWindow>>,
    cx: &mut App,
) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0)
        && handle
            .update(cx, |onboarding, window, cx| {
                if onboarding.import_target != target {
                    // Never transfer already selected files or items to a different owner.
                    if onboarding.steps == [Step::Import] && onboarding.import != ImportState::Running {
                        window.remove_window();
                        cx.set_global(OpenWindow(None));
                        return false;
                    }
                    window.activate_window();
                    return true;
                }
                if let Some(source) = source
                    && onboarding.import != ImportState::Running
                {
                    onboarding.select_source(source, window, cx);
                }
                window.activate_window();
                true
            })
            .unwrap_or(false)
    {
        return;
    }
    let display = crate::ui::front_display(cx);
    let visible = display
        .as_ref()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.))));
    let profiles = detected(source);
    // The import step opens on its browser, whose items it is as tall as.
    let selected = initial_selection(&profiles, source).map(|index| &profiles[index]);
    let height =
        Onboarding::height_for(if import_only { Step::Import } else { Step::Welcome }, &profiles, selected, 0.);
    let window_size = size(px(WIDTH), px(height));
    // `NSWindow.center`: centered across, a quarter of the free height above it, on whole points.
    let origin = crate::ui::window::windows::centered_in(visible, window_size).origin;
    let options = WindowOptions {
        display_id: display.map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, window_size))),
        titlebar: Some(TitlebarOptions {
            title: Some(super::window_title("").into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        #[cfg(target_os = "linux")]
        kind: if crate::platform::is_wayland() { gpui::WindowKind::Dialog } else { gpui::WindowKind::Normal },
        is_resizable: false,
        is_minimizable: false,
        // A launch in the background (`--no-activate`) shows the welcome behind other windows, as the browser's.
        focus: !crate::launch::args().into_iter().any(|argument| argument == "--no-activate"),
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    match cx.open_window_sync(options, |window, cx| {
        window.on_window_should_close(cx, move |_, cx| {
            finish(import_only, cx);
            true
        });
        cx.new(|cx| Onboarding::new(import_only, source, profiles, target, window, cx))
    }) {
        Ok(handle) => {
            cx.set_global(OpenWindow(Some(handle)));
            handle
                .update(cx, |onboarding, window, _| {
                    openarc_native::settings::light_window(window_view(window));
                    // Safari's hint is measured in the window.
                    onboarding.fit(window);
                })
                .ok();
        }
        Err(error) => {
            log::error!("cannot open the welcome: {error:#}");
            windows::reveal_after_welcome(cx);
        }
    }
}

fn finish(import_only: bool, cx: &mut App) {
    cx.set_global(OpenWindow(None));
    prefs::set_flag(prefs::key::ONBOARDING_COMPLETED, true);
    if !import_only {
        windows::reveal_after_welcome(cx);
        crate::ui::default_browser_prompt::welcome_finished();
    }
}

/// The browser the import starts on: the one asked for, else the most recently used one with something to read;
/// Safari waits for its export.
fn initial_selection(profiles: &[CoreDetectedImport], source: Option<CoreImportSource>) -> Option<usize> {
    source
        .and_then(|source| profiles.iter().position(|found| found.source == source))
        .or_else(|| profiles.iter().position(|found| found.source.engine() != CoreImportEngine::Safari))
        .or(if profiles.is_empty() { None } else { Some(0) })
}

fn window_view(window: &Window) -> *mut std::ffi::c_void {
    crate::platform::native_view(window).unwrap_or(std::ptr::null_mut())
}

/// Every supported browser installed or with a profile here, most recently used first (`BrowserProfileImporter.detected`),
/// and Safari when Settings `asked` for it: its export can come from another device, so Windows and Linux take it too.
fn detected(asked: Option<CoreImportSource>) -> Vec<CoreDetectedImport> {
    let installed: Vec<CoreImportSource> = CoreImportSource::ALL
        .into_iter()
        // A check has the browsers of its own home and none of this machine's.
        .filter(|source| {
            asked == Some(*source) && source.engine() == CoreImportEngine::Safari
                || !crate::WINDOWLESS
                    && openarc_native::settings::installed_app_icon_png(source.bundle_identifiers(), 1., 1.).is_some()
        })
        .collect();
    openarc_core::import::sources::import_detect(super::settings::import_locations(), installed)
}

/// What an import can bring over, in the welcome's order, with its title.
const ITEMS: [(CoreImportItem, &str, &str); 13] = [
    (CoreImportItem::Spaces, "spaces", "browser.onboarding.item_spaces"),
    (CoreImportItem::Bookmarks, "bookmarks", "browser.onboarding.item_bookmarks"),
    (CoreImportItem::Passwords, "passwords", "browser.onboarding.item_passwords"),
    (CoreImportItem::History, "history", "browser.onboarding.item_history"),
    (CoreImportItem::SignIns, "signIns", "browser.onboarding.item_signins"),
    (CoreImportItem::Extensions, "extensions", "browser.onboarding.item_extensions"),
    (CoreImportItem::SiteSearches, "siteSearches", "browser.onboarding.item_site_searches"),
    (CoreImportItem::Boosts, "boosts", "browser.onboarding.item_boosts"),
    (CoreImportItem::LinkRules, "linkRules", "browser.onboarding.item_link_rules"),
    (CoreImportItem::Shortcuts, "shortcuts", "browser.onboarding.item_shortcuts"),
    (CoreImportItem::Archive, "archive", "browser.onboarding.item_archive"),
    (CoreImportItem::DeveloperSites, "developerSites", "browser.onboarding.item_developer_sites"),
    (CoreImportItem::Captures, "captures", "browser.onboarding.item_captures"),
];

struct Onboarding {
    steps: Vec<Step>,
    index: usize,
    profiles: Vec<CoreDetectedImport>,
    selected: Option<usize>,
    unchecked: Vec<CoreImportItem>,
    skipped_profiles: Vec<String>,
    /// The ZIP Safari exported, once chosen: Safari keeps its data out of other apps' reach.
    safari_archive: Option<std::path::PathBuf>,
    import: ImportState,
    /// The sites the history just imported offers, and the addresses the person unchecked among them.
    top_sites: openarc_core::top_sites::CoreTopSiteSuggestions,
    declined_sites: Vec<String>,
    import_target: Option<WindowHandle<BrowserWindow>>,
    site_target: Option<WindowHandle<BrowserWindow>>,
    theme_editor: Option<gpui::Entity<super::theme_editor::ThemeEditor>>,
    pictures: std::collections::HashMap<String, Option<Arc<gpui::Image>>>,
    /// The step left for the one shown, which fades in over it (0.25 s).
    leaving: Option<usize>,
    fade: crate::ui::motion::Animated,
    focus: gpui::FocusHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

impl Onboarding {
    fn new(
        import_only: bool,
        source: Option<CoreImportSource>,
        profiles: Vec<CoreDetectedImport>,
        import_target: Option<WindowHandle<BrowserWindow>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected = initial_selection(&profiles, source);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut subscriptions = vec![cx.observe_window_activation(window, |_, _, cx| cx.notify())];
        if import_only && let Some(owner) = import_target {
            let dialog = window.window_handle().window_id();
            subscriptions.push(cx.on_window_closed(move |cx, closed| {
                if closed == owner.window_id() {
                    // Dismiss this dialog only. A replacement can already belong to another profile.
                    cx.defer(move |cx| {
                        if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0)
                            && handle.window_id() == dialog
                        {
                            cx.set_global(OpenWindow(None));
                            handle.update(cx, |_, window, _| window.remove_window()).ok();
                        }
                    });
                }
            }));
        }
        Self {
            steps: if import_only {
                vec![Step::Import]
            } else {
                vec![
                    Step::Welcome,
                    Step::Import,
                    Step::Blocker,
                    Step::Theme,
                    Step::Look,
                    Step::DefaultBrowser,
                    Step::Done,
                ]
            },
            index: 0,
            profiles,
            selected,
            unchecked: Vec::new(),
            skipped_profiles: Vec::new(),
            safari_archive: None,
            import: ImportState::Choosing,
            top_sites: Default::default(),
            declined_sites: Vec::new(),
            import_target,
            site_target: None,
            theme_editor: None,
            pictures: Default::default(),
            leaving: None,
            fade: crate::ui::motion::Animated::new(1.),
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn step(&self) -> Step {
        self.steps[self.index]
    }

    /// The window's content height for a step: at least the first step's, growing with the browsers found. `safari` is
    /// the height of Safari's own row ([`Self::safari_height`]).
    fn height_for(
        step: Step,
        profiles: &[CoreDetectedImport],
        selected: Option<&CoreDetectedImport>,
        safari: f32,
    ) -> f32 {
        if step == Step::Look {
            // The toolbar's row, and with tabs along the top the one with their width.
            let rows = if prefs::tabs_on_top() { 2. } else { 1. };
            return LOOK_HEIGHT + rows * (ROW_NAME + ROW_NAME_GAP + OPTION_HEIGHT + CARD_GAP);
        }
        if step != Step::Import || profiles.is_empty() {
            return MINIMUM_HEIGHT;
        }
        let rows = profiles.len().div_ceil(5) as f32;
        let tiles = rows * 112. + (rows - 1.).max(0.) * 12.;
        let items = selected.map_or(4, |found| found.source.supported_items().len()).div_ceil(3) as f32;
        let checks = items * 16. + (items - 1.).max(0.) * 10.;
        let profiles_block = selected.filter(|found| found.profiles.len() > 1).map_or(0., |found| {
            let rows = found.profiles.len().div_ceil(2) as f32;
            24. + 16. + 10. + rows * 18. + (rows - 1.).max(0.) * 10.
        });
        let header: f32 = 15. + 6. + 36. + 8. + 16.;
        (64. + header + 28. + tiles + 24. + safari + profiles_block + checks + 24. + 36. + 32.)
            .max(MINIMUM_HEIGHT)
            .ceil()
    }

    /// What Safari's row over the items takes, with the gap under it: how to export, or the chosen ZIP beside its
    /// button; nothing for another browser.
    fn safari_height(&self, window: &mut Window) -> f32 {
        let safari =
            self.selected.is_some_and(|index| self.profiles[index].source.engine() == CoreImportEngine::Safari);
        if !safari {
            return 0.;
        }
        if self.safari_archive.is_some() {
            return BUTTON_HEIGHT + IMPORT_GAP;
        }
        let hint = t("browser.onboarding.safari_export_hint");
        let lines = theme::text_lines(&hint, HINT_FONT_SIZE, FontWeight::NORMAL, HINT_WIDTH, window);
        lines as f32 * super::settings::controls::line_height(HINT_FONT_SIZE) + IMPORT_GAP
    }

    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index + 1 < self.steps.len() {
            // A new step fades in over the one left, unless the person asks for less motion.
            if !openarc_native::reduce_motion() {
                self.leaving = Some(self.index);
                self.fade.jump(0.);
                self.fade.set(1., crate::ui::motion::Curve::EaseInOut(0.25));
            }
            self.index += 1;
            self.fit(window);
            cx.notify();
        } else {
            self.close(window, cx);
        }
    }

    /// The window keeps its width and its top edge, and takes the step's height.
    fn fit(&self, window: &mut Window) {
        let safari = self.safari_height(window);
        let mut height =
            Self::height_for(self.step(), &self.profiles, self.selected.map(|index| &self.profiles[index]), safari);
        if self.step() == Step::Import
            && let ImportState::Finished(result) = &self.import
        {
            let lines = theme::text_lines(result, RESULT_FONT_SIZE, RESULT_WEIGHT, RESULT_WIDTH, window);
            height += result_height(lines);
        }
        let mut bounds = window.bounds();
        if (f32::from(bounds.size.height) - height).abs() > 0.5 {
            bounds.size.height = px(height);
            crate::platform::place_window(window, bounds);
        }
    }

    /// A picture made once and kept under `key`.
    fn picture(&mut self, key: &str, make: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<gpui::Image>> {
        self.pictures
            .entry(key.to_owned())
            .or_insert_with(|| make().map(|png| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png))))
            .clone()
    }

    /// Text in a face GPUI cannot pick (the rounded heavy headlines): set by AppKit on macOS, by GPUI elsewhere.
    fn headline(&mut self, text: String, size: f32, color: u32, max_width: f32, centered: bool) -> AnyElement {
        let look = openarc_native::settings::TextLook {
            size: size as f64,
            weight: 0.56,
            rounded: true,
            color: [
                ((color >> 16) & 0xff) as f64 / 255.,
                ((color >> 8) & 0xff) as f64 / 255.,
                (color & 0xff) as f64 / 255.,
                1.,
            ],
            max_width: max_width as f64,
            centered,
        };
        let key = format!("headline:{text}:{size}:{color}:{max_width}:{centered}");
        let mut measured = None;
        let image = self.picture(&key, || {
            let (png, width, height) = openarc_native::settings::text_image(&text, look, 2.)?;
            measured = Some((width, height));
            Some(png)
        });
        let title = div()
            .id("browser.onboarding.title")
            .role(Role::Heading)
            .accessibility_id("browser.onboarding.title")
            .aria_label(text.clone())
            .flex_none();
        match image {
            Some(image) => {
                let (width, height) = measured.unwrap_or_else(|| image_size(&image));
                // What follows starts under the lines themselves.
                title
                    .mb(px(-look.below() as f32))
                    .child(gpui::img(image).w(px(width as f32)).h(px(height as f32)).flex_none())
                    .into_any_element()
            }
            None => title
                .max_w(px(max_width))
                .text_size(px(size))
                .line_height(px((size * 1.2).round()))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .when(centered, |text| text.text_center())
                .child(text)
                .into_any_element(),
        }
    }
}

/// An image's size in points, at 2 pixels a point.
fn image_size(image: &gpui::Image) -> (f64, f64) {
    image::load_from_memory(&image.bytes)
        .map(|decoded| (decoded.width() as f64 / 2., decoded.height() as f64 / 2.))
        .unwrap_or((0., 0.))
}

/// Text that VoiceOver reads too: `part` names it in the welcome.
fn spoken(part: &str, text: &str, shown: gpui::Div) -> gpui::Stateful<gpui::Div> {
    let id = SharedString::from(format!("browser.onboarding.{part}"));
    shown.id(id.clone()).role(Role::Label).accessibility_id(id).aria_label(text.to_owned())
}

/// Text in the system font.
fn label(text: impl Into<SharedString>, size: f32, weight: FontWeight, color: u32) -> gpui::Div {
    div()
        .text_size(px(size))
        .line_height(px(super::settings::controls::line_height(size)))
        .font_weight(weight)
        .text_color(rgb(color))
        .child(text.into())
}

#[derive(Clone, Copy, PartialEq)]
enum ButtonStyle {
    Primary,
    Quiet,
}

/// `BrowserOnboardingButton`: 36 pt high, 18 pt either side of the title; the red primary, at least 120 pt wide, or a
/// quiet one in the ink.
fn button(
    title: String,
    style: ButtonStyle,
    enabled: bool,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (fill, hover, pressed, text) = match style {
        ButtonStyle::Primary => (
            Some(rgb(palette::ACTION_RED)),
            Some(blend(rgb(palette::ACTION_RED), 0.08)),
            Some(blend(rgb(palette::ACTION_RED), 0.18)),
            Rgba { r: 1., g: 1., b: 1., a: 1. },
        ),
        ButtonStyle::Quiet => (
            None,
            Some(with_alpha(rgb(palette::INK), 0.06)),
            Some(with_alpha(rgb(palette::INK), 0.12)),
            rgb(palette::INK),
        ),
    };
    let text = if enabled { text } else { with_alpha(text, 0.45) };
    div()
        .id(SharedString::from(format!("browser.onboarding.button.{title}")))
        .role(Role::Button)
        .accessibility_id("browser.onboarding.button")
        .aria_label(SharedString::from(title.clone()))
        .flex_none()
        .h(px(BUTTON_HEIGHT))
        .min_w(px(if style == ButtonStyle::Primary { 120. } else { 64. }))
        .px(px(18.))
        .rounded(px(9.))
        .when_some(fill, |button, fill| button.bg(if enabled { fill } else { with_alpha(fill, 0.4) }))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.))
        .line_height(px(17.))
        .font_weight(if style == ButtonStyle::Primary { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .text_color(text)
        .child(title)
        .when(!enabled, |button| button.aria_disabled(true))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .when_some(hover, |button, hover| button.hover(move |style| style.bg(hover)))
                .when_some(pressed, |button, pressed| button.active(move |style| style.bg(pressed)))
                .on_click(press)
        })
}

fn blend(color: Rgba, black: f32) -> Rgba {
    Rgba { r: color.r * (1. - black), g: color.g * (1. - black), b: color.b * (1. - black), a: color.a }
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: color.a * alpha, ..color }
}

/// The app icon's arch over a shorter leg, in one color (`BrowserOnboardingArchMark`), as an SVG.
fn arch_mark_svg(color: u32) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="33 26 948 541"><path fill="#{color:06x}" d="M195 300C220.8 257.4 278.9 225 330 225C359.5 225 453 257.2 453 282C453 288.1 431.4 300.8 424 313L273.76 557.63Q268 567 257 567L44 567Q33 567 38.71 557.6Z M584 300C537.8 223.9 447.6 165 360 165C325.2 165 305.2 170 273 178C313 89.1 408.1 26 508 26C615.1 26 684.6 80.1 738 168L975.28 557.61Q981 567 970 567L757 567Q746 567 740.29 557.6Z"/></svg>"##
    )
}

/// An SVG drawn at `width` × `height` points, 2 pixels a point, as PNG.
fn rasterize(svg: &str, width: f32, height: f32) -> Option<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default()).ok()?;
    let (pixels_wide, pixels_high) = ((width * 2.) as u32, (height * 2.) as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pixels_wide, pixels_high)?;
    let tree_size = tree.size();
    let scale = (pixels_wide as f32 / tree_size.width()).min(pixels_high as f32 / tree_size.height());
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (pixels_wide as f32 - tree_size.width() * scale) / 2.,
        (pixels_high as f32 - tree_size.height() * scale) / 2.,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

/// White grain at up to 7 % over the brand's blue, as the blue field draws it: a picture the field's size.
fn grain(width: u32, height: u32) -> Option<Vec<u8>> {
    let mut state: u32 = 0x9e37_79b9;
    let mut pixels = image::RgbaImage::new(width, height);
    for pixel in pixels.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let alpha = (state % 19) as u8;
        *pixel = image::Rgba([255, 255, 255, alpha]);
    }
    let mut png = Vec::new();
    pixels.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.step_content(window, cx);
        let fade = self.fade.value();
        if self.fade.is_running() {
            window.request_animation_frame();
        } else {
            self.leaving = None;
        }
        // The step left, whole under the new one while that fades in: two faded steps would let the window's black
        // through and darken it halfway.
        let leaving = self.leaving.map(|index| {
            let shown = std::mem::replace(&mut self.index, index);
            let content = self.step_content(window, cx);
            self.index = shown;
            // Each step in an element of its own: two steps' buttons share their identifiers (Continue).
            div().id(("browser.onboarding.step", index)).absolute().inset_0().child(content)
        });
        div()
            .id("browser.onboarding")
            .role(Role::Group)
            .accessibility_id("browser.onboarding")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                match key.key.as_str() {
                    "enter" if !key.modifiers.modified() && !event.is_held => this.primary(window, cx),
                    // The import on its own has a Cancel button; the welcome's steps are left one by one.
                    "escape" if this.steps == [Step::Import] => this.close(window, cx),
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .relative()
            .size_full()
            .font_family(theme::ui_font_family())
            .children(leaving)
            .child(div().id(("browser.onboarding.step", self.index)).absolute().inset_0().opacity(fade).child(content))
            // Windows and Linux draw no title bar for this window: its empty places move it, and it closes from
            // its own button.
            .when(!cfg!(target_os = "macos"), |root| {
                root.window_control_area(gpui::WindowControlArea::Drag).child(self.close_button(cx))
            })
    }
}

impl Onboarding {
    /// The window's close button where the system draws none, in the step's ink.
    fn close_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let on_blue = matches!(self.step(), Step::Welcome | Step::Done);
        let ink = if on_blue { rgb(palette::CREAM) } else { rgb(palette::INK) };
        let hover = if on_blue { Rgba { r: 1., g: 1., b: 1., a: 0.16 } } else { Rgba { r: 0., g: 0., b: 0., a: 0.08 } };
        let cross = symbols::symbol("xmark", 12., Weight::Semibold);
        div()
            .id("browser.onboarding.close")
            .role(Role::Button)
            .aria_label(SharedString::from(t("browser.command_bar.close")))
            .absolute()
            .top(px(10.))
            .right(px(10.))
            .size(px(28.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .hover(move |button| button.bg(hover))
            .child(svg().path(cross.path).w(cross.size.width).h(cross.size.height).text_color(ink))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .into_any_element()
    }

    /// Closes the window as its title bar's button does on the Mac: the welcome counts as done.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish(self.steps == [Step::Import], cx);
        window.remove_window();
    }
}

impl Onboarding {
    fn step_content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.step() {
            Step::Welcome => self.welcome(window, cx),
            Step::Import => self.import_step(window, cx),
            Step::TopSites => self.top_sites_step(window, cx),
            Step::Blocker => self.blocker_step(window, cx),
            Step::Theme => self.theme_step(window, cx),
            Step::Look => self.look(window, cx),
            Step::DefaultBrowser => self.default_browser(window, cx),
            Step::Done => self.done(window, cx),
        }
    }
}

impl Onboarding {
    /// The blue bookends: centered cream type on the grained blue field, 8 pt below the middle.
    fn blue_step(&mut self, children: Vec<AnyElement>, window: &Window) -> AnyElement {
        let bounds = window.bounds();
        let (width, height) = (f32::from(bounds.size.width) as u32 * 2, f32::from(bounds.size.height) as u32 * 2);
        let grain = self.picture(&format!("grain:{width}x{height}"), || grain(width, height));
        div()
            .relative()
            .size_full()
            .bg(rgb(palette::BRAND_BLUE))
            .when_some(grain, |field, grain| field.child(gpui::img(grain).absolute().top_0().left_0().size_full()))
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left_0()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .children(children),
            )
            .into_any_element()
    }

    fn mark(&mut self, width: f32, height: f32) -> AnyElement {
        let mark = self.picture(&format!("mark:{width}"), || rasterize(&arch_mark_svg(palette::CREAM), width, height));
        match mark {
            Some(mark) => gpui::img(mark).w(px(width)).h(px(height)).flex_none().into_any_element(),
            None => div().w(px(width)).h(px(height)).into_any_element(),
        }
    }

    fn welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mark = self.mark(56., 32.);
        let title = self.headline(t("browser.onboarding.welcome_title"), 46., palette::CREAM, 600., true);
        let subtitle = div().max_w(px(480.)).text_center().child(label(
            t("browser.onboarding.welcome_subtitle"),
            16.,
            FontWeight::NORMAL,
            palette::CREAM,
        ));
        let start = button(
            t("browser.onboarding.get_started"),
            ButtonStyle::Primary,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        self.blue_step(
            vec![
                mark,
                div().mt(px(28.)).child(title).into_any_element(),
                div().mt(px(22.)).child(subtitle).into_any_element(),
                div().mt(px(32.)).child(start).into_any_element(),
            ],
            window,
        )
    }

    /// A working step on paper with the step counter, title, subtitle, body and actions.
    fn paper_step(
        &mut self,
        title: String,
        subtitle: Option<String>,
        body: Option<AnyElement>,
        note: Option<String>,
        actions: Vec<AnyElement>,
    ) -> AnyElement {
        let mut header = self.step_counter();
        header = header.child(self.headline(title, 30., palette::BRAND_BLUE, 640., false));
        if let Some(subtitle) = subtitle {
            let shown = label(subtitle.clone(), 14., FontWeight::NORMAL, palette::MUTED);
            header = header.child(spoken("subtitle", &subtitle, div().mt(px(8.)).max_w(px(560.)).child(shown)));
        }
        let mut column = div().absolute().top(px(64.)).left(px(48.)).right(px(48.)).flex().flex_col().child(header);
        if let Some(body) = body {
            column = column.child(div().mt(px(28.)).child(body));
        }
        div()
            .relative()
            .size_full()
            .bg(rgb(palette::PAPER))
            .child(column)
            .when_some(note, |paper, note| {
                paper.child(
                    div().absolute().left(px(48.)).bottom(px(32.)).h(px(36.)).w(px(380.)).flex().items_center().child(
                        spoken(
                            "note",
                            &note,
                            div().w(px(380.)).child(label(note.clone(), 12., FontWeight::NORMAL, palette::MUTED)),
                        ),
                    ),
                )
            })
            .child(div().absolute().right(px(40.)).bottom(px(32.)).flex().flex_row().gap(px(10.)).children(actions))
            .into_any_element()
    }

    fn import_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let active = window.is_window_active();
        let leaving = t(if self.steps.len() == 1 { "browser.action.cancel" } else { "browser.onboarding.skip" });
        if self.profiles.is_empty() {
            let next = button(
                t("browser.onboarding.continue"),
                ButtonStyle::Primary,
                true,
                cx.listener(|this, _, window, cx| this.advance(window, cx)),
            );
            return self.paper_step(
                t("browser.onboarding.import_title"),
                Some(t("browser.onboarding.import_nothing")),
                None,
                None,
                vec![next.into_any_element()],
            );
        }
        let choosing = matches!(self.import, ImportState::Choosing);
        // Browser tiles, five to a row.
        let mut rows = div().flex().flex_col().gap(px(12.));
        let mut row = div().flex().flex_row().gap(px(12.));
        for index in 0..self.profiles.len() {
            if index > 0 && index % 5 == 0 {
                rows = rows.child(row);
                row = div().flex().flex_row().gap(px(12.));
            }
            row = row.child(self.browser_tile(index, cx));
        }
        rows = rows.child(row);
        let mut body = div().flex().flex_col().gap(px(IMPORT_GAP)).child(rows);
        let selected = self.selected.map(|index| self.profiles[index].clone());
        if let Some(found) = &selected {
            if found.source.engine() == CoreImportEngine::Safari {
                // Which exported ZIP, with a way to choose another, or how to get one.
                body = body.child(match &self.safari_archive {
                    None => {
                        let hint = t("browser.onboarding.safari_export_hint");
                        let shown = label(hint.clone(), HINT_FONT_SIZE, FontWeight::NORMAL, palette::INK);
                        spoken("hint", &hint, div().max_w(px(HINT_WIDTH)).child(shown))
                    }
                    Some(archive) => {
                        let name =
                            archive.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        let change = button(
                            t("browser.onboarding.choose_another"),
                            ButtonStyle::Quiet,
                            choosing,
                            cx.listener(|this, _, window, cx| this.choose_safari_archive(window, cx)),
                        );
                        let shown = label(name.clone(), 13., FontWeight::MEDIUM, palette::INK);
                        div()
                            .id("browser.onboarding.safari-archive")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(spoken("archive", &name, div().max_w(px(400.)).child(shown)))
                            .child(change)
                    }
                });
            } else if found.profiles.len() > 1 {
                let boxes = found
                    .profiles
                    .iter()
                    .map(|profile| {
                        let directory = profile.directory.clone();
                        let on = !self.skipped_profiles.contains(&directory);
                        checkbox(
                            format!("browser.onboarding.profile.{directory}"),
                            profile.name.clone(),
                            on,
                            choosing,
                            active,
                            cx.listener(move |this, _, _, cx| {
                                if let Some(position) =
                                    this.skipped_profiles.iter().position(|skipped| *skipped == directory)
                                {
                                    this.skipped_profiles.remove(position);
                                } else {
                                    this.skipped_profiles.push(directory.clone());
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .collect();
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(spoken(
                            "profiles",
                            &t("browser.onboarding.profiles"),
                            label(t("browser.onboarding.profiles"), 13., FontWeight::SEMIBOLD, palette::INK),
                        ))
                        .child(grid(2, 330., boxes)),
                );
            }
            let supported = found.source.supported_items();
            let boxes = ITEMS
                .iter()
                .filter(|(item, ..)| supported.contains(item))
                .map(|(item, id, title)| {
                    let item = *item;
                    checkbox(
                        format!("browser.onboarding.item.{id}"),
                        t(title),
                        !self.unchecked.contains(&item),
                        choosing,
                        active,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(position) = this.unchecked.iter().position(|unchecked| *unchecked == item) {
                                this.unchecked.remove(position);
                            } else {
                                this.unchecked.push(item);
                            }
                            cx.notify();
                        }),
                    )
                })
                .collect();
            body = body.child(grid(3, 200., boxes));
        }
        let ready = self.import_ready();
        let actions = match &self.import {
            ImportState::Choosing => {
                let name = selected.as_ref().map(|found| found.source.browser_name()).unwrap_or_default();
                let skip = button(
                    leaving,
                    ButtonStyle::Quiet,
                    true,
                    cx.listener(|this, _, window, cx| this.advance(window, cx)),
                );
                let title = if self.needs_safari_archive() {
                    t("browser.onboarding.choose_safari_export")
                } else {
                    tf("browser.onboarding.import_from", &[name])
                };
                let import = button(title, ButtonStyle::Primary, ready, Self::press_primary(cx));
                vec![skip.into_any_element(), import.into_any_element()]
            }
            ImportState::Running => {
                let name = selected.as_ref().map(|found| found.source.browser_name()).unwrap_or_default();
                let text = tf("browser.onboarding.importing", &[name]);
                let shown = label(text.clone(), 13., FontWeight::NORMAL, palette::MUTED);
                vec![spoken("result", &text, shown).into_any_element()]
            }
            ImportState::Finished(result) => {
                let nothing = *result == t("browser.onboarding.import_nothing_done");
                let shown = label(result.clone(), RESULT_FONT_SIZE, RESULT_WEIGHT, palette::INK);
                body = body.child(spoken("result", result, div().w(px(RESULT_WIDTH)).child(shown)));
                let next = button(
                    t("browser.onboarding.continue"),
                    ButtonStyle::Primary,
                    true,
                    cx.listener(|this, _, window, cx| this.advance(window, cx)),
                );
                if nothing {
                    // Nothing came: most often a keychain prompt was refused, which a retry asks again.
                    let again = button(
                        t("browser.onboarding.try_again"),
                        ButtonStyle::Quiet,
                        true,
                        cx.listener(|this, _, window, cx| this.run_import(window, cx)),
                    );
                    vec![again.into_any_element(), next.into_any_element()]
                } else {
                    vec![next.into_any_element()]
                }
            }
        };
        let note = selected
            .as_ref()
            .filter(|found| {
                !matches!(self.import, ImportState::Finished(_))
                    && found.source.engine() == CoreImportEngine::Chromium
                    && found.source.keychain_service().is_some()
            })
            .map(|_| t("browser.onboarding.import_note"));
        self.paper_step(
            t("browser.onboarding.import_title"),
            Some(t("browser.onboarding.import_subtitle")),
            Some(body.into_any_element()),
            note,
            actions,
        )
    }

    /// A browser found here: its icon, its name and when it was last used.
    fn browser_tile(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let found = self.profiles[index].clone();
        let selected = self.selected == Some(index);
        let icon = self.picture(&format!("browser-icon:{}", found.source.id()), || {
            super::settings::import::browser_icon(found.source, 48., 2.)
        });
        let ago = found.last_used.map(super::settings::relative_time);
        let detail = ago.as_deref().map(|ago| tf("browser.onboarding.used_ago", &[ago]));
        // The tile holds one short line: a language with a longer sentence shows the time alone.
        let line = detail.clone().filter(|detail| detail.chars().count() <= 20).or(ago);
        let ink = rgb(palette::INK);
        div()
            .id(SharedString::from(format!("browser.onboarding.browser.{}", found.source.id())))
            .role(Role::RadioButton)
            .accessibility_id(SharedString::from(format!("browser.onboarding.browser.{}", found.source.id())))
            // Its name and when it was used, as `BrowserOnboardingBrowserTile` reads.
            .aria_label(SharedString::from(
                std::iter::once(found.source.browser_name()).chain(detail.as_deref()).collect::<Vec<_>>().join(", "),
            ))
            .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
            .flex_none()
            .w(px(132.))
            .h(px(112.))
            .p(px(1.))
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded(px(13.))
                    .bg(rgb(palette::TILE))
                    .hover(|tile| tile.bg(rgb(palette::TILE_HOVER)))
                    // The selection's 2 pt stroke lies on the tile's edge, half outside it, and moves nothing in it.
                    .when(selected, |tile| {
                        tile.child(
                            div()
                                .absolute()
                                .left(px(-1.))
                                .top(px(-1.))
                                .right(px(-1.))
                                .bottom(px(-1.))
                                .rounded(px(14.))
                                .border_2()
                                .border_color(rgb(palette::BRAND_BLUE)),
                        )
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(15.))
                    .child(match icon {
                        Some(icon) => gpui::img(icon).size(px(48.)).into_any_element(),
                        None => div()
                            .size(px(40.))
                            .m(px(4.))
                            .rounded(px(9.))
                            .bg(with_alpha(ink, 0.1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(label(
                                browser_initials(found.source.browser_name()),
                                17.,
                                FontWeight::SEMIBOLD,
                                palette::INK,
                            ))
                            .into_any_element(),
                    })
                    .child(div().mt(px(6.)).w(px(116.)).text_center().truncate().child(label(
                        found.source.browser_name().to_owned(),
                        13.,
                        FontWeight::SEMIBOLD,
                        palette::INK,
                    )))
                    .when_some(line, |tile, line| {
                        tile.child(div().mt(px(1.)).w(px(120.)).text_center().truncate().child(label(
                            line,
                            11.,
                            FontWeight::NORMAL,
                            palette::MUTED,
                        )))
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.selected != Some(index) && !matches!(this.import, ImportState::Running) {
                    this.selected = Some(index);
                    this.import = ImportState::Choosing;
                    this.fit(window);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// Chooses the browser Settings named, unless an import runs (`BrowserOnboardingWindow.select(source:)`).
    fn select_source(&mut self, source: CoreImportSource, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.import, ImportState::Running) {
            return;
        }
        if source.engine() == CoreImportEngine::Safari && !self.profiles.iter().any(|found| found.source == source) {
            self.profiles = detected(Some(source));
        }
        if let Some(index) = self.profiles.iter().position(|found| found.source == source) {
            self.selected = Some(index);
            self.import = ImportState::Choosing;
            self.fit(window);
            cx.notify();
        }
    }

    /// Asks for the ZIP Safari exported, which then stands in for its profile (`chooseArchive`).
    fn choose_safari_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A ZIP, with how to export one, in a sheet on the welcome on macOS.
        let title = t("browser.onboarding.choose_safari_export");
        let message = t("browser.onboarding.safari_export_hint");
        let panel = crate::ui::dialogs::FilePanel { types: &["public.zip-archive"], title: &title, message: &message };
        let paths = crate::ui::dialogs::open_paths(window, cx, false, &panel);
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Some(paths) = paths.await else { return };
            let Some(archive) = paths.into_iter().next() else { return };
            cx.update_window(handle, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.safari_archive = Some(archive);
                    this.import = ImportState::Choosing;
                    this.fit(window);
                    cx.notify();
                })
            })
            .ok();
        })
        .detach();
    }

    /// Whether the chosen browser is Safari, whose data comes from the ZIP it exports, chosen first.
    fn needs_safari_archive(&self) -> bool {
        self.selected.is_some_and(|index| self.profiles[index].source.engine() == CoreImportEngine::Safari)
            && self.safari_archive.is_none()
    }

    /// Whether the import step's main button can be pressed: a browser is chosen, and a profile of one with several.
    fn import_ready(&self) -> bool {
        self.selected.is_some_and(|index| {
            let profiles = &self.profiles[index].profiles;
            profiles.len() <= 1 || profiles.iter().any(|profile| !self.skipped_profiles.contains(&profile.directory))
        })
    }

    /// What the step's main button does, which Return presses too.
    fn primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step() {
            Step::Import if !self.profiles.is_empty() => match self.import {
                ImportState::Choosing if self.needs_safari_archive() => return self.choose_safari_archive(window, cx),
                ImportState::Choosing if self.import_ready() => return self.run_import(window, cx),
                ImportState::Choosing | ImportState::Running => return,
                ImportState::Finished(_) => {}
            },
            Step::TopSites if !self.chose_sites() => return,
            Step::TopSites => self.add_top_sites(cx),
            Step::Theme => {
                if let (Some(target), Some(editor)) = (self.import_target, &self.theme_editor) {
                    let theme = editor.read(cx).theme().clone();
                    windows::set_selected_space_theme(target, &theme, cx);
                }
            }
            Step::DefaultBrowser if !openarc_native::settings::is_default_browser() => {
                crate::ui::default_browser_prompt::make_default();
            }
            _ => {}
        }
        self.advance(window, cx);
    }

    fn press_primary(cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(|this, _, window, cx| this.primary(window, cx))
    }

    fn chose_sites(&self) -> bool {
        let sites = &self.top_sites;
        sites.favorites.iter().chain(&sites.pinned).any(|site| !self.declined_sites.contains(&site.url_string))
    }

    fn add_top_sites(&self, cx: &mut Context<Self>) {
        let pick = |sites: &[openarc_core::top_sites::CoreTopSite]| -> Vec<(String, String)> {
            sites
                .iter()
                .filter(|site| !self.declined_sites.contains(&site.url_string))
                .map(|site| (site.title.clone(), site.url_string.clone()))
                .collect()
        };
        if let Some(target) = self.site_target {
            let (favorites, pinned) = (pick(&self.top_sites.favorites), pick(&self.top_sites.pinned));
            crate::ui::window::windows::add_suggested_sites(target, &favorites, &pinned, cx);
        }
    }

    /// Imports what the person ticked from the chosen browser (`ui::settings::import::run`), showing the progress
    /// line meanwhile and the result after.
    fn run_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.import, ImportState::Running) {
            return;
        }
        let Some(mut found) = self.selected.map(|index| self.profiles[index].clone()) else { return };
        if found.source.engine() == CoreImportEngine::Safari {
            // The exported ZIP is Safari's profile.
            let Some(archive) = &self.safari_archive else { return };
            found.profile_directory = archive.to_string_lossy().into_owned();
            found.profiles.clear();
        }
        let items: Vec<CoreImportItem> =
            found.source.supported_items().into_iter().filter(|item| !self.unchecked.contains(item)).collect();
        let Some(target) = self.import_target else { return };
        let request = super::settings::import::Request { found, skipped: self.skipped_profiles.clone(), items };
        self.import = ImportState::Running;
        self.fit(window);
        cx.notify();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = super::settings::import::run(target, request, cx).await;
            cx.update_window(handle, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.site_target = result.target;
                    this.offer_top_sites(result.sites);
                    this.import = ImportState::Finished(result.line);
                    // The full report can wrap across several lines above the buttons.
                    this.fit(window);
                    cx.notify();
                })
            })
            .ok();
        })
        .detach();
    }

    /// The sites most visited in the history just imported, offered in a step of their own after the import when
    /// there are any and the step is not there yet.
    fn offer_top_sites(&mut self, sites: openarc_core::top_sites::CoreTopSiteSuggestions) {
        self.top_sites = sites;
        self.declined_sites.clear();
        let offered = !self.top_sites.favorites.is_empty() || !self.top_sites.pinned.is_empty();
        let present = self.steps.contains(&Step::TopSites);
        if offered && !present {
            let after = self.steps.iter().position(|step| *step == Step::Import).map_or(self.steps.len(), |at| at + 1);
            self.steps.insert(after, Step::TopSites);
        } else if !offered && present {
            self.steps.retain(|step| *step != Step::TopSites);
        }
    }

    /// The offer: a column of Favorites and one of pinned tabs, each site checked until the person unchecks it.
    fn top_sites_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let active = window.is_window_active();
        let column = |title: String,
                      kind: &str,
                      sites: &[openarc_core::top_sites::CoreTopSite],
                      this: &Self,
                      cx: &mut Context<Self>| {
            let mut column = div().flex().flex_col().w(px(330.)).gap(px(10.)).child(label(
                title,
                13.,
                FontWeight::SEMIBOLD,
                palette::INK,
            ));
            for site in sites {
                let url = site.url_string.clone();
                let on = !this.declined_sites.contains(&url);
                let host = site.host.clone();
                column = column.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(
                            checkbox(
                                format!("browser.onboarding.{kind}.{host}"),
                                site.title.clone(),
                                on,
                                true,
                                active,
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(at) = this.declined_sites.iter().position(|declined| *declined == url) {
                                        this.declined_sites.remove(at);
                                    } else {
                                        this.declined_sites.push(url.clone());
                                    }
                                    cx.notify();
                                }),
                            )
                            .flex_shrink(1.)
                            .min_w_0(),
                        )
                        .child(div().flex_none().max_w(px(155.)).truncate().child(label(
                            host,
                            12.,
                            FontWeight::NORMAL,
                            palette::MUTED,
                        ))),
                );
            }
            column
        };
        let favorites = self.top_sites.favorites.clone();
        let pinned = self.top_sites.pinned.clone();
        let mut body = div().flex().flex_row().gap(px(28.));
        if !favorites.is_empty() {
            body = body.child(column(t("browser.onboarding.top_sites_favorites"), "favorite", &favorites, self, cx));
        }
        if !pinned.is_empty() {
            body = body.child(column(t("browser.onboarding.top_sites_pinned"), "pinned", &pinned, self, cx));
        }
        let chosen = self.chose_sites();
        let skip = button(
            t("browser.onboarding.skip"),
            ButtonStyle::Quiet,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        let add = button(t("browser.onboarding.top_sites_add"), ButtonStyle::Primary, chosen, Self::press_primary(cx));
        self.paper_step(
            t("browser.onboarding.top_sites_title"),
            Some(t("browser.onboarding.top_sites_subtitle")),
            Some(body.into_any_element()),
            None,
            vec![skip.into_any_element(), add.into_any_element()],
        )
    }

    /// The blocker built in: its three lists, on unless the person turned one off, each changed at once as Settings ▸
    /// General ▸ Privacy changes it.
    fn blocker_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let active = window.is_window_active();
        let settings = crate::content_blocking::stored_settings();
        let card = |id: &str,
                    title: &str,
                    on: bool,
                    drawing: Drawing,
                    change: fn(&mut openarc_core::content_blocking::blocker::CoreContentBlockingSettings, bool),
                    cx: &mut Context<Self>| {
            picture_card(
                format!("browser.onboarding.{id}"),
                t(title),
                on,
                active,
                drawings::draw(drawing, BLOCKER_CARD - 2. * CARD_INSET, 132., CARD_PICTURE_RADIUS, &paint()),
                Some(t(&format!("{title}.detail"))),
                cx.listener(move |_, _, _, cx| {
                    let mut settings = crate::content_blocking::stored_settings();
                    change(&mut settings, !on);
                    let data = openarc_core::preferences::content_blocking_settings_write(settings);
                    prefs::set_data(prefs::key::CONTENT_BLOCKING, Some(&data));
                    crate::content_blocking::reload_settings();
                    cx.notify();
                }),
            )
            .w(px(BLOCKER_CARD))
        };
        // Three lists of one rank, so three cards of one size; each picture is the page as the list leaves it.
        let boxes = div()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(px(CARD_GAP))
            .child(card(
                "block-ads",
                "browser.settings.privacy.block_ads",
                settings.blocks_ads,
                Drawing::Ads { blocked: settings.blocks_ads },
                |settings, on| settings.blocks_ads = on,
                cx,
            ))
            .child(card(
                "block-trackers",
                "browser.settings.privacy.block_trackers",
                settings.blocks_trackers,
                Drawing::Trackers { blocked: settings.blocks_trackers },
                |settings, on| settings.blocks_trackers = on,
                cx,
            ))
            .child(card(
                "block-cookie-banners",
                "browser.settings.privacy.block_cookie_banners",
                settings.blocks_cookie_banners,
                Drawing::CookieBanners { blocked: settings.blocks_cookie_banners },
                |settings, on| settings.blocks_cookie_banners = on,
                cx,
            ));
        let next = button(
            t("browser.onboarding.continue"),
            ButtonStyle::Primary,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        self.paper_step(
            t("browser.onboarding.blocker_title"),
            Some(t("browser.onboarding.blocker_subtitle")),
            Some(boxes.into_any_element()),
            None,
            vec![next.into_any_element()],
        )
    }

    fn step_counter(&self) -> gpui::Div {
        let counted: Vec<Step> =
            self.steps.iter().copied().filter(|step| !matches!(step, Step::Welcome | Step::Done)).collect();
        let mut header = div().flex().flex_col();
        if counted.len() > 1
            && let Some(index) = counted.iter().position(|step| *step == self.step())
        {
            let text = tf("browser.onboarding.step_counter", &[&(index + 1).to_string(), &counted.len().to_string()]);
            let shown = label(text.clone(), 12., FontWeight::MEDIUM, palette::MUTED);
            header = header.child(spoken("counter", &text, shown));
            header = header.child(div().h(px(6.)));
        }
        header
    }

    fn theme_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use super::{
            space_theme,
            theme_editor::{ThemeEditor, ThemeEditorEvent},
        };
        if self.theme_editor.is_none() {
            let initial =
                self.import_target.and_then(|target| target.read(cx).ok()?.shown_space_theme()).or_else(|| {
                    let swatch =
                        openarc_core::space_theme::presets().into_iter().flatten().find(|s| s.color_count > 1)?;
                    Some(openarc_core::space_theme::preset(swatch.key, swatch.color_count as i64, swatch.wheel))
                });
            let editor = cx.new(|cx| ThemeEditor::new(initial, cx));
            cx.subscribe(&editor, |_, _, event, cx| {
                if matches!(event, ThemeEditorEvent::Changed { .. }) {
                    cx.notify();
                }
            })
            .detach();
            self.theme_editor = Some(editor);
        }
        let editor = self.theme_editor.clone().unwrap();
        let draft = editor.read(cx).theme().clone();
        let dark = theme::Theme::for_window(window).dark;
        let chrome = space_theme::sidebar_theme(&draft, dark);
        let preview_size = size(px(336.), px(200.));
        let mut sidebar = div().relative().w(px(116.)).flex_none().flex().flex_col().gap(px(6.)).pt(px(6.));
        let mut lights = div().flex().gap(px(4.)).pl(px(6.)).mb(px(10.));
        for color in [0xff605c, 0xffbd44, 0x00ca4e] {
            lights = lights.child(div().size(px(7.)).rounded_full().bg(rgb(color)));
        }
        sidebar = sidebar.child(lights);
        for (index, title) in [t("browser.sidebar.new_tab"), "OpenArc".into()].into_iter().enumerate() {
            sidebar = sidebar.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(6.))
                    .h(px(24.))
                    .rounded(px(6.))
                    .when(index == 1, |row| row.bg(chrome.row_selected))
                    .text_color(chrome.sidebar_row_text)
                    .text_size(px(11.))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(if index == 0 { "+" } else { "●" })
                    .child(title),
            );
        }
        let preview = div()
            .relative()
            .w(preview_size.width)
            .h(preview_size.height)
            .flex_none()
            .rounded(px(14.))
            .bg(chrome.solid_background)
            .overflow_hidden()
            .flex()
            .gap(px(6.))
            .p(px(7.))
            .children(space_theme::background_layer(&draft, preview_size, dark, 1., px(14.)))
            .child(sidebar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .rounded(px(8.))
                    .bg(rgb(palette::BRAND_BLUE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.mark(49., 28.)),
            );
        let skip = button(
            t("browser.onboarding.skip"),
            ButtonStyle::Quiet,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        let next = button(t("browser.onboarding.continue"), ButtonStyle::Primary, true, Self::press_primary(cx));
        div()
            .relative()
            .size_full()
            .bg(rgb(palette::PAPER))
            .child(
                div()
                    .absolute()
                    .left(px(44.))
                    .top(px(54.))
                    .w(px(336.))
                    .flex()
                    .flex_col()
                    .child(self.step_counter())
                    .child(self.headline(t("browser.onboarding.theme_title"), 26., palette::BRAND_BLUE, 336., false))
                    .child(div().mt(px(10.)).child(label(
                        t("browser.onboarding.theme_subtitle"),
                        14.,
                        FontWeight::NORMAL,
                        palette::MUTED,
                    )))
                    .child(div().mt(px(28.)).child(preview)),
            )
            .child(div().absolute().left(px(44.)).bottom(px(36.)).flex().gap(px(10.)).child(next).child(skip))
            .child(div().absolute().right(px(46.)).top(px(26.)).child(editor))
            .into_any_element()
    }

    /// Where the tabs are, as large pictures of the window, with the two bars shown in them as they are chosen below.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let active = window.is_window_active();
        let top = prefs::tabs_on_top();
        let side = if top { "top" } else { prefs::choice(prefs::key::SIDEBAR_POSITION, &["left", "right"], "left") };
        let card = (2. * LOOK_CARD + CARD_GAP - 2. * CARD_GAP) / 3.;
        let toolbar = match appearance::toolbar_state() {
            "page" => Toolbar::Page,
            "openarc" => Toolbar::Window,
            _ => Toolbar::None,
        };
        let bookmarks_on = prefs::flag(prefs::key::BOOKMARKS_BAR, false);
        let choice = |value: &'static str, title: String, cx: &mut Context<Self>| {
            let selected = side == value;
            let drawing =
                Drawing::Window { top: value == "top", right: value == "right", toolbar, bookmarks: bookmarks_on };
            let picture = drawings::draw(drawing, card - 2. * CARD_INSET, 110., CARD_PICTURE_RADIUS, &paint());
            div()
                .id(SharedString::from(format!("browser.onboarding.sidebar.{value}")))
                .role(Role::RadioButton)
                .accessibility_id(SharedString::from(format!("browser.onboarding.sidebar.{value}")))
                .aria_label(SharedString::from(title.clone()))
                .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                .relative()
                .w(px(card))
                .p(px(CARD_INSET))
                .rounded(px(14.))
                .bg(rgb(palette::TILE))
                .hover(|tile| tile.bg(rgb(palette::TILE_HOVER)))
                .when(selected, |tile| tile.child(ring()))
                .child(picture)
                .child(div().py(px(7.)).text_center().child(label(
                    title,
                    13.,
                    if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL },
                    palette::INK,
                )))
                .on_click(cx.listener(move |this, _, window, cx| {
                    prefs::set_tabs_on_top(value == "top");
                    if value != "top" {
                        prefs::set_text(prefs::key::SIDEBAR_POSITION, Some(value));
                    }
                    this.fit(window);
                    crate::ui::window::windows::redraw_all(cx);
                    cx.notify();
                }))
        };
        let pictures = div()
            .flex()
            .flex_row()
            .gap(px(CARD_GAP))
            .child(choice("left", t("browser.onboarding.sidebar_left"), cx))
            .child(choice("right", t("browser.onboarding.sidebar_right"), cx))
            .child(choice("top", t("browser.onboarding.tabs_on_top"), cx));
        // What more tabs along the top than fit do.
        let widths = top.then(|| {
            let options = [("shrink", Drawing::TabsShrink), ("scroll", Drawing::TabsScroll)]
                .map(|(value, drawing)| (value, t(&format!("browser.settings.top_tabs_width.{value}")), drawing));
            let chosen = if prefs::top_tabs_scroll() { "scroll" } else { "shrink" };
            let pick = |value| prefs::set_text(prefs::key::TOP_TABS_WIDTH, Some(value));
            Self::choice_row("tabs-width", t("browser.settings.top_tabs_width"), &options, chosen, pick, cx)
        });
        let toolbars = appearance::toolbar_options().map(|(value, title, drawing)| (value, t(title), drawing));
        let toolbars = Self::choice_row(
            "toolbar",
            t("browser.settings.toolbar"),
            &toolbars,
            appearance::toolbar_state(),
            appearance::set_toolbar,
            cx,
        );
        let title = t("browser.settings.content.show_bookmarks_bar");
        let bookmarks = checked("browser.onboarding.bookmarks".to_owned(), &title, bookmarks_on)
            .w_full()
            .p(px(CARD_INSET))
            .pr(px(14.))
            .rounded(px(14.))
            .bg(rgb(palette::TILE))
            .hover(|tile| tile.bg(rgb(palette::TILE_HOVER)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .child(drawings::draw(appearance::bookmarks_drawing(), 96., 60., CARD_PICTURE_RADIUS, &paint()))
            .child(div().flex_1().min_w_0().child(label(title, 13., FontWeight::NORMAL, palette::INK)))
            .child(check_box(bookmarks_on, active))
            .on_click(cx.listener(move |_, _, _, cx| {
                prefs::set_flag(prefs::key::BOOKMARKS_BAR, !bookmarks_on);
                // The browser window behind the welcome shows the bar at once.
                crate::ui::window::windows::redraw_all(cx);
                cx.notify();
            }));
        let next = button(
            t("browser.onboarding.continue"),
            ButtonStyle::Primary,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        self.paper_step(
            t("browser.onboarding.look_title"),
            Some(t("browser.onboarding.look_subtitle")),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(CARD_GAP))
                    .child(pictures)
                    .children(widths)
                    .child(toolbars)
                    .child(bookmarks)
                    .into_any_element(),
            ),
            None,
            vec![next.into_any_element()],
        )
    }

    /// A row of small pictures under its name, of which one is chosen: each option's value, title and picture.
    fn choice_row(
        id: &str,
        name: String,
        options: &[(&'static str, String, Drawing)],
        chosen: &str,
        pick: fn(&'static str),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let count = options.len() as f32;
        let card = (2. * LOOK_CARD + CARD_GAP - (count - 1.) * CARD_GAP) / count;
        let cards = options.iter().map(|(value, title, drawing)| {
            let value = *value;
            let selected = chosen == value;
            let id = SharedString::from(format!("browser.onboarding.{id}.{value}"));
            let weight = if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
            // Lets the line break after a hyphen: "OpenArc-Symbolleiste" is wider than its card.
            let shown = title.replace('-', "-\u{200b}");
            div()
                .id(id.clone())
                .role(Role::RadioButton)
                .accessibility_id(id)
                .aria_label(SharedString::from(title.clone()))
                .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                .relative()
                .w(px(card))
                .p(px(CARD_INSET))
                .pr(px(10.))
                .rounded(px(14.))
                .bg(rgb(palette::TILE))
                .hover(|tile| tile.bg(rgb(palette::TILE_HOVER)))
                .when(selected, |tile| tile.child(ring()))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .child(drawings::draw(*drawing, 96., 60., CARD_PICTURE_RADIUS, &paint()))
                .child(div().flex_1().min_w_0().child(label(shown, 13., weight, palette::INK)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    pick(value);
                    // The browser window behind the welcome shows the choice at once.
                    crate::ui::window::windows::redraw_all(cx);
                    cx.notify();
                }))
        });
        let cards = div().flex().flex_row().items_stretch().gap(px(CARD_GAP)).children(cards);
        div()
            .flex()
            .flex_col()
            .gap(px(ROW_NAME_GAP))
            .child(div().h(px(ROW_NAME)).child(label(name, 13., FontWeight::SEMIBOLD, palette::INK)))
            .child(cards)
    }

    fn default_browser(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if openarc_native::settings::is_default_browser() {
            let next = button(
                t("browser.onboarding.continue"),
                ButtonStyle::Primary,
                true,
                cx.listener(|this, _, window, cx| this.advance(window, cx)),
            );
            return self.paper_step(
                t("browser.onboarding.default_done"),
                None,
                None,
                None,
                vec![next.into_any_element()],
            );
        }
        let not_now = button(
            t("browser.onboarding.not_now"),
            ButtonStyle::Quiet,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        let set = button(t("browser.onboarding.set_default"), ButtonStyle::Primary, true, Self::press_primary(cx));
        self.paper_step(
            t("browser.onboarding.default_title"),
            Some(t("browser.onboarding.default_subtitle")),
            None,
            None,
            vec![not_now.into_any_element(), set.into_any_element()],
        )
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tips = [
            ("⌘T", "browser.onboarding.tip_command_bar"),
            ("⌘S", "browser.onboarding.tip_sidebar"),
            ("⌃⇧=", "browser.onboarding.tip_split"),
            ("⇧⌘D", "browser.onboarding.tip_toolbar"),
        ];
        let cream = rgb(palette::CREAM);
        let grid = div().flex().flex_col().gap(px(12.)).children(tips.iter().map(|(keys, tip)| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.))
                .child(
                    // Windows' and Linux's names ("Ctrl+Shift+D") are wider than the Mac's glyphs.
                    div().w(px(if cfg!(target_os = "macos") { 64. } else { 120. })).flex().justify_end().child(
                        div()
                            .h(px(28.))
                            .min_w(px(44.))
                            .px(px(10.))
                            .rounded(px(5.))
                            .border(px(1.5))
                            .border_color(with_alpha(cream, 0.8))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(label(
                                crate::ui::shortcut_text::from_mac(keys),
                                14.,
                                FontWeight::SEMIBOLD,
                                palette::CREAM,
                            )),
                    ),
                )
                .child(label(t(tip), 14., FontWeight::NORMAL, palette::CREAM))
        }));
        let mark = self.mark(44., 25.);
        let title = self.headline(t("browser.onboarding.done_title"), 40., palette::CREAM, 640., true);
        let start = button(
            t("browser.onboarding.start"),
            ButtonStyle::Primary,
            true,
            cx.listener(|this, _, window, cx| this.advance(window, cx)),
        );
        self.blue_step(
            vec![
                mark,
                div().mt(px(20.)).child(title).into_any_element(),
                div().mt(px(30.)).child(grid).into_any_element(),
                div().mt(px(36.)).child(start).into_any_element(),
            ],
            window,
        )
    }
}

/// Checkboxes in columns of one width, rows 10 pt apart and columns 24 pt apart.
fn grid(columns: usize, width: f32, boxes: Vec<gpui::Stateful<gpui::Div>>) -> gpui::Div {
    let mut grid = div().flex().flex_col().gap(px(10.));
    let mut row = div().flex().flex_row().gap(px(24.));
    for (index, check) in boxes.into_iter().enumerate() {
        if index > 0 && index % columns == 0 {
            grid = grid.child(row);
            row = div().flex().flex_row().gap(px(24.));
        }
        row = row.child(div().w(px(width)).child(check));
    }
    grid.child(row)
}

/// `NSButton(checkboxWithTitle:)` in the light appearance: a 16 pt box, the accent's with a white check when on,
/// and its title in the ink.
fn checkbox(
    id: String,
    title: String,
    on: bool,
    enabled: bool,
    active: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    checked(id, &title, on)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        // A disabled checkbox fades its box and, further, its title, as AppKit draws one.
        .child(check_box(on, active).when(!enabled, |box_| box_.opacity(0.5)))
        .when(!enabled, |check| check.aria_disabled(true))
        // A title longer than its column goes on to a second line.
        .child(div().min_w_0().when(!enabled, |title| title.opacity(0.3)).child(label(
            title,
            13.,
            FontWeight::NORMAL,
            palette::INK,
        )))
        .when(enabled, |check| check.on_click(toggle))
}

/// A checkbox to the reader and to agents, whatever it looks like.
fn checked(id: String, title: &str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id.clone()))
        .role(Role::CheckBox)
        .accessibility_id(SharedString::from(id))
        .aria_label(SharedString::from(title.to_owned()))
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
}

/// A checkbox's 16 pt box.
fn check_box(on: bool, active: bool) -> gpui::Div {
    let check = symbols::symbol("checkmark", 11.5, Weight::Bold);
    let accent = Rgba::from(theme::accent_color());
    div().flex_none().size(px(16.)).rounded(px(4.5)).flex().items_center().justify_center().map(|box_| {
        if on && active {
            box_.bg(accent)
                .child(svg().path(check.path).w(check.size.width).h(check.size.height).text_color(gpui::white()))
        } else if on {
            // A window in the background grays its checkboxes: a dark check on a gray box.
            box_.bg(rgb(0xdbdbdb))
                .child(svg().path(check.path).w(check.size.width).h(check.size.height).text_color(rgb(0x212121)))
        } else if active {
            box_.bg(gpui::white()).border_1().border_color(Rgba { r: 0., g: 0., b: 0., a: 0.25 })
        } else {
            // Off in a window in the background: a gray box without an outline.
            box_.bg(Rgba { r: 0., g: 0., b: 0., a: 0.1 })
        }
    })
}

/// The pictures' colors here.
fn paint() -> Paint {
    Paint::welcome(rgb(palette::BRAND_BLUE))
}

/// The selection's 2 pt stroke on a tile's edge, half outside it, which moves nothing in it.
fn ring() -> gpui::Div {
    div()
        .absolute()
        .left(px(-1.))
        .top(px(-1.))
        .right(px(-1.))
        .bottom(px(-1.))
        .rounded(px(15.))
        .border_2()
        .border_color(rgb(palette::BRAND_BLUE))
}

/// A checkbox as a card: the picture of what it does over its box, title and a line about it.
fn picture_card(
    id: String,
    title: String,
    on: bool,
    active: bool,
    picture: AnyElement,
    detail: Option<String>,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    checked(id, &title, on)
        .flex_none()
        .p(px(CARD_INSET))
        .rounded(px(14.))
        .bg(rgb(palette::TILE))
        .hover(|tile| tile.bg(rgb(palette::TILE_HOVER)))
        .child(picture)
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(8.))
                .px(px(6.))
                .pt(px(10.))
                .pb(px(8.))
                .child(check_box(on, active))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(label(title, 13., FontWeight::SEMIBOLD, palette::INK))
                        .children(detail.map(|detail| label(detail, 12., FontWeight::NORMAL, palette::MUTED))),
                ),
        )
        .on_click(toggle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_without_installed_icons_show_browser_initials() {
        assert_eq!(browser_initials("Orion"), "Or");
        assert_eq!(browser_initials("Opera GX"), "OG");
        assert_eq!(browser_initials("Yandex Browser"), "YB");
    }

    #[test]
    fn import_report_reserves_all_wrapped_lines_above_the_actions() {
        let line = super::super::settings::controls::line_height(RESULT_FONT_SIZE);
        assert_eq!(result_height(1), IMPORT_GAP + line);
        assert_eq!(result_height(4) - result_height(1), 3. * line);
    }
}
