//! Split View groups: tabs shown side by side in one window. Members share one Space, section and folder;
//! the container holding most members keeps the group, a group keeps at most four panes, and a group left
//! with one member dissolves. Favorites never join. Members are tabs' sync IDs in pane order.

use std::collections::HashMap;

use crate::fasthash::FastSet;
use crate::sync::archive::valid_fractions;
use crate::sync::model::{CoreTabPlacement, CoreTabSplitGroup};
use crate::sync::text::canonical;

pub const MAXIMUM_PANES: usize = 4;

/// Where the command adds a pane relative to the focused page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSplitInsertion {
    End,
    Before,
    After,
}

/// The focused blank pane and, when starting without a page, where the other pane will go
/// relative to the first page. Neither placeholder belongs to the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSplitPrompt {
    pub placeholder_index: u32,
    pub other_pane: Option<CoreSplitInsertion>,
}

#[uniffi::export(name = "core_split_prompt")]
pub fn split_prompt(
    pane_count: u32,
    focused_index: u32,
    insertion: CoreSplitInsertion,
    empty_space: bool,
) -> Option<CoreSplitPrompt> {
    use CoreSplitInsertion::*;
    if pane_count == 0 {
        // Add Split View needs an anchor. Only a direction can start a pair in an empty Space.
        return match insertion {
            Before if empty_space => Some(CoreSplitPrompt { placeholder_index: 0, other_pane: Some(After) }),
            After if empty_space => Some(CoreSplitPrompt { placeholder_index: 1, other_pane: Some(Before) }),
            _ => None,
        };
    }
    if pane_count as usize >= MAXIMUM_PANES || focused_index >= pane_count {
        return None;
    }
    let placeholder_index = match insertion {
        End => pane_count,
        Before => focused_index,
        After => focused_index + 1,
    };
    Some(CoreSplitPrompt { placeholder_index, other_pane: None })
}

/// What the rules read of a tab.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSplitTab {
    pub id: String,
    pub sync_id: String,
    pub space_id: String,
    pub placement: CoreTabPlacement,
    pub pinned_folder_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Container {
    space: String,
    placement: CoreTabPlacement,
    folder: Option<String>,
}

impl Container {
    fn of(tab: &CoreSplitTab) -> Self {
        Self {
            space: canonical(&tab.space_id).into_owned(),
            placement: tab.placement,
            folder: tab.pinned_folder_id.as_deref().map(|folder| canonical(folder).into_owned()),
        }
    }
}

/// Tabs by sync ID, the first of a repeated one winning.
fn by_sync_id(tabs: &[CoreSplitTab]) -> HashMap<String, &CoreSplitTab> {
    let mut map = HashMap::new();
    for tab in tabs {
        map.entry(canonical(&tab.sync_id).into_owned()).or_insert(tab);
    }
    map
}

/// The container holding most members keeps the group; ties prefer the focused member's container, then the
/// earliest member's.
fn dominant(keys: &[Container], preferred: Option<&Container>) -> Option<Container> {
    let mut counts: HashMap<&Container, usize> = HashMap::new();
    for key in keys {
        *counts.entry(key).or_default() += 1;
    }
    let best = *counts.values().max()?;
    if let Some(preferred) = preferred
        && counts.get(preferred) == Some(&best)
    {
        return Some(preferred.clone());
    }
    keys.iter().find(|key| counts[key] == best).cloned()
}

/// The groups as the rules allow them: each member in one group only, Favorites out, the members of the
/// dominant container, at most `MAXIMUM_PANES`, and at least two. A changed group loses its sizes.
pub fn validated(groups: &[CoreTabSplitGroup], tabs: &[CoreSplitTab]) -> Vec<CoreTabSplitGroup> {
    let tabs = by_sync_id(tabs);
    let mut claimed = FastSet::default();
    let mut group_ids = FastSet::default();
    let mut result = Vec::new();
    for group in groups {
        if !group_ids.insert(canonical(&group.id).into_owned()) {
            continue;
        }
        let mut seen = FastSet::default();
        let candidates: Vec<&String> = group
            .tab_ids
            .iter()
            .filter(|id| {
                let key = canonical(id).into_owned();
                if claimed.contains(&key) || !seen.insert(key.clone()) {
                    return false;
                }
                tabs.get(&key).is_some_and(|tab| tab.placement != CoreTabPlacement::App)
            })
            .collect();
        let preferred = group
            .focused_tab_id
            .as_deref()
            .and_then(|id| tabs.get(canonical(id).as_ref()))
            .map(|tab| Container::of(tab));
        let keys: Vec<Container> =
            candidates.iter().filter_map(|id| tabs.get(canonical(id).as_ref()).map(|tab| Container::of(tab))).collect();
        let Some(key) = dominant(&keys, preferred.as_ref()) else { continue };
        let members: Vec<String> = candidates
            .iter()
            .filter(|id| tabs.get(canonical(id).as_ref()).map(|tab| Container::of(tab)) == Some(key.clone()))
            .take(MAXIMUM_PANES)
            .map(|id| (*id).clone())
            .collect();
        if members.len() < 2 {
            continue;
        }
        for member in &members {
            claimed.insert(canonical(member).into_owned());
        }
        let mut valid = group.clone();
        let unchanged = members.len() == group.tab_ids.len()
            && members.iter().zip(&group.tab_ids).all(|(left, right)| crate::sync::text::same(left, right));
        if !unchanged {
            valid.tab_ids = members.clone();
            valid.fractions = None;
        }
        valid.fractions = valid_fractions(valid.fractions.take(), members.len());
        if valid
            .focused_tab_id
            .as_ref()
            .is_some_and(|focused| !members.iter().any(|member| crate::sync::text::same(member, focused)))
        {
            valid.focused_tab_id = None;
        }
        result.push(valid);
    }
    result
}

/// The groups without a tab: its group loses its sizes, and dissolves below two members.
pub fn removing(groups: &[CoreTabSplitGroup], sync_id: &str) -> Vec<CoreTabSplitGroup> {
    let is = |id: &String| crate::sync::text::same(id, sync_id);
    if !groups.iter().any(|group| group.tab_ids.iter().any(is)) {
        return groups.to_vec();
    }
    groups
        .iter()
        .filter_map(|group| {
            if !group.tab_ids.iter().any(is) {
                return Some(group.clone());
            }
            let mut group = group.clone();
            group.tab_ids.retain(|id| !is(id));
            group.fractions = None;
            if group.focused_tab_id.as_ref().is_some_and(is) {
                group.focused_tab_id = None;
            }
            (group.tab_ids.len() >= 2).then_some(group)
        })
        .collect()
}

/// The pane that takes focus when a tab leaves its split: the next pane, else the previous one, in the same
/// Space and not excluded. `None` outside a split.
pub fn sibling_after_closing(
    groups: &[CoreTabSplitGroup],
    tabs: &[CoreSplitTab],
    closing: &CoreSplitTab,
    excluded: &[String],
) -> Option<String> {
    let is = |id: &String| crate::sync::text::same(id, &closing.sync_id);
    let group = groups.iter().find(|group| group.tab_ids.iter().any(is))?;
    let index = group.tab_ids.iter().position(is)?;
    let tabs = by_sync_id(tabs);
    group.tab_ids[index + 1..]
        .iter()
        .chain(group.tab_ids[..index].iter().rev())
        .filter_map(|id| tabs.get(canonical(id).as_ref()))
        .find(|tab| {
            !crate::sync::text::same(&tab.id, &closing.id)
                && crate::sync::text::same(&tab.space_id, &closing.space_id)
                && !excluded.iter().any(|id| crate::sync::text::same(id, &tab.id))
        })
        .map(|tab| tab.id.clone())
}

/// A pane moved to another position, keeping its size.
pub fn moving_pane(group: &CoreTabSplitGroup, from: usize, to: usize) -> Option<CoreTabSplitGroup> {
    if from >= group.tab_ids.len() || to >= group.tab_ids.len() || from == to {
        return None;
    }
    let mut group = group.clone();
    let member = group.tab_ids.remove(from);
    group.tab_ids.insert(to, member);
    if let Some(sizes) = group.fractions.as_mut()
        && sizes.len() == group.tab_ids.len()
    {
        let size = sizes.remove(from);
        sizes.insert(to, size);
    }
    Some(group)
}

#[uniffi::export(name = "core_split_validated_groups")]
pub fn split_validated_groups(groups: Vec<CoreTabSplitGroup>, tabs: Vec<CoreSplitTab>) -> Vec<CoreTabSplitGroup> {
    validated(&groups, &tabs)
}

#[uniffi::export(name = "core_split_removing")]
pub fn split_removing(groups: Vec<CoreTabSplitGroup>, sync_id: String) -> Vec<CoreTabSplitGroup> {
    removing(&groups, &sync_id)
}

#[uniffi::export(name = "core_split_sibling_after_closing")]
pub fn split_sibling_after_closing(
    groups: Vec<CoreTabSplitGroup>,
    tabs: Vec<CoreSplitTab>,
    closing: CoreSplitTab,
    excluded: Vec<String>,
) -> Option<String> {
    sibling_after_closing(&groups, &tabs, &closing, &excluded)
}

#[uniffi::export(name = "core_split_moving_pane")]
pub fn split_moving_pane(group: CoreTabSplitGroup, from: u32, to: u32) -> Option<CoreTabSplitGroup> {
    moving_pane(&group, from as usize, to as usize)
}

#[uniffi::export(name = "core_split_maximum_panes")]
pub fn split_maximum_panes() -> u32 {
    MAXIMUM_PANES as u32
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;
    use crate::sync::model::CoreTabSplitOrientation;

    #[test]
    fn empty_space_prompts_for_two_pages_in_pane_order() {
        use CoreSplitInsertion::*;
        for (direction, first, second) in [(Before, 0, After), (After, 1, Before)] {
            assert_eq!(split_prompt(0, 0, direction, false), None);
            let prompt = split_prompt(0, 0, direction, true).unwrap();
            assert_eq!(prompt.placeholder_index, first);
            let next = split_prompt(1, 0, prompt.other_pane.unwrap(), false).unwrap();
            assert_eq!(prompt.other_pane, Some(second));
            assert_eq!(next.placeholder_index, 1 - first);
            assert_eq!(next.other_pane, None);
        }
        assert_eq!(split_prompt(0, 0, End, true), None);
    }

    #[test]
    fn existing_split_prompts_beside_focus_or_at_end_until_full() {
        use CoreSplitInsertion::*;
        for (direction, index) in [(Before, 1), (After, 2), (End, 3)] {
            let prompt = split_prompt(3, 1, direction, false).unwrap();
            assert_eq!(prompt, CoreSplitPrompt { placeholder_index: index, other_pane: None });
            assert_eq!(split_prompt(4, 1, direction, true), None);
            assert_eq!(split_prompt(2, 2, direction, false), None);
        }
    }

    fn group(value: &Value) -> CoreTabSplitGroup {
        CoreTabSplitGroup {
            id: value["id"].as_str().unwrap().to_owned(),
            tab_ids: value["members"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect(),
            orientation: CoreTabSplitOrientation::Horizontal,
            fractions: value["fractions"]
                .as_array()
                .map(|sizes| sizes.iter().map(|size| size.as_f64().unwrap()).collect()),
            focused_tab_id: value["focused"].as_str().map(str::to_owned),
            title: None,
            system_image_name: None,
        }
    }

    fn group_value(group: &CoreTabSplitGroup) -> Value {
        json!({"id": group.id, "members": group.tab_ids, "fractions": group.fractions, "focused": group.focused_tab_id})
    }

    fn same(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Number(left), Value::Number(right)) => {
                (left.as_f64().unwrap() - right.as_f64().unwrap()).abs() == 0.0
            }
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

    /// The groups the Swift model kept, removed and moved for made-up windows
    /// (`tests/fixtures/split-view-cases.json.gz`).
    #[test]
    fn groups_match_the_swift_model() {
        let path = crate::manifest_dir().join("tests/fixtures/split-view-cases.json.gz");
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
            let tabs: Vec<CoreSplitTab> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreSplitTab {
                    id: tab["id"].as_str().unwrap().to_owned(),
                    sync_id: tab["sync"].as_str().unwrap().to_owned(),
                    space_id: tab["space"].as_str().unwrap().to_owned(),
                    placement: match tab["placement"].as_str().unwrap() {
                        "app" => CoreTabPlacement::App,
                        "spacePinned" => CoreTabPlacement::SpacePinned,
                        _ => CoreTabPlacement::Temporary,
                    },
                    pinned_folder_id: tab["folder"].as_str().map(str::to_owned),
                })
                .collect();
            let groups: Vec<CoreTabSplitGroup> = case["groups"].as_array().unwrap().iter().map(group).collect();
            let excluded: Vec<String> =
                case["excluded"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect();
            let moves: Vec<Value> = groups
                .iter()
                .flat_map(|group| {
                    let last = group.tab_ids.len().saturating_sub(1);
                    [(0, 1), (1, 0), (0, last), (2, 0)]
                        .into_iter()
                        .map(|(from, to)| {
                            let wanted = from < group.tab_ids.len() && to < group.tab_ids.len() && from != to;
                            if !wanted || group.tab_ids.is_empty() {
                                return Value::Null;
                            }
                            moving_pane(group, from, to).map_or(Value::Null, |moved| group_value(&moved))
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            let got = json!({
                "valid": validated(&groups, &tabs).iter().map(group_value).collect::<Vec<_>>(),
                "removed": case["remove"].as_array().unwrap().iter().map(|id| {
                    removing(&groups, id.as_str().unwrap()).iter().map(group_value).collect::<Vec<_>>()
                }).collect::<Vec<_>>(),
                "siblings": tabs.iter().map(|tab| sibling_after_closing(&groups, &tabs, tab, &excluded)).collect::<Vec<_>>(),
                "moves": moves,
            });
            for field in ["valid", "removed", "siblings", "moves"] {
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
