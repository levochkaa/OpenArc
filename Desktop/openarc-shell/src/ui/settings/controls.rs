//! The pieces Settings panes are made of, drawn as the AppKit interface's `BrowserSettingsViewController` lays them
//! out with `BrowserNativeControls`: sections of cards with rows split by hairlines, a colored badge before a
//! setting's title, and the system's small switch, pop-up button and push button.

use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Rgba, Role, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, svg,
};

use super::registry;
use crate::ui::{
    symbols::{self, Weight},
    theme,
};

/// `BrowserSettingsLayout`.
pub const WINDOW_WIDTH: f32 = 684.;
/// The window's content under the toolbar.
pub const CONTENT_HEIGHT: f32 = 562.;
/// Leave room for the window title when OpenArc draws it above the tabs.
pub fn toolbar_height() -> f32 {
    TOOLBAR_ROW_HEIGHT + if cfg!(target_os = "macos") || crate::ui::wayland_popups() { 32. } else { 6. }
}
/// The row of panes: 48 pt items and 8 pt under them.
pub const TOOLBAR_ROW_HEIGHT: f32 = 56.;
pub const CONTENT_PADDING: f32 = 24.;
pub const CONTENT_SPACING: f32 = 16.;
pub const PICKER_WIDTH: f32 = 190.;
pub const CARD_RADIUS: f32 = 10.;
pub const CARD_HORIZONTAL_PADDING: f32 = 14.;
pub const CARD_VERTICAL_PADDING: f32 = 6.;
pub const BADGE_SIDE: f32 = 20.;
pub const CONTROL_HEIGHT: f32 = 24.;

fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Rgba {
    Rgba { r: red as f32 / 255., g: green as f32 / 255., b: blue as f32 / 255., a: alpha }
}

fn white(alpha: f32) -> Rgba {
    rgba(255, 255, 255, alpha)
}

fn black(alpha: f32) -> Rgba {
    rgba(0, 0, 0, alpha)
}

/// The system colors the panes use (`NSColor.windowBackgroundColor`, `labelColor` and the like), for one appearance.
#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub dark: bool,
    /// The window is the key window: switches and the selected pane take the accent then.
    pub active: bool,
    pub window: Rgba,
    pub toolbar: Rgba,
    pub toolbar_separator: Rgba,
    pub toolbar_selection: Rgba,
    pub window_title_inactive: Rgba,
    pub card_fill: Rgba,
    pub card_stroke: Rgba,
    pub separator: Rgba,
    pub label: Rgba,
    pub secondary: Rgba,
    pub tertiary: Rgba,
    pub control_fill: Rgba,
    pub control_fill_pressed: Rgba,
    pub field_fill: Rgba,
    pub field_stroke: Rgba,
    pub search_fill: Rgba,
    pub search_stroke: Rgba,
    pub error: Rgba,
}

impl Colors {
    pub fn new(window: &Window) -> Self {
        let dark = matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
        Self::for_appearance(dark, window.is_window_active())
    }

    pub(crate) fn for_appearance(dark: bool, active: bool) -> Self {
        if dark {
            Self {
                dark,
                active,
                window: rgba(30, 30, 30, 1.),
                toolbar: rgba(27, 27, 27, 1.),
                toolbar_separator: rgba(35, 35, 35, 1.),
                toolbar_selection: white(0.05),
                window_title_inactive: white(0.28),
                card_fill: white(0.05),
                card_stroke: white(0.08),
                separator: white(0.1),
                label: white(0.85),
                secondary: white(0.55),
                tertiary: white(0.25),
                control_fill: white(0.075),
                control_fill_pressed: white(0.15),
                field_fill: white(0.05),
                field_stroke: white(0.12),
                search_fill: black(0.1),
                search_stroke: white(0.08),
                error: rgba(255, 69, 58, 1.),
            }
        } else {
            Self {
                dark,
                active,
                window: rgba(236, 236, 236, 1.),
                toolbar: rgba(232, 232, 232, 1.),
                toolbar_separator: rgba(214, 214, 214, 1.),
                toolbar_selection: black(0.06),
                window_title_inactive: black(0.26),
                card_fill: white(1.),
                card_stroke: black(0.08),
                separator: black(0.1),
                label: black(0.85),
                secondary: black(0.5),
                tertiary: black(0.26),
                control_fill: black(0.06),
                control_fill_pressed: black(0.14),
                field_fill: white(1.),
                field_stroke: black(0.15),
                search_fill: black(0.05),
                search_stroke: black(0.1),
                error: rgba(255, 59, 48, 1.),
            }
        }
    }
}

/// The system colors badges take (`NSColor.systemBlue` and the others), for one appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemColor {
    Gray,
    Indigo,
    Purple,
    Blue,
    Orange,
    Teal,
    Green,
    Red,
}

impl SystemColor {
    pub fn rgba(self, dark: bool) -> Rgba {
        let (light, night) = match self {
            SystemColor::Gray => ((142, 142, 147), (152, 152, 157)),
            SystemColor::Indigo => ((88, 86, 214), (94, 92, 230)),
            SystemColor::Purple => ((175, 82, 222), (191, 90, 242)),
            SystemColor::Blue => ((0, 122, 255), (10, 132, 255)),
            SystemColor::Orange => ((255, 149, 0), (255, 159, 10)),
            SystemColor::Teal => ((48, 176, 199), (64, 200, 224)),
            SystemColor::Green => ((52, 199, 89), (48, 209, 88)),
            SystemColor::Red => ((255, 59, 48), (255, 69, 58)),
        };
        let (red, green, blue) = if dark { night } else { light };
        rgba(red, green, blue, 1.)
    }
}

/// `BrowserSettingsIcon.icons`: the badge of each setting by its ID.
pub fn badge_of(id: &str) -> Option<(&'static str, SystemColor)> {
    use SystemColor::*;
    // Each plugin's switch shares one badge; its own settings rows stay without one, under it.
    let id = if id.starts_with("plugin:") && id.matches(':').count() == 1 { "plugin" } else { id };
    Some(match id {
        "automatic-updates" => ("arrow.down.circle.fill", Gray),
        "chat-account" => ("bubble.left.and.text.bubble.right.fill", Teal),
        "chat-agent" => ("shippingbox.fill", Teal),
        "chat-button" => ("bubble.left.fill", Teal),
        "dictation-engine" => ("mic.fill", Teal),
        "update-channel" => ("shippingbox.fill", Gray),
        "update-edition" => ("square.stack.3d.up.fill", Gray),
        "engine" => ("cpu.fill", Orange),
        "interface" => ("sidebar.left", Indigo),
        "appearance" => ("circle.lefthalf.filled", Indigo),
        "adaptive-dark-mode" => ("moon.fill", Indigo),
        "theme" => ("paintpalette.fill", Indigo),
        "plugin" => ("puzzlepiece.extension.fill", Purple),
        "sidebar-position" => ("sidebar.left", Indigo),
        "recent-pages-previews" => ("rectangle.stack.fill", Blue),
        "mail-previews" => ("envelope.fill", Blue),
        "calendar-previews" => ("calendar", Blue),
        "meeting-reminder" => ("bell", Blue),
        "folder-previews" => ("folder.fill", Blue),
        "warn-before-quitting" => ("exclamationmark.triangle.fill", Orange),
        "confirm-profile-moves" => ("person.2.fill", Teal),
        "blurred-background" => ("camera.filters", Purple),
        "split-focus-ring" => ("rectangle.split.2x1", Teal),
        "battery-saver" => ("battery.75percent", Green),
        "block-ads" => ("hand.raised.fill", Red),
        "block-trackers" => ("eye.slash.fill", Blue),
        "block-cookie-banners" => ("checkmark.shield.fill", Orange),
        "filter-lists" => ("list.bullet.rectangle.fill", Gray),
        "small-window-links" => ("macwindow", Green),
        "little-window-option-command-click" => ("command", Green),
        "little-window-any-app" => ("square.on.square", Green),
        "small-window-lifetime" => ("timer", Green),
        "peek" => ("eye.fill", Purple),
        "email-links" => ("envelope.fill", Blue),
        "peek-other-sites" => ("arrow.up.forward.square.fill", Purple),
        "temporary-tab-lifetime" | "automatic-tab-archival" => ("archivebox.fill", Orange),
        "search-engine" => ("magnifyingglass", Blue),
        "search-suggestions" => ("text.magnifyingglass", Blue),
        "instant-answers" => ("bolt.fill", Orange),
        "ai-search-suggestion" => ("sparkles", Purple),
        "ai-search-provider" => ("sparkle.magnifyingglass", Purple),
        "new-documents-app" => ("doc.badge.plus", Gray),
        "download-location" => ("arrow.down.to.line", Blue),
        "sound-effects" => ("speaker.wave.2.fill", Blue),
        "haptic-feedback" => ("hand.tap.fill", Blue),
        "restore-windows" => ("macwindow.on.rectangle", Green),
        "window-dragging-from-page-top" => ("rectangle.topthird.inset.filled", Green),
        "bookmarks-bar" => ("bookmark.fill", Red),
        "openarc-toolbar" => ("menubar.rectangle", Blue),
        "toolbar-full-url" => ("ellipsis.rectangle.fill", Red),
        "picture-in-picture" => ("pip.fill", Purple),
        "streaming-in-webkit" => ("play.tv.fill", Red),
        "fairplay-in-chromium" => ("lock.shield.fill", Indigo),
        "passkeys-through-chrome" => ("key", Blue),
        "site-engines-reset" => ("arrow.uturn.backward", Gray),
        "share-theme-with-websites" => ("paintpalette.fill", Purple),
        "agent-access" => ("terminal.fill", Gray),
        "agent-auto-approve" => ("checkmark.shield.fill", Gray),
        "account.sync" => ("arrow.triangle.2.circlepath", Blue),
        "app-language" => ("globe", Teal),
        "default-browser" => ("globe", Blue),
        "default-browser-ask-again" => ("bell", Blue),
        _ => return None,
    })
}

/// A white symbol on a rounded square of its color, 20 pt a side.
pub fn badge(symbol: &str, color: SystemColor, colors: &Colors) -> Div {
    let glyph = symbols::symbol(symbol, 11., Weight::Semibold);
    div()
        .flex_none()
        .size(px(BADGE_SIDE))
        .rounded(px(5.))
        .bg(color.rgba(colors.dark))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(gpui::white()))
}

/// A picture `side` points square from PNG bytes.
pub fn picture(png: &std::sync::Arc<gpui::Image>, side: f32) -> gpui::Img {
    gpui::img(png.clone()).size(px(side)).flex_none()
}

/// A line of text in the system font.
pub fn text(value: impl Into<SharedString>, size: f32, weight: FontWeight, color: impl Into<Hsla>) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line_height(size)))
        .font_weight(weight)
        .text_color(color.into())
        .child(value.into())
}

/// The system font's line height at `size`, as an `NSTextField` label takes it (its fitting height, the same at
/// every weight).
pub fn line_height(size: f32) -> f32 {
    const MEASURED: [f32; 26] = [
        11., 13., 14., 15., 16., 17., 19., 19., 20., 21., 23., 24., 25., 26., 27., 28., 29., 30., 32., 33., 34., 35.,
        37., 38., 39., 40.,
    ];
    match size as usize {
        0..=8 => 11.,
        whole @ 9..=34 => MEASURED[whole - 9],
        _ => (size * 1.17).ceil(),
    }
}

/// A setting's title and, under it, its detail in the secondary color.
pub fn title_detail(title: impl Into<SharedString>, detail: Option<String>, colors: &Colors) -> Div {
    let mut column =
        div().flex().flex_col().gap(px(2.)).min_w_0().child(text(title, 13., FontWeight::NORMAL, colors.label));
    if let Some(detail) = detail {
        column = column.child(text(detail, 12., FontWeight::NORMAL, colors.secondary));
    }
    column
}

/// A setting's badge before its label, when the setting has one.
pub fn with_badge(id: Option<&str>, label: impl IntoElement, colors: &Colors) -> AnyElement {
    match id.and_then(badge_of) {
        Some((symbol, color)) => div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .min_w_0()
            .child(badge(symbol, color, colors))
            .child(div().flex_1().min_w_0().child(label))
            .into_any_element(),
        None => label.into_any_element(),
    }
}

/// A row among others like it, under an element ID of its own: rows repeat their controls' identifiers, as the
/// AppKit interface's do, and the ID keeps their elements apart.
pub fn keyed(key: impl Into<gpui::ElementId>, row: impl IntoElement) -> AnyElement {
    div().id(key.into()).w_full().flex().flex_col().child(row).into_any_element()
}

/// A row: its label at the leading edge, 8 pt above and below, and its control at the trailing edge, centered.
pub fn row(label: impl IntoElement, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.))
        .min_h(px(CONTROL_HEIGHT + 12.))
        .child(div().flex_1().min_w_0().py(px(8.)).child(label))
        .child(div().flex_none().child(control))
}

/// A row of a title, an optional detail and the setting's badge, then its control.
pub fn setting_row(
    id: Option<&str>,
    title: impl Into<SharedString>,
    detail: Option<String>,
    control: impl IntoElement,
    colors: &Colors,
) -> Div {
    row(with_badge(id, title_detail(title, detail, colors), colors), control)
}

/// A section: its title in the secondary color, then its rows in a card.
pub fn section(title: impl Into<SharedString>, rows: Vec<AnyElement>, colors: &Colors) -> Div {
    section_with(title, rows, true, colors)
}

/// A section whose rows draw their own lines between them ([`card_with`]).
pub fn section_with(title: impl Into<SharedString>, rows: Vec<AnyElement>, dividers: bool, colors: &Colors) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .w_full()
        .child(div().px(px(4.)).child(text(title, 13., FontWeight::SEMIBOLD, colors.secondary)))
        .child(card_with(rows, dividers, colors))
}

/// A rounded, outlined card around rows, a hairline between each two.
pub fn card(rows: Vec<AnyElement>, colors: &Colors) -> Div {
    card_with(rows, true, colors)
}

/// A card whose rows draw their own lines between them, as the Shortcuts rows do; `dividers` adds the 1 pt ones
/// the other sections put between their rows.
pub fn card_with(rows: Vec<AnyElement>, dividers: bool, colors: &Colors) -> Div {
    let mut body = div().flex().flex_col().w_full();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 && dividers {
            body = body.child(div().h(px(1.)).w_full().bg(colors.separator));
        }
        body = body.child(row);
    }
    div()
        .w_full()
        .rounded(px(CARD_RADIUS))
        .bg(colors.card_fill)
        .border_1()
        .border_color(colors.card_stroke)
        .px(px(CARD_HORIZONTAL_PADDING - 1.))
        .py(px(CARD_VERTICAL_PADDING - 1.))
        .child(body)
}

/// A secondary note inside a card, 8 pt above and below.
pub fn note(value: impl Into<SharedString>, colors: &Colors) -> AnyElement {
    div().py(px(8.)).child(text(value, 12., FontWeight::NORMAL, colors.secondary)).into_any_element()
}

/// `BrowserActionToggle`: the system's mini switch, a 36 × 16 pt track with a 21 × 13 pt knob, the accent's while
/// the window is key and on, gray else. The knob takes the track's height less the same inset above and below, and
/// the same inset from its side: GPUI snaps each length to device pixels on its own, so a knob with a height of its
/// own would sit a pixel off center at 100 %, 150 % and 175 %.
pub fn switch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    colors: &Colors,
    toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (id, label): (SharedString, SharedString) = (id.into(), label.into());
    let toggle: registry::Toggle = std::rc::Rc::new(toggle);
    registry::note_switch(&id, &label, on, enabled, &toggle);
    let track = match (on, colors.active, colors.dark) {
        (true, true, _) => Rgba::from(theme::accent_color()),
        (true, false, true) => white(0.14),
        (true, false, false) => black(0.13),
        (false, _, true) => white(0.09),
        (false, _, false) => black(0.09),
    };
    let knob = if colors.dark { rgba(226, 226, 226, 1.) } else { white(1.) };
    let (width, height, knob_width, inset) = (36., 16., 21., 1.5);
    let knob_slot = div().absolute().top(px(inset)).bottom(px(inset)).w(px(knob_width));
    let knob_slot = if on { knob_slot.right(px(inset)) } else { knob_slot.left(px(inset)) };
    div()
        .id(id.clone())
        .role(Role::Switch)
        .accessibility_id(id)
        .aria_label(label)
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .bg(track)
        .when(!enabled, |switch| switch.opacity(0.5))
        .when(enabled, |switch| {
            let pressed = toggle.clone();
            switch
                .on_click(move |_: &ClickEvent, window, cx| {
                    toggle(!on, window, cx);
                })
                // A press from assistive technology switches it even scrolled out of view, as AppKit's switches
                // answer it, where a click at its center would land elsewhere.
                .on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| pressed(!on, window, cx))
        })
        .child(knob_slot.rounded_full().bg(knob).shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.25),
            offset: gpui::point(px(0.), px(0.5)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: false,
        }]))
}

/// The width a line of text takes in the system font.
pub fn text_width(value: &str, size: f32, weight: FontWeight, window: &Window) -> Pixels {
    let font = gpui::Font { weight, ..gpui::font(theme::ui_font_family()) };
    let run = gpui::TextRun {
        len: value.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(value.to_owned().into(), px(size), &[run], None).width
}

/// Record the whole button in window coordinates, including the pane's scroll offset.
pub(super) fn button_bounds() -> (std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>, impl IntoElement) {
    let bounds = std::rc::Rc::new(std::cell::Cell::default());
    let recorded = bounds.clone();
    let probe = gpui::canvas(move |area, _, _| recorded.set(area), |_, _, _, _| {}).absolute().inset_0().size_full();
    (bounds, probe)
}

fn popup_title(titles: &[String], selected: Option<usize>) -> String {
    selected.and_then(|index| titles.get(index)).cloned().unwrap_or_else(|| super::t("browser.settings.choose"))
}

/// `NSPopUpButton`: the chosen item's title and the up-and-down chevrons, as wide as its widest item; a click shows
/// the items in the system's menu, the chosen one checked.
#[allow(clippy::too_many_arguments)]
pub fn popup(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    titles: Vec<String>,
    selected: Option<usize>,
    enabled: bool,
    colors: &Colors,
    window: &Window,
    choose: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (id, label): (SharedString, SharedString) = (id.into(), label.into());
    let choose: registry::Choose = std::rc::Rc::new(choose);
    registry::note_choice(&id, &label, &titles, selected, enabled, &choose);
    let title = popup_title(&titles, selected);
    let widest = titles
        .iter()
        .chain(selected.is_none().then_some(&title))
        .map(|title| f32::from(text_width(title, 13., FontWeight::NORMAL, window)))
        .fold(0., f32::max);
    let chevrons = symbols::symbol("chevron.up.chevron.down", 9., Weight::Bold);
    let color = if enabled { colors.label } else { colors.tertiary };
    let (bounds, probe) = button_bounds();
    div()
        .id(id.clone())
        .role(Role::ComboBox)
        .accessibility_id(id)
        .aria_label(label)
        // Its value is the chosen item's title, as `NSPopUpButton`'s is.
        .aria_value(title.clone())
        .flex_none()
        .w(px((widest + 47.).ceil()))
        .h(px(CONTROL_HEIGHT))
        .rounded(px(7.))
        .bg(colors.control_fill)
        .pl(px(12.))
        .pr(px(9.))
        .flex()
        .flex_row()
        .items_center()
        .child(
            div().flex_1().min_w_0().text_size(px(13.)).line_height(px(16.)).text_color(color).truncate().child(title),
        )
        .child(probe)
        .child(svg().path(chevrons.path).w(chevrons.size.width).h(chevrons.size.height).text_color(color))
        .when(enabled, |popup| {
            popup.on_click(move |_: &ClickEvent, window, cx| {
                let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
                let items: Vec<openarc_native::MenuItem> = titles
                    .iter()
                    .enumerate()
                    .map(|(index, title)| {
                        let mut item = openarc_native::MenuItem::new(title.clone(), true);
                        item.checked = Some(index) == selected;
                        item
                    })
                    .collect();
                let button = bounds.get();
                let choose = choose.clone();
                window
                    .spawn(cx, async move |cx| {
                        if let Some(index) = anchor.show_picker(cx, button, &items).await {
                            cx.update(|window, cx| choose(index, window, cx)).ok();
                        }
                    })
                    .detach();
            })
        })
}

/// The pop-up button right-aligned in the picker column, 190 pt wide, as `BrowserSettingsViewController.picker` sets it.
pub fn picker_column(popup: impl IntoElement) -> Div {
    div().w(px(PICKER_WIDTH)).flex().flex_row().justify_end().child(popup)
}

/// `BrowserActionButton`: a rounded push button with its title.
pub fn button(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    enabled: bool,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    button_with(id, None, title, enabled, colors, press)
}

/// A push button with a symbol before its title, as `imagePosition = .imageLeading` sets it.
pub fn button_with(
    id: impl Into<SharedString>,
    leading: Option<&str>,
    title: impl Into<SharedString>,
    enabled: bool,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let color = if enabled { colors.label } else { colors.tertiary };
    let leading = leading.map(|name| {
        let glyph = symbols::symbol(name, 12., Weight::Regular);
        svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(color)
    });
    let title: SharedString = title.into();
    let pressed = colors.control_fill_pressed;
    div()
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(title.clone())
        .flex_none()
        .h(px(CONTROL_HEIGHT))
        .px(px(12.))
        .rounded(px(7.))
        .bg(colors.control_fill)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .line_height(px(16.))
        .gap(px(3.))
        .text_color(color)
        .children(leading)
        .child(title)
        .when(enabled, |button| {
            button.active(move |style| style.bg(pressed)).on_click(move |_: &ClickEvent, window, cx| press(window, cx))
        })
}

/// A borderless row-wide button: its title in the label color and a chevron at the row's end, for a link into the
/// engine's own settings pages.
pub fn link_row(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let title: SharedString = title.into();
    let chevron = symbols::symbol("chevron.right", 13., Weight::Regular);
    div()
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(title.clone())
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().child(text(title, 13., FontWeight::NORMAL, colors.label)))
        .child(svg().path(chevron.path).w(chevron.size.width).h(chevron.size.height).text_color(colors.secondary))
        .on_click(move |_: &ClickEvent, window, cx| press(window, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::popup_title;

    #[test]
    fn a_mixed_choice_prompts_without_claiming_all_blockers_are_off() {
        let titles = ["Built-in Blocker".into(), "uBlock Origin Lite".into(), "None".into()];
        assert_eq!(popup_title(&titles, None), "Choose…");
        assert_eq!(popup_title(&titles, Some(2)), "None");
        assert_eq!(popup_title(&titles, Some(1)), "uBlock Origin Lite");
    }
}
