//! The Swift download rules' answers for made-up histories, updates, manifests and names
//! (`tests/fixtures/download-cases.json.gz`). `OPENARC_DOWNLOAD_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn items(value: &Value) -> Vec<CoreDownloadItem> {
    json::array(value, item).unwrap()
}

fn sorted(items: &[CoreDownloadItem]) -> String {
    String::from_utf8(Json::Array(items.iter().map(item_json).collect()).write(json::Format::SORTED).unwrap()).unwrap()
}

#[test]
fn downloads_match_the_swift_ones() {
    let path = std::env::var("OPENARC_DOWNLOAD_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/download-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let input = &fixture["input"];
    let mut failures = Vec::new();
    let mut check = |name: String, got: Value, want: &Value| {
        if got != *want {
            failures.push(format!("{name}: {got}\n  != {want}"));
        }
    };
    for (index, (case, want)) in
        input["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let history = read_history(case["history"].as_str().unwrap().as_bytes());
        check(format!("case {index} history"), json!(sorted(&history)), &want["history"]);
        let list = items(&case["items"]);
        let record = item(&case["record"]).unwrap();
        check(
            format!("case {index} record"),
            json!(history_record(list.clone(), record).map(|items| sorted(&items))),
            &want["record"],
        );
        let update = &case["update"];
        let update = CoreDownloadUpdate {
            id: update["id"].as_str().unwrap().to_owned(),
            file_name: update["fileName"].as_str().unwrap().to_owned(),
            url_string: update["urlString"].as_str().unwrap().to_owned(),
            full_path: update["fullPath"].as_str().map(str::to_owned),
            received_bytes: update["receivedBytes"].as_i64().unwrap(),
            total_bytes: update["totalBytes"].as_i64().unwrap(),
            current_speed_bytes_per_second: update["currentSpeedBytesPerSecond"].as_i64().unwrap(),
            state: CoreDownloadState::of(update["state"].as_str().unwrap()).unwrap(),
        };
        let now = case["now"].as_f64().unwrap() - SINCE_1970;
        let mut applied = list.clone();
        let position = match applied.iter().position(|item| item.id == update.id) {
            Some(position) => {
                applied[position] =
                    download_applied(Some(applied[position].clone()), update, now, "DEFAULT".to_owned());
                position
            }
            None => {
                applied.insert(0, download_applied(None, update, now, "DEFAULT".to_owned()));
                0
            }
        };
        check(format!("case {index} apply"), json!({"items": sorted(&applied), "index": position}), &want["apply"]);
        check(
            format!("case {index} merge"),
            json!(sorted(&downloads_merge_history(list.clone(), items(&case["others"])))),
            &want["merge"],
        );
        let fractions: Vec<Option<f64>> =
            list.iter().map(|item| download_progress(item.received_bytes, item.total_bytes)).collect();
        let wanted: Vec<Option<f64>> = want["fractions"].as_array().unwrap().iter().map(Value::as_f64).collect();
        check(format!("case {index} fractions"), json!(format!("{fractions:?}")), &json!(format!("{wanted:?}")));
    }
    for (index, (text, want)) in
        input["manifests"].as_array().unwrap().iter().zip(fixture["manifests"].as_array().unwrap()).enumerate()
    {
        let got =
            mobile_download_manifest_read(Bytes(text.as_str().unwrap().as_bytes().to_vec())).ok().map(|entries| {
                let manifest = Object::new()
                    .put("version", Json::Int(1))
                    .put("entries", Json::Array(entries.iter().map(mobile_download_json).collect()))
                    .build();
                String::from_utf8(manifest.write(json::Format::SORTED).unwrap()).unwrap()
            });
        check(format!("manifest {index} {text}"), json!(got), want);
    }
    for (text, want) in input["safe"].as_array().unwrap().iter().zip(fixture["safe"].as_array().unwrap()) {
        check(format!("safe {text}"), json!(mobile_download_safe_filename(text.as_str().unwrap().to_owned())), want);
    }
    for (pair, want) in input["sources"].as_array().unwrap().iter().zip(fixture["sources"].as_array().unwrap()) {
        let got = mobile_download_source_url(pair[0].as_str().map(str::to_owned), pair[1].as_str().map(str::to_owned));
        check(format!("source {pair}"), json!(got), want);
    }
    for (pair, want) in input["fallbacks"].as_array().unwrap().iter().zip(fixture["fallbacks"].as_array().unwrap()) {
        let got = file_name(pair[0].as_str().unwrap(), pair[1].as_str().unwrap(), "DEFAULT");
        check(format!("fallback {pair}"), json!(got), want);
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}

#[test]
fn saved_download_uses_the_local_file_name_and_keeps_the_full_path() {
    let paths = if cfg!(windows) {
        [(r"C:\Downloads\paper.pdf", "paper.pdf"), (r"\\server\share/more\résumé (1).pdf", "résumé (1).pdf")]
    } else {
        [("/Downloads/paper.pdf", "paper.pdf"), (r"/Downloads/more\résumé (1).pdf", r"more\résumé (1).pdf")]
    };
    for (path, expected) in paths {
        let update = CoreDownloadUpdate {
            id: "1".into(),
            file_name: "suggested.pdf".into(),
            url_string: String::new(),
            full_path: Some(path.into()),
            received_bytes: 1,
            total_bytes: 1,
            current_speed_bytes_per_second: 0,
            state: CoreDownloadState::Completed,
        };
        let item = download_applied(None, update, 0.0, "DEFAULT".into());
        assert_eq!(item.file_name, expected);
        assert_eq!(item.full_path.as_deref(), Some(path));
    }
}

#[test]
fn a_phones_manifest_remembers_which_files_a_page_made() {
    let entry = |id: &str, is_generated| CoreMobileDownload {
        id: id.into(),
        filename: "file.bin".into(),
        source_url: Some("https://example.com/file".into()),
        status: CoreMobileDownloadStatus::Completed,
        received_bytes: 1,
        total_bytes: Some(1),
        error: None,
        is_generated,
    };
    let entries = vec![
        entry("11111111-1111-4111-8111-111111111111", true),
        entry("22222222-2222-4222-8222-222222222222", false),
    ];
    let manifest = mobile_download_manifest_write(entries.clone());
    // A file with an address is written as before.
    assert_eq!(String::from_utf8(manifest.0.clone()).unwrap().matches("isGenerated").count(), 1);
    assert_eq!(mobile_download_manifest_read(manifest).unwrap(), entries);
}
