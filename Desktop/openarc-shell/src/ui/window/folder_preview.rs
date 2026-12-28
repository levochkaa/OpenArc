//! Link previews, as the AppKit interface's `BrowserFolderPreviewCoordinator` and `BrowserFolderPreviewPanel` show
//! them: resting the pointer on a collapsed folder for 0.5 s lists its tabs beside the sidebar (Folder previews), and
//! on a pinned tab or Favorite of a site that keeps recent pages, the latest pages visited there (Recent Pages
//! previews), on a pinned Gmail or Outlook tab its unread mail (Mail previews, `mail.rs`), and on a pinned calendar
//! its meetings still to come (`calendar.rs`). The list's search field takes the keyboard at once; a click or Return opens a row, Escape closes it,
//! and leaving it with nothing typed closes it 0.25 s later.

use std::time::Duration;

use gpui::{
    AnyElement, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowOptions, actions, div, point, prelude::FluentBuilder as _, px, size,
};

use super::BrowserWindow;
use crate::ui::{
    settings::{prefs, t, tf},
    text_input::{TextInput, TextInputEvent},
    theme::Theme,
};

const SHOW_DELAY: Duration = Duration::from_millis(500);
const HIDE_DELAY: Duration = Duration::from_millis(250);
const WIDTH: f32 = 280.;
const ROW_HEIGHT: f32 = 28.;
const TWO_LINE_ROW_HEIGHT: f32 = 44.;
const MAXIMUM_VISIBLE_ROWS: usize = 8;
const SEARCH_HEIGHT: f32 = 36.;
const PADDING: f32 = 6.;
const CORNER: f32 = 10.;
/// A label's text cell insets its text this far from the label's frame on each side.
const LABEL_INSET: f32 = 2.;
const KEY_CONTEXT: &str = "FolderPreview";

actions!(folder_preview, [PreviewUp, PreviewDown, PreviewCancel]);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("up", PreviewUp, Some(KEY_CONTEXT)),
        KeyBinding::new("down", PreviewDown, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", PreviewCancel, Some(KEY_CONTEXT)),
    ]
}

/// What a preview lists for: a folder's tabs, or a pinned tab's recent pages.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewSource {
    Folder(String),
    RecentPages(String),
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewItem {
    /// The tab to show; for a recent page, the pinned tab it opens in.
    pub tab: String,
    /// A recent page's address, which the tab goes to.
    pub url: Option<String>,
    pub title: String,
    pub page_url: String,
    pub subtitle: Option<String>,
    pub opens: PreviewOpen,
}

/// What a row does when chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PreviewOpen {
    /// Shows its tab, at its `url` if it has one.
    #[default]
    Tab,
    /// Opens the address in a tab of its own: a meeting's call.
    NewTab(String),
    /// Asks for the calendar tab's private address.
    CalendarFeedPrompt,
}

/// The window's preview: the one waiting to show, the one shown.
#[derive(Default)]
pub struct LinkPreviews {
    hovered: Option<PreviewSource>,
    show: Option<Task<()>>,
    hide: Option<Task<()>>,
    shown: Option<(PreviewSource, WindowHandle<PreviewList>)>,
    /// The row the shown preview comes from, which keeps its hover while the preview has the keys, as AppKit's row
    /// does under its open preview.
    shown_anchor: Option<SharedString>,
}

impl BrowserWindow {
    /// Whether the shown preview comes from the row `id`.
    pub(super) fn previews_row(&self, id: &str) -> bool {
        self.link_previews.shown_anchor.as_deref() == Some(id)
    }

    /// The pointer came onto or left a folder row or a pinned tab's row; `anchor` names its bounds.
    pub(super) fn link_preview_hover(
        &mut self,
        source: PreviewSource,
        anchor: SharedString,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // After a drag the rows take no hover until the pointer moves; the preview waits for that too.
        if self.hover_rest.is_some() {
            if hovered {
                self.rested_preview = Some((source, anchor));
            } else if self.rested_preview.as_ref().is_some_and(|(rested, _)| *rested == source) {
                self.rested_preview = None;
            }
            return;
        }
        if hovered {
            if let PreviewSource::RecentPages(tab) = &source {
                self.refresh_mail_preview(tab, window, cx);
                self.refresh_calendar_on_hover(tab, window, cx);
            }
            self.link_previews.hovered = Some(source.clone());
            // Passing over another row keeps this preview's pending hide; that row's own preview replaces it if the
            // pointer rests.
            if self.link_previews.shown.as_ref().is_some_and(|(shown, _)| *shown == source) {
                self.link_previews.hide = None;
                return;
            }
            self.link_previews.show = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SHOW_DELAY).await;
                this.update_in(cx, |this, window, cx| {
                    if this.link_previews.hovered.as_ref() == Some(&source) {
                        this.show_link_preview(source, &anchor, window, cx);
                    }
                })
                .ok();
            }));
        } else {
            if self.link_previews.hovered.as_ref() == Some(&source) {
                self.link_previews.hovered = None;
                self.link_previews.show = None;
            }
            if self.link_previews.shown.as_ref().is_some_and(|(shown, _)| *shown == source) {
                self.schedule_link_preview_hide(cx);
            }
        }
    }

    /// Whether a pinned tab or Favorite lists its site's recent pages on hover (`recentPagesPreviewID`).
    pub(super) fn has_recent_pages_preview(&self, tab_id: &str) -> bool {
        // A Gmail or Outlook tab lists its unread mail instead, while Mail previews are on, and a calendar its
        // meetings.
        if self.mail_source(tab_id).is_some() || self.is_calendar_tab(tab_id) {
            return true;
        }
        let Some(tab) = self.session.tab(tab_id) else { return false };
        if self.is_incognito() || (!tab.is_pinned() && !tab.is_favorite()) {
            return false;
        }
        let address = tab.record.pinned_url_string.as_deref().unwrap_or(tab.url());
        openarc_core::sidebar_previews::kind(address.to_owned())
            == Some(openarc_core::sidebar_previews::CoreSidebarPreviewKind::RecentPages)
            && prefs::sidebar_preview_shows(address, Some(tab_id))
    }

    pub(super) fn preview_items(&self, source: &PreviewSource) -> Vec<PreviewItem> {
        match source {
            PreviewSource::Folder(folder) => {
                if !prefs::flag(prefs::key::FOLDER_PREVIEWS, true) {
                    return Vec::new();
                }
                self.session
                    .folder_tabs(folder)
                    .into_iter()
                    .filter_map(|id| {
                        let tab = self.session.tab(&id)?;
                        Some(PreviewItem {
                            tab: id.clone(),
                            url: None,
                            title: tab.display_title(),
                            page_url: tab.url().to_owned(),
                            subtitle: Some(crate::ui::settings::relative_time(
                                tab.record.last_activity_timestamp.unwrap_or_default(),
                            )),
                            opens: PreviewOpen::Tab,
                        })
                    })
                    .collect()
            }
            PreviewSource::RecentPages(tab_id) => {
                if self.mail_source(tab_id).is_some() {
                    return self.mail_preview_items(tab_id);
                }
                if self.is_calendar_tab(tab_id) {
                    return self.calendar_preview_items(tab_id);
                }
                if !self.has_recent_pages_preview(tab_id) {
                    return Vec::new();
                }
                let Some(tab) = self.session.tab(tab_id) else { return Vec::new() };
                let Some(host) = host(tab.record.pinned_url_string.as_deref().unwrap_or(tab.url())) else {
                    return Vec::new();
                };
                crate::ui::favicons::recent_pages(&host, MAXIMUM_VISIBLE_ROWS as u32)
                    .into_iter()
                    .map(|(title, url)| PreviewItem {
                        tab: tab_id.clone(),
                        url: Some(url.clone()),
                        title,
                        page_url: url,
                        subtitle: None,
                        opens: PreviewOpen::Tab,
                    })
                    .collect()
            }
        }
    }

    fn show_link_preview(
        &mut self,
        source: PreviewSource,
        anchor: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_link_preview(cx);
        let items = self.preview_items(&source);
        let Some(row) = self.tooltips.anchors.borrow().get(anchor).copied() else { return };
        if items.is_empty() {
            return;
        }
        let name = match &source {
            PreviewSource::Folder(folder) => {
                self.session.folders.iter().find(|candidate| candidate.id == *folder).map(|folder| folder.title.clone())
            }
            PreviewSource::RecentPages(_) => None,
        };
        let theme = Theme::for_window(window);
        let preferred = PreviewList::size_for(&items);
        let bounds = beside(row, preferred, window, cx);
        let browser_window = window.window_handle();
        let options = WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: crate::ui::popup_kind(window, row.center(), bounds.origin - window.bounds().origin, None),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..WindowOptions::default()
        };
        let browser = cx.entity().downgrade();
        let recent = matches!(&source, PreviewSource::RecentPages(_));
        // Over its window, at its level: covered where the window is, as AppKit's are.
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let incognito = self.is_incognito();
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::attach_child_window(parent, popup);
            let list = cx.new(|cx| PreviewList::new(items, name, theme, incognito, cx));
            popup.focus(&list.read(cx).search.focus_handle(cx), cx);
            let events = browser.clone();
            cx.subscribe(&list, move |_, event: &PreviewEvent, cx| {
                let event = event.clone();
                events
                    .update(cx, |this, cx| match event {
                        PreviewEvent::Open(item) => {
                            this.dismiss_link_preview(cx);
                            let browser = cx.entity();
                            cx.defer(move |cx| {
                                browser_window
                                    .update(cx, |_, window, cx| {
                                        browser.update(cx, |this, cx| this.open_preview_item(&item, recent, window, cx))
                                    })
                                    .ok();
                            });
                        }
                        PreviewEvent::Cancel => this.dismiss_link_preview(cx),
                        PreviewEvent::Hover(inside) => {
                            if inside {
                                this.link_previews.hide = None;
                            } else {
                                this.schedule_link_preview_hide(cx);
                            }
                        }
                    })
                    .ok();
            })
            .detach();
            list
        });
        if let Ok(handle) = opened {
            crate::ui::transient::opened(window, handle, cx, move |this, _, cx| {
                if this.link_previews.shown.as_ref().is_some_and(|(_, current)| *current == handle) {
                    this.dismiss_link_preview(cx);
                }
            });
            self.link_previews.shown = Some((source, handle));
            self.link_previews.shown_anchor = Some(anchor.clone());
        }
    }

    /// Closes the list a moment from now, unless the pointer comes onto it or something is typed in it.
    fn schedule_link_preview_hide(&mut self, cx: &mut Context<Self>) {
        self.link_previews.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_DELAY).await;
            this.update(cx, |this, cx| {
                let keep = this.link_previews.shown.as_ref().is_some_and(|(source, handle)| {
                    this.link_previews.hovered.as_ref() == Some(source)
                        || handle.read(cx).is_ok_and(|list| list.pointer_inside || list.has_query(cx))
                });
                if !keep {
                    this.dismiss_link_preview(cx);
                }
            })
            .ok();
        }));
    }

    /// A mail tab's mail or a calendar's meetings came: its preview, if it shows, lists them (`refreshShown`).
    pub(super) fn mail_preview_changed(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let source = PreviewSource::RecentPages(tab_id.to_owned());
        let Some((_, handle)) = self.link_previews.shown.as_ref().filter(|(shown, _)| *shown == source) else {
            return;
        };
        let handle = *handle;
        let items = self.preview_items(&source);
        let _ = window;
        handle
            .update(cx, |list, popup, cx| {
                crate::platform::fit_popup(popup, PreviewList::size_for(&items));
                list.items = items;
                list.filter(cx);
            })
            .ok();
    }

    pub(super) fn dismiss_link_preview(&mut self, cx: &mut Context<Self>) {
        self.link_previews.show = None;
        self.link_previews.hide = None;
        self.link_previews.shown_anchor = None;
        if let Some((_, handle)) = self.link_previews.shown.take() {
            handle.update(cx, |_, window, _| window.remove_window()).ok();
        }
    }

    /// Shows the row's tab; a recent page first takes its pinned tab to that page (`openRecentPagePreviewItem`).
    fn open_preview_item(&mut self, item: &PreviewItem, recent: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The profile, mailbox or calendar may have changed since the hover.
        if recent && !item.is_current(&self.preview_items(&PreviewSource::RecentPages(item.tab.clone()))) {
            return;
        }
        match &item.opens {
            PreviewOpen::NewTab(url) => {
                self.open_calendar_preview(&item.tab, url, window, cx);
                return;
            }
            PreviewOpen::CalendarFeedPrompt => {
                self.ask_for_calendar_feed(&item.tab, window, cx);
                return;
            }
            PreviewOpen::Tab => {}
        }
        if let Some(url) = &item.url {
            self.session.set_url(&item.tab, url);
            if let Some(live) = self.pages.get(&item.tab) {
                self.engine.load(live.page, url);
            }
            self.schedule_save(cx);
        }
        self.select_tab(&item.tab, window, cx);
        cx.notify();
    }
}

impl PreviewItem {
    fn is_current(&self, rows: &[Self]) -> bool {
        rows.iter().any(|row| row.tab == self.tab && row.url == self.url && row.opens == self.opens)
    }
}

/// Beside the row on the page's side, top-aligned with it and kept on the window's screen.
fn beside(row: Bounds<Pixels>, preferred: gpui::Size<Pixels>, window: &Window, cx: &gpui::App) -> Bounds<Pixels> {
    let origin = window.bounds().origin;
    let row = Bounds::new(origin + row.origin, row.size);
    let opens_right = row.center().x < window.bounds().center().x;
    let mut x = if opens_right { row.right() + px(8.) } else { row.left() - px(8.) - preferred.width };
    let mut y = row.top();
    if let Some(screen) = window.display(cx).map(|display| display.visible_bounds()) {
        y = y.clamp(screen.top() + px(8.), (screen.bottom() - preferred.height - px(8.)).max(screen.top() + px(8.)));
        x = x.clamp(screen.left() + px(8.), (screen.right() - preferred.width - px(8.)).max(screen.left() + px(8.)));
    }
    Bounds::new(point(x, y), preferred)
}

fn host(address: &str) -> Option<String> {
    openarc_core::web::display::url_host(address).map(|host| host.to_lowercase())
}

#[derive(Clone, Debug)]
pub enum PreviewEvent {
    Open(PreviewItem),
    Cancel,
    Hover(bool),
}

/// The floating list (`BrowserFolderPreviewPanel`).
pub struct PreviewList {
    incognito: bool,
    items: Vec<PreviewItem>,
    visible: Vec<usize>,
    scroll: gpui::ScrollHandle,
    selected: usize,
    hovered_row: Option<usize>,
    search: Entity<TextInput>,
    theme: Theme,
    pointer_inside: bool,
    _subscription: Subscription,
}

impl EventEmitter<PreviewEvent> for PreviewList {}

impl Focusable for PreviewList {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl PreviewList {
    fn new(
        items: Vec<PreviewItem>,
        name: Option<String>,
        theme: Theme,
        incognito: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match name {
            Some(name) => tf("browser.folder_preview.search_named_placeholder", &[&name]),
            None => t("browser.folder_preview.search_placeholder"),
        };
        let search = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.name("browser.folder-preview.search", "");
            input.text_color = theme.primary_text.into();
            input.placeholder_color = theme.secondary_text.into();
            input
        });
        let subscription = cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed { .. } => this.filter(cx),
            TextInputEvent::Confirmed => this.open_selected(cx),
        });
        let visible = (0..items.len()).collect();
        Self {
            incognito,
            items,
            visible,
            scroll: gpui::ScrollHandle::new(),
            selected: 0,
            hovered_row: None,
            search,
            theme,
            pointer_inside: false,
            _subscription: subscription,
        }
    }

    /// Rows grow to two lines when any of them has a second line.
    fn row_height(items: &[PreviewItem]) -> f32 {
        if items.iter().any(|item| item.subtitle.is_some()) { TWO_LINE_ROW_HEIGHT } else { ROW_HEIGHT }
    }

    fn size_for(items: &[PreviewItem]) -> gpui::Size<Pixels> {
        let rows = items.len().clamp(1, MAXIMUM_VISIBLE_ROWS) as f32;
        size(px(WIDTH), px(SEARCH_HEIGHT + rows * Self::row_height(items) + PADDING * 2.))
    }

    fn has_query(&self, cx: &gpui::App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().trim().to_lowercase();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                query.is_empty()
                    || item.title.to_lowercase().contains(&query)
                    || item.page_url.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
        self.hovered_row = None;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn select(&mut self, offset: isize, cx: &mut Context<Self>) {
        let next = self.selected as isize + offset;
        if next >= 0 && (next as usize) < self.visible.len() {
            self.selected = next as usize;
            self.scroll.scroll_to_item(self.selected);
            cx.notify();
        }
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(&index) = self.visible.get(self.selected) {
            cx.emit(PreviewEvent::Open(self.items[index].clone()));
        }
    }

    fn row(&self, position: usize, index: usize, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.items[index];
        let theme = &self.theme;
        let background = if position == self.selected {
            Some(theme.row_selected)
        } else if self.hovered_row == Some(position) {
            Some(theme.row_hover)
        } else {
            None
        };
        let open = item.clone();
        div()
            .id(("browser.folder-preview.row", position))
            .role(Role::Button)
            .accessibility_id("browser.folder-preview.row")
            .aria_label(SharedString::from(item.title.clone()))
            .relative()
            .flex_none()
            .h(px(height))
            .w_full()
            .rounded(px(6.))
            .when_some(background, |row, color| row.bg(color))
            .flex()
            .flex_row()
            .items_center()
            .child(div().absolute().left(px(8.)).size(px(16.)).child(super::sidebar::tab_page_icon(
                &item.page_url,
                Some(&item.tab),
                theme,
            )))
            // The labels' frames from 32 pt to 8 pt before the end, their text inset 2 pt on each side; with a second
            // line, the title's frame ends a point above the middle and the second line's starts a point below it.
            .child(
                div()
                    .absolute()
                    .left(px(32. + LABEL_INSET))
                    .right(px(8. + LABEL_INSET))
                    .top(px(if item.subtitle.is_some() { height / 2. - 17. } else { (height - 16.) / 2. }))
                    .h(px(16.))
                    .truncate()
                    .text_size(px(12.5))
                    .line_height(px(16.))
                    .text_color(theme.primary_text)
                    .child(item.title.clone()),
            )
            .when_some(item.subtitle.clone(), |row, subtitle| {
                row.child(
                    div()
                        .absolute()
                        .left(px(32. + LABEL_INSET))
                        .right(px(8. + LABEL_INSET))
                        .top(px(height / 2. + 1.))
                        .h(px(14.))
                        .truncate()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .text_color(theme.secondary_text)
                        .child(subtitle),
                )
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered_row = Some(position);
                } else if this.hovered_row == Some(position) {
                    this.hovered_row = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PreviewEvent::Open(open.clone()))))
            .into_any_element()
    }
}

impl Render for PreviewList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _icons = crate::ui::favicons::private_scope(self.incognito);
        let theme = self.theme;
        let height = Self::row_height(&self.items);
        let rows: Vec<AnyElement> = self
            .visible
            .clone()
            .into_iter()
            .enumerate()
            .map(|(position, index)| self.row(position, index, height, cx))
            .collect();
        let empty = rows.is_empty();
        // `NSSearchField`'s magnifier, a point wider than a 12 pt symbol.
        let glass = crate::ui::symbols::symbol("magnifyingglass", 13., crate::ui::symbols::Weight::Regular);
        div()
            .id("browser.folder-preview")
            .role(Role::Dialog)
            .accessibility_id("browser.folder-preview")
            .key_context(KEY_CONTEXT)
            // The search field's Up and Down move the list's selection, not its caret.
            .capture_action(cx.listener(|this, _: &crate::ui::text_input::MoveUp, _, cx| {
                this.select(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &crate::ui::text_input::MoveDown, _, cx| {
                this.select(1, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &PreviewUp, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &PreviewDown, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|_, _: &PreviewCancel, _, cx| cx.emit(PreviewEvent::Cancel)))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.pointer_inside = *hovered;
                cx.emit(PreviewEvent::Hover(*hovered));
            }))
            .size_full()
            .relative()
            .rounded(crate::platform::popup_card_corner(px(CORNER)))
            .bg(theme.tooltip_background)
            // The border is stroked over the panel half a point in from its edge, as the AppKit panel's surface
            // strokes it, and takes no room.
            .child(
                div()
                    .absolute()
                    .top(px(0.5))
                    .left(px(0.5))
                    .right(px(0.5))
                    .bottom(px(0.5))
                    .rounded(crate::platform::popup_card_corner(px(CORNER - 0.5)))
                    .border_1()
                    .border_color(theme.tooltip_border),
            )
            .p(px(PADDING))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("browser.folder-preview.search")
                    .accessibility_id("browser.folder-preview.search")
                    // `NSSearchField`, 26 pt tall at 4 pt below the padding: a capsule with the magnifying glass
                    // before the text, filled as the dark field fills it.
                    .flex_none()
                    .h(px(SEARCH_HEIGHT - 10.))
                    .mt(px(4.))
                    .mb(px(6.))
                    .mx(px(2.))
                    .pl(px(6.))
                    .pr(px(8.))
                    .rounded_full()
                    .bg(if theme.dark { gpui::rgb(0x1b1b1b) } else { theme.command_bar_field_tint })
                    .text_size(px(13.))
                    // The caret's height, as the field editor's.
                    .line_height(px(14.5))
                    .flex()
                    .items_center()
                    .gap(px(1.))
                    .child(
                        gpui::svg()
                            .path(glass.path)
                            .flex_none()
                            .w(glass.size.width)
                            .h(glass.size.height)
                            .text_color(theme.secondary_text),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .children(crate::ui::search_clear::button(
                        "browser.folder-preview.search-clear",
                        &self.search,
                        theme.secondary_text,
                        theme.primary_text,
                        cx,
                    )),
            )
            .child(
                div()
                    .id("browser.folder-preview.list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .children(rows)
                    .when(empty, |list| {
                        list.items_center().justify_center().child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.secondary_text)
                                .font_weight(FontWeight::NORMAL)
                                .child(t("browser.folder_preview.no_matches")),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_address_names_its_host() {
        assert_eq!(host("https://Linear.app/team/issue/1").as_deref(), Some("linear.app"));
        assert_eq!(host("https://user@www.figma.com:443/file").as_deref(), Some("www.figma.com"));
        assert_eq!(host("http://[::1]:47731/").as_deref(), Some("::1"));
        assert_eq!(host("about:blank"), None);
    }

    fn item(subtitle: Option<&str>) -> PreviewItem {
        PreviewItem {
            tab: "t".to_owned(),
            url: None,
            title: "T".to_owned(),
            page_url: "https://t.example/".to_owned(),
            subtitle: subtitle.map(str::to_owned),
            opens: PreviewOpen::Tab,
        }
    }

    #[test]
    fn preview_actions_expire_with_their_inbox_or_call() {
        let mut mail = item(None);
        mail.url = Some("https://outlook.live.com/mail/0/inbox/id/a".into());
        let mut other = mail.clone();
        other.url = Some("https://outlook.live.com/mail/1/inbox/id/b".into());
        assert!(!mail.is_current(&[other]));
        let mut call = item(None);
        call.opens = PreviewOpen::NewTab("https://meet.google.com/abc-defg-hij".into());
        assert!(!call.is_current(&[]));
        assert!(!call.is_current(&[item(None)]));
        let mut ongoing = call.clone();
        ongoing.title = "Now".into();
        assert!(call.is_current(&[ongoing]));
    }

    #[test]
    fn the_list_fits_eight_rows_and_grows_for_second_lines() {
        assert_eq!(PreviewList::size_for(&[item(None)]).height, px(36. + 28. + 12.));
        assert_eq!(PreviewList::size_for(&vec![item(Some("now")); 12]).height, px(36. + 8. * 44. + 12.));
        assert_eq!(PreviewList::size_for(&[]).height, px(36. + 28. + 12.));
    }
}
