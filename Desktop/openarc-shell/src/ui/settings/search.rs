//! Settings' sidebar: the panes in groups, and a search over every setting. A setting the search finds opens its pane,
//! which scrolls to it and marks it for a moment. The pane's title is over it, after Back and Forward through the
//! panes shown before.

use std::time::Duration;

use gpui::{
    AnyElement, Context, FontWeight, KeyDownEvent, Role, ScrollHandle, SharedString, Window, WindowControlArea, div,
    point, prelude::*, px, svg,
};

use super::{
    Pane, SettingsWindow,
    controls::{self, Colors},
    pane_for_profile, t,
};
use crate::ui::{
    caption::{self, CaptionButton},
    symbols::{self, Weight},
    window::{
        adjacent,
        window_drag::{self, BarPress},
    },
};

const FIELD: &str = "settings-search";
const ROW_HEIGHT: f32 = 32.;
const RESULT_HEIGHT: f32 = 42.;
/// Between two rows, so the highlights of neighbours stay apart.
const ROW_GAP: f32 = 2.;
const SIDEBAR_PADDING: f32 = 10.;
/// How long a found setting stays marked.
const REVEAL: Duration = Duration::from_millis(2200);

/// The systems that have a setting.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    All,
    Mac,
    NotWindows,
}

impl On {
    fn here(self) -> bool {
        match self {
            On::All => true,
            On::Mac => cfg!(target_os = "macos"),
            On::NotWindows => !cfg!(windows),
        }
    }
}

/// Every setting the search finds, by its pane and its title's key, as the panes list them.
const INDEX: &[(Pane, &str, On)] = {
    use On::*;
    &[
        (Pane::Accounts, "browser.settings.shared_links", All),
        (Pane::General, "browser.settings.default_browser_section", All),
        (Pane::General, "browser.settings.app_language", All),
        (Pane::General, "browser.settings.sound_effects", All),
        (Pane::General, "browser.settings.content.haptic_feedback", Mac),
        (Pane::General, "browser.settings.open_at_login", NotWindows),
        (Pane::General, "browser.settings.content.restore_windows", All),
        (Pane::General, "browser.settings.general.warn_before_quitting", All),
        (Pane::General, "browser.settings.confirm_profile_moves", All),
        (Pane::General, "browser.settings.general.automatic_updates", All),
        (Pane::General, "browser.settings.general.update_channel", All),
        (Pane::General, "browser.settings.general.update_edition", All),
        (Pane::General, "browser.settings.engine", All),
        (Pane::Appearance, "browser.settings.general.appearance", All),
        (Pane::Appearance, "browser.settings.general.adaptive_dark_mode", All),
        (Pane::Appearance, "browser.settings.general.blurred_background", All),
        (Pane::Appearance, "browser.settings.general.theme", All),
        (Pane::Appearance, "browser.settings.tabs_position", All),
        (Pane::Appearance, "browser.settings.sidebar_position", All),
        (Pane::Appearance, "browser.settings.toolbar", All),
        (Pane::Appearance, "browser.settings.toolbar_full_url", All),
        (Pane::Appearance, "browser.settings.content.show_bookmarks_bar", All),
        (Pane::Appearance, "browser.settings.general.split_focus_ring", All),
        (Pane::Appearance, "browser.settings.icon_tab", All),
        (Pane::Tabs, "browser.settings.temporary_tabs.lifetime_label", All),
        (Pane::Tabs, "browser.settings.folder_previews", All),
        (Pane::Tabs, "browser.settings.recent_pages_previews", All),
        (Pane::Tabs, "browser.settings.mail_previews", All),
        (Pane::Tabs, "browser.settings.calendar_previews", All),
        (Pane::Tabs, "browser.settings.meeting_reminder", All),
        (Pane::Tabs, "browser.settings.content.picture_in_picture", All),
        (Pane::Tabs, "browser.settings.tab_sleep.unload", All),
        (Pane::Tabs, "browser.settings.tab_sleep.freeze", All),
        (Pane::Tabs, "browser.settings.tab_sleep.exceptions", All),
        (Pane::Tabs, "browser.settings.general.battery_saver", Mac),
        (Pane::Search, "browser.settings.search_engine", All),
        (Pane::Search, "browser.settings.search_suggestions", All),
        (Pane::Search, "browser.settings.instant_answers", All),
        (Pane::Search, "browser.settings.ai_search_provider", All),
        (Pane::Search, "browser.settings.site_search", All),
        (Pane::Links, "browser.settings.little_arc", All),
        (Pane::Links, "browser.settings.little_window_option_command_click", Mac),
        (Pane::Links, "browser.settings.little_window_any_app", Mac),
        (Pane::Links, "browser.settings.small_window.lifetime", All),
        (Pane::Links, "browser.settings.peek", All),
        (Pane::Links, "browser.settings.peek_other_sites", All),
        (Pane::Links, "browser.settings.link_routes", All),
        (Pane::Links, "browser.settings.email_links_from_other_apps", All),
        (Pane::Links, "browser.settings.protocol_handlers_section", All),
        (Pane::Profiles, "browser.settings.profiles", All),
        (Pane::Profiles, "browser.settings.download_location", All),
        (Pane::Profiles, "browser.settings.new_documents.app", All),
        (Pane::Passwords, "browser.settings.passwords", All),
        (Pane::Passwords, "browser.settings.passkeys.chrome", Mac),
        (Pane::Passwords, "browser.settings.addresses", Mac),
        (Pane::Passwords, "browser.settings.cards", Mac),
        (Pane::Privacy, "browser.settings.privacy.block_ads", All),
        (Pane::Privacy, "browser.settings.privacy.block_trackers", All),
        (Pane::Privacy, "browser.settings.privacy.block_cookie_banners", All),
        (Pane::Privacy, "browser.settings.privacy.filter_lists", All),
        (Pane::Privacy, "browser.settings.privacy.more_lists.annoyances", All),
        (Pane::Privacy, "browser.settings.privacy.more_lists.tracking", All),
        (Pane::Privacy, "browser.settings.privacy.more_lists.badware", All),
        (Pane::Privacy, "browser.settings.privacy.more_lists.scams", All),
        (Pane::Privacy, "browser.settings.privacy.more_lists.gambling", All),
        (Pane::Privacy, "browser.settings.privacy.allowed_sites", All),
        (Pane::Privacy, "browser.settings.share_theme_with_websites", Mac),
        (Pane::Privacy, "browser.settings.usage_mark", All),
        (Pane::Privacy, "browser.settings.site_permissions", All),
        (Pane::Privacy, "browser.settings.profiles.notifications", All),
        (Pane::Privacy, "browser.settings.profiles.clear_browsing_data", All),
        (Pane::Max, "browser.max.title", All),
        (Pane::Max, "browser.max.ask_ai", All),
        (Pane::Chat, "browser.settings.chat.button", All),
        (Pane::Chat, "browser.settings.chat.dictation_language", All),
        (Pane::Chat, "browser.settings.chat.dictation_key", All),
        (Pane::Chat, "browser.settings.agent_access", All),
        (Pane::Chat, "browser.settings.agent_auto_approve", All),
        (Pane::Plugins, "browser.settings.plugins.section", All),
        (Pane::Plugins, "browser.settings.boosts.enabled", All),
        (Pane::Shortcuts, "browser.settings.shortcuts", All),
        (Pane::Advanced, "browser.settings.import_section", All),
        (Pane::Advanced, "browser.settings.protected_video.section", All),
        (Pane::Advanced, "browser.settings.content.window_dragging_from_page_top", Mac),
        (Pane::Advanced, "browser.settings.content.more_settings", All),
        (Pane::Advanced, "browser.settings.translation_choices.detail", All),
        (Pane::Advanced, "browser.settings.export_data.detail", All),
    ]
};

/// The sidebar's list: how far it is scrolled, and the found setting the arrows or a click chose, with the search it
/// was found by, so other words start over.
#[derive(Default)]
pub(super) struct Results {
    scroll: ScrollHandle,
    chosen: Option<(String, usize)>,
}

impl Results {
    fn chosen(&self, query: &str) -> Option<usize> {
        self.chosen.as_ref().filter(|(by, _)| by == query).map(|(_, index)| *index)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub(super) pane: Pane,
    pub(super) title: String,
}

/// The settings whose title holds every word typed, those that start with the first word before the others; then
/// those only their pane's name or their detail finds.
fn find(query: &str, shown: impl Fn(Pane) -> bool) -> Vec<Found> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    let holds = |text: &str| words.iter().all(|word| text.contains(word));
    let mut found: Vec<(u8, Found)> = INDEX
        .iter()
        .filter(|(pane, _, on)| shown(*pane) && on.here())
        .filter_map(|(pane, key, _)| {
            let title = t(key);
            let lower = title.to_lowercase();
            let detail_key = format!("{key}.detail");
            let detail = t(&detail_key);
            let rank =
                if lower.split_whitespace().next().is_some_and(|word| word.starts_with(words[0])) && holds(&lower) {
                    0
                } else if holds(&lower) {
                    1
                } else if holds(&pane.title().to_lowercase()) {
                    2
                } else if detail != detail_key && holds(&detail.to_lowercase()) {
                    3
                } else {
                    return None;
                };
            Some((rank, Found { pane: *pane, title }))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, found)| found).collect()
}

impl SettingsWindow {
    pub(super) fn search_text(&self, cx: &gpui::App) -> String {
        self.fields.get(FIELD).map(|field| field.read(cx).text().trim().to_owned()).unwrap_or_default()
    }

    fn shown_panes(&self) -> Vec<Pane> {
        Pane::available().into_iter().filter(|pane| pane_for_profile(*pane, &self.window_profile) == *pane).collect()
    }

    fn found(&self, cx: &gpui::App) -> Vec<Found> {
        let panes = self.shown_panes();
        find(&self.search_text(cx), |pane| panes.contains(&pane))
    }

    /// Find's keys go to the search field.
    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(FIELD) {
            window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
            cx.notify();
        }
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(FIELD) {
            field.update(cx, |field, cx| field.set_text("", false, cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn searching(&self, window: &Window, cx: &gpui::App) -> bool {
        self.fields.get(FIELD).is_some_and(|field| gpui::Focusable::focus_handle(field.read(cx), cx).is_focused(window))
    }

    /// The search field's arrows, before the field moves its caret by them.
    pub(super) fn search_arrow(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let composing = self.fields.get(FIELD).is_some_and(|field| field.read(cx).has_marked_text());
        if composing || !self.searching(window, cx) {
            return;
        }
        cx.stop_propagation();
        self.sidebar_arrow(down, window, cx);
        // Showing a pane takes the focus from an empty search; the arrows leave it there.
        self.focus_search(window, cx);
    }

    /// Return in the search opens the setting chosen, else the first one found.
    pub(super) fn search_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.searching(window, cx) {
            return;
        }
        cx.stop_propagation();
        let index = self.results.chosen(&self.search_text(cx)).unwrap_or(0);
        self.choose(index, window, cx);
    }

    /// Through what the search found, else through the panes.
    fn sidebar_arrow(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search_text(cx);
        if query.is_empty() {
            let panes = self.shown_panes();
            let place = panes.iter().position(|pane| *pane == self.pane);
            if let Some(next) = place.and_then(|place| adjacent(Some(place), panes.len(), down)) {
                self.show(panes[next], window, cx);
            }
            return;
        }
        let chosen = self.results.chosen(&query);
        if let Some(next) = adjacent(chosen, self.found(cx).len(), down).filter(|next| Some(*next) != chosen) {
            self.choose(next, window, cx);
        }
    }

    /// Marks a found setting in the list and shows it in its pane.
    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.found(cx).into_iter().nth(index) else { return };
        self.results.chosen = Some((self.search_text(cx), index));
        self.results.scroll.scroll_to_item(index);
        self.reveal(found, window, cx);
    }

    /// The arrows step through the list and Escape clears the search. A focused search field takes the arrows and
    /// Return itself (`search_arrow`, `search_return`).
    pub(super) fn sidebar_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let searching = self.searching(window, cx);
        if self.recording.is_some()
            || !(searching || self.focus.is_focused(window))
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" if searching => self.clear_search(window, cx),
            step @ ("up" | "down") => self.sidebar_arrow(step == "down", window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Shows a found setting's pane at that setting, marked for a moment.
    fn reveal(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        self.show(found.pane, window, cx);
        controls::reveal(Some(found.title));
        self.reveals += 1;
        let reveal = self.reveals;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // The pane lays out once before the setting has a place in it.
            for _ in 0..10 {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let placed = this.update_in(cx, |view, window, cx| {
                    let Some(bounds) = controls::revealed_bounds() else { return view.reveals != reveal };
                    let scroll = view.scrolls.entry(view.pane).or_default().clone();
                    let top = px(controls::HEADER_HEIGHT) + (window.viewport_size().height / 4.);
                    let offset = scroll.offset();
                    let y = (offset.y + top - bounds.top()).clamp(-scroll.max_offset().y, px(0.));
                    scroll.set_offset(point(offset.x, y));
                    cx.notify();
                    true
                });
                if placed.unwrap_or(true) {
                    break;
                }
            }
            cx.background_executor().timer(REVEAL).await;
            this.update(cx, |view, cx| {
                if view.reveals == reveal {
                    controls::reveal(None);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Back or Forward through the panes shown before.
    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let place = if forward { Some(self.visit + 1) } else { self.visit.checked_sub(1) };
        let Some((place, pane)) = place.and_then(|place| Some((place, *self.visited.get(place)?))) else { return };
        self.visit = place;
        self.show(pane, window, cx);
    }

    fn step_button(&self, forward: bool, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let enabled = if forward { self.visit + 1 < self.visited.len() } else { self.visit > 0 };
        let (id, name, label) = if forward {
            ("browser.settings.forward", "chevron.right", "browser.context.forward")
        } else {
            ("browser.settings.back", "chevron.left", "browser.context.back")
        };
        let glyph = symbols::symbol(name, 13., Weight::Medium);
        let hover = colors.sidebar_hover;
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(SharedString::from(t(label)))
            .when(!enabled, |button| button.aria_disabled(true))
            .size(px(28.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(if enabled {
                colors.label
            } else {
                colors.tertiary
            }))
            .when(enabled, |button| {
                button
                    .hover(move |button| button.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.step(forward, window, cx)))
            })
            .into_any_element()
    }

    /// The pane's title after Back and Forward; the window moves by its empty places.
    pub(super) fn header(&self, colors: &Colors, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let own_close = cfg!(target_os = "windows") || crate::ui::wayland_popups();
        let title = controls::text(self.pane.title(), 15., FontWeight::BOLD, colors.label);
        div()
            .absolute()
            .top_0()
            .left(px(controls::SIDEBAR_WIDTH))
            .right_0()
            .h(px(controls::HEADER_HEIGHT))
            .bg(colors.window)
            .child(window_drag::area(BarPress::DragOrDoubleClick))
            .child(
                div()
                    .size_full()
                    .pl(px(controls::CONTENT_PADDING - 8.))
                    .window_control_area(WindowControlArea::Drag)
                    .when(crate::ui::wayland_popups(), |header| {
                        header.on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.start_window_move())
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(self.step_button(false, colors, cx))
                    .child(self.step_button(true, colors, cx))
                    .child(div().pl(px(8.)).child(title)),
            )
            .when(own_close, |header| {
                let ink = caption::Ink {
                    glyph: colors.label,
                    inactive: colors.secondary,
                    hover: colors.sidebar_hover,
                    pressed: colors.control_fill_pressed,
                };
                header.child(div().absolute().top_0().right_0().child(caption::button(
                    CaptionButton::Close,
                    px(34.),
                    ink,
                    crate::platform::perform_close,
                    window,
                )))
            })
            .into_any_element()
    }

    pub(super) fn sidebar(&mut self, colors: &Colors, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search_text(cx);
        let field = self.field(FIELD, "", &t("browser.settings.search"), colors, |_, cx| cx.notify(), cx);
        let secondary = colors.secondary;
        field.update(cx, |field, _| field.placeholder_color = secondary.into());
        let magnifier = symbols::symbol("magnifyingglass", 12., Weight::Regular);
        let search = div()
            .id("browser.settings.search-field")
            .role(Role::SearchInput)
            .accessibility_id("browser.settings.search-field")
            .aria_label(SharedString::from(t("browser.settings.search")))
            .aria_value(query.clone())
            .h(px(28.))
            .mx(px(SIDEBAR_PADDING))
            .px(px(8.))
            .flex_none()
            .rounded(px(7.))
            .bg(colors.search_fill)
            .border_1()
            .border_color(colors.search_stroke)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .text_size(px(13.))
            .child(
                svg()
                    .path(magnifier.path)
                    .flex_none()
                    .w(magnifier.size.width)
                    .h(magnifier.size.height)
                    .text_color(colors.secondary),
            )
            .child(div().flex_1().min_w_0().child(field.clone()))
            .children(crate::ui::search_clear::button(
                "browser.settings.search-clear",
                &field,
                colors.secondary,
                colors.label,
                cx,
            ));
        let rows: Vec<AnyElement> = if query.is_empty() {
            let shown = self.shown_panes();
            let mut rows = Vec::new();
            for group in Pane::GROUPS {
                if !rows.is_empty() {
                    rows.push(div().h(px(8.)).flex_none().into_any_element());
                }
                rows.extend(
                    group.iter().filter(|pane| shown.contains(pane)).map(|pane| self.pane_row(*pane, colors, cx)),
                );
            }
            rows
        } else {
            let found = self.found(cx);
            if found.is_empty() {
                vec![
                    div()
                        .px(px(8.))
                        .pt(px(6.))
                        .child(controls::text(
                            t("browser.settings.search.empty"),
                            12.,
                            FontWeight::NORMAL,
                            colors.secondary,
                        ))
                        .into_any_element(),
                ]
            } else {
                let chosen = self.results.chosen(&query);
                found
                    .into_iter()
                    .enumerate()
                    .map(|(index, found)| self.found_row(index, found, chosen == Some(index), colors, cx))
                    .collect()
            }
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .bottom_0()
            .w(px(controls::SIDEBAR_WIDTH))
            .bg(colors.sidebar)
            .border_r_1()
            .border_color(colors.sidebar_separator)
            .flex()
            .flex_col()
            // The traffic lights are over the list on the Mac; the window moves by this strip.
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(if cfg!(target_os = "macos") { 50. } else { 14. }))
                    .child(window_drag::area(BarPress::DragOrDoubleClick))
                    .child(div().size_full().window_control_area(WindowControlArea::Drag)),
            )
            .child(search)
            .child(
                div()
                    .id("browser.settings.panes")
                    .role(Role::List)
                    .accessibility_id("browser.settings.panes")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.results.scroll)
                    .px(px(SIDEBAR_PADDING))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(ROW_GAP))
                    .children(rows),
            )
            .map(|sidebar| {
                let _ = window;
                sidebar.into_any_element()
            })
    }

    fn pane_row(&self, pane: Pane, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let selected = pane == self.pane;
        let (symbol, color) = pane.badge();
        let id = SharedString::from(format!("browser.settings.pane.{}", pane.id()));
        let title = pane.title();
        let hover = colors.sidebar_hover;
        // A gray, not the accent: the badges have colors of their own, and a blue one disappeared on the accent.
        let selection = colors.control_fill_pressed;
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(SharedString::from(title.clone()))
            .aria_selected(selected)
            .h(px(ROW_HEIGHT))
            .flex_none()
            .px(px(8.))
            .rounded(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(9.))
            .when(selected, |row| row.bg(selection))
            .when(!selected, |row| row.hover(move |row| row.bg(hover)))
            .child(controls::badge(symbol, color, colors))
            .child(div().flex_1().min_w_0().truncate().child(controls::text(
                title,
                13.,
                FontWeight::NORMAL,
                colors.label,
            )))
            .on_click(cx.listener(move |this, _, window, cx| this.show(pane, window, cx)))
            .into_any_element()
    }

    fn found_row(
        &self,
        index: usize,
        found: Found,
        selected: bool,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (symbol, color) = found.pane.badge();
        let id = SharedString::from(format!("browser.settings.found.{index}"));
        let hover = colors.sidebar_hover;
        let selection = colors.control_fill_pressed;
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(SharedString::from(found.title.clone()))
            .aria_selected(selected)
            .min_h(px(RESULT_HEIGHT))
            .py(px(5.))
            .flex_none()
            .px(px(8.))
            .rounded(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(9.))
            .when(selected, |row| row.bg(selection))
            .when(!selected, |row| row.hover(move |row| row.bg(hover)))
            .child(controls::badge(symbol, color, colors))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        controls::text(found.title.clone(), 13., FontWeight::NORMAL, colors.label)
                            .line_clamp(2)
                            .text_ellipsis(),
                    )
                    .child(controls::text(found.pane.title(), 11., FontWeight::NORMAL, colors.secondary).truncate()),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.choose(index, window, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_indexed_setting_has_a_title() {
        for (_, key, _) in INDEX {
            assert_ne!(t(key), *key, "{key}");
        }
    }

    #[test]
    fn the_search_finds_titles_first_then_panes_and_details() {
        let found = find("side", |_| true);
        assert_eq!(found[0], Found { pane: Pane::Appearance, title: "Sidebar position".into() });
        let titles: Vec<_> = find("password", |_| true).into_iter().map(|found| found.title).collect();
        assert_eq!(titles[0], "Passwords");
        assert!(find("block ads", |_| true).iter().any(|found| found.title == "Block Ads"));
        assert!(find("   ", |_| true).is_empty());
        assert!(find("password", |pane| pane != Pane::Passwords).iter().all(|found| found.pane != Pane::Passwords));
    }

    #[test]
    fn other_words_start_the_choice_over() {
        let results = Results { chosen: Some(("tab".into(), 1)), ..Default::default() };
        assert_eq!(results.chosen("tab"), Some(1));
        assert_eq!(results.chosen("tabs"), None);
    }

    #[test]
    fn agents_are_found_beside_the_chat() {
        assert_eq!(Pane::named("agents"), Some(Pane::Chat));
        let found = find("agents", |_| true);
        assert!(found.iter().any(|found| found.title == "Let agents control OpenArc"));
        assert!(found.iter().all(|found| found.pane == Pane::Chat), "{found:?}");
    }
}
