//! The chat panel GPUI draws where the shell runs its own chats (Windows, Linux; docs/chat.md), as the AppKit
//! interface's `BrowserChatPanelView` and `BrowserChatView`: a 44 pt header with the chat's title, the earlier
//! chats, the models, New Chat and Hide Chat; before the assistant is installed and signed in, the steps to get
//! there; then the conversation in a centered column (720 pt at most) and the message field under it, with the
//! model, the reasoning level, Fast and Send or Stop. Each step shows as a row, its result in the row's tooltip; a
//! question the agent waits on shows as a card with its answers. A page `show_html` showed is a card with Open in
//! Tab, which opens it from the chat's folder with the whole browser.

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, Focusable as _, FontStyle, FontWeight, Hsla,
    InteractiveText, Pixels, Rgba, ScrollHandle, SharedString, StyledText, TextRun, UnderlineStyle, Window, div,
    prelude::*, px, svg,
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
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        code_editor::{CodeEditor, CodeEditorEvent},
        settings::{
            controls::{self, Colors},
            strings::{t, tf},
        },
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

const COLUMN_WIDTH: f32 = 720.;
const HEADER_HEIGHT: f32 = 44.;
const HEADER_PADDING: f32 = 6.;
/// The message field's line, and the most lines it shows before it scrolls.
const LINE: f32 = 20.;
const MAXIMUM_LINES: f32 = 8.;
const MODELS_WIDTH: f32 = 260.;
const MODELS_ROW: f32 = 22.;

/// What the panel asks of its window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChatViewEvent {
    Close,
    NewChat,
    Select(String),
    Delete(String),
    OpenLink(String),
}

pub(crate) struct ChatView {
    chat: Option<String>,
    editor: Entity<CodeEditor>,
    scroll: ScrollHandle,
    /// The chat whose agent this panel started, so it starts once.
    started: Option<String>,
    /// What the conversation showed last, to keep it at its end as it grows.
    shown: (usize, usize),
    models_open: bool,
    _subscription: gpui::Subscription,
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
            CodeEditorEvent::Submitted => this.send(cx),
            CodeEditorEvent::Changed => cx.notify(),
            CodeEditorEvent::Blurred => {}
        });
        Self {
            chat: None,
            editor,
            scroll: ScrollHandle::new(),
            started: None,
            shown: (0, 0),
            models_open: false,
            _subscription: subscription,
        }
    }

    pub(crate) fn show(&mut self, chat: &str, cx: &mut Context<Self>) {
        if self.chat.as_deref() != Some(chat) {
            self.chat = Some(chat.to_owned());
            self.shown = (0, 0);
            self.models_open = false;
            self.scroll.scroll_to_bottom();
        }
        crate::chat::refresh_account(cx);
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

    /// A page the assistant showed, as a file in the chat's folder, in a tab: there it has the whole browser.
    fn open_html(&mut self, html: &str, title: &str, cx: &mut Context<Self>) {
        let Some(chats) = cx.try_global::<Chats>() else { return };
        chats.files.make_directories();
        let name = html_file_name(title);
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

/// The file a page goes to: its title made a name (`BrowserChatHTMLDocument.fileName`).
fn html_file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|char| if char.is_alphanumeric() || char == ' ' || char == '-' || char == '_' { char } else { ' ' })
        .collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = if name.is_empty() { t("browser.chat.html_untitled") } else { name.chars().take(60).collect() };
    format!("{name}.html")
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
    on_link: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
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
        let styled = StyledText::new(content).with_runs(text_runs);
        let ranges: Vec<std::ops::Range<usize>> = links.iter().map(|(range, _)| range.clone()).collect();
        let addresses: Vec<String> = links.into_iter().map(|(_, link)| link).collect();
        let on_link = on_link.clone();
        let text = InteractiveText::new(SharedString::from(format!("{id}-{index}")), styled).on_click(
            ranges,
            move |clicked, window, cx| {
                if let Some(address) = addresses.get(clicked) {
                    on_link(address.clone(), window, cx);
                }
            },
        );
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
        let style = ButtonStyle::sidebar_navigation(theme);
        let button = |id: &'static str, name: &str, label: String, window: &mut Window, cx: &mut Context<Self>| {
            chrome_button(id, name, style, PressEffect::None, true, theme, window, cx)
                .role(gpui::Role::Button)
                .accessibility_id(id)
                .aria_label(SharedString::from(label))
                .flex_none()
        };
        let history =
            button("browser.chat-panel.history", "clock.arrow.circlepath", t("browser.chat.history"), window, cx)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let position = event.position() + gpui::point(px(0.), px(20.));
                    this.show_history(position, window, cx)
                }));
        let models = button("browser.chat-panel.models", "slider.horizontal.3", t("browser.chat.models"), window, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.models_open = !this.models_open;
                cx.notify();
            }));
        let new = button("browser.chat-panel.new", "square.and.pencil", t("browser.menu.new_chat"), window, cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatViewEvent::NewChat)));
        let close = button("browser.chat-panel.close", "xmark", t("browser.chat.close_panel"), window, cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatViewEvent::Close)));
        div()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .px(px(HEADER_PADDING))
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SIDEBAR_CHROME_BUTTON_SPACING)
            .child(
                div()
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
            .child(close)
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
                    .child(label(title, 20., FontWeight::SEMIBOLD, theme.primary_text).line_height(px(26.)))
                    .child(div().h(px(8.)))
                    .child(label(message, 13., FontWeight::NORMAL, theme.secondary_text).line_height(px(17.)))
                    .child(div().h(px(20.)))
                    .child(div().flex().flex_row().gap(px(8.)).child(primary).children(cancel))
                    .child(div().h(px(14.)))
                    .child(label(
                        status,
                        12.,
                        FontWeight::NORMAL,
                        if status_is_error { red() } else { theme.secondary_text },
                    )),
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
        match item {
            Item::User { id, text } => div()
                .id(SharedString::from(format!("browser.chat.user.{id}")))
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
                        .child(text.clone()),
                )
                .into_any_element(),
            Item::Assistant { id, text, thinking } => {
                if text.is_empty() {
                    let shown = if thinking.is_empty() { "…".to_owned() } else { t("browser.chat.thinking") };
                    return label(shown, 15., FontWeight::NORMAL, secondary).line_height(px(20.)).into_any_element();
                }
                let this = cx.entity().downgrade();
                let link: Rgba = theme::accent_color().into();
                markdown(&format!("browser.chat.answer.{id}"), text, theme.primary_text, link, move |url, _, cx| {
                    this.update(cx, |_, cx| cx.emit(ChatViewEvent::OpenLink(url))).ok();
                })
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
                div()
                    .id(SharedString::from(format!("browser.chat.tool.{}", tool.id)))
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .items_start()
                    .child(div().pt(px(1.)).child(icon(name, 12., color)))
                    .child(label(title, 13., FontWeight::NORMAL, secondary).line_height(px(17.)).flex_1().min_w_0())
                    .when(!output.is_empty(), |row| row.tooltip(move |_, cx| cx.new(|_| Tip(output.clone())).into()))
                    .into_any_element()
            }
            Item::Notice { text, is_error, .. } => {
                let color = if *is_error { red() } else { secondary };
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .items_start()
                    .child(div().pt(px(1.)).child(icon(
                        if *is_error { "exclamationmark.triangle" } else { "info.circle" },
                        12.,
                        color,
                    )))
                    .child(label(text_of(text), 13., FontWeight::NORMAL, color).line_height(px(17.)).flex_1().min_w_0())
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
                        vec![label(shown, 13., FontWeight::NORMAL, secondary).into_any_element()]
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
                            div()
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
        let id: &'static str = Box::leak(format!("browser.chat.html.{}", tool.id).into_boxed_str());
        div()
            .w_full()
            .p(px(14.))
            .rounded(px(14.))
            .border_1()
            .border_color(theme.button_border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .child(icon("doc", 14., theme.secondary_text))
            .child(label(title, 14., FontWeight::SEMIBOLD, theme.primary_text).flex_1().min_w_0())
            .child(controls::button(id, t("browser.chat.html_open_in_tab"), true, colors, move |_, cx| {
                this.update(cx, |this, cx| this.open_html(&html, &file_title, cx)).ok();
            }))
            .into_any_element()
    }

    /// A button under the message field: its title, a chevron for a menu, a leading symbol for a switch.
    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        id: &'static str,
        title: String,
        leading: Option<&str>,
        chevron: bool,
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
        .on_click(cx.listener(|this, _, _, cx| this.send_or_stop(cx)));
        let editor_focus = self.editor.read(cx).focus_handle(cx);
        div()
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

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let colors = Colors::new(window);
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
            .bg(theme.content_background)
            .text_color(theme.primary_text)
            .font_family(theme::ui_font_family())
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .when(models_open, |panel| {
                panel.child(div().id("browser.chat-panel.models-backdrop").absolute().inset_0().on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.models_open = false;
                        cx.notify();
                    }),
                ))
            })
            .children(models)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_to_files_named_by_their_title() {
        assert_eq!(html_file_name("Sales / 2026: chart"), "Sales 2026 chart.html");
        assert_eq!(file_url(std::path::Path::new("/a b/c.html")), "file:///a%20b/c.html");
        assert_eq!(file_url(std::path::Path::new("C:\\x\\c.html")), "file:///C:/x/c.html");
        assert_eq!(effort_levels(&["off".into()]), Vec::<String>::new());
    }
}
