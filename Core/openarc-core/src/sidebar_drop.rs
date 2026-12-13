//! Dragging sidebar rows on a touch screen: what a drag carries, where it may land, and the version 4 move a drop
//! makes. A drag captures identities and the lists they sit in from the shown sidebar; planning checks them
//! against the latest session, so a stale row never turns into another target. Favorites form one list; a
//! favorite's Space is bookkeeping.

use std::collections::{HashMap, HashSet};

use crate::sync::folders;
use crate::sync::model::{
    CoreFolderOperation, CoreSessionSnapshot, CoreSyncChange, CoreSyncEntityRef, CoreSyncEntityType,
    CoreSyncFolderDestination, CoreSyncOp, CoreTabPlacement,
};
use crate::sync::text::order_utf16;

/// The list a row sits in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreDropContainer {
    Favorites,
    Pinned { space_id: String, parent_folder_id: Option<String> },
    Today { space_id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreDropPosition {
    Before,
    After,
    Inside,
}

/// A row and the list it sat in when the drag captured it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CoreDropItem {
    pub item: CoreSyncEntityRef,
    pub container: CoreDropContainer,
}

/// What a drag carries: the rows it moves, in sidebar order, without those inside a dragged folder.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreDropSource {
    pub items: Vec<CoreDropItem>,
}

/// Where a drop lands: a list, and the row it lands beside or inside.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreDropTarget {
    pub destination: CoreSyncFolderDestination,
    pub reference: Option<CoreDropItem>,
    pub position: Option<CoreDropPosition>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreDropPlan {
    pub items: Vec<CoreSyncEntityRef>,
    pub destination: CoreSyncFolderDestination,
    pub before: Option<CoreSyncEntityRef>,
    pub after: Option<CoreSyncEntityRef>,
}

/// The most rows one drag moves.
const MAXIMUM_ITEMS: usize = 1000;

type Values = HashMap<String, CoreSyncChange>;

fn canonical(snapshot: &CoreSessionSnapshot, default_space_title: &str) -> Values {
    let mut values = Values::new();
    for change in folders::canonical_changes(snapshot, default_space_title) {
        values.entry(crate::sync::model::key(change.entity_type, &change.entity_id)).or_insert(change);
    }
    values
}

fn container(change: &CoreSyncChange) -> Option<CoreDropContainer> {
    if let Some(folder) = &change.folder_data {
        return Some(CoreDropContainer::Pinned {
            space_id: folder.space_id.clone(),
            parent_folder_id: folder.parent_folder_id.clone(),
        });
    }
    let tab = change.tab_data.as_ref()?;
    Some(match tab.placement {
        CoreTabPlacement::App => CoreDropContainer::Favorites,
        CoreTabPlacement::SpacePinned => {
            CoreDropContainer::Pinned { space_id: tab.space_id.clone(), parent_folder_id: tab.pinned_folder_id.clone() }
        }
        CoreTabPlacement::Temporary => CoreDropContainer::Today { space_id: tab.space_id.clone() },
    })
}

fn destination(change: &CoreSyncChange) -> Option<CoreSyncFolderDestination> {
    if let Some(folder) = &change.folder_data {
        return Some(CoreSyncFolderDestination::Tabs {
            space_id: folder.space_id.clone(),
            placement: CoreTabPlacement::SpacePinned,
            pinned_folder_id: folder.parent_folder_id.clone(),
        });
    }
    let tab = change.tab_data.as_ref()?;
    Some(CoreSyncFolderDestination::Tabs {
        space_id: tab.space_id.clone(),
        placement: tab.placement,
        pinned_folder_id: tab.pinned_folder_id.clone(),
    })
}

fn has_ancestor(item: &CoreSyncEntityRef, selected_folders: &HashSet<String>, values: &Values) -> bool {
    let Some(value) = values.get(&item.key()) else { return false };
    let mut parent = value
        .folder_data
        .as_ref()
        .and_then(|folder| folder.parent_folder_id.clone())
        .or_else(|| value.tab_data.as_ref().and_then(|tab| tab.pinned_folder_id.clone()));
    let mut visited = HashSet::new();
    while let Some(id) = parent {
        if !visited.insert(id.clone()) {
            break;
        }
        if selected_folders.contains(&id) {
            return true;
        }
        parent = values
            .get(&CoreSyncEntityRef::new(CoreSyncEntityType::Folder, &id).key())
            .and_then(|folder| folder.folder_data.as_ref())
            .and_then(|folder| folder.parent_folder_id.clone());
    }
    false
}

fn selected_folders(items: &[CoreSyncEntityRef]) -> HashSet<String> {
    items
        .iter()
        .filter(|item| item.entity_type == CoreSyncEntityType::Folder)
        .map(|item| item.entity_id.clone())
        .collect()
}

fn source_from(items: &[CoreSyncEntityRef], values: &Values) -> Option<CoreDropSource> {
    let unique: HashSet<&CoreSyncEntityRef> = items.iter().collect();
    if items.is_empty() || unique.len() != items.len() {
        return None;
    }
    let mut containers = HashMap::new();
    for item in items {
        containers.insert(item.clone(), container(values.get(&item.key())?)?);
    }
    let folders = selected_folders(items);
    let roots: Vec<CoreDropItem> = items
        .iter()
        .filter(|item| !has_ancestor(item, &folders, values))
        .map(|item| CoreDropItem { item: item.clone(), container: containers[item].clone() })
        .collect();
    (!roots.is_empty() && roots.len() <= MAXIMUM_ITEMS).then_some(CoreDropSource { items: roots })
}

/// What dragging these rows carries. `items` come in sidebar order; the rows inside a dragged folder travel
/// with it and are left out. `None` when a row is gone or repeated.
#[uniffi::export(name = "core_sidebar_drop_source")]
pub fn source(
    items: Vec<CoreSyncEntityRef>,
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
) -> Option<CoreDropSource> {
    source_from(&items, &canonical(&snapshot, &default_space_title))
}

/// A drag with more rows added. Adding cannot replace a row the drag already holds: every row keeps the list it
/// was captured in, and `ordered_items` must hold exactly both drags' rows in their own orders.
#[uniffi::export(name = "core_sidebar_drop_extending")]
pub fn extending(
    source: CoreDropSource,
    adding: CoreDropSource,
    ordered_items: Vec<CoreSyncEntityRef>,
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
) -> Option<CoreDropSource> {
    let existing: Vec<&CoreSyncEntityRef> = source.items.iter().map(|item| &item.item).collect();
    let additions: Vec<&CoreSyncEntityRef> = adding.items.iter().map(|item| &item.item).collect();
    let existing_set: HashSet<&CoreSyncEntityRef> = existing.iter().copied().collect();
    let addition_set: HashSet<&CoreSyncEntityRef> = additions.iter().copied().collect();
    let expected: HashSet<&CoreSyncEntityRef> = existing_set.union(&addition_set).copied().collect();
    let ordered_set: HashSet<&CoreSyncEntityRef> = ordered_items.iter().collect();
    let in_order = |set: &HashSet<&CoreSyncEntityRef>| -> Vec<&CoreSyncEntityRef> {
        ordered_items.iter().filter(|item| set.contains(item)).collect()
    };
    if addition_set.is_empty()
        || !existing_set.is_disjoint(&addition_set)
        || expected.len() > MAXIMUM_ITEMS
        || ordered_items.len() != expected.len()
        || ordered_set != expected
        || in_order(&existing_set) != existing
        || in_order(&addition_set) != additions
    {
        return None;
    }
    let current = source_from(&ordered_items, &canonical(&snapshot, &default_space_title))?;
    if current.items.iter().map(|item| &item.item).ne(ordered_items.iter()) {
        return None;
    }
    let mut captured: HashMap<&CoreSyncEntityRef, &CoreDropContainer> =
        source.items.iter().map(|item| (&item.item, &item.container)).collect();
    for item in &adding.items {
        captured.entry(&item.item).or_insert(&item.container);
    }
    let now: HashMap<&CoreSyncEntityRef, &CoreDropContainer> =
        current.items.iter().map(|item| (&item.item, &item.container)).collect();
    if now != captured {
        return None;
    }
    Some(CoreDropSource {
        items: ordered_items
            .iter()
            .map(|item| CoreDropItem { item: item.clone(), container: captured[item].clone() })
            .collect(),
    })
}

/// A drop beside or inside a row; inside takes only a folder.
#[uniffi::export(name = "core_sidebar_drop_target")]
pub fn target(
    item: CoreSyncEntityRef,
    position: CoreDropPosition,
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
) -> Option<CoreDropTarget> {
    let values = canonical(&snapshot, &default_space_title);
    let value = values.get(&item.key())?;
    let container = container(value)?;
    let row_destination = destination(value)?;
    let destination = if position == CoreDropPosition::Inside {
        let folder = value.folder_data.as_ref()?;
        CoreSyncFolderDestination::Tabs {
            space_id: folder.space_id.clone(),
            placement: CoreTabPlacement::SpacePinned,
            pinned_folder_id: Some(item.entity_id.clone()),
        }
    } else {
        row_destination
    };
    Some(CoreDropTarget { destination, reference: Some(CoreDropItem { item, container }), position: Some(position) })
}

/// The session's values when the drag's rows and the target's row still sit where the drag found them.
fn validated(source: &CoreDropSource, target: &CoreDropTarget, values: Values) -> Option<Values> {
    for item in &source.items {
        let moving = values.get(&item.item.key())?;
        if container(moving).as_ref() != Some(&item.container) {
            return None;
        }
    }
    if let Some(reference) = &target.reference {
        let items: Vec<CoreSyncEntityRef> = source.items.iter().map(|item| item.item.clone()).collect();
        let anchor = values.get(&reference.item.key())?;
        if items.contains(&reference.item)
            || container(anchor).as_ref() != Some(&reference.container)
            || has_ancestor(&reference.item, &selected_folders(&items), &values)
        {
            return None;
        }
    }
    Some(values)
}

/// Whether hovering over a folder may open it for this drag.
#[uniffi::export(name = "core_sidebar_drop_can_expand_folder")]
pub fn can_expand_folder(
    source: CoreDropSource,
    target: CoreDropTarget,
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
) -> bool {
    let inside_folder = target.position == Some(CoreDropPosition::Inside)
        && target.reference.as_ref().is_some_and(|reference| reference.item.entity_type == CoreSyncEntityType::Folder);
    if !inside_folder {
        return false;
    }
    let Some(values) = validated(&source, &target, canonical(&snapshot, &default_space_title)) else { return false };
    let items: Vec<CoreSyncEntityRef> = source.items.iter().map(|item| item.item.clone()).collect();
    folders::can_move(&items, &target.destination, &values, &HashSet::new())
}

fn rank(change: &CoreSyncChange) -> f64 {
    change
        .folder_data
        .as_ref()
        .map(|folder| folder.rank)
        .or_else(|| change.tab_data.as_ref().map(|tab| tab.rank))
        .unwrap_or(0.0)
}

/// Each list's rows in order: by rank, then key.
fn ordered_containers(values: &Values) -> HashMap<CoreDropContainer, Vec<CoreSyncEntityRef>> {
    let mut ordered: Vec<&CoreSyncChange> = values.values().filter(|change| change.op == CoreSyncOp::Upsert).collect();
    let key = |change: &CoreSyncChange| crate::sync::model::key(change.entity_type, &change.entity_id);
    ordered.sort_by(|left, right| {
        let (first, second) = (rank(left), rank(right));
        if first == second {
            order_utf16(&key(left), &key(right))
        } else {
            first.partial_cmp(&second).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
    let mut result: HashMap<CoreDropContainer, Vec<CoreSyncEntityRef>> = HashMap::new();
    for change in ordered {
        if let Some(container) = container(change) {
            result.entry(container).or_default().push(CoreSyncEntityRef::of(change));
        }
    }
    result
}

/// The move a drop makes, checked as the replay checks it (dead parents, cycles, folder placements); `None` when
/// the rows moved, or when the move would change no list's order.
#[uniffi::export(name = "core_sidebar_drop_plan")]
pub fn plan(
    source: CoreDropSource,
    target: CoreDropTarget,
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
) -> Option<CoreDropPlan> {
    let mut values = validated(&source, &target, canonical(&snapshot, &default_space_title))?;
    let reference = target.reference.as_ref().map(|reference| reference.item.clone());
    let before = reference.clone().filter(|_| target.position == Some(CoreDropPosition::Before));
    let after = reference.filter(|_| target.position == Some(CoreDropPosition::After));
    let items: Vec<CoreSyncEntityRef> = source.items.iter().map(|item| item.item.clone()).collect();
    let plan = CoreDropPlan { items: items.clone(), destination: target.destination.clone(), before, after };
    let previous = ordered_containers(&values);
    let mut deleted = HashSet::new();
    folders::apply(
        &[CoreFolderOperation::Move {
            items,
            destination: plan.destination.clone(),
            before: plan.before.clone(),
            after: plan.after.clone(),
        }],
        &mut values,
        &mut deleted,
    );
    (ordered_containers(&values) != previous).then_some(plan)
}

/// The links a drag brings the sidebar: its web and file addresses (`urls`, as dragged), or else its `text` when that
/// is a web address with a host. Mail, script and other addresses bring none. The AppKit sidebar's
/// `BrowserSidebarLinkDrop` reads its pasteboard the same way.
pub fn link_drop_urls(urls: Vec<String>, text: Option<String>) -> Vec<String> {
    use crate::import::foundation::{url_host, url_scheme, url_string};
    let scheme = |url: &str| url_scheme(url).map(|scheme| scheme.to_ascii_lowercase());
    let links: Vec<String> =
        urls.into_iter().filter(|url| matches!(scheme(url).as_deref(), Some("http" | "https" | "file"))).collect();
    if !links.is_empty() {
        return links;
    }
    let Some(text) = text.map(|text| text.trim().to_owned()) else { return Vec::new() };
    let web = matches!(scheme(&text).as_deref(), Some("http" | "https"))
        && url_host(&text).is_some_and(|host| !host.is_empty());
    web.then(|| url_string(&text)).flatten().into_iter().collect()
}

/// What a drop on the sidebar opens: the links it brings ([`link_drop_urls`]), or else its plain text, as typed into
/// the command bar: an address as itself, other text as a search with `engine`. A drop with neither, or with more text
/// than a search takes, opens nothing.
#[uniffi::export(name = "core_sidebar_drop_addresses")]
pub fn sidebar_drop_addresses(
    urls: Vec<String>,
    text: Option<String>,
    engine: crate::web::search_engine::CoreSearchEngine,
) -> Vec<String> {
    let links = link_drop_urls(urls, text.clone());
    if !links.is_empty() {
        return links;
    }
    let Some(text) = text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty()) else { return links };
    if text.chars().count() > 2048 {
        return Vec::new();
    }
    crate::web::navigation::resolve_navigation(text, engine)
        .map(|resolution| resolution.resolved_url)
        .into_iter()
        .collect()
}

#[cfg(test)]
mod link_tests {
    use super::{link_drop_urls, sidebar_drop_addresses};
    use crate::web::search_engine::CoreSearchEngine;

    #[test]
    fn dropped_text_opens_as_an_address_or_a_search() {
        let drop = |text: &str| sidebar_drop_addresses(Vec::new(), Some(text.into()), CoreSearchEngine::Google);
        assert_eq!(drop("example.com/page"), ["https://example.com/page"]);
        let search = drop("  rust ownership  ");
        assert_eq!(search.len(), 1);
        assert!(search[0].starts_with("https://www.google.com/search?") && search[0].contains("rust"), "{search:?}");
        // Links win over the text dragged along; nothing to open opens nothing.
        assert_eq!(
            sidebar_drop_addresses(vec!["https://a.example/".into()], Some("words".into()), CoreSearchEngine::Google),
            ["https://a.example/"]
        );
        assert!(drop("   ").is_empty());
        assert!(drop(&"x".repeat(3000)).is_empty());
    }

    #[test]
    fn a_drag_brings_its_web_and_file_addresses_or_else_a_web_address_typed() {
        let urls = |list: &[&str]| list.iter().map(|url| (*url).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            link_drop_urls(urls(&["file:///tmp/page.html", "mailto:a@example.com"]), None),
            urls(&["file:///tmp/page.html"])
        );
        assert_eq!(
            link_drop_urls(urls(&["HTTPS://a.example/x"]), Some("https://b.example".into())),
            urls(&["HTTPS://a.example/x"])
        );
        assert_eq!(
            link_drop_urls(Vec::new(), Some("  https://text.example/a  ".into())),
            urls(&["https://text.example/a"])
        );
        assert!(link_drop_urls(Vec::new(), Some("javascript:alert(1)".into())).is_empty());
        assert!(link_drop_urls(Vec::new(), Some("https://".into())).is_empty());
        assert!(link_drop_urls(Vec::new(), Some("just words".into())).is_empty());
        assert!(link_drop_urls(urls(&["mailto:a@example.com"]), None).is_empty());
    }
}

#[cfg(test)]
mod fixture_tests;
