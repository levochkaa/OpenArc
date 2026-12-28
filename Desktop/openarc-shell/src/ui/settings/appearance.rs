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
use crate::ui::window::{SITE_TOOLBAR_KEY, top_tabs::TabsLook};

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
    let toolbar = toolbar_choices(colors);
    sections.extend([
        controls::group(t("browser.settings.sidebar_position"), vec![sidebar_choices(colors)], colors)
            .into_any_element(),
        controls::group(
            t("browser.settings.toolbar"),
            toolbar.into_iter().chain([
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
            ])
            .collect(),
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

/// Where the tabs are, and for tabs along the top the bar's look and what it does with more of them than fit.
fn tab_sections(colors: &Colors) -> Vec<AnyElement> {
    let choice = |value, title: &str, drawing| Choice { value, title: t(title), detail: None, drawing };
    let top = prefs::tabs_on_top();
    let look = TabsLook::stored();
    let mut sections = vec![(
        "tabs-position",
        "browser.settings.tabs_position",
        key::TABS_POSITION,
        vec![
            choice("sidebar", "browser.settings.toolbar.sidebar", Drawing::SidebarLeft),
            choice("top", "browser.settings.tabs_position.top", Drawing::TopTabs(look)),
        ],
        if top { "top" } else { "sidebar" },
    )];
    if top {
        sections.push((
            "top-tabs-look",
            "browser.settings.top_tabs_look",
            key::TOP_TABS_LOOK,
            vec![
                choice("floating", "browser.settings.top_tabs_look.floating", Drawing::TopTabs(TabsLook::Floating)),
                choice("joined", "browser.settings.top_tabs_look.joined", Drawing::TopTabs(TabsLook::Joined)),
                choice("one-line", "browser.settings.top_tabs_look.one_line", Drawing::TopTabs(TabsLook::OneLine)),
            ],
            look.value(),
        ));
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
fn toolbar_state() -> &'static str {
    match (prefs::flag(SITE_TOOLBAR_KEY, false), prefs::flag(key::OPENARC_TOOLBAR, false)) {
        (false, _) => "sidebar",
        (true, false) => "page",
        (true, true) => "openarc",
    }
}

/// Where the toolbar can be; `None` where the tabs' look decides it.
fn toolbar_choices(colors: &Colors) -> Option<AnyElement> {
    let mut options = vec![
        ("sidebar", "browser.settings.toolbar.sidebar", Drawing::AddressInSidebar),
        ("page", "browser.settings.toolbar.page", Drawing::PageToolbar),
        ("openarc", "browser.settings.openarc_toolbar", Drawing::WindowToolbar),
    ];
    let mut state = toolbar_state();
    if prefs::tabs_on_top() {
        if TabsLook::stored() != TabsLook::Floating {
            return None;
        }
        options.remove(0);
        state = if prefs::flag(key::OPENARC_TOOLBAR, false) { "openarc" } else { "page" };
    }
    Some(drawings::choices(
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
        state,
        colors,
        |value, cx| {
            // Tabs along the top have their own toolbar; the sidebar's stays as it was chosen.
            if !prefs::tabs_on_top() {
                prefs::set_flag(SITE_TOOLBAR_KEY, value != "sidebar");
            }
            // Hidden, the toolbar keeps its style for when it shows again.
            if value != "sidebar" {
                prefs::set_flag(key::OPENARC_TOOLBAR, value == "openarc");
            }
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        },
    ))
}
