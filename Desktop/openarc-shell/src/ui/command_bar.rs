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
        favicons,
        symbols::{Weight, symbol},
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
    },
};

actions!(command_bar, [DismissCommandBar, SelectPreviousSuggestion, SelectNextSuggestion]);

const KEY_CONTEXT: &str = "CommandBar";
/// The AppKit interface's `BrowserCommandBarLayout`, standard style.
const OUTER_PADDING: Pixels = px(4.);
const FIELD_HEIGHT: Pixels = px(60.);
const FIELD_LEADING: Pixels = px(22.);
const FIELD_FONT_SIZE: Pixels = px(18.);
const SYMBOL_WIDTH: Pixels = px(18.);
const ROW_CONTENT_SPACING: Pixels = px(12.);
const ROW_HEIGHT: Pixels = px(46.);
const ROW_SPACING: Pixels = px(4.);
const ROW_PADDING: Pixels = px(13.);
/// Above and below the list of suggestions.
const LIST_INSET: Pixels = px(8.);
const CORNER_RADIUS: Pixels = px(14.);
/// At most this many rows show; the list scrolls past them.
pub const MAXIMUM_VISIBLE_SUGGESTIONS: usize = 5;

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
    Open {
        url: String,
        title: String,
        search: bool,
    },
    SwitchToTab {
        tab: TabId,
        title: String,
        url: String,
    },
    /// A note whose title or text match: its title, and a line of its text around the match.
    Note {
        note: String,
        title: String,
        detail: Option<String>,
    },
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
    /// The selected row's fill: the selected Space's color, or blue without one.
    pub selection: gpui::Rgba,
    _subscription: Subscription,
}

impl EventEmitter<CommandBarEvent> for CommandBar {}

impl CommandBar {
    pub fn new(mode: CommandBarMode, text: String, theme: Theme, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Search or Enter URL...", cx);
            input.text_color = theme.primary_text.into();
            // The system's placeholder color, as the AppKit field's placeholder string takes.
            input.placeholder_color =
                if theme.dark { gpui::hsla(0., 0., 1., 0.55) } else { gpui::hsla(0., 0., 0., 0.25) };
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
            selection: theme.command_bar_neutral_selection,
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
        panel_height(self.suggestions.len())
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
        let white: gpui::Rgba = gpui::white().into();
        let page_icon = match suggestion {
            Suggestion::SwitchToTab { url, .. } | Suggestion::Open { url, search: false, .. } => favicons::icon(url),
            Suggestion::Open { .. } | Suggestion::Note { .. } => None,
        };
        let (symbol_name, title, detail, switches) = match suggestion {
            Suggestion::Open { title, search, .. } => (
                if *search { "magnifyingglass" } else { "globe" },
                title.clone(),
                // The typed text's own page shows only its address.
                String::new(),
                false,
            ),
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
        let arrow = symbol("arrow.right", 13., Weight::Medium);
        div()
            .id(("suggestion", index))
            .role(Role::Button)
            .accessibility_id(format!("browser.command.suggestion.{index}"))
            .aria_label(title.clone())
            .relative()
            .h(ROW_HEIGHT)
            .flex_none()
            .rounded(px(6.))
            .when(selected, |row| row.bg(self.selection))
            .when(!selected, |row| row.hover(|style| style.bg(theme.command_bar_suggestion_selected)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = index;
                this.confirm(cx);
            }))
            .child(
                div()
                    .absolute()
                    .left(ROW_PADDING)
                    .top((ROW_HEIGHT - px(14.)) / 2.)
                    .w(SYMBOL_WIDTH)
                    .h(px(14.))
                    .flex()
                    .justify_center()
                    .map(|column| match page_icon {
                        Some(image) => column.child(gpui::img(image).size(px(16.)).mt(px(-1.))),
                        None => column.child(
                            svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(if selected {
                                white
                            } else {
                                theme.command_bar_row_icon
                            }),
                        ),
                    }),
            )
            .child(
                // As AppKit's row label lays its text: 1.5 pt inside the label's frame at 41 pt, and 1.5 pt above the
                // row's middle.
                div()
                    .absolute()
                    .left(px(42.5))
                    .right(if switches { px(12. + 24. + 9. + 100.) } else { ROW_PADDING })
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
                            .text_color(if selected { white } else { theme.command_bar_row_text })
                            .child(title),
                    )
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
                                .text_color(if selected {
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
                        // AppKit's label ends 9 pt before the tile, its text 5 pt inside the label's end.
                        .right(px(12. + 24. + 9. + 5.))
                        .top((ROW_HEIGHT - px(18.)) / 2. - px(1.5))
                        .h(px(18.))
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if selected { white } else { theme.secondary_text })
                        .child("Switch to Tab"),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(12.))
                        .top((ROW_HEIGHT - px(24.)) / 2.)
                        .size(px(24.))
                        .rounded(px(6.))
                        .bg(if selected { white } else { theme.command_bar_panel_border })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg().path(arrow.path).w(arrow.size.width).h(arrow.size.height).text_color(if selected {
                                self.selection
                            } else {
                                theme.primary_text
                            }),
                        ),
                )
            })
    }
}

/// The panel's height with `rows` suggestions.
pub fn panel_height(rows: usize) -> Pixels {
    let visible = rows.min(MAXIMUM_VISIBLE_SUGGESTIONS);
    OUTER_PADDING
        + FIELD_HEIGHT
        + if visible > 0 {
            px(1.) + list_height(visible) + if rows > visible { OUTER_PADDING } else { px(0.) }
        } else {
            OUTER_PADDING
        }
}

fn list_height(rows: usize) -> Pixels {
    ROW_HEIGHT * rows as f32 + ROW_SPACING * rows.saturating_sub(1) as f32 + LIST_INSET * 2.
}

/// Where the panel's top sits in an area `height` tall: centered for a full list, between 92 pt from the top
/// and as much from the bottom.
pub fn top_inset(height: Pixels) -> Pixels {
    let estimated = OUTER_PADDING + FIELD_HEIGHT + px(1.) + list_height(MAXIMUM_VISIBLE_SUGGESTIONS) + OUTER_PADDING;
    let centered = (height - estimated) / 2.;
    let maximum = (height - estimated - px(92.)).max(px(8.));
    centered.max(px(92.)).min(maximum)
}

impl Focusable for CommandBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for CommandBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        // The field shows the selected row's symbol once something is typed.
        let field_symbol = match self.suggestions.get(self.selected) {
            _ if self.query(cx).is_empty() => "magnifyingglass",
            Some(Suggestion::Open { search: true, .. }) | None => "magnifyingglass",
            Some(Suggestion::Note { .. }) => "note.text",
            Some(_) => "globe",
        };
        let magnifier = symbol(field_symbol, 18., Weight::Semibold);
        let rows_empty = self.suggestions.is_empty();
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
            .flex()
            .flex_col()
            .bg(theme.command_bar_panel_tint)
            .map(|panel| {
                if self.in_popup {
                    panel.size_full()
                } else {
                    // The border is drawn over the panel, as AppKit strokes it, and takes no room.
                    panel
                        .relative()
                        .w(self.width)
                        .rounded(CORNER_RADIUS)
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(CORNER_RADIUS)
                                .border_1()
                                .border_color(theme.command_bar_panel_border),
                        )
                        // The AppKit panel's shadow: 38 % black, a Gaussian of 40 pt, offset 18 pt, which a layer of an
                        // unflipped view takes upward.
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::hsla(0., 0., 0., 0.38),
                            offset: gpui::point(px(0.), px(-18.)),
                            blur_radius: px(40.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                }
            })
            .font_family(theme::ui_font_family())
            .child(
                div()
                    .relative()
                    .mt(OUTER_PADDING)
                    .h(FIELD_HEIGHT)
                    .flex_none()
                    .child(
                        div()
                            .absolute()
                            .left(FIELD_LEADING)
                            .top((FIELD_HEIGHT - px(18.)) / 2.)
                            .w(SYMBOL_WIDTH)
                            .h(px(18.))
                            .flex()
                            .justify_center()
                            .child(
                                svg()
                                    .path(magnifier.path)
                                    .w(magnifier.size.width)
                                    .h(magnifier.size.height)
                                    .text_color(theme.primary_text),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(FIELD_LEADING + SYMBOL_WIDTH + ROW_CONTENT_SPACING)
                            .right(FIELD_LEADING)
                            // The field's text sits half a point above the middle, level with the AppKit field's.
                            .top((FIELD_HEIGHT - px(28.)) / 2. - px(0.5))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .text_size(FIELD_FONT_SIZE)
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.primary_text)
                            .child(self.input.clone()),
                    ),
            )
            .when(!rows.is_empty(), |panel| {
                panel
                    .child(div().mx(OUTER_PADDING * 2.).h(px(1.)).flex_none().bg(theme.command_bar_panel_border))
                    .child(
                        div()
                            .id("browser.command.suggestion-scroll")
                            .mx(OUTER_PADDING * 2.)
                            .h(list_height(rows.len().min(MAXIMUM_VISIBLE_SUGGESTIONS)))
                            .overflow_y_scroll()
                            .py(LIST_INSET)
                            .flex()
                            .flex_col()
                            .gap(ROW_SPACING)
                            .children(rows),
                    )
            })
            .when(rows_empty, |panel| panel.pb(OUTER_PADDING))
    }
}
