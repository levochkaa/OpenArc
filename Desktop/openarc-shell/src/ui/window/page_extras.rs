//! What the window adds around its pages, as the Mac app's `BrowserChromeModel+PageTools` and its app controller:
//! the command bar's instant answers (`crate::instant_answers`), Archive ▸ Recently Closed and New Tab's menu of
//! closed tabs, Notify Me (`crate::page_watches`) with its sheet and its checks, New Boost from Description's sheet,
//! Hide Distracting Items, and Handoff of the shown page. Sheets are AppKit's own on the Mac, as the Mac app shows
//! them; on Windows and Linux the shell draws them (`ui::page_sheets`).

use super::boosts::BoostsHost as _;
use crate::clock::Instant;
use std::{cell::RefCell, time::Duration};

use gpui::{Context, Entity, Task, Window, actions};

use super::BrowserWindow;
use crate::ui::settings::ts;
use crate::{
    instant_answers, page_watches,
    ui::command_bar::{CommandBar, CommandBarMode, OpenKind, Suggestion},
};

actions!(openarc, [WatchPage, DescribeBoost, HideDistractingItems, HighlightSelection, BackToSearchResults]);

/// Archive ▸ Recently Closed ▸ a tab, by its Archive entry: it opens again where it was, shown.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct ReopenClosedTab(pub String);

/// How many closed tabs the menus list.
const RECENTLY_CLOSED: usize = 12;
/// How long a press on New Tab is held to list the closed tabs.
const NEW_TAB_HOLD: Duration = Duration::from_millis(500);
/// How long after the command bar's own window lost the keyboard a press on New Tab still counts as what took it.
const NEW_TAB_LEFT: Duration = Duration::from_millis(300);
/// Fetched answers wait for typing to pause this long.
const ANSWER_DEBOUNCE: Duration = Duration::from_millis(250);
/// How often due watches are looked for.
const WATCH_INTERVAL: Duration = Duration::from_secs(300);

/// A private window or a tab whose page lives in another window offers no activity.
fn offers_activity(spaceless: bool, loaded: bool, web: bool) -> bool {
    !spaceless && loaded && web
}

#[derive(Default)]
pub(super) struct PageExtrasState {
    answer_task: Option<Task<()>>,
    /// The text the shown answer answers: a later answer of the same kind stays only while the text extends it.
    answer_text: Option<String>,
    /// The latest closed tabs as the menus list them (entry id and title), for the Archive's revision they were read
    /// at.
    recently_closed: RefCell<Option<(u64, Vec<(String, String)>)>>,
    /// The page the window last offered through Handoff, and whether it was the key window then.
    handoff: Option<(Option<(String, String, String)>, bool)>,
    /// A press on New Tab held long enough lists the closed tabs instead of opening the command bar.
    new_tab_hold: Option<Task<()>>,
    new_tab_held: bool,
    /// New Tab is held down while its own command bar is open: the release closes the bar, not the press.
    new_tab_closes: bool,
    /// When New Tab's command bar last closed because its own window lost the keyboard.
    new_tab_left: Option<Instant>,
    /// Where a press on the address row began, until it moves far enough to drag the page's link.
    link_drag: Option<gpui::Point<gpui::Pixels>>,
}

impl BrowserWindow {
    /// Once for the app, with its first window: links from other apps, pages other devices hand over and Notify Me's
    /// clicked notifications open as [`open_link_from_elsewhere`] says, and the due watches are checked while the
    /// shell runs.
    pub(super) fn start_page_extras(cx: &mut gpui::App) {
        static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let (sender, receiver) = async_channel::unbounded::<String>();
        openarc_native::page_tools::handle_links(move |url| {
            let _ = sender.try_send(url);
        });
        cx.spawn(async move |cx| {
            while let Ok(url) = receiver.recv().await {
                cx.update(|cx| open_link_from_elsewhere(url, cx));
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            loop {
                for watch in page_watches::due() {
                    let checked = watch.clone();
                    if let Some(message) =
                        cx.background_executor().spawn(async move { page_watches::check(&checked) }).await
                    {
                        cx.update(|cx| notify_watch(&watch, &message, cx));
                    }
                }
                cx.background_executor().timer(WATCH_INTERVAL).await;
            }
        })
        .detach();
    }

    /// Show the incoming tab even when an empty window opened with its command bar up.
    fn open_link_in_new_tab(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_command_bar(cx);
        self.session.open_tab(url);
        self.show_current_tab(window, cx);
        self.focus_page(window, cx);
        self.schedule_save(cx);
    }

    /// A Meet link from another app (`openarc_core::meet`): the shown Space's tab of the same meeting is selected,
    /// else its Meet tab in no call loads the link, else the link opens as a new tab of the Space. False for other
    /// links.
    pub(super) fn open_meet_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let space = self.session.selected_space().id.clone();
        let tabs = self.session.space_tabs(&space);
        let described = tabs
            .iter()
            .map(|id| openarc_core::meet::CoreMeetTab {
                url: self.session.tab(id).map(|tab| tab.url().to_owned()).unwrap_or_default(),
                in_call: self.tab_media.capturing(id),
            })
            .collect();
        match openarc_core::meet::meet_link_target(url.to_owned(), described) {
            None => return false,
            Some(openarc_core::meet::CoreMeetLinkTarget::Select { index }) => {
                let Some(tab) = tabs.get(index as usize) else { return false };
                self.select_tab(tab, window, cx);
            }
            Some(openarc_core::meet::CoreMeetLinkTarget::Load { index }) => {
                let Some(tab) = tabs.get(index as usize) else { return false };
                self.select_tab(tab, window, cx);
                self.navigate_tab(tab, url, window, cx);
                self.schedule_save(cx);
            }
            Some(openarc_core::meet::CoreMeetLinkTarget::NewTab) => self.open_link_in_new_tab(url, window, cx),
        }
        self.focus_page(window, cx);
        true
    }

    /// The title of a tab's Space when it is not the Space shown, which the tab's command bar row names where others
    /// say Switch to Tab (`BrowserCommandSuggestion.spaceTitle`).
    pub(super) fn other_space_title(&self, tab: &crate::session::Tab) -> Option<String> {
        let space = tab.space_id();
        if space == self.session.selected_space().id {
            return None;
        }
        self.session.spaces().iter().find(|candidate| candidate.id == space).map(|space| space.title.clone())
    }

    // MARK: Instant answers

    /// Sums and conversions answer at once; fetched answers once typing pauses, keeping the last one of the same
    /// kind until the next arrives while the text extends what it answered, as the Mac app's `updateInstantAnswer`.
    pub(super) fn update_instant_answer(&mut self, bar: &Entity<CommandBar>, query: &str, cx: &mut Context<Self>) {
        self.page_extras.answer_task = None;
        let text = query.trim().to_owned();
        // The address the bar opened with, unedited, asks nothing.
        let unedited = match &bar.read(cx).mode {
            CommandBarMode::Location(tab) => self.session.tab(tab).is_some_and(|tab| tab.url() == text),
            CommandBarMode::NewTab => false,
        };
        if text.is_empty() || unedited {
            self.set_instant_answer(bar, None, cx);
            return;
        }
        let plan = instant_answers::plan(
            &text,
            crate::ui::settings::prefs::instant_answers_enabled(),
            crate::ui::settings::prefs::search_suggestions_enabled(self.is_incognito()),
        );
        let kind = match plan {
            instant_answers::Plan::None => {
                self.set_instant_answer(bar, None, cx);
                return;
            }
            instant_answers::Plan::Local(local) => {
                self.set_instant_answer(bar, Some(local), cx);
                self.page_extras.answer_text = Some(text);
                return;
            }
            instant_answers::Plan::Fetch(kind) => kind,
        };
        // An answer of another kind would answer other text, and so would one for text this text does not extend: it
        // goes at once rather than stand under the new text until the new answer comes.
        let extends = self
            .page_extras
            .answer_text
            .as_ref()
            .is_some_and(|answered| openarc_core::instant_answers::continues_query(answered.clone(), text.clone()));
        if bar.read(cx).answer().is_some_and(|answer| answer.kind != kind || !extends) {
            self.set_instant_answer(bar, None, cx);
        }
        let bar = bar.downgrade();
        self.page_extras.answer_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ANSWER_DEBOUNCE).await;
            let asked = text.clone();
            let answer = cx.background_executor().spawn(async move { instant_answers::fetch(&asked) }).await;
            let picture = answer.as_ref().and_then(|answer| answer.picture.clone());
            let shown = this
                .update(cx, |this, cx| {
                    let Some(bar) = bar.upgrade() else { return false };
                    if this.command_bar.as_ref().is_none_or(|open| open.bar != bar) || bar.read(cx).query(cx) != text {
                        return false;
                    }
                    let answered_text = answer.as_ref().map(|_| text.clone());
                    this.set_instant_answer(&bar, answer, cx);
                    this.page_extras.answer_text = answered_text;
                    true
                })
                .unwrap_or(false);
            let Some(url) = picture.filter(|_| shown) else { return };
            let fetched = url.clone();
            let Some(image) =
                cx.background_executor().spawn(async move { instant_answers::fetch_picture(&fetched) }).await
            else {
                return;
            };
            if let Some(bar) = bar.upgrade() {
                bar.update(cx, |bar, cx| bar.set_answer_picture(&url, image, cx));
            }
        }));
    }

    fn set_instant_answer(
        &mut self,
        bar: &Entity<CommandBar>,
        answer: Option<instant_answers::InstantAnswer>,
        cx: &mut Context<Self>,
    ) {
        if answer.is_none() {
            self.page_extras.answer_text = None;
        }
        bar.update(cx, |bar, cx| bar.set_answer(answer, cx));
        self.fit_command_bar_popup(cx);
    }

    /// A click on an answer that opens: its page, or a search for the typed text.
    pub(super) fn open_instant_answer(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.command_bar else { return };
        let query = open.bar.read(cx).query(cx);
        let suggestion = match url {
            Some(url) => Suggestion::Open { title: url.clone(), url, kind: OpenKind::Url, detail: None },
            None => {
                let Some(resolution) = self.session.resolve(&query) else { return };
                Suggestion::Open {
                    url: resolution.resolved_url,
                    title: resolution.display_text,
                    kind: OpenKind::Search,
                    detail: None,
                }
            }
        };
        self.confirm_suggestion(suggestion, window, cx);
    }

    // MARK: Recently Closed

    /// The latest closed tabs, newest first, from the Archive: entry id and title (its address without one).
    pub(super) fn recently_closed(&self) -> Vec<(String, String)> {
        let revision = self.library.archive_revision;
        if let Some((read_at, entries)) = self.page_extras.recently_closed.borrow().as_ref()
            && *read_at == revision
        {
            return entries.clone();
        }
        let entries: Vec<(String, String)> =
            self.storage
                .as_ref()
                .map(|storage| storage.archived("", RECENTLY_CLOSED))
                .unwrap_or_default()
                .into_iter()
                .map(|entry| {
                    let url = entry.tab.url_string.clone();
                    let title = entry.title.clone().filter(|title| !title.is_empty()).unwrap_or_else(|| {
                        openarc_core::search::text::page_address(url.clone()).unwrap_or(url.clone())
                    });
                    (entry.id, title)
                })
                .collect();
        *self.page_extras.recently_closed.borrow_mut() = Some((revision, entries.clone()));
        entries
    }

    /// Opens a closed tab again where it was, and shows it.
    pub(super) fn reopen_closed_tab(&mut self, action: &ReopenClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(storage) = self.storage.clone() else { return };
        let entry = match storage.core_store() {
            Some(store) => store.load_archive_entry(action.0.clone()).ok().flatten(),
            None => storage.archived("", 200).into_iter().find(|entry| entry.id == action.0),
        };
        let Some(entry) = entry else { return };
        if let Some(group) = &entry.group {
            self.restore_container(group, Some(&entry.id), window, cx);
            return;
        }
        let result =
            self.session.restore_persisted(&*storage, &entry.id, |draft| draft.restore_archived_tab(&entry.tab));
        super::windows::archive_edited(cx);
        let tab = match result {
            Ok(Some(tab)) => tab,
            Ok(None) => return,
            Err(error) => {
                log::error!("reopening the closed tab failed: {error:#}");
                return;
            }
        };
        self.select_tab(&tab, window, cx);
        self.schedule_save(cx);
        self.note_restored_tab(tab, cx);
    }

    /// New Tab's menu, and a long press on it: the latest closed tabs under their heading.
    pub(super) fn show_recently_closed_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let entries = self.recently_closed();
        let mut items = vec![MenuItem::header(ts("browser.menu.recently_closed"))];
        if entries.is_empty() {
            items.push(MenuItem::new(ts("browser.menu.recently_closed_empty"), false));
        } else {
            items.extend(entries.iter().map(|(_, title)| MenuItem::new(title.clone(), true).symbol("globe")));
        }
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            let Some((id, _)) = chosen.checked_sub(1).and_then(|index| entries.get(index).cloned()) else { return };
            this.update_in(cx, |this, window, cx| this.reopen_closed_tab(&ReopenClosedTab(id), window, cx)).ok();
        })
        .detach();
    }

    /// A press on New Tab began: held for half a second, it shows the closed tabs.
    pub(super) fn hold_new_tab(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page_extras.new_tab_held = false;
        if self.opens_new_tab() {
            self.page_extras.new_tab_closes = true;
            return;
        }
        // The press took the keyboard from the bar's window, which closed it: the click must not open it again.
        if self.page_extras.new_tab_left.take().is_some_and(|left| left.elapsed() < NEW_TAB_LEFT) {
            self.page_extras.new_tab_held = true;
            return;
        }
        self.page_extras.new_tab_hold = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(NEW_TAB_HOLD).await;
            this.update_in(cx, |this, window, cx| {
                this.page_extras.new_tab_hold = None;
                this.page_extras.new_tab_held = true;
                this.show_recently_closed_menu(position, window, cx);
            })
            .ok();
        }));
    }

    /// The press on New Tab ended before it was held long enough.
    pub(super) fn release_new_tab(&mut self) {
        self.page_extras.new_tab_hold = None;
        self.page_extras.new_tab_closes = false;
    }

    /// Whether the press that asks the command bar to close, as one outside it does, is on New Tab: closed by it, the
    /// bar would open again with the click.
    pub(super) fn new_tab_closes_bar(&self) -> bool {
        self.page_extras.new_tab_closes
    }

    pub(super) fn note_new_tab_left(&mut self) {
        self.page_extras.new_tab_left = Some(Instant::now());
    }

    /// Whether the press on New Tab already did its work: a long one showed the menu, or it closed the command bar.
    pub(super) fn take_new_tab_long_press(&mut self) -> bool {
        std::mem::take(&mut self.page_extras.new_tab_held)
    }

    // MARK: Page tools

    /// The shown page is on the web, where the page tools work.
    pub(super) fn shown_page_is_web(&self) -> bool {
        self.session.shown_tab().is_some_and(|tab| {
            let url = tab.url().to_ascii_lowercase();
            url.starts_with("http://") || url.starts_with("https://")
        })
    }

    /// Notify Me works on a web page.
    pub(super) fn can_watch_page(&self) -> bool {
        self.shown_page_is_web()
    }

    /// Notify Me: asks what to look for on the page and how often, or shows its watch with Stop Notifying.
    fn watch_page(&mut self, _: &WatchPage, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_watch_page() {
            return;
        }
        let Some(tab) = self.session.shown_tab() else { return };
        let (url, title) = (tab.url().to_owned(), tab.display_title());
        show_watch_sheet(url, title, window, cx);
    }

    /// New Boost from Description works where Edit Boost does.
    pub(super) fn can_describe_boost(&self) -> bool {
        self.current_boost_host().is_some()
    }

    fn describe_boost(&mut self, _: &DescribeBoost, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.current_boost_host().filter(|_| self.can_describe_boost()) else { return };
        let private = self.is_incognito();
        show_boost_description_sheet(&host, private, window, cx);
    }

    // MARK: Handoff

    /// Offers the shown web page to the person's other devices, as the key window does in the Mac app; called as
    /// the window draws, it tells the system only of changes.
    pub(super) fn update_handoff(&mut self, window: &Window) {
        let page = self
            .session
            .shown_tab()
            .filter(|tab| {
                offers_activity(self.is_spaceless(), self.pages.contains_key(tab.id()), self.shown_page_is_web())
            })
            .map(|tab| (tab.url().to_owned(), tab.display_title(), tab.id().to_owned()));
        let state = (page, window.is_window_active());
        if self.page_extras.handoff.as_ref() == Some(&state) {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::page_tools::set_activity(
                    view,
                    state.0.as_ref().map(|(url, title, tab)| (url.as_str(), title.as_str(), tab.as_str())),
                )
            };
        }
        self.page_extras.handoff = Some(state);
    }

    // MARK: Dragging the page's link

    /// Dragging the address out of the address row hands out the page's link, with its title, as to Messages or the
    /// desktop (macOS); a click still opens the command bar.
    pub(super) fn page_link_drag(row: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        use gpui::{InteractiveElement as _, MouseButton};
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &gpui::MouseDownEvent, _, _| this.page_extras.link_drag = Some(event.position)),
        )
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.page_extras.link_drag = None))
        .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, _| {
            let Some(origin) = this.page_extras.link_drag else { return };
            if event.pressed_button != Some(MouseButton::Left) {
                this.page_extras.link_drag = None;
                return;
            }
            let moved = event.position - origin;
            if f32::from(moved.x).hypot(f32::from(moved.y)) < 4. {
                return;
            }
            this.page_extras.link_drag = None;
            this.begin_page_link_drag(window);
        }))
    }

    fn begin_page_link_drag(&self, window: &Window) {
        if !self.shown_page_is_web() {
            return;
        }
        let Some(tab) = self.session.shown_tab() else { return };
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            let icon = if self.is_incognito() { None } else { crate::ui::favicons::icon_data(tab.url()) };
            // SAFETY: the window's own view, on the main thread, while the pointer's drag is handled.
            unsafe {
                openarc_native::page_tools::begin_link_drag(view, tab.url(), &tab.display_title(), icon.as_deref())
            };
        }
        #[cfg(not(target_os = "macos"))]
        window.start_link_drag(tab.url());
    }

    // MARK: Highlights

    /// Highlight Selection works on a web page outside an incognito window.
    pub(super) fn can_highlight_selection(&self) -> bool {
        use super::page_tools::PageToolsHost as _;
        self.can_use_page_tools() && !self.is_incognito()
    }

    /// Edit ▸ Highlight Selection: marks the selected text, keeps it for the next visit and adds it to the page's
    /// note under a link to the page, as the Mac app's `highlightSelection`.
    fn highlight_selection(&mut self, _: &HighlightSelection, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_highlight_selection() {
            return;
        }
        let Some(page) = self.shown_page() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        let (url, tab_title) = (tab.url().to_owned(), tab.display_title());
        let (sender, receiver) = async_channel::bounded::<Option<String>>(1);
        self.engine.evaluate(
            page,
            &super::page_tools::call("window.__openArcMacTools.highlightSelection()", false),
            Box::new(move |answer| {
                sender.try_send(answer).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = receiver.recv().await.ok().flatten();
            this.update(cx, |this, cx| this.record_highlight(answer.as_deref(), &url, &tab_title, cx)).ok();
        })
        .detach();
    }

    /// The page's answer to Highlight Selection: the text and the page's title as JSON, or nothing selected.
    fn record_highlight(&mut self, answer: Option<&str>, url: &str, tab_title: &str, cx: &mut Context<Self>) {
        use crate::ui::settings::strings::{t, tf};
        // The script answers a string, which the engine hands back as JSON.
        let answer = answer.and_then(|answer| serde_json::from_str::<String>(answer).ok().or(Some(answer.to_owned())));
        let selection = answer
            .and_then(|answer| serde_json::from_str::<serde_json::Value>(&answer).ok())
            .and_then(|value| Some((value.get("text")?.as_str()?.to_owned(), value.get("title")?.as_str()?.to_owned())))
            .filter(|(text, _)| !text.is_empty());
        let Some((text, title)) = selection else {
            self.show_page_tool_note(t("browser.highlight.no_selection"), cx);
            return;
        };
        let title = if title.is_empty() { tab_title.to_owned() } else { title };
        let stored = openarc_native::defaults_data(super::page_tools::PAGE_HIGHLIGHTS).unwrap_or_default();
        let note_id = openarc_core::page_highlights::note_id(stored.clone().into(), url.to_owned());
        let quote = text.split('\n').map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n");
        let existing = note_id.as_deref().and_then(|id| self.notes.note(id)).map(|note| note.markdown.clone());
        let note_id = match (note_id, existing) {
            (Some(id), Some(markdown)) => {
                self.notes.update(&id, None, Some(&format!("{markdown}\n\n{quote}")), Default::default());
                id
            }
            _ => {
                let Some(note) = self.notes.create() else {
                    self.show_page_tool_note(crate::ui::settings::t("browser.toast.note_failed"), cx);
                    return;
                };
                let link = format!("[{}]({url})", title.replace(']', ")"));
                self.notes.update(&note.id, Some(&title), Some(&format!("{link}\n\n{quote}")), Default::default());
                note.id
            }
        };
        let stored = openarc_core::page_highlights::add(stored.into(), text, url.to_owned(), Some(note_id));
        openarc_native::set_defaults_data(super::page_tools::PAGE_HIGHLIGHTS, Some(&stored.0));
        self.show_page_tool_note(tf("browser.highlight.added", &[&title]), cx);
    }

    // MARK: Back to Search Results

    /// Archive ▸ Back to Search Results: back to the latest search engine results page in the tab's history, through
    /// the engine's DevTools; a note says when there is none.
    fn back_to_search_results(&mut self, _: &BackToSearchResults, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::settings::strings::t;
        let Some(page) = self.shown_page() else { return };
        if !self.session.shown_tab().is_some_and(|tab| tab.can_go_back) {
            return;
        }
        let engine = self.engine.clone();
        let (sender, receiver) = async_channel::bounded::<Option<String>>(1);
        engine.devtools(
            page,
            "Page.getNavigationHistory",
            "{}",
            Box::new(move |answer| {
                sender.try_send(answer).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let history = receiver.recv().await.ok().flatten();
            let entry = history.as_deref().and_then(latest_results_page);
            match entry {
                Some(id) => engine.devtools(
                    page,
                    "Page.navigateToHistoryEntry",
                    &format!("{{\"entryId\":{id}}}"),
                    Box::new(|_| {}),
                ),
                None => {
                    this.update(cx, |this, cx| this.show_page_tool_note(t("browser.back_to_search_results.none"), cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    /// The actions of this file, on the window's root.
    pub(super) fn page_extra_actions(
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::InteractiveElement as _;
        root.on_action(cx.listener(Self::watch_page))
            .on_action(cx.listener(Self::describe_boost))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::highlight_selection))
            .on_action(cx.listener(Self::back_to_search_results))
            .on_action(
                cx.listener(|this, _: &HideDistractingItems, window, cx| this.hide_distracting_items(window, cx)),
            )
    }
}

/// Notify Me's sheet over `window` for the page at `url`: what to look for and how often, or its watch with Stop
/// Notifying; `T`'s view draws again once it is answered.
pub(crate) fn show_watch_sheet<T: 'static>(url: String, title: String, window: &mut Window, cx: &mut Context<T>) {
    use crate::page_watches::{Frequency, PageWatch};
    use openarc_native::page_tools::WatchSheetAnswer;
    let existing = page_watches::watch_for(&url);
    let minute = existing.as_ref().map_or_else(|| page_watches::minute_of_day_now() + 1, |watch| watch.daily_minute);
    let frequency = existing
        .as_ref()
        .and_then(|watch| Frequency::ALL.iter().position(|frequency| *frequency == watch.frequency))
        .unwrap_or(2);
    let condition = existing.as_ref().map(|watch| watch.condition.clone()).unwrap_or_default();
    let had_watch = existing.is_some();
    let browser = cx.entity().downgrade();
    let answered = move |answer: WatchSheetAnswer, cx: &mut gpui::App| {
        match answer {
            WatchSheetAnswer::Cancel => {}
            WatchSheetAnswer::Stop => {
                if let Some(existing) = &existing {
                    page_watches::remove(&existing.id);
                }
            }
            WatchSheetAnswer::Save { condition, frequency, minute } => {
                let watch = PageWatch {
                    id: existing.as_ref().map_or_else(new_watch_id, |watch| watch.id.clone()),
                    url: url.clone(),
                    title: if title.is_empty() { url.clone() } else { title.clone() },
                    condition,
                    frequency: Frequency::ALL.get(frequency).copied().unwrap_or(Frequency::Daily),
                    daily_minute: i64::from(minute),
                    created_at: existing.as_ref().map_or_else(page_watches::now, |watch| watch.created_at),
                    last_checked: existing.as_ref().and_then(|watch| watch.last_checked),
                    last_text: existing.as_ref().and_then(|watch| watch.last_text.clone()),
                    last_notified: existing.as_ref().and_then(|watch| watch.last_notified),
                };
                let first = watch.last_text.is_none();
                page_watches::save(watch.clone());
                // Asks for notifications now, while the person is here, and reads the page as it is today.
                openarc_native::page_tools::request_notifications();
                if first {
                    cx.background_executor()
                        .spawn(async move {
                            page_watches::check(&watch);
                        })
                        .detach();
                }
            }
        }
        browser.update(cx, |_, cx| cx.notify()).ok();
    };
    let intelligence = crate::intelligence::is_available();
    #[cfg(target_os = "macos")]
    {
        let Some(view) = crate::platform::native_view(window) else { return };
        let mut async_cx = window.to_async(cx);
        let mut answered = Some(answered);
        // SAFETY: the window's own view, on the main thread.
        unsafe {
            openarc_native::page_tools::watch_sheet(
                view,
                &condition,
                frequency,
                (minute % (24 * 60)) as i32,
                had_watch,
                intelligence,
                move |answer| {
                    if let Some(answered) = answered.take() {
                        async_cx.update(|_, cx| answered(answer, cx)).ok();
                    }
                },
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    crate::ui::page_sheets::watch_sheet(
        window,
        condition,
        frequency,
        (minute % (24 * 60)) as i32,
        had_watch,
        intelligence,
        answered,
        cx,
    );
}

/// New Boost from Description's sheet over `window` for the site `host`: Create has the model write the Boost from
/// the request and the shown page's outline while the sheet shows it working, then the Boost goes into the page's
/// Boost and its editor opens (`BrowserBoostDescriptionSheet`). Without the model the sheet says why and Create stays
/// unavailable.
pub(crate) fn show_boost_description_sheet<T: super::boosts::BoostsHost>(
    host: &str,
    private: bool,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    use crate::intelligence;
    // An incognito window sends its page's outline to no model off this computer.
    let unavailable = if private && !intelligence::stays_on_device() {
        Some(crate::ui::settings::strings::t("browser.max.chatgpt.incognito"))
    } else {
        (!intelligence::is_available()).then(|| {
            intelligence::unavailable_message()
                .unwrap_or_else(|| crate::ui::settings::strings::t("browser.max.unavailable.not_eligible"))
        })
    };
    let entity = cx.entity().downgrade();
    let async_cx = window.to_async(cx);
    let site = host.to_owned();
    // `finish` answers the sheet's Create: `None` closes it, an error shows there; false once the sheet closed.
    let create = move |request: String, finish: Box<dyn FnOnce(Option<String>) -> bool>| {
        let (entity, site) = (entity.clone(), site.clone());
        async_cx
            .spawn(async move |cx| {
                // The page's outline names what is there, as the Mac app reads it.
                let (sender, receiver) = async_channel::bounded(1);
                let asked = entity.update(cx, |this, _| {
                    let shown = this.boost_shown();
                    let script = intelligence::boost_outline_script();
                    match (shown, script) {
                        (Some((_, page, _)), Some(script)) => {
                            this.boosts_engine().evaluate(
                                page,
                                &script,
                                Box::new(move |answer| {
                                    let _ = sender.try_send(answer);
                                }),
                            );
                            true
                        }
                        _ => false,
                    }
                });
                let outline = if asked.unwrap_or(false) { receiver.recv().await.ok().flatten() } else { None };
                match intelligence::write_boost(&request, &site, outline).await {
                    Ok(written) => {
                        if finish(None) {
                            cx.update(|window, cx| {
                                entity.update(cx, |this, cx| this.add_written_boost(&written, window, cx)).ok();
                            })
                            .ok();
                        }
                    }
                    Err(error) => {
                        finish(Some(error.unwrap_or_else(intelligence::failure_message)));
                    }
                }
            })
            .detach();
    };
    #[cfg(target_os = "macos")]
    if let Some(view) = crate::platform::native_view(window) {
        let create = move |request: String, sheet: openarc_native::page_tools::BoostSheetRequest| {
            create(request, Box::new(move |error: Option<String>| sheet.finish(error.as_deref())));
        };
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::page_tools::boost_description_sheet(view, host, unavailable.as_deref(), create) };
    }
    #[cfg(not(target_os = "macos"))]
    crate::ui::page_sheets::boost_description_sheet(
        window,
        host,
        unavailable,
        move |request: String, sheet: crate::ui::page_sheets::BoostSheetRequest| {
            create(request, Box::new(move |error: Option<String>| sheet.finish(error.as_deref())));
        },
        cx,
    );
}

/// Tells the person what Notify Me found on the watch's page: the system's notification, whose click opens the page.
pub(crate) fn notify_watch(watch: &page_watches::PageWatch, message: &str, cx: &mut gpui::App) {
    let tag = format!("page-watch-{}", watch.id);
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::page_tools::notify(&tag, &watch.title, message, &watch.url);
    }
    #[cfg(not(target_os = "macos"))]
    crate::ui::site_notifications::post_link(&tag, &watch.title, message, &watch.url, cx);
}

/// A new watch's id, as a UUID.
fn new_watch_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// The entry of the latest search engine results page before the current one in DevTools'
/// `Page.getNavigationHistory` answer.
fn latest_results_page(history: &str) -> Option<i64> {
    let history: serde_json::Value = serde_json::from_str(history).ok()?;
    let current = history.get("currentIndex")?.as_u64()? as usize;
    let entries = history.get("entries")?.as_array()?;
    entries.get(..current)?.iter().rev().find_map(|entry| {
        let url = entry.get("url")?.as_str()?;
        openarc_core::web::search_engine::results_page_search(url)?;
        entry.get("id")?.as_i64()
    })
}

/// A link from another app, a page handed over from another device or a clicked notification, as the Mac app's
/// app controller opens one: a shared Space's link adds it; a plugin's `link.opening` may drop a web link or send it
/// elsewhere; the first link rule that matches sends it to its Space or the small window; a Meet link opens in the
/// front window's shown Space (`open_meet_link`); with Settings' small window for links from other apps on, a web
/// link opens there; anything else opens as a new tab of the front window, which comes forward unless the app
/// started with `--no-activate`.
pub(crate) fn open_link_from_elsewhere(url: String, cx: &mut gpui::App) {
    route_link(url, BrowserWindow::front_window(cx), cx);
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn open_launch_link(url: String, destination: crate::instance::Destination, cx: &mut gpui::App) {
    use crate::instance::Destination;
    if destination == Destination::External {
        return open_link_from_elsewhere(url, cx);
    }
    let target = BrowserWindow::front_window(cx).filter(|handle| {
        handle.read(cx).is_ok_and(|view| match destination {
            Destination::Incognito => view.is_incognito(),
            Destination::Profile => !view.is_spaceless(),
            Destination::External => false,
        })
    });
    route_link_to(url, target, true, cx);
}

pub(super) fn route_link(url: String, target: Option<gpui::WindowHandle<BrowserWindow>>, cx: &mut gpui::App) {
    route_link_to(url, target, false, cx);
}

fn route_link_to(url: String, target: Option<gpui::WindowHandle<BrowserWindow>>, explicit: bool, cx: &mut gpui::App) {
    use crate::ui::settings::prefs::{self, key};
    use openarc_core::preferences::CoreLinkRouteDestination;
    if let Some(id) = openarc_core::share::link_id(&url) {
        if let Some(target) = target {
            target.update(cx, |view, window, cx| view.add_shared(id, None, window, cx)).ok();
        }
        return;
    }
    // Only an opted-in mail link may use the website from outside the browser. Never load a raw mailto
    // into the engine here, as the system may hand it straight back to this app.
    let mut url = if crate::protocol_handlers::is_email_link(&url) {
        if !prefs::flag(crate::protocol_handlers::EMAIL_LINKS_KEY, false) {
            return;
        }
        let Some(target) = crate::protocol_handlers::target(&url) else { return };
        target
    } else {
        url
    };
    let web = |url: &str| {
        let lower = url.to_ascii_lowercase();
        lower.starts_with("http:") || lower.starts_with("https:")
    };
    let Some(front) = target else { return };
    let Ok(view) = front.read(cx) else { return };
    if web(&url)
        && let Some(decision) = view.session.ask_opening_hook(|| crate::plugins::decide("link.opening", &url))
    {
        match (decision.kind.as_str(), decision.url) {
            ("cancel", _) => return,
            (_, Some(redirect)) => url = redirect,
            _ => {}
        }
    }
    let activate = super::windows::engine(cx).is_some_and(|(_, activate)| activate);
    if explicit {
        // An explicit window takes priority over external routing and the small window preference.
        front.update(cx, |this, window, cx| this.open_link_in_new_tab(&url, window, cx)).ok();
        bring_forward(front, activate, cx);
        return;
    }
    let spaces: Vec<String> = view.session.spaces().iter().map(|space| space.id.clone()).collect();
    let small_window = !view.is_incognito();
    let routes = crate::ui::settings::links::stored_routes();
    let rules = routes
        .iter()
        .map(|route| openarc_core::link_routing::CoreLinkRouteRule {
            kind: if route.site_match {
                openarc_core::link_routing::CoreLinkRouteMatch::Site
            } else {
                openarc_core::link_routing::CoreLinkRouteMatch::Contains
            },
            pattern: route.pattern.clone(),
        })
        .collect();
    let routed =
        openarc_core::link_routing::link_route(url.clone(), rules).and_then(|index| routes.get(index as usize));
    match routed.map(|route| &route.destination) {
        // A rule's Space that is gone, or a small window this window cannot open, leaves the link to open as usual.
        Some(CoreLinkRouteDestination::Space { space_id, .. }) if spaces.contains(space_id) => {
            super::windows::open_url_in_window_space(front, &url, space_id, cx);
            bring_forward(front, activate, cx);
            return;
        }
        Some(CoreLinkRouteDestination::LittleWindow) if small_window => {
            crate::ui::small_window::open(Some(url), cx);
            return;
        }
        _ => {}
    }
    // A Meet link opens in the shown Space, in its tab of the meeting when there is one, rather than in the small
    // window.
    if web(&url)
        && openarc_core::meet::is_meet_link(url.clone())
        && front
            .update(cx, |this, window, cx| {
                use crate::ui::settings::{prefs, t};
                if !this.open_meet_link(&url, window, cx) {
                    return false;
                }
                if !this.is_incognito() && !prefs::flag("browser.tips.meetLink", false) {
                    prefs::set_flag("browser.tips.meetLink", true);
                    this.show_action_note(
                        t("browser.toast.meet_link"),
                        t("browser.toast.meet_settings"),
                        super::page_note::NoteAction::LinkSettings,
                        cx,
                    );
                }
                true
            })
            .unwrap_or(false)
    {
        bring_forward(front, activate, cx);
        return;
    }
    if small_window && web(&url) && prefs::flag(key::LITTLE_WINDOW, true) {
        crate::ui::small_window::open(Some(url), cx);
        return;
    }
    front.update(cx, |this, window, cx| this.open_link_in_new_tab(&url, window, cx)).ok();
    bring_forward(front, activate, cx);
}

/// A page asked to open a scheme's links (`protocol_handlers`): the front window asks, and Allow keeps the site.
/// Private windows ask nothing, as their pages keep nothing.
pub(crate) fn ask_protocol_handler(
    handler: openarc_core::protocol_handlers::CoreProtocolHandler,
    title: String,
    detail: String,
    cx: &mut gpui::App,
) {
    let Some(front) = BrowserWindow::front_window(cx) else { return };
    front
        .update(cx, |this, window, cx| {
            use crate::ui::settings::strings::t;
            if this.is_incognito() || window.has_active_prompt() {
                return;
            }
            let buttons = [
                gpui::PromptButton::cancel(t("browser.protocol_handler.deny")),
                gpui::PromptButton::ok(t("browser.protocol_handler.allow")),
            ];
            let answer = window.prompt(gpui::PromptLevel::Info, &title, Some(&detail), &buttons, cx);
            cx.spawn_in(window, async move |_, _| {
                if answer.await == Ok(1) {
                    crate::protocol_handlers::allow(handler);
                }
            })
            .detach();
        })
        .ok();
}

/// The window a link opened in comes to the front with the keyboard, except after `--no-activate`.
fn bring_forward(front: gpui::WindowHandle<BrowserWindow>, activate: bool, cx: &mut gpui::App) {
    if activate {
        front.update(cx, |_, window, _| window.activate_window()).ok();
        cx.activate(true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn handoff_needs_a_live_web_page_in_a_profile_window() {
        assert!(super::offers_activity(false, true, true));
        assert!(!super::offers_activity(true, true, true));
        assert!(!super::offers_activity(false, false, true));
        assert!(!super::offers_activity(false, true, false));
    }

    #[test]
    fn back_to_search_results_finds_the_latest_results_page_behind_the_page() {
        let history = r#"{"currentIndex": 3, "entries": [
            {"id": 1, "url": "https://www.google.com/search?q=first"},
            {"id": 2, "url": "https://duckduckgo.com/?q=second"},
            {"id": 3, "url": "https://example.com/result"},
            {"id": 4, "url": "https://example.com/next"},
            {"id": 5, "url": "https://www.google.com/search?q=ahead"}]}"#;
        assert_eq!(super::latest_results_page(history), Some(2));
        assert_eq!(
            super::latest_results_page(
                r#"{"currentIndex": 0, "entries": [{"id": 1, "url": "https://www.google.com/search?q=x"}]}"#
            ),
            None
        );
        assert_eq!(
            super::latest_results_page(
                r#"{"currentIndex": 1, "entries": [{"id": 1, "url": "https://example.com/"}, {"id": 2, "url": "https://example.com/b"}]}"#
            ),
            None
        );
    }
}
