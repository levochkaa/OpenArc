//! The note at the window's top trailing corner, as the Mac app's `BrowserCaptureToastView` shows it: one line after
//! a page tool (Hide Distracting Items starting, Highlight Selection, Back to Search Results finding nothing), held
//! 4 s then faded over 0.2 s; and after a capture is copied, "Screenshot Copied to Clipboard" with Save and Share,
//! for 5 s. It takes the Space's pale color, or a light gray without one, with black text.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{AnyElement, Context, Pixels, Rgba, SharedString, Task, Window, div, prelude::*, px, svg};

use super::BrowserWindow;
use crate::ui::{
    settings::strings::t,
    symbols::{Weight, symbol},
};

const NOTE_HOLD: Duration = Duration::from_secs(4);
const COPIED_HOLD: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(200);
/// The note's height and its gap to the window's corner; the copied picture's.
const NOTE_HEIGHT: f32 = 41.;
const NOTE_INSET: f32 = 4.5;
const COPIED_HEIGHT: f32 = 42.;
const COPIED_INSET: f32 = 8.;
/// Text starts this far in; the label's own inset of 2 pt each side comes on top, as AppKit measures it 4 pt wider.
const LEADING: f32 = 12.;

/// What the note says.
#[derive(Clone)]
pub(super) enum PageNoteKind {
    Text(String),
    /// A capture copied to the clipboard, its PNG for Save and Share.
    Copied(Arc<Vec<u8>>),
}

#[derive(Default)]
pub(super) struct PageNoteState {
    note: Option<(PageNoteKind, Instant)>,
    timer: Option<Task<()>>,
}

impl PageNoteKind {
    fn hold(&self) -> Duration {
        match self {
            Self::Text(_) => NOTE_HOLD,
            Self::Copied(_) => COPIED_HOLD,
        }
    }

    /// How opaque it is `elapsed` after it showed; `None` once it has gone. A copied picture's note goes at once.
    fn opacity(&self, elapsed: Duration) -> Option<f32> {
        let hold = self.hold();
        match self {
            _ if elapsed < hold => Some(1.),
            Self::Text(_) if elapsed < hold + FADE => Some(1. - (elapsed - hold).as_secs_f32() / FADE.as_secs_f32()),
            _ => None,
        }
    }
}

impl BrowserWindow {
    /// Shows the note in place of the one showing.
    pub(super) fn show_page_note(&mut self, kind: PageNoteKind, cx: &mut Context<Self>) {
        let until = kind.hold() + FADE;
        self.page_note.note = Some((kind, Instant::now()));
        self.page_note.timer = Some(cx.spawn(async move |this, cx| {
            // Drawn again as it starts to fade and once it has gone.
            cx.background_executor().timer(until - FADE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
            cx.background_executor().timer(FADE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
        cx.notify();
    }

    /// A page tool's line of text.
    pub(super) fn show_page_tool_note(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.show_page_note(PageNoteKind::Text(text.into()), cx);
    }

    pub(super) fn render_page_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (kind, since) = self.page_note.note.clone()?;
        let Some(opacity) = kind.opacity(since.elapsed()) else {
            self.page_note.note = None;
            return None;
        };
        if opacity < 1. {
            window.request_animation_frame();
        }
        let fill = self
            .shown_space_theme()
            .and_then(|theme| theme.colors.first().cloned())
            .map(|key| {
                let pale = openarc_core::space_theme::palette(key).tinted_light;
                Rgba { r: pale.red as f32, g: pale.green as f32, b: pale.blue as f32, a: 1. }
            })
            .unwrap_or(Rgba { r: 0.93, g: 0.93, b: 0.93, a: 1. });
        let black: Rgba = gpui::black().into();
        let label = |text: SharedString| {
            div()
                .px(px(2.))
                .text_size(px(14.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(black)
                .whitespace_nowrap()
                .child(text)
        };
        let (inset, card) = match kind {
            PageNoteKind::Text(text) => (
                NOTE_INSET,
                div()
                    .id("browser.page-note")
                    .h(px(NOTE_HEIGHT))
                    .px(px(LEADING))
                    .flex()
                    .items_center()
                    .child(label(text.into())),
            ),
            PageNoteKind::Copied(png) => {
                let button = |id: &'static str| {
                    div()
                        .id(id)
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(Rgba { a: 0.12, ..black })
                        .bg(Rgba { r: 1., g: 1., b: 1., a: 0.5 })
                        .cursor_pointer()
                };
                let share = symbol("square.and.arrow.up", 14., Weight::Regular);
                let save_png = png.clone();
                (
                    COPIED_INSET,
                    div()
                        .id("browser.page-note")
                        .h(px(COPIED_HEIGHT))
                        .pl(px(LEADING))
                        .pr(px(8.))
                        .flex()
                        .items_center()
                        .child(label(t("browser.capture.toast_copied").into()))
                        .child(
                            button("browser.page-note.save")
                                .ml(px(10.))
                                .w(px(48.))
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(black)
                                .child(t("browser.capture.toast_save"))
                                .on_click(
                                    cx.listener(move |this, _, window, cx| this.save_copied(&save_png, window, cx)),
                                ),
                        )
                        .child(
                            button("browser.page-note.share")
                                .ml(px(6.))
                                .w(px(32.))
                                .child(
                                    svg().path(share.path).w(share.size.width).h(share.size.height).text_color(black),
                                )
                                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                    this.share_copied(&png, event.position(), window, cx)
                                })),
                        ),
                )
            }
        };
        Some(
            div()
                .absolute()
                .top(px(inset))
                .right(px(inset))
                .opacity(opacity)
                .occlude()
                .child(card.rounded(px(12.)).bg(fill))
                .into_any_element(),
        )
    }

    /// Save: the copied picture to a file the person names.
    fn save_copied(&mut self, png: &Arc<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        let directory = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join("Downloads");
        let name = format!("{}.png", t("browser.capture.file_name"));
        let panel = crate::ui::dialogs::FilePanel { types: &["public.png"], title: "", message: "" };
        let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &directory);
        let png = png.clone();
        cx.spawn_in(window, async move |_, _| {
            if let Some(path) = chosen.await {
                std::fs::write(&path, png.as_slice()).ok();
            }
        })
        .detach();
    }

    /// Share: the system's share picker with the picture as a file.
    fn share_copied(
        &mut self,
        png: &Arc<Vec<u8>>,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        let path = std::env::temp_dir().join(format!("{}.png", t("browser.capture.file_name")));
        if std::fs::write(&path, png.as_slice()).is_err() {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            let url = format!("file://{}", path.to_string_lossy().replace(' ', "%20"));
            let bounds = (f64::from(f32::from(position.x)), f64::from(f32::from(position.y)), 1., 1.);
            // SAFETY: the window's own view, on the main thread.
            unsafe { openarc_native::share(view, bounds, &url) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (position, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_holds_then_fades_and_a_copied_picture_goes_at_once() {
        let note = PageNoteKind::Text("Hi".into());
        assert_eq!(note.opacity(Duration::from_secs(1)), Some(1.));
        assert!((note.opacity(Duration::from_millis(4100)).unwrap() - 0.5).abs() < 0.01);
        assert_eq!(note.opacity(Duration::from_millis(4300)), None);
        let copied = PageNoteKind::Copied(Arc::new(Vec::new()));
        assert_eq!(copied.opacity(Duration::from_millis(4900)), Some(1.));
        assert_eq!(copied.opacity(Duration::from_millis(5050)), None);
    }
}
