//! Chats: conversations with the browser's assistant, opened in tabs at `openarc://chat/<id>`. The platform runs
//! the assistant and draws the conversation over the tab's empty page.

use crate::import::foundation as f;
use crate::web::components::UrlComponents;
use crate::web::internal_urls::{CANONICAL_SCHEME, CHAT_HOST};

pub fn url_string(chat_id: &str) -> String {
    format!("{CANONICAL_SCHEME}://{CHAT_HOST}/{chat_id}")
}

/// IDs are UUIDs; a hand-made address with anything else opens no chat.
pub fn is_valid_id(id: &str) -> bool {
    crate::notes::is_valid_id(id)
}

/// The chat a tab address shows, if it is a chat address.
pub fn chat_id(url: &str) -> Option<String> {
    let components = UrlComponents::parse(f::trim(url))?;
    if f::lowercased(&components.scheme()?) != CANONICAL_SCHEME || f::lowercased(&components.host()?) != CHAT_HOST {
        return None;
    }
    let path = components.path();
    let id = path.split('/').find(|part| !part.is_empty()).unwrap_or_default();
    is_valid_id(id).then(|| id.to_owned())
}

#[uniffi::export(name = "core_chat_url_string")]
pub fn chat_url_string(chat_id: String) -> String {
    url_string(&chat_id)
}

#[uniffi::export(name = "core_chat_id")]
pub fn chat_id_from_url(url: String) -> Option<String> {
    chat_id(&url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_addresses_round_trip() {
        let id = "0B6F4C1E-7A2D-4B7A-9F00-6C1D2E3F4A5B";
        assert_eq!(url_string(id), "openarc://chat/0B6F4C1E-7A2D-4B7A-9F00-6C1D2E3F4A5B");
        assert_eq!(chat_id(&url_string(id)).as_deref(), Some(id));
        assert_eq!(chat_id(" OpenArc://Chat/abc-1/ ").as_deref(), Some("abc-1"));
    }

    #[test]
    fn other_addresses_are_no_chat() {
        for url in [
            "openarc://notes/abc",
            "openarc://chat/",
            "openarc://chat/a%20b",
            "https://chat/abc",
            "chrome://chat/abc",
            "not a url",
        ] {
            assert_eq!(chat_id(url), None, "{url}");
        }
    }
}
