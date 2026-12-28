//! Another browser's Spaces, pinned tabs, folders and Favorites joining the session, as the Mac app's
//! `BrowserChromeModel.importSidebar` adds them: each Space after the window's own, its tabs dormant until first
//! shown, the selected Space and tab left as they are.

use openarc_core::{
    import::sidebar::{CoreImportedSidebar, CoreImportedSidebarNode},
    pinned_url::{comparable_pinned_url, normalized_pinned_url},
    sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection},
    sync::model::{CoreFolderSnapshot, CoreSpaceSnapshot, CoreTabPlacement, CoreTabSnapshot, DEFAULT_SPACE_ICON},
    tab_selection::trimmed_title,
};

use super::{Session, Tab, new_id, now};

/// The most Favorites a window keeps (`BrowserChromeModel.appTabCapacity`).
pub const FAVORITE_CAPACITY: usize = 8;
/// A folder's title when its browser gives none (`browser.pinned_tab_folder.default_title`).
const UNTITLED_FOLDER: &str = "Untitled";

/// Which of the source browser's profiles an import takes, by folder name (`Default`, `Profile 2`), as
/// `BrowserSidebarProfileChoice`: a Space on a skipped profile stays behind; one on a profile in `targets` goes to
/// that OpenArc profile; any other to the window's.
#[derive(Clone, Debug, Default)]
pub struct ProfileChoice {
    pub skipped: Vec<String>,
    pub targets: std::collections::HashMap<String, String>,
    /// The chosen source profile for this window. Direct sidebar imports have no profile picker.
    pub main: Option<String>,
}

impl ProfileChoice {
    pub fn includes(&self, folder: &str) -> bool {
        !self.skipped.iter().any(|skipped| skipped == folder)
            && (self.main.as_deref().is_none_or(|main| main == folder) || self.targets.contains_key(folder))
    }
}

/// What an import added (`BrowserSidebarImportResult`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SidebarImportCounts {
    pub spaces: usize,
    pub pinned_tabs: usize,
    pub folders: usize,
    pub favorites: usize,
}

impl SidebarImportCounts {
    pub fn is_empty(&self) -> bool {
        self.spaces == 0 && self.favorites == 0
    }
}

impl Session {
    /// Adds `sidebar`'s Spaces with their pinned tabs and folders, and its Favorites up to the window's capacity.
    /// A Space `profiles` skips stays behind, and so does one imported before: the same title with the same pinned
    /// pages. `icon_exists` tells whether the shell can draw an icon name.
    pub fn import_sidebar(
        &mut self,
        sidebar: &CoreImportedSidebar,
        profiles: &ProfileChoice,
        icon_exists: &dyn Fn(&str) -> bool,
    ) -> SidebarImportCounts {
        let mut counts = SidebarImportCounts::default();
        let at = now();
        let existing: Vec<_> = self
            .spaces
            .iter()
            .map(|space| {
                let urls: Vec<String> = self
                    .tabs
                    .iter()
                    .filter(|tab| tab.space_id() == space.id && tab.record.placement == CoreTabPlacement::SpacePinned)
                    .map(|tab| comparable(tab.record.pinned_url_string.as_deref().unwrap_or(tab.url())))
                    .collect();
                (space.title.clone(), space.profile_directory.clone(), urls)
            })
            .collect();
        for imported in &sidebar.spaces {
            let profile = imported.profile_directory.as_deref().unwrap_or("Default");
            if !profiles.includes(profile) {
                continue;
            }
            let target = profiles.targets.get(profile).filter(|target| *target != &self.window_profile);
            let title = trimmed_title(imported.title.clone());
            let urls: Vec<String> = imported
                .pinned
                .iter()
                .flat_map(CoreImportedSidebarNode::tabs)
                .filter_map(|node| match node {
                    CoreImportedSidebarNode::Tab { url_string, .. } => Some(comparable(&url_string)),
                    CoreImportedSidebarNode::Folder { .. } => None,
                })
                .collect();
            if let Some(title) = &title
                && existing.iter().any(|(existing, directory, known)| {
                    existing == title && directory.as_ref() == target && urls.iter().all(|url| known.contains(url))
                })
            {
                continue;
            }
            let space_id = new_id();
            let icon = imported
                .icon
                .as_deref()
                .filter(|icon| icon_exists(icon))
                .map_or_else(|| DEFAULT_SPACE_ICON.to_owned(), str::to_owned);
            self.spaces.push(CoreSpaceSnapshot {
                id: space_id.clone(),
                title: title.unwrap_or_else(|| format!("Space {}", self.spaces.len() + 1)),
                system_image_name: icon,
                is_pinned_section_collapsed: false,
                selected_tab_index: None,
                color_name: None,
                profile_directory: target.cloned(),
            });
            if let Some(theme) = imported.theme.clone().and_then(openarc_core::space_theme::imported) {
                self.set_space_theme(&space_id, &theme);
            }
            let mut planned = Vec::new();
            let roots =
                self.add_dormant_nodes(&imported.pinned, &space_id, None, at, icon_exists, &mut planned, &mut counts);
            planned.push((container(&space_id, None), roots));
            let tree = self.tree();
            for (container, items) in planned {
                tree.set_items(container, items);
            }
            self.apply_ranks(&tree);
            counts.spaces += 1;
        }
        if profiles.skipped.iter().any(|folder| folder == "Default") {
            return counts;
        }
        let favorite_space = self.selected_space.clone();
        let mut known: Vec<String> =
            self.tabs.iter().filter(|tab| tab.is_favorite()).map(|tab| comparable(tab.url())).collect();
        for node in &sidebar.favorites {
            if known.len() >= FAVORITE_CAPACITY {
                break;
            }
            let CoreImportedSidebarNode::Tab { url_string, .. } = node else { continue };
            let url = comparable(url_string);
            if known.contains(&url) {
                continue;
            }
            known.push(url);
            let tab = dormant_tab(node, &favorite_space, None, CoreTabPlacement::App, at);
            let index = self.tabs.iter().rposition(Tab::is_favorite).map_or(0, |index| index + 1);
            self.unloaded.insert(tab.id().to_owned());
            self.tabs.insert(index, tab);
            counts.favorites += 1;
        }
        counts
    }

    pub fn available_favorites(&self) -> usize {
        FAVORITE_CAPACITY.saturating_sub(self.tabs.iter().filter(|tab| tab.is_favorite()).count())
    }

    /// The welcome's suggested sites (title, address) after an import: `favorites` as Favorites up to the window's
    /// capacity and `pinned` as pinned tabs after the selected Space's, each dormant until first shown and none twice.
    /// Returns how many of each it added.
    pub fn add_suggested_sites(
        &mut self,
        favorites: &[(String, String)],
        pinned: &[(String, String)],
    ) -> (usize, usize) {
        let node = |(title, url): &(String, String)| CoreImportedSidebarNode::Tab {
            title: None,
            saved_title: Some(title.clone()),
            url_string: url.clone(),
        };
        let at = now();
        let space = self.selected_space.clone();
        let mut known = self.kept_urls();
        let available = self.available_favorites();
        let mut added_favorites = 0;
        for site in favorites {
            let url = comparable(&site.1);
            if added_favorites >= available || !known.insert(url) {
                continue;
            }
            let tab = dormant_tab(&node(site), &space, None, CoreTabPlacement::App, at);
            let index = self.tabs.iter().rposition(Tab::is_favorite).map_or(0, |index| index + 1);
            self.unloaded.insert(tab.id().to_owned());
            self.tabs.insert(index, tab);
            added_favorites += 1;
        }
        let nodes: Vec<_> = pinned.iter().map(node).collect();
        (added_favorites, self.add_pinned_rows(&nodes, &|_| false).pinned_tabs)
    }

    /// The addresses the window has as Favorites or pinned tabs, in the form they are compared in.
    fn kept_urls(&self) -> std::collections::HashSet<String> {
        self.tabs
            .iter()
            .filter(|tab| tab.is_favorite() || tab.is_pinned())
            .map(|tab| comparable(tab.record.pinned_url_string.as_deref().unwrap_or(tab.url())))
            .collect()
    }

    /// Pinned tabs and folders after the selected Space's own, without the pages the window keeps already.
    pub fn add_pinned_rows(
        &mut self,
        nodes: &[CoreImportedSidebarNode],
        icon_exists: &dyn Fn(&str) -> bool,
    ) -> SidebarImportCounts {
        let mut counts = SidebarImportCounts::default();
        let nodes = unknown_nodes(nodes, &mut self.kept_urls());
        if nodes.is_empty() {
            return counts;
        }
        let space = self.selected_space.clone();
        let mut planned = Vec::new();
        let added = self.add_dormant_nodes(&nodes, &space, None, now(), icon_exists, &mut planned, &mut counts);
        let root = container(&space, None);
        let tree = self.tree();
        let mut items = tree.items(root.clone());
        items.retain(|item| !added.contains(item));
        items.extend(added);
        planned.push((root, items));
        for (container, items) in planned {
            tree.set_items(container, items);
        }
        self.apply_ranks(&tree);
        counts
    }

    /// A folder from another browser or a shared link, at the top of `space_id`'s pinned rows with its tabs dormant
    /// (`BrowserChromeModel.addImportedFolder`). Returns the folder's ID; `None` for a tab or a Space not here.
    pub fn add_imported_folder(
        &mut self,
        node: &CoreImportedSidebarNode,
        space_id: &str,
        icon_exists: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        if !matches!(node, CoreImportedSidebarNode::Folder { .. }) || !self.spaces.iter().any(|s| s.id == space_id) {
            return None;
        }
        let mut planned = Vec::new();
        let mut counts = SidebarImportCounts::default();
        let added = self.add_dormant_nodes(
            std::slice::from_ref(node),
            space_id,
            None,
            now(),
            icon_exists,
            &mut planned,
            &mut counts,
        );
        let Some(CoreSidebarItem::Folder { id }) = added.first().cloned() else { return None };
        let root = container(space_id, None);
        let mut items = added.clone();
        items.extend(self.tree().items(root.clone()).into_iter().filter(|item| !added.contains(item)));
        // The Space's top rows are ranked anew in their new order: kept ranks would leave the folder below them.
        for item in &items {
            match item {
                CoreSidebarItem::Tab { id } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id() == id) {
                        tab.record.pinned_sibling_rank = None;
                    }
                }
                CoreSidebarItem::Folder { id } => {
                    if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == *id) {
                        folder.pinned_sibling_rank = None;
                    }
                }
            }
        }
        let tree = self.tree();
        planned.push((root, items));
        for (container, items) in planned {
            tree.set_items(container, items);
        }
        self.apply_ranks(&tree);
        Some(id)
    }

    /// A Space for an imported profile no imported Space went to, so its sign-ins have pages to use them, titled
    /// with the profile's name; `false` when a Space already uses the profile.
    pub fn add_profile_space(&mut self, title: &str, profile: &str) -> bool {
        if self.spaces.iter().any(|space| space.profile_directory.as_deref().unwrap_or(&self.window_profile) == profile)
        {
            return false;
        }
        self.spaces.push(CoreSpaceSnapshot {
            id: new_id(),
            title: trimmed_title(Some(title.to_owned())).unwrap_or_else(|| format!("Space {}", self.spaces.len() + 1)),
            system_image_name: DEFAULT_SPACE_ICON.to_owned(),
            is_pinned_section_collapsed: false,
            selected_tab_index: None,
            color_name: None,
            profile_directory: (profile != self.window_profile).then(|| profile.to_owned()),
        });
        true
    }

    /// Pinned tabs and folders from an imported tree, added to the session; returns the items in order and plans
    /// each folder's own into `planned`.
    #[allow(clippy::too_many_arguments)]
    fn add_dormant_nodes(
        &mut self,
        nodes: &[CoreImportedSidebarNode],
        space_id: &str,
        folder_id: Option<&str>,
        at: f64,
        icon_exists: &dyn Fn(&str) -> bool,
        planned: &mut Vec<(CoreSidebarContainer, Vec<CoreSidebarItem>)>,
        counts: &mut SidebarImportCounts,
    ) -> Vec<CoreSidebarItem> {
        let mut items = Vec::new();
        for node in nodes {
            match node {
                CoreImportedSidebarNode::Tab { .. } => {
                    let tab = dormant_tab(node, space_id, folder_id, CoreTabPlacement::SpacePinned, at);
                    items.push(CoreSidebarItem::Tab { id: tab.id().to_owned() });
                    self.unloaded.insert(tab.id().to_owned());
                    self.tabs.push(tab);
                    counts.pinned_tabs += 1;
                }
                CoreImportedSidebarNode::Folder { title, icon, children } => {
                    let id = new_id();
                    self.folders.push(CoreFolderSnapshot {
                        id: id.clone(),
                        space_id: space_id.to_owned(),
                        parent_folder_id: folder_id.map(str::to_owned),
                        title: trimmed_title(title.clone()).unwrap_or_else(|| UNTITLED_FOLDER.to_owned()),
                        system_image_name: icon.clone().filter(|icon| !icon.starts_with("emoji:") && icon_exists(icon)),
                        is_expanded: false,
                        pinned_sibling_rank: None,
                    });
                    counts.folders += 1;
                    let inside =
                        self.add_dormant_nodes(children, space_id, Some(&id), at, icon_exists, planned, counts);
                    planned.push((container(space_id, Some(&id)), inside));
                    items.push(CoreSidebarItem::Folder { id });
                }
            }
        }
        items
    }
}

/// `nodes` without the tabs `known` has and the folders that leaves empty; takes the others into `known`.
fn unknown_nodes(
    nodes: &[CoreImportedSidebarNode],
    known: &mut std::collections::HashSet<String>,
) -> Vec<CoreImportedSidebarNode> {
    let mut result = Vec::new();
    for node in nodes {
        match node {
            CoreImportedSidebarNode::Tab { url_string, .. } => {
                if known.insert(comparable(url_string)) {
                    result.push(node.clone());
                }
            }
            CoreImportedSidebarNode::Folder { title, icon, children } => {
                let children = unknown_nodes(children, known);
                if !children.is_empty() {
                    result.push(CoreImportedSidebarNode::Folder { title: title.clone(), icon: icon.clone(), children });
                }
            }
        }
    }
    result
}

fn container(space_id: &str, folder_id: Option<&str>) -> CoreSidebarContainer {
    CoreSidebarContainer {
        section: CoreSidebarSection::SpacePinned,
        space_id: Some(space_id.to_owned()),
        folder_id: folder_id.map(str::to_owned),
    }
}

fn comparable(url: &str) -> String {
    comparable_pinned_url(normalized_pinned_url(Some(url.to_owned())).unwrap_or_else(|| url.to_owned()))
}

/// A tab that loads its page when first shown, like a pinned tab closed earlier (`dormantTab`).
fn dormant_tab(
    node: &CoreImportedSidebarNode,
    space_id: &str,
    folder_id: Option<&str>,
    placement: CoreTabPlacement,
    at: f64,
) -> Tab {
    let (title, saved_title, url) = match node {
        CoreImportedSidebarNode::Tab { title, saved_title, url_string } => (title, saved_title, url_string),
        CoreImportedSidebarNode::Folder { .. } => unreachable!("only tabs are made dormant"),
    };
    let user_title = title.as_deref().map(str::trim).filter(|title| !title.is_empty()).map(str::to_owned);
    Tab {
        record: CoreTabSnapshot {
            id: Some(new_id()),
            url_string: url.clone(),
            pinned_url_string: normalized_pinned_url(Some(url.clone())),
            user_title_override: user_title,
            placement,
            space_id: Some(space_id.to_owned()),
            pinned_folder_id: folder_id.map(str::to_owned),
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(at),
            page_title: Some(saved_title.clone().unwrap_or_default()),
            system_image_name: None,
        },
        loading: false,
        can_go_back: false,
        can_go_forward: false,
    }
}

#[cfg(test)]
mod tests {
    use openarc_core::import::sidebar::{CoreImportedSpace, CoreImportedTheme, CoreThemeColor};

    use super::*;

    fn tab(url: &str, title: Option<&str>) -> CoreImportedSidebarNode {
        CoreImportedSidebarNode::Tab {
            title: title.map(str::to_owned),
            saved_title: Some(format!("Saved {url}")),
            url_string: url.to_owned(),
        }
    }

    fn sidebar() -> CoreImportedSidebar {
        CoreImportedSidebar {
            spaces: vec![
                CoreImportedSpace {
                    title: Some(" Work ".to_owned()),
                    icon: Some("briefcase".to_owned()),
                    pinned: vec![
                        tab("https://one.example/", Some("One")),
                        CoreImportedSidebarNode::Folder {
                            title: None,
                            icon: Some("emoji:x".to_owned()),
                            children: vec![
                                tab("https://two.example/", None),
                                CoreImportedSidebarNode::Folder {
                                    title: Some("Inner".to_owned()),
                                    icon: Some("star".to_owned()),
                                    children: vec![tab("https://three.example/", None)],
                                },
                            ],
                        },
                    ],
                    theme: Some(CoreImportedTheme {
                        colors: vec![CoreThemeColor { red: 0.2, green: 0.4, blue: 0.8 }],
                        analogous: false,
                        light_backdrop: true,
                        mode: None,
                        intensity: None,
                        noise: None,
                        texture: None,
                    }),
                    profile_directory: None,
                },
                CoreImportedSpace {
                    title: Some("Other profile".to_owned()),
                    icon: None,
                    pinned: vec![tab("https://four.example/", None)],
                    theme: None,
                    profile_directory: Some("Profile 2".to_owned()),
                },
            ],
            favorites: (0..10).map(|index| tab(&format!("https://f{index}.example/"), None)).collect(),
            profile_names: Default::default(),
        }
    }

    #[test]
    fn suggested_sites_become_favorites_and_pinned_tabs_once() {
        let mut session = Session::new(None);
        let site = |name: &str| (name.to_owned(), format!("https://{name}.example.com/"));
        let favorites = [site("mail"), site("calendar")];
        let pinned = [site("news"), site("mail"), site("docs"), site("news")];
        assert_eq!(session.add_suggested_sites(&favorites, &pinned), (2, 2));
        let favorite_urls: Vec<String> = session
            .favorites()
            .iter()
            .map(|id| session.tab(id).map(|tab| tab.url().to_owned()).unwrap_or_default())
            .collect();
        assert!(favorite_urls.ends_with(&[favorites[0].1.clone(), favorites[1].1.clone()]));
        let space = session.selected_space().id.clone();
        let pinned_rows: Vec<String> = session
            .rows(&space)
            .pinned
            .iter()
            .filter_map(|row| match row {
                crate::session::SidebarRow::Tab { id, .. } => session.tab(id).map(|tab| tab.url().to_owned()),
                _ => None,
            })
            .collect();
        assert!(pinned_rows.ends_with(&[pinned[0].1.clone(), pinned[2].1.clone()]));
        assert_eq!(session.add_suggested_sites(&[site("docs")], &[]), (0, 0));
        // Asked again, nothing comes twice.
        assert_eq!(session.add_suggested_sites(&favorites, &pinned), (0, 0));
    }

    #[test]
    fn imported_pinned_rows_follow_the_spaces_own_and_come_once() {
        let mut session = Session::new(None);
        session.add_suggested_sites(&[], &[("Own".into(), "https://own.example/".into())]);
        let space = session.selected_space.clone();
        let rows = [
            tab("https://own.example/", None),
            tab("https://new.example/", Some("Mine")),
            CoreImportedSidebarNode::Folder {
                title: Some("Group".into()),
                icon: None,
                children: vec![tab("https://inside.example/", None), tab("https://new.example/", None)],
            },
            CoreImportedSidebarNode::Folder {
                title: Some("Known".into()),
                icon: None,
                children: vec![tab("https://own.example/", None)],
            },
        ];
        let counts = session.add_pinned_rows(&rows, &|_| true);
        assert_eq!((counts.pinned_tabs, counts.folders, counts.spaces), (2, 1, 0));
        let items = session.tree().items(container(&space, None));
        let folder = session.folders.last().unwrap().id.clone();
        assert_eq!(items.len(), 3);
        assert_eq!(items[2], CoreSidebarItem::Folder { id: folder.clone() });
        let CoreSidebarItem::Tab { id } = &items[1] else { panic!("the tab comes before the folder") };
        assert_eq!(session.tab(id).unwrap().record.user_title_override.as_deref(), Some("Mine"));
        assert_eq!(session.tree().items(container(&space, Some(&folder))).len(), 1);
        assert_eq!(session.add_pinned_rows(&rows, &|_| true), SidebarImportCounts::default());
    }

    #[test]
    fn an_imported_sidebar_adds_its_spaces_folders_and_favorites_without_moving_the_selection() {
        let mut session = Session::new(None);
        let selected = session.selected_space().id.clone();
        let skip = ProfileChoice { skipped: vec!["Profile 2".to_owned()], ..Default::default() };
        let counts = session.import_sidebar(&sidebar(), &skip, &|name| name != "emoji:x");
        assert_eq!(counts, SidebarImportCounts { spaces: 1, pinned_tabs: 3, folders: 2, favorites: 8 });
        assert_eq!(session.selected_space().id, selected);
        let work = session.spaces.last().unwrap().clone();
        assert_eq!(work.title, "Work");
        assert_eq!(work.system_image_name, "briefcase");
        let restored = openarc_core::space_theme::from_stored(work.color_name.clone().unwrap()).unwrap();
        assert!(restored.light_backdrop);
        let rows = session.rows(&work.id);
        // The tab, then the folder: folders come in closed.
        assert_eq!(rows.pinned.len(), 2);
        let SidebarRow::Tab { id, .. } = &rows.pinned[0] else { panic!("a tab first") };
        let first = session.tab(id).unwrap();
        assert_eq!(first.record.user_title_override.as_deref(), Some("One"));
        assert_eq!(first.record.pinned_url_string.as_deref(), Some("https://one.example/"));
        let outer = session.folders.iter().find(|folder| folder.parent_folder_id.is_none()).unwrap();
        assert_eq!(outer.title, "Untitled");
        assert_eq!(outer.system_image_name, None);
        let inner = session.folders.iter().find(|folder| folder.parent_folder_id.is_some()).unwrap();
        assert_eq!((inner.title.as_str(), inner.system_image_name.as_deref()), ("Inner", Some("star")));
        assert_eq!(session.folder_tabs(&inner.id).len(), 1);
        assert_eq!(session.favorites().len(), FAVORITE_CAPACITY);

        // The same import again finds everything already there.
        let again = session.import_sidebar(&sidebar(), &skip, &|_| true);
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn a_space_on_another_profile_goes_to_its_target_and_a_profile_without_one_gets_a_space() {
        let mut session = Session::new(None);
        let choice = ProfileChoice {
            main: Some("Default".into()),
            skipped: Vec::new(),
            targets: [("Profile 2".to_owned(), "Profile 1".to_owned())].into_iter().collect(),
        };
        let counts = session.import_sidebar(&sidebar(), &choice, &|_| true);
        assert_eq!(counts.spaces, 2);
        let other = session.spaces.iter().find(|space| space.title == "Other profile").unwrap();
        assert_eq!(other.profile_directory.as_deref(), Some("Profile 1"));
        assert_eq!(session.spaces.iter().find(|space| space.title == "Work").unwrap().profile_directory, None);
        assert!(!session.add_profile_space("Personal", "Profile 1"));
        assert!(session.add_profile_space("Personal", "Profile 3"));
        assert_eq!(session.spaces.last().unwrap().title, "Personal");
    }

    #[test]
    fn sidebar_targets_are_relative_to_the_destination_window_profile() {
        let mut session = Session::for_profile("Profile 1", None);
        let mut choice = ProfileChoice::default();
        choice.targets.insert("Default".into(), "Profile 1".into());
        choice.targets.insert("Profile 2".into(), "Default".into());
        assert_eq!(session.import_sidebar(&sidebar(), &choice, &|_| true).spaces, 2);
        let work = session.spaces.iter().find(|space| space.title == "Work").unwrap();
        assert_eq!(work.profile_directory, None);
        assert_eq!(session.space_profile(&work.id).as_deref(), Some("Profile 1"));
        let other = session.spaces.iter().find(|space| space.title == "Other profile").unwrap();
        assert_eq!(other.profile_directory.as_deref(), Some("Default"));
        assert_eq!(session.space_profile(&other.id), None);
        assert!(!session.add_profile_space("Work", "Profile 1"));
        assert!(session.import_sidebar(&sidebar(), &choice, &|_| true).is_empty());
    }

    #[test]
    fn a_missing_target_never_reuses_the_window_profile_or_its_matching_space() {
        let mut session = Session::new(None);
        let mut imported = sidebar();
        imported.spaces[1] = imported.spaces[0].clone();
        imported.spaces[1].profile_directory = Some("Profile 2".into());
        let mut choice = ProfileChoice { main: Some("Default".into()), ..Default::default() };
        assert_eq!(session.import_sidebar(&imported, &choice, &|_| true).spaces, 1);
        choice.targets.insert("Profile 2".into(), "Profile 7".into());
        assert_eq!(session.import_sidebar(&imported, &choice, &|_| true).spaces, 1);
        assert_eq!(session.spaces.last().unwrap().profile_directory.as_deref(), Some("Profile 7"));
        assert!(session.import_sidebar(&imported, &choice, &|_| true).is_empty());
        let mut other = Session::new(None);
        choice.skipped.push("Default".into());
        assert_eq!(other.import_sidebar(&imported, &choice, &|_| true).favorites, 0);
    }

    #[test]
    fn a_shared_folder_goes_to_the_top_of_the_space_with_its_tabs_dormant() {
        let mut session = super::super::tests::sample();
        let folder = CoreImportedSidebarNode::Folder {
            title: Some("Shared".to_owned()),
            icon: None,
            children: vec![tab("https://one.example/", None), tab("https://two.example/", None)],
        };
        assert_eq!(session.add_imported_folder(&tab("https://x.example/", None), "work", &|_| true), None);
        assert_eq!(session.add_imported_folder(&folder, "nowhere", &|_| true), None);
        let id = session.add_imported_folder(&folder, "work", &|_| true).expect("a folder");
        let rows = session.rows("work").pinned;
        assert!(matches!(&rows[0], SidebarRow::Folder { id: first, title, .. } if *first == id && title == "Shared"));
        let tabs = session.folder_tabs(&id);
        assert_eq!(tabs.len(), 2);
        assert!(tabs.iter().all(|tab| session.unloaded.contains(tab)));
        assert!(rows.iter().any(|row| matches!(row, SidebarRow::Tab { id, .. } if id == "a")));
        // Over folders already there too.
        let existing = session.create_folder(&["a".to_owned()]).expect("a folder");
        let second = session.add_imported_folder(&folder, "work", &|_| true).expect("a folder");
        let roots: Vec<String> = session
            .rows("work")
            .pinned
            .into_iter()
            .filter_map(|row| match row {
                SidebarRow::Folder { id, depth: 0, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(roots, vec![second, id, existing]);
    }

    use super::super::SidebarRow;
}
