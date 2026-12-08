//! The pages an engine without Chromium shows at internal addresses: an empty page under an Easel or a note,
//! which the window draws over, the credits, a page pointing at OpenArc's own passwords in Settings, and a short
//! page for Chromium's pages the engine has no counterpart for. The platform reads the credits from its bundle and
//! supplies the localized text.

use super::internal_urls::{
    BOOKMARKS_HOST, CANONICAL_SCHEME, CHAT_HOST, CREDITS_HOST, EASEL_HOST, EXTENSIONS_HOST, NOTES_HOST,
    PASSWORD_MANAGER_HOST, SETTINGS_HOST,
};
use crate::import::foundation::lowercased;

const HISTORY_HOST: &str = "history";

/// The engine that shows the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreInternalPageEngine {
    WebKit,
    /// Ladybird shows its own settings and has no history, bookmarks or extensions pages.
    Ladybird,
}

/// What an internal address shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreInternalPageKind {
    Easel,
    Note,
    Chat,
    Credits,
    /// OpenArc keeps saved sign-ins in Settings; the page links there.
    Passwords,
    /// A Chromium page WebKit has no counterpart for, with WebKit's text.
    Unavailable,
    /// A page Ladybird keeps no counterpart for (extensions; history and bookmarks, which OpenArc keeps itself).
    UnavailableOnLadybird,
    NotFound,
}

/// The page for an internal address.
#[uniffi::export(name = "core_internal_page")]
pub fn internal_page(url_string: String, engine: CoreInternalPageEngine) -> CoreInternalPageKind {
    let Some((host, path)) = crate::web_apps::url_host_and_path(&url_string) else {
        return CoreInternalPageKind::NotFound;
    };
    let host = host.map(|host| lowercased(&host)).unwrap_or_default();
    match host.as_str() {
        BOOKMARKS_HOST | EXTENSIONS_HOST | HISTORY_HOST if engine == CoreInternalPageEngine::Ladybird => {
            CoreInternalPageKind::UnavailableOnLadybird
        }
        EASEL_HOST => CoreInternalPageKind::Easel,
        NOTES_HOST => CoreInternalPageKind::Note,
        CHAT_HOST => CoreInternalPageKind::Chat,
        CREDITS_HOST if path.is_empty() || path == "/" => CoreInternalPageKind::Credits,
        PASSWORD_MANAGER_HOST => CoreInternalPageKind::Passwords,
        BOOKMARKS_HOST | EXTENSIONS_HOST | HISTORY_HOST | SETTINGS_HOST => CoreInternalPageKind::Unavailable,
        _ => CoreInternalPageKind::NotFound,
    }
}

/// The passwords page's link to Settings, which the app takes rather than a page.
#[uniffi::export(name = "core_password_settings_url")]
pub fn password_settings_url() -> String {
    format!("{CANONICAL_SCHEME}://{PASSWORD_MANAGER_HOST}/open-settings")
}

/// Whether an address is the passwords page's link to Settings.
#[uniffi::export(name = "core_is_password_settings_url")]
pub fn is_password_settings_url(url_string: String) -> bool {
    crate::web_apps::url_host_and_path(&url_string).is_some_and(|(host, path)| {
        host.is_some_and(|host| lowercased(&host) == PASSWORD_MANAGER_HOST) && path == "/open-settings"
    })
}

/// The HTML of an empty page, or of the not-found page; `None` for the others, which need text or a file.
#[uniffi::export(name = "core_internal_page_html")]
pub fn internal_page_html(page: CoreInternalPageKind) -> Option<String> {
    Some(
        match page {
            CoreInternalPageKind::Easel => {
                r#"<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark"><title>Easel</title>"#
            }
            CoreInternalPageKind::Note | CoreInternalPageKind::Chat => {
                r#"<!doctype html><meta name="color-scheme" content="light dark">"#
            }
            CoreInternalPageKind::NotFound => "<!doctype html><title>Not Found</title><h1>Not Found</h1>",
            _ => return None,
        }
        .to_owned(),
    )
}

/// The page a Chromium tab shows at an `openarc://` host the app serves itself, given lowercased: the empty page
/// under an Easel, a note or a chat; any other host is not found. Strings only, for the C ABI the CEF scheme handler
/// calls on Chromium's IO thread.
#[uniffi::export(name = "core_app_scheme_page_html")]
pub fn app_scheme_page_html(host: String) -> String {
    internal_page_html(app_scheme_page(&host)).unwrap_or_default()
}

/// The status of `core_app_scheme_page_html`'s page: 200, or 404 when the host is not found.
#[uniffi::export(name = "core_app_scheme_page_status")]
pub fn app_scheme_page_status(host: String) -> u16 {
    if app_scheme_page(&host) == CoreInternalPageKind::NotFound { 404 } else { 200 }
}

fn app_scheme_page(host: &str) -> CoreInternalPageKind {
    match host {
        EASEL_HOST => CoreInternalPageKind::Easel,
        NOTES_HOST => CoreInternalPageKind::Note,
        CHAT_HOST => CoreInternalPageKind::Chat,
        _ => CoreInternalPageKind::NotFound,
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// A short page with a title, a message and an optional link.
#[uniffi::export(name = "core_internal_message_page_html")]
pub fn message_page_html(
    title: String,
    message: String,
    link_title: Option<String>,
    link_url: Option<String>,
) -> String {
    let link = match (link_title, link_url) {
        (Some(title), Some(url)) => format!(r#"<p><a href="{}">{}</a></p>"#, escaped(&url), escaped(&title)),
        _ => String::new(),
    };
    format!(
        concat!(
            r#"<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark">"#,
            "<title>{}</title>",
            "<style>body{{font:15px -apple-system,sans-serif;display:grid;place-content:center;height:90vh;margin:0}}",
            "p{{max-width:28em;text-align:center;opacity:.7}}</style><p>{}</p>{}"
        ),
        escaped(&title),
        escaped(&message),
        link
    )
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::Value;

    use super::*;

    /// The pages `BrowserWebKitInternalPages` served (`tests/fixtures/internal-page-cases.json.gz`), with fixed text
    /// for the localized strings.
    #[test]
    fn pages_match_the_swift_ones() {
        let path = crate::manifest_dir().join("tests/fixtures/internal-page-cases.json.gz");
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let text: Vec<String> =
            fixture["input"]["text"].as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect();
        let shown = |page: CoreInternalPageKind| -> String {
            match page {
                CoreInternalPageKind::Easel => "easel".into(),
                CoreInternalPageKind::Note => "note".into(),
                CoreInternalPageKind::Chat => "chat".into(),
                CoreInternalPageKind::Credits => "credits".into(),
                CoreInternalPageKind::NotFound => "notfound".into(),
                CoreInternalPageKind::Passwords => message_page_html(
                    text[0].clone(),
                    text[1].clone(),
                    Some(text[2].clone()),
                    Some(password_settings_url()),
                ),
                CoreInternalPageKind::Unavailable => message_page_html(text[3].clone(), text[4].clone(), None, None),
                CoreInternalPageKind::UnavailableOnLadybird => {
                    message_page_html(text[5].clone(), text[6].clone(), None, None)
                }
            }
        };
        let mut failures = Vec::new();
        for (url, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let url = url.as_str().unwrap().to_owned();
            if let Some(webkit) = want["webkit"].as_str()
                && shown(internal_page(url.clone(), CoreInternalPageEngine::WebKit)) != webkit
            {
                failures.push(format!("{url} on WebKit"));
            }
            if shown(internal_page(url.clone(), CoreInternalPageEngine::Ladybird)) != want["ladybird"].as_str().unwrap()
            {
                failures.push(format!("{url} on Ladybird"));
            }
            if is_password_settings_url(url.clone()) != want["settingsLink"].as_bool().unwrap() {
                failures.push(format!("{url} settings link"));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(
            internal_page_html(CoreInternalPageKind::NotFound).unwrap(),
            "<!doctype html><title>Not Found</title><h1>Not Found</h1>"
        );
    }

    /// The pages `BrowserSchemeHandlers.mm` wrote for CEF tabs before it asked the core.
    #[test]
    fn app_scheme_pages_match_the_cef_handler() {
        let easel = r#"<!doctype html><meta charset="utf-8"><meta name="color-scheme" content="light dark"><title>Easel</title>"#;
        let note = r#"<!doctype html><meta name="color-scheme" content="light dark">"#;
        let not_found = "<!doctype html><title>Not Found</title><h1>Not Found</h1>";
        for (host, html, status) in [
            ("easel", easel, 200),
            ("notes", note, 200),
            ("chat", note, 200),
            ("", not_found, 404),
            ("Easel", not_found, 404),
            ("share", not_found, 404),
        ] {
            assert_eq!(app_scheme_page_html(host.into()), html, "{host}");
            assert_eq!(app_scheme_page_status(host.into()), status, "{host}");
        }
    }
}
