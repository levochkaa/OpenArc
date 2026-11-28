//! Sidebars of Chromium browsers that keep Spaces in files of their own: Cra and Crest.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{Map, Value};

use super::foundation::{self as f};
use super::sidebar::*;

// MARK: - Cra

/// Cra keeps its sidebar in `sidebar.json`: Spaces, and every item in one flat list that names its children.
/// Item kinds are Swift enum cases: `{"tab": {"_0": {…}}}`, `{"folder": {}}`, `{"container": {"_0": …}}`,
/// `{"split": {"_0": {…}}}`. A Space on another profile names it by `profileID`, whose Chromium folder is
/// `Profile <ID>`.
pub fn cra_sidebar(data: &[u8]) -> SidebarResult {
    let root = f::parse_json(data).ok_or(CoreSidebarImportError::Unreadable)?;
    let root = root.as_object().ok_or(CoreSidebarImportError::Unreadable)?;
    let space_list = f::array(root.get("spaces")).ok_or(CoreSidebarImportError::Unreadable)?;
    let mut items: HashMap<String, &Map<String, Value>> = HashMap::new();
    for item in f::list(root.get("items")).iter().filter_map(Value::as_object) {
        if let Some(id) = identifier(item.get("id")) {
            items.insert(id, item);
        }
    }
    let children = |id: &str| {
        let mut visited = Vec::new();
        children_in_graph(
            &items,
            id,
            0,
            &mut visited,
            &|item| f::list(item.get("children")).iter().filter_map(|child| identifier(Some(child))).collect(),
            &mut |_, child, data| {
                if let Some(saved) = f::object(f::object(data.get("tab")).and_then(|tab| tab.get("_0"))) {
                    // A pinned tab returns to its saved page; `url` is where it was last.
                    let url = match string(saved.get("savedURL")) {
                        Some(address) => Some(Value::String(address)),
                        None => saved.get("url").filter(|url| url.is_string()).cloned(),
                    };
                    return tab(url.as_ref(), child.get("title"), saved.get("savedTitle"))
                        .map_or(GraphNode::Skip, GraphNode::Node);
                }
                if data.contains_key("folder") {
                    return GraphNode::Folder {
                        title: string(child.get("title")),
                        icon: string(child.get("folderSymbol")),
                    };
                }
                if data.contains_key("split") {
                    return GraphNode::Flatten;
                }
                GraphNode::Skip
            },
        )
    };
    let mut profile_names = HashMap::new();
    let mut profiles = HashSet::new();
    for profile in f::list(root.get("profiles")).iter().filter_map(Value::as_object) {
        let Some(id) = identifier(profile.get("id")) else { continue };
        let folder = format!("Profile {id}");
        if let Some(name) = string(profile.get("name")) {
            profile_names.insert(folder.clone(), name);
        }
        profiles.insert(folder);
    }

    // `spaceOrder` sets the order; a Space of a Blank Window is not in the sidebar.
    let mut rank: HashMap<String, usize> = HashMap::new();
    for (index, id) in f::list(root.get("spaceOrder")).iter().filter_map(|id| identifier(Some(id))).enumerate() {
        rank.entry(id).or_insert(index);
    }
    let mut listed: Vec<(usize, &Map<String, Value>)> = space_list
        .iter()
        .filter_map(Value::as_object)
        .filter(|space| !space.contains_key("standaloneWindowID"))
        .enumerate()
        .collect();
    listed.sort_by_key(|(offset, space)| {
        (identifier(space.get("id")).and_then(|id| rank.get(&id).copied()).unwrap_or(usize::MAX), *offset)
    });

    let mut favorite_containers = HashSet::new();
    let mut favorites = Vec::new();
    // Older files kept one Favorites list for the whole sidebar.
    if let Some(id) = identifier(root.get("favoritesContainerID")) {
        favorites = flatten_tabs(children(&id));
        favorite_containers.insert(id);
    }
    let spaces = listed
        .into_iter()
        .map(|(_, space)| {
            // Spaces on one profile may share one Favorites list.
            if let Some(id) = identifier(space.get("favoritesContainerID"))
                && favorite_containers.insert(id.clone())
            {
                favorites.extend(flatten_tabs(children(&id)));
            }
            let profile = identifier(space.get("profileID")).map(|id| format!("Profile {id}"));
            let emoji = string(space.get("emoji"));
            let theme = f::object(space.get("theme"));
            CoreImportedSpace {
                title: string(space.get("title")),
                icon: emoji.map(|emoji| emoji_icon(&emoji)).or_else(|| string(space.get("symbol"))),
                pinned: identifier(space.get("pinnedContainerID")).map(|id| children(&id)).unwrap_or_default(),
                theme: hex_theme(
                    f::list(theme.and_then(|theme| theme.get("colors"))),
                    theme.and_then(|theme| theme.get("intensity")),
                    theme.and_then(|theme| theme.get("noise")),
                ),
                // A profile Cra no longer lists falls back to its first.
                profile_directory: profile.filter(|profile| profiles.contains(profile)),
            }
        })
        .collect();
    Ok(CoreImportedSidebar { spaces, favorites, profile_names })
}

// MARK: - Crest

/// Crest keeps its session as JSON in the `checkpoint` table of `ControlPlane/session.sqlite`, in the `core`
/// row.
pub fn crest_session(path: &Path) -> SidebarResult {
    if !f::exists(path) {
        return Err(CoreSidebarImportError::Missing);
    }
    let data = f::read_copy(path, |db| {
        db.query_row("SELECT data FROM checkpoint WHERE part = 'core'", [], |row| Ok(f::blob(row, "data")))
    })
    .flatten()
    .ok_or(CoreSidebarImportError::Unreadable)?;
    crest_checkpoint(&data)
}

/// Each Space has its own Chromium profile, `Crest-<ID>`; its tabs are `pinned` (the icon grid, taken as
/// Favorites), `saved` (the pinned list, with folders) or `current` (open tabs).
pub fn crest_checkpoint(data: &[u8]) -> SidebarResult {
    let root = f::parse_json(data).ok_or(CoreSidebarImportError::Unreadable)?;
    let root = root.as_object().ok_or(CoreSidebarImportError::Unreadable)?;
    let space_list = f::array(root.get("spaces")).ok_or(CoreSidebarImportError::Unreadable)?;
    let mut favorites = Vec::new();
    let mut profile_spaces: HashMap<String, Vec<String>> = HashMap::new();
    let spaces = space_list
        .iter()
        .filter_map(Value::as_object)
        .map(|space| {
            let tabs: Vec<&Map<String, Value>> =
                f::list(space.get("tabs")).iter().filter_map(Value::as_object).collect();
            favorites.extend(tabs.iter().filter(|tab| crest_section(tab) == "pinned").filter_map(|tab| crest_tab(tab)));
            let title = string(space.get("name"));
            // A Space that shares another's sign-ins browses in that profile.
            let profile_id = identifier(space.get("sharedProfileID"))
                .or_else(|| identifier(f::object(space.get("profile")).and_then(|profile| profile.get("id"))));
            let profile = profile_id.map(|id| format!("Crest-{id}"));
            if let (Some(profile), Some(title)) = (&profile, &title) {
                profile_spaces.entry(profile.clone()).or_default().push(title.clone());
            }
            // A Space drawn as a layered crest keeps a symbol it does not show.
            let branding = f::object(space.get("branding"));
            let layered = f::string(branding.and_then(|branding| branding.get("iconStyle"))) == Some("layeredCrest");
            let mut icon = if layered { None } else { string(space.get("symbol")) };
            if let Some(emoji) = icon.as_deref().and_then(|icon| icon.strip_prefix("crest.emoji:")) {
                icon = Some(emoji_icon(emoji));
            }
            CoreImportedSpace {
                title,
                icon,
                pinned: crest_saved_tree(&tabs, f::list(space.get("folders"))),
                theme: None,
                profile_directory: profile,
            }
        })
        .collect();
    let profile_names = profile_spaces.into_iter().map(|(profile, titles)| (profile, titles.join(", "))).collect();
    Ok(CoreImportedSidebar { spaces, favorites, profile_names })
}

/// Where a tab sits; an unknown value reads as `saved`, as Crest reads it.
fn crest_section(tab: &Map<String, Value>) -> &'static str {
    match f::string(tab.get("placement")) {
        Some("pinned") => "pinned",
        Some("current") => "current",
        _ => "saved",
    }
}

/// A saved or pinned tab returns to its saved page. Start Pages and native views have none.
fn crest_tab(tab: &Map<String, Value>) -> Option<CoreImportedSidebarNode> {
    if tab.contains_key("nativeContent") {
        return None;
    }
    let url = match string(tab.get("savedURL")) {
        Some(saved) => Some(Value::String(saved)),
        None => tab.get("url").filter(|url| url.is_string()).cloned(),
    };
    let saved_title = tab.get("savedTitle").filter(|title| title.is_string()).or_else(|| tab.get("title"));
    super::sidebar::tab(url.as_ref(), tab.get("customTitle"), saved_title)
}

/// The Saved section: tabs in order, each folder where its first tab is; an empty folder before the tab it is
/// anchored to, or at the end.
fn crest_saved_tree(tabs: &[&Map<String, Value>], folders: &[Value]) -> Vec<CoreImportedSidebarNode> {
    let mut by_id: HashMap<String, &Map<String, Value>> = HashMap::new();
    for folder in folders.iter().filter_map(Value::as_object) {
        if f::string(folder.get("location")).unwrap_or("saved") == "current" {
            continue;
        }
        if let Some(id) = identifier(folder.get("id")) {
            by_id.insert(id, folder);
        }
    }
    let path = |id: Option<String>| {
        folder_path(id, 16, |id| {
            let folder = by_id.get(id)?;
            Some((
                PathFolder {
                    id: id.to_owned(),
                    title: string(folder.get("title")),
                    icon: string(folder.get("symbol")),
                },
                identifier(folder.get("parentID")),
            ))
        })
    };
    let order: Vec<String> = folders
        .iter()
        .filter_map(|folder| identifier(folder.as_object()?.get("id")))
        .filter(|id| by_id.contains_key(id))
        .collect();
    let mut anchored: HashMap<String, Vec<String>> = HashMap::new();
    for id in &order {
        if let Some(anchor) = by_id.get(id).and_then(|folder| identifier(folder.get("orderAnchorTabID"))) {
            anchored.entry(anchor).or_default().push(id.clone());
        }
    }
    let mut tree = SidebarTree::default();
    for tab in tabs.iter().filter(|tab| crest_section(tab) == "saved") {
        for folder in identifier(tab.get("id")).and_then(|id| anchored.get(&id)).into_iter().flatten() {
            tree.add_folders(&path(Some(folder.clone())));
        }
        let Some(node) = crest_tab(tab) else { continue };
        tree.add(node, &path(identifier(tab.get("folderID"))));
    }
    // Empty folders left over go last; those already placed stay.
    for folder in &order {
        tree.add_folders(&path(Some(folder.clone())));
    }
    tree.nodes()
}
