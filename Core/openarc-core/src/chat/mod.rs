//! The chat's logic every desktop shares (docs/chat.md): its folders and files, Sign in with ChatGPT, the agent's
//! releases and launch, its RPC records, and the transcript its events build. The Mac app keeps its own Swift copy
//! (`Sources/Browser/Chat`); the GPUI shell on Windows and Linux runs this one. Files written here read the same as
//! the Swift ones.

pub mod files;
pub mod html;
pub mod models;
pub mod prompt;
pub mod release;
pub mod rpc;
pub mod sign_in;
pub mod transcript;

use serde_json::{Map, Value, json};

/// Seconds from 1970 to 2001, where Foundation's dates count from: `chats.json` keeps Swift's.
const REFERENCE_DATE: f64 = 978_307_200.;

/// A chat in the list the command bar searches and tabs take their titles from.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    /// Seconds since 1970.
    pub created_at: f64,
    pub updated_at: f64,
}

impl ChatSummary {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            id: value.get("id")?.as_str()?.to_owned(),
            title: value.get("title")?.as_str()?.to_owned(),
            created_at: value.get("createdAt")?.as_f64()? + REFERENCE_DATE,
            updated_at: value.get("updatedAt")?.as_f64()? + REFERENCE_DATE,
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "createdAt": self.created_at - REFERENCE_DATE,
            "updatedAt": self.updated_at - REFERENCE_DATE,
        })
    }
}

/// The chats in `chats.json`; none from a file that does not read.
pub fn decode_index(text: &str) -> Vec<ChatSummary> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| value.as_array().map(|chats| chats.iter().filter_map(ChatSummary::from_json).collect()))
        .unwrap_or_default()
}

pub fn encode_index(chats: &[ChatSummary]) -> String {
    serde_json::to_string_pretty(&Value::Array(chats.iter().map(ChatSummary::to_json).collect())).unwrap_or_default()
}

/// A chat's name from its first message: the first line, cut at a word near 60 characters; `None` for an empty
/// one, which is named "New Chat".
pub fn title(text: &str) -> Option<String> {
    let line = text.split(['\n', '\r', '\u{2028}', '\u{2029}']).find(|line| !line.is_empty()).unwrap_or("").trim();
    if line.is_empty() {
        return None;
    }
    if line.chars().count() <= 60 {
        return Some(line.to_owned());
    }
    let cut: String = line.chars().take(60).collect();
    let word = cut.rfind(' ').map_or(cut.as_str(), |index| &cut[..index]);
    Some(format!("{}…", word.trim()))
}

/// Chats whose title holds every word of the query, newest first.
pub fn search(chats: &[ChatSummary], query: &str, limit: usize) -> Vec<ChatSummary> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<ChatSummary> = chats
        .iter()
        .filter(|chat| {
            let title = chat.title.to_lowercase();
            words.iter().all(|word| title.contains(word.as_str()))
        })
        .cloned()
        .collect();
    found.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
    found.truncate(limit);
    found
}

/// The command bar's Ask row hands its text to the chat panel through this address; it is never loaded.
pub fn ask_url(prompt: &str) -> String {
    format!("openarc://chat/?ask={}", sign_in::query_encoded(prompt))
}

/// The prompt an Ask address carries.
pub fn ask_prompt(url: &str) -> Option<String> {
    let rest = url.strip_prefix("openarc://chat")?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let query = rest.strip_prefix('?')?;
    sign_in::query_items(query).into_iter().find(|(name, _)| name == "ask").map(|(_, value)| value)
}

/// A new chat's ID: a lowercase UUID, as the Mac app makes them.
pub fn new_id() -> String {
    files::uuid()
}

/// A JSON object read from text, or an empty one.
pub(crate) fn object(text: Option<&str>) -> Map<String, Value> {
    text.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_cut_at_a_word() {
        assert_eq!(title("  Plan a trip to Bern  \nmore"), Some("Plan a trip to Bern".to_owned()));
        assert_eq!(title(" \n"), None);
        let long = "word ".repeat(20);
        let cut = title(&long).unwrap();
        assert!(cut.ends_with('…'));
        assert!(cut.chars().count() <= 61);
        assert!(!cut.contains("  "));
    }

    #[test]
    fn the_index_keeps_foundation_dates() {
        let chats = vec![ChatSummary {
            id: "a".into(),
            title: "Bern".into(),
            created_at: REFERENCE_DATE + 10.,
            updated_at: REFERENCE_DATE + 20.,
        }];
        let text = encode_index(&chats);
        assert!(text.contains("\"createdAt\": 10.0") || text.contains("\"createdAt\": 10"), "{text}");
        assert_eq!(decode_index(&text), chats);
        assert!(decode_index("nonsense").is_empty());
    }

    #[test]
    fn search_finds_every_word_newest_first() {
        let chat = |id: &str, title: &str, updated: f64| ChatSummary {
            id: id.into(),
            title: title.into(),
            created_at: 0.,
            updated_at: updated,
        };
        let chats = vec![chat("1", "Trip to Bern", 1.), chat("2", "Bern trains", 2.), chat("3", "Zurich", 3.)];
        let found: Vec<String> = search(&chats, "bern", 5).into_iter().map(|chat| chat.id).collect();
        assert_eq!(found, ["2", "1"]);
        assert!(search(&chats, "  ", 5).is_empty());
    }

    #[test]
    fn ask_addresses_round_trip() {
        let url = ask_url("what's 2+2 & why?");
        assert_eq!(ask_prompt(&url).as_deref(), Some("what's 2+2 & why?"));
        assert_eq!(ask_prompt("openarc://chat/"), None);
        assert_eq!(ask_prompt("https://example.com/?ask=x"), None);
    }
}
