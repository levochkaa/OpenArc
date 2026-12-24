//! Save a sign-in, or fill a kept one, as the AppKit interface's `BrowserPasswordPromptView` asks over the page's
//! top trailing corner: "Save password for <site>?" with the username and Never, Not Now and Save; or "Sign in to
//! <site>" with the kept accounts. The sign-ins live in the system's credential store (the Keychain, Windows'
//! Credential Manager, the Secret Service): a site's first under its key, each further one under the key and its
//! username, whose names the preferences list.

use gpui::{Context, EventEmitter, FontWeight, Pixels, Role, SharedString, Window, div, prelude::*, px};

use crate::ui::settings::{t, ts};
use crate::ui::theme::{self, Theme};

pub const WIDTH: Pixels = px(320.);
/// From the page's top trailing corner.
pub const INSET: Pixels = px(12.);
const PADDING: f32 = 14.;
/// A button's frame; its rounded bezel, as `NSButton`'s regular push button draws it, is 24 pt tall inside.
const BUTTON_HEIGHT: f32 = 28.;
const BEZEL_HEIGHT: f32 = 24.;
/// The bezel's width past its title's: the push button's own insets and the 8 pt the AppKit prompt adds.
const BUTTON_EXTRA_WIDTH: f32 = 32.;

#[derive(Clone, Debug, PartialEq)]
pub enum PasswordAsk {
    Save {
        host: String,
        username: String,
        update: bool,
    },
    Fill {
        host: String,
        accounts: Vec<String>,
    },
    #[cfg(target_os = "macos")]
    Form {
        title: String,
        detail: String,
        options: Option<Vec<String>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PasswordChoice {
    Save,
    NotNow,
    Never,
    /// The account at that place in the list.
    Fill(usize),
}

/// The credential store's key for a site's sign-in.
pub fn credential_key(profile: &str, origin: &str) -> String {
    format!("{}{origin}", credential_prefix(profile))
}

/// The key of a site's further sign-in, past the first.
pub fn account_key(profile: &str, origin: &str, username: &str) -> String {
    format!("{}#{username}", credential_key(profile, origin))
}

fn accounts_preference(profile: &str, origin: &str) -> String {
    format!("browser.passwords.furtherAccounts{}.{origin}", profile_namespace(profile))
}

/// The usernames of a site's further sign-ins, in the order they were kept.
pub fn further_accounts(profile: &str, origin: &str) -> Vec<String> {
    openarc_native::defaults_strings(&accounts_preference(profile, origin))
}

/// Lists one more of a site's sign-ins by its username.
pub fn add_further_account(profile: &str, origin: &str, username: &str) {
    let mut accounts = further_accounts(profile, origin);
    if !accounts.iter().any(|account| account == username) {
        accounts.push(username.to_owned());
        openarc_native::set_defaults_strings(&accounts_preference(profile, origin), &accounts);
    }
}

/// Takes a site's further sign-in off its list, as Settings ▸ Passwords deletes it.
pub fn remove_further_account(profile: &str, origin: &str, username: &str) {
    let accounts: Vec<String> =
        further_accounts(profile, origin).into_iter().filter(|account| account != username).collect();
    openarc_native::set_defaults_strings(&accounts_preference(profile, origin), &accounts);
}

/// Renames a site's further sign-in on its list, in its place, as Settings ▸ Passwords edits it.
pub fn replace_further_account(profile: &str, origin: &str, old: &str, new: &str) {
    let mut accounts = further_accounts(profile, origin);
    match accounts.iter().position(|account| account == old) {
        Some(index) => accounts[index] = new.to_owned(),
        None => accounts.push(new.to_owned()),
    }
    accounts.dedup();
    openarc_native::set_defaults_strings(&accounts_preference(profile, origin), &accounts);
}

/// Keep Default's keys byte-for-byte compatible. The profile goes before the runtime suffix so a
/// suffix containing punctuation cannot turn one profile into another. Windows compares names
/// case-insensitively, so encode the directory's bytes without relying on their letter case.
fn profile_namespace(profile: &str) -> String {
    if profile == crate::profiles::WINDOW_PROFILE {
        return String::new();
    }
    let id: String = profile.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!(".profile-{id}")
}

fn prefix_for(profile: &str, suffix: Option<&str>) -> String {
    let namespace = profile_namespace(profile);
    match suffix {
        Some(suffix) => format!("openarc-password{namespace}.runtime-{suffix}:"),
        None => format!("openarc-password{namespace}:"),
    }
}

/// A copy started with a runtime suffix keeps sign-ins separate from the person's.
pub fn credential_prefix(profile: &str) -> String {
    prefix_for(profile, crate::session::runtime_suffix(crate::launch::args()).as_deref())
}

/// A page address's origin: its scheme, host and port.
pub fn origin_of(url: &str) -> Option<String> {
    openarc_core::import::password_origin(url)
}

/// The old setting was global. Honor it for existing profiles without adding new refusals
/// to it. Even Default now writes to a distinct list so its decisions cannot leak to others.
const LEGACY_NEVER: &str = "browser.settings.passwordNeverOrigins";

fn never_key(profile: &str) -> String {
    format!("browser.passwords.neverOrigins{}", profile_namespace(profile))
}

fn refused(profile: &str, origin: &str, read: impl Fn(&str) -> Vec<String>) -> bool {
    [LEGACY_NEVER, &never_key(profile)].into_iter().any(|key| read(key).iter().any(|site| site == origin))
}

pub fn never_save(profile: &str, origin: &str) -> bool {
    refused(profile, origin, openarc_native::defaults_strings)
}

pub fn remember_refusal(profile: &str, origin: &str) {
    let key = never_key(profile);
    let mut sites = openarc_native::defaults_strings(&key);
    if !sites.iter().any(|site| site == origin) {
        sites.push(origin.to_owned());
        openarc_native::set_defaults_strings(&key, &sites);
    }
}

pub fn forget_refusals(profile: &str) {
    openarc_native::settings::remove_default(&never_key(profile));
}

/// Gate both kinds of form event before resolving the profile or reading any sign-ins.
pub fn for_regular_page(private: bool, owner: impl FnOnce() -> Option<String>) -> Option<String> {
    if private { None } else { owner() }
}

/// The site as the prompt names it: its host, without the port, as `BrowserSavedLogin.host` reads it.
pub fn host_of(origin: &str) -> String {
    let authority = origin.split_once("://").map_or(origin, |(_, host)| host);
    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(bracketed),
        None => authority
            .rsplit_once(':')
            .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
            .map_or(authority, |(host, _)| host),
    }
    .to_owned()
}

pub struct PasswordPrompt {
    ask: PasswordAsk,
    theme: Theme,
}

impl EventEmitter<PasswordChoice> for PasswordPrompt {}

impl PasswordPrompt {
    pub fn new(ask: PasswordAsk, theme: Theme) -> Self {
        Self { ask, theme }
    }

    /// What it asks: "save <site> <username>" or "fill <site> <username>…", for checks.
    pub fn describe(&self) -> String {
        match &self.ask {
            #[cfg(target_os = "macos")]
            PasswordAsk::Form { .. } => "form".to_owned(),
            PasswordAsk::Save { host, username, .. } => format!("save {host} {username}"),
            PasswordAsk::Fill { host, accounts } => format!("fill {host} {}", accounts.join(" ")),
        }
    }

    pub fn height(&self) -> Pixels {
        match &self.ask {
            #[cfg(target_os = "macos")]
            PasswordAsk::Form { options, .. } => {
                options.as_ref().map_or(px(96.), |items| px(62. + (items.len().min(4) + 1) as f32 * 32.))
            }
            PasswordAsk::Save { .. } => px(96.),
            PasswordAsk::Fill { accounts, .. } => px(54. + (accounts.len().min(3) + 1) as f32 * 32. + 8.),
        }
    }
}

impl Render for PasswordPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        // `BrowserActionButton`: the system's push button, none of them the default, in the prompt's appearance.
        let (bezel, pressed, ink) = if theme.dark {
            (gpui::hsla(0., 0., 1., 0.078), gpui::hsla(0., 0., 1., 0.16), gpui::hsla(0., 0., 1., 0.85))
        } else {
            (gpui::hsla(0., 0., 1., 1.), gpui::hsla(0., 0., 0.92, 1.), gpui::hsla(0., 0., 0., 0.85))
        };
        let button = |id: SharedString, label: SharedString, choice: PasswordChoice, cx: &mut Context<Self>| {
            div()
                .id(id.clone())
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(label.clone())
                .h(px(BUTTON_HEIGHT))
                .flex()
                .flex_col()
                .justify_center()
                .child(
                    div()
                        .id("bezel")
                        .h(px(BEZEL_HEIGHT))
                        .px(px(BUTTON_EXTRA_WIDTH / 2.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .bg(bezel)
                        .when(!theme.dark, |bezel| bezel.border_1().border_color(gpui::hsla(0., 0., 0., 0.12)))
                        .text_color(ink)
                        .active(|style| style.bg(pressed))
                        .whitespace_nowrap()
                        .child(div().truncate().child(label)),
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(choice)))
        };
        let (title, detail, buttons) = match &self.ask {
            #[cfg(target_os = "macos")]
            PasswordAsk::Form { title, detail, options } => {
                let mut row = div().mt(px(10.)).flex().gap(px(4.));
                let cancel = button(
                    "browser.form.dismiss".into(),
                    t("browser.password.not_now").into(),
                    PasswordChoice::NotNow,
                    cx,
                );
                if let Some(items) = options {
                    let mut list = div()
                        .id("browser.form.options")
                        .max_h(px(124.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.));
                    for (index, item) in items.iter().enumerate() {
                        list = list.child(
                            button(
                                format!("browser.form.fill.{index}").into(),
                                item.clone().into(),
                                PasswordChoice::Fill(index),
                                cx,
                            )
                            .flex_shrink_0(),
                        );
                    }
                    row = row.flex_col().child(list).child(cancel);
                } else {
                    row = row.justify_end().child(cancel).child(button(
                        "browser.form.save".into(),
                        t("browser.password.save").into(),
                        PasswordChoice::Save,
                        cx,
                    ));
                }
                (title.clone(), detail.clone(), row)
            }
            PasswordAsk::Save { host, username, update } => {
                let key = if *update { "browser.password.update_title" } else { "browser.password.save_title" };
                let title = crate::ui::settings::tf(key, &[host]);
                let detail = if username.is_empty() { t("browser.password.no_username") } else { username.clone() };
                let row = div()
                    .mt(px(12.))
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(button(
                        "browser.password.never".into(),
                        t("browser.password.never").into(),
                        PasswordChoice::Never,
                        cx,
                    ))
                    .child(button(
                        "browser.password.not-now".into(),
                        t("browser.password.not_now").into(),
                        PasswordChoice::NotNow,
                        cx,
                    ))
                    .child(button(
                        "browser.password.save".into(),
                        if *update { ts("browser.password.update") } else { ts("browser.password.save") }.into(),
                        PasswordChoice::Save,
                        cx,
                    ));
                (title, detail, row)
            }
            PasswordAsk::Fill { host, accounts } => {
                let mut list = div().mt(px(10.)).flex().flex_col().gap(px(4.));
                for (index, account) in accounts.iter().take(3).enumerate() {
                    let label = if account.is_empty() { t("browser.password.no_username") } else { account.clone() };
                    list = list.child(button(
                        format!("browser.password.fill.{index}").into(),
                        label.into(),
                        PasswordChoice::Fill(index),
                        cx,
                    ));
                }
                list = list.child(button(
                    "browser.password.not-now".into(),
                    t("browser.password.not_now").into(),
                    PasswordChoice::NotNow,
                    cx,
                ));
                (
                    crate::ui::settings::tf("browser.password.fill_title", &[host]),
                    t("browser.password.fill_detail"),
                    list,
                )
            }
        };
        div()
            .id("browser.password-prompt")
            .person_only()
            .role(Role::Group)
            .accessibility_id("browser.password-prompt")
            .aria_label(title.clone())
            .occlude()
            .w(WIDTH)
            .h(self.height())
            .rounded(crate::platform::popup_card_corner(px(12.)))
            // `BrowserNativeMaterialPanel`, as the command bar's: its tint, a 1 pt border over it, and 38 % black in a
            // Gaussian of 40 pt, offset 18 pt, which a layer of an unflipped view takes upward.
            .bg(theme.command_bar_panel_tint)
            .border_1()
            .border_color(theme.command_bar_panel_border)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.38),
                offset: gpui::point(px(0.), px(-18.)),
                blur_radius: px(40.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            // The labels' frames 14 pt in and 12 pt down; AppKit's labels draw their text 2 pt inside those, and
            // their lines 3 pt above GPUI's. The border takes its point of the inset.
            .px(px(PADDING - 1.))
            .pt(px(8.))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(2.))
                    .h(px(17.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .px(px(2.))
                    .mt(px(2.))
                    .h(px(16.))
                    .text_size(px(12.))
                    .text_color(theme.secondary_text)
                    .truncate()
                    .child(detail),
            )
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_has_disjoint_site_account_and_username_keys() {
        let origin = "https://example.com";
        assert_eq!(prefix_for("Default", None), "openarc-password:");
        assert_eq!(prefix_for("Default", Some("test")), "openarc-password.runtime-test:");
        assert_eq!(accounts_preference("Default", origin), "browser.passwords.furtherAccounts.https://example.com");
        let owners = ["Default", "Profile 1", "Profile 2", "Profile 10"];
        for a in owners {
            for b in owners {
                if a == b {
                    continue;
                }
                assert_ne!(accounts_preference(a, origin), accounts_preference(b, origin));
                for suffix in [None, Some("test"), Some("test.profile-31")] {
                    assert!(!prefix_for(a, suffix).starts_with(&prefix_for(b, suffix)));
                }
            }
        }
    }

    #[test]
    fn incognito_never_resolves_the_profile_for_a_sign_in() {
        assert_eq!(for_regular_page(true, || panic!("private lookup")), None);
        assert_eq!(for_regular_page(false, || None), None);
        assert_eq!(for_regular_page(false, || Some("Profile 1".into())).as_deref(), Some("Profile 1"));
    }

    #[test]
    fn refusals_survive_reopening_and_keep_the_scope_of_the_original_decision() {
        let store = std::collections::HashMap::from([
            (LEGACY_NEVER.to_owned(), vec!["https://legacy.test".to_owned()]),
            (never_key("Default"), vec!["https://new.test".to_owned()]),
        ]);
        let read = |key: &str| store.get(key).cloned().unwrap_or_default();
        for profile in ["Default", "Profile 1"] {
            assert!(refused(profile, "https://legacy.test", read));
            assert_eq!(refused(profile, "https://new.test", read), profile == "Default");
            assert!(!refused(profile, "http://new.test", read));
        }
    }

    #[test]
    fn keeps_sign_ins_by_site() {
        assert_eq!(
            origin_of("https://Accounts.Example.com:8443/login?next=/").as_deref(),
            Some("https://accounts.example.com:8443")
        );
        assert_eq!(
            origin_of("http://user:secret@localhost:47740/done.html").as_deref(),
            Some("http://localhost:47740")
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("ftp://example.com"), None);
        assert_eq!(origin_of("file://example.com/path"), None);
        assert_eq!(credential_key("Default", "https://example.com"), "openarc-password:https://example.com");
        assert_eq!(host_of("https://example.com"), "example.com");
        assert_eq!(host_of("http://openarc-parity.localhost:47731"), "openarc-parity.localhost");
        assert_eq!(host_of("http://[::1]:8080"), "::1");
    }
}
