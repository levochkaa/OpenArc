//! Undo for edits that rearrange the sidebar: an edit records the arrangement before and after it, and Undo
//! puts back only what that edit changed. These rules pick the items to move back (those that changed
//! container, plus the fewest whose order changed within one) and the Split View groups to restore; the
//! platform moves rows back through the ordinary drop path.

use std::collections::{HashMap, HashSet};

use crate::fasthash::{FastMap, FastSet};

use crate::sidebar::{CoreSidebarContainer, CoreSidebarItem};
use crate::sync::model::CoreTabSplitGroup;

/// One container's items in an arrangement; tabs are named by sync ID, so a reopened tab is the same item.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreArrangedContainer {
    pub container: CoreSidebarContainer,
    pub items: Vec<CoreSidebarItem>,
}

/// Positions of the longest strictly increasing run of `values`, as the patience method finds it.
pub fn longest_increasing_subsequence(values: &[i64]) -> HashSet<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut previous = vec![usize::MAX; values.len()];
    for (index, &value) in values.iter().enumerate() {
        let (mut low, mut high) = (0, tails.len());
        while low < high {
            let middle = (low + high) / 2;
            if values[tails[middle]] < value {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        if low > 0 {
            previous[index] = tails[low - 1];
        }
        if low == tails.len() {
            tails.push(index);
        } else {
            tails[low] = index;
        }
    }
    let mut result = HashSet::new();
    let mut index = tails.last().copied().unwrap_or(usize::MAX);
    while index != usize::MAX {
        result.insert(index);
        index = previous[index];
    }
    result
}

/// Items an edit moved from `before` to `after`: those that changed container, plus the fewest whose order
/// changed within one.
pub fn moved_items(before: &[CoreArrangedContainer], after: &[CoreArrangedContainer]) -> FastSet<CoreSidebarItem> {
    let mut before_containers: FastMap<&CoreSidebarItem, &CoreSidebarContainer> = FastMap::default();
    for entry in before {
        for item in &entry.items {
            before_containers.insert(item, &entry.container);
        }
    }
    let before_children: FastMap<&CoreSidebarContainer, &Vec<CoreSidebarItem>> =
        before.iter().map(|entry| (&entry.container, &entry.items)).collect();
    let mut moved = FastSet::default();
    for entry in after {
        let mut before_indices: FastMap<&CoreSidebarItem, i64> = FastMap::default();
        for (index, item) in
            before_children.get(&entry.container).into_iter().flat_map(|items| items.iter()).enumerate()
        {
            before_indices.entry(item).or_insert(index as i64);
        }
        let mut stayed = Vec::new();
        for item in &entry.items {
            let Some(container) = before_containers.get(item) else { continue };
            if **container == entry.container {
                stayed.push(item);
            } else {
                moved.insert(item.clone());
            }
        }
        let values: Vec<i64> = stayed.iter().map(|item| before_indices.get(item).copied().unwrap_or(0)).collect();
        let kept = longest_increasing_subsequence(&values);
        for (index, item) in stayed.iter().enumerate() {
            if !kept.contains(&index) {
                moved.insert((*item).clone());
            }
        }
    }
    moved
}

fn same_group(left: Option<&CoreTabSplitGroup>, right: Option<&CoreTabSplitGroup>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.id == right.id
                && left.tab_ids == right.tab_ids
                && left.orientation == right.orientation
                && left.fractions == right.fractions
                && left.focused_tab_id == right.focused_tab_id
                && crate::sync::text::same_option(left.title.as_deref(), right.title.as_deref())
                && crate::sync::text::same_option(left.system_image_name.as_deref(), right.system_image_name.as_deref())
        }
        _ => false,
    }
}

/// The groups after putting back those an edit changed (from `changed` to `target`), leaving the others as
/// they are now (`current`) apart from losing the members the restored groups take. `None` when nothing
/// changes.
pub fn restored_split_groups(
    target: &[CoreTabSplitGroup],
    changed: &[CoreTabSplitGroup],
    current: &[CoreTabSplitGroup],
) -> Option<Vec<CoreTabSplitGroup>> {
    let first_by_id = |groups: &[CoreTabSplitGroup]| {
        let mut map: HashMap<String, CoreTabSplitGroup> = HashMap::new();
        for group in groups {
            map.entry(group.id.clone()).or_insert_with(|| group.clone());
        }
        map
    };
    let (target_by_id, changed_by_id) = (first_by_id(target), first_by_id(changed));
    let edited: HashSet<&String> = target_by_id
        .keys()
        .chain(changed_by_id.keys())
        .filter(|id| !same_group(target_by_id.get(*id), changed_by_id.get(*id)))
        .collect();
    if edited.is_empty() {
        return None;
    }
    let restored: Vec<CoreTabSplitGroup> = target.iter().filter(|group| edited.contains(&group.id)).cloned().collect();
    let restored_members: HashSet<&String> = restored.iter().flat_map(|group| &group.tab_ids).collect();
    let mut groups: Vec<CoreTabSplitGroup> = current
        .iter()
        .filter(|group| !edited.contains(&group.id))
        .filter_map(|group| {
            let mut group = group.clone();
            let members: Vec<String> =
                group.tab_ids.iter().filter(|id| !restored_members.contains(id)).cloned().collect();
            if members != group.tab_ids {
                group.tab_ids = members;
                group.fractions = None;
            }
            (group.tab_ids.len() >= 2).then_some(group)
        })
        .collect();
    groups.extend(restored);
    let unchanged = groups.len() == current.len()
        && groups.iter().zip(current).all(|(left, right)| same_group(Some(left), Some(right)));
    (!unchanged).then_some(groups)
}

#[uniffi::export(name = "core_arrangement_moved_items")]
pub fn arrangement_moved_items(
    before: Vec<CoreArrangedContainer>,
    after: Vec<CoreArrangedContainer>,
) -> Vec<CoreSidebarItem> {
    moved_items(&before, &after).into_iter().collect()
}

#[uniffi::export(name = "core_arrangement_longest_increasing_subsequence")]
pub fn arrangement_longest_increasing_subsequence(values: Vec<i64>) -> Vec<u32> {
    let mut positions: Vec<u32> =
        longest_increasing_subsequence(&values).into_iter().map(|index| index as u32).collect();
    positions.sort_unstable();
    positions
}

#[uniffi::export(name = "core_arrangement_restored_split_groups")]
pub fn arrangement_restored_split_groups(
    target: Vec<CoreTabSplitGroup>,
    changed: Vec<CoreTabSplitGroup>,
    current: Vec<CoreTabSplitGroup>,
) -> Option<Vec<CoreTabSplitGroup>> {
    restored_split_groups(&target, &changed, &current)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;
    use crate::sidebar::CoreSidebarSection;
    use crate::sync::model::CoreTabSplitOrientation;

    /// An arrangement as a Swift dictionary holds it: a repeated container keeps its last items.
    fn arrangement(value: &Value) -> Vec<CoreArrangedContainer> {
        let mut result: Vec<CoreArrangedContainer> = Vec::new();
        for entry in value.as_array().unwrap() {
            let raw = &entry["container"];
            let container = CoreSidebarContainer {
                section: match raw["section"].as_str().unwrap() {
                    "app" => CoreSidebarSection::App,
                    "pinned" => CoreSidebarSection::SpacePinned,
                    _ => CoreSidebarSection::Temporary,
                },
                space_id: raw["space"].as_str().map(str::to_owned),
                folder_id: raw["folder"].as_str().map(str::to_owned),
            };
            let items = entry["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    let id = item.as_str().unwrap().to_owned();
                    if id.starts_with('f') { CoreSidebarItem::Folder { id } } else { CoreSidebarItem::Tab { id } }
                })
                .collect();
            result.retain(|existing| existing.container != container);
            result.push(CoreArrangedContainer { container, items });
        }
        result
    }

    fn groups(value: &Value) -> Vec<CoreTabSplitGroup> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|group| CoreTabSplitGroup {
                id: group["id"].as_str().unwrap().to_owned(),
                tab_ids: group["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_str().unwrap().to_owned())
                    .collect(),
                orientation: CoreTabSplitOrientation::Horizontal,
                fractions: group["fractions"]
                    .as_array()
                    .map(|sizes| sizes.iter().map(|size| size.as_f64().unwrap()).collect()),
                focused_tab_id: group["focused"].as_str().map(str::to_owned),
                title: group["title"].as_str().map(str::to_owned),
                system_image_name: None,
            })
            .collect()
    }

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

    /// The items and groups the Swift undo put back for made-up edits (`tests/fixtures/arrangement-cases.json.gz`).
    #[test]
    fn undo_matches_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arrangement-cases.json.gz");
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
            let mut moved: Vec<String> = moved_items(&arrangement(&case["before"]), &arrangement(&case["after"]))
                .into_iter()
                .map(|item| match item {
                    CoreSidebarItem::Tab { id } | CoreSidebarItem::Folder { id } => id,
                })
                .collect();
            moved.sort();
            let values: Vec<i64> =
                case["values"].as_array().unwrap().iter().map(|value| value.as_i64().unwrap()).collect();
            let mut lis: Vec<usize> = longest_increasing_subsequence(&values).into_iter().collect();
            lis.sort_unstable();
            let restored =
                restored_split_groups(&groups(&case["target"]), &groups(&case["changed"]), &groups(&case["current"]));
            let got = json!({
                "moved": moved,
                "lis": lis,
                "restored": restored.map(|groups| groups.iter().map(|group| json!({"id": group.id, "members": group.tab_ids,
                    "fractions": group.fractions, "focused": group.focused_tab_id, "title": group.title})).collect::<Vec<_>>()),
            });
            for field in ["moved", "lis", "restored"] {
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
