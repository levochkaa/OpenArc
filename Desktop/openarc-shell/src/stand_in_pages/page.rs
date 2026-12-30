//! What a windowless check knows of the pages it opens: the fixture files' own titles, words and links, and what the
//! scripts in them do, which nothing runs here.

use std::path::Path;

/// What an address of a check leads to.
pub(super) enum Document {
    Page {
        title: String,
        text: String,
        html: String,
    },
    /// A file the browser downloads.
    File,
}

/// What a click on a page does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reaction {
    /// `window.open` of a page beside this one, whose answer to its opener changes the opener's title.
    Opens { file: &'static str, answered: &'static str },
    /// The page asks for a permission of this kind and says in its title how that went.
    Asks { kind: &'static str, asked: &'static str, allowed: &'static str, blocked: &'static str },
    /// The page takes the whole window; its title says so while it has it.
    TakesTheWindow { inside: &'static str },
    /// `confirm`, and `prompt` once that is accepted.
    Confirms { question: &'static str, then: &'static str, answer: &'static str },
    /// From now on the page asks before it goes.
    Arms { title: &'static str },
    /// `window.close()`.
    Closes,
}

/// What a page plays as soon as it has loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Media {
    pub video: bool,
    pub audible: bool,
    /// The title of the page while it plays and while it is paused.
    pub playing: &'static str,
    pub paused: &'static str,
}

pub(super) fn media(name: &str) -> Option<Media> {
    match name {
        "video.html" => Some(Media { video: true, audible: false, playing: "Video playing", paused: "Video paused" }),
        "audio.html" => {
            Some(Media { video: false, audible: true, playing: "Audio running", paused: "Audio suspended" })
        }
        _ => None,
    }
}

/// The fixture's name in an address: its last part, without the query and the fragment.
pub(super) fn file_name(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().unwrap_or_default()
}

pub(super) fn document(url: &str, fixtures: &Path, opened_by_a_page: bool) -> Document {
    let page = |title: &str, text: &str| Document::Page { title: title.into(), text: text.into(), html: String::new() };
    if let Some(internal) = url.strip_prefix("openarc://") {
        // Chrome's own pages, named as it names them.
        return match internal.trim_end_matches('/') {
            "settings" => page("Settings", "Appearance"),
            "credits" => page("Credits", ""),
            other => page(other, ""),
        };
    }
    let name = file_name(url);
    // The fixture's folder too: what follows the scheme and the host.
    let folder = url.splitn(4, '/').nth(3).and_then(|place| place.split(['?', '#']).next()).unwrap_or_default();
    let path = fixtures.join(folder);
    if name.is_empty() || !path.is_file() {
        // A site of no fixture has the title its address asks for: `https://github.com/search?title=Results`.
        let query = url.split_once('?').map_or("", |(_, query)| query);
        let title = query.split('&').find_map(|part| part.strip_prefix("title=")).unwrap_or_default();
        return page(&String::from_utf8_lossy(&openarc_native::percent_decode(title)), "");
    }
    if !name.ends_with(".html") {
        return Document::File;
    }
    let html = std::fs::read_to_string(&path).unwrap_or_default();
    let read = openarc_core::agent::html_read::extract_html(html.clone(), url.to_owned(), false, u32::MAX);
    let title = match name {
        "engine-opener-child.html" if opened_by_a_page => "Child with opener",
        "engine-opener-child.html" => "Child without opener",
        "agent-opener.html" if opened_by_a_page => "Opener kept",
        "agent-opener.html" => "Missing opener",
        _ => &read.title,
    };
    Document::Page { title: title.to_owned(), text: read.text, html }
}

/// The language the page declares.
pub(super) fn language(html: &str) -> &str {
    html.split_once("<html lang=\"").and_then(|(_, rest)| rest.split('"').next()).unwrap_or_default()
}

/// Whether the checks' server takes its time with the page: here it answers when the person stops waiting.
pub(super) fn never_ends(name: &str) -> bool {
    name == "slow.html"
}

/// The title of a page loaded for the `count`th time.
pub(super) fn counted(title: String, count: u32) -> String {
    if title == "Loads" { format!("Loads: {count}") } else { title }
}

/// The selector of the link the page's script clicks once it has loaded.
pub(super) fn clicked_on_load(name: &str) -> Option<&'static str> {
    name.starts_with("download-").then_some("#file")
}

/// What the page's script does with its `count`th click.
pub(super) fn reaction(name: &str, count: u32) -> Option<Reaction> {
    const NOTIFICATIONS: Reaction = Reaction::Asks {
        kind: "notifications",
        asked: "Notifications asked",
        allowed: "Notifications granted",
        blocked: "Notifications denied",
    };
    match (name, count) {
        ("engine-opener.html", _) => {
            Some(Reaction::Opens { file: "engine-opener-child.html", answered: "Opener answered" })
        }
        ("engine-permission.html", 1) => Some(Reaction::Asks {
            kind: "windowManagement",
            asked: "Window management asked",
            allowed: "Window management granted",
            blocked: "Window management denied",
        }),
        ("engine-permission.html", 2) | ("engine-notifications.html", _) => Some(NOTIFICATIONS),
        ("engine-location.html", _) => Some(Reaction::Asks {
            kind: "location",
            asked: "Location asked",
            allowed: "Location granted",
            blocked: "Location error 1",
        }),
        ("engine-fullscreen.html", _) => Some(Reaction::TakesTheWindow { inside: "Fullscreen in" }),
        ("engine-dialog.html", _) => {
            Some(Reaction::Confirms { question: "Keep going?", then: "Your name?", answer: "parity" })
        }
        ("engine-beforeunload.html", _) => Some(Reaction::Arms { title: "Armed" }),
        ("closes-itself.html", _) => Some(Reaction::Closes),
        _ => None,
    }
}

/// The attributes of the first element `selector` names: a tag, an id, or a tag with an id.
pub(super) fn element(html: &str, selector: &str) -> Option<Vec<(String, String)>> {
    let (tag, id) = selector.split_once('#').map_or((selector, None), |(tag, id)| (tag, Some(id)));
    // Every page has a body, written out or not.
    if selector == "body" {
        return Some(Vec::new());
    }
    html.split('<').skip(1).find_map(|start| {
        let source = start.split('>').next()?;
        let name = source.split_whitespace().next()?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !tag.is_empty() && !name.eq_ignore_ascii_case(tag) {
            return None;
        }
        let attributes = attributes(&source[name.len()..]);
        id.is_none_or(|id| value(&attributes, "id") == Some(id)).then_some(attributes)
    })
}

pub(super) fn value<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

/// `name="value"` pairs, as the fixtures write them; the rest is left out.
fn attributes(mut source: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    while let Some((name, rest)) = source.split_once("=\"") {
        let Some((value, rest)) = rest.split_once('"') else { break };
        let name = name.split_whitespace().last().unwrap_or_default();
        found.push((name.to_ascii_lowercase(), value.to_owned()));
        source = rest;
    }
    found
}

/// `href` as a page at `base` means it.
pub(super) fn resolved(base: &str, href: &str) -> String {
    if href.contains("://") {
        return href.to_owned();
    }
    let base = base.split(['?', '#']).next().unwrap_or_default();
    base.rsplit_once('/').map_or_else(|| href.to_owned(), |(folder, _)| format!("{folder}/{href}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_found_by_tag_and_id() {
        let html = r#"<p>1 < 2</p><a href="one.html">One</a> <a id="two" href="two.html" target="_blank">Two</a>"#;
        let href = |selector| element(html, selector).and_then(|found| value(&found, "href").map(str::to_owned));
        assert_eq!(href("a").as_deref(), Some("one.html"));
        assert_eq!(href("#two").as_deref(), Some("two.html"));
        assert_eq!(href("a#two").as_deref(), Some("two.html"));
        assert!(element(html, "p#two").is_none());
        assert!(element(html, "button").is_none());
        assert!(element(html, "body").is_some());
    }

    #[test]
    fn links_stay_in_the_folder_of_their_page() {
        assert_eq!(resolved("http://a/b/c.html?d=e/f", "g.html"), "http://a/b/g.html");
        assert_eq!(resolved("http://a/b/c.html", "https://h/"), "https://h/");
        assert_eq!(file_name("http://a/b/c.html?d=e/f#g"), "c.html");
    }
}
