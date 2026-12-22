//! Help and the command bar open the same report. Only an explicit send can read the current session file.
use super::BrowserWindow;
use crate::ui::{
    code_editor::{CodeEditor, CodeEditorEvent},
    dialogs::card::{self, Look, Role},
    settings::{
        controls::{self, Colors},
        t,
    },
    theme,
};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable, FontWeight, Global, Window, WindowBounds, WindowHandle,
    WindowOptions, div, prelude::*, px, size,
};
mod journal;
pub(super) use journal::{Event, Journal};
const LIMIT: usize = 8000;
impl BrowserWindow {
    pub(super) fn note_event(&mut self, event: Event, page: Option<crate::engine::PageId>) {
        if self.is_incognito() {
            return;
        }
        let engine = page.and_then(|page| crate::engine::EngineKind::from_key(self.engine.page_engine_name(page)));
        self.journal.push(event, engine);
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
    focus: gpui::FocusHandle,
    editor: Entity<CodeEditor>,
    diagnostics: bool,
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
        .is_some_and(|owner| owner.journal.available());
    let display = crate::ui::front_display(cx);
    let size = size(px(card::WIDTH), px(if diagnostics { 446. } else { 410. }));
    let bounds = display
        .as_ref()
        .map(|screen| WindowBounds::Windowed(super::windows::centered_in(screen.visible_bounds(), size)))
        .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size, cx)));
    let options = WindowOptions {
        display_id: display.map(|screen| screen.id()),
        window_bounds: Some(bounds),
        titlebar: None,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        kind: crate::ui::floating_kind(),
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    if let Ok(handle) = cx.open_window_sync(options, |window, cx| {
        window.set_window_title(&t("browser.menu.report_issue"));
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
            Report::new(editor, diagnostics, cx.focus_handle())
        })
    }) {
        #[cfg(target_os = "macos")]
        handle
            .update(cx, |_, popup, _| {
                if let Some(view) = crate::platform::native_view(popup) {
                    // SAFETY: the newly opened popup owns this view on the main thread.
                    unsafe { openarc_native::pip::make_key_window(view) };
                }
            })
            .ok();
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

fn description(message: &str) -> Option<&str> {
    let message = message.trim();
    (!message.is_empty() && !message.contains('\0') && message.encode_utf16().count() <= LIMIT).then_some(message)
}

fn multipart(message: &str, log: &[u8]) -> Option<(String, Vec<u8>)> {
    let boundary = format!("OpenArc-{:016x}{:016x}", getrandom::u64().ok()?, getrandom::u64().ok()?);
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"message\"\r\n\r\n{message}\r\n\
        --{boundary}\r\nContent-Disposition: form-data; name=\"diagnostics\"; filename=\"OpenArc-session.log\"\r\n\
        Content-Type: text/plain; charset=utf-8\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(log);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Some((format!("multipart/form-data; boundary={boundary}"), body))
}

fn submit(base_url: String, message: &str, attach: bool) -> Option<(u16, serde_json::Value)> {
    if !attach {
        return crate::account::HttpAccountServer { base_url }.send(
            "POST",
            "/v1/issues",
            Some(serde_json::json!({"message":message})),
            None,
        );
    }
    let (content_type, body) = multipart(message, &journal::attachment()?)?;
    let (status, answer) = openarc_native::request(
        "POST",
        &format!("{base_url}/v1/issues"),
        &[("Content-Type", &content_type), ("Accept", "application/json")],
        Some(&body),
    )?;
    Some((status, serde_json::from_slice(&answer).unwrap_or_default()))
}

impl Report {
    fn new(editor: Entity<CodeEditor>, diagnostics: bool, focus: gpui::FocusHandle) -> Self {
        Self { focus, editor, attach: diagnostics, diagnostics, state: State::Editing }
    }
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, State::Sending | State::Sent) {
            return;
        }
        let attach = self.attach && self.diagnostics;
        let Some(message) = description(self.editor.read(cx).text()).map(str::to_owned) else {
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
            let result = cx.background_executor().spawn(async move { submit(base_url, &message, attach) }).await;
            this.update_in(cx, |view, window, cx| {
                view.state = match result {
                    Some((202, body)) if body["accepted"] == true => State::Sent,
                    Some((429, _)) => State::Limited,
                    _ => State::Failed,
                };
                if view.state == State::Sent {
                    window.resize(size(px(card::WIDTH), px(270.)));
                    window.focus(&view.focus, cx);
                }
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
        let look = Look::new(colors.dark);
        let sending = self.state == State::Sending;
        let sent = self.state == State::Sent;
        let root = look.card().track_focus(&self.focus).capture_key_down(cx.listener(
            move |this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let modifier = if cfg!(target_os = "macos") { key.modifiers.platform } else { key.modifiers.control };
                if !sending && (key.key == "escape" || (sent && key.key == "enter")) {
                    window.remove_window();
                    cx.stop_propagation();
                } else if !sending && key.key == "enter" && modifier {
                    this.send(window, cx);
                    cx.stop_propagation();
                }
            },
        ));
        let header = div()
            .flex()
            .flex_col()
            .px(px(card::INSET))
            .pt(px(card::INSET))
            .child(look.icon(if sent { "checkmark" } else { "envelope.fill" }))
            .child(
                controls::text(
                    t(if sent { "browser.report.sent" } else { "browser.trace.issue" }),
                    card::TITLE_SIZE,
                    FontWeight::BOLD,
                    look.title,
                )
                .line_height(px(card::TITLE_LINE)),
            )
            .child(
                controls::text("support@openarcbrowser.app", card::TEXT_SIZE, FontWeight::NORMAL, look.message)
                    .line_height(px(card::TEXT_LINE))
                    .mt(px(6.)),
            );
        if sent {
            return root.justify_between().child(header).child(
                look.footer().child(
                    look.button("browser.report.done", &t("browser.share.done"), Role::Default, true)
                        .accessibility_id("browser.report.done")
                        .on_click(|_, window, _| window.remove_window()),
                ),
            );
        }
        self.editor.update(cx, |editor, _| {
            editor.text_color = look.title.into();
            editor.cursor_color = look.title.into();
        });
        let message = self.editor.read(cx).text();
        let length = message.trim().encode_utf16().count();
        let valid = !sending && length > 0 && length <= LIMIT && !message.contains('\0');
        let submit = look
            .button(
                "browser.report.send",
                &if sending { "…".to_string() } else { t("browser.chat.send") },
                Role::Submit,
                valid,
            )
            .accessibility_id("browser.report.send")
            .when(valid, |button| button.on_click(cx.listener(|this, _, window, cx| this.send(window, cx))));
        let cancel = look
            .button("browser.report.cancel", &t("browser.action.cancel"), Role::Cancel, !sending)
            .accessibility_id("browser.report.cancel")
            .when(!sending, |button| button.on_click(|_, window, _| window.remove_window()));
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(card::INSET))
            .mt(px(card::TITLE_MESSAGE))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(65.))
                    .rounded(px(card::FIELD_RADIUS))
                    .bg(look.field_fill)
                    .border_1()
                    .border_color(look.field_border)
                    .when(!sending, |v| v.child(self.editor.clone()))
                    .when(sending, |v| {
                        v.p(px(9.)).overflow_hidden().child(controls::text(
                            message.to_owned(),
                            14.,
                            FontWeight::NORMAL,
                            look.message,
                        ))
                    }),
            )
            .when(self.diagnostics, |v| {
                let label = t("browser.report.attach");
                let view = cx.entity().downgrade();
                v.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .mt(px(16.))
                        .child(
                            controls::text(label.clone(), card::TEXT_SIZE, FontWeight::NORMAL, look.message)
                                .line_height(px(card::TEXT_LINE))
                                .min_w_0(),
                        )
                        .child(controls::switch(
                            "browser.report.attach",
                            label,
                            self.attach,
                            !sending,
                            &colors,
                            move |on, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.attach = on;
                                    cx.notify();
                                })
                                .ok();
                            },
                        )),
                )
            })
            .when(matches!(self.state, State::Failed | State::Limited), |v| {
                v.child(
                    controls::text(
                        t(if self.state == State::Limited {
                            "browser.sync.account.too_many_requests"
                        } else {
                            "browser.report.failed"
                        }),
                        12.,
                        FontWeight::NORMAL,
                        colors.error,
                    )
                    .mt(px(8.)),
                )
            })
            .when(length > LIMIT, |v| {
                v.child(controls::text(format!("{length}/{LIMIT}"), 12., FontWeight::NORMAL, colors.error).mt(px(8.)))
            });
        root.child(header).child(content).child(look.footer().mt(px(card::FIELD_BUTTONS)).child(cancel).child(submit))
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
    fn a_report_uploads_the_whole_log_as_a_file() {
        assert_eq!(description(" Hello "), Some("Hello"));
        assert_eq!(description(" "), None);
        assert_eq!(description(&"a".repeat(LIMIT + 1)), None);
        let log = "W1  +0.000s  WindowOpened\n".repeat(1000);
        let (kind, body) = multipart("Report", log.as_bytes()).unwrap();
        let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
        let text = String::from_utf8(body).unwrap();
        assert!(text.contains("filename=\"OpenArc-session.log\""));
        assert!(text.ends_with(&format!("\r\n\r\n{log}\r\n--{boundary}--\r\n")));
    }
}
