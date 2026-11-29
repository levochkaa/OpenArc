//! Instant Links' web search: the person's search engine loads its results in a tab, with their sign-ins and
//! consent, and a script reads the organic results off the page, best first, without ads.

use super::search_engine::CoreSearchEngine;

const SCRIPT: &str = include_str!("instant_links.js");

/// Result titles on each engine's page, best first; generic rules after them catch pages whose markup changed.
#[uniffi::export(name = "core_instant_links_result_selectors")]
pub fn instant_links_result_selectors(engine: CoreSearchEngine) -> Vec<String> {
    result_selectors(engine).iter().map(|selector| (*selector).to_owned()).collect()
}

fn result_selectors(engine: CoreSearchEngine) -> &'static [&'static str] {
    match engine {
        CoreSearchEngine::Google => &["#search a:has(h3)", "#rso a:has(h3)"],
        CoreSearchEngine::MicrosoftBing => &["#b_results li.b_algo h2 a"],
        CoreSearchEngine::Yahoo => &["#web .algo h3 a", "#web h3 a"],
        CoreSearchEngine::DuckDuckGo => &["a[data-testid=\"result-title-a\"]", "a.result__a"],
        CoreSearchEngine::Ecosia => &["a[data-test-id=\"result-link\"]", "a.result__link", "article a:has(h2)"],
        CoreSearchEngine::Brave => {
            &[".snippet[data-type=\"web\"] .result-content > a", "#results .snippet a.heading-serpresult"]
        }
        CoreSearchEngine::Qwant => &["[data-testid=\"webResult\"] a:has(h2)", "a[data-testid=\"serTitle\"]"],
        CoreSearchEngine::Yandex => &["li.serp-item a.OrganicTitle-Link", "li.serp-item h2 a"],
        CoreSearchEngine::Baidu => &["#content_left .result h3 a", "#content_left h3 a"],
    }
}

/// A script that answers the result links as a JSON array once the page lists them, and an empty array before.
#[uniffi::export(name = "core_instant_links_results_script")]
pub fn results_script(engine: CoreSearchEngine) -> String {
    let list = result_selectors(engine)
        .iter()
        .chain(&["a:has(h3)", "a:has(h2)"])
        .map(|selector| format!("'{}'", selector.replace('\'', "\\'")))
        .collect::<Vec<_>>()
        .join(",");
    SCRIPT.replacen("/*SELECTORS*/", &list, 1)
}

/// The web result links in a script's answer, in order; none unless the answer is a list of strings.
#[uniffi::export(name = "core_instant_links_result_urls")]
pub fn result_urls(value: Option<String>) -> Vec<String> {
    let Some(serde_json::Value::Array(items)) = value.and_then(|value| serde_json::from_str(&value).ok()) else {
        return Vec::new();
    };
    let Some(strings) = items.iter().map(serde_json::Value::as_str).collect::<Option<Vec<_>>>() else {
        return Vec::new();
    };
    strings
        .into_iter()
        .filter_map(crate::import::foundation::url_string)
        .filter(|url| {
            crate::import::foundation::url_scheme(url)
                .is_some_and(|scheme| matches!(scheme.to_lowercase().as_str(), "http" | "https"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::Value;

    use super::*;

    #[test]
    fn instant_links_match_the_swift_ones() {
        let path = std::env::var("OPENARC_INSTANT_LINKS_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/instant-links-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let engines = [
            CoreSearchEngine::Google,
            CoreSearchEngine::MicrosoftBing,
            CoreSearchEngine::Yahoo,
            CoreSearchEngine::DuckDuckGo,
            CoreSearchEngine::Ecosia,
            CoreSearchEngine::Brave,
            CoreSearchEngine::Qwant,
            CoreSearchEngine::Yandex,
            CoreSearchEngine::Baidu,
        ];
        for (engine, want) in engines.iter().zip(fixture["scripts"].as_array().unwrap()) {
            assert_eq!(results_script(*engine), want.as_str().unwrap(), "{engine:?}");
        }
        for (value, want) in
            fixture["input"]["values"].as_array().unwrap().iter().zip(fixture["urls"].as_array().unwrap())
        {
            let got = result_urls(value.as_str().map(str::to_owned));
            assert_eq!(serde_json::json!(got), *want, "{value}");
        }
    }
}
