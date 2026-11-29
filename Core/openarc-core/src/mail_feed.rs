//! A Gmail tab's unread mail, from the account's Atom feed. Nothing about mail is kept or sent anywhere: the
//! platform fetches the feed with the page's cookies and shows the answer.

use crate::extensions::xml::{self, Event};
use crate::sync::text::trim;
use crate::web::components::UrlComponents;

const HOST: &str = "mail.google.com";
/// The most messages a preview lists.
const MAXIMUM_MESSAGES: usize = 8;

/// One unread message.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreUnreadMail {
    pub title: String,
    pub sender: String,
    pub url: String,
}

/// What a Gmail tab has to say.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreMailPreview {
    /// Gmail answered without a session.
    SignedOut,
    Unread {
        count: i64,
        messages: Vec<CoreUnreadMail>,
    },
}

/// `Int(_:)`: an optional sign and ASCII digits that fit.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The feed of the account the tab shows: the number after `/u/` in its path, else the first account.
#[uniffi::export(name = "core_mail_feed_url")]
pub fn mail_feed_url(tab_url_string: String) -> Option<String> {
    let components = UrlComponents::parse(&tab_url_string)?;
    if components.host().map(|host| host.to_lowercase()).as_deref() != Some(HOST) {
        return None;
    }
    let path = components.path();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let account = parts
        .iter()
        .position(|part| *part == "u")
        .and_then(|index| parts.get(index + 1))
        .and_then(|part| swift_int(part))
        .unwrap_or(0);
    Some(format!("https://{HOST}/mail/u/{account}/feed/atom"))
}

/// The unread count and messages in a feed, read as `XMLParser` reads it; `None` text is a refused request.
/// Only Gmail's own pages open from a preview.
#[uniffi::export(name = "core_mail_preview")]
pub fn mail_preview(feed_text: Option<String>) -> CoreMailPreview {
    let Some(text) = feed_text else { return CoreMailPreview::SignedOut };
    let mut count: Option<i64> = None;
    let mut messages = Vec::new();
    let (mut in_entry, mut in_author) = (false, false);
    let (mut current, mut title, mut sender, mut url) = (String::new(), String::new(), String::new(), String::new());
    let finished = xml::parse(text.as_bytes(), |event| match event {
        Event::Start { name, attributes } => {
            current.clear();
            match name {
                "entry" => {
                    in_entry = true;
                    title.clear();
                    sender.clear();
                    url.clear();
                }
                "author" => in_author = true,
                "link" if in_entry => url = xml::attribute(&attributes, "href").unwrap_or_default().to_owned(),
                _ => {}
            }
        }
        Event::Text(text) => current.push_str(&text),
        Event::End { name } => {
            let value = trim(&current).to_owned();
            match name {
                "fullcount" => count = Some(swift_int(&value).unwrap_or(0)),
                "title" if in_entry => title = value,
                "name" if in_author => sender = value,
                "author" => in_author = false,
                "entry" => {
                    in_entry = false;
                    messages.push(CoreUnreadMail { title: title.clone(), sender: sender.clone(), url: url.clone() });
                }
                _ => {}
            }
        }
    });
    let Some(count) = count.filter(|_| finished) else { return CoreMailPreview::SignedOut };
    let messages: Vec<CoreUnreadMail> = messages
        .into_iter()
        .filter(|message| {
            UrlComponents::parse(&message.url).is_some_and(|url| {
                url.scheme().as_deref() == Some("https")
                    && url.host().map(|host| host.to_lowercase()).as_deref() == Some(HOST)
            })
        })
        .take(MAXIMUM_MESSAGES)
        .collect();
    CoreMailPreview::Unread { count: count.max(0), messages }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn previews_match_the_swift_ones() {
        let path = std::env::var("OPENARC_MAIL_FEED_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/mail-feed-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (feed, want) in
            fixture["input"]["feeds"].as_array().unwrap().iter().zip(fixture["previews"].as_array().unwrap())
        {
            let got = match mail_preview(feed.as_str().map(str::to_owned)) {
                CoreMailPreview::SignedOut => json!("signedOut"),
                CoreMailPreview::Unread { count, messages } => json!({
                    "count": count,
                    "messages": messages.iter().map(|message| json!([message.title, message.sender, message.url])).collect::<Vec<_>>(),
                }),
            };
            if got != *want {
                failures.push(format!("{feed}: {got} != {want}"));
            }
        }
        for (tab, want) in fixture["input"]["tabs"].as_array().unwrap().iter().zip(fixture["urls"].as_array().unwrap())
        {
            let got = json!(mail_feed_url(tab.as_str().unwrap().to_owned()));
            if got != *want {
                failures.push(format!("{tab}: {got} != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }
}
