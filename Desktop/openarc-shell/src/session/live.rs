//! Live folders: a pinned folder that lists pages a site gives, as the Mac app's `syncLiveFolder` keeps it.

use openarc_core::{
    sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection},
    sync::model::{CoreTabPlacement, CoreTabSnapshot},
};

use super::{Session, Tab, TabId, new_id, now};

/// A page a live folder lists.
#[derive(Clone, Debug, PartialEq)]
pub struct LivePage {
    pub url: String,
    pub title: String,
}

/// What GitHub's pull requests page told a live folder.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveOutcome {
    Pages(Vec<LivePage>),
    SignedOut,
    Failed,
}

/// Reads its pull requests from GitHub's page in a hidden page of the profile, since no token is involved: answers
/// `SIGNED_OUT`, the list as JSON once the page has it, or nothing yet (the Mac app's
/// `BrowserGitHubLiveFolderFetcher.expression`).
pub const GITHUB_PULLS_URL: &str = "https://github.com/pulls";
pub const GITHUB_LOGIN_URL: &str = "https://github.com/login";
pub const GITHUB_PULLS_EXPRESSION: &str = r#"(() => {
  if (location.pathname.startsWith('/login') || location.pathname.startsWith('/session')) return 'SIGNED_OUT';
  if (document.readyState !== 'complete') return '';
  const seen = new Set(), pages = [];
  for (const a of document.querySelectorAll('a[href*="/pull/"]')) {
    const url = new URL(a.href, location.href);
    if (!/^\/[^/]+\/[^/]+\/pull\/\d+$/.test(url.pathname) || seen.has(url.pathname)) continue;
    const title = a.textContent.trim();
    if (!title || /^#?\d+$/.test(title)) continue;
    seen.add(url.pathname);
    pages.push({url: url.origin + url.pathname, title});
  }
  return JSON.stringify(pages);
})()"#;

/// What the expression's answer means; `None` to ask again.
pub fn live_outcome(value: Option<&str>) -> Option<LiveOutcome> {
    let value = value.filter(|value| !value.is_empty())?;
    if value == "SIGNED_OUT" {
        return Some(LiveOutcome::SignedOut);
    }
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(value) else {
        return Some(LiveOutcome::Failed);
    };
    let pages: Option<Vec<LivePage>> = items
        .iter()
        .map(|item| {
            Some(LivePage {
                url: item.get("url")?.as_str()?.to_owned(),
                title: item.get("title")?.as_str()?.to_owned(),
            })
        })
        .collect();
    Some(pages.map_or(LiveOutcome::Failed, LiveOutcome::Pages))
}

impl Session {
    /// Makes a live folder list exactly these pages, in their order: a new one comes in unloaded, and one that left
    /// goes unless it is `shown`. Returns the tabs that went, whose pages the window closes.
    pub fn sync_live_folder(&mut self, folder_id: &str, pages: &[LivePage], shown: Option<&str>) -> Vec<TabId> {
        let Some(space) =
            self.folders.iter().find(|folder| folder.id == folder_id).map(|folder| folder.space_id.clone())
        else {
            return Vec::new();
        };
        let address = |tab: &Tab| tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.record.url_string.clone());
        let in_folder = |tab: &Tab| tab.record.pinned_folder_id.as_deref() == Some(folder_id);
        let gone: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| {
                in_folder(tab) && Some(tab.id()) != shown && !pages.iter().any(|page| page.url == address(tab))
            })
            .map(|tab| tab.id().to_owned())
            .collect();
        self.tabs.retain(|tab| !gone.contains(&tab.id().to_owned()));
        self.selection_history.retain(|tab| !gone.contains(tab));
        let mut added = false;
        for page in pages {
            if self.tabs.iter().any(|tab| in_folder(tab) && address(tab) == page.url) {
                continue;
            }
            let record = CoreTabSnapshot {
                id: Some(new_id()),
                url_string: page.url.clone(),
                pinned_url_string: Some(page.url.clone()),
                user_title_override: None,
                placement: CoreTabPlacement::SpacePinned,
                space_id: Some(space.clone()),
                pinned_folder_id: Some(folder_id.to_owned()),
                pinned_sibling_rank: None,
                last_activity_timestamp: Some(now().floor()),
                page_title: Some(page.title.clone()),
                system_image_name: None,
            };
            self.tabs.push(Tab { record, loading: false, can_go_back: false, can_go_forward: false });
            added = true;
        }
        if added || !gone.is_empty() {
            // The pages' order; a tab that left but is shown stays last until it is let go.
            let mut order: Vec<TabId> = pages
                .iter()
                .filter_map(|page| {
                    self.tabs
                        .iter()
                        .find(|tab| in_folder(tab) && address(tab) == page.url)
                        .map(|tab| tab.id().to_owned())
                })
                .collect();
            order.extend(
                self.tabs
                    .iter()
                    .filter(|tab| in_folder(tab))
                    .map(|tab| tab.id().to_owned())
                    .filter(|id| !pages.iter().any(|page| self.tab(id).is_some_and(|tab| address(tab) == page.url))),
            );
            let tree = self.tree();
            tree.set_items(
                CoreSidebarContainer {
                    section: CoreSidebarSection::SpacePinned,
                    space_id: Some(space),
                    folder_id: Some(folder_id.to_owned()),
                },
                order.into_iter().map(|id| CoreSidebarItem::Tab { id }).collect(),
            );
            let ranked = tree.assign_pinned_ranks(self.layout().tabs, false);
            for planned in ranked {
                if let Some(tab) = self.tab_mut(&planned.id) {
                    tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
                }
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::sample, LiveOutcome, LivePage, live_outcome};

    #[test]
    fn the_answer_reads_as_pages_signed_out_or_not_yet() {
        assert_eq!(live_outcome(None), None);
        assert_eq!(live_outcome(Some("")), None);
        assert_eq!(live_outcome(Some("SIGNED_OUT")), Some(LiveOutcome::SignedOut));
        assert_eq!(live_outcome(Some("{")), Some(LiveOutcome::Failed));
        assert_eq!(
            live_outcome(Some(r#"[{"url":"https://github.com/o/r/pull/1","title":"Fix"}]"#)),
            Some(LiveOutcome::Pages(vec![LivePage {
                url: "https://github.com/o/r/pull/1".into(),
                title: "Fix".into()
            }]))
        );
    }

    fn page(name: &str) -> LivePage {
        LivePage { url: format!("https://github.com/o/r/pull/{name}"), title: format!("PR {name}") }
    }

    #[test]
    fn a_live_folder_lists_exactly_its_pages() {
        let mut session = sample();
        let folder = session.create_empty_folder("work");
        assert!(session.sync_live_folder(&folder, &[page("1"), page("2")], None).is_empty());
        let titles = |session: &super::Session| -> Vec<String> {
            session
                .folder_tabs(&folder)
                .iter()
                .filter_map(|id| session.tab(id))
                .map(|tab| tab.display_title())
                .collect()
        };
        assert_eq!(titles(&session), ["PR 1", "PR 2"]);
        // One left, one came; a shown one that left stays until let go.
        let first = session.folder_tabs(&folder)[0].clone();
        let gone = session.sync_live_folder(&folder, &[page("2"), page("3")], Some(&first));
        assert!(gone.is_empty());
        assert_eq!(titles(&session), ["PR 2", "PR 3", "PR 1"]);
        let gone = session.sync_live_folder(&folder, &[page("2"), page("3")], None);
        assert_eq!(gone, vec![first]);
        assert_eq!(titles(&session), ["PR 2", "PR 3"]);
    }
}
