//! Tab takes the command bar into a site search. Only the explicit submission opens the site's results.
use openarc_core::site_search::{self, CoreSiteSearch};

use super::{MAXIMUM_VISIBLE_SUGGESTIONS, OpenKind, Suggestion};

pub(super) struct SiteSearch {
    searches: Vec<CoreSiteSearch>,
    active: Option<(usize, String)>,
}

impl SiteSearch {
    pub(super) fn new(searches: Vec<CoreSiteSearch>) -> Self {
        Self { searches, active: None }
    }

    fn matching_index(&self, query: &str) -> Option<usize> {
        if self.active.is_some() {
            return None;
        }
        site_search::matching(query, &self.searches)
    }

    pub(super) fn candidate(&self, query: &str) -> Option<&CoreSiteSearch> {
        self.searches.get(self.matching_index(query)?)
    }

    pub(super) fn active(&self) -> Option<&CoreSiteSearch> {
        self.searches.get(self.active.as_ref()?.0)
    }

    pub(super) fn begin(&mut self, typed: String) -> bool {
        let Some(index) = self.matching_index(&typed) else { return false };
        self.active = Some((index, typed));
        true
    }

    /// Backspace in an empty field restores the exact trigger. Escape clears it and leaves the bar open.
    pub(super) fn end(&mut self, restore: bool) -> Option<String> {
        let (_, trigger) = self.active.take()?;
        Some(if restore { trigger } else { String::new() })
    }

    /// Some, even with no rows, suppresses the ordinary suggestions, including the search engine's.
    pub(super) fn rows(
        &self,
        query: &str,
        allow_history: bool,
        recent: impl FnOnce(String, u32) -> Vec<(String, String)>,
    ) -> Option<Vec<Suggestion>> {
        let site = self.active()?;
        let query = query.trim();
        let row = |title, url| Suggestion::Open { url, title, kind: OpenKind::Search, detail: None };
        let mut rows = Vec::new();
        if !query.is_empty() {
            if let Some(url) = site_search::search_url(&site.url_template, query) {
                rows.push(row(query.to_owned(), url));
            }
        } else if allow_history && let Some(prefix) = site_search::results_prefix(&site.url_template) {
            for (title, url) in recent(prefix, MAXIMUM_VISIBLE_SUGGESTIONS as u32) {
                rows.push(row(site_search::results_title(&title, &site.name, &site.keyword), url));
            }
        }
        Some(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_history(_: String, _: u32) -> Vec<(String, String)> {
        panic!("a private window or a nonempty site query read browsing history")
    }

    #[test]
    fn tab_accepts_the_offered_site_and_cannot_nest_scopes() {
        let mut state = SiteSearch::new(site_search::defaults());
        assert!(!state.begin("d".into()));
        assert_eq!(state.candidate("dr").unwrap().name, "Dropbox");
        assert!(state.rows("dr", true, no_history).is_none());
        assert!(state.begin("Dr".into()));
        assert_eq!(state.active().unwrap().name, "Dropbox");
        assert!(state.candidate("git").is_none());
        assert!(!state.begin("git".into()));
        assert_eq!(state.end(true).as_deref(), Some("Dr"));
        assert!(state.begin("git".into()));
        assert_eq!(state.end(false).as_deref(), Some(""));
        assert!(state.end(false).is_none());
    }

    #[test]
    fn scoped_input_uses_the_saved_template_and_reads_no_unrelated_history() {
        let mut state = SiteSearch::new(vec![CoreSiteSearch {
            id: "local".into(),
            name: "Docs".into(),
            keyword: "@d".into(),
            url_template: "http://localhost/find?q=%s".into(),
            color_hex: None,
        }]);
        assert!(state.begin("@d".into()));
        assert_eq!(state.rows("", false, no_history), Some(vec![]));
        for allow_history in [true, false] {
            let rows = state.rows("  a & b  ", allow_history, no_history).unwrap();
            assert_eq!(
                rows,
                [Suggestion::Open {
                    title: "a & b".into(),
                    url: "http://localhost/find?q=a+%26+b".into(),
                    kind: OpenKind::Search,
                    detail: None,
                }]
            );
            let profile = allow_history.then_some(crate::profiles::WINDOW_PROFILE);
            assert_eq!(super::super::page_icon_url(&rows[0], profile), None);
        }
        let rows = state
            .rows("", true, |prefix, limit| {
                assert_eq!(prefix, "http://localhost/find?q=");
                assert_eq!(limit, 5);
                vec![("Recent - Docs".into(), format!("{prefix}recent"))]
            })
            .unwrap();
        assert!(
            matches!(&rows[..], [Suggestion::Open { title, url, kind: OpenKind::Search, .. }] if title == "Recent" && url.ends_with("=recent"))
        );
    }
}
