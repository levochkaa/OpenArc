//! The Swift blocker's answers for made-up and shipped filter lines, lists, requests, pages and settings
//! (`tests/fixtures/content-blocking-cases.json.gz`). `OPENARC_CONTENT_BLOCKING_FIXTURE` names a larger
//! fixture, such as one recorded with the shipped lists.

use std::io::Read;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::blocker::{CoreContentBlocker, CoreContentBlockingSettings, CoreFilterListKind};
use super::engine::{Engine, Request};
use super::filters::{CoreDocumentOption, CoreFilterAnchor, CoreFilterLine, parse, parse_line};
use super::{CoreFilterEngine, rules};

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn option_name(option: CoreDocumentOption) -> &'static str {
    match option {
        CoreDocumentOption::Document => "document",
        CoreDocumentOption::ElementHiding => "elementHiding",
        CoreDocumentOption::GenericHiding => "genericHiding",
    }
}

fn line_value(line: CoreFilterLine) -> Value {
    match line {
        CoreFilterLine::Comment => json!("comment"),
        CoreFilterLine::Skipped => json!("skipped"),
        CoreFilterLine::Cosmetic { filter } => json!({
            "selector": filter.selector, "included": filter.included_domains,
            "excluded": filter.excluded_domains, "exception": filter.is_exception,
        }),
        CoreFilterLine::Network { filter } => json!({
            "pattern": filter.pattern,
            "anchor": match filter.anchor {
                CoreFilterAnchor::None => "none",
                CoreFilterAnchor::Start => "start",
                CoreFilterAnchor::Host => "host",
            },
            "end": filter.end_anchor, "exception": filter.is_exception, "important": filter.is_important,
            "matchCase": filter.match_case, "thirdParty": filter.third_party, "types": filter.types,
            "included": filter.included_domains, "excluded": filter.excluded_domains,
            "documentOptions": filter.document_options.into_iter().map(option_name).collect::<Vec<_>>(),
        }),
    }
}

fn kind(name: &str) -> CoreFilterListKind {
    match name {
        "ads" => CoreFilterListKind::Ads,
        "trackers" => CoreFilterListKind::Trackers,
        _ => CoreFilterListKind::CookieBanners,
    }
}

/// The settings as `JSONEncoder` wrote them, with the per-list sites as a map.
fn settings_value(settings: &CoreContentBlockingSettings) -> Value {
    let mut by_kind = Map::new();
    for entry in &settings.allowed_sites_by_kind {
        by_kind.insert(entry.kind.clone(), json!(entry.sites));
    }
    json!({
        "blocksAds": settings.blocks_ads, "blocksTrackers": settings.blocks_trackers,
        "blocksCookieBanners": settings.blocks_cookie_banners, "allowedSites": settings.allowed_sites,
        "allowedSitesByKind": by_kind,
    })
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_blocker_matches_the_swift_one() {
    let path = std::env::var("OPENARC_CONTENT_BLOCKING_FIXTURE").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/content-blocking-cases.json.gz"),
        std::path::PathBuf::from,
    );
    let mut compressed = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
    let fixture: Value = serde_json::from_str(&compressed).unwrap();
    let cases = &fixture["cases"];
    let want = &fixture["expected"];
    let mut failures = Vec::new();

    for (index, (line, expected)) in
        cases["lines"].as_array().unwrap().iter().zip(want["lines"].as_array().unwrap()).enumerate()
    {
        let got = line_value(parse_line(text(line)));
        if got != *expected {
            failures.push(format!("line {index} {line}: {got} != {expected}"));
        }
    }

    let requests = cases["requests"].as_array().unwrap();
    let documents: Vec<&str> = cases["documents"].as_array().unwrap().iter().map(text).collect();
    let mut first_text = String::new();
    for (number, (spec, expected)) in
        cases["lists"].as_array().unwrap().iter().zip(want["lists"].as_array().unwrap()).enumerate()
    {
        let list_text = match spec["text"].as_str() {
            Some(text) => text.to_owned(),
            None => std::fs::read_to_string(text(&spec["path"])).unwrap(),
        };
        if number == 0 {
            first_text.clone_from(&list_text);
        }
        let list = parse(&list_text);
        let counts = json!([list.network_filters.len(), list.cosmetic_filters.len(), list.skipped_rule_count]);
        if counts != expected["counts"] {
            failures.push(format!("list {number} counts: {counts} != {}", expected["counts"]));
        }
        // `JSONEncoder` without `.sortedKeys` orders keys by its per-process hash seed, so the rules compare as
        // values: whole, or as the hash of their sorted-key form.
        let encoded: Value = serde_json::from_str(&rules::encoded_json(&list)).unwrap();
        let rules_match = if spec["full"].as_bool() == Some(true) {
            serde_json::from_str::<Value>(text(&expected["rules"])).unwrap() == encoded
        } else {
            sha(&serde_json::to_string(&encoded).unwrap()) == text(&expected["rules"])
        };
        if !rules_match {
            failures.push(format!("list {number} rules differ"));
        }
        let engine = Engine::new(&list);
        for (index, (request, blocked)) in requests.iter().zip(expected["blocks"].as_array().unwrap()).enumerate() {
            let got = Request::from_source(
                text(&request["url"]),
                request["source"].as_str(),
                request["type"].as_u64().unwrap() as u16,
            )
            .map_or(Value::Null, |made| json!(engine.blocks(&made, request["document"].as_str())));
            if got != *blocked {
                failures.push(format!("list {number} request {index} {request}: {got} != {blocked}"));
            }
        }
        for (index, document) in documents.iter().enumerate() {
            let mut options: Vec<&str> = engine.document_options(document).into_iter().map(option_name).collect();
            options.sort_unstable();
            if json!(options) != expected["documents"][index] {
                failures.push(format!(
                    "list {number} document {document}: {options:?} != {}",
                    expected["documents"][index]
                ));
            }
            let sheets = json!([
                sha(&engine.hiding_style_sheet(document, true)),
                sha(&engine.hiding_style_sheet(document, false))
            ]);
            if sheets != expected["sheets"][index] {
                failures.push(format!("list {number} sheets for {document} differ"));
            }
        }
    }

    let mut settings = CoreContentBlockingSettings::default();
    for (index, (op, expected)) in
        cases["settings"].as_array().unwrap().iter().zip(want["settings"].as_array().unwrap()).enumerate()
    {
        let url = text(&op["url"]);
        let allowed = op["allowed"].as_bool().unwrap();
        match text(&op["op"]) {
            "allow" => settings.set_allowed(allowed, url),
            "allowKind" => settings.set_kind_allowed(allowed, kind(text(&op["kind"])), url),
            "remove" => settings.remove_allowed_site(text(&op["site"])),
            _ => match kind(text(&op["kind"])) {
                CoreFilterListKind::Ads => settings.blocks_ads = allowed,
                CoreFilterListKind::Trackers => settings.blocks_trackers = allowed,
                CoreFilterListKind::CookieBanners => settings.blocks_cookie_banners = allowed,
            },
        }
        let mut state = expected["state"].clone();
        if state.get("allowedSites").is_none() {
            state["allowedSites"] = json!([]);
        }
        if state.get("allowedSitesByKind").is_none() {
            state["allowedSitesByKind"] = json!({});
        }
        if settings_value(&settings) != state {
            failures.push(format!("settings step {index} {op}: {} != {state}", settings_value(&settings)));
        }
        let kinds: Vec<Vec<&str>> = documents
            .iter()
            .map(|document| settings.kinds_for(document).into_iter().map(CoreFilterListKind::raw_value).collect())
            .collect();
        if json!(kinds) != expected["kinds"] {
            failures.push(format!("settings step {index} kinds: {} != {}", json!(kinds), expected["kinds"]));
        }
        let allowed: Vec<bool> = documents.iter().map(|document| settings.is_allowed(document)).collect();
        if json!(allowed) != expected["allowed"] {
            failures.push(format!("settings step {index} allowed differ"));
        }
        let keys: Vec<Option<String>> = documents.iter().map(|document| super::blocker::site_key(document)).collect();
        if json!(keys) != expected["siteKeys"] {
            failures.push(format!("settings step {index} site keys: {} != {}", json!(keys), expected["siteKeys"]));
        }
    }

    let blocker = CoreContentBlocker::new();
    blocker.update(settings.clone());
    let engine = CoreFilterEngine::from_text(first_text);
    for kind in CoreFilterListKind::ALL {
        blocker.install(kind, Some(Arc::clone(&engine)));
    }
    for (index, (request, expected)) in requests.iter().zip(want["blocker"]["should"].as_array().unwrap()).enumerate() {
        let got = blocker.should_block(
            text(&request["url"]).to_owned(),
            request["source"].as_str().map(str::to_owned),
            request["document"].as_str().unwrap_or("https://site.example/").to_owned(),
            request["type"].as_u64().unwrap() as u16,
        );
        if json!(got) != *expected {
            failures.push(format!("blocker request {index}: {got} != {expected}"));
        }
    }
    for (index, document) in documents.iter().enumerate() {
        let got = json!([
            blocker.hiding_script((*document).to_owned(), (*document).to_owned(), true),
            blocker.hiding_script((*document).to_owned(), "https://site.example/".to_owned(), false),
        ]);
        if got != want["blocker"]["scripts"][index] {
            failures.push(format!("blocker script for {document} differs"));
        }
    }
    let types: Vec<Option<u16>> = (0..=22).map(super::blocker::resource_type).collect();
    if json!(types) != want["blocker"]["types"] {
        failures.push(format!("resource types: {} != {}", json!(types), want["blocker"]["types"]));
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(25)].join("\n"));
}
