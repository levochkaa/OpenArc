//! WebKit browsers that keep their Spaces in plain JSON: Yab, Vane and Search. Their cookies and passwords stay
//! with them. Dates in their JSON are seconds since 2001, as Swift's `JSONEncoder` writes them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::foundation::{self as f};
use super::sidebar::*;
use super::*;

/// Seconds from 1970 to 2001, where Swift's dates count from.
const REFERENCE_DATE_OFFSET: f64 = 978_307_200.0;

pub const YAB_FIRST_SPACE_ID: &str = "00000000-0000-0000-0000-000000000001";
pub const YAB_SHARED_PINS_ID: &str = "00000000-0000-0000-0000-000000000A11";
pub const SEARCH_PERSONAL_PROFILE_ID: &str = "00000000-0000-0000-0000-0000000000A1";
const VANE_FIRST_PROFILE_ID: &str = "00000000-0000-0000-0000-000056616E65";

pub fn sidebar(source: CoreImportSource, directory: &Path) -> SidebarResult {
    match source {
        CoreImportSource::Yab => yab_sidebar(directory),
        CoreImportSource::Vane => vane_sidebar(directory),
        CoreImportSource::Search => search_sidebar(directory),
        _ => Err(CoreSidebarImportError::Missing),
    }
}

// MARK: - Files

fn json(path: &Path) -> Option<Value> {
    f::contents(path).as_deref().and_then(f::parse_json)
}

/// Files named `<prefix><part><suffix>`, keyed by the part between, which is empty for the first profile and
/// `-<id>` for others.
fn files(directory: &Path, prefix: &str, suffix: &str) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = f::names(directory)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.starts_with(prefix) && name.ends_with(suffix))
        .map(|name| {
            let start = prefix.len();
            let end = name.len().saturating_sub(suffix.len()).max(start);
            (name.get(start..end).unwrap_or_default().to_owned(), directory.join(&name))
        })
        .filter(|(part, _)| part.is_empty() || part.starts_with('-'))
        .collect();
    found.sort_by(|left, right| crate::sync::text::order(&left.0, &right.0));
    found
}

fn bookmark_tree(items: &[Value], depth: usize) -> Vec<CoreBookmarkImportItem> {
    if depth >= 32 {
        return Vec::new();
    }
    items
        .iter()
        .filter_map(|value| {
            let item = value.as_object()?;
            let title = f::string(item.get("title")).unwrap_or_default().to_owned();
            if let Some(url) = string(item.get("url")) {
                return Some(CoreBookmarkImportItem { title, url_string: Some(url), children: Vec::new() });
            }
            let children = f::array(item.get("children"))?;
            Some(CoreBookmarkImportItem { title, url_string: None, children: bookmark_tree(children, depth + 1) })
        })
        .collect()
}

/// A symbol name for a folder; an emoji folder keeps the default icon.
fn folder_symbol(value: Option<&Value>) -> Option<String> {
    string(value).filter(|symbol| f::is_ascii(symbol))
}

/// The first string of these, as `string(a) ?? b as? String` picks it.
fn first_of(trimmed: Option<&Value>, plain: Option<&Value>) -> Option<Value> {
    match string(trimmed) {
        Some(value) => Some(Value::String(value)),
        None => plain.filter(|value| value.is_string()).cloned(),
    }
}

// MARK: - Bookmarks and history

/// Bookmarks of every profile; several profiles each keep a folder of their name.
pub fn bookmark_items(source: CoreImportSource, directory: &Path) -> Option<Vec<CoreBookmarkImportItem>> {
    let lists: Vec<(Option<String>, Vec<CoreBookmarkImportItem>)> = match source {
        CoreImportSource::Yab => {
            let tree = json(&directory.join("bookmarks.json"))?;
            return Some(bookmark_tree(tree.as_array()?, 0));
        }
        CoreImportSource::Search => {
            let names = search_profile_names(directory);
            files(directory, "bookmarks", ".json")
                .into_iter()
                .filter_map(|(suffix, path)| {
                    let tree = json(&path)?;
                    let tree = tree.as_array()?;
                    let profile = if suffix.is_empty() {
                        SEARCH_PERSONAL_PROFILE_ID.to_owned()
                    } else {
                        f::uppercased(&suffix[1..])
                    };
                    let name = names.get(&profile).cloned().or_else(|| (!suffix.is_empty()).then(|| profile.clone()));
                    Some((name, bookmark_tree(tree, 0)))
                })
                .collect()
        }
        CoreImportSource::Vane => {
            let names = vane_profile_names(directory);
            files(directory, "vane", ".db")
                .into_iter()
                .filter_map(|(suffix, path)| {
                    let items = vane_bookmarks(&path)?;
                    let name =
                        names.get(&suffix).cloned().or_else(|| (!suffix.is_empty()).then(|| suffix[1..].to_owned()));
                    Some((name, items))
                })
                .collect()
        }
        _ => return None,
    };
    if lists.is_empty() {
        return None;
    }
    let found: Vec<_> = lists.into_iter().filter(|(_, items)| !items.is_empty()).collect();
    if found.len() <= 1 {
        return Some(found.into_iter().next().map(|(_, items)| items).unwrap_or_default());
    }
    Some(
        found
            .into_iter()
            .map(|(profile, items)| CoreBookmarkImportItem {
                title: profile.unwrap_or_else(|| source.browser_name().to_owned()),
                url_string: None,
                children: items,
            })
            .collect(),
    )
}

/// Every profile's history, one entry per page, newest first.
pub fn history(source: CoreImportSource, directory: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    let mut documents = Vec::new();
    match source {
        CoreImportSource::Search | CoreImportSource::Yab => {
            for (_, path) in files(directory, "history", ".json") {
                let Some(list) = json(&path) else { continue };
                for visit in f::list(Some(&list)).iter().filter_map(Value::as_object) {
                    let Some(page) = f::string(visit.get("url")).filter(|page| !page.is_empty()) else { continue };
                    documents.push(CoreSearchDocument {
                        title: f::string(visit.get("title")).unwrap_or_default().to_owned(),
                        url_string: page.to_owned(),
                        visit_count: f::int(visit.get("count")).unwrap_or(1),
                        typed_count: f::int(visit.get("typed")).unwrap_or(0),
                        last_visit: f::double(visit.get("last")).map_or(0.0, |last| last + REFERENCE_DATE_OFFSET),
                    });
                }
            }
        }
        CoreImportSource::Vane => {
            for (_, path) in files(directory, "vane", ".db") {
                documents.extend(vane_history(&path, limit));
            }
        }
        _ => return Vec::new(),
    }
    let mut merged = merged(documents);
    merged.truncate(limit.max(0) as usize);
    merged
}

/// One entry per page: visits add up and the newest visit's title stays.
fn merged(documents: Vec<CoreSearchDocument>) -> Vec<CoreSearchDocument> {
    let mut by_url: HashMap<String, CoreSearchDocument> = HashMap::new();
    for document in documents {
        let Some(existing) = by_url.get_mut(&document.url_string) else {
            by_url.insert(document.url_string.clone(), document);
            continue;
        };
        if document.last_visit > existing.last_visit && !document.title.is_empty() {
            existing.title = document.title;
        }
        existing.visit_count += document.visit_count;
        existing.typed_count += document.typed_count;
        existing.last_visit = existing.last_visit.max(document.last_visit);
    }
    let mut values: Vec<CoreSearchDocument> = by_url.into_values().collect();
    values.sort_by(|left, right| {
        right
            .last_visit
            .partial_cmp(&left.last_visit)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| crate::sync::text::order(&left.url_string, &right.url_string))
    });
    values
}

// MARK: - Yab

/// Yab's `spaces.json` and each Space's session: the first Space's tabs are in `session.json`, every other
/// Space's in `session-<ID>.json`, pins shown in every Space in the `…0A11` one. Pin squares come over as
/// Favorites; kept rows as pinned tabs, in folders their tabs name.
pub fn yab_sidebar(directory: &Path) -> SidebarResult {
    let spaces_path = directory.join("spaces.json");
    if !f::exists(&spaces_path) {
        return Err(CoreSidebarImportError::Missing);
    }
    let space_list = json(&spaces_path).ok_or(CoreSidebarImportError::Unreadable)?;
    let space_list = space_list.as_array().ok_or(CoreSidebarImportError::Unreadable)?;
    let tabs = |id: &str| -> Vec<Map<String, Value>> {
        let mut names = vec![
            format!("session-{id}.json"),
            format!("session-{}.json", f::uppercased(id)),
            format!("session-{}.json", f::lowercased(id)),
        ];
        if f::uppercased(id) == YAB_FIRST_SPACE_ID {
            names.insert(0, "session.json".to_owned());
        }
        for name in names {
            let shape = json(&directory.join(name));
            let tabs: Vec<Map<String, Value>> = f::list(f::object(shape.as_ref()).and_then(|shape| shape.get("tabs")))
                .iter()
                .filter_map(|tab| tab.as_object().cloned())
                .collect();
            if !tabs.is_empty() {
                return tabs;
            }
        }
        Vec::new()
    };
    let mut favorites: Vec<CoreImportedSidebarNode> = tabs(YAB_SHARED_PINS_ID).iter().filter_map(yab_tab).collect();
    let spaces = space_list
        .iter()
        .filter_map(Value::as_object)
        .map(|space| {
            let mut tree = SidebarTree::default();
            for tab in string(space.get("id")).map(|id| tabs(&id)).unwrap_or_default() {
                let Some(node) = yab_tab(&tab) else { continue };
                if tab.get("pin").is_some_and(Value::is_string) {
                    favorites.push(node);
                } else if f::boolean(tab.get("kept")) == Some(true) {
                    tree.add(node, &yab_folder_path(&tab));
                }
            }
            let paint = f::object(space.get("paint"));
            let colors = match f::array(paint.and_then(|paint| paint.get("colors"))) {
                Some(colors) => colors.clone(),
                None => paint.and_then(|paint| paint.get("color")).cloned().into_iter().collect(),
            };
            CoreImportedSpace {
                title: string(space.get("name")),
                icon: icon(space.get("icon")),
                pinned: tree.nodes(),
                theme: hex_theme(&colors, None, None),
                profile_directory: None,
            }
        })
        .collect();
    Ok(CoreImportedSidebar { spaces, favorites, profile_names: HashMap::new() })
}

/// A pinned or kept tab returns to the page it was kept at.
fn yab_tab(tab: &Map<String, Value>) -> Option<CoreImportedSidebarNode> {
    super::sidebar::tab(
        first_of(tab.get("home"), tab.get("url")).as_ref(),
        tab.get("name"),
        first_of(tab.get("homeTitle"), tab.get("title")).as_ref(),
    )
}

/// `folderPath` lists the folders above the tab's own `folder`, from the top.
fn yab_folder_path(tab: &Map<String, Value>) -> Vec<PathFolder> {
    let Some(folder) = identifier(tab.get("folder")) else { return Vec::new() };
    let mut path: Vec<PathFolder> = f::list(tab.get("folderPath"))
        .iter()
        .filter_map(|step| {
            let step = step.as_object()?;
            Some(PathFolder {
                id: identifier(step.get("id"))?,
                title: string(step.get("name")),
                icon: folder_symbol(step.get("mark")),
            })
        })
        .collect();
    path.push(PathFolder {
        id: folder,
        title: string(tab.get("folderName")),
        icon: folder_symbol(tab.get("folderMark")),
    });
    path
}

// MARK: - Search

/// Lists keyed by upper-case identifier; keys that differ only in case keep the last in key order.
fn uppercased_keys(value: Option<&Value>) -> HashMap<String, Vec<Map<String, Value>>> {
    let mut result = HashMap::new();
    let Some(object) = f::object(value) else { return result };
    let mut entries: Vec<(&String, &Value)> = object.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(right.0));
    for (key, list) in entries {
        result.insert(
            f::uppercased(key),
            f::list(Some(list)).iter().filter_map(|item| item.as_object().cloned()).collect(),
        );
    }
    result
}

/// Search's `spaces.json`, `pins.json` and `pin-folders.json`. Listed pins are pinned rows, in folders; pin
/// squares and the pins every Space shares come over as Favorites.
pub fn search_sidebar(directory: &Path) -> SidebarResult {
    let spaces_path = directory.join("spaces.json");
    if !f::exists(&spaces_path) {
        return Err(CoreSidebarImportError::Missing);
    }
    let space_list = json(&spaces_path).ok_or(CoreSidebarImportError::Unreadable)?;
    let space_list = space_list.as_array().ok_or(CoreSidebarImportError::Unreadable)?;
    let pins = uppercased_keys(json(&directory.join("pins.json")).as_ref());
    let folder_lists = uppercased_keys(json(&directory.join("pin-folders.json")).as_ref());

    // Personal's shared pins, then other profiles'.
    let mut shared_keys: Vec<&String> = pins.keys().filter(|key| key.starts_with("SHARED")).collect();
    shared_keys.sort_by(|left, right| crate::sync::text::order(left, right));
    let mut favorites: Vec<CoreImportedSidebarNode> =
        shared_keys.iter().flat_map(|key| pins[*key].iter()).filter_map(search_pin).collect();
    let spaces = space_list
        .iter()
        .filter_map(Value::as_object)
        .map(|space| {
            let id = identifier(space.get("id")).unwrap_or_default();
            let folders: Vec<&Map<String, Value>> = folder_lists
                .get(&id)
                .map(|folders| folders.iter().filter(|folder| !folder.contains_key("feed")).collect())
                .unwrap_or_default();
            let mut by_id: HashMap<String, &Map<String, Value>> = HashMap::new();
            for folder in &folders {
                if let Some(folder_id) = identifier(folder.get("id")) {
                    by_id.insert(folder_id, folder);
                }
            }
            let path = |id: Option<String>| {
                folder_path(id, 8, |id| {
                    let folder = by_id.get(id)?;
                    Some((
                        PathFolder { id: id.to_owned(), title: string(folder.get("name")), icon: None },
                        identifier(folder.get("parent")),
                    ))
                })
            };
            // Folders come before pins at each level.
            let mut tree = SidebarTree::default();
            for folder in &folders {
                tree.add_folders(&path(identifier(folder.get("id"))));
            }
            for pin in pins.get(&id).into_iter().flatten() {
                let Some(node) = search_pin(pin) else { continue };
                if f::boolean(pin.get("listed")) == Some(true) {
                    tree.add(node, &path(identifier(pin.get("folder"))));
                } else {
                    favorites.push(node);
                }
            }
            let gradient = f::object(space.get("gradient"));
            CoreImportedSpace {
                title: string(space.get("name")),
                icon: icon(space.get("icon")),
                pinned: tree.nodes(),
                theme: hex_theme(f::list(gradient.and_then(|gradient| gradient.get("colours"))), None, None),
                profile_directory: None,
            }
        })
        .collect();
    Ok(CoreImportedSidebar { spaces, favorites, profile_names: HashMap::new() })
}

/// Profile names by upper-case id, from `profiles.json`.
pub fn search_profile_names(directory: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let list = json(&directory.join("profiles.json"));
    for profile in f::list(list.as_ref()).iter().filter_map(Value::as_object) {
        if let (Some(id), Some(name)) = (identifier(profile.get("id")), string(profile.get("name"))) {
            names.insert(id, name);
        }
    }
    names
}

fn search_pin(pin: &Map<String, Value>) -> Option<CoreImportedSidebarNode> {
    super::sidebar::tab(pin.get("home"), pin.get("name"), pin.get("title"))
}

// MARK: - Vane

/// Vane keeps a set of files per profile: `spaces<sfx>.json` and `vane<sfx>.db`, where `<sfx>` is empty for
/// the first profile and `-<id>` for others. Favorites and the folders of pinned rows live in its preferences.
pub fn vane_sidebar(directory: &Path) -> SidebarResult {
    // The system keeps other apps' containers from a reader it has not let in: the folder is there, but
    // listing it fails.
    if f::names(directory).is_none() {
        return Err(if f::exists(directory) {
            CoreSidebarImportError::Unreadable
        } else {
            CoreSidebarImportError::Missing
        });
    }
    let space_files = files(directory, "spaces", ".json");
    if space_files.is_empty() {
        return Err(CoreSidebarImportError::Missing);
    }
    let preferences = vane_preferences(directory);
    let mut favorites = Vec::new();
    let mut spaces = Vec::new();
    let mut read_any = false;
    for (suffix, path) in space_files {
        let Some(list) = json(&path) else { continue };
        let Some(list) = list.as_array() else { continue };
        read_any = true;
        favorites.extend(
            f::list(preferences.get(&format!("pinnedTabs{suffix}")))
                .iter()
                .filter_map(|url| super::sidebar::tab(Some(url), None, None)),
        );
        for space in list.iter().filter_map(Value::as_object) {
            favorites.extend(
                f::list(space.get("pinnedURLs")).iter().filter_map(|url| super::sidebar::tab(Some(url), None, None)),
            );
            let id = identifier(space.get("id")).unwrap_or_default();
            let colors = match f::array(space.get("colors")) {
                Some(colors) => colors.clone(),
                None => space.get("colorHex").cloned().into_iter().collect(),
            };
            spaces.push(CoreImportedSpace {
                title: string(space.get("name")),
                icon: icon(space.get("icon")),
                pinned: vane_pinned(space, preferences.get(&format!("pinShape.{id}{suffix}"))),
                theme: hex_theme(&colors, None, None),
                profile_directory: None,
            });
        }
    }
    if !read_any {
        return Err(CoreSidebarImportError::Unreadable);
    }
    Ok(CoreImportedSidebar { spaces, favorites, profile_names: HashMap::new() })
}

/// Profile names by file suffix: empty for the first profile, `-<lower-case id>` for others.
pub fn vane_profile_names(directory: &Path) -> HashMap<String, String> {
    let disk = json(&directory.join("profiles.json"));
    let mut names = HashMap::new();
    for profile in
        f::list(f::object(disk.as_ref()).and_then(|disk| disk.get("profiles"))).iter().filter_map(Value::as_object)
    {
        let (Some(id), Some(name)) = (identifier(profile.get("id")), string(profile.get("name"))) else { continue };
        let key = if id == VANE_FIRST_PROFILE_ID { String::new() } else { format!("-{}", f::lowercased(&id)) };
        names.insert(key, name);
    }
    names
}

/// A Space's pinned rows: its layout when it has one, else the folder shape from preferences, else its plain
/// list of pages.
fn vane_pinned(space: &Map<String, Value>, shape: Option<&Value>) -> Vec<CoreImportedSidebarNode> {
    if let Some(layout) = f::object(space.get("layout"))
        && let Some(pins) = f::object(layout.get("pins"))
        && !f::list(pins.get("entries")).is_empty()
    {
        let mut pages: HashMap<String, Option<CoreImportedSidebarNode>> = HashMap::new();
        for page in f::list(layout.get("tabs")).iter().filter_map(Value::as_object) {
            let Some(id) = identifier(page.get("id")) else { continue };
            pages.insert(
                id,
                super::sidebar::tab(
                    first_of(page.get("home"), page.get("url")).as_ref(),
                    page.get("customName"),
                    page.get("title"),
                ),
            );
        }
        return vane_pins(pins, &|reference| {
            identifier(Some(&Value::String(reference.to_owned()))).and_then(|id| pages.get(&id).cloned().flatten())
        });
    }
    let shape_data: Option<Vec<u8>> = match shape {
        Some(Value::String(text)) => Some(text.as_bytes().to_vec()),
        shape => data(shape),
    };
    if let Some(pins) = shape_data.as_deref().and_then(f::parse_json)
        && let Some(pins) = pins.as_object()
    {
        let nodes =
            vane_pins(pins, &|reference| super::sidebar::tab(Some(&Value::String(reference.to_owned())), None, None));
        if !nodes.is_empty() {
            return nodes;
        }
    }
    f::list(space.get("pinnedTabURLs")).iter().filter_map(|url| super::sidebar::tab(Some(url), None, None)).collect()
}

/// The key that marks a property list's `<data>` value among the JSON values `vane_preferences` returns.
const DATA_KEY: &str = "\u{0}data";

/// The bytes of a property list's `<data>` value.
fn data(value: Option<&Value>) -> Option<Vec<u8>> {
    let bytes = f::array(f::object(value)?.get(DATA_KEY))?;
    Some(bytes.iter().filter_map(|byte| byte.as_u64().map(|byte| byte as u8)).collect())
}

/// A flat list of folders and tabs, each naming its parent folder, which comes earlier.
fn vane_pins(
    pins: &Map<String, Value>,
    tab: &dyn Fn(&str) -> Option<CoreImportedSidebarNode>,
) -> Vec<CoreImportedSidebarNode> {
    let mut parents: HashMap<String, (PathFolder, Option<String>)> = HashMap::new();
    let mut tree = SidebarTree::default();
    for entry in f::list(pins.get("entries")).iter().filter_map(Value::as_object) {
        let empty = Map::new();
        let row = f::object(entry.get("row")).unwrap_or(&empty);
        let parent = identifier(entry.get("parent"));
        let folder = f::object(row.get("folder")).map(|folder| f::object(folder.get("_0")).unwrap_or(folder));
        if let Some(folder) = folder
            && let Some(id) = identifier(folder.get("id"))
        {
            parents.insert(
                id.clone(),
                (
                    PathFolder {
                        id: id.clone(),
                        title: string(folder.get("name")),
                        icon: folder_symbol(folder.get("icon")),
                    },
                    parent,
                ),
            );
            let path = folder_path(Some(id), 8, |id| parents.get(id).cloned());
            tree.add_folders(&path);
        } else if let Some(value) = row.get("tab") {
            let reference = f::object(Some(value)).and_then(|value| value.get("_0")).unwrap_or(value);
            let Some(reference) = reference.as_str() else { continue };
            let Some(node) = tab(reference) else { continue };
            let path = folder_path(parent, 8, |id| parents.get(id).cloned());
            tree.add(node, &path);
        }
    }
    tree.nodes()
}

/// Vane's preferences property list, beside its Application Support folder in its container, as JSON values;
/// a `<data>` value is an object that holds its bytes under `DATA_KEY`.
fn vane_preferences(directory: &Path) -> Map<String, Value> {
    let Some(container) = directory.parent().and_then(Path::parent) else { return Map::new() };
    let path = container.join("Preferences/io.github.notnaki.vane.plist");
    let Some(data) = f::contents(&path) else { return Map::new() };
    let Ok(value) = plist::Value::from_reader(std::io::Cursor::new(data)) else { return Map::new() };
    match plist_json(value) {
        Value::Object(object) => object,
        _ => Map::new(),
    }
}

fn plist_json(value: plist::Value) -> Value {
    match value {
        plist::Value::Array(items) => Value::Array(items.into_iter().map(plist_json).collect()),
        plist::Value::Dictionary(dictionary) => {
            Value::Object(dictionary.into_iter().map(|(key, value)| (key, plist_json(value))).collect())
        }
        plist::Value::Boolean(flag) => Value::Bool(flag),
        plist::Value::Data(bytes) => {
            let mut object = Map::new();
            object.insert(DATA_KEY.to_owned(), Value::Array(bytes.into_iter().map(Value::from).collect()));
            Value::Object(object)
        }
        plist::Value::Real(number) => serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number),
        plist::Value::Integer(number) => {
            number.as_signed().map(Value::from).or_else(|| number.as_unsigned().map(Value::from)).unwrap_or(Value::Null)
        }
        plist::Value::String(text) => Value::String(text),
        _ => Value::Null,
    }
}

/// Bookmarks of one profile: folders by position, each with its bookmarks, then the rest.
fn vane_bookmarks(path: &Path) -> Option<Vec<CoreBookmarkImportItem>> {
    f::read_copy(path, |db| {
        let has_folders = f::table_exists(db, "bookmark_folders")?;
        let has_folder_column = f::columns(db, "bookmarks")?.iter().any(|column| column == "folder_id");
        let mut statement = db.prepare(&format!(
            "SELECT url, title{} FROM bookmarks ORDER BY at, id",
            if has_folder_column { ", folder_id" } else { "" }
        ))?;
        struct Bookmark {
            url: Option<String>,
            title: String,
            folder: Option<String>,
        }
        let mut bookmarks = Vec::new();
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            bookmarks.push(Bookmark {
                url: f::text(row, "url"),
                title: f::text(row, "title").unwrap_or_default(),
                folder: if has_folder_column { f::text(row, "folder_id") } else { None },
            });
        }
        let item = |bookmark: &Bookmark| CoreBookmarkImportItem {
            title: bookmark.title.clone(),
            url_string: bookmark.url.clone(),
            children: Vec::new(),
        };
        let mut filed = std::collections::HashSet::new();
        let mut items = Vec::new();
        if has_folders && has_folder_column {
            let mut statement = db.prepare("SELECT id, name FROM bookmark_folders ORDER BY position")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let id = f::text(row, "id").unwrap_or_default();
                let key = f::uppercased(&id);
                let children = bookmarks
                    .iter()
                    .filter(|bookmark| bookmark.folder.as_deref().map(f::uppercased).as_deref() == Some(key.as_str()))
                    .map(item)
                    .collect();
                filed.insert(key);
                items.push(CoreBookmarkImportItem {
                    title: f::text(row, "name").unwrap_or_default(),
                    url_string: None,
                    children,
                });
            }
        }
        items.extend(
            bookmarks
                .iter()
                .filter(|bookmark| match (&bookmark.folder, has_folder_column) {
                    (Some(folder), true) => !filed.contains(&f::uppercased(folder)),
                    _ => true,
                })
                .map(item),
        );
        Ok(items)
    })
}

fn vane_history(path: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    f::read_copy(path, |db| {
        // SQLite takes the title from the row with the latest visit.
        let mut statement = db.prepare(&format!(
            "SELECT url, title, MAX(at) AS last, COUNT(*) AS visits
            FROM visits
            GROUP BY url
            ORDER BY last DESC
            LIMIT {limit}"
        ))?;
        let mut rows = statement.query([])?;
        let mut documents = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(url_string) = f::text(row, "url") else { continue };
            documents.push(CoreSearchDocument {
                title: f::text(row, "title").unwrap_or_default(),
                url_string,
                visit_count: f::integer(row, "visits").unwrap_or(0),
                typed_count: 0,
                last_visit: f::real(row, "last").unwrap_or(0.0),
            });
        }
        Ok(documents)
    })
    .unwrap_or_default()
}
