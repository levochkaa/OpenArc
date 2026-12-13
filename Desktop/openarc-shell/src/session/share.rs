//! A Space's or folder's pinned tree as Share Space… and Share Folder… publish it (`BrowserChromeModel.shareNodes`).

use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection};

use openarc_core::share::{CoreShareSplitTab, CoreSharedSplit, import_split, split_snapshot};

use super::{Session, new_id};

/// A pinned tab or folder about to be shared, its children in sidebar order (`BrowserShareNode`). A tab names itself
/// so the window can add its icon.
#[derive(Clone, Debug, PartialEq)]
pub enum ShareNode {
    Tab { id: String, title: String, url: String },
    Folder { title: String, icon: Option<String>, children: Vec<ShareNode> },
}

impl Session {
    /// A sidebar row can be shared without selecting it or loading any of its pages.
    pub(crate) fn shared_split(&self, id: &str, fallback: String) -> Option<CoreSharedSplit> {
        if !self.allow_opening_hooks {
            return None;
        }
        let group = self.split_groups.as_ref()?.iter().find(|group| group.id == id)?;
        let tabs = group
            .tab_ids
            .iter()
            .map(|id| {
                let tab = self.tab(id)?;
                if tab.space_id() != self.selected_space().id {
                    return None;
                }
                Some(CoreShareSplitTab { id: id.clone(), url: tab.url().to_owned(), title: Some(tab.display_title()) })
            })
            .collect::<Option<Vec<_>>>()?;
        split_snapshot(group.clone(), tabs, fallback)
    }

    /// Validate and preflight all hooks before adding the first tab. A rewritten address
    /// is not one the person confirmed. Equal addresses still get separate identities.
    pub(crate) fn add_shared_split(&mut self, split: CoreSharedSplit) -> bool {
        if !self.allow_opening_hooks {
            return false;
        }
        let ids = split.panes.iter().map(|_| new_id()).collect();
        let Some(group) = import_split(split.clone(), new_id(), ids) else { return false };
        let Some(focused) = group.focused_tab_id.clone() else { return false };
        if group.tab_ids.iter().any(|id| self.tab(id).is_some()) || self.split_anchor(&group.id).is_some() {
            return false;
        }
        // Even a redirect to the same text is a plugin decision, not an unmodified opening.
        for pane in &split.panes {
            if !matches!(self.opening_decision(&pane.url), Some(super::TabOpening::Open) | None) {
                return false;
            }
        }
        for (id, pane) in group.tab_ids.iter().zip(split.panes) {
            self.creating(super::undo::NEW_TAB, |session| {
                let tab = session.open_page_tab_with_id(id.clone(), &pane.url, true);
                if let Some(added) = session.tab_mut(&tab) {
                    added.record.page_title = pane.title;
                }
                Some(tab)
            });
        }
        self.split_groups.get_or_insert_default().push(group);
        self.select_tab(&focused);
        true
    }

    /// The pinned rows of `space_id`, or of its folder `folder_id`, with their folders' rows inside.
    pub fn share_nodes(&self, space_id: &str, folder_id: Option<&str>) -> Vec<ShareNode> {
        let tree = self.tree();
        let mut visited = std::collections::HashSet::new();
        let container = |folder: Option<&str>| CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.to_owned()),
            folder_id: folder.map(str::to_owned),
        };
        fn nodes(
            session: &Session,
            items: Vec<CoreSidebarItem>,
            container: &dyn Fn(Option<&str>) -> CoreSidebarContainer,
            tree: &openarc_core::sidebar::CoreSidebarTree,
            visited: &mut std::collections::HashSet<String>,
        ) -> Vec<ShareNode> {
            items
                .into_iter()
                .filter_map(|item| match item {
                    CoreSidebarItem::Tab { id } => {
                        let tab = session.tab(&id)?;
                        Some(ShareNode::Tab { title: tab.display_title(), url: tab.url().to_owned(), id })
                    }
                    CoreSidebarItem::Folder { id } => {
                        if !visited.insert(id.clone()) {
                            return None;
                        }
                        let folder = session.folders.iter().find(|folder| folder.id == id)?;
                        let children = nodes(session, tree.items(container(Some(&id))), container, tree, visited);
                        Some(ShareNode::Folder {
                            title: folder.title.clone(),
                            icon: folder.system_image_name.clone(),
                            children,
                        })
                    }
                })
                .collect()
        }
        nodes(self, tree.items(container(folder_id)), &container, &tree, &mut visited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_split_is_shared_in_pane_order_and_opens_with_fresh_ids() {
        use openarc_core::sync::model::CoreTabSplitOrientation::Vertical;
        let mut source = crate::session::tests::sample();
        source.open_in_split("c", "b").unwrap();
        let id = source.split_group_of("b").unwrap().id;
        source.set_split_title(&id, Some("Reading"));
        source.set_split_orientation(&id, Vertical);
        source.set_split_fractions(&id, vec![0.4, 0.6]);
        source.set_title("b", "Second");
        assert!(source.move_split_pane("c", 0));
        let other = source.open_tab("https://unrelated.example/");
        let split = source.shared_split(&id, "Fallback".into()).unwrap();
        assert_eq!(source.shown_tab().unwrap().id(), other);
        assert_eq!(split.panes.len(), 2);
        assert_eq!(split.panes[0].url, "https://c.example/");
        assert_eq!(split.panes[1].title.as_deref(), Some("Second"));
        assert_eq!(split.focused_index, 0);
        let mut dest = Session::new(None);
        assert!(dest.add_shared_split(split.clone()));
        let selected = dest.shown_tab().unwrap();
        let group = dest.split_group_of(selected.id()).unwrap();
        assert_ne!(group.id, id);
        assert_eq!(group.title.as_deref(), Some("Reading"));
        assert_eq!(group.orientation, Vertical);
        assert_eq!(group.fractions, Some(vec![0.6, 0.4]));
        assert_eq!(group.tab_ids[0], selected.id());
        assert!(group.tab_ids.iter().all(|id| source.tab(id).is_none()));
        assert_eq!(dest.shared_split(&group.id, "Other".into()), Some(split.clone()));
        source.select_space("home");
        assert!(source.shared_split(&id, "Fallback".into()).is_none());
        assert!(!Session::new_incognito().add_shared_split(split));
    }

    #[test]
    fn a_late_rejection_or_redirect_opens_no_part_of_a_shared_split() {
        use crate::session::{TabOpening, set_tab_opening_hook};
        let mut session = crate::session::tests::sample();
        session.open_in_split("c", "b").unwrap();
        let id = session.split_group_of("b").unwrap().id;
        let mut split = session.shared_split(&id, "Pair".into()).unwrap();
        let initial = session.shown_tab().unwrap().id().to_owned();
        let size = session.tabs().len();
        for redirect in [false, true] {
            set_tab_opening_hook(Some(Box::new(move |url| {
                if url != "https://c.example/" {
                    TabOpening::Open
                } else if redirect {
                    TabOpening::Redirect("https://other.example/".to_owned())
                } else {
                    TabOpening::Cancel
                }
            })));
            let added = session.add_shared_split(split.clone());
            set_tab_opening_hook(None);
            assert!(!added);
            assert_eq!(session.tabs().len(), size);
            assert_eq!(session.shown_tab().unwrap().id(), initial);
        }
        split.panes[1].url = "file:///private".into();
        assert!(!session.add_shared_split(split));
        assert_eq!(session.tabs().len(), size);
        session.tab_mut("c").unwrap().record.url_string = "openarc://settings".into();
        assert!(session.shared_split(&id, "Pair".into()).is_none());
    }

    #[test]
    fn a_space_shares_its_pinned_rows_with_their_folders_inside() {
        let mut session = crate::session::tests::sample();
        let space = session.selected_space().id.clone();
        let first = session.open_pinned_tab_last("https://a.example/");
        let second = session.open_pinned_tab_last("https://b.example/");
        let folder = session.create_folder(&[second.clone()]).expect("a folder");
        let nodes = session.share_nodes(&space, None);
        let urls = |nodes: &[ShareNode]| -> Vec<String> {
            nodes
                .iter()
                .filter_map(|node| match node {
                    ShareNode::Tab { url, .. } => Some(url.clone()),
                    ShareNode::Folder { .. } => None,
                })
                .collect()
        };
        assert!(urls(&nodes).contains(&"https://a.example/".to_owned()));
        let inside = nodes.iter().find_map(|node| match node {
            ShareNode::Folder { children, .. } => Some(children.clone()),
            ShareNode::Tab { .. } => None,
        });
        assert_eq!(urls(&inside.expect("the folder")), vec!["https://b.example/".to_owned()]);
        assert_eq!(urls(&session.share_nodes(&space, Some(&folder))), vec!["https://b.example/".to_owned()]);
        assert!(session.tab(&first).is_some());
    }
}
