//! The Swift web app rules' answers for made-up pages, manifests, icons and titles
//! (`tests/fixtures/web-app-cases.json.gz`). `OPENARC_WEB_APP_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn mode_name(mode: CoreWebAppDisplayMode) -> &'static str {
    match mode {
        CoreWebAppDisplayMode::Browser => "browser",
        CoreWebAppDisplayMode::Fullscreen => "fullscreen",
        CoreWebAppDisplayMode::MinimalUi => "minimal-ui",
        CoreWebAppDisplayMode::Standalone => "standalone",
        CoreWebAppDisplayMode::WindowControlsOverlay => "window-controls-overlay",
    }
}

#[test]
fn web_apps_match_the_swift_ones() {
    let path = std::env::var("OPENARC_WEB_APP_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/web-app-cases.json.gz"), Into::into);
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let mut failures = Vec::new();
    for (index, (case, expected)) in
        fixture["cases"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let text = |key: &str| case[key].as_str().map(str::to_owned);
        let Some(page) = url_string(case["page"].as_str().unwrap()) else {
            if !expected.is_null() {
                failures.push(format!("case {index}: the page did not parse"));
            }
            continue;
        };
        let title = text("title").unwrap();
        let app_id = text("appID").and_then(|id| url_string(&id));
        let metadata =
            install_metadata(text("payload"), page.clone(), text("fallbackIcon").and_then(|icon| url_string(&icon)));
        let preferred = metadata
            .name
            .clone()
            .or_else(|| metadata.short_name.clone())
            .or_else(|| suggested_name(title.clone(), metadata.source_page_url.clone()))
            .unwrap_or_else(|| "OpenArc".to_owned());
        let got = json!({
            "pageString": page, "scope": scope_url(page.clone()), "appIDString": app_id,
            "id": stable_identifier(page.clone(), text("profile").unwrap(), app_id.clone()),
            "suggested": suggested_name(title, page.clone()).unwrap_or_else(|| "OpenArc".to_owned()),
            "metadata": {
                "source": metadata.source_page_url, "manifest": metadata.manifest_url, "appID": metadata.application_id_url,
                "name": metadata.name, "shortName": metadata.short_name, "description": metadata.app_description,
                "start": metadata.start_url, "scope": metadata.scope_url, "display": metadata.display_mode.map(mode_name),
                "theme": metadata.theme_color, "background": metadata.background_color, "icon": metadata.icon_url,
                "preferredName": preferred,
            },
        });
        if got != *expected {
            let fields: Vec<String> = ["pageString", "scope", "id", "suggested", "appIDString"]
                .iter()
                .filter(|key| got[**key] != expected[**key])
                .map(|key| format!("{key}: {} != {}", got[*key], expected[*key]))
                .chain(
                    got["metadata"]
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(key, value)| expected["metadata"][key.as_str()] != **value)
                        .map(|(key, value)| {
                            format!("metadata.{key}: {value} != {}", expected["metadata"][key.as_str()])
                        }),
                )
                .collect();
            failures.push(format!("case {index} {} payload {}: {}", case["page"], case["payload"], fields.join("; ")));
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(15)].join("\n"));
}
