//! What a window keeps of a saved session, and the folder ties it checks after a restore or a remote change.
//! Spaces and folders need an ID no earlier one has; a folder sits in a folder of its own Space and never in
//! itself or below itself; a tab stays in a folder only as a pinned tab of that folder's Space, and pinned
//! tabs keep the page they come back to.

use crate::fasthash::{FastMap, FastSet};
use crate::import::foundation::trim;
use crate::pinned_url::effective_pinned_url;
use crate::sync::model::{CoreTabPlacement, CoreTabSnapshot};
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

/// Older Favorites can have no saved home. Inferring one from the current
/// page on restore would enqueue a sync change before the first pull.
#[uniffi::export(name = "core_restored_pinned_url")]
pub fn restored_pinned_url(placement: CoreTabPlacement, pinned_url: Option<String>, url: String) -> Option<String> {
    match placement {
        CoreTabPlacement::Temporary => None,
        CoreTabPlacement::App => crate::pinned_url::normalized_pinned_url(pinned_url),
        CoreTabPlacement::SpacePinned => effective_pinned_url(placement, pinned_url, url),
    }
}

/// Pinned rows and Favorites keep their home page. Only a pinned row can belong to a folder in its Space.
pub(crate) fn tab_folder_fixes(folders: &[CoreFolderPlace], tabs: &[Listed]) -> Vec<CoreTabFolderFix> {
    let spaces: FastMap<String, &str> =
        folders.iter().map(|folder| (canonical(&folder.id).into_owned(), folder.space_id.as_str())).collect();
    tabs.iter()
        .enumerate()
        .filter_map(|(index, listed)| {
            let tab = &listed.tab;
            let pinned_url = restored_pinned_url(tab.placement, listed.pinned_url.clone(), listed.url.clone());
            let pinned_folder_id = tab.pinned_folder_id.clone().filter(|folder| {
                tab.placement == CoreTabPlacement::SpacePinned
                    && spaces.get(canonical(folder).as_ref()).is_some_and(|space| same(space, &tab.space_id))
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

/// A closed or archived tab coming back.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreHistoryRestoreInput {
    /// The tab as it was closed; its page title is `None` when it had none.
    pub original: CoreTabSnapshot,
    /// The archive's copy, when it comes back from the archive.
    pub archived: Option<CoreTabSnapshot>,
    /// The fresh sync ID the restored tab takes.
    pub restored_id: String,
    pub space_ids: Vec<String>,
    pub selected_space_id: Option<String>,
    pub folders: Vec<CoreFolderPlace>,
    /// Seconds since 1970, whole.
    pub now: f64,
}

/// The tab a restore brings back, or `None` when an archived tab's Space is gone.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreHistoryRestore {
    pub tab: Option<CoreTabSnapshot>,
}

/// The tab a restore brings back: in its Space, else (a closed tab only) in the selected or first Space; an
/// archived tab comes back temporary with the archive's page. It keeps its folder while that folder is still
/// in the Space, and its place among siblings while both stay.
#[uniffi::export(name = "core_history_restore")]
pub fn history_restore(input: CoreHistoryRestoreInput) -> CoreHistoryRestore {
    let original = &input.original;
    let original_space = original.space_id.as_deref().unwrap_or_default();
    let destination = if input.space_ids.iter().any(|space| same(space, original_space)) {
        Some(original_space.to_owned())
    } else if input.archived.is_none() {
        input.selected_space_id.clone().or_else(|| input.space_ids.first().cloned())
    } else {
        None
    };
    let Some(destination) = destination else {
        return CoreHistoryRestore { tab: None };
    };
    let archived = input.archived.as_ref();
    let placement = if archived.is_none() { original.placement } else { CoreTabPlacement::Temporary };
    let folder = original.pinned_folder_id.as_ref().filter(|folder| {
        placement == CoreTabPlacement::SpacePinned
            && input.folders.iter().any(|place| same(&place.id, folder) && same(&place.space_id, &destination))
    });
    let keeps_rank = same(&destination, original_space)
        && same_option(folder.map(String::as_str), original.pinned_folder_id.as_deref());
    let tab = CoreTabSnapshot {
        id: Some(input.restored_id.clone()),
        url_string: archived.map_or_else(|| original.url_string.clone(), |tab| tab.url_string.clone()),
        pinned_url_string: matches!(placement, CoreTabPlacement::SpacePinned | CoreTabPlacement::App)
            .then(|| original.pinned_url_string.clone())
            .flatten(),
        user_title_override: archived
            .and_then(|tab| tab.user_title_override.clone())
            .or_else(|| original.user_title_override.clone()),
        placement,
        space_id: Some(destination),
        pinned_folder_id: folder.cloned(),
        pinned_sibling_rank: if keeps_rank { original.pinned_sibling_rank } else { None },
        last_activity_timestamp: Some(input.now),
        page_title: archived.and_then(|tab| tab.page_title.clone()).or_else(|| original.page_title.clone()),
        system_image_name: archived
            .and_then(|tab| tab.system_image_name.clone())
            .or_else(|| original.system_image_name.clone()),
    };
    CoreHistoryRestore { tab: Some(tab) }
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

    #[test]
    fn a_missing_favorite_home_does_not_create_a_sync_edit() {
        let page = "https://example.org/current";
        assert_eq!(restored_pinned_url(CoreTabPlacement::App, None, page.into()), None);
        assert_eq!(restored_pinned_url(CoreTabPlacement::SpacePinned, None, page.into()).as_deref(), Some(page));
        assert_eq!(restored_pinned_url(CoreTabPlacement::Temporary, Some(page.into()), page.into()), None);
    }

    #[test]
    fn restored_calendar_keeps_its_home_while_showing_another_page() {
        use crate::calendar::{CoreCalendarSite, calendar_site};
        use crate::tab_selection::CoreTabList;

        let home = "https://outlook.live.com:47731/calendar/team/";
        let away = "http://localhost:47731/page.html";
        for placement in [CoreTabPlacement::SpacePinned, CoreTabPlacement::App] {
            let tabs = CoreTabList::new();
            let listed = CoreListedTab {
                tab: CoreSplitTab {
                    id: "runtime".to_owned(),
                    sync_id: "calendar".to_owned(),
                    space_id: "home".to_owned(),
                    placement,
                    pinned_folder_id: None,
                },
                ready: true,
                last_activity: 0.0,
                url: away.to_owned(),
                pinned_url: Some(home.to_owned()),
            };
            let mut pinned = listed.pinned_url.clone();
            tabs.replace(0, 0, vec![listed]);
            for fix in tabs.folder_fixes(vec![]) {
                pinned = fix.pinned_url;
            }
            assert_eq!(
                calendar_site(pinned.unwrap_or_else(|| away.to_owned())),
                Some(CoreCalendarSite::Outlook),
                "{placement:?}"
            );
        }
    }

    /// The Swift model's restored Spaces and folders for made-up sessions.
    /// The harness gives "Space N", "default.icon" and
    /// "Untitled Folder" as defaults.
    #[test]
    fn sessions_match_the_swift_model() {
        let path = crate::manifest_dir().join("tests/fixtures/session-restore-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        let cases = fixture["cases"]["cases"].as_array().unwrap();
        let expected = fixture["expected"].as_array().unwrap();
        assert_eq!(cases.len(), expected.len());
        // The Swift fixture predates Favorite homes. A saved home now follows
        // the same normalization as the fixture's pinned tabs with that input.
        let homes: std::collections::HashMap<_, _> = cases
            .iter()
            .zip(expected)
            .flat_map(|(case, want)| case["tabs"].as_array().unwrap().iter().zip(want["tabs"].as_array().unwrap()))
            .filter(|(tab, _)| tab["placement"] == "spacePinned")
            .filter_map(|(tab, want)| Some((tab["pinned"].as_str()?, &want["pinned"])))
            .collect();
        for (number, (case, want)) in cases.iter().zip(expected).enumerate() {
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
            let mut want = want.clone();
            for (index, tab) in case["tabs"].as_array().unwrap().iter().enumerate() {
                if tab["placement"] == "app"
                    && let Some(home) = tab["pinned"].as_str()
                {
                    assert!(want["tabs"][index]["pinned"].is_null());
                    want["tabs"][index]["pinned"] = homes[home].clone();
                }
            }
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

    /// The Swift model's restored tabs for made-up closes and archive entries
    /// (`tests/fixtures/history-restore-cases.json.gz`).
    #[test]
    fn history_restores_match_the_swift_model() {
        let path = crate::manifest_dir().join("tests/fixtures/history-restore-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let placement = |name: &str| match name {
            "app" => CoreTabPlacement::App,
            "spacePinned" => CoreTabPlacement::SpacePinned,
            _ => CoreTabPlacement::Temporary,
        };
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let o = &case["original"];
            let title = text(&o["title"]);
            let original = CoreTabSnapshot {
                id: Some(text(&o["sync"])),
                url_string: text(&o["url"]),
                pinned_url_string: optional(&o["pinned"]),
                user_title_override: optional(&o["user"]),
                placement: placement(o["placement"].as_str().unwrap()),
                space_id: Some(text(&o["space"])),
                pinned_folder_id: optional(&o["folder"]),
                pinned_sibling_rank: o["rank"].as_f64(),
                last_activity_timestamp: None,
                page_title: (!title.is_empty()).then_some(title),
                system_image_name: optional(&case["icon"]),
            };
            let archived = case["archived"].as_object().map(|archived| CoreTabSnapshot {
                id: None,
                url_string: text(&archived["url"]),
                pinned_url_string: None,
                user_title_override: archived.get("user").and_then(Value::as_str).map(str::to_owned),
                placement: CoreTabPlacement::Temporary,
                space_id: None,
                pinned_folder_id: None,
                pinned_sibling_rank: None,
                last_activity_timestamp: None,
                page_title: archived.get("page").and_then(Value::as_str).map(str::to_owned),
                system_image_name: archived.get("icon").and_then(Value::as_str).map(str::to_owned),
            });
            let restored = history_restore(CoreHistoryRestoreInput {
                original,
                archived,
                restored_id: "NEW".to_owned(),
                space_ids: case["spaces"].as_array().unwrap().iter().map(text).collect(),
                selected_space_id: optional(&case["selectedSpace"]),
                folders: case["folders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|folder| CoreFolderPlace {
                        id: text(&folder["id"]),
                        space_id: text(&folder["space"]),
                        parent_folder_id: None,
                    })
                    .collect(),
                now: case["now"].as_f64().unwrap(),
            });
            let got = restored.tab.map_or(Value::Null, |tab| {
                json!({
                    "id": tab.id, "url": tab.url_string, "pinned": tab.pinned_url_string, "user": tab.user_title_override,
                    "placement": match tab.placement {
                        CoreTabPlacement::App => "app",
                        CoreTabPlacement::SpacePinned => "spacePinned",
                        CoreTabPlacement::Temporary => "temporary",
                    },
                    "space": tab.space_id, "folder": tab.pinned_folder_id, "activity": tab.last_activity_timestamp,
                    "rank": tab.pinned_sibling_rank, "page": tab.page_title, "icon": tab.system_image_name,
                })
            });
            let same_value = |left: &Value, right: &Value| match (left.as_f64(), right.as_f64()) {
                (Some(left), Some(right)) => left == right,
                _ => left == right,
            };
            let matches = match (got.as_object(), want.as_object()) {
                (Some(got), Some(want)) => {
                    got.len() == want.len()
                        && got.iter().all(|(key, value)| want.get(key).is_some_and(|other| same_value(value, other)))
                }
                _ => got == *want,
            };
            if !matches {
                failures.push(format!("case {number}: {got} != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
    }
}
