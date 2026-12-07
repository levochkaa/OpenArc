//! Highlight Selection's highlights (`BrowserPageHighlights`): the texts marked on each page, kept by the page's
//! address without its fragment, and the note each page's highlights go to. Stored as the Mac app keeps them under
//! `browser.pageHighlights`, a JSON object of `{"texts": [...], "noteID": "..."}` by page; at most 500 pages, the
//! first address in order leaving for a new one.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::bytes::Bytes;
use crate::web::components::UrlComponents;

const PAGE_LIMIT: usize = 500;

#[derive(Clone, Debug, Default)]
struct Page {
    texts: Vec<String>,
    note_id: Option<String>,
}

/// The stored pages by key; what does not read as pages counts as none.
fn pages(data: &[u8]) -> BTreeMap<String, Page> {
    let Ok(Value::Object(stored)) = serde_json::from_slice::<Value>(data) else { return BTreeMap::new() };
    stored
        .into_iter()
        .filter_map(|(key, page)| {
            let texts: Option<Vec<String>> =
                page.get("texts")?.as_array()?.iter().map(|text| text.as_str().map(str::to_owned)).collect();
            let note_id = page.get("noteID").and_then(Value::as_str).map(str::to_owned);
            Some((key, Page { texts: texts?, note_id }))
        })
        .collect()
}

fn written(pages: BTreeMap<String, Page>) -> Bytes {
    let object: Map<String, Value> = pages
        .into_iter()
        .map(|(key, page)| {
            let mut fields = Map::new();
            fields.insert("texts".into(), json!(page.texts));
            if let Some(note_id) = page.note_id {
                fields.insert("noteID".into(), note_id.into());
            }
            (key, Value::Object(fields))
        })
        .collect();
    Bytes(serde_json::to_vec(&Value::Object(object)).unwrap_or_default())
}

/// The page's address without its fragment, so a link to a highlight finds the page's highlights.
#[uniffi::export(name = "core_page_highlights_key")]
pub fn page_key(url: String) -> String {
    let Some(mut components) = UrlComponents::parse(&url) else { return url };
    components.clear_fragment();
    components.string().unwrap_or(url)
}

/// The texts highlighted on the page at `url`, in the order they were marked.
#[uniffi::export(name = "core_page_highlights_texts")]
pub fn texts(data: Bytes, url: String) -> Vec<String> {
    pages(&data.0).remove(&page_key(url)).map(|page| page.texts).unwrap_or_default()
}

/// The note the page's highlights go to.
#[uniffi::export(name = "core_page_highlights_note")]
pub fn note_id(data: Bytes, url: String) -> Option<String> {
    pages(&data.0).remove(&page_key(url)).and_then(|page| page.note_id)
}

/// The stored highlights with `text` added to the page at `url` (once), and its note when one is given.
#[uniffi::export(name = "core_page_highlights_add")]
pub fn add(data: Bytes, text: String, url: String, note_id: Option<String>) -> Bytes {
    let mut pages = pages(&data.0);
    let page = pages.entry(page_key(url)).or_default();
    if !page.texts.contains(&text) {
        page.texts.push(text);
    }
    if note_id.is_some() {
        page.note_id = note_id;
    }
    if pages.len() > PAGE_LIMIT
        && let Some(oldest) = pages.keys().next().cloned()
    {
        pages.remove(&oldest);
    }
    written(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_belong_to_the_page_without_its_fragment() {
        let mut data = Bytes(Vec::new());
        data = add(data, "first".into(), "https://example.com/a#intro".into(), Some("note-1".into()));
        data = add(data, "second".into(), "https://example.com/a".into(), None);
        data = add(data, "first".into(), "https://example.com/a#:~:text=first".into(), None);
        assert_eq!(texts(data.clone(), "https://example.com/a".into()), ["first", "second"]);
        assert_eq!(note_id(data.clone(), "https://example.com/a#end".into()).as_deref(), Some("note-1"));
        assert!(texts(data.clone(), "https://example.com/b".into()).is_empty());
        let stored: serde_json::Value = serde_json::from_slice(&data.0).unwrap();
        assert_eq!(stored["https://example.com/a"]["noteID"], "note-1");
    }

    #[test]
    fn the_first_page_in_order_leaves_past_the_limit() {
        let mut data = Bytes(Vec::new());
        for index in 0..=PAGE_LIMIT {
            data = add(data, "text".into(), format!("https://example.com/{index:04}"), None);
        }
        assert!(texts(data.clone(), "https://example.com/0000".into()).is_empty());
        assert_eq!(texts(data, "https://example.com/0500".into()), ["text"]);
    }
}
