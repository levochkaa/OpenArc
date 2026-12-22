//! OpenArc's bookmarks, kept in the engine's own `Bookmarks` file in Chromium's format so the engine and the
//! sidebar share them: the bar, Other and Mobile roots, each node with its ID, GUID and dates, and the file's
//! MD5 checksum (and SHA-256 when the file has one). Fields the core does not know stay as they are.

#[cfg(test)]
mod fixture_tests;
pub mod pretty;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use sha2::Digest;

use crate::import::CoreBookmarkImportItem;
use crate::import::foundation as f;
use crate::web::components::UrlComponents;

type Node = Map<String, Value>;

const ROOTS: [&str; 3] = ["bookmark_bar", "other", "synced"];
/// Seconds from 1601, Chromium's epoch, to 1970.
const WINDOWS_EPOCH_OFFSET: f64 = 11_644_473_600.0;

/// A bookmark or folder of the bar.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreBookmarkItem {
    pub id: String,
    pub is_folder: bool,
    pub title: String,
    pub url_string: Option<String>,
    pub children: Vec<CoreBookmarkItem>,
}

/// An address as bookmarks compare it: the scheme and host in lower case, no path of `/` alone, no fragment.
pub fn normalized_url(url: &str) -> String {
    let Some(mut components) = UrlComponents::parse(url) else { return f::lowercased(url) };
    if let Some(scheme) = components.scheme() {
        components.set_scheme(&f::lowercased(&scheme));
    }
    if let Some(host) = components.host() {
        components.set_host(Some(&f::lowercased(&host)));
    }
    if components.path() == "/" {
        components.set_path("");
    }
    components.clear_fragment();
    components.string().unwrap_or_else(|| f::lowercased(url))
}

/// Text as a bookmark search compares it: trimmed, without case or accents.
pub fn normalized_text(text: &str) -> String {
    f::lowercased(&crate::sync::text::fold_search(f::trim(text)))
}

fn key(url: &str) -> String {
    crate::sync::text::canonical(&normalized_url(url)).into_owned()
}

fn string<'a>(node: &'a Node, field: &str) -> Option<&'a str> {
    node.get(field).and_then(Value::as_str)
}

fn is_type(node: &Node, kind: &str) -> bool {
    string(node, "type") == Some(kind)
}

fn has_id(node: &Node, id: &str) -> bool {
    string(node, "id") == Some(id)
}

/// `node["children"] as? [[String: Any]] ?? []`: the children when every one is an object.
fn children(node: &Node) -> Vec<Node> {
    let Some(list) = node.get("children").and_then(Value::as_array) else { return Vec::new() };
    list.iter().map(|child| child.as_object().cloned()).collect::<Option<Vec<_>>>().unwrap_or_default()
}

fn set_children(node: &mut Node, children: Vec<Node>) {
    node.insert("children".to_owned(), Value::Array(children.into_iter().map(Value::Object).collect()));
}

fn item(node: &Node) -> Option<CoreBookmarkItem> {
    let id = string(node, "id")?.to_owned();
    let kind = string(node, "type")?;
    let title = string(node, "name").unwrap_or_default().to_owned();
    match kind {
        "url" => Some(CoreBookmarkItem {
            id,
            is_folder: false,
            title,
            url_string: Some(string(node, "url")?.to_owned()),
            children: Vec::new(),
        }),
        "folder" => Some(CoreBookmarkItem {
            id,
            is_folder: true,
            title,
            url_string: None,
            children: children(node).iter().filter_map(item).collect(),
        }),
        _ => None,
    }
}

/// Where a write is being made: the time and the GUIDs new nodes get.
struct Writer<'a> {
    now: String,
    guid: &'a (dyn Fn() -> String + Send + Sync),
    untitled: &'a str,
}

impl Writer<'_> {
    fn permanent(&self, id: &str, guid: &str, title: &str) -> Node {
        let mut node = Node::new();
        node.insert("children".to_owned(), Value::Array(Vec::new()));
        node.insert("date_added".to_owned(), Value::from(self.now.clone()));
        node.insert("date_last_used".to_owned(), Value::from("0"));
        node.insert("date_modified".to_owned(), Value::from(self.now.clone()));
        node.insert("guid".to_owned(), Value::from(guid));
        node.insert("id".to_owned(), Value::from(id));
        node.insert("name".to_owned(), Value::from(title));
        node.insert("type".to_owned(), Value::from("folder"));
        node
    }

    fn bar(&self) -> Node {
        self.permanent("1", "0bc5d13f-2cba-5d74-951f-3f233fe6c908", "Bookmarks Bar")
    }

    fn empty_document(&self) -> Node {
        let mut roots = Node::new();
        roots.insert("bookmark_bar".to_owned(), Value::Object(self.bar()));
        roots.insert(
            "other".to_owned(),
            Value::Object(self.permanent("2", "82b081ec-3dd3-529c-8475-ab6c344590dd", "Other Bookmarks")),
        );
        roots.insert(
            "synced".to_owned(),
            Value::Object(self.permanent("3", "4cf2e351-0e85-532b-bb37-df045d8f8d0f", "Mobile Bookmarks")),
        );
        let mut document = Node::new();
        document.insert("roots".to_owned(), Value::Object(roots));
        document.insert("version".to_owned(), Value::from(1));
        document
    }

    fn with_permanent_roots(&self, mut document: Node) -> Node {
        let mut roots = document.get("roots").and_then(Value::as_object).cloned().unwrap_or_default();
        let defaults = self.empty_document();
        let default_roots = defaults["roots"].as_object().expect("the default roots");
        for name in ROOTS {
            if !roots.contains_key(name) {
                roots.insert(name.to_owned(), default_roots[name].clone());
            }
        }
        document.insert("roots".to_owned(), Value::Object(roots));
        if !document.contains_key("version") {
            document.insert("version".to_owned(), Value::from(1));
        }
        document
    }

    fn title(&self, title: &str, fallback_url: &str) -> String {
        let trimmed = f::trim(title);
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
        match f::url_host(fallback_url).filter(|host| !host.is_empty()) {
            Some(host) => crate::web::display::host_display_string(host),
            None => fallback_url.to_owned(),
        }
    }

    fn folder_title(&self, title: &str) -> String {
        let trimmed = f::trim(title);
        if trimmed.is_empty() { self.untitled.to_owned() } else { trimmed.to_owned() }
    }

    fn url_node(&self, title: &str, url: &str, id: String) -> Node {
        let mut node = Node::new();
        node.insert("date_added".to_owned(), Value::from(self.now.clone()));
        node.insert("date_last_used".to_owned(), Value::from("0"));
        node.insert("guid".to_owned(), Value::from((self.guid)()));
        node.insert("id".to_owned(), Value::from(id));
        node.insert("name".to_owned(), Value::from(self.title(title, url)));
        node.insert("type".to_owned(), Value::from("url"));
        node.insert("url".to_owned(), Value::from(url));
        node
    }

    fn folder_node(&self, title: &str, children: Vec<Node>, id: String) -> Node {
        let mut node = Node::new();
        set_children(&mut node, children);
        node.insert("date_added".to_owned(), Value::from(self.now.clone()));
        node.insert("date_last_used".to_owned(), Value::from("0"));
        node.insert("date_modified".to_owned(), Value::from(self.now.clone()));
        node.insert("guid".to_owned(), Value::from((self.guid)()));
        node.insert("id".to_owned(), Value::from(id));
        node.insert("name".to_owned(), Value::from(self.folder_title(title)));
        node.insert("type".to_owned(), Value::from("folder"));
        node
    }

    fn touch(&self, node: &mut Node) {
        node.insert("date_modified".to_owned(), Value::from(self.now.clone()));
    }

    /// Runs `mutation` on the bar's children; nothing changes when it returns `false`.
    fn mutate_bar(&self, document: &mut Node, mutation: impl FnOnce(&mut Vec<Node>) -> bool) -> bool {
        let mut roots = document.get("roots").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut bar = roots.get("bookmark_bar").and_then(Value::as_object).cloned().unwrap_or_else(|| self.bar());
        let mut list = children(&bar);
        if !mutation(&mut list) {
            return false;
        }
        set_children(&mut bar, list);
        self.touch(&mut bar);
        roots.insert("bookmark_bar".to_owned(), Value::Object(bar));
        document.insert("roots".to_owned(), Value::Object(roots));
        true
    }

    /// Runs `mutation` on each root's children; `false` when no root changed.
    fn mutate_roots(&self, document: &mut Node, mut mutation: impl FnMut(&mut Vec<Node>) -> bool) -> bool {
        let mut roots = document.get("roots").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut changed = false;
        for name in ROOTS {
            let Some(mut root) = roots.get(name).and_then(Value::as_object).cloned() else { continue };
            let mut list = children(&root);
            if !mutation(&mut list) {
                continue;
            }
            set_children(&mut root, list);
            self.touch(&mut root);
            roots.insert(name.to_owned(), Value::Object(root));
            changed = true;
        }
        if changed {
            document.insert("roots".to_owned(), Value::Object(roots));
        }
        changed
    }

    fn append_to_bar(&self, document: &mut Node, nodes: Vec<Node>) {
        self.mutate_bar(document, |list| {
            list.extend(nodes);
            true
        });
    }

    /// Changes a node below `children` that `visit` acts on, and dates each folder on the way.
    fn descend(&self, list: &mut [Node], visit: &mut dyn FnMut(&mut Vec<Node>) -> bool) -> bool {
        for child in list.iter_mut() {
            let mut grandchildren = children(child);
            if visit(&mut grandchildren) {
                set_children(child, grandchildren);
                self.touch(child);
                return true;
            }
        }
        false
    }

    fn remove_matching(&self, list: &mut Vec<Node>, target: &str) -> bool {
        let before = list.len();
        list.retain(|child| !(is_type(child, "url") && string(child, "url").is_some_and(|url| key(url) == target)));
        let mut removed = list.len() != before;
        for child in list.iter_mut() {
            let mut grandchildren = children(child);
            if self.remove_matching(&mut grandchildren, target) {
                set_children(child, grandchildren);
                self.touch(child);
                removed = true;
            }
        }
        removed
    }

    fn remove(&self, list: &mut Vec<Node>, id: &str) -> Option<Node> {
        if let Some(index) = list.iter().position(|child| has_id(child, id)) {
            return Some(list.remove(index));
        }
        let mut removed = None;
        self.descend(list, &mut |grandchildren| {
            removed = self.remove(grandchildren, id);
            removed.is_some()
        });
        removed
    }

    fn rename(&self, list: &mut [Node], id: &str, title: &str) -> bool {
        for child in list.iter_mut() {
            if has_id(child, id) {
                let name = if is_type(child, "folder") {
                    self.folder_title(title)
                } else {
                    let fallback = string(child, "url").unwrap_or(title).to_owned();
                    self.title(title, &fallback)
                };
                child.insert("name".to_owned(), Value::from(name));
                return true;
            }
            let mut grandchildren = children(child);
            if self.rename(&mut grandchildren, id, title) {
                set_children(child, grandchildren);
                self.touch(child);
                return true;
            }
        }
        false
    }

    fn readdress(&self, list: &mut [Node], id: &str, url: &str) -> bool {
        for child in list.iter_mut() {
            if has_id(child, id) {
                if !is_type(child, "url") {
                    return false;
                }
                child.insert("url".to_owned(), Value::from(url));
                return true;
            }
            let mut grandchildren = children(child);
            if self.readdress(&mut grandchildren, id, url) {
                set_children(child, grandchildren);
                self.touch(child);
                return true;
            }
        }
        false
    }

    fn append(&self, node: Node, folder: Option<&str>, list: &mut Vec<Node>) -> bool {
        let Some(folder) = folder else {
            list.push(node);
            return true;
        };
        self.insert_into(node, folder, None, list, true)
    }

    /// Puts the node into the folder at `index` (at the end when it is `None`), clamped to its children.
    fn insert(&self, node: Node, folder: Option<&str>, index: Option<i64>, list: &mut Vec<Node>) -> bool {
        let Some(folder) = folder else {
            let position = index.unwrap_or(list.len() as i64).clamp(0, list.len() as i64) as usize;
            list.insert(position, node);
            return true;
        };
        self.insert_into(node, folder, index, list, false)
    }

    fn insert_into(&self, node: Node, folder: &str, index: Option<i64>, list: &mut [Node], append: bool) -> bool {
        let mut node = Some(node);
        for child in list.iter_mut() {
            let mut grandchildren = children(child);
            let target = has_id(child, folder) && is_type(child, "folder");
            let placed = if target {
                let position = if append {
                    grandchildren.len()
                } else {
                    index.unwrap_or(grandchildren.len() as i64).clamp(0, grandchildren.len() as i64) as usize
                };
                grandchildren.insert(position, node.take().expect("the node"));
                true
            } else {
                let attempt = node.clone().expect("the node");
                let placed = self.insert_into(attempt, folder, index, &mut grandchildren, append);
                if placed {
                    node = None;
                }
                placed
            };
            if placed {
                set_children(child, grandchildren);
                self.touch(child);
                return true;
            }
        }
        false
    }
}

fn contains_id(node: &Node, id: &str) -> bool {
    has_id(node, id) || children(node).iter().any(|child| contains_id(child, id))
}

/// Where the node is: its folder (`None` for the bar) and its index there.
fn location(list: &[Node], id: &str, parent: Option<&str>) -> Option<(Option<String>, usize)> {
    for (index, child) in list.iter().enumerate() {
        if has_id(child, id) {
            return Some((parent.map(str::to_owned), index));
        }
        if let Some(found) = location(&children(child), id, string(child, "id")) {
            return Some(found);
        }
    }
    None
}

fn root_values(document: &Node) -> Vec<Node> {
    document
        .get("roots")
        .and_then(Value::as_object)
        .map(|roots| roots.values().filter_map(|value| value.as_object().cloned()).collect())
        .unwrap_or_default()
}

fn max_id(node: &Node) -> i64 {
    let own = string(node, "id").and_then(|id| id.parse::<i64>().ok()).unwrap_or(0);
    let children: Vec<Node> = node
        .get("children")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().map(|child| child.as_object().cloned()).collect::<Option<Vec<_>>>())
        .unwrap_or_default();
    children.iter().map(max_id).max().unwrap_or(0).max(own)
}

fn next_id(document: &Node) -> i64 {
    root_values(document).iter().map(max_id).max().unwrap_or(0) + 1
}

fn urls(node: &Node, excluded: Option<&str>, into: &mut Vec<String>) {
    if excluded.is_some_and(|excluded| has_id(node, excluded)) {
        return;
    }
    if is_type(node, "url")
        && let Some(url) = string(node, "url")
    {
        into.push(url.to_owned());
        return;
    }
    if let Some(list) = node.get("children").and_then(Value::as_array)
        && let Some(list) = list.iter().map(Value::as_object).collect::<Option<Vec<_>>>()
    {
        for child in list {
            urls(child, excluded, into);
        }
    }
}

fn url_keys(document: &Node, excluded: Option<&str>) -> std::collections::HashSet<String> {
    let mut found = Vec::new();
    for root in root_values(document) {
        urls(&root, excluded, &mut found);
    }
    found.iter().map(|url| key(url)).collect()
}

fn checksum_payload(node: &Node, into: &mut Vec<u8>) {
    let (Some(id), Some(kind)) = (string(node, "id"), string(node, "type")) else { return };
    into.extend_from_slice(id.as_bytes());
    for unit in string(node, "name").unwrap_or_default().encode_utf16() {
        into.extend_from_slice(&unit.to_le_bytes());
    }
    into.extend_from_slice(kind.as_bytes());
    match kind {
        "url" => into.extend_from_slice(string(node, "url").unwrap_or_default().as_bytes()),
        "folder" => {
            for child in children(node) {
                checksum_payload(&child, into);
            }
        }
        _ => {}
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn update_checksums(document: &mut Node) {
    let Some(roots) = document.get("roots").and_then(Value::as_object) else { return };
    let mut payload = Vec::new();
    for name in ROOTS {
        if let Some(root) = roots.get(name).and_then(Value::as_object) {
            checksum_payload(root, &mut payload);
        }
    }
    document.insert("checksum".to_owned(), Value::from(hex(&md5::Md5::digest(&payload))));
    if document.contains_key("checksum_sha256") {
        document.insert("checksum_sha256".to_owned(), Value::from(hex(&sha2::Sha256::digest(&payload))));
    }
}

fn chromium_timestamp(seconds_since_1970: f64) -> String {
    (((seconds_since_1970 + WINDOWS_EPOCH_OFFSET) * 1_000_000.0) as i64).to_string()
}

/// The time now, in seconds since 1970.
pub type Clock = Box<dyn Fn() -> f64 + Send + Sync>;
/// Makes a new node's GUID.
pub type Guids = Box<dyn Fn() -> String + Send + Sync>;

/// A profile's bookmarks file.
#[derive(uniffi::Object)]
pub struct CoreBookmarkStore {
    profile_directories: Vec<PathBuf>,
    untitled_folder: String,
    clock: Clock,
    guids: Guids,
    /// One change at a time: each reads the file, changes it and writes it back.
    lock: Mutex<()>,
}

impl CoreBookmarkStore {
    pub fn with(profile_directories: Vec<PathBuf>, untitled_folder: String, clock: Clock, guids: Guids) -> Self {
        Self { profile_directories, untitled_folder, clock, guids, lock: Mutex::new(()) }
    }

    fn writer(&self) -> Writer<'_> {
        Writer { now: chromium_timestamp((self.clock)()), guid: self.guids.as_ref(), untitled: &self.untitled_folder }
    }

    fn candidates(&self) -> Vec<PathBuf> {
        self.profile_directories.iter().map(|directory| directory.join("Bookmarks")).collect()
    }

    /// The newest `Bookmarks` file of the profile's folders.
    fn existing_file(&self) -> Option<PathBuf> {
        self.candidates()
            .into_iter()
            .filter(|file| f::exists(file))
            .map(|file| (f::modification_date(&file).unwrap_or(f64::MIN), file))
            .reduce(|newest, next| if next.0 > newest.0 { next } else { newest })
            .map(|(_, file)| file)
    }

    /// The exact file the bar reads. A failed read can be retried on the next edit.
    pub fn bookmark_bar_contents(&self) -> Option<Vec<u8>> {
        let _guard = self.guard();
        f::contents(&self.existing_file()?)
    }

    fn load_present(&self, writer: &Writer) -> Option<Node> {
        let file = self.existing_file()?;
        let document = f::parse_json(&f::contents(&file)?)?.as_object()?.clone();
        Some(writer.with_permanent_roots(document))
    }

    fn load(&self, writer: &Writer) -> Node {
        self.load_present(writer).unwrap_or_else(|| writer.empty_document())
    }

    fn save(&self, writer: &Writer, document: Node) -> bool {
        let Some(file) = self.existing_file().or_else(|| self.candidates().into_iter().next()) else { return false };
        let mut document = writer.with_permanent_roots(document);
        update_checksums(&mut document);
        let Some(directory) = file.parent() else { return false };
        if std::fs::create_dir_all(directory).is_err() {
            return false;
        }
        write_atomically(&file, pretty::write(&Value::Object(document)).as_bytes())
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds another browser's bookmarks in a folder of `folder_title`, leaving out addresses already kept.
    /// Returns how many bookmarks came in.
    pub fn import(&self, items: &[CoreBookmarkImportItem], folder_title: &str) -> u32 {
        self.import_placed(items, folder_title, false)
    }

    /// As [`Self::import`], but onto the bar itself while the bar holds nothing: a first import keeps the other
    /// browser's bookmarks where they were there. A bar with bookmarks of its own takes them in the folder, apart
    /// from what it has.
    pub fn import_from_browser(&self, items: &[CoreBookmarkImportItem], folder_title: &str) -> u32 {
        self.import_placed(items, folder_title, true)
    }

    fn import_placed(&self, items: &[CoreBookmarkImportItem], folder_title: &str, onto_empty_bar: bool) -> u32 {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let mut existing = url_keys(&document, None);
        let mut next = next_id(&document);
        let mut count = 0;
        let mut nodes = import_nodes(&writer, items, &mut existing, &mut next, &mut count);
        if count == 0 || nodes.is_empty() {
            return 0;
        }
        if !(onto_empty_bar && bar_is_empty(&document)) {
            nodes = vec![writer.folder_node(folder_title, nodes, next.to_string())];
        }
        writer.append_to_bar(&mut document, nodes);
        let _ = self.save(&writer, document);
        count
    }
}

/// Whether the bar holds no bookmark and no folder.
fn bar_is_empty(document: &Node) -> bool {
    document
        .get("roots")
        .and_then(Value::as_object)
        .and_then(|roots| roots.get("bookmark_bar"))
        .and_then(Value::as_object)
        .is_none_or(|bar| children(bar).is_empty())
}

fn import_nodes(
    writer: &Writer,
    items: &[CoreBookmarkImportItem],
    existing: &mut std::collections::HashSet<String>,
    next: &mut i64,
    count: &mut u32,
) -> Vec<Node> {
    items
        .iter()
        .filter_map(|item| {
            if let Some(url) = &item.url_string {
                if !existing.insert(key(url)) {
                    return None;
                }
                *count += 1;
                let id = take_id(next);
                return Some(writer.url_node(&item.title, url, id));
            }
            let children = import_nodes(writer, &item.children, existing, next, count);
            if children.is_empty() {
                return None;
            }
            let id = take_id(next);
            Some(writer.folder_node(&item.title, children, id))
        })
        .collect()
}

fn take_id(next: &mut i64) -> String {
    let id = next.to_string();
    *next += 1;
    id
}

fn write_atomically(file: &Path, bytes: &[u8]) -> bool {
    let temporary = file.with_file_name(format!(
        ".{}.{}",
        file.file_name().map_or("Bookmarks".into(), |name| name.to_string_lossy()),
        crate::sync::uuid::random()
    ));
    if std::fs::write(&temporary, bytes).is_err() {
        return false;
    }
    if std::fs::rename(&temporary, file).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    true
}

#[uniffi::export]
impl CoreBookmarkStore {
    /// The bookmarks of the profile kept in the newest of these folders. `untitled_folder` names a folder
    /// given no title.
    #[uniffi::constructor]
    pub fn new(profile_directories: Vec<String>, untitled_folder: String) -> Arc<Self> {
        Arc::new(Self::with(
            profile_directories.into_iter().map(PathBuf::from).collect(),
            untitled_folder,
            Box::new(|| SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |duration| duration.as_secs_f64())),
            Box::new(|| f::lowercased(&crate::sync::uuid::random())),
        ))
    }

    /// The bar's bookmarks and folders.
    pub fn bookmark_bar_items(&self) -> Vec<CoreBookmarkItem> {
        let _guard = self.guard();
        let writer = self.writer();
        let Some(document) = self.load_present(&writer) else { return Vec::new() };
        bar_items(&document).unwrap_or_default()
    }

    pub fn contains_bookmark(&self, url_string: String) -> bool {
        let _guard = self.guard();
        let writer = self.writer();
        self.load_present(&writer).is_some_and(|document| url_keys(&document, None).contains(&key(&url_string)))
    }

    /// Adds a bookmark at the end of the bar, unless one keeps the address already.
    pub fn add_bookmark(&self, title: String, url_string: String) -> bool {
        if f::trim(&url_string).is_empty() {
            return false;
        }
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        if url_keys(&document, None).contains(&key(&url_string)) {
            return false;
        }
        let node = writer.url_node(&title, &url_string, next_id(&document).to_string());
        writer.append_to_bar(&mut document, vec![node]);
        self.save(&writer, document)
    }

    /// Removes every bookmark of the address.
    pub fn remove_bookmark(&self, url_string: String) -> bool {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let target = key(&url_string);
        if !writer.mutate_roots(&mut document, |list| writer.remove_matching(list, &target)) {
            return false;
        }
        self.save(&writer, document)
    }

    pub fn delete_bookmark(&self, id: String) -> bool {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        if !writer.mutate_roots(&mut document, |list| writer.remove(list, &id).is_some()) {
            return false;
        }
        self.save(&writer, document)
    }

    pub fn rename_bookmark(&self, id: String, title: String) -> bool {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        if !writer.mutate_roots(&mut document, |list| writer.rename(list, &id, &title)) {
            return false;
        }
        self.save(&writer, document)
    }

    /// Gives a bookmark another address, unless another bookmark keeps it.
    pub fn update_bookmark_address(&self, id: String, url_string: String) -> bool {
        let trimmed = f::trim(&url_string).to_owned();
        if trimmed.is_empty() {
            return false;
        }
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        if url_keys(&document, Some(&id)).contains(&key(&trimmed)) {
            return false;
        }
        if !writer.mutate_roots(&mut document, |list| writer.readdress(list, &id, &trimmed)) {
            return false;
        }
        self.save(&writer, document)
    }

    /// Moves a bar node to the end of a folder, or of the bar when `to_folder_id` is `None`. A folder never
    /// moves into itself.
    pub fn move_bookmark(&self, id: String, to_folder_id: Option<String>) -> bool {
        if to_folder_id.as_deref() == Some(id.as_str()) {
            return false;
        }
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let moved = writer.mutate_bar(&mut document, |list| {
            let Some(node) = writer.remove(list, &id) else { return false };
            if let Some(folder) = &to_folder_id
                && contains_id(&node, folder)
            {
                return false;
            }
            writer.append(node, to_folder_id.as_deref(), list)
        });
        moved && self.save(&writer, document)
    }

    /// Moves a bar node to `index` among a folder's children as they are before the move.
    pub fn move_bookmark_to(&self, id: String, to_folder_id: Option<String>, index: i64) -> bool {
        if to_folder_id.as_deref() == Some(id.as_str()) {
            return false;
        }
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let moved = writer.mutate_bar(&mut document, |list| {
            let Some((parent, source_index)) = location(list, &id, None) else { return false };
            let Some(node) = writer.remove(list, &id) else { return false };
            if let Some(folder) = &to_folder_id
                && contains_id(&node, folder)
            {
                return false;
            }
            // The node leaves its old place first, which shifts later siblings down.
            let target = if parent == to_folder_id && (source_index as i64) < index { index - 1 } else { index };
            writer.insert(node, to_folder_id.as_deref(), Some(target), list)
        });
        moved && self.save(&writer, document)
    }

    /// Adds a bookmark at `index` of a folder, or at its end; duplicates stay, as a drop or paste asks for
    /// this exact place. Returns the new bookmark's ID.
    pub fn insert_bookmark(
        &self,
        title: String,
        url_string: String,
        to_folder_id: Option<String>,
        index: Option<i64>,
    ) -> Option<String> {
        if f::trim(&url_string).is_empty() {
            return None;
        }
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let id = next_id(&document).to_string();
        let node = writer.url_node(&title, &url_string, id.clone());
        let inserted =
            writer.mutate_bar(&mut document, |list| writer.insert(node, to_folder_id.as_deref(), index, list));
        (inserted && self.save(&writer, document)).then_some(id)
    }

    /// Adds an empty folder at `index` of a folder, or at its end. Returns its ID.
    pub fn insert_folder(&self, title: String, to_folder_id: Option<String>, index: Option<i64>) -> Option<String> {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let id = next_id(&document).to_string();
        let node = writer.folder_node(&title, Vec::new(), id.clone());
        let inserted =
            writer.mutate_bar(&mut document, |list| writer.insert(node, to_folder_id.as_deref(), index, list));
        (inserted && self.save(&writer, document)).then_some(id)
    }

    /// Adds an empty folder at the end of the bar. Returns its ID.
    pub fn create_folder(&self, title: String) -> Option<String> {
        let _guard = self.guard();
        let writer = self.writer();
        let mut document = self.load(&writer);
        let id = next_id(&document).to_string();
        let folder = writer.folder_node(&title, Vec::new(), id.clone());
        writer.append_to_bar(&mut document, vec![folder]);
        self.save(&writer, document).then_some(id)
    }

    /// Adds another browser's bookmarks in a folder of `folder_title`. Returns how many came in.
    pub fn import_items(&self, items: Vec<CoreBookmarkImportItem>, folder_title: String) -> u32 {
        self.import(&items, &folder_title)
    }

    /// Adds another browser's bookmarks as they were there, onto the bar itself, while the bar holds nothing; a bar
    /// with bookmarks of its own takes them in a folder of `folder_title`. Returns how many came in.
    pub fn import_browser_items(&self, items: Vec<CoreBookmarkImportItem>, folder_title: String) -> u32 {
        self.import_from_browser(&items, &folder_title)
    }
}

fn bar_items(document: &Node) -> Option<Vec<CoreBookmarkItem>> {
    let list = document.get("roots")?.get("bookmark_bar")?.get("children")?.as_array()?;
    let list = list.iter().map(Value::as_object).collect::<Option<Vec<_>>>()?;
    Some(list.into_iter().filter_map(item).collect())
}

/// A bar's bookmarks for one text after another, as [`bookmarks_matching`] finds them: a title or an address is
/// folded when a search first reaches it, then kept.
#[derive(Default)]
pub struct BookmarkSearch {
    entries: Vec<SearchedBookmark>,
}

struct SearchedBookmark {
    item: CoreBookmarkItem,
    title: std::cell::OnceCell<String>,
    address: std::cell::OnceCell<String>,
}

impl BookmarkSearch {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let document = f::parse_json(bytes)?;
        Some(Self::new(bar_items(document.as_object()?)?))
    }

    fn new(items: Vec<CoreBookmarkItem>) -> Self {
        fn flatten(items: Vec<CoreBookmarkItem>, entries: &mut Vec<SearchedBookmark>) {
            for item in items {
                if item.is_folder {
                    flatten(item.children, entries);
                } else {
                    entries.push(SearchedBookmark { item, title: Default::default(), address: Default::default() });
                }
            }
        }
        let mut entries = Vec::new();
        flatten(items, &mut entries);
        Self { entries }
    }

    pub fn matching(&self, query: &str, maximum: usize) -> Vec<&CoreBookmarkItem> {
        let query = normalized_text(query);
        if query.is_empty() {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter(|entry| {
                entry.title.get_or_init(|| normalized_text(&entry.item.title)).contains(&query)
                    || entry.item.url_string.as_deref().is_some_and(|url| {
                        entry.address.get_or_init(|| normalized_text(url)).contains(&query)
                    })
            })
            .take(maximum)
            .map(|entry| &entry.item)
            .collect()
    }
}

/// The bookmarks among `items` and in their folders whose title or address holds `query`, in the bar's order, at
/// most `maximum`: what the command bar lists for typed text.
#[uniffi::export(name = "core_bookmarks_matching")]
pub fn bookmarks_matching(items: Vec<CoreBookmarkItem>, query: String, maximum: u32) -> Vec<CoreBookmarkItem> {
    fn collect(items: Vec<CoreBookmarkItem>, query: &str, maximum: usize, found: &mut Vec<CoreBookmarkItem>) {
        for item in items {
            if found.len() >= maximum {
                return;
            }
            if item.is_folder {
                collect(item.children, query, maximum, found);
            } else if normalized_text(&item.title).contains(query)
                || item.url_string.as_deref().is_some_and(|url| normalized_text(url).contains(query))
            {
                found.push(item);
            }
        }
    }
    let query = normalized_text(&query);
    let mut found = Vec::new();
    if !query.is_empty() {
        collect(items, &query, maximum as usize, &mut found);
    }
    found
}

#[uniffi::export(name = "core_bookmark_normalized_url")]
pub fn bookmark_normalized_url(url: String) -> String {
    normalized_url(&url)
}

#[uniffi::export(name = "core_bookmark_normalized_text")]
pub fn bookmark_normalized_text(text: String) -> String {
    normalized_text(&text)
}

/// Where a dragged bookmark lands: between two items of a folder (`None` for the bar), or inside a folder.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBookmarkDrop {
    Between { folder_id: Option<String>, index: i64 },
    Into { folder_id: String },
}

/// An item on screen with its edges along the drag's axis.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreBookmarkSpan {
    pub id: String,
    pub is_folder: bool,
    pub start: f64,
    pub end: f64,
}

/// The drop at `position` over `spans`, the items of `folder_id` from its `base_index`th on: the middle half of a
/// folder means inside it, anything else before or after the item under it, and past the last item after it.
#[uniffi::export(name = "core_bookmark_drop")]
pub fn bookmark_drop(
    position: f64,
    spans: Vec<CoreBookmarkSpan>,
    folder_id: Option<String>,
    base_index: i64,
) -> CoreBookmarkDrop {
    for (offset, span) in spans.iter().enumerate() {
        if position >= span.end {
            continue;
        }
        let width = span.end - span.start;
        if span.is_folder && position > span.start + width / 4. && position < span.end - width / 4. {
            return CoreBookmarkDrop::Into { folder_id: span.id.clone() };
        }
        let after = position >= span.start + width / 2.;
        return CoreBookmarkDrop::Between { folder_id, index: base_index + offset as i64 + i64::from(after) };
    }
    CoreBookmarkDrop::Between { folder_id, index: base_index + spans.len() as i64 }
}

#[cfg(test)]
mod import_tests {
    use super::*;

    fn store(name: &str) -> (Arc<CoreBookmarkStore>, PathBuf) {
        let directory = std::env::temp_dir().join(format!("openarc-bookmark-import-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&directory).ok();
        let store = CoreBookmarkStore::new(vec![directory.to_string_lossy().into_owned()], "Untitled".to_owned());
        (store, directory)
    }

    fn bookmark(title: &str, url: &str) -> CoreBookmarkImportItem {
        CoreBookmarkImportItem { title: title.to_owned(), url_string: Some(url.to_owned()), children: Vec::new() }
    }

    fn titles(items: &[CoreBookmarkItem]) -> Vec<String> {
        items.iter().map(|item| item.title.clone()).collect()
    }

    #[test]
    fn a_browsers_bookmarks_land_on_an_empty_bar_as_they_were() {
        let (store, directory) = store("empty");
        let work = CoreBookmarkImportItem {
            title: "Work".to_owned(),
            url_string: None,
            children: vec![bookmark("Docs", "https://docs.example.com")],
        };
        let items = vec![bookmark("News", "https://news.example.com"), work];
        assert_eq!(store.import_browser_items(items, "Imported from Chrome".to_owned()), 2);
        let bar = store.bookmark_bar_items();
        assert_eq!(titles(&bar), ["News", "Work"]);
        assert_eq!(titles(&bar[1].children), ["Docs"]);
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn a_bar_with_bookmarks_takes_a_browsers_in_a_folder() {
        let (store, directory) = store("kept");
        assert!(store.add_bookmark("Mine".to_owned(), "https://mine.example.com".to_owned()));
        let items = vec![bookmark("News", "https://news.example.com"), bookmark("Mine", "https://mine.example.com")];
        // The address kept already stays out.
        assert_eq!(store.import_browser_items(items, "Imported from Chrome".to_owned()), 1);
        let bar = store.bookmark_bar_items();
        assert_eq!(titles(&bar), ["Mine", "Imported from Chrome"]);
        assert_eq!(titles(&bar[1].children), ["News"]);
        std::fs::remove_dir_all(directory).ok();
    }

    #[test]
    fn a_bookmarks_file_from_elsewhere_keeps_its_folder_on_an_empty_bar() {
        let (store, directory) = store("file");
        let items = vec![bookmark("News", "https://news.example.com")];
        assert_eq!(store.import_items(items, "Imported Bookmarks".to_owned()), 1);
        assert_eq!(titles(&store.bookmark_bar_items()), ["Imported Bookmarks"]);
        std::fs::remove_dir_all(directory).ok();
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    #[test]
    fn a_folders_middle_takes_the_bookmark_in_and_its_edges_put_it_beside() {
        let span = |id: &str, folder: bool, start: f64| CoreBookmarkSpan {
            id: id.to_owned(),
            is_folder: folder,
            start,
            end: start + 100.,
        };
        let spans = vec![span("a", false, 0.), span("f", true, 100.)];
        let between = |index| CoreBookmarkDrop::Between { folder_id: Some("bar".to_owned()), index };
        let at = |position| bookmark_drop(position, spans.clone(), Some("bar".to_owned()), 2);
        assert_eq!(at(10.), between(2));
        assert_eq!(at(60.), between(3));
        assert_eq!(at(110.), between(3));
        assert_eq!(at(150.), CoreBookmarkDrop::Into { folder_id: "f".to_owned() });
        assert_eq!(at(190.), between(4));
        assert_eq!(at(400.), between(4));
    }
}

#[cfg(test)]
mod matching_tests {
    use super::*;

    fn bookmark(title: &str, url: &str) -> CoreBookmarkItem {
        CoreBookmarkItem {
            id: title.to_owned(),
            is_folder: false,
            title: title.to_owned(),
            url_string: Some(url.to_owned()),
            children: Vec::new(),
        }
    }

    #[test]
    fn bookmarks_match_by_title_or_address_in_folders_too() {
        let folder = CoreBookmarkItem {
            id: "folder".to_owned(),
            is_folder: true,
            title: "Café".to_owned(),
            url_string: None,
            children: vec![bookmark("Résumé tips", "https://example.com/cv"), bookmark("Docs", "https://docs.rs")],
        };
        let items = vec![bookmark("News", "https://news.example.com"), folder];
        let titles = |query: &str, maximum| {
            bookmarks_matching(items.clone(), query.to_owned(), maximum)
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(titles("resume", 9), ["Résumé tips"]);
        assert_eq!(titles("EXAMPLE", 9), ["News", "Résumé tips"]);
        assert_eq!(titles("example", 1), ["News"]);
        assert!(titles("café", 9).is_empty(), "folders are not listed");
        assert!(titles("  ", 9).is_empty());
        // The kept search answers every text as a fresh one does, whichever came before it.
        let kept = BookmarkSearch::new(items.clone());
        for query in ["example", "e", "ex", "resume", "EXAMPLE", "docs", "café", "  ", "none", "example"] {
            for maximum in [0, 1, 9] {
                let found: Vec<_> = kept.matching(query, maximum).into_iter().cloned().collect();
                assert_eq!(found, bookmarks_matching(items.clone(), query.to_owned(), maximum as u32), "{query}");
            }
        }
    }
}
