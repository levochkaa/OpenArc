//! Finding pages in the time of one keystroke. Every distinct word is listed once with a mask of the
//! characters in it, so most words are ruled out by two integer comparisons before any text is compared. A
//! word contains a term only if it has all the term's classes, and each edit changes at most two of them,
//! so the mask never drops a real match.

#[cfg(test)]
mod fixture_tests;
pub mod history;
pub mod text;
pub mod width;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use icu_properties::props::{Alphabetic, GeneralCategory};
use icu_properties::{CodePointMapData, CodePointSetData};
use unicode_segmentation::UnicodeSegmentation;

use crate::import::CoreSearchDocument;
use crate::web::components::UrlComponents;

const HOST: u8 = 0;
const TITLE: u8 = 1;
const PATH: u8 = 2;

/// Lowercase without accents or wide forms. The same text always gives the same words.
pub fn normalized(text: &str) -> String {
    crate::import::foundation::lowercased(&crate::sync::text::fold_search_widths(text))
}

/// Swift's `Character.isLetter || isNumber`, which look at a character's first scalar.
pub(crate) fn is_word_character(grapheme: &str) -> bool {
    let Some(first) = grapheme.chars().next() else { return false };
    if CodePointSetData::new::<Alphabetic>().contains(first) {
        return true;
    }
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(first),
        GeneralCategory::DecimalNumber | GeneralCategory::LetterNumber | GeneralCategory::OtherNumber
    )
}

/// The normalized text's words: runs of letters and numbers.
pub fn words(text: &str) -> Vec<String> {
    let normalized = normalized(text);
    let mut words = Vec::new();
    let mut current = String::new();
    for grapheme in normalized.graphemes(true) {
        if is_word_character(grapheme) {
            current.push_str(grapheme);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Damerau–Levenshtein over bytes, giving up once it passes `limit`.
pub fn edit_distance(a: &[u8], b: &[u8], limit: usize) -> usize {
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut previous_previous = vec![0; b.len() + 1];
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        let mut row_best = i;
        for j in 1..=b.len() {
            let substitution = previous[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut value = substitution.min(previous[j] + 1).min(current[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(previous_previous[j - 2] + 1);
            }
            current[j] = value;
            row_best = row_best.min(value);
        }
        if row_best > limit {
            return limit + 1;
        }
        std::mem::swap(&mut previous_previous, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn address_parts(url: &str) -> (String, String) {
    let Some(components) = UrlComponents::parse(url) else { return (String::new(), url.to_owned()) };
    let mut host = components.host().unwrap_or_default();
    if host.starts_with("www.") {
        host.drain(..4);
    }
    (host, format!("{} {}", components.path(), components.query().unwrap_or_default()))
}

fn mask(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |mask, byte| mask | (1 << (u64::from(*byte) % 64)))
}

fn allowed_edits(length: usize) -> usize {
    match length {
        0..4 => 0,
        4..8 => 1,
        _ => 2,
    }
}

/// Whether the term appears in the word, checking a position only when its first byte matches.
fn contains_sequence(word: &[u8], term: &[u8]) -> bool {
    let Some((&first, rest)) = term.split_first() else { return true };
    if word.len() < term.len() {
        return false;
    }
    (0..=word.len() - term.len())
        .any(|start| word[start] == first && word[start + 1..start + term.len()].iter().zip(rest).all(|(a, b)| a == b))
}

fn quality(word: &[u8], term: &[u8], contained: bool, maximum_edits: usize) -> f32 {
    if contained {
        if word == term {
            return 1.0;
        }
        if word.starts_with(term) {
            return 0.85;
        }
        if term.len() >= 2 && contains_sequence(word, term) {
            return 0.45;
        }
    }
    if maximum_edits == 0 || edit_distance(word, term, maximum_edits) > maximum_edits {
        return 0.0;
    }
    0.35
}

struct Posting {
    document: u32,
    field: u8,
}

/// Pages searchable by the words of their host, title and path.
#[derive(uniffi::Object)]
pub struct CoreSearchIndex {
    documents: Vec<CoreSearchDocument>,
    words: Vec<Vec<u8>>,
    masks: Vec<u64>,
    postings: Vec<Vec<Posting>>,
    hosts: Vec<Vec<u8>>,
}

impl CoreSearchIndex {
    pub fn build(documents: Vec<CoreSearchDocument>) -> Self {
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut words: Vec<Vec<u8>> = Vec::new();
        let mut masks = Vec::new();
        let mut postings: Vec<Vec<Posting>> = Vec::new();
        let mut hosts = Vec::with_capacity(documents.len());
        for (index, document) in documents.iter().enumerate() {
            let (host, path) = address_parts(&document.url_string);
            hosts.push(normalized(&host).into_bytes());
            for (text, field) in [(host.as_str(), HOST), (document.title.as_str(), TITLE), (path.as_str(), PATH)] {
                let mut seen = HashSet::new();
                for word in words_of(text) {
                    if !seen.insert(word.clone()) {
                        continue;
                    }
                    let id = *ids.entry(word.clone()).or_insert_with(|| {
                        let bytes = word.as_bytes().to_vec();
                        masks.push(mask(&bytes));
                        words.push(bytes);
                        postings.push(Vec::new());
                        words.len() - 1
                    });
                    postings[id].push(Posting { document: index as u32, field });
                }
            }
        }
        Self { documents, words, masks, postings, hosts }
    }

    pub fn documents(&self) -> &[CoreSearchDocument] {
        &self.documents
    }

    /// Document indices, best first. Every word of the query must match somewhere; documents `include`
    /// turns down are left out before the limit. `now` is in seconds since 1970.
    pub fn search_where(
        &self,
        query: &str,
        limit: usize,
        now: f64,
        include: impl Fn(&CoreSearchDocument) -> bool,
    ) -> Vec<usize> {
        let terms = words(query);
        if terms.is_empty() || limit == 0 || self.documents.is_empty() {
            return Vec::new();
        }
        let count = self.documents.len();
        let mut totals = vec![0f32; count];
        let mut counts = vec![0u8; count];
        let mut best = vec![0f32; count];
        let mut touched: Vec<u32> = Vec::new();
        for (term_index, term) in terms.iter().enumerate() {
            let term = term.as_bytes();
            let term_mask = mask(term);
            let maximum_edits = allowed_edits(term.len());
            touched.clear();
            for (word_index, word) in self.words.iter().enumerate() {
                let word_mask = self.masks[word_index];
                let contained = word.len() >= term.len() && (word_mask & term_mask) == term_mask;
                let nearby = maximum_edits > 0
                    && word.len().abs_diff(term.len()) <= maximum_edits
                    && (word_mask ^ term_mask).count_ones() as usize <= maximum_edits * 2;
                if !contained && !nearby {
                    continue;
                }
                let quality = quality(word, term, contained, maximum_edits);
                if quality <= 0.0 {
                    continue;
                }
                for posting in &self.postings[word_index] {
                    let weight: f32 = match posting.field {
                        HOST => 1.5,
                        TITLE => 1.2,
                        _ => 0.6,
                    };
                    let score = quality * weight;
                    let document = posting.document as usize;
                    if best[document] == 0.0 {
                        touched.push(posting.document);
                    }
                    best[document] = best[document].max(score);
                }
            }
            for document in &touched {
                let index = *document as usize;
                if usize::from(counts[index]) == term_index {
                    counts[index] = counts[index].wrapping_add(1);
                    totals[index] += best[index];
                }
                best[index] = 0.0;
            }
        }
        let needed = terms.len() as u8;
        let raw_query = normalized(query).into_bytes();
        let mut scored: Vec<(usize, f32)> = (0..count)
            .filter(|index| counts[*index] == needed && include(&self.documents[*index]))
            .map(|index| (index, totals[index] * 4.0 + self.importance(index, &raw_query, now)))
            .collect();
        scored.sort_by(|left, right| {
            if left.1 == right.1 {
                left.0.cmp(&right.0)
            } else {
                right.1.partial_cmp(&left.1).unwrap_or(std::cmp::Ordering::Equal)
            }
        });
        scored.into_iter().take(limit).map(|(index, _)| index).collect()
    }

    /// How much a page matters regardless of the words: visits, typing it by hand, recency, a short address,
    /// and the query being how its host starts.
    fn importance(&self, index: usize, raw_query: &[u8], now: f64) -> f32 {
        let document = &self.documents[index];
        let mut score =
            (document.visit_count as f32 + 1.0).log2() * 0.5 + (document.typed_count as f32 + 1.0).log2() * 1.1;
        if document.last_visit > 0.0 {
            let days = ((now - document.last_visit).max(0.0) / 86400.0) as f32;
            score += 1.6 / (1.0 + days / 21.0);
        }
        score -= (document.url_string.len() as f32 + 1.0).log2() * 0.12;
        if !raw_query.is_empty() && self.hosts[index].starts_with(raw_query) {
            score += 3.0;
        }
        score
    }
}

fn words_of(text: &str) -> Vec<String> {
    words(text)
}

#[uniffi::export]
impl CoreSearchIndex {
    #[uniffi::constructor]
    pub fn new(documents: Vec<CoreSearchDocument>) -> Arc<Self> {
        Arc::new(Self::build(documents))
    }

    /// The documents, in the order they were given.
    pub fn all_documents(&self) -> Vec<CoreSearchDocument> {
        self.documents.clone()
    }

    pub fn count(&self) -> u32 {
        self.documents.len() as u32
    }

    /// Document indices, best first; pages whose address starts with `excluded_prefix` are left out before the
    /// limit. `now` is in seconds since 1970.
    pub fn search(&self, query: String, limit: u32, now: f64, excluded_prefix: Option<String>) -> Vec<u32> {
        self.search_where(&query, limit as usize, now, |document| {
            excluded_prefix.as_deref().is_none_or(|prefix| !document.url_string.starts_with(prefix))
        })
        .into_iter()
        .map(|index| index as u32)
        .collect()
    }
}

#[uniffi::export(name = "core_search_normalized")]
pub fn search_normalized(text: String) -> String {
    normalized(&text)
}

#[uniffi::export(name = "core_search_words")]
pub fn search_words(text: String) -> Vec<String> {
    words(&text)
}

#[uniffi::export(name = "core_search_edit_distance")]
pub fn search_edit_distance(a: Vec<u8>, b: Vec<u8>, limit: u32) -> u32 {
    edit_distance(&a, &b, limit as usize) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(title: &str, url: &str) -> CoreSearchDocument {
        CoreSearchDocument {
            title: title.to_owned(),
            url_string: url.to_owned(),
            visit_count: 0,
            typed_count: 0,
            last_visit: 0.0,
        }
    }

    #[test]
    fn words_fold_case_accents_and_width() {
        assert_eq!(words("Ｃafé—Crème, 2 cups!"), ["cafe", "creme", "2", "cups"]);
        assert_eq!(edit_distance(b"github", b"gihtub", 2), 1);
        assert_eq!(edit_distance(b"abc", b"abcdef", 2), 3);
    }

    #[test]
    fn the_host_beats_the_title() {
        let index = CoreSearchIndex::build(vec![
            document("Git notes", "https://notes.example/"),
            document("Home", "https://www.github.com/"),
        ]);
        assert_eq!(index.search_where("git", 5, 0.0, |_| true), [1, 0]);
        assert_eq!(index.search_where("gihtub", 5, 0.0, |_| true), [1]);
    }
}
