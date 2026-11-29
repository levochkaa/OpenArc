//! Checks the search index, page text and the history store against what the Swift code answered
//! (`tests/fixtures/search-cases.json.gz`). `OPENARC_SEARCH_FIXTURES` names extra fixture files. The Swift
//! side wrote `⟨display:…⟩` and `⟨host:…⟩` where it called the address display functions the core already
//! had; the test fills them in with the core's own.

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::history::{CoreHistoryStore, CoreHistorySuggestion};
use super::text::{address, address_text, cleaned_page_title};
use super::{CoreSearchIndex, edit_distance, normalized, words};
use crate::import::CoreSearchDocument;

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

const NEW_TAB: &str = "⟨new tab⟩";

/// The Swift answer with its placeholders filled in.
fn filled(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            if let Some(url) = text.strip_prefix("⟨display:").and_then(|rest| rest.strip_suffix('⟩')) {
                return json!(
                    crate::web::display::url_display_string(url.to_owned()).unwrap_or_else(|| NEW_TAB.to_owned())
                );
            }
            if let Some(host) = text.strip_prefix("⟨host:").and_then(|rest| rest.strip_suffix('⟩')) {
                return json!(crate::web::display::host_display_string(host.to_owned()));
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(filled).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), filled(value))).collect())
        }
        other => other.clone(),
    }
}

fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(l, r)| same(l, r))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
        }
        (left, right) => left == right,
    }
}

fn hex(data: &Option<crate::bytes::Bytes>) -> Value {
    data.as_ref().map_or(Value::Null, |data| json!(data.iter().map(|byte| format!("{byte:02x}")).collect::<String>()))
}

fn suggestion(value: &CoreHistorySuggestion) -> Value {
    json!({"t": value.title, "d": value.detail.clone().unwrap_or_else(|| NEW_TAB.to_owned()), "u": value.url_string, "i": hex(&value.icon)})
}

fn document(value: &CoreSearchDocument) -> Value {
    let last = if value.last_visit > 1_790_000_000.0 { json!("now") } else { json!(value.last_visit) };
    json!({"t": value.title, "u": value.url_string, "v": value.visit_count, "ty": value.typed_count, "l": last})
}

fn page(entry: &Value) -> CoreSearchDocument {
    CoreSearchDocument {
        title: entry["title"].as_str().unwrap().to_owned(),
        url_string: entry["url"].as_str().unwrap().to_owned(),
        visit_count: entry["visits"].as_i64().unwrap(),
        typed_count: entry["typed"].as_i64().unwrap(),
        last_visit: entry["last"].as_f64().unwrap(),
    }
}

fn history(entry: &Value, home: &std::path::Path) -> Value {
    // A recording of a copied real profile names its folder, which is read in place.
    let real = entry["directory"].as_str().map(PathBuf::from);
    let home = real.clone().unwrap_or_else(|| home.to_path_buf());
    let profile = home.join("Default");
    if real.is_none() {
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&profile).unwrap();
    }
    for (name, key) in [("History", "history"), ("Favicons", "favicons")] {
        if let Some(script) = entry[key].as_str() {
            let connection = rusqlite::Connection::open(profile.join(name)).unwrap();
            connection.execute_batch(script).unwrap();
        }
    }
    if let Some(imported) = entry.get("imported").filter(|value| !value.is_null() && real.is_none()) {
        fs::write(profile.join("OpenArcImportedHistory.json"), serde_json::to_vec(imported).unwrap()).unwrap();
    }
    let store = CoreHistoryStore::new(vec![profile.to_string_lossy().into_owned()]);
    let mut results = Vec::new();
    for step in entry["steps"].as_array().unwrap() {
        let maximum = step.get("max").and_then(Value::as_u64).unwrap_or(0) as u32;
        let text = |key: &str| step[key].as_str().unwrap_or_default().to_owned();
        let result = match step["op"].as_str().unwrap() {
            "recent" => store.recent_suggestions(maximum).iter().map(suggestion).collect(),
            "prefix" => store.recent_suggestions_with_prefix(text("prefix"), maximum).iter().map(suggestion).collect(),
            "suggest" => store
                .suggestions(text("query"), maximum, step["exclude"].as_str().map(str::to_owned))
                .iter()
                .map(suggestion)
                .collect(),
            "pages" => store.pages(text("query"), maximum).iter().map(document).collect(),
            "visit" => {
                store.note_visit(text("title"), text("url"));
                Value::Null
            }
            "index" => {
                store.prepare_search_index();
                Value::Null
            }
            "icons" => {
                let urls =
                    step["urls"].as_array().unwrap().iter().map(|url| url.as_str().unwrap().to_owned()).collect();
                json!(
                    store
                        .page_icons(urls)
                        .into_iter()
                        .map(|(url, icon)| (url, hex(&Some(icon))))
                        .collect::<serde_json::Map<_, _>>()
                )
            }
            other => panic!("unknown step {other}"),
        };
        store.wait_for_search_index();
        results.push(result);
    }
    if real.is_none() {
        let _ = fs::remove_dir_all(&home);
    }
    Value::Array(results)
}

fn check(path: &PathBuf, failures: &mut Vec<String>) -> usize {
    let fixture = read(path);
    let cases = &fixture["cases"];
    let expected = &fixture["expected"];
    let mut checked = 0;
    let mut compare = |what: String, found: Value, answer: &Value| {
        checked += 1;
        let answer = filled(answer);
        if !same(&found, &answer) {
            failures.push(format!("{what}\n  swift: {answer}\n  rust:  {found}"));
        }
    };
    for (text, answer) in cases["text"].as_array().unwrap().iter().zip(expected["text"].as_array().unwrap()) {
        let text = text.as_str().unwrap();
        compare(format!("text {text:?}"), json!({"n": normalized(text), "w": words(text)}), answer);
    }
    for (pair, answer) in cases["distance"].as_array().unwrap().iter().zip(expected["distance"].as_array().unwrap()) {
        let (a, b) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
        compare(
            format!("distance {pair}"),
            json!(edit_distance(a.as_bytes(), b.as_bytes(), pair[2].as_u64().unwrap() as usize)),
            answer,
        );
    }
    for (entry, answer) in cases["index"].as_array().unwrap().iter().zip(expected["index"].as_array().unwrap()) {
        let index = CoreSearchIndex::build(entry["documents"].as_array().unwrap().iter().map(page).collect());
        let found: Vec<Vec<usize>> = entry["queries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|query| {
                index.search_where(
                    query.as_str().unwrap(),
                    entry["limit"].as_u64().unwrap() as usize,
                    entry["now"].as_f64().unwrap(),
                    |_| true,
                )
            })
            .collect();
        compare(format!("index {}", entry["queries"]), json!(found), answer);
    }
    for (url, answer) in cases["address"].as_array().unwrap().iter().zip(expected["address"].as_array().unwrap()) {
        let url = url.as_str().unwrap();
        compare(
            format!("address {url:?}"),
            json!({"a": address(url), "t": address_text(url).unwrap_or_else(|| NEW_TAB.to_owned())}),
            answer,
        );
    }
    for (pair, answer) in cases["titles"].as_array().unwrap().iter().zip(expected["titles"].as_array().unwrap()) {
        let (title, url) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
        compare(format!("title {pair}"), json!(cleaned_page_title(title, url)), answer);
    }
    let scratch = std::env::temp_dir().join(format!("openarc-history-fixture-{}", std::process::id()));
    for (number, (entry, answer)) in
        cases["history"].as_array().unwrap().iter().zip(expected["history"].as_array().unwrap()).enumerate()
    {
        let found = history(entry, &scratch.join(format!("history-{number}")));
        compare(format!("history {number} {}", entry["steps"]), found, answer);
    }
    let _ = fs::remove_dir_all(&scratch);
    checked
}

#[test]
fn search_answers_as_the_swift_code_did() {
    let mut files = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/search-cases.json.gz")];
    if let Ok(extra) = std::env::var("OPENARC_SEARCH_FIXTURES") {
        files.extend(extra.split(',').filter(|path| !path.is_empty()).map(PathBuf::from));
    }
    let mut failures = Vec::new();
    let checked: usize = files.iter().map(|file| check(file, &mut failures)).sum();
    assert!(checked > 0);
    assert!(failures.is_empty(), "{} of {checked} answers differ:\n{}", failures.len(), failures.join("\n"));
}

/// Times the command bar's history suggestions on a copied profile named by `OPENARC_HISTORY_BENCH`.
#[test]
#[ignore = "a measurement, run by hand"]
fn history_suggestions_take_this_long() {
    let Ok(directory) = std::env::var("OPENARC_HISTORY_BENCH") else { return };
    let store = CoreHistoryStore::new(vec![format!("{directory}/Default")]);
    store.prepare_search_index();
    store.wait_for_search_index();
    let queries =
        ["g", "gi", "git", "gith", "githu", "github", "y", "yo", "you", "open", "openarc", "rust doc", "gihtub"];
    let start = std::time::Instant::now();
    let mut count = 0;
    for _ in 0..20 {
        for query in queries {
            count += store.suggestions(query.to_owned(), 8, None).len();
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!("rust: {:.2} ms per keystroke ({count} results)", elapsed * 1000.0 / (20 * queries.len()) as f64);
}

#[test]
#[ignore = "a measurement, run by hand"]
fn history_suggestion_parts_take_this_long() {
    let Ok(directory) = std::env::var("OPENARC_HISTORY_BENCH") else { return };
    let store = CoreHistoryStore::new(vec![format!("{directory}/Default")]);
    store.prepare_search_index();
    store.wait_for_search_index();
    let index = CoreSearchIndex::build(store.pages(String::new(), 100_000));
    let queries =
        ["g", "gi", "git", "gith", "githu", "github", "y", "yo", "you", "open", "openarc", "rust doc", "gihtub"];
    let rounds: usize = std::env::var("OPENARC_BENCH_ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(20);
    let time = |label: &str, run: &dyn Fn(&str)| {
        let start = std::time::Instant::now();
        for _ in 0..rounds {
            for query in queries {
                run(query);
            }
        }
        println!("{label}: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0 / (rounds * queries.len()) as f64);
    };
    time("search", &|query| {
        index.search_where(query, 8, 0.0, |_| true);
    });
    time("words", &|query| {
        words(query);
    });
    let urls: Vec<String> = index.documents().iter().take(8).map(|document| document.url_string.clone()).collect();
    time("rows", &|_| {
        for url in &urls {
            super::text::page_title("Title", url);
            address_text(url);
        }
    });
}
