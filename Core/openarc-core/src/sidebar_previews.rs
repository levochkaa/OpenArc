//! Hover previews of pinned tabs and Favorites: a Gmail or Outlook tab lists its unread mail, a tab on a site with recent pages
//! (Linear, Notion, Figma) lists the pages visited there last. Settings turn each kind on or off for every site; a
//! site's control center overrides that switch. A pinned tab's menu can override both for just that tab.
//! Keys are hosts without `www.` and host-scoped stable tab IDs, shared by the desktop interfaces.

use serde_json::{Map, Value};

use crate::site_controls::dark_mode_host;

/// The sites whose pinned tabs and Favorites list their recent pages.
const RECENT_PAGES_HOSTS: [&str; 7] =
    ["linear.app", "notion.so", "www.notion.so", "notion.com", "www.notion.com", "figma.com", "www.figma.com"];

/// What a tab's hover preview lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSidebarPreviewKind {
    /// Unread mail, from the account's feed.
    Mail,
    /// The pages visited on the site last.
    RecentPages,
}

/// The preview a tab on `url` can show, whatever the switches say.
#[uniffi::export(name = "core_sidebar_preview_kind")]
pub fn kind(url: String) -> Option<CoreSidebarPreviewKind> {
    let components = crate::web::components::UrlComponents::parse(&url)?;
    if !matches!(components.scheme()?.to_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let host = components.host()?.to_lowercase();
    if host == "mail.google.com" || crate::mail_feed::outlook_mail_url(url).is_some() {
        return Some(CoreSidebarPreviewKind::Mail);
    }
    RECENT_PAGES_HOSTS.contains(&host.as_str()).then_some(CoreSidebarPreviewKind::RecentPages)
}

fn object(stored: Option<&str>) -> Map<String, Value> {
    stored
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn key(host: &str, tab: Option<&str>) -> String {
    match tab.filter(|id| !id.is_empty()) {
        Some(id) => format!("{host}/{id}"),
        None => host.to_owned(),
    }
}

/// Whether a tab on `url` shows its hover preview: the site's own choice, else the switch of its kind.
#[uniffi::export(name = "core_sidebar_preview_shows")]
pub fn shows(
    stored: Option<String>,
    url: String,
    tab: Option<String>,
    mail_previews: bool,
    recent_pages_previews: bool,
) -> bool {
    let Some(kind) = kind(url.clone()) else { return false };
    let Some(host) = dark_mode_host(&url) else { return false };
    let choices = object(stored.as_deref());
    choices.get(&key(&host, tab.as_deref())).or_else(|| choices.get(&host)).and_then(Value::as_bool).unwrap_or(
        match kind {
            CoreSidebarPreviewKind::Mail => mail_previews,
            CoreSidebarPreviewKind::RecentPages => recent_pages_previews,
        },
    )
}

/// The stored object with the site's choice set, or with `None` dropped so the switch decides again.
#[uniffi::export(name = "core_sidebar_preview_set")]
pub fn set(stored: Option<String>, url: String, tab: Option<String>, shows: Option<bool>) -> String {
    let mut all = object(stored.as_deref());
    if let Some(host) = dark_mode_host(&url) {
        let host = key(&host, tab.as_deref());
        match shows {
            Some(shows) => {
                all.insert(host, Value::Bool(shows));
            }
            None => {
                all.remove(&host);
            }
        }
    }
    Value::Object(all).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gmail_lists_mail_and_some_sites_their_recent_pages() {
        assert_eq!(kind("https://mail.google.com/mail/u/1/#inbox".into()), Some(CoreSidebarPreviewKind::Mail));
        assert_eq!(kind("https://www.notion.so/team".into()), Some(CoreSidebarPreviewKind::RecentPages));
        assert_eq!(kind("https://linear.app/a/issue/A-1".into()), Some(CoreSidebarPreviewKind::RecentPages));
        assert_eq!(kind("https://example.com".into()), None);
    }

    #[test]
    fn outlook_mail_choices_do_not_apply_to_calendar_tabs() {
        let inbox = "https://outlook.office.com/mail/0/".to_owned();
        let calendar = "https://outlook.office.com/calendar/0/".to_owned();
        let tab = Some("work".to_owned());
        assert_eq!(kind(inbox.clone()), Some(CoreSidebarPreviewKind::Mail));
        assert_eq!(kind(calendar.clone()), None);
        let site = set(None, inbox.clone(), None, Some(true));
        let stored = set(Some(site), inbox.clone(), tab.clone(), Some(false));
        assert!(!shows(Some(stored.clone()), inbox.clone(), tab, true, true));
        assert!(shows(Some(stored.clone()), inbox, None, false, false));
        assert!(!shows(Some(stored), calendar, None, true, true));
    }

    #[test]
    fn the_switches_decide_until_the_site_chooses() {
        let notion = "https://www.notion.so/team".to_owned();
        assert!(shows(None, notion.clone(), None, false, true));
        assert!(!shows(None, notion.clone(), None, true, false));
        let stored = set(None, notion.clone(), None, Some(false));
        assert!(!shows(Some(stored.clone()), notion.clone(), None, false, true));
        // Kept under the host without www., so the other address of the site follows.
        assert!(!shows(Some(stored.clone()), "https://notion.so/x".into(), None, false, true));
        let stored = set(Some(stored), notion.clone(), None, None);
        assert!(shows(Some(stored.clone()), notion.clone(), None, false, true));
        assert_eq!(stored, "{}");
    }

    #[test]
    fn a_tab_override_is_local_to_its_site_and_tab() {
        let url = "https://mail.google.com/mail/u/0/".to_owned();
        let tab = Some("pinned-a".to_owned());
        let site = set(None, url.clone(), None, Some(true));
        let stored = set(Some(site), url.clone(), tab.clone(), Some(false));
        assert!(!shows(Some(stored.clone()), url.clone(), tab.clone(), true, true));
        assert!(shows(Some(stored.clone()), url.clone(), Some("pinned-b".into()), false, false));
        assert!(shows(Some(stored.clone()), "https://linear.app/".into(), tab.clone(), false, true));
        assert!(!shows(None, "file://mail.google.com/".into(), None, true, true));
        let stored = set(Some(stored), url.clone(), tab.clone(), None);
        assert!(shows(Some(stored), url, tab, false, false));
    }

    #[test]
    fn mail_shows_for_a_site_that_turned_it_on_with_the_switch_off() {
        let gmail = "https://mail.google.com/mail/u/0/".to_owned();
        let stored = set(None, gmail.clone(), None, Some(true));
        assert!(shows(Some(stored), gmail.clone(), None, false, false));
        assert!(!shows(None, "https://example.com".into(), None, true, true));
    }
}
