//! Orion browser profiles, bookmarks (`favourites.plist`), history (`history` SQLite database), tab groups, pinned tabs,
//! cookies and extensions. Its passwords are in a keychain group only its own apps read.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use plist::{Dictionary, Value};
use rusqlite::types::ValueRef;

use super::foundation::{self as f};
use super::open_tabs::ProfileTabs;
use super::sidebar::{CoreImportedSidebarNode, CoreImportedSpace};
use super::*;

/// Seconds from 1970-01-01 to 2001-01-01 (Apple Core Data / WebKit reference date).
const REFERENCE_DATE_OFFSET: f64 = 978_307_200.0;
const MAXIMUM_DEPTH: usize = 32;
/// Where the release candidates keep their data, beside `Orion`.
pub const CANDIDATE_FOLDER: &str = "Orion RC";

/// Profiles listed in `Orion/profiles` plist that hold bookmarks or history. Falls back to `Defaults` when the
/// manifest is absent.
pub fn profiles(root: &Path) -> Vec<CoreImportProfile> {
    let mut listed: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(Value::Dictionary(manifest)) = Value::from_file(root.join("profiles")) {
        if let Some(defaults) = manifest.get("defaults").and_then(Value::as_dictionary) {
            let name = dict_string(defaults, "name").unwrap_or_else(|| "Default".to_owned());
            listed.push((name, root.join("Defaults")));
        }
        if let Some(items) = manifest.get("profiles").and_then(Value::as_array) {
            for item in items {
                let Some(dict) = item.as_dictionary() else { continue };
                let Some(identifier) = dict_string(dict, "identifier") else { continue };
                let name = dict_string(dict, "name").unwrap_or_else(|| identifier.clone());
                listed.push((name, root.join(identifier)));
            }
        }
    }
    if listed.is_empty() {
        listed.push(("Default".to_owned(), root.join("Defaults")));
    }

    let mut seen = HashSet::new();
    listed
        .into_iter()
        .filter_map(|(name, directory)| {
            let files = [directory.join("favourites.plist"), directory.join("history"), directory.join("history-wal")];
            if !seen.insert(f::standardized(&directory)) || !(f::exists(&files[0]) || f::exists(&files[1])) {
                return None;
            }
            let last_used = files.iter().filter_map(|file| f::modification_date(file)).reduce(f64::max);
            Some(CoreImportProfile { name, directory: directory.to_string_lossy().into_owned(), last_used })
        })
        .collect()
}

/// Bookmarks from `favourites.plist` inside a profile directory; `None` when the file is missing or unreadable.
pub fn bookmark_items(profile_directory: &Path) -> Option<Vec<CoreBookmarkImportItem>> {
    let path = profile_directory.join("favourites.plist");
    if !f::exists(&path) {
        return None;
    }
    let Value::Dictionary(root) = Value::from_file(&path).ok()? else {
        return None;
    };
    if let Some(children) = root.get("Children").and_then(Value::as_array) {
        return Some(safari_style_items(children, 0));
    }
    Some(flat_plist_items(&root))
}

struct OrionEntry {
    id: String,
    parent_id: Option<String>,
    title: String,
    is_folder: bool,
    index: i64,
    url: Option<String>,
}

fn flat_plist_items(root: &Dictionary) -> Vec<CoreBookmarkImportItem> {
    let mut entries = Vec::new();
    let mut folder_ids = HashSet::new();

    for (key, value) in root {
        let Some(dict) = value.as_dictionary() else { continue };
        let Some(kind) = dict_string(dict, "type") else { continue };
        let kind_lower = f::lowercased(&kind);
        let is_folder = kind_lower == "folder";
        let is_bookmark = kind_lower == "bookmark";
        if !is_folder && !is_bookmark {
            continue;
        }
        let id = dict_string(dict, "id").unwrap_or_else(|| key.clone());
        let parent_id = dict_string(dict, "parentId");
        let title = dict_string(dict, "title").unwrap_or_default();
        let index = dict_int(dict, "index").unwrap_or(i64::MAX);
        let url = dict_string(dict, "url").filter(|u| f::url_scheme(u).is_some());
        if is_bookmark && url.is_none() {
            continue;
        }
        if is_folder {
            folder_ids.insert(id.clone());
        }
        entries.push(OrionEntry { id, parent_id, title, is_folder, index, url });
    }

    let mut children_by_parent: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (idx, entry) in entries.iter().enumerate() {
        let parent_key = entry.parent_id.as_ref().filter(|pid| folder_ids.contains(*pid)).cloned();
        children_by_parent.entry(parent_key).or_default().push(idx);
    }
    for indices in children_by_parent.values_mut() {
        indices.sort_by(|left, right| {
            let a = &entries[*left];
            let b = &entries[*right];
            a.index
                .cmp(&b.index)
                .then_with(|| crate::sync::text::order(&a.title, &b.title))
                .then_with(|| crate::sync::text::order(&a.id, &b.id))
        });
    }

    fn build(
        parent: Option<&str>,
        entries: &[OrionEntry],
        children_by_parent: &HashMap<Option<String>, Vec<usize>>,
        visited: &mut HashSet<String>,
        depth: usize,
    ) -> Vec<CoreBookmarkImportItem> {
        if depth >= MAXIMUM_DEPTH {
            return Vec::new();
        }
        let key = parent.map(str::to_owned);
        let Some(indices) = children_by_parent.get(&key) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for &idx in indices {
            let entry = &entries[idx];
            if entry.is_folder {
                if !visited.insert(entry.id.clone()) {
                    continue;
                }
                let children = build(Some(&entry.id), entries, children_by_parent, visited, depth + 1);
                visited.remove(&entry.id);
                if children.is_empty() {
                    continue;
                }
                if depth == 0 && entry.title.is_empty() {
                    items.extend(children);
                } else {
                    items.push(CoreBookmarkImportItem { title: entry.title.clone(), url_string: None, children });
                }
            } else if let Some(url) = &entry.url {
                items.push(CoreBookmarkImportItem {
                    title: entry.title.clone(),
                    url_string: Some(url.clone()),
                    children: Vec::new(),
                });
            }
        }
        items
    }

    let mut visited = HashSet::new();
    build(None, &entries, &children_by_parent, &mut visited, 0)
}

fn safari_style_items(nodes: &[Value], depth: usize) -> Vec<CoreBookmarkImportItem> {
    if depth >= MAXIMUM_DEPTH {
        return Vec::new();
    }
    let mut items = Vec::new();
    for node in nodes {
        let Some(dict) = node.as_dictionary() else { continue };
        let Some(kind) = dict_string(dict, "WebBookmarkType") else { continue };
        match kind.as_str() {
            "WebBookmarkTypeLeaf" => {
                let Some(url) = dict_string(dict, "URLString").filter(|u| f::url_scheme(u).is_some()) else {
                    continue;
                };
                let title = dict
                    .get("URIDictionary")
                    .and_then(Value::as_dictionary)
                    .and_then(|uri| dict_string(uri, "title"))
                    .or_else(|| dict_string(dict, "Title"))
                    .unwrap_or_default();
                items.push(CoreBookmarkImportItem { title, url_string: Some(url), children: Vec::new() });
            }
            "WebBookmarkTypeList" => {
                let children = dict
                    .get("Children")
                    .and_then(Value::as_array)
                    .map(|list| safari_style_items(list, depth + 1))
                    .unwrap_or_default();
                if children.is_empty() {
                    continue;
                }
                let title = dict_string(dict, "Title").unwrap_or_default();
                if depth == 0 && title.is_empty() {
                    items.extend(children);
                } else {
                    items.push(CoreBookmarkImportItem { title, url_string: None, children });
                }
            }
            _ => {}
        }
    }
    items
}

/// Visited pages from Orion's `history` SQLite database, newest first.
pub fn history(profile_directory: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    if limit <= 0 {
        return Vec::new();
    }
    let file = profile_directory.join("history");
    if !f::exists(&file) {
        return Vec::new();
    }
    f::read_copy(&file, |db| {
        if !f::table_exists(db, "history_items")? {
            return Ok(Vec::new());
        }
        let mut statement = db.prepare(
            "SELECT TITLE AS title, URL AS url, LAST_VISIT_TIME AS last_visit_time,
                    COALESCE(VISIT_COUNT, 0) AS visit_count
             FROM history_items
             WHERE URL IS NOT NULL AND URL != ''
               AND (URL LIKE 'https://%' OR URL LIKE 'http://%' OR URL LIKE 'file://%')
             ORDER BY LAST_VISIT_TIME DESC
             LIMIT ?",
        )?;
        let mut rows = statement.query([limit])?;
        let mut documents = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(url_string) = f::text(row, "url") else { continue };
            let last_visit = parse_visit_time(row.get_ref("last_visit_time").ok()).unwrap_or(0.0);
            documents.push(CoreSearchDocument {
                title: f::text(row, "title").unwrap_or_default(),
                url_string,
                visit_count: f::integer(row, "visit_count").unwrap_or(0),
                typed_count: 0,
                last_visit,
            });
        }
        documents.sort_by(|left, right| right.last_visit.total_cmp(&left.last_visit));
        Ok(documents)
    })
    .unwrap_or_default()
}

/// Orion stores `LAST_VISIT_TIME` either as Core Data seconds since 2001-01-01 or as a formatted UTC datetime string.
fn parse_visit_time(value: Option<ValueRef<'_>>) -> Option<f64> {
    match value? {
        ValueRef::Integer(number) => Some(normalize_epoch(number as f64)),
        ValueRef::Real(number) if number.is_finite() => Some(normalize_epoch(number)),
        ValueRef::Text(bytes) => {
            let text = std::str::from_utf8(bytes).ok()?.trim();
            if let Ok(number) = text.parse::<f64>()
                && number.is_finite()
            {
                return Some(normalize_epoch(number));
            }
            parse_iso_datetime(text)
        }
        _ => None,
    }
}

fn normalize_epoch(value: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else if value > 1_000_000_000.0 {
        // Already Unix seconds (after Sep 2001).
        value
    } else {
        value + REFERENCE_DATE_OFFSET
    }
}

/// Parses `YYYY-MM-DD[T ]HH:MM:SS[.fff][Z]` as Unix seconds.
fn parse_iso_datetime(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let month: u32 = text.get(5..7)?.parse().ok()?;
    let day: u32 = text.get(8..10)?.parse().ok()?;
    if !matches!(bytes[10], b'T' | b't' | b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour: i64 = text.get(11..13)?.parse().ok()?;
    let minute: i64 = text.get(14..16)?.parse().ok()?;
    let second: i64 = text.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) as f64)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Tab groups, saved in the profile or by iCloud's sync, as Spaces, and the pinned tabs every window shows.
pub fn profile_tabs(profile_directory: &Path) -> ProfileTabs {
    let mut seen = HashSet::new();
    let mut groups: Vec<(i64, CoreImportedSpace)> = Vec::new();
    for name in ["named_windows.plist", ".local_named_windows.plist"] {
        for group in plist_list(&profile_directory.join(name)) {
            let Some((group, info)) =
                group.as_dictionary().and_then(|group| Some((group, group.get("windowInfo")?.as_dictionary()?)))
            else {
                continue;
            };
            if !dict_string(info, "namedWindowID").is_none_or(|id| seen.insert(id)) {
                continue;
            }
            let mut tabs: Vec<&Dictionary> = group
                .get("tabsInfo")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_dictionary)
                .collect();
            tabs.sort_by_key(|tab| dict_int(tab, "index").unwrap_or(i64::MAX));
            let pinned = page_nodes(tabs);
            if !pinned.is_empty() {
                let title = dict_string(info, "name");
                let space = CoreImportedSpace { title, icon: None, pinned, theme: None, profile_directory: None };
                groups.push((dict_int(info, "index").unwrap_or(i64::MAX), space));
            }
        }
    }
    groups.sort_by_key(|(index, _)| *index);
    let preferences = app_file(profile_directory, "Preferences", "plist").and_then(|file| Value::from_file(file).ok());
    let pinned = preferences
        .as_ref()
        .and_then(Value::as_dictionary)
        .and_then(|preferences| preferences.get("Pinned Tabs")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary);
    ProfileTabs {
        spaces: groups.into_iter().map(|(_, space)| space).collect(),
        pinned: page_nodes(pinned),
        favorites: Vec::new(),
    }
}

/// Web pages among `tabs`, each address once.
fn page_nodes<'a>(tabs: impl IntoIterator<Item = &'a Dictionary>) -> Vec<CoreImportedSidebarNode> {
    let mut seen = HashSet::new();
    tabs.into_iter()
        .filter_map(|tab| {
            let url_string = dict_string(tab, "url")
                .filter(|url| matches!(f::url_scheme(url).as_deref(), Some("http" | "https")))?;
            seen.insert(url_string.clone()).then(|| CoreImportedSidebarNode::Tab {
                title: dict_string(tab, "titleOverride"),
                saved_title: dict_string(tab, "title"),
                url_string,
            })
        })
        .collect()
}

/// The cookies of Orion's first profile. Another profile runs as an app of its own, whose name no file here tells.
pub fn cookies(profile_directory: &Path, now: f64) -> Vec<CoreImportedCookie> {
    app_file(profile_directory, "HTTPStorages", "binarycookies")
        .and_then(|file| f::contents(&file))
        .map(|data| binary_cookies::cookies(&data, now))
        .unwrap_or_default()
}

/// What the system keeps for the app of Orion's first profile in `~/Library/<folder>`.
fn app_file(profile_directory: &Path, folder: &str, extension: &str) -> Option<PathBuf> {
    // ~/Library/Application Support/Orion/Defaults
    let library = profile_directory.ends_with("Defaults").then(|| profile_directory.ancestors().nth(3))??;
    let candidate = profile_directory.parent().is_some_and(|root| root.ends_with(CANDIDATE_FOLDER));
    let app = if candidate { "com.kagi.kagimacOS.RC" } else { "com.kagi.kagimacOS" };
    Some(library.join(folder).join(format!("{app}.{extension}")))
}

/// Chrome Web Store pages of the profile's extensions; `None` when this is no Orion profile. Those from Firefox's store
/// have no page here.
pub fn extension_store_urls(profile_directory: &Path) -> Option<Vec<String>> {
    let file = Value::from_file(profile_directory.join("Extensions/extensions.plist")).ok()?;
    let extensions = file.as_dictionary()?.get("extensions")?.as_dictionary()?;
    let mut ids: Vec<String> = extensions
        .values()
        .filter_map(Value::as_dictionary)
        .filter(|extension| dict_string(extension, "store_type").as_deref() == Some("chrome"))
        .filter_map(|extension| dict_string(extension, "store_id"))
        .collect();
    ids.sort();
    Some(ids.into_iter().map(|id| format!("https://chromewebstore.google.com/detail/{id}")).collect())
}

fn plist_list(file: &Path) -> Vec<Value> {
    Value::from_file(file).ok().and_then(Value::into_array).unwrap_or_default()
}

fn dict_string(dict: &Dictionary, key: &str) -> Option<String> {
    dict.get(key).and_then(Value::as_string).and_then(f::trimmed)
}

fn dict_int(dict: &Dictionary, key: &str) -> Option<i64> {
    match dict.get(key)? {
        Value::Integer(int) => int.as_signed(),
        Value::Real(real) if real.is_finite() => Some(*real as i64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openarc-orion-{name}-{}", crate::sync::uuid::random()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_orion_profiles_bookmarks_and_history() {
        let root = temp_dir("full");
        let defaults = root.join("Defaults");
        let work = root.join("WORK-1");
        fs::create_dir_all(&defaults).unwrap();
        fs::create_dir_all(&work).unwrap();

        let mut manifest = Dictionary::new();
        let mut def = Dictionary::new();
        def.insert("name".into(), Value::String("Personal".into()));
        manifest.insert("defaults".into(), Value::Dictionary(def));
        let mut p1 = Dictionary::new();
        p1.insert("name".into(), Value::String("Work".into()));
        p1.insert("identifier".into(), Value::String("WORK-1".into()));
        manifest.insert("profiles".into(), Value::Array(vec![Value::Dictionary(p1)]));
        Value::Dictionary(manifest).to_file_binary(root.join("profiles")).unwrap();

        // Bookmarks in Orion's flat dictionary plist shape.
        let mut favs = Dictionary::new();
        let make = |id: &str, parent: &str, kind: &str, title: &str, index: i64, url: Option<&str>| {
            let mut d = Dictionary::new();
            d.insert("id".into(), Value::String(id.into()));
            d.insert("parentId".into(), Value::String(parent.into()));
            d.insert("type".into(), Value::String(kind.into()));
            d.insert("title".into(), Value::String(title.into()));
            d.insert("index".into(), Value::Integer(index.into()));
            if let Some(url) = url {
                d.insert("url".into(), Value::String(url.into()));
            }
            Value::Dictionary(d)
        };
        favs.insert("f1".into(), make("f1", "0", "folder", "Reading", 1, None));
        favs.insert("f2".into(), make("f2", "f1", "folder", "Deep", 0, None));
        favs.insert("b1".into(), make("b1", "f2", "bookmark", "Kagi", 0, Some("https://kagi.com")));
        favs.insert("b2".into(), make("b2", "0", "bookmark", "Top", 0, Some("https://example.com")));
        favs.insert("empty".into(), make("empty", "0", "folder", "Empty", 2, None));
        Value::Dictionary(favs).to_file_binary(defaults.join("favourites.plist")).unwrap();

        // History SQLite database with both Core Data float and ISO string timestamps.
        let conn = rusqlite::Connection::open(work.join("history")).unwrap();
        conn.execute_batch(
            "CREATE TABLE history_items (ID INTEGER PRIMARY KEY, TITLE TEXT, URL TEXT, LAST_VISIT_TIME ANY, VISIT_COUNT INTEGER);
             INSERT INTO history_items VALUES (1, 'Kagi', 'https://kagi.com', 750000000.0, 5);
             INSERT INTO history_items VALUES (2, 'Docs', 'https://example.com/docs', '2026-01-15 10:30:00', 2);
             INSERT INTO history_items VALUES (3, 'Internal', 'orion://settings', 760000000.0, 1);",
        )
        .unwrap();
        conn.close().unwrap();

        let found = profiles(&root);
        assert_eq!(found.len(), 2);
        assert_eq!(found.iter().map(|p| p.name.as_str()).collect::<HashSet<_>>(), HashSet::from(["Personal", "Work"]));

        let items = bookmark_items(&defaults).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Top");
        assert_eq!(items[0].url_string.as_deref(), Some("https://example.com"));
        assert_eq!(items[1].title, "Reading");
        assert_eq!(items[1].children.len(), 1);
        assert_eq!(items[1].children[0].title, "Deep");
        assert_eq!(items[1].children[0].children[0].url_string.as_deref(), Some("https://kagi.com"));

        let hist = history(&work, 50);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].url_string, "https://example.com/docs");
        assert_eq!(hist[0].last_visit, 1_768_473_000.0);
        assert_eq!(hist[1].url_string, "https://kagi.com");
        assert_eq!(hist[1].last_visit, 750_000_000.0 + REFERENCE_DATE_OFFSET);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tab_groups_pins_cookies_and_store_extensions_come_from_their_files() {
        let home = super::super::chromium_session::fixture::Folder::new("orion");
        let profile = "Library/Application Support/Orion/Defaults";
        let list = |body: &str| format!(r#"<?xml version="1.0"?><plist version="1.0">{body}</plist>"#);
        let group = |id: &str, name: &str, index: i64, tabs: &str| {
            format!(
                "<dict><key>tabsInfo</key><array>{tabs}</array><key>windowInfo</key><dict><key>index</key>\
                 <integer>{index}</integer><key>name</key><string>{name}</string><key>namedWindowID</key>\
                 <string>{id}</string></dict></dict>"
            )
        };
        let tab = |index: i64, title: &str, url: &str| {
            format!(
                "<dict><key>index</key><integer>{index}</integer><key>title</key><string>{title}</string>\
                 <key>url</key><string>{url}</string></dict>"
            )
        };
        let work = tab(1, "B", "https://b.example/") + &tab(0, "A", "https://a.example/") + &tab(2, "", "about:blank");
        let local = group("1", "Work", 1, &work) + &group("2", "Empty", 2, "");
        let synced = group("3", "Trips", 0, &tab(0, "", "https://trip.example/")) + &group("1", "Work", 1, &work);
        home.write(&format!("{profile}/.local_named_windows.plist"), list(&format!("<array>{local}</array>")));
        home.write(&format!("{profile}/named_windows.plist"), list(&format!("<array>{synced}</array>")));
        home.write(
            "Library/Preferences/com.kagi.kagimacOS.plist",
            list(
                "<dict><key>Pinned Tabs</key><array><dict><key>titleOverride</key><string>Mine</string><key>title</key>\
                 <string></string><key>url</key><string>https://pin.example/</string></dict></array></dict>",
            ),
        );
        let directory = home.0.join(profile);
        let tabs = profile_tabs(&directory);
        let page = |title: Option<&str>, saved: Option<&str>, url: &str| CoreImportedSidebarNode::Tab {
            title: title.map(Into::into),
            saved_title: saved.map(Into::into),
            url_string: url.into(),
        };
        let titles: Vec<_> = tabs.spaces.iter().filter_map(|space| space.title.as_deref()).collect();
        assert_eq!(titles, ["Trips", "Work"]);
        assert_eq!(
            tabs.spaces[1].pinned,
            [page(None, Some("A"), "https://a.example/"), page(None, Some("B"), "https://b.example/")]
        );
        assert_eq!(tabs.pinned, [page(Some("Mine"), None, "https://pin.example/")]);

        home.write(
            "Library/HTTPStorages/com.kagi.kagimacOS.binarycookies",
            include_bytes!("../../tests/fixtures/system.binarycookies"),
        );
        assert_eq!(cookies(&directory, 1_798_481_000.0).len(), 4);
        // A release candidate has files of its own.
        let candidate = directory.parent().unwrap().with_file_name(CANDIDATE_FOLDER).join("Defaults");
        assert!(cookies(&candidate, 1_798_481_000.0).is_empty());
        home.write(
            "Library/HTTPStorages/com.kagi.kagimacOS.RC.binarycookies",
            include_bytes!("../../tests/fixtures/system.binarycookies"),
        );
        assert_eq!(cookies(&candidate, 1_798_481_000.0).len(), 4);
        // The files are the first profile's app's.
        assert!(cookies(&directory.with_file_name("Second"), 1_798_481_000.0).is_empty());

        assert_eq!(extension_store_urls(&directory), None);
        let extension = |store: &str, id: &str| {
            format!(
                "<key>{id}</key><dict><key>store_type</key><string>{store}</string><key>store_id</key>\
                 <string>{id}</string></dict>"
            )
        };
        let extensions = extension("chrome", "abc") + &extension("firefox", "def");
        home.write(
            &format!("{profile}/Extensions/extensions.plist"),
            list(&format!("<dict><key>extensions</key><dict>{extensions}</dict></dict>")),
        );
        let pages = vec!["https://chromewebstore.google.com/detail/abc".to_owned()];
        assert_eq!(extension_store_urls(&directory), Some(pages));
    }
}
