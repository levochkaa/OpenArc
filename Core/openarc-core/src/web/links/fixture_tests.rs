//! The Swift address builders' answers (`tests/fixtures/web-link-cases.json.gz`). `OPENARC_WEB_LINK_FIXTURE`
//! names a larger fixture.

use std::io::Read;

use base64::Engine;
use serde_json::{Value, json};

use super::*;

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn links_match_the_swift_ones() {
    let path = std::env::var("OPENARC_WEB_LINK_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/web-link-cases.json.gz"), Into::into);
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
    let providers = [
        CoreAiSearchProvider::ChatGpt,
        CoreAiSearchProvider::Claude,
        CoreAiSearchProvider::Gemini,
        CoreAiSearchProvider::Perplexity,
        CoreAiSearchProvider::DeepSeek,
    ];
    for (index, query) in strings(&input["queries"]).into_iter().enumerate() {
        let ai: Vec<String> = providers.iter().map(|provider| ai_search_url(*provider, query.clone())).collect();
        // The former Swift builder left literal plus signs unescaped.
        let expected: Vec<_> = strings(&fixture["ai"][index]).iter().map(|url| url.replace('+', "%2B")).collect();
        check(format!("ai {query:?}"), json!(ai), &json!(expected));
        check(
            format!("suggest {query:?}"),
            json!(search_suggestions_url(query.clone())),
            &fixture["suggestURL"][index],
        );
    }
    for (index, answer) in strings(&input["answers"]).into_iter().enumerate() {
        let data = base64::engine::general_purpose::STANDARD.decode(answer).unwrap();
        check(format!("parse {index}"), json!(search_suggestions(Bytes(data))), &fixture["parse"][index]);
    }
    for (index, page) in strings(&input["pages"]).into_iter().enumerate() {
        let translated: Vec<Option<String>> = ["de", "zh-CN", "a b", ""]
            .iter()
            .map(|language| translated_page_url(page.clone(), (*language).to_owned()))
            .collect();
        check(format!("translate {page:?}"), json!(translated), &fixture["translate"][index]);
        check(format!("service {page:?}"), json!(favicon_service_url(page.clone())), &fixture["service"][index]);
    }
    for (index, quote) in fixture["quotes"].as_array().unwrap().iter().enumerate() {
        let lines: Vec<CoreQuoteLine> = quote["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| CoreQuoteLine {
                text: line["text"].as_str().unwrap().to_owned(),
                words: line["words"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|word| CoreTextRange { start: word[0].as_u64().unwrap(), end: word[1].as_u64().unwrap() })
                    .collect(),
            })
            .collect();
        let page = input["quotes"][index][0].as_str().unwrap().to_owned();
        check(format!("quote {index}"), json!(quote_link_url(page, lines)), &quote["url"]);
    }
    for (index, pair) in input["markdown"].as_array().unwrap().iter().enumerate() {
        let got = markdown_link(pair[0].as_str().unwrap().to_owned(), pair[1].as_str().unwrap().to_owned());
        check(format!("markdown {pair}"), json!(got), &fixture["markdown"][index]);
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}
