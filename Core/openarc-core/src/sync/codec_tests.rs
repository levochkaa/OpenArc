//! The codecs against what the app's `Codable` types answered for valid and broken JSON of every sync and
//! session record. `tests/fixtures/sync-codecs.json.gz` holds each input with Swift's answer: the value
//! written again with sorted keys (with slashes escaped and not), or a refusal. `OPENARC_CODEC_FIXTURES`
//! can name more such files, comma-separated.

use std::io::Read;

use serde_json::Value;

use super::codec::{self, CoreSyncPullResponse, CoreSyncPushResponse};
use super::json::{self, Format, Json, Object};
use super::model::*;
use super::{archive, expiry, mobile_tabs, text, uuid};

const CHECKED_IN: &[u8] = include_bytes!("../../tests/fixtures/sync-codecs.json.gz");

fn fixtures() -> Vec<Value> {
    let mut sources = vec![CHECKED_IN.to_vec()];
    if let Ok(paths) = std::env::var("OPENARC_CODEC_FIXTURES") {
        for path in paths.split(',').filter(|path| !path.is_empty()) {
            sources.push(std::fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}")));
        }
    }
    sources
        .into_iter()
        .flat_map(|bytes| {
            let mut text = String::new();
            if bytes.starts_with(&[0x1f, 0x8b]) {
                flate2::read::GzDecoder::new(bytes.as_slice()).read_to_string(&mut text).unwrap();
            } else {
                text = String::from_utf8(bytes).unwrap();
            }
            match serde_json::from_str::<Value>(&text).unwrap() {
                Value::Array(cases) => cases,
                _ => panic!("expected cases"),
            }
        })
        .collect()
}

fn events_json(events: &[CoreSyncEvent]) -> Json {
    Json::Array(events.iter().map(codec::event_json).collect())
}

fn pull_json(response: &CoreSyncPullResponse) -> Json {
    Object::new()
        .put_some("protocolVersion", response.protocol_version.map(Json::Int))
        .put_some(
            "supportedPushVersions",
            response
                .supported_push_versions
                .as_ref()
                .map(|versions| Json::Array(versions.iter().map(|v| Json::Int(*v)).collect())),
        )
        .put("cursor", Json::Int(response.cursor))
        .put("events", events_json(&response.events))
        .build()
}

fn push_json(response: &CoreSyncPushResponse) -> Json {
    let outcomes = response
        .outcomes
        .iter()
        .map(|outcome| {
            Object::new()
                .put("operationIndex", Json::Int(outcome.operation_index))
                .put(
                    "status",
                    Json::string(match outcome.status {
                        codec::CoreSyncOutcomeStatus::Applied => "applied",
                        codec::CoreSyncOutcomeStatus::Deleted => "deleted",
                        codec::CoreSyncOutcomeStatus::Rejected => "rejected",
                    }),
                )
                .put_some("reason", outcome.reason.as_deref().map(Json::string))
                .build()
        })
        .collect();
    Object::new()
        .put_some("protocolVersion", response.protocol_version.map(Json::Int))
        .put_some("mutationID", response.mutation_id.as_deref().map(Json::string))
        .put("cursor", Json::Int(response.cursor))
        .put("events", events_json(&response.events))
        .put("outcomes", Json::Array(outcomes))
        .build()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Rust's answer in the fixture's shape.
fn answer(kind: &str, input: &str, extra: &Value) -> Value {
    let bytes = input.as_bytes();
    let parsed = || json::parse(bytes).unwrap();
    let encodings = |value: Json| -> Value {
        match (value.write(Format::SORTED), value.write(Format::SORTED_UNESCAPED)) {
            (Ok(sorted), Ok(unescaped)) => serde_json::json!({
                "sorted": String::from_utf8(sorted).unwrap(),
                "unescaped": String::from_utf8(unescaped).unwrap(),
            }),
            _ => serde_json::json!({ "encodeError": true }),
        }
    };
    let refused = serde_json::json!({ "error": true });
    macro_rules! or_refuse {
        ($result:expr) => {
            match $result {
                Ok(value) => value,
                Err(_) => return refused,
            }
        };
    }
    match kind {
        "change" => encodings(codec::change_json(&or_refuse!(codec::change(&parsed())))),
        "v2" | "v3" | "v4" | "v5" | "v6" | "v7" => {
            let version = kind[1..].parse().unwrap();
            encodings(codec::queued_mutation_json(&or_refuse!(codec::queued_mutation(version, bytes))))
        }
        "event" => encodings(codec::event_json(&or_refuse!(codec::event(&parsed())))),
        "outboxBaseline" => encodings(codec::outbox_baseline_json(&or_refuse!(codec::outbox_baseline(bytes)))),
        "boostBaseline" => encodings(codec::boost_baseline_json(&or_refuse!(codec::boost_baseline(bytes)))),
        "mobileTabBaseline" => {
            encodings(codec::mobile_tab_baseline_json(&or_refuse!(codec::mobile_tab_baseline(bytes))))
        }
        "archiveEntry" => {
            let entry = or_refuse!(codec::archive_entry_value(&parsed()));
            let mut out = encodings(codec::archive_entry(&entry));
            out["valid"] = Value::Bool(archive::validate(&entry).is_ok());
            if let Ok(fingerprint) = archive::fingerprint(&entry) {
                out["fingerprint"] = Value::String(hex(&fingerprint));
            }
            out
        }
        "tabSnapshot" => encodings(codec::tab_snapshot_json(&or_refuse!(codec::tab_snapshot(&parsed())))),
        "splitGroup" => encodings(codec::split_group_json(&or_refuse!(codec::split_group(&parsed())))),
        "mobileTabEntries" => {
            let entries = or_refuse!(json::array(&parsed(), codec::mobile_tab_entry));
            encodings(Json::Array(entries.iter().map(codec::mobile_tab_entry_json).collect()))
        }
        "doubles" => {
            let values = or_refuse!(json::array(&parsed(), json::double));
            encodings(Json::Array(values.into_iter().map(Json::Double).collect()))
        }
        "strings" => encodings(Json::strings(&or_refuse!(json::strings(&parsed())))),
        "pull" => encodings(pull_json(&or_refuse!(codec::pull_response(bytes)))),
        "push2" | "push3" | "push4" | "push5" | "push6" | "push7" => {
            let version = kind[4..].parse().unwrap();
            encodings(push_json(&or_refuse!(codec::push_response(version, bytes))))
        }
        "pushRequest" => {
            let version = extra["version"].as_i64().unwrap();
            let mutation = or_refuse!(codec::queued_mutation(version, bytes));
            encodings(codec::push_request_json(&mutation, extra["deviceID"].as_str().unwrap()))
        }
        "pullRequest" => encodings(codec::pull_request_json(
            extra["deviceID"].as_str().unwrap(),
            extra["cursor"].as_i64().unwrap(),
            extra["limit"].as_i64().unwrap(),
            extra.get("protocolVersion").and_then(Value::as_i64),
        )),
        "date" => match mobile_tabs::date(parsed().as_str().unwrap()) {
            None => serde_json::json!({ "date": null }),
            Some(date) => serde_json::json!({
                "date": format!("{:x}", date.to_bits()),
                "string": mobile_tabs::date_string(date),
            }),
        },
        "uuid" => serde_json::json!({ "valid": uuid::is_valid(parsed().as_str().unwrap()) }),
        "fold" => serde_json::json!({ "folded": text::fold_search(parsed().as_str().unwrap()) }),
        "autoArchiveEntry" => {
            let event = or_refuse!(codec::event(&parsed()));
            let CoreSyncEventData::Deleted { auto_archive: Some(recovery), .. } = &event.data else {
                return serde_json::json!({ "entry": null });
            };
            let Ok(entry) = expiry::archive_entry(recovery, &event, "archive-id") else {
                return serde_json::json!({ "entry": null });
            };
            let digest = archive::sha256(&codec::auto_archive_json(recovery).write(Format::SORTED).unwrap());
            serde_json::json!({
                "entry": String::from_utf8(codec::archive_entry(&entry).write(Format::SORTED).unwrap()).unwrap(),
                "digest": hex(&digest),
            })
        }
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn codecs_match_swift() {
    let mut failures = Vec::new();
    let cases = fixtures();
    for (index, case) in cases.iter().enumerate() {
        let kind = case["kind"].as_str().unwrap();
        let input = case["input"].as_str().unwrap();
        let actual = answer(kind, input, &case["extra"]);
        if actual != case["output"] {
            failures
                .push(format!("#{index} {kind}\n  input:  {input}\n  swift:  {}\n  rust:   {actual}", case["output"]));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
}

#[test]
fn session_recovery_export_is_the_mac_apps_pretty_sorted_json() {
    let snapshot = CoreSessionSnapshot {
        spaces: Some(vec![CoreSpaceSnapshot {
            id: "S".into(),
            title: "Home".into(),
            system_image_name: "star".into(),
            is_pinned_section_collapsed: false,
            selected_tab_index: Some(0),
            color_name: None,
            profile_directory: None,
        }]),
        pinned_tab_folders: Some(Vec::new()),
        tabs: vec![CoreTabSnapshot {
            id: Some("T".into()),
            url_string: "https://example.com/a".into(),
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id: Some("S".into()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(1.5),
            page_title: None,
            system_image_name: None,
        }],
        split_groups: None,
    };
    let written = codec::session_recovery_json(&snapshot).write_pretty(Format::SORTED).unwrap();
    let expected = format!(
        "{{\n  \"pinnedTabFolders\" : [\n\n  ],\n  \"spaces\" : [\n    {{\n      \"id\" : \"S\",\n      \
         \"isPinnedSectionCollapsed\" : false,\n      \"selectedTabIndex\" : 0,\n      \"systemImageName\" : \
         \"star\",\n      \"title\" : \"Home\"\n    }}\n  ],\n  \"tabURLStrings\" : [\n    \
         \"https:\\/\\/example.com\\/a\"\n  ],\n  \"tabs\" : [\n    {{\n      \"id\" : \"T\",\n      \
         \"lastActivityTimestamp\" : 1.5,\n      \"placement\" : \"temporary\",\n      \"spaceID\" : \"S\",\n      \
         \"urlString\" : \"https:\\/\\/example.com\\/a\"\n    }}\n  ],\n  \"version\" : {}\n}}",
        crate::profile_document::current_version()
    );
    assert_eq!(String::from_utf8(written).unwrap(), expected);
}
