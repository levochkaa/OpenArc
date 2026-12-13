//! Checks the importers against what the Swift readers answered for made-up homes: other browsers' files,
//! databases and archives, and the calls made on them (`tests/fixtures/import-cases.json.gz`).
//! `OPENARC_IMPORT_FIXTURES` names extra fixture files, comma-separated, plain or gzip JSON. A file with a
//! `home` records what the Swift readers answered for a real home, which is then read in place.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{Value, json};

use super::sidebar::{CoreImportSymbols, CoreImportedSidebarNode, CoreImportedTheme, SidebarResult};
use super::sources::ImportPlatform;
use super::*;

const PASSWORD: &[u8] = b"peanuts-secret";

/// The Swift harness's stand-in for the platform's symbols.
struct FakeSymbols;

impl CoreImportSymbols for FakeSymbols {
    fn symbol_exists(&self, name: String) -> bool {
        name.ends_with(".fill") || name == "briefcase" || name == "cloud"
    }
}

fn read_fixture(path: &Path) -> Value {
    let bytes = fs::read(path).expect("the fixture");
    let text = if bytes.starts_with(&[0x1F, 0x8B]) {
        let mut text = String::new();
        flate2::read::GzDecoder::new(bytes.as_slice()).read_to_string(&mut text).expect("gzip");
        text
    } else {
        String::from_utf8(bytes).expect("UTF-8")
    };
    serde_json::from_str(&text).expect("JSON")
}

fn materialize(case: &Value, home: &Path) {
    let _ = fs::remove_dir_all(home);
    fs::create_dir_all(home).unwrap();
    let set_mtime = |path: &Path, entry: &Value| {
        if let Some(mtime) = entry.get("mtime").and_then(Value::as_f64) {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(mtime);
            fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
        }
    };
    for (path, entry) in case["files"].as_object().unwrap() {
        let file = home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let data = match entry.get("text") {
            Some(text) => text.as_str().unwrap().as_bytes().to_vec(),
            None => base64::engine::general_purpose::STANDARD.decode(entry["base64"].as_str().unwrap()).unwrap(),
        };
        fs::write(&file, data).unwrap();
        set_mtime(&file, entry);
    }
    for (path, entry) in case["sql"].as_object().unwrap() {
        let file = home.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        // SQLite normalizes Windows directories ending in a dot, even with a verbatim path.
        // Populate the database at the root, then move it into the recorded profile using std.
        let staged = home.join("fixture.sqlite");
        let connection = rusqlite::Connection::open(&staged).unwrap();
        connection.execute_batch(entry["script"].as_str().unwrap()).unwrap();
        connection.close().unwrap();
        fs::rename(staged, &file).unwrap();
        set_mtime(&file, entry);
    }
}

fn relative(path: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let Some(rest) = path.strip_prefix(home.as_ref()) else { return path.to_owned() };
    // Only the fixture's filesystem paths use the recording platform's separators.
    #[cfg(windows)]
    let rest = rest.replace('\\', "/");
    format!("~{rest}")
}

fn items(list: Option<Vec<CoreBookmarkImportItem>>) -> Value {
    match list {
        None => Value::Null,
        Some(list) => Value::Array(
            list.into_iter()
                .map(|item| json!({"t": item.title, "u": item.url_string, "c": items(Some(item.children))}))
                .collect(),
        ),
    }
}

fn documents(list: Vec<CoreSearchDocument>) -> Value {
    list.into_iter()
        .map(|document| {
            json!({"t": document.title, "u": document.url_string, "v": document.visit_count, "ty": document.typed_count,
                   "l": document.last_visit})
        })
        .collect()
}

fn logins(list: Vec<CoreImportedLogin>) -> Value {
    list.into_iter().map(|login| json!({"o": login.origin, "n": login.username, "p": login.password})).collect()
}

fn cookies(list: Vec<CoreImportedCookie>) -> Value {
    list.into_iter()
        .map(|cookie| {
            json!({"h": cookie.host, "n": cookie.name, "v": cookie.value, "p": cookie.path, "e": cookie.expires,
                   "s": cookie.is_secure, "ho": cookie.is_http_only, "ss": cookie.same_site})
        })
        .collect()
}

fn profile(value: &CoreImportProfile, home: &Path) -> Value {
    json!({"name": value.name, "dir": relative(&value.directory, home), "last": value.last_used})
}

fn node(value: &CoreImportedSidebarNode) -> Value {
    match value {
        CoreImportedSidebarNode::Tab { title, saved_title, url_string } => {
            json!({"tab": [title, saved_title, url_string]})
        }
        CoreImportedSidebarNode::Folder { title, icon, children } => {
            json!({"folder": [title, icon, children.iter().map(node).collect::<Vec<_>>()]})
        }
    }
}

fn theme(value: &Option<CoreImportedTheme>) -> Value {
    let Some(value) = value else { return Value::Null };
    json!({
        "colors": value.colors.iter().map(|color| json!([color.red, color.green, color.blue])).collect::<Vec<_>>(),
        "wheel": if value.analogous { "analogous" } else { "complementary" },
        "intensity": value.intensity.unwrap_or(-1.0),
        "noise": value.noise.unwrap_or(-1.0),
        "texture": value.texture.clone().unwrap_or_else(|| "unset".to_owned()),
    })
}

fn sidebar(result: SidebarResult) -> Value {
    match result {
        Ok(value) => json!({
            "spaces": value.spaces.iter().map(|space| json!({"t": space.title, "i": space.icon,
                "p": space.pinned.iter().map(node).collect::<Vec<_>>(), "th": theme(&space.theme),
                "pd": space.profile_directory})).collect::<Vec<_>>(),
            "fav": value.favorites.iter().map(node).collect::<Vec<_>>(),
            "names": value.profile_names,
        }),
        Err(sidebar::CoreSidebarImportError::Missing) => json!({"error": "missing"}),
        Err(sidebar::CoreSidebarImportError::Unreadable) => json!({"error": "unreadable"}),
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len()).step_by(2).map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap()).collect()
}

fn hex(data: Option<Vec<u8>>) -> Value {
    data.map_or(Value::Null, |data| Value::String(data.iter().map(|byte| format!("{byte:02x}")).collect()))
}

fn run(call: &Value, home: &Path) -> Value {
    let locations = CoreImportLocations {
        home: home.to_string_lossy().into_owned(),
        application_support: home.join("Library/Application Support").to_string_lossy().into_owned(),
    };
    let file = call.get("file").and_then(Value::as_str).map(|file| home.join(file));
    let source = call.get("source").and_then(Value::as_str).and_then(|id| sources::import_source_named(id.to_owned()));
    let limit = call.get("limit").and_then(Value::as_i64).unwrap_or(50_000);
    match call["call"].as_str().unwrap() {
        "chromium_bookmarks" => items(Some(chromium::bookmark_items(file.as_deref().unwrap()))),
        "netscape" => items(Some(netscape::bookmark_items(&fs::read(file.unwrap()).unwrap(), "Untitled Folder"))),
        "csv" => {
            let data = fs::read(file.unwrap()).unwrap();
            json!({
                "rows": String::from_utf8(data.clone()).ok().map(|text| safari::csv_rows(&text)),
                "logins": logins(safari::logins(&data)),
            })
        }
        "safari_history" => safari::history_documents(&fs::read(file.unwrap()).unwrap()).map_or(Value::Null, documents),
        "safari_archive" => {
            let archive = file.unwrap();
            json!({
                "bookmarks": items(safari::archive_bookmark_items(&archive, "Untitled Folder")),
                "history": documents(safari::archive_history(&archive, limit)),
                "logins": logins(safari::archive_logins(&archive)),
            })
        }
        "decrypt" => {
            let key = chromium::derived_key(&bytes(call["password"].as_str().unwrap()));
            json!({"key": hex(Some(key.clone())), "plain": hex(chromium::decrypt(&bytes(call["hex"].as_str().unwrap()), &key))})
        }
        "profile" => {
            let source = source.unwrap();
            let directory = home.join(call["directory"].as_str().unwrap()).to_string_lossy().into_owned();
            let key = call["key"].as_bool().unwrap().then(|| chromium::derived_key(PASSWORD));
            let now = call["now"].as_f64().unwrap();
            let saved = match (source.engine(), &key) {
                (CoreImportEngine::Chromium, Some(key)) => chromium::logins(Path::new(&directory), key),
                _ => Vec::new(),
            };
            json!({
                "bookmarks": items(import_profile_bookmarks(source, directory.clone())),
                "history": documents(import_profile_history(source, directory.clone(), limit)),
                "logins": logins(saved),
                "cookies": cookies(import_profile_cookies(source, directory.clone(), key, now)),
                "extensions": chromium::extension_store_urls(Path::new(&directory)),
            })
        }
        "profiles" => {
            let source = source.unwrap();
            let paths = |list: Vec<PathBuf>| {
                list.iter().map(|path| relative(&path.to_string_lossy(), home)).collect::<Vec<_>>()
            };
            json!({
                "profiles": source.import_profiles(&locations).iter().map(|value| profile(value, home)).collect::<Vec<_>>(),
                "data": source.data_directory(&locations).map(|path| relative(&path.to_string_lossy(), home)),
                "roots": paths(source.chromium_user_data_directories(&locations)),
                "folders": paths(source.chromium_profile_directories(&locations)),
            })
        }
        "sidebar" => sidebar(sidebar::load_with(source.unwrap(), &locations, &FakeSymbols)),
        "detect" => {
            let installed: Vec<&str> =
                call["installed"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
            let sources: Vec<CoreImportSource> = CoreImportSource::ALL
                .into_iter()
                .filter(|source| source.bundle_identifiers().iter().any(|id| installed.contains(id)))
                .collect();
            sources::detect(&locations, &sources)
                .into_iter()
                .map(|found| {
                    json!({"source": found.source.id(), "dir": relative(&found.profile_directory, home), "name": found.profile_name,
                           "last": found.last_used, "profiles": found.profiles.iter().map(|value| profile(value, home)).collect::<Vec<_>>(),
                           "app": sources.contains(&found.source)})
                })
                .collect()
        }
        other => panic!("unknown call {other}"),
    }
}

/// Values equal as JSON, with numbers compared by value (`crate::fixture_numbers_agree`).
fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => match (left.as_f64(), right.as_f64()) {
            (Some(left), Some(right)) => crate::fixture_numbers_agree(left, right),
            (left, right) => left == right,
        },
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
        }
        (left, right) => left == right,
    }
}

fn check(path: &Path) -> (usize, Vec<String>) {
    let fixture = read_fixture(path);
    let cases = fixture["cases"].as_array().unwrap();
    let expected = fixture["expected"].as_array().unwrap();
    let scratch = std::env::temp_dir().join(format!("openarc-import-fixture-{}", std::process::id()));
    // Use a verbatim Windows path so creating the recorded Firefox directory "x." preserves its final dot.
    #[cfg(windows)]
    let scratch = {
        fs::create_dir_all(&scratch).unwrap();
        fs::canonicalize(scratch).unwrap()
    };
    // A recording of this device's own browsers names the home it read, and nothing is written.
    let real = fixture.get("home").and_then(Value::as_str).map(PathBuf::from);
    let mut failures = Vec::new();
    let mut calls = 0;
    for (index, (case, expected)) in cases.iter().zip(expected).enumerate() {
        let home = real.clone().unwrap_or_else(|| scratch.join(format!("case-{index}")));
        if real.is_none() {
            materialize(case, &home);
        }
        for (number, (call, answer)) in
            case["calls"].as_array().unwrap().iter().zip(expected.as_array().unwrap()).enumerate()
        {
            let kind = call["call"].as_str().unwrap();
            if kind == "webkit" {
                continue;
            }
            if let Some(id) = call.get("source").and_then(Value::as_str)
                && sources::import_source_named(id.to_owned()).is_none()
            {
                continue;
            }
            calls += 1;
            let found = run(call, &home);
            let mut expected_answer = answer.clone();
            if kind == "profiles"
                && let Some(obj) = expected_answer.as_object_mut()
            {
                obj.remove("webkit");
            }
            if kind == "detect"
                && let Some(list) = expected_answer.as_array_mut()
            {
                list.retain(|entry| {
                    entry
                        .get("source")
                        .and_then(Value::as_str)
                        .and_then(|id| sources::import_source_named(id.to_owned()))
                        .is_some()
                });
            }
            if !same(&found, &expected_answer) {
                failures
                    .push(format!("case {index} call {number} {call}\n  swift: {expected_answer}\n  rust:  {found}"));
            }
        }
        if real.is_none() {
            let _ = fs::remove_dir_all(&home);
        }
    }
    let _ = fs::remove_dir_all(&scratch);
    (calls, failures)
}

#[test]
fn importers_answer_as_the_swift_readers_did() {
    let mut files = vec![crate::manifest_dir().join("tests/fixtures/import-cases.json.gz")];
    if let Ok(extra) = std::env::var("OPENARC_IMPORT_FIXTURES") {
        files.extend(extra.split(',').filter(|path| !path.is_empty()).map(PathBuf::from));
    }
    let mut failures = Vec::new();
    let mut calls = 0;
    for file in files {
        // The Swift readers ran on the Mac: the importers read its layout of the made-up homes on every system.
        let (count, found) = ImportPlatform::reading_as(ImportPlatform::Mac, || check(&file));
        calls += count;
        failures.extend(found);
    }
    assert!(calls > 0);
    assert!(failures.is_empty(), "{} of {calls} calls differ:\n{}", failures.len(), failures.join("\n"));
}
