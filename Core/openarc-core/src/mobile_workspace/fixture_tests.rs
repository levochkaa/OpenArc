//! The switcher order as `BrowserMobileWorkspace` chose them
//! (`tests/fixtures/mobile-workspace-cases.json.gz`). `OPENARC_MOBILE_WORKSPACE_FIXTURE` names a larger file.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn strings(raw: &Value) -> Vec<String> {
    raw.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn choices_match_the_swift_ones() {
    let path = std::env::var("OPENARC_MOBILE_WORKSPACE_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/mobile-workspace-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut failures = Vec::new();
    for (case, want) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
    {
        let tabs = case["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreSwitcherTab {
                id: tab["id"].as_str().unwrap().to_owned(),
                temporary: tab["temporary"].as_bool().unwrap(),
                unloaded: tab["unloaded"].as_bool().unwrap(),
                activity: tab["activity"].as_f64().unwrap(),
            })
            .collect();
        let got = json!({
            "switcher": mobile_switcher_order(tabs, strings(&case["recent"])),
        });
        if got != *want {
            failures.push(format!("{case}: {got}\n  != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(4)].join("\n"));
}

/// The iPad sidebar rows as `BrowserMobileViewController.sharedRows` built them
/// (`tests/fixtures/ipad-sidebar-cases.json.gz`); `OPENARC_IPAD_SIDEBAR_FIXTURE` names a larger file.
#[test]
fn ipad_rows_match_the_swift_ones() {
    use crate::sync::model::{
        CoreFolderSnapshot, CoreSessionSnapshot, CoreSpaceSnapshot, CoreTabPlacement, CoreTabSnapshot,
    };
    let path = std::env::var("OPENARC_IPAD_SIDEBAR_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/ipad-sidebar-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let mut failures = Vec::new();
    for (case, want) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
    {
        let snapshot = CoreSessionSnapshot {
            spaces: Some(
                ["s1", "s2"]
                    .iter()
                    .map(|id| CoreSpaceSnapshot {
                        id: (*id).to_owned(),
                        title: (*id).to_owned(),
                        system_image_name: "globe".to_owned(),
                        is_pinned_section_collapsed: false,
                        selected_tab_index: None,
                        color_name: None,
                        profile_directory: None,
                    })
                    .collect(),
            ),
            pinned_tab_folders: Some(
                case["folders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|folder| CoreFolderSnapshot {
                        id: text(&folder["id"]).unwrap(),
                        space_id: text(&folder["space"]).unwrap(),
                        parent_folder_id: text(&folder["parent"]),
                        title: text(&folder["id"]).unwrap(),
                        system_image_name: None,
                        is_expanded: folder["expanded"].as_bool().unwrap(),
                        pinned_sibling_rank: folder["rank"].as_f64(),
                    })
                    .collect(),
            ),
            tabs: case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreTabSnapshot {
                    id: text(&tab["id"]),
                    url_string: text(&tab["url"]).unwrap(),
                    pinned_url_string: None,
                    user_title_override: None,
                    placement: match tab["placement"].as_str().unwrap() {
                        "temporary" => CoreTabPlacement::Temporary,
                        "spacePinned" => CoreTabPlacement::SpacePinned,
                        _ => CoreTabPlacement::App,
                    },
                    space_id: text(&tab["space"]),
                    pinned_folder_id: text(&tab["folder"]),
                    pinned_sibling_rank: tab["rank"].as_f64(),
                    last_activity_timestamp: None,
                    page_title: None,
                    system_image_name: None,
                })
                .collect(),
            split_groups: None,
        };
        let rows = ipad_sidebar_rows(
            snapshot,
            "Space".to_owned(),
            text(&case["space"]),
            strings(&case["available"]),
            strings(&case["expandedIDs"]),
        );
        let got = json!(
            rows.iter()
                .map(|section| section
                    .iter()
                    .map(|row| match row {
                        CoreIpadSidebarRow::Tab { id, depth } => json!(["tab", id, depth]),
                        CoreIpadSidebarRow::Folder { id, depth } => json!(["folder", id, depth]),
                    })
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
        if got != *want {
            failures.push(format!("{case}: {got}\n  != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(3)].join("\n"));
}
