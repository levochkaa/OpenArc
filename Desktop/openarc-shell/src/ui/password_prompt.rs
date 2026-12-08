//! Save a sign-in, or fill a kept one, as the AppKit interface's `BrowserPasswordPromptView` asks over the page's
//! top trailing corner: "Save password for <site>?" with the username and Never, Not Now and Save; or "Sign in to
//! <site>" with the kept accounts. The sign-ins live in the system's credential store (the Keychain, Windows'
//! Credential Manager, the Secret Service): a site's first under its key, each further one under the key and its
//! username, whose names the preferences list.

use gpui::{Context, EventEmitter, FontWeight, Pixels, Role, SharedString, Window, div, prelude::*, px};

use crate::ui::theme::{self, Theme};

pub const WIDTH: Pixels = px(320.);
/// From the page's top trailing corner.
pub const INSET: Pixels = px(12.);
const PADDING: f32 = 14.;
const BUTTON_HEIGHT: f32 = 28.;

#[derive(Clone, Debug, PartialEq)]
pub enum PasswordAsk {
    Save { host: String, username: String, update: bool },
    Fill { host: String, accounts: Vec<String> },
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
pub fn credential_key(origin: &str) -> String {
    format!("{}{origin}", credential_prefix())
}

/// The key of a site's further sign-in, past the first.
pub fn account_key(origin: &str, username: &str) -> String {
    format!("{}#{username}", credential_key(origin))
}

fn accounts_preference(origin: &str) -> String {
    format!("browser.passwords.furtherAccounts.{origin}")
}

/// The usernames of a site's further sign-ins, in the order they were kept.
pub fn further_accounts(origin: &str) -> Vec<String> {
    openarc_native::defaults_strings(&accounts_preference(origin))
}

/// Lists one more of a site's sign-ins by its username.
pub fn add_further_account(origin: &str, username: &str) {
    let mut accounts = further_accounts(origin);
    if !accounts.iter().any(|account| account == username) {
        accounts.push(username.to_owned());
        openarc_native::set_defaults_strings(&accounts_preference(origin), &accounts);
    }
}

/// What every sign-in's key starts with: a copy started with a runtime suffix keeps its own, so an automated check
/// never reads or writes the person's.
pub fn credential_prefix() -> String {
    match crate::session::runtime_suffix(std::env::args()) {
        Some(suffix) => format!("openarc-password.runtime-{suffix}:"),
        None => "openarc-password:".to_owned(),
    }
}

/// A page address's origin: its scheme, host and port.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // A sign-in in the address (user:password@host) is not part of the site.
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    (!scheme.is_empty() && !authority.is_empty())
        .then(|| format!("{}://{}", scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

/// The site as the prompt names it.
pub fn host_of(origin: &str) -> String {
    origin.split_once("://").map_or(origin, |(_, host)| host).to_owned()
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
            PasswordAsk::Save { host, username, .. } => format!("save {host} {username}"),
            PasswordAsk::Fill { host, accounts } => format!("fill {host} {}", accounts.join(" ")),
        }
    }

    pub fn height(&self) -> Pixels {
        match &self.ask {
            PasswordAsk::Save { .. } => px(96.),
            PasswordAsk::Fill { accounts, .. } => px(54. + (accounts.len().min(3) + 1) as f32 * 32. + 8.),
        }
    }
}

impl Render for PasswordPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let button =
            |id: SharedString, label: SharedString, primary: bool, choice: PasswordChoice, cx: &mut Context<Self>| {
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id)
                    .aria_label(label.clone())
                    .h(px(BUTTON_HEIGHT))
                    .px(px(10.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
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
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(choice)))
                    .child(label)
            };
        let (title, detail, buttons) = match &self.ask {
            PasswordAsk::Save { host, username, update } => {
                let title =
                    if *update { format!("Update password for {host}?") } else { format!("Save password for {host}?") };
                let detail = if username.is_empty() { "No username".to_owned() } else { username.clone() };
                let row = div()
                    .mt(px(9.))
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(button("browser.password.never".into(), "Never".into(), false, PasswordChoice::Never, cx))
                    .child(button(
                        "browser.password.not-now".into(),
                        "Not Now".into(),
                        false,
                        PasswordChoice::NotNow,
                        cx,
                    ))
                    .child(button(
                        "browser.password.save".into(),
                        if *update { "Update" } else { "Save" }.into(),
                        true,
                        PasswordChoice::Save,
                        cx,
                    ));
                (title, detail, row)
            }
            PasswordAsk::Fill { host, accounts } => {
                let mut list = div().mt(px(7.)).flex().flex_col().gap(px(4.));
                for (index, account) in accounts.iter().take(3).enumerate() {
                    let label = if account.is_empty() { "No username".to_owned() } else { account.clone() };
                    list = list.child(button(
                        format!("browser.password.fill.{index}").into(),
                        label.into(),
                        false,
                        PasswordChoice::Fill(index),
                        cx,
                    ));
                }
                list = list.child(button(
                    "browser.password.not-now".into(),
                    "Not Now".into(),
                    false,
                    PasswordChoice::NotNow,
                    cx,
                ));
                (format!("Sign in to {host}"), "Choose a saved account to fill".to_owned(), list)
            }
        };
        div()
            .id("browser.password-prompt")
            .role(Role::Group)
            .accessibility_id("browser.password-prompt")
            .aria_label(title.clone())
            .occlude()
            .w(WIDTH)
            .h(self.height())
            .rounded(crate::platform::popup_card_corner(px(12.)))
            .bg(theme.find_bar_fill)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: gpui::point(px(0.), px(3.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .px(px(PADDING))
            .pt(px(12.))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(17.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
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
        assert_eq!(credential_key("https://example.com"), "openarc-password:https://example.com");
        assert_eq!(host_of("https://example.com"), "example.com");
    }
}
