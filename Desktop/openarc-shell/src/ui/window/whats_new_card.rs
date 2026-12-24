//! The "See what's new" card above the update toast and the dock after an update, as the AppKit interface's
//! `BrowserWhatsNewCardView`: laid out as a row of the downloads tray (`library_tray.rs`), with the app's icon,
//! "Updated to 0.5.12" and "See what's new", a quiet fill that deepens under the pointer, and a row's cross. A click
//! opens the release notes at that version in a new tab; the click and the cross take the card away in every window,
//! where it fades as its room closes. Incognito windows show none.

use gpui::{AnyElement, Context, MouseButton, Pixels, Role, SharedString, Window, div, prelude::*, px};

use super::BrowserWindow;
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    motion::{Animated, Curve},
    settings::strings::{t, tf},
    theme::Theme,
    whats_new,
};

const HEIGHT: f32 = 56.;
const ICON_SIZE: f32 = 40.;
/// Smaller than a row's, so the title keeps its room in a sidebar of the default width.
const CLOSE_SIZE: f32 = 20.;
/// Between the card's fill and the toast under it, as between the toast and the dock; over the dock itself the
/// dock's top inset parts them.
const TOAST_GAP: f32 = 5.5;
/// A label's text cell insets its text this far from the label's frame on each side.
const LABEL_INSET: f32 = 2.;
const ID: &str = "browser.sidebar.whats-new";

/// A window's card: what it says and how much of its room it takes.
#[derive(Default)]
pub(super) struct WhatsNewCardState {
    /// The version the card names, kept while it leaves.
    shown: Option<String>,
    /// 1 while the card shows, down to 0 as it leaves.
    presence: Animated,
}

impl BrowserWindow {
    /// The card and the gap under it (to a toast `over_toast`), `width` wide; none without an update's notes waiting.
    pub(super) fn render_whats_new_card(
        &mut self,
        width: Pixels,
        over_toast: bool,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_incognito() {
            return None;
        }
        let hint = whats_new::hint();
        let state = &mut self.whats_new_card;
        match &hint {
            Some(version) => {
                state.shown = Some(version.clone());
                state.presence.jump(1.);
            }
            // Clicked or closed, in any window: it fades as its room closes.
            None if state.shown.is_some() && state.presence.target() != 0. => {
                state.presence.set(0., Curve::STANDARD);
            }
            None => {}
        }
        if hint.is_none() && !state.presence.is_running() {
            state.shown = None;
        }
        let version = state.shown.clone()?;
        let presence = state.presence.value().clamp(0., 1.);
        if state.presence.is_running() {
            window.request_animation_frame();
        }
        let leaving = hint.is_none();
        let hovered = self.hovered_row.as_deref() == Some(ID) && crate::agent::shows_hover(window);
        let title = tf("browser.whats_new.card_title", &[&version]);
        let action = t("browser.whats_new.card_action");
        let label = tf("browser.whats_new.card_label", &[&version]);
        let text_x = 60. + LABEL_INSET;
        let text_width = f32::from(width) - 8. - CLOSE_SIZE - 4. - 60. - 2. * LABEL_INSET;
        let icon = whats_new::icon().map(|image| {
            div()
                .absolute()
                .left(px(8.))
                .top(px((HEIGHT - ICON_SIZE) / 2.))
                .size(px(ICON_SIZE))
                .child(gpui::img(image).size(px(ICON_SIZE)))
        });
        let open_version = version.clone();
        let card = div()
            .id(ID)
            .role(Role::Button)
            .accessibility_id(ID)
            .aria_label(SharedString::from(label))
            .relative()
            .w(width)
            .h(px(HEIGHT))
            .child(
                div()
                    .absolute()
                    .left(px(4.))
                    .right(px(4.))
                    .top(px(2.))
                    .bottom(px(2.))
                    .rounded(px(10.))
                    .bg(if hovered { theme.button_hover_background } else { theme.row_hover }),
            )
            .children(icon)
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    // The 14 pt label draws its text half a point lower in its 18 pt frame than a line at its top.
                    .top(px(HEIGHT / 2. - 18. + 0.5))
                    .w(px(text_width.max(0.)))
                    .h(px(18.))
                    .text_size(px(14.))
                    .line_height(px(14. * 1.193))
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    .top(px(HEIGHT / 2. + 1.))
                    .w(px(text_width.max(0.)))
                    .h(px(16.))
                    .text_size(px(12.))
                    .line_height(px(12. * 1.193))
                    .text_color(theme.secondary_text)
                    .truncate()
                    .child(action),
            )
            .child(
                // A row's cross (`.sidebarClose`), its hover background showing while the card is hovered too.
                chrome_button(
                    "browser.sidebar.whats-new.close",
                    "drawn.xmark",
                    ButtonStyle { size: px(CLOSE_SIZE), ..ButtonStyle::sidebar_close(theme) },
                    PressEffect::None,
                    true,
                    theme,
                    window,
                    cx,
                )
                .role(Role::Button)
                .accessibility_id("browser.sidebar.whats-new.close")
                .aria_label(SharedString::from(t("browser.whats_new.card_close")))
                .absolute()
                .left(width - px(8. + CLOSE_SIZE))
                .top(px((HEIGHT - CLOSE_SIZE) / 2.))
                .when(hovered, |button| button.bg(theme.row_close_hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                    whats_new::dismiss(cx);
                }),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hovered_row(ID, *hovered, cx)))
            // A card that is leaving opens nothing more.
            .when(!leaving, |card| {
                card.on_click(cx.listener(move |this, _, window, cx| {
                    let url = whats_new::release_notes_url(Some(open_version.clone()));
                    this.open_in_new_tab(&url, window, cx);
                    whats_new::dismiss(cx);
                }))
            });
        let room = HEIGHT + if over_toast { TOAST_GAP } else { 0. };
        Some(
            div().flex_none().h(px(room * presence)).overflow_hidden().opacity(presence).child(card).into_any_element(),
        )
    }
}
