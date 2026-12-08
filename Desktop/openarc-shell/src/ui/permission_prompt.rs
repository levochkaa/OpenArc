//! A page's permission request, as the AppKit interface's `BrowserSitePermissionPromptView` shows it over the top of
//! the asking page: "<site> wants to", a row for each thing it asks for, and Block or Allow. The engine keeps the
//! answer for the site.

use std::time::{Duration, Instant};

use gpui::{Context, EventEmitter, FontWeight, Pixels, Role, SharedString, Window, div, prelude::*, px, svg};

use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    symbols::{Weight, symbol},
    theme::{self, Theme},
};

pub const WIDTH: Pixels = px(320.);
/// From the page's top leading corner.
pub const INSET: Pixels = px(12.);
const PADDING: f32 = 16.;
const CORNER: f32 = 12.;
const BUTTON_HEIGHT: f32 = 30.;
const BUTTON_MIN_WIDTH: f32 = 72.;
/// Chrome ignores input this soon after a prompt appears, so a double click on one prompt's Allow cannot answer the
/// next one.
const INPUT_DELAY: Duration = Duration::from_millis(500);

/// Allow, Block, or closed without an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PermissionAnswer(pub Option<bool>);

/// What one kind of request asks, as the AppKit interface's `BrowserSitePermissionKind` says it, and its symbol.
fn kind(name: &str) -> (&'static str, &'static str) {
    let computer = if cfg!(target_os = "macos") { "Mac" } else { "computer" };
    match (name, computer) {
        ("camera", _) => ("video", "Use your camera"),
        ("microphone", _) => ("mic", "Use your microphone"),
        ("location", _) => ("location", "Know your location"),
        ("notifications", _) => ("bell", "Show notifications"),
        ("clipboard", _) => ("doc.on.clipboard", "See text and images you copy"),
        ("midi", _) => ("pianokeys", "Use your MIDI devices"),
        ("windowManagement", _) => ("macwindow.on.rectangle", "Manage windows on all your displays"),
        ("localFonts", "Mac") => ("textformat", "Use the fonts on your Mac"),
        ("localFonts", _) => ("textformat", "Use the fonts on your computer"),
        ("idleDetection", "Mac") => ("moon.zzz", "Know when you are using your Mac"),
        ("idleDetection", _) => ("moon.zzz", "Know when you are using your computer"),
        ("storageAccess", _) => ("externaldrive", "Use its cookies on this site"),
        ("multipleDownloads", _) => ("square.and.arrow.down.on.square", "Download several files"),
        (_, "Mac") => ("hand.raised", "Use other features of your Mac"),
        _ => ("hand.raised", "Use other features of your computer"),
    }
}

/// The site as the prompt names it: its host, or the whole origin when it has none.
pub fn display_origin(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if host.is_empty() { origin.to_owned() } else { host.to_owned() }
}

pub struct PermissionPrompt {
    pub prompt: u64,
    title: SharedString,
    kinds: Vec<String>,
    theme: Theme,
    shown_at: Instant,
}

impl EventEmitter<PermissionAnswer> for PermissionPrompt {}

impl PermissionPrompt {
    pub fn new(prompt: u64, origin: &str, kinds: Vec<String>, theme: Theme) -> Self {
        Self {
            prompt,
            title: format!("{} wants to", display_origin(origin)).into(),
            kinds,
            theme,
            shown_at: Instant::now(),
        }
    }

    /// The prompt's height for its rows.
    pub fn height(&self) -> Pixels {
        px(PADDING * 2. + 20. + 12. + self.kinds.len() as f32 * 24. + 12. + BUTTON_HEIGHT)
    }

    /// "<site> wants to: <kind>, <kind>", for checks.
    pub fn describe(&self) -> String {
        format!("{}: {}", self.title, self.kinds.join(", "))
    }

    /// Answers as the prompt's button does, once its input delay is over.
    pub fn answer(&mut self, answer: Option<bool>, cx: &mut Context<Self>) {
        if self.shown_at.elapsed() < INPUT_DELAY {
            return;
        }
        cx.emit(PermissionAnswer(answer));
    }
}

impl Render for PermissionPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let button = |id: &'static str, label: &'static str, primary: bool, answer: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(label)
                .h(px(BUTTON_HEIGHT))
                .min_w(px(BUTTON_MIN_WIDTH))
                .px(px(12.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .map(|button| {
                    if primary {
                        button.bg(theme::accent_color()).text_color(gpui::white())
                    } else {
                        button
                            .bg(theme.button_background)
                            .hover(|style| style.bg(theme.button_hover_background))
                            .text_color(theme.primary_text)
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.answer(Some(answer), cx)))
                .child(label)
        };
        let close_style = ButtonStyle { size: px(16.), symbol_size: 10., ..ButtonStyle::sidebar_close(&theme) };
        let close = chrome_button(
            "browser.site-permission.dismiss",
            "xmark",
            close_style,
            PressEffect::None,
            true,
            &theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.site-permission.dismiss")
        .aria_label("Close")
        .absolute()
        .right(px(PADDING))
        .top(px(PADDING + 2.))
        .on_click(cx.listener(|this, _, _, cx| this.answer(None, cx)));
        let rows =
            self.kinds.iter().map(|name| {
                let (symbol_name, title) = kind(name);
                let icon = symbol(symbol_name, 13., Weight::Medium);
                div()
                    .id(SharedString::from(format!("browser.site-permission.kind.{name}")))
                    .accessibility_id(format!("browser.site-permission.kind.{name}"))
                    .h(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(18.)).flex().justify_center().child(
                        svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.primary_text),
                    ))
                    .child(div().text_size(px(13.)).text_color(theme.primary_text).truncate().child(title))
            });
        div()
            .id("browser.site-permission")
            .role(Role::Group)
            .accessibility_id("browser.site-permission")
            .aria_label(self.title.clone())
            .occlude()
            .relative()
            .w(WIDTH)
            .h(self.height())
            .rounded(crate::platform::popup_card_corner(px(CORNER)))
            .bg(theme.find_bar_fill)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: gpui::point(px(0.), px(3.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .p(px(PADDING))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("browser.site-permission.title")
                    .accessibility_id("browser.site-permission.title")
                    .h(px(20.))
                    .pr(px(24.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(self.title.clone()),
            )
            .child(div().mt(px(12.)).flex().flex_col().gap(px(8.)).children(rows))
            .child(
                div()
                    .mt(px(20.))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(button("browser.site-permission.block", "Block", false, false, cx))
                    .child(button("browser.site-permission.allow", "Allow", true, true, cx)),
            )
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_site_by_its_host() {
        assert_eq!(display_origin("https://maps.example.com/"), "maps.example.com");
        assert_eq!(display_origin("http://localhost:47740/"), "localhost:47740");
        assert_eq!(display_origin("file:///"), "file:///");
    }
}
