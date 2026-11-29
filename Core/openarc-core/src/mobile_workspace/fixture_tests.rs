//! The switcher order as `BrowserMobileWorkspace` chose them
//! (`tests/fixtures/mobile-workspace-cases.json.gz`). `OPENARC_MOBILE_WORKSPACE_FIXTURE` names a larger file.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn strings(raw: &Value) -> Vec<String> {
    raw.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn choices_match_the_swift_ones() {
    let path = std::env::var("OPENARC_MOBILE_WORKSPACE_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/mobile-workspace-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut failures = Vec::new();
    for (case, want) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
    {
        let tabs = case["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tab| CoreSwitcherTab {
                id: tab["id"].as_str().unwrap().to_owned(),
                temporary: tab["temporary"].as_bool().unwrap(),
                unloaded: tab["unloaded"].as_bool().unwrap(),
                activity: tab["activity"].as_f64().unwrap(),
            })
            .collect();
        let got = json!({
            "switcher": mobile_switcher_order(tabs, strings(&case["recent"])),
        });
        if got != *want {
            failures.push(format!("{case}: {got}\n  != {want}"));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(4)].join("\n"));
}
