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
    ];
    sections.extend(tab_sections(colors));
    sections.extend([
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
                            bookmarks_drawing(),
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
    ]);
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

/// A setting chosen from drawings, kept as the value's own text under `key`.
fn stored_choices(
    id: &'static str,
    title: &str,
    key: &'static str,
    options: Vec<Choice>,
    current: &str,
    colors: &Colors,
) -> AnyElement {
    drawings::choices(id, &t(title), options, current, colors, move |value, cx| {
        prefs::set_text(key, Some(value));
        crate::ui::window::windows::redraw_all(cx);
        refresh(cx);
    })
}

/// Where the tabs are, and for tabs along the top what the bar does with more of them than fit.
fn tab_sections(colors: &Colors) -> Vec<AnyElement> {
    let choice = |value, title: &str, drawing| Choice { value, title: t(title), detail: None, drawing };
    let top = prefs::tabs_on_top();
    let mut sections = vec![(
        "tabs-position",
        "browser.settings.tabs_position",
        key::TABS_POSITION,
        vec![
            choice("sidebar", "browser.settings.toolbar.sidebar", Drawing::SidebarLeft),
            choice("top", "browser.settings.tabs_position.top", Drawing::TopTabs),
        ],
        if top { "top" } else { "sidebar" },
    )];
    if top {
        sections.push((
            "top-tabs-width",
            "browser.settings.top_tabs_width",
            key::TOP_TABS_WIDTH,
            vec![
                choice("shrink", "browser.settings.top_tabs_width.shrink", Drawing::TabsShrink),
                choice("scroll", "browser.settings.top_tabs_width.scroll", Drawing::TabsScroll),
            ],
            if prefs::top_tabs_scroll() { "scroll" } else { "shrink" },
        ));
    }
    sections
        .into_iter()
        .map(|(id, title, key, options, current)| {
            let choices = stored_choices(id, title, key, options, current, colors);
            controls::group(t(title), vec![choices], colors).into_any_element()
        })
        .collect()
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
pub(crate) fn toolbar_state() -> &'static str {
    match (prefs::site_toolbar(), prefs::flag(key::OPENARC_TOOLBAR, false)) {
        (false, _) if prefs::tabs_on_top() => "none",
        (false, _) => "sidebar",
        (true, false) => "page",
        (true, true) => "openarc",
    }
}

/// The toolbar's choices where the tabs are now: each one's value, its title's key and its picture.
pub(crate) fn toolbar_options() -> [(&'static str, &'static str, Drawing); 3] {
    let (none, page, window) = if prefs::tabs_on_top() {
        let none = ("none", "browser.settings.toolbar.none", Drawing::TopTabsNoToolbar);
        (none, Drawing::TopTabsPageToolbar, Drawing::TopTabsWindowToolbar)
    } else {
        let none = ("sidebar", "browser.settings.toolbar.sidebar", Drawing::AddressInSidebar);
        (none, Drawing::PageToolbar, Drawing::WindowToolbar)
    };
    [none, ("page", "browser.settings.toolbar.page", page), ("openarc", "browser.settings.openarc_toolbar", window)]
}

/// The bookmarks bar's picture where the tabs are now.
pub(crate) fn bookmarks_drawing() -> Drawing {
    if prefs::tabs_on_top() { Drawing::TopTabsBookmarksBar } else { Drawing::BookmarksBar }
}

/// Takes one of [`toolbar_options`].
pub(crate) fn set_toolbar(value: &str) {
    let shown = !matches!(value, "sidebar" | "none");
    prefs::set_flag(SITE_TOOLBAR_KEY, shown);
    // Hidden, the toolbar keeps its style for when it shows again.
    if shown {
        prefs::set_flag(key::OPENARC_TOOLBAR, value == "openarc");
    }
}

fn toolbar_choices(colors: &Colors) -> AnyElement {
    drawings::choices(
        "toolbar",
        &t("browser.settings.toolbar"),
        toolbar_options()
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
            set_toolbar(value);
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        },
    )
}
