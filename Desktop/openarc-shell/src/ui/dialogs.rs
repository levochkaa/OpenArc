//! Alerts and questions over a window: on macOS the system's alerts and sheets (`openarc_native`), on Windows and
//! Linux the shell's own, drawn in a pop-up window over the browser window as the platform draws its dialogs
//! (Windows 11's content dialog: the title and text over a footer of equal buttons, the default one in the accent
//! color; GNOME's alert dialog: centered text over a row of buttons, the suggested one last). A page there is a child
//! window that covers whatever GPUI draws in the window, so nothing drawn in the window itself could show over it.
//! While one is up the window under it takes no clicks, as a sheet keeps them; Return chooses the default button and
//! Escape cancels.
//!
//! [`install`] also routes GPUI's own `Window::prompt` here on Windows and Linux, where GPUI would draw the question
//! inside the window (Linux) or show a task dialog titled "Info" (Windows).

use gpui::AsyncWindowContext;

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
            buttons: vec!["OK".to_owned(), "Cancel".to_owned()],
            cancel: Some(1),
            ..imp::Request::default()
        };
        let answer = imp::ask(cx, request).await;
        let text = answer.text.trim().to_owned();
        (answer.button == Some(0) && !text.is_empty()).then_some(text)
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
            buttons: vec![confirm.to_owned(), "Cancel".to_owned()],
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
        buttons: vec![confirm.to_owned(), "Cancel".to_owned()],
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
                buttons.extend([remove.to_owned(), "Cancel".to_owned()]);
                (2, Some(1))
            }
            RemoveButton::Last => {
                buttons.extend(["Cancel".to_owned(), remove.to_owned()]);
                (1, Some(2))
            }
            RemoveButton::Hidden => {
                buttons.push("Cancel".to_owned());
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

/// An alert with `buttons`, the first the default: the index of the one chosen (0 where there is none).
pub async fn alert(cx: &mut AsyncWindowContext, title: &str, message: &str, buttons: &[&str]) -> usize {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::settings::alert(title, message, buttons)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let buttons: Vec<String> =
            if buttons.is_empty() { vec!["OK".to_owned()] } else { buttons.iter().map(|&b| b.to_owned()).collect() };
        let cancel = buttons.iter().position(|button| button == "Cancel").or((buttons.len() == 1).then_some(0));
        let request = imp::Request {
            title: title.to_owned(),
            message: message.to_owned(),
            buttons,
            cancel,
            ..Default::default()
        };
        imp::ask(cx, request).await.button.unwrap_or(0)
    }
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
    #[cfg(target_os = "macos")]
    {
        let answer = openarc_native::settings::alert(title, message, buttons);
        done(answer, cx);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Some(window) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else {
            done(0, cx);
            return;
        };
        let (title, message) = (title.to_owned(), message.to_owned());
        let buttons: Vec<String> = buttons.iter().map(|&button| button.to_owned()).collect();
        window
            .update(cx, |_, window, cx| {
                window
                    .spawn(cx, async move |cx| {
                        let buttons: Vec<&str> = buttons.iter().map(String::as_str).collect();
                        let answer = alert(cx, &title, &message, &buttons).await;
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
    #[cfg(target_os = "macos")]
    {
        let Some(view) = cx.update(|window, _| crate::platform::native_view(window)).ok().flatten() else {
            return (false, false);
        };
        let (sender, receiver) = async_channel::bounded(1);
        // SAFETY: the window's view is live while the window is, and this runs on its thread outside any update.
        unsafe {
            openarc_native::confirm_sheet(view, question, move |confirmed, suppressed| {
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
    let title = if host.is_empty() { "This page says".to_owned() } else { format!("{host} says") };
    match kind {
        PageDialogKind::Alert => {
            alert(cx, &title, message, &["OK"]).await;
            (true, None)
        }
        PageDialogKind::Confirm => (alert(cx, &title, message, &["OK", "Cancel"]).await == 0, None),
        // An HTTP sign-in prompt is cancelled until its form is drawn here (engine::PageEngine::answer_sign_in).
        // Answered with the name and password (`answer_page_dialog`, `sign_in`).
        PageDialogKind::SignIn => (false, None),
        PageDialogKind::BeforeUnload => {
            // The engine names what the page is leaving for: a reload, or another page.
            let (title, confirm) =
                if message == "reload" { ("Reload site?", "Reload") } else { ("Leave site?", "Leave") };
            let leave = alert(cx, title, "Changes you made may not be saved.", &[confirm, "Cancel"]).await;
            (leave == 0, None)
        }
        PageDialogKind::Prompt => {
            #[cfg(target_os = "macos")]
            let answer = {
                let _ = message;
                openarc_native::name_prompt(&title, default_text, "", "OK")
            };
            #[cfg(not(target_os = "macos"))]
            let answer = {
                let request = imp::Request {
                    title,
                    message: message.to_owned(),
                    field: Some((default_text.to_owned(), String::new())),
                    buttons: vec!["OK".to_owned(), "Cancel".to_owned()],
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
) {
    window
        .spawn(cx, async move |cx| {
            if kind == crate::engine::PageDialogKind::SignIn {
                let credentials = sign_in(cx, &origin, &message).await;
                engine.answer_sign_in(dialog, credentials);
                return;
            }
            let (accepted, text) = page_dialog(cx, kind, &origin, &message, &default_text).await;
            engine.answer_dialog(dialog, accepted, text);
        })
        .detach();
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
    alert(cx, title, "", &["OK"]).await;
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
            format!("{origin} requires a username and password")
        } else {
            format!("{origin}\n{message}")
        };
        let request = imp::Request {
            title: "Sign in".to_owned(),
            message: detail,
            field: Some((String::new(), "Username".to_owned())),
            password: Some("Password".to_owned()),
            buttons: vec!["Sign In".to_owned(), "Cancel".to_owned()],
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

pub fn install(cx: &mut gpui::App) {
    #[cfg(not(target_os = "macos"))]
    imp::install(cx);
    #[cfg(target_os = "macos")]
    let _ = cx;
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
    }

    pub(super) struct Answer {
        /// None when the dialog went without a choice (its window closed).
        pub button: Option<usize>,
        pub text: String,
        /// The second field's text.
        pub password: String,
        pub suppressed: bool,
    }

    /// How the platform draws its dialogs.
    #[derive(Clone, Copy)]
    pub(crate) struct Style {
        pub width: f32,
        pub padding: f32,
        pub title_size: f32,
        pub title_line: f32,
        pub title_weight: FontWeight,
        pub text_size: f32,
        pub text_line: f32,
        /// Between the title and the message.
        pub gap: f32,
        pub field_height: f32,
        pub field_radius: f32,
        pub button_height: f32,
        pub button_radius: f32,
        pub button_gap: f32,
        pub radius: f32,
        pub centered: bool,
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
                    width: 420.,
                    padding: 24.,
                    title_size: 20.,
                    title_line: 28.,
                    title_weight: FontWeight::SEMIBOLD,
                    text_size: 14.,
                    text_line: 20.,
                    gap: 12.,
                    field_height: 32.,
                    field_radius: 4.,
                    button_height: 32.,
                    button_radius: 4.,
                    button_gap: 8.,
                    radius: 8.,
                    centered: false,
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
                    width: 372.,
                    padding: 24.,
                    title_size: 18.,
                    title_line: 24.,
                    title_weight: FontWeight::BOLD,
                    text_size: 14.,
                    text_line: 20.,
                    gap: 10.,
                    field_height: 36.,
                    field_radius: 6.,
                    button_height: 36.,
                    button_radius: 8.,
                    button_gap: 12.,
                    radius: 12.,
                    centered: true,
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
        style: Style,
        field: Option<Entity<TextInput>>,
        password: Option<Entity<TextInput>>,
        suppressed: bool,
        revealed: bool,
        focus: FocusHandle,
        answer: Option<async_channel::Sender<Answer>>,
        hovered: Option<usize>,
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
            let style = self.style;
            let default = index == 0;
            let hovered = self.hovered == Some(index);
            let (fill, color) = if default { (style.accent, style.accent_text) } else { (style.button, style.text) };
            let fill = if hovered { Rgba { a: fill.a * 0.9, ..fill } } else { fill };
            div()
                .id(("dialog-button", index))
                .flex_1()
                .h(px(style.button_height))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(style.button_radius))
                .bg(fill)
                .when(!default, |button| button.border_1().border_color(style.button_border))
                .text_size(px(style.text_size))
                .font_weight(if cfg!(target_os = "linux") { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .text_color(color)
                .child(label.to_owned())
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hovered = hovered.then_some(index).or(this.hovered.filter(|&shown| shown != index));
                    cx.notify();
                }))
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
            let style = self.style;
            let request = self.request.clone();
            let mut buttons: Vec<gpui::AnyElement> = request
                .buttons
                .iter()
                .enumerate()
                .map(|(index, label)| self.button(index, label, cx).into_any_element())
                .collect();
            if cfg!(target_os = "linux") {
                // GNOME puts the suggested answer last.
                buttons.reverse();
            }
            let buttons = div().flex().flex_row().gap(px(style.button_gap)).children(buttons);
            let boxed = |field: Entity<TextInput>, top: f32| {
                div()
                    .mt(px(top))
                    .h(px(style.field_height))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(style.field_radius))
                    .bg(style.field)
                    .border_1()
                    .border_color(style.field_border)
                    .text_size(px(style.text_size))
                    .child(field)
            };
            let field = self.field.clone().map(|field| boxed(field, 16.));
            let password = self.password.clone().map(|field| boxed(field, 8.));
            let check_box = |id: &'static str, label: String, ticked: bool| {
                div()
                    .id(id)
                    .mt(px(12.))
                    .h(px(20.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .when(style.centered, |row| row.justify_center())
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if ticked { style.accent } else { style.field_border })
                            .bg(if ticked { style.accent } else { style.field })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(style.accent_text)
                            .when(ticked, |check| check.child("✓")),
                    )
                    .child(div().text_size(px(style.text_size)).text_color(style.text).child(label))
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
            let text = div()
                .p(px(style.padding))
                .flex()
                .flex_col()
                .when(style.centered, |text| text.items_center().text_center())
                .child(
                    div()
                        .w_full()
                        .text_size(px(style.title_size))
                        .line_height(px(style.title_line))
                        .font_weight(style.title_weight)
                        .text_color(style.text)
                        .child(request.title.clone()),
                )
                .when(!request.message.is_empty(), |text| {
                    text.child(
                        div()
                            .w_full()
                            .mt(px(style.gap))
                            .text_size(px(style.text_size))
                            .line_height(px(style.text_line))
                            .text_color(style.secondary)
                            .child(request.message.clone()),
                    )
                })
                .children(field.map(|field| div().w_full().child(field)))
                .children(password.map(|field| div().w_full().child(field)))
                .children(reveal)
                .children(suppression);
            let footer = match style.footer {
                Some(fill) => div().p(px(style.padding)).bg(fill).child(buttons),
                None => div().px(px(style.padding)).pb(px(style.padding)).child(buttons),
            };
            div()
                .id("dialog")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key_down))
                .size_full()
                .flex()
                .flex_col()
                .justify_between()
                .bg(style.background)
                .border_1()
                .border_color(style.border)
                .rounded(crate::platform::popup_card_corner(px(style.radius)))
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
        let style = Style::new(dark);
        let inner = style.width - style.padding * 2.;
        let title = lines(&request.title, style.title_size, style.title_weight, inner, window) as f32;
        let message = lines(&request.message, style.text_size, FontWeight::NORMAL, inner, window) as f32;
        let mut height = style.padding * 2. + title * style.title_line;
        if message > 0. {
            height += style.gap + message * style.text_line;
        }
        if request.field.is_some() {
            height += 16. + style.field_height;
        }
        if request.password.is_some() {
            height += 8. + style.field_height;
        }
        if request.reveal.is_some() {
            height += 12. + 20.;
        }
        if request.suppression.is_some() {
            height += 12. + 20.;
        }
        height += match style.footer {
            Some(_) => style.padding * 2. + style.button_height,
            None => style.padding + style.button_height,
        };
        height += 2.;
        let bounds = window.bounds();
        let card = size(px(style.width), px(height));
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
        SHOWN.with(|shown| shown.borrow_mut().push(request.title.clone()));
        let request = Rc::new(request);
        cx.open_window(options, move |popup, cx| {
            crate::platform::own_popup(popup, owner, relative.x, relative.y);
            // Named as it asks, though it draws no title bar: a check finds the dialog's window by it.
            popup.set_window_title(&request.title);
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
                    field.text_color = style.text.into();
                    field.placeholder_color = style.secondary.into();
                    field.cursor_color = style.text.into();
                    field.selection_color = Rgba { a: 0.35, ..style.accent }.into();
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
                    style,
                    field,
                    password,
                    suppressed: false,
                    revealed: false,
                    focus,
                    answer: Some(sender),
                    hovered: None,
                    _subscriptions: subscriptions,
                }
            })
        })
        .map_err(|error| log::error!("cannot open a dialog: {error:#}"))
        .ok()?;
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
            let cancel = buttons.iter().position(|button| button.is_cancel());
            let request = Request {
                title: message.to_owned(),
                message: detail.unwrap_or_default().to_owned(),
                buttons: labels,
                cancel: cancel.or((buttons.len() == 1).then_some(0)),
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
                let button = button.or(cancel).unwrap_or(0);
                response.update(cx, |_, cx| cx.emit(PromptResponse(button))).ok();
            })
            .detach();
            handle.with_view(blocker, window, cx)
        });
    }
}
