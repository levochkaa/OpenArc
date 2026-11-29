//! The Swift document's answers for made-up sessions, edits and mobile tabs
//! (`tests/fixtures/profile-document-cases.json.gz`), recorded in the iOS test target.
//! `OPENARC_PROFILE_DOCUMENT_FIXTURE` names a larger fixture.

use std::collections::HashMap;
use std::io::Read;

use serde_json::{Value, json};

use super::*;
use crate::sync::codec;

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn number(value: &Value) -> f64 {
    match value.as_str() {
        Some("nan") => f64::NAN,
        Some("inf") => f64::INFINITY,
        Some("-inf") => f64::NEG_INFINITY,
        _ => value.as_f64().unwrap(),
    }
}

fn snapshot(value: &Value) -> (CoreSessionSnapshot, i64) {
    let snapshot = CoreSessionSnapshot {
        spaces: value.get("spaces").map(|spaces| {
            spaces
                .as_array()
                .unwrap()
                .iter()
                .map(|space| CoreSpaceSnapshot {
                    id: text(space, "id").unwrap(),
                    title: text(space, "title").unwrap(),
                    system_image_name: text(space, "systemImageName").unwrap(),
                    is_pinned_section_collapsed: space["isPinnedSectionCollapsed"].as_bool().unwrap(),
                    selected_tab_index: space.get("selectedTabIndex").and_then(Value::as_i64),
                    color_name: text(space, "colorName"),
                    profile_directory: text(space, "profileDirectory"),
                })
                .collect()
        }),
        pinned_tab_folders: value.get("pinnedTabFolders").map(|folders| {
            folders
                .as_array()
                .unwrap()
                .iter()
                .map(|folder| CoreFolderSnapshot {
                    id: text(folder, "id").unwrap(),
                    space_id: text(folder, "spaceID").unwrap(),
                    parent_folder_id: text(folder, "parentFolderID"),
                    title: text(folder, "title").unwrap(),
                    system_image_name: text(folder, "systemImageName"),
                    is_expanded: folder["isExpanded"].as_bool().unwrap(),
                    pinned_sibling_rank: folder.get("pinnedSiblingRank").and_then(Value::as_f64),
                })
                .collect()
        }),
        tabs: value["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreTabSnapshot {
                id: text(tab, "id"),
                url_string: text(tab, "urlString").unwrap(),
                pinned_url_string: text(tab, "pinnedURLString"),
                user_title_override: text(tab, "userTitleOverride"),
                placement: codec::placement(&tab["placement"]).unwrap(),
                space_id: text(tab, "spaceID"),
                pinned_folder_id: text(tab, "pinnedFolderID"),
                pinned_sibling_rank: tab.get("pinnedSiblingRank").and_then(Value::as_f64),
                last_activity_timestamp: tab.get("lastActivityTimestamp").and_then(Value::as_f64),
                page_title: text(tab, "pageTitle"),
                system_image_name: text(tab, "systemImageName"),
            })
            .collect(),
        split_groups: None,
    };
    (snapshot, value["version"].as_i64().unwrap())
}

fn described(snapshot: Option<&CoreSessionSnapshot>, version: i64) -> String {
    snapshot.map_or_else(|| "null".to_owned(), |snapshot| format!("{version} {snapshot:?}"))
}

fn expected_snapshot(value: &Value) -> String {
    if value.is_null() {
        return "null".to_owned();
    }
    let (snapshot, version) = snapshot(value);
    described(Some(&snapshot), version)
}

fn record(value: &Value) -> CoreSyncMobileTabRecord {
    CoreSyncMobileTabRecord {
        url_string: text(value, "urlString").unwrap(),
        title: text(value, "title"),
        created_at: number(&value["createdAt"]),
        last_activity_at: value.get("lastActivityAt").filter(|value| !value.is_null()).map(number),
    }
}

fn encode(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else if value.is_nan() {
        json!("nan")
    } else {
        json!(if value > 0.0 { "inf" } else { "-inf" })
    }
}

fn describe_record(record: &CoreSyncMobileTabRecord) -> Value {
    json!({
        "urlString": record.url_string, "title": record.title, "createdAt": encode(record.created_at),
        "lastActivityAt": record.last_activity_at.map(encode),
    })
}

fn describe_entries(entries: &[CoreSyncMobileTabEntry]) -> Value {
    json!(
        entries
            .iter()
            .map(|entry| json!({"id": entry.id, "record": describe_record(&entry.record)}))
            .collect::<Vec<_>>()
    )
}

/// Numbers compare by value: Swift writes `1.0` as `1`.
fn same_json(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same_json(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same_json(value, other)))
        }
        _ => left == right,
    }
}

/// The recording lists every tab whose identity Swift's `Set` of changed tabs holds.
fn changed_ids(activity: &CoreMobileTabActivity) -> Vec<String> {
    let changed: std::collections::HashSet<_> = activity.changed.iter().map(|id| canonical(id)).collect();
    activity.tabs.iter().filter(|entry| changed.contains(&canonical(&entry.id))).map(|entry| entry.id.clone()).collect()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

fn check(failures: &mut Vec<String>, name: String, got: String, want: String) {
    if got != want {
        failures.push(format!("{name}: {got}\n  != {want}"));
    }
}

#[test]
fn documents_match_the_swift_ones() {
    let path = std::env::var("OPENARC_PROFILE_DOCUMENT_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/profile-document-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let title = fixture["defaultSpaceTitle"].as_str().unwrap();
    let input = &fixture["input"];
    let mut failures = Vec::new();

    for (index, (case, want)) in
        input["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let (session, version) = snapshot(&case["snapshot"]);
        let valid = is_valid(session.clone(), version);
        check(&mut failures, format!("case {index} valid"), valid.to_string(), want["valid"].to_string());
        if want["valid"] == json!(true) {
            for (n, (edit, expected)) in
                case["edits"].as_array().unwrap().iter().zip(want["edits"].as_array().unwrap()).enumerate()
            {
                let operations: Result<Vec<_>, _> =
                    edit["operations"].as_array().unwrap().iter().map(codec::folder_operation).collect();
                let got = match operations {
                    Err(_) => "\"undecodable\"".to_owned(),
                    Ok(operations) => {
                        let today = edit["today"].as_bool().unwrap().then(|| number(&edit["now"]));
                        let next = apply(session.clone(), version, operations, today, title.to_owned());
                        described(next.as_ref(), CURRENT_VERSION)
                    }
                };
                let want = if expected.is_string() { expected.to_string() } else { expected_snapshot(expected) };
                check(&mut failures, format!("case {index} edit {n}"), got, want);
            }
            for (n, (activity, expected)) in
                case["activity"].as_array().unwrap().iter().zip(want["activity"].as_array().unwrap()).enumerate()
            {
                let next = record_activity(
                    session.clone(),
                    version,
                    strings(&activity["tabIDs"]),
                    number(&activity["now"]),
                    title.to_owned(),
                );
                check(
                    &mut failures,
                    format!("case {index} activity {n}"),
                    described(next.as_ref(), CURRENT_VERSION),
                    expected_snapshot(expected),
                );
            }
            for (n, (expiry, expected)) in
                case["expiry"].as_array().unwrap().iter().zip(want["expiry"].as_array().unwrap()).enumerate()
            {
                let now = number(&expiry["now"]);
                let interval = expiry["interval"].as_i64().unwrap();
                let ids = expired_tabs(session.clone(), strings(&expiry["protected"]), now, interval);
                let loop_checks: Vec<bool> =
                    session.tabs.iter().map(|tab| is_expired(tab.clone(), now, interval)).collect();
                check(
                    &mut failures,
                    format!("case {index} expiry {n}"),
                    json!({"ids": ids, "loop": loop_checks}).to_string(),
                    expected.to_string(),
                );
            }
        }

        let mobile = &case["mobile"];
        let tabs: Vec<CoreSyncMobileTabEntry> = mobile["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| CoreSyncMobileTabEntry { id: text(entry, "id").unwrap(), record: record(&entry["record"]) })
            .collect();
        let state = CoreSyncMobileTabState {
            live: mobile["live"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(id, value)| (id.clone(), record(value)))
                .collect::<HashMap<_, _>>(),
            deleted: strings(&mobile["deleted"]),
        };
        let now = number(&mobile["now"]);
        let pending = mobile_tabs_pending_upserts(tabs.clone(), strings(&mobile["changed"]), state.clone());
        let activity = mobile_tabs_record_activity(tabs.clone(), strings(&mobile["ids"]), now);
        let got = json!({
            "merge": describe_entries(&mobile_tabs_merge(tabs.clone(), state)),
            "pending": pending.iter().map(|operation| match operation {
                CoreSyncMobileTabOperation::Upsert { id, record } => json!(["upsert", id, describe_record(record)]),
                CoreSyncMobileTabOperation::Delete { id } => json!(["delete", id]),
            }).collect::<Vec<_>>(),
            "activity": activity.map(|activity| json!({"tabs": describe_entries(&activity.tabs), "changed": changed_ids(&activity)})),
            "navigated": tabs.iter().map(|entry| describe_record(&mobile_tab_navigated(entry.record.clone(), text(mobile, "url").unwrap(), now))).collect::<Vec<_>>(),
        });
        if !same_json(&got, &want["mobile"]) {
            failures.push(format!("case {index} mobile: {got}\n  != {}", want["mobile"]));
        }
    }

    for (pair, want) in
        fixture["input"]["activity"].as_array().unwrap().iter().zip(fixture["activity"].as_array().unwrap())
    {
        let got = activity(pair[0].as_f64(), number(&pair[1]));
        if json!(got) != *want {
            failures.push(format!("activity {pair}: {got:?} != {want}"));
        }
    }
    for (value, want) in
        fixture["input"]["formats"].as_array().unwrap().iter().zip(fixture["formats"].as_array().unwrap())
    {
        let seconds = number(value);
        let got = seconds.is_finite().then(|| dates::format(seconds));
        if json!(got) != *want {
            failures.push(format!("format {value}: {got:?} != {want}"));
        }
    }
    for (value, want) in
        fixture["input"]["titles"].as_array().unwrap().iter().zip(fixture["titles"].as_array().unwrap())
    {
        let got = mobile_tab_title(value.as_str().unwrap().to_owned());
        if json!(got) != *want {
            failures.push(format!("title {value}: {got:?} != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}
