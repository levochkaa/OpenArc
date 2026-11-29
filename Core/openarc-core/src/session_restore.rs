//! What a window keeps of a saved session, and the folder ties it checks after a restore or a remote change.
//! Spaces and folders need an ID no earlier one has; a folder sits in a folder of its own Space and never in
//! itself or below itself; a tab stays in a folder only as a pinned tab of that folder's Space, and pinned
//! tabs keep the page they come back to.

use crate::fasthash::{FastMap, FastSet};
use crate::import::foundation::trim;
use crate::pinned_url::effective_pinned_url;
use crate::sync::model::CoreTabPlacement;
use crate::sync::text::{canonical, same, same_option};
use crate::tab_selection::{Listed, trimmed_title};

/// A saved Space, as a session holds it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSessionSpace {
    pub id: String,
    pub title: String,
    pub system_image_name: String,
}

/// A Space kept from a session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreRestoredSpace {
    /// Its place among the saved Spaces; a Space without a title takes the default title of that place.
    pub snapshot_index: u32,
    pub id: String,
    pub title: Option<String>,
    /// `None` when it had none: the app gives it the default icon.
    pub system_image_name: Option<String>,
}

/// The Spaces a session keeps: trimmed IDs, each once, none empty.
#[uniffi::export(name = "core_restored_spaces")]
pub fn restored_spaces(spaces: Vec<CoreSessionSpace>) -> Vec<CoreRestoredSpace> {
    let mut seen = FastSet::default();
    spaces
        .into_iter()
        .enumerate()
        .filter_map(|(index, space)| {
            let id = trim(&space.id);
            if id.is_empty() || !seen.insert(canonical(id).into_owned()) {
                return None;
            }
            Some(CoreRestoredSpace {
                snapshot_index: u32::try_from(index).unwrap_or(u32::MAX),
                id: id.to_owned(),
                title: trimmed_title(Some(space.title)),
                system_image_name: (!space.system_image_name.is_empty()).then_some(space.system_image_name),
            })
        })
        .collect()
}

/// A saved pinned folder, as a session holds it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSessionFolder {
    pub id: String,
    pub space_id: String,
    pub parent_folder_id: Option<String>,
    pub title: String,
}

/// A folder kept from a session.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreRestoredFolder {
    /// Its place among the saved folders, for what it keeps as saved.
    pub snapshot_index: u32,
    pub id: String,
    pub parent_folder_id: Option<String>,
    /// `None` when it had none: the app gives it the default title.
    pub title: Option<String>,
}

/// The folders a session keeps: trimmed IDs, each once, in a Space the window has. A folder keeps its parent
/// when a saved folder of that ID is in the same Space.
#[uniffi::export(name = "core_restored_folders")]
pub fn restored_folders(folders: Vec<CoreSessionFolder>, space_ids: Vec<String>) -> Vec<CoreRestoredFolder> {
    let spaces: FastSet<String> = space_ids.iter().map(|id| canonical(id).into_owned()).collect();
    let mut folder_spaces: FastMap<String, &str> = FastMap::default();
    for folder in &folders {
        folder_spaces.entry(canonical(&folder.id).into_owned()).or_insert(&folder.space_id);
    }
    let mut seen = FastSet::default();
    folders
        .iter()
        .enumerate()
        .filter_map(|(index, folder)| {
            let id = trim(&folder.id);
            if id.is_empty()
                || seen.contains(canonical(id).as_ref())
                || !spaces.contains(canonical(&folder.space_id).as_ref())
            {
                return None;
            }
            let parent_folder_id = folder.parent_folder_id.as_ref().filter(|parent| {
                !same(parent, id)
                    && folder_spaces.get(canonical(parent).as_ref()).is_some_and(|space| same(space, &folder.space_id))
            });
            seen.insert(canonical(id).into_owned());
            Some(CoreRestoredFolder {
                snapshot_index: u32::try_from(index).unwrap_or(u32::MAX),
                id: id.to_owned(),
                parent_folder_id: parent_folder_id.cloned(),
                title: trimmed_title(Some(folder.title.clone())),
            })
        })
        .collect()
}

/// Where a pinned folder sits.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreFolderPlace {
    pub id: String,
    pub space_id: String,
    pub parent_folder_id: Option<String>,
}

/// The folders, of distinct IDs, with each parent that is the folder itself, in another Space, or below the
/// folder taken away. Folders are checked in order, so a parent taken away earlier no longer counts.
#[uniffi::export(name = "core_valid_folder_parents")]
pub fn valid_folder_parents(folders: Vec<CoreFolderPlace>) -> Vec<Option<String>> {
    let spaces: FastMap<String, &str> =
        folders.iter().map(|folder| (canonical(&folder.id).into_owned(), folder.space_id.as_str())).collect();
    let mut parents: Vec<Option<String>> = folders.iter().map(|folder| folder.parent_folder_id.clone()).collect();
    for (index, folder) in folders.iter().enumerate() {
        let Some(parent) = parents[index].clone() else {
            continue;
        };
        let valid = !same(&parent, &folder.id)
            && spaces.get(canonical(&parent).as_ref()).is_some_and(|space| same(space, &folder.space_id))
            && !descendants(&folders, &parents, &folder.id).contains(canonical(&parent).as_ref());
        if !valid {
            parents[index] = None;
        }
    }
    parents
}

/// The folder and every folder below it, by canonical ID.
fn descendants(folders: &[CoreFolderPlace], parents: &[Option<String>], id: &str) -> FastSet<String> {
    descendant_ids(folders, parents, id).into_iter().map(|id| canonical(&id).into_owned()).collect()
}

/// The folder and every folder below it, each once, spelled as given.
fn descendant_ids(folders: &[CoreFolderPlace], parents: &[Option<String>], id: &str) -> Vec<String> {
    let mut seen = FastSet::default();
    let mut result = Vec::new();
    let mut pending = vec![id.to_owned()];
    while let Some(next) = pending.pop() {
        if !seen.insert(canonical(&next).into_owned()) {
            continue;
        }
        for (folder, parent) in folders.iter().zip(parents) {
            if parent.as_deref().is_some_and(|parent| same(parent, &next)) {
                pending.push(folder.id.clone());
            }
        }
        result.push(next);
    }
    result
}

/// The folder `id` and every folder below it, each once.
#[uniffi::export(name = "core_folder_and_descendants")]
pub fn folder_and_descendants(folders: Vec<CoreFolderPlace>, id: String) -> Vec<String> {
    let parents: Vec<Option<String>> = folders.iter().map(|folder| folder.parent_folder_id.clone()).collect();
    descendant_ids(&folders, &parents, &id)
}

/// A tab whose folder or kept page changes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreTabFolderFix {
    pub index: u32,
    pub pinned_url: Option<String>,
    pub pinned_folder_id: Option<String>,
}

/// The tabs whose ties change: a pinned tab keeps the page it comes back to and every other tab none, and a
/// tab stays in a folder only as a pinned tab of that folder's Space.
pub(crate) fn tab_folder_fixes(folders: &[CoreFolderPlace], tabs: &[Listed]) -> Vec<CoreTabFolderFix> {
    let spaces: FastMap<String, &str> =
        folders.iter().map(|folder| (canonical(&folder.id).into_owned(), folder.space_id.as_str())).collect();
    tabs.iter()
        .enumerate()
        .filter_map(|(index, listed)| {
            let tab = &listed.tab;
            let pinned = tab.placement == CoreTabPlacement::SpacePinned;
            let pinned_url = if pinned {
                effective_pinned_url(tab.placement, listed.pinned_url.clone(), listed.url.clone())
            } else {
                None
            };
            let pinned_folder_id = tab.pinned_folder_id.clone().filter(|folder| {
                pinned && spaces.get(canonical(folder).as_ref()).is_some_and(|space| same(space, &tab.space_id))
            });
            let unchanged = same_option(pinned_url.as_deref(), listed.pinned_url.as_deref())
                && same_option(pinned_folder_id.as_deref(), tab.pinned_folder_id.as_deref());
            (!unchanged).then(|| CoreTabFolderFix {
                index: u32::try_from(index).unwrap_or(u32::MAX),
                pinned_url,
                pinned_folder_id,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;
    use crate::split_view::CoreSplitTab;
    use crate::tab_selection::CoreListedTab;

    fn text(value: &Value) -> String {
        value.as_str().unwrap().to_owned()
    }

    fn optional(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    /// The Swift model's restored Spaces and folders and its folder ties for made-up sessions
    /// (`tests/fixtures/session-restore-cases.json.gz`). The harness's app gives "Space N", "default.icon" and
    /// "Untitled Folder" as defaults.
    #[test]
    fn sessions_match_the_swift_model() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/session-restore-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let saved: Vec<CoreSessionSpace> = case["spaces"]
                .as_array()
                .map(|spaces| {
                    spaces
                        .iter()
                        .map(|space| CoreSessionSpace {
                            id: text(&space["id"]),
                            title: text(&space["title"]),
                            system_image_name: text(&space["icon"]),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let spaces: Vec<Value> = if saved.is_empty() {
                vec![json!({"id": "DEFAULT", "title": "Space 1", "icon": "default.icon"})]
            } else {
                restored_spaces(saved)
                    .into_iter()
                    .map(|space| {
                        json!({
                            "id": space.id,
                            "title": space.title.unwrap_or_else(|| format!("Space {}", space.snapshot_index + 1)),
                            "icon": space.system_image_name.unwrap_or_else(|| "default.icon".to_owned()),
                        })
                    })
                    .collect()
            };
            let space_ids: Vec<String> = spaces.iter().map(|space| text(&space["id"])).collect();
            let saved_folders: Vec<CoreSessionFolder> = case["folders"]
                .as_array()
                .map(|folders| {
                    folders
                        .iter()
                        .map(|folder| CoreSessionFolder {
                            id: text(&folder["id"]),
                            space_id: text(&folder["space"]),
                            parent_folder_id: optional(&folder["parent"]),
                            title: text(&folder["title"]),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let folders: Vec<Value> = restored_folders(saved_folders.clone(), space_ids)
                .into_iter()
                .map(|folder| {
                    json!({
                        "id": folder.id,
                        "space": saved_folders[folder.snapshot_index as usize].space_id,
                        "parent": folder.parent_folder_id,
                        "title": folder.title.unwrap_or_else(|| "Untitled Folder".to_owned()),
                    })
                })
                .collect();
            let live: Vec<CoreFolderPlace> = case["live"]
                .as_array()
                .unwrap()
                .iter()
                .map(|folder| CoreFolderPlace {
                    id: text(&folder["id"]),
                    space_id: text(&folder["space"]),
                    parent_folder_id: optional(&folder["parent"]),
                })
                .collect();
            let listed: Vec<CoreListedTab> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreListedTab {
                    tab: CoreSplitTab {
                        id: "t".to_owned(),
                        sync_id: "s".to_owned(),
                        space_id: text(&tab["space"]),
                        placement: match tab["placement"].as_str().unwrap() {
                            "app" => CoreTabPlacement::App,
                            "spacePinned" => CoreTabPlacement::SpacePinned,
                            _ => CoreTabPlacement::Temporary,
                        },
                        pinned_folder_id: optional(&tab["folder"]),
                    },
                    ready: true,
                    last_activity: 0.0,
                    url: text(&tab["url"]),
                    pinned_url: optional(&tab["pinned"]),
                })
                .collect();
            let mut tabs: Vec<(Option<String>, Option<String>)> =
                listed.iter().map(|tab| (tab.pinned_url.clone(), tab.tab.pinned_folder_id.clone())).collect();
            let boxed: Vec<Listed> = listed.into_iter().map(Box::new).collect();
            for fix in tab_folder_fixes(&live, &boxed) {
                tabs[fix.index as usize] = (fix.pinned_url, fix.pinned_folder_id);
            }
            let descendants: Vec<Vec<String>> = live
                .iter()
                .map(|folder| folder.id.clone())
                .chain(["zz".to_owned()])
                .map(|id| {
                    let mut ids = folder_and_descendants(live.clone(), id);
                    // Swift sorts by its `<`: canonical order.
                    ids.sort_by(|left, right| crate::sync::text::order(left, right));
                    ids
                })
                .collect();
            let got = json!({
                "descendants": descendants,
                "spaces": spaces,
                "folders": folders,
                "parents": valid_folder_parents(live),
                "tabs": tabs.into_iter().map(|(pinned, folder)| json!({"pinned": pinned, "folder": folder})).collect::<Vec<_>>(),
            });
            for (field, value) in got.as_object().unwrap() {
                if *value != want[field] {
                    failures.push(format!("case {number} {field}: {value} != {}", want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(20)].join("\n")
        );
    }
}
