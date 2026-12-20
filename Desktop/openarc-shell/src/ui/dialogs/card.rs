//! Shared alert card for questions, prompts and reports.
use gpui::{FontWeight, Rgba, div, prelude::*, px};
pub(super) fn rgba(hex: u32, alpha: f32) -> Rgba {
    let mut color = gpui::rgb(hex);
    color.a = alpha;
    color
}

/// The alerts' own look, the same on every system and as the Mac's (`BrowserAlert`): a 450-point card, the
/// text column inset 38, an optional icon tile, a bold title, the message, fields, and the buttons 28 points from
/// the bottom trailing corner, the default last and showing a Return key, the cancel one an Esc key.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub(crate) background: Rgba,
    pub(crate) title: Rgba,
    pub(crate) message: Rgba,
    pub(crate) tile: Rgba,
    pub(crate) symbol: Rgba,
    pub(crate) secondary_fill: Rgba,
    pub(crate) secondary_border: Rgba,
    pub(crate) secondary_shadow: Rgba,
    pub(crate) secondary_text: Rgba,
    pub(crate) escape_fill: Rgba,
    pub(crate) escape_text: Rgba,
    pub(crate) primary_ring: Rgba,
    pub(crate) primary_shadow: Rgba,
    pub(crate) field_fill: Rgba,
    pub(crate) field_border: Rgba,
    pub(crate) dark: bool,
}

pub(crate) const WIDTH: f32 = 450.;
pub(crate) const INSET: f32 = 38.;
pub(crate) const ICON: f32 = 62.;
pub(crate) const ICON_RADIUS: f32 = 13.;
pub(crate) const SYMBOL: f32 = 26.;
pub(crate) const ICON_TITLE: f32 = 17.;
pub(crate) const TITLE_MESSAGE: f32 = 16.;
#[cfg(not(target_os = "macos"))]
pub(crate) const TITLE_FIELD: f32 = 24.;
#[cfg(not(target_os = "macos"))]
pub(crate) const MESSAGE_BUTTONS: f32 = 38.;
pub(crate) const FIELD_BUTTONS: f32 = 22.;
pub(crate) const TITLE_SIZE: f32 = 17.;
pub(crate) const TITLE_LINE: f32 = 21.;
pub(crate) const TEXT_SIZE: f32 = 14.;
pub(crate) const TEXT_LINE: f32 = 17.;
// Full addresses in a sharing question may span many lines. Keep its buttons visible, as in OAAlert.
#[cfg(not(target_os = "macos"))]
pub(crate) const MESSAGE_LIMIT: f32 = 16. * TEXT_LINE;
#[cfg(not(target_os = "macos"))]
pub(crate) const FIELD_HEIGHT: f32 = 36.;
pub(crate) const FIELD_RADIUS: f32 = 5.;
#[cfg(not(target_os = "macos"))]
pub(crate) const FIELD_INSET: f32 = 8.;
pub(crate) const BUTTON_INSET: f32 = 28.;
pub(crate) const BUTTON_GAP: f32 = 8.;
pub(crate) const BUTTON_HEIGHT: f32 = 36.;
pub(crate) const BUTTON_RADIUS: f32 = 6.;
pub(crate) const BUTTON_PADDING: f32 = 12.;
pub(crate) const BUTTON_TEXT: f32 = 13.;
pub(crate) const HINT_GAP: f32 = 8.;
pub(crate) const HINT_RADIUS: f32 = 4.;
#[cfg(not(target_os = "macos"))]
pub(crate) const CHECK_ROW: f32 = 20.;
/// The card's corner where the system leaves it to the window (Linux; Windows rounds the window itself).
pub(crate) const RADIUS: f32 = 26.;
pub(crate) const PRIMARY: u32 = 0x3139fb;
pub(crate) const DESTRUCTIVE: u32 = 0xf53714;

impl Look {
    pub(crate) fn new(dark: bool) -> Self {
        let pick = |light: Rgba, night: Rgba| if dark { night } else { light };
        Self {
            background: pick(rgba(0xfafbff, 1.), rgba(0x151c30, 1.)),
            title: pick(rgba(0x181b1f, 1.), rgba(0xffffff, 1.)),
            message: pick(rgba(0x434860, 1.), rgba(0xb8bac5, 1.)),
            tile: pick(rgba(0x10134d, 0.1), rgba(0xc3c2fd, 0.2)),
            symbol: pick(rgba(0x181b1f, 1.), rgba(0xffffff, 1.)),
            secondary_fill: pick(rgba(0xffffff, 1.), rgba(0x302f63, 1.)),
            secondary_border: pick(rgba(0xdbdbdb, 1.), rgba(0x6362ae, 1.)),
            secondary_shadow: pick(rgba(0xe2e2e2, 1.), rgba(0x000000, 0.)),
            secondary_text: pick(rgba(0x171717, 1.), rgba(0xebebf0, 1.)),
            escape_fill: pick(rgba(0x000000, 0.1), rgba(0xc7c0d7, 0.2)),
            escape_text: pick(rgba(0x727272, 1.), rgba(0xb7b7e0, 1.)),
            primary_ring: pick(rgba(0xffffff, 0.), rgba(0xffffff, 0.2)),
            primary_shadow: pick(rgba(0x3438b2, 1.), rgba(0x5a61fc, 0.5)),
            field_fill: pick(rgba(0xffffff, 1.), rgba(0xffffff, 0.15)),
            field_border: pick(rgba(0xdbdbdb, 1.), rgba(0xffffff, 0.3)),
            dark,
        }
    }
}

/// `fill` with `amount` of `over` laid on it, as a hover or press darkens or lightens a button.
fn blend(fill: Rgba, over: Rgba, amount: f32) -> Rgba {
    let mix = |a: f32, b: f32| a + (b - a) * amount;
    Rgba { r: mix(fill.r, over.r), g: mix(fill.g, over.g), b: mix(fill.b, over.b), a: fill.a }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Role {
    Default,
    Cancel,
    Submit,
    #[cfg(not(target_os = "macos"))]
    Other,
    #[cfg(not(target_os = "macos"))]
    Destructive,
    #[cfg(not(target_os = "macos"))]
    DestructiveDefault,
}
impl Look {
    pub(crate) fn card(self) -> gpui::Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(self.background)
            .rounded(crate::platform::popup_card_corner(px(RADIUS)))
            .overflow_hidden()
            .font_family(crate::ui::theme::ui_font_family())
    }
    pub(crate) fn footer(self) -> gpui::Div {
        div().flex_none().pr(px(BUTTON_INSET)).pb(px(BUTTON_INSET)).flex().flex_row().justify_end().gap(px(BUTTON_GAP))
    }
    pub(crate) fn icon(self, name: &str) -> gpui::Div {
        let look = self;
        let symbol = crate::ui::symbols::symbol(name, SYMBOL, crate::ui::symbols::Weight::Regular);
        div()
            .size(px(ICON))
            .mb(px(ICON_TITLE))
            .rounded(px(ICON_RADIUS))
            .bg(look.tile)
            .flex()
            .items_center()
            .justify_center()
            .child(gpui::svg().path(symbol.path).w(symbol.size.width).h(symbol.size.height).text_color(look.symbol))
    }
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn checkbox(self, id: &'static str, label: String, ticked: bool) -> gpui::Stateful<gpui::Div> {
        let look = self;
        div()
            .id(id)
            .role(gpui::Role::CheckBox)
            .aria_toggled(if ticked { gpui::Toggled::True } else { gpui::Toggled::False })
            .aria_label(label.to_owned())
            .mt(px(TITLE_MESSAGE))
            .min_h(px(20.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .size(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if ticked { rgba(PRIMARY, 1.) } else { look.field_border })
                    .bg(if ticked { rgba(PRIMARY, 1.) } else { look.field_fill })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(rgba(0xffffff, 1.))
                    .when(ticked, |check| check.child("✓")),
            )
            .child(div().text_size(px(TEXT_SIZE)).text_color(look.message).child(label))
    }
    pub(crate) fn button(
        self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        role: Role,
        enabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let look = self;
        let submit = role == Role::Submit;
        let default = submit || role == Role::Default;
        #[cfg(not(target_os = "macos"))]
        let default = default || role == Role::DestructiveDefault;
        #[cfg(not(target_os = "macos"))]
        let destructive = matches!(role, Role::Destructive | Role::DestructiveDefault);
        #[cfg(target_os = "macos")]
        let destructive = false;
        let white = rgba(0xffffff, 1.);
        let (fill, text, border, shadow) = if destructive {
            (rgba(DESTRUCTIVE, 1.), white, None, rgba(0xb4250a, 0.3))
        } else if default {
            (rgba(PRIMARY, 1.), white, Some(look.primary_ring), look.primary_shadow)
        } else {
            (look.secondary_fill, look.secondary_text, Some(look.secondary_border), look.secondary_shadow)
        };
        let secondary = !default;
        let hint = if default {
            let glyph = crate::ui::symbols::symbol("drawn.return", 10., crate::ui::symbols::Weight::Semibold);
            Some(
                div()
                    .flex_none()
                    .min_w(px(29.))
                    .when(submit, |v| {
                        v.px(px(5.))
                            .gap(px(3.))
                            .text_size(px(12.))
                            .text_color(white)
                            .child(if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" })
                    })
                    .h(px(21.))
                    .rounded(px(HINT_RADIUS + 1.))
                    .border_2()
                    .border_color(rgba(0xffffff, 0.2))
                    .bg(rgba(0xffffff, 0.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui::svg()
                            .path(glyph.path)
                            .w(glyph.size.width)
                            .h(glyph.size.height)
                            .text_color(rgba(0xffffff, 0.9)),
                    )
                    .into_any_element(),
            )
        } else if role == Role::Cancel {
            Some(
                div()
                    .flex_none()
                    .w(px(35.))
                    .h(px(20.))
                    .rounded(px(HINT_RADIUS))
                    .bg(look.escape_fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(look.escape_text)
                    .child("ESC")
                    .into_any_element(),
            )
        } else {
            None
        };
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.to_owned())
            .flex_none()
            .h(px(BUTTON_HEIGHT))
            .pl(px(BUTTON_PADDING))
            // The Return key's ring stands a point past its chip.
            .pr(px(if default { BUTTON_PADDING - 1. } else { BUTTON_PADDING }))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(if default { HINT_GAP - 1. } else { HINT_GAP }))
            .rounded(px(BUTTON_RADIUS))
            .bg(fill)
            .when_some(border.filter(|border| border.a > 0.), |button, border| button.border_1().border_color(border))
            .when(shadow.a > 0., |button| {
                button.shadow(vec![gpui::BoxShadow {
                    color: shadow.into(),
                    offset: gpui::point(px(0.), px(2.)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: false,
                }])
            })
            .text_size(px(BUTTON_TEXT))
            .line_height(px(16.))
            .text_color(text)
            .child(label.to_owned())
            .children(hint)
            .when(!enabled, |v| v.opacity(0.5))
            .when(enabled, |v| {
                v.cursor_pointer()
                    .hover(move |v| v.bg(blend(fill, if secondary && look.dark { white } else { gpui::rgb(0) }, 0.1)))
                    .active(move |v| v.bg(blend(fill, gpui::rgb(0), if secondary { 0.1 } else { 0.15 })))
            })
    }
}
