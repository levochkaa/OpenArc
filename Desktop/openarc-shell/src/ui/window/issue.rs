//! Help and the command bar open the same report. Keep only typed, window-local
//! events in memory. The preview is the exact attachment frozen when the form opens.
use super::BrowserWindow;
use crate::ui::{
    code_editor::{CodeEditor, CodeEditorEvent},
    settings::{
        controls::{self, Colors},
        t,
    },
    theme,
};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable, FontWeight, Global, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const CAPACITY: usize = 64;
const RECENT: Duration = Duration::from_secs(15 * 60);
const LIMIT: usize = 8000;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Event {
    LoadStarted,
    LoadFinished,
    RendererExited,
    TabSelected,
    TabClosed,
    SaveFailed,
    SaveRecovered,
}
#[derive(Default)]
pub(super) struct Journal(VecDeque<(Instant, Event, Option<crate::engine::EngineKind>)>);
impl Journal {
    pub(super) fn push(&mut self, now: Instant, event: Event, engine: Option<crate::engine::EngineKind>) {
        while self.0.len() >= CAPACITY || self.0.front().is_some_and(|(at, ..)| now.duration_since(*at) > RECENT) {
            self.0.pop_front();
        }
        self.0.push_back((now, event, engine));
    }
    fn preview(&self, now: Instant) -> String {
        use std::fmt::Write as _;
        #[cfg(target_os = "macos")]
        let version = super::menu_commands::application_info();
        #[cfg(not(target_os = "macos"))]
        let version =
            format!("OpenArc {} ({})\n{}", openarc_update::VERSION, openarc_update::BUILD, std::env::consts::OS);
        let mut out = format!("{version} {}", std::env::consts::ARCH);
        for (at, event, engine) in self.0.iter().rev() {
            let age = now.duration_since(*at);
            if age > RECENT {
                break;
            }
            let _ = write!(out, "\n-{}s  {event:?}", age.as_secs());
            if let Some(engine) = engine {
                let _ = write!(out, "  {}", engine.key());
            }
        }
        out
    }
}

impl BrowserWindow {
    pub(super) fn note_event(&mut self, event: Event, page: Option<crate::engine::PageId>) {
        if self.is_incognito() {
            return;
        }
        let engine = page.and_then(|page| crate::engine::EngineKind::from_key(self.engine.page_engine_name(page)));
        self.journal.push(Instant::now(), event, engine);
    }
}
#[derive(Default)]
struct Panel(Vec<(Option<gpui::WindowId>, WindowHandle<Report>)>);
impl Global for Panel {}
#[derive(PartialEq, Clone, Copy)]
enum State {
    Editing,
    Sending,
    Failed,
    Limited,
    Sent,
}
struct Report {
    editor: Entity<CodeEditor>,
    diagnostics: String,
    attach: bool,
    state: State,
}
pub(super) fn open(cx: &mut App) {
    // Keep drafts separate, especially when moving between regular and private windows.
    let owner = BrowserWindow::front_window(cx);
    let key = owner.map(|w| w.window_id());
    let mut panels = cx.try_global::<Panel>().map(|p| p.0.clone()).unwrap_or_default();
    panels.retain(|(_, handle)| handle.read(cx).is_ok());
    if let Some((_, handle)) = panels.iter().find(|(id, _)| *id == key) {
        handle.update(cx, |_, window, _| window.activate_window()).ok();
        return;
    }
    let diagnostics = owner
        .and_then(|handle| handle.read(cx).ok())
        .filter(|owner| !owner.is_incognito())
        .map(|owner| owner.journal.preview(Instant::now()))
        .unwrap_or_default();
    let display = crate::ui::front_display(cx);
    let size = size(px(470.), px(462.));
    let bounds = display
        .as_ref()
        .map(|screen| WindowBounds::Windowed(super::windows::centered_in(screen.visible_bounds(), size)))
        .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size, cx)));
    let options = WindowOptions {
        display_id: display.map(|screen| screen.id()),
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(t("browser.menu.report_issue").into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    if let Ok(handle) = cx.open_window_sync(options, |window, cx| {
        let editor = cx.new(|cx| {
            let mut editor = CodeEditor::new("", 14., (9., 8.), window, cx);
            editor.font_family = Some(theme::ui_font_family().into());
            editor.accessibility = Some(("browser.report.message".into(), t("browser.trace.issue").into()));
            editor
        });
        window.focus(&editor.focus_handle(cx), cx);
        cx.new(|cx| {
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
            cx.subscribe(&editor, |_, _, _: &CodeEditorEvent, cx| cx.notify()).detach();
            Report::new(editor, diagnostics)
        })
    }) {
        panels.push((key, handle));
        cx.set_global(Panel(panels));
    }
}

// A custom sync host is not a support mailbox. Only isolated checks can
// substitute a local HTTP test service for the OpenArc API.
fn support_api(isolated: bool, local: Option<String>) -> Option<String> {
    if !isolated {
        return Some("https://api.openarcbrowser.app".into());
    }
    local.filter(|url| url.strip_prefix("http://127.0.0.1:").is_some_and(|port| port.parse::<u16>().is_ok()))
}

fn payload(message: &str, diagnostics: Option<&str>) -> Option<serde_json::Value> {
    let message = message.trim();
    if message.is_empty() || message.contains('\0') || message.encode_utf16().count() > LIMIT {
        return None;
    }
    let mut body = serde_json::json!({"message":message});
    if let Some(log) = diagnostics.filter(|v| !v.is_empty()) {
        body["diagnostics"] = log.into();
    }
    Some(body)
}

impl Report {
    fn new(editor: Entity<CodeEditor>, diagnostics: String) -> Self {
        Self { editor, attach: !diagnostics.is_empty(), diagnostics, state: State::Editing }
    }
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, State::Sending | State::Sent) {
            return;
        }
        let Some(body) = payload(self.editor.read(cx).text(), self.attach.then_some(&self.diagnostics)) else {
            return;
        };
        let isolated = crate::session::runtime_suffix(crate::launch::args()).is_some();
        let Some(base_url) = support_api(isolated, std::env::var("OPENARC_SYNC_BASE_URL").ok()) else {
            self.state = State::Failed;
            cx.notify();
            return;
        };
        self.state = State::Sending;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    crate::account::HttpAccountServer { base_url }.send("POST", "/v1/issues", Some(body), None)
                })
                .await;
            this.update(cx, |view, cx| {
                view.state = match result {
                    Some((202, body)) if body["accepted"] == true => State::Sent,
                    Some((429, _)) => State::Limited,
                    _ => State::Failed,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
impl Render for Report {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let sending = self.state == State::Sending;
        let heading = |s| controls::text(s, 16., FontWeight::SEMIBOLD, colors.label);
        let root = div()
            .size_full()
            .bg(colors.window)
            .font_family(theme::ui_font_family())
            .flex()
            .flex_col()
            .p(px(24.))
            .gap(px(12.))
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" && !sending {
                    window.remove_window();
                    cx.stop_propagation();
                }
            });
        if self.state == State::Sent {
            return root
                .justify_center()
                .items_center()
                .child(heading(t("browser.report.sent")))
                .child(controls::note("support@openarcbrowser.app", &colors))
                .child(controls::button(
                    "browser.report.done",
                    t("browser.share.done"),
                    true,
                    &colors,
                    |window, _| window.remove_window(),
                ));
        }
        self.editor.update(cx, |editor, _| {
            editor.text_color = colors.label.into();
            editor.cursor_color = colors.label.into();
        });
        let message = self.editor.read(cx).text();
        let length = message.trim().encode_utf16().count();
        let valid = !sending && length > 0 && length <= LIMIT && !message.contains('\0');
        let owner = cx.weak_entity();
        let toggle = controls::switch(
            "browser.report.attach",
            t("browser.report.attach"),
            self.attach,
            true,
            &colors,
            move |on, _, cx| {
                owner
                    .update(cx, |view, cx| {
                        view.attach = on;
                        cx.notify();
                    })
                    .ok();
            },
        );
        let owner = cx.weak_entity();
        let send = controls::button(
            "browser.report.send",
            if sending { "…".to_owned() } else { t("browser.chat.send") },
            valid,
            &colors,
            move |window, cx| {
                owner.update(cx, |view, cx| view.send(window, cx)).ok();
            },
        );
        let send = if valid { send.bg(theme::accent_color()).text_color(gpui::white()) } else { send };
        let cancel =
            controls::button("browser.report.cancel", t("browser.action.cancel"), !sending, &colors, |window, _| {
                window.remove_window()
            });
        root.child(heading(t("browser.trace.issue")))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(65.))
                    .rounded(px(9.))
                    .bg(colors.field_fill)
                    .border_1()
                    .border_color(colors.field_stroke)
                    .when(!sending, |v| v.child(self.editor.clone()))
                    .when(sending, |v| {
                        v.p(px(9.)).overflow_hidden().child(controls::note(message.to_owned(), &colors))
                    }),
            )
            .when(!self.diagnostics.is_empty(), |v| {
                v.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(controls::text(t("browser.report.attach"), 13., FontWeight::MEDIUM, colors.label))
                        .child(toggle.when(sending, |v| v.invisible())),
                )
            })
            .when(self.attach, |v| {
                v.child(
                    div()
                        .id("report-preview")
                        .h(px(100.))
                        .overflow_y_scroll()
                        .rounded(px(8.))
                        .p(px(8.))
                        .bg(colors.card_fill)
                        .child(
                            controls::text(self.diagnostics.clone(), 12., FontWeight::NORMAL, colors.secondary)
                                .font_family("monospace"),
                        ),
                )
            })
            .when(matches!(self.state, State::Failed | State::Limited), |v| {
                v.child(controls::text(
                    t(if self.state == State::Limited {
                        "browser.sync.account.too_many_requests"
                    } else {
                        "browser.report.failed"
                    }),
                    12.,
                    FontWeight::NORMAL,
                    colors.error,
                ))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().child(controls::note("support@openarcbrowser.app", &colors)))
                    .when(length > LIMIT, |v| {
                        v.child(controls::text(format!("{length}/{LIMIT}"), 11., FontWeight::NORMAL, colors.error))
                    })
                    .child(cancel)
                    .child(send),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_never_follow_custom_sync_hosts() {
        let custom = Some("https://custom.example".to_string());
        assert_eq!(support_api(false, custom.clone()).as_deref(), Some("https://api.openarcbrowser.app"));
        assert_eq!(support_api(true, custom), None);
        assert_eq!(support_api(true, Some("http://127.0.0.1:123@host".into())), None);
        assert!(support_api(true, Some("http://127.0.0.1:123".into())).is_some());
    }

    #[test]
    fn attachment_requires_the_switch_and_an_actual_journal() {
        for log in [None, Some("")] {
            assert_eq!(payload(" Hello ", log), Some(serde_json::json!({"message":"Hello"})));
        }
        assert_eq!(payload("Report", Some("log")).unwrap()["diagnostics"], "log");
        assert_eq!(payload(" ", None), None);
        assert_eq!(payload(&"a".repeat(LIMIT + 1), None), None);
    }
    #[test]
    fn only_recent_events_fit_the_journal() {
        let mut journal = Journal::default();
        let now = Instant::now();
        journal.push(now, Event::RendererExited, None);
        for _ in 0..CAPACITY {
            journal.push(now, Event::LoadFinished, Some(crate::engine::EngineKind::Chrome));
        }
        assert_eq!(journal.0.len(), CAPACITY);
        assert!(!journal.preview(now).contains("RendererExited"));
        assert!(!journal.preview(now + RECENT + Duration::from_secs(1)).contains("LoadFinished"));
    }
}
