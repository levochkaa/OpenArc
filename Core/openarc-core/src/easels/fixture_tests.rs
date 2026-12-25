//! The Swift Easel model's answers (`tests/fixtures/easel-cases.json.gz`). `OPENARC_EASEL_FIXTURE` names a larger
//! fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

/// The first text that names the Easel, as the platform finds it.
fn title_object(document: &CoreEaselDocument) -> Option<&CoreEaselObject> {
    document.objects.iter().find(|object| matches!(&object.content, CoreEaselContent::Text { text } if text.is_title))
}

fn check(failures: &mut Vec<String>, name: String, got: Value, want: &Value) {
    if got != *want {
        failures.push(format!("{name}: {got}\n  != {want}"));
    }
}

#[test]
fn easels_match_the_swift_ones() {
    let path = std::env::var("OPENARC_EASEL_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/easel-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let input = &fixture["input"];
    let mut failures = Vec::new();

    for (text, want) in input["documents"].as_array().unwrap().iter().zip(fixture["documents"].as_array().unwrap()) {
        let got = easel_document_read(Bytes(text.as_str().unwrap().as_bytes().to_vec())).map(|document| {
            json!({
                "json": String::from_utf8(easel_document_write(document.clone()).unwrap().0).unwrap(),
                "title": easel_title(title_object(&document).and_then(|object| match &object.content {
                    CoreEaselContent::Text { text } => Some(text.string.clone()),
                    _ => None,
                }), "Untitled".to_owned()),
                "files": easel_file_names(document.clone()),
                "titleObject": title_object(&document).map(|object| object.id.clone()),
            })
        });
        let got = got.unwrap_or(Value::Null);
        // Where the content ends is the platform's canvas geometry.
        let same = match (&got, want) {
            // Swift named an Easel after every line of its title, the core names it after the first.
            (Value::Object(left), Value::Object(_)) => left.iter().all(|(key, value)| match key.as_str() {
                "title" => value.as_str() == want[key].as_str().and_then(|title| title.lines().next()).map(str::trim),
                _ => *value == want[key],
            }),
            _ => got == *want,
        };
        if !same {
            failures.push(format!("document {text}: {got}\n  != {want}"));
        }
    }
    for (url, want) in input["urls"].as_array().unwrap().iter().zip(fixture["urls"].as_array().unwrap()) {
        check(&mut failures, format!("url {url}"), json!(easel_id(url.as_str().map(str::to_owned))), want);
    }
    for (id, want) in input["ids"].as_array().unwrap().iter().zip(fixture["ids"].as_array().unwrap()) {
        check(&mut failures, format!("id {id}"), json!(easel_url(id.as_str().unwrap().to_owned())), want);
    }
    for (title, want) in input["titles"].as_array().unwrap().iter().zip(fixture["new"].as_array().unwrap()) {
        // 1,700,000,000.75 seconds since 1970.
        let now = 1_700_000_000.75 - crate::sync::mobile_tabs::REFERENCE_DATE_SINCE_1970;
        let document =
            easel_new("E".to_owned(), "T".to_owned(), title.as_str().map(str::to_owned), now, "Untitled".to_owned());
        check(
            &mut failures,
            format!("new {title}"),
            json!(String::from_utf8(easel_document_write(document).unwrap().0).unwrap()),
            want,
        );
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(6)].join("\n"));
}

#[test]
fn a_link_card_reads_back_as_written_with_and_without_its_picture() {
    let link = |file_name: Option<&str>, summary: Option<&str>| CoreEaselObject {
        id: "L".into(),
        frame: CoreEaselRect { x: 10.0, y: 20.0, width: 320.0, height: 260.0 },
        content: CoreEaselContent::Link {
            link: CoreEaselLink {
                url_string: "https://example.com/a?b=1".into(),
                title: "Example".into(),
                summary: summary.map(Into::into),
                file_name: file_name.map(Into::into),
                video_url_string: file_name.map(|_| "https://example.com/v.mp4".into()),
                is_live: file_name.is_some(),
            },
        },
    };
    let document = CoreEaselDocument {
        id: "E".into(),
        palette: CoreEaselPalette::Vibrant,
        uses_alignment_guides: true,
        created_at: 0.0,
        modified_at: 0.0,
        objects: vec![link(Some("a.png"), Some("About it")), link(None, None)],
    };
    let data = easel_document_write(document.clone()).unwrap();
    let text = String::from_utf8(data.0.clone()).unwrap();
    assert!(
        text.contains(r#""link":{"_0":{"fileName":"a.png","isLive":true,"summary":"About it","title":"Example""#),
        "{text}"
    );
    assert_eq!(text.matches("isLive").count(), 1, "A card that is not live writes no flag: {text}");
    assert!(!text.contains(r#""fileName":null"#), "{text}");
    assert_eq!(easel_document_read(data), Some(document));
}

#[test]
fn formatted_text_reads_back_as_written_and_plain_text_writes_no_formats() {
    let text = |formats: Vec<CoreEaselTextFormat>| CoreEaselObject {
        id: "T".into(),
        frame: CoreEaselRect { x: 0.0, y: 0.0, width: 300.0, height: 40.0 },
        content: CoreEaselContent::Text {
            text: CoreEaselText {
                string: "Bold and a link".into(),
                style: CoreEaselTextStyle::Body,
                font: CoreEaselFont::Clean,
                is_title: false,
                formats,
            },
        },
    };
    let formats = vec![
        CoreEaselTextFormat {
            location: 0,
            length: 4,
            bold: true,
            italic: false,
            underline: false,
            strikethrough: false,
            link: None,
        },
        CoreEaselTextFormat {
            location: 11,
            length: 4,
            bold: false,
            italic: true,
            underline: false,
            strikethrough: true,
            link: Some("https://example.com/".into()),
        },
    ];
    let document = CoreEaselDocument {
        id: "E".into(),
        palette: CoreEaselPalette::Vibrant,
        uses_alignment_guides: true,
        created_at: 0.0,
        modified_at: 0.0,
        objects: vec![text(formats), text(Vec::new())],
    };
    let data = easel_document_write(document.clone()).unwrap();
    let written = String::from_utf8(data.0.clone()).unwrap();
    assert_eq!(written.matches("\"formats\"").count(), 1, "{written}");
    assert_eq!(easel_document_read(data), Some(document));
}
