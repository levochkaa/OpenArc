//! The command bar: a text field and what it would open. The window shows it over the page: drawn after the
//! page on macOS, whose pages are composited beneath GPUI, and as a pop-up window the browser window owns where a
//! page is a child window that covers anything drawn under it (Windows, Linux).

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Pixels, Role, Subscription, Window,
    actions, div, prelude::*, px, svg,
};

use crate::{
    session::TabId,
    ui::{
        assets::icon,
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
    },
};

actions!(command_bar, [DismissCommandBar, SelectPreviousSuggestion, SelectNextSuggestion]);

const KEY_CONTEXT: &str = "CommandBar";
const FIELD_HEIGHT: Pixels = px(44.);
const ROW_HEIGHT: Pixels = px(40.);
const PADDING: Pixels = px(8.);
const GAP: Pixels = px(4.);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", DismissCommandBar, Some(KEY_CONTEXT)),
        KeyBinding::new("up", SelectPreviousSuggestion, Some(KEY_CONTEXT)),
        KeyBinding::new("down", SelectNextSuggestion, Some(KEY_CONTEXT)),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommandBarMode {
    NewTab,
    /// Replaces this tab's page.
    Location(TabId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    Open { url: String, title: String, search: bool },
    SwitchToTab { tab: TabId, title: String, url: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommandBarEvent {
    QueryChanged(String),
    Confirmed(Suggestion),
    Dismissed,
}

pub struct CommandBar {
    pub mode: CommandBarMode,
    input: Entity<TextInput>,
    suggestions: Vec<Suggestion>,
    selected: usize,
    /// The panel's width, which the window sets from the room it has.
    pub width: Pixels,
    /// Whether the panel fills a pop-up window of its own, which gives it its shape.
    pub in_popup: bool,
    theme: Theme,
    _subscription: Subscription,
}

impl EventEmitter<CommandBarEvent> for CommandBar {}

impl CommandBar {
    pub fn new(mode: CommandBarMode, text: String, theme: Theme, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Search or Enter URL…", cx);
            input.text_color = theme.primary_text.into();
            input.placeholder_color = theme.secondary_text.into();
            input.set_text(text, true, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event: &TextInputEvent, cx| match event {
            TextInputEvent::Changed => {
                let query = input.read(cx).text().trim().to_owned();
                cx.emit(CommandBarEvent::QueryChanged(query));
            }
            TextInputEvent::Confirmed => this.confirm(cx),
        });
        Self {
            mode,
            input,
            suggestions: Vec::new(),
            selected: 0,
            width: theme::COMMAND_BAR_WIDTH,
            in_popup: false,
            theme,
            _subscription: subscription,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().trim().to_owned()
    }

    pub fn set_suggestions(&mut self, suggestions: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.selected = self.selected.min(suggestions.len().saturating_sub(1));
        self.suggestions = suggestions;
        cx.notify();
    }

    /// The panel's height for its suggestions, which a pop-up window takes.
    pub fn height(&self) -> Pixels {
        let rows = self.suggestions.len() as f32;
        let mut height = PADDING * 2. + FIELD_HEIGHT;
        if rows > 0. {
            height += GAP + px(0.5) + (ROW_HEIGHT + GAP) * rows;
        }
        height
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(suggestion) = self.suggestions.get(self.selected).cloned() {
            cx.emit(CommandBarEvent::Confirmed(suggestion));
        }
    }

    fn select(&mut self, offset: isize, cx: &mut Context<Self>) {
        if !self.suggestions.is_empty() {
            let count = self.suggestions.len() as isize;
            self.selected = (self.selected as isize + offset).rem_euclid(count) as usize;
            cx.notify();
        }
    }

    fn render_row(&self, index: usize, suggestion: &Suggestion, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let selected = index == self.selected;
        let (icon_name, title, detail) = match suggestion {
            Suggestion::Open { url, title, search } => (
                if *search { "search" } else { "globe" },
                title.clone(),
                if *search { String::new() } else { url.clone() },
            ),
            Suggestion::SwitchToTab { title, url, .. } => ("globe", title.clone(), format!("Switch to Tab · {url}")),
        };
        div()
            .id(("suggestion", index))
            .role(Role::Button)
            .accessibility_id(format!("browser.command.suggestion.{index}"))
            .h(ROW_HEIGHT)
            .flex_none()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .when(selected, |row| row.bg(theme.command_bar_neutral_selection))
            .when(!selected, |row| row.hover(|style| style.bg(theme.row_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = index;
                this.confirm(cx);
            }))
            .child(svg().path(icon(icon_name)).size(px(15.)).text_color(if selected {
                gpui::white().into()
            } else {
                theme.sidebar_chrome_foreground
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(14.))
                    .text_color(if selected { gpui::white().into() } else { theme.primary_text })
                    .child(title),
            )
            .when(!detail.is_empty(), |row| {
                row.child(
                    div()
                        .max_w(px(260.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.))
                        .text_color(if selected { gpui::white().opacity(0.8).into() } else { theme.secondary_text })
                        .child(detail),
                )
            })
    }
}

impl Focusable for CommandBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for CommandBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let rows: Vec<_> = self
            .suggestions
            .clone()
            .iter()
            .enumerate()
            .map(|(index, suggestion)| self.render_row(index, suggestion, cx).into_any_element())
            .collect();
        div()
            .id("command-bar")
            .key_context(KEY_CONTEXT)
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(CommandBarEvent::Dismissed)))
            .on_action(cx.listener(|this, _: &SelectPreviousSuggestion, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNextSuggestion, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|_, _: &DismissCommandBar, _, cx| cx.emit(CommandBarEvent::Dismissed)))
            .p(PADDING)
            .flex()
            .flex_col()
            .gap(GAP)
            .bg(theme.command_bar_panel_tint)
            .map(|panel| {
                if self.in_popup {
                    panel.size_full()
                } else {
                    panel
                        .w(self.width)
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.command_bar_panel_border)
                        .shadow_2xl()
                }
            })
            .font_family(theme::ui_font_family())
            .child(
                div()
                    .h(FIELD_HEIGHT)
                    .flex_none()
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(17.))
                    .text_color(theme.primary_text)
                    .child(svg().path(icon("search")).size(px(16.)).text_color(theme.secondary_text))
                    .child(self.input.clone()),
            )
            .when(!rows.is_empty(), |panel| {
                panel.child(div().h(px(0.5)).mx(px(4.)).bg(theme.sidebar_divider)).children(rows)
            })
    }
}
