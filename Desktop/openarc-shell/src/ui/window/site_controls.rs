//! The site control center, as the Mac app's `BrowserSiteControlCenterViewController` shows it in a popover from
//! the address row's site button (and View ▸ Open Extensions, ⌘E): the page's actions (Share, New Boost, Capture,
//! Capture Full Page), its tools (Reader, Dark Mode for This Site, Summarize, Notify Me), the profile's extensions
//! with Manage and Add, a row per Boost of the site that turns it on or off with an arrow to its editor, the site's
//! own settings with a menu of values each, and the connection with a menu of the site's tools. The popover is a
//! window of its own, its arrow pointing at the site button, and goes as a transient popover goes. An installed
//! site's window shows the same panel from its Extensions button ([`SiteControlsHost`]).

use super::boosts::BoostsHost as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent,
    MouseButton, Pixels, Rgba, SharedString, Subscription, Window, WindowHandle, actions, canvas, div, point,
    prelude::*, px, size, svg,
};
use openarc_core::site_controls::{self as rules, SiteSettingKind, SiteSettingValue, SiteSettingsInput};
use openarc_core::site_permissions::{CoreSitePermissionDecision, CoreSitePermissionKind};
use openarc_core::web::security::CorePageSecurity;

use super::{
    BrowserWindow,
    area_capture::AreaCaptureHost as _,
    page_tools::{self, PageToolsHost as _, SummarizePage, ToggleReader, ToggleSiteDarkMode, ToggleVideoViewer},
};
use crate::ui::settings::{prefs, ts};
use crate::{
    boosts::{self, BoostTarget},
    engine::{PageEngine, PageId},
    ui::{
        settings::strings::t,
        symbols::{Weight, symbol},
        theme::{self, Theme},
        tooltip::{self, TooltipContent, TooltipTarget},
    },
};

actions!(openarc, [OpenExtensions]);

/// `BrowserChromeLayout`'s site control popover: its width, padding, spacing, keys and rows.
const WIDTH: f32 = 236.;
const PADDING: f32 = 10.;
const SPACING: f32 = 10.;
const ITEM: f32 = 32.;
const ROW: f32 = 43.;
const KEY_GAP: f32 = 8.;
const TILE: f32 = 48.;
const TILE_GAP: f32 = 8.;
/// At most this many tiles, the last of them Add Extension (`BrowserExtensionControlCenterModel`).
const MAX_TILES: usize = 8;
/// The popover's arrow above the card, its tip under the site button.
const ARROW: f32 = 11.;

/// The arrow the window draws above the card: none on Windows' acrylic, whose flyouts have none; the card keeps its
/// place under the button.
fn arrow() -> f32 {
    if crate::platform::popover_acrylic() { 0. } else { ARROW }
}
/// NSPopover's corners on macOS 26.
const CORNER: f32 = 18.5;
/// A text field draws its text this much higher in its frame than GPUI centers it in a line, as the keys' image
/// views place their symbols.
const TEXT_RISE: f32 = 0.5;
/// A label's text cell insets its text this far from the label's frame on each side.
const LABEL_INSET: f32 = 2.;
/// AppKit's surfaces fill and stroke their frame this far in, half their 1 pt stroke's width.
const SURFACE_INSET: f32 = 0.5;
/// A 13 pt semibold heading sits half a point higher still in its 18 pt label.
const HEADING_RISE: f32 = 0.5;
/// How long the popover takes to go.
const CLOSE_DURATION: std::time::Duration = std::time::Duration::from_millis(210);
/// The arrow's tip below the address row's top.
const TIP_BELOW_ROW: f32 = 34.;

const DEVELOPER_MODE_HOSTS: &str = "browser.settings.developerModeHosts";

/// The keys in the panel's two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Share,
    NewBoost,
    Capture,
    CaptureFullPage,
    Reader,
    DarkMode,
    Summarize,
    NotifyMe,
}

impl Key {
    const PAGE: [Key; 4] = [Key::Share, Key::NewBoost, Key::Capture, Key::CaptureFullPage];
    const TOOLS: [Key; 4] = [Key::Reader, Key::DarkMode, Key::Summarize, Key::NotifyMe];

    fn symbol(self) -> &'static str {
        match self {
            Key::Share => "square.and.arrow.up",
            Key::NewBoost => "paintbrush.pointed",
            Key::Capture => "camera.viewfinder",
            Key::CaptureFullPage => "rectangle.dashed.and.paperclip",
            Key::Reader => "doc.plaintext",
            Key::DarkMode => "moon",
            Key::Summarize => "sparkles.rectangle.stack",
            Key::NotifyMe => "bell.badge",
        }
    }

    /// The key's name in the app's language, which its tooltip shows (`BrowserSiteControlCenterViewController`'s
    /// page and tool actions).
    fn title(self) -> String {
        t(match self {
            Key::Share => "browser.site_control.share",
            Key::NewBoost => "browser.site_control.new_boost",
            Key::Capture => "browser.site_control.capture",
            Key::CaptureFullPage => "browser.site.capture_full_page",
            Key::Reader => "browser.menu.toggle_reader",
            Key::DarkMode => "browser.menu.toggle_site_dark_mode",
            Key::Summarize => "browser.menu.summarize_page",
            Key::NotifyMe => "browser.menu.watch_page",
        })
    }

    fn identifier(self) -> &'static str {
        match self {
            Key::Share => "browser.site-control.share",
            Key::NewBoost => "browser.site-control.boost",
            Key::Capture => "browser.site-control.capture",
            Key::CaptureFullPage => "browser.site-control.capture-full-page",
            Key::Reader => "browser.site-control.reader",
            Key::DarkMode => "browser.site-control.dark-mode",
            Key::Summarize => "browser.site-control.summarize",
            Key::NotifyMe => "browser.site-control.notify-me",
        }
    }
}

/// A Boost of the site, as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoostRow {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) enabled: bool,
}

/// An extension's tile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tile {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub(crate) enabled: bool,
}

/// What the panel shows, taken from the window as it opens and after each change.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) enabled: Vec<Key>,
    pub(crate) lit: Vec<Key>,
    pub(crate) tiles: Vec<Tile>,
    pub(crate) boosts: Vec<BoostRow>,
    pub(crate) settings: Vec<(SiteSettingKind, SiteSettingValue)>,
    /// The engine's verdict for the displayed address.
    pub(crate) security: CorePageSecurity,
    pub(crate) can_open_more: bool,
    pub(crate) dark: bool,
}

impl Snapshot {
    /// The card's height, as `refresh()` of the Mac app's panel lays it out.
    pub(crate) fn height(&self) -> f32 {
        let mut y = PADDING - 1.;
        y += ITEM + KEY_GAP + ITEM + SPACING;
        y += 18. + 8.;
        let columns = (((WIDTH - PADDING * 2.) + TILE_GAP) / (TILE + TILE_GAP)).floor().max(1.) as usize;
        let rows = (self.tiles.len() + 1).min(MAX_TILES).div_ceil(columns);
        y += rows as f32 * ITEM + rows.saturating_sub(1) as f32 * TILE_GAP;
        for count in [self.boosts.len(), self.settings.len()] {
            if count > 0 {
                y += SPACING + 6. + 18. + 6. + count as f32 * ROW;
            }
        }
        y += SPACING / 2. + 1. + SPACING / 2.;
        y + ITEM + PADDING - 1.
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SiteControlsEvent {
    Key(Key, gpui::Bounds<Pixels>),
    Extension(String),
    ExtensionMenu(String, gpui::Point<Pixels>),
    AddExtension,
    ManageExtensions,
    ToggleBoost(String),
    EditBoost(String),
    Setting(SiteSettingKind, SiteSettingValue, gpui::Point<Pixels>),
    Certificate,
    More(gpui::Point<Pixels>),
    Dismiss,
}

/// The panel in its popover window: the arrow and the card.
pub(super) struct SiteControls {
    snapshot: Snapshot,
    /// Where the arrow's tip is from the card's leading edge.
    tip_x: f32,
    focus: FocusHandle,
    /// The names of the buttons that show only an icon.
    tooltips: tooltip::Tooltips,
}

impl EventEmitter<SiteControlsEvent> for SiteControls {}

impl tooltip::HasTooltips for SiteControls {
    fn tooltips(&mut self) -> &mut tooltip::Tooltips {
        &mut self.tooltips
    }
}

impl Focusable for SiteControls {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn gray(white: f32, alpha: f32) -> Rgba {
    Rgba { r: white, g: white, b: white, a: alpha }
}

/// The popover's card: on the Mac the system's popover material behind the window shows through, on Windows its
/// acrylic under the card's tint; elsewhere a solid fill without the blur of what lies behind it.
fn card_fill(dark: bool) -> Rgba {
    if crate::platform::POPOVER_MATERIAL {
        gray(0., 0.)
    } else if crate::platform::popover_acrylic() {
        if dark { Rgba { r: 0.106, g: 0.11, b: 0.125, a: 0.5 } } else { gray(0.93, 0.5) }
    } else if dark {
        Rgba { r: 0.106, g: 0.11, b: 0.125, a: 1. }
    } else {
        gray(0.93, 1.)
    }
}

/// The connection chip's fill, the quaternary label color: over the material's vibrancy it shows as the same dark
/// gray whatever lies behind the popover, in the dark.
fn chip_fill(dark: bool) -> Rgba {
    match (crate::platform::POPOVER_MATERIAL, dark) {
        (true, true) => gray(0.137, 1.),
        (true, false) => gray(0., 0.05),
        (false, dark) => gray(if dark { 1. } else { 0. }, 0.045),
    }
}

/// AppKit's label colors in the popover.
fn label(dark: bool) -> Hsla {
    if dark { gray(1., 0.85).into() } else { gray(0., 0.85).into() }
}

fn secondary_label(dark: bool) -> Hsla {
    if dark { gray(1., 0.55).into() } else { gray(0., 0.5).into() }
}

fn glyph(name: &str, point_size: f32, weight: Weight, color: Hsla) -> AnyElement {
    let symbol = symbol(name, point_size, weight);
    svg().path(symbol.path).w(symbol.size.width).h(symbol.size.height).text_color(color).into_any_element()
}

/// A glyph centered in a square of `frame` points.
fn centered_glyph(name: &str, point_size: f32, weight: Weight, color: Hsla, frame: f32) -> AnyElement {
    div()
        .size(px(frame))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph(name, point_size, weight, color))
        .into_any_element()
}

/// The keycap of a key: a dark fill (`lightness` white) with a faint light rim and a short shadow below, the accent
/// while lit, a little lighter under the pointer.
fn keycap(id: SharedString, lightness: f32, lit: bool, enabled: bool, radius: f32) -> gpui::Stateful<gpui::Div> {
    let resting: Rgba = if lit { theme::accent_color().into() } else { gray(lightness, 0.92) };
    let hovered = Rgba {
        r: resting.r + (1. - resting.r) * 0.12,
        g: resting.g + (1. - resting.g) * 0.12,
        b: resting.b + (1. - resting.b) * 0.12,
        a: resting.a,
    };
    // As AppKit's surface draws it: the fill on the frame half a point in, the 1 pt rim stroked along that edge.
    let group: SharedString = format!("{id}.key").into();
    div()
        .id(id)
        .group(group.clone())
        .rounded(px(radius + SURFACE_INSET))
        .shadow(vec![gpui::BoxShadow {
            color: gray(0., 0.35).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(
            div()
                .absolute()
                .top(px(SURFACE_INSET))
                .left(px(SURFACE_INSET))
                .right(px(SURFACE_INSET))
                .bottom(px(SURFACE_INSET))
                .rounded(px(radius))
                .bg(resting)
                .when(enabled, |fill| fill.group_hover(group.clone(), move |style| style.bg(hovered))),
        )
        .child(div().absolute().inset_0().rounded(px(radius + SURFACE_INSET)).border_1().border_color(gray(1., 0.09)))
        .flex()
        .items_center()
        .justify_center()
        .opacity(if enabled { 1. } else { 0.4 })
}

impl SiteControls {
    fn new(snapshot: Snapshot, tip_x: f32, cx: &mut Context<Self>) -> Self {
        // The popover leaves the keys with its window on the Mac and shows its tooltips all the same.
        Self { snapshot, tip_x, focus: cx.focus_handle(), tooltips: tooltip::Tooltips::in_popover() }
    }

    /// Names a button that shows only an icon: `title` in a tooltip while the pointer rests on it.
    fn named(
        &self,
        button: gpui::Stateful<gpui::Div>,
        id: SharedString,
        title: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let tip = TooltipContent::new(title);
        button.child(tooltip::anchor(&self.tooltips.anchors, id.clone())).on_hover(cx.listener(
            move |this, hovered: &bool, window, cx| {
                tooltip::hover(this, id.clone(), TooltipTarget::Button, tip.clone(), *hovered, window, cx)
            },
        ))
    }

    fn set_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            cx.notify();
        }
    }

    fn render_key(&self, key: Key, x: f32, y: f32, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.snapshot.enabled.contains(&key);
        let lit = self.snapshot.lit.contains(&key);
        let bounds = gpui::Bounds::new(point(px(x), px(y + arrow())), size(px(width), px(ITEM)));
        let title = key.title();
        let button = keycap(key.identifier().into(), 0.1, lit, enabled, 8.)
            .role(gpui::Role::Button)
            .accessibility_id(key.identifier())
            .aria_label(title.clone())
            .when(matches!(key, Key::Reader | Key::DarkMode), |button| {
                button.aria_toggled(if lit { gpui::Toggled::True } else { gpui::Toggled::False })
            })
            .when(!enabled, |button| button.aria_disabled(true));
        self.named(button, key.identifier().into(), title, cx)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(ITEM))
            .child(div().relative().top(px(-TEXT_RISE)).child(centered_glyph(
                key.symbol(),
                14.,
                Weight::Medium,
                if lit { gpui::white() } else { label(true) },
                18.,
            )))
            .when(enabled, |button| {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    tooltip::dismiss(this, cx);
                    cx.emit(SiteControlsEvent::Key(key, bounds))
                }))
            })
            .into_any_element()
    }

    /// A row of the Boosts and Settings sections: a round badge, white while on, the name and the state. `trailing` is
    /// what the row's button takes from the name.
    fn render_row(
        &self,
        id: SharedString,
        badge_symbol: &str,
        active: bool,
        title: String,
        value: String,
        trailing: f32,
        y: f32,
    ) -> gpui::Stateful<gpui::Div> {
        let dark = self.snapshot.dark;
        let width = WIDTH - PADDING * 2. + 8.;
        div()
            .id(id.clone())
            .accessibility_id(id)
            .aria_label(format!("{title}, {value}"))
            .absolute()
            .left(px(PADDING - 4.))
            .top(px(y))
            .w(px(width))
            .h(px(ROW))
            .rounded(px(8.))
            .hover(move |style| style.bg(gray(if dark { 1. } else { 0. }, 0.05)))
            .child(
                // The 32 pt badge's surface fills its frame half a point in.
                div()
                    .absolute()
                    .left(px(4. + SURFACE_INSET))
                    .top(px((ROW - 32.) / 2. + SURFACE_INSET))
                    .size(px(32. - 2. * SURFACE_INSET))
                    .rounded(px(16. - SURFACE_INSET))
                    .bg(gray(1., if active { 0.94 } else { 0.32 }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(centered_glyph(badge_symbol, 13., Weight::Semibold, gray(0.13, 1.).into(), 18.)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(44. + LABEL_INSET))
                    .top(px(ROW / 2. - 17. - TEXT_RISE))
                    .w(px(width - 48. - trailing - 2. * LABEL_INSET))
                    .h(px(17.))
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(17.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(label(dark))
                    .child(title),
            )
            .child(
                div()
                    .absolute()
                    .left(px(44. + LABEL_INSET))
                    .top(px(ROW / 2. - TEXT_RISE))
                    .w(px(width - 48. - 2. * LABEL_INSET))
                    .h(px(15.))
                    .truncate()
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(secondary_label(dark))
                    .child(value),
            )
    }

    fn heading_text(text: &'static str, dark: bool) -> gpui::Div {
        div()
            .h(px(18.))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(label(dark))
            .child(text)
    }

    fn heading(text: &'static str, y: f32, dark: bool) -> AnyElement {
        Self::heading_text(text, dark)
            .absolute()
            .left(px(PADDING + LABEL_INSET))
            .top(px(y - TEXT_RISE - HEADING_RISE))
            .into_any_element()
    }

    fn render_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let snapshot = &self.snapshot;
        let dark = snapshot.dark;
        let content = WIDTH - PADDING * 2.;
        let mut children: Vec<AnyElement> = Vec::new();
        let mut y = PADDING - 1.;
        for row in [Key::PAGE, Key::TOOLS] {
            let width = (content - KEY_GAP * 3.) / 4.;
            for (index, key) in row.into_iter().enumerate() {
                children.push(self.render_key(key, PADDING + index as f32 * (width + KEY_GAP), y, width, cx));
            }
            y += ITEM + KEY_GAP;
        }
        y += SPACING - KEY_GAP;

        // Extensions, wrapping four to a row.
        // One row, so a long title gives way to the button.
        children.push(
            div()
                .absolute()
                .left(px(PADDING + LABEL_INSET))
                // A borderless button's text keeps its cell's 2 pt inset from the button's frame.
                .right(px(PADDING + LABEL_INSET))
                .top(px(y - 2.))
                .h(px(22.))
                .flex()
                .justify_between()
                .gap(px(8.))
                .child(
                    Self::heading_text(ts("browser.extensions.section.title"), dark)
                        .mt(px(2. - TEXT_RISE - HEADING_RISE))
                        .min_w(px(0.))
                        .truncate(),
                )
                .child(
                    div()
                        .id("browser.extensions.manage")
                        .role(gpui::Role::Button)
                        .accessibility_id("browser.extensions.manage")
                        .aria_label(crate::ui::settings::strings::t("browser.extensions.manage"))
                        .flex_none()
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(Rgba { r: 0.255, g: 0.612, b: 1., a: 1. })
                        .child(crate::ui::settings::strings::t("browser.extensions.manage"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SiteControlsEvent::ManageExtensions))),
                )
                .into_any_element(),
        );
        y += 18. + 8.;
        let columns = ((content + TILE_GAP) / (TILE + TILE_GAP)).floor().max(1.) as usize;
        let tiles: Vec<Option<&Tile>> =
            snapshot.tiles.iter().take(MAX_TILES - 1).map(Some).chain(std::iter::once(None)).collect();
        let rows = tiles.len().div_ceil(columns);
        for (index, tile) in tiles.into_iter().enumerate() {
            let x = PADDING + (index % columns) as f32 * (TILE + TILE_GAP);
            let top = y + (index / columns) as f32 * (ITEM + TILE_GAP);
            let fill = if dark { gray(0.118, 1.) } else { gray(1., 1.) };
            let element = match tile {
                Some(tile) => {
                    let id: SharedString = format!("browser.extensions.tile.{}", tile.id).into();
                    let (open, menu) = (tile.id.clone(), tile.id.clone());
                    let icon = match tile.icon.clone() {
                        Some(image) => gpui::img(image).size(px(16.)).into_any_element(),
                        None => {
                            // The image view scales the symbol's own 13 pt image to fit its 16 pt square.
                            let generic = symbol("puzzlepiece.extension", 13., Weight::Regular);
                            let (width, height) = (f32::from(generic.size.width), f32::from(generic.size.height));
                            let scale = (16. / width).min(16. / height);
                            svg()
                                .path(generic.path)
                                .w(px(width * scale))
                                .h(px(height * scale))
                                .text_color(secondary_label(dark))
                                .into_any_element()
                        }
                    };
                    let button = div()
                        .id(id.clone())
                        .role(gpui::Role::Button)
                        .accessibility_id(id.clone())
                        .aria_label(tile.name.clone())
                        .child(div().opacity(if tile.enabled { 1. } else { 0.38 }).child(icon));
                    self.named(button, id, tile.name.clone(), cx)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            tooltip::dismiss(this, cx);
                            cx.emit(SiteControlsEvent::Extension(open.clone()));
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |_, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(SiteControlsEvent::ExtensionMenu(menu.clone(), event.position));
                            }),
                        )
                }
                None => {
                    let button = div()
                        .id("browser.extensions.add")
                        .role(gpui::Role::Button)
                        .accessibility_id("browser.extensions.add")
                        .aria_label(t("browser.extensions.add"))
                        .child(centered_glyph("plus", 16., Weight::Semibold, label(dark), 16.));
                    self.named(button, "browser.extensions.add".into(), t("browser.extensions.add"), cx).on_click(
                        cx.listener(|this, _, _, cx| {
                            tooltip::dismiss(this, cx);
                            cx.emit(SiteControlsEvent::AddExtension)
                        }),
                    )
                }
            };
            children.push(
                element
                    .absolute()
                    .left(px(x))
                    .top(px(top))
                    .w(px(TILE))
                    .h(px(ITEM))
                    .rounded(px(8.))
                    .bg(fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .into_any_element(),
            );
        }
        y += rows as f32 * ITEM + rows.saturating_sub(1) as f32 * TILE_GAP;

        // The site's Boosts: a click turns one on or off, its arrow edits it.
        if !snapshot.boosts.is_empty() {
            y += SPACING + 6.;
            children.push(Self::heading(ts("browser.site_control.boosts"), y, dark));
            y += 18. + 6.;
            for boost in &snapshot.boosts {
                let id: SharedString = format!("browser.site-control.boost-row.{}", boost.id).into();
                let edit_id: SharedString = format!("browser.site-control.boost-edit.{}", boost.id).into();
                let (toggle, edit) = (boost.id.clone(), boost.id.clone());
                let row = self
                    .render_row(
                        id,
                        "paintbrush.pointed.fill",
                        boost.enabled,
                        boost.title.clone(),
                        if boost.enabled { ts("browser.site_setting.on") } else { ts("browser.site_setting.off") }
                            .to_owned(),
                        32.,
                        y,
                    )
                    .role(gpui::Role::CheckBox)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SiteControlsEvent::ToggleBoost(toggle.clone()))))
                    .child(
                        self.named(
                            keycap(edit_id.clone(), 0.21, false, true, 12.)
                                .role(gpui::Role::Button)
                                .accessibility_id(edit_id.clone())
                                .aria_label(t("browser.boost.edit")),
                            edit_id,
                            t("browser.boost.edit"),
                            cx,
                        )
                        .absolute()
                        .right(px(4.))
                        .top(px((ROW - 24.) / 2.))
                        .size(px(24.))
                        .child(centered_glyph("chevron.right", 14., Weight::Medium, label(true), 18.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            tooltip::dismiss(this, cx);
                            cx.emit(SiteControlsEvent::EditBoost(edit.clone()));
                        })),
                    );
                children.push(row.into_any_element());
                y += ROW;
            }
        }

        // The site's settings that differ from the defaults; a click offers the other values.
        if !snapshot.settings.is_empty() {
            y += SPACING + 6.;
            children.push(Self::heading(ts("browser.site_control.settings"), y, dark));
            y += 18. + 6.;
            for &(kind, value) in &snapshot.settings {
                let id: SharedString = format!("browser.site-control.setting.{}", kind.name()).into();
                let row_top = y;
                let row = self
                    .render_row(
                        id,
                        kind.symbol(),
                        kind.is_active(value),
                        setting_title(kind).to_owned(),
                        value_title(value).to_owned(),
                        0.,
                        y,
                    )
                    .role(gpui::Role::Button)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let at = point(px(WIDTH - PADDING - 4.), px(arrow() + row_top + ROW / 2.));
                        cx.emit(SiteControlsEvent::Setting(kind, value, at));
                    }));
                children.push(row.into_any_element());
                y += ROW;
            }
        }

        // The connection, and the site's tools.
        y += SPACING / 2.;
        children.push(
            div()
                .absolute()
                .left(px(PADDING))
                .top(px(y))
                .w(px(content))
                .h(px(1.))
                // The separator's color, which the popover's material all but hides.
                .bg(gray(if dark { 1. } else { 0. }, if crate::platform::POPOVER_MATERIAL { 0.004 } else { 0.015 }))
                .into_any_element(),
        );
        y += 1. + SPACING / 2.;
        if snapshot.security != CorePageSecurity::None {
            let secure = snapshot.security == CorePageSecurity::Secure;
            let dangerous = snapshot.security == CorePageSecurity::Dangerous;
            let text = if secure { ts("browser.site_control.secure") } else { ts("browser.site_control.not_secure") };
            // The label's frame: its text and the 2 pt inset of a text cell on each side. A longer translation widens
            // the chip, up to the More button.
            let text_width = if secure { 45. } else { 69. };
            // A certificate error in the system's red; plain http stays gray.
            let red: Hsla = theme::system_red(dark).into();
            let icon_color: Hsla = if dangerous { red } else { secondary_label(dark) };
            children.push(
                div()
                    .id("browser.site-control.security")
                    .role(if secure || dangerous { gpui::Role::Button } else { gpui::Role::Label })
                    .accessibility_id("browser.site-control.security")
                    .aria_label(text)
                    .absolute()
                    .left(px(PADDING))
                    .top(px(y))
                    .min_w(px(text_width + 36.))
                    .max_w(px(content - ITEM - KEY_GAP))
                    .h(px(ITEM))
                    .pl(px(29.))
                    .pr(px(9.))
                    .child(
                        div()
                            .absolute()
                            .top(px(SURFACE_INSET))
                            .left(px(SURFACE_INSET))
                            .right(px(SURFACE_INSET))
                            .bottom(px(SURFACE_INSET))
                            .rounded(px(8.))
                            .bg(chip_fill(dark)),
                    )
                    .child(div().absolute().left(px(9.)).top(px((ITEM - 14.) / 2.)).child(centered_glyph(
                        if secure {
                            "lock.fill"
                        } else if dangerous {
                            "lock.slash.fill"
                        } else {
                            "lock.open"
                        },
                        11.,
                        Weight::Semibold,
                        icon_color,
                        14.,
                    )))
                    .child(
                        div()
                            .mt(px((ITEM - 16.) / 2. - TEXT_RISE))
                            .h(px(16.))
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if dangerous { red } else { secondary_label(dark) })
                            .child(text),
                    )
                    // A certificate the page was shown despite its error opens in the panel too.
                    .when(secure || dangerous, |chip| {
                        chip.on_click(cx.listener(|_, _, _, cx| cx.emit(SiteControlsEvent::Certificate)))
                    })
                    .into_any_element(),
            );
        }
        let more_top = y;
        children.push(
            self.named(
                keycap("browser.site-control.more".into(), 0.21, false, snapshot.can_open_more, ITEM / 2.)
                    .role(gpui::Role::Button)
                    .accessibility_id("browser.site-control.more")
                    .aria_label(t("browser.library.more_actions")),
                "browser.site-control.more".into(),
                t("browser.site_control.more"),
                cx,
            )
            .absolute()
            .left(px(WIDTH - PADDING - ITEM))
            .top(px(y))
            .size(px(ITEM))
            .child(centered_glyph("ellipsis", 14., Weight::Medium, label(true), 18.))
            .when(snapshot.can_open_more, |button| {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    tooltip::dismiss(this, cx);
                    let at = point(px(WIDTH - PADDING - ITEM), px(arrow() + more_top + ITEM + 4.));
                    cx.emit(SiteControlsEvent::More(at));
                }))
            })
            .into_any_element(),
        );

        div()
            .absolute()
            .left(px(0.))
            .top(px(arrow()))
            .w(px(WIDTH))
            .map(|card| {
                // On acrylic the system rounds the window, and the card fills it.
                if crate::platform::popover_acrylic() {
                    card.bottom(px(0.))
                } else {
                    card.h(px(snapshot.height())).rounded(px(CORNER))
                }
            })
            .bg(card_fill(dark))
            .children(children)
            .into_any_element()
    }
}

/// A setting's name in its row.
fn setting_title(kind: SiteSettingKind) -> &'static str {
    match kind {
        SiteSettingKind::ContentBlocking => ts("browser.site_setting.content_blocking"),
        SiteSettingKind::Camera => ts("browser.site_setting.camera"),
        SiteSettingKind::Microphone => ts("browser.site_setting.microphone"),
        SiteSettingKind::Location => ts("browser.site_setting.location"),
        SiteSettingKind::Notifications => ts("browser.site_setting.notifications"),
        SiteSettingKind::Clipboard => ts("browser.site_setting.clipboard"),
        SiteSettingKind::Popups => ts("browser.site_setting.popups"),
        SiteSettingKind::Sound => ts("browser.site_setting.sound"),
        SiteSettingKind::AutomaticDownloads => ts("browser.site_setting.automatic_downloads"),
        SiteSettingKind::Midi => ts("browser.site_setting.midi"),
        SiteSettingKind::WindowManagement => ts("browser.site_setting.window_management"),
        SiteSettingKind::LocalFonts => ts("browser.site_setting.local_fonts"),
        SiteSettingKind::IdleDetection => ts("browser.site_setting.idle_detection"),
        SiteSettingKind::AutoPictureInPicture => ts("browser.site_setting.auto_picture_in_picture"),
        SiteSettingKind::JavaScript => "JavaScript",
        SiteSettingKind::Cookies => ts("browser.site_setting.cookies"),
        SiteSettingKind::SidebarPreview => ts("browser.site_setting.sidebar_preview"),
        SiteSettingKind::DeveloperMode => ts("browser.site_setting.developer_mode"),
    }
}

/// A value as its row says it.
fn value_title(value: SiteSettingValue) -> &'static str {
    match value {
        SiteSettingValue::Allow => ts("browser.settings.site_permissions.allowed"),
        SiteSettingValue::Block => ts("browser.settings.site_permissions.blocked"),
        SiteSettingValue::Ask | SiteSettingValue::Default => ts("browser.site_setting.ask"),
        SiteSettingValue::On => ts("browser.site_setting.on"),
        SiteSettingValue::Off => ts("browser.site_setting.off"),
    }
}

/// A value as the setting's menu offers it.
fn menu_title(kind: SiteSettingKind, value: SiteSettingValue) -> &'static str {
    match (kind, value) {
        (SiteSettingKind::ContentBlocking, SiteSettingValue::Block) => {
            ts("browser.site_setting.content_blocking.block")
        }
        (SiteSettingKind::ContentBlocking, SiteSettingValue::Allow) => {
            ts("browser.site_setting.content_blocking.allow")
        }
        (_, SiteSettingValue::Allow) => ts("browser.site_permission.allow"),
        (_, SiteSettingValue::Block) => ts("browser.site_permission.block"),
        (_, SiteSettingValue::Ask | SiteSettingValue::Default) => ts("browser.site_setting.ask_action"),
        (_, SiteSettingValue::On) => ts("browser.site_setting.on"),
        (_, SiteSettingValue::Off) => ts("browser.site_setting.off"),
    }
}

impl Render for SiteControls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fill = card_fill(self.snapshot.dark);
        let tip = self.tip_x;
        // The arrow: a rounded tip whose sides flare into the card's top edge.
        let arrow_path = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let origin = bounds.origin;
                let at = |x: f32, y: f32| origin + point(px(tip + x), px(y));
                let mut path = gpui::PathBuilder::fill();
                path.move_to(at(-17., ARROW + 1.));
                path.line_to(at(-16., ARROW));
                path.cubic_bezier_to(at(0., 0.), at(-9., ARROW), at(-4., 0.));
                path.cubic_bezier_to(at(16., ARROW), at(4., 0.), at(9., ARROW));
                path.line_to(at(17., ARROW + 1.));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, fill);
                }
            },
        )
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .w(px(WIDTH))
        .h(px(ARROW + 1.));
        div()
            .id("browser.extensions.control-center")
            .role(gpui::Role::Group)
            .accessibility_id("browser.extensions.control-center")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    cx.emit(SiteControlsEvent::Dismiss);
                }
            }))
            .relative()
            .w(px(WIDTH))
            .map(|panel| {
                // The whole window on acrylic, which shows wherever the card ends short of it by a rounded pixel.
                if crate::platform::popover_acrylic() {
                    panel.h_full()
                } else {
                    panel.h(px(arrow() + self.snapshot.height()))
                }
            })
            .font_family(theme::ui_font_family())
            .when(!crate::platform::POPOVER_MATERIAL && arrow() > 0., |panel| panel.child(arrow_path))
            .child(self.render_card(cx))
    }
}

/// The popover while it shows.
struct OpenPanel {
    view: Entity<SiteControls>,
    handle: WindowHandle<SiteControls>,
    /// The window it points from, which takes the keys back as it goes.
    parent: gpui::AnyWindowHandle,
    /// Its top left from the window's, in points.
    origin: gpui::Point<Pixels>,
    /// Where its arrow's tip is from its leading edge.
    tip_x: f32,
    _subscriptions: Vec<Subscription>,
}

/// When a click outside last dismissed a popover or a panel: a click on its own button dismisses it first, on the
/// press, and must not show it again on the release, as a transient popover's button closes it.
#[derive(Default)]
pub(crate) struct PressDismissal(Option<crate::clock::Instant>);

impl PressDismissal {
    /// A click outside dismissed it now.
    pub(crate) fn note(&mut self) {
        self.0 = Some(crate::clock::Instant::now());
    }

    /// Whether the click now ending is the one that dismissed it. Asking clears it.
    pub(crate) fn take(&mut self) -> bool {
        self.0.take().is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(DISMISS_CLICK_MS))
    }
}

/// A window's site control center.
#[derive(Default)]
pub(crate) struct SiteControlsState {
    open: Option<OpenPanel>,
    dismissed_outside: PressDismissal,
}

impl SiteControlsState {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the open popover is the one in this window.
    fn shows(&self, popover: gpui::WindowId) -> bool {
        self.open.as_ref().is_some_and(|open| open.handle.window_id() == popover)
    }

    /// The popover's top left from its window's, in points.
    pub(crate) fn origin(&self) -> gpui::Point<Pixels> {
        self.open.as_ref().map_or(point(px(0.), px(0.)), |open| open.origin)
    }

    /// Whether the click now ending is the one that dismissed it from outside, as a transient popover's button closes
    /// it rather than showing it again. Asking clears it.
    pub(crate) fn take_dismissed_by_click(&mut self) -> bool {
        self.dismissed_outside.take()
    }
}

/// How long after a dismissing press its release still counts as the same click.
const DISMISS_CLICK_MS: u64 = 600;

/// A window the control center shows over: the browser window from its site button, an installed site's window from
/// its Extensions button, as the Mac app's `BrowserNativeExtensionPopoverPresenter` serves both.
pub(crate) trait SiteControlsHost: Sized + 'static {
    fn site_controls_state(&mut self) -> &mut SiteControlsState;
    fn site_engine(&self) -> std::rc::Rc<dyn PageEngine>;
    /// The address of the page in use; none closes the panel.
    fn site_url(&self) -> Option<String>;
    /// The engine's page in use, once it has one.
    fn site_page(&self) -> Option<PageId>;
    /// Which profile remembers this page's permission decisions. None for private browsing.
    fn site_profile(&self) -> Option<String>;
    /// What the panel shows now.
    fn site_snapshot(&self, window: &Window) -> Snapshot;
    /// The card's top left in the window, and where its arrow's tip is from the card's leading edge.
    fn site_controls_place(&self, height: f32, window: &Window, cx: &gpui::App) -> (gpui::Point<Pixels>, f32);
    fn site_controls_event(&mut self, event: SiteControlsEvent, window: &mut Window, cx: &mut Context<Self>);
    /// An address the panel links to: a tab in the browser window, the browser from an installed site's window.
    fn open_site_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>);

    /// Shows the popover, its contents taken from the window.
    fn open_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snapshot = self.site_snapshot(window);
        let height = snapshot.height();
        let dark = snapshot.dark;
        let (origin, tip_x) = self.site_controls_place(height, window, cx);
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                window.bounds().origin + origin + point(px(0.), px(ARROW - arrow())),
                size(px(WIDTH), px(height + arrow())),
            ))),
            titlebar: None,
            kind: crate::ui::panel_kind(window, origin + point(px(0.), px(ARROW - arrow()))),
            // On the Mac the popover leaves the keys with the window, as a popover keeps its window active; its own
            // window would take the window's look and shadow from it.
            focus: !cfg!(target_os = "macos"),
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: crate::platform::popover_background(),
            ..gpui::WindowOptions::default()
        };
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        // Owned by the window, it stays over it when one of its own menus brings that window forward.
        #[cfg(target_os = "windows")]
        let owner = crate::platform::native_window(window);
        let host = cx.entity().downgrade();
        let opened = cx.open_window_sync(options, move |popup, cx| {
            #[cfg(target_os = "windows")]
            crate::platform::own_popup(popup, owner, origin.x, origin.y + px(ARROW - arrow()));
            // Named, though it draws no title bar: a check captures the popover's window by it.
            #[cfg(not(target_os = "macos"))]
            popup.set_window_title(ts("browser.site_control_center.action"));
            crate::platform::make_popover_window(popup);
            // Without the system's acrylic the window is clear around the card and its arrow.
            if !crate::platform::popover_acrylic() {
                crate::platform::clear_popup_frame(popup);
            }
            crate::platform::popover_material(popup, Some(tip_x), arrow(), Some(dark));
            crate::platform::attach_child_window(parent, popup);
            crate::platform::popover_appear(popup, point(px(tip_x), px(0.)));
            let view = cx.new(|cx| SiteControls::new(snapshot, tip_x, cx));
            popup.focus(&view.focus_handle(cx), cx);
            // A click elsewhere dismisses it, as a transient popover goes.
            let async_cx = cx.to_async();
            let dismissed = host.clone();
            // Only this popover: one still going must not take along the next, opened right after it.
            let shown = popup.window_handle().window_id();
            crate::platform::dismiss_on_outside_click(popup, move || {
                async_cx
                    .spawn(async move |cx| {
                        dismissed
                            .update(cx, |this, cx| {
                                if this.site_controls_state().shows(shown) {
                                    this.site_controls_state().dismissed_outside.note();
                                    this.close_site_panel(cx);
                                }
                            })
                            .ok();
                    })
                    .detach();
            });
            // Windows and Linux: its window loses the keys to a click in the browser's, which may be the press of its
            // own button.
            let open = host.clone();
            view.update(cx, |_, cx| {
                crate::ui::transient::close_when_left(
                    popup,
                    cx,
                    move |cx| open.update(cx, |this, _| this.site_controls_state().shows(shown)).unwrap_or(false),
                    move |cx| {
                        host.update(cx, |this, cx| {
                            if this.site_controls_state().shows(shown) {
                                this.site_controls_state().dismissed_outside.note();
                                this.close_site_panel(cx);
                            }
                        })
                        .ok();
                    },
                );
            });
            view
        });
        let handle = match opened {
            Ok(handle) => handle,
            Err(error) => {
                log::error!("cannot open the site control center: {error:#}");
                return;
            }
        };
        let Ok(view) = handle.update(cx, |_, _, cx| cx.entity()) else { return };
        let host = cx.entity().downgrade();
        let parent = window.window_handle();
        let subscriptions = vec![
            cx.subscribe_in(&view, window, |this, _, event: &SiteControlsEvent, window, cx| {
                this.site_controls_event(event.clone(), window, cx)
            }),
            // Escape closes it from the window too, as the popover's key monitor watches the window it points from.
            cx.intercept_keystrokes(move |event, target, cx| {
                if super::popup_escape(
                    &event.keystroke,
                    target.window_handle().window_id(),
                    parent.window_id(),
                    handle.window_id(),
                ) {
                    cx.stop_propagation();
                    host.update(cx, |this, cx| this.close_site_panel(cx)).ok();
                }
            }),
        ];
        crate::ui::transient::opened(window, handle, cx, move |this, pressed, cx| {
            let state = this.site_controls_state();
            if state.open.as_ref().is_some_and(|open| open.handle == handle) {
                if pressed {
                    state.dismissed_outside.note();
                }
                this.close_site_panel(cx);
            }
        });
        self.site_controls_state().open =
            Some(OpenPanel { view, handle, parent, origin, tip_x, _subscriptions: subscriptions });
        cx.notify();
    }

    /// The popover goes; its window takes the keys back first, as the other popovers do.
    fn close_site_panel(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.site_controls_state().open.take() else { return };
        crate::ui::window::activate_after_update(open.parent, cx);
        // It shrinks toward its arrow and fades as a popover closes, and goes once it has.
        // The popover's window may be the one handling the key that closes it: it goes on the next turn.
        let handle = open.handle;
        let tip = point(px(open.tip_x), px(0.));
        cx.spawn(async move |_, cx| {
            handle
                .update(cx, |panel, popup, cx| {
                    // A tooltip of the popover's goes with it.
                    tooltip::dismiss(panel, cx);
                    crate::platform::popover_disappear(popup, tip, CLOSE_DURATION)
                })
                .ok();
            let gone =
                if cfg!(target_os = "macos") { crate::platform::POPOVER_DISAPPEAR_DURATION } else { CLOSE_DURATION };
            cx.background_executor().timer(gone + std::time::Duration::from_millis(20)).await;
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes what the panel shows from the window again, after a change it made or the page moved on.
    fn refresh_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.site_controls_state().open else { return };
        let (view, handle, origin, tip_x) = (open.view.clone(), open.handle, open.origin, open.tip_x);
        if self.site_url().is_none() {
            self.close_site_panel(cx);
            return;
        }
        let snapshot = self.site_snapshot(window);
        let height = snapshot.height();
        let bounds = gpui::Bounds::new(
            window.bounds().origin + origin + point(px(0.), px(ARROW - arrow())),
            size(px(WIDTH), px(height + arrow())),
        );
        let dark = snapshot.dark;
        view.update(cx, |panel, cx| panel.set_snapshot(snapshot, cx));
        handle
            .update(cx, |_, popup, _| {
                crate::platform::place_window(popup, bounds);
                crate::platform::popover_material(popup, Some(tip_x), arrow(), Some(dark));
            })
            .ok();
    }

    /// A setting's menu: its values, the one in force checked, then All Site Settings….
    fn show_site_setting_menu(
        &mut self,
        kind: SiteSettingKind,
        current: SiteSettingValue,
        url: String,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        // What a site may use is the person's to grant.
        let anchor = if kind == SiteSettingKind::SidebarPreview { anchor } else { anchor.person_only() };
        let choices = kind.choices();
        let mut menu: Vec<MenuItem> = choices
            .iter()
            .map(|&choice| {
                let mut item = MenuItem::new(menu_title(kind, choice), true);
                if SiteSettingKind::is_chosen(choice, current) {
                    item.symbol = Some("checkmark".to_owned());
                }
                item
            })
            .collect();
        menu.push(MenuItem::separator());
        menu.push(MenuItem::new(ts("browser.site_control.all_site_settings"), true));
        let page = self.site_page();
        let profile = self.site_profile();
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| {
                // A menu left open over a tab switch must not change another profile's answer.
                if this.site_page() != page
                    || this.site_profile() != profile
                    || this.site_url().as_deref() != Some(url.as_str())
                {
                    return;
                }
                if let Some(&value) = choices.get(chosen) {
                    set_site_setting(this, kind, value, &url);
                    if kind == SiteSettingKind::SidebarPreview {
                        cx.defer(|cx| {
                            for handle in super::windows::handles(cx) {
                                handle
                                    .update(cx, |view, window, cx| {
                                        view.refresh_mail_previews(window, cx);
                                        cx.notify();
                                    })
                                    .ok();
                            }
                        });
                    }
                    this.refresh_site_panel(window, cx);
                } else if chosen == choices.len() + 1 {
                    this.close_site_panel(cx);
                    this.open_all_site_settings(&url, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Chromium's page with every setting of the site.
    fn open_all_site_settings(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = openarc_core::site_permissions::origin(url.to_owned()) else { return };
        let query: String = origin
            .bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b':' | b'/' => {
                    (byte as char).to_string()
                }
                other => format!("%{other:02X}"),
            })
            .collect();
        self.open_site_link(&format!("openarc://settings/content/siteDetails?site={query}"), window, cx);
    }

    fn full_page_capture_note(&mut self, _key: &str, _cx: &mut Context<Self>) {}

    fn copy_full_page_capture(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        let image = gpui::Image::from_bytes(gpui::ImageFormat::PNG, png);
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
    }

    /// Capture Full Page: the whole page as a picture on the clipboard.
    fn capture_full_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.site_page() else { return };
        self.full_page_capture_note("browser.toast.capturing_full_page", cx);
        let (sender, answer) = async_channel::bounded::<Option<String>>(1);
        self.site_engine().devtools(
            page,
            "Page.captureScreenshot",
            r#"{"format":"png","captureBeyondViewport":true,"fromSurface":true}"#,
            Box::new(move |value| {
                sender.try_send(value).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let data = answer
                .recv()
                .await
                .ok()
                .flatten()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|value| value.get("data").and_then(|data| data.as_str()).map(str::to_owned))
                .and_then(|data| openarc_core::base64::decode(&data));
            match data {
                Some(png) => {
                    this.update(cx, |this, cx| this.copy_full_page_capture(png, cx)).ok();
                }
                None => log::info!("the page could not be captured"),
            }
        })
        .detach();
    }
}

/// The site's own settings, as the Mac app's `siteSettingRows(forURLString:)` lists them.
pub(crate) fn site_setting_rows(host: &impl SiteControlsHost, url: &str) -> Vec<(SiteSettingKind, SiteSettingValue)> {
    let page = host.site_page();
    let engine = host.site_engine();
    let engine = engine.as_ref();
    let profile = host.site_profile();
    let Some(origin) = openarc_core::site_permissions::origin(url.to_owned()).filter(|o| o.starts_with("http")) else {
        return Vec::new();
    };
    let developer_host = rules::developer_mode_host(url);
    let blocking = content_blocking();
    let blocks = crate::content_blocking::blocks_anything(&blocking);
    let decisions = profile.as_ref().map(|_| prefs::site_permissions()).unwrap_or_default();
    let remembered = |kind| media_answer(&decisions, profile.as_deref(), &origin, kind);
    let engine_values = page
        .map(|page| {
            SiteSettingKind::ALL
                .into_iter()
                .filter_map(|kind| {
                    let name = kind.engine_kind()?;
                    let value = engine.content_setting(page, url, name)?;
                    let fallback = engine.content_setting(page, "", name)?;
                    rules::engine_site_value(value, fallback).map(|value| (kind, value))
                })
                .collect()
        })
        .unwrap_or_default();
    // Camera and microphone: the engine's own answers where it remembers them (the Chrome engine on Windows and
    // Linux, whose prompts the shell answers), else the app's.
    let media =
        |kind: SiteSettingKind, permission| match page.and_then(|page| engine_media_value(engine, page, kind, url)) {
            Some(value) => value.and_then(|value| match value {
                SiteSettingValue::Allow => Some(true),
                SiteSettingValue::Block => Some(false),
                _ => None,
            }),
            None => remembered(permission),
        };
    rules::site_setting_rows(&SiteSettingsInput {
        content_blocking: (blocks && developer_host.is_some())
            .then(|| openarc_core::content_blocking::content_blocking_is_allowed(blocking.clone(), url.to_owned())),
        camera: media(SiteSettingKind::Camera, openarc_core::site_permissions::CoreSitePermissionKind::Camera),
        microphone: media(
            SiteSettingKind::Microphone,
            openarc_core::site_permissions::CoreSitePermissionKind::Microphone,
        ),
        engine: engine_values,
        sidebar_preview: crate::ui::settings::prefs::sidebar_preview_site(url),
        developer_mode: developer_host.map(|host| rules::developer_mode_enabled(&developer_mode_hosts(), &host)),
    })
}

/// The engine's camera or microphone value for the site of `url`, when the engine remembers it (`None` where it
/// does not): the value that differs from the profile's default, if one does.
fn engine_media_value(
    engine: &dyn PageEngine,
    page: PageId,
    kind: SiteSettingKind,
    url: &str,
) -> Option<Option<SiteSettingValue>> {
    let name = kind.name();
    let fallback = engine.content_setting(page, "", name)?;
    let value = engine.content_setting(page, url, name)?;
    Some(rules::engine_site_value(value, fallback))
}

/// Changes one of the site's settings, as the Mac app's `setSiteSetting(_:value:forURLString:)`.
pub(crate) fn set_site_setting(
    host: &impl SiteControlsHost,
    kind: SiteSettingKind,
    value: SiteSettingValue,
    url: &str,
) {
    let page = host.site_page();
    let engine = host.site_engine();
    match kind {
        SiteSettingKind::ContentBlocking => {
            let settings = openarc_core::content_blocking::content_blocking_set_allowed(
                content_blocking(),
                value == SiteSettingValue::Allow,
                url.to_owned(),
            );
            let data = openarc_core::preferences::content_blocking_settings_write(settings);
            openarc_native::set_defaults_data(crate::content_blocking::SETTINGS_KEY, Some(&data));
            crate::content_blocking::reload_settings();
            // The page loads again, with or without its ads.
            if let Some(page) = page {
                engine.command(page, crate::engine::PageCommand::Reload);
            }
        }
        SiteSettingKind::DeveloperMode => toggle_developer_mode(url, Some(value == SiteSettingValue::On)),
        SiteSettingKind::SidebarPreview => {
            crate::ui::settings::prefs::set_sidebar_preview(url, None, Some(value == SiteSettingValue::On));
        }
        SiteSettingKind::Camera | SiteSettingKind::Microphone => {
            // The engine's own answer, where it remembers them.
            if let Some(page) = page
                && let Some(fallback) = engine.content_setting(page, "", kind.name())
            {
                engine.set_content_setting(page, url, kind.name(), rules::engine_value_to_store(value, fallback));
                return;
            }
            let Some(origin) = openarc_core::site_permissions::origin(url.to_owned()) else { return };
            let permission = if kind == SiteSettingKind::Camera {
                CoreSitePermissionKind::Camera
            } else {
                CoreSitePermissionKind::Microphone
            };
            let Some(profile) = host.site_profile() else { return };
            let decisions = change_media_answer(prefs::site_permissions(), profile, origin, permission, value);
            prefs::set_site_permissions(decisions);
        }
        _ => {
            let (Some(page), Some(name)) = (page, kind.engine_kind()) else { return };
            let fallback = engine.content_setting(page, "", name).unwrap_or(0);
            engine.set_content_setting(page, url, name, rules::engine_value_to_store(value, fallback));
        }
    }
}

/// Developer Mode for the address's site: on, off, or the other way from now (`None`).
pub(crate) fn toggle_developer_mode(url: &str, on: Option<bool>) {
    let Some(host) = rules::developer_mode_host(url) else { return };
    let mut hosts = developer_mode_hosts();
    let on = on.unwrap_or_else(|| !rules::developer_mode_enabled(&hosts, &host));
    rules::set_developer_mode(&mut hosts, &host, on);
    let data = openarc_core::preferences::developer_mode_hosts_write(hosts);
    openarc_native::set_defaults_data(DEVELOPER_MODE_HOSTS, Some(&data));
}

/// Developer Mode's sites and the local servers turned out of it, brought from another browser; returns how many
/// sites came in.
pub(crate) fn import_developer_mode_hosts(imported: openarc_core::preferences::CoreDeveloperModeHosts) -> usize {
    let mut hosts = developer_mode_hosts();
    let before = hosts.clone();
    for host in imported.enabled {
        if !hosts.enabled.contains(&host) {
            hosts.enabled.push(host);
        }
    }
    for host in imported.disabled_defaults {
        if !hosts.disabled_defaults.contains(&host) && !hosts.enabled.contains(&host) {
            hosts.disabled_defaults.push(host);
        }
    }
    if hosts == before {
        return 0;
    }
    let added = hosts.enabled.len() - before.enabled.len();
    let data = openarc_core::preferences::developer_mode_hosts_write(hosts);
    openarc_native::set_defaults_data(DEVELOPER_MODE_HOSTS, Some(&data));
    added
}

/// Whether Developer Mode is on for the address's site; none for an address without one.
pub(crate) fn developer_mode_on(url: &str) -> Option<bool> {
    rules::developer_mode_host(url).map(|host| rules::developer_mode_enabled(&developer_mode_hosts(), &host))
}

/// Clear Cache empties the engine's HTTP cache; Clear Cookies deletes the cookies the page's address gets. The page
/// then loads again.
pub(crate) fn clear_site_data(engine: std::rc::Rc<dyn PageEngine>, page: PageId, url: &str, cookies: bool) {
    let reload = engine.clone();
    if !cookies {
        engine.devtools(page, "Network.clearBrowserCache", "{}", Box::new(move |_| reload.reload_ignoring_cache(page)));
        return;
    }
    // Only this site's cookies: deleting every cookie would sign the person out everywhere.
    let params = serde_json::json!({ "urls": [url] }).to_string();
    engine.devtools(
        page,
        "Network.getCookies",
        &params,
        Box::new(move |answer| {
            let cookies = answer
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|value| value.get("cookies").and_then(|cookies| cookies.as_array()).cloned())
                .unwrap_or_default();
            for cookie in cookies {
                let params = serde_json::json!({
                    "name": cookie.get("name"),
                    "domain": cookie.get("domain"),
                    "path": cookie.get("path"),
                });
                reload.devtools(page, "Network.deleteCookies", &params.to_string(), Box::new(|_| {}));
            }
            reload.reload_ignoring_cache(page);
        }),
    );
}

/// A content blocker's settings as stored, or its defaults.
fn content_blocking() -> openarc_core::content_blocking::blocker::CoreContentBlockingSettings {
    crate::content_blocking::stored_settings()
}

fn developer_mode_hosts() -> openarc_core::preferences::CoreDeveloperModeHosts {
    openarc_native::defaults_data(DEVELOPER_MODE_HOSTS)
        .and_then(|data| openarc_core::preferences::developer_mode_hosts_read(data.into()))
        .unwrap_or_default()
}

fn media_answer(
    decisions: &[CoreSitePermissionDecision],
    profile: Option<&str>,
    origin: &str,
    kind: CoreSitePermissionKind,
) -> Option<bool> {
    let profile = profile?;
    decisions.iter().rev().find(|d| d.profile_id == profile && d.origin == origin && d.kind == kind).map(|d| d.allowed)
}

fn change_media_answer(
    mut decisions: Vec<CoreSitePermissionDecision>,
    profile: String,
    origin: String,
    kind: CoreSitePermissionKind,
    value: SiteSettingValue,
) -> Vec<CoreSitePermissionDecision> {
    if matches!(value, SiteSettingValue::Allow | SiteSettingValue::Block) {
        return openarc_core::site_permissions::recording(
            value == SiteSettingValue::Allow,
            origin,
            vec![kind],
            profile,
            decisions,
        );
    }
    decisions.retain(|d| !(d.profile_id == profile && d.origin == origin && d.kind == kind));
    decisions
}

impl BrowserWindow {
    /// View ▸ Open Extensions (⌘E) and the site button: opens the site control center.
    pub(super) fn open_extensions(&mut self, _: &OpenExtensions, window: &mut Window, cx: &mut Context<Self>) {
        // Shown again from the menu, as a transient popover closes on the click and opens anew.
        self.close_site_controls(cx);
        if self.session.shown_tab().is_none() {
            return;
        }
        self.refresh_extensions(cx);
        self.window_handle = Some(window.window_handle());
        self.open_site_panel(window, cx);
    }

    /// Open Extensions as a key: the first ⌘E opens the control center, and each further E while Command stays down
    /// opens the next pinned extension, wrapping around (`core_extension_cycle_next`).
    pub(super) fn open_extensions_held(&mut self, _: &OpenExtensions, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_core::shortcuts::{extension_cycle_continues, extension_cycle_next};
        let now = crate::clock::Instant::now();
        let since = self.extension_cycle.as_ref().map(|(at, _)| (now - *at).as_secs_f64());
        let held = window.modifiers().secondary(cx);
        let cycling = held && extension_cycle_continues(since, self.extension_cycle_released);
        let current = self.extension_cycle.as_ref().and_then(|(_, id)| id.clone());
        self.refresh_extensions(cx);
        let pinned = self.pinned_extensions.iter().filter(|e| e.enabled).map(|e| e.id.clone()).collect();
        let next = extension_cycle_next(pinned, current, cycling);
        self.extension_cycle = held.then(|| (now, next.clone()));
        self.extension_cycle_released = false;
        match next {
            Some(id) => {
                self.close_site_controls(cx);
                self.open_extension(&id, window, cx);
            }
            None => self.open_extensions(&OpenExtensions, window, cx),
        }
    }

    /// The site button: the control center opens under it, or goes when it shows, also when the button's press
    /// already dismissed it as a click outside, as a transient popover's button does.
    pub(super) fn toggle_site_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.site_controls.take_dismissed_by_click() || self.site_controls.is_open() {
            self.close_site_controls(cx);
            return;
        }
        self.open_extensions(&OpenExtensions, window, cx);
    }

    /// The popover goes; the browser window takes the keys back first, as the other popovers do.
    pub(super) fn close_site_controls(&mut self, cx: &mut Context<Self>) {
        self.close_site_panel(cx);
    }

    /// Takes what the panel shows from the window again, after a change it made or the page moved on.
    pub(super) fn refresh_site_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_site_panel(window, cx);
    }

    /// The "…" menu: Clear Cache, Clear Cookies, Developer Mode, the Boost items, the video viewer, the extension
    /// items and All Site Settings….
    fn show_site_more_menu(
        &mut self,
        url: String,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        #[derive(Clone, Copy)]
        enum Choice {
            ClearCache,
            ClearCookies,
            DeveloperMode,
            FormatJson,
            ManageBoosts,
            NewBoost,
            DescribeBoost,
            VideoViewer,
            Manage,
            Add,
            AllSettings,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let has_page = self.shown_page().is_some();
        let developer_mode = developer_mode_on(&url);
        let can_edit_boost = self.current_boost_host().is_some() && page_tools::is_web(&url);
        let mut items = vec![
            (MenuItem::new(ts("browser.site_control.clear_cache"), has_page), Choice::ClearCache),
            (MenuItem::new(ts("browser.site_control.clear_cookies"), has_page), Choice::ClearCookies),
            (MenuItem::separator(), Choice::None),
        ];
        if let Some(on) = developer_mode {
            let title = if on { ts("browser.menu.developer_mode_off") } else { ts("browser.menu.developer_mode_on") };
            items.push((MenuItem::new(title, true), Choice::DeveloperMode));
            // Format JSON: the site's JSON documents as a tree while it is in Developer Mode.
            if on {
                let mut format = MenuItem::new(ts("browser.developer.format_json"), true);
                format.checked = openarc_native::defaults_bool(page_tools::FORMATS_JSON, true);
                items.push((format, Choice::FormatJson));
            }
        }
        items.extend([
            (MenuItem::new(ts("browser.site_control.manage_boosts"), true), Choice::ManageBoosts),
            (MenuItem::new(ts("browser.site_control.new_boost_menu"), can_edit_boost), Choice::NewBoost),
            (MenuItem::new(ts("browser.menu.describe_boost"), self.can_describe_boost()), Choice::DescribeBoost),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new(ts("browser.menu.toggle_video_viewer"), self.can_use_page_tools()), Choice::VideoViewer),
            (MenuItem::new(ts("browser.extensions.manage"), true), Choice::Manage),
            (MenuItem::new(ts("browser.extensions.add"), true), Choice::Add),
            (MenuItem::separator(), Choice::None),
            (
                MenuItem::new(
                    ts("browser.site_control.all_site_settings"),
                    openarc_core::site_permissions::origin(url.clone())
                        .is_some_and(|origin| origin.starts_with("http")),
                ),
                Choice::AllSettings,
            ),
        ]);
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update_in(cx, |this, window, cx| {
                if matches!(choice, Choice::DeveloperMode) {
                    toggle_developer_mode(&url, None);
                    this.refresh_site_controls(window, cx);
                    return;
                }
                this.close_site_controls(cx);
                match choice {
                    Choice::ClearCache | Choice::ClearCookies => {
                        if let Some(page) = this.shown_page() {
                            clear_site_data(this.engine.clone(), page, &url, matches!(choice, Choice::ClearCookies));
                        }
                    }
                    Choice::ManageBoosts => this.view_boosts(&super::ViewBoosts, window, cx),
                    Choice::NewBoost => this.new_current_site_boost(window, cx),
                    Choice::DescribeBoost => window.dispatch_action(Box::new(super::DescribeBoost), cx),
                    Choice::VideoViewer => this.toggle_video_viewer(&ToggleVideoViewer, window, cx),
                    Choice::Manage => this.open_site_link("openarc://extensions/", window, cx),
                    Choice::Add => this.open_site_link("https://chromewebstore.google.com/", window, cx),
                    Choice::AllSettings => SiteControlsHost::open_all_site_settings(this, &url, window, cx),
                    Choice::FormatJson => {
                        let on = openarc_native::defaults_bool(page_tools::FORMATS_JSON, true);
                        openarc_native::set_defaults_bool(page_tools::FORMATS_JSON, !on);
                        this.reload(&super::Reload, window, cx);
                    }
                    Choice::DeveloperMode | Choice::None => {}
                }
            })
            .ok();
        })
        .detach();
    }
}

impl SiteControlsHost for BrowserWindow {
    fn copy_full_page_capture(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        let image = gpui::Image::from_bytes(gpui::ImageFormat::PNG, png.clone());
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
        self.show_page_note(super::page_note::PageNoteKind::Copied(std::sync::Arc::new(png)), cx);
    }

    fn full_page_capture_note(&mut self, key: &str, cx: &mut Context<Self>) {
        self.show_page_tool_note(crate::ui::settings::t(key), cx);
    }

    fn site_controls_state(&mut self) -> &mut SiteControlsState {
        &mut self.site_controls
    }

    fn site_engine(&self) -> std::rc::Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn site_url(&self) -> Option<String> {
        Some(self.session.shown_tab()?.url().to_owned())
    }

    fn site_page(&self) -> Option<PageId> {
        self.shown_page()
    }

    fn site_profile(&self) -> Option<String> {
        (!self.is_incognito()).then(|| self.session.shown_page_profile())
    }

    /// The popover's place: its card centered under the site button, the arrow's tip below it, kept in the window.
    fn site_controls_place(&self, height: f32, window: &Window, cx: &gpui::App) -> (gpui::Point<Pixels>, f32) {
        let viewport = window.viewport_size();
        // In the site toolbar it hangs under the toolbar's button, its arrow's tip 2 pt below it as in the sidebar.
        if let Some(button) = self.toolbar_item_bounds("siteControls") {
            let center = button.center().x;
            let left = (center - px(WIDTH / 2.)).max(px(5.)).min(viewport.width - px(WIDTH + 5.));
            let top =
                (button.bottom() + px(TIP_BELOW_ROW - 32.)).min(viewport.height - px(height + ARROW + 5.)).max(px(0.));
            return (point(left, top), f32::from(center - left));
        }
        let row_right = if self.sidebar_docked() {
            self.in_sidebar(
                theme::SIDEBAR_OUTER_PADDING + self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.,
                window,
            )
        } else {
            theme::CONTENT_EDGE_INSET + px(64.)
        };
        // The site button stands one action (28 pt) before the row's end when the Chat button follows it
        // (`header.rs`).
        let chat_slot = if self.shows_chat_button(cx) { 28. } else { 0. };
        let button_center = if self.sidebar_docked() && self.shows_only_icons() {
            self.in_sidebar(theme::SIDEBAR_RAIL_WIDTH / 2., window)
        } else {
            row_right - px(5. + 14. + chat_slot)
        };
        let sidebar_top = if self.sidebar_docked() { self.sidebar_top() } else { self.strip_height() };
        let row_top =
            sidebar_top + theme::SIDEBAR_OUTER_PADDING + self.header_buttons_height() + theme::SIDEBAR_SECTION_SPACING;
        let left = (button_center - px(WIDTH / 2.)).max(px(5.)).min(viewport.width - px(WIDTH + 5.));
        let top = (row_top + px(TIP_BELOW_ROW)).min(viewport.height - px(height + ARROW + 5.)).max(px(0.));
        (point(left, top), f32::from(button_center - left))
    }

    fn site_snapshot(&self, window: &Window) -> Snapshot {
        let tab = self.session.shown_tab();
        let url = tab.map(|tab| tab.url().to_owned()).unwrap_or_default();
        let web = page_tools::is_web(&url);
        let tools = self.can_use_page_tools();
        let can_edit_boost = self.current_boost_host().is_some() && web;
        let mut enabled = vec![Key::Share];
        if can_edit_boost {
            enabled.push(Key::NewBoost);
        }
        if self.can_capture_area() {
            enabled.push(Key::Capture);
        }
        if tools
            && cfg!(target_os = "macos")
            && self.shown_page().is_some_and(|page| matches!(self.engine.page_engine_name(page), "chrome" | "ladybird"))
        {
            enabled.push(Key::CaptureFullPage);
        }
        if tools {
            enabled.extend([Key::Reader, Key::DarkMode, Key::Summarize]);
            if self.can_watch_page() {
                enabled.push(Key::NotifyMe);
            }
        }
        let mut lit = Vec::new();
        if self.is_reader_shown() {
            lit.push(Key::Reader);
        }
        if self.is_site_dark_mode_on() {
            lit.push(Key::DarkMode);
        }
        if web && crate::page_watches::watch_for(&url).is_some() {
            lit.push(Key::NotifyMe);
        }
        let tiles = self
            .extensions
            .iter()
            .map(|extension| Tile {
                id: extension.id.clone(),
                name: extension.name.clone(),
                icon: extension.icon.clone(),
                enabled: extension.enabled,
            })
            .collect();
        let boosts = self
            .boosts
            .borrow()
            .matching(&url)
            .into_iter()
            .map(|boost| BoostRow {
                id: boost.sync_id.clone(),
                title: boosts::display_title(boost),
                enabled: boost.is_enabled,
            })
            .collect();
        let security = tab.map_or(CorePageSecurity::None, |tab| self.tab_security(tab.id()));
        Snapshot {
            enabled,
            lit,
            tiles,
            boosts,
            settings: site_setting_rows(self, &url),
            security,
            can_open_more: tab.is_some(),
            dark: Theme::for_window(window).dark,
        }
    }

    fn site_controls_event(&mut self, event: SiteControlsEvent, window: &mut Window, cx: &mut Context<Self>) {
        let origin = self.site_controls.origin();
        let url = self.session.shown_tab().map(|tab| tab.url().to_owned()).unwrap_or_default();
        match event {
            SiteControlsEvent::Key(Key::Share, bounds) => {
                // The system's picker hangs from the key, in the popover.
                if self.site_controls.is_open() {
                    crate::platform::share(window, gpui::Bounds::new(origin + bounds.origin, bounds.size), &url);
                }
                return;
            }
            // Reader and Dark Mode switch the page in place: the popover stays, its key lit or not.
            SiteControlsEvent::Key(Key::Reader, _) => self.toggle_reader(&ToggleReader, window, cx),
            SiteControlsEvent::Key(Key::DarkMode, _) => self.toggle_site_dark_mode(&ToggleSiteDarkMode, window, cx),
            SiteControlsEvent::Key(key, _) => {
                self.close_site_controls(cx);
                match key {
                    Key::NewBoost => self.edit_current_site_boost(&super::EditBoost, window, cx),
                    // Option-click: the page in Portrait Mode instead.
                    Key::CaptureFullPage if window.modifiers().alt => {
                        self.capture_in_portrait_mode(&super::portrait::CaptureInPortraitMode, window, cx)
                    }
                    Key::CaptureFullPage => SiteControlsHost::capture_full_page(self, window, cx),
                    Key::Reader => self.toggle_reader(&ToggleReader, window, cx),
                    Key::DarkMode => self.toggle_site_dark_mode(&ToggleSiteDarkMode, window, cx),
                    Key::Summarize => self.summarize_page(&SummarizePage, window, cx),
                    Key::NotifyMe => window.dispatch_action(Box::new(super::WatchPage), cx),
                    Key::Capture => self.begin_area_capture(window, cx),
                    Key::Share => {}
                }
                return;
            }
            SiteControlsEvent::Extension(id) => {
                self.close_site_controls(cx);
                self.open_extension(&id, window, cx);
                return;
            }
            SiteControlsEvent::ExtensionMenu(id, position) => {
                self.show_extension_menu(&id, origin + position, window, cx);
            }
            SiteControlsEvent::AddExtension => {
                self.close_site_controls(cx);
                self.open_site_link("https://chromewebstore.google.com/", window, cx);
                return;
            }
            SiteControlsEvent::ManageExtensions => {
                self.close_site_controls(cx);
                self.open_site_link("openarc://extensions/", window, cx);
                return;
            }
            SiteControlsEvent::ToggleBoost(id) => {
                let enabled = self.boosts.borrow().boost(&id).is_some_and(|boost| boost.is_enabled);
                self.set_boost_enabled(&id, !enabled, cx);
            }
            SiteControlsEvent::EditBoost(id) => {
                self.close_site_controls(cx);
                let target = self.boosts.borrow().boost(&id).map(BoostTarget::of);
                if let Some(target) = target {
                    self.open_boost_editor(target, window, cx);
                }
                return;
            }
            SiteControlsEvent::Setting(kind, value, position) => {
                SiteControlsHost::show_site_setting_menu(self, kind, value, url, origin + position, window, cx);
                return;
            }
            SiteControlsEvent::Certificate => {
                self.close_site_controls(cx);
                if let Some(page) = self.shown_page() {
                    crate::platform::show_certificates(window, &self.engine.certificate_chain(page));
                }
                return;
            }
            SiteControlsEvent::More(position) => {
                self.show_site_more_menu(url, origin + position, window, cx);
                return;
            }
            SiteControlsEvent::Dismiss => {
                self.close_site_controls(cx);
                return;
            }
        }
        self.refresh_site_controls(window, cx);
    }

    fn open_site_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session.open_tab(url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{PressDismissal, SiteControlsState, change_media_answer, media_answer};
    use crate::clock::Instant;
    use openarc_core::site_controls::SiteSettingValue::{Allow, Ask, Block};
    use openarc_core::site_permissions::CoreSitePermissionKind::{Camera, Microphone};
    use std::time::Duration;

    #[test]
    fn changing_one_media_answer_keeps_the_other_profile_and_permission() {
        let origin = "https://example.org";
        let decisions = change_media_answer(vec![], "Default".into(), origin.into(), Camera, Block);
        let decisions = change_media_answer(decisions, "Profile 1".into(), origin.into(), Camera, Allow);
        let decisions = change_media_answer(decisions, "Profile 1".into(), origin.into(), Microphone, Block);
        assert_eq!(media_answer(&decisions, Some("Default"), origin, Camera), Some(false));
        assert_eq!(media_answer(&decisions, Some("Profile 1"), origin, Camera), Some(true));
        assert_eq!(media_answer(&decisions, None, origin, Camera), None);
        let decisions = change_media_answer(decisions, "Profile 1".into(), origin.into(), Camera, Ask);
        assert_eq!(media_answer(&decisions, Some("Profile 1"), origin, Camera), None);
        assert_eq!(media_answer(&decisions, Some("Profile 1"), origin, Microphone), Some(false));
        assert_eq!(media_answer(&decisions, Some("Default"), origin, Camera), Some(false));
    }

    #[test]
    fn the_button_press_that_dismissed_it_counts_once() {
        let mut state = SiteControlsState {
            dismissed_outside: PressDismissal(Some(Instant::now())),
            ..SiteControlsState::default()
        };
        assert!(state.take_dismissed_by_click());
        assert!(!state.take_dismissed_by_click());
    }

    #[test]
    fn an_old_dismissal_lets_the_button_open_it() {
        let earlier = Instant::now().checked_sub(Duration::from_secs(2));
        let mut state =
            SiteControlsState { dismissed_outside: PressDismissal(earlier), ..SiteControlsState::default() };
        assert!(!state.take_dismissed_by_click());
    }
}
