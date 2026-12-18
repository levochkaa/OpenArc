//! Alerts and questions over a window, in OpenArc's own card (the AppKit interface's `BrowserAlert`): on macOS the
//! native shim's `OAAlert`, a sheet on the window; on Windows and Linux the shell's own, drawn in a pop-up window over
//! the browser window: a 450-point card, an optional icon tile, a bold title over the message and any fields, and the
//! buttons at the bottom trailing corner, the default one last (blue, or red when it deletes) with a Return key drawn
//! after its title and the cancel one with an Esc key. A page there is a child window that covers whatever GPUI draws
//! in the window, so nothing drawn in the window itself could show over it. While one is up the window under it takes
//! no clicks, as a sheet keeps them; Return chooses the default button and Escape cancels.
//!
//! [`install`] also routes GPUI's own `Window::prompt` here on Windows and Linux, where GPUI would draw the question
//! inside the window (Linux) or show a task dialog titled "Info" (Windows).

use gpui::AsyncWindowContext;

use crate::ui::settings::{t, ts};
use openarc_native::settings::AlertActions;
/// What a link prompt gave, as [`openarc_native::LinkAnswer`].
pub use openarc_native::{LinkAnswer, RemoveButton};

/// Asks for a line of text with OK and Cancel: the text trimmed, `None` when cancelled or left empty.
pub async fn prompt(cx: &mut AsyncWindowContext, title: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::prompt(title, value)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let request = imp::Request {
            title: title.to_owned(),
            field: Some((value.to_owned(), String::new())),
            buttons: vec![t("browser.js_dialog.ok"), t("browser.action.cancel")],
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        let text = answer.text.trim().to_owned();
        (answer.button == Some(0) && !text.is_empty()).then_some(text)
    }
}

/// [`prompt`] with `message` under the title, which explains what to type.
pub async fn prompt_explained(cx: &mut AsyncWindowContext, title: &str, message: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::prompt_explained(title, message, value)
    }
    #[cfg(not(target_os = "macos"))]
    {
        name_prompt_explained(cx, title, message, value, "", ts("browser.js_dialog.ok"))
            .await
            .map(|text| text.trim().to_owned())
    }
}

/// Asks for a name with `confirm` and Cancel, showing `placeholder` while the field is empty: the text as typed,
/// empty when left so, `None` when cancelled.
pub async fn name_prompt(
    cx: &mut AsyncWindowContext,
    title: &str,
    value: &str,
    placeholder: &str,
    confirm: &str,
) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::name_prompt(title, value, placeholder, confirm)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let request = imp::Request {
            title: title.to_owned(),
            field: Some((value.to_owned(), placeholder.to_owned())),
            buttons: vec![confirm.to_owned(), t("browser.action.cancel")],
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        (answer.button == Some(0)).then_some(answer.text)
    }
}

/// Windows and Linux: [`name_prompt`] with `message` under the title, as the Mac's sheets that explain the name.
#[cfg(not(target_os = "macos"))]
pub async fn name_prompt_explained(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    value: &str,
    placeholder: &str,
    confirm: &str,
) -> Option<String> {
    let request = imp::Request {
        title: title.to_owned(),
        message: message.to_owned(),
        field: Some((value.to_owned(), placeholder.to_owned())),
        buttons: vec![confirm.to_owned(), t("browser.action.cancel")],
        cancel: Some(1),
        ..imp::Request::default()
    };
    let answer = imp::ask(cx, request).await;
    (answer.button == Some(0)).then_some(answer.text)
}

/// Asks for an address with `confirm`, Cancel and `remove` where `place` puts it, the field showing `placeholder`
/// while empty; `None` when cancelled.
pub async fn link_prompt(
    cx: &mut AsyncWindowContext,
    title: &str,
    value: &str,
    placeholder: &str,
    confirm: &str,
    remove: &str,
    place: RemoveButton,
) -> Option<LinkAnswer> {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::link_prompt(title, value, placeholder, confirm, remove, place)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut buttons = vec![confirm.to_owned()];
        let (cancel, remove_at) = match place {
            RemoveButton::Second => {
                buttons.extend([remove.to_owned(), t("browser.action.cancel")]);
                (2, Some(1))
            }
            RemoveButton::Last => {
                buttons.extend([t("browser.action.cancel"), remove.to_owned()]);
                (1, Some(2))
            }
            RemoveButton::Hidden => {
                buttons.push(t("browser.action.cancel"));
                (1, None)
            }
        };
        let request = imp::Request {
            title: title.to_owned(),
            field: Some((value.to_owned(), placeholder.to_owned())),
            buttons,
            cancel: Some(cancel),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        match answer.button {
            Some(0) => Some(LinkAnswer::Link(answer.text.trim().to_owned())),
            Some(button) if Some(button) == remove_at => Some(LinkAnswer::Remove),
            _ => None,
        }
    }
}

/// The first button answers Return. The last answers Escape or a closed window.
pub async fn alert(cx: &mut AsyncWindowContext, title: &str, message: &str, buttons: &[&str]) -> usize {
    alert_with_actions(cx, title, message, buttons, AlertActions::cancel_last(buttons.len())).await
}

/// Settings must not replace GPUI's single pending prompt or start a modal loop over another sheet.
pub fn can_prompt(window: &gpui::Window) -> bool {
    if window.has_active_prompt() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: the window owns its view through this update on the main thread.
        crate::platform::native_view(window).is_some_and(|view| unsafe { openarc_native::can_present_sheet(view) })
    }
    #[cfg(not(target_os = "macos"))]
    true
}

/// Rename on the originating Settings window, even if a different window is now key.
pub async fn profile_name_prompt(
    cx: &mut AsyncWindowContext,
    title: &str,
    value: &str,
    confirm: &str,
    cancel: &str,
) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let (sender, receiver) = async_channel::bounded(1);
        cx.update(|window, _| {
            if window.has_active_prompt() {
                return None;
            }
            let view = crate::platform::native_view(window)?;
            // SAFETY: the shim copies the strings and only borrows this window's view during the call.
            unsafe {
                openarc_native::profile_name_sheet(view, title, value, confirm, cancel, move |answer| {
                    sender.try_send(answer).ok();
                });
            }
            Some(())
        })
        .ok()??;
        receiver.recv().await.ok().flatten()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let request = imp::Request {
            title: title.to_owned(),
            field: Some((value.to_owned(), value.to_owned())),
            buttons: vec![confirm.to_owned(), cancel.to_owned()],
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        (answer.button == Some(0)).then_some(answer.text)
    }
}

#[cfg(target_os = "macos")]
async fn alert_with_actions(
    _cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
) -> usize {
    openarc_native::settings::alert_with_actions(title, message, buttons, actions)
}

#[cfg(not(target_os = "macos"))]
async fn alert_with_actions(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
) -> usize {
    let request = imp::Request {
        title: title.to_owned(),
        message: message.to_owned(),
        buttons: if buttons.is_empty() {
            vec![t("browser.js_dialog.ok")]
        } else {
            buttons.iter().map(|&b| b.to_owned()).collect()
        },
        cancel: Some(actions.cancel),
        destructive: actions.destructive,
        ..Default::default()
    };
    actions.resolve(imp::ask(cx, request).await.button, buttons.len())
}

/// Windows and Linux: a question with `buttons`, the first the default and the one at `cancel` what Escape
/// chooses; the index chosen, `None` when the dialog went without a choice.
#[cfg(not(target_os = "macos"))]
pub async fn choose(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    cancel: usize,
) -> Option<usize> {
    let request = imp::Request {
        title: title.to_owned(),
        message: message.to_owned(),
        buttons: buttons.iter().map(|&button| button.to_owned()).collect(),
        cancel: Some(cancel),
        ..Default::default()
    };
    imp::ask(cx, request).await.button
}

/// [`alert`] from outside a window's task (Settings' panes): over the window in front, then `done` with the button
/// chosen. On macOS the alert is modal and `done` runs at once.
pub fn alert_then(
    cx: &mut gpui::App,
    title: &str,
    message: &str,
    buttons: &[&str],
    done: impl FnOnce(usize, &mut gpui::App) + 'static,
) {
    alert_then_with_actions(cx, title, message, buttons, AlertActions::cancel_last(buttons.len()), done)
}

/// As [`alert_then`], with explicit roles for Settings questions that can remove data.
pub fn alert_then_with_actions(
    cx: &mut gpui::App,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
    done: impl FnOnce(usize, &mut gpui::App) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let answer = openarc_native::settings::alert_with_actions(title, message, buttons, actions);
        done(answer, cx);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(window) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else {
            done(actions.resolve(None, buttons.len()), cx);
            return;
        };
        let (title, message) = (title.to_owned(), message.to_owned());
        let buttons: Vec<String> = buttons.iter().map(|&button| button.to_owned()).collect();
        window
            .update(cx, |_, window, cx| {
                window
                    .spawn(cx, async move |cx| {
                        let buttons: Vec<&str> = buttons.iter().map(String::as_str).collect();
                        let answer = alert_with_actions(cx, &title, &message, &buttons, actions).await;
                        cx.update(|_, cx| done(answer, cx)).ok();
                    })
                    .detach();
            })
            .ok();
    }
}

/// A warning with the confirming button first and, unless `cancel` is empty, Cancel; and a "don't ask again" box
/// where the question has one: whether it was confirmed and whether the box was ticked. On macOS a sheet on the
/// window.
pub async fn confirm(cx: &mut AsyncWindowContext, question: &openarc_native::Confirmation<'_>) -> (bool, bool) {
    confirm_styled(cx, question, openarc_native::ConfirmationStyle::default()).await
}

/// A destructive confirmation keeps the same keyboard and fallback behavior as a plain question.
pub async fn confirm_removal(
    cx: &mut AsyncWindowContext,
    question: &openarc_native::Confirmation<'_>,
    icon: &str,
) -> (bool, bool) {
    confirm_styled(cx, question, openarc_native::ConfirmationStyle { icon: Some(icon), destructive: true }).await
}

async fn confirm_styled(
    cx: &mut AsyncWindowContext,
    question: &openarc_native::Confirmation<'_>,
    style: openarc_native::ConfirmationStyle<'_>,
) -> (bool, bool) {
    #[cfg(target_os = "macos")]
    {
        let Some(view) = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten() else {
            return (false, false);
        };
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's view is live while the window is, and this runs on its thread outside any update.
        unsafe {
            openarc_native::confirm_sheet_with_style(view, question, style, move |confirmed, suppressed| {
                sender.try_send((confirmed, suppressed)).ok();
            });
        }
        receiver.recv().await.unwrap_or((false, false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut buttons = vec![question.confirm.to_owned()];
        if !question.cancel.is_empty() {
            buttons.push(question.cancel.to_owned());
        }
        let request = imp::Request {
            title: question.title.to_owned(),
            message: question.message.to_owned(),
            cancel: Some(buttons.len() - 1),
            buttons,
            suppression: question.suppression.map(str::to_owned),
            icon: style.icon.map(str::to_owned),
            destructive: style.destructive.then_some(0),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        (answer.button == Some(0), answer.suppressed)
    }
}

/// A page's JavaScript dialog, as Chrome words it ("<site> says"): whether it was accepted, and a prompt's text.
pub async fn page_dialog(
    cx: &mut AsyncWindowContext,
    kind: crate::engine::PageDialogKind,
    origin: &str,
    message: &str,
    default_text: &str,
) -> (bool, Option<String>) {
    use crate::engine::PageDialogKind;
    let host =
        origin.split_once("://").map_or(origin, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or_default();
    let title = if host.is_empty() {
        t("browser.webkit.dialog.title")
    } else {
        crate::ui::settings::tf("browser.page_dialog.host_title", &[host])
    };
    match kind {
        PageDialogKind::Alert => {
            alert(cx, &title, message, &[ts("browser.js_dialog.ok")]).await;
            (true, None)
        }
        PageDialogKind::Confirm => {
            (alert(cx, &title, message, &[ts("browser.js_dialog.ok"), ts("browser.action.cancel")]).await == 0, None)
        }
        // An HTTP sign-in prompt is cancelled until its form is drawn here (engine::PageEngine::answer_sign_in).
        // Answered with the name and password (`answer_page_dialog`, `sign_in`).
        PageDialogKind::SignIn => (false, None),
        PageDialogKind::BeforeUnload => {
            // The engine names what the page is leaving for: a reload, or another page.
            let (title, confirm) = if message == "reload" {
                (ts("browser.page_dialog.reload_title"), ts("browser.context.reload"))
            } else {
                (ts("browser.page_dialog.leave_title"), ts("browser.page_dialog.leave"))
            };
            let buttons = [confirm, ts("browser.action.cancel")];
            let leave = alert(cx, title, ts("browser.page_dialog.unsaved_changes"), &buttons).await;
            (leave == 0, None)
        }
        PageDialogKind::Prompt => {
            #[cfg(target_os = "macos")]
            let answer = {
                let _ = message;
                openarc_native::name_prompt(&title, default_text, "", ts("browser.js_dialog.ok"))
            };
            #[cfg(not(target_os = "macos"))]
            let answer = {
                let request = imp::Request {
                    title,
                    message: message.to_owned(),
                    field: Some((default_text.to_owned(), String::new())),
                    buttons: vec![t("browser.js_dialog.ok"), t("browser.action.cancel")],
                    cancel: Some(1),
                    ..imp::Request::default()
                };
                let answer = imp::ask(cx, request).await;
                (answer.button == Some(0)).then_some(answer.text)
            };
            (answer.is_some(), answer)
        }
    }
}

/// Shows a page's JavaScript dialog over `window` ([`page_dialog`]) and gives the engine the answer.
#[allow(clippy::too_many_arguments)]
pub fn answer_page_dialog(
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    dialog: u64,
    kind: crate::engine::PageDialogKind,
    message: String,
    default_text: String,
    origin: String,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> gpui::Task<()> {
    window.spawn(cx, async move |cx| {
        if kind == crate::engine::PageDialogKind::SignIn {
            let credentials = sign_in(cx, &origin, &message).await;
            engine.answer_sign_in(dialog, credentials);
            return;
        }
        let (accepted, text) = page_dialog(cx, kind, &origin, &message, &default_text).await;
        engine.answer_dialog(dialog, accepted, text);
    })
}

/// What Settings ▸ Passwords' editor answers, as [`openarc_native::settings::LoginEdit`].
pub use openarc_native::settings::{LoginEdit, LoginEditor};

/// Settings ▸ Passwords' editor over the window: on macOS the AppKit interface's sheet (`presentPasswordEditor`); on
/// Windows and Linux the shell's dialog with the username, the password (hidden until Show Password is ticked) and
/// the editor's buttons, the password field taking the keys first as the sheet's does.
pub async fn edit_login(cx: &mut AsyncWindowContext, editor: &LoginEditor<'_>) -> LoginEdit {
    #[cfg(target_os = "macos")]
    {
        let Some(view) = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten() else {
            return LoginEdit::Cancel;
        };
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's view is live while the window is, and this runs on its thread outside any update.
        unsafe {
            openarc_native::settings::edit_login_sheet(view, editor, move |answer| {
                sender.try_send(answer).ok();
            });
        }
        receiver.recv().await.unwrap_or(LoginEdit::Cancel)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let request = imp::Request {
            title: editor.title.to_owned(),
            field: Some((editor.username.to_owned(), editor.username_label.to_owned())),
            password: Some(editor.password_label.to_owned()),
            password_text: editor.password.to_owned(),
            reveal: Some(editor.show_label.to_owned()),
            focus_password: true,
            buttons: vec![editor.save.to_owned(), editor.cancel.to_owned(), editor.delete.to_owned()],
            destructive: Some(2),
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        match answer.button {
            Some(0) => LoginEdit::Save { username: answer.text, password: answer.password },
            Some(2) => LoginEdit::Delete,
            _ => LoginEdit::Cancel,
        }
    }
}

/// A message with OK over the window: on macOS a sheet, as the AppKit interface tells a failed password edit.
pub async fn message(cx: &mut AsyncWindowContext, title: &str) {
    #[cfg(target_os = "macos")]
    {
        if let Some(view) = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten() {
            // SAFETY: the window's view is live while the window is, and this runs on its thread.
            unsafe { openarc_native::settings::message_sheet(view, title) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    alert(cx, title, "", &[ts("browser.js_dialog.ok")]).await;
}

/// Windows and Linux: chooses the button titled `label` of the dialog shown last, as its click does, for the control
/// file; false when no dialog shows one.
pub fn press_shown(label: &str, cx: &mut gpui::App) -> bool {
    #[cfg(not(target_os = "macos"))]
    return imp::press_shown(label, cx) || crate::ui::page_sheets::press(label, cx);
    #[cfg(target_os = "macos")]
    {
        let _ = (label, cx);
        false
    }
}

/// The title of the shell's dialog shown, if one is (Windows, Linux), for the control file's `state`.
pub fn shown_title() -> Option<String> {
    #[cfg(not(target_os = "macos"))]
    return imp::SHOWN.with(|shown| shown.borrow().last().cloned());
    #[cfg(target_os = "macos")]
    None
}

/// A site's HTTP sign-in, as Chrome asks for it: "Sign in" to `origin` with Username and Password, Sign In and
/// Cancel; the name and password, `None` when cancelled. On macOS the engine shows its own.
pub async fn sign_in(cx: &mut AsyncWindowContext, origin: &str, message: &str) -> Option<(String, String)> {
    #[cfg(target_os = "macos")]
    {
        let _ = (cx, origin, message);
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        let detail = if message.is_empty() {
            crate::ui::settings::tf("browser.http_auth.message", &[origin])
        } else {
            format!("{origin}\n{message}")
        };
        let request = imp::Request {
            title: t("browser.http_auth.title"),
            message: detail,
            field: Some((String::new(), t("browser.password.username"))),
            password: Some(t("browser.password.password")),
            buttons: vec![t("browser.sync.account.sign_in_with_code"), t("browser.action.cancel")],
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        (answer.button == Some(0)).then_some((answer.text, answer.password))
    }
}

/// What a save panel, or an open panel for files, shows besides its own controls, as
/// [`openarc_native::commands::FilePanel`].
pub use openarc_native::commands::FilePanel;

/// A path a panel answers with later: `None` when cancelled.
pub type PanelAnswer<T> = std::pin::Pin<Box<dyn std::future::Future<Output = Option<T>>>>;

/// Asks where to save a file named `name`: on macOS a save panel as a sheet over `window`, as the Mac app's
/// `NSSavePanel.beginSheetModal(for:)`; on Windows and Linux the system's save dialog, starting in `directory`.
pub fn save_path(
    window: &gpui::Window,
    cx: &mut gpui::App,
    name: &str,
    panel: &FilePanel,
    directory: &std::path::Path,
) -> PanelAnswer<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    if let Some(view) = crate::platform::native_view(window) {
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's own view, on the main thread.
        unsafe {
            openarc_native::commands::save_panel_sheet(view, name, panel, move |path| {
                let _ = sender.try_send(path.map(std::path::PathBuf::from));
            })
        };
        return Box::pin(async move { receiver.recv().await.ok().flatten() });
    }
    let _ = (window, panel);
    let chosen = cx.prompt_for_new_path(directory, Some(name));
    Box::pin(async move { chosen.await.ok().and_then(Result::ok).flatten() })
}

/// Asks for files to open, several when `multiple`: on macOS an open panel as a sheet over `window` taking `panel`'s
/// types, as the Mac app's `NSOpenPanel.beginSheetModal(for:)`; on Windows and Linux the system's open dialog.
pub fn open_paths(
    window: &gpui::Window,
    cx: &mut gpui::App,
    multiple: bool,
    panel: &FilePanel,
) -> PanelAnswer<Vec<std::path::PathBuf>> {
    #[cfg(target_os = "macos")]
    if let Some(view) = crate::platform::native_view(window) {
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's own view, on the main thread.
        unsafe {
            openarc_native::commands::file_panel_sheet(view, multiple, panel, move |paths| {
                let _ = sender.try_send(paths.map(|paths| paths.into_iter().map(std::path::PathBuf::from).collect()));
            })
        };
        return Box::pin(async move { receiver.recv().await.ok().flatten() });
    }
    let _ = (window, panel);
    let chosen =
        cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple, prompt: None });
    Box::pin(async move { chosen.await.ok().and_then(Result::ok).flatten() })
}

/// Routes GPUI's `Window::prompt` to the shell's dialogs (Windows, Linux).
/// Windows and Linux: the shell's other sheets ([`crate::ui::page_sheets`]) are listed with the dialogs while they
/// show, for the control file's `state`.
#[cfg(not(target_os = "macos"))]
pub(crate) fn note_shown(title: &str, shown: bool) {
    imp::SHOWN.with(|list| {
        let mut list = list.borrow_mut();
        if shown {
            list.push(title.to_owned());
        } else if let Some(index) = list.iter().rposition(|kept| kept == title) {
            list.remove(index);
        }
    });
}

/// How the platform draws its dialogs, for the shell's other sheets.
#[cfg(not(target_os = "macos"))]
pub(crate) use imp::Style;

/// Both prompt renderers use the same roles, independent of localization and severity.
fn prompt_actions(buttons: &[gpui::PromptButton]) -> AlertActions {
    use gpui::PromptButton;

    let cancel = buttons.iter().position(PromptButton::is_cancel).unwrap_or_else(|| buttons.len().saturating_sub(1));
    let destructive = buttons.iter().position(|button| matches!(button, PromptButton::Destructive(_)));
    AlertActions { cancel, destructive }
}

pub fn install(cx: &mut gpui::App) {
    #[cfg(not(target_os = "macos"))]
    imp::install(cx);
    #[cfg(target_os = "macos")]
    mac::install(cx);
}

/// macOS: GPUI's own `Window::prompt` shows the shell's alert card as a sheet on the window, as the AppKit interface's
/// alerts do, instead of the system's alert.
#[cfg(target_os = "macos")]
mod mac {
    use gpui::{
        App, AppContext as _, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
        PromptResponse, Render, Styled as _, Window, div,
    };

    /// Stands in the window for the sheet while it is up: draws nothing and keeps the prompt's answer.
    struct Pending {
        focus: FocusHandle,
    }

    impl EventEmitter<PromptResponse> for Pending {}

    impl Focusable for Pending {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for Pending {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().id("dialog-pending").track_focus(&self.focus).size_full()
        }
    }

    pub(super) fn install(cx: &mut App) {
        cx.set_prompt_builder(|_, message, detail, buttons, handle, window, cx| {
            let labels: Vec<String> = buttons.iter().map(|button| button.label().to_string()).collect();
            let actions = super::prompt_actions(buttons);
            let pending = cx.new(|cx| Pending { focus: cx.focus_handle() });
            let answer = pending.downgrade();
            let (sender, receiver) = async_channel::bounded::<usize>(1);
            match crate::platform::native_view(window) {
                Some(view) => {
                    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                    // SAFETY: the window's own view, on the main thread.
                    unsafe {
                        openarc_native::choice_sheet(
                            view,
                            message,
                            detail.unwrap_or_default(),
                            &labels,
                            actions,
                            move |index| {
                                sender.try_send(index).ok();
                            },
                        );
                    }
                }
                None => {
                    sender.try_send(actions.cancel).ok();
                }
            }
            cx.spawn(async move |cx| {
                let index = receiver.recv().await.unwrap_or(actions.cancel);
                answer.update(cx, |_, cx| cx.emit(PromptResponse(index))).ok();
            })
            .detach();
            handle.with_view(pending, window, cx)
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::rc::Rc;

    use gpui::{
        App, AppContext as _, AsyncWindowContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Font,
        FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
        PromptResponse, Render, Rgba, SharedString, StatefulInteractiveElement as _, Styled as _, TextRun, Window,
        WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::FluentBuilder as _, px,
        size,
    };

    use crate::ui::{
        text_input::{TextInput, TextInputEvent},
        theme,
    };

    thread_local! {
        /// The titles of the dialogs shown, latest last.
        pub(super) static SHOWN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        /// Their windows, latest last, for the control file's presses.
        static OPEN: std::cell::RefCell<Vec<gpui::AnyWindowHandle>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Chooses the button titled `label` of the dialog shown last, as its click does.
    pub(super) fn press_shown(label: &str, cx: &mut App) -> bool {
        let Some(handle) = OPEN.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|handle| handle.downcast::<DialogView>().is_some_and(|handle| handle.read(cx).is_ok()));
            open.last().and_then(|handle| handle.downcast::<DialogView>())
        }) else {
            return false;
        };
        handle
            .update(cx, |view, window, cx| {
                let index = view.request.buttons.iter().position(|button| button == label)?;
                view.finish(Some(index), window, cx);
                Some(())
            })
            .ok()
            .flatten()
            .is_some()
    }

    #[derive(Default)]
    pub(super) struct Request {
        pub title: String,
        pub message: String,
        /// A text field: its text and placeholder.
        pub field: Option<(String, String)>,
        /// A second field under it, secure (a password): its placeholder.
        pub password: Option<String>,
        /// The second field's text as it opens.
        pub password_text: String,
        /// A box under the fields that shows the second field's text while ticked, with this label.
        pub reveal: Option<String>,
        /// The second field takes the keys first.
        pub focus_password: bool,
        /// The first is the default.
        pub buttons: Vec<String>,
        /// The button Escape chooses.
        pub cancel: Option<usize>,
        /// A "don't ask again" box with this label.
        pub suppression: Option<String>,
        /// A symbol in a tile over the title (an SF Symbol name).
        pub icon: Option<String>,
        /// The button that deletes something, shown in red.
        pub destructive: Option<usize>,
    }

    pub(super) struct Answer {
        /// None when the dialog went without a choice (its window closed).
        pub button: Option<usize>,
        pub text: String,
        /// The second field's text.
        pub password: String,
        pub suppressed: bool,
    }

    /// How the platform draws its dialogs, for the shell's other sheets ([`crate::ui::page_sheets`]); the alerts
    /// draw OpenArc's own card ([`Look`]).
    #[derive(Clone, Copy)]
    pub(crate) struct Style {
        pub title_size: f32,
        pub title_weight: FontWeight,
        pub text_size: f32,
        pub field_height: f32,
        pub field_radius: f32,
        pub button_height: f32,
        pub button_radius: f32,
        pub button_gap: f32,
        pub radius: f32,
        /// Windows: a footer of its own color under the text.
        pub footer: Option<Rgba>,
        pub background: Rgba,
        pub border: Rgba,
        pub text: Rgba,
        pub secondary: Rgba,
        pub field: Rgba,
        pub field_border: Rgba,
        pub button: Rgba,
        pub button_border: Rgba,
        pub accent: Rgba,
        pub accent_text: Rgba,
    }

    fn rgba(hex: u32, alpha: f32) -> Rgba {
        let mut color = gpui::rgb(hex);
        color.a = alpha;
        color
    }

    impl Style {
        pub(crate) fn new(dark: bool) -> Self {
            if cfg!(target_os = "windows") {
                Self {
                    title_size: 20.,
                    title_weight: FontWeight::SEMIBOLD,
                    text_size: 14.,
                    field_height: 32.,
                    field_radius: 4.,
                    button_height: 32.,
                    button_radius: 4.,
                    button_gap: 8.,
                    radius: 8.,
                    footer: Some(if dark { rgba(0x202020, 1.) } else { rgba(0xf3f3f3, 1.) }),
                    background: if dark { rgba(0x2b2b2b, 1.) } else { rgba(0xffffff, 1.) },
                    border: if dark { rgba(0x000000, 0.4) } else { rgba(0x000000, 0.12) },
                    text: if dark { rgba(0xffffff, 1.) } else { rgba(0x000000, 0.9) },
                    secondary: if dark { rgba(0xffffff, 0.79) } else { rgba(0x000000, 0.62) },
                    field: if dark { rgba(0xffffff, 0.06) } else { rgba(0xffffff, 1.) },
                    field_border: if dark { rgba(0xffffff, 0.12) } else { rgba(0x000000, 0.14) },
                    button: if dark { rgba(0xffffff, 0.06) } else { rgba(0xfbfbfb, 1.) },
                    button_border: if dark { rgba(0xffffff, 0.09) } else { rgba(0x000000, 0.1) },
                    accent: if dark { rgba(0x60cdff, 1.) } else { rgba(0x005fb8, 1.) },
                    accent_text: if dark { rgba(0x000000, 1.) } else { rgba(0xffffff, 1.) },
                }
            } else {
                Self {
                    title_size: 18.,
                    title_weight: FontWeight::BOLD,
                    text_size: 14.,
                    field_height: 36.,
                    field_radius: 6.,
                    button_height: 36.,
                    button_radius: 8.,
                    button_gap: 12.,
                    radius: 12.,
                    footer: None,
                    background: if dark { rgba(0x383838, 1.) } else { rgba(0xffffff, 1.) },
                    border: if dark { rgba(0x000000, 0.5) } else { rgba(0x000000, 0.14) },
                    text: if dark { rgba(0xffffff, 1.) } else { rgba(0x000000, 0.8) },
                    secondary: if dark { rgba(0xffffff, 0.8) } else { rgba(0x000000, 0.7) },
                    field: if dark { rgba(0xffffff, 0.1) } else { rgba(0x000000, 0.06) },
                    field_border: rgba(0x000000, 0.),
                    button: if dark { rgba(0xffffff, 0.1) } else { rgba(0x000000, 0.08) },
                    button_border: rgba(0x000000, 0.),
                    accent: if dark { rgba(0x3584e4, 1.) } else { rgba(0x3584e4, 1.) },
                    accent_text: rgba(0xffffff, 1.),
                }
            }
        }
    }

    /// The alerts' own look, the same on every system and as the Mac's (`BrowserAlert`): a 450-point card, the
    /// text column inset 38, an optional icon tile, a bold title, the message, fields, and the buttons 28 points from
    /// the bottom trailing corner, the default last and showing a Return key, the cancel one an Esc key.
    #[derive(Clone, Copy)]
    struct Look {
        background: Rgba,
        title: Rgba,
        message: Rgba,
        tile: Rgba,
        symbol: Rgba,
        secondary_fill: Rgba,
        secondary_border: Rgba,
        secondary_shadow: Rgba,
        secondary_text: Rgba,
        escape_fill: Rgba,
        escape_text: Rgba,
        primary_ring: Rgba,
        primary_shadow: Rgba,
        field_fill: Rgba,
        field_border: Rgba,
        dark: bool,
    }

    const WIDTH: f32 = 450.;
    const INSET: f32 = 38.;
    const ICON: f32 = 62.;
    const ICON_RADIUS: f32 = 13.;
    const SYMBOL: f32 = 26.;
    const ICON_TITLE: f32 = 17.;
    const TITLE_MESSAGE: f32 = 16.;
    const TITLE_FIELD: f32 = 24.;
    const MESSAGE_BUTTONS: f32 = 38.;
    const FIELD_BUTTONS: f32 = 22.;
    const TITLE_SIZE: f32 = 17.;
    const TITLE_LINE: f32 = 21.;
    const TEXT_SIZE: f32 = 14.;
    const TEXT_LINE: f32 = 17.;
    // Full addresses in a sharing question may span many lines. Keep its buttons visible, as in OAAlert.
    const MESSAGE_LIMIT: f32 = 16. * TEXT_LINE;
    const FIELD_HEIGHT: f32 = 36.;
    const FIELD_RADIUS: f32 = 5.;
    const FIELD_INSET: f32 = 8.;
    const BUTTON_INSET: f32 = 28.;
    const BUTTON_GAP: f32 = 8.;
    const BUTTON_HEIGHT: f32 = 36.;
    const BUTTON_RADIUS: f32 = 6.;
    const BUTTON_PADDING: f32 = 12.;
    const BUTTON_TEXT: f32 = 13.;
    const HINT_GAP: f32 = 8.;
    const HINT_RADIUS: f32 = 4.;
    const CHECK_ROW: f32 = 20.;
    /// The card's corner where the system leaves it to the window (Linux; Windows rounds the window itself).
    const RADIUS: f32 = 26.;
    const PRIMARY: u32 = 0x3139fb;
    const DESTRUCTIVE: u32 = 0xf53714;

    impl Look {
        fn new(dark: bool) -> Self {
            let pick = |light: Rgba, night: Rgba| if dark { night } else { light };
            Self {
                background: pick(rgba(0xfafbff, 1.), rgba(0x151c30, 1.)),
                title: pick(rgba(0x181b1f, 1.), rgba(0xffffff, 1.)),
                message: pick(rgba(0x434860, 1.), rgba(0xb8bac5, 1.)),
                tile: pick(rgba(0x10134d, 0.1), rgba(0xc3c2fd, 0.2)),
                symbol: pick(rgba(0x181b1f, 1.), rgba(0xffffff, 1.)),
                secondary_fill: pick(rgba(0xffffff, 1.), rgba(0x302f63, 1.)),
                secondary_border: pick(rgba(0xdbdbdb, 1.), rgba(0x6362ae, 1.)),
                secondary_shadow: pick(rgba(0xe2e2e2, 1.), rgba(0x000000, 0.)),
                secondary_text: pick(rgba(0x171717, 1.), rgba(0xebebf0, 1.)),
                escape_fill: pick(rgba(0x000000, 0.1), rgba(0xc7c0d7, 0.2)),
                escape_text: pick(rgba(0x727272, 1.), rgba(0xb7b7e0, 1.)),
                primary_ring: pick(rgba(0xffffff, 0.), rgba(0xffffff, 0.2)),
                primary_shadow: pick(rgba(0x3438b2, 1.), rgba(0x5a61fc, 0.5)),
                field_fill: pick(rgba(0xffffff, 1.), rgba(0xffffff, 0.15)),
                field_border: pick(rgba(0xdbdbdb, 1.), rgba(0xffffff, 0.3)),
                dark,
            }
        }
    }

    /// `fill` with `amount` of `over` laid on it, as a hover or press darkens or lightens a button.
    fn blend(fill: Rgba, over: Rgba, amount: f32) -> Rgba {
        let mix = |a: f32, b: f32| a + (b - a) * amount;
        Rgba { r: mix(fill.r, over.r), g: mix(fill.g, over.g), b: mix(fill.b, over.b), a: fill.a }
    }

    /// The card's height for `request`, as its layout stacks it.
    fn card_height(request: &Request, window: &mut Window) -> f32 {
        let width = WIDTH - INSET * 2.;
        let title = lines(&request.title, TITLE_SIZE, FontWeight::BOLD, width, window).max(1) as f32;
        let message = lines(&request.message, TEXT_SIZE, FontWeight::NORMAL, width, window) as f32;
        let mut height = INSET + if request.icon.is_some() { ICON + ICON_TITLE } else { ICON_TITLE };
        height += title * TITLE_LINE;
        if message > 0. {
            height += TITLE_MESSAGE + (message * TEXT_LINE).min(MESSAGE_LIMIT);
        }
        let mut gap = MESSAGE_BUTTONS;
        if request.field.is_some() {
            height += if message > 0. { TITLE_MESSAGE } else { TITLE_FIELD } + FIELD_HEIGHT;
            gap = FIELD_BUTTONS;
        }
        if request.password.is_some() {
            height += BUTTON_GAP + FIELD_HEIGHT;
        }
        for check in [&request.reveal, &request.suppression] {
            if check.is_some() {
                height += TITLE_MESSAGE + CHECK_ROW;
                gap = FIELD_BUTTONS;
            }
        }
        height + gap + BUTTON_HEIGHT + BUTTON_INSET
    }

    fn lines(text: &str, size: f32, weight: FontWeight, width: f32, window: &mut Window) -> usize {
        if text.is_empty() {
            return 0;
        }
        let run = TextRun {
            len: text.len(),
            font: Font { weight, ..gpui::font(theme::ui_font_family()) },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_text(SharedString::from(text.to_owned()), px(size), &[run], Some(px(width)), None)
            .map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum())
            .unwrap_or(1)
    }

    /// The dialog's pop-up window.
    pub(super) struct DialogView {
        request: Rc<Request>,
        look: Look,
        field: Option<Entity<TextInput>>,
        password: Option<Entity<TextInput>>,
        suppressed: bool,
        revealed: bool,
        focus: FocusHandle,
        answer: Option<async_channel::Sender<Answer>>,
        hovered: Option<usize>,
        pressed: Option<usize>,
        _subscriptions: Vec<gpui::Subscription>,
    }

    impl DialogView {
        fn finish(&mut self, button: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
            self.forget();
            let text = self.field.as_ref().map(|field| field.read(cx).text().to_owned()).unwrap_or_default();
            let password = self.password.as_ref().map(|field| field.read(cx).text().to_owned()).unwrap_or_default();
            if let Some(answer) = self.answer.take() {
                answer.try_send(Answer { button, text, password, suppressed: self.suppressed }).ok();
            }
            window.remove_window();
        }

        /// Leaves the list of dialogs shown.
        fn forget(&self) {
            let title = &self.request.title;
            SHOWN.with(|shown| {
                let mut shown = shown.borrow_mut();
                if let Some(index) = shown.iter().rposition(|kept| kept == title) {
                    shown.remove(index);
                }
            });
        }

        fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
            let mut modifiers = event.keystroke.modifiers;
            if event.keystroke.key == "tab" {
                modifiers.shift = false;
            }
            if modifiers.modified() {
                return;
            }
            match event.keystroke.key.as_str() {
                "escape" => {
                    if let Some(cancel) = self.request.cancel {
                        self.finish(Some(cancel), window, cx);
                    }
                }
                "enter" if self.field.is_none() => self.finish(Some(0), window, cx),
                // Tab moves between the two fields of a sign-in.
                "tab" if self.password.is_some() => {
                    let (Some(field), Some(password)) = (&self.field, &self.password) else { return };
                    let next = if field.read(cx).focus_handle(cx).is_focused(window) { password } else { field };
                    window.focus(&next.read(cx).focus_handle(cx), cx);
                }
                _ => return,
            }
            cx.stop_propagation();
        }

        fn button(&self, index: usize, label: &str, cx: &mut Context<Self>) -> impl IntoElement {
            let look = self.look;
            let request = &self.request;
            let default = index == 0;
            let cancel = request.cancel == Some(index) && request.buttons.len() > 1;
            let white = rgba(0xffffff, 1.);
            let (fill, text, border, shadow) = if request.destructive == Some(index) {
                (rgba(DESTRUCTIVE, 1.), white, None, rgba(0xb4250a, 0.3))
            } else if default {
                (rgba(PRIMARY, 1.), white, Some(look.primary_ring), look.primary_shadow)
            } else {
                (look.secondary_fill, look.secondary_text, Some(look.secondary_border), look.secondary_shadow)
            };
            let secondary = !default;
            let fill = if self.pressed == Some(index) {
                blend(fill, rgba(0x000000, 1.), if secondary { 0.1 } else { 0.15 })
            } else if self.hovered == Some(index) {
                let over = if secondary && look.dark { rgba(0xffffff, 1.) } else { rgba(0x000000, 1.) };
                blend(fill, over, 0.1)
            } else {
                fill
            };
            let hint = if default {
                let glyph = crate::ui::symbols::symbol("drawn.return", 10., crate::ui::symbols::Weight::Semibold);
                Some(
                    div()
                        .flex_none()
                        .w(px(29.))
                        .h(px(21.))
                        .rounded(px(HINT_RADIUS + 1.))
                        .border_2()
                        .border_color(rgba(0xffffff, 0.2))
                        .bg(rgba(0xffffff, 0.1))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            gpui::svg()
                                .path(glyph.path)
                                .w(glyph.size.width)
                                .h(glyph.size.height)
                                .text_color(rgba(0xffffff, 0.9)),
                        )
                        .into_any_element(),
                )
            } else if cancel {
                Some(
                    div()
                        .flex_none()
                        .w(px(35.))
                        .h(px(20.))
                        .rounded(px(HINT_RADIUS))
                        .bg(look.escape_fill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(look.escape_text)
                        .child("ESC")
                        .into_any_element(),
                )
            } else {
                None
            };
            div()
                .id(("dialog-button", index))
                .flex_none()
                .h(px(BUTTON_HEIGHT))
                .pl(px(BUTTON_PADDING))
                // The Return key's ring stands a point past its chip.
                .pr(px(if default { BUTTON_PADDING - 1. } else { BUTTON_PADDING }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(if default { HINT_GAP - 1. } else { HINT_GAP }))
                .rounded(px(BUTTON_RADIUS))
                .bg(fill)
                .when_some(border.filter(|border| border.a > 0.), |button, border| {
                    button.border_1().border_color(border)
                })
                .when(shadow.a > 0., |button| {
                    button.shadow(vec![gpui::BoxShadow {
                        color: shadow.into(),
                        offset: gpui::point(px(0.), px(2.)),
                        blur_radius: px(0.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                })
                .text_size(px(BUTTON_TEXT))
                .line_height(px(16.))
                .text_color(text)
                .child(label.to_owned())
                .children(hint)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hovered = hovered.then_some(index).or(this.hovered.filter(|&shown| shown != index));
                    if !hovered {
                        this.pressed = this.pressed.filter(|&held| held != index);
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.pressed = Some(index);
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.pressed = None;
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.finish(Some(index), window, cx)))
        }
    }

    impl Focusable for DialogView {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for DialogView {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let look = self.look;
            let request = self.request.clone();
            // Right to left in the order added: the default at the trailing edge.
            let buttons: Vec<gpui::AnyElement> = request
                .buttons
                .iter()
                .enumerate()
                .rev()
                .map(|(index, label)| self.button(index, label, cx).into_any_element())
                .collect();
            let boxed = |field: Entity<TextInput>, top: f32| {
                div()
                    .mt(px(top))
                    .h(px(FIELD_HEIGHT))
                    .px(px(FIELD_INSET))
                    .flex()
                    .items_center()
                    .rounded(px(FIELD_RADIUS))
                    .bg(look.field_fill)
                    .border_1()
                    .border_color(look.field_border)
                    .text_size(px(TEXT_SIZE))
                    .child(field)
            };
            let field_top = if request.message.is_empty() { TITLE_FIELD } else { TITLE_MESSAGE };
            let field = self.field.clone().map(|field| boxed(field, field_top));
            let password = self.password.clone().map(|field| boxed(field, BUTTON_GAP));
            let check_box = |id: &'static str, label: String, ticked: bool| {
                div()
                    .id(id)
                    .mt(px(TITLE_MESSAGE))
                    .h(px(CHECK_ROW))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if ticked { rgba(PRIMARY, 1.) } else { look.field_border })
                            .bg(if ticked { rgba(PRIMARY, 1.) } else { look.field_fill })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(rgba(0xffffff, 1.))
                            .when(ticked, |check| check.child("✓")),
                    )
                    .child(div().text_size(px(TEXT_SIZE)).text_color(look.message).child(label))
            };
            let reveal = request.reveal.clone().map(|label| {
                check_box("dialog-reveal", label, self.revealed).on_click(cx.listener(|this, _, _, cx| {
                    this.revealed = !this.revealed;
                    let secure = !this.revealed;
                    if let Some(password) = &this.password {
                        password.update(cx, |field, cx| {
                            field.secure = secure;
                            cx.notify();
                        });
                    }
                    cx.notify();
                }))
            });
            let suppression = request.suppression.clone().map(|label| {
                check_box("dialog-suppression", label, self.suppressed).on_click(cx.listener(|this, _, _, cx| {
                    this.suppressed = !this.suppressed;
                    cx.notify();
                }))
            });
            let icon = request.icon.as_deref().map(|name| {
                let symbol = crate::ui::symbols::symbol(name, SYMBOL, crate::ui::symbols::Weight::Regular);
                div()
                    .size(px(ICON))
                    .mb(px(ICON_TITLE))
                    .rounded(px(ICON_RADIUS))
                    .bg(look.tile)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui::svg()
                            .path(symbol.path)
                            .w(symbol.size.width)
                            .h(symbol.size.height)
                            .text_color(look.symbol),
                    )
            });
            let below_text = request.field.is_some() || request.reveal.is_some() || request.suppression.is_some();
            let text = div()
                .px(px(INSET))
                .pt(px(if icon.is_some() { INSET } else { INSET + ICON_TITLE }))
                .flex()
                .flex_col()
                .children(icon)
                .child(
                    div()
                        .w_full()
                        .text_size(px(TITLE_SIZE))
                        .line_height(px(TITLE_LINE))
                        .font_weight(FontWeight::BOLD)
                        .text_color(look.title)
                        .child(request.title.clone()),
                )
                .when(!request.message.is_empty(), |text| {
                    text.child(
                        div()
                            .id("dialog-message")
                            .w_full()
                            .max_h(px(MESSAGE_LIMIT))
                            .overflow_y_scroll()
                            .mt(px(TITLE_MESSAGE))
                            .text_size(px(TEXT_SIZE))
                            .line_height(px(TEXT_LINE))
                            .text_color(look.message)
                            .child(div().w_full().flex_shrink_0().child(request.message.clone())),
                    )
                })
                .children(field.map(|field| div().w_full().child(field)))
                .children(password.map(|field| div().w_full().child(field)))
                .children(reveal)
                .children(suppression);
            let footer = div()
                .mt(px(if below_text { FIELD_BUTTONS } else { MESSAGE_BUTTONS }))
                .pr(px(BUTTON_INSET))
                .pb(px(BUTTON_INSET))
                .flex()
                .flex_row()
                .justify_end()
                .gap(px(BUTTON_GAP))
                .children(buttons);
            div()
                .id("dialog")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key_down))
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .bg(look.background)
                .rounded(crate::platform::popup_card_corner(px(RADIUS)))
                .overflow_hidden()
                .font_family(theme::ui_font_family())
                .child(text)
                .child(footer)
        }
    }

    /// Shows the dialog over `window` and gives the channel its answer comes on.
    fn open(window: &mut Window, request: Request, cx: &mut App) -> Option<async_channel::Receiver<Answer>> {
        let (sender, receiver) = async_channel::bounded(1);
        let dark = matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
        let look = Look::new(dark);
        let height = card_height(&request, window);
        let bounds = window.bounds();
        let card = size(px(WIDTH), px(height));
        let origin = gpui::point(
            bounds.origin.x + (bounds.size.width - card.width) / 2.,
            bounds.origin.y + ((bounds.size.height - card.height) / 2.).max(px(0.)),
        );
        let relative = origin - bounds.origin;
        let options = WindowOptions {
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, card))),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Opaque,
            ..WindowOptions::default()
        };
        let owner = crate::platform::native_window(window);
        let request = Rc::new(request);
        let waiting = sender.clone();
        let handle = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::own_popup(popup, owner, relative.x, relative.y);
            // Named as it asks, though it draws no title bar: a check finds the dialog's window by it.
            popup.set_window_title(&request.title);
            SHOWN.with(|shown| shown.borrow_mut().push(request.title.clone()));
            OPEN.with(|open| open.borrow_mut().push(popup.window_handle()));
            // The keyboard, also when the app is not in front (Windows shows the window without it then): a
            // page's beforeunload question that a reload asked takes its Escape and Return.
            crate::platform::take_keyboard(crate::platform::native_window(popup) as usize);
            // The field that takes the keys first shows its text selected, as a sheet's first responder does.
            let make = |value: String, placeholder: String, secure: bool, selected: bool, cx: &mut App| {
                cx.new(|cx| {
                    let mut field = TextInput::new(placeholder, cx);
                    field.set_text(value, selected, cx);
                    field.secure = secure;
                    field.text_color = look.title.into();
                    field.placeholder_color = look.message.into();
                    field.cursor_color = look.title.into();
                    field.selection_color = Rgba { a: 0.35, ..rgba(PRIMARY, 1.) }.into();
                    field
                })
            };
            let focus_password = request.focus_password && request.password.is_some();
            let field =
                request.field.clone().map(|(value, placeholder)| make(value, placeholder, false, !focus_password, cx));
            let password = request
                .password
                .clone()
                .map(|placeholder| make(request.password_text.clone(), placeholder, true, focus_password, cx));
            let focus = cx.focus_handle();
            match (&field, &password) {
                (_, Some(password)) if focus_password => popup.focus(&password.read(cx).focus_handle(cx), cx),
                (Some(field), _) => popup.focus(&field.read(cx).focus_handle(cx), cx),
                _ => popup.focus(&focus, cx),
            }
            cx.new(|cx| {
                let subscriptions = field
                    .iter()
                    .chain(password.iter())
                    .map(|field| {
                        cx.subscribe_in(field, popup, |this: &mut DialogView, _, event, window, cx| {
                            if *event == TextInputEvent::Confirmed {
                                this.finish(Some(0), window, cx);
                            }
                        })
                    })
                    .collect();
                // The window closing by other means answers with no choice.
                cx.on_release(|this: &mut DialogView, _| {
                    if let Some(answer) = this.answer.take() {
                        this.forget();
                        answer
                            .try_send(Answer {
                                button: None,
                                text: String::new(),
                                password: String::new(),
                                suppressed: false,
                            })
                            .ok();
                    }
                })
                .detach();
                DialogView {
                    request,
                    look,
                    field,
                    password,
                    suppressed: false,
                    revealed: false,
                    focus,
                    answer: Some(sender),
                    hovered: None,
                    pressed: None,
                    _subscriptions: subscriptions,
                }
            })
        });
        let handle = handle.map_err(|error| log::error!("cannot open a dialog: {error:#}")).ok()?;
        // A navigation can withdraw a page's question before a button is pressed. Dropping the waiting task
        // closes the receiver. Only remove the pop-up that belonged to that request.
        cx.spawn(async move |cx| {
            waiting.closed().await;
            handle
                .update(cx, |view, window, _| {
                    if view.answer.is_some() {
                        window.remove_window();
                    }
                })
                .ok();
        })
        .detach();
        Some(receiver)
    }

    /// Keeps clicks from the window under a dialog, as a sheet does, until it answers.
    struct Blocker {
        focus: FocusHandle,
    }

    impl EventEmitter<PromptResponse> for Blocker {}

    impl Focusable for Blocker {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for Blocker {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("dialog-blocker")
                .track_focus(&self.focus)
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        }
    }

    pub(super) async fn ask(cx: &mut AsyncWindowContext, request: Request) -> Answer {
        let receiver = cx.update(|window, cx| open(window, request, cx)).ok().flatten();
        match receiver {
            Some(receiver) => receiver.recv().await.unwrap_or(Answer {
                button: None,
                text: String::new(),
                password: String::new(),
                suppressed: false,
            }),
            None => Answer { button: None, text: String::new(), password: String::new(), suppressed: false },
        }
    }

    pub(super) fn install(cx: &mut App) {
        cx.set_prompt_builder(|level, message, detail, buttons, handle, window, cx| {
            let _ = level;
            let labels: Vec<String> = buttons.iter().map(|button| button.label().to_string()).collect();
            let actions = super::prompt_actions(buttons);
            let request = Request {
                title: message.to_owned(),
                message: detail.unwrap_or_default().to_owned(),
                buttons: labels,
                cancel: Some(actions.cancel),
                destructive: actions.destructive,
                ..Request::default()
            };
            let blocker = cx.new(|cx| Blocker { focus: cx.focus_handle() });
            let receiver = open(window, request, cx);
            let response = blocker.downgrade();
            cx.spawn(async move |cx| {
                let button = match receiver {
                    Some(receiver) => receiver.recv().await.ok().and_then(|answer| answer.button),
                    None => None,
                };
                // GPUI's prompt answers with a button; a dialog closed without one counts as its cancel.
                let button = button.unwrap_or(actions.cancel);
                response.update(cx, |_, cx| cx.emit(PromptResponse(button))).ok();
            })
            .detach();
            handle.with_view(blocker, window, cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::prompt_actions;
    use gpui::PromptButton;

    #[test]
    fn prompt_roles_follow_the_buttons_and_keep_cancel_as_the_default() {
        let buttons = [PromptButton::cancel("Annuler"), PromptButton::destructive("Fermer")];
        let actions = prompt_actions(&buttons);
        assert_eq!(actions.cancel, 0);
        assert_eq!(actions.destructive, Some(1));
        assert_eq!(actions.resolve(None, buttons.len()), 0);
        assert_eq!(actions.resolve(Some(1), buttons.len()), 1);
        assert_eq!(buttons[1].label().as_ref(), "Fermer");
    }

    #[test]
    fn ordinary_prompts_keep_the_last_button_fallback_without_a_destructive_action() {
        let actions = prompt_actions(&[PromptButton::new("Fermer"), PromptButton::new("Annuler")]);
        assert_eq!(actions.cancel, 1);
        assert_eq!(actions.destructive, None);
    }
}
