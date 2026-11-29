//! The sidebar's arrangement: Favorites, each Space's pinned tabs and folders, and its other tabs, as one tree
//! whose containers list their items in order. Visible rows and drops come from the same tree. A drop plan
//! moves tabs or a folder to a container before a sibling and gives every pinned item its rank.

use std::collections::HashSet;
use std::sync::Arc as Shared;

use crate::fasthash::{FastMap as HashMap, FastSet};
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

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSidebarItem {
    Tab { id: String },
    Folder { id: String },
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

/// No name: the app's container has no Space, a root container no folder.
const NONE: u32 = u32::MAX;

/// Every id the tree has seen, numbered, so containers and items are small copies.
#[derive(Clone, Default)]
struct Names {
    list: Vec<Shared<str>>,
    index: HashMap<Shared<str>, u32>,
}

impl Names {
    fn intern(&mut self, name: &str) -> u32 {
        if let Some(&number) = self.index.get(name) {
            return number;
        }
        let number = self.list.len() as u32;
        let shared: Shared<str> = Shared::from(name);
        self.list.push(shared.clone());
        self.index.insert(shared, number);
        number
    }

    fn find(&self, name: &str) -> Option<u32> {
        self.index.get(name).copied()
    }

    fn name(&self, number: u32) -> &str {
        &self.list[number as usize]
    }

    fn optional(&self, number: u32) -> Option<String> {
        (number != NONE).then(|| self.name(number).to_owned())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    section: CoreSidebarSection,
    space: u32,
    folder: u32,
}

impl Key {
    const APP: Key = Key { section: CoreSidebarSection::App, space: NONE, folder: NONE };

    fn pinned(space: u32, folder: u32) -> Self {
        Self { section: CoreSidebarSection::SpacePinned, space, folder }
    }

    fn temporary(space: u32) -> Self {
        Self { section: CoreSidebarSection::Temporary, space, folder: NONE }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Node {
    Tab(u32),
    Folder(u32),
}

#[derive(Clone, Copy, PartialEq)]
struct TabState {
    id: u32,
    space: u32,
    placement: CoreTabPlacement,
    folder: u32,
    rank: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
struct FolderState {
    space: u32,
    parent: u32,
    expanded: bool,
    rank: Option<f64>,
}

#[derive(Clone, Default)]
struct Tree {
    names: Names,
    spaces: Vec<u32>,
    tabs: Vec<TabState>,
    children: HashMap<Key, Vec<Node>>,
    /// Containers in the order they were made, so every walk over them is the same each time.
    container_order: Vec<Key>,
    folders: HashMap<u32, FolderState>,
    folder_order: Vec<u32>,
    parents: HashMap<Node, Key>,
}

impl Tree {
    fn ensure(&mut self, key: Key) -> &mut Vec<Node> {
        if !self.children.contains_key(&key) {
            self.container_order.push(key);
            self.children.insert(key, Vec::new());
        }
        self.children.get_mut(&key).expect("the container was just made")
    }

    fn append(&mut self, node: Node, key: Key) {
        let items = self.ensure(key);
        if !items.contains(&node) {
            items.push(node);
        }
    }

    fn set(&mut self, key: Key, items: Vec<Node>) {
        *self.ensure(key) = items;
    }

    fn new(layout: &CoreSidebarLayout) -> Self {
        let mut tree = Tree::default();
        tree.spaces = layout.space_ids.iter().map(|space| tree.names.intern(space)).collect();
        for folder in &layout.folders {
            let id = tree.names.intern(&folder.id);
            let state = FolderState {
                space: tree.names.intern(&folder.space_id),
                parent: folder.parent_folder_id.as_deref().map_or(NONE, |parent| tree.names.intern(parent)),
                expanded: folder.is_expanded,
                rank: folder.pinned_sibling_rank,
            };
            if tree.folders.insert(id, state).is_none() {
                tree.folder_order.push(id);
            }
        }
        tree.tabs = layout
            .tabs
            .iter()
            .map(|tab| TabState {
                id: tree.names.intern(&tab.id),
                space: tree.names.intern(&tab.space_id),
                placement: tab.placement,
                folder: tab.pinned_folder_id.as_deref().map_or(NONE, |folder| tree.names.intern(folder)),
                rank: tab.pinned_sibling_rank,
            })
            .collect();
        let app: Vec<Node> = layout.app_tab_ids.iter().map(|id| Node::Tab(tree.names.intern(id))).collect();
        tree.set(Key::APP, app);
        for space in tree.spaces.clone() {
            tree.set(Key::pinned(space, NONE), Vec::new());
            let temporary = tree
                .tabs
                .iter()
                .filter(|tab| tab.space == space && tab.placement == CoreTabPlacement::Temporary)
                .map(|tab| Node::Tab(tab.id))
                .collect();
            tree.set(Key::temporary(space), temporary);
        }
        for id in tree.folder_order.clone() {
            let space = tree.folders[&id].space;
            tree.set(Key::pinned(space, id), Vec::new());
        }
        // A folder links to the same parent for every tab inside it (they share its Space), so each folder's
        // chain is walked once.
        let mut linked = FastSet::default();
        for tab in tree.tabs.clone().into_iter().filter(|tab| tab.placement == CoreTabPlacement::SpacePinned) {
            let folder =
                if tab.folder != NONE && tree.folders.get(&tab.folder).map(|folder| folder.space) == Some(tab.space) {
                    tab.folder
                } else {
                    NONE
                };
            let mut key = Key::pinned(tab.space, folder);
            // A tab is listed once, so it skips the search for itself.
            tree.ensure(key).push(Node::Tab(tab.id));
            while key.folder != NONE {
                let id = key.folder;
                let Some(state) = tree.folders.get(&id).copied() else { break };
                if !linked.insert(id) {
                    break;
                }
                let parent = if state.parent != NONE
                    && tree.folders.get(&state.parent).is_some_and(|parent| parent.space == tab.space)
                {
                    state.parent
                } else {
                    NONE
                };
                let parent_key = Key::pinned(tab.space, parent);
                tree.append(Node::Folder(id), parent_key);
                key = parent_key;
            }
        }
        // Legacy snapshots infer populated folders from their first descendant. Empty folders are independent
        // identities and follow those known items.
        for id in tree.folder_order.clone() {
            let state = tree.folders[&id];
            let parent = if state.parent != NONE
                && state.parent != id
                && tree.folders.get(&state.parent).is_some_and(|parent| parent.space == state.space)
            {
                state.parent
            } else {
                NONE
            };
            tree.append(Node::Folder(id), Key::pinned(state.space, parent));
        }
        let tab_ranks: HashMap<u32, Option<f64>> = tree.tabs.iter().map(|tab| (tab.id, tab.rank)).collect();
        for key in tree.container_order.clone() {
            if key.section != CoreSidebarSection::SpacePinned {
                continue;
            }
            let Some(items) = tree.children.get(&key) else { continue };
            let mut ranked: Vec<(f64, Node)> = items
                .iter()
                .enumerate()
                .map(|(index, node)| {
                    let explicit = match node {
                        Node::Tab(id) => tab_ranks.get(id).copied().flatten(),
                        Node::Folder(id) => tree.folders.get(id).and_then(|folder| folder.rank),
                    };
                    (explicit.filter(|rank| rank.is_finite()).unwrap_or(index as f64), *node)
                })
                .collect();
            // Swift compares ranks with `<`, so 0 and -0 tie and fall back to "folder:<id>" < "tab:<id>".
            let names = &tree.names;
            ranked.sort_by(|left, right| {
                if left.0 == right.0 {
                    match (left.1, right.1) {
                        (Node::Folder(a), Node::Folder(b)) | (Node::Tab(a), Node::Tab(b)) => {
                            crate::sync::text::order(names.name(a), names.name(b))
                        }
                        (Node::Folder(_), Node::Tab(_)) => std::cmp::Ordering::Less,
                        (Node::Tab(_), Node::Folder(_)) => std::cmp::Ordering::Greater,
                    }
                } else if left.0 < right.0 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            });
            let sorted = ranked.into_iter().map(|(_, node)| node).collect();
            tree.children.insert(key, sorted);
        }
        tree.index_parents();
        tree
    }

    fn index_parents(&mut self) {
        self.parents.clear();
        for key in &self.container_order {
            for node in self.children.get(key).into_iter().flatten() {
                self.parents.insert(*node, *key);
            }
        }
    }

    // MARK: Names at the boundary

    fn key(&self, container: &CoreSidebarContainer) -> Option<Key> {
        let space = match &container.space_id {
            Some(space) => self.names.find(space)?,
            None => NONE,
        };
        let folder = match &container.folder_id {
            Some(folder) => self.names.find(folder)?,
            None => NONE,
        };
        Some(Key { section: container.section, space, folder })
    }

    fn intern_key(&mut self, container: &CoreSidebarContainer) -> Key {
        let space = container.space_id.as_deref().map_or(NONE, |space| self.names.intern(space));
        let folder = container.folder_id.as_deref().map_or(NONE, |folder| self.names.intern(folder));
        Key { section: container.section, space, folder }
    }

    fn container(&self, key: Key) -> CoreSidebarContainer {
        CoreSidebarContainer {
            section: key.section,
            space_id: self.names.optional(key.space),
            folder_id: self.names.optional(key.folder),
        }
    }

    fn node(&self, item: &CoreSidebarItem) -> Option<Node> {
        match item {
            CoreSidebarItem::Tab { id } => self.names.find(id).map(Node::Tab),
            CoreSidebarItem::Folder { id } => self.names.find(id).map(Node::Folder),
        }
    }

    fn intern_node(&mut self, item: &CoreSidebarItem) -> Node {
        match item {
            CoreSidebarItem::Tab { id } => Node::Tab(self.names.intern(id)),
            CoreSidebarItem::Folder { id } => Node::Folder(self.names.intern(id)),
        }
    }

    fn item(&self, node: Node) -> CoreSidebarItem {
        match node {
            Node::Tab(id) => CoreSidebarItem::Tab { id: self.names.name(id).to_owned() },
            Node::Folder(id) => CoreSidebarItem::Folder { id: self.names.name(id).to_owned() },
        }
    }

    fn folder(&self, id: u32) -> Option<CoreSidebarFolder> {
        let state = self.folders.get(&id)?;
        Some(CoreSidebarFolder {
            id: self.names.name(id).to_owned(),
            space_id: self.names.name(state.space).to_owned(),
            parent_folder_id: self.names.optional(state.parent),
            is_expanded: state.expanded,
            pinned_sibling_rank: state.rank,
        })
    }

    fn tab(&self, state: &TabState) -> CoreSidebarTab {
        CoreSidebarTab {
            id: self.names.name(state.id).to_owned(),
            space_id: self.names.name(state.space).to_owned(),
            placement: state.placement,
            pinned_folder_id: self.names.optional(state.folder),
            pinned_sibling_rank: state.rank,
        }
    }

    // MARK: Reading

    fn items(&self, key: Key) -> &[Node] {
        self.children.get(&key).map_or(&[], Vec::as_slice)
    }

    fn tab_nodes(&self, key: Key, output: &mut Vec<u32>) {
        fn collect(tree: &Tree, key: Key, visited: &mut FastSet<u32>, output: &mut Vec<u32>) {
            for node in tree.items(key) {
                match *node {
                    Node::Tab(id) => output.push(id),
                    Node::Folder(id) => {
                        let Some(folder) = tree.folders.get(&id) else { continue };
                        if visited.insert(id) {
                            collect(tree, Key::pinned(folder.space, id), visited, output);
                        }
                    }
                }
            }
        }
        collect(self, key, &mut FastSet::default(), output);
    }

    fn descendants(&self, folder: u32) -> Vec<u32> {
        fn collect(tree: &Tree, id: u32, result: &mut Vec<u32>, seen: &mut FastSet<u32>) {
            if !seen.insert(id) {
                return;
            }
            result.push(id);
            let Some(folder) = tree.folders.get(&id) else { return };
            for node in tree.items(Key::pinned(folder.space, id)) {
                if let Node::Folder(child) = *node {
                    collect(tree, child, result, seen);
                }
            }
        }
        let mut result = Vec::new();
        collect(self, folder, &mut result, &mut FastSet::default());
        result
    }

    fn ordered_tabs(&self) -> Vec<u32> {
        let mut ids = Vec::with_capacity(self.tabs.len());
        self.tab_nodes(Key::APP, &mut ids);
        for &space in &self.spaces {
            self.tab_nodes(Key::pinned(space, NONE), &mut ids);
            self.tab_nodes(Key::temporary(space), &mut ids);
        }
        let seen: FastSet<u32> = ids.iter().copied().collect();
        ids.extend(self.tabs.iter().map(|tab| tab.id).filter(|id| !seen.contains(id)));
        ids
    }

    /// Ranks every pinned item by its place among its siblings; other tabs lose their rank.
    fn assign_pinned_ranks(&mut self, tabs: &mut [TabState], preserving_existing: bool) {
        let indices: HashMap<u32, usize> = tabs.iter().enumerate().map(|(index, tab)| (tab.id, index)).collect();
        for tab in tabs.iter_mut().filter(|tab| tab.placement != CoreTabPlacement::SpacePinned) {
            tab.rank = None;
        }
        for key in self.container_order.clone() {
            if key.section != CoreSidebarSection::SpacePinned {
                continue;
            }
            for (rank, node) in self.items(key).to_vec().into_iter().enumerate() {
                match node {
                    Node::Tab(id) => {
                        if let Some(&index) = indices.get(&id)
                            && (!preserving_existing || tabs[index].rank.is_none())
                        {
                            tabs[index].rank = Some(rank as f64);
                        }
                    }
                    Node::Folder(id) => {
                        if let Some(folder) = self.folders.get_mut(&id)
                            && (!preserving_existing || folder.rank.is_none())
                        {
                            folder.rank = Some(rank as f64);
                        }
                    }
                }
            }
        }
    }

    fn tab_state(&mut self, tab: &CoreSidebarTab) -> TabState {
        TabState {
            id: self.names.intern(&tab.id),
            space: self.names.intern(&tab.space_id),
            placement: tab.placement,
            folder: tab.pinned_folder_id.as_deref().map_or(NONE, |folder| self.names.intern(folder)),
            rank: tab.pinned_sibling_rank,
        }
    }

    fn children_list(&self) -> Vec<CoreSidebarContainerItems> {
        self.container_order
            .iter()
            .filter_map(|key| {
                self.children.get(key).map(|items| CoreSidebarContainerItems {
                    container: self.container(*key),
                    items: items.iter().map(|node| self.item(*node)).collect(),
                })
            })
            .collect()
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
    let original_order = tree.ordered_tabs();
    let original_children = tree.children.clone();
    let original_folders = tree.folders.clone();
    let target = &drop.container;
    if target.section != CoreSidebarSection::App
        && !target.space_id.as_ref().is_some_and(|space| layout.space_ids.contains(space))
    {
        return None;
    }
    let target_key = tree.intern_key(target);
    if target_key.folder != NONE
        && (target.section != CoreSidebarSection::SpacePinned
            || tree.folders.get(&target_key.folder).map(|folder| folder.space) != Some(target_key.space))
    {
        return None;
    }
    let siblings = tree.items(target_key).to_vec();
    let before = match &drop.before_item {
        Some(item) => Some(tree.node(item).filter(|node| siblings.contains(node))?),
        None => None,
    };
    let original_index =
        before.and_then(|node| siblings.iter().position(|item| *item == node)).unwrap_or(siblings.len());
    let payload: FastSet<u32> = drop.tab_ids.iter().map(|id| tree.names.intern(id)).collect();
    let mut states: Vec<TabState> = tree.tabs.clone();
    let index_of: HashMap<u32, usize> = states.iter().enumerate().map(|(index, tab)| (tab.id, index)).collect();
    // Swift compares every tab with `==`, and a NaN rank never equals itself.
    let mut tabs_changed = states.iter().any(|tab| tab.rank.is_some_and(f64::is_nan));
    let moving_items: Vec<Node> = match &drop.primary {
        CoreSidebarItem::Tab { id: primary } => {
            let primary = tree.names.intern(primary);
            if !payload.contains(&primary)
                || payload.is_empty()
                || (payload.len() != 1 && target.section == CoreSidebarSection::App)
            {
                return None;
            }
            let items: Vec<Node> =
                tree.ordered_tabs().into_iter().filter(|id| payload.contains(id)).map(Node::Tab).collect();
            if items.len() != payload.len() {
                return None;
            }
            let moved = moved?;
            for &id in &payload {
                let name = tree.names.name(id).to_owned();
                let transformed = moved.iter().find(|tab| tab.id == name)?;
                let state = tree.tab_state(transformed);
                let index = *index_of.get(&id)?;
                // Ranks compare as Swift's `==` does: a NaN rank is never equal, even to itself.
                tabs_changed |= state != states[index];
                states[index] = state;
            }
            items
        }
        CoreSidebarItem::Folder { id } => {
            if target.section != CoreSidebarSection::SpacePinned {
                return None;
            }
            let id = tree.names.find(id)?;
            let folder = *tree.folders.get(&id)?;
            let descendants = tree.descendants(id);
            if target_key.folder != NONE && descendants.contains(&target_key.folder) {
                return None;
            }
            let mut inside = Vec::new();
            tree.tab_nodes(Key::pinned(folder.space, id), &mut inside);
            if inside.into_iter().collect::<FastSet<u32>>() != payload {
                return None;
            }
            let space = target_key.space;
            for &descendant in &descendants {
                let Some(mut value) = tree.folders.get(&descendant).copied() else { continue };
                let old_key = Key::pinned(value.space, descendant);
                value.space = space;
                if descendant == id {
                    value.parent = target_key.folder;
                    if target_key.folder != NONE {
                        value.expanded = true;
                    }
                }
                tree.folders.insert(descendant, value);
                let contents = tree.children.remove(&old_key).unwrap_or_default();
                tree.set(Key::pinned(space, descendant), contents);
            }
            for &tab_id in &payload {
                if let Some(&index) = index_of.get(&tab_id) {
                    tabs_changed |= states[index].space != space;
                    states[index].space = space;
                }
            }
            vec![Node::Folder(id)]
        }
    };
    let moving: FastSet<Node> = moving_items.iter().copied().collect();
    let index = siblings[..original_index].iter().filter(|node| !moving.contains(node)).count();
    for items in tree.children.values_mut() {
        items.retain(|node| !moving.contains(node));
    }
    let length = tree.items(target_key).len();
    let position = index.min(length);
    let target_items = tree.ensure(target_key);
    for (offset, node) in moving_items.iter().enumerate() {
        target_items.insert(position + offset, *node);
    }
    let ordered = tree.ordered_tabs();
    if ordered.iter().collect::<HashSet<_>>().len() != layout.tabs.len() || ordered.len() != layout.tabs.len() {
        return None;
    }
    let mut tabs: Vec<TabState> =
        ordered.iter().filter_map(|id| index_of.get(id).map(|&index| states[index])).collect();
    let container_changed = tree.folder_order.iter().any(|id| {
        let (Some(now), Some(before)) = (tree.folders.get(id), original_folders.get(id)) else { return false };
        now.space != before.space || now.parent != before.parent
    });
    // Auto-expanding a moved folder is presentation metadata, not a reason to turn dropping it back at its
    // own position into an actual move.
    if ordered == original_order
        && !tabs_changed
        && !moved_changes_more
        && !container_changed
        && tree.children == original_children
    {
        return None;
    }
    tree.assign_pinned_ranks(&mut tabs, false);
    Some(CoreSidebarMovePlan {
        tabs: tabs.iter().map(|tab| tree.tab(tab)).collect(),
        folders: tree.folder_order.iter().filter_map(|id| tree.folder(*id)).collect(),
    })
}

/// The tabs a closed folder shows under it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarRevealedTabs {
    pub folder_id: String,
    pub tab_ids: Vec<String>,
}

/// A row of a Space's pinned section, in sidebar order. Section indices count the Space's pinned tabs in the
/// order the platform passes them.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreSidebarPinnedRow {
    Folder {
        folder_id: String,
        /// The tabs directly inside it.
        child_count: u64,
        first_section_index: i64,
        after_section_index: i64,
        depth: u64,
        /// Closed with some of its tabs shown under it.
        shows_open_tabs: bool,
    },
    Tab {
        tab_id: String,
        section_index: u64,
        pinned_folder_id: Option<String>,
        folder_child_index: Option<u64>,
        depth: u64,
    },
}

/// The selected tab and the folder it is pinned in.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSidebarSelection {
    pub tab_id: String,
    pub pinned_folder_id: Option<String>,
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
            let entries: Vec<(Key, Vec<Node>)> = children
                .iter()
                .map(|entry| {
                    let key = tree.intern_key(&entry.container);
                    (key, entry.items.iter().map(|item| tree.intern_node(item)).collect())
                })
                .collect();
            let listed: FastSet<Key> = entries.iter().map(|(key, _)| *key).collect();
            tree.children.retain(|key, _| listed.contains(key));
            tree.container_order.retain(|key| listed.contains(key));
            for (key, items) in entries {
                tree.set(key, items);
            }
            tree.index_parents();
        });
    }

    pub fn set_items(&self, container: CoreSidebarContainer, items: Vec<CoreSidebarItem>) {
        self.write(|tree| {
            let key = tree.intern_key(&container);
            let nodes = items.iter().map(|item| tree.intern_node(item)).collect();
            tree.set(key, nodes);
            tree.index_parents();
        });
    }

    pub fn items(&self, container: CoreSidebarContainer) -> Vec<CoreSidebarItem> {
        self.read(|tree| {
            tree.key(&container)
                .map_or_else(Vec::new, |key| tree.items(key).iter().map(|node| tree.item(*node)).collect())
        })
    }

    pub fn container(&self, item: CoreSidebarItem) -> Option<CoreSidebarContainer> {
        self.read(|tree| tree.node(&item).and_then(|node| tree.parents.get(&node)).map(|key| tree.container(*key)))
    }

    /// Every tab in a container and its folders, depth first.
    pub fn tab_ids(&self, container: CoreSidebarContainer) -> Vec<String> {
        self.read(|tree| {
            let mut ids = Vec::new();
            if let Some(key) = tree.key(&container) {
                tree.tab_nodes(key, &mut ids);
            }
            ids.into_iter().map(|id| tree.names.name(id).to_owned()).collect()
        })
    }

    /// The folder and every folder inside it.
    pub fn descendant_folder_ids(&self, folder_id: String) -> Vec<String> {
        self.write(|tree| {
            let id = tree.names.intern(&folder_id);
            tree.descendants(id).into_iter().map(|id| tree.names.name(id).to_owned()).collect()
        })
    }

    /// A Space's pinned root rows once `tab_ids` move into the new folder `folder_id`: the tabs leave the root,
    /// and the folder takes the place of the first row holding one of them, a tab or a folder with one inside,
    /// or goes last.
    pub fn roots_with_new_folder(
        &self,
        space_id: String,
        tab_ids: Vec<String>,
        folder_id: String,
    ) -> Vec<CoreSidebarItem> {
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.clone()),
            folder_id: None,
        };
        let roots = self.items(root);
        roots_with_new_folder(&roots, &tab_ids, folder_id, |folder| {
            self.tab_ids(CoreSidebarContainer {
                section: CoreSidebarSection::SpacePinned,
                space_id: Some(space_id.clone()),
                folder_id: Some(folder.to_owned()),
            })
        })
    }

    /// A Space's pinned rows in order: folders, the children of open ones, and the tabs closed ones reveal
    /// (`revealed`, plus the selected tab). `pinned_tab_ids` are the Space's pinned tabs; rows for other tabs
    /// are left out.
    pub fn pinned_rows(
        &self,
        space_id: String,
        pinned_tab_ids: Vec<String>,
        revealed: Vec<CoreSidebarRevealedTabs>,
        selected: Option<CoreSidebarSelection>,
    ) -> Vec<CoreSidebarPinnedRow> {
        let indices: HashMap<&str, usize> =
            pinned_tab_ids.iter().enumerate().map(|(index, id)| (id.as_str(), index)).collect();
        let expanded: HashMap<String, bool> =
            self.folders().into_iter().map(|folder| (folder.id, folder.is_expanded)).collect();
        let container = |folder_id: Option<&str>| CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.clone()),
            folder_id: folder_id.map(str::to_owned),
        };
        let mut rows = Vec::new();
        let mut visited: HashSet<String> = HashSet::new();
        self.append_pinned_rows(
            &mut rows,
            &mut visited,
            &container,
            None,
            0,
            &indices,
            &expanded,
            &revealed,
            selected.as_ref(),
        );
        rows
    }

    /// Favorites, then each Space's pinned tabs and other tabs, then any tab the tree does not show.
    pub fn ordered_tab_ids(&self) -> Vec<String> {
        self.read(|tree| tree.ordered_tabs().into_iter().map(|id| tree.names.name(id).to_owned()).collect())
    }

    /// The folders as the tree holds them: the layout's in its order, then any set since.
    pub fn folders(&self) -> Vec<CoreSidebarFolder> {
        self.read(|tree| tree.folder_order.iter().filter_map(|id| tree.folder(*id)).collect())
    }

    pub fn set_folder(&self, folder: CoreSidebarFolder) {
        self.write(|tree| {
            let id = tree.names.intern(&folder.id);
            let state = FolderState {
                space: tree.names.intern(&folder.space_id),
                parent: folder.parent_folder_id.as_deref().map_or(NONE, |parent| tree.names.intern(parent)),
                expanded: folder.is_expanded,
                rank: folder.pinned_sibling_rank,
            };
            if tree.folders.insert(id, state).is_none() {
                tree.folder_order.push(id);
            }
        });
    }

    pub fn remove_folder(&self, folder_id: String) {
        self.write(|tree| {
            if let Some(id) = tree.names.find(&folder_id) {
                tree.folders.remove(&id);
                tree.folder_order.retain(|folder| *folder != id);
            }
        });
    }

    /// Ranks every pinned tab and folder by its place among its siblings, keeping ranks already set when
    /// `preserving_existing`; other tabs lose theirs. Returns the tabs with their ranks.
    pub fn assign_pinned_ranks(&self, tabs: Vec<CoreSidebarTab>, preserving_existing: bool) -> Vec<CoreSidebarTab> {
        self.write(|tree| {
            let mut states: Vec<TabState> = tabs.iter().map(|tab| tree.tab_state(tab)).collect();
            tree.assign_pinned_ranks(&mut states, preserving_existing);
            tabs.into_iter()
                .zip(states)
                .map(|(mut tab, state)| {
                    tab.pinned_sibling_rank = state.rank;
                    tab
                })
                .collect()
        })
    }
}

impl CoreSidebarTree {
    #[allow(clippy::too_many_arguments, reason = "the walk carries the section's lookups down each folder")]
    fn append_pinned_rows(
        &self,
        rows: &mut Vec<CoreSidebarPinnedRow>,
        visited: &mut HashSet<String>,
        container: &dyn Fn(Option<&str>) -> CoreSidebarContainer,
        folder_id: Option<&str>,
        depth: u64,
        indices: &HashMap<&str, usize>,
        expanded: &HashMap<String, bool>,
        revealed: &[CoreSidebarRevealedTabs],
        selected: Option<&CoreSidebarSelection>,
    ) {
        let items = self.items(container(folder_id));
        let tabs_in = |items: &[CoreSidebarItem]| -> Vec<String> {
            items
                .iter()
                .filter_map(|item| match item {
                    CoreSidebarItem::Tab { id } => Some(id.clone()),
                    CoreSidebarItem::Folder { .. } => None,
                })
                .collect()
        };
        let direct_tabs = tabs_in(&items);
        for item in &items {
            match item {
                CoreSidebarItem::Tab { id } => {
                    let Some(index) = indices.get(id.as_str()) else { continue };
                    rows.push(CoreSidebarPinnedRow::Tab {
                        tab_id: id.clone(),
                        section_index: *index as u64,
                        pinned_folder_id: folder_id.map(str::to_owned),
                        folder_child_index: folder_id
                            .and_then(|_| direct_tabs.iter().position(|other| other == id))
                            .map(|index| index as u64),
                        depth,
                    });
                }
                CoreSidebarItem::Folder { id } => {
                    let Some(is_expanded) = expanded.get(id).copied() else { continue };
                    if !visited.insert(id.clone()) {
                        continue;
                    }
                    let child = container(Some(id));
                    let child_indices: Vec<i64> = self
                        .tab_ids(child.clone())
                        .iter()
                        .filter_map(|tab| indices.get(tab.as_str()))
                        .map(|index| *index as i64)
                        .collect();
                    let first = child_indices.iter().min().copied().unwrap_or(0);
                    let after = child_indices.iter().max().copied().unwrap_or(first - 1) + 1;
                    let children = tabs_in(&self.items(child));
                    let mut revealed_rows = Vec::new();
                    if !is_expanded {
                        let mut shown: HashSet<&str> = revealed
                            .iter()
                            .filter(|entry| entry.folder_id == *id)
                            .flat_map(|entry| entry.tab_ids.iter().map(String::as_str))
                            .collect();
                        if let Some(selected) =
                            selected.filter(|selected| selected.pinned_folder_id.as_deref() == Some(id))
                        {
                            shown.insert(&selected.tab_id);
                        }
                        for (child_index, child_id) in children.iter().enumerate() {
                            if !shown.contains(child_id.as_str()) {
                                continue;
                            }
                            let Some(index) = indices.get(child_id.as_str()) else { continue };
                            revealed_rows.push(CoreSidebarPinnedRow::Tab {
                                tab_id: child_id.clone(),
                                section_index: *index as u64,
                                pinned_folder_id: Some(id.clone()),
                                folder_child_index: Some(child_index as u64),
                                depth: depth + 1,
                            });
                        }
                    }
                    rows.push(CoreSidebarPinnedRow::Folder {
                        folder_id: id.clone(),
                        child_count: children.len() as u64,
                        first_section_index: first,
                        after_section_index: after,
                        depth,
                        shows_open_tabs: !revealed_rows.is_empty(),
                    });
                    if is_expanded {
                        self.append_pinned_rows(
                            rows,
                            visited,
                            container,
                            Some(id),
                            depth + 1,
                            indices,
                            expanded,
                            revealed,
                            selected,
                        );
                    } else {
                        rows.extend(revealed_rows);
                    }
                }
            }
        }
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

/// Root rows once tabs move into a new folder; `folder_tabs` gives the tabs inside a folder, nested ones too.
pub(crate) fn roots_with_new_folder(
    roots: &[CoreSidebarItem],
    tab_ids: &[String],
    folder_id: String,
    folder_tabs: impl Fn(&str) -> Vec<String>,
) -> Vec<CoreSidebarItem> {
    let selected: FastSet<String> = tab_ids.iter().map(|id| crate::sync::text::canonical(id).into_owned()).collect();
    let is_selected = |id: &str| selected.contains(crate::sync::text::canonical(id).as_ref());
    let moving = |item: &CoreSidebarItem| matches!(item, CoreSidebarItem::Tab { id } if is_selected(id));
    let insertion = roots
        .iter()
        .position(|item| match item {
            CoreSidebarItem::Tab { id } => is_selected(id),
            CoreSidebarItem::Folder { id } => folder_tabs(id).iter().any(|tab| is_selected(tab)),
        })
        .unwrap_or(roots.len());
    let before = roots[..insertion].iter().filter(|item| !moving(item)).count();
    let mut result: Vec<CoreSidebarItem> = roots.iter().filter(|item| !moving(item)).cloned().collect();
    result.insert(before.min(result.len()), CoreSidebarItem::Folder { id: folder_id });
    result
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
        let path = crate::manifest_dir().join("tests/fixtures/sidebar-cases.json.gz");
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

#[cfg(test)]
mod pinned_rows_tests;
