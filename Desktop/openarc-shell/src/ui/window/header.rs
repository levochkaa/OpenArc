//! The sidebar header: window controls, the sidebar toggle, Back, Forward and Reload in one row, the address row
//! under it. The AppKit interface's `BrowserNativeSidebarHeaderNSView` and `BrowserSiteControlsNSView`, point for
//! point.

use std::time::Duration;

use gpui::{AnyElement, Context, InteractiveElement as _, Role, Window, WindowControlArea, div, prelude::*, px, svg};

use super::{
    BrowserWindow, CommandBarAnchor, GoBack, GoForward, Reload, ToggleSidebar,
    sidebar_width::ToggleSidebarRail,
    window_drag::{self, BarPress},
};
use crate::clock::Instant;
use crate::ui::settings::ts;
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
    fade::{FadeEdge, fade_toward},
    motion::Curve,
    symbols::{Weight, symbol},
    theme::{self, Theme},
    tooltip::{self, TooltipContent},
    window_controls,
};

/// Stop replaces Reload once a page has loaded this long.
pub(super) const STOP_DELAY: Duration = Duration::from_millis(500);

const DEVELOPER_RELOAD_KEY: &str = "browser.settings.developerReloadBehavior";
const RELOAD_OPTIONS: &str = "browser.site.reload-options";
const RELOAD_MENU_WIDTH: gpui::Pixels = px(14.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeveloperReload {
    Reload,
    IgnoreCache,
    ClearCookies,
}

impl DeveloperReload {
    fn from_pref(value: Option<&str>) -> Self {
        match value {
            Some("ignoreCache") => Self::IgnoreCache,
            Some("clearCookies") => Self::ClearCookies,
            _ => Self::Reload,
        }
    }

    fn stored(self) -> &'static str {
        match self {
            Self::Reload => "reload",
            Self::IgnoreCache => "ignoreCache",
            Self::ClearCookies => "clearCookies",
        }
    }

    fn current() -> Self {
        Self::from_pref(crate::ui::settings::prefs::text(DEVELOPER_RELOAD_KEY).as_deref())
    }

    fn menu(self, shortcut: impl Fn(&str) -> Option<(String, u32)>) -> [(openarc_native::MenuItem, Option<Self>); 4] {
        use crate::ui::settings::t;
        use openarc_native::MenuItem;
        let item = |label, action, command: Option<&str>| {
            let mut item = MenuItem::new(t(label), true);
            item.checked = action == self;
            item.shortcut = command.and_then(&shortcut);
            item.own_shortcut = true;
            (item, Some(action))
        };
        [
            item("browser.developer.reload", Self::Reload, Some("reload")),
            item("browser.developer.reload_ignore_cache", Self::IgnoreCache, Some("forceReload")),
            (MenuItem::separator(), None),
            item("browser.menu.clear_cookies_and_refresh", Self::ClearCookies, None),
        ]
    }
}

/// How the header places Back, Forward and Reload.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Navigation {
    /// In the toggle's row.
    Row(HeaderRow),
    /// In the window's strip from this place on: right after the toggle once the sidebar ends before them.
    Strip(gpui::Pixels),
    /// In the rail, with the toggle, in this many columns.
    Rail(usize),
}

/// The space between one header button and the next.
const STEP: gpui::Pixels = px(34.);

/// The header's row, measured from the window controls' side: the middles of the toggle and of the button at the far
/// end, and the space from one button to the next. Back, Forward and Reload stand at the row's end, across from the
/// toggle. A row too short for that keeps the symbols' size and brings the buttons closer together, up to its very
/// ends.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeaderRow {
    toggle: gpui::Pixels,
    last: gpui::Pixels,
    step: gpui::Pixels,
    /// The menu of the developer's Reload fits after it.
    menu: bool,
    /// The row of a sidebar on the right: the far end has Back, not Reload.
    mirrored: bool,
}

impl HeaderRow {
    /// Closer than this the buttons leave no place for the menu.
    const MENU_STEP: gpui::Pixels = px(28.);
    /// How far a short row moves the toggle toward the window controls, and the last button past the row's end.
    const REACH: (gpui::Pixels, gpui::Pixels) = (px(5.), px(7.));

    /// A row with `room`, whose toggle, if it has one, starts at `toggle_x`.
    fn new(room: gpui::Pixels, toggle_x: Option<gpui::Pixels>, menu: bool, mirrored: bool) -> Self {
        let half = theme::SIDEBAR_CHROME_BUTTON_SIZE / 2.;
        let end = room + theme::SIDEBAR_HEADER_TRAILING_OVERHANG - half;
        let beside_menu = if menu && !mirrored { end - RELOAD_MENU_WIDTH } else { end };
        let Some(toggle) = toggle_x.map(|x| x + half) else {
            return Self { toggle: half, last: beside_menu, step: STEP, menu, mirrored };
        };
        let step = (end - toggle - RELOAD_MENU_WIDTH) / 3.;
        if menu && step >= Self::MENU_STEP {
            return Self { toggle, last: beside_menu, step: step.min(STEP), menu, mirrored };
        }
        let shortage = (STEP * 3. - (end - toggle)).max(px(0.));
        let toggle = toggle - (shortage / 9.).min(Self::REACH.0);
        let last = end + (shortage / 7.).min(Self::REACH.1);
        Self { toggle, last, step: ((last - toggle) / 3.).min(STEP), menu: false, mirrored }
    }

    /// The middle of Back, Forward or Reload, by its `index`.
    fn middle(self, index: usize) -> gpui::Pixels {
        // Mirrored too, Back stands left of Forward.
        self.last - self.step * if self.mirrored { index } else { 2 - index } as f32
    }

    /// The buttons' width: close together, they do not reach over each other.
    fn button_width(self) -> gpui::Pixels {
        self.step.min(theme::SIDEBAR_CHROME_BUTTON_SIZE)
    }
}

impl BrowserWindow {
    fn shows_navigation(&self) -> bool {
        !self.shows_site_toolbar() && !theme::hides("navigationButtons")
    }

    fn shown_in_developer_mode(&self) -> bool {
        self.session.shown_tab().is_some_and(|tab| super::site_controls::developer_mode_on(tab.url()) == Some(true))
    }

    /// The width of Back, Forward and Reload, and in Developer Mode of the menu after them.
    fn navigation_width(&self) -> gpui::Pixels {
        let menu = if self.shown_in_developer_mode() { RELOAD_MENU_WIDTH } else { px(0.) };
        STEP * 2. + theme::SIDEBAR_CHROME_BUTTON_SIZE + menu
    }

    fn navigation_place(&self) -> Navigation {
        let room = self.sidebar_rest_width() - theme::SIDEBAR_OUTER_PADDING * 2.;
        let overhang = theme::SIDEBAR_HEADER_TRAILING_OVERHANG;
        if self.header_in_strip() && !self.sidebar_on_right {
            let after_toggle = super::title_strip::TOGGLE_END - theme::SIDEBAR_OUTER_PADDING;
            return Navigation::Strip(after_toggle.max(room + overhang - self.navigation_width()));
        }
        if self.sidebar_rail() {
            // Two side by side may reach a little into the sidebar's padding.
            return Navigation::Rail(if theme::SIDEBAR_RAIL_WIDTH >= STEP * 2. + px(8.) { 2 } else { 1 });
        }
        let toggle = (!self.toggle_in_strip()).then(toggle_x);
        Navigation::Row(HeaderRow::new(room, toggle, self.shown_in_developer_mode(), self.sidebar_on_right))
    }

    /// What the strip's title leaves to the header's buttons when they reach past the sidebar.
    pub(super) fn strip_navigation_end(&self) -> Option<gpui::Pixels> {
        if !self.header_in_strip() || !self.shows_navigation() {
            return None;
        }
        match self.navigation_place() {
            Navigation::Strip(left) => Some(theme::SIDEBAR_OUTER_PADDING + left + self.navigation_width()),
            _ => None,
        }
    }

    /// The height of the header's buttons, above the address row.
    pub(super) fn header_buttons_height(&self) -> gpui::Pixels {
        let navigation = self.shows_navigation();
        let extra_lines = match self.navigation_place() {
            Navigation::Rail(columns) => {
                let buttons = usize::from(!self.toggle_in_strip()) + if navigation { 3 } else { 0 };
                let lines = buttons.div_ceil(columns);
                // The window controls have the first line to themselves.
                if window_controls::DRAWN { lines } else { lines.saturating_sub(1) }
            }
            _ => 0,
        };
        theme::CHROME_BUTTON_SIZE + STEP * extra_lines as f32
    }

    fn developer_reload_target(&self) -> Option<(crate::engine::PageId, &str)> {
        let url = self.session.shown_tab()?.url();
        (super::site_controls::developer_mode_on(url) == Some(true)).then_some((self.shown_page()?, url))
    }

    fn reload_developer_page(&self, choice: DeveloperReload, page: crate::engine::PageId, url: &str) {
        match choice {
            DeveloperReload::Reload => self.engine.command(page, crate::engine::PageCommand::Reload),
            DeveloperReload::IgnoreCache => self.engine.reload_ignoring_cache(page),
            DeveloperReload::ClearCookies => {
                super::site_controls::clear_site_data(self.engine.clone(), page, url, true)
            }
        }
    }

    fn show_reload_options(&mut self, event: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((page, url)) = self.developer_reload_target() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let url = url.to_owned();
        let position = self
            .tooltips
            .anchors
            .borrow()
            .get(RELOAD_OPTIONS)
            .map(|button| {
                button.bottom_left()
                    + gpui::point(px(0.), px(4.) + (theme::SIDEBAR_CHROME_BUTTON_SIZE - button.size.height) / 2.)
            })
            .unwrap_or_else(|| event.position());
        let choices = DeveloperReload::current().menu(crate::ui::settings::shortcuts::menu_shortcut);
        cx.spawn_in(window, async move |this, cx| {
            let items = choices.each_ref().map(|(item, _)| item.clone());
            let Some(index) = anchor.show(cx, position, &items).await else { return };
            let Some(choice) = choices.get(index).and_then(|(_, choice)| *choice) else { return };
            this.update_in(cx, |this, _, _| {
                // A menu can outlive the page. Never clear cookies on a replacement tab or after a navigation.
                if this.developer_reload_target() != Some((page, url.as_str())) {
                    return;
                }
                crate::ui::settings::prefs::set_text(DEVELOPER_RELOAD_KEY, Some(choice.stored()));
                this.reload_developer_page(choice, page, &url);
            })
            .ok();
        })
        .detach();
    }

    /// Back or Forward pressed: with Command (Control on Windows and Linux), or with the middle button, the step opens
    /// in a new tab below the shown one, in the background as such a click on a link does; a plain click goes there.
    pub(super) fn navigation_button_clicked(
        &mut self,
        going_back: bool,
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.is_middle_click() || event.standard_click() && event.modifiers().secondary(cx) {
            self.open_navigation_entry_in_new_tab(going_back, window, cx);
        } else if event.standard_click() {
            if going_back {
                self.go_back(&GoBack, window, cx);
            } else {
                self.go_forward(&GoForward, window, cx);
            }
        }
    }

    /// Reload pressed: with Command (Control on Windows and Linux) it duplicates the tab, as Duplicate does.
    pub(super) fn reload_button_clicked(
        &mut self,
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.modifiers().secondary(cx) && !self.shows_stop() {
            self.duplicate_shown_tab(&super::DuplicateTab, window, cx);
        } else {
            self.reload(&Reload, window, cx);
        }
    }

    /// The page one step back or forward of the shown one, from the engine's history (`Page.getNavigationHistory`),
    /// in a new background tab below it.
    pub(super) fn open_navigation_entry_in_new_tab(
        &mut self,
        going_back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let Some(page) = self.shown_page() else { return };
        let (sender, answer) = async_channel::bounded::<Option<String>>(1);
        self.engine.devtools(
            page,
            "Page.getNavigationHistory",
            "{}",
            Box::new(move |value| {
                sender.try_send(value).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let url = answer.recv().await.ok().flatten().and_then(|text| navigation_entry_url(&text, going_back));
            let Some(url) = url else { return };
            this.update_in(cx, |this, window, cx| {
                let tab = this.session.open_background_tab(&url);
                this.load_page(&tab, true, window, cx);
                this.session.place_tab_opened(&tab, &shown);
                this.show_current_tab(window, cx);
                this.schedule_save(cx);
                this.note_opened_in_background(&tab, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn shows_stop(&self) -> bool {
        self.session
            .shown_tab()
            .and_then(|tab| self.loading_since.get(tab.id()))
            .is_some_and(|since| since.elapsed() >= STOP_DELAY)
    }

    /// The window owns the session even when the shown Space uses a different page store.
    fn profile_indicator(&self, theme: &Theme) -> Option<AnyElement> {
        let owner = self.session.window_profile();
        if self.is_spaceless() || owner == crate::profiles::WINDOW_PROFILE || theme::hides("profile") {
            return None;
        }
        let profiles = crate::profiles::profiles();
        if profiles.len() < 2 {
            return None;
        }
        let name = crate::profiles::name(profiles.iter().find(|profile| profile.directory_name == owner)?);
        let icon = symbol("person.crop.circle", 13., Weight::Semibold);
        let plan = self.row_plan();
        let rail = plan.rail;
        // The open rail keeps the icon in its middle.
        let leading = if plan.in_rail { (theme::SIDEBAR_RAIL_ROW_WIDTH - px(13.)) / 2. } else { px(10.) };
        Some(
            div()
                .id("browser.sidebar.profile")
                .role(Role::Label)
                .accessibility_id("browser.sidebar.profile")
                .aria_label(name.clone())
                .flex()
                .flex_none()
                .w_full()
                .h(px(28.))
                .items_center()
                .when(rail, |row| row.justify_center())
                .when(!rail, |row| row.pl(leading).pr(px(10.)).gap(px(8.)))
                .rounded(px(7.))
                .bg(theme.current_url_row)
                .child(svg().path(icon.path.clone()).flex_none().size(px(13.)).text_color(theme.secondary_text))
                .when(!rail, |row| {
                    row.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.primary_text)
                            .child(name),
                    )
                })
                .into_any_element(),
        )
    }

    /// The button that shows and hides the sidebar, and gives the rail its titles, without its place.
    pub(super) fn sidebar_toggle(
        &self,
        style: ButtonStyle,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = if self.button_shows_titles() {
            "browser.menu.show_sidebar_titles"
        } else if self.sidebar_shows() {
            "browser.sidebar.hide"
        } else {
            "browser.sidebar.show"
        };
        let toggle_tip = self.button_tooltip(
            "browser.sidebar.toggle",
            TooltipContent { keys: vec!["⌘".into(), "S".into()], ..TooltipContent::new(ts(label)) },
            cx,
        );
        chrome_button_hovered(
            "browser.sidebar.toggle",
            if self.sidebar_on_right { "sidebar.right" } else { "sidebar.left" },
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            toggle_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.toggle".into()))
        .role(Role::Button)
        .accessibility_id("browser.sidebar.toggle")
        .aria_label(crate::ui::settings::strings::t(label))
        // Keep the current pane or field focused when the press bubbles up to the window.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(cx.listener(|this, _, window, cx| {
            if this.button_shows_titles() {
                this.toggle_sidebar_rail(&ToggleSidebarRail, window, cx);
            } else {
                this.toggle_sidebar(&ToggleSidebar, window, cx);
            }
        }))
    }

    pub(super) fn render_header(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The bar of tabs along the window's top has the buttons, and the toolbar under it the address.
        if self.tabs_on_top() {
            return div().flex().flex_col().flex_none().children(self.profile_indicator(theme)).into_any_element();
        }
        let tab = self.session.shown_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let has_tab = tab.is_some();
        let shows_stop = self.shows_stop();
        let place = self.navigation_place();
        let style = ButtonStyle {
            symbol_weight: Weight::Semibold,
            width: match place {
                Navigation::Row(row) => Some(row.button_width()),
                _ => None,
            },
            ..ButtonStyle::sidebar_navigation(theme)
        };
        let step = STEP;
        let controls = window_controls::window_controls(window, cx);
        let rail = self.sidebar_rail();
        // In the window's own strip the buttons stand in one line with the strip's.
        let in_strip = self.header_in_strip();
        let button_y = if in_strip {
            (self.strip_height() - theme::SIDEBAR_CHROME_BUTTON_SIZE) / 2. - theme::SIDEBAR_OUTER_PADDING
        } else {
            theme::SIDEBAR_HEADER_BUTTON_Y
        };
        let nav_edge = -theme::SIDEBAR_HEADER_TRAILING_OVERHANG;
        let developer = self.shown_in_developer_mode();
        // A sidebar on the right mirrors the row, as AppKit's header does: the window controls and the toggle at
        // the right edge, Back, Forward and Reload at the left.
        let mirrored = self.sidebar_on_right;
        let toolbar = self.shows_site_toolbar();
        let has_toggle = !self.toggle_in_strip();
        let navigation = self.shows_navigation();
        let controls_lines = if controls.is_some() { 1 } else { 0 };
        // The rail's buttons, line by line: the toggle and Reload, then Back and Forward; one under another where
        // two do not fit side by side.
        let in_rail = move |button: gpui::Stateful<gpui::Div>, columns: usize, slot: usize| {
            let count = usize::from(has_toggle) + if navigation { 3 } else { 0 };
            let columns = columns.min(count).max(1);
            let width = step * columns as f32 - theme::SIDEBAR_CHROME_BUTTON_SPACING;
            button
                .left((theme::SIDEBAR_RAIL_ROW_WIDTH - width) / 2. + step * (slot % columns) as f32)
                .top(button_y + step * (controls_lines + slot / columns) as f32)
        };
        // A button in the header's row, by its middle.
        let in_row = move |button: gpui::Stateful<gpui::Div>, row: HeaderRow, middle: gpui::Pixels| {
            let edge = middle - row.button_width() / 2.;
            if mirrored { button.right(edge).top(button_y) } else { button.left(edge).top(button_y) }
        };
        // Back, Forward and Reload by their `index`.
        let placed = move |button: gpui::Stateful<gpui::Div>, index: usize| {
            let along = step * index as f32;
            match place {
                Navigation::Row(row) => in_row(button, row, row.middle(index)),
                Navigation::Strip(left) => button.left(left + along).top(button_y),
                Navigation::Rail(1) => in_rail(button, 1, usize::from(has_toggle) + index),
                Navigation::Rail(columns) => {
                    let order = if has_toggle { [2, 3, 1] } else { [0, 1, 2] };
                    in_rail(button, columns, order[index])
                }
            }
        };

        // The strip has the toggle, but for a docked sidebar on the right.
        let toggle = has_toggle.then(|| {
            let toggle = self.sidebar_toggle(style, theme, window, cx).absolute();
            match place {
                Navigation::Rail(columns) => in_rail(toggle, columns, 0),
                Navigation::Row(row) => in_row(toggle, row, row.toggle),
                Navigation::Strip(_) => toggle.left(toggle_x()).top(button_y),
            }
        });
        let back_tip = self.button_tooltip(
            "browser.site.back",
            TooltipContent {
                keys: vec!["⌘".into(), "[".into()], ..TooltipContent::new(ts("browser.navigation.back"))
            },
            cx,
        );
        let back = chrome_button_hovered(
            "browser.site.back",
            "arrow.backward",
            style,
            PressEffect::Left,
            can_go_back,
            theme,
            window,
            cx,
            back_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.back".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.back")
        .aria_label(crate::ui::settings::strings::t("browser.navigation.back"))
        .absolute()
        .map(|button| placed(button, 0))
        .when(can_go_back, |button| {
            button
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.navigation_button_clicked(true, event, window, cx)
                }))
                .on_aux_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.navigation_button_clicked(true, event, window, cx)
                }))
        });
        let forward_tip = self.button_tooltip(
            "browser.site.forward",
            TooltipContent {
                keys: vec!["⌘".into(), "]".into()],
                ..TooltipContent::new(ts("browser.navigation.forward"))
            },
            cx,
        );
        let forward = chrome_button_hovered(
            "browser.site.forward",
            "arrow.forward",
            style,
            PressEffect::Right,
            can_go_forward,
            theme,
            window,
            cx,
            forward_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.forward".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.forward")
        .aria_label(crate::ui::settings::strings::t("browser.navigation.forward"))
        .absolute()
        .map(|button| placed(button, 1))
        .when(can_go_forward, |button| {
            button
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.navigation_button_clicked(false, event, window, cx)
                }))
                .on_aux_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.navigation_button_clicked(false, event, window, cx)
                }))
        });
        let reload_tip = self.button_tooltip(
            "browser.site.reload",
            if shows_stop {
                TooltipContent::new(ts("browser.navigation.stop_loading"))
            } else {
                TooltipContent {
                    keys: vec!["⌘".into(), "R".into()],
                    ..TooltipContent::new(ts("browser.navigation.refresh"))
                }
            },
            cx,
        );
        let reload = chrome_button_hovered(
            "browser.site.reload",
            if shows_stop { "xmark" } else { "arrow.clockwise" },
            style,
            if shows_stop { PressEffect::Compress } else { PressEffect::RotateClockwise },
            has_tab,
            theme,
            window,
            cx,
            reload_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.reload".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.reload")
        .aria_label(crate::ui::settings::strings::t(if shows_stop {
            "browser.navigation.stop_loading"
        } else {
            "browser.navigation.refresh"
        }))
        .absolute()
        .map(|button| placed(button, 2))
        .when(has_tab, |button| {
            button.on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                // Stop and Command-click keep their usual meaning. Only a sidebar reload remembers the choice.
                if !this.shows_stop()
                    && !event.modifiers().secondary(cx)
                    && let Some((page, url)) = this.developer_reload_target()
                {
                    this.reload_developer_page(DeveloperReload::current(), page, url);
                } else {
                    this.reload_button_clicked(event, window, cx);
                }
            }))
        });

        // The rail and a short row have no room for the menu; the page's own menu and the keys keep its actions.
        let has_menu = match place {
            Navigation::Row(row) => row.menu,
            Navigation::Strip(_) => developer,
            Navigation::Rail(_) => false,
        };
        let options = (navigation && has_menu).then(|| {
            let key = RELOAD_OPTIONS;
            let title = crate::ui::settings::t("browser.developer.reload_options");
            let tip = self.button_tooltip(key, TooltipContent::new(title.clone()), cx);
            let size = RELOAD_MENU_WIDTH + px(4.);
            let style = ButtonStyle {
                size,
                symbol_size: 13.,
                symbol_weight: Weight::Semibold,
                foreground: theme.primary_text,
                hover_background: theme.row_hover,
                ..ButtonStyle::sidebar_close(theme)
            };
            chrome_button_hovered(key, "chevron.down", style, PressEffect::Compress, true, theme, window, cx, tip)
                .child(tooltip::anchor(&self.tooltips.anchors, key.into()))
                .role(Role::Button)
                .accessibility_id(key)
                .aria_label(title)
                .absolute()
                .top(button_y + (theme::SIDEBAR_CHROME_BUTTON_SIZE - size) / 2.)
                .map(|button| {
                    let after_reload = step * 2. + theme::SIDEBAR_CHROME_BUTTON_SIZE - px(4.);
                    match place {
                        Navigation::Row(row) if mirrored => {
                            button.right(row.middle(2) - theme::SIDEBAR_CHROME_BUTTON_SIZE / 2. + px(4.) - size)
                        }
                        Navigation::Strip(left) => button.left(left + after_reload),
                        _ => button.right(nav_edge),
                    }
                })
                .on_click(cx.listener(Self::show_reload_options))
        });
        let buttons = div()
            .relative()
            .map(|row| {
                // The rail's buttons keep their places as it opens.
                if rail { row.w(theme::SIDEBAR_RAIL_ROW_WIDTH).ml(self.sidebar_column_left()) } else { row.w_full() }
            })
            .h(self.header_buttons_height())
            .flex_none()
            .child(
                // Over the strip's whole height, the sidebar's padding included.
                div()
                    .absolute()
                    .map(|area| if in_strip { area.inset(-theme::SIDEBAR_OUTER_PADDING) } else { area.inset_0() })
                    .bottom(if in_strip { px(-4.) } else { px(0.) })
                    .when(self.has_strip(), |area| area.window_control_area(WindowControlArea::Drag)),
            )
            .child(window_drag::area(BarPress::DragOrDoubleClick))
            .when_some(controls, |row, controls| {
                row.child(
                    div()
                        .absolute()
                        .map(|controls| {
                            let leading = if rail { px(0.) } else { theme::SIDEBAR_WINDOW_CONTROLS_LEADING };
                            if mirrored { controls.right(leading) } else { controls.left(leading) }
                        })
                        .top(px(0.))
                        .h(theme::SIDEBAR_CHROME_BUTTON_SIZE)
                        .flex()
                        .items_center()
                        .child(controls),
                )
            })
            .children(toggle)
            // With the site toolbar the navigation buttons and the address row are the toolbar's; an interface theme
            // may hide the buttons.
            .when(navigation, |row| row.child(back).child(forward).child(reload).children(options));
        // In the window's strip they reach past the rail, which shows them over itself while it is open.
        let buttons = if in_strip && self.rail_open() {
            self.lifted_header = Some(buttons.into_any_element());
            div().flex_none().h(self.header_buttons_height()).into_any_element()
        } else {
            buttons.into_any_element()
        };

        // Its empty places move the window, and a double click there zooms it, as AppKit's header does.
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(theme::SIDEBAR_SECTION_SPACING)
            .child(window_drag::area(BarPress::DragOrDoubleClick))
            .child(buttons)
            .children(self.profile_indicator(theme))
            // A Space being set up takes the address row away, as AppKit's header does.
            .when(self.space_draft.is_none() && !toolbar, |header| {
                header.child(self.render_address_row(theme, window, cx))
            })
            .into_any_element()
    }

    /// The current page's address, or the search prompt with no page; a click opens the command bar on it. While the
    /// pointer is over the sidebar of the key window, Copy Link and the site's controls fade in at its end (0.15 s),
    /// as the AppKit row's `BrowserSiteControlsNSView` shows them, and the address fades out before them.
    fn render_address_row(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The translate button, made before the shown tab is borrowed for the rest of the row.
        let translate =
            if self.shows_only_icons() { None } else { self.translate_button_element(true, theme, window, cx) };
        let line_offset = if translate.is_some() { px(8.5) } else { px(0.) };
        // A tab whose page another window took shows the search prompt, as one without a tab does.
        let shown = self.session.shown_tab().filter(|_| !self.shows_moved_page());
        let has_page = shown.is_some();
        // They stay while the site control center shows, which may have the keys (AppKit's `extensionPopovers
        // .isPresented`).
        let plan = self.row_plan();
        let rail = plan.rail;
        let shows_actions = !rail
            && ((self.sidebar_hovered && crate::agent::shows_hover(window)) || self.site_controls.is_open())
            && has_page;
        self.address_actions.set(if shows_actions { 1. } else { 0. }, Curve::APPEARANCE);
        let actions_opacity = self.address_actions.value();
        if self.address_actions.is_running() {
            window.request_animation_frame();
        }
        // The address makes room for the actions at once and takes it back once they have faded out.
        let action_size = px(28.);
        // The pinned extensions' buttons stand before Copy Link, one action's width each, then the toolbar buttons of
        // the plugins that are on.
        let pinned = self.pinned_extensions.clone();
        let plugin_buttons = crate::plugins::toolbar_buttons(cx);
        // The Chat button after the site controls, for a window with chats and a person who turned it on
        // (`BrowserSiteControlsNSView.showsChatButton`).
        let shows_chat = self.shows_chat_button(cx);
        let chat_slot = usize::from(shows_chat);
        // A narrow sidebar leaves out what does not fit: the pinned extensions first, then the plugins' buttons.
        let row_width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let slots = (f32::from(row_width - px(5.)) / f32::from(action_size)) as usize;
        let spare = slots.saturating_sub(2 + chat_slot);
        let plugin_buttons: Vec<_> = plugin_buttons.into_iter().take(spare).collect();
        let pinned: Vec<_> = pinned.into_iter().take(spare - plugin_buttons.len()).collect();
        let actions_width = action_size * (2 + chat_slot + pinned.len() + plugin_buttons.len()) as f32 + px(5.);
        let masked = if shows_actions || actions_opacity > 0. { actions_width } else { px(3.) };
        // An Easel or a note is named by its title, not by its address's id.
        let url = shown
            .map(|tab| {
                if crate::easels::easel_id(tab.url()).is_some() || crate::notes::note_id(tab.url()).is_some() {
                    tab.display_title()
                } else {
                    tab.display_url()
                }
            })
            .unwrap_or_default();
        let placeholder = url.is_empty();
        // A certificate error or another danger: a red crossed lock where the search prompt's magnifier sits, and the
        // address after it where the prompt starts.
        let dangerous = !placeholder
            && shown.is_some_and(|tab| {
                self.tab_security(tab.id()) == openarc_core::web::security::CorePageSecurity::Dangerous
            });
        // The row's tooltip names the page's whole address (`BrowserNativeURLButton.tooltipTitle`).
        let url_tip = shown.map(|tab| {
            TooltipContent::new(
                openarc_core::web::display::url_full_display_string(tab.url().to_owned())
                    .unwrap_or_else(|| tab.display_url()),
            )
        });
        // The search prompt and its magnifier slide in from where the address started, and the address slides back
        // from where the prompt was, the magnifier leaving past the row's edge; a row that was not showing takes
        // the change at once.
        if self.address_placeholder_before.is_some_and(|before| before != placeholder) {
            self.address_slide.jump(0.);
            self.address_slide.set(1., Curve::ADDRESS_PLACEHOLDER);
        }
        self.address_placeholder = Some(placeholder);
        let slide = self.address_slide.value();
        if self.address_slide.is_running() {
            window.request_animation_frame();
        }
        let shift = px(32.) - theme::CURRENT_URL_TEXT_LEADING;
        let (text_offset, magnifier_offset, magnifier_opacity) = if placeholder {
            (-shift * (1. - slide), -shift * (1. - slide), slide)
        } else {
            (shift * (1. - slide), -shift * slide, 1. - slide)
        };
        // A label draws its text 2 pt inside its frame.
        let leading = if plan.in_rail {
            // After the rail's glyph, which stays as the rail opens.
            px(32.) + plan.shift
        } else if placeholder || dangerous {
            px(32.)
        } else {
            theme::CURRENT_URL_TEXT_LEADING
        } + px(2.);
        let text_offset = if plan.in_rail { px(0.) } else { text_offset };
        let danger = symbol("lock.slash.fill", 11., Weight::Semibold);
        let magnifier = symbol("magnifyingglass", 12.5, Weight::Regular);
        let action = |id: &'static str,
                      symbol_name: &str,
                      x: gpui::Pixels,
                      this: &Self,
                      window: &mut Window,
                      cx: &mut Context<Self>,
                      tip| {
            chrome_button_hovered(
                id,
                symbol_name,
                ButtonStyle::current_url(theme),
                PressEffect::Compress,
                true,
                theme,
                window,
                cx,
                tip,
            )
            .child(tooltip::anchor(&this.tooltips.anchors, id.into()))
            .role(Role::Button)
            .accessibility_id(id)
            .absolute()
            .right(x)
            .top((theme::row_height() - action_size) / 2.)
            .opacity(actions_opacity)
            // Over the row: its press is the button's, not the row's.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let copy_tip = self.button_tooltip(
            "browser.site.copy-url",
            TooltipContent::new(ts("browser.tab.copy_link_action")).keys(&["⇧", "⌘", "C"]),
            cx,
        );
        let site_tip = self.button_tooltip(
            "browser.site.controls",
            TooltipContent::new(ts("browser.site_control_center.action")),
            cx,
        );
        let copy_symbol = if self.link_copied.is_some() { "checkmark" } else { "link" };
        let copy = action(
            "browser.site.copy-url",
            copy_symbol,
            px(5.) + action_size * (1 + chat_slot) as f32,
            self,
            window,
            cx,
            copy_tip,
        )
        .aria_label(crate::ui::settings::strings::t("browser.settings.shared_links.copy"))
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            // The link turns into a check, held 1.2 s, then back.
            this.copy_shown_link(cx);
        }));
        let count = pinned.len() + plugin_buttons.len();
        let plugin_count = plugin_buttons.len();
        let plugin_buttons: Vec<gpui::AnyElement> = plugin_buttons
            .into_iter()
            .enumerate()
            .map(|(index, button)| {
                let id: gpui::SharedString = format!("browser.plugin.toolbar.{}.{}", button.plugin, button.id).into();
                let tip = self.button_tooltip(id.clone(), TooltipContent::new(button.title.clone()), cx);
                chrome_button_hovered(
                    id.clone(),
                    &button.symbol,
                    ButtonStyle::current_url(theme),
                    PressEffect::Compress,
                    true,
                    theme,
                    window,
                    cx,
                    tip,
                )
                .child(tooltip::anchor(&self.tooltips.anchors, id.clone()))
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(button.title.clone())
                .absolute()
                .right(px(5.) + action_size * (1 + chat_slot + plugin_count - index) as f32)
                .top((theme::row_height() - action_size) / 2.)
                .opacity(actions_opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    crate::plugins::run_from_window(&button.plugin, &button.command, None, cx);
                })
                .into_any_element()
            })
            .collect();
        let extension_buttons: Vec<gpui::AnyElement> = pinned
            .into_iter()
            .enumerate()
            .map(|(index, extension)| {
                let id: gpui::SharedString = format!("browser.extensions.pinned.{}", extension.id).into();
                let tip = self.button_tooltip(id.clone(), TooltipContent::new(extension.name.clone()), cx);
                let open = extension.id.clone();
                let icon: gpui::AnyElement = match extension.icon.clone() {
                    Some(image) => gpui::img(image).size(px(16.)).into_any_element(),
                    None => {
                        let glyph = symbol("puzzlepiece.extension", 14., Weight::Regular);
                        gpui::svg()
                            .path(glyph.path)
                            .w(glyph.size.width)
                            .h(glyph.size.height)
                            .text_color(theme.current_url_text)
                            .into_any_element()
                    }
                };
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id.clone())
                    .aria_label(extension.name.clone())
                    .absolute()
                    .right(px(5.) + action_size * (1 + chat_slot + count - index) as f32)
                    .top((theme::row_height() - action_size) / 2.)
                    .size(action_size)
                    .rounded(px(9.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(actions_opacity)
                    .hover(|button| button.bg(theme.current_url_button_hover))
                    .child(icon)
                    .child(tooltip::anchor(&self.tooltips.anchors, id))
                    .on_hover(move |hovered, window, cx| tip(hovered, window, cx))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, {
                        let menu = open.clone();
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_extension_menu(&menu, event.position, window, cx);
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.extension_button_clicked(&open, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let chat = if shows_chat {
            let id = "browser.site.chat";
            let chat_tip =
                self.button_tooltip(id, TooltipContent::new(ts("browser.menu.show_chat")).keys(&["⌘", "B"]), cx);
            let style = ButtonStyle::current_url(theme);
            Some(
                chrome_button_hovered(
                    id,
                    "text.bubble",
                    style,
                    PressEffect::Compress,
                    true,
                    theme,
                    window,
                    cx,
                    chat_tip,
                )
                .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(crate::ui::settings::strings::t("browser.menu.show_chat"))
                .absolute()
                .right(px(5.))
                .top((theme::row_height() - action_size) / 2.)
                .opacity(actions_opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.toggle_chat(window, cx);
                })),
            )
        } else {
            None
        };
        let site = action(
            "browser.site.controls",
            "drawn.site-controls",
            px(5.) + action_size * chat_slot as f32,
            self,
            window,
            cx,
            site_tip,
        )
        .aria_label(crate::ui::settings::strings::t("browser.site_control_center.action"))
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.toggle_site_controls(window, cx);
        }));
        div()
            .id("browser.sidebar.url")
            .role(Role::Button)
            .accessibility_id("browser.sidebar.url")
            .aria_label(if placeholder {
                crate::ui::settings::t("browser.command_bar.placeholder")
            } else if dangerous {
                format!("{}, {url}", crate::ui::settings::t("browser.site_control.not_secure"))
            } else {
                url.clone()
            })
            .group("address-row")
            .relative()
            .flex_none()
            .h(theme::row_height())
            .w_full()
            .rounded(theme::row_radius())
            .overflow_hidden()
            .bg(theme.current_url_row)
            .hover(|style| style.bg(theme.current_url_row_hover))
            .map(|row| Self::page_link_drag(row, cx))
            .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.url".into()))
            .when_some(url_tip, |row, tip| {
                row.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    tooltip::hover(
                        this,
                        "browser.sidebar.url".into(),
                        tooltip::TooltipTarget::Button,
                        tip.clone(),
                        *hovered,
                        window,
                        cx,
                    )
                }))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                tooltip::dismiss(this, cx);
                this.open_location_from_address(CommandBarAnchor::Sidebar, window, cx)
            }))
            // The address's menu, as the toolbar's address shows it (`BrowserSiteControlsNSView.urlMenu`).
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    tooltip::dismiss(this, cx);
                    this.show_toolbar_menu(event.position, window, cx);
                }),
            )
            .when(plan.in_rail, |row| {
                // The rail's address row is a button: the magnifier, or the lock of a page that is not safe.
                let (glyph, color) = if dangerous {
                    (danger.clone(), theme::system_red(theme.dark))
                } else {
                    (magnifier.clone(), theme.current_url_text)
                };
                row.child(
                    svg()
                        .path(glyph.path)
                        .absolute()
                        .left((theme::SIDEBAR_RAIL_ROW_WIDTH - glyph.size.width) / 2.)
                        .top((theme::row_height() - glyph.size.height) / 2.)
                        .w(glyph.size.width)
                        .h(glyph.size.height)
                        .text_color(color),
                )
            })
            .when(!plan.in_rail && magnifier_opacity > 0., |row| {
                row.child(
                    svg()
                        .path(magnifier.path.clone())
                        .absolute()
                        .left(px(18.) - magnifier.size.width / 2. + magnifier_offset)
                        .opacity(magnifier_opacity)
                        .top((theme::row_height() - magnifier.size.height) / 2.)
                        .w(magnifier.size.width)
                        .h(magnifier.size.height)
                        .text_color(theme.sidebar_dim_text),
                )
            })
            .when(!plan.in_rail && dangerous, |row| {
                row.child(
                    svg()
                        .path(danger.path.clone())
                        .absolute()
                        .left(px(18.) - danger.size.width / 2.)
                        .top((theme::row_height() - danger.size.height) / 2. - line_offset)
                        .w(danger.size.width)
                        .h(danger.size.height)
                        .text_color(theme::system_red(theme.dark)),
                )
            })
            // The address fades out over 16 pt before the masked end of the row (3 pt, or the actions' width): the
            // text itself turns transparent, as AppKit's gradient mask over it does, so the row shows through.
            .children((!rail).then(|| {
                fade_toward(
                    FadeEdge::Trailing,
                    masked,
                    theme::CURRENT_URL_FADE_WIDTH,
                    div()
                        .absolute()
                        .left(leading + text_offset)
                        .right(px(0.))
                        .top((theme::row_height() - px(17.)) / 2. - line_offset)
                        .h(px(17.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .line_height(px(17.))
                        .text_color(if placeholder { theme.address_prompt() } else { theme.current_url_text })
                        .child(if placeholder {
                            crate::ui::settings::t("browser.command_bar.placeholder")
                        } else {
                            url
                        }),
                )
            }))
            .when(has_page && (shows_actions || actions_opacity > 0.), |row| {
                row.children(extension_buttons).children(plugin_buttons).child(copy).child(site).children(chat)
            })
            .children(translate.map(|button| {
                div()
                    .absolute()
                    .left(leading)
                    .right(masked)
                    .top(theme::row_height() / 2.)
                    .flex()
                    .overflow_hidden()
                    .child(button)
            }))
            .into_any_element()
    }

    /// Notes when the shown tab started loading, and redraws once Stop is due.
    pub(super) fn note_loading(&mut self, tab: &str, loading: bool, cx: &mut Context<Self>) {
        if !loading {
            self.loading_since.remove(tab);
            return;
        }
        if self.loading_since.contains_key(tab) {
            return;
        }
        self.loading_since.insert(tab.to_owned(), Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STOP_DELAY).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
}

/// Where the sidebar toggle stands in its row: after the window controls, where the header draws them.
fn toggle_x() -> gpui::Pixels {
    if window_controls::DRAWN {
        theme::SIDEBAR_WINDOW_CONTROLS_LEADING + window_controls::width() + theme::SIDEBAR_WINDOW_CONTROLS_TOGGLE_GAP
    } else {
        px(0.)
    }
}

/// The address one step back or forward in `Page.getNavigationHistory`'s answer (`currentIndex`, `entries[].url`).
fn navigation_entry_url(answer: &str, going_back: bool) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(answer).ok()?;
    let current = value.get("currentIndex")?.as_i64()?;
    let index = if going_back { current - 1 } else { current + 1 };
    let entry = value.get("entries")?.as_array()?.get(usize::try_from(index).ok()?)?;
    entry.get("url")?.as_str().filter(|url| !url.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn a_short_header_row_brings_its_buttons_closer_instead_of_wrapping() {
        // The toggle after the Mac's window controls.
        let row = |sidebar: gpui::Pixels, menu| {
            HeaderRow::new(sidebar - theme::SIDEBAR_OUTER_PADDING * 2., Some(px(69.)), menu, false)
        };
        let default = row(theme::SIDEBAR_WIDTH, false);
        assert_eq!((default.toggle, default.last, default.step), (px(85.), px(198.), STEP));
        assert_eq!(default.button_width(), theme::SIDEBAR_CHROME_BUTTON_SIZE);
        let mut last = default;
        for width in (169..228).rev() {
            let row = row(px(width as f32), false);
            assert!(row.step <= last.step && last.step - row.step < px(1.), "{width}: {row:?}");
            assert!(row.step >= px(21.), "{width}: {row:?}");
            // Evenly spaced from the toggle on, once they no longer fit with room to spare.
            assert!(row.step == STEP || (row.middle(0) - row.toggle - row.step).abs() < px(0.01), "{width}: {row:?}");
            last = row;
        }
        // The developer's menu goes before the buttons get tight, on either side.
        assert!(row(theme::SIDEBAR_WIDTH, true).menu);
        assert!(!row(px(169.), true).menu);
        assert_eq!(row(px(169.), true), row(px(169.), false));
        let mirrored = HeaderRow::new(px(212.), Some(px(69.)), true, true);
        assert!(mirrored.menu && mirrored.middle(0) > mirrored.middle(2));
        assert!(mirrored.middle(2) - mirrored.toggle >= mirrored.step + RELOAD_MENU_WIDTH - px(0.01));
    }

    #[test]
    fn the_step_back_or_forward_is_read_from_the_engines_history() {
        let answer = r#"{"currentIndex":1,"entries":[{"url":"https://a.test/"},{"url":"https://b.test/"},{"url":"https://c.test/"}]}"#;
        assert_eq!(navigation_entry_url(answer, true).as_deref(), Some("https://a.test/"));
        assert_eq!(navigation_entry_url(answer, false).as_deref(), Some("https://c.test/"));
        let first = r#"{"currentIndex":0,"entries":[{"url":"https://a.test/"}]}"#;
        assert_eq!(navigation_entry_url(first, true), None);
        assert_eq!(navigation_entry_url(first, false), None);
    }
}

#[cfg(test)]
mod developer_reload_tests {
    use super::DeveloperReload;
    #[test]
    fn the_menu_only_marks_the_selected_action_and_leaves_the_separator_inert() {
        use DeveloperReload::*;
        for active in [Reload, IgnoreCache, ClearCookies] {
            let rows = active.menu(|command| Some((command.to_owned(), 0)));
            assert_eq!(
                rows.each_ref().map(|(_, choice)| *choice),
                [Some(Reload), Some(IgnoreCache), None, Some(ClearCookies)]
            );
            assert_eq!(
                rows.each_ref().map(|(item, _)| item.shortcut.as_ref().map(|(key, _)| key.as_str())),
                [Some("reload"), Some("forceReload"), None, None]
            );
            for (item, choice) in rows {
                assert_eq!(item.enabled, choice.is_some());
                assert_eq!(item.checked, choice == Some(active));
            }
        }
    }

    #[test]
    fn the_sidebar_reads_the_saved_appkit_reload_choice() {
        use DeveloperReload::*;
        for (key, choice) in [("reload", Reload), ("ignoreCache", IgnoreCache), ("clearCookies", ClearCookies)] {
            assert_eq!(DeveloperReload::from_pref(Some(key)), choice);
            assert_eq!(choice.stored(), key);
        }
        for unknown in [None, Some(""), Some("clearCache")] {
            assert_eq!(DeveloperReload::from_pref(unknown), Reload);
        }
    }
}
