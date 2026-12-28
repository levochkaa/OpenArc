//! Dia's pinned tabs, folders and favorites from each profile's `tabs.db`.
//!
//! The database is sealed as SQLCipher 4 seals one: every page ends with 80 bytes, its initialization vector and an
//! HMAC-SHA-512, and the file starts with a salt in place of SQLite's own mark. Its key comes with HKDF-SHA-256 from
//! the key that seals the browser's passwords and a label naming the profile and the database. What Dia wrote last may
//! still be in the write-ahead log, sealed the same way.
//!
//! Versions before `tabs.db` kept the favorites open in `StorableProfileContainers.json` beside the Chromium data.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use rusqlite::Connection;
use sha2_pbkdf2::{Sha256, Sha512};

use super::foundation as f;
use super::open_tabs::ProfileTabs;
use super::sealed::ChromiumKeys;
use super::sidebar::*;

const DATABASE: &str = "tabs.db";
/// The key of the HMAC that makes HKDF's salt from the label.
const SALT_KEY: &str = "iOe1Ue/XtonbieE/5m1nAgewvWQlePHRcKnoU10EyOM=";
const PAGE: usize = 4096;
const VECTOR: usize = 16;
const CODE: usize = 64;
const SALT: usize = 16;
const MAGIC: &[u8; SALT] = b"SQLite format 3\0";
const WAL_HEADER: usize = 32;
const FRAME_HEADER: usize = 24;
const MAXIMUM_BYTES: u64 = 256 * 1024 * 1024;
const MAXIMUM_DEPTH: usize = 32;

/// Whether the profile has a sidebar only the browser's key opens.
pub fn needs_key(profile_directory: &Path) -> bool {
    f::exists(&profile_directory.join(DATABASE))
}

pub fn profile_tabs(profile_directory: &Path, keys: Option<&ChromiumKeys>) -> ProfileTabs {
    let folder = profile_directory.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    keys.and_then(ChromiumKeys::own)
        .and_then(|own| open(&profile_directory.join(DATABASE), &database_key(own, &format!("profile/{folder}/tabs"))))
        .and_then(|plain| f::read_bytes(&plain, sidebar))
        .unwrap_or_else(|| ProfileTabs { favorites: early_favorites(profile_directory, &folder), ..Default::default() })
}

// MARK: - The sealed database

fn hmac256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key");
    parts.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().into()
}

/// HKDF with SHA-256; 32 bytes are its first block.
fn database_key(root: &[u8], label: &str) -> [u8; 32] {
    let salt_key = base64::engine::general_purpose::STANDARD.decode(SALT_KEY).unwrap_or_default();
    let salt = hmac256(&salt_key, &[label.as_bytes()]);
    hmac256(&hmac256(&salt, &[root]), &[label.as_bytes(), &[1]])
}

struct Pages {
    key: [u8; 32],
    code_key: [u8; 32],
}

impl Pages {
    fn new(key: &[u8; 32], salt: &[u8]) -> Self {
        let salt: Vec<u8> = salt.iter().map(|byte| byte ^ 0x3A).collect();
        let mut code_key = [0; 32];
        pbkdf2::pbkdf2_hmac::<Sha512>(key, &salt, 2, &mut code_key);
        Self { key: *key, code_key }
    }

    /// A page as SQLite wrote it; `None` when its code is another key's.
    fn open(&self, page: &[u8], number: u32) -> Option<Vec<u8>> {
        // The first page keeps the file's salt open.
        let start = if number == 1 { SALT } else { 0 };
        let (text, code) = page.split_at_checked(PAGE - CODE)?;
        let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(&self.code_key).ok()?;
        mac.update(&text[start..]);
        mac.update(&number.to_le_bytes());
        mac.verify_slice(code).ok()?;
        let (cipher, vector) = text[start..].split_at(text.len() - start - VECTOR);
        let decryptor = cbc::Decryptor::<aes::Aes256>::new_from_slices(&self.key, vector).ok()?;
        let plain = decryptor.decrypt_padded_vec_mut::<NoPadding>(cipher).ok()?;
        let mut opened = if number == 1 { MAGIC.to_vec() } else { Vec::with_capacity(PAGE) };
        opened.extend(plain);
        opened.resize(PAGE, 0);
        Some(opened)
    }
}

fn open(file: &Path, key: &[u8; 32]) -> Option<Vec<u8>> {
    let mut log = file.as_os_str().to_owned();
    log.push("-wal");
    let read = |file: &Path| (std::fs::metadata(file).ok()?.len() <= MAXIMUM_BYTES).then(|| f::contents(file))?;
    // The log first: a checkpoint in between then leaves its pages in the database, not in neither.
    let log = read(Path::new(&log)).unwrap_or_default();
    let sealed = read(file)?;
    let pages = Pages::new(key, sealed.get(..SALT)?);
    let mut plain = Vec::with_capacity(sealed.len());
    for (index, page) in sealed.chunks_exact(PAGE).enumerate() {
        plain.extend(pages.open(page, u32::try_from(index + 1).ok()?)?);
    }
    replay(&log, &pages, &mut plain);
    // The log is in now: both format numbers say that none is used.
    plain.get_mut(18..20)?.fill(1);
    Some(plain)
}

/// Puts the pages of the write-ahead log's finished transactions in their places.
fn replay(log: &[u8], pages: &Pages, plain: &mut Vec<u8>) -> Option<()> {
    let number = |bytes: &[u8], at: usize| {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)).map(|number| number as usize)
    };
    let (header, mut rest) = log.split_at_checked(WAL_HEADER)?;
    if number(header, 8)? != PAGE {
        return None;
    }
    let mut waiting: Vec<(usize, Vec<u8>)> = Vec::new();
    while let Some((frame, after)) = rest.split_at_checked(FRAME_HEADER + PAGE) {
        rest = after;
        // Frames of an earlier round of the log follow the current ones and keep its salt.
        if frame[8..16] != header[16..24] {
            break;
        }
        let (place, size) = (number(frame, 0)?, number(frame, 4)?);
        let Some(page) = pages.open(&frame[FRAME_HEADER..], u32::try_from(place).ok()?) else { break };
        waiting.push((place.checked_sub(1)?, page));
        // The last frame of a transaction names the size of the database after it.
        if size > 0 && size as u64 * PAGE as u64 <= MAXIMUM_BYTES {
            plain.resize(size * PAGE, 0);
            for (place, page) in waiting.drain(..) {
                if let Some(bytes) = plain.get_mut(place * PAGE..(place + 1) * PAGE) {
                    bytes.copy_from_slice(&page);
                }
            }
        }
    }
    Some(())
}

// MARK: - The sidebar

/// `nodes` is one tree: containers at the top (`pinned_container`, `favorites`, `window`), tabs and groups in them,
/// and a tab's pages (`content_pane`), more than one for a split view.
#[derive(Default)]
struct Tree {
    kinds: HashMap<i64, String>,
    children: HashMap<i64, Vec<i64>>,
    /// Containers with the Space each is of.
    containers: Vec<(i64, String)>,
    groups: HashMap<i64, (Option<String>, Option<String>)>,
    pages: HashMap<i64, CoreImportedSidebarNode>,
}

fn sidebar(db: &Connection) -> rusqlite::Result<ProfileTabs> {
    let mut tree = Tree::default();
    // The parts of a tab or group name their row in `nodes` by its number or by an identity of their own.
    let mut entities: HashMap<(String, String), i64> = HashMap::new();
    let mut nodes = db.prepare(r#"SELECT * FROM nodes WHERE deleted_at IS NULL ORDER BY "order", id"#)?;
    let mut rows = nodes.query([])?;
    while let Some(row) = rows.next()? {
        let (Some(id), Some(kind)) = (f::integer(row, "id"), f::text(row, "kind")) else { continue };
        match f::integer(row, "parent_id") {
            Some(parent) => tree.children.entry(parent).or_default().push(id),
            None => tree.containers.push((id, f::text(row, "space_id").unwrap_or_default())),
        }
        if let Some(entity) = f::text(row, "entity_id") {
            entities.insert((kind.clone(), entity), id);
        }
        tree.kinds.insert(id, kind);
    }
    let node = |row: &rusqlite::Row, kind: &str| {
        f::integer(row, "node_id").or_else(|| entities.get(&(kind.to_owned(), f::text(row, "id")?)).copied())
    };
    if f::table_exists(db, "tab_groups")? {
        let mut groups = db.prepare("SELECT * FROM tab_groups")?;
        let mut rows = groups.query([])?;
        while let Some(row) = rows.next()? {
            let Some(id) = node(row, "group") else { continue };
            let icon = f::text(row, "icon").and_then(|icon| string(f::parse_json(icon.as_bytes())?.get("emoji")));
            let title = f::text(row, "title").and_then(|title| f::trimmed(&title));
            tree.groups.insert(id, (title, icon.map(|emoji| emoji_icon(&emoji))));
        }
    }
    if f::table_exists(db, "content_panes")? && f::table_exists(db, "web_contents")? {
        let mut panes = db.prepare(
            "SELECT content_panes.*, web_contents.url AS page_url, web_contents.title AS page_title
             FROM content_panes JOIN web_contents ON web_contents.content_pane_id = content_panes.id",
        )?;
        let mut rows = panes.query([])?;
        while let Some(row) = rows.next()? {
            let url = f::text(row, "page_url").filter(|url| url.starts_with("http://") || url.starts_with("https://"));
            let (Some(id), Some(url_string)) = (node(row, "content_pane"), url) else { continue };
            let text = |column| f::text(row, column).and_then(|text| f::trimmed(&text));
            let page = CoreImportedSidebarNode::Tab {
                title: text("custom_title"),
                saved_title: text("page_title"),
                url_string,
            };
            tree.pages.insert(id, page);
        }
    }
    let mut names: Vec<(String, Option<String>)> = Vec::new();
    if f::table_exists(db, "spaces")? {
        let mut spaces = db.prepare("SELECT * FROM spaces ORDER BY creation_date, id")?;
        let mut rows = spaces.query([])?;
        while let Some(row) = rows.next()? {
            let title = f::text(row, "title").and_then(|title| f::trimmed(&title));
            names.push((f::text(row, "id").unwrap_or_default(), title));
        }
    }
    for (_, space) in &tree.containers {
        if !names.iter().any(|(id, _)| id == space) {
            names.push((space.clone(), None));
        }
    }
    Ok(tree.tabs(&names))
}

impl Tree {
    fn tabs(&self, spaces: &[(String, Option<String>)]) -> ProfileTabs {
        let mut result = ProfileTabs::default();
        for (space, title) in spaces {
            let of_kind = |kind: &str| -> Vec<CoreImportedSidebarNode> {
                let own = self.containers.iter().filter(|(id, of)| of == space && self.kinds[id] == kind);
                own.flat_map(|(id, _)| self.nodes(*id, 0, &mut HashSet::new())).collect()
            };
            result.favorites.extend(flatten_tabs(of_kind("favorites")));
            let pinned = of_kind("pinned_container");
            if pinned.is_empty() {
                continue;
            }
            if title.is_none() {
                result.pinned.extend(pinned);
            } else {
                result.spaces.push(CoreImportedSpace {
                    title: title.clone(),
                    icon: None,
                    pinned,
                    theme: None,
                    profile_directory: None,
                });
            }
        }
        result
    }

    fn nodes(&self, parent: i64, depth: usize, seen: &mut HashSet<i64>) -> Vec<CoreImportedSidebarNode> {
        if depth > MAXIMUM_DEPTH || !seen.insert(parent) {
            return Vec::new();
        }
        let mut result = Vec::new();
        for id in self.children.get(&parent).into_iter().flatten() {
            match self.kinds[id].as_str() {
                "content_pane" => result.extend(self.pages.get(id).cloned()),
                "group" => {
                    let (title, icon) = self.groups.get(id).cloned().unwrap_or_default();
                    let children = self.nodes(*id, depth + 1, seen);
                    result.push(CoreImportedSidebarNode::Folder { title, icon, children });
                }
                _ => result.extend(self.nodes(*id, depth + 1, seen)),
            }
        }
        result
    }
}

// MARK: - Before `tabs.db`

fn early_favorites(profile_directory: &Path, folder: &str) -> Vec<CoreImportedSidebarNode> {
    let file = profile_directory.ancestors().nth(2).map(|folder| folder.join("StorableProfileContainers.json"));
    let root = file.and_then(|file| f::contents(&file)).as_deref().and_then(f::parse_json);
    f::list(root.as_ref().and_then(|root| root.get("containers")))
        .iter()
        .filter(|entry| {
            f::string(entry.pointer("/id/profileID")) == Some(folder)
                && entry.pointer("/id/container/favorites").is_some()
        })
        .flat_map(|entry| f::list(entry.get("tabs")))
        .flat_map(|tab| f::list(tab.get("contents")))
        .filter_map(|content| {
            let page = content.pointer("/variant/webContent/_0")?;
            tab(page.get("url"), None, page.get("title"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use aes::cipher::BlockEncryptMut;

    use super::super::chromium_session::fixture::Folder;
    use super::*;

    /// Not in the bindings.
    const SQLITE_FCNTL_RESERVE_BYTES: std::ffi::c_int = 38;
    const ROOT: [u8; 16] = [7; 16];
    const FILE_SALT: [u8; SALT] = [0x51; SALT];

    fn seal(pages: &Pages, page: &[u8], number: u32) -> Vec<u8> {
        let start = if number == 1 { SALT } else { 0 };
        let vector = [number as u8; VECTOR];
        let text = &page[start..PAGE - CODE - VECTOR];
        let encryptor = cbc::Encryptor::<aes::Aes256>::new_from_slices(&pages.key, &vector).unwrap();
        let mut sealed = encryptor.encrypt_padded_vec_mut::<NoPadding>(text);
        sealed.extend(vector);
        let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(&pages.code_key).unwrap();
        mac.update(&sealed);
        mac.update(&number.to_le_bytes());
        sealed.extend(mac.finalize().into_bytes());
        if number == 1 { [&FILE_SALT[..], &sealed].concat() } else { sealed }
    }

    /// Runs `written` on a plain database, then `logged` with the log kept, and leaves both files sealed in `profile`.
    fn sealed_database(profile: &Path, written: &str, logged: &str) {
        let plain = profile.join("plain.db");
        let db = Connection::open(&plain).unwrap();
        let mut reserved: std::ffi::c_int = 80;
        // SAFETY: the handle is open and `reserved` outlives the call, which reads and writes one int.
        unsafe {
            rusqlite::ffi::sqlite3_file_control(
                db.handle(),
                c"main".as_ptr(),
                SQLITE_FCNTL_RESERVE_BYTES,
                (&raw mut reserved).cast(),
            );
        }
        db.execute_batch("PRAGMA page_size = 4096; PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;").unwrap();
        db.execute_batch(written).unwrap();
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        db.execute_batch(logged).unwrap();
        let folder = profile.file_name().unwrap().to_str().unwrap();
        let pages = Pages::new(&database_key(&ROOT, &format!("profile/{folder}/tabs")), &FILE_SALT);
        let data = std::fs::read(&plain).unwrap();
        assert_eq!(data[20], 80, "SQLite keeps room for the seal");
        let sealed: Vec<u8> =
            data.chunks(PAGE).zip(1..).flat_map(|(page, number)| seal(&pages, page, number)).collect();
        std::fs::write(profile.join(DATABASE), sealed).unwrap();
        let log = std::fs::read(profile.join("plain.db-wal")).unwrap_or_default();
        if !log.is_empty() {
            let mut sealed = log[..WAL_HEADER].to_vec();
            for frame in log[WAL_HEADER..].chunks(FRAME_HEADER + PAGE) {
                let number = u32::from_be_bytes(frame[..4].try_into().unwrap());
                sealed.extend(&frame[..FRAME_HEADER]);
                sealed.extend(seal(&pages, &frame[FRAME_HEADER..], number));
            }
            std::fs::write(profile.join("tabs.db-wal"), sealed).unwrap();
        }
    }

    const SCHEMA: &str = r#"
        CREATE TABLE nodes(id INTEGER PRIMARY KEY, kind TEXT, entity_id TEXT, parent_id INTEGER, space_id TEXT,
            "order" REAL, deleted_at REAL);
        CREATE TABLE tab_groups(id TEXT, title TEXT, icon TEXT, theme TEXT);
        CREATE TABLE content_panes(id TEXT, custom_title TEXT);
        CREATE TABLE web_contents(id TEXT, content_pane_id TEXT, url TEXT, title TEXT);
        CREATE TABLE spaces(id TEXT, title TEXT, theme TEXT, creation_date REAL);
        INSERT INTO nodes VALUES
            (1, 'favorites', NULL, NULL, 'work', 0, NULL), (2, 'pinned_container', NULL, NULL, 'work', 1, NULL),
            (3, 'window', NULL, NULL, 'work', 2, NULL), (4, 'pinned_container', NULL, NULL, NULL, 3, NULL),
            (10, 'tab', 't1', 1, NULL, 0, NULL), (11, 'content_pane', 'p1', 10, NULL, 0, NULL),
            (20, 'group', 'g1', 2, NULL, 2, NULL), (21, 'tab', 't2', 20, NULL, 0, NULL),
            (22, 'content_pane', 'p2', 21, NULL, 0, NULL),
            (30, 'tab', 't3', 3, NULL, 0, NULL), (31, 'content_pane', 'p3', 30, NULL, 0, NULL),
            (40, 'tab', 't4', 4, NULL, 0, NULL), (41, 'content_pane', 'p4', 40, NULL, 0, NULL);
        INSERT INTO tab_groups VALUES ('g1', 'Reading', '{"emoji":"📚"}', NULL);
        INSERT INTO content_panes VALUES ('p1', NULL), ('p2', 'My name'), ('p3', NULL), ('p4', NULL);
        INSERT INTO web_contents VALUES ('w1', 'p1', 'https://favorite.example/', 'Favorite'),
            ('w2', 'p2', 'https://grouped.example/', 'Grouped'), ('w3', 'p3', 'https://open.example/', 'Open'),
            ('w4', 'p4', 'https://loose.example/', 'Loose');
        INSERT INTO spaces VALUES ('work', 'Work', NULL, 1);
    "#;

    fn page(title: Option<&str>, saved_title: &str, url: &str) -> CoreImportedSidebarNode {
        CoreImportedSidebarNode::Tab {
            title: title.map(Into::into),
            saved_title: Some(saved_title.into()),
            url_string: url.into(),
        }
    }

    #[test]
    fn a_sealed_database_and_its_log_give_the_sidebar() {
        let folder = Folder::new("dia");
        let profile = folder.0.join("Profile 1");
        std::fs::create_dir_all(&profile).unwrap();
        let logged = r"
            INSERT INTO nodes VALUES (50, 'tab', 't5', 2, NULL, 1, NULL), (51, 'content_pane', 'p5', 50, NULL, 0, NULL),
                (60, 'tab', 't6', 2, NULL, 0, 123.0), (61, 'content_pane', 'p6', 60, NULL, 0, NULL);
            INSERT INTO content_panes VALUES ('p5', NULL), ('p6', NULL);
            INSERT INTO web_contents VALUES ('w5', 'p5', 'https://logged.example/', 'Logged'),
                ('w6', 'p6', 'https://deleted.example/', 'Deleted');
        ";
        sealed_database(&profile, SCHEMA, logged);
        assert!(needs_key(&profile));

        let tabs = profile_tabs(&profile, Some(&ChromiumKeys::Mac(ROOT.to_vec())));
        assert_eq!(tabs.favorites, [page(None, "Favorite", "https://favorite.example/")]);
        assert_eq!(tabs.pinned, [page(None, "Loose", "https://loose.example/")]);
        assert_eq!(tabs.spaces.len(), 1);
        assert_eq!(tabs.spaces[0].title.as_deref(), Some("Work"));
        assert_eq!(
            tabs.spaces[0].pinned,
            [
                page(None, "Logged", "https://logged.example/"),
                CoreImportedSidebarNode::Folder {
                    title: Some("Reading".into()),
                    icon: Some(emoji_icon("📚")),
                    children: vec![page(Some("My name"), "Grouped", "https://grouped.example/")],
                },
            ]
        );
        // Another key, or none, opens nothing.
        assert!(profile_tabs(&profile, Some(&ChromiumKeys::Mac(vec![8; 16]))).is_empty());
        assert!(profile_tabs(&profile, None).is_empty());
    }

    #[test]
    fn an_unfinished_transaction_stays_out() {
        let folder = Folder::new("dia-cut");
        let profile = folder.0.join("Default");
        std::fs::create_dir_all(&profile).unwrap();
        sealed_database(&profile, SCHEMA, "UPDATE spaces SET title = 'Later';");
        let log = profile.join("tabs.db-wal");
        let mut data = std::fs::read(&log).unwrap();
        for frame in data[WAL_HEADER..].chunks_mut(FRAME_HEADER + PAGE) {
            frame[4..8].fill(0);
        }
        std::fs::write(&log, data).unwrap();
        let tabs = profile_tabs(&profile, Some(&ChromiumKeys::Mac(ROOT.to_vec())));
        assert_eq!(tabs.spaces[0].title.as_deref(), Some("Work"));
    }

    #[test]
    fn versions_before_the_database_give_their_favorites() {
        let folder = Folder::new("dia-early");
        let profile = folder.0.join("User Data/Default");
        std::fs::create_dir_all(&profile).unwrap();
        let content = |url: &str| serde_json::json!({"contents": [{"variant": {"webContent": {"_0": {"url": url, "title": "A"}}}}]});
        let containers = serde_json::json!({"version": 1, "containers": [
            {"id": {"profileID": "Default", "container": {"favorites": {}}}, "tabs": [content("https://a.example/")]},
            {"id": {"profileID": "Default", "container": {"window": {}}}, "tabs": [content("https://b.example/")]},
            {"id": {"profileID": "Profile 1", "container": {"favorites": {}}}, "tabs": [content("https://c.example/")]},
        ]});
        std::fs::write(folder.0.join("StorableProfileContainers.json"), containers.to_string()).unwrap();
        assert_eq!(profile_tabs(&profile, None).favorites, [page(None, "A", "https://a.example/")]);
    }
}
