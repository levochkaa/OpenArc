//! Find in page: a 300 × 32 pt bar 10 pt inside the page's top trailing corner, as the AppKit interface's
//! `BrowserFindBarNSView` lays it out: a magnifier, the text, the match count or "NOT FOUND", Previous and Next,
//! a divider and Close.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Pixels, Role, Subscription, Window,
    actions, div, prelude::*, px, svg,
};

use crate::ui::settings::ts;
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    motion::Curve,
    symbols::{Weight, symbol},
    text_input::{TextInput, TextInputEvent},
    theme::{self, Theme},
};

actions!(find_bar, [DismissFind, FindPrevious, AskAboutPage]);

const KEY_CONTEXT: &str = "FindBar";
pub const WIDTH: Pixels = px(300.);
pub const HEIGHT: Pixels = px(32.);
/// From the page's top and trailing edges.
pub const INSET: Pixels = px(10.);

/// The bar in a Peek, little window or web app shares its window with the native page.
/// Leave the bar's rectangle visible and clickable through the page holder.
pub(super) fn panel(bar: &Entity<FindBar>) -> gpui::Div {
    div()
        .relative()
        .w(WIDTH)
        .h(HEIGHT)
        .child(bar.clone())
        .child(crate::platform::over_pages::marker_rounded(crate::platform::popup_card_corner(theme::FIND_BAR_RADIUS)))
}

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", DismissFind, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-enter", FindPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new(super::keys(format!("{}-enter", super::primary_modifier())), AskAboutPage, Some(KEY_CONTEXT)),
    ]
}

/// What the last find found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FindResult {
    None,
    Matches { active: Option<i64>, count: i64 },
    NotFound,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FindEvent {
    /// Find `text` from the start, or step to the next or previous match of the same text.
    Find {
        text: String,
        forward: bool,
        next: bool,
    },
    /// Command-Return, or Return while nothing matches: Ask on Page for text that reads as a question, the next
    /// match otherwise (`BrowserFindBarNSView`).
    Ask(String),
    Dismissed,
}

pub struct FindBar {
    input: Entity<TextInput>,
    result: FindResult,
    theme: Theme,
    _subscription: Subscription,
}

impl EventEmitter<FindEvent> for FindBar {}

impl FindBar {
    pub fn new(theme: Theme, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(ts("browser.find_bar.placeholder"), cx);
            input.text_color = theme.find_bar_text.into();
            input.placeholder_color = theme.find_bar_placeholder.into();
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event: &TextInputEvent, cx| {
            let text = input.read(cx).text().to_owned();
            match event {
                TextInputEvent::Changed { .. } => {
                    if text.is_empty() {
                        this.result = FindResult::None;
                        cx.notify();
                    }
                    cx.emit(FindEvent::Find { text, forward: true, next: false });
                }
                TextInputEvent::Confirmed if this.result == FindResult::NotFound => cx.emit(FindEvent::Ask(text)),
                TextInputEvent::Confirmed => cx.emit(FindEvent::Find { text, forward: true, next: true }),
            }
        });
        Self { input, result: FindResult::None, theme, _subscription: subscription }
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().to_owned()
    }

    /// The engine counted the matches.
    pub fn set_matches(&mut self, matches: i64, active: i64, cx: &mut Context<Self>) {
        self.result = if self.text(cx).is_empty() {
            FindResult::None
        } else if matches == 0 {
            FindResult::NotFound
        } else {
            FindResult::Matches { active: (active > 0).then_some(active), count: matches }
        };
        cx.notify();
    }

    /// How many matches the engine counted for the text, when it counted any.
    pub fn match_count(&self) -> Option<i64> {
        match self.result {
            FindResult::Matches { count, .. } => Some(count),
            FindResult::NotFound => Some(0),
            FindResult::None => None,
        }
    }

    /// Matches were found, which Find Next and Find Previous step through.
    pub fn has_matches(&self) -> bool {
        matches!(self.result, FindResult::Matches { count, .. } if count > 0)
    }

    /// Use Selection to Find: the text to find, selected and found at once.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.input.update(cx, |input, cx| input.set_text(text, true, cx));
    }

    /// ⌘F while the bar shows: its text selected, for the next one to replace.
    pub fn select_text(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.select_whole(cx));
    }

    pub(super) fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if !text.is_empty() {
            cx.emit(FindEvent::Find { text, forward, next: true });
        }
    }
}

impl Focusable for FindBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let magnifier = symbol("magnifyingglass", 13., Weight::Medium);
        // The find bar's buttons: 22 pt, symbols of 12 pt, heavy.
        let style = ButtonStyle {
            width: None,
            size: px(22.),
            corner_radius: px(5.),
            symbol_size: 12.,
            symbol_weight: Weight::Heavy,
            foreground: theme.find_bar_control,
            hover_background: theme.find_bar_control_hover,
            pressed_background: None,
            resting_background: None,
            pressed_foreground: None,
            disabled_foreground: Some(theme.find_bar_control_disabled),
            pressed_scale: 1.,
            hover_curve: Curve::HOVER,
            press_curve: Curve::PRESS,
            swallows_press: false,
        };
        let centered = |center_inset: f32| WIDTH - px(center_inset) - px(11.);
        let shows_matches = matches!(self.result, FindResult::Matches { .. });
        let count = match self.result {
            FindResult::Matches { active: Some(active), count } => format!("{active}/{count}"),
            FindResult::Matches { active: None, count } => count.to_string(),
            _ => String::new(),
        };
        let close = chrome_button("browser.find.close", "xmark", style, PressEffect::None, true, &theme, window, cx)
            .role(Role::Button)
            .accessibility_id("browser.find.close")
            .aria_label(crate::ui::settings::strings::t("browser.find_bar.close"))
            .absolute()
            .left(centered(15.75))
            .top((HEIGHT - px(22.)) / 2.)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FindEvent::Dismissed)));
        let mut bar = div()
            .id("browser.find.overlay")
            .key_context(KEY_CONTEXT)
            .occlude()
            .on_action(cx.listener(|_, _: &DismissFind, _, cx| cx.emit(FindEvent::Dismissed)))
            // In a pop-up window of its own (Windows, Linux) the browser window does not hear the key.
            .on_action(cx.listener(|this, _: &super::window::FindInPage, _, cx| this.select_text(cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &AskAboutPage, _, cx| cx.emit(FindEvent::Ask(this.text(cx)))))
            .relative()
            .w(WIDTH)
            .h(HEIGHT)
            // In a pop-up window of its own on Windows, whose corners the system rounds.
            .rounded(crate::platform::popup_card_corner(theme::FIND_BAR_RADIUS))
            .bg(theme.find_bar_fill)
            // 25 % black, blurred 8, 3 pt down.
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: gpui::point(px(0.), px(3.)),
                blur_radius: px(4.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .child(
                svg()
                    .path(magnifier.path)
                    .absolute()
                    .left(px(10.) - px(1.25) + (px(16.) - magnifier.size.width) / 2.)
                    .top((HEIGHT - magnifier.size.height) / 2.)
                    .w(magnifier.size.width)
                    .h(magnifier.size.height)
                    .text_color(theme.find_bar_symbol),
            )
            .child(
                div()
                    .id("browser.find.query")
                    .role(Role::TextInput)
                    .accessibility_id("browser.find.query")
                    .aria_label(crate::ui::settings::strings::t("browser.find_bar.placeholder"))
                    .aria_value(self.text(cx))
                    .absolute()
                    .left(px(32.))
                    .right(px(if self.result == FindResult::None { 30.5 + 8. } else { 110. }))
                    .top((HEIGHT - px(18.)) / 2.)
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .child(self.input.clone()),
            );
        if shows_matches {
            let previous =
                chrome_button("browser.find.previous", "arrow.up", style, PressEffect::None, true, &theme, window, cx)
                    .role(Role::Button)
                    .accessibility_id("browser.find.previous")
                    .aria_label(crate::ui::settings::strings::t("browser.find_bar.previous_match"))
                    .absolute()
                    .left(centered(74.25))
                    .top((HEIGHT - px(22.)) / 2.)
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx)));
            let next =
                chrome_button("browser.find.next", "arrow.down", style, PressEffect::None, true, &theme, window, cx)
                    .role(Role::Button)
                    .accessibility_id("browser.find.next")
                    .aria_label(crate::ui::settings::strings::t("browser.find_bar.next_match"))
                    .absolute()
                    .left(centered(48.25))
                    .top((HEIGHT - px(22.)) / 2.)
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx)));
            bar = bar
                .child(
                    div()
                        .id("browser.find.count")
                        .role(Role::Label)
                        .accessibility_id("browser.find.count")
                        .aria_value(count.clone())
                        .absolute()
                        .right(px(74.25 + 5.25 + 14.5 - 3.5))
                        .top((HEIGHT - px(16.)) / 2. + px(1.5))
                        .h(px(16.))
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.find_bar_control)
                        .child(count),
                )
                .child(previous)
                .child(next);
        }
        if self.result == FindResult::NotFound {
            bar = bar.child(
                div()
                    .id("browser.find.not_found")
                    .role(Role::Label)
                    .accessibility_id("browser.find.not_found")
                    .aria_value(crate::ui::settings::strings::t("browser.find_bar.not_found").to_uppercase())
                    .absolute()
                    .right(px(30.5 + 6. - 3.5))
                    .top((HEIGHT - px(13.)) / 2. + px(0.5))
                    .h(px(13.))
                    .text_size(px(10.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme.find_bar_not_found)
                    .child(crate::ui::settings::strings::t("browser.find_bar.not_found").to_uppercase()),
            );
        }
        if self.result != FindResult::None {
            bar = bar.child(
                div()
                    .absolute()
                    .left(WIDTH - px(30.5))
                    .top((HEIGHT - px(18.)) / 2.)
                    .w(px(1.))
                    .h(px(18.))
                    .bg(theme.find_bar_divider),
            );
        }
        bar.child(close)
    }
}
