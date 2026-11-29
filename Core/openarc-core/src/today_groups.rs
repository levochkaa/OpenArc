//! Today tabs held together on the Mac: under a heading, as Tidy Tabs makes them, or in a folder that opens
//! and closes. Groups keep tabs by their sync identities, which last across launches, and their tabs stay next
//! to each other in Today. The platform keeps the groups with its window and reorders the tabs.
//!
//! Identities compare byte for byte, as everywhere in the core (`sync::text`); titles compare as Swift does.

use std::collections::{HashMap, HashSet};

use crate::bytes::Bytes;
use crate::sync::json::{self, Json, Keyed, Object};
use crate::sync::text::same;

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTodayGroup {
    pub id: String,
    pub space_id: String,
    pub title: String,
    pub tab_sync_ids: Vec<String>,
    /// A folder row instead of a heading; `None` in groups saved before folders.
    pub is_folder: Option<bool>,
    /// A closed folder shows only its row and its shown tab.
    pub is_collapsed: Option<bool>,
}

impl CoreTodayGroup {
    fn shows_as_folder(&self) -> bool {
        self.is_folder == Some(true)
    }
}

/// Swift's `==` on groups.
impl PartialEq for CoreTodayGroup {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.space_id == other.space_id
            && same(&self.title, &other.title)
            && self.tab_sync_ids == other.tab_sync_ids
            && self.is_folder == other.is_folder
            && self.is_collapsed == other.is_collapsed
    }
}

/// A Today tab, in sidebar order.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTodayTab {
    pub id: String,
    pub sync_id: String,
    pub space_id: String,
}

/// Groups after a change, and the new order of the Space's Today tabs by tab identity.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTodayGroupEdit {
    pub groups: Vec<CoreTodayGroup>,
    pub order: Vec<String>,
}

type Keys<'a> = HashSet<&'a str>;

fn keys<'a>(ids: impl IntoIterator<Item = &'a String>) -> Keys<'a> {
    ids.into_iter().map(String::as_str).collect()
}

// MARK: - Following a reordering

/// The tabs a reordering moved: all but the longest run kept in the old order. Tabs new to Today did not move.
#[uniffi::export(name = "core_today_moved_sync_ids")]
pub fn moved_sync_ids(old_order: Vec<String>, new_order: Vec<String>) -> Vec<String> {
    let (old, new): (Vec<&str>, Vec<&str>) =
        (old_order.iter().map(String::as_str).collect(), new_order.iter().map(String::as_str).collect());
    let mut moved: Vec<String> = moved(&old, &new).into_iter().map(str::to_owned).collect();
    moved.sort();
    moved
}

fn moved<'a>(old: &[&str], new: &[&'a str]) -> HashSet<&'a str> {
    let mut old_index: HashMap<&str, usize> = HashMap::with_capacity(old.len());
    for (index, id) in old.iter().enumerate() {
        old_index.entry(id).or_insert(index);
    }
    let sequence: Vec<(&str, usize)> =
        new.iter().filter_map(|id| old_index.get(id).map(|index| (*id, *index))).collect();
    // Longest increasing subsequence of old positions, by patience sorting.
    let mut tails: Vec<usize> = Vec::new();
    let mut tail_index: Vec<usize> = Vec::new();
    let mut parent = vec![usize::MAX; sequence.len()];
    for (position, (_, element)) in sequence.iter().enumerate() {
        let low = tails.partition_point(|tail| tail < element);
        if low > 0 {
            parent[position] = tail_index[low - 1];
        }
        if low == tails.len() {
            tails.push(*element);
            tail_index.push(position);
        } else {
            tails[low] = *element;
            tail_index[low] = position;
        }
    }
    let mut kept = HashSet::new();
    let mut cursor = tail_index.last().copied();
    while let Some(index) = cursor {
        kept.insert(sequence[index].0);
        cursor = (parent[index] != usize::MAX).then_some(parent[index]);
    }
    sequence.iter().map(|(id, _)| *id).filter(|id| !kept.contains(id)).collect()
}

/// A folder's members after a reordering: a moved tab between two members joins, a moved member away from the
/// others leaves, and what is still apart keeps only the longest run. `order` is the Space's Today tabs.
#[uniffi::export(name = "core_today_folder_members")]
pub fn today_folder_members(
    members: Vec<String>,
    order: Vec<String>,
    moved: Vec<String>,
    other_group_members: Vec<String>,
) -> Vec<String> {
    let order: Vec<&str> = order.iter().map(String::as_str).collect();
    let moved: HashSet<&str> = moved.iter().map(String::as_str).collect();
    let others: HashSet<&str> = other_group_members.iter().map(String::as_str).collect();
    folder_members(&members, &order, &moved, &others)
}

fn folder_members(members: &[String], order: &[&str], moved: &HashSet<&str>, others: &HashSet<&str>) -> Vec<String> {
    let mut in_folder: HashSet<&str> = members.iter().map(String::as_str).collect();
    if in_folder.is_empty() {
        return Vec::new();
    }
    for (index, id) in order.iter().enumerate() {
        if !moved.contains(id) {
            continue;
        }
        let counts = |other: &&&str| !moved.contains(**other) || in_folder.contains(**other);
        let before = order[..index].iter().rev().find(counts);
        let after = order[index + 1..].iter().find(counts);
        let member = |other: Option<&&str>| other.is_some_and(|other| in_folder.contains(other));
        let between = member(before) && member(after);
        if in_folder.contains(id) {
            let touches = (index > 0 && in_folder.contains(order[index - 1]))
                || (index + 1 < order.len() && in_folder.contains(order[index + 1]));
            if !touches {
                in_folder.remove(id);
            }
        } else if between && (!others.contains(id) || moved.contains(id)) {
            in_folder.insert(id);
        }
    }
    // The longest run of members stays; the rest leave.
    let (mut best_start, mut best_length, mut start, mut length) = (0, 0, 0, 0);
    for (index, id) in order.iter().enumerate() {
        if in_folder.contains(id) {
            if length == 0 {
                start = index;
            }
            length += 1;
            if length > best_length {
                (best_start, best_length) = (start, length);
            }
        } else {
            length = 0;
        }
    }
    order[best_start..best_start + best_length].iter().map(|id| (*id).to_owned()).collect()
}

fn by_space(spaces: &[CoreTodaySpace]) -> HashMap<&str, Vec<&str>> {
    let mut by_space: HashMap<&str, Vec<&str>> = HashMap::new();
    for space in spaces {
        by_space.entry(space.space_id.as_str()).or_default().extend(space.sync_ids.iter().map(String::as_str));
    }
    by_space
}

/// A Space's Today tabs by sync identity, in sidebar order.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTodaySpace {
    pub space_id: String,
    pub sync_ids: Vec<String>,
}

/// Keeps groups true to Today after a change: tabs that left Today or closed go, empty groups go, and a folder
/// follows drags. A tab dragged out of a folder leaves it; one dropped between two of its tabs joins. `today`
/// and `previous` are the Spaces' Today tabs after and before the change; `previous` is `None` when they did
/// not change. `None` when the groups stay as they are.
#[uniffi::export(name = "core_today_groups_pruned")]
pub fn groups_pruned(
    groups: Vec<CoreTodayGroup>,
    today: Vec<CoreTodaySpace>,
    previous: Option<Vec<CoreTodaySpace>>,
) -> Option<Vec<CoreTodayGroup>> {
    if groups.is_empty() {
        return None;
    }
    let today_by_space = by_space(&today);
    let old_by_space = previous.as_deref().map(by_space);
    let mut updated = groups.clone();
    for index in 0..updated.len() {
        let order: &[&str] = today_by_space.get(updated[index].space_id.as_str()).map_or(&[], Vec::as_slice);
        let present: HashSet<&str> = order.iter().copied().collect();
        updated[index].tab_sync_ids.retain(|id| present.contains(id.as_str()));
        if !updated[index].shows_as_folder() {
            continue;
        }
        let old = old_by_space
            .as_ref()
            .and_then(|old| old.get(updated[index].space_id.as_str()))
            .map_or(order, Vec::as_slice);
        let moved = moved(old, order);
        let others: HashSet<&str> = updated
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .flat_map(|(_, group)| group.tab_sync_ids.iter().map(String::as_str))
            .collect();
        let members = folder_members(&updated[index].tab_sync_ids, order, &moved, &others);
        updated[index].tab_sync_ids = members;
    }
    // A tab that joined a folder leaves the group it was in.
    for index in 0..updated.len() {
        if !updated[index].shows_as_folder() {
            continue;
        }
        let members: HashSet<String> = updated[index].tab_sync_ids.iter().cloned().collect();
        for (other, group) in updated.iter_mut().enumerate() {
            if other != index {
                group.tab_sync_ids.retain(|id| !members.contains(id));
            }
        }
    }
    updated.retain(|group| !group.tab_sync_ids.is_empty());
    (updated != groups).then_some(updated)
}

// MARK: - Edits

/// A folder of the chosen tabs where the first of them was: they leave the groups they were in and move
/// together. `today` is the Space's Today tabs. The platform reorders the tabs, then adds the folder with the
/// returned members. `None` without a chosen tab.
#[uniffi::export(name = "core_today_folder_created")]
pub fn folder_created(
    groups: Vec<CoreTodayGroup>,
    today: Vec<CoreTodayTab>,
    tab_ids: Vec<String>,
) -> Option<CoreTodayFolderPlan> {
    let chosen = keys(&tab_ids);
    let is_chosen = |tab: &CoreTodayTab| chosen.contains(tab.id.as_str());
    let members: Vec<&CoreTodayTab> = tab_ids.iter().filter_map(|id| today.iter().find(|tab| tab.id == *id)).collect();
    let first = today.iter().position(is_chosen)?;
    if members.is_empty() {
        return None;
    }
    let member_sync_ids = keys(members.iter().map(|tab| &tab.sync_id));
    let mut groups = groups;
    for group in &mut groups {
        group.tab_sync_ids.retain(|id| !member_sync_ids.contains(id.as_str()));
    }
    let mut order: Vec<String> = today.iter().filter(|tab| !is_chosen(tab)).map(|tab| tab.id.clone()).collect();
    let insertion = today[..first].iter().filter(|tab| !is_chosen(tab)).count();
    order.splice(insertion..insertion, members.iter().map(|tab| tab.id.clone()));
    Some(CoreTodayFolderPlan {
        edit: CoreTodayGroupEdit { groups, order },
        member_sync_ids: members.iter().map(|tab| tab.sync_id.clone()).collect(),
    })
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTodayFolderPlan {
    pub edit: CoreTodayGroupEdit,
    pub member_sync_ids: Vec<String>,
}

/// The order with `tab` right after the last of `members` in its Space, else first.
fn placed_after(today: &[CoreTodayTab], tab: &CoreTodayTab, members: &Keys) -> Vec<String> {
    let mut order: Vec<&CoreTodayTab> =
        today.iter().filter(|other| other.space_id == tab.space_id && other.id != tab.id).collect();
    let last = order.iter().rposition(|other| members.contains(other.sync_id.as_str()));
    order.insert(last.map_or(0, |last| last + 1), tab);
    order.into_iter().map(|tab| tab.id.clone()).collect()
}

/// Moves a Today tab to the end of a folder of its Space, opening the folder. `today` is every Today tab.
#[uniffi::export(name = "core_today_tab_moved_to_folder")]
pub fn tab_moved_to_folder(
    groups: Vec<CoreTodayGroup>,
    today: Vec<CoreTodayTab>,
    tab_id: String,
    folder_id: String,
) -> Option<CoreTodayGroupEdit> {
    let tab = today.iter().find(|tab| tab.id == tab_id)?;
    let folder = groups.iter().position(|group| group.id == folder_id && group.space_id == tab.space_id)?;
    let mut groups = groups;
    for group in &mut groups {
        group.tab_sync_ids.retain(|id| *id != tab.sync_id);
    }
    let order = placed_after(&today, tab, &keys(&groups[folder].tab_sync_ids));
    groups[folder].tab_sync_ids.push(tab.sync_id.clone());
    groups[folder].is_collapsed = Some(false);
    Some(CoreTodayGroupEdit { groups, order })
}

/// Takes a tab out of its Today group; it goes right below the group. `today` is every Today tab.
#[uniffi::export(name = "core_today_tab_removed_from_group")]
pub fn tab_removed_from_group(
    groups: Vec<CoreTodayGroup>,
    today: Vec<CoreTodayTab>,
    tab_id: String,
) -> Option<CoreTodayGroupEdit> {
    let tab = today.iter().find(|tab| tab.id == tab_id)?;
    let index = groups.iter().position(|group| group.tab_sync_ids.contains(&tab.sync_id))?;
    let order = placed_after(&today, tab, &keys(&groups[index].tab_sync_ids));
    let mut groups = groups;
    groups[index].tab_sync_ids.retain(|id| *id != tab.sync_id);
    Some(CoreTodayGroupEdit { groups, order })
}

/// A heading Tidy Tabs proposes, with the tabs under it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTidyGroup {
    pub title: String,
    pub tab_ids: Vec<String>,
}

/// Tidy Tabs: the Space's Today tabs in the proposed groups, in their order and under their headings, after
/// the rest, which stay as they were. `today` is the Space's Today tabs and `group_ids` one new identity per
/// proposed group. The edit's groups are the new headings, for `core_today_groups_regrouped` once the tabs
/// are in order. `None` when a proposal would leave out a tab.
#[uniffi::export(name = "core_today_groups_tidied")]
pub fn groups_tidied(
    today: Vec<CoreTodayTab>,
    space_id: String,
    proposals: Vec<CoreTidyGroup>,
    group_ids: Vec<String>,
) -> Option<CoreTodayGroupEdit> {
    let grouped: HashSet<&str> = proposals.iter().flat_map(|group| group.tab_ids.iter().map(String::as_str)).collect();
    let mut by_id: HashMap<&str, &CoreTodayTab> = HashMap::new();
    for tab in &today {
        by_id.entry(tab.id.as_str()).or_insert(tab);
    }
    let mut ordered: Vec<&CoreTodayTab> = today.iter().filter(|tab| !grouped.contains(tab.id.as_str())).collect();
    let mut groups = Vec::new();
    for (proposal, id) in proposals.iter().zip(&group_ids) {
        let members: Vec<&CoreTodayTab> =
            proposal.tab_ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect();
        if members.is_empty() {
            continue;
        }
        ordered.extend(&members);
        groups.push(CoreTodayGroup {
            id: id.clone(),
            space_id: space_id.clone(),
            title: proposal.title.clone(),
            tab_sync_ids: members.iter().map(|tab| tab.sync_id.clone()).collect(),
            is_folder: None,
            is_collapsed: None,
        });
    }
    (ordered.len() == today.len())
        .then(|| CoreTodayGroupEdit { groups, order: ordered.iter().map(|tab| tab.id.clone()).collect() })
}

/// The groups after Tidy Tabs: the Space's earlier headings go, folders stay without the tabs it moved, and
/// the new headings follow.
#[uniffi::export(name = "core_today_groups_regrouped")]
pub fn groups_regrouped(
    groups: Vec<CoreTodayGroup>,
    space_id: String,
    new_groups: Vec<CoreTodayGroup>,
) -> Vec<CoreTodayGroup> {
    let regrouped: HashSet<String> = new_groups.iter().flat_map(|group| group.tab_sync_ids.iter().cloned()).collect();
    groups
        .into_iter()
        .filter(|group| group.space_id != space_id || group.shows_as_folder())
        .filter_map(|mut group| {
            group.tab_sync_ids.retain(|id| !regrouped.contains(id));
            (!group.tab_sync_ids.is_empty()).then_some(group)
        })
        .chain(new_groups)
        .collect()
}

// MARK: - Storage

fn group(value: &serde_json::Value) -> json::Decoded<CoreTodayGroup> {
    let keys = Keyed::of(value)?;
    Ok(CoreTodayGroup {
        id: keys.decode("id", json::string)?,
        space_id: keys.decode("spaceID", json::string)?,
        title: keys.decode("title", json::string)?,
        tab_sync_ids: keys.decode("tabSyncIDs", json::strings)?,
        is_folder: keys.decode_if_present("isFolder", json::boolean)?,
        is_collapsed: keys.decode_if_present("isCollapsed", json::boolean)?,
    })
}

fn group_json(group: &CoreTodayGroup) -> Json {
    Object::new()
        .put("id", Json::string(&group.id))
        .put("spaceID", Json::string(&group.space_id))
        .put("title", Json::string(&group.title))
        .put("tabSyncIDs", Json::strings(&group.tab_sync_ids))
        .put_some("isFolder", group.is_folder.map(Json::Bool))
        .put_some("isCollapsed", group.is_collapsed.map(Json::Bool))
        .build()
}

/// The groups a window kept; `None` when the data does not read.
#[uniffi::export(name = "core_today_groups_read")]
pub fn groups_read(data: Bytes) -> Option<Vec<CoreTodayGroup>> {
    json::parse(&data).and_then(|value| json::array(&value, group)).ok()
}

/// The groups as `JSONEncoder` writes them.
#[uniffi::export(name = "core_today_groups_write")]
pub fn groups_write(groups: Vec<CoreTodayGroup>) -> Bytes {
    Bytes(
        Json::Array(groups.iter().map(group_json).collect())
            .write(json::Format::DEFAULT)
            .expect("groups hold no numbers"),
    )
}

#[cfg(test)]
mod fixture_tests;
