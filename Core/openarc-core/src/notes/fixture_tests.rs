//! Checks the notes code against what the Swift notes code answered for made-up lines, bodies, titles and
//! queries (`tests/fixtures/notes-cases.json.gz`). The Swift writer split characters outside the Basic
//! Multilingual Plane into halves it could not keep; the core keeps them, so bodies with such characters are
//! left out of the writer's check.

use std::io::Read;

use serde_json::{Value, json};

use super::markdown::*;
use super::*;

fn fixture() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/notes-cases.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
}

/// Runs as the platform's rich text holds them: a link only when it is an address, and neighbors with the
/// same marks joined.
fn normalized(runs: Vec<CoreNoteRun>) -> Value {
    let mut joined: Vec<CoreNoteRun> = Vec::new();
    for mut run in runs {
        run.link = run.link.as_deref().and_then(f::url_string);
        if let Some(last) = joined.last_mut()
            && last.image_id.is_none()
            && run.image_id.is_none()
            && (last.bold, last.italic, last.underline, last.strike, &last.link)
                == (run.bold, run.italic, run.underline, run.strike, &run.link)
        {
            last.text.push_str(&run.text);
            continue;
        }
        joined.push(run);
    }
    Value::Array(
        joined
            .iter()
            .map(|run| {
                json!({"text": run.text, "bold": run.bold, "italic": run.italic, "underline": run.underline,
                    "strike": run.strike, "link": run.link, "image": run.image_id})
            })
            .collect(),
    )
}

fn run(value: &Value) -> CoreNoteRun {
    CoreNoteRun {
        text: value["text"].as_str().unwrap().to_owned(),
        bold: value["bold"].as_bool().unwrap(),
        italic: value["italic"].as_bool().unwrap(),
        underline: value["underline"].as_bool().unwrap(),
        strike: value["strike"].as_bool().unwrap(),
        link: value["link"].as_str().map(str::to_owned),
        image_id: value["image"].as_str().map(str::to_owned),
    }
}

#[test]
fn answers_match_the_swift_notes() {
    let fixture = fixture();
    let (cases, expected) = (&fixture["cases"], &fixture["expected"]);
    let mut failures = Vec::new();
    let mut check = |label: String, got: Value, want: &Value| {
        if &got != want {
            failures.push(format!("{label}: {got} != {want}"));
        }
    };

    for (index, line) in strings(&cases["lines"]).iter().enumerate() {
        let (block, content) = parse_block(line);
        check(
            format!("block {line:?}"),
            json!({"block": block_raw(block), "content": content}),
            &expected["blocks"][index],
        );
        let inline = json!({"runs": normalized(inline_runs(line)), "plain": inline_plain_text(line)});
        check(format!("inline {line:?}"), inline, &expected["inline"][index]);
        check(format!("escaping {line:?}"), json!(escaping_list_number(line)), &expected["escaping"][index]);
    }
    for (index, raw) in strings(&cases["raws"]).iter().enumerate() {
        check(format!("raw {raw:?}"), json!(block_raw(block_from_raw(raw))), &expected["raw"][index]);
    }
    for (index, body) in strings(&cases["bodies"]).iter().enumerate() {
        let want = &expected["bodies"][index];
        check(format!("plain {body:?}"), json!(plain_text(body)), &want["plain"]);
        check(format!("images {body:?}"), json!(image_ids(body)), &want["images"]);
        check(format!("empty {body:?}"), json!(is_empty("", body)), &want["empty"]);
        let imported = import_markdown(body, "Fallback");
        check(
            format!("import {body:?}"),
            json!({"title": imported.title, "markdown": imported.markdown}),
            &want["import"],
        );
        let html = import_html(Some(""), body, "Fallback");
        check(format!("html {body:?}"), json!({"title": html.title, "markdown": html.markdown}), &want["html"]);
        let references: Vec<Value> = local_image_references(body)
            .iter()
            .map(
                |reference| json!({"location": reference.location, "length": reference.length, "path": reference.path}),
            )
            .collect();
        check(format!("references {body:?}"), Value::Array(references), &want["references"]);
        // Drawing: the body's lines as rich text, as the platform builds them from the core's runs.
        let mut lines = body_lines(body);
        if want["ends"].as_bool().unwrap() && lines.len() > 1 {
            lines.pop();
        }
        // An empty last paragraph without a line break after it has no character to hold its block in rich
        // text.
        if !want["ends"].as_bool().unwrap()
            && let Some((block, runs)) = lines.last_mut()
            && runs.is_empty()
        {
            *block = CoreNoteBlock::Paragraph;
        }
        let drawn: Vec<Value> = lines
            .into_iter()
            .map(|(block, runs)| json!({"block": block_raw(block), "runs": normalized(runs)}))
            .collect();
        let swift_drawn: Vec<Value> = want["paragraphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|paragraph| {
                json!({"block": paragraph["block"], "runs": normalized(paragraph["runs"].as_array().unwrap().iter().map(run).collect())})
            })
            .collect();
        if !body.contains(['\r', '\u{2029}', '\u{85}', '\u{2028}']) {
            check(format!("drawn {body:?}"), Value::Array(drawn), &Value::Array(swift_drawn));
        }
        if !body.chars().any(|character| u32::from(character) > 0xFFFF) {
            let paragraphs: Vec<CoreNoteParagraph> = want["paragraphs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|paragraph| CoreNoteParagraph {
                    block: block_from_raw(paragraph["block"].as_str().unwrap()),
                    runs: paragraph["runs"].as_array().unwrap().iter().map(run).collect(),
                })
                .collect();
            let written = super::markdown::markdown(&paragraphs, want["ends"].as_bool().unwrap());
            check(format!("markdown {body:?}"), json!(written), &want["markdown"]);
        }
    }
    for (index, pair) in cases["markers"].as_array().unwrap().iter().enumerate() {
        let block = block_from_raw(pair[0].as_str().unwrap());
        check(
            format!("marker {pair}"),
            json!(list_marker(block, pair[1].as_i64().unwrap())),
            &expected["markers"][index],
        );
    }
    for (index, pair) in cases["shortcuts"].as_array().unwrap().iter().enumerate() {
        let shortcut = block_shortcut(pair[0].as_str().unwrap(), block_from_raw(pair[1].as_str().unwrap()));
        check(format!("shortcut {pair}"), json!(shortcut.map(block_raw)), &expected["shortcuts"][index]);
    }
    for (index, before) in strings(&cases["befores"]).iter().enumerate() {
        let want = &expected["inlineShortcuts"][index];
        let Some(shortcut) = inline_shortcut(before) else {
            check(format!("inline shortcut {before:?}"), Value::Null, want);
            continue;
        };
        let units: Vec<u16> = before.encode_utf16().collect();
        let open = shortcut.open_location as usize;
        let inner_start = open + shortcut.delimiter_length as usize;
        let inner = String::from_utf16(&units[inner_start..inner_start + shortcut.inner_length as usize]).unwrap();
        let trailing = if shortcut.trailing_space { " " } else { "" };
        let text = format!("{}{inner}{trailing}", String::from_utf16(&units[..open]).unwrap());
        let caret = open + inner.encode_utf16().count() + trailing.len();
        let mut location = 0;
        let marked = want["runs"].as_array().unwrap().iter().find_map(|swift_run| {
            let length = swift_run["text"].as_str().unwrap().encode_utf16().count();
            let covers = location <= open && open < location + length;
            location += length;
            covers.then(|| swift_run.clone())
        });
        let mark = match shortcut.mark {
            CoreNoteInlineMark::Bold => "bold",
            CoreNoteInlineMark::Italic => "italic",
            CoreNoteInlineMark::Strikethrough => "strike",
        };
        check(format!("inline shortcut caret {before:?}"), json!(caret), &want["caret"]);
        check(format!("inline shortcut text {before:?}"), json!(text), &want["text"]);
        check(
            format!("inline shortcut mark {before:?}"),
            json!(true),
            &marked.map_or(Value::Null, |run| run[mark].clone()),
        );
    }
    for (index, url) in strings(&cases["urls"]).iter().enumerate() {
        check(format!("url {url:?}"), json!(note_id(url)), &expected["urls"][index]);
    }
    for (index, id) in strings(&cases["ids"]).iter().enumerate() {
        check(format!("id {id:?}"), json!(is_valid_id(id)), &expected["ids"][index]);
    }
    let bodies = strings(&cases["bodies"]);
    for (index, title) in strings(&cases["titles"]).iter().enumerate() {
        check(
            format!("file name {title:?}"),
            json!(export_file_name(title, "Untitled")),
            &expected["fileNames"][index],
        );
        let documents: Vec<String> = bodies.iter().take(3).map(|body| export_document(title, body)).collect();
        check(format!("documents {title:?}"), json!(documents), &expected["documents"][index]);
    }
    for (index, html) in strings(&cases["htmls"]).iter().enumerate() {
        check(format!("html title {html:?}"), json!(html_title(html.as_bytes())), &expected["htmlTitles"][index]);
    }
    let index = CoreNotesIndex::new("Untitled".to_owned());
    let notes = cases["notes"].as_array().unwrap();
    for (number, note) in notes.iter().enumerate() {
        index.set(CoreNoteText {
            id: format!("n{number}"),
            title: note["title"].as_str().unwrap().to_owned(),
            markdown: note["markdown"].as_str().unwrap().to_owned(),
            updated_at: note["updated"].as_f64().unwrap(),
        });
    }
    let mut order: Vec<(f64, String)> = notes
        .iter()
        .enumerate()
        .map(|(number, note)| (note["updated"].as_f64().unwrap(), format!("n{number}")))
        .collect();
    order.sort_by(|left, right| right.0.total_cmp(&left.0));
    check("order".to_owned(), json!(order.iter().map(|(_, id)| id).collect::<Vec<_>>()), &expected["order"]);
    for (number, query) in strings(&cases["queries"]).iter().enumerate() {
        check(format!("search {query:?}"), json!(index.search(query.clone(), 5)), &expected["search"][number]);
        let snippets: Vec<Option<String>> =
            notes.iter().map(|note| snippet(note["markdown"].as_str().unwrap(), query, 80)).collect();
        check(format!("snippets {query:?}"), json!(snippets), &expected["snippets"][number]);
    }
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn characters_outside_the_basic_plane_survive_writing() {
    let paragraphs =
        vec![CoreNoteParagraph { block: CoreNoteBlock::Paragraph, runs: inline_runs("😀 **😀** [😀](u)") }];
    assert_eq!(super::markdown::markdown(&paragraphs, false), "😀 **😀** [😀](u)");
}
