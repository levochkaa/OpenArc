//! Pages that start a new document, offered in the command bar. The platform names them in the user's language.

use crate::import::foundation::{characters, lowercased};
use crate::sync::text::{contains, trim};

/// A new document page, in the order the command bar offers them after the preferred one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreNewDocument {
    GoogleDoc,
    WordDocument,
    NotionPage,
    GoogleSheet,
    GoogleSlides,
    Figma,
    FigJam,
    Meeting,
}

const ALL: [CoreNewDocument; 8] = [
    CoreNewDocument::GoogleDoc,
    CoreNewDocument::WordDocument,
    CoreNewDocument::NotionPage,
    CoreNewDocument::GoogleSheet,
    CoreNewDocument::GoogleSlides,
    CoreNewDocument::Figma,
    CoreNewDocument::FigJam,
    CoreNewDocument::Meeting,
];

/// The page that starts the document.
#[uniffi::export(name = "core_new_document_url")]
pub fn new_document_url(document: CoreNewDocument) -> String {
    match document {
        CoreNewDocument::GoogleDoc => "https://doc.new",
        CoreNewDocument::WordDocument => "https://word.new",
        CoreNewDocument::NotionPage => "https://app.notion.com/new",
        CoreNewDocument::GoogleSheet => "https://sheet.new",
        CoreNewDocument::GoogleSlides => "https://slide.new",
        CoreNewDocument::Figma => "https://figma.new",
        CoreNewDocument::FigJam => "https://figjam.new",
        CoreNewDocument::Meeting => "https://meet.new",
    }
    .to_owned()
}

/// The documents to offer for a query, the preferred writing app's first, then the other writing apps, then the
/// rest. `titles` names each document in `CoreNewDocument` order. Queries under three characters match nothing,
/// so ordinary typing keeps its usual suggestions.
#[uniffi::export(name = "core_new_documents_matching")]
pub fn new_documents_matching(query: String, preferred: CoreNewDocument, titles: Vec<String>) -> Vec<CoreNewDocument> {
    let lowered = lowercased(&query);
    let query = trim(&lowered);
    if characters(query).len() < 3 || titles.len() != ALL.len() {
        return Vec::new();
    }
    let title = |document: CoreNewDocument| &titles[ALL.iter().position(|other| *other == document).unwrap_or(0)];
    std::iter::once(preferred)
        .chain(ALL[..3].iter().copied().filter(|document| *document != preferred))
        .chain(ALL[3..].iter().copied())
        .filter(|document| contains(&lowercased(title(*document)), query))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::Value;

    use super::*;

    #[test]
    fn matches_the_swift_ones() {
        let path = std::env::var("OPENARC_NEW_DOCUMENT_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/new-document-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let titles: Vec<String> =
                case["titles"].as_array().unwrap().iter().map(|title| title.as_str().unwrap().to_owned()).collect();
            let preferred = ALL[case["preferred"].as_u64().unwrap() as usize];
            let got: Vec<usize> = new_documents_matching(case["query"].as_str().unwrap().to_owned(), preferred, titles)
                .iter()
                .map(|document| ALL.iter().position(|other| other == document).unwrap())
                .collect();
            assert_eq!(serde_json::json!(got), *want, "{case}");
        }
    }
}
