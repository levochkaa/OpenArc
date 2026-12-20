//! Help and the command bar open the same report. The preview is the exact attachment frozen when the form opens.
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
        .map(|owner| owner.journal.preview())
        .unwrap_or_default();
    let display = crate::ui::front_display(cx);
    let size = size(px(card::WIDTH), px(if diagnostics.is_empty() { 410. } else { 530. }));
    let bounds = display
        .as_ref()
        .map(|screen| WindowBounds::Windowed(super::windows::centered_in(screen.visible_bounds(), size)))
        .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size, cx)));
    let options = WindowOptions {
        display_id: display.map(|screen| screen.id()),
        window_bounds: Some(bounds),
        titlebar: None,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        kind: gpui::WindowKind::PopUp,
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
    fn new(editor: Entity<CodeEditor>, diagnostics: String, focus: gpui::FocusHandle) -> Self {
        Self { focus, editor, attach: !diagnostics.is_empty(), diagnostics, state: State::Editing }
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
            .when(!self.diagnostics.is_empty(), |v| {
                v.child(
                    look.checkbox("browser.report.attach", t("browser.report.attach"), self.attach)
                        .accessibility_id("browser.report.attach")
                        .when(!sending, |v| {
                            v.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                                this.attach = !this.attach;
                                cx.notify();
                            }))
                        }),
                )
            })
            .when(self.attach, |v| {
                v.child(
                    div()
                        .id("report-preview")
                        .mt(px(9.))
                        .h(px(106.))
                        .flex_none()
                        .overflow_y_scroll()
                        .rounded(px(card::FIELD_RADIUS))
                        .p(px(8.))
                        .bg(look.tile)
                        .child(
                            controls::text(self.diagnostics.clone(), 12., FontWeight::NORMAL, look.message)
                                .font_family("monospace")
                                .line_height(px(15.))
                                .flex_none(),
                        ),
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
    fn attachment_requires_the_switch_and_an_actual_journal() {
        for log in [None, Some("")] {
            assert_eq!(payload(" Hello ", log), Some(serde_json::json!({"message":"Hello"})));
        }
        assert_eq!(payload("Report", Some("log")).unwrap()["diagnostics"], "log");
        assert_eq!(payload(" ", None), None);
        assert_eq!(payload(&"a".repeat(LIMIT + 1), None), None);
    }
}
