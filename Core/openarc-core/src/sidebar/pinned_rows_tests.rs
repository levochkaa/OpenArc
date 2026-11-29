//! The Swift sidebar's pinned rows for made-up snapshots (`tests/fixtures/sidebar-pinned-row-cases.json.gz`),
//! recorded in the Mac test target. `OPENARC_SIDEBAR_PINNED_ROW_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn layout(value: &Value) -> CoreSidebarLayout {
    let strings = |value: &Value| value.as_array().unwrap().iter().map(|value| text(value).unwrap()).collect();
    CoreSidebarLayout {
        space_ids: strings(&value["spaces"]),
        app_tab_ids: strings(&value["apps"]),
        tabs: value["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreSidebarTab {
                id: text(&tab[0]).unwrap(),
                space_id: text(&tab[1]).unwrap(),
                placement: match tab[2].as_str().unwrap() {
                    "app" => CoreTabPlacement::App,
                    "spacePinned" => CoreTabPlacement::SpacePinned,
                    _ => CoreTabPlacement::Temporary,
                },
                pinned_folder_id: text(&tab[3]),
                pinned_sibling_rank: tab[4].as_f64(),
            })
            .collect(),
        folders: value["folders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|folder| CoreSidebarFolder {
                id: text(&folder[0]).unwrap(),
                space_id: text(&folder[1]).unwrap(),
                parent_folder_id: text(&folder[2]),
                is_expanded: folder[3].as_bool().unwrap(),
                pinned_sibling_rank: folder[4].as_f64(),
            })
            .collect(),
    }
}

#[test]
fn pinned_rows_match_the_swift_ones() {
    let path = std::env::var("OPENARC_SIDEBAR_PINNED_ROW_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/sidebar-pinned-row-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut failures = Vec::new();
    for (index, case) in fixture.as_array().unwrap().iter().enumerate() {
        let tree = CoreSidebarTree::new(layout(&case["layout"]));
        let revealed: Vec<CoreSidebarRevealedTabs> = case["revealed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| CoreSidebarRevealedTabs {
                folder_id: text(&entry[0]).unwrap(),
                tab_ids: entry[1].as_array().unwrap().iter().map(|id| text(id).unwrap()).collect(),
            })
            .collect();
        let selected = case["selected"]
            .as_array()
            .map(|pair| CoreSidebarSelection { tab_id: text(&pair[0]).unwrap(), pinned_folder_id: text(&pair[1]) });
        for query in case["queries"].as_array().unwrap() {
            let pinned: Vec<String> = query["pinned"].as_array().unwrap().iter().map(|id| text(id).unwrap()).collect();
            let rows: Vec<Value> = tree
                .pinned_rows(text(&query["space"]).unwrap(), pinned, revealed.clone(), selected.clone())
                .into_iter()
                .map(|row| match row {
                    CoreSidebarPinnedRow::Folder {
                        folder_id,
                        child_count,
                        first_section_index,
                        after_section_index,
                        depth,
                        shows_open_tabs,
                    } => json!([
                        "folder",
                        folder_id,
                        child_count,
                        first_section_index,
                        after_section_index,
                        depth,
                        shows_open_tabs
                    ]),
                    CoreSidebarPinnedRow::Tab {
                        tab_id,
                        section_index,
                        pinned_folder_id,
                        folder_child_index,
                        depth,
                    } => {
                        json!(["tab", tab_id, section_index, pinned_folder_id, folder_child_index, depth])
                    }
                })
                .collect();
            if json!(rows) != query["rows"] {
                failures.push(format!("case {index} {}: {}\n  != {}", query["space"], json!(rows), query["rows"]));
            }
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(6)].join("\n"));
}
