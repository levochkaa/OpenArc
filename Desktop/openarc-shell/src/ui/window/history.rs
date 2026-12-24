//! History for engines without a history page. Keep visits in the shell: a scheme handler
//! may be called by a subframe and has neither the owning Space nor its privacy state.

use std::{ops::Range, sync::Arc, time::Duration};

use gpui::{
    AnyElement, Context, Entity, EventEmitter, Focusable, KeyDownEvent, Role, ScrollStrategy, Subscription, Task,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use openarc_core::{import::CoreSearchDocument, search::history::CoreHistoryStore};

use super::{BrowserWindow, FindInPage, archive};
use crate::{
    engine::EngineKind,
    ui::{
        favicons,
        settings::{controls::Colors, t},
        symbols::{Weight, symbol},
        text_input::{self, TextInput, TextInputEvent},
        theme,
    },
};

fn history_title() -> String {
    t("browser.onboarding.item_history")
}

pub(super) fn uses_history_view(engine: &str, url: &str) -> bool {
    matches!(EngineKind::from_key(engine), Some(EngineKind::WebKit | EngineKind::Ladybird))
        && crate::engine::history_url(url)
}

pub(super) struct HistoryTab {
    profile: Option<String>,
    view: Entity<HistoryView>,
    _events: Subscription,
}

impl BrowserWindow {
    pub(super) fn shows_history(&self, tab: &str) -> bool {
        let engine =
            self.pages.get(tab).map_or_else(|| self.engine.name(), |live| self.engine.page_engine_name(live.page));
        self.session.tab(tab).is_some_and(|tab| uses_history_view(engine, tab.url()))
    }

    fn history_profile(&self, tab: &str) -> Option<String> {
        if self.is_incognito() {
            return None;
        }
        Some(
            self.session
                .tab_profile(self.session.tab(tab)?)
                .unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned()),
        )
    }

    pub(super) fn sync_history_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted: Vec<_> = self
            .session
            .shown_tab()
            .into_iter()
            .flat_map(|shown| self.session.shown_split_panes(shown.id()))
            .filter(|id| self.shows_history(id))
            .map(|id| (self.history_profile(&id), id))
            .collect();
        for tab in self.history_tabs.keys().filter(|tab| !self.shows_history(tab)) {
            self.set_editor_visibility(tab);
        }
        self.history_tabs
            .retain(|id, current| wanted.iter().any(|(profile, tab)| tab == id && profile == &current.profile));
        for (profile, id) in wanted {
            if self.history_tabs.contains_key(&id) {
                continue;
            }
            self.set_editor_visibility(&id);
            self.session.set_title(&id, &history_title());
            let store = profile.as_deref().and_then(favicons::profile_store);
            let view = cx.new(|cx| HistoryView::new(store, window, cx));
            let tab = id.clone();
            let events = cx.subscribe_in(&view, window, move |this, source, event: &OpenVisit, window, cx| {
                // The pane may have moved or changed profiles while a result was on screen.
                if this.history_tabs.get(&tab).is_some_and(|current| {
                    current.view == *source
                        && current.profile.is_some()
                        && current.profile == this.history_profile(&tab)
                }) && this.shows_history(&tab)
                {
                    this.navigate_tab(&tab, &event.0, window, cx);
                    this.show_current_tab(window, cx);
                    this.schedule_save(cx);
                }
            });
            self.history_tabs.insert(id, HistoryTab { profile, view, _events: events });
        }
    }

    pub(super) fn history_element(&self, tab: &str) -> Option<AnyElement> {
        let current = self.history_tabs.get(tab)?;
        (current.profile == self.history_profile(tab)).then(|| current.view.clone().into_any_element())
    }

    pub(super) fn focus_history(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.session.shown_tab().map(|tab| tab.id()) else { return false };
        let Some(current) = self.history_tabs.get(id) else { return false };
        window.focus(&current.view.read(cx).input.read(cx).focus_handle(cx), cx);
        true
    }
}

struct OpenVisit(String);

struct HistoryView {
    store: Option<Arc<CoreHistoryStore>>,
    input: Entity<TextInput>,
    _input_events: Subscription,
    rows: Vec<CoreSearchDocument>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    loading: Option<Task<()>>,
    confirm_when_ready: bool,
}

impl EventEmitter<OpenVisit> for HistoryView {}

fn visits(store: &CoreHistoryStore, query: String) -> Vec<CoreSearchDocument> {
    store.prepare_search_index();
    store.wait_for_search_index();
    store.pages(query, 1000).into_iter().filter(|row| openarc_core::share::is_web_address(&row.url_string)).collect()
}

impl HistoryView {
    fn new(store: Option<Arc<CoreHistoryStore>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let colors = Colors::new(window);
        let input = cx.new(|cx| {
            let mut field = TextInput::new(t("browser.settings.search"), cx);
            field.text_color = colors.label.into();
            field.placeholder_color = colors.secondary.into();
            field.cursor_color = theme::accent_color();
            field
        });
        let events = cx.subscribe(&input, |this: &mut Self, _, event, cx| match event {
            TextInputEvent::Changed { .. } => this.load(true, cx),
            TextInputEvent::Confirmed if this.loading.is_some() => this.confirm_when_ready = true,
            TextInputEvent::Confirmed => this.open(this.selected.unwrap_or(0), cx),
        });
        cx.on_blur(&input.read(cx).focus_handle(cx), window, |this, _, _| this.confirm_when_ready = false).detach();
        let mut view = Self {
            store,
            input,
            _input_events: events,
            rows: Vec::new(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            loading: None,
            confirm_when_ready: false,
        };
        view.load(false, cx);
        view
    }

    fn load(&mut self, debounce: bool, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else { return };
        let query = self.input.read(cx).text().to_owned();
        self.confirm_when_ready = false;
        self.rows.clear();
        self.selected = None;
        // Replacing the task cancels delivery of a previous search.
        self.loading = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(Duration::from_millis(80)).await;
            }
            let rows = cx.background_executor().spawn(async move { visits(&store, query) }).await;
            this.update(cx, |this, cx| {
                this.loading = None;
                this.rows = rows;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                if std::mem::take(&mut this.confirm_when_ready) {
                    this.open(0, cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn open(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index) {
            cx.emit(OpenVisit(row.url_string.clone()));
        }
    }

    fn select(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.input.read(cx).has_marked_text() {
            return;
        }
        self.selected = archive::adjacent(self.selected, self.rows.len(), down);
        if let Some(index) = self.selected {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape"
            || event.keystroke.modifiers.modified()
            || self.input.read(cx).has_marked_text()
        {
            return;
        }
        self.confirm_when_ready = false;
        if !self.input.read(cx).text().is_empty() {
            self.input.update(cx, |field, cx| field.set_text("", false, cx));
            cx.stop_propagation();
        }
    }

    fn row(&self, index: usize, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.rows[index];
        let label = if page.title.is_empty() { &page.url_string } else { &page.title };
        div()
            .id(("visit", index))
            .accessibility_id(format!("browser.history.row.{index}"))
            .role(Role::Button)
            .aria_label(format!("{label} {}", page.url_string))
            .flex()
            .items_center()
            .w_full()
            .h(px(54.))
            .px(px(12.))
            .gap(px(10.))
            .cursor_pointer()
            .rounded(px(9.))
            .when(self.selected == Some(index), |row| row.bg(colors.toolbar_selection))
            .hover(move |row| row.bg(colors.control_fill))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(label.to_owned()),
                    )
                    .child(div().w_full().truncate().text_color(colors.secondary).child(page.url_string.clone())),
            )
            .when(page.last_visit > 0., |row| {
                row.child(div().flex_none().text_color(colors.secondary).child(archive::archived_date(page.last_visit)))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
            .into_any_element()
    }
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let magnifier = symbol("magnifyingglass", 14., Weight::Regular);
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("history")
            .size_full()
            .rounded(theme::CONTENT_RADIUS)
            .bg(colors.window)
            .text_color(colors.label)
            .text_size(px(12.))
            .flex()
            .justify_center()
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &FindInPage, window, cx| {
                window.focus(&this.input.read(cx).focus_handle(cx), cx);
                this.input.update(cx, |field, cx| field.show_completion(field.text().to_owned(), 0, cx));
            }))
            .capture_action(cx.listener(|this, _: &text_input::MoveUp, _, cx| this.select(false, cx)))
            .capture_action(cx.listener(|this, _: &text_input::MoveDown, _, cx| this.select(true, cx)))
            .capture_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .size_full()
                    .max_w(px(860.))
                    .p(px(22.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(div().text_size(px(24.)).font_weight(gpui::FontWeight::SEMIBOLD).child(history_title()))
                    .child(
                        div()
                            .id("history-search")
                            .accessibility_id("browser.history.search")
                            .role(Role::TextInput)
                            .aria_label(t("browser.settings.search"))
                            .aria_value(self.input.read(cx).text().to_owned())
                            .flex_none()
                            .flex()
                            .items_center()
                            .h(px(36.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(if focused { theme::accent_color() } else { colors.search_stroke.into() })
                            .bg(colors.field_fill)
                            .px(px(11.))
                            .gap(px(7.))
                            .text_size(px(14.))
                            .child(gpui::svg().path(magnifier.path).size(px(14.)).text_color(colors.secondary))
                            .child(div().flex_1().min_w_0().overflow_hidden().child(self.input.clone()))
                            .children(crate::ui::search_clear::button(
                                "browser.history.search-clear",
                                &self.input,
                                colors.secondary,
                                colors.label,
                                cx,
                            )),
                    )
                    .when(self.rows.is_empty() && self.loading.is_none(), |body| {
                        let key = if self.input.read(cx).text().is_empty() {
                            "browser.library.empty_title"
                        } else {
                            "browser.find_bar.not_found"
                        };
                        body.child(div().text_color(colors.secondary).child(t(key)))
                    })
                    .child(
                        uniform_list(
                            "history-rows",
                            self.rows.len(),
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                range.map(|index| this.row(index, colors, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .flex_1()
                        .min_h_0()
                        .w_full(),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_only_replaces_an_internal_page_without_a_native_history_ui() {
        for engine in ["webkit", "ladybird"] {
            assert!(uses_history_view(engine, "openarc://history"));
            assert!(uses_history_view(engine, "chrome://history/"));
            for other in ["https://history/", "file://history/", "openarc://history.invalid/", "openarc://settings/"] {
                assert!(!uses_history_view(engine, other));
            }
        }
        assert!(!uses_history_view("chrome", "openarc://history/"));
    }

    #[test]
    fn visits_search_the_attached_profile_only_and_open_only_web_pages() {
        let a = CoreHistoryStore::new(vec![]);
        let b = CoreHistoryStore::new(vec![]);
        a.note_visit("Blue".into(), "https://example.test/blue".into());
        a.note_visit("Bad".into(), "http:///".into());
        b.note_visit("Green".into(), "https://example.test/green".into());
        assert_eq!(visits(&a, String::new()).len(), 1);
        assert_eq!(visits(&a, "blue".into())[0].title, "Blue");
        assert!(visits(&b, "blue".into()).is_empty());
    }
}
