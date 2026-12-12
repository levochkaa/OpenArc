//! Websites as handlers of a scheme's links (`navigator.registerProtocolHandler`), as the Mac app's
//! `BrowserProtocolHandlers`: each page's main frame runs the core's page script, which hands the page's call over
//! through an `openarc://protocol-handler` address the engine gives the shell instead of loading; the person allows
//! it on the front window's question; links of the scheme from pages (`app_links`) and, once Settings lets OpenArc
//! take email links, from other apps open the site's page. The list lives in the preferences the Mac app shares.

use std::sync::OnceLock;

use openarc_core::protocol_handlers::{
    CoreProtocolHandler, protocol_handler_handoff, protocol_handler_kind, protocol_handler_prompt,
    protocol_handler_request, protocol_handler_target, protocol_handlers_adding, protocol_handlers_contains,
    protocol_handlers_decode, protocol_handlers_encode, protocol_handlers_removing,
};

use crate::ui::settings::prefs;

const HANDLERS_KEY: &str = "browser.settings.protocolHandlers";
/// Settings ▸ Links' opt-in: OpenArc takes `mailto:` links from other apps.
pub const EMAIL_LINKS_KEY: &str = "browser.settings.opensEmailLinksFromOtherApps";

/// What the engines hand the shell from any thread: a page's call, or a link a chosen site opens.
enum Message {
    Handoff(String),
    Open(String),
}

static MESSAGES: OnceLock<async_channel::Sender<Message>> = OnceLock::new();

/// The page script the engines run in each page's main frame as its document starts.
pub fn page_script() -> String {
    openarc_core::protocol_handlers::protocol_handler_script()
}

pub fn handlers() -> Vec<CoreProtocolHandler> {
    protocol_handlers_decode(prefs::text(HANDLERS_KEY).unwrap_or_default())
}

fn save(handlers: Vec<CoreProtocolHandler>) {
    prefs::set_text(HANDLERS_KEY, Some(&protocol_handlers_encode(handlers)));
}

pub fn allow(handler: CoreProtocolHandler) {
    save(protocol_handlers_adding(handlers(), handler));
}

pub fn remove(handler: CoreProtocolHandler) {
    save(protocol_handlers_removing(handlers(), handler));
}

pub fn is_email_link(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("mailto"))
}

/// The page that opens `link` with its scheme's chosen site, if one handles it.
pub fn target(link: &str) -> Option<String> {
    protocol_handler_target(handlers(), link.to_owned())
}

/// What links of `scheme` are ("email"), for the question and Settings.
pub fn kind(scheme: &str) -> String {
    protocol_handler_kind(scheme.to_owned())
}

/// Takes a page script's address from an engine (on any thread); true when it was one, so the page loads nothing.
pub fn take_handoff(url: &str) -> bool {
    if protocol_handler_handoff(url.to_owned()).is_none() {
        return false;
    }
    if let Some(sender) = MESSAGES.get() {
        sender.try_send(Message::Handoff(url.to_owned())).ok();
    }
    true
}

/// A page's link to `link`'s scheme: true when a chosen site opens it, in a new tab of the front window.
pub fn open_with_handler(link: &str) -> bool {
    let Some(target) = target(link) else { return false };
    MESSAGES.get().is_some_and(|sender| sender.try_send(Message::Open(target)).is_ok())
}

/// Starts taking the engines' messages, once for the app.
pub fn start(cx: &mut gpui::App) {
    let (sender, receiver) = async_channel::unbounded();
    if MESSAGES.set(sender).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(message) = receiver.recv().await {
            cx.update(|cx| match message {
                Message::Handoff(url) => ask(&url, cx),
                Message::Open(target) => crate::ui::window::page_extras::open_link_from_elsewhere(target, cx),
            });
        }
    })
    .detach();
}

/// A page asked to open a scheme's links: the front window asks the person, unless the rules refuse the call or
/// the site has it already.
fn ask(url: &str, cx: &mut gpui::App) {
    let Some(call) = protocol_handler_handoff(url.to_owned()) else { return };
    let Some(handler) = protocol_handler_request(call.scheme, call.url, call.page) else { return };
    if protocol_handlers_contains(handlers(), handler.clone()) {
        return;
    }
    let detail =
        crate::ui::settings::tf("browser.protocol_handler.prompt_message", &[&kind(&handler.scheme), &handler.host]);
    let title = protocol_handler_prompt(handler.clone());
    crate::ui::window::page_extras::ask_protocol_handler(handler, title, detail, cx);
}

/// Settings ▸ Links' email-links switch: OpenArc becomes, or stops being, the system's email app.
pub fn set_email_app(on: bool) {
    // An isolated copy must never change the desktop's mail app.
    if may_change_email_app(&crate::launch::args()) {
        openarc_native::settings::set_email_app(on);
    }
}

fn may_change_email_app(args: &[String]) -> bool {
    !args.iter().any(|arg| arg == "--no-activate")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_copies_never_change_the_system_email_app() {
        assert!(!may_change_email_app(&["openarc".into(), "--no-activate".into()]));
        assert!(may_change_email_app(&["openarc".into()]));
    }

    #[test]
    fn external_email_links_need_the_mailto_scheme() {
        assert!(is_email_link("MailTo:a@example.org"));
        assert!(!is_email_link("mailto"));
        assert!(!is_email_link("https://example.org/?mailto:a@example.org"));
    }
}
