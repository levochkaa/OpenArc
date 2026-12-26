//! Desktop chat. The panel has a 32 pt header with the chat's title, the earlier
//! chats, the models, New Chat and Hide Chat; before the assistant is installed and signed in, the steps to get
//! there; then the conversation in a centered column (720 pt at most) and the message field under it, with the
//! model, the reasoning level, Fast and Send or Stop. Each step shows as a row, its result in the row's tooltip; a
//! question the agent waits on shows as a card with its answers. A page `show_html` showed shows inline, a page of
//! the window's engine under its title and Open in Tab, which opens it from the chat's folder with the whole browser;
//! its document carries the policy that keeps it off the network (`openarc_core::chat::html`). The messages' and answers' text selects by a
//! drag, a paragraph at a time, and Copy takes it.

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    Focusable as _, FontStyle, FontWeight, Hsla, MouseButton, Pixels, Rgba, ScrollHandle, SharedString, StyledText,
    TextRun, UnderlineStyle, WeakEntity, Window, actions, div, prelude::*, px, svg,
};
use openarc_core::{
    chat::{
        models::ModelChoice,
        transcript::{Item, Question, Text, Tool, ToolState},
    },
    notes::markdown::{self as note_markdown, CoreNoteBlock},
};

use crate::{
    chat::{Account, Chats, InstallState, SessionState},
    engine::{PageEngine, PageId},
    platform::PageSurface,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button, chrome_button_hovered},
        code_editor::{CodeEditor, CodeEditorEvent},
        settings::{
            controls::{self, Colors},
            strings::{t, tf},
        },
        symbols::{Weight, symbol},
        theme::{self, Theme},
        tooltip::{self, TooltipContent, TooltipTarget},
    },
};

actions!(chat_view, [CopySelection, ToggleDictation, CancelDictation]);

/// The key context of the message field, which dictation's keys answer in.
const COMPOSER_CONTEXT: &str = "ChatComposer";

/// The key context of the conversation, which Copy answers in.
const TRANSCRIPT_CONTEXT: &str = "ChatTranscript";

/// Copy in the conversation; `primary` is "cmd" on macOS and "ctrl" elsewhere.
pub(crate) fn key_bindings(primary: &str) -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new(crate::ui::keys(format!("{primary}-c")), CopySelection, Some(TRANSCRIPT_CONTEXT)),
        gpui::KeyBinding::new(crate::ui::keys(format!("{primary}-shift-d")), ToggleDictation, Some(COMPOSER_CONTEXT)),
        gpui::KeyBinding::new("escape", CancelDictation, Some(COMPOSER_CONTEXT)),
    ]
}

fn dictation_shortcut(keys: &gpui::Keystroke, focused: bool) -> bool {
    let m = keys.modifiers;
    let primary = if cfg!(target_os = "macos") { m.platform && !m.control } else { m.control && !m.platform };
    focused && primary && m.shift && !m.alt && keys.key.eq_ignore_ascii_case("d")
}

/// Dictation in the message field (`BrowserChatDictationBar.Mode`).
enum Dictation {
    Idle,
    Recording {
        #[cfg(target_os = "macos")]
        recorder: openarc_native::chat::Recorder,
        #[cfg(not(target_os = "macos"))]
        recorder: openarc_native::microphone::Recorder,
        started: crate::clock::Instant,
        levels: Vec<f32>,
        _tick: gpui::Task<()>,
    },
    Transcribing {
        _task: gpui::Task<()>,
    },
    Failed(String),
}

impl Dictation {
    fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

/// The text selected in the conversation: a stretch of one paragraph, `key` naming it.
struct Selected {
    key: String,
    anchor: usize,
    head: usize,
    text: String,
    dragging: bool,
}

impl Selected {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn selected_text(&self) -> Option<&str> {
        let range = self.range();
        (!range.is_empty()).then(|| self.text.get(range)).flatten()
    }
}

/// What a paragraph needs to take part in the selection.
#[derive(Clone)]
struct Selection {
    selected: Rc<RefCell<Option<Selected>>>,
    view: WeakEntity<ChatView>,
    focus: FocusHandle,
    highlight: Hsla,
}

/// `runs` with the background of `range` filled, split at its ends.
fn highlighted(runs: Vec<TextRun>, range: Range<usize>, background: Hsla) -> Vec<TextRun> {
    let mut out = Vec::new();
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let cuts = [start, range.start.clamp(start, end), range.end.clamp(start, end), end];
        for (index, pair) in cuts.windows(2).enumerate() {
            if pair[1] > pair[0] {
                let mut piece = run.clone();
                piece.len = pair[1] - pair[0];
                if index == 1 {
                    piece.background_color = Some(background);
                }
                out.push(piece);
            }
        }
        start = end;
    }
    out
}

/// A paragraph whose text a drag selects and whose links a click opens.
fn selectable_text(
    key: String,
    content: String,
    runs: Vec<TextRun>,
    links: Vec<(Range<usize>, String)>,
    on_link: Rc<dyn Fn(String, &mut Window, &mut App)>,
    selection: &Selection,
) -> AnyElement {
    let range = selection.selected.borrow().as_ref().filter(|selected| selected.key == key).map(Selected::range);
    let runs = match range {
        Some(range) if !range.is_empty() => highlighted(runs, range, selection.highlight),
        _ => runs,
    };
    let styled = StyledText::new(content.clone()).with_runs(runs);
    let layout = styled.layout().clone();
    let (down_layout, move_layout) = (layout.clone(), layout);
    let (down, moved, up) = (selection.clone(), selection.clone(), selection.clone());
    let (down_key, move_key, up_key) = (key.clone(), key.clone(), key.clone());
    div()
        .id(SharedString::from(key))
        .cursor(CursorStyle::IBeam)
        .child(styled)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let index = down_layout.index_for_position(event.position).unwrap_or_else(|index| index);
            *down.selected.borrow_mut() = Some(Selected {
                key: down_key.clone(),
                anchor: index,
                head: index,
                text: content.clone(),
                dragging: true,
            });
            window.focus(&down.focus, cx);
            down.view.update(cx, |_, cx| cx.notify()).ok();
        })
        .on_mouse_move(move |event, _, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let index = move_layout.index_for_position(event.position).unwrap_or_else(|index| index);
            let changed = {
                let mut selected = moved.selected.borrow_mut();
                match selected.as_mut().filter(|selected| selected.key == move_key && selected.dragging) {
                    Some(selected) if selected.head != index => {
                        selected.head = index;
                        true
                    }
                    _ => false,
                }
            };
            if changed {
                moved.view.update(cx, |_, cx| cx.notify()).ok();
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
            let clicked = {
                let mut selected = up.selected.borrow_mut();
                let Some(current) = selected.as_mut().filter(|selected| selected.key == up_key) else { return };
                current.dragging = false;
                let clicked = (current.anchor == current.head).then_some(current.head);
                if clicked.is_some() {
                    *selected = None;
                }
                clicked
            };
            // A click, not a drag, on a link opens it.
            if let Some(index) = clicked
                && let Some((_, link)) = links.iter().find(|(range, _)| range.contains(&index))
            {
                on_link(link.clone(), window, cx);
            }
            up.view.update(cx, |_, cx| cx.notify()).ok();
        })
        .into_any_element()
}

const COLUMN_WIDTH: f32 = 720.;
/// A shown page's height in the conversation.
const HTML_HEIGHT: f32 = 360.;

// Only an embedded preview uses its document title as a size signal. All engines carry title changes,
// including those caused by interaction after the initial load. The header keeps the tool's title.
pub(super) const HEIGHT_PREFIX: &str = "openarc-preview-height:";

fn inline_document(document: &str) -> String {
    let mut prepared = openarc_core::chat::html::prepared(document);
    let observer = r#"<script>
    addEventListener('DOMContentLoaded', () => {
        let last;
        new ResizeObserver(() => {
            const height = Math.ceil(document.documentElement.getBoundingClientRect().height);
            if (height > 0 && height !== last) {
                last = height;
                document.title = 'openarc-preview-height:' + height;
            }
        }).observe(document.documentElement);
    }, { once: true });
    </script>"#;
    if let Some(at) = prepared.find("</style>") {
        prepared.insert_str(at + "</style>".len(), observer);
    }
    prepared
}

fn preview_height(title: &str) -> Option<f32> {
    let height = title.strip_prefix(HEIGHT_PREFIX)?.parse::<u32>().ok()?;
    (height > 0).then(|| height.clamp(24, 1600) as f32)
}

/// What the pages `show_html` shows need of the window: its engine, and how a page's view leaves the window's keys.
pub(crate) struct HtmlPages {
    pub engine: Rc<dyn PageEngine>,
    pub reserve: fn(&gpui::NativeView),
}

/// A page `show_html` showed, by its call.
struct HtmlPage {
    page: PageId,
    height: f32,
    surface: PageSurface,
}
const HEADER_HEIGHT: f32 = 32.;
const HEADER_PADDING: f32 = 6.;

/// The message field's line, and the most lines it shows before it scrolls.
const LINE: f32 = 20.;
const MAXIMUM_LINES: f32 = 8.;
const MODELS_WIDTH: f32 = 260.;
const MODELS_ROW: f32 = 22.;

/// What the panel asks of its window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChatViewEvent {
    Toggle,
    NewChat,
    Select(String),
    Delete(String),
    OpenLink(String),
}

pub(crate) struct ChatView {
    chrome: Theme,
    floating: bool,
    /// The header's Show or Hide Chat button's tooltip, the window's kind, with the shortcut's keys.
    tooltips: tooltip::Tooltips,
    chat: Option<String>,
    editor: Entity<CodeEditor>,
    scroll: ScrollHandle,
    /// The chat whose agent this panel started, so it starts once.
    started: Option<String>,
    /// What the conversation showed last, to keep it at its end as it grows.
    shown: (usize, usize),
    models_open: bool,
    /// Takes Escape while the list of models shows, wherever in the window the keyboard is.
    models_escape: Option<gpui::Subscription>,
    /// The text selected in the conversation, and the keyboard focus Copy answers with.
    selected: Rc<RefCell<Option<Selected>>>,
    transcript_focus: FocusHandle,
    dictation: Dictation,
    html: Option<HtmlPages>,
    html_pages: HashMap<String, HtmlPage>,
    /// Pages asked to close, kept until the engine says they did.
    closing_pages: Vec<(PageId, PageSurface)>,
    _subscription: gpui::Subscription,
    _dictation_keys: gpui::Subscription,
}

impl EventEmitter<ChatViewEvent> for ChatView {}

impl ChatView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = CodeEditor::new("", 15., (0., 0.), window, cx);
            editor.font_family = Some(theme::ui_font_family().into());
            editor.submits = true;
            editor.set_line_height(LINE);
            editor.accessibility = Some(("browser.chat.message".into(), t("browser.chat.placeholder").into()));
            editor
        });
        let subscription = cx.subscribe(&editor, |this, _, event: &CodeEditorEvent, cx| match event {
            CodeEditorEvent::Submitted => match this.dictation {
                // Return while dictating ends it and sends the words.
                Dictation::Recording { .. } => this.finish_dictation(true, cx),
                Dictation::Failed(_) => {
                    this.dictation = Dictation::Idle;
                    cx.notify();
                }
                Dictation::Transcribing { .. } => {}
                Dictation::Idle => this.send(cx),
            },
            CodeEditorEvent::Changed => cx.notify(),
            CodeEditorEvent::Blurred => {}
        });
        // In the composer, dictation takes precedence over Show Toolbar.
        let this = cx.entity().downgrade();
        let field = editor.read(cx).focus_handle(cx);
        let dictation_keys = cx.intercept_keystrokes(move |event, window, cx| {
            if dictation_shortcut(&event.keystroke, field.is_focused(window)) {
                cx.stop_propagation();
                this.update(cx, |this, cx| this.toggle_dictation(cx)).ok();
            }
        });
        Self {
            chrome: Theme::for_window(window),
            floating: false,
            tooltips: tooltip::Tooltips::default(),
            chat: None,
            editor,
            scroll: ScrollHandle::new(),
            started: None,
            shown: (0, 0),
            models_open: false,
            models_escape: None,
            selected: Rc::default(),
            transcript_focus: cx.focus_handle(),
            dictation: Dictation::Idle,
            html: None,
            html_pages: HashMap::new(),
            closing_pages: Vec::new(),
            _subscription: subscription,
            _dictation_keys: dictation_keys,
        }
    }

    pub(super) fn set_chrome(&mut self, theme: Theme, floating: bool) {
        self.floating = floating;
        self.chrome = theme;
    }

    /// The header's Show or Hide Chat button in the window, once the panel has been laid out.
    pub(crate) fn toggle_bounds(&self) -> Option<gpui::Bounds<Pixels>> {
        self.tooltips.anchors.borrow().get("browser.chat-panel.toggle").copied()
    }

    pub(crate) fn page_count(&self) -> usize {
        self.html_pages.len()
    }

    pub(crate) fn set_html_pages(&mut self, pages: HtmlPages) {
        self.html = Some(pages);
    }

    /// The engine made or closed a page: a shown page's is this panel's to place or let go.
    pub(crate) fn page_event(&mut self, page: PageId, closed: bool) {
        if closed {
            self.closing_pages.retain(|(closing, _)| *closing != page);
        } else if let Some(shown) = self.html_pages.values().find(|shown| shown.page == page) {
            shown.surface.page_created();
            if let Some(html) = &self.html {
                html.engine.set_hidden(page, false);
                #[cfg(target_os = "linux")]
                shown.surface.inherit_occlusion();
            }
        }
    }

    pub(super) fn resize_preview(&mut self, page: PageId, title: &str, cx: &mut Context<Self>) {
        if let Some(height) = preview_height(title)
            && let Some(shown) = self.html_pages.values_mut().find(|shown| shown.page == page)
            && shown.height != height
        {
            shown.height = height;
            cx.notify();
        }
    }

    fn close_html_page(&mut self, id: &str) {
        let Some(shown) = self.html_pages.remove(id) else { return };
        if let Some(html) = &self.html {
            shown.surface.yield_focus();
            shown.surface.hide();
            html.engine.close(shown.page);
        }
        self.closing_pages.push((shown.page, shown.surface));
    }

    fn close_html_pages(&mut self) {
        let ids: Vec<String> = self.html_pages.keys().cloned().collect();
        for id in ids {
            self.close_html_page(&id);
        }
    }

    /// Like an Easel, pass the surfaces of pages still closing to the departing window.
    pub(super) fn release_pages(&mut self) -> Vec<(PageId, PageSurface)> {
        self.close_html_pages();
        std::mem::take(&mut self.closing_pages)
    }

    /// Each page `show_html` showed in the chat has its page; pages of calls no longer shown close.
    fn sync_html_pages(&mut self, wanted: &[(String, String, String)], window: &mut Window, cx: &mut Context<Self>) {
        let gone: Vec<String> =
            self.html_pages.keys().filter(|id| !wanted.iter().any(|(wanted, _, _)| wanted == *id)).cloned().collect();
        for id in gone {
            self.close_html_page(&id);
        }
        let Some(html) = &self.html else { return };
        let (engine, reserve) = (html.engine.clone(), html.reserve);
        let Some(folder) = cx.try_global::<Chats>().map(|chats| chats.files.root.join("Pages")) else { return };
        for (id, document, _) in wanted {
            if self.html_pages.contains_key(id) {
                continue;
            }
            let file = folder.join(format!("{}.html", id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")));
            let written =
                std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, inline_document(document)));
            if written.is_err() {
                continue;
            }
            let surface = match PageSurface::new(window, cx, reserve) {
                Ok(surface) => surface,
                Err(error) => {
                    log::error!("no page surface for a chat's page: {error:#}");
                    return;
                }
            };
            surface.set_background(Hsla::from(Theme::for_window(window).content_background), cx);
            // The conversation scrolls: the page is cut to where it shows.
            surface.set_clips_where_shown(true, cx);
            // The panel is drawn over the window's pages, but not over its own.
            surface.set_in_panel(true);
            // A page that keeps no data, where the engine has them, as the Mac app's own web view for it: no cookies,
            // storage or sign-ins of the browser's.
            let url = file_url(&file);
            // SAFETY: the surface's handle is live while the surface is, which this panel keeps until the page closed.
            let page = unsafe {
                if engine.has_private_pages() {
                    engine.create_private_page(surface.parent(), &url, false)
                } else {
                    engine.create_page_in_profile(surface.parent(), (600, HTML_HEIGHT as i32), &url, false, None)
                }
            };
            let Some(page) = page else { continue };
            surface.set_page(page, engine.clone());
            // It shows as long as the conversation does, as a tab's page does while shown.
            engine.set_hidden(page, false);
            #[cfg(target_os = "linux")]
            surface.inherit_occlusion();
            self.html_pages.insert(id.clone(), HtmlPage { page, surface, height: HTML_HEIGHT });
        }
    }

    pub(crate) fn show(&mut self, chat: &str, cx: &mut Context<Self>) {
        if self.chat.as_deref() != Some(chat) {
            self.cancel_dictation(cx);
            self.close_html_pages();
            self.chat = Some(chat.to_owned());
            self.shown = (0, 0);
            self.close_models(cx);
            self.scroll.scroll_to_bottom();
        }
        crate::chat::refresh_account(cx);
        cx.notify();
    }

    fn open_models(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.models_open = true;
        if let Some(chat) = &self.chat {
            crate::chat::refresh_models(chat.clone(), cx);
        }
        let view = cx.entity().downgrade();
        let owner = window.window_handle();
        self.models_escape = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == owner
                && event.keystroke.key == "escape"
                && !event.keystroke.modifiers.modified()
            {
                view.update(cx, |this, cx| this.close_models(cx)).ok();
                cx.stop_propagation();
            }
        }));
        cx.notify();
    }

    pub(super) fn close_models(&mut self, cx: &mut Context<Self>) {
        self.models_open = false;
        self.models_escape = None;
        cx.notify();
    }

    pub(crate) fn field_text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_owned()
    }

    /// Gives the message field the keyboard; false when the panel has none (signed out, no agent).
    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !ready(cx) {
            return false;
        }
        let handle = self.editor.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        true
    }

    /// ⌘⇧D (Ctrl+Shift+D) and the microphone button: start dictating, or end it and put its words in the field.
    fn toggle_dictation(&mut self, cx: &mut Context<Self>) {
        match self.dictation {
            Dictation::Idle | Dictation::Failed(_) => self.start_dictation(cx),
            Dictation::Recording { .. } => self.finish_dictation(false, cx),
            Dictation::Transcribing { .. } => {}
        }
    }

    fn start_dictation(&mut self, cx: &mut Context<Self>) {
        // Whisper is the only engine here: without its key nothing is recorded, as nothing could hear it.
        #[cfg(not(target_os = "macos"))]
        if crate::chat::dictation::key(cx).trim().is_empty() {
            self.dictation = Dictation::Failed(t("browser.chat.dictation_missing_key"));
            cx.notify();
            return;
        }
        #[cfg(target_os = "macos")]
        let recording = openarc_native::chat::Recorder::start();
        #[cfg(not(target_os = "macos"))]
        let recording = openarc_native::microphone::start();
        self.dictation = match recording {
            Ok(recorder) => {
                // The voice's levels move the bar a few times a second.
                let tick = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
                        let going = this
                            .update(cx, |this, cx| {
                                if let Dictation::Recording { recorder, levels, .. } = &mut this.dictation {
                                    #[cfg(target_os = "macos")]
                                    if let Some(Err(message)) = recorder.result() {
                                        this.dictation = Dictation::Failed(message);
                                        cx.notify();
                                        return false;
                                    }
                                    levels.push(recorder.level());
                                    let excess = levels.len().saturating_sub(48);
                                    levels.drain(..excess);
                                    cx.notify();
                                    true
                                } else {
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if !going {
                            break;
                        }
                    }
                });
                Dictation::Recording {
                    recorder,
                    started: crate::clock::Instant::now(),
                    levels: Vec::new(),
                    _tick: tick,
                }
            }
            Err(_) => Dictation::Failed(t("browser.chat.dictation_no_input")),
        };
        cx.notify();
    }

    /// Switching conversations, dismissing the panel or cancelling drops the transcription task.
    fn finish_dictation(&mut self, send: bool, cx: &mut Context<Self>) {
        if !matches!(self.dictation, Dictation::Recording { .. }) {
            return;
        }
        let Dictation::Recording { recorder, .. } = std::mem::replace(&mut self.dictation, Dictation::Idle) else {
            return;
        };
        #[cfg(not(target_os = "macos"))]
        let samples = recorder.stop();
        #[cfg(target_os = "macos")]
        recorder.finish();
        let task = cx.spawn(async move |this, cx| {
            #[cfg(not(target_os = "macos"))]
            let result = crate::chat::dictation::transcribe(samples, cx).await;
            #[cfg(target_os = "macos")]
            let result = loop {
                if let Some(result) = recorder.result() {
                    break result;
                }
                cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
            };
            this.update(cx, |this, cx| {
                match result {
                    Ok(text) => {
                        this.dictation = Dictation::Idle;
                        this.editor.update(cx, |editor, cx| {
                            editor.insert_dictation(&text, cx);
                        });
                        if send {
                            this.send(cx);
                        }
                    }
                    Err(message) => this.dictation = Dictation::Failed(message),
                }
                cx.notify();
            })
            .ok();
        });
        self.dictation = Dictation::Transcribing { _task: task };
        cx.notify();
    }

    pub(super) fn cancel_dictation(&mut self, cx: &mut Context<Self>) {
        if !self.dictation.is_idle() {
            // Dropping the recorder stops the microphone; nothing goes anywhere.
            self.dictation = Dictation::Idle;
            cx.notify();
        }
    }

    /// The bar in the field's place while dictating (`BrowserChatDictationBar`): Cancel, a red dot, the time, the
    /// voice's levels and Done; the error, until Cancel.
    fn render_dictation(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let style = ButtonStyle { size: px(28.), symbol_size: 13., ..ButtonStyle::chrome(theme) };
        let cancel = chrome_button(
            "browser.chat.dictation-cancel",
            "xmark",
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
        )
        .role(gpui::Role::Button)
        .accessibility_id("browser.chat.dictation-cancel")
        .aria_label(SharedString::from(t("browser.chat.dictation_cancel")))
        .flex_none()
        .on_click(cx.listener(|this, _, _, cx| this.cancel_dictation(cx)));
        let middle: AnyElement = match &self.dictation {
            Dictation::Recording { started, levels, .. } => {
                let seconds = started.elapsed().as_secs();
                let bars = levels.iter().map(|level| {
                    div().w(px(2.)).h(px((2. + level * 18.).round())).rounded(px(1.)).bg(theme.secondary_text)
                });
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(8.)).rounded_full().bg(red()))
                    .child(label(
                        format!("{}:{:02}", seconds / 60, seconds % 60),
                        13.,
                        FontWeight::NORMAL,
                        theme.primary_text,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .h(px(20.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(2.))
                            .children(bars),
                    )
                    .into_any_element()
            }
            Dictation::Transcribing { .. } => {
                label(t("browser.chat.dictation_transcribing"), 13., FontWeight::NORMAL, theme.secondary_text)
                    .flex_1()
                    .into_any_element()
            }
            Dictation::Failed(message) => label(message.clone(), 12., FontWeight::NORMAL, red())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .into_any_element(),
            Dictation::Idle => div().into_any_element(),
        };
        let recording = matches!(self.dictation, Dictation::Recording { .. });
        let done = recording.then(|| {
            div()
                .id("browser.chat.dictation-done")
                .role(gpui::Role::Button)
                .accessibility_id("browser.chat.dictation-done")
                .px(px(8.))
                .h(px(28.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .hover(|style| style.bg(theme.sidebar_chrome_hover))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.primary_text)
                .child(t("browser.chat.dictation_done"))
                .on_click(cx.listener(|this, _, _, cx| this.finish_dictation(false, cx)))
        });
        div()
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .child(cancel)
            .child(middle)
            .children(done)
            .into_any_element()
    }

    /// Return or Send: the message goes, or with none while the agent works, Send stops it.
    fn send(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let text = self.editor.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.editor.update(cx, |editor, cx| editor.set_text("", cx));
        crate::chat::send(&chat, &text, cx);
        self.scroll.scroll_to_bottom();
    }

    fn send_or_stop(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let running = session_running(&chat, cx);
        if running && self.editor.read(cx).text().trim().is_empty() {
            crate::chat::stop(&chat, cx);
        } else {
            self.send(cx);
        }
    }

    /// The earlier chats, newest first, and Delete Chat for the one shown.
    fn show_history(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chats) = cx.try_global::<Chats>() else { return };
        let mut list = chats.chats.clone();
        list.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        list.truncate(30);
        let current = self.chat.clone();
        let mut items: Vec<openarc_native::MenuItem> = list
            .iter()
            .map(|chat| {
                let mut item = openarc_native::MenuItem::new(chat.title.clone(), true);
                item.checked = Some(&chat.id) == current.as_ref();
                item
            })
            .collect();
        let mut actions: Vec<ChatViewEvent> = list.iter().map(|chat| ChatViewEvent::Select(chat.id.clone())).collect();
        if list.is_empty() {
            items.push(openarc_native::MenuItem::new(t("browser.chat.history_empty"), false));
            actions.push(ChatViewEvent::NewChat);
        }
        if let Some(current) = current.filter(|current| chats.chat(current).is_some()) {
            items.push(openarc_native::MenuItem::separator());
            actions.push(ChatViewEvent::NewChat);
            items.push(openarc_native::MenuItem::new(t("browser.chat.delete"), true));
            actions.push(ChatViewEvent::Delete(current));
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let this = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                if let Some(index) = anchor.show(cx, position, &items).await
                    && let Some(event) = actions.get(index).cloned()
                {
                    this.update(cx, |_, cx| cx.emit(event)).ok();
                }
            })
            .detach();
    }

    fn show_model_menu(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let Some(chats) = cx.try_global::<Chats>() else { return };
        let models = chats.menu_models(&chat);
        let current = chats.session(&chat).and_then(|session| session.model.clone());
        let items: Vec<openarc_native::MenuItem> = models
            .iter()
            .map(|model| {
                let mut item = openarc_native::MenuItem::new(model.name.clone(), true);
                item.checked = Some(model) == current.as_ref();
                item
            })
            .collect();
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        window
            .spawn(cx, async move |cx| {
                if let Some(model) =
                    anchor.show(cx, position, &items).await.and_then(|index| models.get(index).cloned())
                {
                    cx.update(|_, cx| crate::chat::select_model(&chat, model, cx)).ok();
                }
            })
            .detach();
    }

    fn show_effort_menu(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.clone() else { return };
        let Some(session) = cx.try_global::<Chats>().and_then(|chats| chats.session(&chat)) else { return };
        let levels = effort_levels(&session.thinking_levels);
        let current = session.thinking_level.clone();
        let mut header = openarc_native::MenuItem::new(t("browser.chat.effort"), false);
        header.header = true;
        let items: Vec<openarc_native::MenuItem> = std::iter::once(header)
            .chain(levels.iter().map(|level| {
                let mut item = openarc_native::MenuItem::new(effort_title(level), true);
                item.checked = current.as_deref() == Some(level.as_str());
                item
            }))
            .collect();
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        window
            .spawn(cx, async move |cx| {
                if let Some(level) =
                    anchor.show(cx, position, &items).await.and_then(|index| levels.get(index.checked_sub(1)?).cloned())
                {
                    cx.update(|_, cx| crate::chat::select_thinking_level(&chat, &level, cx)).ok();
                }
            })
            .detach();
    }

    fn save_html(&self, document: String, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = openarc_core::chat::html::file_name(title);
        let panel = crate::ui::dialogs::FilePanel { types: &["public.html"], title: "", message: "" };
        let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &crate::ui::downloads::folder().0);
        cx.spawn_in(window, async move |_, cx| {
            let Some(path) = chosen.await else { return };
            if openarc_core::chat::files::write_atomically(&path, document.as_bytes()).is_err() {
                crate::ui::dialogs::alert(
                    cx,
                    &t("browser.save_page.error.title"),
                    &t("browser.save_page.error.browser_save_failed"),
                    &[&t("browser.js_dialog.ok")],
                )
                .await;
            }
        })
        .detach();
    }

    /// A page the assistant showed, as a file in the chat's folder, in a tab: there it has the whole browser.
    fn open_html(&mut self, html: &str, title: &str, cx: &mut Context<Self>) {
        let Some(chats) = cx.try_global::<Chats>() else { return };
        chats.files.make_directories();
        let name = openarc_core::chat::html::file_name(title);
        let path = chats.files.work_directory().join(name);
        if std::fs::write(&path, html).is_ok() {
            cx.emit(ChatViewEvent::OpenLink(file_url(&path)));
        }
    }
}

/// Whether the chat can run: the assistant installed and signed in.
fn ready(cx: &App) -> bool {
    cx.try_global::<Chats>().is_some_and(|chats| chats.is_signed_in() && chats.is_installed())
}

fn session_running(chat: &str, cx: &App) -> bool {
    cx.try_global::<Chats>().and_then(|chats| chats.session(chat)).is_some_and(|session| session.transcript.is_running)
}

/// The levels the reasoning menu offers: none for a model that only has "off".
fn effort_levels(levels: &[String]) -> Vec<String> {
    if levels.iter().all(|level| level == "off") { Vec::new() } else { levels.to_vec() }
}

fn effort_title(level: &str) -> String {
    match level {
        "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" => t(&format!("browser.chat.effort.{level}")),
        _ => {
            let mut chars = level.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

/// A `file://` address for a path, as a tab opens it.
fn file_url(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let encoded: String = text
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' | b':' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    if encoded.starts_with('/') { format!("file://{encoded}") } else { format!("file:///{encoded}") }
}

fn text_of(text: &Text) -> String {
    match text {
        Text::Key(key) => t(key),
        Text::Plain(text) => text.clone(),
    }
}

/// A question's option as shown: a confirmation's are keys.
fn option_title(question: &Question, option: &str) -> String {
    if question.confirm { t(option) } else { option.to_owned() }
}

fn red() -> Rgba {
    gpui::rgb(0xff3b30)
}

fn icon(name: &str, size: f32, color: Rgba) -> AnyElement {
    let glyph = symbol(name, size, Weight::Regular);
    svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).flex_none().text_color(color).into_any_element()
}

fn label(text: impl Into<SharedString>, size: f32, weight: FontWeight, color: Rgba) -> gpui::Div {
    div().text_size(px(size)).font_weight(weight).text_color(color).child(text.into())
}

/// What VoiceOver and an agent read of a part of the conversation.
fn spoken(id: String, text: String) -> gpui::Stateful<gpui::Div> {
    let id = SharedString::from(id);
    div().id(id.clone()).role(gpui::Role::Label).accessibility_id(id).aria_label(text)
}

/// A push button, `BrowserActionButton`: the accent's fill for the default one.
fn push_button(
    id: &'static str,
    title: String,
    enabled: bool,
    primary: bool,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    // The default one's fill is the accent's; the other, a control's, at the same height so the row lines up.
    let accent: Rgba = theme::accent_color().into();
    let (fill, pressed, text) = if primary {
        (if enabled { accent } else { Rgba { a: 0.45, ..accent } }, Rgba { a: 0.85, ..accent }, gpui::white().into())
    } else {
        (colors.control_fill, colors.control_fill_pressed, if enabled { colors.label } else { colors.tertiary })
    };
    div()
        .id(id)
        .role(gpui::Role::Button)
        .accessibility_id(id)
        .aria_label(SharedString::from(title.clone()))
        .flex_none()
        .h(px(30.))
        .px(px(14.))
        .rounded(px(7.))
        .bg(fill)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .text_color(text)
        .child(title)
        .when(enabled, |button| {
            button.active(move |style| style.bg(pressed)).on_click(move |_: &ClickEvent, window, cx| press(window, cx))
        })
        .into_any_element()
}

/// The note's Markdown as the chat shows an answer (`BrowserNoteMarkdown.attributedString`): headings, lists,
/// bold, italic, struck and linked runs, one paragraph a line.
fn markdown(
    id: &str,
    text: &str,
    color: Rgba,
    link_color: Rgba,
    on_link: Rc<dyn Fn(String, &mut Window, &mut App)>,
    selection: &Selection,
) -> AnyElement {
    let family: SharedString = theme::ui_font_family().into();
    let mut numbers = [0i64; 8];
    let lines = note_markdown::body_lines(text);
    let paragraphs = lines.into_iter().enumerate().map(|(index, (block, runs))| {
        let (size, weight) = match block {
            CoreNoteBlock::Heading { level: 1 } => (26., FontWeight::BOLD),
            CoreNoteBlock::Heading { level: 2 } => (21., FontWeight::BOLD),
            CoreNoteBlock::Heading { .. } => (17., FontWeight::SEMIBOLD),
            _ => (15., FontWeight::NORMAL),
        };
        let level = block.list_level() as usize;
        let marker = match block {
            CoreNoteBlock::Numbered { level } => {
                let slot = (level as usize).min(7);
                numbers[slot] += 1;
                for deeper in numbers.iter_mut().skip(slot + 1) {
                    *deeper = 0;
                }
                note_markdown::list_marker(block, numbers[slot])
            }
            CoreNoteBlock::Bulleted { .. } => {
                numbers = [0; 8];
                note_markdown::list_marker(block, 0)
            }
            _ => {
                numbers = [0; 8];
                None
            }
        };
        let mut content = String::new();
        let mut text_runs = Vec::new();
        let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for run in runs.iter().filter(|run| run.image_id.is_none()) {
            let start = content.len();
            content.push_str(&run.text);
            let mut font = gpui::font(family.clone());
            font.weight = if run.bold && weight == FontWeight::NORMAL { FontWeight::BOLD } else { weight };
            if run.italic {
                font.style = FontStyle::Italic;
            }
            let linked = run.link.clone();
            let underline = (run.underline || linked.is_some()).then(|| UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: false,
            });
            text_runs.push(TextRun {
                len: run.text.len(),
                font,
                color: Hsla::from(if linked.is_some() { link_color } else { color }),
                background_color: None,
                underline,
                strikethrough: run.strike.then(|| gpui::StrikethroughStyle { thickness: px(1.), color: None }),
            });
            if let Some(link) = linked {
                links.push((start..content.len(), link));
            }
        }
        if content.is_empty() {
            // An empty line keeps its height.
            content.push(' ');
            text_runs.push(TextRun {
                len: 1,
                font: gpui::font(family.clone()),
                color: Hsla::from(color),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
        }
        let text = selectable_text(format!("{id}-{index}"), content, text_runs, links, on_link.clone(), selection);
        div()
            .flex()
            .flex_row()
            .text_size(px(size))
            .line_height(px((size * 1.25).round()))
            .text_color(color)
            .pl(px(24. * level.saturating_sub(1) as f32))
            .children(marker.map(|marker| div().w(px(24.)).flex_none().child(marker)))
            .child(div().flex_1().min_w_0().child(text))
            .into_any_element()
    });
    div().flex().flex_col().w_full().children(paragraphs).into_any_element()
}

impl ChatView {
    fn render_header(
        &mut self,
        title: String,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let style = ButtonStyle::chrome(theme);
        let view = cx.entity().downgrade();
        let anchors = self.tooltips.anchors.clone();
        let hovered = |id: &'static str, tip: TooltipContent| {
            let view = view.clone();
            move |hovered: &bool, window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| {
                    tooltip::hover(this, id.into(), TooltipTarget::Button, tip.clone(), *hovered, window, cx)
                })
                .ok();
            }
        };
        let new_id = "browser.chat-panel.new";
        let button = |id: &'static str, name: &str, label: String, window: &mut Window, cx: &mut Context<Self>| {
            let keys: &[&str] = if id == new_id { &["⇧", "⌘", "O"] } else { &[] };
            let hovered = hovered(id, TooltipContent::new(label.clone()).keys(keys));
            chrome_button_hovered(id, name, style, PressEffect::None, true, theme, window, cx, hovered)
                .role(gpui::Role::Button)
                .accessibility_id(id)
                .aria_label(SharedString::from(label))
                .flex_none()
                .child(tooltip::anchor(&anchors, id.into()))
        };
        let history =
            button("browser.chat-panel.history", "clock.arrow.circlepath", t("browser.chat.history"), window, cx)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    tooltip::dismiss(this, cx);
                    let position = event.position() + gpui::point(px(0.), px(20.));
                    this.show_history(position, window, cx)
                }));
        let models = button("browser.chat-panel.models", "slider.horizontal.3", t("browser.chat.models"), window, cx)
            .on_click(cx.listener(|this, _, window, cx| {
                tooltip::dismiss(this, cx);
                if this.models_open { this.close_models(cx) } else { this.open_models(window, cx) }
            }));
        let new = button(new_id, "square.and.pencil", t("browser.menu.new_chat"), window, cx).on_click(cx.listener(
            |this, _, _, cx| {
                tooltip::dismiss(this, cx);
                cx.emit(ChatViewEvent::NewChat)
            },
        ));
        let label = t(if self.floating { "browser.menu.show_chat" } else { "browser.menu.hide_chat" });
        // Its tooltip is the toolbar's Show Chat button's, which it lies over while the panel floats: the name and the
        // shortcut's keys.
        let toggle_id = "browser.chat-panel.toggle";
        let tip = TooltipContent::new(label.clone()).keys(&["⌘", "B"]);
        let hovered = hovered(toggle_id, tip);
        let toggle =
            chrome_button_hovered(toggle_id, "text.bubble", style, PressEffect::None, true, theme, window, cx, hovered)
                .role(gpui::Role::Button)
                .accessibility_id(toggle_id)
                .aria_label(SharedString::from(label))
                .flex_none()
                .child(tooltip::anchor(&self.tooltips.anchors, toggle_id.into()))
                .on_click(cx.listener(|this, _, _, cx| {
                    // The press hides the panel or moves it: the tooltip goes with its button.
                    tooltip::dismiss(this, cx);
                    cx.emit(ChatViewEvent::Toggle)
                }));
        div()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .px(px(HEADER_PADDING))
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SIDEBAR_CHROME_BUTTON_SPACING)
            .child(
                spoken("browser.chat-panel.title".into(), title.clone())
                    .flex_1()
                    .min_w_0()
                    .pl(px(6.))
                    .pr(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .child(history)
            .child(models)
            .child(new)
            .child(toggle)
            .into_any_element()
    }

    /// Install the assistant, then Sign in with ChatGPT (`BrowserChatSignInPanel`).
    fn render_sign_in(&self, chats: &Chats, theme: &Theme, colors: &Colors) -> AnyElement {
        let installs = !chats.is_installed();
        let (title, message, button, button_id) = if installs {
            let size = crate::chat::byte_count(chats.release.as_ref().map_or(0, |release| release.size));
            (
                t("browser.chat.install_title"),
                t("browser.chat.install_message"),
                tf("browser.chat.install_button", &[&size]),
                "browser.chat.install",
            )
        } else {
            (
                t("browser.chat.sign_in_title"),
                t("browser.chat.sign_in_message"),
                t("browser.chat.sign_in_button"),
                "browser.chat.sign-in",
            )
        };
        let (busy, status, status_is_error) = if installs {
            match &chats.install {
                InstallState::Downloading(fraction) => (
                    true,
                    tf("browser.chat.install_downloading", &[&((fraction * 100.).round() as i64).to_string()]),
                    false,
                ),
                InstallState::Installing => (true, t("browser.chat.install_installing"), false),
                InstallState::Failed(reason) => (false, reason.clone(), true),
                _ => (false, String::new(), false),
            }
        } else if chats.account == Account::SigningIn {
            (true, t("browser.chat.signing_in"), false)
        } else {
            (false, chats.sign_in_error.clone().unwrap_or_default(), true)
        };
        let unavailable = installs && chats.release.is_none();
        let primary = push_button(button_id, button, !busy && !unavailable, true, colors, move |_, cx| {
            if installs { crate::chat::install_agent(cx) } else { crate::chat::sign_in(cx) }
        });
        let cancel = busy.then(|| {
            push_button(
                "browser.chat.sign-in-cancel",
                t("browser.chat.sign_in_cancel"),
                true,
                false,
                colors,
                move |_, cx| {
                    if installs { crate::chat::cancel_install(cx) } else { crate::chat::cancel_sign_in(cx) }
                },
            )
        });
        div()
            .id("browser.chat.sign-in-panel")
            .accessibility_id("browser.chat.sign-in-panel")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(24.))
            .child(
                div()
                    .max_w(px(420.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .child(icon("bubble.left.and.text.bubble.right", 34., theme.secondary_text))
                    .child(div().h(px(16.)))
                    .child(
                        spoken("browser.chat.sign-in-panel.title".into(), title.clone())
                            .child(label(title, 20., FontWeight::SEMIBOLD, theme.primary_text).line_height(px(26.))),
                    )
                    .child(div().h(px(8.)))
                    .child(
                        spoken("browser.chat.sign-in-panel.message".into(), message.clone())
                            .child(label(message, 13., FontWeight::NORMAL, theme.secondary_text).line_height(px(17.))),
                    )
                    .child(div().h(px(20.)))
                    .child(div().flex().flex_row().gap(px(8.)).child(primary).children(cancel))
                    .child(div().h(px(14.)))
                    .when(!status.is_empty(), |panel| {
                        let color = if status_is_error { red() } else { theme.secondary_text };
                        panel.child(spoken("browser.chat.sign-in-panel.status".into(), status.clone()).child(label(
                            status,
                            12.,
                            FontWeight::NORMAL,
                            color,
                        )))
                    }),
            )
            .into_any_element()
    }

    fn render_item(
        &self,
        chat: &str,
        item: &Item,
        theme: &Theme,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let secondary = theme.secondary_text;
        let accent: Rgba = theme::accent_color().into();
        let selection = Selection {
            selected: self.selected.clone(),
            view: cx.entity().downgrade(),
            focus: self.transcript_focus.clone(),
            highlight: Hsla::from(Rgba { a: 0.3, ..accent }),
        };
        match item {
            Item::User { id, text } => spoken(format!("browser.chat.user.{id}"), text.clone())
                .w_full()
                .flex()
                .flex_row()
                .justify_end()
                .child(
                    div()
                        .max_w(gpui::relative(0.8))
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(14.))
                        .bg(theme.button_background)
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .text_color(theme.primary_text)
                        .child(selectable_text(
                            format!("browser.chat.user-text.{id}"),
                            text.clone(),
                            vec![TextRun {
                                len: text.len(),
                                font: gpui::font(theme::ui_font_family()),
                                color: Hsla::from(theme.primary_text),
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            }],
                            Vec::new(),
                            Rc::new(|_, _, _| {}),
                            &selection,
                        )),
                )
                .into_any_element(),
            Item::Assistant { id, text, thinking } => {
                if text.is_empty() {
                    let shown = if thinking.is_empty() { "…".to_owned() } else { t("browser.chat.thinking") };
                    return label(shown, 15., FontWeight::NORMAL, secondary).line_height(px(20.)).into_any_element();
                }
                let this = cx.entity().downgrade();
                let link: Rgba = theme::accent_color().into();
                let on_link: Rc<dyn Fn(String, &mut Window, &mut App)> = Rc::new(move |url, _, cx| {
                    this.update(cx, |_, cx| cx.emit(ChatViewEvent::OpenLink(url))).ok();
                });
                let key = format!("browser.chat.answer.{id}");
                let answer = markdown(&key, text, theme.primary_text, link, on_link, &selection);
                spoken(format!("browser.chat.assistant.{id}"), text.clone()).w_full().child(answer).into_any_element()
            }
            Item::Tool(tool) if tool.html.is_some() && tool.state != ToolState::Failed => {
                self.render_html(tool, theme, colors, cx)
            }
            Item::Tool(tool) => {
                let (name, color) = match tool.state {
                    ToolState::Running => ("circle.dotted", secondary),
                    ToolState::Done => ("checkmark.circle", secondary),
                    ToolState::Failed => ("exclamationmark.circle", red()),
                };
                let verb = text_of(&tool.verb);
                let title = if tool.object.is_empty() { verb } else { format!("{verb} {}", tool.object) };
                let output: SharedString = tool.output.chars().take(2000).collect::<String>().into();
                spoken(format!("browser.chat.tool.{}", tool.id), title.clone())
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .items_start()
                    .child(div().pt(px(1.)).child(icon(name, 12., color)))
                    .child(label(title, 13., FontWeight::NORMAL, secondary).line_height(px(17.)).flex_1().min_w_0())
                    .when(!output.is_empty(), |row| row.tooltip(move |_, cx| cx.new(|_| Tip(output.clone())).into()))
                    .into_any_element()
            }
            Item::Notice { id, text, is_error } => {
                let color = if *is_error { red() } else { secondary };
                let text = text_of(text);
                spoken(format!("browser.chat.notice.{id}"), text.clone())
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .items_start()
                    .child(div().pt(px(1.)).child(icon(
                        if *is_error { "exclamationmark.triangle" } else { "info.circle" },
                        12.,
                        color,
                    )))
                    .child(label(text, 13., FontWeight::NORMAL, color).line_height(px(17.)).flex_1().min_w_0())
                    .into_any_element()
            }
            Item::Question(question) => {
                let answers: Vec<AnyElement> = match &question.answer {
                    Some(answer) => {
                        let shown = if answer.is_empty() {
                            t("browser.chat.question_expired")
                        } else {
                            option_title(question, answer)
                        };
                        let words = label(shown.clone(), 13., FontWeight::NORMAL, secondary);
                        let id = format!("browser.chat.question.{}.answered", question.id);
                        vec![spoken(id, shown).child(words).into_any_element()]
                    }
                    None => question
                        .options
                        .iter()
                        .enumerate()
                        .map(|(index, option)| {
                            let (chat, question_id, option) = (chat.to_owned(), question.id.clone(), option.clone());
                            let id: &'static str =
                                Box::leak(format!("browser.chat.answer.{}.{index}", question.id).into_boxed_str());
                            controls::button(id, option_title(question, &option), true, colors, move |_, cx| {
                                crate::chat::answer(&chat, &question_id, &option, cx)
                            })
                            .into_any_element()
                        })
                        .collect(),
                };
                div()
                    .id(SharedString::from(format!("browser.chat.question.{}", question.id)))
                    .role(gpui::Role::Group)
                    .accessibility_id(format!("browser.chat.question.{}", question.id))
                    .aria_label(question.title.clone())
                    // What the chat asks before it acts is for the person, not for an agent to approve.
                    .person_only()
                    .w_full()
                    .p(px(14.))
                    .rounded(px(14.))
                    .bg(theme.split_chip)
                    .border_1()
                    .border_color(theme.button_border)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        label(question.title.clone(), 14., FontWeight::SEMIBOLD, theme.primary_text)
                            .line_height(px(18.)),
                    )
                    .when(!question.detail.is_empty(), |card| {
                        card.child(
                            spoken(format!("browser.chat.question.{}.detail", question.id), question.detail.clone())
                                .font_family(crate::ui::easel_editor::MONO_FAMILY)
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(theme.primary_text)
                                .child(question.detail.clone()),
                        )
                    })
                    .child(div().pt(px(8.)).flex().flex_row().flex_wrap().gap(px(8.)).children(answers))
                    .into_any_element()
            }
        }
    }

    /// A page `show_html` showed: its title and Open in Tab, which opens it with the whole browser.
    fn render_html(&self, tool: &Tool, theme: &Theme, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let title = if tool.html_title.is_empty() { t("browser.chat.html_untitled") } else { tool.html_title.clone() };
        let html = tool.html.clone().unwrap_or_default();
        let this = cx.entity().downgrade();
        let file_title = tool.html_title.clone();
        let id = format!("browser.chat.html.{}", tool.id);
        let save_id = format!("browser.chat.html.save.{}", tool.id);
        let save = cx.entity().downgrade();
        let document = html.clone();
        let save_title = file_title.clone();
        let page = self.html_pages.get(&tool.id).map(|shown| {
            div().w_full().h(px(shown.height)).rounded(px(10.)).overflow_hidden().child(shown.surface.element())
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .h(px(30.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(label(title, 13., FontWeight::SEMIBOLD, theme.primary_text).flex_1().min_w_0().truncate())
                    .child(controls::button(id, t("browser.chat.html_open_in_tab"), true, colors, move |_, cx| {
                        this.update(cx, |this, cx| this.open_html(&html, &file_title, cx)).ok();
                    }))
                    .child(controls::button(save_id, t("browser.chat.html_save"), true, colors, move |window, cx| {
                        save.update(cx, |this, cx| this.save_html(document.clone(), &save_title, window, cx)).ok();
                    })),
            )
            .children(page)
            .into_any_element()
    }

    /// A button under the message field: its title, a chevron for a menu, a leading symbol for a switch.
    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        id: &'static str,
        title: String,
        leading: Option<&str>,
        chevron: bool,
        // What a switch says it is; a menu's button says nothing.
        on: Option<bool>,
        tint: Rgba,
        theme: &Theme,
        press: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .role(gpui::Role::Button)
            .accessibility_id(id)
            .aria_label(SharedString::from(title.clone()))
            .when_some(on, |button, on| button.aria_toggled(on.into()))
            .flex_none()
            .h(px(28.))
            .px(px(8.))
            .rounded(px(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .hover(|style| style.bg(theme.sidebar_chrome_hover))
            .active(|style| style.bg(theme.sidebar_chrome_pressed))
            .children(leading.map(|name| icon(name, 11., tint)))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tint)
                    .child(title),
            )
            .when(chevron, |button| button.child(icon("chevron.down", 8., tint)))
            .on_click(cx.listener(press))
            .into_any_element()
    }

    fn render_composer(&self, chat: &str, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The field's words and caret in the panel's ink, light on a dark panel.
        let ink = Hsla::from(theme.primary_text);
        self.editor.update(cx, |editor, _| {
            editor.text_color = ink;
            editor.cursor_color = ink;
        });
        let chats = cx.global::<Chats>();
        let session = chats.session(chat);
        let running = session.is_some_and(|session| session.transcript.is_running);
        let model = session.and_then(|session| session.model.clone());
        let models = chats.menu_models(chat);
        let levels = session.map(|session| effort_levels(&session.thinking_levels)).unwrap_or_default();
        let level = session.and_then(|session| session.thinking_level.clone());
        let placeholder = match session.map(|session| &session.state) {
            Some(SessionState::Failed(message)) => message.clone(),
            Some(SessionState::Starting) => t("browser.chat.starting"),
            _ => t("browser.chat.placeholder"),
        };
        let fast = chats.fast;
        let editor = self.editor.read(cx);
        let empty = editor.text().is_empty();
        let field_height = editor.content_height().max(px(LINE)).min(px(LINE * MAXIMUM_LINES));
        let mut bar: Vec<AnyElement> = Vec::new();
        if !models.is_empty() {
            bar.push(Self::bar_button(
                "browser.chat.model",
                model.as_ref().map(|model| model.name.clone()).unwrap_or_default(),
                None,
                true,
                None,
                theme.secondary_text,
                theme,
                |this, event, window, cx| {
                    this.show_model_menu(event.position() + gpui::point(px(0.), px(16.)), window, cx)
                },
                cx,
            ));
        }
        if !levels.is_empty() {
            bar.push(Self::bar_button(
                "browser.chat.effort",
                level.as_deref().map(effort_title).unwrap_or_default(),
                None,
                true,
                None,
                theme.secondary_text,
                theme,
                |this, event, window, cx| {
                    this.show_effort_menu(event.position() + gpui::point(px(0.), px(16.)), window, cx)
                },
                cx,
            ));
        }
        // Fast is the OpenAI priority tier, which the plan's own models take.
        if model
            .as_ref()
            .is_some_and(|model: &ModelChoice| model.provider == openarc_core::chat::files::OPENAI_PROVIDER)
        {
            let on = fast;
            let accent: Rgba = theme::accent_color().into();
            bar.push(Self::bar_button(
                "browser.chat.fast",
                t("browser.chat.fast"),
                Some(if on { "bolt.fill" } else { "bolt" }),
                false,
                Some(on),
                if on { accent } else { theme.secondary_text },
                theme,
                move |_, _, _, cx| crate::chat::set_fast(!on, cx),
                cx,
            ));
        }
        let send_style = ButtonStyle { size: px(28.), symbol_size: 20., ..ButtonStyle::chrome(theme) };
        let send = chrome_button(
            "browser.chat.send",
            if running { "stop.circle.fill" } else { "arrow.up.circle.fill" },
            ButtonStyle { foreground: theme.primary_text, ..send_style },
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
        )
        .role(gpui::Role::Button)
        .accessibility_id("browser.chat.send")
        .aria_label(SharedString::from(if running { t("browser.chat.stop") } else { t("browser.chat.send") }))
        .flex_none()
        .on_click(cx.listener(|this, _, _, cx| match this.dictation {
            // Send while dictating ends it and sends the words.
            Dictation::Recording { .. } => this.finish_dictation(true, cx),
            Dictation::Transcribing { .. } => {}
            Dictation::Failed(_) => {
                this.dictation = Dictation::Idle;
                this.send_or_stop(cx);
            }
            Dictation::Idle => this.send_or_stop(cx),
        }));
        let editor_focus = self.editor.read(cx).focus_handle(cx);
        let composer = div()
            .key_context(COMPOSER_CONTEXT)
            .on_action(cx.listener(|this, _: &ToggleDictation, _, cx| this.toggle_dictation(cx)))
            .on_action(cx.listener(|this, _: &CancelDictation, _, cx| this.cancel_dictation(cx)));
        if !self.dictation.is_idle() {
            // One row: the bar, then Send, which ends the dictation and sends it.
            let bar = self.render_dictation(theme, window, cx);
            return composer
                .id("browser.chat.composer")
                .w_full()
                .flex_none()
                .h(px(48.))
                .px(px(8.))
                .rounded(px(16.))
                .bg(theme.content_background)
                .border_1()
                .border_color(theme.button_border)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .track_focus(&editor_focus)
                .child(bar)
                .child(send)
                .into_any_element();
        }
        let mic_style = ButtonStyle { size: px(28.), symbol_size: 15., ..ButtonStyle::chrome(theme) };
        let mic =
            chrome_button("browser.chat.dictate", "mic", mic_style, PressEffect::Compress, true, theme, window, cx)
                .role(gpui::Role::Button)
                .accessibility_id("browser.chat.dictate")
                .aria_label(SharedString::from(t("browser.chat.dictate")))
                .flex_none()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_dictation(cx)));
        composer
            .id("browser.chat.composer")
            .w_full()
            .flex_none()
            .rounded(px(16.))
            .bg(theme.content_background)
            .border_1()
            .border_color(theme.button_border)
            .flex()
            .flex_col()
            .cursor_text()
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&editor_focus, cx))
            .child(
                div()
                    .relative()
                    .mx(px(16.))
                    .mt(px(12.))
                    .h(field_height)
                    .text_size(px(15.))
                    .child(self.editor.clone())
                    .when(empty, |field| {
                        field.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .text_color(theme.secondary_text)
                                .child(placeholder),
                        )
                    }),
            )
            .child(
                div()
                    .h(px(28.))
                    .mt(px(4.))
                    .mb(px(8.))
                    .pl(px(6.))
                    .pr(px(10.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(div().flex_1().min_w_0().flex().flex_row().items_center().overflow_hidden().children(bar))
                    .child(mic)
                    .child(send),
            )
            .into_any_element()
    }

    /// The panel's Models list: a checkbox for each model the plan offers, ticked when the menu lists it, and Reset.
    fn render_models(&self, chat: &str, theme: &Theme, colors: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let chats = cx.global::<Chats>();
        let models = openarc_core::chat::models::sorted(
            &chats.session(chat).map(|session| session.models.clone()).unwrap_or_default(),
        );
        let shown = chats.shown_models.clone();
        let accent: Rgba = theme::accent_color().into();
        let rows: Vec<AnyElement> = models
            .iter()
            .map(|model| {
                let key = model.key();
                let checked = shown.contains(&key);
                let id: &'static str = Box::leak(format!("browser.chat-panel.models.{}", model.id).into_boxed_str());
                let current = shown.clone();
                div()
                    .id(id)
                    .role(gpui::Role::CheckBox)
                    .accessibility_id(id)
                    .aria_toggled(checked.into())
                    .aria_label(SharedString::from(model.name.clone()))
                    .h(px(MODELS_ROW))
                    .px(px(14.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .size(px(14.))
                            .rounded(px(3.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |box_| box_.bg(accent).child(icon("checkmark", 10., gpui::rgb(0xffffff))))
                            .when(!checked, |box_| box_.border_1().border_color(theme.button_border)),
                    )
                    .child(
                        label(model.name.clone(), 13., FontWeight::NORMAL, theme.primary_text)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                    .on_click(move |_, _, cx| {
                        let mut next = current.clone();
                        if checked {
                            next.retain(|shown| *shown != key);
                        } else {
                            next.push(key.clone());
                        }
                        crate::chat::set_shown_models(next, cx);
                    })
                    .into_any_element()
            })
            .collect();
        let list_height = (models.len().max(1) as f32 * MODELS_ROW + 8.).min(380.);
        let empty = models.is_empty();
        div()
            .id("browser.chat-panel.models-list")
            .absolute()
            .top(px(HEADER_HEIGHT - 4.))
            .right(px(HEADER_PADDING + 64.))
            .w(px(MODELS_WIDTH))
            .rounded(px(10.))
            .bg(theme.content_background)
            .border_1()
            .border_color(theme.button_border)
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().px(px(14.)).pt(px(12.)).pb(px(6.)).child(label(
                t("browser.chat.models_title"),
                13.,
                FontWeight::SEMIBOLD,
                theme.primary_text,
            )))
            .child(
                div()
                    .id("browser.chat-panel.models-scroll")
                    .h(px(list_height))
                    .overflow_y_scroll()
                    .py(px(4.))
                    .children(rows)
                    .when(empty, |list| {
                        list.child(div().px(px(14.)).child(label(
                            t("browser.chat.models_empty"),
                            12.,
                            FontWeight::NORMAL,
                            theme.secondary_text,
                        )))
                    }),
            )
            .child(div().px(px(14.)).py(px(10.)).flex().flex_row().justify_end().child(controls::button(
                "browser.chat-panel.models-reset",
                t("browser.chat.models_reset"),
                !empty,
                colors,
                |_, cx| crate::chat::reset_shown_models(cx),
            )))
            .into_any_element()
    }
}

/// A row's tooltip: the tool's result.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        div()
            .max_w(px(420.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(5.))
            .bg(theme.tooltip_background)
            .border_1()
            .border_color(theme.tooltip_border)
            .text_size(px(11.))
            .text_color(theme.primary_text)
            .child(self.0.clone())
    }
}

impl tooltip::HasTooltips for ChatView {
    fn tooltips(&mut self) -> &mut tooltip::Tooltips {
        &mut self.tooltips
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.chrome;
        let colors = Colors::for_appearance(theme.dark, window.is_window_active());
        let chat = self.chat.clone().unwrap_or_default();
        let Some(chats) = cx.try_global::<Chats>() else { return div().into_any_element() };
        let title = chats.chat(&chat).map(|chat| chat.title.clone()).unwrap_or_else(|| t("browser.menu.new_chat"));
        let ready = chats.is_signed_in() && chats.is_installed();
        // The agent starts once the chat shows, signed in, so its models and stored conversation are there.
        let session_missing = chats.session(&chat).is_none();
        if ready && !chat.is_empty() && self.started.as_deref() != Some(chat.as_str()) && session_missing {
            self.started = Some(chat.clone());
            let id = chat.clone();
            cx.defer(move |cx| crate::chat::start(&id, cx));
        }
        let header = self.render_header(title, &theme, window, cx);
        let chats = cx.global::<Chats>();
        let body = if !ready {
            self.render_sign_in(chats, &theme, &colors)
        } else {
            let items: Vec<Item> =
                chats.session(&chat).map(|session| session.transcript.items.clone()).unwrap_or_default();
            // The pages `show_html` showed, inline where their calls are.
            let wanted: Vec<(String, String, String)> = items
                .iter()
                .filter_map(|item| match item {
                    Item::Tool(tool) if tool.state != ToolState::Failed => {
                        Some((tool.id.clone(), tool.html.clone()?, tool.html_title.clone()))
                    }
                    _ => None,
                })
                .collect();
            self.sync_html_pages(&wanted, window, cx);
            // The conversation stays at its end as it grows, when it was there.
            let size = (
                items.len(),
                items.last().map_or(0, |item| match item {
                    Item::Assistant { text, thinking, .. } => text.len() + thinking.len(),
                    _ => 1,
                }),
            );
            if size != self.shown {
                let at_end = self.scroll.offset().y <= -self.scroll.max_offset().y + px(40.);
                if at_end || self.shown.0 == 0 {
                    self.scroll.scroll_to_bottom();
                }
                self.shown = size;
            }
            let rows: Vec<AnyElement> = items
                .iter()
                .map(|item| {
                    let gap = match item {
                        Item::Tool(tool) if tool.html.is_none() => 4.,
                        _ => 16.,
                    };
                    div()
                        .w_full()
                        .pb(px(gap))
                        .child(self.render_item(&chat, item, &theme, &colors, cx))
                        .into_any_element()
                })
                .collect();
            let empty = items.is_empty();
            let composer = self.render_composer(&chat, &theme, window, cx);
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .child(
                            div()
                                .id("browser.chat")
                                .accessibility_id("browser.chat")
                                .key_context(TRANSCRIPT_CONTEXT)
                                .track_focus(&self.transcript_focus)
                                .on_action(cx.listener(|this, _: &CopySelection, _, cx| {
                                    let text = this
                                        .selected
                                        .borrow()
                                        .as_ref()
                                        .and_then(|selected| selected.selected_text().map(str::to_owned));
                                    if let Some(text) = text {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    }
                                }))
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .px(px(16.))
                                        .pt(px(24.))
                                        .pb(px(16.))
                                        .child(div().w_full().max_w(px(COLUMN_WIDTH)).flex().flex_col().children(rows)),
                                ),
                        )
                        .when(empty, |area| {
                            area.child(div().absolute().inset_0().flex().items_center().justify_center().child(label(
                                t("browser.chat.empty"),
                                22.,
                                FontWeight::SEMIBOLD,
                                theme.primary_text,
                            )))
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .flex()
                        .flex_row()
                        .justify_center()
                        .px(px(16.))
                        .pt(px(8.))
                        .pb(px(18.))
                        .child(div().w_full().max_w(px(COLUMN_WIDTH)).child(composer)),
                )
                .into_any_element()
        };
        let models = (self.models_open && ready).then(|| self.render_models(&chat, &theme, &colors, cx));
        let models_open = self.models_open;
        div()
            .id("browser.chat-panel")
            .role(gpui::Role::Group)
            .accessibility_id("browser.chat-panel")
            .aria_label(SharedString::from(t("browser.chat.caller")))
            .size_full()
            .relative()
            .rounded(theme::CONTENT_RADIUS)
            .overflow_hidden()
            .text_color(theme.primary_text)
            .font_family(theme::ui_font_family())
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .when(models_open, |panel| {
                panel.child(
                    div()
                        .id("browser.chat-panel.models-backdrop")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.close_models(cx))),
                )
            })
            .children(models)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictate_only_in_the_focused_composer_even_on_a_non_latin_layout() {
        let mut keys =
            gpui::Keystroke::parse(if cfg!(target_os = "macos") { "cmd-shift-d" } else { "ctrl-shift-d" }).unwrap();
        keys.key_char = Some("в".into());
        assert!(dictation_shortcut(&keys, true));
        assert!(!dictation_shortcut(&keys, false));
        keys.modifiers.shift = false;
        assert!(!dictation_shortcut(&keys, true));
        assert_eq!(effort_title("xhigh"), t("browser.chat.effort.xhigh"));
    }

    #[test]
    fn preview_heights_are_bounded_and_only_the_preview_gets_the_observer() {
        let page = inline_document("<b>example</b>");
        assert!(page.find("Content-Security-Policy").unwrap() < page.find("new ResizeObserver").unwrap());
        assert!(page.contains(HEIGHT_PREFIX));
        assert_eq!(preview_height("Example"), None);
        assert_eq!(preview_height("openarc-preview-height:NaN"), None);
        assert_eq!(preview_height("openarc-preview-height:0"), None);
        assert_eq!(preview_height("openarc-preview-height:1"), Some(24.));
        assert_eq!(preview_height("openarc-preview-height:289"), Some(289.));
        assert_eq!(preview_height("openarc-preview-height:9999"), Some(1600.));
    }

    #[test]
    fn pages_go_to_files_named_by_their_title() {
        assert_eq!(file_url(std::path::Path::new("/a b/c.html")), "file:///a%20b/c.html");
        assert_eq!(file_url(std::path::Path::new("C:\\x\\c.html")), "file:///C:/x/c.html");
        assert_eq!(effort_levels(&["off".into()]), Vec::<String>::new());
    }
}
