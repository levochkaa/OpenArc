//! The recovery window belongs to the browser that asked for it. Its filter, selection and
//! cursor are independent of Library ▸ Archived Tabs, even when both are open.

use std::{sync::Arc, time::Duration};

use gpui::{
    Bounds, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Role, ScrollHandle, SharedString, Subscription,
    Task, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};
use openarc_core::{
    store::{CoreSessionStore, CoreStoreError, records::CoreTabArchiveCursor},
    sync::model::{CoreSpaceSnapshot, CoreTabArchiveEntry},
};

use super::{
    BrowserWindow, CloseTab, CloseWindow, FindInPage,
    menu_commands::{ClearArchive, ViewArchive},
    windows,
};
use crate::{
    profiles,
    ui::{
        settings::{
            controls::{self, Colors},
            t,
        },
        symbols::{Weight, symbol},
        text_input::{MoveDown, MoveUp, TextInput, TextInputEvent},
        theme,
    },
};

const ROW_HEIGHT: f32 = 36.;
const PAGE_SIZE: i64 = 50;

impl BrowserWindow {
    pub(super) fn archive_store(&self) -> Option<Arc<CoreSessionStore>> {
        if self.is_spaceless() {
            return None;
        }
        self.storage.as_ref()?.core_store()
    }

    pub(super) fn show_archive(&mut self, clear: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.archive_store() else { return };
        let Some(owner) = windows::browser_handle(cx.entity_id(), cx) else { return };
        if clear && windows::archive_prompt_pending(cx) {
            return;
        }
        if let Some(handle) = self.archive_window
            && handle
                .update(cx, |archive, panel, cx| {
                    if !Arc::ptr_eq(&archive.store, &store) {
                        panel.remove_window();
                        return false;
                    }
                    if archive.prompt.is_none() {
                        panel.activate_window();
                        if clear {
                            archive.request_clear(panel, cx);
                        } else {
                            archive.focus_search(panel, cx);
                        }
                    }
                    true
                })
                .unwrap_or(false)
        {
            return;
        }

        let display = window.display(cx);
        let visible = display.as_ref().map(|d| d.visible_bounds()).unwrap_or_else(|| window.bounds());
        let content = size(px(740.), px(480.));
        let frame = windows::centered_in(visible, size(content.width, content.height + px(32.)));
        // The archive belongs to the session, not the page data directory assigned to a Space.
        let name = profiles::profiles()
            .iter()
            .find(|p| p.directory_name == self.session.window_profile())
            .map_or_else(|| self.session.window_profile().to_owned(), profiles::name);
        let options = WindowOptions {
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(frame.origin, content))),
            window_min_size: Some(size(px(680.), px(340.))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{} — {name}", t("browser.archive.title")).into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            app_id: Some(crate::ui::APP_ID.into()),
            ..WindowOptions::default()
        };
        let browser = cx.entity();
        let opened = cx.open_window_sync(options, move |panel, cx| {
            panel.on_window_should_close(cx, move |_, cx| {
                activate_owner(owner, cx);
                true
            });
            cx.new(|cx| {
                let mut archive = ArchiveWindow::new(owner, store, panel, cx);
                archive
                    .subscriptions
                    .push(cx.observe_release_in(&browser, panel, |_, _, panel, _| panel.remove_window()));
                if clear {
                    archive.request_clear(panel, cx);
                }
                archive
            })
        });
        match opened {
            Ok(handle) => self.archive_window = Some(handle),
            Err(error) => log::error!("cannot open the Archive: {error:#}"),
        }
    }

    pub(super) fn refresh_archive(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.archive_window
            && handle.update(cx, |archive, _, cx| archive.load(false, cx)).is_err()
        {
            self.archive_window = None;
        }
    }
}

pub(super) struct ArchiveWindow {
    owner: WindowHandle<BrowserWindow>,
    store: Arc<CoreSessionStore>,
    search: Entity<TextInput>,
    table: FocusHandle,
    scroll: ScrollHandle,
    cursors: Vec<CoreTabArchiveCursor>,
    next: Option<CoreTabArchiveCursor>,
    entries: Vec<CoreTabArchiveEntry>,
    selected: Option<String>,
    failure: Option<&'static str>,
    loading: Option<Task<()>>,
    prompt: Option<Task<()>>,
    subscriptions: Vec<Subscription>,
}

impl ArchiveWindow {
    fn new(
        owner: WindowHandle<BrowserWindow>,
        store: Arc<CoreSessionStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let colors = Colors::new(window);
        let search = cx.new(|cx| {
            let mut field = TextInput::new(t("browser.archive.search"), cx);
            field.text_color = colors.label.into();
            field.placeholder_color = colors.secondary.into();
            field.cursor_color = theme::accent_color();
            field
        });
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this: &mut Self, _, event, window, cx| match event {
                TextInputEvent::Changed { .. } => {
                    this.cursors.clear();
                    this.reset_page(true, cx);
                }
                TextInputEvent::Confirmed => this.move_selection(true, window, cx),
            }),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, window, cx| {
                let colors = Colors::new(window);
                this.search.update(cx, |field, cx| {
                    field.text_color = colors.label.into();
                    field.placeholder_color = colors.secondary.into();
                    cx.notify();
                });
                cx.notify();
            }),
        ];
        let mut archive = Self {
            owner,
            store,
            search,
            table: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            cursors: Vec::new(),
            next: None,
            entries: Vec::new(),
            selected: None,
            failure: None,
            loading: None,
            prompt: None,
            subscriptions,
        };
        archive.focus_search(window, cx);
        archive.load(false, cx);
        archive
    }

    fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search.read(cx).focus_handle(cx), cx);
        self.search.update(cx, |input, cx| input.show_completion(input.text().to_owned(), 0, cx));
        cx.notify();
    }

    fn reset_page(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.failure = None;
        self.selected = None;
        self.scroll.set_offset(Default::default());
        self.load(debounce, cx);
    }

    fn load(&mut self, debounce: bool, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_owned();
        let store = self.store.clone();
        let cursor = self.cursors.last().cloned();
        // Dropping the previous task prevents a late answer from replacing a newer page.
        self.loading = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(Duration::from_millis(200)).await;
            }
            let result =
                cx.background_executor().spawn(async move { store.load_archive_page(query, cursor, PAGE_SIZE) }).await;
            this.update(cx, |this, cx| {
                this.loading = None;
                match result {
                    Ok(page) => {
                        this.entries = page.entries;
                        this.next = page.next_cursor;
                        if let Some(index) = this.selected_index() {
                            this.scroll.scroll_to_item(index);
                        } else {
                            this.selected = None;
                        }
                    }
                    Err(error) => {
                        this.entries.clear();
                        this.next = None;
                        this.selected = None;
                        this.failure = Some(if matches!(error, CoreStoreError::InvalidArchiveQuery) {
                            "browser.archive.search_invalid"
                        } else {
                            "browser.archive.action_failed"
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.entries.iter().position(|entry| &entry.id == id)
    }

    fn move_selection(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading.is_some() || self.prompt.is_some() {
            return;
        }
        let Some(index) = adjacent(self.selected_index(), self.entries.len(), down) else { return };
        self.selected = Some(self.entries[index].id.clone());
        self.scroll.scroll_to_item(index);
        window.focus(&self.table, cx);
        cx.notify();
    }

    fn field_arrow(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).has_marked_text() {
            self.move_selection(down, window, cx);
            cx.stop_propagation();
        }
    }

    fn request_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt.is_some() {
            return;
        }
        let Some(prompt) = windows::begin_clear_archive(cx) else { return };
        let Ok(boundary) = self.store.archive_clear_boundary() else {
            self.failure = Some("browser.archive.action_failed");
            cx.notify();
            return;
        };
        self.prompt = Some(cx.spawn_in(window, async move |this, cx| {
            let title = t("browser.archive.clear_confirm");
            let question = openarc_native::Confirmation {
                title: &title,
                message: &t("browser.archive.clear_message"),
                confirm: &title,
                cancel: &t("browser.action.cancel"),
                suppression: None,
            };
            let confirmed = crate::ui::dialogs::confirm_removal(cx, &question, "archivebox").await.0;
            this.update_in(cx, |this, window, cx| {
                this.prompt = None;
                if confirmed {
                    match this.store.clear_archive(boundary) {
                        Ok(removed) => {
                            if removed > 0 {
                                this.owner
                                    .update(cx, |browser, _, cx| {
                                        if browser.archive_store().is_some_and(|store| Arc::ptr_eq(&store, &this.store))
                                        {
                                            browser.show_page_tool_note(t("browser.toast.archive_cleared"), cx);
                                        }
                                    })
                                    .ok();
                            }
                            this.failure = None;
                            this.cursors.clear();
                            this.scroll.set_offset(Default::default());
                            windows::archive_edited(cx);
                        }
                        Err(error) => {
                            log::error!("clearing the Archive failed: {error:#}");
                            this.failure = Some("browser.archive.action_failed");
                        }
                    }
                }
                window.activate_window();
                cx.notify();
            })
            .ok();
            drop(prompt);
        }));
        cx.notify();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        self.failure = match self.store.remove_archive_entry(id) {
            Ok(true) => None,
            Ok(false) => Some("browser.archive.entry_missing"),
            Err(error) => {
                log::error!("removing the archived tab failed: {error:#}");
                Some("browser.archive.action_failed")
            }
        };
        windows::archive_edited(cx);
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected_index() else { return };
        let entry = self.entries[index].clone();
        let Ok(browser) = self.owner.read(cx) else { return };
        let spaces = browser.session.spaces();
        if !needs_destination(&entry, spaces) {
            self.restore_entry(entry, cx);
            return;
        }

        // Keep the entry and destination IDs across the asynchronous menu, even if the
        // selection or the order of Spaces changes before the answer.
        let Some(anchor) = crate::platform::MenuAnchor::of(window).filter(|_| !spaces.is_empty()) else {
            self.failure = Some("browser.archive.destination_missing");
            cx.notify();
            return;
        };
        let mut choices = vec![openarc_native::MenuItem::new(t("browser.archive.destination_title"), false)];
        choices.extend(spaces.iter().map(|space| openarc_native::MenuItem::new(space.title.clone(), true)));
        let ids: Vec<_> = spaces.iter().map(|space| space.id.clone()).collect();
        let position = gpui::point(px(16.), window.viewport_size().height - px(48.));
        self.prompt = Some(cx.spawn_in(window, async move |this, cx| {
            let chosen = anchor.show(cx, position, &choices).await;
            this.update(cx, |this, cx| {
                this.prompt = None;
                cx.notify();
                if let Some(index) = chosen.and_then(|i| i.checked_sub(1)) {
                    let mut entry = entry;
                    entry.tab.space_id = ids.get(index).cloned();
                    this.restore_entry(entry, cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn restore_entry(&mut self, entry: CoreTabArchiveEntry, cx: &mut Context<Self>) {
        let restored = self
            .owner
            .update(cx, |browser, window, cx| {
                if !browser.archive_store().is_some_and(|store| Arc::ptr_eq(&store, &self.store))
                    || !browser.restore_archived(&entry, window, cx)
                {
                    return false;
                }
                browser.close_library(cx);
                window.activate_window();
                true
            })
            .unwrap_or(false);
        self.failure = (!restored).then_some("browser.archive.restore_failed");
        cx.notify();
    }

    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt.is_some() || (self.loading.is_some() && !matches!(action, Action::Clear)) {
            return;
        }
        match action {
            Action::Reload => {
                self.failure = None;
                self.load(false, cx);
            }
            Action::Restore => self.restore(window, cx),
            Action::Delete => self.remove(cx),
            Action::Clear => self.request_clear(window, cx),
            Action::Older => {
                let Some(cursor) = self.next.take() else { return };
                self.cursors.push(cursor);
                self.reset_page(false, cx);
            }
            Action::Newer => {
                if self.cursors.pop().is_some() {
                    self.reset_page(false, cx);
                }
            }
        }
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt.is_none() {
            window.remove_window();
            activate_owner(self.owner, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mut modifiers = event.keystroke.modifiers;
        if event.keystroke.key == "tab" {
            modifiers.shift = false;
        }
        if self.prompt.is_some() || modifiers.modified() {
            return;
        }
        let table = self.table.is_focused(window);
        match event.keystroke.key.as_str() {
            "escape" if !table && !self.search.read(cx).text().is_empty() => {
                self.search.update(cx, |input, cx| input.set_text("", false, cx));
            }
            "escape" => self.close(window, cx),
            "tab" if table => self.focus_search(window, cx),
            "tab" => {
                window.focus(&self.table, cx);
                cx.notify();
            }
            "down" => self.move_selection(true, window, cx),
            "up" => self.move_selection(false, window, cx),
            "enter" if table => self.act(Action::Restore, window, cx),
            "backspace" | "delete" if table => self.act(Action::Delete, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[derive(Clone, Copy)]
enum Action {
    Reload,
    Restore,
    Delete,
    Clear,
    Newer,
    Older,
}

fn activate_owner(owner: WindowHandle<BrowserWindow>, cx: &mut gpui::App) {
    cx.defer(move |cx| {
        owner.update(cx, |_, window, _| window.activate_window()).ok();
    });
}

pub(crate) fn adjacent(selected: Option<usize>, count: usize, down: bool) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (selected, down) {
        (None, true) => 0,
        (None, false) => last,
        (Some(i), true) => (i + 1).min(last),
        (Some(i), false) => i.saturating_sub(1),
    })
}

pub(super) fn archived_date(timestamp: f64) -> String {
    let seconds = timestamp.floor() as i64;
    let local = seconds.saturating_add(openarc_native::utc_offset_seconds_at(seconds));
    let time = openarc_native::page_tools::short_time((local.rem_euclid(86_400) / 60) as i32);
    format!("{}, {time}", crate::ui::settings::short_date(timestamp))
}

/// A group restores its own Space or resolves the folder's destination in the session.
/// Its representative tab is only for search and must never be restored on its own.
fn needs_destination(entry: &CoreTabArchiveEntry, spaces: &[CoreSpaceSnapshot]) -> bool {
    entry.group.is_none() && !spaces.iter().any(|space| Some(&space.id) == entry.tab.space_id.as_ref())
}

fn title(entry: &CoreTabArchiveEntry) -> &str {
    [entry.tab.user_title_override.as_deref(), entry.title.as_deref()]
        .into_iter()
        .flatten()
        .find(|title| !title.trim().is_empty())
        .unwrap_or(&entry.tab.url_string)
}

fn column(text: String, index: usize) -> gpui::Div {
    div()
        .when(index == 0, |cell| cell.w(gpui::relative(0.346)))
        .when(index == 1, |cell| cell.w(gpui::relative(0.405)))
        .when(index == 2, |cell| cell.flex_1())
        .px(px(8.))
        .min_w_0()
        .truncate()
        .child(text)
}

impl ArchiveWindow {
    fn search_field(&self, colors: &Colors, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let magnifier = symbol("magnifyingglass", 13., Weight::Regular);
        div()
            .id("browser.archive.search")
            .accessibility_id("browser.archive.search")
            .role(Role::TextInput)
            .aria_label(t("browser.archive.search"))
            .aria_value(self.search.read(cx).text().to_owned())
            .flex_none()
            .h(px(28.))
            .mb(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(colors.search_stroke)
            .when(colors.active && self.search.read(cx).focus_handle(cx).is_focused(window), |field| {
                field.border_2().border_color(theme::accent_color())
            })
            .bg(colors.field_fill)
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(7.))
            .text_size(px(13.))
            .line_height(px(15.))
            .child(
                gpui::svg()
                    .path(magnifier.path)
                    .w(magnifier.size.width)
                    .h(magnifier.size.height)
                    .text_color(colors.secondary),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(self.search.clone()))
            .children(crate::ui::search_clear::button(
                "browser.archive.search-clear",
                &self.search,
                colors.secondary,
                colors.label,
                cx,
            ))
    }

    fn table_view(&self, colors: &Colors, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let header = div()
            .flex_none()
            .h(px(28.))
            .flex()
            .items_center()
            .text_size(px(11.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .border_b_1()
            .border_color(colors.field_stroke)
            .children(
                ["browser.archive.column_title", "browser.archive.column_url", "browser.archive.column_date"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, key)| {
                        column(t(key), i).when(i > 0, |cell| cell.border_l_1().border_color(colors.field_stroke))
                    }),
            );
        // Continue the alternating stripes through the unused part of the table.
        // Insets, search and gap, header and border, status and gaps, actions.
        const CHROME: f32 = 32. + 40. + 30. + 46. + 32.;
        let height = (f32::from(window.viewport_size().height) - CHROME).max(0.);
        let visible = (height / ROW_HEIGHT).ceil() as usize;
        let rows = (0..self.entries.len().max(visible)).map(|index| {
            let row = div()
                .h(px(ROW_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .when(index % 2 == 1, |row| row.bg(colors.card_fill));
            let Some(entry) = self.entries.get(index) else {
                return row.h(px((height - index as f32 * ROW_HEIGHT).min(ROW_HEIGHT))).into_any_element();
            };
            let selected = self.selected.as_ref() == Some(&entry.id);
            let id = entry.id.clone();
            let row_id = SharedString::from(format!("browser.archive.entry.{id}"));
            let cells = [
                ("title", title(entry).to_owned()),
                (
                    "url",
                    entry
                        .group
                        .as_ref()
                        .map_or_else(|| entry.tab.url_string.clone(), super::library::archive_group_detail),
                ),
                ("date", archived_date(entry.archived_at)),
            ];
            row.id(row_id.clone())
                .accessibility_id(row_id)
                .role(Role::Row)
                .aria_label(title(entry).to_owned())
                .aria_selected(selected)
                .when(selected && colors.active, |row| row.bg(theme::accent_color()).text_color(gpui::white()))
                .when(selected && !colors.active, |row| row.bg(colors.separator))
                .children(cells.into_iter().enumerate().map(|(i, (name, value))| {
                    column(value.clone(), i)
                        .id(SharedString::from(format!("{name}-{index}")))
                        .role(Role::Cell)
                        .accessibility_id(format!("browser.archive.entry.{id}.{name}"))
                        .aria_label(value)
                }))
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if this.prompt.is_some() || this.loading.is_some() {
                        return;
                    }
                    window.focus(&this.table, cx);
                    this.selected = Some(id.clone());
                    if event.click_count() == 2 {
                        this.act(Action::Restore, window, cx);
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        div()
            .id("browser.archive.list")
            .accessibility_id("browser.archive.list")
            .role(Role::Table)
            .aria_label(t("browser.archive.title"))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .border_1()
            .border_color(colors.field_stroke)
            .bg(colors.toolbar)
            .child(header)
            .child(
                div()
                    .id("archive-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
    }
}

impl Render for ArchiveWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let background = theme::Theme::for_window(window).content_background;
        let status = if self.loading.is_some() {
            t("browser.archive.loading")
        } else if let Some(error) = self.failure {
            t(error)
        } else if !self.entries.is_empty() {
            String::new()
        } else if self.search.read(cx).text().is_empty() {
            t("browser.archive.empty")
        } else {
            t("browser.archive.no_results")
        };
        let busy = self.prompt.is_some();
        let ready = !busy && self.loading.is_none();
        let selected = ready && self.selected.is_some();
        let button = |action, name: &str, key, enabled| {
            let view = cx.weak_entity();
            controls::button(format!("browser.archive.{name}"), t(key), enabled, &colors, move |window, cx| {
                view.update(cx, |this, cx| this.act(action, window, cx)).ok();
            })
        };
        let actions = div()
            .h(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(button(Action::Restore, "restore", "browser.archive.restore", selected))
            .child(button(Action::Delete, "delete", "browser.archive.remove", selected))
            .child(button(Action::Clear, "clear", "browser.archive.clear", !busy))
            .child(div().flex_1())
            .child(button(Action::Newer, "newer", "browser.archive.newer", ready && !self.cursors.is_empty()))
            .child(button(Action::Older, "older", "browser.archive.older", ready && self.next.is_some()));
        div()
            .id("browser.archive.window")
            .accessibility_id("browser.archive.window")
            .track_focus(&self.table)
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FindInPage, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &ViewArchive, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &ClearArchive, window, cx| this.request_clear(window, cx)))
            // The search field's arrows go to the list; on the Mac the field alone would move its caret.
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| this.field_arrow(false, window, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| this.field_arrow(true, window, cx)))
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .bg(background)
            .font_family(theme::ui_font_family())
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(colors.label)
            .child(self.search_field(&colors, window, cx))
            .child(self.table_view(&colors, window, cx))
            .child(
                div()
                    .id("browser.archive.status")
                    .accessibility_id("browser.archive.status")
                    .role(Role::Label)
                    .mt(px(10.))
                    .mb(px(8.))
                    .h(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_color(if self.failure.is_some() { colors.error } else { colors.secondary })
                    .child(div().flex_1().min_w_0().truncate().child(status))
                    .when(self.failure.is_some(), |row| {
                        row.child(button(Action::Reload, "retry", "browser.session.recovery.retry", ready))
                    }),
            )
            .child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::{adjacent, needs_destination};

    #[test]
    fn only_individual_tabs_need_a_replacement_space() {
        use openarc_core::sync::{archive::tab_archive_group_entry, model::CoreTabArchiveGroupKind};
        let mut session = crate::session::Session::new(None);
        session.open_page_tab("https://example.org/", true);
        let mut entry = tab_archive_group_entry(
            session.snapshot(),
            CoreTabArchiveGroupKind::Space,
            session.selected_space().id.clone(),
            "archive".into(),
            1.,
        )
        .unwrap();
        assert!(!needs_destination(&entry, &[]));
        entry.group = None;
        assert!(needs_destination(&entry, &[]));
        assert!(!needs_destination(&entry, session.spaces()));
    }

    #[test]
    fn arrows_enter_the_table_from_either_end_and_stop_at_the_edges() {
        assert_eq!(adjacent(None, 0, true), None);
        assert_eq!(adjacent(None, 3, true), Some(0));
        assert_eq!(adjacent(None, 3, false), Some(2));
        assert_eq!(adjacent(Some(0), 3, false), Some(0));
        assert_eq!(adjacent(Some(0), 3, true), Some(1));
        assert_eq!(adjacent(Some(2), 3, true), Some(2));
    }
}
