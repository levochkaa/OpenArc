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
//!
//! A question an agent's `openarc ui` action opens is the shell's own card on macOS too ([`drawn`]): the system's sheet
//! takes no input from the app. What approves, signs in or shows a secret stays the system's there and is marked
//! `person_only` elsewhere, so the agent cannot answer it.

use gpui::AsyncWindowContext;
pub(crate) mod card;
pub(crate) mod paths;

use crate::ui::settings::{t, ts};
use openarc_native::settings::AlertActions;
/// What a link prompt gave, as [`openarc_native::LinkAnswer`].
pub use openarc_native::{LinkAnswer, RemoveButton};

/// Whether the shell draws the dialog that opens now.
#[cfg(target_os = "macos")]
fn drawn() -> bool {
    crate::agent::ui_acting()
}

thread_local! {
    /// Set while a question for the person alone is asked, see [`for_person`].
    static FOR_PERSON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Asks what `ask` asks (GPUI's `Window::prompt`) as a question only the person answers: `openarc ui` refuses its
/// buttons and keys.
pub fn for_person<T>(ask: impl FnOnce() -> T) -> T {
    let before = FOR_PERSON.replace(true);
    let answer = ask();
    FOR_PERSON.set(before);
    answer
}

/// Whether the window is one of the shell's dialogs or sheets.
pub(crate) fn is_dialog(handle: &gpui::AnyWindowHandle) -> bool {
    imp::OPEN.with_borrow(|open| open.contains(handle))
}

/// The window of the shell's dialog or sheet shown last, for the control file's presses.
pub(crate) fn shown_window(cx: &gpui::App) -> Option<gpui::AnyWindowHandle> {
    let windows = cx.windows();
    imp::OPEN.with_borrow_mut(|open| {
        open.retain(|handle| windows.contains(handle));
        open.last().copied()
    })
}

/// Asks for a line of text with OK and Cancel: the text trimmed, `None` when cancelled or left empty.
pub async fn prompt(cx: &mut AsyncWindowContext, title: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    if !drawn() {
        return openarc_native::prompt(title, value);
    }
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

/// [`prompt`] with `message` under the title, which explains what to type.
pub async fn prompt_explained(cx: &mut AsyncWindowContext, title: &str, message: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    if !drawn() {
        return openarc_native::prompt_explained(title, message, value);
    }
    name_prompt_explained(cx, title, message, value, "", ts("browser.js_dialog.ok"))
        .await
        .map(|text| text.trim().to_owned())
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
    if !drawn() {
        return openarc_native::name_prompt(title, value, placeholder, confirm);
    }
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

/// [`name_prompt`] with `message` under the title, as the Mac's sheets that explain the name.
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
    if !drawn() {
        return openarc_native::link_prompt(title, value, placeholder, confirm, remove, place);
    }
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

/// Asks in the bookmark editor: the name, the address when there is one, and the folder among `editor.folders` or the
/// bar; `None` when cancelled.
pub async fn bookmark_editor(
    cx: &mut AsyncWindowContext,
    editor: &openarc_native::bookmarks::Editor<'_>,
) -> Option<openarc_native::bookmarks::Edited> {
    // The Mac's alert runs its own event loop, outside any update.
    #[cfg(target_os = "macos")]
    if !drawn() {
        return openarc_native::bookmarks::edit(editor);
    }
    let [name, address, _, bar, save, cancel] = editor.labels;
    let request = imp::Request {
        title: editor.title.to_owned(),
        field: Some((editor.name.to_owned(), name.to_owned())),
        password: editor.url.map(|_| address.to_owned()),
        password_text: editor.url.unwrap_or_default().to_owned(),
        second_plain: true,
        choices: std::iter::once(bar.to_owned()).chain(editor.folders.iter().cloned()).collect(),
        selected: editor.selected,
        buttons: vec![save.to_owned(), cancel.to_owned()],
        cancel: Some(1),
        ..imp::Request::default()
    };
    let answer = imp::ask(cx, request).await;
    (answer.button == Some(0)).then(|| openarc_native::bookmarks::Edited {
        name: answer.text.trim().to_owned(),
        url: answer.password.trim().to_owned(),
        folder: answer.selection,
    })
}

/// The first button answers Return. The last answers Escape or a closed window.
pub async fn alert(cx: &mut AsyncWindowContext, title: &str, message: &str, buttons: &[&str]) -> usize {
    alert_with_actions(cx, title, message, buttons, AlertActions::cancel_last(buttons.len()), false).await
}

/// A question over the window with `buttons`, the first of them the default, and Cancel after them: the index chosen,
/// `None` for Cancel. On macOS a sheet on the window, which holds up nothing else.
pub async fn ask(cx: &mut AsyncWindowContext, title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
    let labels: Vec<&str> = buttons.iter().copied().chain([ts("browser.action.cancel")]).collect();
    let actions = AlertActions::cancel_last(labels.len());
    #[cfg(target_os = "macos")]
    if !drawn() {
        let view = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten()?;
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's view is live while the window is, and this runs on its thread outside any update.
        unsafe {
            openarc_native::choice_sheet(view, title, message, &labels, actions, move |index| {
                sender.try_send(index).ok();
            });
        }
        return receiver.recv().await.ok().filter(|&index| index < buttons.len());
    }
    Some(alert_with_actions(cx, title, message, &labels, actions, false).await).filter(|&index| index < buttons.len())
}

/// Settings must not replace GPUI's single pending prompt or start a modal loop over another sheet.
pub fn can_prompt(window: &gpui::Window) -> bool {
    if window.has_active_prompt() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        if drawn() {
            return true;
        }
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
    if !drawn() {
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
        return receiver.recv().await.ok().flatten();
    }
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

async fn alert_with_actions(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
    person_only: bool,
) -> usize {
    #[cfg(target_os = "macos")]
    if !drawn() {
        return openarc_native::settings::alert_with_actions(title, message, buttons, actions);
    }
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
        person_only,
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
    choose_from(cx, title, message, buttons, cancel, false).await
}

/// [`choose`] for the person alone, as whether an agent may drive the browser.
#[cfg(not(target_os = "macos"))]
pub async fn choose_for_person(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    cancel: usize,
) -> Option<usize> {
    choose_from(cx, title, message, buttons, cancel, true).await
}

#[cfg(not(target_os = "macos"))]
async fn choose_from(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    buttons: &[&str],
    cancel: usize,
    person_only: bool,
) -> Option<usize> {
    let request = imp::Request {
        title: title.to_owned(),
        message: message.to_owned(),
        buttons: buttons.iter().map(|&button| button.to_owned()).collect(),
        cancel: Some(cancel),
        person_only,
        ..Default::default()
    };
    imp::ask(cx, request).await.button
}

/// Choose a single item with the mouse or arrow keys. Closing the card never accepts the highlighted item.
#[cfg(not(target_os = "macos"))]
pub async fn select(
    cx: &mut AsyncWindowContext,
    title: &str,
    message: &str,
    choices: Vec<String>,
    confirm: &str,
    selected: usize,
) -> Option<usize> {
    if choices.is_empty() {
        return None;
    }
    let request = imp::Request {
        title: title.to_owned(),
        message: message.to_owned(),
        selected: selected.min(choices.len() - 1),
        choices,
        buttons: vec![confirm.to_owned(), t("browser.js_dialog.cancel")],
        cancel: Some(1),
        ..Default::default()
    };
    let answer = imp::ask(cx, request).await;
    (answer.button == Some(0)).then_some(answer.selection)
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
    alert_then_from(cx, title, message, buttons, AlertActions::cancel_last(buttons.len()), false, done)
}

/// As [`alert_then`], for a question only the person answers, with explicit roles: whether a plugin may run.
#[cfg(any(windows, target_os = "linux"))]
pub fn person_alert_then(
    cx: &mut gpui::App,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
    done: impl FnOnce(usize, &mut gpui::App) + 'static,
) {
    alert_then_from(cx, title, message, buttons, actions, true, done)
}

fn alert_then_from(
    cx: &mut gpui::App,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: AlertActions,
    person_only: bool,
    done: impl FnOnce(usize, &mut gpui::App) + 'static,
) {
    #[cfg(target_os = "macos")]
    if !drawn() {
        let answer = openarc_native::settings::alert_with_actions(title, message, buttons, actions);
        done(answer, cx);
        return;
    }
    // The command bar closes when it loses the keys, and a question over it would go with it, unanswered.
    let window = cx
        .active_window()
        .filter(|active| active.downcast::<super::command_bar::CommandBar>().is_none())
        .or_else(|| super::settings::front_browser_window(cx))
        .or_else(|| cx.windows().into_iter().next());
    let Some(window) = window else {
        done(actions.resolve(None, buttons.len()), cx);
        return;
    };
    let (title, message) = (title.to_owned(), message.to_owned());
    let buttons: Vec<String> = buttons.iter().map(|&button| button.to_owned()).collect();
    // Later than this update: the window may be the one being updated.
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                window
                    .spawn(cx, async move |cx| {
                        let buttons: Vec<&str> = buttons.iter().map(String::as_str).collect();
                        let answer = alert_with_actions(cx, &title, &message, &buttons, actions, person_only).await;
                        cx.update(|_, cx| done(answer, cx)).ok();
                    })
                    .detach();
            })
            .ok();
    });
}

/// A warning with the confirming button first and, unless `cancel` is empty, Cancel; and a "don't ask again" box
/// where the question has one: whether it was confirmed and whether the box was ticked. On macOS a sheet on the
/// window.
pub async fn confirm(cx: &mut AsyncWindowContext, question: &openarc_native::Confirmation<'_>) -> (bool, bool) {
    confirm_styled(cx, question, openarc_native::ConfirmationStyle::default(), false).await
}

/// A destructive confirmation keeps the same keyboard and fallback behavior as a plain question.
pub async fn confirm_removal(
    cx: &mut AsyncWindowContext,
    question: &openarc_native::Confirmation<'_>,
    icon: &str,
) -> (bool, bool) {
    confirm_styled(
        cx,
        question,
        openarc_native::ConfirmationStyle { icon: Some(icon), destructive: true, ..Default::default() },
        false,
    )
    .await
}

pub(super) async fn confirm_styled(
    cx: &mut AsyncWindowContext,
    question: &openarc_native::Confirmation<'_>,
    style: openarc_native::ConfirmationStyle<'_>,
    person_only: bool,
) -> (bool, bool) {
    #[cfg(target_os = "macos")]
    if !drawn() {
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
        return receiver.recv().await.unwrap_or((false, false));
    }
    let mut buttons = vec![question.confirm.to_owned()];
    if !question.cancel.is_empty() {
        buttons.push(question.cancel.to_owned());
    }
    // This dialog gives Return to its first button. Keep Escape on Cancel in either order.
    let confirm = usize::from(style.cancel_by_default && buttons.len() == 2);
    buttons.swap(0, confirm);
    let request = imp::Request {
        title: question.title.to_owned(),
        message: question.message.to_owned(),
        cancel: Some(buttons.len() - 1 - confirm),
        buttons,
        suppression: question.suppression.map(str::to_owned),
        icon: style.icon.map(str::to_owned),
        destructive: style.destructive.then_some(confirm),
        person_only,
        ..imp::Request::default()
    };
    let answer = imp::ask(cx, request).await;
    (answer.button == Some(confirm), answer.suppressed)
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
            if !drawn() {
                let answer = openarc_native::name_prompt(&title, default_text, "", ts("browser.js_dialog.ok"));
                return (answer.is_some(), answer);
            }
            let request = imp::Request {
                title,
                message: message.to_owned(),
                field: Some((default_text.to_owned(), String::new())),
                buttons: vec![t("browser.js_dialog.ok"), t("browser.action.cancel")],
                cancel: Some(1),
                ..imp::Request::default()
            };
            let answer = imp::ask(cx, request).await;
            let answer = (answer.button == Some(0)).then_some(answer.text);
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
            person_only: true,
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
    if !drawn() {
        if let Some(view) = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten() {
            // SAFETY: the window's view is live while the window is, and this runs on its thread.
            unsafe { openarc_native::settings::message_sheet(view, title) };
        }
        return;
    }
    alert(cx, title, "", &[ts("browser.js_dialog.ok")]).await;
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
            person_only: true,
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
/// types, as the Mac app's `NSOpenPanel.beginSheetModal(for:)`; on Windows and Linux the system's open dialog, or a
/// typed path where a Linux desktop has none.
pub fn open_paths(
    window: &mut gpui::Window,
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
    let options = gpui::PathPromptOptions { files: true, directories: false, multiple, prompt: None };
    let title =
        if panel.title.is_empty() { t("browser.menu.file") } else { panel.title.trim_end_matches('…').to_owned() };
    let message = panel.message.to_owned();
    Box::pin(window.spawn(cx, async move |cx| paths::choose(cx, options, &title, &message).await))
}

/// Routes GPUI's `Window::prompt` to the shell's dialogs (Windows, Linux).
/// Windows and Linux: the shell's other sheets ([`crate::ui::page_sheets`]) are listed with the dialogs while they
/// show.
#[cfg(not(target_os = "macos"))]
pub(crate) fn note_shown(title: &str, window: gpui::AnyWindowHandle) {
    imp::SHOWN.with_borrow_mut(|shown| shown.push(title.to_owned()));
    imp::OPEN.with_borrow_mut(|open| open.push(window));
}

/// Takes the sheet titled `title` off the list, as it closes.
#[cfg(not(target_os = "macos"))]
pub(crate) fn note_closed(title: &str) {
    imp::SHOWN.with_borrow_mut(|shown| {
        if let Some(index) = shown.iter().rposition(|kept| kept == title) {
            shown.remove(index);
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
        cx.set_prompt_builder(prompt);
    }

    /// GPUI's `Window::prompt` as one of these dialogs.
    pub(super) fn prompt(
        level: gpui::PromptLevel,
        message: &str,
        detail: Option<&str>,
        buttons: &[gpui::PromptButton],
        handle: gpui::PromptHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::RenderablePromptHandle {
        if super::drawn() || super::imp::is_asking() {
            return super::imp::prompt(level, message, detail, buttons, handle, window, cx);
        }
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
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
mod imp {
    use std::{future::Future as _, rc::Rc, task::Poll};

    use gpui::{
        App, AppContext as _, AsyncWindowContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Font,
        FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
        PromptResponse, Render, Rgba, SharedString, StatefulInteractiveElement as _, Styled as _, TextRun, Window,
        WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::FluentBuilder as _, px,
        size,
    };

    use crate::ui::text_input::{TextInput, TextInputEvent};

    thread_local! {
        /// The titles of the dialogs shown, latest last.
        pub(super) static SHOWN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        /// Their windows and the other sheets', latest last.
        pub(super) static OPEN: std::cell::RefCell<Vec<gpui::AnyWindowHandle>> = const { std::cell::RefCell::new(Vec::new()) };
        /// What [`ask`] asks, on its way through GPUI's prompt, and where its whole answer goes.
        static ASKED: std::cell::RefCell<Option<(Request, async_channel::Sender<Answer>)>> = const { std::cell::RefCell::new(None) };
    }

    #[derive(Default)]
    pub(super) struct Request {
        pub title: String,
        pub message: String,
        /// A single-choice list and its initial selection.
        pub choices: Vec<String>,
        pub selected: usize,
        /// A text field: its text and placeholder.
        pub field: Option<(String, String)>,
        /// A second field under it, secure (a password) unless `second_plain`: its placeholder.
        pub password: Option<String>,
        /// The second field shows its text (a bookmark's address).
        pub second_plain: bool,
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
        /// Only the person answers it: `openarc ui` refuses its buttons, fields and keys.
        pub person_only: bool,
    }

    #[derive(Default)]
    pub(super) struct Answer {
        pub selection: usize,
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

    use super::card::*;
    use crate::ui::theme;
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

    const CHOICE_HEIGHT: f32 = 32.;

    fn list_height(request: &Request) -> f32 {
        CHOICE_HEIGHT * request.choices.len().min(6) as f32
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
        if !request.choices.is_empty() {
            height += TITLE_MESSAGE + list_height(request);
            gap = FIELD_BUTTONS;
        }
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
        selection: usize,
        scroll: gpui::ScrollHandle,
        look: Look,
        field: Option<Entity<TextInput>>,
        password: Option<Entity<TextInput>>,
        suppressed: bool,
        revealed: bool,
        focus: FocusHandle,
        answer: Option<async_channel::Sender<Answer>>,
        _subscriptions: Vec<gpui::Subscription>,
    }

    impl DialogView {
        fn finish(&mut self, button: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
            self.forget();
            let text = self.field.as_ref().map(|field| field.read(cx).text().to_owned()).unwrap_or_default();
            let password = self.password.as_ref().map(|field| field.read(cx).text().to_owned()).unwrap_or_default();
            if let Some(answer) = self.answer.take() {
                answer
                    .try_send(Answer { selection: self.selection, button, text, password, suppressed: self.suppressed })
                    .ok();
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
                "up" | "down" if !self.request.choices.is_empty() => {
                    self.selection = if event.keystroke.key == "up" {
                        self.selection.saturating_sub(1)
                    } else {
                        (self.selection + 1).min(self.request.choices.len() - 1)
                    };
                    self.scroll.scroll_to_item(self.selection);
                    cx.notify();
                }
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
                .map(|(index, label)| {
                    let role = match (index == 0, request.destructive == Some(index)) {
                        (true, true) => Role::DestructiveDefault,
                        (false, true) => Role::Destructive,
                        (true, false) => Role::Default,
                        _ if request.cancel == Some(index) && request.buttons.len() > 1 => Role::Cancel,
                        _ => Role::Other,
                    };
                    look.button(("dialog-button", index), label, role, true)
                        .on_click(cx.listener(move |this, _, window, cx| this.finish(Some(index), window, cx)))
                        .into_any_element()
                })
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
            // A secure field's words stay out of its value.
            let field_name = request.field.as_ref().map(|(_, placeholder)| placeholder.clone()).unwrap_or_default();
            let field_name = if field_name.is_empty() { request.title.clone() } else { field_name };
            let field = self.field.clone().map(|field| {
                boxed(field.clone(), field_top)
                    .id("dialog-field")
                    .role(gpui::Role::TextInput)
                    .accessibility_id("browser.dialog.field")
                    .aria_label(field_name)
                    .aria_value(field.read(cx).text().to_owned())
            });
            let password = self.password.clone().map(|field| {
                let plain = request.second_plain.then(|| field.read(cx).text().to_owned());
                boxed(field, BUTTON_GAP)
                    .id("dialog-password")
                    .role(gpui::Role::TextInput)
                    .aria_label(request.password.clone().unwrap_or_default())
                    .map(|second| match plain {
                        Some(text) => second.accessibility_id("browser.dialog.second-field").aria_value(text),
                        None => second.accessibility_id("browser.dialog.password").person_only(),
                    })
            });
            let check_box = |id, label, ticked| look.checkbox(id, label, ticked);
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
            let icon = request.icon.as_deref().map(|name| look.icon(name));
            let choices = (!request.choices.is_empty()).then(|| {
                div()
                    .id("dialog-choices")
                    .mt(px(TITLE_MESSAGE))
                    .h(px(list_height(&request)))
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .rounded(px(FIELD_RADIUS))
                    .bg(look.field_fill)
                    .children(request.choices.iter().enumerate().map(|(index, label)| {
                        div()
                            .id(("dialog-choice", index))
                            .role(gpui::Role::ListBoxOption)
                            .aria_label(label.clone())
                            .aria_selected(index == self.selection)
                            .h(px(CHOICE_HEIGHT))
                            .w_full()
                            .flex()
                            .items_center()
                            .px(px(FIELD_INSET))
                            .text_size(px(TEXT_SIZE))
                            .text_color(look.title)
                            .rounded(px(FIELD_RADIUS))
                            .when(index == self.selection, |row| row.bg(rgba(PRIMARY, 1.)).text_color(gpui::white()))
                            .when(index != self.selection, |row| row.hover(|style| style.bg(look.tile)))
                            .child(label.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selection = index;
                                cx.notify();
                            }))
                    }))
            });
            let below_text = choices.is_some()
                || request.field.is_some()
                || request.reveal.is_some()
                || request.suppression.is_some();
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
                            .role(gpui::Role::Label)
                            .aria_label(request.message.clone())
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
                .children(choices)
                .children(reveal)
                .children(suppression);
            let footer =
                look.footer().mt(px(if below_text { FIELD_BUTTONS } else { MESSAGE_BUTTONS })).children(buttons);
            look.card()
                .id("dialog")
                .role(gpui::Role::Dialog)
                .accessibility_id("browser.dialog")
                .aria_label(request.title.clone())
                .when(request.person_only, |card| card.person_only())
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key_down))
                .justify_between()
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
            kind: if crate::ui::wayland_popups() {
                WindowKind::Dialog
            } else {
                crate::ui::under_other_apps(WindowKind::PopUp, cx)
            },
            focus: !cfg!(target_os = "macos") || window.is_window_active(),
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
            let password = request.password.clone().map(|placeholder| {
                make(request.password_text.clone(), placeholder, !request.second_plain, focus_password, cx)
            });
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
                        answer.try_send(Answer::default()).ok();
                    }
                })
                .detach();
                let scroll = gpui::ScrollHandle::new();
                if request.selected > 0 {
                    scroll.scroll_to_item(request.selected);
                }
                DialogView {
                    selection: request.selected,
                    request,
                    scroll,
                    look,
                    field,
                    password,
                    suppressed: false,
                    revealed: false,
                    focus,
                    answer: Some(sender),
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

    /// Asks as GPUI's prompt does, so the window under the dialog takes no clicks until it answers.
    pub(super) async fn ask(cx: &mut AsyncWindowContext, request: Request) -> Answer {
        let receiver = cx
            .update(|window, cx| {
                // Another question already covers the window, and GPUI keeps one prompt a window.
                if window.has_active_prompt() {
                    return open(window, request, cx);
                }
                let (sender, receiver) = async_channel::bounded(1);
                let title = request.title.clone();
                ASKED.set(Some((request, sender)));
                drop(window.prompt(gpui::PromptLevel::Info, &title, None, &[] as &[&str], cx));
                Some(receiver)
            })
            .ok()
            .flatten();
        match receiver {
            Some(receiver) => receiver.recv().await.unwrap_or_default(),
            None => Answer::default(),
        }
    }

    /// Whether the prompt GPUI makes now is one [`ask`] asks.
    #[cfg(target_os = "macos")]
    pub(super) fn is_asking() -> bool {
        ASKED.with_borrow(Option::is_some)
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn install(cx: &mut App) {
        cx.set_prompt_builder(prompt);
    }

    /// GPUI's `Window::prompt` as one of these dialogs.
    pub(super) fn prompt(
        level: gpui::PromptLevel,
        message: &str,
        detail: Option<&str>,
        buttons: &[gpui::PromptButton],
        handle: gpui::PromptHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::RenderablePromptHandle {
        let _ = level;
        let labels: Vec<String> = buttons.iter().map(|button| button.label().to_string()).collect();
        let actions = super::prompt_actions(buttons);
        let (request, asked) = match ASKED.take() {
            Some((request, answer)) => (request, Some(answer)),
            None => {
                let request = Request {
                    title: message.to_owned(),
                    message: detail.unwrap_or_default().to_owned(),
                    buttons: labels,
                    cancel: Some(actions.cancel),
                    destructive: actions.destructive,
                    person_only: super::FOR_PERSON.get(),
                    ..Request::default()
                };
                (request, None)
            }
        };
        let blocker = cx.new(|cx| Blocker { focus: cx.focus_handle() });
        let receiver = open(window, request, cx);
        let response = blocker.downgrade();
        cx.spawn(async move |cx| {
            let answer = match (receiver, &asked) {
                (Some(receiver), None) => receiver.recv().await.ok(),
                // Whoever asked may stop waiting, as when a page takes its question back: the dialog goes then.
                (Some(receiver), Some(asked)) => {
                    let (mut answer, mut gone) = (std::pin::pin!(receiver.recv()), std::pin::pin!(asked.closed()));
                    std::future::poll_fn(|cx| match answer.as_mut().poll(cx) {
                        Poll::Ready(answer) => Poll::Ready(answer.ok()),
                        Poll::Pending => gone.as_mut().poll(cx).map(|_| None),
                    })
                    .await
                }
                (None, _) => None,
            };
            let button = answer.as_ref().and_then(|answer| answer.button);
            if let Some(asked) = asked {
                asked.try_send(answer.unwrap_or_default()).ok();
            }
            // GPUI's prompt answers with a button; a dialog closed without one counts as its cancel.
            let button = button.unwrap_or(actions.cancel);
            response.update(cx, |_, cx| cx.emit(PromptResponse(button))).ok();
        })
        .detach();
        handle.with_view(blocker, window, cx)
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
