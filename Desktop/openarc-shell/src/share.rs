//! Sharing a Space or folder by link, as the Mac app's `BrowserShareStore` and `BrowserRemoteSyncClient` publish,
//! list, remove and read links on the server. The core turns the sidebar tree into what a link shares and back
//! (`openarc_core::share`); the window asks its questions in `ui::window::share`. No GPUI here.

use openarc_core::share::{CoreShareItem, CoreShareItemKind};
use serde_json::{Value, json};

use crate::account::{AuthSession, HttpAccountServer, SharedLink};

/// What a link shares (`BrowserShareKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareKind {
    Space,
    Folder,
    Quote,
    Easel,
    Boost,
    Split,
}

impl ShareKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Folder => "folder",
            Self::Quote => "quote",
            Self::Easel => "easel",
            Self::Boost => "boost",
            Self::Split => "split",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "space" => Some(Self::Space),
            "folder" => Some(Self::Folder),
            "quote" => Some(Self::Quote),
            "easel" => Some(Self::Easel),
            "boost" => Some(Self::Boost),
            "split" => Some(Self::Split),
            _ => None,
        }
    }
}

/// A tab or folder of a shared Space or folder, with the tab's favicon as a PNG.
#[derive(Clone, Debug, PartialEq)]
pub struct ShareItem {
    pub item: CoreShareItem,
    pub favicon: Option<Vec<u8>>,
}

/// A Space or folder as it is shared (`BrowserShareCollection`): its pinned tabs and folders, depth first.
#[derive(Clone, Debug, PartialEq)]
pub struct ShareCollection {
    pub source_id: String,
    pub title: String,
    /// An emoji, or a symbol name.
    pub icon: Option<String>,
    /// The symbol drawn as a PNG, for viewers without it.
    pub icon_png: Option<Vec<u8>>,
    /// `#RRGGBB`, the leading color first.
    pub colors: Vec<String>,
    pub items: Vec<ShareItem>,
}

impl ShareCollection {
    pub fn tab_count(&self) -> usize {
        self.items.iter().filter(|item| item.item.kind == CoreShareItemKind::Tab).count()
    }
}

/// What anyone with a link reads, to add it (`BrowserSharedContent`): a Space's or folder's tree, or a Boost.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedContent {
    pub id: String,
    pub kind: ShareKind,
    pub title: Option<String>,
    pub icon: Option<String>,
    pub colors: Vec<String>,
    pub items: Vec<CoreShareItem>,
    /// The link's page.
    pub page_url: Option<String>,
    /// A Boost as the sync protocol writes it.
    pub boost: Option<Value>,
    pub split: Option<openarc_core::share::CoreSharedSplit>,
}

impl SharedContent {
    pub fn tab_count(&self) -> usize {
        self.items.iter().filter(|item| item.kind == CoreShareItemKind::Tab).count()
    }

    pub fn folder_count(&self) -> usize {
        self.items.iter().filter(|item| item.kind == CoreShareItemKind::Folder).count()
    }
}

/// Why a share call failed (`BrowserShareError`); `Unreachable` when no answer came.
#[derive(Clone, Debug, PartialEq)]
pub enum ShareError {
    SignedOut,
    NotFound,
    SplitUnavailable,
    InvalidSplit,
    TooManyRequests(Option<String>),
    Rejected(Option<String>),
    Server(Option<String>),
    Unreachable,
}

impl ShareError {
    /// An answer's error by its status (`shareError(statusCode:body:)`).
    fn from_answer(status: u16, body: &Value) -> Self {
        let message = body.get("message").and_then(Value::as_str).map(str::to_owned);
        match status {
            401 => Self::SignedOut,
            404 => Self::NotFound,
            429 => Self::TooManyRequests(message),
            400 => Self::Rejected(message),
            _ => Self::Server(message),
        }
    }
}

/// The share API of the server the account signed in to.
pub struct ShareServer {
    server: HttpAccountServer,
}

impl ShareServer {
    pub fn new(base_url: String) -> Self {
        Self { server: HttpAccountServer { base_url } }
    }

    /// The server this build talks to, if any.
    pub fn current() -> Option<Self> {
        crate::account::base_url().map(Self::new)
    }

    /// Whether `session` came from this server; a session of another can publish nothing here.
    fn checked<'a>(&self, session: &'a AuthSession) -> Result<&'a str, ShareError> {
        if session.belongs_to(&self.server.base_url) { Ok(&session.access_token) } else { Err(ShareError::SignedOut) }
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value, ShareError> {
        let split = body.as_ref().is_some_and(|body| body["kind"] == "split");
        let (status, answer) = self.server.send(method, path, body, token).ok_or(ShareError::Unreachable)?;
        if split && status == 503 {
            return Err(ShareError::SplitUnavailable);
        }
        if (200..300).contains(&status) { Ok(answer) } else { Err(ShareError::from_answer(status, &answer)) }
    }

    /// Publishes a request the core wrote (an Easel's or a Boost's), or updates the link it has.
    pub fn publish_json(&self, body: Value, session: &AuthSession) -> Result<SharedLink, ShareError> {
        let token = self.checked(session)?;
        let split_source = (body["kind"] == "split").then(|| body["sourceID"].clone());
        let answer = self.call("POST", "/v1/shares", Some(body), Some(token))?;
        let link = SharedLink::from_json(&answer).ok_or(ShareError::Unreachable)?;
        if let Some(source) = split_source
            && (link.kind != "split" || source != link.source_id || !openarc_core::share::is_share_id(&link.id))
        {
            return Err(ShareError::InvalidSplit);
        }
        Ok(link)
    }

    /// Publishes a quote (`SharePublishRequest` of kind quote): its text, the page's title and its address with the
    /// quote's text fragment. The link opens the quote's page for anyone.
    pub fn publish_quote(
        &self,
        title: &str,
        text: &str,
        url: &str,
        session: &AuthSession,
    ) -> Result<SharedLink, ShareError> {
        let token = self.checked(session)?;
        let body = json!({ "kind": ShareKind::Quote.name(), "title": title, "text": text, "url": url });
        let answer = self.call("POST", "/v1/shares", Some(body), Some(token))?;
        SharedLink::from_json(&answer).ok_or(ShareError::Unreachable)
    }

    /// The account's links, the most recently shared first.
    pub fn list(&self, session: &AuthSession) -> Result<Vec<SharedLink>, ShareError> {
        let token = self.checked(session)?;
        let answer = self.call("GET", SharedLink::LIST_PATH, None, Some(token))?;
        // A partial list cannot tell whether an existing public link will be replaced.
        answer
            .get("shares")
            .and_then(Value::as_array)
            .and_then(|links| links.iter().map(SharedLink::from_json).collect::<Option<Vec<_>>>())
            .ok_or(ShareError::Unreachable)
    }

    /// Stops sharing: the link stops working for everyone. A link already gone counts as removed.
    pub fn remove(&self, id: &str, session: &AuthSession) -> Result<(), ShareError> {
        let token = self.checked(session)?;
        match self.call("DELETE", &format!("/v1/shares/{id}"), None, Some(token)) {
            Ok(_) | Err(ShareError::NotFound) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// A shared Space or folder, readable signed in or not.
    pub fn read(&self, id: &str) -> Result<SharedContent, ShareError> {
        let answer = self.call("GET", &format!("/v1/shares/{id}"), None, None)?;
        let content = shared_content(&answer).filter(|content| content.id == id).ok_or(ShareError::Unreachable)?;
        if content.kind == ShareKind::Split && content.split.is_none() {
            return Err(ShareError::InvalidSplit);
        }
        Ok(content)
    }
}

/// `SharePublishRequest` for a Space or folder.
pub fn publish_body(kind: ShareKind, collection: &ShareCollection) -> Value {
    let data_url = |png: &Vec<u8>| openarc_core::share::png_data_url(png);
    let items: Vec<Value> = collection
        .items
        .iter()
        .map(|entry| {
            let item = &entry.item;
            json!({
                "type": if item.kind == CoreShareItemKind::Tab { "tab" } else { "folder" },
                "title": item.title,
                "url": item.url_string,
                "favicon": entry.favicon.as_ref().map(data_url),
                "icon": item.icon,
                "parent": item.parent,
            })
        })
        .collect();
    json!({
        "kind": kind.name(),
        "sourceID": collection.source_id,
        "title": collection.title,
        "icon": collection.icon,
        "iconImage": collection.icon_png.as_ref().map(data_url),
        "colors": collection.colors,
        "items": items,
    })
}

/// `SharedContent` as the server answers it.
fn shared_content(body: &Value) -> Option<SharedContent> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let items = body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| CoreShareItem {
                    kind: if text(item, "type").as_deref() == Some("folder") {
                        CoreShareItemKind::Folder
                    } else {
                        CoreShareItemKind::Tab
                    },
                    title: text(item, "title"),
                    url_string: text(item, "url"),
                    favicon_tab: None,
                    icon: text(item, "icon"),
                    parent: item.get("parent").and_then(Value::as_u64).and_then(|parent| u32::try_from(parent).ok()),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SharedContent {
        id: text(body, "id")?,
        kind: ShareKind::parse(&text(body, "kind")?)?,
        title: text(body, "title"),
        icon: text(body, "icon"),
        colors: body
            .get("colors")
            .and_then(Value::as_array)
            .map(|colors| colors.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default(),
        items,
        page_url: text(body, "shareURL"),
        boost: body.get("boost").filter(|boost| boost.is_object()).cloned(),
        split: if body["kind"] == "split" { openarc_core::share::read_split(body.to_string()) } else { None },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: CoreShareItemKind, title: &str, url: Option<&str>, parent: Option<u32>) -> CoreShareItem {
        CoreShareItem {
            kind,
            title: Some(title.to_owned()),
            url_string: url.map(str::to_owned),
            favicon_tab: None,
            icon: None,
            parent,
        }
    }

    #[test]
    fn a_folder_is_published_as_the_mac_app_publishes_it() {
        let collection = ShareCollection {
            source_id: "F1".into(),
            title: "Reading".into(),
            icon: Some("book".into()),
            icon_png: Some(vec![1, 2]),
            colors: vec!["#112233".into()],
            items: vec![
                ShareItem { item: item(CoreShareItemKind::Folder, "Inner", None, None), favicon: None },
                ShareItem {
                    item: item(CoreShareItemKind::Tab, "A", Some("https://a.example/"), Some(0)),
                    favicon: Some(vec![9]),
                },
            ],
        };
        assert_eq!(collection.tab_count(), 1);
        let body = publish_body(ShareKind::Folder, &collection);
        assert_eq!(body["kind"], "folder");
        assert_eq!(body["sourceID"], "F1");
        assert_eq!(body["iconImage"], "data:image/png;base64,AQI=");
        assert_eq!(body["items"][0]["type"], "folder");
        assert_eq!(body["items"][0]["parent"], Value::Null);
        assert_eq!(body["items"][1]["parent"], 0);
        assert_eq!(body["items"][1]["favicon"], "data:image/png;base64,CQ==");
    }

    #[test]
    fn shared_content_reads_back_with_its_counts() {
        let body = json!({
            "id": "abcdefghij", "kind": "space", "shareURL": "https://openarcbrowser.app/s/abcdefghij", "title": "Work",
            "icon": "star", "colors": ["#FF0000"],
            "items": [{"type": "folder", "title": "Docs"}, {"type": "tab", "title": "A", "url": "https://a.example/", "parent": 0}],
            "createdAt": "2026-12-07T10:00:00.000Z", "updatedAt": "2026-12-07T10:00:00.000Z"
        });
        let content = shared_content(&body).unwrap();
        assert_eq!(content.kind, ShareKind::Space);
        assert_eq!((content.tab_count(), content.folder_count()), (1, 1));
        assert_eq!(content.items[1].parent, Some(0));
        assert_eq!(content.colors, vec!["#FF0000".to_owned()]);
    }

    #[test]
    fn split_links_use_the_compatible_list_and_read_only_the_public_panes() {
        assert_eq!(SharedLink::LIST_PATH, "/v1/shares?shareVersion=2&includeSplits=true");
        let mut body = json!({
            "id":"MixedKey90","kind":"split","title":"Pair","orientation":"vertical","focusedIndex":1,
            "panes":[{"url":"https://first.example/"},{"url":"https://second.example/","title":"Second"}]
        });
        let content = shared_content(&body).unwrap();
        assert_eq!(content.kind, ShareKind::Split);
        let split = content.split.unwrap();
        assert_eq!(split.focused_index, 1);
        assert_eq!(split.panes[1].title.as_deref(), Some("Second"));
        body["panes"][0]["url"] = json!("file:///internal");
        assert!(shared_content(&body).unwrap().split.is_none());
    }

    #[test]
    fn errors_follow_the_status_as_the_mac_app_reads_them() {
        let message = json!({ "message": "Slow down." });
        assert_eq!(ShareError::from_answer(401, &Value::Null), ShareError::SignedOut);
        assert_eq!(ShareError::from_answer(404, &Value::Null), ShareError::NotFound);
        assert_eq!(ShareError::from_answer(429, &message), ShareError::TooManyRequests(Some("Slow down.".into())));
        assert_eq!(ShareError::from_answer(400, &Value::Null), ShareError::Rejected(None));
        assert_eq!(ShareError::from_answer(500, &message), ShareError::Server(Some("Slow down.".into())));
    }

    #[test]
    fn a_link_reads_its_date_with_or_without_fractions() {
        let link = SharedLink::from_json(&json!({
            "id": "abcdefghij", "kind": "folder", "url": "https://x/s/abcdefghij", "sourceID": "F1", "title": "T",
            "itemCount": 3, "createdAt": "2026-12-07T10:00:00Z", "updatedAt": "2026-12-07T10:00:00.500Z"
        }))
        .unwrap();
        assert_eq!(link.source_id, "F1");
        assert_eq!(link.updated_at, Some(1_796_637_600.5));
        assert_eq!(crate::account::parse_date("2026-12-07T10:00:00Z"), Some(1_796_637_600.));
    }
}
