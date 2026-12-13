//! The Swift listing's answers for made-up Chromium profiles on disk (`tests/fixtures/chromium-extension-cases.json.gz`).
//! `OPENARC_CHROMIUM_EXTENSION_FIXTURE` names a larger fixture.

use std::io::Read;

use base64::Engine;
use serde_json::{Value, json};

use super::*;

fn materialize(case: &Value, base: &Path) {
    for directory in case["directories"].as_array().unwrap() {
        fs::create_dir_all(base.join(directory.as_str().unwrap())).unwrap();
    }
    for (path, content) in case["files"].as_object().unwrap() {
        let target = base.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        if path.ends_with('/') {
            continue;
        }
        let data = match content {
            Value::String(text) => text.as_bytes().to_vec(),
            other => base64::engine::general_purpose::STANDARD.decode(other["base64"].as_str().unwrap()).unwrap(),
        };
        fs::write(target, data).unwrap();
    }
}

fn by_id(mut values: Vec<Value>) -> Vec<Value> {
    values.sort_by(|left, right| order(left["id"].as_str().unwrap(), right["id"].as_str().unwrap()));
    values
}

// Swift wrote paths with slash separators. Convert only the filesystem paths, never resource URLs.
fn fixture_directory(base: &Path, directory: &str) -> String {
    let relative = Path::new(directory).strip_prefix(base).unwrap();
    format!("$ROOT/{}", relative.to_str().unwrap().replace(std::path::MAIN_SEPARATOR, "/"))
}

#[test]
fn fixture_paths_keep_backslashes_in_unix_names() {
    let base = Path::new("fixture");
    let directory = base.join("Profile 1").join(r"Extensions\id/1.0");
    let expected =
        if cfg!(windows) { "$ROOT/Profile 1/Extensions/id/1.0" } else { r"$ROOT/Profile 1/Extensions\id/1.0" };
    assert_eq!(fixture_directory(base, directory.to_str().unwrap()), expected);
}

#[test]
fn extensions_match_the_swift_ones() {
    let path = std::env::var("OPENARC_CHROMIUM_EXTENSION_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/chromium-extension-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let root = std::env::temp_dir().join(format!("openarc-chromium-extensions-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut failures = Vec::new();
    for (index, (case, want)) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let base = root.join(format!("case{index}"));
        materialize(case, &base);
        let profiles: Vec<String> = case["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|profile| base.join(profile.as_str().unwrap()).to_string_lossy().into_owned())
            .collect();
        let files: Vec<Value> = installed_extension_files(profiles.clone())
            .into_iter()
            .map(|files| {
                assert!(Path::new(&files.directory).join("manifest.json").is_file());
                json!({
                    "id": files.id, "name": files.name, "version": files.version,
                    // Foundation lists names decomposed; both name the same folder.
                    "directory": canonical(&fixture_directory(&base, &files.directory)),
                    "isEnabled": files.is_enabled, "allowsIncognito": files.allows_incognito,
                })
            })
            .collect();
        let extensions: Vec<Value> = installed_extensions(profiles)
            .into_iter()
            .map(|extension| {
                json!({
                    "id": extension.id, "name": extension.name, "version": extension.version,
                    "isEnabled": extension.is_enabled,
                    "icon": extension.icon.map(|icon| base64::engine::general_purpose::STANDARD.encode(&icon.0)),
                    "sidePanel": extension.side_panel_url,
                })
            })
            .collect();
        let mut wanted_files = want["files"].clone();
        for file in wanted_files.as_array_mut().unwrap() {
            file["directory"] = json!(canonical(file["directory"].as_str().unwrap()));
        }
        if json!(files) != wanted_files {
            failures.push(format!("case {index} files: {}\n  != {wanted_files}", json!(files)));
        }
        let wanted = by_id(want["extensions"].as_array().unwrap().clone());
        if by_id(extensions.clone()) != wanted {
            failures.push(format!("case {index} extensions: {}\n  != {}", json!(by_id(extensions)), json!(wanted)));
        }
    }
    let _ = fs::remove_dir_all(&root);
    for (pair, want) in
        fixture["input"]["resources"].as_array().unwrap().iter().zip(fixture["resources"].as_array().unwrap())
    {
        let got = extension_resource_url(pair[0].as_str().unwrap().to_owned(), pair[1].as_str().unwrap().to_owned());
        if json!(got) != *want {
            failures.push(format!("resource {pair}: {got:?} != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(6)].join("\n"));
}

#[test]
fn overlapping_message_markers_keep_the_name() {
    // Swift trapped on `__MSG__`, whose prefix and suffix overlap.
    let manifest = Manifest {
        name: Some("__MSG__".to_owned()),
        short_name: None,
        version: None,
        current_locale: None,
        default_locale: None,
        icons: None,
        action_icons: [None, None, None],
        side_panel_path: None,
        has_side_panel_permission: false,
    };
    assert_eq!(name(&manifest, Path::new("/nonexistent")).as_deref(), Some("__MSG__"));
}
