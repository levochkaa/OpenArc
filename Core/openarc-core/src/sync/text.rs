//! String comparison as Swift does it. Swift's `==` and `<` compare strings by canonical equivalence: `"é"`
//! (U+00E9) equals `"e\u{301}"`, and order is the order of their NFC forms' scalars. The projections compare
//! titles and addresses this way, so a change of Unicode normalization alone is not an edit. Identities,
//! the keys of maps and sets, compare byte for byte.

use std::borrow::Cow;
use std::cmp::Ordering;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use unicode_segmentation::UnicodeSegmentation;

fn nfc(text: &str) -> Cow<'_, str> {
    // ASCII text is already in NFC.
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

/// The NFC form, which strings that Swift's `==` takes as equal share: a key for sets of such strings.
pub fn canonical(text: &str) -> Cow<'_, str> {
    nfc(text)
}

/// Swift's `==` on strings.
pub fn same(left: &str, right: &str) -> bool {
    left == right || (!(left.is_ascii() && right.is_ascii()) && nfc(left) == nfc(right))
}

/// Swift's `==` on optional strings.
pub fn same_option(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => same(left, right),
        _ => false,
    }
}

/// Swift's `<` on strings, as an ordering.
pub fn order(left: &str, right: &str) -> Ordering {
    if left.is_ascii() && right.is_ascii() { left.cmp(right) } else { nfc(left).cmp(&nfc(right)) }
}

/// `left.utf16.lexicographicallyPrecedes(right.utf16)`, as an ordering.
pub fn order_utf16(left: &str, right: &str) -> Ordering {
    if left.is_ascii() && right.is_ascii() { left.cmp(right) } else { left.encode_utf16().cmp(right.encode_utf16()) }
}

/// Characters of `CharacterSet.whitespaces`: tab, the space separators, and zero width space.
pub fn is_whitespace(character: char) -> bool {
    matches!(
        character,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200B}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// Characters of `CharacterSet.whitespacesAndNewlines`.
pub fn is_whitespace_or_newline(character: char) -> bool {
    is_whitespace(character)
        || matches!(character, '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `trimmingCharacters(in: .whitespacesAndNewlines)`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_whitespace_or_newline)
}

/// Swift's `hasPrefix`: character by character, each compared by canonical equivalence.
pub fn has_prefix(text: &str, prefix: &str) -> bool {
    // In ASCII only "\r\n" is a character of two scalars.
    if text.is_ascii() && prefix.is_ascii() && !prefix.ends_with('\r') {
        return text.starts_with(prefix);
    }
    let mut characters = text.graphemes(true);
    prefix.graphemes(true).all(|wanted| characters.next().is_some_and(|character| same(character, wanted)))
}

/// Swift's `contains` on strings: a run of the text's characters equal to the needle's.
pub fn contains(text: &str, needle: &str) -> bool {
    if text.is_ascii() && needle.is_ascii() && !needle.contains(['\r', '\n']) {
        return text.contains(needle);
    }
    let text: Vec<&str> = text.graphemes(true).collect();
    let needle: Vec<&str> = needle.graphemes(true).collect();
    needle.is_empty()
        || text.windows(needle.len()).any(|window| window.iter().zip(&needle).all(|(left, right)| same(left, right)))
}

/// Swift's `hasSuffix`.
pub fn has_suffix(text: &str, suffix: &str) -> bool {
    if text.is_ascii() && suffix.is_ascii() && !suffix.starts_with('\n') {
        return text.ends_with(suffix);
    }
    let mut characters = text.graphemes(true).rev();
    suffix.graphemes(true).rev().all(|wanted| characters.next().is_some_and(|character| same(character, wanted)))
}

/// Case folds Foundation makes that differ from the lowercase mapping, for characters without a
/// canonical decomposition (the others decompose first).
pub(crate) const FOLDS: &[(char, &str)] = &[
    ('\u{B5}', "\u{3BC}"),
    ('\u{DF}', "ss"),
    ('\u{149}', "\u{2BC}n"),
    ('\u{17F}', "s"),
    ('\u{345}', "\u{3B9}"),
    ('\u{3C2}', "\u{3C3}"),
    ('\u{3D0}', "\u{3B2}"),
    ('\u{3D1}', "\u{3B8}"),
    ('\u{3D5}', "\u{3C6}"),
    ('\u{3D6}', "\u{3C0}"),
    ('\u{3F0}', "\u{3BA}"),
    ('\u{3F1}', "\u{3C1}"),
    ('\u{3F5}', "\u{3B5}"),
    ('\u{587}', "\u{565}\u{582}"),
    ('\u{1E9A}', "a\u{2BE}"),
    ('\u{1E9E}', "ss"),
    ('\u{FB00}', "ff"),
    ('\u{FB01}', "fi"),
    ('\u{FB02}', "fl"),
    ('\u{FB03}', "ffi"),
    ('\u{FB04}', "ffl"),
    ('\u{FB05}', "st"),
    ('\u{FB06}', "st"),
    ('\u{FB13}', "\u{574}\u{576}"),
    ('\u{FB14}', "\u{574}\u{565}"),
    ('\u{FB15}', "\u{574}\u{56B}"),
    ('\u{FB16}', "\u{57E}\u{576}"),
    ('\u{FB17}', "\u{574}\u{56D}"),
];

/// Bases after which Foundation drops every nonspacing or enclosing mark: Latin, Greek and Cyrillic.
fn drops_every_mark_after(base: char) -> bool {
    matches!(u32::from(base), 0..=0x52F | 0x1E00..=0x1FFF | 0xFB00..=0xFB06)
}

/// `text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: en_US_POSIX)` as Foundation
/// folds the archive's search fields: decomposed, marks dropped after their base, case folded, composed
/// again. After a Latin, Greek or Cyrillic base every nonspacing or enclosing mark goes; after another
/// base only the combining diacritical marks (U+0300 to U+036F) go, and none after an uppercase letter of
/// another script. A mark that starts the text stays.
pub fn fold_search(text: &str) -> String {
    fold(text, false)
}

/// `fold_search` with `.widthInsensitive` too: wide and narrow forms read as their usual characters.
pub fn fold_search_widths(text: &str) -> String {
    fold(text, true)
}

fn fold(text: &str, widths: bool) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let decomposed = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let mut kept = String::with_capacity(decomposed.len());
    let mut base: Option<char> = None;
    for original in decomposed.chars() {
        // A wide or narrow form reads as its usual character, except a mark kept after its base, which keeps
        // its own form.
        let character = if widths { crate::search::width::folded(original) } else { original };
        let category = categories.get(character);
        let is_mark = matches!(category, GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark);
        if is_mark && let Some(base) = base {
            let diacritical = (0x300..=0x36F).contains(&u32::from(character));
            let cased_elsewhere = categories.get(base) == GeneralCategory::UppercaseLetter
                && base.to_lowercase().ne(std::iter::once(base));
            if drops_every_mark_after(base) || (diacritical && !cased_elsewhere) {
                continue;
            }
            kept.push(original);
            continue;
        }
        if !is_mark {
            base = Some(character);
        }
        match FOLDS.binary_search_by_key(&character, |entry| entry.0) {
            Ok(index) => kept.push_str(FOLDS[index].1),
            Err(_) => kept.extend(character.to_lowercase()),
        }
    }
    nfc(&kept).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn trimming_drops_what_foundation_counts_as_whitespace() {
        assert_eq!(super::trim("\u{200B}\u{A0} a b\n\u{2028}\u{3000}"), "a b");
        assert_eq!(super::trim("\u{180E}a\u{FEFF}"), "\u{180E}a\u{FEFF}");
    }

    use super::*;

    #[test]
    fn compares_canonical_forms() {
        assert!(same("Caf\u{E9}", "Cafe\u{301}"));
        assert!(!same("Cafe", "Caf\u{E9}"));
        assert!(same_option(Some("\u{E9}"), Some("e\u{301}")));
        assert!(!same_option(None, Some("")));
        assert_eq!(order("e\u{301}", "\u{E9}"), Ordering::Equal);
        assert_eq!(order("a", "b"), Ordering::Less);
        // U+FF5E sorts after U+1F600 by UTF-16 code units, before it by scalars.
        assert_eq!(order("\u{FF5E}", "\u{1F600}"), Ordering::Less);
        assert_eq!(order_utf16("\u{FF5E}", "\u{1F600}"), Ordering::Greater);
    }
}
