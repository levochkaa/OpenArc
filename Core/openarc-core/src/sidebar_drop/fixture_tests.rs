//! The Swift drag rules' answers for made-up sessions and drags (`tests/fixtures/sidebar-drop-cases.json.gz`),
//! recorded in the iOS test target. `OPENARC_SIDEBAR_DROP_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;
use crate::sync::model::{CoreFolderSnapshot, CoreSpaceSnapshot, CoreTabSnapshot};

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn placement(name: &str) -> CoreTabPlacement {
    match name {
        "app" => CoreTabPlacement::App,
        "spacePinned" => CoreTabPlacement::SpacePinned,
        _ => CoreTabPlacement::Temporary,
    }
}

fn snapshot(value: &Value) -> CoreSessionSnapshot {
    CoreSessionSnapshot {
        spaces: Some(
            value["spaces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|space| CoreSpaceSnapshot {
                    id: text(&space["id"]).unwrap(),
                    title: text(&space["title"]).unwrap(),
                    system_image_name: "globe".to_owned(),
                    is_pinned_section_collapsed: false,
                    selected_tab_index: None,
                    color_name: None,
                    profile_directory: None,
                })
                .collect(),
        ),
        pinned_tab_folders: Some(
            value["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|folder| CoreFolderSnapshot {
                    id: text(&folder["id"]).unwrap(),
                    space_id: text(&folder["space"]).unwrap(),
                    parent_folder_id: text(&folder["parent"]),
                    title: text(&folder["title"]).unwrap(),
                    system_image_name: None,
                    is_expanded: true,
                    pinned_sibling_rank: folder["rank"].as_f64(),
                })
                .collect(),
        ),
        tabs: value["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreTabSnapshot {
                id: text(&tab["id"]),
                url_string: text(&tab["url"]).unwrap(),
                pinned_url_string: None,
                user_title_override: None,
                placement: placement(tab["placement"].as_str().unwrap()),
                space_id: text(&tab["space"]),
                pinned_folder_id: text(&tab["folder"]),
                pinned_sibling_rank: tab["rank"].as_f64(),
                last_activity_timestamp: None,
                page_title: None,
                system_image_name: None,
            })
            .collect(),
        split_groups: None,
    }
}

fn reference(value: &Value) -> CoreSyncEntityRef {
    let kind = match value[0].as_str().unwrap() {
        "space" => CoreSyncEntityType::Space,
        "folder" => CoreSyncEntityType::Folder,
        _ => CoreSyncEntityType::Tab,
    };
    CoreSyncEntityRef::new(kind, value[1].as_str().unwrap())
}

fn kind_name(kind: CoreSyncEntityType) -> &'static str {
    kind.raw()
}

fn describe_container(container: &CoreDropContainer) -> String {
    match container {
        CoreDropContainer::Favorites => "favorites".to_owned(),
        CoreDropContainer::Pinned { space_id, parent_folder_id } => {
            format!("pinned:{space_id}:{}", parent_folder_id.as_deref().unwrap_or("-"))
        }
        CoreDropContainer::Today { space_id } => format!("today:{space_id}"),
    }
}

fn describe_placement(placement: CoreTabPlacement) -> &'static str {
    match placement {
        CoreTabPlacement::App => "app",
        CoreTabPlacement::SpacePinned => "spacePinned",
        CoreTabPlacement::Temporary => "temporary",
    }
}

fn describe_destination(destination: &CoreSyncFolderDestination) -> String {
    match destination {
        CoreSyncFolderDestination::Spaces => "spaces".to_owned(),
        CoreSyncFolderDestination::Tabs { space_id, placement, pinned_folder_id } => {
            format!("tabs:{space_id}:{}:{}", describe_placement(*placement), pinned_folder_id.as_deref().unwrap_or("-"))
        }
    }
}

fn describe_ref(item: Option<&CoreSyncEntityRef>) -> Value {
    item.map_or(Value::Null, |item| json!([kind_name(item.entity_type), item.entity_id]))
}

fn describe_source(source: Option<&CoreDropSource>) -> Value {
    source.map_or(Value::Null, |source| {
        json!(
            source
                .items
                .iter()
                .map(|item| json!([
                    kind_name(item.item.entity_type),
                    item.item.entity_id,
                    describe_container(&item.container)
                ]))
                .collect::<Vec<_>>()
        )
    })
}

#[test]
fn drops_match_the_swift_ones() {
    let path = std::env::var("OPENARC_SIDEBAR_DROP_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/sidebar-drop-cases.json.gz"), Into::into);
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let title = fixture["defaultSpaceTitle"].as_str().unwrap().to_owned();
    let mut failures = Vec::new();
    for (index, (case, expected)) in
        fixture["cases"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let session = snapshot(&case["snapshot"]);
        for (number, (drag, want)) in
            case["drags"].as_array().unwrap().iter().zip(expected.as_array().unwrap()).enumerate()
        {
            let refs = |value: &Value| value.as_array().unwrap().iter().map(reference).collect::<Vec<_>>();
            let mut got = serde_json::Map::new();
            let mut current = source(refs(&drag["items"]), session.clone(), title.clone());
            got.insert("source".into(), describe_source(current.as_ref()));
            if let (Some(add), Some(ordered)) = (drag.get("add"), drag.get("ordered")) {
                let adding = source(refs(add), session.clone(), title.clone());
                got.insert("adding".into(), describe_source(adding.as_ref()));
                if let (Some(existing), Some(adding)) = (current.clone(), adding) {
                    current = extending(existing, adding, refs(ordered), session.clone(), title.clone());
                    got.insert("extended".into(), describe_source(current.as_ref()));
                }
            }
            let target = if let Some(target_value) = drag.get("target") {
                let position = match target_value["position"].as_str().unwrap() {
                    "before" => CoreDropPosition::Before,
                    "after" => CoreDropPosition::After,
                    _ => CoreDropPosition::Inside,
                };
                super::target(reference(&target_value["item"]), position, session.clone(), title.clone())
            } else {
                drag.get("root").map(|root| CoreDropTarget {
                    destination: CoreSyncFolderDestination::Tabs {
                        space_id: root["space"].as_str().unwrap().to_owned(),
                        placement: placement(root["placement"].as_str().unwrap()),
                        pinned_folder_id: None,
                    },
                    reference: None,
                    position: None,
                })
            };
            got.insert(
                "target".into(),
                target.as_ref().map_or(Value::Null, |target| {
                    json!({
                        "destination": describe_destination(&target.destination),
                        "reference": describe_ref(target.reference.as_ref().map(|reference| &reference.item)),
                        "container": target.reference.as_ref().map_or(Value::Null, |reference| json!(describe_container(&reference.container))),
                        "position": target.position.map(|position| format!("{position:?}").to_lowercase()),
                    })
                }),
            );
            if let (Some(current), Some(target)) = (current, target) {
                got.insert(
                    "canExpand".into(),
                    json!(can_expand_folder(current.clone(), target.clone(), session.clone(), title.clone())),
                );
                got.insert(
                    "plan".into(),
                    plan(current, target, session.clone(), title.clone()).map_or(Value::Null, |plan| {
                        json!({
                            "items": plan.items.iter().map(|item| describe_ref(Some(item))).collect::<Vec<_>>(),
                            "destination": describe_destination(&plan.destination),
                            "before": describe_ref(plan.before.as_ref()), "after": describe_ref(plan.after.as_ref()),
                        })
                    }),
                );
            }
            if Value::Object(got.clone()) != *want {
                failures.push(format!("case {index} drag {number} {drag}: {} != {want}", Value::Object(got)));
            }
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(10)].join("\n"));
}
