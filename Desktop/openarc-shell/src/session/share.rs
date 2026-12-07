//! A Space's or folder's pinned tree as Share Space… and Share Folder… publish it (`BrowserChromeModel.shareNodes`).

use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection};

use super::Session;

/// A pinned tab or folder about to be shared, its children in sidebar order (`BrowserShareNode`). A tab names itself
/// so the window can add its icon.
#[derive(Clone, Debug, PartialEq)]
pub enum ShareNode {
    Tab { id: String, title: String, url: String },
    Folder { title: String, icon: Option<String>, children: Vec<ShareNode> },
}

impl Session {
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
