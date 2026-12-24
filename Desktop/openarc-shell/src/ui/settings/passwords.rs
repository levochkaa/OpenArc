//! Settings ▸ Passwords, as the AppKit interface's tab (`configurePasswords`): the intro, the profile whose sign-ins
//! show (a picker, with more than one profile; the window's at first), and its sign-ins by site and
//! username (`saved_logins`), each with Copy and Edit. Edit opens the sign-in in the AppKit interface's sheet to
//! change its username or password, or to delete it.
//!
//! Copying or editing first asks the person to prove it is them, once, until the tab is left or Settings closes; a
//! refusal is not remembered. macOS asks for Touch ID or the Mac's password; Windows for Windows Hello, or the
//! account's password where Hello is not set up. Linux asks nothing, as Chrome there does not: the Secret Service
//! itself asks to unlock the keyring when it is locked.

use gpui::{AnyElement, App, Context, FontWeight, SharedString, Task, Window, div, img, prelude::*, px, svg};

use super::{SettingsWindow, controls, controls::Colors, strings::t, strings::tf};
use crate::{
    saved_logins::{self, SavedLogin},
    ui::symbols::{self, Weight},
};

/// The profile whose sign-ins the tab lists: the one picked, while it still exists, else the window's.
fn shown_profile(view: &SettingsWindow) -> String {
    let profiles = crate::profiles::profiles();
    view.passwords_profile
        .clone()
        .filter(|selected| profiles.iter().any(|profile| profile.directory_name == *selected))
        .unwrap_or_else(|| view.window_profile.clone())
}

fn still_shown(view: &SettingsWindow, profile: &str) -> bool {
    view.pane == super::Pane::Passwords && shown_profile(view) == profile
}

fn has_login(view: &SettingsWindow, profile: &str, login: &SavedLogin) -> bool {
    still_shown(view, profile) && view.passwords.as_ref().is_some_and(|logins| logins.contains(login))
}

/// Reads the shown profile's sign-ins again; the tab draws them once they come.
pub(super) fn refresh(view: &mut SettingsWindow, cx: &mut Context<SettingsWindow>) {
    let profile = shown_profile(view);
    if view.passwords.as_ref().and_then(|logins| logins.first()).is_some_and(|row| !row.belongs_to(&profile)) {
        view.passwords = None;
        view.passwords_unlocked = false;
    }
    let listed = saved_logins::list(&profile, cx);
    cx.spawn(async move |this, cx| {
        let logins = listed.await;
        this.update(cx, |view, cx| {
            // Only the profile still shown: a pick while the list was read takes its own.
            if still_shown(view, &profile) {
                view.passwords = Some(logins);
                cx.notify();
            }
        })
        .ok();
    })
    .detach();
}

/// `OPENARC_PARITY_AUTHENTICATION=allow` in a check's copy (a runtime suffix, a debug build): the question is taken
/// as answered, so a check never puts Touch ID, Windows Hello or a password dialog on the person's screen.
pub(crate) fn check_answers_authentication() -> bool {
    cfg!(debug_assertions)
        && std::env::var("OPENARC_PARITY_AUTHENTICATION").is_ok_and(|value| value == "allow")
        && crate::session::runtime_suffix(crate::launch::args()).is_some()
}

/// Whether the person proved it is them in this visit to the tab, asking with `reason` if not yet.
fn unlock(view: &SettingsWindow, reason: String, window: &Window, cx: &mut Context<SettingsWindow>) -> Task<bool> {
    if view.passwords_unlocked || check_answers_authentication() || cfg!(target_os = "linux") {
        return Task::ready(true);
    }
    let profile = shown_profile(view);
    let native = crate::platform::native_window(window);
    let (sender, receiver) = async_channel::bounded::<bool>(1);
    openarc_native::settings::authenticate(&reason, native, move |ok| {
        sender.try_send(ok).ok();
    });
    cx.spawn(async move |this, cx| {
        receiver.recv().await == Ok(true)
            && this
                .update(cx, |view, _| {
                    if !still_shown(view, &profile) {
                        return false;
                    }
                    view.passwords_unlocked = true;
                    true
                })
                .unwrap_or(false)
    })
}

thread_local! {
    /// `OPENARC_PARITY_CLIPBOARD=off` in a check's copy: test text and copied passwords, kept here instead of on the
    /// clipboard, which on Windows is the person's own.
    static CHECK_CLIPBOARD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn check_keeps_clipboard() -> bool {
    std::env::var("OPENARC_PARITY_CLIPBOARD").is_ok_and(|value| value == "off")
        && crate::session::runtime_suffix(crate::launch::args()).is_some()
}

pub(crate) fn set_check_clipboard(text: &str) -> bool {
    if !check_keeps_clipboard() {
        return false;
    }
    CHECK_CLIPBOARD.with(|kept| *kept.borrow_mut() = Some(text.to_owned()));
    true
}

fn copy_to_clipboard(text: &str, cx: &mut App) {
    if set_check_clipboard(text) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::settings::copy_text(text);
    }
    #[cfg(not(target_os = "macos"))]
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
}

/// The text on the clipboard, or what a check's copy keeps instead, for the control file.
pub fn clipboard_text(cx: &App) -> Option<String> {
    if check_keeps_clipboard() {
        return CHECK_CLIPBOARD.with(|kept| kept.borrow().clone());
    }
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// Copies the sign-in's password once the person proved it is them.
fn copy_password(view: &SettingsWindow, login: SavedLogin, window: &Window, cx: &mut Context<SettingsWindow>) {
    let profile = shown_profile(view);
    if !login.belongs_to(&profile) || !has_login(view, &profile, &login) {
        return;
    }
    let unlocked = unlock(view, tf("browser.password.copy_reason", &[&login.host()]), window, cx);
    cx.spawn(async move |this, cx| {
        if !unlocked.await {
            return;
        }
        let Ok(Some(read)) = this.update(cx, |view, cx| {
            has_login(view, &profile, &login).then(|| saved_logins::password(&login, &profile, cx))
        }) else {
            return;
        };
        if let Some(password) = read.await {
            this.update(cx, |view, cx| {
                if has_login(view, &profile, &login) {
                    copy_to_clipboard(&password, cx);
                }
            })
            .ok();
        }
    })
    .detach();
}

/// Asks the person to prove it is them, then opens the sign-in in the editor to change or delete it, as
/// `editPassword` and `presentPasswordEditor` do. A username another of the site's sign-ins has, or an empty
/// password, saves nothing and says so.
fn edit_password(view: &SettingsWindow, login: SavedLogin, window: &mut Window, cx: &mut Context<SettingsWindow>) {
    let profile = shown_profile(view);
    if !login.belongs_to(&profile) || !has_login(view, &profile, &login) {
        return;
    }
    let unlocked = unlock(view, tf("browser.password.edit_reason", &[&login.host()]), window, cx);
    cx.spawn_in(window, async move |this, cx| {
        if !unlocked.await {
            return;
        }
        let Ok(Some(read)) = this.update(cx, |view, cx| {
            has_login(view, &profile, &login).then(|| saved_logins::password(&login, &profile, cx))
        }) else {
            return;
        };
        let Some(password) = read.await else { return };
        if !this.update(cx, |view, _| has_login(view, &profile, &login)).unwrap_or(false) {
            return;
        }
        let (title, username_label, password_label, show, save, cancel, delete) = (
            tf("browser.password.edit_title", &[&login.host()]),
            t("browser.password.username"),
            t("browser.password.password"),
            t("browser.password.show"),
            t("browser.password.save"),
            t("browser.action.cancel"),
            t("browser.password.delete"),
        );
        let editor = crate::ui::dialogs::LoginEditor {
            title: &title,
            username: &login.username,
            password: &password,
            username_label: &username_label,
            password_label: &password_label,
            show_label: &show,
            save: &save,
            cancel: &cancel,
            delete: &delete,
        };
        let choice = crate::ui::dialogs::edit_login(cx, &editor).await;
        if !this.update(cx, |view, _| has_login(view, &profile, &login)).unwrap_or(false) {
            return;
        }
        match choice {
            crate::ui::dialogs::LoginEdit::Save { username, password } => {
                let username = username.trim().to_owned();
                let logins = this.update(cx, |view, _| view.passwords.clone().unwrap_or_default()).unwrap_or_default();
                let Ok(saved) =
                    cx.update(|_, cx| saved_logins::update(&login, &username, &password, &logins, &profile, cx))
                else {
                    return;
                };
                if saved.await.is_none() {
                    crate::ui::dialogs::message(cx, &t("browser.password.username_taken")).await;
                }
            }
            crate::ui::dialogs::LoginEdit::Delete => {
                let Ok(deleted) = cx.update(|_, cx| saved_logins::delete(&login, &profile, cx)) else { return };
                deleted.await;
            }
            crate::ui::dialogs::LoginEdit::Cancel => return,
        }
        this.update(cx, |view, cx| refresh(view, cx)).ok();
    })
    .detach();
}

/// The control file's presses on the tab's rows, by their place: `copy` or `edit`, as the row's buttons do. False
/// without such a row.
pub(super) fn press_row(
    view: &mut SettingsWindow,
    action: &str,
    index: usize,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> bool {
    let Some(login) = view.passwords.as_ref().and_then(|logins| logins.get(index)).cloned() else { return false };
    match action {
        "copy" => copy_password(view, login, window, cx),
        "edit" => edit_password(view, login, window, cx),
        _ => return false,
    }
    true
}

/// The site's icon at 20 pt, as `BrowserFaviconNSView` shows it before a sign-in: the icon its pages showed, its
/// site's, or the icon service's once it arrives; a globe in the secondary text's color until then or without one.
fn site_icon(origin: &str, colors: &Colors) -> AnyElement {
    const SIDE: f32 = 20.;
    let icon = div().flex_none().size(px(SIDE)).flex().items_center().justify_center();
    if let Some(image) = crate::ui::favicons::address_icon(origin) {
        return icon.child(img(image).size_full()).into_any_element();
    }
    let globe = symbols::symbol("globe", 13., Weight::Regular);
    let scale = (SIDE / f32::from(globe.size.width)).min(SIDE / f32::from(globe.size.height));
    let tint = if colors.dark {
        gpui::Rgba { r: 1., g: 1., b: 1., a: 0.58 }
    } else {
        gpui::Rgba { r: 0., g: 0., b: 0., a: 0.5 }
    };
    icon.child(svg().path(globe.path).w(globe.size.width * scale).h(globe.size.height * scale).text_color(tint))
        .into_any_element()
}

/// A saved sign-in: the site's icon, host and username, then Copy and Edit (`passwordRow`).
fn row(login: SavedLogin, colors: &Colors, cx: &mut Context<SettingsWindow>) -> AnyElement {
    let host = login.host();
    let label =
        controls::title_detail(host.clone(), (!login.username.is_empty()).then(|| login.username.clone()), colors);
    let copy_symbol = symbols::symbol("doc.on.doc", 12., Weight::Regular);
    let this = cx.entity().downgrade();
    let copied = login.clone();
    let copy = controls::button("browser.settings.password.copy", "", true, colors, move |window, cx| {
        let login = copied.clone();
        this.update(cx, |view, cx| copy_password(view, login, window, cx)).ok();
    })
    // The button shows its symbol alone, its title read out as its label.
    .aria_label(SharedString::from(t("browser.password.copy")))
    .child(svg().path(copy_symbol.path).w(copy_symbol.size.width).h(copy_symbol.size.height).text_color(colors.label));
    let this = cx.entity().downgrade();
    let edited = login.clone();
    let edit = controls::button(
        "browser.settings.password.edit",
        t("browser.password.edit"),
        true,
        colors,
        move |window, cx| {
            let login = edited.clone();
            this.update(cx, |view, cx| edit_password(view, login, window, cx)).ok();
        },
    )
    .aria_label(SharedString::from(format!("{} {host}", t("browser.password.edit"))));
    controls::keyed(
        SharedString::from(format!("login-{}-{}", login.origin, login.username)),
        controls::row(
            div().flex().flex_row().items_center().gap(px(10.)).child(site_icon(&login.origin, colors)).child(label),
            div().flex().flex_row().items_center().gap(px(8.)).person_only().child(copy).child(edit),
        ),
    )
}

/// Passkeys through Google Chrome (docs/passkeys.md): a switch, on by default, or without Google Chrome what it is
/// for and a button to its page. None where the engine keeps passkeys to itself.
#[cfg(target_os = "macos")]
fn passkeys(colors: &Colors) -> Option<AnyElement> {
    use super::prefs::key;
    const ID: &str = "passkeys-through-chrome";
    const TITLE: &str = "browser.settings.passkeys.chrome";
    let chrome = crate::engine::engines()
        .filter(|engines| engines.active() == crate::engine::switching::EngineKind::Chrome)
        .and_then(|_| openarc_chrome::google_chrome_for_passkeys())?;
    let row = if chrome {
        super::toggle(
            ID,
            TITLE,
            Some("browser.settings.passkeys.chrome.detail"),
            key::PASSKEYS_THROUGH_CHROME,
            true,
            colors,
            |_, _| openarc_chrome::update_passkeys(),
        )
    } else {
        let get = controls::button(
            "browser.settings.passkeys.get-chrome",
            t("browser.settings.passkeys.get_chrome"),
            true,
            colors,
            |_, cx| super::open_url("https://www.google.com/chrome/", cx),
        );
        let off = controls::switch(format!("browser.settings.{ID}"), t(TITLE), false, false, colors, |_, _, _| {});
        controls::setting_row(
            Some(ID),
            t(TITLE),
            Some(t("browser.settings.passkeys.chrome.missing")),
            div().flex().flex_row().items_center().gap(px(10.)).child(get).child(off),
            colors,
        )
        .into_any_element()
    };
    Some(controls::section(t("browser.settings.passkeys"), vec![row], colors).into_any_element())
}

/// The tab's intro: the Mac app's words on macOS, where it names Touch ID; what the system asks elsewhere, in the
/// key's Windows and Linux texts.
fn intro() -> String {
    t("browser.settings.passwords.intro")
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let profile = shown_profile(view);
    let mut sections = Vec::new();
    #[cfg(target_os = "macos")]
    sections.extend(passkeys(colors));
    sections.push(controls::text(intro(), 13., FontWeight::NORMAL, colors.secondary).into_any_element());
    let profiles = crate::profiles::profiles();
    if profiles.len() > 1 {
        let titles: Vec<String> = profiles
            .iter()
            .map(|profile| openarc_core::profiles::display_name(&profile.directory_name, &profile.name))
            .collect();
        let selected = profiles.iter().position(|candidate| candidate.directory_name == profile);
        let directories: Vec<String> = profiles.iter().map(|profile| profile.directory_name.clone()).collect();
        let this = cx.entity().downgrade();
        let picker = controls::popup(
            "browser.settings.passwords.profile",
            t("browser.settings.passwords.profile"),
            titles,
            selected,
            true,
            colors,
            window,
            move |index, _, cx| {
                let Some(directory) = directories.get(index).cloned() else { return };
                this.update(cx, |view, cx| {
                    view.passwords_unlocked = false;
                    view.passwords_profile = Some(directory);
                    view.passwords = None;
                    refresh(view, cx);
                    cx.notify();
                })
                .ok();
            },
        );
        sections.push(
            controls::card(
                vec![
                    controls::row(
                        controls::text(t("browser.settings.passwords.profile"), 13., FontWeight::NORMAL, colors.label),
                        picker,
                    )
                    .into_any_element(),
                ],
                colors,
            )
            .into_any_element(),
        );
    }
    // Nothing until the store answered, so the empty line never flashes before the sign-ins.
    let Some(logins) = view.passwords.clone() else { return sections };
    if logins.first().is_some_and(|row| !row.belongs_to(&profile)) {
        return sections;
    }
    let rows = if logins.is_empty() {
        vec![
            controls::text(t("browser.password.none_saved"), 13., FontWeight::NORMAL, colors.secondary)
                .into_any_element(),
        ]
    } else {
        logins.into_iter().map(|login| row(login, colors, cx)).collect()
    };
    sections.push(controls::card(rows, colors).into_any_element());
    sections
}
