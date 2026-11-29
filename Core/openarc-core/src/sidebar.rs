//! The sidebar's arrangement: Favorites, each Space's pinned tabs and folders, and its other tabs, as one tree
//! whose containers list their items in order. Visible rows and drops come from the same tree. A drop plan
//! moves tabs or a folder to a container before a sibling and gives every pinned item its rank.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::sync::model::CoreTabPlacement;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSidebarSection {
    App,
    SpacePinned,
    Temporary,
}

/// A list of siblings: Favorites, a Space's pinned items or one of its folders, or a Space's other tabs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CoreSidebarContainer {
    pub section: CoreSidebarSection,
    pub space_id: Option<String>,
    pub folder_id: Option<String>,
}

impl CoreSidebarContainer {
    fn app() -> Self {
        Self { section: CoreSidebarSection::App, space_id: None, folder_id: None }
    }

    fn pinned(space_id: &str, folder_id: Option<&str>) -> Self {
        Self {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.to_owned()),
            folder_id: folder_id.map(str::to_owned),
        }
    }

    fn temporary(space_id: &str) -> Self {
        Self { section: CoreSidebarSection::Temporary, space_id: Some(space_id.to_owned()), folder_id: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSidebarItem {
    Tab { id: String },
    Folder { id: String },
}

impl CoreSidebarItem {
    /// Swift's `"folder:\(id)" < "tab:\(id)"`: every folder before every tab, then ids in order.
    fn order(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Folder { id: left }, Self::Folder { id: right })
            | (Self::Tab { id: left }, Self::Tab { id: right }) => crate::sync::text::order(left, right),
            (Self::Folder { .. }, Self::Tab { .. }) => std::cmp::Ordering::Less,
            (Self::Tab { .. }, Self::Folder { .. }) => std::cmp::Ordering::Greater,
        }
    }
}

/// What the tree reads of a tab.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarTab {
    pub id: String,
    pub space_id: String,
    pub placement: CoreTabPlacement,
    pub pinned_folder_id: Option<String>,
    pub pinned_sibling_rank: Option<f64>,
}

/// What the tree reads of a pinned folder.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarFolder {
    pub id: String,
    pub space_id: String,
    pub parent_folder_id: Option<String>,
    pub is_expanded: bool,
    pub pinned_sibling_rank: Option<f64>,
}

/// The sidebar's contents: Spaces in order, Favorites in order, every tab in session order, and the folders.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarLayout {
    pub space_ids: Vec<String>,
    pub app_tab_ids: Vec<String>,
    pub tabs: Vec<CoreSidebarTab>,
    pub folders: Vec<CoreSidebarFolder>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarContainerItems {
    pub container: CoreSidebarContainer,
    pub items: Vec<CoreSidebarItem>,
}

/// A drop: the dragged tabs, or a folder and every tab inside it, and where they go. `before_item` `None`
/// means after the container's last item.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarDrop {
    pub primary: CoreSidebarItem,
    pub tab_ids: Vec<String>,
    pub container: CoreSidebarContainer,
    pub before_item: Option<CoreSidebarItem>,
}

/// A drop's result: every tab in its new order with its arrangement, and every folder.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarMovePlan {
    pub tabs: Vec<CoreSidebarTab>,
    pub folders: Vec<CoreSidebarFolder>,
}

#[derive(Clone, Default)]
struct Tree {
    space_ids: Vec<String>,
    tabs: Vec<CoreSidebarTab>,
    children: HashMap<CoreSidebarContainer, Vec<CoreSidebarItem>>,
    /// Containers in the order they were made, so every walk over them is the same each time.
    container_order: Vec<CoreSidebarContainer>,
    folders: HashMap<String, CoreSidebarFolder>,
    folder_order: Vec<String>,
    parents: HashMap<CoreSidebarItem, CoreSidebarContainer>,
}

impl Tree {
    fn ensure(&mut self, container: &CoreSidebarContainer) -> &mut Vec<CoreSidebarItem> {
        if !self.children.contains_key(container) {
            self.container_order.push(container.clone());
            self.children.insert(container.clone(), Vec::new());
        }
        self.children.get_mut(container).expect("the container was just made")
    }

    fn append(&mut self, item: CoreSidebarItem, container: &CoreSidebarContainer) {
        let items = self.ensure(container);
        if !items.contains(&item) {
            items.push(item);
        }
    }

    /// A tab's first place: a tab is listed once, so it skips the search for itself.
    fn append_tab(&mut self, item: CoreSidebarItem, container: &CoreSidebarContainer) {
        self.ensure(container).push(item);
    }

    fn set(&mut self, container: CoreSidebarContainer, items: Vec<CoreSidebarItem>) {
        *self.ensure(&container) = items;
    }

    fn new(layout: &CoreSidebarLayout) -> Self {
        let mut tree = Tree { space_ids: layout.space_ids.clone(), tabs: layout.tabs.clone(), ..Tree::default() };
        for folder in &layout.folders {
            if !tree.folders.contains_key(&folder.id) {
                tree.folder_order.push(folder.id.clone());
            }
            tree.folders.insert(folder.id.clone(), folder.clone());
        }
        tree.set(
            CoreSidebarContainer::app(),
            layout.app_tab_ids.iter().map(|id| CoreSidebarItem::Tab { id: id.clone() }).collect(),
        );
        for space in &layout.space_ids {
            tree.set(CoreSidebarContainer::pinned(space, None), Vec::new());
            let temporary = layout
                .tabs
                .iter()
                .filter(|tab| tab.space_id == *space && tab.placement == CoreTabPlacement::Temporary)
                .map(|tab| CoreSidebarItem::Tab { id: tab.id.clone() })
                .collect();
            tree.set(CoreSidebarContainer::temporary(space), temporary);
        }
        for folder in &layout.folders {
            tree.set(CoreSidebarContainer::pinned(&folder.space_id, Some(&folder.id)), Vec::new());
        }
        // A folder links to the same parent for every tab inside it (they share its Space), so each folder's
        // chain is walked once.
        let mut linked = HashSet::new();
        for tab in layout.tabs.iter().filter(|tab| tab.placement == CoreTabPlacement::SpacePinned) {
            let mut folder_id = tab.pinned_folder_id.clone();
            if folder_id
                .as_ref()
                .is_some_and(|id| tree.folders.get(id).map(|folder| &folder.space_id) != Some(&tab.space_id))
            {
                folder_id = None;
            }
            let mut container = CoreSidebarContainer::pinned(&tab.space_id, folder_id.as_deref());
            tree.append_tab(CoreSidebarItem::Tab { id: tab.id.clone() }, &container);
            while let Some(id) = container.folder_id.clone() {
                let Some(folder) = tree.folders.get(&id).cloned() else { break };
                if !linked.insert(id.clone()) {
                    break;
                }
                let parent_id = folder
                    .parent_folder_id
                    .filter(|parent| tree.folders.get(parent).is_some_and(|parent| parent.space_id == tab.space_id));
                let parent = CoreSidebarContainer::pinned(&tab.space_id, parent_id.as_deref());
                tree.append(CoreSidebarItem::Folder { id }, &parent);
                container = parent;
            }
        }
        // Legacy snapshots infer populated folders from their first descendant. Empty folders are independent
        // identities and follow those known items.
        for folder in &layout.folders {
            let parent = folder.parent_folder_id.as_ref().filter(|parent| {
                **parent != folder.id
                    && tree.folders.get(*parent).is_some_and(|value| value.space_id == folder.space_id)
            });
            tree.append(
                CoreSidebarItem::Folder { id: folder.id.clone() },
                &CoreSidebarContainer::pinned(&folder.space_id, parent.map(String::as_str)),
            );
        }
        let tab_ranks: HashMap<&str, Option<f64>> =
            layout.tabs.iter().map(|tab| (tab.id.as_str(), tab.pinned_sibling_rank)).collect();
        for container in tree.container_order.clone() {
            if container.section != CoreSidebarSection::SpacePinned {
                continue;
            }
            let items = tree.children.get(&container).cloned().unwrap_or_default();
            let mut ranked: Vec<(f64, CoreSidebarItem)> = items
                .into_iter()
                .enumerate()
                .map(|(index, item)| {
                    let explicit = match &item {
                        CoreSidebarItem::Tab { id } => tab_ranks.get(id.as_str()).copied().flatten(),
                        CoreSidebarItem::Folder { id } => {
                            tree.folders.get(id).and_then(|folder| folder.pinned_sibling_rank)
                        }
                    };
                    (explicit.filter(|rank| rank.is_finite()).unwrap_or(index as f64), item)
                })
                .collect();
            // Swift compares ranks with `<`, so 0 and -0 tie and fall back to the item's key.
            ranked.sort_by(|left, right| {
                if left.0 == right.0 {
                    left.1.order(&right.1)
                } else if left.0 < right.0 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            });
            tree.children.insert(container, ranked.into_iter().map(|(_, item)| item).collect());
        }
        tree.index_parents();
        tree
    }

    fn index_parents(&mut self) {
        self.parents.clear();
        for container in &self.container_order {
            for item in self.children.get(container).into_iter().flatten() {
                self.parents.insert(item.clone(), container.clone());
            }
        }
    }

    fn items(&self, container: &CoreSidebarContainer) -> Vec<CoreSidebarItem> {
        self.children.get(container).cloned().unwrap_or_default()
    }

    fn tab_ids(&self, container: &CoreSidebarContainer) -> Vec<String> {
        fn collect(
            tree: &Tree,
            container: &CoreSidebarContainer,
            visited: &mut HashSet<String>,
            output: &mut Vec<String>,
        ) {
            for item in tree.children.get(container).into_iter().flatten() {
                match item {
                    CoreSidebarItem::Tab { id } => output.push(id.clone()),
                    CoreSidebarItem::Folder { id } => {
                        let Some(folder) = tree.folders.get(id) else { continue };
                        if visited.insert(id.clone()) {
                            collect(tree, &CoreSidebarContainer::pinned(&folder.space_id, Some(id)), visited, output);
                        }
                    }
                }
            }
        }
        let mut output = Vec::new();
        collect(self, container, &mut HashSet::new(), &mut output);
        output
    }

    fn descendant_folder_ids(&self, folder_id: &str) -> Vec<String> {
        fn collect(tree: &Tree, id: &str, result: &mut Vec<String>, seen: &mut HashSet<String>) {
            if !seen.insert(id.to_owned()) {
                return;
            }
            result.push(id.to_owned());
            let Some(folder) = tree.folders.get(id) else { return };
            for item in tree.items(&CoreSidebarContainer::pinned(&folder.space_id, Some(id))) {
                if let CoreSidebarItem::Folder { id: child } = item {
                    collect(tree, &child, result, seen);
                }
            }
        }
        let mut result = Vec::new();
        collect(self, folder_id, &mut result, &mut HashSet::new());
        result
    }

    fn ordered_tab_ids(&self) -> Vec<String> {
        let mut ids = self.tab_ids(&CoreSidebarContainer::app());
        for space in &self.space_ids {
            ids.extend(self.tab_ids(&CoreSidebarContainer::pinned(space, None)));
            ids.extend(self.tab_ids(&CoreSidebarContainer::temporary(space)));
        }
        let seen: HashSet<String> = ids.iter().cloned().collect();
        ids.extend(self.tabs.iter().filter(|tab| !seen.contains(&tab.id)).map(|tab| tab.id.clone()));
        ids
    }

    /// Ranks every pinned item by its place among its siblings; other tabs lose their rank.
    fn assign_pinned_ranks(&mut self, tabs: &mut [CoreSidebarTab], preserving_existing: bool) {
        let indices: HashMap<String, usize> =
            tabs.iter().enumerate().map(|(index, tab)| (tab.id.clone(), index)).collect();
        for tab in tabs.iter_mut().filter(|tab| tab.placement != CoreTabPlacement::SpacePinned) {
            tab.pinned_sibling_rank = None;
        }
        for container in self.container_order.clone() {
            if container.section != CoreSidebarSection::SpacePinned {
                continue;
            }
            for (rank, item) in self.items(&container).into_iter().enumerate() {
                match item {
                    CoreSidebarItem::Tab { id } => {
                        if let Some(&index) = indices.get(&id)
                            && (!preserving_existing || tabs[index].pinned_sibling_rank.is_none())
                        {
                            tabs[index].pinned_sibling_rank = Some(rank as f64);
                        }
                    }
                    CoreSidebarItem::Folder { id } => {
                        if let Some(folder) = self.folders.get_mut(&id)
                            && (!preserving_existing || folder.pinned_sibling_rank.is_none())
                        {
                            folder.pinned_sibling_rank = Some(rank as f64);
                        }
                    }
                }
            }
        }
    }

    fn folders_in_order(&self, order: &[String]) -> Vec<CoreSidebarFolder> {
        order.iter().filter_map(|id| self.folders.get(id).cloned()).collect()
    }

    fn children_list(&self) -> Vec<CoreSidebarContainerItems> {
        self.container_order
            .iter()
            .filter_map(|container| {
                self.children
                    .get(container)
                    .map(|items| CoreSidebarContainerItems { container: container.clone(), items: items.clone() })
            })
            .collect()
    }

    fn same_children(&self, other: &Tree) -> bool {
        self.children == other.children
    }
}

/// A drop's plan. `moved` holds the dragged tabs as they would be at the target (placement, Space, folder);
/// `moved_changes_more` says moving changes them beyond their arrangement. `None` when the drop is not
/// possible or changes nothing.
pub fn move_plan(
    layout: &CoreSidebarLayout,
    drop: &CoreSidebarDrop,
    moved: Option<&[CoreSidebarTab]>,
    moved_changes_more: bool,
) -> Option<CoreSidebarMovePlan> {
    let mut tree = Tree::new(layout);
    let original_order = tree.ordered_tab_ids();
    let original_tree = tree.clone();
    let target = &drop.container;
    if target.section != CoreSidebarSection::App
        && !target.space_id.as_ref().is_some_and(|space| layout.space_ids.contains(space))
    {
        return None;
    }
    if let Some(folder_id) = &target.folder_id
        && (target.section != CoreSidebarSection::SpacePinned
            || tree.folders.get(folder_id).map(|folder| &folder.space_id) != target.space_id.as_ref())
    {
        return None;
    }
    let siblings = tree.items(target);
    if drop.before_item.as_ref().is_some_and(|before| !siblings.contains(before)) {
        return None;
    }
    let original_index = drop
        .before_item
        .as_ref()
        .and_then(|before| siblings.iter().position(|item| item == before))
        .unwrap_or(siblings.len());
    let payload: HashSet<&String> = drop.tab_ids.iter().collect();
    let original_tabs: HashMap<String, CoreSidebarTab> =
        layout.tabs.iter().map(|tab| (tab.id.clone(), tab.clone())).collect();
    let mut updated_tabs = original_tabs.clone();
    let moving_items: Vec<CoreSidebarItem> = match &drop.primary {
        CoreSidebarItem::Tab { id: primary } => {
            if !payload.contains(primary)
                || payload.is_empty()
                || (payload.len() != 1 && target.section == CoreSidebarSection::App)
            {
                return None;
            }
            let items: Vec<CoreSidebarItem> = tree
                .ordered_tab_ids()
                .into_iter()
                .filter(|id| payload.contains(id))
                .map(|id| CoreSidebarItem::Tab { id })
                .collect();
            if items.len() != payload.len() {
                return None;
            }
            let moved = moved?;
            for id in &payload {
                let transformed = moved.iter().find(|tab| tab.id == **id)?;
                updated_tabs.insert((*id).clone(), transformed.clone());
            }
            items
        }
        CoreSidebarItem::Folder { id } => {
            if target.section != CoreSidebarSection::SpacePinned {
                return None;
            }
            let folder = tree.folders.get(id)?.clone();
            let descendants = tree.descendant_folder_ids(id);
            if target.folder_id.as_ref().is_some_and(|folder_id| descendants.contains(folder_id)) {
                return None;
            }
            let inside: HashSet<String> =
                tree.tab_ids(&CoreSidebarContainer::pinned(&folder.space_id, Some(id))).into_iter().collect();
            if inside != payload.iter().map(|id| (*id).clone()).collect() {
                return None;
            }
            let space_id = target.space_id.clone()?;
            for descendant in &descendants {
                let Some(mut value) = tree.folders.get(descendant).cloned() else { continue };
                let old_container = CoreSidebarContainer::pinned(&value.space_id, Some(descendant));
                value.space_id = space_id.clone();
                if descendant == id {
                    value.parent_folder_id = target.folder_id.clone();
                    if target.folder_id.is_some() {
                        value.is_expanded = true;
                    }
                }
                tree.folders.insert(descendant.clone(), value);
                let contents = tree.children.remove(&old_container).unwrap_or_default();
                tree.set(CoreSidebarContainer::pinned(&space_id, Some(descendant)), contents);
            }
            for tab_id in &payload {
                if let Some(tab) = updated_tabs.get_mut(*tab_id) {
                    tab.space_id = space_id.clone();
                }
            }
            vec![CoreSidebarItem::Folder { id: id.clone() }]
        }
    };
    let moving: HashSet<&CoreSidebarItem> = moving_items.iter().collect();
    let index = siblings[..original_index].iter().filter(|item| !moving.contains(item)).count();
    for items in tree.children.values_mut() {
        items.retain(|item| !moving.contains(item));
    }
    let length = tree.items(target).len();
    let target_items = tree.ensure(target);
    let position = index.min(length);
    for (offset, item) in moving_items.iter().enumerate() {
        target_items.insert(position + offset, item.clone());
    }
    let ordered = tree.ordered_tab_ids();
    if ordered.iter().collect::<HashSet<_>>().len() != layout.tabs.len() || ordered.len() != layout.tabs.len() {
        return None;
    }
    let mut tabs: Vec<CoreSidebarTab> = ordered.iter().filter_map(|id| updated_tabs.get(id).cloned()).collect();
    let folder_order: Vec<String> = layout.folders.iter().map(|folder| folder.id.clone()).collect();
    let container_changed = tree.folders_in_order(&folder_order).iter().any(|folder| {
        let original = original_tree.folders.get(&folder.id);
        Some(&folder.space_id) != original.map(|value| &value.space_id)
            || folder.parent_folder_id.as_ref() != original.and_then(|value| value.parent_folder_id.as_ref())
    });
    // Auto-expanding a moved folder is presentation metadata, not a reason to turn dropping it back at its
    // own position into an actual move.
    if ordered == original_order
        && updated_tabs == original_tabs
        && !moved_changes_more
        && !container_changed
        && tree.same_children(&original_tree)
    {
        return None;
    }
    tree.assign_pinned_ranks(&mut tabs, false);
    Some(CoreSidebarMovePlan { tabs, folders: tree.folders_in_order(&folder_order) })
}

/// The sidebar's tree, built from a layout. The platform reads and edits it as a value: `copy` before
/// changing a shared one.
#[derive(uniffi::Object)]
pub struct CoreSidebarTree {
    tree: Mutex<Tree>,
}

impl CoreSidebarTree {
    fn read<T>(&self, read: impl FnOnce(&Tree) -> T) -> T {
        read(&self.tree.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn write<T>(&self, write: impl FnOnce(&mut Tree) -> T) -> T {
        write(&mut self.tree.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

#[uniffi::export]
impl CoreSidebarTree {
    #[uniffi::constructor]
    pub fn new(layout: CoreSidebarLayout) -> Arc<Self> {
        Arc::new(Self { tree: Mutex::new(Tree::new(&layout)) })
    }

    pub fn copy(&self) -> Arc<Self> {
        Arc::new(Self { tree: Mutex::new(self.read(Clone::clone)) })
    }

    /// Every container and its items, in the order the tree made them.
    pub fn children(&self) -> Vec<CoreSidebarContainerItems> {
        self.read(Tree::children_list)
    }

    /// Replaces every container's items.
    pub fn set_children(&self, children: Vec<CoreSidebarContainerItems>) {
        self.write(|tree| {
            let listed: HashSet<CoreSidebarContainer> = children.iter().map(|entry| entry.container.clone()).collect();
            tree.children.retain(|container, _| listed.contains(container));
            tree.container_order.retain(|container| listed.contains(container));
            for entry in children {
                tree.set(entry.container, entry.items);
            }
            tree.index_parents();
        });
    }

    pub fn set_items(&self, container: CoreSidebarContainer, items: Vec<CoreSidebarItem>) {
        self.write(|tree| {
            tree.set(container, items);
            tree.index_parents();
        });
    }

    pub fn items(&self, container: CoreSidebarContainer) -> Vec<CoreSidebarItem> {
        self.read(|tree| tree.items(&container))
    }

    pub fn container(&self, item: CoreSidebarItem) -> Option<CoreSidebarContainer> {
        self.read(|tree| tree.parents.get(&item).cloned())
    }

    /// Every tab in a container and its folders, depth first.
    pub fn tab_ids(&self, container: CoreSidebarContainer) -> Vec<String> {
        self.read(|tree| tree.tab_ids(&container))
    }

    /// The folder and every folder inside it.
    pub fn descendant_folder_ids(&self, folder_id: String) -> Vec<String> {
        self.read(|tree| tree.descendant_folder_ids(&folder_id))
    }

    /// Favorites, then each Space's pinned tabs and other tabs, then any tab the tree does not show.
    pub fn ordered_tab_ids(&self) -> Vec<String> {
        self.read(Tree::ordered_tab_ids)
    }

    /// The folders as the tree holds them: the layout's in its order, then any set since.
    pub fn folders(&self) -> Vec<CoreSidebarFolder> {
        self.read(|tree| tree.folders_in_order(&tree.folder_order))
    }

    pub fn set_folder(&self, folder: CoreSidebarFolder) {
        self.write(|tree| {
            if !tree.folders.contains_key(&folder.id) {
                tree.folder_order.push(folder.id.clone());
            }
            tree.folders.insert(folder.id.clone(), folder);
        });
    }

    pub fn remove_folder(&self, folder_id: String) {
        self.write(|tree| {
            tree.folders.remove(&folder_id);
            tree.folder_order.retain(|id| *id != folder_id);
        });
    }

    /// Ranks every pinned tab and folder by its place among its siblings, keeping ranks already set when
    /// `preserving_existing`; other tabs lose theirs. Returns the tabs with their ranks.
    pub fn assign_pinned_ranks(&self, tabs: Vec<CoreSidebarTab>, preserving_existing: bool) -> Vec<CoreSidebarTab> {
        let mut tabs = tabs;
        self.write(|tree| tree.assign_pinned_ranks(&mut tabs, preserving_existing));
        tabs
    }
}

#[uniffi::export(name = "core_sidebar_move_plan")]
pub fn sidebar_move_plan(
    layout: CoreSidebarLayout,
    drop: CoreSidebarDrop,
    moved: Option<Vec<CoreSidebarTab>>,
    moved_changes_more: bool,
) -> Option<CoreSidebarMovePlan> {
    move_plan(&layout, &drop, moved.as_deref(), moved_changes_more)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn rank(value: &Value) -> Option<f64> {
        match value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => match text.as_str() {
                "inf" => Some(f64::INFINITY),
                "nan" => Some(f64::NAN),
                "-0" => Some(-0.0),
                _ => None,
            },
            _ => None,
        }
    }

    fn rank_value(rank: Option<f64>) -> Value {
        match rank {
            None => Value::Null,
            Some(rank) if rank.is_nan() => json!("nan"),
            Some(rank) if rank.is_infinite() => json!("inf"),
            Some(rank) if rank == 0.0 && rank.is_sign_negative() => json!("-0"),
            Some(rank) => json!(rank),
        }
    }

    fn placement(name: &str) -> CoreTabPlacement {
        match name {
            "app" => CoreTabPlacement::App,
            "spacePinned" => CoreTabPlacement::SpacePinned,
            _ => CoreTabPlacement::Temporary,
        }
    }

    fn placement_name(placement: CoreTabPlacement) -> &'static str {
        match placement {
            CoreTabPlacement::App => "app",
            CoreTabPlacement::SpacePinned => "spacePinned",
            CoreTabPlacement::Temporary => "temporary",
        }
    }

    fn container(value: &Value) -> CoreSidebarContainer {
        CoreSidebarContainer {
            section: match value["section"].as_str().unwrap() {
                "app" => CoreSidebarSection::App,
                "pinned" => CoreSidebarSection::SpacePinned,
                _ => CoreSidebarSection::Temporary,
            },
            space_id: value["space"].as_str().map(str::to_owned),
            folder_id: value["folder"].as_str().map(str::to_owned),
        }
    }

    fn container_value(container: &CoreSidebarContainer) -> Value {
        let section = match container.section {
            CoreSidebarSection::App => "app",
            CoreSidebarSection::SpacePinned => "pinned",
            CoreSidebarSection::Temporary => "temporary",
        };
        json!({"section": section, "space": container.space_id, "folder": container.folder_id})
    }

    fn key(container: &Value) -> String {
        let part = |value: &Value| value.as_str().map_or_else(|| "<null>".to_owned(), str::to_owned);
        format!("{}|{}|{}", part(&container["section"]), part(&container["space"]), part(&container["folder"]))
    }

    fn item(value: &Value) -> CoreSidebarItem {
        let id = value["id"].as_str().unwrap().to_owned();
        if value["kind"] == "tab" { CoreSidebarItem::Tab { id } } else { CoreSidebarItem::Folder { id } }
    }

    fn item_value(item: &CoreSidebarItem) -> Value {
        match item {
            CoreSidebarItem::Tab { id } => json!({"kind": "tab", "id": id}),
            CoreSidebarItem::Folder { id } => json!({"kind": "folder", "id": id}),
        }
    }

    fn tab_value(tab: &CoreSidebarTab, pinned_url: &Value) -> Value {
        json!({"id": tab.id, "space": tab.space_id, "placement": placement_name(tab.placement),
            "folder": tab.pinned_folder_id, "rank": rank_value(tab.pinned_sibling_rank), "pinnedURL": pinned_url})
    }

    fn folder_value(folder: &CoreSidebarFolder) -> Value {
        json!({"id": folder.id, "space": folder.space_id, "parent": folder.parent_folder_id,
            "expanded": folder.is_expanded, "rank": rank_value(folder.pinned_sibling_rank)})
    }

    /// Numbers compared by value, so `1` and `1.0` agree.
    fn same(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len()
                    && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
            }
            _ => left == right,
        }
    }

    /// The tree and drop plans the Swift sidebar model made for made-up sidebars
    /// (`tests/fixtures/sidebar-cases.json.gz`).
    #[test]
    fn trees_and_plans_match_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sidebar-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let tabs: Vec<CoreSidebarTab> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreSidebarTab {
                    id: tab["id"].as_str().unwrap().to_owned(),
                    space_id: tab["space"].as_str().unwrap().to_owned(),
                    placement: placement(tab["placement"].as_str().unwrap()),
                    pinned_folder_id: tab["folder"].as_str().map(str::to_owned),
                    pinned_sibling_rank: rank(&tab["rank"]),
                })
                .collect();
            let pinned_urls: HashMap<String, Value> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| (tab["id"].as_str().unwrap().to_owned(), tab["pinnedURL"].clone()))
                .collect();
            let locked: HashSet<String> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|tab| tab["locked"] == true)
                .map(|tab| tab["id"].as_str().unwrap().to_owned())
                .collect();
            let folders: Vec<CoreSidebarFolder> = case["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|folder| CoreSidebarFolder {
                    id: folder["id"].as_str().unwrap().to_owned(),
                    space_id: folder["space"].as_str().unwrap().to_owned(),
                    parent_folder_id: folder["parent"].as_str().map(str::to_owned),
                    is_expanded: folder["expanded"].as_bool().unwrap(),
                    pinned_sibling_rank: rank(&folder["rank"]),
                })
                .collect();
            let strings = |value: &Value| -> Vec<String> {
                value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
            };
            let layout = CoreSidebarLayout {
                space_ids: strings(&case["spaces"]),
                app_tab_ids: strings(&case["app"]),
                tabs: tabs.clone(),
                folders: folders.clone(),
            };
            let tree = CoreSidebarTree::new(layout.clone());
            let mut children: Vec<Value> = tree
                .children()
                .iter()
                .map(|entry| json!({"container": container_value(&entry.container), "items": entry.items.iter().map(item_value).collect::<Vec<_>>()}))
                .collect();
            children.sort_by_key(|entry| key(&entry["container"]));
            let mut parents: Vec<Value> = tabs
                .iter()
                .map(|tab| {
                    tree.container(CoreSidebarItem::Tab { id: tab.id.clone() })
                        .map_or(Value::Null, |container| container_value(&container))
                })
                .collect();
            parents.extend(folders.iter().map(|folder| {
                tree.container(CoreSidebarItem::Folder { id: folder.id.clone() })
                    .map_or(Value::Null, |container| container_value(&container))
            }));
            let tab_ids: Vec<Value> = want["containers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| json!(tree.tab_ids(container(value))))
                .collect();
            let descendants: Vec<Value> = folders
                .iter()
                .map(|folder| {
                    let mut ids = tree.descendant_folder_ids(folder.id.clone());
                    ids.sort_by(|left, right| crate::sync::text::order(left, right));
                    json!(ids)
                })
                .collect();
            let ranked: Vec<Value> = [false, true]
                .iter()
                .map(|preserving| {
                    let copy = tree.copy();
                    let ranked = copy.assign_pinned_ranks(tabs.clone(), *preserving);
                    let folders_after = copy.folders();
                    json!({
                        "tabs": ranked.iter().map(|tab| tab_value(tab, &pinned_urls[&tab.id])).collect::<Vec<_>>(),
                        "folders": folders.iter().map(|folder| folders_after.iter().find(|value| value.id == folder.id).map_or(Value::Null, folder_value)).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let plans: Vec<Value> = case["drops"]
                .as_array()
                .unwrap()
                .iter()
                .map(|drop| {
                    let drop = CoreSidebarDrop {
                        primary: item(&drop["primary"]),
                        tab_ids: strings(&drop["tabs"]),
                        container: container(&drop["container"]),
                        before_item: drop.get("before").map(item),
                    };
                    let mut moved_urls = pinned_urls.clone();
                    let mut changes_more = false;
                    // A folder's drop moves its tabs as they are; only dragged tabs take the target's terms.
                    let is_tab_drop = matches!(drop.primary, CoreSidebarItem::Tab { .. });
                    let moved: Option<Vec<CoreSidebarTab>> = drop
                        .tab_ids
                        .iter()
                        .filter(|_| is_tab_drop)
                        .filter_map(|id| tabs.iter().find(|tab| tab.id == *id))
                        .map(|tab| {
                            if locked.contains(&tab.id) {
                                return None;
                            }
                            let mut moved = tab.clone();
                            moved.placement = match drop.container.section {
                                CoreSidebarSection::App => CoreTabPlacement::App,
                                CoreSidebarSection::SpacePinned => CoreTabPlacement::SpacePinned,
                                CoreSidebarSection::Temporary => CoreTabPlacement::Temporary,
                            };
                            if let Some(space) = &drop.container.space_id {
                                moved.space_id = space.clone();
                            }
                            moved.pinned_folder_id = drop.container.folder_id.clone();
                            let old = pinned_urls[&tab.id].clone();
                            let new = if drop.container.section == CoreSidebarSection::SpacePinned {
                                if old.is_null() { json!(format!("pinned:{}", tab.id)) } else { old.clone() }
                            } else {
                                Value::Null
                            };
                            changes_more |= new != old;
                            moved_urls.insert(tab.id.clone(), new);
                            Some(moved)
                        })
                        .collect();
                    let plan = move_plan(&layout, &drop, moved.as_deref(), changes_more);
                    plan.map_or(Value::Null, |plan| {
                        json!({
                            "tabs": plan.tabs.iter().map(|tab| tab_value(tab, &moved_urls[&tab.id])).collect::<Vec<_>>(),
                            "folders": plan.folders.iter().map(folder_value).collect::<Vec<_>>(),
                        })
                    })
                })
                .collect();
            let got = json!({
                "children": children, "parents": parents, "containers": want["containers"], "tabIDs": tab_ids,
                "descendants": descendants, "ordered": tree.ordered_tab_ids(), "ranked": ranked, "plans": plans,
            });
            for field in ["children", "parents", "tabIDs", "descendants", "ordered", "ranked", "plans"] {
                if !same(&got[field], &want[field]) {
                    failures.push(format!("case {number} {field}: {} != {}", got[field], want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences:\n{}",
            failures.len(),
            failures.iter().take(6).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
