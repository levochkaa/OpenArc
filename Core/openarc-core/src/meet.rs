//! Google Meet links from other apps (a calendar's Join, a chat's link) open in the current Space rather than as
//! links from elsewhere usually do: in the Space's tab of the same meeting when one is open, else in its Meet tab that
//! is in no call, else as a new tab of the Space. A link rule that matches the link still wins. Every interface asks
//! here when a link comes from another app.
//!
//! While a tab is shared in a call, the other tabs' rows offer to share themselves instead
//! ([`offers_share_tab_instead`]).

use crate::web::components::UrlComponents;

/// Meet's host.
const MEET_HOST: &str = "meet.google.com";

/// Where a Meet link goes in the current Space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreMeetLinkTarget {
    /// The tab at this index (of the tabs given) is the same meeting: it is selected as it is.
    Select { index: u32 },
    /// The tab at this index is a Meet page in no call: the link loads there and the tab is selected.
    Load { index: u32 },
    /// A new tab of the current Space.
    NewTab,
}

/// A tab of the current Space, as the router reads it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreMeetTab {
    pub url: String,
    /// The page records the camera or microphone, or shares a screen: it is in a call.
    pub in_call: bool,
}

fn meet_path(url: &str) -> Option<String> {
    let components = UrlComponents::parse(url)?;
    let scheme = components.scheme()?.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = components.url_host()?.to_ascii_lowercase();
    (host.trim_end_matches('.') == MEET_HOST).then(|| components.percent_encoded_path())
}

/// Whether the address is a Meet page: its home page, a meeting, `meet.google.com/new`.
#[uniffi::export(name = "core_is_meet_link")]
pub fn is_meet_link(url: String) -> bool {
    meet_path(&url).is_some()
}

/// A meeting's code from its link (`https://meet.google.com/abc-defg-hij?authuser=1` gives `abc-defg-hij`), or
/// none for Meet's other pages and other sites.
#[uniffi::export(name = "core_meet_code")]
pub fn meet_code(url: String) -> Option<String> {
    let path = meet_path(&url)?;
    let first = path.trim_start_matches('/').split('/').next()?.to_ascii_lowercase();
    let parts: Vec<&str> = first.split('-').collect();
    let shaped = parts.len() == 3
        && [3, 4, 3]
            .iter()
            .zip(&parts)
            .all(|(length, part)| part.len() == *length && part.bytes().all(|byte| byte.is_ascii_lowercase()));
    shaped.then_some(first)
}

/// Where a Meet link from another app opens among the current Space's tabs, or none when it is no Meet link and opens
/// as usual.
#[uniffi::export(name = "core_meet_link_target")]
pub fn meet_link_target(url: String, tabs: Vec<CoreMeetTab>) -> Option<CoreMeetLinkTarget> {
    if !is_meet_link(url.clone()) {
        return None;
    }
    if let Some(code) = meet_code(url) {
        if let Some(index) = tabs.iter().position(|tab| meet_code(tab.url.clone()).as_deref() == Some(code.as_str())) {
            return Some(CoreMeetLinkTarget::Select { index: index as u32 });
        }
    }
    if let Some(index) = tabs.iter().position(|tab| !tab.in_call && is_meet_link(tab.url.clone())) {
        return Some(CoreMeetLinkTarget::Load { index: index as u32 });
    }
    Some(CoreMeetLinkTarget::NewTab)
}

/// While a tab is shared, whether another tab's row offers Share This Tab Instead: every tab but the shared one and
/// the one sharing it, and only pages a tab capture can take (web pages and files, not the browser's own).
#[uniffi::export(name = "core_offers_share_tab_instead")]
pub fn offers_share_tab_instead(candidate_url: String, candidate_is_shared: bool, candidate_is_capturer: bool) -> bool {
    if candidate_is_shared || candidate_is_capturer {
        return false;
    }
    let Some(components) = UrlComponents::parse(&candidate_url) else { return false };
    matches!(components.scheme().map(|scheme| scheme.to_ascii_lowercase()).as_deref(), Some("http" | "https" | "file"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str, in_call: bool) -> CoreMeetTab {
        CoreMeetTab { url: url.into(), in_call }
    }

    #[test]
    fn reads_meeting_codes() {
        assert_eq!(meet_code("https://meet.google.com/abc-defg-hij".into()).as_deref(), Some("abc-defg-hij"));
        assert_eq!(
            meet_code("https://MEET.google.com/ABC-defg-hij?authuser=1".into()).as_deref(),
            Some("abc-defg-hij")
        );
        assert_eq!(meet_code("https://meet.google.com/abc-defg-hij/".into()).as_deref(), Some("abc-defg-hij"));
        assert_eq!(meet_code("https://meet.google.com/".into()), None);
        assert_eq!(meet_code("https://meet.google.com/new".into()), None);
        assert_eq!(meet_code("https://meet.google.com/ab-defg-hij".into()), None);
        assert_eq!(meet_code("https://example.com/abc-defg-hij".into()), None);
        assert_eq!(meet_code("ftp://meet.google.com/abc-defg-hij".into()), None);
        assert!(is_meet_link("https://meet.google.com/landing".into()));
        assert!(!is_meet_link("https://meet.google.com.example.com/abc-defg-hij".into()));
        assert!(!is_meet_link("https://google.com/meet".into()));
    }

    #[test]
    fn a_link_selects_its_meeting_then_reuses_a_free_meet_tab_then_opens_a_tab() {
        let link = "https://meet.google.com/abc-defg-hij?authuser=0".to_owned();
        let tabs = vec![
            tab("https://example.com/", false),
            tab("https://meet.google.com/xyz-abcd-efg", true),
            tab("https://meet.google.com/", false),
            tab("https://meet.google.com/abc-defg-hij", true),
        ];
        assert_eq!(meet_link_target(link.clone(), tabs.clone()), Some(CoreMeetLinkTarget::Select { index: 3 }));
        assert_eq!(
            meet_link_target("https://meet.google.com/new".into(), tabs.clone()),
            Some(CoreMeetLinkTarget::Load { index: 2 })
        );
        let busy = vec![tab("https://meet.google.com/xyz-abcd-efg", true), tab("https://example.com/", false)];
        assert_eq!(meet_link_target(link.clone(), busy), Some(CoreMeetLinkTarget::NewTab));
        assert_eq!(meet_link_target(link, vec![]), Some(CoreMeetLinkTarget::NewTab));
        assert_eq!(meet_link_target("https://example.com/".into(), tabs), None);
    }

    #[test]
    fn share_this_tab_instead_shows_on_other_web_pages() {
        assert!(offers_share_tab_instead("https://example.com/".into(), false, false));
        assert!(offers_share_tab_instead("file:///tmp/a.html".into(), false, false));
        assert!(!offers_share_tab_instead("https://example.com/".into(), true, false));
        assert!(!offers_share_tab_instead("https://meet.google.com/abc-defg-hij".into(), false, true));
        assert!(!offers_share_tab_instead("openarc://settings".into(), false, false));
        assert!(!offers_share_tab_instead("about:blank".into(), false, false));
    }
}
