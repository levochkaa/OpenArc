//! A mail tab's unread mail: Gmail's from the account's Atom feed, Outlook's from its signed-in page, which the
//! platform opens hidden in the tab's profile and reads with [`OUTLOOK_MAIL_EXPRESSION`]. Nothing about mail is kept or
//! sent anywhere: the platform fetches with the page's cookies and shows the answer.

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

/// Outlook on the web's hosts.
const OUTLOOK_HOSTS: &[&str] =
    &["outlook.live.com", "outlook.office.com", "outlook.office365.com", "outlook.cloud.microsoft"];

/// The inbox an Outlook tab shows, to read hidden: its host and account (`/mail/0/` on outlook.live.com), else
/// `None` for a tab that is not Outlook's mail.
#[uniffi::export(name = "core_outlook_mail_url")]
pub fn outlook_mail_url(tab_url_string: String) -> Option<String> {
    let components = UrlComponents::parse(&tab_url_string)?;
    if !matches!(components.scheme()?.to_ascii_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let host = components.host()?.to_lowercase();
    if !OUTLOOK_HOSTS.contains(&host.as_str()) {
        return None;
    }
    let path = components.path();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    // A tab on the calendar or people pages is not a mail tab; the bare host opens the mail.
    match parts.first() {
        None | Some(&"mail") | Some(&"owa") => {}
        Some(_) => return None,
    }
    let account = parts.get(1).filter(|part| {
        part.bytes().all(|byte| byte.is_ascii_digit())
            || (part.contains('@') && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-+@".contains(&byte)))
    });
    Some(match account {
        Some(account) => format!("https://{host}/mail/{account}/"),
        None => format!("https://{host}/mail/"),
    })
}

/// Read in an Outlook page: `SIGNED_OUT` on a sign-in page, nothing while the message list is not there yet, else
/// the unread messages it shows as JSON (`{"messages":[{"title","sender","url"}]}`). An unread row reads "Unread" to
/// assistive technology or sets its sender in bold.
pub const OUTLOOK_MAIL_EXPRESSION: &str = r#"(() => {
  const host = location.hostname;
  if (/^login\.|\.login\.|^account\./.test(host) || /\/(signin|login|oauth2)/.test(location.pathname)) return 'SIGNED_OUT';
  if (document.readyState !== 'complete') return '';
  const rows = document.querySelectorAll('[role="listbox"] [role="option"], [data-convid]');
  if (!rows.length && !document.querySelector('[role="listbox"]:not([aria-busy="true"])')) return '';
  const base = location.origin + (location.pathname.match(/^\/mail\/(?:\d+|[^/]+(?:@|%40)[^/]+)\//i) || ['/mail/'])[0];
  const seen = new Set(), messages = [];
  for (const row of rows) {
    const id = row.getAttribute('data-convid') || row.getAttribute('data-item-id') || row.id || '';
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const label = row.getAttribute('aria-label') || '';
    const bold = [...row.querySelectorAll('span, div')].filter(node =>
      node.childElementCount === 0 && node.textContent.trim() && parseInt(getComputedStyle(node).fontWeight, 10) >= 600);
    if (!/^unread\b/i.test(label) && !bold.length) continue;
    const lines = row.innerText.split('\n').map(line => line.trim()).filter(Boolean);
    const named = row.querySelector('span[title*="@"]');
    const sender = named ? named.textContent.trim() : (lines[0] || '');
    // The subject: the bold text after the sender, else the first other line.
    const subject = bold.map(node => node.textContent.trim()).find(text => text !== sender);
    const title = subject || lines.find(line => line !== sender) || '';
    messages.push({ title, sender, url: base + 'inbox/id/' + encodeURIComponent(id) });
    if (messages.length >= 25) break;
  }
  return JSON.stringify({ messages });
})()"#;

/// The expression an Outlook page is read with.
#[uniffi::export(name = "core_outlook_mail_expression")]
pub fn outlook_mail_expression() -> String {
    OUTLOOK_MAIL_EXPRESSION.to_owned()
}

/// What [`OUTLOOK_MAIL_EXPRESSION`] answered: `None` to ask again, as the page is not ready. Only the page's own
/// host opens from a preview.
#[uniffi::export(name = "core_outlook_mail_preview")]
pub fn outlook_mail_preview(answer: Option<String>) -> Option<CoreMailPreview> {
    let answer = answer?;
    let value: serde_json::Value = match serde_json::from_str(&answer) {
        Ok(serde_json::Value::String(inner)) => {
            serde_json::from_str(&inner).unwrap_or(serde_json::Value::String(inner))
        }
        Ok(value) => value,
        Err(_) => serde_json::Value::String(answer),
    };
    match &value {
        serde_json::Value::String(text) if text == "SIGNED_OUT" => return Some(CoreMailPreview::SignedOut),
        serde_json::Value::String(_) | serde_json::Value::Null => return None,
        _ => {}
    }
    let messages: Vec<CoreUnreadMail> = value
        .get("messages")?
        .as_array()?
        .iter()
        .filter_map(|message| {
            let text =
                |key: &str| message.get(key).and_then(serde_json::Value::as_str).map(|text| trim(text).to_owned());
            Some(CoreUnreadMail {
                title: text("title")?,
                sender: text("sender").unwrap_or_default(),
                url: text("url")?,
            })
        })
        .filter(|message| {
            UrlComponents::parse(&message.url).is_some_and(|url| {
                url.scheme().as_deref() == Some("https")
                    && url.host().is_some_and(|host| OUTLOOK_HOSTS.contains(&host.to_lowercase().as_str()))
            })
        })
        .collect();
    let count = messages.len() as i64;
    Some(CoreMailPreview::Unread { count, messages: messages.into_iter().take(MAXIMUM_MESSAGES).collect() })
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn outlook_tabs_read_their_inbox() {
        assert_eq!(
            outlook_mail_url("https://outlook.live.com/mail/0/inbox".into()).as_deref(),
            Some("https://outlook.live.com/mail/0/")
        );
        assert_eq!(
            outlook_mail_url("https://outlook.office.com/mail/".into()).as_deref(),
            Some("https://outlook.office.com/mail/")
        );
        assert_eq!(
            outlook_mail_url("https://outlook.office.com/".into()).as_deref(),
            Some("https://outlook.office.com/mail/")
        );
        assert_eq!(outlook_mail_url("https://outlook.live.com/calendar/0/view/week".into()), None);
        assert_eq!(outlook_mail_url("https://mail.google.com/mail/u/0/".into()), None);
        assert_eq!(outlook_mail_preview(Some("SIGNED_OUT".into())), Some(CoreMailPreview::SignedOut));
        assert_eq!(outlook_mail_preview(Some(String::new())), None, "not ready yet");
        assert_eq!(outlook_mail_preview(None), None);
        let answer = r#"{"messages":[{"title":"Lunch?","sender":"Ann","url":"https://outlook.live.com/mail/0/inbox/id/A1"},{"title":"x","sender":"y","url":"https://evil.example/"}]}"#;
        assert_eq!(
            outlook_mail_preview(Some(answer.into())),
            Some(CoreMailPreview::Unread {
                count: 1,
                messages: vec![CoreUnreadMail {
                    title: "Lunch?".into(),
                    sender: "Ann".into(),
                    url: "https://outlook.live.com/mail/0/inbox/id/A1".into()
                }]
            })
        );
        // An engine that hands a string back quoted once more.
        assert!(matches!(
            outlook_mail_preview(Some(serde_json::to_string(answer).unwrap())),
            Some(CoreMailPreview::Unread { count: 1, .. })
        ));
    }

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

    #[test]
    fn outlook_reads_web_inboxes_only() {
        for url in ["ftp://outlook.office.com/mail/", "file://outlook.live.com/mail/"] {
            assert_eq!(outlook_mail_url(url.into()), None);
        }
        assert_eq!(
            outlook_mail_url("https://outlook.office.com/mail/team@example.org/inbox".into()).as_deref(),
            Some("https://outlook.office.com/mail/team@example.org/")
        );
    }
}
