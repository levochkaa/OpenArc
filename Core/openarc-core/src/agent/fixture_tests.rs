//! The Swift agent snapshot's answers for made-up accessibility trees, frames and refs, outline pairs, key names,
//! literals and colors (`tests/fixtures/agent-cases.json.gz`). `OPENARC_AGENT_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

#[test]
fn the_agent_snapshot_matches_the_swift_one() {
    let path = std::env::var("OPENARC_AGENT_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/agent-cases.json.gz"), std::path::PathBuf::from);
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let (cases, want) = (&fixture["cases"], &fixture["expected"]);
    let mut failures = Vec::new();
    for (index, (case, expected)) in
        cases["outlines"].as_array().unwrap().iter().zip(want["outlines"].as_array().unwrap()).enumerate()
    {
        let tree = agent_tree(case["tree"].as_str().unwrap().to_owned()).unwrap();
        let frames = case["frames"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(element, tree)| CoreAgentFrame {
                element: element.parse().unwrap(),
                tree: agent_tree(tree.as_str().unwrap().to_owned()).unwrap(),
            })
            .collect();
        let refs = case["refs"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(node, name)| CoreAgentRef { node: node.parse().unwrap(), name: name.as_str().unwrap().to_owned() })
            .collect();
        let got =
            outline(tree, frames, case["interactive"].as_bool().unwrap(), refs, case["scope"].as_i64(), Some(vec![]));
        let got_refs: serde_json::Map<String, Value> = got
            .as_ref()
            .map(|outline| {
                outline.refs.iter().map(|reference| (reference.node.to_string(), json!(reference.name))).collect()
            })
            .unwrap_or_default();
        let got_text = got.as_ref().map(|outline| outline.text.clone());
        if json!(got_text) != expected["outline"] {
            let (got, wanted) =
                (got_text.unwrap_or_default(), expected["outline"].as_str().unwrap_or("<nil>").to_owned());
            let line = got.lines().zip(wanted.lines()).position(|(a, b)| a != b);
            failures.push(format!(
                "outline {index}: first difference at line {line:?}: {:?} != {:?}",
                line.and_then(|line| got.lines().nth(line)),
                line.and_then(|line| wanted.lines().nth(line))
            ));
        } else if got.is_some() && Value::Object(got_refs) != expected["refs"] {
            failures.push(format!("outline {index} refs differ"));
        }
    }
    for (index, (pair, expected)) in
        cases["diffs"].as_array().unwrap().iter().zip(want["diffs"].as_array().unwrap()).enumerate()
    {
        let got = diff(pair[0].as_str().unwrap().to_owned(), pair[1].as_str().unwrap().to_owned());
        if json!(got) != *expected {
            failures.push(format!("diff {index} {pair}: {got:?} != {expected}"));
        }
    }
    for (name, expected) in cases["keys"].as_array().unwrap().iter().zip(want["keys"].as_array().unwrap()) {
        let got =
            key(name.as_str().unwrap().to_owned()).map(|key| json!([key.key, key.code, key.virtual_code, key.text]));
        if json!(got) != *expected {
            failures.push(format!("key {name}: {got:?} != {expected}"));
        }
    }
    for (text, expected) in cases["literals"].as_array().unwrap().iter().zip(want["literals"].as_array().unwrap()) {
        let got = javascript_literal(text.as_str().unwrap().to_owned());
        if json!(got) != *expected {
            failures.push(format!("literal {text}: {got:?} != {expected}"));
        }
    }
    for (hex, expected) in cases["colors"].as_array().unwrap().iter().zip(want["colors"].as_array().unwrap()) {
        let got = color(hex.as_str().unwrap().to_owned()).map(|color| vec![color.red, color.green, color.blue]);
        let wanted = expected.as_array().map(|channels| channels.iter().map(|value| value.as_f64().unwrap()).collect());
        if got != wanted {
            failures.push(format!("color {hex}: {got:?} != {expected}"));
        }
    }
    let mut scripts = Vec::new();
    for key in cases["storeKeys"].as_array().unwrap() {
        for interactive in [false, true] {
            for root in [None, Some("document.body".to_owned())] {
                scripts.push(page_outline_script(key.as_str().unwrap().to_owned(), interactive, root));
            }
        }
    }
    if json!(scripts) != want["pageScripts"] {
        failures.push("page outline scripts differ".to_owned());
    }
    let labels: Vec<String> = cases["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|boxes| show_labels_script(boxes.as_str().unwrap().to_owned()))
        .collect();
    if json!(labels) != want["labels"] {
        failures.push("label scripts differ".to_owned());
    }
    if json!([click_script(), remove_labels_script()]) != want["constants"] {
        failures.push("constant scripts differ".to_owned());
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(20)].join("\n"));
}

#[test]
fn hidden_field_values_do_not_reappear_as_child_text() {
    let tree = agent_tree(
        json!({"nodes": [
            {"nodeId":"1","role":{"value":"textbox"},"backendDOMNodeId":9,"name":{"value":"Code"},
             "value":{"value":"sample"},"childIds":["2"]},
            {"nodeId":"2","parentId":"1","role":{"value":"StaticText"},"name":{"value":"sample"}}
        ]})
        .to_string(),
    )
    .unwrap();
    assert!(tree.has_text_field());
    for masked in [None, Some(vec![9])] {
        let result = outline(tree.clone(), vec![], false, vec![], None, masked).unwrap();
        assert_eq!(result.text, r#"- textbox "Code" [ref=e1]"#);
    }
    let public = outline(tree, vec![], false, vec![], None, Some(vec![])).unwrap();
    assert!(public.text.contains("sample"));
}
