//! A page's link to another app (`slack:`, `zoommtg:`, `mailto:`) opens that app instead of loading in the page, as
//! the Mac app's `BrowserExternalAppLauncher` opens it. The Chrome engine on Windows and Linux hands such links over
//! before Chrome would show its own dialog in its hidden window.

use std::cell::RefCell;

thread_local! {
    static LAST_HANDED_OVER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The engine took `url` from a page instead of loading it, for the window's control state (`handed_over`).
pub fn note_handed_over(url: &str) {
    LAST_HANDED_OVER.set(Some(url.to_owned()));
}

/// The address the engine handed over last.
pub fn last_handed_over() -> Option<String> {
    LAST_HANDED_OVER.with_borrow(Clone::clone)
}

/// Schemes the browser loads itself; the rest belong to apps.
const BROWSER_SCHEMES: [&str; 22] = [
    "about",
    "arc",
    "blob",
    "chrome",
    "chrome-error",
    "chrome-extension",
    "chrome-search",
    "chrome-untrusted",
    "data",
    "devtools",
    "file",
    "filesystem",
    "ftp",
    "http",
    "https",
    "isolated-app",
    "javascript",
    "openarc",
    "openarc-auth",
    "view-source",
    "ws",
    "wss",
];

/// The link's scheme, lowercase, when it is one an app takes.
pub fn app_scheme(url: &str) -> Option<String> {
    let (scheme, _) = url.split_once(':')?;
    let valid = scheme.chars().next().is_some_and(|first| first.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    let scheme = scheme.to_ascii_lowercase();
    (valid && !BROWSER_SCHEMES.contains(&scheme.as_str())).then_some(scheme)
}

/// The engine asks before a page loads `url`: true for an app's link, which opens in its app when the system has
/// one (at most one a second for a page that keeps sending them) and never loads in the page.
#[cfg(not(target_os = "macos"))]
pub fn hand_over(page: crate::engine::PageId, url: &str) -> bool {
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };
    thread_local! {
        static LAST_OPENED: RefCell<HashMap<crate::engine::PageId, Instant>> = RefCell::new(HashMap::new());
    }
    // A page's registerProtocolHandler call, and a link a site the person chose opens.
    if crate::protocol_handlers::take_handoff(url) {
        return true;
    }
    let Some(scheme) = app_scheme(url) else { return false };
    if crate::protocol_handlers::open_with_handler(page, url) {
        return true;
    }
    note_handed_over(url);
    let now = Instant::now();
    let recent = LAST_OPENED.with_borrow_mut(|opened| {
        opened.retain(|_, at| now.duration_since(*at) < Duration::from_secs(1));
        opened.insert(page, now).is_some()
    });
    if !recent && openarc_native::app_links::has_app(&scheme) && !openarc_native::app_links::open(url) {
        log::warn!("cannot open the {scheme} link");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::app_scheme;

    #[test]
    fn app_links_are_the_schemes_the_browser_does_not_load() {
        assert_eq!(app_scheme("zoommtg://zoom.us/join?confno=1").as_deref(), Some("zoommtg"));
        assert_eq!(app_scheme("MailTo:someone@example.com").as_deref(), Some("mailto"));
        assert_eq!(app_scheme("ms-teams:/l/meetup-join").as_deref(), Some("ms-teams"));
        for url in ["https://example.com", "about:blank", "openarc://settings", "openarc-auth://callback", "data:,x"] {
            assert_eq!(app_scheme(url), None, "{url}");
        }
        assert_eq!(app_scheme("no scheme here"), None);
        assert_eq!(app_scheme("1x:y"), None);
    }
}
