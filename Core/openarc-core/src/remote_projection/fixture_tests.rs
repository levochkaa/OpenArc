//! The window's remote-projection decisions as Swift made them (`tests/fixtures/remote-projection-cases.json.gz`).
//! `OPENARC_REMOTE_PROJECTION_FIXTURE` names a larger file.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn placement(raw: &Value) -> CoreTabPlacement {
    match raw.as_str().unwrap() {
        "temporary" => CoreTabPlacement::Temporary,
        "spacePinned" => CoreTabPlacement::SpacePinned,
        _ => CoreTabPlacement::App,
    }
}

fn optional(raw: &Value) -> Option<String> {
    raw.as_str().map(str::to_owned)
}

fn strings(raw: &Value) -> Vec<String> {
    raw.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn projections_match_the_swift_ones() {
    let path = std::env::var("OPENARC_REMOTE_PROJECTION_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/remote-projection-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut failures = Vec::new();
    for (case, want) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
    {
        let remote: Vec<CoreProjectionRemoteTab> = case["remote"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreProjectionRemoteTab {
                sync_id: optional(&tab["id"]),
                placement: placement(&tab["placement"]),
                url_string: tab["url"].as_str().unwrap().to_owned(),
            })
            .collect();
        let local: Vec<CoreProjectionLocalTab> = case["local"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreProjectionLocalTab {
                sync_id: tab["syncID"].as_str().unwrap().to_owned(),
                placement: placement(&tab["placement"]),
                closed_page: tab["closed"].as_bool().unwrap(),
            })
            .collect();
        let pending: Vec<CoreProjectionPending> = case["pending"]
            .as_array()
            .unwrap()
            .iter()
            .map(|binding| CoreProjectionPending {
                engine_id: binding["engineID"].as_str().unwrap().to_owned(),
                sync_id: optional(&binding["id"]),
                url_string: binding["url"].as_str().unwrap().to_owned(),
            })
            .collect();
        let remote_ids: Vec<Option<String>> = remote.iter().map(|tab| tab.sync_id.clone()).collect();
        let local_ids: Vec<String> = local.iter().map(|tab| tab.sync_id.clone()).collect();
        let tab_ids: Vec<String> =
            case["local"].as_array().unwrap().iter().map(|tab| tab["tabID"].as_str().unwrap().to_owned()).collect();
        let plan = remote_projection_plan(remote.clone(), local, pending);
        let current: Vec<Option<String>> = case["current"].as_array().unwrap().iter().map(optional).collect();
        let got = json!({
            "kept": plan.remote,
            "pending": plan.pending.iter().map(|update| json!([update.engine_id, update.replacement, update.navigates])).collect::<Vec<_>>(),
            "close": plan.close.iter().map(|&position| tab_ids[position as usize].clone()).collect::<Vec<_>>(),
            "create": plan.create,
            "existing": want["existing"],
            "pendingIDs": want["pendingIDs"],
            "order": remote_projection_order(remote_ids.clone(), local_ids),
            "insertions": remote_projection_insertions(current, remote_ids, strings(&case["insertPending"]))
                .iter()
                .map(|insertion| json!([insertion.pending, insertion.position]))
                .collect::<Vec<_>>(),
        });
        if got != *want {
            failures.push(format!("{case}: {got}\n  != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(4)].join("\n"));
}
