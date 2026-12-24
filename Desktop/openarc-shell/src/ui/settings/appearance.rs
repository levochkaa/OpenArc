//! Appearance: the colors, the sidebar's side, where the address and its buttons are, Split View and the app icon.
//! What changes the look is picked from drawings of it ([`super::drawings`]).

use gpui::{AnyElement, App, Context, IntoElement, Window};

use super::{
    SettingsWindow, controls,
    controls::Colors,
    drawings::{self, Choice, Drawing},
    general, picture_toggle, prefs,
    prefs::key,
    refresh, t,
};
use crate::ui::window::SITE_TOOLBAR_KEY;

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let redraw = |_: bool, cx: &mut App| crate::ui::window::windows::redraw_all(cx);
    let mut sections = vec![
        controls::group(
            t("browser.settings.general.appearance"),
            vec![
                appearance_choices(colors),
                controls::card(
                    vec![
                        picture_toggle(
                            Drawing::AdaptiveDark,
                            "adaptive-dark-mode",
                            "browser.settings.general.adaptive_dark_mode",
                            Some("browser.settings.general.adaptive_dark_mode.detail"),
                            key::ADAPTIVE_DARK_MODE,
                            false,
                            colors,
                            |_, _| {},
                        ),
                        // The browser windows blur what lies behind them, or take their solid color, at once.
                        picture_toggle(
                            Drawing::Blur,
                            "blurred-background",
                            "browser.settings.general.blurred_background",
                            None,
                            key::BLURRED_BACKGROUND,
                            true,
                            colors,
                            redraw,
                        ),
                        general::theme_row(colors, window),
                    ],
                    colors,
                )
                .into_any_element(),
            ],
            colors,
        )
        .into_any_element(),
        controls::group(t("browser.settings.sidebar_position"), vec![sidebar_choices(colors)], colors)
            .into_any_element(),
        controls::group(
            t("browser.settings.toolbar"),
            vec![
                toolbar_choices(colors),
                controls::card(
                    vec![
                        picture_toggle(
                            Drawing::FullUrl,
                            "toolbar-full-url",
                            "browser.settings.toolbar_full_url",
                            None,
                            key::TOOLBAR_FULL_URL,
                            false,
                            colors,
                            |_, _| {},
                        ),
                        picture_toggle(
                            Drawing::BookmarksBar,
                            "bookmarks-bar",
                            "browser.settings.content.show_bookmarks_bar",
                            None,
                            key::BOOKMARKS_BAR,
                            false,
                            colors,
                            |_, _| {},
                        ),
                    ],
                    colors,
                )
                .into_any_element(),
            ],
            colors,
        )
        .into_any_element(),
        controls::section(
            t("browser.split.button"),
            vec![picture_toggle(
                Drawing::FocusRing,
                "split-focus-ring",
                "browser.settings.general.split_focus_ring",
                None,
                key::SPLIT_FOCUS_RING,
                true,
                colors,
                redraw,
            )],
            colors,
        )
        .into_any_element(),
    ];
    sections.extend(super::icon::render(view, colors, window, cx));
    sections
}

fn appearance_choices(colors: &Colors) -> AnyElement {
    let options = [("system", Drawing::Automatic), ("light", Drawing::Light), ("dark", Drawing::Dark)];
    let current = prefs::choice(key::APPEARANCE, &options.map(|(value, _)| value), "system");
    drawings::choices(
        "appearance",
        &t("browser.settings.general.appearance"),
        options
            .into_iter()
            .map(|(value, drawing)| Choice {
                value,
                title: t(&format!("browser.settings.general.appearance.{value}")),
                detail: None,
                drawing,
            })
            .collect(),
        &current,
        colors,
        |value, cx| {
            prefs::set_text(key::APPEARANCE, Some(value));
            crate::platform::set_app_appearance(value, cx);
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        },
    )
}

fn sidebar_choices(colors: &Colors) -> AnyElement {
    let options = [("left", Drawing::SidebarLeft), ("right", Drawing::SidebarRight)];
    let current = prefs::choice(key::SIDEBAR_POSITION, &options.map(|(value, _)| value), "left");
    drawings::choices(
        "sidebar-position",
        &t("browser.settings.sidebar_position"),
        options
            .into_iter()
            .map(|(value, drawing)| Choice {
                value,
                title: t(&format!("browser.settings.sidebar_position.{value}")),
                detail: None,
                drawing,
            })
            .collect(),
        &current,
        colors,
        |value, cx| {
            prefs::set_text(key::SIDEBAR_POSITION, Some(value));
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        },
    )
}

/// The toolbar's three states, kept as two flags: whether it shows (View ▸ Show Toolbar) and whether it takes the
/// window's colors.
fn toolbar_state() -> &'static str {
    match (prefs::flag(SITE_TOOLBAR_KEY, false), prefs::flag(key::OPENARC_TOOLBAR, false)) {
        (false, _) => "sidebar",
        (true, false) => "page",
        (true, true) => "openarc",
    }
}

fn toolbar_choices(colors: &Colors) -> AnyElement {
    let options = [
        ("sidebar", "browser.settings.toolbar.sidebar", Drawing::AddressInSidebar),
        ("page", "browser.settings.toolbar.page", Drawing::PageToolbar),
        ("openarc", "browser.settings.openarc_toolbar", Drawing::WindowToolbar),
    ];
    drawings::choices(
        "toolbar",
        &t("browser.settings.toolbar"),
        options
            .into_iter()
            .map(|(value, title, drawing)| Choice {
                value,
                title: t(title),
                detail: Some(t(&format!("browser.settings.toolbar.{value}.detail"))),
                drawing,
            })
            .collect(),
        toolbar_state(),
        colors,
        |value, cx| {
            prefs::set_flag(SITE_TOOLBAR_KEY, value != "sidebar");
            // Hidden, the toolbar keeps its style for when it shows again.
            if value != "sidebar" {
                prefs::set_flag(key::OPENARC_TOOLBAR, value == "openarc");
            }
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        },
    )
}
