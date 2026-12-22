//! The engine's own history, for the command bar and agents: Chromium's `History` database beside the
//! profile, pages imported from other browsers, and the pages this session showed, which the engine writes
//! only now and then. The engine may hold its databases locked; then reads answer at once from what is in
//! memory instead of waiting.

use crate::bytes::Bytes;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params_from_iter};
use serde_json::Value;

use super::CoreSearchIndex;
use super::text::{address_text, page_title};
use crate::import::CoreSearchDocument;
use crate::import::foundation as f;
use crate::sync::json::{Format, Json, Object};
use crate::web::components::{UrlComponents, percent_decode};
use crate::web::search_engine::CoreSearchEngine;

const MAXIMUM_INDEXED_PAGES: usize = 50_000;
const MAXIMUM_SESSION_PAGES: usize = 500;
/// How many more pages are read so that left-out ones don't empty the list.
pub const EXCLUDED_PAGE_ALLOWANCE: usize = 40;
const IMPORTED_FILE: &str = "OpenArcImportedHistory.json";
/// The pages the person took out of the command bar's suggestions.
const REMOVED_FILE: &str = "OpenArcRemovedSuggestions.json";
/// Seconds from 1601, Chromium's epoch, to 1970.
const WINDOWS_EPOCH_OFFSET: f64 = 11_644_473_600.0;
const HIDDEN_ADDRESSES: &str = "AND url NOT LIKE 'chrome://%'
  AND url NOT LIKE 'openarc://%'
  AND url NOT LIKE 'about:%'";

/// A visited page as a row shows it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreHistorySuggestion {
    pub title: String,
    /// The address after the title; `None` for a blank address.
    pub detail: Option<String>,
    pub url_string: String,
    /// The engine's saved icon of the page.
    pub icon: Option<Bytes>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |duration| duration.as_secs_f64())
}

fn canonical(text: &str) -> String {
    crate::sync::text::canonical(text).into_owned()
}

fn suggestion(document: &CoreSearchDocument) -> CoreHistorySuggestion {
    row(&document.title, &document.url_string)
}

fn row(title: &str, url: &str) -> CoreHistorySuggestion {
    CoreHistorySuggestion {
        title: page_title(title, url),
        detail: address_text(url),
        url_string: url.to_owned(),
        icon: None,
    }
}

/// A `LIKE` pattern that finds the text anywhere, with `\` escaping.
fn like_anywhere(query: &str) -> String {
    format!("%{}%", like_escaped(query))
}

fn like_escaped(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => pattern.push_str("\\\\"),
            '%' => pattern.push_str("\\%"),
            '_' => pattern.push_str("\\_"),
            character => pattern.push(character),
        }
    }
    pattern
}

/// `https://host/` for a page on that site.
fn origin_prefix(url: &str) -> Option<String> {
    let components = UrlComponents::parse(url)?;
    let scheme = components.scheme()?;
    let host = components.host().filter(|host| !host.is_empty())?;
    // A percent-decoded delimiter must not turn part of the host into a path, userinfo or port.
    if host.contains(['/', '\\', '?', '#', '@'])
        || (host.contains(':') && !components.percent_encoded_host().is_some_and(|host| host.starts_with('[')))
    {
        return None;
    }
    let port = components.port().map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}/"))
}

fn last_visit(microseconds: i64) -> f64 {
    if microseconds > 0 { microseconds as f64 / 1_000_000.0 - WINDOWS_EPOCH_OFFSET } else { 0.0 }
}

/// Opens a database for a read that never waits for a lock.
fn open_for_reading(path: &Path) -> rusqlite::Result<Connection> {
    let connection =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    connection.busy_timeout(Duration::ZERO)?;
    Ok(connection)
}

fn documents(
    connection: &Connection,
    sql: &str,
    arguments: Vec<rusqlite::types::Value>,
) -> rusqlite::Result<Vec<CoreSearchDocument>> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query(params_from_iter(arguments))?;
    let mut documents = Vec::new();
    while let Some(row) = rows.next()? {
        documents.push(CoreSearchDocument {
            title: f::text(row, "title").unwrap_or_default(),
            url_string: f::text(row, "url").unwrap_or_default(),
            visit_count: f::integer(row, "visit_count").unwrap_or(0),
            typed_count: f::integer(row, "typed_count").unwrap_or(0),
            last_visit: last_visit(f::integer(row, "last_visit_time").unwrap_or(0)),
        });
    }
    Ok(documents)
}

/// The newest pages of a History file, or `None` when it cannot be read.
fn load_documents(history: &Path, read_only: bool) -> Option<Vec<CoreSearchDocument>> {
    let flags = if read_only { OpenFlags::SQLITE_OPEN_READ_ONLY } else { OpenFlags::SQLITE_OPEN_READ_WRITE };
    let connection = Connection::open_with_flags(history, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    connection.busy_timeout(Duration::ZERO).ok()?;
    let sql = format!(
        "SELECT url, title, visit_count, typed_count, last_visit_time
        FROM urls
        WHERE hidden = 0
          {HIDDEN_ADDRESSES}
        ORDER BY last_visit_time DESC
        LIMIT {MAXIMUM_INDEXED_PAGES}"
    );
    let documents = documents(&connection, &sql, Vec::new()).ok()?;
    Some(documents.into_iter().filter(|document| !document.url_string.is_empty()).collect())
}

/// The engine keeps its History database locked while it runs, so this session's pages are read from a
/// copy: the file and its journal, which SQLite rolls back to the last commit when it opens the copy.
fn load_documents_from_copy(history: &Path) -> Option<Vec<CoreSearchDocument>> {
    let directory = std::env::temp_dir().join(format!("OpenArcHistory-{}", crate::sync::uuid::random()));
    fs::create_dir_all(&directory).ok()?;
    let result = (|| {
        let name = history.file_name()?;
        let copy = directory.join(name);
        fs::copy(history, &copy).ok()?;
        let mut journal_name = name.to_owned();
        journal_name.push("-journal");
        let journal = history.with_file_name(&journal_name);
        if f::exists(&journal) {
            let _ = fs::copy(&journal, directory.join(&journal_name));
        }
        // Never read the main file alone when newer commits live in the WAL.
        let wal = history.with_file_name("History-wal");
        if wal.exists() {
            fs::copy(&wal, directory.join("History-wal")).ok()?;
        }
        load_documents(&copy, false)
    })();
    let _ = fs::remove_dir_all(&directory);
    result
}

/// Pages imported from another browser, as `JSONEncoder` wrote `[BrowserSearchDocument]`.
fn read_imported(path: &Path) -> Option<Vec<CoreSearchDocument>> {
    let value = f::parse_json(&f::contents(path)?)?;
    value
        .as_array()?
        .iter()
        .map(|item| {
            let item = item.as_object()?;
            let number = |key: &str| item.get(key).and_then(Value::as_f64);
            let whole = |key: &str| f::int(item.get(key)).filter(|_| item.get(key).is_some_and(Value::is_number));
            Some(CoreSearchDocument {
                title: item.get("title")?.as_str()?.to_owned(),
                url_string: item.get("urlString")?.as_str()?.to_owned(),
                visit_count: whole("visitCount")?,
                typed_count: whole("typedCount")?,
                last_visit: number("lastVisit")?,
            })
        })
        .collect()
}

fn write_imported(path: &Path, documents: &[CoreSearchDocument]) -> Option<()> {
    let value = Json::Array(
        documents
            .iter()
            .map(|document| {
                Object::new()
                    .put("title", Json::string(&document.title))
                    .put("urlString", Json::string(&document.url_string))
                    .put("visitCount", Json::Int(document.visit_count))
                    .put("typedCount", Json::Int(document.typed_count))
                    .put("lastVisit", Json::Double(document.last_visit))
                    .build()
            })
            .collect(),
    );
    let bytes = value.write(Format::DEFAULT).ok()?;
    let temporary = path.with_extension("json.saving");
    fs::write(&temporary, bytes).ok()?;
    fs::rename(&temporary, path).ok()
}

#[derive(Clone, PartialEq)]
struct HistoryRevision {
    path: PathBuf,
    modified: SystemTime,
    wal: Option<(SystemTime, u64)>,
}

struct SessionPage {
    document: CoreSearchDocument,
    /// Chromium's own database takes over on the next write. Other engines never write it.
    awaiting_chromium: bool,
}

#[derive(Default)]
struct StoredPages {
    documents: Vec<CoreSearchDocument>,
    from_database: bool,
}

#[derive(Default)]
struct State {
    index: Option<Arc<CoreSearchIndex>>,
    /// Imported matches follow the actual profile rows in the search index.
    profile_rows: usize,
    revision: Option<HistoryRevision>,
    generation: u64,
    building: bool,
    /// Pages shown in this session, newest last, searched before the index.
    session: Vec<SessionPage>,
    session_index: Option<Arc<CoreSearchIndex>>,
    resolved_session: Option<Arc<CoreSearchIndex>>,
    session_urls: Arc<HashSet<String>>,
    /// Icons of pages shown recently, so typing doesn't reopen the icon database.
    icons: HashMap<String, Option<Vec<u8>>>,
    /// Pages taken out of the suggestions, by canonical address; read from their file when first needed.
    removed: Option<HashSet<String>>,
}

impl State {
    fn rebuild_session(&mut self) {
        self.resolved_session = None;
        // The same URL may be open in two engines. Keep both sources until
        // SQLite takes over Chromium's share, but expose one row per address.
        let mut documents: Vec<CoreSearchDocument> = Vec::new();
        let mut positions = HashMap::<&str, usize>::new();
        for page in self.session.iter().rev() {
            let doc = &page.document;
            if let Some(&position) = positions.get(doc.url_string.as_str()) {
                let visit = &mut documents[position];
                visit.visit_count = visit.visit_count.saturating_add(doc.visit_count);
            } else {
                positions.insert(&doc.url_string, documents.len());
                documents.push(doc.clone());
            }
        }
        self.session_urls = Arc::new(positions.keys().map(|url| (*url).to_owned()).collect());
        documents.reverse();
        self.session_index = Some(Arc::new(CoreSearchIndex::build(documents)));
    }

    fn invalidate_index(&mut self) {
        self.resolved_session = None;
        self.generation += 1;
        self.index = None;
        self.building = false;
    }

    // A new History file or a write can be a deletion. Never answer from the old
    // index while a new one is being built, or let an older reader put it back.
    fn observe_history(&mut self, revision: Option<HistoryRevision>) {
        if self.revision == revision {
            return;
        }
        self.revision = revision;
        self.invalidate_index();
        let before = self.session.len();
        self.session.retain(|page| !page.awaiting_chromium);
        if before != self.session.len() {
            self.rebuild_session();
        }
    }
}

/// A profile's history.
#[derive(uniffi::Object)]
pub struct CoreHistoryStore {
    profile_directories: Vec<PathBuf>,
    state: Arc<Mutex<State>>,
}

impl CoreHistoryStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The newest `History` file of the profile's folders.
    fn history_file(&self) -> Option<PathBuf> {
        self.profile_directories
            .iter()
            .map(|directory| directory.join("History"))
            .filter(|file| f::exists(file))
            .map(|file| (f::modification_date(&file).unwrap_or(f64::MIN), file))
            .reduce(|newest, next| if next.0 > newest.0 { next } else { newest })
            .map(|(_, file)| file)
    }

    fn imported_file(&self) -> Option<PathBuf> {
        let directory = match self.history_file() {
            Some(file) => file.parent().map(Path::to_path_buf),
            None => self.profile_directories.first().cloned(),
        };
        directory.map(|directory| directory.join(IMPORTED_FILE))
    }

    /// The pages best matching the typed text: this session's first, then the stored ones. Pages whose address
    /// starts with `excluded_prefix`, such as the search engine's results, are left out before the count.
    fn all_suggestions(
        &self,
        query: String,
        maximum: u32,
        excluded_prefix: Option<String>,
    ) -> Vec<CoreHistorySuggestion> {
        let query = f::trim(&query);
        let maximum = maximum as usize;
        if query.is_empty() || maximum == 0 {
            return Vec::new();
        }
        let include = |url: &str| excluded_prefix.as_deref().is_none_or(|prefix| !url.starts_with(prefix));
        let read_count = if excluded_prefix.is_none() { maximum } else { maximum + EXCLUDED_PAGE_ALLOWANCE };
        let (session_index, current) = self.session_snapshot(false);
        let session: Vec<CoreHistorySuggestion> = match session_index {
            Some(index) => index
                .search_where(query, maximum, now(), |document| include(&document.url_string))
                .into_iter()
                .map(|position| suggestion(&index.documents()[position]))
                .collect(),
            None => Vec::new(),
        };
        let session_urls: HashSet<String> =
            session.iter().map(|suggestion| canonical(&suggestion.url_string)).collect();
        let stored: Vec<CoreHistorySuggestion> = self
            .stored_suggestions(query, maximum, read_count + current.len(), &|url| {
                include(url) && !current.contains(url)
            })
            .into_iter()
            .filter(|suggestion| !session_urls.contains(&canonical(&suggestion.url_string)))
            .collect();
        self.with_icons(session.into_iter().chain(stored).take(maximum).collect())
    }

    /// The pages to offer before anything is typed, latest first.
    fn all_recent_suggestions(&self, maximum: u32) -> Vec<CoreHistorySuggestion> {
        let maximum = maximum as usize;
        if maximum == 0 {
            return Vec::new();
        }
        let stored = self.stored_recent(maximum);
        let pages = self.with_session_pages(stored, |_| true, maximum);
        self.with_icons(pages)
    }

    /// Recent pages whose address starts with `prefix`, latest first, one per title: a site search's earlier
    /// results.
    fn all_recent_suggestions_with_prefix(&self, prefix: String, maximum: u32) -> Vec<CoreHistorySuggestion> {
        let maximum = maximum as usize;
        if maximum == 0 || prefix.is_empty() {
            return Vec::new();
        }
        let removed = self.removed();
        let mut titles = HashSet::new();
        let mut urls = HashSet::new();
        // A hidden URL must not claim its title. Share the same filters across
        // the session and the stored rows, in the order they are offered.
        let mut include = |document: &CoreSearchDocument| {
            if !document.url_string.starts_with(&prefix) {
                return false;
            }
            let url = canonical(&document.url_string);
            !removed.contains(&url)
                && urls.insert(url)
                && titles.insert(canonical(&page_title(&document.title, &document.url_string)))
        };
        let mut pages = self.with_session_pages(Vec::new(), &mut include, maximum);
        if pages.len() < maximum {
            let read_limit = (maximum + removed.len().min(EXCLUDED_PAGE_ALLOWANCE)) * 4;
            let stored = self.stored_recent_with_prefix(&prefix, read_limit);
            pages.extend(stored.iter().filter(|doc| include(doc)).take(maximum - pages.len()).map(suggestion));
        }
        self.with_icons(pages)
    }

    fn removed_file(&self) -> Option<PathBuf> {
        self.imported_file().map(|file| file.with_file_name(REMOVED_FILE))
    }

    /// The pages taken out of the suggestions, read from their file the first time.
    fn removed(&self) -> HashSet<String> {
        let file = self.removed_file();
        let mut state = self.lock();
        state
            .removed
            .get_or_insert_with(|| {
                file.and_then(|file| fs::read(file).ok())
                    .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
                    .map(|urls| urls.into_iter().collect())
                    .unwrap_or_default()
            })
            .clone()
    }

    fn save_removed(&self, removed: &HashSet<String>) {
        let Some(file) = self.removed_file() else { return };
        let mut urls: Vec<&String> = removed.iter().collect();
        urls.sort();
        let Ok(bytes) = serde_json::to_vec(&urls) else { return };
        let temporary = file.with_extension("json.saving");
        if fs::write(&temporary, bytes).is_ok() {
            fs::rename(&temporary, &file).ok();
        }
    }

    /// `rows` without the pages taken out of the suggestions, at most `maximum`.
    fn without_removed(
        &self,
        maximum: usize,
        rows: impl FnOnce(usize) -> Vec<CoreHistorySuggestion>,
    ) -> Vec<CoreHistorySuggestion> {
        let removed = self.removed();
        if removed.is_empty() {
            return rows(maximum);
        }
        rows(maximum + removed.len().min(EXCLUDED_PAGE_ALLOWANCE))
            .into_iter()
            .filter(|row| !removed.contains(&canonical(&row.url_string)))
            .take(maximum)
            .collect()
    }

    fn with_icons(&self, mut suggestions: Vec<CoreHistorySuggestion>) -> Vec<CoreHistorySuggestion> {
        let urls: Vec<String> = suggestions.iter().map(|suggestion| suggestion.url_string.clone()).collect();
        self.load_icons(&urls);
        let state = self.lock();
        for suggestion in &mut suggestions {
            suggestion.icon = state.icons.get(&suggestion.url_string).cloned().flatten().map(Bytes);
        }
        suggestions
    }

    /// Chromium keeps page icons beside the history, so a row's icon needs no network. A locked database is
    /// asked again next time; its pages aren't taken as iconless.
    fn load_icons(&self, urls: &[String]) {
        let missing: Vec<String> = {
            let state = self.lock();
            urls.iter().filter(|url| !state.icons.contains_key(*url)).cloned().collect()
        };
        if missing.is_empty() {
            return;
        }
        let Some(history) = self.history_file() else { return };
        let path = history.with_file_name("Favicons");
        if !f::exists(&path) {
            return;
        }
        let Ok(connection) = open_for_reading(&path) else { return };
        let mut found = Vec::new();
        let mut sites = HashMap::new();
        for url in missing {
            match icon(&connection, &url, &mut sites) {
                Ok(icon) => found.push((url, icon)),
                Err(_) => break,
            }
        }
        self.lock().icons.extend(found);
    }

    /// This session's pages, newest first, then the stored ones not among them.
    fn with_session_pages(
        &self,
        stored: Vec<CoreHistorySuggestion>,
        mut include: impl FnMut(&CoreSearchDocument) -> bool,
        maximum: usize,
    ) -> Vec<CoreHistorySuggestion> {
        let session: Vec<CoreHistorySuggestion> = {
            let (index, _) = self.session_snapshot(false);
            index
                .iter()
                .flat_map(|index| index.documents().iter().rev())
                .filter(|document| include(document))
                .map(suggestion)
                .collect()
        };
        let urls: HashSet<String> = session.iter().map(|suggestion| canonical(&suggestion.url_string)).collect();
        session
            .into_iter()
            .chain(stored.into_iter().filter(|suggestion| !urls.contains(&canonical(&suggestion.url_string))))
            .take(maximum)
            .collect()
    }

    /// The indexed pages, newest first, for when the database itself is locked.
    fn indexed_pages(
        &self,
        include: impl FnMut(&&CoreSearchDocument) -> bool,
        maximum: usize,
    ) -> Vec<CoreHistorySuggestion> {
        let Some(index) = self.lock().index.clone() else { return Vec::new() };
        let mut documents: Vec<&CoreSearchDocument> = index.documents().iter().filter(include).collect();
        documents
            .sort_by(|left, right| right.last_visit.partial_cmp(&left.last_visit).unwrap_or(std::cmp::Ordering::Equal));
        self.with_icons(documents.into_iter().take(maximum).map(suggestion).collect())
    }

    fn stored_recent(&self, maximum: usize) -> Vec<CoreHistorySuggestion> {
        let Some(history) = self.history_file() else { return Vec::new() };
        let read = || -> rusqlite::Result<Vec<CoreSearchDocument>> {
            let connection = open_for_reading(&history)?;
            let sql = format!(
                "SELECT url, title FROM urls
                WHERE hidden = 0
                  AND url NOT LIKE 'chrome-extension://%'
                  {HIDDEN_ADDRESSES}
                ORDER BY last_visit_time DESC
                LIMIT ?"
            );
            documents(&connection, &sql, vec![(maximum as i64).into()])
        };
        match read() {
            Ok(documents) => self.with_icons(
                documents.iter().filter(|document| !document.url_string.is_empty()).map(suggestion).collect(),
            ),
            // The engine holds the file locked once it has written to it this session: the index, or while that
            // is still being read (a window that just opened, as a Blank Window's bar asks at once), a copy of the
            // file read now, as the index reads it.
            Err(_) if self.lock().index.is_some() => {
                self.indexed_pages(|document| !document.url_string.starts_with("chrome-extension://"), maximum)
            }
            Err(_) => {
                let documents = load_documents_from_copy(&history).unwrap_or_default();
                self.with_icons(
                    documents
                        .iter()
                        .filter(|document| !document.url_string.starts_with("chrome-extension://"))
                        .take(maximum)
                        .map(suggestion)
                        .collect(),
                )
            }
        }
    }

    fn stored_recent_with_prefix(&self, prefix: &str, maximum: usize) -> Vec<CoreSearchDocument> {
        let Some(history) = self.history_file() else { return Vec::new() };
        let read = || -> rusqlite::Result<Vec<CoreSearchDocument>> {
            let connection = open_for_reading(&history)?;
            documents(
                &connection,
                "SELECT url, title FROM urls
                WHERE hidden = 0 AND url LIKE ? ESCAPE '\\'
                ORDER BY last_visit_time DESC
                LIMIT ?",
                vec![format!("{}%", like_escaped(prefix)).into(), (maximum as i64).into()],
            )
        };
        read().unwrap_or_else(|_| {
            let Some(index) = self.lock().index.clone() else { return Vec::new() };
            let mut documents: Vec<_> =
                index.documents().iter().filter(|doc| doc.url_string.starts_with(prefix)).collect();
            documents.sort_by(|a, b| b.last_visit.total_cmp(&a.last_visit));
            documents.into_iter().take(maximum).cloned().collect()
        })
    }

    fn stored_suggestions(
        &self,
        query: &str,
        maximum: usize,
        read_count: usize,
        include: &dyn Fn(&str) -> bool,
    ) -> Vec<CoreHistorySuggestion> {
        let Some(history) = self.history_file() else { return Vec::new() };
        let index = self.lock().index.clone();
        if let Some(index) = index {
            let found: Vec<CoreHistorySuggestion> = index
                .search_where(query, maximum, now(), |document| include(&document.url_string))
                .into_iter()
                .map(|position| suggestion(&index.documents()[position]))
                .collect();
            return self.with_icons(found);
        }
        let read = || -> rusqlite::Result<Vec<CoreSearchDocument>> {
            let connection = open_for_reading(&history)?;
            let pattern = like_anywhere(query);
            let sql = format!(
                "SELECT url, title FROM urls
                WHERE hidden = 0
                  AND (url LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')
                  {HIDDEN_ADDRESSES}
                ORDER BY typed_count DESC, visit_count DESC, last_visit_time DESC
                LIMIT ?"
            );
            documents(&connection, &sql, vec![pattern.clone().into(), pattern.into(), (read_count as i64).into()])
        };
        let Ok(documents) = read() else { return Vec::new() };
        let pages: Vec<CoreHistorySuggestion> = documents
            .iter()
            .filter(|document| !document.url_string.is_empty() && include(&document.url_string))
            .map(suggestion)
            .take(maximum)
            .collect();
        self.with_icons(pages)
    }

    /// Resolve the latest title before matching. A Chromium write can be newer
    /// than the in-memory visit to the same address in another engine. Cache
    /// only this view, so deleting the saved row restores the session title.
    fn session_snapshot(&self, counts: bool) -> (Option<Arc<CoreSearchIndex>>, Arc<HashSet<String>>) {
        let (index, urls, generation) = {
            let state = self.lock();
            let urls = state.session_urls.clone();
            if let Some(resolved) = &state.resolved_session {
                return (Some(resolved.clone()), urls);
            }
            let Some(index) = &state.session_index else { return (None, urls) };
            if urls.is_empty()
                || state.revision.is_none()
                || (!counts && state.session.iter().all(|page| page.awaiting_chromium))
            {
                return (Some(index.clone()), urls);
            }
            (index.clone(), urls, state.generation)
        };
        let mut documents = index.documents().to_vec();
        // The index may be capped. Retry a locked read even if some matches were cached.
        let from_database = self.include_prior_visits(&mut documents, &urls);
        documents.sort_by(|a, b| a.last_visit.total_cmp(&b.last_visit));
        let resolved = Arc::new(CoreSearchIndex::build(documents));
        let mut state = self.lock();
        if from_database
            && state.generation == generation
            && state.session_index.as_ref().is_some_and(|current| Arc::ptr_eq(current, &index))
        {
            state.resolved_session = Some(resolved.clone());
        }
        (Some(resolved), urls)
    }

    /// Match pending visits by address independently of the requested limit
    /// and query. The old title can differ from the one the page shows now.
    fn include_prior_visits(&self, session: &mut [CoreSearchDocument], urls: &HashSet<String>) -> bool {
        // At most MAXIMUM_SESSION_PAGES bound parameters, even on an empty query.
        let placeholders = vec!["?"; urls.len()].join(",");
        let prior = self.stored_pages(
            &format!("url IN ({placeholders})"),
            urls.iter().cloned().map(Into::into).collect(),
            "last_visit_time DESC",
            urls.len(),
            |doc| urls.contains(&doc.url_string),
        );
        let from_database = prior.from_database;
        let prior: HashMap<_, _> = prior.documents.iter().map(|doc| (doc.url_string.as_str(), doc)).collect();
        // A commit may land between the revision check and this read. Count
        // only the session-only share if SQLite already has the Chromium visit.
        let state = self.lock();
        let pending: HashMap<_, _> = state
            .session
            .iter()
            .filter(|page| page.awaiting_chromium)
            .map(|page| (page.document.url_string.as_str(), &page.document))
            .collect();
        for doc in session {
            // A URL row with no last visit has no dated navigation to add.
            if let Some(old) = prior.get(doc.url_string.as_str()).filter(|old| old.last_visit > 0.0) {
                if let Some(chrome) = pending.get(doc.url_string.as_str())
                    && chrome.last_visit <= old.last_visit
                {
                    doc.visit_count = (doc.visit_count - chrome.visit_count).max(0);
                }
                if old.last_visit > doc.last_visit {
                    doc.title.clone_from(&old.title);
                    doc.last_visit = old.last_visit;
                }
                doc.visit_count = doc.visit_count.saturating_add(old.visit_count);
                doc.typed_count = old.typed_count;
            }
        }
        from_database
    }

    /// Pages with their counts, from the database or, while it is locked, the index's latest.
    fn stored_pages(
        &self,
        condition: &str,
        arguments: Vec<rusqlite::types::Value>,
        order: &str,
        maximum: usize,
        include_locked: impl Fn(&CoreSearchDocument) -> bool,
    ) -> StoredPages {
        let Some(history) = self.history_file() else { return StoredPages::default() };
        let read = || -> rusqlite::Result<Vec<CoreSearchDocument>> {
            let connection = open_for_reading(&history)?;
            let sql = format!(
                "SELECT url, title, visit_count, typed_count, last_visit_time
                FROM urls
                WHERE hidden = 0
                  AND url NOT LIKE 'chrome-extension://%'
                  {HIDDEN_ADDRESSES}
                  AND {condition}
                ORDER BY {order}
                LIMIT ?"
            );
            let mut arguments = arguments.clone();
            arguments.push((maximum as i64).into());
            documents(&connection, &sql, arguments)
        };
        if let Ok(documents) = read() {
            return StoredPages { documents, from_database: true };
        }
        let (index, profile_rows) = {
            let state = self.lock();
            let Some(index) = state.index.clone() else { return StoredPages::default() };
            (index, state.profile_rows)
        };
        let mut documents: Vec<CoreSearchDocument> = index
            .documents()
            .iter()
            .take(profile_rows)
            .filter(|doc| !doc.url_string.starts_with("chrome-extension://") && include_locked(doc))
            .cloned()
            .collect();
        documents
            .sort_by(|left, right| right.last_visit.partial_cmp(&left.last_visit).unwrap_or(std::cmp::Ordering::Equal));
        documents.truncate(maximum);
        StoredPages { documents, from_database: false }
    }
}

/// A page with an exact mapping always wins, even after a fallback on the same site.
/// The caller only shares site results across a single read of one profile.
fn icon(
    connection: &Connection,
    url: &str,
    sites: &mut HashMap<String, Option<Vec<u8>>>,
) -> rusqlite::Result<Option<Vec<u8>>> {
    if let Some(own) = own_icon(connection, url)? {
        return Ok(Some(own));
    }
    site_icon(connection, url, sites)
}

/// Probe only the URL index. The highest rowid estimates table size. A sparse rowid space can only
/// change the query plan, never which favicon wins. Avoid random table lookups for a dominant site.
const DENSE_SITE: &str = "SELECT 1 FROM icon_mapping WHERE page_url >= ?1 AND page_url < ?2
    LIMIT 1 OFFSET (SELECT COALESCE(MAX(rowid) / 4, 0) FROM icon_mapping)";

/// '/' and '0' are consecutive in Chromium's UTF-8 index. Keep the exact prefix check inside the
/// range for other collations and encodings. A tie goes to the first mapping, then the first bitmap.
const SITE_ICON: &str = "SELECT b.image_data
    FROM (SELECT icon_id, MIN(rowid) AS first FROM icon_mapping
          WHERE page_url >= ?1 AND page_url < ?2 AND substr(page_url, 1, length(?1)) = ?1
          GROUP BY icon_id) m
    JOIN favicons f ON f.id = m.icon_id
    JOIN favicon_bitmaps b ON b.icon_id = f.id
    WHERE f.icon_type = 1
    ORDER BY b.width DESC, m.first, b.rowid LIMIT 1";

const DENSE_SITE_ICON: &str = "SELECT b.image_data
    FROM icon_mapping m NOT INDEXED
    JOIN favicons f ON f.id = m.icon_id
    JOIN favicon_bitmaps b ON b.icon_id = f.id
    WHERE substr(m.page_url, 1, length(?1)) = ?1 AND f.icon_type = 1
    ORDER BY b.width DESC, m.rowid, b.rowid LIMIT 1";

fn site_icon(
    connection: &Connection,
    url: &str,
    sites: &mut HashMap<String, Option<Vec<u8>>>,
) -> rusqlite::Result<Option<Vec<u8>>> {
    let Some(prefix) = origin_prefix(url) else { return Ok(None) };
    if let Some(icon) = sites.get(&prefix) {
        return Ok(icon.clone());
    }
    let lookup = |prefix: &str| {
        let end = format!("{}0", prefix.strip_suffix('/').unwrap_or(prefix));
        let range = [prefix, end.as_str()];
        let read = |row: &rusqlite::Row<'_>| Ok(f::blob(row, "image_data"));
        let result = if connection.prepare_cached(DENSE_SITE)?.exists(range)? {
            connection.prepare_cached(DENSE_SITE_ICON)?.query_row([prefix], read)
        } else {
            connection.prepare_cached(SITE_ICON)?.query_row(range, read)
        };
        result.optional().map(Option::flatten)
    };
    let mut image = lookup(&prefix)?;
    // Preserve an existing Unicode mapping. Chromium usually records IDNs in Punycode.
    if image.is_none()
        && !prefix.is_ascii()
        && let Some(encoded) = UrlComponents::parse(&prefix).and_then(|site| site.string())
        && encoded != prefix
    {
        image = lookup(&encoded)?;
    }
    sites.insert(prefix, image.clone());
    Ok(image)
}

/// The page's own favicon before touch icons, and nothing for a page without one.
fn own_icon(connection: &Connection, url: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    Ok(connection
        .prepare_cached(
            "SELECT b.image_data
            FROM favicon_bitmaps b
            JOIN icon_mapping m ON m.icon_id = b.icon_id
            JOIN favicons f ON f.id = b.icon_id
            WHERE m.page_url = ?
            ORDER BY f.icon_type = 1 DESC, b.width DESC
            LIMIT 1",
        )?
        .query_row([url], |row| Ok(f::blob(row, "image_data")))
        .optional()?
        .flatten())
}

impl CoreHistoryStore {
    /// The page's own saved icon, without its site's for a page that has none: a sidebar row of a page without an
    /// icon shows the plain square, as the Mac app's rows do.
    pub fn page_own_icon(&self, url: &str) -> Option<Vec<u8>> {
        let path = self.history_file()?.with_file_name("Favicons");
        if !f::exists(&path) {
            return None;
        }
        own_icon(&open_for_reading(&path).ok()?, url).ok().flatten()
    }

    /// Forgets that the profile had no icon for these pages, so the next `page_icons` reads the database again: the
    /// engine records a site's icon some seconds after its page showed it.
    pub fn forget_missing_icons(&self, url_strings: &[String]) {
        let mut state = self.lock();
        for url in url_strings {
            if state.icons.get(url).is_some_and(Option::is_none) {
                state.icons.remove(url);
            }
        }
    }
}

#[uniffi::export]
impl CoreHistoryStore {
    /// The history of the profile kept in the newest of these folders.
    #[uniffi::constructor]
    pub fn new(profile_directories: Vec<String>) -> Arc<Self> {
        Arc::new(Self {
            profile_directories: profile_directories.into_iter().map(PathBuf::from).collect(),
            state: Arc::new(Mutex::new(State::default())),
        })
    }

    /// The pages best matching the typed text: this session's first, then the stored ones. Pages whose address
    /// starts with `excluded_prefix`, such as the search engine's results, are left out before the count; so are
    /// pages taken out of the suggestions.
    pub fn suggestions(
        &self,
        query: String,
        maximum: u32,
        excluded_prefix: Option<String>,
    ) -> Vec<CoreHistorySuggestion> {
        self.refresh_if_cached();
        self.without_removed(maximum as usize, |maximum| self.all_suggestions(query, maximum as u32, excluded_prefix))
    }

    /// The pages to offer before anything is typed, latest first.
    pub fn recent_suggestions(&self, maximum: u32) -> Vec<CoreHistorySuggestion> {
        self.refresh_if_cached();
        self.without_removed(maximum as usize, |maximum| self.all_recent_suggestions(maximum as u32))
    }

    /// Recent pages whose address starts with `prefix`, latest first, one per title: a site search's earlier
    /// results.
    pub fn recent_suggestions_with_prefix(&self, prefix: String, maximum: u32) -> Vec<CoreHistorySuggestion> {
        self.refresh_if_cached();
        self.all_recent_suggestions_with_prefix(prefix, maximum)
    }

    /// Takes a page out of the command bar's suggestions, as Shift-Delete or a row's × does, until it is visited
    /// again. The engine's own history keeps it.
    pub fn remove_page(&self, url_string: String) {
        let key = canonical(&url_string);
        if key.is_empty() {
            return;
        }
        let mut removed = self.removed();
        // Only suggestion queries consult this set. Keep session-only visits
        // available in History, just like visits already committed to disk.
        removed.insert(key);
        self.lock().removed = Some(removed.clone());
        self.save_removed(&removed);
    }

    /// The latest searches with `engine`, newest first and each once whatever its case: the search text of the
    /// engine's results pages in the history, as the command bar's magnifier menu lists them.
    pub fn recent_searches(&self, engine: CoreSearchEngine, maximum: u32) -> Vec<String> {
        let (_, _, parameter) = engine.results_page();
        let prefix = crate::web::search_engine::search_results_prefix(engine);
        let mut seen = HashSet::new();
        self.recent_suggestions_with_prefix(prefix, maximum.saturating_mul(3))
            .into_iter()
            .filter_map(|page| {
                let items = UrlComponents::parse(&page.url_string)?.percent_encoded_query_items()?;
                let value = items.into_iter().find(|item| item.name == parameter)?.value?;
                Some(percent_decode(&value, &[])?.trim().to_owned())
            })
            .filter(|text| !text.is_empty() && seen.insert(text.to_lowercase()))
            .take(maximum as usize)
            .collect()
    }

    /// Keeps pages from another browser searchable beside this one's history.
    pub fn import_documents(&self, documents: Vec<CoreSearchDocument>) {
        let Some(file) = self.imported_file() else { return };
        if write_imported(&file, &documents).is_none() {
            return;
        }
        self.lock().invalidate_index();
        self.prepare_search_index();
    }

    /// Reads the newest pages on another thread, so typing doesn't wait for the disk. A file that hasn't
    /// changed since the last read keeps the index it has.
    pub fn prepare_search_index(&self) {
        let (history, generation) = {
            let mut state = self.lock();
            state.observe_history(self.history_revision());
            let Some(history) = state.revision.as_ref().map(|revision| revision.path.clone()) else { return };
            if state.building || state.index.is_some() {
                return;
            }
            state.building = true;
            (history, state.generation)
        };
        let imported = self.imported_file();
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let own = load_documents(&history, true).or_else(|| load_documents_from_copy(&history));
            let index = own.map(|own| {
                let profile_rows = own.len();
                let urls: HashSet<String> = own.iter().map(|document| canonical(&document.url_string)).collect();
                let imported = imported.as_deref().and_then(read_imported).unwrap_or_default();
                let documents: Vec<CoreSearchDocument> = own
                    .into_iter()
                    .chain(imported.into_iter().filter(|document| !urls.contains(&canonical(&document.url_string))))
                    .collect();
                (Arc::new(CoreSearchIndex::build(documents)), profile_rows)
            });
            let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if state.generation != generation {
                return;
            }
            state.building = false;
            if let Some((index, profile_rows)) = index {
                state.profile_rows = profile_rows;
                state.resolved_session = None;
                state.index = Some(index);
                state.icons.clear();
            }
        });
    }

    /// Whether the history has been read into memory.
    pub fn has_search_index(&self) -> bool {
        self.lock().index.is_some()
    }

    /// Waits for a read of the history another thread is making, for tests.
    pub fn wait_for_search_index(&self) {
        for _ in 0..500 {
            if !self.lock().building {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A visit kept in memory for the session, including engines without a History file.
    pub fn note_visit(&self, title: String, url_string: String) {
        self.record_visit(title, url_string, false);
    }
}

impl CoreHistoryStore {
    // Core callers can ask for rows without an explicit warmup.
    fn refresh_if_cached(&self) {
        let mut state = self.lock();
        if state.revision.is_some() || !state.session.is_empty() {
            state.observe_history(self.history_revision());
        }
    }

    fn history_revision(&self) -> Option<HistoryRevision> {
        let path = self.history_file()?;
        let modified = fs::metadata(&path).ok()?.modified().ok()?;
        let wal = fs::metadata(path.with_file_name("History-wal"))
            .ok()
            .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        Some(HistoryRevision { path, modified, wal })
    }

    /// Bridge the delay before Chromium writes a navigation.
    pub fn note_chromium_visit(&self, title: String, url_string: String) {
        self.record_visit(title, url_string, true);
    }

    /// A title notification is not a visit. It can only rename a matching
    /// session row, without changing its rank, time, count or visibility.
    pub fn update_visit_title(&self, title: String, url: &str, awaiting_chromium: bool) {
        let mut state = self.lock();
        if let Some(page) =
            state.session.iter_mut().find(|p| p.awaiting_chromium == awaiting_chromium && p.document.url_string == url)
            && page.document.title != title
        {
            page.document.title = title;
            state.rebuild_session();
        }
    }

    fn record_visit(&self, title: String, url_string: String, awaiting_chromium: bool) {
        let scheme = f::url_scheme(&url_string).map(|scheme| f::lowercased(&scheme));
        if !matches!(scheme.as_deref(), Some("https" | "http")) {
            return;
        }
        // A page visited again may be suggested again.
        let key = canonical(&url_string);
        if self.removed().contains(&key) {
            let mut removed = self.removed();
            removed.remove(&key);
            self.lock().removed = Some(removed.clone());
            self.save_removed(&removed);
        }
        let mut state = self.lock();
        if awaiting_chromium {
            state.observe_history(self.history_revision());
        }
        let mut document = state
            .session
            .iter()
            .filter(|page| page.awaiting_chromium == awaiting_chromium)
            .map(|page| &page.document)
            .find(|document| crate::sync::text::same(&document.url_string, &url_string))
            .cloned()
            .unwrap_or(CoreSearchDocument {
                title: title.clone(),
                url_string: url_string.clone(),
                visit_count: 0,
                typed_count: 0,
                last_visit: 0.0,
            });
        // The shell filters repeated address notifications per live page.
        // Different pages can visit the same URL with the same title.
        state.session.retain(|existing| {
            existing.awaiting_chromium != awaiting_chromium
                || !crate::sync::text::same(&existing.document.url_string, &url_string)
        });
        document.title = title;
        document.visit_count += 1;
        document.last_visit = now();
        state.session.push(SessionPage { document, awaiting_chromium });
        let overflow = state.session.len().saturating_sub(MAXIMUM_SESSION_PAGES);
        state.session.drain(..overflow);
        state.rebuild_session();
    }
}

#[uniffi::export]
impl CoreHistoryStore {
    /// Visited pages with their visit counts and times, for agents: the best matches of `query`, or the
    /// latest pages when it is empty.
    pub fn pages(&self, query: String, maximum: u32) -> Vec<CoreSearchDocument> {
        let maximum = maximum as usize;
        if maximum == 0 {
            return Vec::new();
        }
        let trimmed = f::trim(&query);
        if trimmed.is_empty() {
            self.refresh_if_cached();
        } else {
            self.prepare_search_index();
        }
        let (session_index, current) = self.session_snapshot(true);
        let (session, stored) = if trimmed.is_empty() {
            let session: Vec<CoreSearchDocument> =
                session_index.iter().flat_map(|index| index.documents().iter().rev().cloned()).collect();
            (session, self.stored_pages("1", Vec::new(), "last_visit_time DESC", maximum, |_| true).documents)
        } else {
            let session = match session_index {
                Some(index) => index
                    .search_where(trimmed, maximum, now(), |_| true)
                    .into_iter()
                    .map(|position| index.documents()[position].clone())
                    .collect(),
                None => Vec::new(),
            };
            let index = self.lock().index.clone();
            let stored = match index {
                Some(index) => index
                    .search_where(trimmed, maximum, now(), |doc| !current.contains(&doc.url_string))
                    .into_iter()
                    .map(|position| index.documents()[position].clone())
                    .collect(),
                None => {
                    let pattern = like_anywhere(trimmed);
                    self.stored_pages(
                        "(url LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')",
                        vec![pattern.clone().into(), pattern.into()],
                        "typed_count DESC, visit_count DESC, last_visit_time DESC",
                        maximum + current.len(),
                        |doc| {
                            doc.title.to_lowercase().contains(&trimmed.to_lowercase())
                                || doc.url_string.to_lowercase().contains(&trimmed.to_lowercase())
                        },
                    )
                    .documents
                }
            };
            (session, stored)
        };
        let urls: HashSet<String> = session.iter().map(|document| canonical(&document.url_string)).collect();
        let mut pages: Vec<CoreSearchDocument> = session
            .into_iter()
            .chain(stored.into_iter().filter(|document| {
                !current.contains(&document.url_string) && !urls.contains(&canonical(&document.url_string))
            }))
            .collect();
        if trimmed.is_empty() {
            pages.sort_by(|left, right| {
                right.last_visit.partial_cmp(&left.last_visit).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        pages.truncate(maximum);
        pages
    }

    /// The engine's saved icons of these pages, by address; pages without one are left out.
    pub fn page_icons(&self, url_strings: Vec<String>) -> HashMap<String, Bytes> {
        self.load_icons(&url_strings);
        let state = self.lock();
        url_strings
            .into_iter()
            .filter_map(|url| state.icons.get(&url).cloned().flatten().map(|icon| (url, Bytes(icon))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_icon_db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE favicons(id INTEGER PRIMARY KEY, icon_type INTEGER);
             CREATE TABLE icon_mapping(page_url TEXT, icon_id INTEGER);
             CREATE INDEX icon_mapping_page_url_idx ON icon_mapping(page_url);
             CREATE TABLE favicon_bitmaps(icon_id INTEGER, width INTEGER, image_data BLOB);
             CREATE INDEX favicon_bitmaps_icon_id ON favicon_bitmaps(icon_id);
             INSERT INTO favicons VALUES (1,1), (2,1), (3,4), (4,1), (5,1);
             INSERT INTO favicon_bitmaps VALUES (1,16,X'01'), (2,32,X'02'), (3,180,X'03'), (4,32,X'04'), (5,64,X'05');
             INSERT INTO icon_mapping VALUES ('https://a_b.test/z',2), ('https://a_b.test/a',4),
                ('https://a_b.test/one',1), ('https://a_b.test/one',3), ('https://a_b.test/touch',3),
                ('https://axb.test/',5), ('https://a_b.test:80/',5), ('https://a_b.test.evil/',5),
                ('http://a_b.test/',5), ('https://a_b.test0/',5), ('https://xn--e1afmkfd.test/p',1);",
        )
        .unwrap();
        db
    }

    #[test]
    fn site_lookup_uses_the_exact_origin_and_matches_both_read_plans() {
        let db = test_icon_db();
        let get = |url: &str| site_icon(&db, url, &mut HashMap::new()).unwrap();
        assert_eq!(get("https://a_b.test/new"), Some(vec![2]));
        assert_eq!(get("https://a_b.test:8080/new"), None);
        assert_eq!(get("https://a_b.test%3A80/new"), None);
        assert_eq!(get("https://a_b.test%2Fz/new"), None);
        assert_eq!(get("https://пример.test/новая"), Some(vec![1]));
        assert_eq!(get("https://xn--e1afmkfd.test/new"), Some(vec![1]));
        assert_eq!(get("https://пример.test:443/"), None);
        db.execute("INSERT INTO icon_mapping VALUES ('https://пример.test/u',4)", []).unwrap();
        assert_eq!(get("https://пример.test/new"), Some(vec![4]));
        let range = ["https://a_b.test/", "https://a_b.test0"];
        let read = |row: &rusqlite::Row<'_>| row.get::<_, Vec<u8>>(0);
        assert_eq!(db.query_row(SITE_ICON, range, read).unwrap(), vec![2]);
        assert_eq!(db.query_row(DENSE_SITE_ICON, [range[0]], read).unwrap(), vec![2]);
        let sql = format!("EXPLAIN QUERY PLAN {SITE_ICON}");
        let mut plan = db.prepare(&sql).unwrap();
        assert!(
            plan.query_map(range, |row| row.get::<_, String>(3))
                .unwrap()
                .any(|line| line.unwrap().contains("icon_mapping_page_url_idx"))
        );
    }

    #[test]
    fn repeated_site_read_still_honors_an_exact_icon() {
        let db = test_icon_db();
        let mut sites = HashMap::new();
        let mut read = |url: &str| icon(&db, url, &mut sites).unwrap();
        assert_eq!(read("https://a_b.test/missing"), Some(vec![2]));
        assert_eq!(read("https://a_b.test/one"), Some(vec![1]));
        assert_eq!(read("https://a_b.test/second"), Some(vec![2]));
        assert_eq!(read("https://a_b.test/touch"), Some(vec![3]));
        assert_eq!(sites.len(), 1);
    }

    #[test]
    fn chromium_deletion_reaches_the_session_and_the_search_index() {
        for journal in ["DELETE", "WAL"] {
            check_deletion(journal);
        }
    }

    fn check_deletion(journal: &str) {
        let directory = std::env::temp_dir().join(crate::sync::uuid::random());
        fs::create_dir(&directory).unwrap();
        let history = directory.join("History");
        let engine = Connection::open(&history).unwrap();
        engine.pragma_update(None, "journal_mode", journal).unwrap();
        engine
            .execute_batch(
                "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER,
                                last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
             INSERT INTO urls VALUES ('https://example.test/kept', 'Kept', 1, 0, 13300000000000000, 0);",
            )
            .unwrap();
        let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
        let url = "https://example.test/forgotten";
        store.note_visit("Other engine".into(), "https://other.test/".into());
        store.note_chromium_visit("Loading".into(), url.into());
        store.update_visit_title("Forgotten".into(), url, true);
        assert_eq!(store.pages("forgotten".into(), 5).len(), 1);
        store.wait_for_search_index();
        engine.execute("INSERT INTO urls VALUES (?1, 'Forgotten', 1, 0, 13300000000000001, 0)", [url]).unwrap();
        store.prepare_search_index();
        store.wait_for_search_index();
        assert!(store.has_search_index());
        assert_eq!(store.pages("forgotten".into(), 5).len(), 1);
        // A new visit to the same page is pending when the user deletes the entire row.
        store.note_chromium_visit("Forgotten again".into(), url.into());
        std::thread::sleep(Duration::from_millis(20));
        engine.execute("DELETE FROM urls WHERE url = ?1", [url]).unwrap();
        assert!(store.pages("forgotten".into(), 5).is_empty());
        assert!(store.suggestions("forgotten".into(), 10, None).is_empty());
        store.wait_for_search_index();
        store.update_visit_title("Forgotten again".into(), url, true);
        assert!(store.pages("forgotten".into(), 5).is_empty());
        assert!(store.recent_suggestions_with_prefix(url.into(), 5).is_empty());
        assert_eq!(store.recent_suggestions(5).len(), 2);
        let pages = store.pages(String::new(), 5);
        assert_eq!(pages.len(), 2);
        assert!(pages.iter().any(|p| p.title == "Kept"));
        assert!(pages.iter().any(|p| p.title == "Other engine"));
        drop(engine);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recent_pages_read_a_copy_while_the_engine_holds_the_file_and_no_index_is_built() {
        let directory = std::env::temp_dir().join(format!("openarc-locked-history-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let history = directory.join("History");
        // The engine's hold: exclusive locking, kept after its first write.
        let engine = Connection::open(&history).unwrap();
        engine
            .execute_batch(
                "PRAGMA locking_mode = EXCLUSIVE;
                CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER,
                    typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
                INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time)
                    VALUES ('https://example.com/older', 'Older', 1, 0, 13300000000000000),
                           ('https://example.com/newer', 'Newer', 1, 0, 13300000000000001);",
            )
            .unwrap();
        assert!(
            open_for_reading(&history)
                .and_then(|reader| reader.query_row("SELECT 1 FROM urls", [], |_| Ok(())))
                .is_err()
        );
        let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
        let titles: Vec<String> = store.recent_suggestions(5).into_iter().map(|page| page.title).collect();
        assert_eq!(titles, ["Newer", "Older"]);
        store.prepare_search_index();
        store.wait_for_search_index();
        std::thread::sleep(Duration::from_millis(20));
        engine.execute("DELETE FROM urls WHERE title = 'Older'", []).unwrap();
        assert!(store.suggestions("older".into(), 5, None).is_empty());
        store.prepare_search_index();
        store.wait_for_search_index();
        assert_eq!(store.suggestions("newer".into(), 5, None).len(), 1);
        assert_eq!(store.pages(String::new(), 5).len(), 1);
        drop(engine);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_removed_page_leaves_the_suggestions_until_it_is_visited_again() {
        let directory = std::env::temp_dir().join(format!("openarc-removed-pages-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let history = directory.join("History");
        let engine = Connection::open(&history).unwrap();
        engine
            .execute_batch(
                "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER,
                    typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
                INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time)
                    VALUES ('https://example.com/kept', 'Example kept', 1, 0, 13300000000000000),
                           ('https://example.com/gone', 'Example gone', 1, 0, 13300000000000001);",
            )
            .unwrap();
        drop(engine);
        let paths = vec![directory.to_string_lossy().into_owned()];
        let store = CoreHistoryStore::new(paths.clone());
        store.note_visit("Session page".into(), "https://session.example/page".into());
        let urls = |pages: Vec<CoreHistorySuggestion>| -> Vec<String> {
            pages.into_iter().map(|page| page.url_string).collect()
        };
        assert_eq!(urls(store.recent_suggestions(5)).len(), 3);
        store.remove_page("https://example.com/gone".into());
        store.remove_page("https://session.example/page".into());
        assert_eq!(urls(store.recent_suggestions(5)), ["https://example.com/kept"]);
        assert_eq!(urls(store.suggestions("example".into(), 5, None)), ["https://example.com/kept"]);
        assert!(store.suggestions("session".into(), 5, None).is_empty());
        // Non-Chromium engines keep their visits only in the session.
        assert_eq!(
            store.pages("session".into(), 5).first().map(|page| page.url_string.as_str()),
            Some("https://session.example/page")
        );
        assert_eq!(store.pages(String::new(), 5).len(), 3);
        // Kept in the profile, so the next launch still leaves them out.
        let again = CoreHistoryStore::new(paths);
        assert_eq!(urls(again.recent_suggestions(5)), ["https://example.com/kept"]);
        // A visit brings a page back.
        again.note_visit("Example gone".into(), "https://example.com/gone".into());
        assert!(urls(again.recent_suggestions(5)).contains(&"https://example.com/gone".to_owned()));
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn separate_navigations_count_even_with_the_same_title_and_url() {
        let store = CoreHistoryStore::new(Vec::new());
        for _ in 0..2 {
            store.note_visit("Green".into(), "https://test.example/green".into());
        }
        let rows = store.pages(String::new(), 10);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].visit_count, 2);
    }

    #[test]
    fn a_locked_database_does_not_turn_imported_matches_into_profile_visits() {
        let dir = std::env::temp_dir().join(format!("openarc-locked-import-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let db = Connection::open(dir.join("History")).unwrap();
        db.execute_batch(
            "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER,
             last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
             INSERT INTO urls VALUES ('https://example.test/own', 'Own', 4, 1, 13300000000000000, 0);",
        )
        .unwrap();
        let url = "https://example.test/imported";
        let store = CoreHistoryStore::new(vec![dir.to_string_lossy().into_owned()]);
        store.import_documents(vec![CoreSearchDocument {
            title: "Imported".into(),
            url_string: url.into(),
            visit_count: 7,
            typed_count: 2,
            last_visit: 1700000000.0,
        }]);
        store.wait_for_search_index();
        assert!(store.has_search_index());
        assert_eq!(store.suggestions("Imported".into(), 1, None).len(), 1);
        let counts = || store.pages(String::new(), 10).into_iter().map(|p| p.visit_count).collect::<Vec<_>>();
        let mut results = Vec::new();
        for lock in [true, false] {
            store.note_visit("WebKit".into(), url.into());
            if lock {
                db.execute_batch("BEGIN EXCLUSIVE").unwrap();
            }
            results.push(counts());
            if lock {
                db.execute_batch("COMMIT").unwrap();
            }
            results.push(counts());
        }
        drop(db);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(results, [vec![1, 4], vec![1, 4], vec![2, 4], vec![2, 4]]);
    }

    #[test]
    fn a_database_write_retires_only_chromium_visits_to_a_shared_address() {
        for chrome_first in [false, true] {
            let directory = std::env::temp_dir().join(format!("openarc-mixed-{chrome_first}-{}", std::process::id()));
            fs::create_dir_all(&directory).unwrap();
            let db = Connection::open(directory.join("History")).unwrap();
            let url = "https://example.test/green";
            db.execute_batch(
                "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER,
                 last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
                 INSERT INTO urls VALUES ('https://example.test/green', 'ArchiveCamel', 7, 4, 13300000000000000, 0);",
            )
            .unwrap();
            let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
            for (i, chrome) in [chrome_first, !chrome_first].into_iter().enumerate() {
                if chrome {
                    store.note_chromium_visit("Chromium".into(), url.into());
                } else {
                    store.note_visit("WebKit".into(), url.into());
                }
                let pages = store.pages(String::new(), 10);
                assert_eq!(pages.len(), 1);
                assert_eq!(pages[0].visit_count, 8 + i as i64);
                assert_eq!(pages[0].title, if chrome { "Chromium" } else { "WebKit" });
                assert_eq!(store.recent_suggestions(5).len(), 1);
                assert!(store.suggestions("ArchiveCamel".into(), 5, None).is_empty());
            }
            std::thread::sleep(Duration::from_millis(15));
            let committed = if chrome_first {
                13400000000000000_i64
            } else {
                ((now() + WINDOWS_EPOCH_OFFSET) * 1_000_000.0) as i64
            };
            db.execute("UPDATE urls SET title = 'Chromium', visit_count = 8, last_visit_time = ?", [committed])
                .unwrap();
            db.execute_batch("BEGIN EXCLUSIVE").unwrap();
            let _ = store.pages(String::new(), 10);
            db.execute_batch("COMMIT").unwrap();
            let pages = store.pages(String::new(), 10);
            assert_eq!(pages.len(), 1);
            assert_eq!(pages[0].visit_count, 9);
            assert_eq!(pages[0].typed_count, 4);
            let (new, old) = if chrome_first { ("WebKit", "Chromium") } else { ("Chromium", "WebKit") };
            assert_eq!(pages[0].title, new);
            assert_eq!(store.pages(new.into(), 1)[0].visit_count, 9);
            assert!(store.pages(old.into(), 1).is_empty());
            store.wait_for_search_index();
            assert_eq!(store.suggestions(new.into(), 1, None).len(), 1);
            assert!(store.suggestions(old.into(), 1, None).is_empty());
            std::thread::sleep(Duration::from_millis(15));
            db.execute_batch("DELETE FROM urls").unwrap();
            let pages = store.pages(String::new(), 10);
            assert_eq!((pages[0].title.as_str(), pages[0].visit_count), ("WebKit", 1));
            drop(db);
            fs::remove_dir_all(directory).unwrap();
        }
    }

    #[test]
    fn pending_chromium_visit_includes_prior_visits_until_the_database_catches_up() {
        let directory = std::env::temp_dir().join(format!("openarc-revisit-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let engine = Connection::open(directory.join("History")).unwrap();
        engine
            .execute_batch(
                "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER,
                last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
             INSERT INTO urls VALUES ('https://example.test/green', 'ArchiveCamel', 7, 4, 13300000000000000, 0),
                ('https://example.test/blue', 'Blue', 1, 0, 13300000000000001, 0);",
            )
            .unwrap();
        let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
        store.note_chromium_visit("Reopened".into(), "https://example.test/green".into());
        for (query, limit) in [("", 10), ("", 1), ("reopened", 1), ("green", 5)] {
            let visit = &store.pages(query.into(), limit)[0];
            assert_eq!(visit.visit_count, 8);
            assert_eq!(visit.typed_count, 4);
        }
        assert!(store.pages("ArchiveCamel".into(), 10).is_empty());
        store.wait_for_search_index();
        assert!(store.pages("ArchiveCamel".into(), 10).is_empty());
        assert!(store.suggestions("ArchiveCamel".into(), 10, None).is_empty());
        std::thread::sleep(Duration::from_millis(15));
        engine
            .execute_batch(
                "UPDATE urls SET visit_count = 8, last_visit_time = 13400000000000000 WHERE title = 'ArchiveCamel';",
            )
            .unwrap();
        assert_eq!(store.pages(String::new(), 10)[0].visit_count, 8);
        drop(engine);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn renaming_a_session_page_preserves_visit_order_count_time_and_dismissal() {
        let store = CoreHistoryStore::new(Vec::new());
        let url = "https://sample.test/green";
        store.update_visit_title("Early".into(), url, false);
        assert!(store.pages(String::new(), 2).is_empty());
        store.note_visit("Waiting".into(), url.into());
        let visit = store.pages(String::new(), 1).pop().unwrap();
        store.note_visit("Blue".into(), "https://sample.test/blue".into());
        store.remove_page(url.into());
        store.update_visit_title("Green".into(), url, false);
        store.update_visit_title("Other engine".into(), url, true);
        let pages = store.pages(String::new(), 2);
        assert_eq!(pages[0].title, "Blue");
        assert_eq!(pages[1].title, "Green");
        assert_eq!(pages[1].last_visit, visit.last_visit);
        assert_eq!(pages[1].visit_count, 1);
        assert!(store.suggestions("green".into(), 5, None).is_empty());
        assert_eq!(store.pages("green".into(), 1)[0].title, "Green");
        store.note_visit("Green".into(), url.into());
        assert_eq!(store.suggestions("green".into(), 5, None).len(), 1);
        assert_eq!(store.pages(String::new(), 1)[0].visit_count, 2);
    }

    #[test]
    fn hidden_result_does_not_displace_an_older_result_with_the_same_title() {
        let prefix = "https://www.google.com/search?";
        let directory = std::env::temp_dir().join(format!("openarc-hidden-result-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
        let engine = Connection::open(directory.join("History")).unwrap();
        engine
            .execute_batch(
                "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER,
                last_visit_time INTEGER, hidden INTEGER DEFAULT 0);
             INSERT INTO urls VALUES ('https://www.google.com/search?q=a', 'Results', 1, 0, 13300000000000000, 0),
                                     ('https://www.google.com/search?q=b', 'Results', 1, 0, 13300000000000001, 0);",
            )
            .unwrap();
        store.remove_page(format!("{prefix}q=b"));
        assert_eq!(store.recent_searches(CoreSearchEngine::Google, 1), ["a"]);
        store.prepare_search_index();
        store.wait_for_search_index();
        engine.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert_eq!(store.recent_searches(CoreSearchEngine::Google, 1), ["a"]);
        engine.execute_batch("ROLLBACK").unwrap();
        store.note_visit("Results".into(), format!("{prefix}q=c"));
        store.note_visit("Results".into(), format!("{prefix}q=d"));
        store.remove_page(format!("{prefix}q=d"));
        assert_eq!(store.recent_searches(CoreSearchEngine::Google, 5), ["c"]);
        drop(engine);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn recent_searches_read_the_engines_results_pages() {
        let directory = std::env::temp_dir().join(format!("openarc-recent-searches-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
        for (title, url) in [
            ("rust - Google Search", "https://www.google.com/search?q=rust"),
            ("Example", "https://example.com/?q=elsewhere"),
            ("Rust - Google Search", "https://www.google.com/search?q=Rust&hl=en"),
            ("c++ & go - Google Search", "https://www.google.com/search?q=c++%20%26%20go"),
            ("weather - DuckDuckGo", "https://duckduckgo.com/?q=weather"),
        ] {
            store.note_visit(title.to_owned(), url.to_owned());
        }
        let searches = store.recent_searches(CoreSearchEngine::Google, 8);
        assert_eq!(searches.len(), 2);
        assert!(searches.contains(&"c++ & go".to_owned()));
        assert!(searches.iter().any(|text| text.eq_ignore_ascii_case("rust")));
        assert_eq!(store.recent_searches(CoreSearchEngine::DuckDuckGo, 8), vec!["weather".to_owned()]);
        assert!(store.recent_searches(CoreSearchEngine::Google, 0).is_empty());
        let _ = fs::remove_dir_all(&directory);
    }
}
