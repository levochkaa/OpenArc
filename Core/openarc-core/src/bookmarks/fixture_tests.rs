//! Checks the bookmarks file against what the Swift store wrote, byte for byte, for made-up files and
//! changes (`tests/fixtures/bookmark-cases.json.gz`). The Swift store ran with a clock and GUIDs the test
//! repeats. `OPENARC_BOOKMARK_FIXTURES` names extra fixture files.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::{BookmarkSearch, CoreBookmarkItem, CoreBookmarkStore, bookmarks_matching, normalized_text, normalized_url};
use crate::import::CoreBookmarkImportItem;

fn read(path: &PathBuf) -> Value {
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

fn items(list: &[CoreBookmarkItem]) -> Value {
    list.iter()
        .map(|item| json!({"id": item.id, "f": item.is_folder, "t": item.title, "u": item.url_string, "c": items(&item.children)}))
        .collect()
}

fn import_items(value: &Value) -> Vec<CoreBookmarkImportItem> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| CoreBookmarkImportItem {
            title: item["title"].as_str().unwrap().to_owned(),
            url_string: item["url"].as_str().map(str::to_owned),
            children: import_items(&item["children"]),
        })
        .collect()
}

fn check(path: &PathBuf, failures: &mut Vec<String>) -> usize {
    let fixture = read(path);
    let cases = &fixture["cases"];
    let expected = &fixture["expected"];
    let scratch = std::env::temp_dir().join(format!("openarc-bookmark-fixture-{}", std::process::id()));
    let mut checked = 0;
    for (number, (case, answers)) in
        cases["stores"].as_array().unwrap().iter().zip(expected["stores"].as_array().unwrap()).enumerate()
    {
        let directory = scratch.join(format!("store-{number}/Default"));
        let _ = fs::remove_dir_all(directory.parent().unwrap());
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("Bookmarks");
        if let Some(initial) = case["initial"].as_str() {
            fs::write(&file, initial).unwrap();
        }
        let now = Arc::new(AtomicU64::new(0));
        let guids = Arc::new(AtomicU64::new(0));
        let clock = Arc::clone(&now);
        let counter = Arc::clone(&guids);
        let store = CoreBookmarkStore::with(
            vec![directory.clone()],
            "Untitled Folder".to_owned(),
            Box::new(move || f64::from_bits(clock.load(Ordering::SeqCst))),
            Box::new(move || format!("guid-{:06}", counter.fetch_add(1, Ordering::SeqCst) + 1)),
        );
        for (index, (op, answer)) in case["ops"].as_array().unwrap().iter().zip(answers.as_array().unwrap()).enumerate()
        {
            now.store((1_795_000_000.25 + index as f64 * 10.5).to_bits(), Ordering::SeqCst);
            let text = |key: &str| op[key].as_str().unwrap_or_default().to_owned();
            let folder = op["folder"].as_str().map(str::to_owned);
            let position = op["index"].as_i64();
            let result = match op["op"].as_str().unwrap() {
                "add" => json!(store.add_bookmark(text("title"), text("url"))),
                "remove" => json!(store.remove_bookmark(text("url"))),
                "delete" => json!(store.delete_bookmark(text("id"))),
                "rename" => json!(store.rename_bookmark(text("id"), text("title"))),
                "readdress" => json!(store.update_bookmark_address(text("id"), text("url"))),
                "move" => json!(store.move_bookmark(text("id"), folder)),
                "moveTo" => json!(store.move_bookmark_to(text("id"), folder, position.unwrap_or(0))),
                "insert" => json!(store.insert_bookmark(text("title"), text("url"), folder, position)),
                "insertFolder" => json!(store.insert_folder(text("title"), folder, position)),
                "create" => json!(store.create_folder(text("title"))),
                "import" => json!(store.import_items(import_items(&op["items"]), "Imported from Chrome".to_owned())),
                "contains" => json!(store.contains_bookmark(text("url"))),
                other => panic!("unknown op {other}"),
            };
            let bytes = fs::read_to_string(&file).ok();
            let rows = store.bookmark_bar_items();
            let parsed =
                store.bookmark_bar_contents().and_then(|raw| BookmarkSearch::from_bytes(&raw)).unwrap_or_default();
            for query in ["example", "http", "a"] {
                let kept: Vec<_> = parsed.matching(query, 9).into_iter().cloned().collect();
                let fresh = bookmarks_matching(rows.clone(), query.to_owned(), 9);
                assert_eq!(kept, fresh, "store {number} op {index} query {query}");
            }
            let found = json!({"a": result, "file": bytes, "items": items(&rows)});
            checked += 1;
            if found != *answer {
                failures.push(format!("store {number} op {index} {op}\n  swift: {answer}\n  rust:  {found}"));
                break;
            }
        }
        let _ = fs::remove_dir_all(directory.parent().unwrap());
    }
    for (text, answer) in cases["texts"].as_array().unwrap().iter().zip(expected["texts"].as_array().unwrap()) {
        checked += 1;
        let found = normalized_text(text.as_str().unwrap());
        if json!(found) != *answer {
            failures.push(format!("text {text}\n  swift: {answer}\n  rust:  {found:?}"));
        }
    }
    for (url, answer) in cases["urls"].as_array().unwrap().iter().zip(expected["urls"].as_array().unwrap()) {
        checked += 1;
        let url = url.as_str().unwrap();
        let found = normalized_url(&crate::import::foundation::uppercased(url)) == normalized_url(url);
        if json!(found) != *answer {
            failures.push(format!("url {url:?}\n  swift: {answer}\n  rust:  {found}"));
        }
    }
    let _ = fs::remove_dir_all(&scratch);
    checked
}

#[test]
fn bookmarks_change_the_file_as_the_swift_store_did() {
    let mut files = vec![crate::manifest_dir().join("tests/fixtures/bookmark-cases.json.gz")];
    if let Ok(extra) = std::env::var("OPENARC_BOOKMARK_FIXTURES") {
        files.extend(extra.split(',').filter(|path| !path.is_empty()).map(PathBuf::from));
    }
    let mut failures = Vec::new();
    let checked: usize = files.iter().map(|file| check(file, &mut failures)).sum();
    assert!(checked > 0);
    assert!(failures.is_empty(), "{} of {checked} answers differ:\n{}", failures.len(), failures.join("\n"));
}
