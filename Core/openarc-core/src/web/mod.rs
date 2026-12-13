//! Web addresses: what the address bar does with typed text, internal pages, search engines, how an
//! address is shown and shared.

pub(crate) mod components;
pub mod display;
pub mod domain;
mod idna;
pub mod instant_links;
pub mod internal_pages;
pub mod internal_urls;
mod ip;
pub mod links;
pub mod navigation;
pub mod search_engine;
pub mod security;
pub mod tracking;

pub mod owner;

/// The text without Foundation's `CharacterSet.whitespacesAndNewlines` at either end, zero width space among them.
fn trimmed(text: &str) -> &str {
    crate::sync::text::trim(text)
}

/// The text without its first `count` characters, as Swift's `dropFirst`.
fn dropping_first(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or("", |(index, _)| &text[index..])
}

/// `www.example.com` is shown as `example.com`; `www.` alone and `www.x` with nothing after the prefix stay.
fn without_www(text: &str) -> &str {
    if text.chars().count() > 4 && text.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("www.")) {
        dropping_first(text, 4)
    } else {
        text
    }
}
