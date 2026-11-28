//! Firefox-family profiles (Firefox, Zen, LibreWolf, Floorp, Waterfox). Their databases are copied first, as
//! the browser may be running.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::foundation::{self as f};
use super::*;

/// Microseconds from 1601 to 1970, Chromium's clock against Unix time.
const WINDOWS_EPOCH_OFFSET: f64 = 11_644_473_600.0;

/// Profiles listed in `profiles.ini` that hold bookmarks, history or cookies. Without the file, every folder
/// in `Profiles` is tried.
pub fn profiles(root: &Path) -> Vec<CoreImportProfile> {
    let mut listed: Vec<(String, PathBuf)> = Vec::new();
    if let Some(text) = f::contents(&root.join("profiles.ini")).and_then(|bytes| String::from_utf8(bytes).ok()) {
        for (name, values) in ini_sections(&text) {
            if !name.starts_with("Profile") {
                continue;
            }
            let Some(path) = values.get("Path").filter(|path| !path.is_empty()) else { continue };
            let directory = if values.get("IsRelative").map(String::as_str) == Some("0") {
                PathBuf::from(path)
            } else {
                root.join(path)
            };
            let name = values.get("Name").cloned().unwrap_or_else(|| last_component(&directory));
            listed.push((name, directory));
        }
    }
    if listed.is_empty() {
        let folder = root.join("Profiles");
        let mut names = f::names(&folder).unwrap_or_default();
        names.sort_by(|left, right| crate::sync::text::order(left, right));
        listed = names.into_iter().map(|name| (display_name(&name), folder.join(&name))).collect();
    }
    let mut seen = HashSet::new();
    listed
        .into_iter()
        .filter_map(|(name, directory)| {
            let files: Vec<PathBuf> = ["places.sqlite", "places.sqlite-wal", "cookies.sqlite", "cookies.sqlite-wal"]
                .iter()
                .map(|file| directory.join(file))
                .collect();
            if !seen.insert(f::standardized(&directory)) || !(f::exists(&files[0]) || f::exists(&files[2])) {
                return None;
            }
            let last_used = files.iter().filter_map(|file| f::modification_date(file)).reduce(f64::max);
            Some(CoreImportProfile { name, directory: directory.to_string_lossy().into_owned(), last_used })
        })
        .collect()
}

fn last_component(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `abcd1234.default-release` reads as `default-release`.
fn display_name(folder: &str) -> String {
    match folder.find('.') {
        Some(dot) if dot + 1 < folder.len() => folder[dot + 1..].to_owned(),
        _ => folder.to_owned(),
    }
}

/// Sections of an INI text and their values, in order; a later key replaces an earlier one.
fn ini_sections(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut sections: Vec<(String, HashMap<String, String>)> = Vec::new();
    for raw in text.split(['\n', '\r', '\u{B}', '\u{C}', '\u{85}', '\u{2028}', '\u{2029}']) {
        let line = raw.trim_matches(f::is_whitespace);
        if line.starts_with('[') && line.ends_with(']') && !line.is_empty() {
            let inner = if line.len() >= 2 { &line[1..line.len() - 1] } else { "" };
            sections.push((inner.to_owned(), HashMap::new()));
        } else if let Some(equals) = line.find('=')
            && let Some(section) = sections.last_mut()
            && !line.starts_with(';')
        {
            let key = line[..equals].trim_matches(f::is_whitespace);
            let value = line[equals + 1..].trim_matches(f::is_whitespace);
            section.1.insert(key.to_owned(), value.to_owned());
        }
    }
    sections
}

/// The toolbar, menu, Other and Mobile bookmarks, in that order. `None` without a `places.sqlite`.
pub fn bookmark_items(profile_directory: &Path) -> Option<Vec<CoreBookmarkImportItem>> {
    let places = profile_directory.join("places.sqlite");
    if !f::exists(&places) {
        return None;
    }
    f::read_copy(&places, |db| {
        let mut statement = db.prepare(
            "SELECT b.id, b.type, b.parent, b.title, b.guid, p.url
            FROM moz_bookmarks b LEFT JOIN moz_places p ON p.id = b.fk
            ORDER BY b.parent, b.position",
        )?;
        struct Bookmark {
            id: i64,
            kind: i64,
            title: String,
            url: Option<String>,
        }
        let mut children: HashMap<i64, Vec<Bookmark>> = HashMap::new();
        let mut root_ids: HashMap<String, i64> = HashMap::new();
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let id = f::integer(row, "id").unwrap_or(0);
            let parent = f::integer(row, "parent").unwrap_or(0);
            if let Some(guid) = f::text(row, "guid") {
                root_ids.insert(guid, id);
            }
            children.entry(parent).or_default().push(Bookmark {
                id,
                kind: f::integer(row, "type").unwrap_or(0),
                title: f::text(row, "title").unwrap_or_default(),
                url: f::text(row, "url"),
            });
        }
        let mut visited = HashSet::new();
        fn items(
            folder: i64,
            children: &HashMap<i64, Vec<Bookmark>>,
            visited: &mut HashSet<i64>,
        ) -> Vec<CoreBookmarkImportItem> {
            if !visited.insert(folder) {
                return Vec::new();
            }
            let Some(rows) = children.get(&folder) else { return Vec::new() };
            rows.iter()
                .filter_map(|row| match row.kind {
                    1 => {
                        let url = row.url.as_ref().filter(|url| !url.is_empty() && !url.starts_with("place:"))?;
                        Some(CoreBookmarkImportItem {
                            title: row.title.clone(),
                            url_string: Some(url.clone()),
                            children: Vec::new(),
                        })
                    }
                    2 => {
                        let folder = CoreBookmarkImportItem {
                            title: row.title.clone(),
                            url_string: None,
                            children: items(row.id, children, visited),
                        };
                        (!folder.children.is_empty() && !is_default_folder(&folder)).then_some(folder)
                    }
                    _ => None,
                })
                .collect()
        }
        Ok(["toolbar_____", "menu________", "unfiled_____", "mobile______"]
            .iter()
            .filter_map(|guid| root_ids.get(*guid))
            .flat_map(|id| items(*id, &children, &mut visited))
            .collect())
    })
}

/// The links every new Firefox profile starts with.
fn is_default_folder(folder: &CoreBookmarkImportItem) -> bool {
    crate::sync::text::same(&folder.title, "Mozilla Firefox")
        && folder.children.iter().all(|item| {
            let Some(host) = item.url_string.as_deref().and_then(f::url_host).map(|host| f::lowercased(&host)) else {
                return false;
            };
            host == "mozilla.org" || host.ends_with(".mozilla.org")
        })
}

/// Visited pages, newest first. Typed visits are counted from the visit list.
pub fn history(profile_directory: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    let places = profile_directory.join("places.sqlite");
    if !f::exists(&places) {
        return Vec::new();
    }
    f::read_copy(&places, |db| {
        let mut statement = db.prepare(
            "SELECT p.url, p.title, p.visit_count, p.last_visit_date,
                   (SELECT COUNT(*) FROM moz_historyvisits v WHERE v.place_id = p.id AND v.visit_type = 2)
                       AS typed_count
            FROM moz_places p
            WHERE p.hidden = 0 AND p.visit_count > 0 AND p.last_visit_date IS NOT NULL
              AND (p.url LIKE 'https://%' OR p.url LIKE 'http://%' OR p.url LIKE 'file://%')
            ORDER BY p.last_visit_date DESC
            LIMIT ?",
        )?;
        let mut rows = statement.query([limit])?;
        let mut documents = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(url_string) = f::text(row, "url") else { continue };
            documents.push(CoreSearchDocument {
                title: f::text(row, "title").unwrap_or_default(),
                url_string,
                visit_count: f::integer(row, "visit_count").unwrap_or(0),
                typed_count: f::integer(row, "typed_count").unwrap_or(0),
                last_visit: f::integer(row, "last_visit_date").unwrap_or(0) as f64 / 1_000_000.0,
            });
        }
        Ok(documents)
    })
    .unwrap_or_default()
}

/// Cookies of the ordinary browsing context that have not expired. Those of containers and partitioned
/// third-party cookies are left out. `now` is in seconds since 1970.
pub fn cookies(profile_directory: &Path, now: f64) -> Vec<CoreImportedCookie> {
    let file = profile_directory.join("cookies.sqlite");
    if !f::exists(&file) {
        return Vec::new();
    }
    f::read_copy(&file, |db| {
        let columns: HashSet<String> = f::columns(db, "moz_cookies")?.into_iter().collect();
        let same_site = if columns.contains("sameSite") { "sameSite" } else { "0 AS sameSite" };
        let origin = if columns.contains("originAttributes") { "originAttributes" } else { "'' AS originAttributes" };
        let mut statement = db.prepare(&format!(
            "SELECT name, value, host, path, expiry, isSecure, isHttpOnly, {same_site}, {origin} FROM moz_cookies"
        ))?;
        let mut rows = statement.query([])?;
        let mut cookies = Vec::new();
        while let Some(row) = rows.next()? {
            if !f::text(row, "originAttributes").unwrap_or_default().is_empty() {
                continue;
            }
            let (Some(host), Some(name)) = (f::text(row, "host"), f::text(row, "name")) else { continue };
            let expiry = f::integer(row, "expiry").unwrap_or(0);
            // Firefox moved this column from seconds to milliseconds.
            let seconds = if expiry > 100_000_000_000 { expiry as f64 / 1000.0 } else { expiry as f64 };
            if seconds <= now {
                continue;
            }
            let is_secure = f::flag(row, "isSecure").unwrap_or(false);
            cookies.push(CoreImportedCookie {
                host,
                name,
                value: f::text(row, "value").unwrap_or_default(),
                path: f::text(row, "path").unwrap_or_else(|| "/".to_owned()),
                expires: ((seconds + WINDOWS_EPOCH_OFFSET) * 1_000_000.0) as i64,
                is_secure,
                is_http_only: f::flag(row, "isHttpOnly").unwrap_or(false),
                same_site: chromium_same_site(f::integer(row, "sameSite").unwrap_or(0), is_secure),
            });
        }
        Ok(cookies)
    })
    .unwrap_or_default()
}

/// Firefox has 0 for None, 1 for Lax, 2 for Strict and 256 for unset. Chromium refuses None without Secure,
/// so such a cookie stays unspecified.
fn chromium_same_site(value: i64, is_secure: bool) -> i64 {
    match value {
        0 if is_secure => 0,
        1 => 1,
        2 => 2,
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_sections_keep_their_values() {
        let sections =
            ini_sections("[General]\nStartWithLastProfile=1\n\n[Profile0]\r\nName = default\nPath=x.default\n;c=d\n");
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[1].1.get("Name").map(String::as_str), Some("default"));
        assert_eq!(sections[1].1.get("Path").map(String::as_str), Some("x.default"));
        assert_eq!(display_name("abcd.default-release"), "default-release");
        assert_eq!(display_name("abcd."), "abcd.");
    }
}
