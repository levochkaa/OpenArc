//! The command bar: a text field and what it would open. The window shows it over the page: drawn after the
//! page on macOS, whose pages are composited beneath GPUI, and as a pop-up window the browser window owns where a
//! page is a child window that covers anything drawn under it (Windows, Linux).

mod site_search;

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Pixels, Role, Subscription, Window,
    actions, div, prelude::*, px, svg,
};

use openarc_core::{
    chat::ask_url,
    command_bar::{CoreCommandSuggestion, CoreCommandSuggestionKind},
    import::CoreSearchDocument,
    search::CoreSearchIndex,
    web::links::{CoreAiSearchProvider, ai_search_url},
};

use crate::ui::settings::{t, tf, ts};
use crate::{
    instant_answers::{InstantAnswer, Kind},
    session::TabId,
    ui::{
        chrome_button::{ButtonStyle, COMMAND_BAR_CLOSE_SIZE, PressEffect, chrome_button},
        favicons,
        symbols::{Weight, symbol},
        text_input::{self, TextInput, TextInputEvent},
        theme::{self, Theme},
        tooltip::{self, HasTooltips, TooltipContent, TooltipTarget},
    },
};

fn field_trailing(shows_close_button: bool) -> Pixels {
    if shows_close_button { FIELD_LEADING + COMMAND_BAR_CLOSE_SIZE + ROW_CONTENT_SPACING } else { FIELD_LEADING }
}

/// The magnifier's tooltip's anchor.
const SEARCH_MENU_ID: &str = "browser.command.search-menu";
/// The answer card's, whose hint says what a click does.
const ANSWER_ID: &str = "browser.command.instant-answer";
/// How far a press pulls the answer card in (`BrowserInstantAnswerCardView.pressedScale`).
const ANSWER_PRESSED_SCALE: f32 = 0.985;

actions!(
    command_bar,
    [
        DismissCommandBar,
        RemoveSuggestion,
        AcceptCommandBarTab,
        SelectPreviousSuggestion,
        SelectNextSuggestion,
        SelectPreviousGroup,
        SelectNextGroup,
        ConfirmWithInstantLinks
    ]
);

const KEY_CONTEXT: &str = "CommandBar";
/// The AppKit interface's `BrowserCommandBarLayout`, standard style.
const OUTER_PADDING: Pixels = px(4.);
const FIELD_HEIGHT: Pixels = px(60.);
const FIELD_LEADING: Pixels = px(22.);
const FIELD_FONT_SIZE: Pixels = px(18.);
const SYMBOL_WIDTH: Pixels = px(18.);
const ROW_CONTENT_SPACING: Pixels = px(12.);
const ROW_HEIGHT: Pixels = px(46.);
/// The widest the label before a row's arrow gets: "Switch to Tab" in the longest of the languages.
const SWITCH_LABEL_MAX: f32 = 190.;
const ROW_SPACING: Pixels = px(4.);
const ROW_PADDING: Pixels = px(13.);
/// Above and below the list of suggestions.
const LIST_INSET: Pixels = px(8.);
const CORNER_RADIUS: Pixels = px(14.);
/// The panel's shadow: its Gaussian, and how far up it falls.
const PANEL_SHADOW_BLUR: Pixels = px(40.);
const PANEL_SHADOW_RISE: Pixels = px(18.);
/// How many Gaussians away the shadow is under one level of 255: a window that ends sooner cuts it, and the cut shows
/// as a box around the panel on a white page.
const PANEL_SHADOW_REACH: f32 = 2.35;
/// The compact style, for the bar opened from an address: its field (42 pt, which the 28 pt text and the rows' 12 pt
/// above and below raise to 52), its text and its symbol.
const COMPACT_FIELD_HEIGHT: Pixels = px(52.);
const COMPACT_FONT_SIZE: Pixels = px(15.);
const COMPACT_SYMBOL_SIZE: f32 = 13.;
/// The compact bar's width: its text's and this much more, at least twice the narrowest sidebar (or the sidebar's
/// width) and at most half the window, 12 pt from the window's edge.
const COMPACT_TEXT_ALLOWANCE: Pixels = px(104.);
const COMPACT_MAXIMUM_WINDOW_FRACTION: f32 = 0.5;
const COMPACT_VIEWPORT_PADDING: Pixels = px(12.);
/// The least width of the command bar opened from a tab along the window's top.
const TAB_MINIMUM_WIDTH: Pixels = px(440.);
/// The instant answer's card above the list (`BrowserInstantAnswerCardView`), and the gap above it.
const ANSWER_HEIGHT: Pixels = px(66.);
const ANSWER_TOP_GAP: Pixels = px(8.);
/// At most this many rows show; the list scrolls past them.
pub const MAXIMUM_VISIBLE_SUGGESTIONS: usize = 5;

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", DismissCommandBar, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", AcceptCommandBarTab, Some(KEY_CONTEXT)),
        // Use the modifiers of the keystroke itself. A posted key may arrive
        // without a separate change of the window's modifier state.
        KeyBinding::new("shift-backspace", RemoveSuggestion, Some("CommandBar > TextInput")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("shift-delete", RemoveSuggestion, Some("CommandBar > TextInput")),
        // Shift-Return on a search opens its top results (Instant Links).
        KeyBinding::new("shift-enter", ConfirmWithInstantLinks, Some(KEY_CONTEXT)),
        KeyBinding::new("up", SelectPreviousSuggestion, Some(KEY_CONTEXT)),
        KeyBinding::new("down", SelectNextSuggestion, Some(KEY_CONTEXT)),
        // Command-Up and Command-Down: between pages, searches and commands.
        KeyBinding::new(
            super::keys(format!("{}-up", super::primary_modifier())),
            SelectPreviousGroup,
            Some(KEY_CONTEXT),
        ),
        KeyBinding::new(super::keys(format!("{}-down", super::primary_modifier())), SelectNextGroup, Some(KEY_CONTEXT)),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommandBarMode {
    NewTab,
    /// Replaces this tab's page.
    Location(TabId),
}

/// What a row that opens a page is, as the Mac app's `BrowserCommandSuggestion.Kind` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenKind {
    /// A typed or suggested address.
    Url,
    /// A built-in suggestion. Its row never requests a site icon.
    KnownAddress,
    /// A command that opens an internal page or a new document.
    ActionUrl,
    /// A visited page, or a tab open on the account's phones.
    History,
    Bookmark,
    /// The typed text searched with the search engine.
    Search,
    /// One of the search engine's suggestions for the typed text.
    SearchSuggestion,
    /// A provider question opens its own URL on confirmation, never through Instant Links.
    AiSearch(CoreAiSearchProvider),
}

impl OpenKind {
    /// The kind's name as the Mac app gives it, in a row's accessibility identifier and to agents.
    pub fn name(self) -> &'static str {
        match self {
            Self::Url | Self::KnownAddress | Self::ActionUrl => "url",
            Self::History => "history",
            Self::Bookmark => "bookmark",
            Self::Search => "search",
            Self::SearchSuggestion => "googleSuggestion",
            Self::AiSearch(_) => "aiSearch",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::History => "clock",
            Self::AiSearch(provider) => match provider {
                CoreAiSearchProvider::ChatGpt => "drawn.ask-chatgpt",
                CoreAiSearchProvider::Claude => "drawn.ask-claude",
                CoreAiSearchProvider::Gemini => "drawn.ask-gemini",
                CoreAiSearchProvider::Perplexity => "drawn.ask-perplexity",
                CoreAiSearchProvider::DeepSeek => "drawn.ask-deepseek",
                // These providers currently appear only in the mobile picker.
                CoreAiSearchProvider::GoogleAi
                | CoreAiSearchProvider::DuckAi
                | CoreAiSearchProvider::Brave
                | CoreAiSearchProvider::Kagi => "magnifyingglass",
            },
            Self::Bookmark => "star",
            Self::Search | Self::SearchSuggestion => "magnifyingglass",
            Self::Url | Self::ActionUrl | Self::KnownAddress => "globe",
        }
    }

    pub fn is_search(self) -> bool {
        matches!(self, Self::Search | Self::SearchSuggestion)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    Open {
        url: String,
        title: String,
        kind: OpenKind,
        /// A bookmark's or a visited page's address, or an internal page's, after its title.
        detail: Option<String>,
    },
    SwitchToTab {
        tab: TabId,
        title: String,
        url: String,
        /// The tab's Space, for a tab of another Space than the one shown: it names it where others say Switch to Tab.
        space: Option<String>,
    },
    /// A note whose title or text match: its title, and a line of its text around the match.
    Note { note: String, title: String, detail: Option<String> },
    /// A command on a tile with its symbol: a plugin's (`crate::plugins`), its title and the plugin's after a dash,
    /// or the app's own (an empty `plugin`, its ID as `command`) with its shortcut on a badge at the row's end.
    Command { plugin: String, command: String, title: String, detail: String, symbol: String, shortcut: Option<String> },
    /// An action on a thing by name (Go to a Space, Pin to a folder, Undo the named step…), on a tile with its
    /// symbol, as the Rust core's `command_actions` finds it.
    Named { action: openarc_core::command_actions::CoreNamedAction, symbol: &'static str, shortcut: Option<String> },
    /// Ask in Chat: a new chat that starts with the typed text, once the person signed in to the chat.
    Ask { prompt: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommandBarEvent {
    QueryChanged(String),
    Confirmed(Suggestion),
    /// Shift-Return: a search goes through Instant Links where it can, anything else as with Return.
    ConfirmedWithInstantLinks(Suggestion),
    /// A click on an answer that opens a page: its own, or a search for the typed text.
    OpenAnswer(Option<String>),
    /// Shift-Delete or a row's × took a visited page out of the list: the history's suggestions leave it out too.
    RemovedSuggestion(Suggestion),
    Dismissed,
}

/// A settings or second browser window can read the owner while drawing. GPUI's
/// `subscribe_in` then routes events to that last reader. Keep the window that opened
/// this bar so a confirmed tab attaches its native page to the correct parent.
pub(super) fn subscribe<T: 'static>(
    bar: &Entity<CommandBar>,
    window: &Window,
    cx: &mut Context<T>,
    mut on_event: impl FnMut(&mut T, &Entity<CommandBar>, &CommandBarEvent, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    let owner = window.window_handle();
    let subscriber = cx.weak_entity();
    App::subscribe(cx, bar, move |bar, event, cx| {
        owner
            .update(cx, |_, window, cx| {
                subscriber.update(cx, |this, cx| on_event(this, &bar, event, window, cx)).ok();
            })
            .ok();
    })
}

/// The open tabs' index while the bar is open, built again only when a tab's title, address or place changed.
#[derive(Default)]
pub(super) struct TabSearch {
    index: Option<CoreSearchIndex>,
}

impl TabSearch {
    /// The places in `tabs` of those matching typed text, best first.
    pub(super) fn search(&mut self, tabs: Vec<CoreSearchDocument>, query: &str, maximum: u32) -> Vec<u32> {
        let index = match self.index.take() {
            Some(index) if index.documents() == tabs.as_slice() => index,
            _ => CoreSearchIndex::build(tabs),
        };
        self.index.insert(index).search(query.to_owned(), maximum, 0., None)
    }
}

pub struct CommandBar {
    pub mode: CommandBarMode,
    input: Entity<TextInput>,
    site: site_search::SiteSearch,
    suggestions: Vec<Suggestion>,
    selected: usize,
    /// The panel's width, which the window sets from the room it has.
    pub width: Pixels,
    /// Whether the panel fills a pop-up window of its own, which gives it its shape.
    pub in_popup: bool,
    /// Whether that window is clear around the panel, which then draws its own corners and border: Windows rounds a
    /// window's corners less than the panel's.
    pub clear_popup: bool,
    /// Whether its pop-up window lost the keyboard, which dismisses it.
    pub left: bool,
    #[cfg(target_os = "linux")]
    clipped_size: Option<(gpui::Size<Pixels>, f32)>,
    /// The standalone launcher and small window search have an explicit close button.
    pub(super) shows_close_button: bool,
    /// Page icons can consult the shared profile or send a page's address to the icon service.
    pub(super) show_page_icons: bool,
    /// Opened from an address, in its place: a smaller field and text (AppKit's compact style).
    pub compact: bool,
    theme: Theme,
    /// Only a browser window supplies a Space tint. A small window uses the plain selection.
    pub selection: Option<gpui::Rgba>,
    /// The answer to the typed text above the list, its picture once fetched, and whether a click just copied it.
    answer: Option<InstantAnswer>,
    answer_picture: Option<std::sync::Arc<gpui::RenderImage>>,
    answer_copied: Option<gpui::Task<()>>,
    /// The pointer holding the card down: it draws in about its middle, as the AppKit card's press scales it.
    answer_press: crate::ui::motion::Animated,
    /// Up from the first row (or Up or Down with no rows) selects the answer, which Return then copies or opens, as
    /// AppKit's `isInstantAnswerSelected`; no row shows selected meanwhile.
    answer_selected: bool,
    /// The magnifier opens the search engines and the latest searches (the browser window's bar, not the small
    /// window's), and whether those searches are listed (not in an incognito window).
    pub search_menu: bool,
    pub(super) history: Option<favicons::CommandHistory>,
    pub(super) tab_search: std::cell::RefCell<TabSearch>,
    /// The profile's bookmarks as typed text searches them, kept while the bar is open.
    pub(super) bookmarks: std::cell::RefCell<crate::bookmarks::TypedBookmarks>,
    /// Where the magnifier was drawn, in the window, for its menu.
    magnifier_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
    /// The pointer's press showed the menu, so the click it ends in shows none.
    menu_pressed: bool,
    /// The magnifier's tooltip: the system's on the Mac, as the AppKit magnifier's `toolTip`, held by the view of the
    /// window it was given to, with its place; the window's bubble elsewhere.
    tooltips: tooltip::Tooltips,
    system_tool_tip: std::rc::Rc<std::cell::RefCell<Option<(usize, [f64; 4])>>>,
    /// The list's scroll, which keeps the selected row in view.
    list_scroll: gpui::ScrollHandle,
    /// The row was chosen with the keys: once something is typed, the field shows its address or search in place of
    /// the typed text, which `typed` keeps meanwhile, as the AppKit interface's `previewDisplayText` does.
    chosen: bool,
    typed: Option<String>,
    /// Until the next edit, even a late result must leave the text exposed by Delete alone.
    completion_removed: bool,
    _subscription: Subscription,
}

impl EventEmitter<CommandBarEvent> for CommandBar {}

impl HasTooltips for CommandBar {
    fn tooltips(&mut self) -> &mut tooltip::Tooltips {
        &mut self.tooltips
    }
}

/// What identifies a row, as the Mac app's `BrowserCommandSuggestion.id` does: its kind, command, title, address and
/// tabs, joined by bars.
pub fn row_id(suggestion: &Suggestion) -> String {
    let (kind, command, title, url, tab): (&str, &str, &str, String, &str) = match suggestion {
        Suggestion::Open { url, title, kind, .. } => (kind.name(), "", title, url.clone(), ""),
        Suggestion::SwitchToTab { tab, title, url, .. } => ("openTab", "", title, url.clone(), tab),
        Suggestion::Note { note, title, .. } => ("note", "", title, crate::notes::url(note), ""),
        Suggestion::Command { plugin, command, title, .. } if plugin.is_empty() => {
            ("command", command, title, String::new(), "")
        }
        Suggestion::Command { plugin, command, title, .. } => {
            ("command", "", title, format!("openarc-plugin-command:{plugin}/{command}"), "")
        }
        Suggestion::Ask { prompt } => ("aiSearch", "", ts("browser.command_bar.ask_chat"), ask_url(prompt), ""),
        Suggestion::Named { action, .. } => {
            ("command", "", &action.title, openarc_core::command_actions::named_action_identity(action.clone()), "")
        }
    };
    format!("{kind}|{command}|{title}|{url}|{tab}")
}

/// Resolve both row actions against the current results after an asynchronous refresh.
fn current_row(rows: &[Suggestion], identity: &str) -> Option<usize> {
    rows.iter().position(|row| row_id(row) == identity)
}

/// Only these rows may ask the icon service for a missing favicon.
fn page_icon_url<'a>(suggestion: &'a Suggestion, history_profile: Option<&str>) -> Option<&'a str> {
    // Both the icon cache and the icon service are shared and belong to the window profile.
    // A private bar has no history. Another profile cannot use this cache either.
    if history_profile != Some(crate::profiles::WINDOW_PROFILE) {
        return None;
    }
    match suggestion {
        Suggestion::SwitchToTab { url, .. } => Some(url),
        Suggestion::Open { url, kind, .. }
            if !kind.is_search() && !matches!(kind, OpenKind::KnownAddress | OpenKind::AiSearch(_)) =>
        {
            Some(url)
        }
        _ => None,
    }
}

/// What the field shows for a row chosen in the list, as the Rust core's `field_text`: a page's address, a search's
/// text, a note's title; an action (an internal page or new document, listed with its address after its name), a
/// command and Ask in Chat leave the typed text.
fn field_text(suggestion: &Suggestion) -> Option<String> {
    let address = |url: &str, title: &str| openarc_core::search::text::address(url).unwrap_or_else(|| title.to_owned());
    match suggestion {
        Suggestion::Open { url, title, kind: OpenKind::History | OpenKind::Bookmark, .. } => Some(address(url, title)),
        Suggestion::Open { title, kind: OpenKind::Search | OpenKind::SearchSuggestion, .. } => Some(title.clone()),
        Suggestion::Open { title, kind: OpenKind::Url | OpenKind::KnownAddress, .. } => Some(title.clone()),
        Suggestion::Open { kind: OpenKind::ActionUrl | OpenKind::AiSearch(_), .. } => None,
        Suggestion::SwitchToTab { url, title, .. } => Some(address(url, title)),
        Suggestion::Note { title, .. } => Some(title.clone()),
        Suggestion::Command { .. } | Suggestion::Named { .. } | Suggestion::Ask { .. } => None,
    }
}

/// What the field adds after the typed text when a row's field text starts with it, ignoring case and accents, as
/// the Rust core's `inline_completion_suffix` finds it.
fn inline_completion_suffix(text: &str, typed: &str, deleted: bool) -> Option<String> {
    if deleted {
        return None;
    }
    use openarc_core::command_bar::{CoreCommandSuggestion, CoreCommandSuggestionKind};
    let row = CoreCommandSuggestion {
        kind: CoreCommandSuggestionKind::Url,
        display_text: text.to_owned(),
        resolved_url: String::new(),
        command_id: None,
        tab_ids: Vec::new(),
        is_action: false,
        completion_text: Some(text.to_owned()),
    };
    openarc_core::command_bar::inline_completion_suffix(&row, typed)
}

pub(super) struct AskSuggestion {
    pub ranked: CoreCommandSuggestion,
    provider: Option<CoreAiSearchProvider>,
}

/// A signed-in window offers chat even with Max's web search switch off. The little window has no chat
/// panel. It can still open the selected provider, as can a window without a chat account.
pub(super) fn ask_suggestion(
    query: &str,
    in_window: bool,
    chat_available: bool,
    web_provider: impl FnOnce() -> Option<(CoreAiSearchProvider, &'static str)>,
) -> Option<AskSuggestion> {
    if query.trim().is_empty() {
        return None;
    }
    let (display_text, resolved_url, provider) = if in_window && chat_available {
        (t("browser.command_bar.ask_chat"), ask_url(query), None)
    } else {
        let (provider, title) = web_provider()?;
        (tf("browser.command_bar.ask_ai", &[&t(title)]), ai_search_url(provider, query.to_owned()), Some(provider))
    };
    let ranked = CoreCommandSuggestion {
        kind: CoreCommandSuggestionKind::AiSearch,
        display_text,
        resolved_url,
        command_id: None,
        tab_ids: Vec::new(),
        is_action: false,
        completion_text: None,
    };
    Some(AskSuggestion { ranked, provider })
}

pub(super) fn ask_row(ask: &AskSuggestion, query: &str) -> Suggestion {
    let Some(provider) = ask.provider else {
        return Suggestion::Ask { prompt: query.to_owned() };
    };
    Suggestion::Open {
        url: ask.ranked.resolved_url.clone(),
        title: ask.ranked.display_text.clone(),
        kind: OpenKind::AiSearch(provider),
        detail: Some(query.to_owned()),
    }
}

impl CommandBar {
    pub fn new(mode: CommandBarMode, text: String, theme: Theme, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(ts("browser.command_bar.placeholder"), cx);
            input.text_color = theme.primary_text.into();
            input.placeholder_color = theme.command_prompt(mode == CommandBarMode::NewTab).into();
            input.set_text(text, true, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event: &TextInputEvent, cx| match event {
            // Typing over a row's address shown in the field goes on from it, as the AppKit field editor holds it.
            TextInputEvent::Changed { deleted } => {
                let text = input.read(cx).text().to_owned();
                this.completion_removed = *deleted;
                this.typed = None;
                this.chosen = false;
                // The new list starts at its top row, as AppKit's `handleQueryChange` selects it.
                this.selected = 0;
                this.answer_selected = false;
                let query = text.trim().to_owned();
                cx.emit(CommandBarEvent::QueryChanged(query));
            }
            TextInputEvent::Confirmed => this.confirm(cx),
        });
        Self {
            mode,
            input,
            site: site_search::SiteSearch::new(super::settings::site_searches()),
            suggestions: Vec::new(),
            selected: 0,
            width: theme::COMMAND_BAR_WIDTH,
            in_popup: false,
            left: false,
            clear_popup: false,
            #[cfg(target_os = "linux")]
            clipped_size: None,
            shows_close_button: false,
            show_page_icons: true,
            compact: false,
            selection: None,
            theme,
            answer: None,
            answer_picture: None,
            answer_copied: None,
            answer_press: crate::ui::motion::Animated::new(0.),
            answer_selected: false,
            search_menu: false,
            history: None,
            tab_search: Default::default(),
            bookmarks: Default::default(),
            magnifier_bounds: Default::default(),
            menu_pressed: false,
            tooltips: Default::default(),
            system_tool_tip: Default::default(),
            list_scroll: gpui::ScrollHandle::new(),
            chosen: false,
            typed: None,
            completion_removed: false,
            _subscription: subscription,
        }
    }

    /// Takes the magnifier's tooltip away, as the bar closes.
    pub fn hide_tooltip(&mut self, cx: &mut Context<Self>) {
        tooltip::dismiss(self, cx);
        if let Some((view, _)) = self.system_tool_tip.borrow_mut().take() {
            // SAFETY: the view of the window the bar shows in, which outlives the bar, on the main thread.
            unsafe { openarc_native::commands::set_tool_tips(view as *mut std::ffi::c_void, SEARCH_MENU_ID, &[]) };
        }
    }

    pub fn answer(&self) -> Option<&InstantAnswer> {
        self.answer.as_ref()
    }

    /// Shows the answer above the list, or none.
    pub fn set_answer(&mut self, answer: Option<InstantAnswer>, cx: &mut Context<Self>) {
        if self.answer == answer {
            return;
        }
        // Another kind of answer answers other text: the selection goes back to the rows.
        if answer.as_ref().map(|answer| answer.kind) != self.answer.as_ref().map(|answer| answer.kind) {
            self.answer_selected = false;
        }
        self.answer = answer;
        self.answer_picture = None;
        self.answer_copied = None;
        cx.notify();
    }

    /// The picture of the answer at `url`, fetched; a later answer's picture is not this one's.
    pub fn set_answer_picture(
        &mut self,
        url: &str,
        picture: std::sync::Arc<gpui::RenderImage>,
        cx: &mut Context<Self>,
    ) {
        if self.answer.as_ref().and_then(|answer| answer.picture.as_deref()) == Some(url) {
            self.answer_picture = Some(picture);
            cx.notify();
        }
    }

    /// A click on the answer: it copies a sum or a conversion, saying so for 1.5 s, or opens its page.
    /// The pointer let the card go, on it or off it.
    fn release_answer(&mut self, cx: &mut Context<Self>) {
        if self.answer_press.target() != 0. {
            self.answer_press.set(0., crate::ui::motion::Curve::PRESS);
            cx.notify();
        }
    }

    fn activate_answer(&mut self, cx: &mut Context<Self>) {
        let Some(answer) = &self.answer else { return };
        match &answer.copy {
            Some(text) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                self.answer_copied = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                    this.update(cx, |this, cx| {
                        this.answer_copied = None;
                        cx.notify();
                    })
                    .ok();
                }));
                cx.notify();
            }
            None => cx.emit(CommandBarEvent::OpenAnswer(answer.open.clone())),
        }
    }

    pub fn field(&self, cx: &App) -> String {
        self.typed.as_deref().unwrap_or_else(|| self.input.read(cx).text()).to_owned()
    }

    pub fn query(&self, cx: &App) -> String {
        self.field(cx).trim().to_owned()
    }

    pub fn completion_removed(&self) -> bool {
        self.completion_removed
    }

    /// The field shows the selected row by its address or its search once something is typed and it differs from
    /// the typed text, when the row was chosen with the keys or its text starts with the typed text, which it then
    /// completes, the added part selected (`previewDisplayText`, `inlineCompletionSuffix`); commands and Ask in
    /// Chat leave the typed text.
    fn show_chosen(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed.clone().unwrap_or_else(|| self.input.read(cx).text().to_owned());
        // The answer selected shows the typed text.
        let row_text = self
            .suggestions
            .get(self.selected)
            .filter(|_| !typed.is_empty() && !self.answer_selected())
            .and_then(field_text);
        let suffix = row_text.as_ref().and_then(|text| inline_completion_suffix(text, &typed, self.completion_removed));
        let shown = row_text
            .filter(|_| self.chosen || suffix.is_some())
            .filter(|shown| *shown != typed && !(*shown == typed.trim() && typed.trim() != typed));
        match shown {
            // Suggestions that come later leave the field as it is: the text may be selected since, or its caret moved.
            Some(shown) if self.typed.is_some() && self.input.read(cx).text() == shown => {}
            Some(shown) => {
                self.typed.get_or_insert(typed);
                match suffix {
                    Some(suffix) => {
                        let from = shown.len().saturating_sub(suffix.len());
                        self.input.update(cx, |input, cx| input.show_completion(shown, from, cx));
                    }
                    None => self.input.update(cx, |input, cx| input.show_text(shown, cx)),
                }
            }
            None => {
                if let Some(typed) = self.typed.take() {
                    self.input.update(cx, |input, cx| input.show_text(typed, cx));
                }
            }
        }
    }

    pub(super) fn site_rows(&self, query: &str) -> Option<Vec<Suggestion>> {
        self.site.rows(query, self.history.is_some(), |prefix, maximum| {
            self.history.as_ref().map(|store| store.recent_site_results(prefix, maximum)).unwrap_or_default()
        })
    }

    pub(super) fn with_recent_visits(&self, rows: Vec<Suggestion>, current: Option<&str>) -> Vec<Suggestion> {
        let Some(history) = &self.history else { return rows };
        fill_recent_pages(rows, current, |maximum| history.recent_visits(maximum))
    }

    pub(super) fn searching_site(&self) -> bool {
        self.site.active().is_some()
    }

    fn placeholder(&self) -> String {
        if self.searching_site() {
            super::settings::t("browser.command_bar.site_search.placeholder")
        } else {
            t("browser.command_bar.placeholder")
        }
    }

    fn change_scope(&mut self, text: &str, cx: &mut Context<Self>) {
        let placeholder = self.placeholder();
        self.input.update(cx, |input, _| input.set_placeholder(placeholder));
        self.set_query(text, cx);
        cx.notify();
    }

    fn accept_tab(&mut self, cx: &mut Context<Self>) {
        if self.input.read(cx).has_marked_text() {
            cx.propagate();
            return;
        }
        let typed = self.field(cx);
        if self.site.begin(typed) {
            self.change_scope("", cx);
        } else if self.typed.is_some() {
            // With no site offer Tab takes the preview and keeps the field focused.
            let shown = self.input.read(cx).text().to_owned();
            self.set_query(&shown, cx);
        }
    }

    fn site_color(&self) -> gpui::Rgba {
        self.site
            .active()
            .and_then(|site| site.color_hex.as_ref())
            .filter(|hex| hex.len() == 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(gpui::rgb)
            .unwrap_or_else(|| theme::accent_color().into())
    }

    /// The site's chip on the left or its offer and Tab key on the right, with the room they take in the field.
    fn site_accessory(&self, window: &Window, cx: &App) -> (Option<gpui::AnyElement>, Pixels, Pixels) {
        use crate::ui::settings::{controls::text_width, tf};
        use gpui::FontWeight;
        use openarc_core::site_search::display_name;
        let height = self.field_height();
        let room = (self.width
            - FIELD_LEADING
            - field_trailing(self.shows_close_button)
            - SYMBOL_WIDTH
            - ROW_CONTENT_SPACING
            - px(32.))
        .max(px(0.));
        if let Some(site) = self.site.active() {
            let name = display_name(&site.name, &site.keyword);
            let font = if self.compact { 11. } else { 13. };
            let h = px(if self.compact { 20. } else { 24. });
            let width = (text_width(&name, font, FontWeight::SEMIBOLD, window).ceil() + px(20.))
                .min((room - px(6.)).max(px(0.)));
            let chip = div()
                .id("browser.command.site-search")
                .role(Role::Label)
                .accessibility_id("browser.command.site-search")
                .aria_label(tf("browser.command_bar.site_search.scope", &[&name]))
                .absolute()
                .left(FIELD_LEADING + SYMBOL_WIDTH + ROW_CONTENT_SPACING)
                .top((height - h) / 2.)
                .w(width)
                .h(h)
                .rounded(h / 2.)
                .bg(self.site_color())
                .text_color(gpui::white())
                .text_size(px(font))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .justify_center()
                .items_center()
                .child(div().max_w((width - px(16.)).max(px(0.))).truncate().child(name));
            return (Some(chip.into_any_element()), width + px(6.), px(0.));
        }
        if let Some(site) = self.site.candidate(&self.field(cx)) {
            let name = display_name(&site.name, &site.keyword);
            let offer = tf("browser.command_bar.site_search.offer", &[&name]);
            let key = text_width("Tab", 11., FontWeight::SEMIBOLD, window).ceil() + px(12.);
            let width = (text_width(&offer, 13., FontWeight::MEDIUM, window).ceil() + px(4.))
                .min(self.width / 3.)
                .min((room - key - px(6.) - ROW_CONTENT_SPACING).max(px(0.)));
            let hint = div()
                .id("browser.command.site-search-hint")
                .role(Role::Label)
                .accessibility_id("browser.command.site-search-hint")
                .aria_label(offer.clone())
                .absolute()
                .right(field_trailing(self.shows_close_button))
                .top((height - px(20.)) / 2.)
                .h(px(20.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(self.theme.secondary_text)
                .child(
                    div()
                        .w(width)
                        .text_right()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(offer),
                )
                .child(
                    div()
                        .w(key)
                        .h(px(20.))
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded(px(5.))
                        .bg(self.theme.command_bar_panel_border)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Tab"),
                );
            return (Some(hint.into_any_element()), px(0.), width + px(6.) + key + ROW_CONTENT_SPACING);
        }
        (None, px(0.), px(0.))
    }

    /// Types `text` into the field in place of what it holds, as an agent's `commandbar` does.
    pub fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.typed = None;
        self.chosen = false;
        let text = text.to_owned();
        self.input.update(cx, |input, cx| input.set_text(text, false, cx));
    }

    pub fn suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }

    pub fn set_suggestions(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.selected = if self.chosen {
            self.suggestions
                .get(self.selected)
                .and_then(|old| suggestions.iter().position(|row| row_id(row) == row_id(old)))
                .unwrap_or(0)
        } else {
            0
        };
        self.suggestions = suggestions;
        self.reveal_selected();
        self.show_chosen(cx);
        cx.notify();
    }

    /// The panel's height for its suggestions, which a pop-up window takes.
    /// The person left its pop-up window for another, as with a click there.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.left = true;
        cx.emit(CommandBarEvent::Dismissed);
    }

    /// The clear room its own pop-up window keeps around the panel, where the panel's shadow falls: the system draws
    /// no shadow for a window that is clear around a card (Windows).
    pub fn popup_margin(&self) -> gpui::Edges<Pixels> {
        if self.in_popup && self.clear_popup {
            let side = PANEL_SHADOW_BLUR * PANEL_SHADOW_REACH;
            gpui::Edges { top: side + PANEL_SHADOW_RISE, right: side, bottom: side - PANEL_SHADOW_RISE, left: side }
        } else {
            gpui::Edges::default()
        }
    }

    /// A suggestion's row in the bar's own window (the pop-up's, where it has one), once drawn.
    pub fn row_place(&self, index: usize) -> Option<gpui::Bounds<Pixels>> {
        self.tooltips.anchors.borrow().get(&row_anchor_id(index)).copied()
    }

    pub fn height(&self) -> Pixels {
        panel_height_with(self.field_height(), self.suggestions.len(), self.answer.is_some())
    }

    fn field_height(&self) -> Pixels {
        if self.compact { COMPACT_FIELD_HEIGHT } else { FIELD_HEIGHT }
    }

    /// The width the field's text takes in the compact style, or its placeholder's while it is empty, as AppKit's
    /// `BrowserCommandBarTextWidthMeasurer` measures it.
    pub fn text_width(&self, window: &Window, cx: &App) -> Pixels {
        let text = self.input.read(cx).text();
        let placeholder = self.placeholder();
        let text = if text.is_empty() { &placeholder } else { text };
        let (_, leading, trailing) = self.site_accessory(window, cx);
        crate::ui::settings::controls::text_width(text, f32::from(COMPACT_FONT_SIZE), gpui::FontWeight::MEDIUM, window)
            .ceil()
            + leading
            + trailing
    }

    /// Whether the row can leave the suggestions: a visited page can, open tabs, bookmarks, searches and commands
    /// cannot, as the Mac app's `canRemoveSuggestion`.
    pub fn removable(suggestion: &Suggestion) -> bool {
        matches!(suggestion, Suggestion::Open { kind: OpenKind::History, url, .. } if !url.is_empty())
    }

    /// Takes the row out of the list and tells the window, which leaves its page out of the history's suggestions;
    /// the selection stays at its place.
    fn remove(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        if !self.suggestions.get(index).is_some_and(Self::removable) {
            return false;
        }
        let removed = self.suggestions.remove(index);
        if self.selected > index {
            self.selected -= 1;
        }
        self.selected = self.selected.min(self.suggestions.len().saturating_sub(1));
        self.reveal_selected();
        self.show_chosen(cx);
        cx.emit(CommandBarEvent::RemovedSuggestion(removed));
        cx.notify();
        true
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.answer_selected && self.answer.is_some() {
            self.activate_answer(cx);
        } else if let Some(suggestion) = self.suggestions.get(self.selected).cloned() {
            cx.emit(CommandBarEvent::Confirmed(suggestion));
        }
    }

    pub fn answer_selected(&self) -> bool {
        self.answer_selected && self.answer.is_some()
    }

    /// Up and Down move the selection a row, stopping at the list's ends as AppKit's `moveSelection` does. Up from
    /// the top row goes on to the answer above the list, and Down from the answer comes back to the top row.
    fn select(&mut self, offset: isize, cx: &mut Context<Self>) {
        if self.answer.is_some() {
            let to_answer = moves_to_answer(self.answer_selected, self.selected, self.suggestions.len(), offset);
            if to_answer {
                self.answer_selected = true;
                self.show_chosen(cx);
                cx.notify();
                return;
            }
            if self.answer_selected {
                // Down from the answer: the top row.
                self.answer_selected = false;
                self.selected = 0;
                self.chosen = true;
                self.reveal_selected();
                self.show_chosen(cx);
                cx.notify();
                return;
            }
        }
        if !self.suggestions.is_empty() {
            let last = self.suggestions.len() as isize - 1;
            self.selected = (self.selected as isize + offset).clamp(0, last) as usize;
            self.chosen = true;
            self.reveal_selected();
            self.show_chosen(cx);
            cx.notify();
        }
    }

    /// Scrolls the list the least that shows the selected row whole, as AppKit's table scrolls to it.
    fn reveal_selected(&mut self) {
        let shown = MAXIMUM_VISIBLE_SUGGESTIONS.min(self.suggestions.len());
        let offset = self.list_scroll.offset();
        let top = revealed_top(self.selected, shown, -offset.y);
        self.list_scroll.set_offset(gpui::point(offset.x, -top));
    }

    /// Command-Down and Command-Up: the first row of the next or previous group, as pages, searches and commands
    /// come in turn; the Rust core picks it.
    fn select_group(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            return;
        }
        let groups = list_groups(&self.suggestions);
        self.answer_selected = false;
        self.selected =
            openarc_core::command_bar::command_bar_group_target(groups, self.selected as u32, forward) as usize;
        self.chosen = true;
        self.reveal_selected();
        self.show_chosen(cx);
        cx.notify();
    }

    /// The magnifier's menu: the search engines, the current one checked, then the latest searches. An engine chosen
    /// searches the typed text there from now on; a search chosen is searched again.
    fn show_search_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::settings::{
            prefs::{self, SEARCH_ENGINES},
            strings::t,
        };
        use openarc_native::MenuItem;
        if !self.search_menu {
            return;
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let profile =
            self.history.as_ref().map(|history| history.profile.clone()).unwrap_or_else(prefs::active_profile);
        let current = prefs::profile_settings(&profile).search_engine;
        let mut items = vec![MenuItem::header(t("browser.command_bar.search_engine_section"))];
        items.extend(
            SEARCH_ENGINES
                .iter()
                .map(|(value, title)| MenuItem { checked: *value == current, ..MenuItem::new(t(title), true) }),
        );
        let recent = self.history.as_ref().map(|history| history.recent_searches(8)).unwrap_or_default();
        if !recent.is_empty() {
            items.push(MenuItem::separator());
            items.push(MenuItem::header(t("browser.command_bar.recent_searches_section")));
            items.extend(recent.iter().map(|text| MenuItem::new(text.clone(), true).symbol("magnifyingglass")));
        }
        let engines = SEARCH_ENGINES.len();
        let bounds = self.magnifier_bounds.get();
        let position = gpui::point(bounds.left(), bounds.bottom() + px(8.));
        // The menu runs its own event loop, so it shows outside this update.
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            this.update(cx, |this, cx| {
                if let Some((value, _)) = chosen.checked_sub(1).and_then(|index| SEARCH_ENGINES.get(index)) {
                    prefs::update_profile_settings(&profile, |settings| {
                        settings.search_engine = (*value).to_owned();
                    });
                    let query = this.query(cx);
                    cx.emit(CommandBarEvent::QueryChanged(query));
                } else if let Some(text) = chosen.checked_sub(engines + 3).and_then(|index| recent.get(index)) {
                    let resolved =
                        openarc_core::web::navigation::resolve_navigation(text.clone(), prefs::search_engine());
                    if let Some(resolved) = resolved {
                        cx.emit(CommandBarEvent::Confirmed(Suggestion::Open {
                            url: resolved.resolved_url,
                            title: text.clone(),
                            kind: OpenKind::Search,
                            detail: None,
                        }));
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_row(
        &self,
        index: usize,
        suggestion: &Suggestion,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let selected = index == self.selected && !self.answer_selected();
        let tint = if self.searching_site() {
            Some(self.site_color())
        } else if let Suggestion::Open { kind: OpenKind::AiSearch(provider), .. } = suggestion {
            let [r, g, b] = crate::ui::settings::prefs::ai_search_color(*provider);
            Some(gpui::rgb(u32::from_be_bytes([0, r, g, b])))
        } else {
            self.selection
        };
        let tinted = selected && tint.is_some();
        let (fill, selected_ink) = row_selection(theme, tint);
        let white: gpui::Rgba = gpui::white().into();
        let page_icon = if self.show_page_icons {
            page_icon_url(suggestion, self.history.as_ref().map(|store| store.profile.as_str()))
                .and_then(favicons::shown_icon)
        } else {
            None
        };
        let tiled = matches!(suggestion, Suggestion::Command { .. } | Suggestion::Named { .. })
            || (selected && page_icon.is_some());
        let border = theme.command_bar_panel_border;
        let badge_fill = gpui::Rgba { a: border.a * 0.55, ..border };
        // An app command's shortcut on a badge at the row's end: 11 pt semibold, 7 pt inside a 22 pt pill.
        let badge = match suggestion {
            Suggestion::Command { shortcut, .. } | Suggestion::Named { shortcut, .. } => shortcut.clone(),
            _ => None,
        };
        let badge_width = badge.as_ref().map(|text| px(text.chars().count() as f32 * 9. + 14.));
        let switch_label = match suggestion {
            Suggestion::SwitchToTab { space: Some(space), .. } => space.clone(),
            _ => t("browser.command_bar.switch_to_tab"),
        };
        // As wide as its words in the interface's language ("Switch to Tab" is the shortest of them), a Space's
        // long name cut at the same width.
        let switch_width =
            (crate::ui::settings::controls::text_width(&switch_label, 13., gpui::FontWeight::MEDIUM, window) + px(1.))
                .ceil()
                .min(px(SWITCH_LABEL_MAX));
        let (symbol_name, title, detail, switches) = match suggestion {
            Suggestion::Command { title, detail, symbol, .. } => (
                symbol.as_str(),
                title.clone(),
                if detail.is_empty() { String::new() } else { format!("— {detail}") },
                false,
            ),
            // A Space's action: its words, then the Space in a chip with its icon.
            Suggestion::Named { action, symbol, .. } => (
                *symbol,
                if action.chip_icon.is_some() { action.label.clone() } else { action.title.clone() },
                action.detail.as_ref().map(|detail| format!("— {detail}")).unwrap_or_default(),
                false,
            ),
            // "Title — address" for a bookmark or a visited page; the typed text's own page shows only its address.
            Suggestion::Open { title, kind, detail, .. } => (
                kind.symbol(),
                title.clone(),
                detail.as_ref().map(|detail| format!("— {detail}")).unwrap_or_default(),
                false,
            ),
            // AppKit's AI search row: "Ask in Chat — typed text" under sparkles.
            Suggestion::Ask { prompt } => ("sparkles", t("browser.command_bar.ask_chat"), format!("— {prompt}"), false),
            // An open tab shows only its title, with Switch to Tab.
            Suggestion::SwitchToTab { title, .. } => ("globe", title.clone(), String::new(), true),
            // "Title — detail", the detail after a dash.
            Suggestion::Note { title, detail, .. } => (
                "note.text",
                title.clone(),
                detail.as_ref().map(|detail| format!("— {detail}")).unwrap_or_default(),
                false,
            ),
        };
        let glyph = symbol(symbol_name, 14., Weight::Regular);
        let glyph_size = fitted(glyph.size, 14.);
        let arrow = symbol("arrow.right", 15., Weight::Bold);
        let arrow_ink = if !tinted {
            theme.command_bar_row_icon
        } else if fill == theme.command_bar_neutral_selection {
            gpui::rgb(0x616161)
        } else {
            fill
        };
        let removable = Self::removable(suggestion);
        let group = row_anchor_id(index);
        let cross = symbol("xmark", 11., Weight::Semibold);
        let chip = match suggestion {
            Suggestion::Named { action, .. } => action.chip_icon.clone().map(|icon| (action.name.clone(), icon)),
            _ => None,
        };
        // The row's detail, which AppKit gives as its help.
        let help = match suggestion {
            Suggestion::Open { detail, .. } | Suggestion::Note { detail, .. } => detail.clone(),
            Suggestion::Command { detail, .. } => Some(detail.clone()).filter(|detail| !detail.is_empty()),
            Suggestion::Named { action, .. } => action.detail.clone(),
            Suggestion::SwitchToTab { .. } => None,
            Suggestion::Ask { prompt } => Some(prompt.clone()),
        };
        let identity = row_id(suggestion);
        let label = match suggestion {
            Suggestion::Named { action, .. } => action.title.clone(),
            _ => title.clone(),
        };
        div()
            .id(("suggestion", index))
            .role(Role::Button)
            .accessibility_id(format!("browser.command.suggestion.{identity}"))
            .aria_label(label)
            .when_some(help, |row, help| row.aria_description(help))
            .when(selected, |row| row.aria_selected(true))
            .relative()
            .h(ROW_HEIGHT)
            .flex_none()
            .rounded(px(6.))
            .when(selected, |row| row.bg(fill))
            .when(!selected, |row| row.hover(|style| style.bg(theme.command_bar_suggestion_selected)))
            .child(tooltip::anchor(&self.tooltips.anchors, row_anchor_id(index)))
            .group(group.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                // A remote refresh may have moved or removed the pressed row.
                let Some(current) = current_row(&this.suggestions, &identity) else { return };
                this.selected = current;
                this.answer_selected = false;
                this.confirm(cx);
            }))
            // A visited page's ×, at the row's end on the selected row and under the pointer.
            .when(removable, |row| {
                let identity = row_id(suggestion);
                let ink = if selected { selected_ink } else { theme.command_bar_row_icon };
                row.child(
                    div()
                        .id(("suggestion-remove", index))
                        .role(Role::Button)
                        .accessibility_id("browser.command.suggestion.remove")
                        .aria_label(crate::ui::settings::strings::t("browser.command_bar.remove_suggestion"))
                        .absolute()
                        .right(px(10.))
                        .top((ROW_HEIGHT - px(24.)) / 2.)
                        .size(px(24.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!selected, |cross| {
                            cross.opacity(0.).group_hover(group.clone(), |style| style.opacity(1.))
                        })
                        .hover(|style| style.bg(gpui::Rgba { a: 0.15, ..ink }))
                        .child(svg().path(cross.path).w(cross.size.width).h(cross.size.height).text_color(ink))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(current) = current_row(&this.suggestions, &identity) {
                                this.remove(current, cx);
                            }
                        })),
                )
            })
            // Commands and the selected page icon sit on tiles.
            .when(tiled, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(10.))
                        .top((ROW_HEIGHT - px(24.)) / 2.)
                        .size(px(24.))
                        .rounded(px(4.))
                        .bg(if selected { white } else { badge_fill }),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(ROW_PADDING)
                    .top((ROW_HEIGHT - px(14.)) / 2.)
                    .w(SYMBOL_WIDTH)
                    .h(px(14.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .map(|column| match page_icon {
                        Some(image) => column.child(gpui::img(image).size(px(14.))),
                        None => {
                            column.child(svg().path(glyph.path).w(glyph_size.width).h(glyph_size.height).text_color(
                                match (selected, tiled) {
                                    (true, true) => tint.unwrap_or_else(|| gpui::black().into()),
                                    (true, false) => selected_ink,
                                    (false, _) => theme.command_bar_row_icon,
                                },
                            ))
                        }
                    }),
            )
            .child(
                // As AppKit's row label lays its text: 1.5 pt inside the label's frame at 41 pt, and 1.5 pt above the
                // row's middle.
                div()
                    .absolute()
                    .left(px(42.5))
                    .right(if switches {
                        px(13. + 24. + 8. + 10.) + switch_width
                    } else if let Some(width) = badge_width {
                        ROW_PADDING + width + px(10.)
                    } else {
                        ROW_PADDING
                    })
                    .top(px(-1.5))
                    .bottom(px(1.5))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(
                        div()
                            .flex_shrink(1.)
                            .min_w_0()
                            .text_ellipsis()
                            .overflow_hidden()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if selected { selected_ink } else { theme.command_bar_row_text })
                            .child(title),
                    )
                    .when_some(chip, |line, (name, icon)| {
                        let color = if tinted { selected_ink } else { theme.command_bar_row_text };
                        line.child(
                            div()
                                .ml(px(6.))
                                .h(px(22.))
                                .px(px(6.))
                                .flex()
                                .flex_shrink(1.)
                                .min_w_0()
                                .items_center()
                                .gap(px(4.))
                                .rounded(px(5.))
                                .bg(if tinted {
                                    gpui::Rgba { a: 0.2, ..white }
                                } else {
                                    theme.command_bar_panel_border
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .size(px(12.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(crate::ui::icon_picker::icon(&icon, 11., Weight::Semibold, color)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .text_size(px(12.))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(if tinted {
                                            gpui::Rgba { a: 0.9, ..white }
                                        } else {
                                            theme.command_bar_row_detail
                                        })
                                        .child(name),
                                ),
                        )
                    })
                    .when(!detail.is_empty(), |line| {
                        line.child(
                            div()
                                .pl(px(4.))
                                .flex_shrink(1.)
                                .min_w_0()
                                .text_ellipsis()
                                .overflow_hidden()
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if tinted {
                                    gpui::Rgba { a: 0.75, ..white }
                                } else {
                                    theme.command_bar_row_detail
                                })
                                .child(detail),
                        )
                    }),
            )
            .when(switches, |row| {
                row.child(
                    div()
                        .absolute()
                        .right(px(13. + 24. + 8.))
                        .max_w(switch_width)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .top((ROW_HEIGHT - px(18.)) / 2. - px(2.5))
                        .h(px(18.))
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if tinted { white } else { theme.command_bar_placeholder })
                        .child(switch_label),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(13.))
                        .top((ROW_HEIGHT - px(24.)) / 2.)
                        .size(px(24.))
                        .rounded(px(4.))
                        .bg(if tinted { white } else { badge_fill })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path(arrow.path).w(arrow.size.width).h(arrow.size.height).text_color(arrow_ink)),
                )
            })
            .when_some(badge, |row, text| {
                row.child(
                    div()
                        .absolute()
                        .right(ROW_PADDING)
                        .top((ROW_HEIGHT - px(22.)) / 2.)
                        .h(px(22.))
                        .px(px(7.))
                        .rounded(px(5.))
                        // White on the selected row, in its color.
                        .bg(if tinted { white } else { badge_fill })
                        .flex()
                        .items_center()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if tinted { fill } else { theme.secondary_text })
                        .child(text),
                )
            })
    }
}

/// AppKit uses label colors on the untinted row, white text on a Space or site tint.
fn row_selection(theme: &Theme, tint: Option<gpui::Rgba>) -> (gpui::Rgba, gpui::Rgba) {
    match tint {
        Some(fill) => (fill, gpui::white().into()),
        None => (theme.command_bar_suggestion_selected, theme.command_bar_row_selected_text),
    }
}

/// Whether Up or Down (`offset`) selects the answer above the list, or keeps it selected: Up from the top row, either
/// with no rows, Up on the answer. Down from the answer goes to the top row.
fn moves_to_answer(answer_selected: bool, selected: usize, rows: usize, offset: isize) -> bool {
    if answer_selected { offset < 0 || rows == 0 } else { rows == 0 || (offset < 0 && selected == 0) }
}

/// The panel's height with `rows` suggestions, and an answer above them or not.
pub fn panel_height(rows: usize, answer: bool) -> Pixels {
    panel_height_with(FIELD_HEIGHT, rows, answer)
}

fn row_anchor_id(index: usize) -> gpui::SharedString {
    format!("browser.command.suggestion-row.{index}").into()
}

/// The command bar opened from an address at `anchor` in a window `window` wide (AppKit's compact style): its left
/// edge, top and width. It takes the address's top-left corner, or its top-right one for an address in the window's
/// right half (a sidebar on the right); it is as wide as its text `text_width` and some room, at least twice the
/// narrowest sidebar or `sidebar_width`, at most half the window, and as wide as the address when it
/// `matches_anchor` (the toolbar's).
pub fn compact_frame(
    anchor: gpui::Bounds<Pixels>,
    window: Pixels,
    sidebar_width: Pixels,
    text_width: Pixels,
    matches_anchor: bool,
) -> (Pixels, Pixels, Pixels) {
    let outer = theme::SIDEBAR_OUTER_PADDING;
    let trailing = anchor.origin.x + anchor.size.width / 2. > window / 2.;
    let anchor_max_x = anchor.origin.x + anchor.size.width;
    let leading_x = anchor.origin.x.max(outer);
    let viewport_maximum = if trailing {
        (anchor_max_x - COMPACT_VIEWPORT_PADDING).max(px(0.))
    } else {
        (window - leading_x - COMPACT_VIEWPORT_PADDING).max(px(0.))
    };
    let width = if matches_anchor {
        anchor.size.width.max(px(0.)).min(viewport_maximum)
    } else {
        let maximum = (window * COMPACT_MAXIMUM_WINDOW_FRACTION).max(px(0.)).min(viewport_maximum);
        let minimum = sidebar_width.max(theme::SIDEBAR_WIDTH * 2.).min(maximum);
        (text_width + COMPACT_TEXT_ALLOWANCE).max(minimum).min(maximum).max(px(0.))
    };
    let x = if trailing { (anchor_max_x - width).max(outer) } else { leading_x };
    (x, anchor.origin.y.max(outer), width)
}

/// The command bar opened from the address in a tab along the window's top: over the tab and at least
/// `TAB_MINIMUM_WIDTH` wide, moved left where it would not fit.
pub fn tab_frame(tab: gpui::Bounds<Pixels>, window: Pixels) -> (Pixels, Pixels, Pixels) {
    let room = (window - COMPACT_VIEWPORT_PADDING * 2.).max(px(0.));
    let width = tab.size.width.max(TAB_MINIMUM_WIDTH).min(room);
    let x = tab.origin.x.min(window - COMPACT_VIEWPORT_PADDING - width).max(COMPACT_VIEWPORT_PADDING.min(window));
    (x, tab.origin.y, width)
}

fn panel_height_with(field_height: Pixels, rows: usize, answer: bool) -> Pixels {
    let visible = rows.min(MAXIMUM_VISIBLE_SUGGESTIONS);
    let answer_height = if answer { px(1.) + ANSWER_TOP_GAP + ANSWER_HEIGHT } else { px(0.) };
    OUTER_PADDING
        + field_height
        + answer_height
        + if visible > 0 {
            (if answer { px(0.) } else { px(1.) })
                + list_height(visible)
                + if rows > visible { OUTER_PADDING } else { px(0.) }
        } else {
            OUTER_PADDING * if answer { 2. } else { 1. }
        }
}

/// Hands the magnifier's place in the window to the system's tooltips (macOS) whenever it moved.
fn system_tool_tip(given: &std::rc::Rc<std::cell::RefCell<Option<(usize, [f64; 4])>>>) -> impl IntoElement {
    let given = given.clone();
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let Some(view) = crate::platform::native_view(window) else { return };
            let rect = [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height]
                .map(|value| f64::from(f32::from(value)));
            let mut given = given.borrow_mut();
            if *given != Some((view as usize, rect)) {
                let text = crate::ui::settings::strings::t("browser.command_bar.search_menu");
                // SAFETY: the window's own view, on the main thread.
                unsafe { openarc_native::commands::set_tool_tips(view, SEARCH_MENU_ID, &[(rect, text)]) };
                *given = Some((view as usize, rect));
            }
        },
    )
    .absolute()
    .size_full()
}

/// Results can interleave pages, searches and commands. Keep the group of each row independent of its position.
fn list_groups(suggestions: &[Suggestion]) -> Vec<u32> {
    suggestions
        .iter()
        .map(|suggestion| match suggestion {
            Suggestion::Open {
                kind: OpenKind::Search | OpenKind::SearchSuggestion | OpenKind::AiSearch(_), ..
            }
            | Suggestion::Ask { .. } => 1,
            Suggestion::Command { .. }
            | Suggestion::Named { .. }
            | Suggestion::Open { kind: OpenKind::ActionUrl, .. } => 2,
            _ => 0,
        })
        .collect()
}

/// The list's scroll, from its top, that shows row `selected` whole among `shown` rows at a time when it stood
/// `current` down before.
fn revealed_top(selected: usize, shown: usize, current: Pixels) -> Pixels {
    if shown == 0 {
        return px(0.);
    }
    let stride = ROW_HEIGHT + ROW_SPACING;
    let row_top = stride * selected as f32;
    let window = rows_height(shown);
    if row_top < current {
        row_top
    } else if row_top + ROW_HEIGHT > current + window {
        // The row's bottom comes to the rows' frame's.
        row_top + ROW_HEIGHT - window
    } else {
        current
    }
}

/// The frame `rows` rows scroll in.
fn rows_height(rows: usize) -> Pixels {
    ROW_HEIGHT * rows as f32 + ROW_SPACING * rows.saturating_sub(1) as f32
}

/// The list with `rows` rows shown: their frame and the inset above and below it.
fn list_height(rows: usize) -> Pixels {
    rows_height(rows) + LIST_INSET * 2.
}

/// Where the panel's top sits in an area `height` tall: centered for a full list, between 92 pt from the top
/// and as much from the bottom.
pub fn top_inset(height: Pixels) -> Pixels {
    let estimated = OUTER_PADDING + FIELD_HEIGHT + px(1.) + list_height(MAXIMUM_VISIBLE_SUGGESTIONS) + OUTER_PADDING;
    // Lift the full list slightly to balance the heavier input row.
    let centered = (height - estimated) / 2. - px(3.);
    let maximum = (height - estimated - px(92.)).max(px(8.));
    centered.max(px(92.)).min(maximum)
}

/// A symbol scaled to fit a square `side` points wide, keeping its shape, as an image view scaling proportionally
/// up or down draws it.
fn fitted(size: gpui::Size<Pixels>, side: f32) -> gpui::Size<Pixels> {
    let scale = (side / f32::from(size.width)).min(side / f32::from(size.height));
    gpui::size(size.width * scale, size.height * scale)
}

/// The tile's color: a hue per kind of answer, as the command bar's site chips have.
fn answer_tile_color(kind: Kind) -> gpui::Rgba {
    let (red, green, blue) = match kind {
        Kind::Calculation => (1.00, 0.58, 0.00),
        Kind::Conversion => (0.35, 0.34, 0.84),
        Kind::Currency => (0.20, 0.68, 0.35),
        Kind::Weather => (0.20, 0.56, 0.96),
        Kind::Flight => (0.10, 0.45, 0.80),
        Kind::Encyclopedia => (0.40, 0.40, 0.42),
    };
    gpui::Rgba { r: red, g: green, b: blue, a: 1. }
}

impl CommandBar {
    /// The answer's card (`BrowserInstantAnswerCardView`): a tile with its symbol or picture, the answer in large
    /// type, what it answers below, and where it comes from at the end, with copy or open. A click copies a sum or
    /// opens the answer's page.
    fn render_answer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let answer = self.answer.as_ref()?;
        let theme = &self.theme;
        let copies = answer.copy.is_some();
        let copied = self.answer_copied.is_some();
        let source = if copied { Some(t("browser.instant_answer.copied")) } else { answer.source.clone() };
        let action = symbol(
            if copied {
                "checkmark"
            } else if copies {
                "doc.on.doc"
            } else {
                "arrow.up.right"
            },
            12.,
            if copied { Weight::Bold } else { Weight::Semibold },
        );
        let glyph = symbol(answer.symbol, 20., Weight::Semibold);
        let resting = gpui::Rgba { a: theme.command_bar_panel_border.a * 0.55, ..theme.command_bar_panel_border };
        // A press draws the card and what it holds in about its middle (0.985), as the AppKit card's layer scales.
        if self.answer_press.is_running() {
            window.request_animation_frame();
        }
        let k = 1. - (1. - ANSWER_PRESSED_SCALE) * self.answer_press.value();
        let height = ANSWER_HEIGHT;
        let tile = div()
            .absolute()
            .left(px(11.))
            .top((height - px(44.)) / 2.)
            .size(px(44.))
            .rounded(px(9.))
            .overflow_hidden()
            .bg(answer_tile_color(answer.kind))
            .map(|tile| match &self.answer_picture {
                Some(picture) => tile.child(gpui::img(picture.clone()).size_full()),
                None => tile.flex().items_center().justify_center().child(
                    // Scaled into the tile's middle 22 pt, as the AppKit tile fits its symbol.
                    svg()
                        .path(glyph.path.clone())
                        .w(fitted(glyph.size, 22.).width)
                        .h(fitted(glyph.size, 22.).height)
                        .text_color(gpui::white()),
                ),
            });
        let text_left = px(11. + 44. + 12. + 2.);
        // AppKit sizes the source's label to its text plus 4 pt, at most 140, 8 pt before the action's symbol.
        let source_right = px(14. + 14. + 8. + 2.);
        let face = div()
            .absolute()
            .inset_0()
            .rounded(px(10.))
            .bg(if self.answer_selected() { theme.command_bar_suggestion_selected } else { resting })
            .group_hover(ANSWER_ID, |style| style.bg(theme.command_bar_suggestion_selected))
            .child(tile)
            .child(
                div()
                    .absolute()
                    .left(text_left)
                    .right(source_right + px(12.))
                    .top(height / 2. - px(24.))
                    .h(px(25.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(20.))
                    .line_height(px(24.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .child(answer.title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(text_left)
                    .right(source_right + px(12.))
                    .top(height / 2. + px(3.))
                    .h(px(16.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .child(answer.subtitle.clone()),
            )
            .children(source.map(|source| {
                div()
                    .absolute()
                    .right(source_right)
                    .top((height - px(15.)) / 2.)
                    .h(px(15.))
                    .max_w(px(136.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .child(source)
            }))
            .child(
                div()
                    .absolute()
                    .right(px(14.))
                    .top((height - px(14.)) / 2.)
                    .size(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(action.path.clone())
                            .w(fitted(action.size, 14.).width)
                            .h(fitted(action.size, 14.).height)
                            .text_color(theme.secondary_text),
                    ),
            );
        // Its hint shows as a button's tooltip does (`tooltipTitle`): what a click does.
        let hint: gpui::SharedString = crate::ui::settings::strings::t(if copies {
            "browser.instant_answer.copy_hint"
        } else {
            "browser.instant_answer.open_hint"
        })
        .into();
        let card = div()
            .scale_content(k)
            .id(ANSWER_ID)
            .role(Role::Button)
            .accessibility_id(ANSWER_ID)
            .aria_label(format!("{}, {}", answer.title, answer.subtitle))
            .when(self.answer_selected(), |card| card.aria_selected(true))
            .group(ANSWER_ID)
            .relative()
            .mt(ANSWER_TOP_GAP)
            .mx(OUTER_PADDING * 2.)
            .h(ANSWER_HEIGHT)
            .flex_none()
            .child(face)
            .child(tooltip::anchor(&self.tooltips.anchors, ANSWER_ID.into()))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                let content = TooltipContent::new(hint.clone());
                tooltip::hover(this, ANSWER_ID.into(), TooltipTarget::Button, content, *hovered, window, cx);
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.answer_press.set(1., crate::ui::motion::Curve::PRESS);
                    cx.notify();
                }),
            )
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.release_answer(cx)))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.release_answer(cx)))
            .on_click(cx.listener(|this, _, _, cx| this.activate_answer(cx)));
        Some(card.into_any_element())
    }
}

impl Focusable for CommandBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for CommandBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        #[cfg(target_os = "linux")]
        if self.in_popup && !self.clear_popup {
            let size = (window.viewport_size(), window.scale_factor());
            if self.clipped_size != Some(size) {
                crate::platform::x11_shape::clip_popup(
                    window,
                    gpui::Bounds::new(gpui::Point::default(), size.0),
                    [CORNER_RADIUS; 4],
                );
                self.clipped_size = Some(size);
            }
        }
        // The field shows the selected row's symbol once something is typed.
        let field_symbol = match self.suggestions.get(self.selected) {
            _ if self.query(cx).is_empty() || self.answer_selected() => "magnifyingglass",
            Some(Suggestion::Open { kind, .. }) => kind.symbol(),
            None => "magnifyingglass",
            Some(Suggestion::Note { .. }) => "note.text",
            Some(Suggestion::Ask { .. }) => "sparkles",
            Some(Suggestion::Command { symbol, .. }) => symbol.as_str(),
            Some(Suggestion::Named { symbol, .. }) => symbol,
            Some(_) => "globe",
        };
        let symbol_size = if self.compact { COMPACT_SYMBOL_SIZE } else { 15. };
        let field_top = if self.compact { OUTER_PADDING } else { OUTER_PADDING / 2. };
        let magnifier = symbol(field_symbol, symbol_size, Weight::Semibold);
        let magnifier_size = fitted(magnifier.size, symbol_size);
        let field_height = self.field_height();
        let query_id = if self.compact { "browser.command.current-page-query" } else { "browser.command.query" };
        let close_button = self.shows_close_button.then(|| {
            let style = ButtonStyle::command_bar_close(&theme);
            chrome_button("browser.command.close", "xmark", style, PressEffect::Compress, true, &theme, window, cx)
                .role(Role::Button)
                .accessibility_id("browser.command.close")
                .aria_label(crate::ui::settings::strings::t("browser.command_bar.close"))
                .absolute()
                .right(FIELD_LEADING)
                .top((field_height - style.size) / 2.)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(CommandBarEvent::Dismissed)))
        });
        let (site_accessory, site_leading, site_trailing) = self.site_accessory(window, cx);
        let rows_empty = self.suggestions.is_empty();
        let answer = self.render_answer(window, cx);
        let rows: Vec<_> = self
            .suggestions
            .clone()
            .iter()
            .enumerate()
            .map(|(index, suggestion)| self.render_row(index, suggestion, window, cx).into_any_element())
            .collect();
        let margin = self.popup_margin();
        let panel = div()
            .id("command-bar")
            .key_context(KEY_CONTEXT)
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(CommandBarEvent::Dismissed)))
            // The field's Up and Down (and Control-P and Control-N, Command-Up and Command-Down on the Mac) move
            // the list's selection before the field moves its caret, as AppKit's command bar takes `moveUp:`.
            .capture_action(cx.listener(|this, _: &text_input::MoveUp, _, cx| {
                this.select(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &text_input::MoveDown, _, cx| {
                this.select(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &text_input::DocumentStart, _, cx| {
                this.select_group(false, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &text_input::DocumentEnd, _, cx| {
                this.select_group(true, cx);
                cx.stop_propagation();
            }))
            // Control-O, `insertNewlineIgnoringFieldEditor:`, opens the selected row as Return does.
            .capture_action(cx.listener(|this, _: &text_input::OpenLine, _, cx| {
                this.confirm(cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &RemoveSuggestion, _, cx| {
                if this.input.read(cx).has_marked_text() || this.answer_selected() || !this.remove(this.selected, cx) {
                    // Keep the field's ordinary Backspace or Cut when nothing was removed.
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|this, _: &text_input::Backspace, _, cx| {
                if !this.input.read(cx).has_marked_text()
                    && this.input.read(cx).text().is_empty()
                    && let Some(trigger) = this.site.end(true)
                {
                    this.change_scope(&trigger, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &SelectPreviousSuggestion, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNextSuggestion, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousGroup, _, cx| this.select_group(false, cx)))
            .on_action(cx.listener(|this, _: &SelectNextGroup, _, cx| this.select_group(true, cx)))
            .on_action(cx.listener(|this, _: &AcceptCommandBarTab, _, cx| this.accept_tab(cx)))
            .on_action(cx.listener(|this, _: &ConfirmWithInstantLinks, _, cx| {
                if this.searching_site() {
                    this.confirm(cx);
                } else if this.answer_selected() {
                    this.activate_answer(cx);
                } else if let Some(suggestion) = this.suggestions.get(this.selected).cloned() {
                    cx.emit(CommandBarEvent::ConfirmedWithInstantLinks(suggestion));
                }
            }))
            .on_action(cx.listener(|this, _: &DismissCommandBar, _, cx| {
                if this.input.read(cx).has_marked_text() {
                    cx.propagate();
                } else if let Some(text) = this.site.end(false) {
                    this.change_scope(&text, cx);
                } else {
                    cx.emit(CommandBarEvent::Dismissed);
                }
            }))
            .flex()
            .flex_col()
            .bg(theme.command_bar_surface)
            .map(|panel| {
                // The border is drawn over the panel, as AppKit strokes it, and takes no room.
                let border = div()
                    .absolute()
                    .inset_0()
                    .rounded(CORNER_RADIUS)
                    .border_1()
                    .border_color(theme.command_bar_panel_border);
                // The AppKit panel's shadow: 38 % black, a Gaussian of 40 pt, offset 18 pt, which a layer of an
                // unflipped view takes upward.
                let shadow = vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., 0.38),
                    offset: gpui::point(px(0.), -PANEL_SHADOW_RISE),
                    blur_radius: PANEL_SHADOW_BLUR,
                    spread_radius: px(0.),
                    inset: false,
                }];
                if self.in_popup && self.clear_popup {
                    panel.relative().size_full().rounded(CORNER_RADIUS).child(border).shadow(shadow)
                } else if self.in_popup && cfg!(target_os = "linux") {
                    panel.relative().size_full().rounded(CORNER_RADIUS).child(border)
                } else if self.in_popup {
                    panel.size_full()
                } else {
                    panel.relative().w(self.width).rounded(CORNER_RADIUS).child(border).shadow(shadow)
                }
            })
            .font_family(theme::ui_font_family())
            .child(
                div()
                    .relative()
                    .mt(field_top)
                    .mb(OUTER_PADDING - field_top)
                    .h(field_height)
                    .flex_none()
                    .child({
                        let bounds = self.magnifier_bounds.clone();
                        div()
                            .id("browser.command.search-menu")
                            .absolute()
                            .left(FIELD_LEADING)
                            .top((field_height - px(symbol_size)) / 2.)
                            .w(SYMBOL_WIDTH)
                            .h(px(symbol_size))
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(
                                svg()
                                    .path(magnifier.path)
                                    .w(magnifier_size.width)
                                    .h(magnifier_size.height)
                                    .text_color(theme.primary_text),
                            )
                            .child(
                                gpui::canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {})
                                    .absolute()
                                    .size_full(),
                            )
                            .when(self.search_menu && !self.searching_site(), |magnifier| {
                                magnifier
                                    // Its tooltip names the menu, as AppKit's magnifier's `toolTip` does: the system's
                                    // on the Mac.
                                    .child(tooltip::anchor(&self.tooltips.anchors, SEARCH_MENU_ID.into()))
                                    .child(system_tool_tip(&self.system_tool_tip))
                                    .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                                        if cfg!(target_os = "macos") {
                                            return;
                                        }
                                        let content = TooltipContent::new(crate::ui::settings::strings::t(
                                            "browser.command_bar.search_menu",
                                        ));
                                        tooltip::hover(
                                            this,
                                            SEARCH_MENU_ID.into(),
                                            TooltipTarget::Button,
                                            content,
                                            *hovered,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .role(Role::Button)
                                    .accessibility_id("browser.command.search-menu")
                                    .aria_label(crate::ui::settings::strings::t("browser.command_bar.search_menu"))
                                    // Its tooltip's text, which AppKit gives as its help.
                                    .aria_description(crate::ui::settings::strings::t(
                                        "browser.command_bar.search_menu",
                                    ))
                                    .on_mouse_down(
                                        gpui::MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            tooltip::dismiss(this, cx);
                                            this.menu_pressed = true;
                                            this.show_search_menu(window, cx);
                                        }),
                                    )
                                    // A press from assistive technology arrives as a click alone.
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if !std::mem::take(&mut this.menu_pressed) {
                                            this.show_search_menu(window, cx);
                                        }
                                    }))
                            })
                    })
                    .children(site_accessory)
                    .children(close_button)
                    .child(
                        div()
                            .id(query_id)
                            .role(Role::TextInput)
                            .accessibility_id(query_id)
                            .aria_label(self.placeholder())
                            .aria_value(self.input.read(cx).text().to_owned())
                            .absolute()
                            .left(FIELD_LEADING + SYMBOL_WIDTH + ROW_CONTENT_SPACING + site_leading)
                            .right(field_trailing(self.shows_close_button) + site_trailing)
                            .top((field_height - px(28.)) / 2.)
                            .h(px(28.))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .text_size(if self.compact { COMPACT_FONT_SIZE } else { FIELD_FONT_SIZE })
                            // Match the field editor's selection height inside the 28 pt slot.
                            .line_height(if self.compact { px(18.) } else { px(21.) })
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.primary_text)
                            .child(self.input.clone()),
                    ),
            )
            .when(!rows.is_empty() || answer.is_some(), |panel| {
                panel.child(
                    div().mx(px(11.)).h(px(1.)).flex_none().relative().child(
                        div()
                            .absolute()
                            .top(if self.compact { px(0.) } else { px(-1.) })
                            .w_full()
                            .h(px(1. / window.scale_factor()))
                            .bg(theme.command_bar_panel_border),
                    ),
                )
            })
            .children(answer)
            .when(!rows.is_empty(), |panel| {
                panel.child(
                    // A scroll area holding a table of one column, a row's button in its cell, as AppKit's table
                    // reads to assistive technology.
                    div()
                        .id("browser.command.suggestion-scroll")
                        .role(Role::ScrollView)
                        .aria_role_description("scroll area")
                        .accessibility_id("browser.command.suggestion-scroll")
                        .mx(px(9.))
                        // The rows scroll in their own frame, the list's insets outside it: a row past the last one
                        // shown neither shows in an inset nor takes the pointer there.
                        .mt(LIST_INSET - px(1.))
                        .mb(LIST_INSET + px(1.))
                        .flex_none()
                        .h(rows_height(rows.len().min(MAXIMUM_VISIBLE_SUGGESTIONS)))
                        .overflow_y_scroll()
                        .track_scroll(&self.list_scroll)
                        .child(
                            div()
                                .id("browser.command.suggestions")
                                .role(Role::Table)
                                .accessibility_id("browser.command.suggestions")
                                .aria_row_count(rows.len())
                                .aria_column_count(1)
                                .flex()
                                .flex_col()
                                .gap(ROW_SPACING)
                                .children(rows.into_iter().enumerate().map(|(index, row)| {
                                    div()
                                        .id(("suggestion-row", index))
                                        .role(Role::Row)
                                        .aria_row_index(index)
                                        .flex_none()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .id(("suggestion-cell", index))
                                                .role(Role::Cell)
                                                .aria_row_index(index)
                                                .aria_column_index(0)
                                                .flex()
                                                .flex_col()
                                                .child(row),
                                        )
                                })),
                        ),
                )
            })
            .when(rows_empty, |panel| panel.pb(OUTER_PADDING * if self.answer.is_some() { 2. } else { 1. }));
        if !(self.in_popup && self.clear_popup) {
            return panel.into_any_element();
        }
        // In a clear pop-up the panel lies inside the room for its shadow.
        div()
            .size_full()
            .pt(margin.top)
            .pr(margin.right)
            .pb(margin.bottom)
            .pl(margin.left)
            .child(panel)
            .into_any_element()
    }
}

/// The newest visits fill only the rows left after the current address and the recent tabs.
/// Their URLs, including the one on screen, must not appear a second time.
fn fill_recent_pages(
    mut rows: Vec<Suggestion>,
    current: Option<&str>,
    visits: impl FnOnce(u32) -> Vec<openarc_core::search::history::CoreHistorySuggestion>,
) -> Vec<Suggestion> {
    if rows.len() >= MAXIMUM_VISIBLE_SUGGESTIONS {
        return rows;
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(current) = current {
        seen.insert(current.to_owned());
    }
    for row in &rows {
        if let Suggestion::Open { url, .. } | Suggestion::SwitchToTab { url, .. } = row {
            seen.insert(url.clone());
        }
    }
    for page in visits((MAXIMUM_VISIBLE_SUGGESTIONS + usize::from(current.is_some())) as u32) {
        if page.url_string.is_empty() || !seen.insert(page.url_string.clone()) {
            continue;
        }
        rows.push(Suggestion::Open {
            url: page.url_string,
            title: page.title,
            detail: page.detail,
            kind: OpenKind::History,
        });
        if rows.len() == MAXIMUM_VISIBLE_SUGGESTIONS {
            break;
        }
    }
    rows
}

/// ThirdParty/gpui/patches/0075: a label's box may be shorter than its font's line, as the "Switch to Tab" label's is.
#[test]
fn one_line_of_text_is_clipped_only_at_its_sides() {
    use gpui::{Bounds, Refineable as _, Styled as _, div, point, px, size};
    let bounds = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(18.)));
    let mask = |mut element: gpui::Div| {
        let mut style = gpui::Style::default();
        style.refine(element.style());
        style.overflow_mask(bounds, px(16.)).unwrap().bounds
    };
    let line = mask(div().truncate());
    assert_eq!((line.left(), line.right()), (px(10.), px(110.)));
    assert_eq!((line.top(), line.bottom()), (px(2.), px(56.)));
    assert_eq!(mask(div().overflow_hidden().whitespace_nowrap()), line);
    assert_eq!(mask(div().overflow_hidden()), bounds);
    assert_eq!(mask(div().overflow_hidden().line_clamp(3).text_ellipsis()), bounds);
}

#[test]
fn centered_panel_keeps_its_optical_offset_and_short_window_clearance() {
    assert_eq!(top_inset(px(1410.)), px(536.5));
    assert_eq!(top_inset(px(860.)), px(261.5));
    assert_eq!(top_inset(px(320.)), px(8.));
}

#[test]
fn small_window_rows_use_plain_selection_and_the_history_symbol() {
    for theme in [Theme::light(), Theme::dark()] {
        let tint = theme.command_bar_neutral_selection;
        assert_eq!(
            row_selection(&theme, None),
            (theme.command_bar_suggestion_selected, theme.command_bar_row_selected_text)
        );
        assert_eq!(row_selection(&theme, Some(tint)), (tint, gpui::white().into()));
    }
    assert_eq!(OpenKind::History.symbol(), "clock");
    assert_eq!(OpenKind::Bookmark.symbol(), "star");
    assert_eq!(OpenKind::Url.symbol(), "globe");
    assert_eq!(OpenKind::Search.symbol(), "magnifyingglass");
}

#[test]
fn panel_search_reserves_the_close_button_before_the_site_hint() {
    assert_eq!(field_trailing(false), FIELD_LEADING);
    for width in [px(464.), px(490.)] {
        let close_left = width - FIELD_LEADING - COMMAND_BAR_CLOSE_SIZE;
        let hint_right = width - field_trailing(true);
        assert_eq!(hint_right + ROW_CONTENT_SPACING, close_left);
    }
}

#[test]
fn visits_fill_the_empty_rows_after_recent_tabs_without_repeating_the_current_page() {
    let visit = |url: &str| openarc_core::search::history::CoreHistorySuggestion {
        title: url.into(),
        url_string: url.into(),
        detail: None,
        icon: None,
    };
    let first = Suggestion::SwitchToTab { tab: "tab".into(), url: "opened".into(), title: "Tab".into(), space: None };
    let rows = fill_recent_pages(vec![first.clone()], Some("shown"), |count| {
        assert_eq!(count, 6);
        ["opened", "shown", "first", "first", "second"].map(visit).into()
    });
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], first);
    assert!(matches!(&rows[1], Suggestion::Open { kind: OpenKind::History, url, .. } if url == "first"));
    assert!(matches!(&rows[2], Suggestion::Open { kind: OpenKind::History, url, .. } if url == "second"));
    assert_eq!(fill_recent_pages(vec![first; 5], None, |_| panic!("no room for history")).len(), 5);
    assert_eq!(
        fill_recent_pages(Vec::new(), None, |count| {
            assert_eq!(count, 5);
            ["a", "b", "c", "d", "e", "f"].map(visit).into()
        })
        .len(),
        5
    );
}

#[cfg(test)]
mod group_tests {
    use super::{OpenKind, Suggestion, field_text, list_groups};

    #[test]
    fn ai_search_opens_the_selected_provider_without_completing_or_fetching_the_query() {
        let query = "explain swift 6 & #";
        for (in_window, chat) in [(true, false), (false, false), (false, true)] {
            let ask = super::ask_suggestion(query, in_window, chat, || {
                Some((super::CoreAiSearchProvider::DeepSeek, "browser.settings.ai_search_provider.deepseek"))
            })
            .unwrap();
            let row = super::ask_row(&ask, query);
            assert_eq!(
                row,
                Suggestion::Open {
                    url: "https://chat.deepseek.com/?q=explain%20swift%206%20%26%20%23".into(),
                    title: super::tf(
                        "browser.command_bar.ask_ai",
                        &[&super::t("browser.settings.ai_search_provider.deepseek")]
                    ),
                    kind: OpenKind::AiSearch(super::CoreAiSearchProvider::DeepSeek),
                    detail: Some(query.to_owned()),
                }
            );
            assert_eq!(field_text(&row), None);
            assert_eq!(super::page_icon_url(&row, Some(crate::profiles::WINDOW_PROFILE)), None);
            assert_eq!(list_groups(&[row]), vec![1]);
            assert!(super::ask_suggestion(query, in_window, chat, || None).is_none());
        }
    }

    #[test]
    fn ai_search_logos_are_bundled_for_every_provider_and_do_not_need_site_icons() {
        for &(provider, id, _) in crate::ui::settings::prefs::AI_SEARCH_PROVIDERS {
            let kind = OpenKind::AiSearch(provider);
            let icon = super::symbol(kind.symbol(), 14., super::Weight::Regular);
            let svg = crate::ui::symbols::load(&icon.path).unwrap();
            let tree = resvg::usvg::Tree::from_data(&svg, &Default::default()).unwrap();
            assert_eq!(kind.symbol(), format!("drawn.ask-{}", id.to_ascii_lowercase()));
            assert!(!tree.root().children().is_empty());
        }
    }

    #[test]
    fn ai_search_prefers_signed_in_chat_only_in_the_browser() {
        let query = "Что значит + & %?";
        let ask = super::ask_suggestion(query, true, true, || panic!("chat takes priority")).unwrap();
        assert_eq!(super::ask_row(&ask, query), Suggestion::Ask { prompt: query.to_owned() });
        assert!(super::ask_suggestion("  ", true, true, || panic!("empty query")).is_none());
    }

    #[test]
    fn shift_delete_offers_history_removal_before_the_field_edit() {
        use crate::ui::text_input;
        let mut bindings = text_input::key_bindings(super::super::primary_modifier());
        bindings.extend(super::key_bindings());
        let map = gpui::Keymap::new(bindings);
        let stack = [super::KEY_CONTEXT, text_input::KEY_CONTEXT].map(|key| gpui::KeyContext::parse(key).unwrap());
        let (shortcut, fallback): (_, &dyn gpui::Action) = if cfg!(target_os = "macos") {
            ("shift-backspace", &text_input::Backspace)
        } else {
            ("shift-delete", &text_input::Cut)
        };
        let stroke = [gpui::Keystroke::parse(shortcut).unwrap()];
        let actions = map.bindings_for_input(&stroke, &stack).0;
        assert!(actions[0].action().partial_eq(&super::RemoveSuggestion));
        assert!(actions[1].action().partial_eq(fallback));
        let other = map.bindings_for_input(&stroke, &stack[1..]).0;
        assert!(other[0].action().partial_eq(fallback));
        let plain = [gpui::Keystroke::parse("backspace").unwrap()];
        assert!(map.bindings_for_input(&plain, &stack).0[0].action().partial_eq(&text_input::Backspace));
    }

    #[test]
    fn only_typing_resumes_inline_completion_after_repeated_deletes() {
        let complete = |typed, deleted| super::inline_completion_suffix("slate.example", typed, deleted);
        assert_eq!(complete("slate", false).as_deref(), Some(".example"));
        for remaining in ["slate", "slat", "sla", "sl"] {
            assert_eq!(complete(remaining, true), None);
        }
        assert_eq!(complete("sla", false).as_deref(), Some("te.example"));
    }

    #[test]
    fn private_and_other_profiles_never_ask_the_shared_icon_service_for_a_page() {
        let address = "https://example.test/fixture";
        for row in [
            Suggestion::Open { url: address.into(), title: String::new(), kind: OpenKind::Url, detail: None },
            Suggestion::Open { url: address.into(), title: String::new(), kind: OpenKind::History, detail: None },
            Suggestion::SwitchToTab { tab: "tab".into(), title: String::new(), url: address.into(), space: None },
        ] {
            assert_eq!(super::page_icon_url(&row, None), None);
            assert_eq!(super::page_icon_url(&row, Some("Profile 1")), None);
            assert_eq!(super::page_icon_url(&row, Some(crate::profiles::WINDOW_PROFILE)), Some(address));
        }
    }

    #[test]
    fn a_known_address_previews_as_a_page_without_requesting_an_icon() {
        let row = Suggestion::Open {
            url: "https://www.youtube.com/".into(),
            title: "youtube.com".into(),
            kind: OpenKind::KnownAddress,
            detail: None,
        };
        assert_eq!(super::page_icon_url(&row, Some(crate::profiles::WINDOW_PROFILE)), None);
        assert_eq!(super::row_id(&row), "url||youtube.com|https://www.youtube.com/|");
        let text = field_text(&row).unwrap();
        assert_eq!(super::inline_completion_suffix(&text, "you", false).as_deref(), Some("tube.com"));
        assert_eq!(list_groups(&[row]), [0]);
    }

    #[test]
    fn group_navigation_preserves_pages_between_commands_and_leaves_the_query_for_actions() {
        let open = |kind| Suggestion::Open { url: String::new(), title: String::new(), kind, detail: None };
        let rows = [
            open(OpenKind::Search),
            Suggestion::Ask { prompt: String::new() },
            open(OpenKind::ActionUrl),
            open(OpenKind::History),
            open(OpenKind::Bookmark),
            open(OpenKind::Url),
            open(OpenKind::ActionUrl),
        ];
        let groups = list_groups(&rows);
        assert_eq!(groups, [1, 1, 2, 0, 0, 0, 2]);
        assert_eq!(openarc_core::command_bar::command_bar_group_target(groups.clone(), 2, true), 3);
        assert_eq!(openarc_core::command_bar::command_bar_group_target(groups, 6, false), 3);
        assert_eq!(field_text(&rows[2]), None);
        assert!(field_text(&rows[5]).is_some());
    }
}

#[cfg(test)]
mod tab_search_tests {
    use super::{CoreSearchDocument, CoreSearchIndex, TabSearch};

    #[test]
    fn typing_keeps_the_tabs_index_until_a_tab_changes() {
        let tab = |title: &str, url: &str| CoreSearchDocument {
            title: title.into(),
            url_string: url.into(),
            visit_count: 0,
            typed_count: 0,
            last_visit: 0.,
        };
        let first = vec![tab("Orange", "https://one.example/"), tab("Apple", "https://two.example/")];
        let renamed = vec![tab("Orange", "https://one.example/"), tab("Orange juice", "https://two.example/")];
        let moved = vec![renamed[1].clone(), renamed[0].clone()];
        let navigated = vec![tab("Orange juice", "https://new.example/"), moved[1].clone()];
        let removed = vec![navigated[0].clone()];
        let duplicate = vec![navigated[0].clone(), navigated[0].clone()];
        let mut search = TabSearch::default();
        let mut kept = None;
        for (tabs, builds) in [
            (&first, true),
            (&first, false),
            (&renamed, true),
            (&renamed, false),
            (&moved, true),
            (&navigated, true),
            (&removed, true),
            (&duplicate, true),
            (&duplicate, false),
            (&first, true),
        ] {
            for (step, query) in ["o", "or", "orange", "apple", "two", "new"].into_iter().enumerate() {
                let fresh = CoreSearchIndex::build(tabs.clone()).search(query.into(), 6, 0., None);
                assert_eq!(search.search(tabs.clone(), query, 6), fresh, "{query}");
                // The index keeps the very documents it was built from.
                let indexed = search.index.as_ref().unwrap().documents();
                assert_eq!(indexed, tabs.as_slice());
                let documents = indexed.as_ptr();
                if step > 0 || !builds {
                    assert_eq!(kept, Some(documents), "{query}");
                }
                kept = Some(documents);
            }
        }
        assert!(search.search(Vec::new(), "orange", 6).is_empty());
        assert!(search.search(duplicate.clone(), "orange", 0).is_empty());
        assert_eq!(search.search(duplicate.clone(), "orange", 1), [0]);
        assert_eq!(search.search(duplicate, "orange", 6), [0, 1]);
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::{ROW_HEIGHT, ROW_SPACING, moves_to_answer, revealed_top, rows_height};
    use gpui::px;

    #[test]
    fn up_from_the_top_row_reaches_the_answer() {
        // Up from the top row selects the answer; from a lower row it moves up a row.
        assert!(moves_to_answer(false, 0, 5, -1));
        assert!(!moves_to_answer(false, 2, 5, -1));
        assert!(!moves_to_answer(false, 0, 5, 1));
        // On the answer, Up stays and Down leaves for the top row.
        assert!(moves_to_answer(true, 0, 5, -1));
        assert!(!moves_to_answer(true, 0, 5, 1));
        // With no rows, the answer is the only stop.
        assert!(moves_to_answer(false, 0, 0, 1));
        assert!(moves_to_answer(true, 0, 0, 1));
    }

    #[test]
    fn the_list_scrolls_the_least_that_shows_the_selected_row() {
        let stride = ROW_HEIGHT + ROW_SPACING;
        // Removing the last suggestion clears any previous offset.
        assert_eq!(revealed_top(0, 0, stride), px(0.));
        let window = rows_height(5);
        // A row in view keeps the scroll.
        assert_eq!(revealed_top(2, 5, px(0.)), px(0.));
        // The sixth row brings its bottom to the frame's bottom, the second row's top to its top.
        assert_eq!(revealed_top(5, 5, px(0.)), stride * 5. + ROW_HEIGHT - window);
        assert_eq!(revealed_top(5, 5, px(0.)), stride);
        // A row above comes to the top.
        assert_eq!(revealed_top(1, 5, stride * 3.), stride);
    }
}

#[cfg(test)]
mod row_id_tests {
    use super::{OpenKind, Suggestion, current_row, row_id};

    #[test]
    fn a_refresh_does_not_redirect_a_press_to_another_history_row() {
        let visit = |url: &str| Suggestion::Open {
            url: url.into(),
            title: "Same title".into(),
            kind: OpenKind::History,
            detail: None,
        };
        let pressed = row_id(&visit("https://first.test/"));
        let rows = [visit("https://second.test/"), visit("https://first.test/")];
        assert_eq!(current_row(&rows, &pressed), Some(1));
        assert_eq!(current_row(&rows[..1], &pressed), None);
    }

    #[test]
    fn rows_are_named_by_kind_command_title_address_and_tab() {
        let page = Suggestion::Open {
            url: "openarc://password-manager/passwords".to_owned(),
            title: "Open Passwords".to_owned(),
            kind: OpenKind::ActionUrl,
            detail: Some("openarc://password-manager/passwords".to_owned()),
        };
        assert_eq!(row_id(&page), "url||Open Passwords|openarc://password-manager/passwords|");
        let command = Suggestion::Command {
            plugin: String::new(),
            command: "newNote".to_owned(),
            title: "New Note".to_owned(),
            detail: String::new(),
            symbol: "note.text".to_owned(),
            shortcut: None,
        };
        assert_eq!(row_id(&command), "command|newNote|New Note||");
        assert_eq!(
            row_id(&Suggestion::Ask { prompt: "a b".to_owned() }),
            "aiSearch||Ask in Chat|openarc://chat/?ask=a%20b|"
        );
    }
}

#[cfg(test)]
mod compact_tests {
    use super::{COMPACT_VIEWPORT_PADDING, TAB_MINIMUM_WIDTH, compact_frame, tab_frame};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn opens_in_the_sidebar_address_place() {
        let pill = Bounds::new(point(px(8.), px(46.)), size(px(212.), px(34.)));
        // A short address: twice the narrowest sidebar.
        assert_eq!(compact_frame(pill, px(1280.), px(228.), px(80.), false), (px(8.), px(46.), px(456.)));
        // A long one: half the window at most.
        assert_eq!(compact_frame(pill, px(1280.), px(228.), px(900.), false), (px(8.), px(46.), px(640.)));
        // In between: its text and 104 pt.
        assert_eq!(compact_frame(pill, px(1280.), px(228.), px(400.), false), (px(8.), px(46.), px(504.)));
    }

    #[test]
    fn a_right_sidebar_anchors_the_trailing_edge() {
        let pill = Bounds::new(point(px(1060.), px(46.)), size(px(212.), px(34.)));
        let (x, _, width) = compact_frame(pill, px(1280.), px(228.), px(80.), false);
        assert_eq!((x, width), (px(1272.) - px(456.), px(456.)));
    }

    #[test]
    fn a_tabs_address_has_room_to_type() {
        let tab = |x: f32, width: f32| Bounds::new(point(px(x), px(5.)), size(px(width), px(32.)));
        assert_eq!(tab_frame(tab(300., 380.), px(1280.)), (px(300.), px(5.), TAB_MINIMUM_WIDTH));
        let (x, _, width) = tab_frame(tab(420., 180.), px(640.));
        assert_eq!((x + width, width), (px(640.) - COMPACT_VIEWPORT_PADDING, TAB_MINIMUM_WIDTH));
    }

    #[test]
    fn the_toolbar_address_keeps_its_width() {
        let field = Bounds::new(point(px(400.), px(8.)), size(px(480.), px(28.)));
        assert_eq!(compact_frame(field, px(1280.), px(228.), px(900.), true), (px(400.), px(8.), px(480.)));
    }
}
