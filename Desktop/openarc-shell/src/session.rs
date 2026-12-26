//! The window's Spaces, folders and tabs: the profile's session as the Rust core stores it, with the
//! sidebar order and tab choices the core computes. No GPUI here, so it is tested on its own.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use openarc_core::{
    sidebar::{
        CoreSidebarContainer, CoreSidebarDrop, CoreSidebarFolder, CoreSidebarItem, CoreSidebarLayout,
        CoreSidebarPinnedRow, CoreSidebarRevealedTabs, CoreSidebarSection, CoreSidebarSelection, CoreSidebarTab,
        CoreSidebarTree, sidebar_move_plan,
    },
    split_view::CoreSplitTab,
    store::{
        CoreSessionStore,
        records::{CoreSessionWrite, CoreSessionWriteOrigin, CoreTabArchiveAction},
    },
    sync::model::{
        CoreFolderSnapshot, CoreSessionSnapshot, CoreSpaceSnapshot, CoreSyncEntityRef, CoreSyncEntityType,
        CoreTabArchiveEntry, CoreTabArchiveGroup, CoreTabArchiveGroupKind, CoreTabPlacement, CoreTabSnapshot,
        DEFAULT_SPACE_ICON, DEFAULT_SPACE_ID,
    },
    tab_selection::{CoreListedTab, CoreTabList},
    web::{
        display::url_display_string,
        navigation::{CoreNavigationResolution, resolve_navigation},
    },
};

mod import;
pub use import::{ProfileChoice, SidebarImportCounts};
mod live;
pub(crate) mod profile;
mod share;
pub use share::ShareNode;
mod split;
pub use split::SplitInsertion;
mod today;
mod undo;
pub use undo::{ARCHIVE_TAB, CLEAR, ClosedTab, PEEK_CLOSE, Place, UndoStep};
mod windows;
pub use windows::synced_for_windows;

pub use live::{GITHUB_LOGIN_URL, GITHUB_PULLS_EXPRESSION, GITHUB_PULLS_URL, LiveOutcome, LivePage, live_outcome};

pub use today::{AGENTS_HEADING, TODAY_FOLDER_PREFIX, TodayRow};

/// The title the core gives a Space without one, as the Mac app passes it.
pub const DEFAULT_SPACE_TITLE: &str = "Space 1";
/// The profile database's file in a session folder.
pub const DATABASE_FILE_NAME: &str = "OpenArc.sqlite";
/// A new folder's title.
fn default_folder_title() -> String {
    crate::ui::settings::t("browser.pinned_tab_folder.default_title")
}
const BLANK_PAGE: &str = "about:blank";

pub type TabId = String;

/// What a hook decides for a new tab's address.
pub enum TabOpening {
    Open,
    /// Another address opens instead.
    Redirect(String),
    /// No tab opens.
    Cancel,
}

thread_local! {
    /// Asked for the address of each tab an address opens (plugins' `tab.opening`, `crate::plugins`), as the Mac app's
    /// `BrowserChromeModel.decideTabOpening` is in `createTab`; a page the engine made itself is not asked.
    static TAB_OPENING: std::cell::RefCell<Option<Box<dyn Fn(&str) -> TabOpening>>> =
        const { std::cell::RefCell::new(None) };
}

/// Sets what every session asks before an address opens a tab.
pub fn set_tab_opening_hook(hook: Option<Box<dyn Fn(&str) -> TabOpening>>) {
    TAB_OPENING.with(|current| *current.borrow_mut() = hook);
}

/// A tab as the shell shows it: the stored record and what its page reports.
#[derive(Clone, Debug)]
pub struct Tab {
    pub record: CoreTabSnapshot,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

impl Tab {
    pub fn id(&self) -> &str {
        self.record.id.as_deref().unwrap_or_default()
    }

    pub fn space_id(&self) -> &str {
        self.record.space_id.as_deref().unwrap_or(DEFAULT_SPACE_ID)
    }

    pub fn url(&self) -> &str {
        &self.record.url_string
    }

    pub fn is_pinned(&self) -> bool {
        self.record.placement == CoreTabPlacement::SpacePinned
    }

    /// A pinned tab showing another page than its pinned one, as the core compares them (`canResetToPinnedURL`).
    pub fn is_away_from_pinned(&self) -> bool {
        self.is_pinned()
            && self.record.pinned_url_string.as_deref().is_some_and(|pinned| {
                !pinned.is_empty()
                    && !openarc_core::pinned_url::equivalent_pinned_urls(self.url().to_owned(), pinned.to_owned())
            })
    }

    pub fn is_favorite(&self) -> bool {
        self.record.placement == CoreTabPlacement::App
    }

    /// The title a row shows: the one the user gave it, the page's, its short address, or "New Tab".
    pub fn display_title(&self) -> String {
        let named =
            |value: &Option<String>| value.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
        named(&self.record.user_title_override)
            .or_else(|| named(&self.record.page_title))
            .or_else(|| openarc_core::web::display::file_tab_title(self.url()))
            .or_else(|| url_display_string(self.record.url_string.clone()).filter(|text| !text.is_empty()))
            .unwrap_or_else(|| crate::ui::settings::t("browser.tab.new"))
    }

    /// The address bar's short form of the page's address; empty for a new tab.
    pub fn display_url(&self) -> String {
        url_display_string(self.record.url_string.clone()).unwrap_or_default()
    }
}

/// One row of a Space's sidebar.
#[derive(Clone, Debug, PartialEq)]
pub enum SidebarRow {
    /// `shows_open_tabs`: closed with some of its tabs shown under it, which its icon marks with
    /// three dots.
    Folder {
        id: String,
        title: String,
        depth: usize,
        expanded: bool,
        shows_open_tabs: bool,
    },
    Tab {
        id: TabId,
        depth: usize,
    },
}

/// A Space's sidebar: its pinned rows, then its other tabs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceRows {
    pub pinned: Vec<SidebarRow>,
    pub temporary: Vec<TabId>,
}

/// Where the session is kept.
pub trait SessionStorage {
    fn load(&self) -> Result<Option<CoreSessionSnapshot>>;
    fn save(&self, snapshot: CoreSessionSnapshot) -> Result<()>;

    /// Saves the session after the person moved `moved` themselves ([`Session::sync_moves`]): sync sends the move
    /// of those. Storage without sync saves the session alone.
    fn save_moved(&self, snapshot: CoreSessionSnapshot, moved: Option<Vec<CoreSyncEntityRef>>) -> Result<()> {
        let _ = moved;
        self.save(snapshot)
    }

    /// Today's headings and folders, kept beside the session as the Mac app keeps them.
    fn load_today_groups(&self) -> Vec<openarc_core::today_groups::CoreTodayGroup> {
        Vec::new()
    }

    fn save_today_groups(&self, _groups: &[openarc_core::today_groups::CoreTodayGroup]) {}

    /// A setting kept with the session, as the Mac app keeps the temporary tabs' lifetime.
    fn preference(&self, _key: &str) -> Option<String> {
        None
    }

    /// Sets or, with `None`, removes a setting kept with the session.
    fn set_preference(&self, _key: &str, _value: Option<&str>) {}

    /// The profile's database, which the core's sync service reads the account's binding from.
    fn core_store(&self) -> Option<Arc<CoreSessionStore>> {
        None
    }

    /// Saves the session with a closed tab's archive entry, in one write, as the Mac app archives a tab.
    fn archive(&self, _snapshot: CoreSessionSnapshot, _entry: CoreTabArchiveEntry) -> Result<()> {
        Ok(())
    }

    /// Saves the session with an archived tab restored into it under `tab_id`, consuming the entry.
    fn restore_archived(&self, _snapshot: CoreSessionSnapshot, _archive_id: &str, _tab_id: &str) -> Result<()> {
        Ok(())
    }

    /// Keeps a page that never was a tab in the Archive, as a closed small window's page.
    fn archive_page(&self, _entry: CoreTabArchiveEntry) -> Result<()> {
        Ok(())
    }

    /// The newest archived tabs whose title or address holds `query`, at most `limit`.
    fn archived(&self, query: &str, limit: usize) -> Vec<CoreTabArchiveEntry> {
        self.archived_matching(query, limit, &|_| true)
    }

    fn archived_matching(
        &self,
        _query: &str,
        _limit: usize,
        _matches: &dyn Fn(&CoreTabArchiveEntry) -> bool,
    ) -> Vec<CoreTabArchiveEntry> {
        Vec::new()
    }

    /// The profile's notes, kept in the session database as the Mac app keeps them, so both interfaces share them.
    fn load_notes(&self) -> Result<Vec<openarc_core::store::records::CoreNote>> {
        Ok(Vec::new())
    }

    fn save_note(&self, _note: openarc_core::store::records::CoreNote) -> Result<()> {
        Ok(())
    }

    /// Deletes a note and its pictures.
    fn delete_note(&self, _id: &str) -> Result<()> {
        Ok(())
    }

    fn load_note_image(&self, _id: &str) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }

    fn save_note_images(&self, _images: HashMap<String, Vec<u8>>, _note_id: &str) -> Result<()> {
        Ok(())
    }

    /// Drops the note's pictures its body no longer shows.
    fn delete_note_images(&self, _note_id: &str, _keeping: Vec<String>) -> Result<()> {
        Ok(())
    }

    fn remove_archived(&self, _id: &str) -> bool {
        false
    }

    /// The profile's database file, whose dated copies Help ▸ Restore Data goes back to.
    fn database_path(&self) -> Option<PathBuf> {
        None
    }
}

/// The profile's database, through the core.
pub struct ProfileStorage {
    store: Arc<CoreSessionStore>,
    path: PathBuf,
    /// Where Today's groups are: the app's defaults on the Mac, under the AppKit interface's key, so both
    /// interfaces share them; a file beside the session elsewhere.
    today_groups: TodayGroupsPlace,
}

enum TodayGroupsPlace {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Defaults(String),
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    File(PathBuf),
}

/// The process's `--runtime-suffix=`, cleaned as the Mac app's `BrowserRuntimeIdentity` cleans it: letters, digits,
/// `-`, `_` and `.` stay, any run of others becomes one `-`, and `-` and `.` go from the ends.
pub(crate) fn runtime_suffix(arguments: impl IntoIterator<Item = String>) -> Option<String> {
    let raw =
        arguments.into_iter().find_map(|argument| argument.strip_prefix("--runtime-suffix=").map(str::to_owned))?;
    let mut cleaned = String::new();
    let mut separated = false;
    for character in raw.trim().chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
            cleaned.push(character);
            separated = false;
        } else if !separated {
            cleaned.push('-');
            separated = true;
        }
    }
    let cleaned = cleaned.trim_matches(|character| character == '-' || character == '.');
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

impl ProfileStorage {
    pub fn open(session_directory: &Path) -> Result<Self> {
        let path = session_directory.join(DATABASE_FILE_NAME);
        if let Err(error) = prepare_restore_points(&path) {
            log::error!("restore points of {}: {error}", path.display());
        }
        Self::open_database(session_directory, crate::profiles::WINDOW_PROFILE)
    }

    fn open_database(session_directory: &Path, directory: &str) -> Result<Self> {
        let path = session_directory.join(DATABASE_FILE_NAME);
        let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), DEFAULT_SPACE_TITLE.to_owned())
            .with_context(|| format!("opening {}", path.display()))?;
        let today_groups = if cfg!(target_os = "macos") {
            let suffix = runtime_suffix(crate::launch::args()).map(|suffix| format!(".{suffix}")).unwrap_or_default();
            TodayGroupsPlace::Defaults(format!("browser.max.todayGroups.{directory}{suffix}"))
        } else {
            TodayGroupsPlace::File(session_directory.join("today-groups.json"))
        };
        Ok(Self { store, path, today_groups })
    }
}

/// Before a profile's database opens, once a process: a dated copy at most once a day, and the copy Help ▸ Restore
/// Data chose put in place, as the Mac app's `BrowserSessionSnapshots.prepareForLaunch` does. A failure leaves
/// things as they are.
fn prepare_restore_points(database: &Path) -> Result<()> {
    static PREPARED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut prepared = PREPARED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if prepared.iter().any(|known| known == database) {
        return Ok(());
    }
    let snapshots = openarc_core::store::snapshots::CoreSessionSnapshots::new(database.to_string_lossy().into_owned());
    snapshots.prepare_for_launch(now())?;
    prepared.push(database.to_owned());
    Ok(())
}

impl SessionStorage for ProfileStorage {
    fn database_path(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn core_store(&self) -> Option<Arc<CoreSessionStore>> {
        Some(self.store.clone())
    }

    fn preference(&self, key: &str) -> Option<String> {
        self.store.preference(key.to_owned()).ok().flatten()
    }

    fn set_preference(&self, key: &str, value: Option<&str>) {
        if let Err(error) = self.store.set_preference(key.to_owned(), value.map(str::to_owned)) {
            log::error!("cannot keep the setting {key}: {error:#}");
        }
    }

    fn load(&self) -> Result<Option<CoreSessionSnapshot>> {
        Ok(self.store.load_snapshot()?)
    }

    fn save(&self, snapshot: CoreSessionSnapshot) -> Result<()> {
        self.save_moved(snapshot, None)
    }

    fn save_moved(&self, snapshot: CoreSessionSnapshot, moved: Option<Vec<CoreSyncEntityRef>>) -> Result<()> {
        self.store.write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: moved },
            archive_action: None,
            archive_projection_snapshot: None,
        }])?;
        Ok(())
    }

    fn archive(&self, snapshot: CoreSessionSnapshot, entry: CoreTabArchiveEntry) -> Result<()> {
        self.store.write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: Some(CoreTabArchiveAction::Insert { entry }),
            archive_projection_snapshot: None,
        }])?;
        Ok(())
    }

    fn archive_page(&self, entry: CoreTabArchiveEntry) -> Result<()> {
        self.store.archive_page(entry)?;
        Ok(())
    }

    fn restore_archived(&self, snapshot: CoreSessionSnapshot, archive_id: &str, tab_id: &str) -> Result<()> {
        self.store.write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: Some(CoreTabArchiveAction::Restore {
                archive_id: archive_id.to_owned(),
                tab_id: tab_id.to_owned(),
            }),
            archive_projection_snapshot: None,
        }])?;
        Ok(())
    }

    fn archived_matching(
        &self,
        query: &str,
        limit: usize,
        matches: &dyn Fn(&CoreTabArchiveEntry) -> bool,
    ) -> Vec<CoreTabArchiveEntry> {
        // The store hands out at most 100 entries a page.
        let mut entries = Vec::new();
        let mut cursor = None;
        while entries.len() < limit {
            let page_limit = limit.min(100) as i64;
            let Ok(page) = self.store.load_archive_page(query.to_owned(), cursor, page_limit) else { break };
            let done = page.entries.is_empty() || page.next_cursor.is_none();
            let remaining = limit - entries.len();
            entries.extend(page.entries.into_iter().filter(matches).take(remaining));
            cursor = page.next_cursor;
            if done {
                break;
            }
        }
        entries
    }

    fn remove_archived(&self, id: &str) -> bool {
        self.store.remove_archive_entry(id.to_owned()).unwrap_or(false)
    }

    fn load_notes(&self) -> Result<Vec<openarc_core::store::records::CoreNote>> {
        Ok(self.store.load_notes()?)
    }

    fn save_note(&self, note: openarc_core::store::records::CoreNote) -> Result<()> {
        Ok(self.store.save_note(note)?)
    }

    fn delete_note(&self, id: &str) -> Result<()> {
        Ok(self.store.delete_note(id.to_owned())?)
    }

    fn load_note_image(&self, id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.store.load_note_image(id.to_owned())?.map(Vec::from))
    }

    fn save_note_images(&self, images: HashMap<String, Vec<u8>>, note_id: &str) -> Result<()> {
        let images = images.into_iter().map(|(id, data)| (id, data.into())).collect();
        Ok(self.store.save_note_images(images, note_id.to_owned())?)
    }

    fn delete_note_images(&self, note_id: &str, keeping: Vec<String>) -> Result<()> {
        Ok(self.store.delete_note_images(note_id.to_owned(), keeping)?)
    }

    fn load_today_groups(&self) -> Vec<openarc_core::today_groups::CoreTodayGroup> {
        let data = match &self.today_groups {
            TodayGroupsPlace::Defaults(key) => openarc_native::defaults_data(key),
            TodayGroupsPlace::File(path) => std::fs::read(path).ok(),
        };
        data.and_then(|data| openarc_core::today_groups::groups_read(data.into())).unwrap_or_default()
    }

    fn save_today_groups(&self, groups: &[openarc_core::today_groups::CoreTodayGroup]) {
        let data: Option<Vec<u8>> =
            (!groups.is_empty()).then(|| openarc_core::today_groups::groups_write(groups.to_vec()).into());
        match &self.today_groups {
            TodayGroupsPlace::Defaults(key) => openarc_native::set_defaults_data(key, data.as_deref()),
            TodayGroupsPlace::File(path) => {
                let written = match data {
                    Some(data) => std::fs::write(path, data),
                    None => std::fs::remove_file(path).or_else(|error| {
                        if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
                    }),
                };
                if let Err(error) = written {
                    log::error!("cannot keep Today's groups in {}: {error}", path.display());
                }
            }
        }
    }
}

/// A window's session: Spaces, folders, tabs and which ones are shown.
#[derive(Clone)]
pub struct Session {
    /// The directory owning this database. It never comes from a saved or synced snapshot.
    window_profile: String,
    /// Set before even the initial bookmark opens. Private sessions never expose URLs to plugins.
    allow_opening_hooks: bool,
    pub spaces: Vec<CoreSpaceSnapshot>,
    pub folders: Vec<CoreFolderSnapshot>,
    tabs: Vec<Tab>,
    /// Kept as loaded: the shell does not edit Split View groups yet.
    split_groups: Option<Vec<openarc_core::sync::model::CoreTabSplitGroup>>,
    selected_space: String,
    /// The tab each Space showed last.
    shown: HashMap<String, TabId>,
    /// Tabs left visible under a collapsed folder in this window, until it is opened again.
    revealed_pins: HashMap<TabId, String>,
    selection_history: Vec<TabId>,
    /// Fresh web tabs only. Restoring a session or adopting a page never arms an automatic close.
    first_navigations: std::collections::HashSet<TabId>,
    /// Whether picking tabs counts as viewing them: only while the window is active, as the Mac app records viewing
    /// activity only while it is the active app. A tab's page changing counts always.
    viewing: bool,
    /// Today's headings and folders (`today.rs`), and Today as they last saw it, to tell a drag from other changes.
    today_groups: Vec<openarc_core::today_groups::CoreTodayGroup>,
    today_seen: Vec<openarc_core::today_groups::CoreTodaySpace>,
    /// Pinned tabs and Favorites closed back to their row: their pages are gone until they are shown again, and a
    /// Split View keeps them as panes it does not show, as the Mac app's `closedPinnedTabIDs`.
    unloaded: std::collections::HashSet<TabId>,
    /// When the session was restored: a tab saved without a last use counts as used then, as the Mac app restores
    /// it.
    restored_at: f64,
    /// The tab each tab a page opened came from, as the Mac app's `tabOpenerIDs`: a page's next tab goes after the
    /// ones it opened before.
    openers: HashMap<TabId, TabId>,
    /// Undo and Redo of the person's tab actions (`undo.rs`).
    undo: undo::UndoStack,
    /// The tabs and folders the person moved since the session was last saved (a drag, Move to): the save tells
    /// sync that these moved, and not the rows that only shifted around them, so a move made here and one another
    /// device made of the same tab meet as moves of that tab (the Mac app's `BrowserSyncMoveIntent`).
    sync_moves: Vec<CoreSyncEntityRef>,
    /// Where every row was when the session was last saved or taken from another window or the account
    /// ([`Self::row_layout`]): the save names the person's moves only when nothing else changed place since.
    saved_layout: Layout,
}

/// The rows of every sidebar container in order: the container (section, Space, folder) and its tabs and folders
/// (a folder marked `true`).
type Layout = Vec<((u8, String, String), Vec<(bool, String)>)>;

impl Session {
    pub(crate) fn new_incognito() -> Self {
        Self { allow_opening_hooks: false, ..Self::new(None) }
    }

    pub(crate) fn ask_opening_hook<T>(&self, ask: impl FnOnce() -> Option<T>) -> Option<T> {
        if self.allow_opening_hooks { ask() } else { None }
    }

    pub fn new(snapshot: Option<CoreSessionSnapshot>) -> Self {
        Self::for_profile(crate::profiles::WINDOW_PROFILE, snapshot)
    }

    pub(crate) fn window_profile(&self) -> &str {
        &self.window_profile
    }

    /// The caller supplies the profile directory selected when opening this session's store.
    pub(crate) fn for_profile(window_profile: &str, snapshot: Option<CoreSessionSnapshot>) -> Self {
        let snapshot = snapshot.unwrap_or_default();
        let mut spaces = snapshot.spaces.unwrap_or_default();
        if spaces.is_empty() {
            spaces.push(CoreSpaceSnapshot {
                id: DEFAULT_SPACE_ID.to_owned(),
                title: DEFAULT_SPACE_TITLE.to_owned(),
                system_image_name: DEFAULT_SPACE_ICON.to_owned(),
                is_pinned_section_collapsed: false,
                selected_tab_index: None,
                color_name: None,
                profile_directory: None,
            });
        }
        let tabs = snapshot
            .tabs
            .into_iter()
            .map(|mut record| {
                if record.id.as_deref().is_none_or(str::is_empty) {
                    record.id = Some(new_id());
                }
                Tab { record, loading: false, can_go_back: false, can_go_forward: false }
            })
            .collect();
        let selected_space = spaces[0].id.clone();
        let mut session = Self {
            window_profile: window_profile.to_owned(),
            allow_opening_hooks: true,
            spaces,
            folders: snapshot.pinned_tab_folders.unwrap_or_default(),
            tabs,
            split_groups: snapshot.split_groups,
            selected_space,
            shown: HashMap::new(),
            revealed_pins: HashMap::new(),
            selection_history: Vec::new(),
            first_navigations: Default::default(),
            viewing: false,
            today_groups: Vec::new(),
            unloaded: Default::default(),
            today_seen: Vec::new(),
            restored_at: now(),
            openers: HashMap::new(),
            undo: Default::default(),
            sync_moves: Vec::new(),
            saved_layout: Vec::new(),
        };
        session.restore_shown_tabs();
        session.restore_pinned_unloaded();
        session.saved_layout = session.row_layout();
        session
    }

    /// Pinned tabs come back without their pages, as the Mac app restores them (`restoreSessionIfAvailable`): only
    /// the tab shown and Split View panes have one, and the rest load when first shown. Closing the shown tab skips
    /// them, as it skips any pinned row without a page.
    fn restore_pinned_unloaded(&mut self) {
        let panes: std::collections::HashSet<&str> =
            self.split_groups.iter().flatten().flat_map(|group| group.tab_ids.iter().map(String::as_str)).collect();
        let shown = self.shown.get(&self.selected_space).cloned();
        let unloaded: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.is_pinned() && !panes.contains(tab.id()) && shown.as_deref() != Some(tab.id()))
            .map(|tab| tab.id().to_owned())
            .collect();
        self.unloaded.extend(unloaded);
    }

    /// Each Space shows the tab its saved row index names, as the Mac app records it.
    fn restore_shown_tabs(&mut self) {
        // Saved with none shown, a Space stays empty: its pinned tabs come back without their pages, and none of them
        // opens by itself.
        let without_page: Vec<TabId> =
            self.tabs.iter().filter(|tab| tab.is_pinned()).map(|tab| tab.id().to_owned()).collect();
        for space in self.spaces.clone() {
            let rows = self.rows(&space.id);
            let ordered: Vec<TabId> = rows
                .pinned
                .iter()
                .filter_map(|row| match row {
                    SidebarRow::Tab { id, .. } => Some(id.clone()),
                    SidebarRow::Folder { .. } => None,
                })
                .chain(rows.temporary.iter().cloned())
                .collect();
            let chosen = space
                .selected_tab_index
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| ordered.get(index).cloned())
                .or_else(|| self.tab_list().space_shown_tab(space.id.clone(), None, without_page.clone()));
            if let Some(tab) = chosen {
                self.shown.insert(space.id.clone(), tab);
            }
        }
        // The tab the window shows at launch counts as selected, as the Mac app records it: closing the next one
        // the person picks goes back to it.
        if let Some(shown) = self.shown.get(&self.selected_space).cloned() {
            self.selection_history.push(shown);
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id() == id)
    }

    fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id() == id)
    }

    /// The Spaces, in order.
    pub fn spaces(&self) -> &[CoreSpaceSnapshot] {
        &self.spaces
    }

    pub fn selected_space(&self) -> &CoreSpaceSnapshot {
        self.spaces.iter().find(|space| space.id == self.selected_space).unwrap_or(&self.spaces[0])
    }

    /// The Space the window was left on, by its place among the Spaces, as the Mac app keeps it apart from the
    /// session (`browser.session.selectedSpaceIndex`): shown at launch instead of the first, its tab counting as the
    /// one selected then. A place past the last Space changes nothing.
    pub fn restore_selected_space(&mut self, index: usize) {
        let Some(id) = self.spaces.get(index).map(|space| space.id.clone()) else { return };
        self.selected_space = id;
        self.selection_history = self.shown.get(&self.selected_space).cloned().into_iter().collect();
        if let Some(shown) = self.selection_history.first() {
            self.unloaded.remove(shown);
        }
    }

    /// The selected Space's place among the Spaces.
    pub fn selected_space_index(&self) -> usize {
        self.spaces.iter().position(|space| space.id == self.selected_space).unwrap_or(0)
    }

    pub fn select_space(&mut self, id: &str) {
        if self.spaces.iter().any(|space| space.id == id) && self.selected_space != id {
            self.selected_space = id.to_owned();
            self.note_space_tab_selected();
        }
    }

    /// Selects the Space `offset` places from the current one, wrapping around.
    pub fn select_space_offset(&mut self, offset: i64) {
        let count = self.spaces.len() as i64;
        let current = self.spaces.iter().position(|space| space.id == self.selected_space).unwrap_or(0) as i64;
        let next = (current + offset).rem_euclid(count) as usize;
        if self.spaces[next].id != self.selected_space {
            self.selected_space = self.spaces[next].id.clone();
            self.note_space_tab_selected();
        }
    }

    /// The tab a Space shows when it is selected counts as picked, for the tab switcher's order, as the Mac app
    /// records it when it selects a Space's tab.
    fn note_space_tab_selected(&mut self) {
        if let Some(shown) = self.shown.get(&self.selected_space).cloned() {
            // Shown, it loads its page.
            self.unloaded.remove(&shown);
            self.selection_history.retain(|tab| *tab != shown);
            self.selection_history.push(shown);
        }
    }

    /// The tab the window shows: the selected Space's shown tab, or a Favorite shown last.
    pub fn shown_tab(&self) -> Option<&Tab> {
        self.shown_tab_in(&self.selected_space)
    }

    pub fn shown_tab_in(&self, space: &str) -> Option<&Tab> {
        self.shown.get(space).and_then(|id| self.tab(id))
    }

    /// The window became active or stopped being: becoming active counts the tab shown as viewed, as the Mac app
    /// records the current viewing activity when it becomes active.
    pub fn set_viewing(&mut self, viewing: bool) {
        if self.viewing == viewing {
            return;
        }
        self.viewing = viewing;
        if let Some(shown) = self.shown_tab().map(|tab| tab.id().to_owned()) {
            self.touch(&shown);
        }
    }

    pub fn select_tab(&mut self, id: &str) {
        if self.tab(id).is_none() {
            return;
        }
        // The tab left and the tab shown were both viewed, as the Mac app records it.
        if let Some(previous) = self.shown_tab().map(|tab| tab.id().to_owned())
            && previous != id
        {
            self.touch(&previous);
        }
        self.touch(id);
        self.unloaded.remove(id);
        self.set_split_focus(id);
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        let space = if tab.is_favorite() { None } else { Some(tab.space_id().to_owned()) };
        if let Some(space) = space {
            self.selected_space = space;
        }
        // The core shows the selected pin automatically. Keep its row when selection moves away.
        if let Some(previous) = self.shown.insert(self.selected_space.clone(), id.to_owned())
            && previous != id
            && let Some(folder) = self.tab(&previous).and_then(|tab| tab.record.pinned_folder_id.as_ref())
            && self.folders.iter().any(|f| f.id == *folder && !f.is_expanded)
        {
            self.revealed_pins.insert(previous, folder.clone());
        }
        self.selection_history.retain(|tab| tab != id);
        self.selection_history.push(id.to_owned());
    }

    /// Opens a new tab at the end of the selected Space's other tabs and shows it. A `tab.opening` hook may send it
    /// elsewhere, or stop it: then no tab opens and the id names none.
    pub(crate) fn open_tab_now(&mut self, url: &str) -> TabId {
        self.opening_url(url).map_or_else(new_id, |url| self.open_page_tab(&url, true))
    }

    fn opening_decision(&self, url: &str) -> Option<TabOpening> {
        self.ask_opening_hook(|| TAB_OPENING.with(|hook| hook.borrow().as_ref().map(|hook| hook(url))))
    }

    fn opening_url<'a>(&self, url: &'a str) -> Option<std::borrow::Cow<'a, str>> {
        match self.opening_decision(url) {
            Some(TabOpening::Cancel) => None,
            Some(TabOpening::Redirect(url)) => Some(url.into()),
            Some(TabOpening::Open) | None => Some(url.into()),
        }
    }

    /// Opens a tab for a page the engine made (a link opening a new tab), at the end of the selected Space's other
    /// tabs, shown or in the background; no hook is asked, as the page is there already.
    pub fn open_page_tab(&mut self, url: &str, foreground: bool) -> TabId {
        self.open_page_tab_with_id(new_id(), url, foreground)
    }

    fn open_page_tab_with_id(&mut self, id: TabId, url: &str, foreground: bool) -> TabId {
        let shown = (!foreground).then(|| self.shown.get(&self.selected_space).cloned()).flatten();
        if url.starts_with("https://") || url.starts_with("http://") {
            self.first_navigations.insert(id.clone());
        }
        let record = CoreTabSnapshot {
            id: Some(id.clone()),
            url_string: url.to_owned(),
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id: Some(self.selected_space.clone()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(now()),
            page_title: None,
            system_image_name: None,
        };
        self.tabs.push(Tab { record, loading: false, can_go_back: false, can_go_forward: false });
        self.select_tab(&id);
        if let Some(shown) = shown {
            self.select_tab(&shown);
        }
        id
    }

    /// A tab a page opened goes under its opener in Today, after the tabs that page opened before; one a pinned tab or
    /// a Favorite opened goes to the top of Today, as the Mac app's `placeTabOpened` puts it.
    pub fn place_tab_opened(&mut self, id: &str, opener_id: &str) {
        let (Some(tab), Some(opener)) = (self.tab(id), self.tab(opener_id)) else { return };
        if tab.record.placement != CoreTabPlacement::Temporary {
            return;
        }
        let space = tab.space_id().to_owned();
        let opener_temporary = opener.record.placement == CoreTabPlacement::Temporary;
        if opener_temporary && opener.space_id() != space {
            return;
        }
        let today = self.rows(&space).temporary;
        let Some(index) = today.iter().position(|row| row == id) else { return };
        let start = if opener_temporary {
            match today.iter().position(|row| row == opener_id) {
                Some(position) => position + 1,
                None => return,
            }
        } else {
            0
        };
        if start > index {
            return;
        }
        let mut target = start;
        while target < index && self.openers.get(&today[target]).is_some_and(|known| known == opener_id) {
            target += 1;
        }
        self.openers.insert(id.to_owned(), opener_id.to_owned());
        if target < index {
            self.move_tab_before_now(id, &today[target]);
        }
    }

    /// Opens a new tab at the top of the selected Space's other tabs and shows it, as a new note opens.
    pub(crate) fn open_tab_at_top_now(&mut self, url: &str) -> TabId {
        let first = self.rows(&self.selected_space.clone()).temporary.first().cloned();
        let id = self.open_tab(url);
        if let Some(first) = first {
            self.move_tab_before(&id, &first);
        }
        id
    }

    /// Opens a tab pinned after the selected Space's last top-level pinned tab, before any folder below it, and shows
    /// it, as a new Easel opens.
    pub(crate) fn open_pinned_tab_last_now(&mut self, url: &str) -> TabId {
        let space = self.selected_space.clone();
        let roots: Vec<SidebarRow> = self
            .rows(&space)
            .pinned
            .into_iter()
            .filter(|row| matches!(row, SidebarRow::Tab { depth: 0, .. } | SidebarRow::Folder { depth: 0, .. }))
            .collect();
        let after_last_tab =
            roots.iter().rposition(|row| matches!(row, SidebarRow::Tab { .. })).map_or(0, |index| index + 1);
        let before = roots.get(after_last_tab).map(|row| match row {
            SidebarRow::Tab { id, .. } => CoreSidebarItem::Tab { id: id.clone() },
            SidebarRow::Folder { id, .. } => CoreSidebarItem::Folder { id: id.clone() },
        });
        let id = self.open_tab(url);
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        self.drop_tab(&id, root, before, space, CoreTabPlacement::SpacePinned, None);
        if let Some(tab) = self.tab_mut(&id) {
            tab.record.pinned_url_string = openarc_core::pinned_url::effective_pinned_url(
                CoreTabPlacement::SpacePinned,
                None,
                tab.record.url_string.clone(),
            );
        }
        self.select_tab(&id);
        id
    }

    /// The pinned tabs of a Space away from their pinned pages, which Reset all tabs in this Space brings back.
    pub fn resettable_tabs(&self, space_id: &str) -> Vec<TabId> {
        self.tabs
            .iter()
            .filter(|tab| tab.space_id() == space_id && tab.is_away_from_pinned())
            .map(|tab| tab.id().to_owned())
            .collect()
    }

    /// A tab as the session stores it, for the Archive.
    pub fn tab_record(&self, id: &str) -> Option<CoreTabSnapshot> {
        self.tab(id).map(|tab| tab.record.clone())
    }

    /// A different window may have consumed the entry since the row was drawn. Only publish
    /// the proposed selection and tabs after SQLite has committed both sides of the restore.
    pub fn restore_persisted(
        &mut self,
        storage: &dyn SessionStorage,
        archive_id: &str,
        restore: impl FnOnce(&mut Self) -> Option<TabId>,
    ) -> Result<Option<TabId>> {
        // Restores do not record edits. Leave the possibly large Undo and Redo stacks out of the draft.
        let undo = std::mem::take(&mut self.undo);
        let mut draft = self.clone();
        self.undo = undo;
        let Some(id) = restore(&mut draft) else { return Ok(None) };
        storage.restore_archived(draft.snapshot(), archive_id, &id)?;
        draft.undo = std::mem::take(&mut self.undo);
        *self = draft;
        Ok(Some(id))
    }

    /// Restore from the Archive: the page comes back as a new tab last among its Space's other tabs, shown, as the
    /// Mac app's `restoreArchivedTab` brings it; `None` when its Space is gone.
    pub fn restore_archived_tab(&mut self, archived: &CoreTabSnapshot) -> Option<TabId> {
        let space = archived.space_id.clone().filter(|space| self.spaces.iter().any(|known| known.id == *space))?;
        let id = new_id();
        let record = CoreTabSnapshot {
            id: Some(id.clone()),
            url_string: archived.url_string.clone(),
            pinned_url_string: None,
            user_title_override: archived.user_title_override.clone(),
            placement: CoreTabPlacement::Temporary,
            space_id: Some(space.clone()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(now().floor()),
            page_title: archived.page_title.clone(),
            system_image_name: archived.system_image_name.clone(),
        };
        self.tabs.push(Tab { record, loading: false, can_go_back: false, can_go_forward: false });
        if self.selected_space != space {
            self.select_space(&space);
        }
        self.select_tab(&id);
        Some(id)
    }

    /// Only publish the new rows after their Archive write succeeds. Leave the window's history in place.
    pub fn commit_container_edit<T>(&mut self, edit: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let history = std::mem::take(&mut self.undo);
        let mut next = self.clone();
        self.undo = history;
        let result = edit(&mut next)?;
        next.undo = std::mem::take(&mut self.undo);
        *self = next;
        Some(result)
    }

    /// Restore or Undo of a deleted Space or folder: it comes back with its folders and tabs in their order, under
    /// new ids, as the Mac app's `restoreArchivedGroup`: a Space at its place among the Spaces, and shown; a folder in
    /// `to_space` or its own Space and parent folder when they are still there, else at the top of the shown Space.
    /// Pinned tabs come back unloaded. The new Space's or folder's id.
    pub fn restore_archive_group(&mut self, group: &CoreTabArchiveGroup, to_space: Option<&str>) -> Option<String> {
        let original = group.folders.first();
        let known_space = |id: &str| self.spaces.iter().any(|space| space.id == id);
        let space_id = to_space
            .filter(|id| known_space(id))
            .map(str::to_owned)
            .or_else(|| original.map(|folder| folder.space_id.clone()).filter(|id| known_space(id)))
            .unwrap_or_else(|| self.selected_space.clone());
        let parent = original
            .and_then(|folder| folder.parent_folder_id.clone())
            .filter(|parent| self.folders.iter().any(|folder| folder.id == *parent && folder.space_id == space_id));
        let count = usize::from(group.kind == CoreTabArchiveGroupKind::Space)
            + group.folders.len()
            + group.tabs.len()
            + group.split_groups.as_ref().map_or(0, Vec::len);
        let plan = openarc_core::sync::archive::tab_archive_group_restore(
            group.clone(),
            (0..count).map(|_| new_id()).collect(),
            Some(space_id.clone()),
            parent,
            now().floor(),
        )?;
        let container = plan
            .space
            .as_ref()
            .map(|space| space.id.clone())
            .or_else(|| plan.folders.first().map(|folder| folder.id.clone()))?;
        let restored_space = match plan.space {
            Some(space) => {
                let id = space.id.clone();
                let index = group.space_index.map_or(self.spaces.len(), |index| index as usize).min(self.spaces.len());
                self.spaces.insert(index, space);
                id
            }
            None => space_id,
        };
        self.folders.extend(plan.folders);
        // As on startup, a pinned pane is part of the page to be shown. Only an explicit
        // close should leave it out when its sibling is selected.
        let panes: std::collections::HashSet<&str> =
            plan.split_groups.iter().flat_map(|group| group.tab_ids.iter().map(String::as_str)).collect();
        for record in plan.tabs {
            if record.placement == CoreTabPlacement::SpacePinned
                && let Some(id) = &record.id
                && !panes.contains(id.as_str())
            {
                self.unloaded.insert(id.clone());
            }
            self.tabs.push(Tab { record, loading: false, can_go_back: false, can_go_forward: false });
        }
        if !plan.split_groups.is_empty() {
            self.split_groups.get_or_insert_default().extend(plan.split_groups);
        }
        if group.kind == CoreTabArchiveGroupKind::Space {
            if let Some(focused) = plan.focused_today_tab_id {
                self.shown.insert(restored_space.clone(), focused);
            } else if let Some(tab) = self
                .tabs
                .iter()
                .find(|tab| tab.space_id() == restored_space && tab.record.placement == CoreTabPlacement::Temporary)
            {
                self.shown.insert(restored_space.clone(), tab.id().to_owned());
            }
            self.select_space(&restored_space);
        }
        Some(container)
    }

    /// Opens a tab after the selected Space's other tabs without showing it.
    pub(crate) fn open_background_tab_now(&mut self, url: &str) -> TabId {
        let shown = self.shown.get(&self.selected_space).cloned();
        let id = self.open_tab(url);
        if let Some(shown) = shown {
            self.select_tab(&shown);
        }
        id
    }

    /// The download must match the initial request, and the engine must still confirm an empty history.
    pub fn can_close_download_tab(&self, id: &str, source: &str) -> bool {
        self.first_navigations.contains(id)
            && self.tab(id).is_some_and(|tab| {
                tab.record.placement == CoreTabPlacement::Temporary
                    && tab.url() == source
                    && !tab.can_go_back
                    && !tab.can_go_forward
                    && tab.record.user_title_override.is_none()
                    && tab.record.system_image_name.is_none()
                    && self.split_group_of(id).is_none()
                    && self.today_group_of(id).is_none()
            })
    }

    /// The ordinary next-row choice skips Favorites because they have no sidebar row.
    pub fn restore_download_favorite(&mut self, id: &str) {
        if self.shown_tab().is_some_and(|tab| tab.id() == id)
            && let Some(previous) = self.selection_history.iter().rev().nth(1).cloned()
            && !self.unloaded.contains(&previous)
            && self.tab(&previous).is_some_and(Tab::is_favorite)
        {
            self.select_tab(&previous);
        }
    }

    /// A sidebar cross removes the pin, even when its page is still running in the background.
    pub fn sidebar_removes_pin(&self, id: &str) -> bool {
        self.tab(id).is_some_and(Tab::is_pinned) && self.shown_tab().is_none_or(|shown| shown.id() != id)
    }

    /// Closes a tab and shows the one the core picks after it. Returns whether it was there.
    pub fn close_tab(&mut self, id: &str) -> bool {
        self.first_navigations.remove(id);
        let Some(tab) = self.tab(id) else {
            return false;
        };
        let closing = split_tab(tab);
        // Pinned rows without a page are passed over, as the Mac app passes its closed pinned tabs.
        let excluded = std::iter::once(id.to_owned()).chain(self.unloaded.iter().cloned()).collect();
        let next = self.tab_list().tab_after_closing(
            self.split_groups.clone().unwrap_or_default(),
            self.selection_history.clone(),
            Some(closing),
            Some(self.selected_space.clone()),
            excluded,
        );
        // A pinned tab or a Favorite stays, back on its pinned page, as AppKit's `closePinnedTabProcessOrReset` and
        // `closeAppTabProcess` leave it; any other tab goes.
        let home = openarc_core::pinned_url::effective_pinned_url(
            tab.record.placement,
            tab.record.pinned_url_string.clone(),
            tab.record.url_string.clone(),
        );
        let stays = home.is_some();
        match home {
            Some(home) => {
                if let Some(tab) = self.tab_mut(id)
                    && tab.record.url_string != home
                {
                    tab.record.url_string = home;
                    tab.record.page_title = None;
                }
                self.unloaded.insert(id.to_owned());
            }
            None => {
                self.unloaded.remove(id);
                self.revealed_pins.remove(id);
                self.tabs.retain(|tab| tab.id() != id);
            }
        }
        self.selection_history.retain(|tab| tab != id);
        // A closed pane leaves its Split View, which dissolves below two panes; a pinned one stays in it, unshown.
        if !stays && self.split_groups.as_ref().is_some_and(|groups| !groups.is_empty()) {
            self.split_groups =
                Some(openarc_core::split_view::removing(self.split_groups.as_deref().unwrap_or_default(), id));
        }
        let shown_here = self.shown.get(&self.selected_space).is_some_and(|shown| shown == id);
        self.shown.retain(|_, shown| shown != id);
        if shown_here && let Some(next) = next {
            self.select_tab(&next);
        }
        true
    }

    /// What typed text opens: its address, or a search for it.
    pub fn resolve(&self, text: &str) -> Option<CoreNavigationResolution> {
        resolve_navigation(text.to_owned(), crate::ui::settings::prefs::search_engine())
    }

    /// The page's address. The blank page an engine starts every page on is no address of the tab's own, so
    /// it never replaces one.
    pub fn set_url(&mut self, id: &str, url: &str) {
        if let Some(tab) = self.tab_mut(id)
            && !(url == BLANK_PAGE && !tab.record.url_string.is_empty())
            && tab.record.url_string != url
        {
            tab.record.url_string = url.to_owned();
            self.first_navigations.remove(id);
            // A tab whose page changed counts as used, as the Mac app records it on any new address.
            self.advance_activity(id);
        }
    }

    /// A tab whose page never left the blank page it starts on, as when the address it was given went to the app.
    pub fn reset_url_to_blank(&mut self, id: &str) {
        self.first_navigations.remove(id);
        if let Some(tab) = self.tab_mut(id) {
            tab.record.url_string = BLANK_PAGE.to_owned();
        }
    }

    pub fn set_title(&mut self, id: &str, title: &str) {
        if !title.is_empty() && title != BLANK_PAGE {
            self.first_navigations.remove(id);
        }
        if let Some(tab) = self.tab_mut(id)
            && title != BLANK_PAGE
        {
            tab.record.page_title = (!title.is_empty()).then(|| title.to_owned());
        }
    }

    pub fn set_loading(&mut self, id: &str, loading: bool, can_go_back: bool, can_go_forward: bool) {
        if can_go_back || can_go_forward {
            self.first_navigations.remove(id);
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.loading = loading;
            tab.can_go_back = can_go_back;
            tab.can_go_forward = can_go_forward;
        }
    }

    /// The command bar's list before anything is typed: the latest tabs, this Space's first, not the one shown nor
    /// Favorites.
    pub fn recent_tabs(&self, maximum: usize) -> Vec<&Tab> {
        let shown = self.shown_tab().map(|tab| tab.id());
        let (here, elsewhere): (Vec<&Tab>, Vec<&Tab>) = self
            .recent_pages_by_activity()
            .into_iter()
            .filter(|tab| Some(tab.id()) != shown)
            .partition(|tab| tab.space_id() == self.selected_space);
        here.into_iter().chain(elsewhere).take(maximum).collect()
    }

    /// The launcher opens a new copy of a page, including the one on screen, in order of last use across Spaces.
    pub fn recent_launcher_tabs(&self, maximum: usize) -> Vec<&Tab> {
        self.recent_pages_by_activity().into_iter().take(maximum).collect()
    }

    fn recent_pages_by_activity(&self) -> Vec<&Tab> {
        let mut candidates: Vec<&Tab> =
            self.tabs.iter().filter(|tab| !tab.url().is_empty() && !tab.is_favorite()).collect();
        candidates.sort_by(|a, b| {
            let activity = |tab: &Tab| tab.record.last_activity_timestamp.unwrap_or_default();
            activity(b).total_cmp(&activity(a))
        });
        candidates
    }

    /// The tab switcher's cards, at most `limit`, as the core orders them: the tab shown, then the tabs picked
    /// latest, then the rest by last use, leaving out pinned tabs closed back to their rows. Each card is a tab and,
    /// when it is in a Split View, its panes in order.
    pub fn switcher_cards(&self, limit: usize) -> Vec<(TabId, Vec<TabId>)> {
        let id_at = |position: u32| self.tabs.get(position as usize).map(|tab| tab.id().to_owned());
        let list = CoreTabList::new();
        let listed = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| CoreListedTab {
                tab: split_tab(tab),
                ready: true,
                // Restored one after another, a later tab counts as used a moment later.
                last_activity: tab.record.last_activity_timestamp.unwrap_or(self.restored_at + index as f64 * 1e-6),
                url: tab.record.url_string.clone(),
                pinned_url: tab.record.pinned_url_string.clone(),
            })
            .collect();
        list.replace(0, 0, listed);
        list.switcher_cards(
            self.shown_tab().map(|tab| tab.id().to_owned()),
            self.selection_history.iter().rev().cloned().collect(),
            self.unloaded.iter().cloned().collect(),
            self.split_groups.clone().unwrap_or_default(),
            u32::try_from(limit).unwrap_or(u32::MAX),
        )
        .into_iter()
        .filter_map(|card| Some((id_at(card.position)?, card.panes.into_iter().filter_map(id_at).collect())))
        .collect()
    }

    /// The selected Space's sidebar rows.
    pub fn selected_rows(&self) -> SpaceRows {
        self.rows(&self.selected_space.clone())
    }

    /// Favorites, in order.
    pub fn favorites(&self) -> Vec<TabId> {
        let container = CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
        tab_items(self.tree().items(container))
    }

    /// A Space's rows, as the core's sidebar tree orders them.
    pub fn rows(&self, space_id: &str) -> SpaceRows {
        let tree = self.tree();
        let pinned_ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|tab| tab.is_pinned() && tab.space_id() == space_id)
            .map(|tab| tab.id().to_owned())
            .collect();
        let selected = self.shown.get(space_id).and_then(|id| self.tab(id)).map(|tab| CoreSidebarSelection {
            tab_id: tab.id().to_owned(),
            pinned_folder_id: tab.record.pinned_folder_id.clone(),
        });
        let titles: HashMap<&str, &CoreFolderSnapshot> =
            self.folders.iter().map(|folder| (folder.id.as_str(), folder)).collect();
        let revealed = self
            .revealed_pins
            .iter()
            .filter(|(_, folder)| titles.contains_key(folder.as_str()))
            .map(|(id, folder)| CoreSidebarRevealedTabs { folder_id: folder.clone(), tab_ids: vec![id.clone()] })
            .collect();
        let pinned = tree
            .pinned_rows(space_id.to_owned(), pinned_ids, revealed, selected)
            .into_iter()
            .map(|row| match row {
                CoreSidebarPinnedRow::Folder { folder_id, depth, shows_open_tabs, .. } => {
                    let folder = titles.get(folder_id.as_str());
                    SidebarRow::Folder {
                        title: folder.map(|folder| folder.title.clone()).unwrap_or_default(),
                        expanded: folder.is_some_and(|folder| folder.is_expanded),
                        id: folder_id,
                        depth: depth as usize,
                        shows_open_tabs,
                    }
                }
                CoreSidebarPinnedRow::Tab { tab_id, depth, .. } => {
                    SidebarRow::Tab { id: tab_id, depth: depth as usize }
                }
            })
            .collect();
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(space_id.to_owned()),
            folder_id: None,
        };
        SpaceRows { pinned, temporary: tab_items(tree.items(container)) }
    }

    /// A closed section keeps only the displayed pin, flush with the Space, even inside nested folders.
    /// Keep the full tree available for the Library, drag targets and the disclosure button.
    pub fn visible_rows(&self, space: &CoreSpaceSnapshot) -> (SpaceRows, bool) {
        let mut rows = self.rows(&space.id);
        let has_pinned = !rows.pinned.is_empty();
        if space.is_pinned_section_collapsed {
            rows.pinned.clear();
            if let Some(id) = self.shown.get(&space.id)
                && self.tab(id).is_some_and(|tab| tab.is_pinned() && tab.space_id() == space.id)
            {
                rows.pinned.push(SidebarRow::Tab { id: id.clone(), depth: 0 });
            }
        }
        (rows, has_pinned)
    }

    /// Rename Space: the title trimmed; an empty one gives the Space "Space N" by its place, as the Mac app does.
    pub(crate) fn set_space_title_now(&mut self, space_id: &str, title: &str) -> bool {
        let Some(index) = self.spaces.iter().position(|space| space.id == space_id) else { return false };
        let title = openarc_core::tab_selection::trimmed_title(Some(title.to_owned()))
            .unwrap_or_else(|| format!("Space {}", index + 1));
        let space = &mut self.spaces[index];
        if space.title == title {
            return false;
        }
        space.title = title;
        true
    }

    /// Edit Theme Color: the Space's theme, or none for a theme without colors, which leaves the window neutral.
    pub fn set_space_theme(&mut self, space_id: &str, theme: &openarc_core::space_theme::CoreSpaceTheme) -> bool {
        let stored = (!theme.colors.is_empty()).then(|| openarc_core::space_theme::stored(theme.clone())).flatten();
        match self.spaces.iter_mut().find(|space| space.id == space_id) {
            Some(space) if space.color_name != stored => {
                space.color_name = stored;
                true
            }
            _ => false,
        }
    }

    /// In storage, no assignment means the window profile. At the engine boundary only Default has no path.
    pub(crate) fn page_profile(&self, assignment: Option<&str>) -> Option<String> {
        let directory = assignment.unwrap_or(self.window_profile());
        (directory != crate::profiles::WINDOW_PROFILE).then(|| directory.to_owned())
    }

    /// A Favorite belongs to every Space and uses the window's profile.
    pub fn tab_profile(&self, tab: &Tab) -> Option<String> {
        if tab.is_favorite() { self.page_profile(None) } else { self.space_profile(tab.space_id()) }
    }

    /// The Library and links opened in a small window follow the page. An empty Space uses its own profile.
    pub fn shown_page_profile(&self) -> String {
        match self.shown_tab() {
            Some(tab) => self.tab_profile(tab),
            None => self.space_profile(&self.selected_space),
        }
        .unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned())
    }

    /// The profile a Space's pages use, by folder name. Only Default uses the engine's default store.
    pub fn space_profile(&self, space_id: &str) -> Option<String> {
        let space = self.spaces.iter().find(|space| space.id == space_id);
        self.page_profile(space.and_then(|space| space.profile_directory.as_deref()))
    }

    /// Remember the storage profile before a move, Undo, or a peer's replacement of the session.
    pub fn tab_profiles(&self) -> HashMap<TabId, Option<String>> {
        self.tabs().iter().map(|tab| (tab.id().to_owned(), self.tab_profile(tab))).collect()
    }

    pub fn changed_profiles(&self, before: &HashMap<TabId, Option<String>>) -> Vec<TabId> {
        self.tab_profiles()
            .into_iter()
            .filter_map(|(id, profile)| before.get(&id).is_some_and(|old| *old != profile).then_some(id))
            .collect()
    }

    /// Set Profile: the Space's pages use another profile; the window's own is kept as none, as the Mac app's
    /// `setProfile` keeps it.
    pub fn set_space_profile(&mut self, space_id: &str, directory: &str) -> bool {
        let next = (directory != self.window_profile).then(|| directory.to_owned());
        match self.spaces.iter_mut().find(|space| space.id == space_id) {
            Some(space) if space.profile_directory != next => {
                space.profile_directory = next;
                true
            }
            _ => false,
        }
    }

    /// Change Space Icon.
    pub fn set_space_icon(&mut self, space_id: &str, icon: &str) -> bool {
        match self.spaces.iter_mut().find(|space| space.id == space_id) {
            Some(space) if space.system_image_name != icon => {
                space.system_image_name = icon.to_owned();
                true
            }
            _ => false,
        }
    }

    /// The tabs Delete Space closes with it: its pinned rows and other tabs, not Favorites.
    pub fn space_tabs(&self, space_id: &str) -> Vec<TabId> {
        self.tabs
            .iter()
            .filter(|tab| !tab.is_favorite() && tab.space_id() == space_id)
            .map(|tab| tab.id().to_owned())
            .collect()
    }

    /// Delete Space, once its tabs are closed: it goes with its folders, and the window shows the next Space, or the
    /// one before the last. The last Space stays.
    pub fn delete_space(&mut self, space_id: &str) -> bool {
        let Some(index) = self.spaces.iter().position(|space| space.id == space_id) else { return false };
        if self.spaces.len() < 2 {
            return false;
        }
        if self.selected_space == space_id {
            let next = openarc_core::tab_selection::space_after_deleting(index as u32, self.spaces.len() as u32);
            if let Some(next) = next.and_then(|next| self.spaces.get(next as usize)) {
                self.selected_space = next.id.clone();
            }
        }
        self.spaces.remove(index);
        self.folders.retain(|folder| folder.space_id != space_id);
        let removed = self.space_tabs(space_id);
        self.remove_container_tabs(&removed);
        for tab in &mut self.tabs {
            if tab.is_favorite() && tab.space_id() == space_id {
                tab.record.space_id = Some(self.selected_space.clone());
            }
        }
        self.shown.remove(space_id);
        true
    }

    fn folder_container(&self, folder_id: &str) -> Option<CoreSidebarContainer> {
        let folder = self.folders.iter().find(|folder| folder.id == folder_id)?;
        Some(CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(folder.space_id.clone()),
            folder_id: Some(folder_id.to_owned()),
        })
    }

    /// The tabs in a folder and the folders inside it, in order: Copy All Links, Delete.
    pub fn folder_tabs(&self, folder_id: &str) -> Vec<TabId> {
        self.folder_container(folder_id).map(|container| self.tree().tab_ids(container)).unwrap_or_default()
    }

    /// Delete a folder, once its tabs' pages are closed: it goes with the folders inside it and their pinned tabs,
    /// which closing only sent back to their pinned pages.
    pub fn delete_folder(&mut self, folder_id: &str) -> bool {
        if !self.folders.iter().any(|folder| folder.id == folder_id) {
            return false;
        }
        let gone: std::collections::HashSet<String> =
            self.tree().descendant_folder_ids(folder_id.to_owned()).into_iter().chain([folder_id.to_owned()]).collect();
        self.folders.retain(|folder| !gone.contains(&folder.id));
        let removed: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| {
                tab.record.placement == CoreTabPlacement::SpacePinned
                    && tab.record.pinned_folder_id.as_ref().is_some_and(|folder| gone.contains(folder))
            })
            .map(|tab| tab.id().to_owned())
            .collect();
        self.remove_container_tabs(&removed);
        true
    }

    fn remove_container_tabs(&mut self, removed: &[TabId]) {
        let gone: std::collections::HashSet<&str> = removed.iter().map(String::as_str).collect();
        self.tabs.retain(|tab| !gone.contains(tab.id()));
        self.first_navigations.retain(|id| !gone.contains(id.as_str()));
        self.unloaded.retain(|id| !gone.contains(id.as_str()));
        self.revealed_pins.retain(|id, _| !gone.contains(id.as_str()));
        self.shown.retain(|_, id| !gone.contains(id.as_str()));
        self.selection_history.retain(|id| !gone.contains(id.as_str()));
        self.openers.retain(|id, opener| !gone.contains(id.as_str()) && !gone.contains(opener.as_str()));
        if let Some(groups) = &mut self.split_groups {
            for id in removed {
                *groups = openarc_core::split_view::removing(groups, id);
            }
        }
    }

    /// Rename a folder: the title trimmed; an empty one keeps "Untitled".
    pub(crate) fn set_folder_title_now(&mut self, folder_id: &str, title: &str) -> bool {
        let title =
            openarc_core::tab_selection::trimmed_title(Some(title.to_owned())).unwrap_or_else(default_folder_title);
        match self.folders.iter_mut().find(|folder| folder.id == folder_id) {
            Some(folder) if folder.title != title => {
                folder.title = title;
                true
            }
            _ => false,
        }
    }

    /// Change Icon for a folder; `None` gives it the folder's own icon back.
    pub fn set_folder_icon(&mut self, folder_id: &str, icon: Option<String>) -> bool {
        match self.folders.iter_mut().find(|folder| folder.id == folder_id) {
            Some(folder) if folder.system_image_name != icon => {
                folder.system_image_name = icon;
                true
            }
            _ => false,
        }
    }

    /// New Nested Folder: an empty open folder "Untitled" last inside another.
    pub fn create_nested_folder(&mut self, parent_id: &str) -> Option<String> {
        let container = self.folder_container(parent_id)?;
        let space_id = container.space_id.clone().unwrap_or_default();
        let folder_id = new_id();
        self.folders.push(CoreFolderSnapshot {
            id: folder_id.clone(),
            space_id,
            parent_folder_id: Some(parent_id.to_owned()),
            title: default_folder_title(),
            system_image_name: None,
            is_expanded: true,
            pinned_sibling_rank: None,
        });
        self.place_folder_last(container, &folder_id);
        Some(folder_id)
    }

    /// Move to for a folder: it goes first among another Space's pinned rows, with the folders and tabs inside it.
    /// Export into Folder: the Space becomes a closed folder at the top of another Space's pinned rows, with the
    /// Space's name and icon, holding its tabs and then its folders; the Space goes and the other is selected. As
    /// the Mac app's `exportSpace(id:intoFolderInSpaceID:)`.
    pub fn export_space_into_folder(&mut self, space_id: &str, target_id: &str) -> bool {
        if space_id == target_id || self.spaces.len() < 2 || !self.spaces.iter().any(|space| space.id == target_id) {
            return false;
        }
        let Some(space) = self.spaces.iter().find(|space| space.id == space_id).cloned() else { return false };
        self.select_space(space_id);
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.to_owned()),
            folder_id: None,
        };
        let root_folders: Vec<String> = self
            .tree()
            .items(root)
            .into_iter()
            .filter_map(|item| match item {
                CoreSidebarItem::Folder { id } => Some(id),
                _ => None,
            })
            .collect();
        let tab_ids: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| !tab.is_favorite() && tab.space_id() == space_id)
            .filter(|tab| !tab.is_pinned() || tab.record.pinned_folder_id.is_none())
            .map(|tab| tab.id().to_owned())
            .collect();
        let folder = if tab_ids.is_empty() {
            self.create_empty_folder(space_id)
        } else {
            match self.create_folder(&tab_ids) {
                Some(folder) => folder,
                None => return false,
            }
        };
        self.set_folder_title(&folder, &space.title);
        self.set_folder_icon(&folder, Some(space.system_image_name.clone()));
        for inner in self.folders.iter_mut().filter(|candidate| root_folders.contains(&candidate.id)) {
            inner.parent_folder_id = Some(folder.clone());
        }
        if let Some(container) = self.folder_container(&folder) {
            let tree = self.tree();
            let items: Vec<CoreSidebarItem> = tree
                .items(container.clone())
                .into_iter()
                .filter(|item| !matches!(item, CoreSidebarItem::Folder { .. }))
                .chain(root_folders.iter().map(|id| CoreSidebarItem::Folder { id: id.clone() }))
                .collect();
            tree.set_items(container, items);
            self.apply_ranks(&tree);
        }
        if !self.move_folder_to_space(&folder, target_id) {
            return false;
        }
        // It arrives closed, a single row at the top of the other Space.
        if let Some(moved) = self.folders.iter_mut().find(|candidate| candidate.id == folder) {
            moved.is_expanded = false;
        }
        self.select_space(target_id);
        self.delete_space(space_id)
    }

    /// Turn into Space: a new Space after the others, with the folder's name and icon and the theme and profile of
    /// its Space, whose pinned rows are what the folder held, in its order. The folder itself goes; the new Space is
    /// selected. As the Mac app's `turnFolderIntoSpace`.
    /// A Space dragged to another place among the Spaces, as the Mac app's `moveSpace`. Returns whether it moved.
    pub(crate) fn move_space_now(&mut self, id: &str, index: usize) -> bool {
        let Some(from) = self.spaces.iter().position(|space| space.id == id) else { return false };
        let target = index.min(self.spaces.len() - 1);
        if from == target {
            return false;
        }
        let space = self.spaces.remove(from);
        self.spaces.insert(target, space);
        true
    }

    /// Create Space: a new Space after the others with this name, icon and theme, shown, as the Mac app's
    /// `commitCreatingSpace`. A name of only spaces makes none.
    pub fn create_space(
        &mut self,
        title: &str,
        icon: Option<&str>,
        theme: Option<&openarc_core::space_theme::CoreSpaceTheme>,
    ) -> Option<String> {
        let title = openarc_core::tab_selection::trimmed_title(Some(title.to_owned()))?;
        let space_id = new_id();
        self.spaces.push(CoreSpaceSnapshot {
            id: space_id.clone(),
            title,
            system_image_name: icon.map_or_else(|| DEFAULT_SPACE_ICON.to_owned(), str::to_owned),
            is_pinned_section_collapsed: false,
            selected_tab_index: None,
            color_name: None,
            profile_directory: None,
        });
        if let Some(theme) = theme {
            self.set_space_theme(&space_id, theme);
        }
        self.select_space(&space_id);
        Some(space_id)
    }

    pub fn turn_folder_into_space(&mut self, folder_id: &str) -> Option<String> {
        let folder = self.folders.iter().find(|folder| folder.id == folder_id)?.clone();
        let source = self.spaces.iter().find(|space| space.id == folder.space_id)?.clone();
        let container = self.folder_container(folder_id)?;
        let tree = self.tree();
        let order = tree.items(container.clone());
        let tabs: std::collections::HashSet<TabId> = tree.tab_ids(container).into_iter().collect();
        let inner: std::collections::HashSet<String> =
            tree.descendant_folder_ids(folder_id.to_owned()).into_iter().filter(|id| id != folder_id).collect();
        let space_id = new_id();
        self.spaces.push(CoreSpaceSnapshot {
            id: space_id.clone(),
            title: String::new(),
            system_image_name: folder.system_image_name.clone().unwrap_or_else(|| DEFAULT_SPACE_ICON.to_owned()),
            is_pinned_section_collapsed: false,
            selected_tab_index: None,
            color_name: source.color_name.clone(),
            profile_directory: source.profile_directory.clone(),
        });
        // An empty name takes the Space's default one.
        self.set_space_title(&space_id, &folder.title);
        for inner_folder in self.folders.iter_mut().filter(|candidate| inner.contains(&candidate.id)) {
            inner_folder.space_id = space_id.clone();
            if inner_folder.parent_folder_id.as_deref() == Some(folder_id) {
                inner_folder.parent_folder_id = None;
            }
        }
        for tab in self.tabs.iter_mut().filter(|tab| tabs.contains(tab.id())) {
            tab.record.space_id = Some(space_id.clone());
            if tab.record.pinned_folder_id.as_deref() == Some(folder_id) {
                tab.record.pinned_folder_id = None;
            }
        }
        self.folders.retain(|candidate| candidate.id != folder_id);
        let tree = self.tree();
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.clone()),
            folder_id: None,
        };
        tree.set_items(root, order);
        self.apply_ranks(&tree);
        self.select_space(&space_id);
        Some(space_id)
    }

    pub(crate) fn move_folder_to_space_now(&mut self, folder_id: &str, space_id: &str) -> bool {
        let Some(folder) = self.folders.iter().find(|folder| folder.id == folder_id) else { return false };
        if folder.space_id == space_id || !self.spaces.iter().any(|space| space.id == space_id) {
            return false;
        }
        self.note_sync_move(CoreSyncEntityType::Folder, folder_id);
        let tabs: std::collections::HashSet<TabId> = self.folder_tabs(folder_id).into_iter().collect();
        let moving: std::collections::HashSet<String> =
            self.tree().descendant_folder_ids(folder_id.to_owned()).into_iter().chain([folder_id.to_owned()]).collect();
        for folder in self.folders.iter_mut().filter(|folder| moving.contains(&folder.id)) {
            folder.space_id = space_id.to_owned();
            if folder.id == folder_id {
                folder.parent_folder_id = None;
            }
        }
        for tab in self.tabs.iter_mut().filter(|tab| tabs.contains(tab.id())) {
            tab.record.space_id = Some(space_id.to_owned());
        }
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.to_owned()),
            folder_id: None,
        };
        let tree = self.tree();
        let items: Vec<CoreSidebarItem> = std::iter::once(CoreSidebarItem::Folder { id: folder_id.to_owned() })
            .chain(
                tree.items(root.clone())
                    .into_iter()
                    .filter(|item| !matches!(item, CoreSidebarItem::Folder { id } if id == folder_id)),
            )
            .collect();
        tree.set_items(root, items);
        self.apply_ranks(&tree);
        true
    }

    /// Duplicate for a folder: a copy right below it, with copies of its folders and tabs, each tab at its pinned
    /// page, unloaded until shown, as the Mac app's `duplicateFolder`. Returns the copy's ID.
    pub fn duplicate_folder(&mut self, folder_id: &str) -> Option<String> {
        let source = self.folders.iter().find(|folder| folder.id == folder_id)?.clone();
        let parent = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(source.space_id.clone()),
            folder_id: source.parent_folder_id.clone(),
        };
        let tree = self.tree();
        // Every container's copied items, by the copy's ID, filled in depth first.
        let mut planned: Vec<(CoreSidebarContainer, Vec<CoreSidebarItem>)> = Vec::new();
        let copy = self.copy_folder(&tree, &source, source.parent_folder_id.clone(), &mut planned);
        let tree = self.tree();
        let mut siblings = tree.items(parent.clone());
        let position =
            siblings.iter().position(|item| matches!(item, CoreSidebarItem::Folder { id } if id == folder_id))?;
        siblings.retain(|item| !matches!(item, CoreSidebarItem::Folder { id } if *id == copy));
        siblings.insert(position + 1, CoreSidebarItem::Folder { id: copy.clone() });
        tree.set_items(parent, siblings);
        for (container, items) in planned {
            tree.set_items(container, items);
        }
        self.apply_ranks(&tree);
        Some(copy)
    }

    fn copy_folder(
        &mut self,
        tree: &CoreSidebarTree,
        source: &CoreFolderSnapshot,
        parent: Option<String>,
        planned: &mut Vec<(CoreSidebarContainer, Vec<CoreSidebarItem>)>,
    ) -> String {
        let copy = new_id();
        self.folders.push(CoreFolderSnapshot {
            id: copy.clone(),
            parent_folder_id: parent,
            pinned_sibling_rank: None,
            ..source.clone()
        });
        let inside = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(source.space_id.clone()),
            folder_id: Some(source.id.clone()),
        };
        let mut items = Vec::new();
        for item in tree.items(inside) {
            match item {
                CoreSidebarItem::Tab { id } => {
                    let Some(tab) = self.tab(&id).cloned() else { continue };
                    let home = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
                    let tab_id = new_id();
                    self.tabs.push(Tab {
                        record: CoreTabSnapshot {
                            id: Some(tab_id.clone()),
                            url_string: home.clone(),
                            pinned_url_string: Some(home),
                            pinned_folder_id: Some(copy.clone()),
                            pinned_sibling_rank: None,
                            last_activity_timestamp: Some(now()),
                            ..tab.record.clone()
                        },
                        loading: false,
                        can_go_back: false,
                        can_go_forward: false,
                    });
                    items.push(CoreSidebarItem::Tab { id: tab_id });
                }
                CoreSidebarItem::Folder { id } => {
                    let Some(nested) = self.folders.iter().find(|folder| folder.id == id).cloned() else { continue };
                    let nested_copy = self.copy_folder(tree, &nested, Some(copy.clone()), planned);
                    items.push(CoreSidebarItem::Folder { id: nested_copy });
                }
            }
        }
        planned.push((
            CoreSidebarContainer {
                section: CoreSidebarSection::SpacePinned,
                space_id: Some(source.space_id.clone()),
                folder_id: Some(copy.clone()),
            },
            items,
        ));
        copy
    }

    /// Ranks every pinned row by its place in `tree`, as the Mac app's `applyPinnedTree` does: a rank kept from
    /// before would put a row that moved back where it was.
    fn apply_ranks(&mut self, tree: &CoreSidebarTree) {
        let ranked = tree.assign_pinned_ranks(self.layout().tabs, false);
        for planned in ranked {
            if let Some(tab) = self.tab_mut(&planned.id) {
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        for planned in tree.folders() {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
    }

    /// Puts a folder last among a container's rows and ranks the pinned rows anew.
    fn place_folder_last(&mut self, container: CoreSidebarContainer, folder_id: &str) {
        let tree = self.tree();
        let mut items: Vec<CoreSidebarItem> = tree
            .items(container.clone())
            .into_iter()
            .filter(|item| !matches!(item, CoreSidebarItem::Folder { id } if id == folder_id))
            .collect();
        items.push(CoreSidebarItem::Folder { id: folder_id.to_owned() });
        tree.set_items(container, items);
        self.apply_ranks(&tree);
    }

    /// New Folder from a Space's menu: an empty open folder "Untitled" after the Space's pinned rows.
    pub fn create_empty_folder(&mut self, space_id: &str) -> String {
        let folder_id = new_id();
        self.folders.push(CoreFolderSnapshot {
            id: folder_id.clone(),
            space_id: space_id.to_owned(),
            parent_folder_id: None,
            title: default_folder_title(),
            system_image_name: None,
            is_expanded: true,
            pinned_sibling_rank: None,
        });
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space_id.to_owned()),
            folder_id: None,
        };
        self.place_folder_last(root, &folder_id);
        folder_id
    }

    /// A click on a Space's title row with pinned rows: they hide, or show again, as the Mac app's does.
    pub fn toggle_pinned_section(&mut self, space_id: &str) {
        if let Some(space) = self.spaces.iter_mut().find(|space| space.id == space_id) {
            space.is_pinned_section_collapsed = !space.is_pinned_section_collapsed;
        }
    }

    /// Collapse All Folders and Expand All Folders: every folder of a Space.
    pub fn set_folders_expanded(&mut self, space_id: &str, expanded: bool) -> bool {
        let mut changed = false;
        for folder in self.folders.iter_mut().filter(|folder| folder.space_id == space_id) {
            if folder.is_expanded != expanded {
                self.revealed_pins.retain(|_, id| id != &folder.id);
                changed = true;
            }
            folder.is_expanded = expanded;
        }
        changed
    }

    /// Next Tab and Previous Tab: the tab `offset` places from the one shown, in the sidebar's order (Favorites,
    /// then the selected Space's pinned rows as they show, then its other tabs), wrapping around.
    pub fn tab_at_offset(&self, offset: i64) -> Option<TabId> {
        let order = self.sidebar_order();
        if order.is_empty() {
            return None;
        }
        let current = self.shown_tab().and_then(|shown| order.iter().position(|id| id == shown.id()));
        let next = match current {
            Some(index) => (index as i64 + offset).rem_euclid(order.len() as i64) as usize,
            None if offset < 0 => order.len() - 1,
            None => 0,
        };
        Some(order[next].clone())
    }

    /// The sidebar's tabs in its order: Favorites, the selected Space's pinned rows as they show, then its other
    /// tabs.
    fn sidebar_order(&self) -> Vec<TabId> {
        let (rows, _) = self.visible_rows(self.selected_space());
        let mut order = self.favorites();
        order.extend(rows.pinned.into_iter().filter_map(|row| match row {
            SidebarRow::Tab { id, .. } => Some(id),
            SidebarRow::Folder { .. } => None,
        }));
        order.extend(rows.temporary);
        order
    }

    /// Go to Sidebar Item's places (`sidebarItemTabIDs`): the sidebar's tabs in its order, a Split View once, by its
    /// first pane there.
    pub fn sidebar_item_tabs(&self) -> Vec<TabId> {
        let mut shown_splits = Vec::new();
        self.sidebar_order()
            .into_iter()
            .filter(|id| {
                let panes = self.split_panes(id);
                if panes.len() < 2 {
                    return true;
                }
                let first = !shown_splits.contains(&panes);
                if first {
                    shown_splits.push(panes);
                }
                first
            })
            .collect()
    }

    /// Whether any folder of the Space is not yet as Collapse All Folders or Expand All Folders would leave it.
    pub fn can_set_folders_expanded(&self, space_id: &str, expanded: bool) -> bool {
        self.folders.iter().any(|folder| folder.space_id == space_id && folder.is_expanded != expanded)
    }

    /// The Space at that place in the Spaces menu (⌃1 is the first).
    pub fn space_at(&self, index: usize) -> Option<String> {
        self.spaces.get(index).map(|space| space.id.clone())
    }

    pub fn toggle_folder(&mut self, id: &str) {
        if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == id) {
            self.revealed_pins.retain(|_, folder| folder != id);
            folder.is_expanded = !folder.is_expanded;
        }
    }

    /// The session as the store keeps it, with each Space's shown row recorded.
    fn note_sync_move(&mut self, entity_type: CoreSyncEntityType, id: &str) {
        let moved = CoreSyncEntityRef::new(entity_type, id);
        if !self.sync_moves.contains(&moved) {
            self.sync_moves.push(moved);
        }
    }

    fn row_layout(&self) -> Layout {
        let mut layout: Layout = self
            .tree()
            .children()
            .into_iter()
            .map(|children| {
                let rows = children
                    .items
                    .into_iter()
                    .map(|item| match item {
                        CoreSidebarItem::Tab { id } => (false, id),
                        CoreSidebarItem::Folder { id } => (true, id),
                    })
                    .collect();
                (undo::container_key(&children.container), rows)
            })
            .collect();
        layout.sort();
        layout
    }

    /// What the person moved since the last save, for [`SessionStorage::save_moved`]: the tabs and folders still
    /// here, in the session's order. `None` when they moved nothing, and when something else changed place since
    /// the last save too (a folder made around tabs, a pin, another move the session did not record): the save
    /// then tells what moved from the two sessions alone, as it does without this.
    pub fn sync_moves(&self) -> Option<Vec<CoreSyncEntityRef>> {
        let position = |moved: &CoreSyncEntityRef| match moved.entity_type {
            CoreSyncEntityType::Tab => self.tabs.iter().position(|tab| tab.id() == moved.entity_id),
            CoreSyncEntityType::Folder => self.folders.iter().position(|folder| folder.id == moved.entity_id),
            CoreSyncEntityType::Space => None,
        };
        let mut moved: Vec<(usize, &CoreSyncEntityRef)> =
            self.sync_moves.iter().filter_map(|moved| Some((position(moved)?, moved))).collect();
        if moved.is_empty() {
            return None;
        }
        // Folders before tabs, each in the session's order.
        moved.sort_by_key(|(position, moved)| (moved.entity_type == CoreSyncEntityType::Tab, *position));
        let moved: Vec<CoreSyncEntityRef> = moved.into_iter().map(|(_, moved)| moved.clone()).collect();
        // The rows the moves took along: a moved folder's tabs and the folders inside it.
        let mut carried: std::collections::HashSet<(bool, String)> = std::collections::HashSet::new();
        for item in &moved {
            let folder = item.entity_type == CoreSyncEntityType::Folder;
            carried.insert((folder, item.entity_id.clone()));
            if folder {
                carried.extend(self.folder_and_descendants(&item.entity_id).into_iter().map(|id| (true, id)));
                carried.extend(self.folder_tabs(&item.entity_id).into_iter().map(|id| (false, id)));
            }
        }
        let current = self.row_layout();
        let present = |layout: &Layout| -> std::collections::HashSet<(bool, String)> {
            layout.iter().flat_map(|(_, rows)| rows.iter().cloned()).collect()
        };
        let (before, after) = (present(&self.saved_layout), present(&current));
        // Without the moved rows, and the rows made or gone since, every container holds what it held, in order.
        let rest = |layout: &Layout| -> Layout {
            layout
                .iter()
                .map(|(container, rows)| {
                    let rows: Vec<(bool, String)> = rows
                        .iter()
                        .filter(|row| !carried.contains(*row) && before.contains(*row) && after.contains(*row))
                        .cloned()
                        .collect();
                    (container.clone(), rows)
                })
                .filter(|(_, rows)| !rows.is_empty())
                .collect()
        };
        (rest(&self.saved_layout) == rest(&current)).then_some(moved)
    }

    /// The session was saved as it is: the moves are told, and the rows are where the store has them.
    pub fn clear_sync_moves(&mut self) {
        self.sync_moves.clear();
        self.saved_layout = self.row_layout();
    }

    pub fn snapshot(&self) -> CoreSessionSnapshot {
        let spaces = self
            .spaces
            .iter()
            .map(|space| {
                let mut space = space.clone();
                let rows = self.rows(&space.id);
                let ordered = rows
                    .pinned
                    .iter()
                    .filter_map(|row| match row {
                        SidebarRow::Tab { id, .. } => Some(id),
                        SidebarRow::Folder { .. } => None,
                    })
                    .chain(rows.temporary.iter());
                space.selected_tab_index = self
                    .shown
                    .get(&space.id)
                    .and_then(|shown| ordered.clone().position(|id| id == shown))
                    .map(|index| index as i64);
                space
            })
            .collect();
        CoreSessionSnapshot {
            spaces: Some(spaces),
            pinned_tab_folders: Some(self.folders.clone()),
            tabs: self.tabs.iter().map(|tab| tab.record.clone()).collect(),
            split_groups: self.split_groups.clone(),
        }
    }

    /// Puts a tab right after another in that one's section and folder, as the Mac app's `placeTab` does for a
    /// Split View's new pane.
    pub(crate) fn place_after(&mut self, tab_id: &str, anchor_id: &str) -> bool {
        let Some(anchor) = self.tab(anchor_id).cloned() else { return false };
        let container = CoreSidebarContainer {
            section: section_of(anchor.record.placement),
            space_id: (!anchor.is_favorite()).then(|| anchor.space_id().to_owned()),
            folder_id: anchor.record.pinned_folder_id.clone(),
        };
        let siblings: Vec<CoreSidebarItem> = self
            .tree()
            .items(container.clone())
            .into_iter()
            .filter(|item| !matches!(item, CoreSidebarItem::Tab { id } if id == tab_id))
            .collect();
        let Some(index) =
            siblings.iter().position(|item| matches!(item, CoreSidebarItem::Tab { id } if id == anchor_id))
        else {
            return false;
        };
        let before = siblings.get(index + 1).cloned();
        self.drop_tab(
            tab_id,
            container,
            before,
            anchor.space_id().to_owned(),
            anchor.record.placement,
            anchor.record.pinned_folder_id.clone(),
        )
    }

    fn tree(&self) -> Arc<CoreSidebarTree> {
        CoreSidebarTree::new(self.layout())
    }

    /// Moves a tab before another in the sidebar, into that tab's section and folder, as the core plans
    /// the drop. Returns whether anything moved.
    pub(crate) fn move_tab_before_now(&mut self, dragged: &str, target: &str) -> bool {
        if dragged == target {
            return false;
        }
        let Some(target_tab) = self.tab(target) else {
            return false;
        };
        let container = CoreSidebarContainer {
            section: section_of(target_tab.record.placement),
            space_id: (!target_tab.is_favorite()).then(|| target_tab.space_id().to_owned()),
            folder_id: target_tab.record.pinned_folder_id.clone(),
        };
        let (space, placement, folder) =
            (target_tab.space_id().to_owned(), target_tab.record.placement, target_tab.record.pinned_folder_id.clone());
        self.drop_tab(
            dragged,
            container,
            Some(CoreSidebarItem::Tab { id: target.to_owned() }),
            space,
            placement,
            folder,
        )
    }

    /// The rows a sidebar container holds, in order.
    pub fn sidebar_items(&self, container: CoreSidebarContainer) -> Vec<CoreSidebarItem> {
        self.tree().items(container)
    }

    /// A folder and the folders inside it, at any depth.
    pub fn folder_and_descendants(&self, id: &str) -> Vec<String> {
        self.tree().descendant_folder_ids(id.to_owned())
    }

    /// Where a drag's tab goes into `container`: the section, Space and folder it takes there. A Favorite keeps its
    /// Space; a Favorite dropped into a Space takes that one.
    fn drop_placement(
        &self,
        dragged: &str,
        container: &CoreSidebarContainer,
    ) -> Option<(String, CoreTabPlacement, Option<String>)> {
        let tab = self.tab(dragged)?;
        let placement = match container.section {
            CoreSidebarSection::App => CoreTabPlacement::App,
            CoreSidebarSection::SpacePinned => CoreTabPlacement::SpacePinned,
            CoreSidebarSection::Temporary => CoreTabPlacement::Temporary,
        };
        let space = container.space_id.clone().unwrap_or_else(|| tab.space_id().to_owned());
        Some((space, placement, container.folder_id.clone()))
    }

    /// Whether a sidebar drag can let `dragged` go into `container` before `before` (last without): the core plans
    /// a change there.
    pub fn can_drop_tab_into(
        &self,
        dragged: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        let Some((space, placement, folder)) = self.drop_placement(dragged, &container) else { return false };
        self.drop_plan(dragged, container, before, space, placement, folder).is_some()
    }

    /// A sidebar drag let `dragged` go into `container`, before `before` or last, as the core plans it. Returns
    /// whether it moved.
    pub(crate) fn drop_tab_into_now(
        &mut self,
        dragged: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        let Some((space, placement, folder)) = self.drop_placement(dragged, &container) else { return false };
        self.drop_tab(dragged, container, before, space, placement, folder)
    }

    fn drop_plan(
        &self,
        dragged: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
        space_id: String,
        placement: CoreTabPlacement,
        folder: Option<String>,
    ) -> Option<openarc_core::sidebar::CoreSidebarMovePlan> {
        let dragged_tab = self.tab(dragged)?;
        let moved = CoreSidebarTab {
            id: dragged.to_owned(),
            space_id,
            placement,
            pinned_folder_id: folder,
            pinned_sibling_rank: dragged_tab.record.pinned_sibling_rank,
        };
        let changes_more = dragged_tab.record.placement != placement;
        let drop = CoreSidebarDrop {
            primary: CoreSidebarItem::Tab { id: dragged.to_owned() },
            tab_ids: vec![dragged.to_owned()],
            container,
            before_item: before,
        };
        sidebar_move_plan(self.layout(), drop, Some(vec![moved]), changes_more)
    }

    /// Moves a tab into `container`, before `before` or last, with the Space, section and folder it lands in, as
    /// the core plans the drop.
    fn drop_tab(
        &mut self,
        dragged: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
        space_id: String,
        placement: CoreTabPlacement,
        folder: Option<String>,
    ) -> bool {
        let Some(plan) = self.drop_plan(dragged, container, before, space_id, placement, folder) else {
            return false;
        };
        self.note_sync_move(CoreSyncEntityType::Tab, dragged);
        let mut remaining: HashMap<String, Tab> = self.tabs.drain(..).map(|tab| (tab.id().to_owned(), tab)).collect();
        for planned in plan.tabs {
            if let Some(mut tab) = remaining.remove(&planned.id) {
                // The page it comes back to follows the section, as the Mac app's `pinnedURLString(for:movingTo:)`.
                if tab.record.placement != planned.placement {
                    tab.record.pinned_url_string = openarc_core::pinned_url::pinned_url_after_move(
                        tab.record.placement,
                        tab.record.pinned_url_string.clone(),
                        tab.record.url_string.clone(),
                        planned.placement,
                    );
                }
                tab.record.placement = planned.placement;
                tab.record.space_id = Some(planned.space_id);
                tab.record.pinned_folder_id = planned.pinned_folder_id;
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
                self.tabs.push(tab);
            }
        }
        self.tabs.extend(remaining.into_values());
        for planned in plan.folders {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.parent_folder_id = planned.parent_folder_id;
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        true
    }

    fn folder_plan(
        &self,
        folder: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> Option<openarc_core::sidebar::CoreSidebarMovePlan> {
        let drop = CoreSidebarDrop {
            primary: CoreSidebarItem::Folder { id: folder.to_owned() },
            tab_ids: self.folder_tabs(folder),
            container,
            before_item: before,
        };
        sidebar_move_plan(self.layout(), drop, None, false)
    }

    /// Whether a sidebar drag can let a folder go into `container` before `before` (last without).
    pub fn can_drop_folder_into(
        &self,
        folder: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        self.folder_plan(folder, container, before).is_some()
    }

    /// A sidebar drag let a folder go into `container`, before `before` or last, with the folders and tabs in it.
    /// Returns whether it moved.
    pub(crate) fn drop_folder_into_now(
        &mut self,
        folder: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        let Some(plan) = self.folder_plan(folder, container, before) else { return false };
        self.note_sync_move(CoreSyncEntityType::Folder, folder);
        let mut remaining: HashMap<String, Tab> = self.tabs.drain(..).map(|tab| (tab.id().to_owned(), tab)).collect();
        for planned in plan.tabs {
            if let Some(mut tab) = remaining.remove(&planned.id) {
                // The folder's tabs follow it into another Space.
                tab.record.space_id = Some(planned.space_id);
                tab.record.pinned_folder_id = planned.pinned_folder_id;
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
                self.tabs.push(tab);
            }
        }
        self.tabs.extend(remaining.into_values());
        for planned in plan.folders {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.space_id = planned.space_id;
                folder.parent_folder_id = planned.parent_folder_id;
                folder.is_expanded = planned.is_expanded;
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        true
    }

    /// The Spaces a tab can move to with Move to: the others, for any tab but a Favorite.
    pub fn spaces_for_moving(&self, id: &str) -> Vec<CoreSpaceSnapshot> {
        match self.tab(id) {
            Some(tab) if !tab.is_favorite() => {
                self.spaces.iter().filter(|space| space.id != tab.space_id()).cloned().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Move to: the tab goes to the top of the same section in another Space and is the tab that Space shows; the
    /// window stays, showing another tab if it showed this one.
    pub(crate) fn move_tab_to_space_now(&mut self, id: &str, space_id: &str) -> bool {
        let Some(tab) = self.tab(id) else {
            return false;
        };
        let placement = tab.record.placement;
        let source = tab.space_id().to_owned();
        if tab.is_favorite() || source == space_id || !self.spaces.iter().any(|space| space.id == space_id) {
            return false;
        }
        let container = CoreSidebarContainer {
            section: section_of(placement),
            space_id: Some(space_id.to_owned()),
            folder_id: None,
        };
        let first = self.tree().items(container.clone()).into_iter().next();
        if !self.drop_tab(id, container, first, space_id.to_owned(), placement, None) {
            return false;
        }
        self.touch(id);
        if self.shown.get(&source).is_some_and(|shown| shown == id) {
            self.shown.remove(&source);
            if let Some(next) = self.tab_list().space_shown_tab(source.clone(), None, Vec::new()) {
                self.shown.insert(source, next);
            }
        }
        self.shown.insert(space_id.to_owned(), id.to_owned());
        true
    }

    /// A named move takes the selected tab or its whole Split View to the top of the destination.
    pub(crate) fn move_tab_to_top_now(&mut self, id: &str, container: CoreSidebarContainer) -> bool {
        let Some(tab) = self.tab(id) else { return false };
        let source = tab.space_id().to_owned();
        let Some(space_id) = container.space_id.clone() else { return false };
        let panes = self.split_panes(id);
        if container.section == CoreSidebarSection::App
            || panes.iter().any(|pane| self.tab(pane).is_none_or(|tab| tab.is_favorite() || tab.space_id() != source))
        {
            return false;
        }
        let first = self
            .tree()
            .items(container.clone())
            .into_iter()
            .find(|item| !matches!(item, CoreSidebarItem::Tab { id } if panes.contains(id)));
        // One drop plan validates the Space and folder and moves every pane, or none.
        if !self.drop_tabs_into(id, &panes, container, first) {
            return false;
        }
        self.touch(id);
        if source != space_id {
            if self.shown.get(&source).is_some_and(|shown| panes.contains(shown)) {
                self.shown.remove(&source);
                if let Some(next) = self.tab_list().space_shown_tab(source.clone(), None, Vec::new()) {
                    self.shown.insert(source, next);
                }
            }
            self.shown.insert(space_id, id.to_owned());
        }
        true
    }

    /// Open this folder and its ancestors. A malformed parent chain can loop or cross a Space boundary.
    pub fn open_folder(&mut self, id: &str) {
        let Some(space) = self.folders.iter().find(|folder| folder.id == id).map(|folder| folder.space_id.clone())
        else {
            return;
        };
        let mut visited = std::collections::HashSet::new();
        let mut next = Some(id.to_owned());
        while let Some(current) = next
            && visited.insert(current.clone())
            && let Some(folder) =
                self.folders.iter_mut().find(|folder| folder.id == current && folder.space_id == space)
        {
            self.revealed_pins.retain(|_, id| id != &folder.id);
            folder.is_expanded = true;
            next = folder.parent_folder_id.clone();
        }
    }

    /// Change Icon: a symbol or emoji in place of the tab's site icon; `None` gives the site's icon back.
    pub fn set_tab_icon(&mut self, id: &str, icon: Option<String>) -> bool {
        match self.tab_mut(id) {
            Some(tab) if tab.record.system_image_name != icon => {
                tab.record.system_image_name = icon;
                true
            }
            _ => false,
        }
    }

    /// The title the person gave a tab, trimmed; an empty one gives the row the page's title back.
    pub(crate) fn set_user_title_now(&mut self, id: &str, title: &str) -> bool {
        let title = openarc_core::tab_selection::trimmed_title(Some(title.to_owned()));
        match self.tab_mut(id) {
            Some(tab) if tab.record.user_title_override != title => {
                tab.record.user_title_override = title;
                true
            }
            _ => false,
        }
    }

    /// Pins a tab of the selected Space after its last top-level pinned tab, its page becoming its pinned one.
    /// Returns whether it moved.
    pub(crate) fn pin_now(&mut self, id: &str) -> bool {
        let Some(tab) = self.tab(id) else {
            return false;
        };
        if tab.is_pinned() || tab.is_favorite() || tab.space_id() != self.selected_space {
            return false;
        }
        let space = self.selected_space.clone();
        let roots: Vec<SidebarRow> = self
            .rows(&space)
            .pinned
            .into_iter()
            .filter(|row| matches!(row, SidebarRow::Tab { depth: 0, .. } | SidebarRow::Folder { depth: 0, .. }))
            .collect();
        let after_last_tab =
            roots.iter().rposition(|row| matches!(row, SidebarRow::Tab { .. })).map_or(0, |index| index + 1);
        let before = roots.get(after_last_tab).map(|row| match row {
            SidebarRow::Tab { id, .. } => CoreSidebarItem::Tab { id: id.clone() },
            SidebarRow::Folder { id, .. } => CoreSidebarItem::Folder { id: id.clone() },
        });
        let root = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        if !self.drop_tab(id, root, before, space, CoreTabPlacement::SpacePinned, None) {
            return false;
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.record.pinned_url_string = openarc_core::pinned_url::effective_pinned_url(
                CoreTabPlacement::SpacePinned,
                None,
                tab.record.url_string.clone(),
            );
        }
        true
    }

    /// Remove Pin: a pinned tab of the selected Space goes last among its other tabs and keeps no pinned page.
    pub(crate) fn unpin_now(&mut self, id: &str) -> bool {
        let Some(tab) = self.tab(id) else {
            return false;
        };
        if !tab.is_pinned() || tab.space_id() != self.selected_space {
            return false;
        }
        let space = tab.space_id().to_owned();
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        if !self.drop_tab(id, container, None, space, CoreTabPlacement::Temporary, None) {
            return false;
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.record.pinned_url_string = None;
            tab.record.pinned_sibling_rank = None;
        }
        true
    }

    /// Closes a tab for good, pinned or a Favorite too, whose close otherwise keeps its row. Returns whether it was
    /// there.
    pub fn remove_tab(&mut self, id: &str) -> bool {
        let Some(tab) = self.tab_mut(id) else { return false };
        tab.record.placement = CoreTabPlacement::Temporary;
        tab.record.pinned_url_string = None;
        tab.record.pinned_folder_id = None;
        tab.record.pinned_sibling_rank = None;
        self.close_tab(id)
    }

    /// Remove Favorite: the Favorite goes last among the selected Space's other tabs, as AppKit's
    /// `removeAppTabFavorite` moves it.
    pub fn remove_favorite(&mut self, id: &str) -> bool {
        if !self.tab(id).is_some_and(Tab::is_favorite) {
            return false;
        }
        let space = self.selected_space.clone();
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        if !self.drop_tab(id, container, None, space, CoreTabPlacement::Temporary, None) {
            return false;
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.record.pinned_url_string = None;
            tab.record.pinned_sibling_rank = None;
        }
        true
    }

    /// Replace Pinned URL with Current: a pinned tab comes back to the page it shows now.
    pub fn replace_pinned_url_with_current(&mut self, id: &str) -> bool {
        match self.tab_mut(id) {
            Some(tab) if tab.record.placement != CoreTabPlacement::Temporary && !tab.record.url_string.is_empty() => {
                tab.record.pinned_url_string = Some(tab.record.url_string.clone());
                true
            }
            _ => false,
        }
    }

    /// Edit Pinned URL…: a pinned tab or Favorite comes back to `url` from now on, kept as the core normalizes it,
    /// as the Mac app's `setPinnedURLString`. Text that names no page, or the same page, changes nothing.
    pub fn set_pinned_url(&mut self, id: &str, url: Option<&str>) -> bool {
        let Some(url) = openarc_core::pinned_url::normalized_pinned_url(url.map(str::to_owned)) else { return false };
        match self.tab_mut(id) {
            Some(tab)
                if tab.record.placement != CoreTabPlacement::Temporary
                    && tab.record.pinned_url_string.as_deref() != Some(url.as_str()) =>
            {
                tab.record.pinned_url_string = Some(url);
                true
            }
            _ => false,
        }
    }

    /// Separate From Pinned Tab, as the Mac app's `separateFromPinnedTab`: the page a pinned tab of the selected Space
    /// has gone to opens as a new tab at the top of the Space's other tabs, shown, and the pinned tab comes back to
    /// its pinned page. Returns the new tab.
    pub fn separate_from_pinned_tab(&mut self, id: &str) -> Option<TabId> {
        let tab = self.tab(id)?.clone();
        if !tab.is_away_from_pinned() || tab.space_id() != self.selected_space {
            return None;
        }
        let pinned = tab.record.pinned_url_string.clone()?;
        let page = self.open_tab(tab.url());
        self.tab(&page)?;
        let first = self.selected_rows().temporary.into_iter().find(|sibling| *sibling != page);
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(self.selected_space.clone()),
            folder_id: None,
        };
        let before = first.map(|id| CoreSidebarItem::Tab { id });
        self.drop_tab(&page, container, before, self.selected_space.clone(), CoreTabPlacement::Temporary, None);
        self.set_url(id, &pinned);
        Some(page)
    }

    /// Only tabs of the selected Space and Favorites can be duplicated, since new tabs open there.
    pub fn can_duplicate(&self, id: &str) -> bool {
        self.tab(id).is_some_and(|tab| tab.is_favorite() || tab.space_id() == self.selected_space)
    }

    /// Duplicate: a new tab with the same page, shown, right below a temporary original or at the top of the
    /// other tabs.
    pub(crate) fn duplicate_tab_now(&mut self, id: &str) -> Option<TabId> {
        if !self.can_duplicate(id) {
            return None;
        }
        let original = self.tab(id)?.clone();
        let copy = self.open_tab(original.url());
        self.tab(&copy)?;
        let siblings: Vec<TabId> =
            self.selected_rows().temporary.into_iter().filter(|sibling| *sibling != copy).collect();
        let index = if original.record.placement == CoreTabPlacement::Temporary {
            siblings.iter().position(|sibling| sibling == id).map_or(0, |index| index + 1)
        } else {
            0
        };
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(self.selected_space.clone()),
            folder_id: None,
        };
        let before = siblings.get(index).map(|id| CoreSidebarItem::Tab { id: id.clone() });
        self.drop_tab(&copy, container, before, self.selected_space.clone(), CoreTabPlacement::Temporary, None);
        Some(copy)
    }

    /// The tabs New Folder takes from a row's menu: that row's and the shown tab, when they are in the Space's
    /// pinned rows or other tabs.
    pub fn folder_creation_tabs(&self, clicked: &str) -> Vec<TabId> {
        let Some(tab) = self.tab(clicked).filter(|tab| !tab.is_favorite()) else {
            return Vec::new();
        };
        let space = tab.space_id().to_owned();
        let listed = |id: &str| self.tab(id).is_some_and(|tab| !tab.is_favorite() && tab.space_id() == space);
        let mut ids = vec![clicked.to_owned()];
        if let Some(shown) = self.shown.get(&space)
            && shown != clicked
            && listed(shown)
        {
            ids.push(shown.clone());
        }
        ids
    }

    /// New Folder: the tabs move into a new open folder "Untitled" among the selected Space's pinned rows, where
    /// the first of them was pinned, or after the pinned rows. Returns the folder's ID.
    pub(crate) fn create_folder_now(&mut self, tab_ids: &[TabId]) -> Option<String> {
        let space = self.selected_space.clone();
        let pinned_root = |space: &str| CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.to_owned()),
            folder_id: None,
        };
        let rows = self.rows(&space);
        let in_space = |id: &TabId| self.tab(id).is_some_and(|tab| !tab.is_favorite() && tab.space_id() == space);
        // Pinned tabs first, then the others, each in their order.
        let pinned_tabs = self.tree().tab_ids(pinned_root(&space));
        let ordered: Vec<TabId> = pinned_tabs
            .iter()
            .chain(rows.temporary.iter())
            .filter(|id| tab_ids.contains(id) && in_space(id))
            .cloned()
            .collect();
        if ordered.is_empty() {
            return None;
        }
        let folder_id = new_id();
        let roots = self.tree().roots_with_new_folder(space.clone(), ordered.clone(), folder_id.clone());
        self.folders.push(CoreFolderSnapshot {
            id: folder_id.clone(),
            space_id: space.clone(),
            parent_folder_id: None,
            title: default_folder_title(),
            system_image_name: None,
            is_expanded: true,
            pinned_sibling_rank: None,
        });
        for id in &ordered {
            if let Some(tab) = self.tab_mut(id) {
                tab.record.pinned_url_string = openarc_core::pinned_url::effective_pinned_url(
                    CoreTabPlacement::SpacePinned,
                    tab.record.pinned_url_string.clone(),
                    tab.record.url_string.clone(),
                );
                tab.record.placement = CoreTabPlacement::SpacePinned;
                tab.record.pinned_folder_id = Some(folder_id.clone());
            }
        }
        let tree = self.tree();
        tree.set_items(pinned_root(&space), roots);
        tree.set_items(
            CoreSidebarContainer {
                section: CoreSidebarSection::SpacePinned,
                space_id: Some(space.clone()),
                folder_id: Some(folder_id.clone()),
            },
            ordered.iter().map(|id| CoreSidebarItem::Tab { id: id.clone() }).collect(),
        );
        let ranked = tree.assign_pinned_ranks(self.layout().tabs, false);
        for planned in ranked {
            if let Some(tab) = self.tab_mut(&planned.id) {
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        for planned in tree.folders() {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        Some(folder_id)
    }

    fn layout(&self) -> CoreSidebarLayout {
        CoreSidebarLayout {
            space_ids: self.spaces.iter().map(|space| space.id.clone()).collect(),
            app_tab_ids: self.tabs.iter().filter(|tab| tab.is_favorite()).map(|tab| tab.id().to_owned()).collect(),
            tabs: self
                .tabs
                .iter()
                .map(|tab| CoreSidebarTab {
                    id: tab.id().to_owned(),
                    space_id: tab.space_id().to_owned(),
                    placement: tab.record.placement,
                    pinned_folder_id: tab.record.pinned_folder_id.clone(),
                    pinned_sibling_rank: tab.record.pinned_sibling_rank,
                })
                .collect(),
            folders: self
                .folders
                .iter()
                .map(|folder| CoreSidebarFolder {
                    id: folder.id.clone(),
                    space_id: folder.space_id.clone(),
                    parent_folder_id: folder.parent_folder_id.clone(),
                    is_expanded: folder.is_expanded,
                    pinned_sibling_rank: folder.pinned_sibling_rank,
                })
                .collect(),
        }
    }

    fn tab_list(&self) -> Arc<CoreTabList> {
        let list = CoreTabList::new();
        let listed = self
            .tabs
            .iter()
            .map(|tab| CoreListedTab {
                tab: split_tab(tab),
                ready: true,
                last_activity: tab.record.last_activity_timestamp.unwrap_or_default(),
                url: tab.record.url_string.clone(),
                pinned_url: tab.record.pinned_url_string.clone(),
            })
            .collect();
        list.replace(0, 0, listed);
        list
    }
}

fn section_of(placement: CoreTabPlacement) -> CoreSidebarSection {
    match placement {
        CoreTabPlacement::App => CoreSidebarSection::App,
        CoreTabPlacement::SpacePinned => CoreSidebarSection::SpacePinned,
        CoreTabPlacement::Temporary => CoreSidebarSection::Temporary,
    }
}

fn split_tab(tab: &Tab) -> CoreSplitTab {
    CoreSplitTab {
        id: tab.id().to_owned(),
        sync_id: tab.id().to_owned(),
        space_id: tab.space_id().to_owned(),
        placement: tab.record.placement,
        pinned_folder_id: tab.record.pinned_folder_id.clone(),
    }
}

fn tab_items(items: Vec<CoreSidebarItem>) -> Vec<TabId> {
    items
        .into_iter()
        .filter_map(|item| match item {
            CoreSidebarItem::Tab { id } => Some(id),
            CoreSidebarItem::Folder { .. } => None,
        })
        .collect()
}

impl Session {
    /// Records that a tab was viewed now, in whole seconds and never earlier than before, as the Mac app's
    /// `advancedActivityDate` does: tabs viewed within one second stay level, and their order then decides.
    fn touch(&mut self, id: &str) {
        if self.viewing {
            self.advance_activity(id);
        }
    }

    fn advance_activity(&mut self, id: &str) {
        let now = now().floor();
        if let Some(tab) = self.tab_mut(id) {
            let old = tab.record.last_activity_timestamp.unwrap_or(f64::NEG_INFINITY);
            if now > old {
                tab.record.last_activity_timestamp = Some(now);
            }
        }
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |duration| duration.as_secs_f64())
}

/// A new tab ID: a random UUID, as the Mac app makes them.
pub(crate) fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

mod pick;

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, space: &str, placement: CoreTabPlacement, url: &str) -> CoreTabSnapshot {
        CoreTabSnapshot {
            id: Some(id.to_owned()),
            url_string: url.to_owned(),
            pinned_url_string: None,
            user_title_override: None,
            placement,
            space_id: Some(space.to_owned()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: None,
            page_title: None,
            system_image_name: None,
        }
    }

    #[test]
    fn one_clear_undo_recovers_each_same_url_tab_around_the_rows_we_kept() {
        let storage = ProfileStorage {
            store: CoreSessionStore::new(":memory:".into(), DEFAULT_SPACE_TITLE.into()).unwrap(),
            path: PathBuf::new(),
            today_groups: TodayGroupsPlace::File(PathBuf::new()),
        };
        let mut session = Session::new(None);
        let ids = ["A", "B", "Keep", "C", "Agent", "D"].map(|title| {
            let id = session.open_page_tab("https://same.example/", true);
            session.set_title(&id, title);
            id
        });
        session.select_tab(&ids[2]);
        assert!(session.set_user_title(&ids[2], "Selected"));
        let earlier = session.undo_name(false);
        storage.save(session.snapshot()).unwrap();
        let close = [0, 1, 3, 5].map(|i| ids[i].clone());

        let space = session.selected_space().id.clone();
        assert!(!session.archive_background_tabs(&storage.store, &space, &[ids[0].clone(), ids[2].clone()]));
        assert_eq!(session.undo_name(false), earlier);
        assert_eq!(session.selected_rows().temporary, ids);
        assert!(storage.archived("", 10).is_empty());
        assert!(session.archive_background_tabs(&storage.store, &space, &close));

        assert_eq!(session.selected_rows().temporary, [ids[2].clone(), ids[4].clone()]);
        assert_eq!(storage.archived("", 10).len(), close.len());
        assert!(session.archive_undo_token().is_some());

        let entry = session.take_undo(false).unwrap();
        assert_eq!(entry.name, CLEAR);
        let UndoStep::Steps(steps) = entry.step.clone() else { panic!() };
        assert_eq!(steps.len(), close.len());
        let inverse = UndoStep::perform_batch(steps, |step| {
            let UndoStep::Reopen(closed) = step else { panic!() };
            let archive_id = closed.archive_id.clone().unwrap();
            let saved = storage.store.load_archive_entry(archive_id).unwrap().unwrap();
            assert_eq!(saved.tab.id, closed.record.id);
            let tab = session.reopen_closed(Some(&storage), &closed).unwrap().unwrap();
            assert!(!ids.contains(&tab));
            Some(UndoStep::Close { tab, archives: true })
        });
        session.finish_undo(false, &entry, inverse);
        assert_eq!(session.undo_name(false), earlier);
        assert_eq!(session.undo_name(true), Some(CLEAR));
        assert_eq!(session.shown_tab().unwrap().id(), ids[2]);
        assert_eq!(session.selected_rows().temporary[4], ids[4]);
        assert!(storage.archived("", 10).is_empty());
        let saved = storage.load().unwrap().unwrap();
        let titles: Vec<_> = saved.tabs.iter().map(|tab| tab.page_title.as_deref().unwrap()).collect();
        assert_eq!(titles, ["A", "B", "Keep", "C", "Agent", "D"]);
    }

    fn archived_fixture() -> (Session, ProfileStorage, CoreTabArchiveEntry) {
        let storage = ProfileStorage {
            store: CoreSessionStore::new(":memory:".into(), DEFAULT_SPACE_TITLE.into()).unwrap(),
            path: PathBuf::new(),
            today_groups: TodayGroupsPlace::File(PathBuf::new()),
        };
        let mut session = Session::new(None);
        session.open_tab("https://stay.example/");
        let id = session.open_tab("https://closed.example/");
        storage.save(session.snapshot()).unwrap();
        let entry = CoreTabArchiveEntry {
            id: new_id(),
            tab: session.tab_record(&id).unwrap(),
            archived_at: now().floor(),
            title: Some("Closed".into()),
            closed_by: None,
            group: None,
        };
        let place = session.place_of(&id).unwrap();
        session.close_tab(&id);
        storage.archive(session.snapshot(), entry.clone()).unwrap();
        session.record_closed(entry.tab.clone(), place, Some(entry.id.clone()));
        (session, storage, entry)
    }

    #[test]
    fn a_stale_archive_row_cannot_change_the_session_or_open_a_page() {
        let (mut session, storage, entry) = archived_fixture();
        let selected = session.shown_tab().unwrap().id().to_owned();
        assert!(storage.remove_archived(&entry.id));
        let result = session.restore_persisted(&storage, &entry.id, |draft| draft.restore_archived_tab(&entry.tab));
        assert!(result.is_err());
        assert_eq!(session.shown_tab().unwrap().id(), selected);
        assert_eq!(session.snapshot().tabs.len(), 1);
        assert_eq!(storage.load().unwrap().unwrap().tabs.len(), 1);
        assert_eq!(session.undo_name(false), Some(ARCHIVE_TAB));
    }

    #[test]
    fn undo_close_consumes_the_archive_entry_with_a_fresh_tab_id() {
        let (mut session, storage, entry) = archived_fixture();
        let undo = session.take_undo(false).unwrap();
        let UndoStep::Reopen(closed) = &undo.step else { panic!() };
        let old_id = entry.tab.id.unwrap();
        let id = session.reopen_archived(&storage, closed).unwrap().unwrap();
        assert_ne!(id, old_id);
        assert!(session.tab(&id).is_some());
        assert!(storage.archived("", 10).is_empty());
        let saved = storage.load().unwrap().unwrap();
        assert!(saved.tabs.iter().any(|tab| tab.id.as_deref() == Some(id.as_str())));
    }

    #[test]
    fn untitled_file_tabs_show_the_name_and_keep_the_full_address() {
        let mut session = Session::new(None);
        let url = "file:///tmp/Report%202026.pdf#page=3";
        let id = session.open_page_tab(url, true);
        let tab = session.tab_mut(&id).unwrap();
        assert_eq!(tab.display_title(), "Report 2026.pdf");
        assert_eq!(tab.display_url(), url);
        tab.record.page_title = Some("Annual report".into());
        assert_eq!(tab.display_title(), "Annual report");
    }

    #[test]
    fn restored_calendar_tabs_keep_their_home_while_showing_another_page() {
        let home = "https://outlook.live.com/calendar/team/";
        let away = "https://example.org/away";
        for placement in [CoreTabPlacement::App, CoreTabPlacement::SpacePinned] {
            let mut saved = tab("calendar", "s", placement, away);
            saved.pinned_url_string = Some(home.to_owned());
            let session = Session::new(Some(CoreSessionSnapshot {
                spaces: Some(vec![space("s", None)]),
                tabs: vec![saved],
                ..Default::default()
            }));
            let restored = session.tab("calendar").unwrap();
            assert_eq!(restored.url(), away);
            assert_eq!(restored.record.pinned_url_string.as_deref(), Some(home));
        }
    }

    #[test]
    fn sidebar_cross_removes_a_background_pin_and_undo_restores_its_place() {
        for loaded in [false, true] {
            let mut session = Session::new(None);
            let pin = session.open_pinned_tab_last_now("https://first.example/");
            let neighbor = session.open_pinned_tab_last_now("https://next.example/");
            session.select_tab(&pin);
            assert!(!session.sidebar_removes_pin(&pin));
            if !loaded {
                assert!(session.close_tab(&pin));
                assert!(session.tab(&pin).is_some());
            }
            session.select_tab(&neighbor);
            assert_eq!(session.unloaded.contains(&pin), !loaded);
            assert!(session.sidebar_removes_pin(&pin));
            assert!(session.remove_tab_with_undo(&pin));
            assert!(session.tab(&pin).is_none());
            assert!(!session.unloaded.contains(&pin));
            assert_eq!(session.shown_tab().unwrap().id(), neighbor);
            let UndoStep::Reopen(closed) = session.take_undo(false).unwrap().step else { panic!() };
            assert!(closed.archive_id.is_none());
            assert_eq!(session.reopen(&closed), Some(pin.clone()));
            assert!(session.tab(&pin).unwrap().is_pinned());
            assert_eq!(session.shown_tab().unwrap().id(), neighbor);
            let rows = session.rows(&session.selected_space);
            assert!(matches!(&rows.pinned[0], SidebarRow::Tab { id, .. } if id == &pin));
        }
    }

    #[test]
    fn closing_a_pinned_tab_or_favorite_keeps_it_on_its_pinned_page() {
        let mut pinned = tab("p", "s", CoreTabPlacement::SpacePinned, "https://away.example/");
        pinned.pinned_url_string = Some("https://home.example/".to_owned());
        pinned.page_title = Some("Away".to_owned());
        let favorite = tab("f", "s", CoreTabPlacement::App, "https://favorite.example/");
        let temporary = tab("t", "s", CoreTabPlacement::Temporary, "https://temporary.example/");
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", None)]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![pinned, favorite, temporary],
            split_groups: None,
        }));
        for id in ["p", "f", "t"] {
            session.select_tab(id);
            assert!(session.close_tab(id));
        }
        let pinned = session.tab("p").expect("the pinned tab stays");
        assert_eq!(pinned.url(), "https://home.example/");
        assert_eq!(pinned.record.page_title, None);
        assert_eq!(session.tab("f").map(Tab::url), Some("https://favorite.example/"));
        assert!(session.tab("t").is_none());
        assert_eq!(session.favorites(), vec!["f".to_owned()]);
    }

    #[test]
    fn a_tab_pinned_last_follows_the_last_pinned_tab_before_folders() {
        let pinned = tab("p", "s", CoreTabPlacement::SpacePinned, "https://home.example/");
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", None)]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![pinned, tab("t", "s", CoreTabPlacement::Temporary, "https://temporary.example/")],
            split_groups: None,
        }));
        let folder = session.create_empty_folder("s");
        let id = session.open_pinned_tab_last("openarc://easel/x");
        let shown = session.shown_tab().expect("the new tab shows");
        assert_eq!(shown.id(), id);
        assert!(shown.is_pinned());
        assert_eq!(shown.record.pinned_url_string.as_deref(), Some("openarc://easel/x"));
        let roots: Vec<String> = session
            .rows("s")
            .pinned
            .into_iter()
            .map(|row| match row {
                SidebarRow::Tab { id, .. } | SidebarRow::Folder { id, .. } => id,
            })
            .collect();
        assert_eq!(roots, vec!["p".to_owned(), id.clone(), folder]);
        assert!(session.remove_tab(&id));
        assert!(session.tab(&id).is_none());
    }

    #[test]
    fn removing_a_favorite_puts_it_last_among_the_spaces_tabs() {
        let mut session = sample();
        assert!(session.remove_favorite("f"));
        assert!(session.favorites().is_empty());
        let rows = session.rows("work");
        assert_eq!(rows.temporary.last().map(String::as_str), Some("f"));
        assert!(!session.remove_favorite("b"));
    }

    #[test]
    fn next_tab_follows_the_sidebar_and_wraps() {
        let mut session = sample();
        session.select_tab("a");
        assert_eq!(session.tab_at_offset(1).as_deref(), Some("b"));
        assert_eq!(session.tab_at_offset(-1).as_deref(), Some("f"));
        session.select_tab("c");
        assert_eq!(session.tab_at_offset(1).as_deref(), Some("f"));
    }

    #[test]
    fn the_switcher_lists_the_tab_shown_then_the_latest_picked_with_a_split_as_one_card() {
        let mut pinned = tab("p", "s", CoreTabPlacement::SpacePinned, "https://pinned.example/");
        pinned.pinned_url_string = Some("https://pinned.example/".to_owned());
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", None)]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![
                pinned,
                tab("a", "s", CoreTabPlacement::Temporary, "https://a.example/"),
                tab("b", "s", CoreTabPlacement::Temporary, "https://b.example/"),
                tab("c", "s", CoreTabPlacement::Temporary, "https://c.example/"),
            ],
            split_groups: None,
        }));
        for id in ["p", "a", "b", "c"] {
            session.select_tab(id);
        }
        // A pinned tab closed back to its row has no page to show.
        session.select_tab("p");
        assert!(session.close_tab("p"));
        session.select_tab("a");
        let ids = |cards: Vec<(TabId, Vec<TabId>)>| cards.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(session.switcher_cards(5)), ["a", "c", "b"]);
        assert_eq!(ids(session.switcher_cards(2)), ["a", "c"]);
        assert!(session.open_in_split("b", "a").is_some());
        session.select_tab("a");
        let cards = session.switcher_cards(5);
        assert_eq!(ids(cards.clone()), ["a", "c"]);
        assert_eq!(cards[0].1, ["a", "b"]);
        assert!(cards[1].1.is_empty());
    }

    #[test]
    fn a_spaces_tab_counts_as_picked_when_the_space_is_selected() {
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", None), space("t", None)]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![
                tab("a", "s", CoreTabPlacement::Temporary, "https://a.example/"),
                tab("b", "s", CoreTabPlacement::Temporary, "https://b.example/"),
                tab("g", "t", CoreTabPlacement::Temporary, "https://g.example/"),
            ],
            split_groups: None,
        }));
        session.select_tab("g");
        session.select_tab("b");
        session.select_tab("a");
        session.select_space("t");
        session.select_space_offset(1);
        let ids = |cards: Vec<(TabId, Vec<TabId>)>| cards.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        // Back in the first Space its tab is shown, and the other Space's tab was picked just before.
        assert_eq!(ids(session.switcher_cards(5)), ["a", "g", "b"]);
    }

    #[test]
    fn tabs_count_as_used_when_picked_in_an_active_window_or_navigated() {
        let mut session = sample();
        // Picked while the window is in the background: not counted.
        session.select_tab("b");
        assert_eq!(session.tab("b").and_then(|tab| tab.record.last_activity_timestamp), None);
        // A new page counts whenever it comes.
        session.set_url("c", "https://elsewhere.example/");
        assert!(session.tab("c").and_then(|tab| tab.record.last_activity_timestamp).is_some());
        // Becoming active counts the tab shown, and picking counts from then on.
        session.set_viewing(true);
        assert!(session.tab("b").and_then(|tab| tab.record.last_activity_timestamp).is_some());
        session.select_tab("d");
        assert!(session.tab("d").and_then(|tab| tab.record.last_activity_timestamp).is_some());
    }

    #[test]
    fn a_space_exports_into_a_closed_folder_of_another() {
        let mut session = sample();
        session.select_space("work");
        assert!(session.export_space_into_folder("work", "home"));
        assert_eq!(session.selected_space().id, "home");
        assert!(!session.spaces.iter().any(|space| space.id == "work"));
        let folder = session.folders.iter().find(|folder| folder.space_id == "home").expect("the exported folder");
        assert_eq!(folder.title, "work");
        assert!(!folder.is_expanded);
        let held = session.folder_tabs(&folder.id.clone());
        for id in ["a", "b", "c"] {
            assert!(held.contains(&id.to_owned()), "{id} is in the folder");
        }
        assert_eq!(session.favorites(), vec!["f".to_owned()]);
    }

    #[test]
    fn a_folder_turns_into_a_space_with_what_it_held() {
        let mut session = sample();
        let folder = session.create_folder(&["a".to_owned()]).expect("a folder of the pinned tab");
        session.set_folder_title(&folder, "Reading");
        let space = session.turn_folder_into_space(&folder).expect("a Space");
        assert_eq!(session.selected_space().id, space);
        assert_eq!(session.selected_space().title, "Reading");
        assert!(!session.folders.iter().any(|candidate| candidate.id == folder));
        let rows = session.rows(&space);
        assert_eq!(rows.pinned, vec![SidebarRow::Tab { id: "a".into(), depth: 0 }]);
        assert!(session.tab("a").is_some_and(|tab| tab.is_pinned() && tab.record.pinned_folder_id.is_none()));
    }

    fn space(id: &str, selected: Option<i64>) -> CoreSpaceSnapshot {
        CoreSpaceSnapshot {
            id: id.to_owned(),
            title: id.to_owned(),
            system_image_name: DEFAULT_SPACE_ICON.to_owned(),
            is_pinned_section_collapsed: false,
            selected_tab_index: selected,
            color_name: None,
            profile_directory: None,
        }
    }

    pub(super) fn sample() -> Session {
        Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("work", Some(1)), space("home", None)]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![
                tab("a", "work", CoreTabPlacement::SpacePinned, "https://a.example/"),
                tab("b", "work", CoreTabPlacement::Temporary, "https://b.example/"),
                tab("c", "work", CoreTabPlacement::Temporary, "https://c.example/"),
                tab("d", "home", CoreTabPlacement::Temporary, "https://d.example/"),
                tab("f", "work", CoreTabPlacement::App, "https://f.example/"),
            ],
            split_groups: None,
        }))
    }

    #[test]
    fn a_save_names_the_persons_move_only_when_nothing_else_changed_place() {
        // A drag alone: sync is told the dragged tab moved, not the row it passed.
        let mut session = sample();
        assert!(session.sync_moves().is_none());
        session.open_tab("https://e.example/");
        session.clear_sync_moves();
        let today = session.rows("work").temporary;
        assert!(session.move_tab_before(&today[2], &today[0]));
        let moved = session.sync_moves().expect("the drag is told");
        assert_eq!(moved.iter().map(|moved| moved.entity_id.as_str()).collect::<Vec<_>>(), [today[2].as_str()]);
        // With a rename and a close beside it the move is still the only thing that changed place.
        assert!(session.set_user_title(&today[2], "Renamed"));
        assert!(session.close_tab(&today[1]));
        assert_eq!(session.sync_moves().map(|moved| moved.len()), Some(1));
        // Once saved, nothing is left to tell.
        session.clear_sync_moves();
        assert!(session.sync_moves().is_none());

        // A drag beside a change the session does not record as a move (a folder made around a tab): the save
        // tells what moved from the two sessions, since the dragged tab alone would not explain them.
        let mut session = sample();
        session.open_tab("https://e.example/");
        session.clear_sync_moves();
        let today = session.rows("work").temporary;
        assert!(session.move_tab_before(&today[2], &today[0]));
        assert!(session.create_folder(&[today[1].clone()]).is_some());
        assert!(session.sync_moves().is_none());

        // A folder moved to another Space takes its tabs along: the folder alone is told.
        let mut session = sample();
        let folder = session.create_folder(&["a".to_owned()]).expect("a folder");
        session.clear_sync_moves();
        assert!(session.move_folder_to_space(&folder, "home"));
        let moved = session.sync_moves().expect("the folder's move is told");
        assert_eq!(moved.len(), 1);
        assert!(moved[0].entity_type == CoreSyncEntityType::Folder && moved[0].entity_id == folder);

        // The account's session replaces this window's: its unsaved move is not told afterwards.
        let mut session = sample();
        session.open_tab("https://e.example/");
        session.clear_sync_moves();
        let today = session.rows("work").temporary;
        assert!(session.move_tab_before(&today[2], &today[0]));
        let snapshot = sample().snapshot();
        session.follow_peer(snapshot, Vec::new());
        assert!(session.sync_moves().is_none());
    }

    #[test]
    fn the_tabs_nobody_used_for_the_lifetime_expire_except_the_shown_ones() {
        let mut session = sample();
        let now = 2_000_000.;
        for (tab, used) in session.tabs.iter_mut().zip([0., 0., 1_950_000., 0., 0.]) {
            tab.record.last_activity_timestamp = Some(used);
        }
        // "b" was last used long ago but is shown; "c" was used within the day; "d" is in another Space; pinned
        // tabs and Favorites never expire.
        session.select_space("work");
        assert!(session.expired_today_tabs(&["b".to_owned()], 86_400, now, 100).is_empty());
        assert_eq!(session.expired_today_tabs(&[], 86_400, now, 100), ["b"]);
        assert_eq!(session.expired_today_tabs(&[], 3_600, now, 100), ["b", "c"]);
        assert_eq!(session.expired_today_tabs(&[], 3_600, now, 1), ["b"]);
    }

    #[test]
    fn moving_a_split_across_profiles_replaces_both_pages_on_move_and_undo() {
        for (owner, target) in [("Default", "Other"), ("Profile 1", "Default"), ("Profile 1", "Profile 2")] {
            let mut session = Session::for_profile(owner, Some(sample().snapshot()));
            session.set_space_profile("home", target);
            session.open_in_split("c", "b").unwrap();
            let before = session.tab_profiles();
            assert!(session.move_tab_to_top(
                "c",
                CoreSidebarContainer {
                    section: CoreSidebarSection::Temporary,
                    space_id: Some("home".into()),
                    folder_id: None,
                }
            ));
            let mut moved = session.changed_profiles(&before);
            moved.sort();
            assert_eq!(moved, ["b", "c"]);
            let after = session.tab_profiles();
            assert_eq!(after["f"], before["f"]);
            assert_eq!(after["b"].as_deref().unwrap_or("Default"), target);
            let entry = session.take_undo(false).unwrap();
            let UndoStep::Arrange { target, changed } = entry.step else { panic!("expected a move") };
            session.apply_arrangement(&target, &changed);
            let mut restored = session.changed_profiles(&after);
            restored.sort();
            assert_eq!(restored, moved);
            assert!(session.changed_profiles(&before).is_empty());
        }
    }

    #[test]
    fn named_move_takes_the_whole_split_to_the_top_of_the_target_space() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        session.select_tab("c");
        let today = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some("home".into()),
            folder_id: None,
        };
        assert!(session.move_tab_to_top("c", today.clone()));
        assert_eq!(session.rows("home").temporary, ["b", "c", "d"]);
        assert_eq!(session.shown.get("home").map(String::as_str), Some("c"));
        assert!(session.rows("work").temporary.is_empty());
        assert_eq!(session.undo_name(false), Some(undo::MOVE));
        session.prune_split_groups();
        assert_eq!(session.split_panes("b"), ["b", "c"]);
        assert!(!session.move_tab_to_top("f", today));
        let folder = session.create_empty_folder("work");
        let mut pinned = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some("home".into()),
            folder_id: Some(folder.clone()),
        };
        assert!(!session.move_tab_to_top("b", pinned.clone()));
        pinned.space_id = Some("work".into());
        assert!(session.move_tab_to_top("b", pinned));
        assert_eq!(session.folder_tabs(&folder), ["b", "c"]);
        session.prune_split_groups();
        assert_eq!(session.split_panes("c"), ["b", "c"]);
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step.clone() else { panic!("expected one move") };
        session.apply_arrangement(&target, &changed);
        session.finish_undo(false, &entry, None);
        assert_eq!(session.rows("home").temporary, ["b", "c", "d"]);
        assert!(session.folder_tabs(&folder).is_empty());
    }

    #[test]
    fn named_folder_stops_at_a_cycle_or_another_space() {
        let mut session = sample();
        let root = session.create_empty_folder("work");
        let child = session.create_nested_folder(&root).unwrap();
        let other = session.create_empty_folder("home");
        for folder in &mut session.folders {
            folder.is_expanded = false;
        }
        let parent = |session: &mut Session, id: &str| {
            session.folders.iter_mut().find(|folder| folder.id == root).unwrap().parent_folder_id = Some(id.into());
        };
        parent(&mut session, &child);
        session.open_folder(&child);
        assert!(session.folders.iter().filter(|folder| folder.space_id == "work").all(|folder| folder.is_expanded));
        parent(&mut session, &other);
        session.open_folder(&child);
        assert!(!session.folders.iter().find(|folder| folder.id == other).unwrap().is_expanded);
    }

    #[test]
    fn a_failed_container_write_leaves_the_rows_and_history_alone() {
        let mut session = sample();
        let entry = openarc_core::sync::archive::tab_archive_group_entry(
            session.snapshot(),
            CoreTabArchiveGroupKind::Space,
            "work".into(),
            "entry".into(),
            1.,
        )
        .unwrap();
        let result: Option<()> = session.commit_container_edit(|next| {
            assert!(next.delete_space("work"));
            None
        });
        assert!(result.is_none());
        assert_eq!(session.space_tabs("work").len(), 3);
        session.record_deleted_group(entry.group.unwrap(), Some(entry.id));
        let step = session.take_undo(false).unwrap();
        session.retry_container_undo(false, step);
        assert_eq!(session.undo_name(false), Some(undo::DELETE_SPACE));
    }

    #[test]
    fn undo_deleted_folder_restores_the_split_with_new_ids() {
        let mut session = sample();
        let folder = session.create_empty_folder("work");
        session.tab_mut("a").unwrap().record.pinned_folder_id = Some(folder.clone());
        session.open_in_split("b", "a").unwrap();
        let original = session.split_group_of("a").unwrap();
        let entry = openarc_core::sync::archive::tab_archive_group_entry(
            session.snapshot(),
            CoreTabArchiveGroupKind::Folder,
            folder.clone(),
            "entry".into(),
            1.,
        )
        .unwrap();
        for tab in session.folder_tabs(&folder) {
            session.close_tab(&tab);
        }
        assert!(session.delete_folder(&folder));
        session.record_deleted_group(entry.group.unwrap(), Some(entry.id));
        let UndoStep::RestoreGroup { group, .. } = session.take_undo(false).unwrap().step else { panic!() };
        let restored = session.restore_archive_group(&group, Some("home")).unwrap();
        let tabs = session.folder_tabs(&restored);
        assert_eq!(tabs.len(), 2);
        assert_eq!(session.split_panes(&tabs[0]), tabs);
        let split = session.split_group_of(&tabs[0]).unwrap();
        assert_ne!(split.id, original.id);
        assert_eq!(split.focused_tab_id.as_ref(), Some(&tabs[1]));
        session.select_tab(&tabs[1]);
        assert_eq!(session.shown_split_panes(&tabs[1]), tabs);
        session.close_tab(&tabs[0]);
        assert_eq!(session.shown_split_panes(&tabs[1]), [tabs[1].clone()]);
    }

    #[test]
    fn a_deleted_folder_takes_its_pinned_tabs_and_comes_back_whole() {
        let mut session = sample();
        let folder = session.create_empty_folder("work");
        let a = session.tab("a").unwrap().record.clone();
        session.tabs.iter_mut().find(|tab| tab.id() == "a").unwrap().record.pinned_folder_id = Some(folder.clone());
        let entry = openarc_core::sync::archive::tab_archive_group_entry(
            session.snapshot(),
            CoreTabArchiveGroupKind::Folder,
            folder.clone(),
            "entry".into(),
            1.,
        )
        .unwrap();
        let group = entry.group.unwrap();
        assert_eq!(group.tabs.len(), 1);
        for tab in session.folder_tabs(&folder) {
            session.close_tab(&tab);
        }
        assert!(session.delete_folder(&folder));
        assert!(session.tab("a").is_none(), "the pinned tab goes with its folder");
        let restored = session.restore_archive_group(&group, None).unwrap();
        let back = session.tabs.iter().find(|tab| tab.record.pinned_folder_id.as_deref() == Some(&restored)).unwrap();
        assert_eq!(back.record.url_string, a.url_string);
        assert!(session.folders.iter().any(|folder| folder.id == restored));
    }

    #[test]
    fn a_deleted_space_comes_back_where_it_was_with_its_tabs() {
        let mut session = sample();
        let folder = session.create_empty_folder("work");
        session.tab_mut("a").unwrap().record.pinned_folder_id = Some(folder);
        session.open_in_split("c", "b").unwrap();
        let entry = openarc_core::sync::archive::tab_archive_group_entry(
            session.snapshot(),
            CoreTabArchiveGroupKind::Space,
            "work".into(),
            "entry".into(),
            1.,
        )
        .unwrap();
        let group = entry.group.unwrap();
        for tab in session.space_tabs("work") {
            session.close_tab(&tab);
        }
        assert!(session.delete_space("work"));
        assert_eq!(session.spaces.len(), 1);
        let id = session.restore_archive_group(&group, None).unwrap();
        assert_eq!(session.spaces[0].id, id, "first again");
        assert_eq!(session.spaces[0].title, "work");
        assert_eq!(session.selected_space().id, id);
        let rows = session.rows(&id);
        assert!(session.folders.iter().any(|folder| folder.space_id == id));
        assert_eq!(session.space_tabs(&id).len(), 3);
        assert_eq!(session.shown_tab().unwrap().space_id(), id);
        assert_eq!(rows.temporary.len(), 2);
        assert_eq!(session.split_panes(&rows.temporary[0]), rows.temporary);
        assert_eq!(session.shown_tab().unwrap().id(), rows.temporary[1]);
        assert_eq!(session.tab("f").unwrap().space_id(), "home");
        assert_eq!(session.favorites(), vec!["f".to_owned()], "Favorites never left");
    }

    #[test]
    fn rows_put_pinned_tabs_first() {
        let session = sample();
        let rows = session.rows("work");
        assert_eq!(rows.pinned, vec![SidebarRow::Tab { id: "a".into(), depth: 0 }]);
        assert_eq!(rows.temporary, vec!["b".to_owned(), "c".to_owned()]);
        assert_eq!(session.favorites(), vec!["f".to_owned()]);
    }

    #[test]
    fn restores_the_saved_row() {
        let session = sample();
        assert_eq!(session.shown_tab().map(Tab::id), Some("b"));
    }

    #[test]
    fn closing_goes_back_to_the_tab_shown_at_launch() {
        let mut session = sample();
        session.select_tab("c");
        assert!(session.close_tab("c"));
        assert_eq!(session.shown_tab().map(Tab::id), Some("b"));
    }

    #[test]
    fn closing_a_pinned_tab_at_launch_passes_over_pinned_rows_without_a_page() {
        // Blue and Green pinned, Green shown at launch (row 1): Blue came back without its page, so the row after
        // Green among those with one is Orange, not Google.
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", Some(1))]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![
                tab("blue", "s", CoreTabPlacement::SpacePinned, "https://blue.example/"),
                tab("green", "s", CoreTabPlacement::SpacePinned, "https://green.example/"),
                tab("google", "s", CoreTabPlacement::Temporary, "https://google.example/"),
                tab("orange", "s", CoreTabPlacement::Temporary, "https://orange.example/"),
            ],
            split_groups: None,
        }));
        assert_eq!(session.shown_tab().map(Tab::id), Some("green"));
        assert!(session.close_tab("green"));
        assert_eq!(session.shown_tab().map(Tab::id), Some("orange"));
    }

    #[test]
    fn closing_a_pinned_tab_after_showing_the_others_takes_the_next_row() {
        let mut session = Session::new(Some(CoreSessionSnapshot {
            spaces: Some(vec![space("s", Some(1))]),
            pinned_tab_folders: Some(Vec::new()),
            tabs: vec![
                tab("blue", "s", CoreTabPlacement::SpacePinned, "https://blue.example/"),
                tab("green", "s", CoreTabPlacement::SpacePinned, "https://green.example/"),
                tab("google", "s", CoreTabPlacement::Temporary, "https://google.example/"),
            ],
            split_groups: None,
        }));
        session.select_tab("blue");
        session.select_tab("green");
        session.selection_history.clear();
        assert!(session.close_tab("green"));
        assert_eq!(session.shown_tab().map(Tab::id), Some("google"));
    }

    #[test]
    fn closing_the_shown_tab_shows_another_in_its_space() {
        let mut session = sample();
        session.select_tab("c");
        session.select_tab("b");
        assert!(session.close_tab("b"));
        assert_eq!(session.shown_tab().map(Tab::id), Some("c"));
        assert!(session.tab("b").is_none());
    }

    #[test]
    fn opens_tabs_in_the_selected_space() {
        let mut session = sample();
        session.select_space("home");
        let id = session.open_tab("https://new.example/");
        assert_eq!(session.tab(&id).map(Tab::space_id), Some("home"));
        assert_eq!(session.rows("home").temporary.last(), Some(&id));
        assert_eq!(session.shown_tab().map(Tab::id), Some(id.as_str()));
    }

    #[test]
    fn private_bookmarks_tabs_and_split_copies_skip_plugin_decisions() {
        let mut private = Session::new_incognito();
        let mut regular = Session::new(None);
        let address = "https://fixture.example.com/private?marker=local";
        let ordinary = "https://fixture.example.com/ordinary";
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = seen.clone();
        set_tab_opening_hook(Some(Box::new(move |url| {
            log.borrow_mut().push(url.to_owned());
            TabOpening::Cancel
        })));
        let first = private.open_tab(address);
        let second = private.open_tab("https://fixture.example.com/second");
        let stopped = regular.open_tab(ordinary);
        let grouped = private.open_in_split(&second, &first);
        let duplicated = private.duplicate_split(&first);
        set_tab_opening_hook(None);
        assert_eq!(*seen.borrow(), [ordinary]);
        assert!(regular.tab(&stopped).is_none());
        assert_eq!(private.tab(&first).map(Tab::url), Some(address));
        assert!(grouped.is_some() && duplicated);
        assert_eq!(private.tabs().len(), 4);
        assert_eq!(private.ask_opening_hook(|| Some("link.opening")), None);
        assert_eq!(regular.ask_opening_hook(|| Some("link.opening")), Some("link.opening"));
    }

    #[test]
    fn a_tab_opening_hook_sends_an_address_elsewhere_or_stops_it() {
        set_tab_opening_hook(Some(Box::new(|url| {
            if url.contains("blocked") {
                TabOpening::Cancel
            } else if url.contains("old") {
                TabOpening::Redirect("https://new.example/".into())
            } else {
                TabOpening::Open
            }
        })));
        let mut session = sample();
        let shown = session.shown_tab().map(|tab| tab.id().to_owned());
        let count = session.tabs().len();
        let stopped = session.open_tab("https://blocked.example/");
        assert!(session.tab(&stopped).is_none());
        assert_eq!(session.tabs().len(), count);
        assert_eq!(session.shown_tab().map(|tab| tab.id().to_owned()), shown);
        let sent = session.open_tab("https://old.example/");
        assert_eq!(session.tab(&sent).map(Tab::url), Some("https://new.example/"));
        // A page the engine made opens as it is.
        let page = session.open_page_tab("https://blocked.example/", false);
        assert!(session.tab(&page).is_some());
        assert_eq!(session.shown_tab().map(Tab::id), Some(sent.as_str()));
        set_tab_opening_hook(None);
    }

    #[test]
    fn a_note_opens_at_the_top_of_the_other_tabs() {
        let mut session = sample();
        session.select_space("work");
        let id = session.open_tab_at_top("openarc://notes/A1");
        assert_eq!(session.rows("work").temporary.first(), Some(&id));
        assert_eq!(session.shown_tab().map(Tab::id), Some(id.as_str()));
    }

    #[test]
    fn duplicate_lands_below_a_temporary_original() {
        let mut session = sample();
        let copy = session.duplicate_tab("b").unwrap();
        assert_eq!(session.rows("work").temporary, vec!["b".to_owned(), copy.clone(), "c".to_owned()]);
        assert_eq!(session.tab(&copy).map(Tab::url), Some("https://b.example/"));
        assert_eq!(session.shown_tab().map(Tab::id), Some(copy.as_str()));
        // A pinned original's copy goes to the top of the other tabs; another Space's tab has none.
        let pinned_copy = session.duplicate_tab("a").unwrap();
        assert_eq!(session.rows("work").temporary.first(), Some(&pinned_copy));
        assert!(session.duplicate_tab("d").is_none());
    }

    #[test]
    fn a_page_opened_tab_goes_under_its_opener() {
        let mut session = sample();
        // From a temporary tab: under it, after what it opened before.
        let first = session.open_page_tab("https://first.example/", false);
        session.place_tab_opened(&first, "b");
        let second = session.open_page_tab("https://second.example/", false);
        session.place_tab_opened(&second, "b");
        assert_eq!(session.rows("work").temporary, vec!["b".to_owned(), first.clone(), second.clone(), "c".to_owned()]);
        // From a pinned tab: at the top of Today.
        let pinned = session.open_page_tab("https://pinned.example/", true);
        session.place_tab_opened(&pinned, "a");
        assert_eq!(session.rows("work").temporary.first(), Some(&pinned));
    }

    #[test]
    fn move_to_puts_the_tab_atop_the_other_space() {
        let mut session = sample();
        assert_eq!(session.spaces_for_moving("c").iter().map(|space| space.id.as_str()).collect::<Vec<_>>(), ["home"]);
        assert!(session.spaces_for_moving("f").is_empty());
        assert!(session.move_tab_to_space("b", "home"));
        assert_eq!(session.rows("home").temporary, vec!["b".to_owned(), "d".to_owned()]);
        assert_eq!(session.rows("work").temporary, vec!["c".to_owned()]);
        // The window stays in its Space and shows another tab there; the other Space shows the moved one.
        assert_eq!(session.selected_space().id, "work");
        assert_ne!(session.shown_tab().map(Tab::id), Some("b"));
        session.select_space("home");
        assert_eq!(session.shown_tab().map(Tab::id), Some("b"));
    }

    #[test]
    fn a_closed_space_shows_only_the_current_pin_and_keeps_its_folder_state() {
        let mut session = sample();
        let folder = session.create_folder(&["b".into(), "c".into()]).unwrap();
        session.select_tab("b");
        session.toggle_folder(&folder);
        session.toggle_pinned_section("work");
        for id in ["b", "c", "a"] {
            session.select_tab(id);
            let (rows, has_pinned) = session.visible_rows(session.selected_space());
            assert!(has_pinned);
            assert_eq!(rows.pinned, vec![SidebarRow::Tab { id: id.into(), depth: 0 }]);
            assert!(session.sidebar_item_tabs().contains(&id.to_owned()));
        }
        session.open_tab("https://example.org/");
        let (rows, has_pinned) = session.visible_rows(session.selected_space());
        assert!(rows.pinned.is_empty() && has_pinned);
        session.toggle_pinned_section("work");
        assert!(
            session.selected_rows().pinned.iter().any(|row| matches!(row, SidebarRow::Folder { expanded: false, .. }))
        );
    }

    #[test]
    fn a_collapsed_folder_keeps_its_shown_pins_when_selection_changes() {
        let mut session = sample();
        let folder = session.create_folder(&["b".into(), "c".into()]).unwrap();
        session.select_tab("b");
        session.toggle_folder(&folder);
        let collapsed = session.rows("work").pinned;
        assert!(matches!(collapsed[1], SidebarRow::Folder { expanded: false, shows_open_tabs: true, .. }));
        session.select_tab("a");
        assert_eq!(session.rows("work").pinned, collapsed);
        session.select_tab("c");
        session.select_tab("a");
        assert_eq!(session.rows("work").pinned.len(), 4);
        session.remove_tab("c");
        assert_eq!(session.rows("work").pinned, collapsed);
        session.toggle_folder(&folder);
        session.toggle_folder(&folder);
        assert_eq!(session.rows("work").pinned.len(), 2);
    }

    #[test]
    fn new_folder_pins_its_tabs_inside() {
        let mut session = sample();
        assert_eq!(session.folder_creation_tabs("c"), vec!["c".to_owned(), "b".to_owned()]);
        let folder = session.create_folder(&["c".to_owned(), "b".to_owned()]).unwrap();
        let rows = session.rows("work");
        assert_eq!(
            rows.pinned,
            vec![
                SidebarRow::Tab { id: "a".into(), depth: 0 },
                SidebarRow::Folder {
                    id: folder.clone(),
                    title: "Untitled".into(),
                    depth: 0,
                    expanded: true,
                    shows_open_tabs: false
                },
                SidebarRow::Tab { id: "b".into(), depth: 1 },
                SidebarRow::Tab { id: "c".into(), depth: 1 },
            ]
        );
        assert!(rows.temporary.is_empty());
        assert_eq!(
            session.tab("b").and_then(|tab| tab.record.pinned_url_string.as_deref()),
            Some("https://b.example/")
        );
    }

    #[test]
    fn a_user_title_is_trimmed_and_an_empty_one_clears_it() {
        let mut session = sample();
        assert!(session.set_user_title("b", "  Reading  "));
        assert_eq!(session.tab("b").map(Tab::display_title).as_deref(), Some("Reading"));
        assert!(!session.set_user_title("b", "Reading"));
        assert!(session.set_user_title("b", "   "));
        assert_eq!(session.tab("b").and_then(|tab| tab.record.user_title_override.clone()), None);
    }

    #[test]
    fn the_window_opens_on_the_space_it_was_left_on() {
        let mut session = sample();
        assert_eq!(session.selected_space_index(), 0);
        session.restore_selected_space(1);
        assert_eq!((session.selected_space().id.as_str(), session.selected_space_index()), ("home", 1));
        assert_eq!(session.shown_tab().map(|tab| tab.id().to_owned()).as_deref(), Some("d"));
        // A place past the last Space leaves the one shown.
        session.restore_selected_space(5);
        assert_eq!(session.selected_space().id, "home");
    }

    #[test]
    fn deleting_a_space_shows_the_next_and_new_folders_go_last() {
        let mut session = sample();
        let folder = session.create_empty_folder("work");
        assert_eq!(
            session.rows("work").pinned.last(),
            Some(&SidebarRow::Folder {
                id: folder,
                title: "Untitled".into(),
                depth: 0,
                expanded: true,
                shows_open_tabs: false
            })
        );
        assert_eq!(session.space_tabs("home"), vec!["d".to_owned()]);
        assert!(session.delete_space("work"));
        assert_eq!(session.selected_space().id, "home");
        assert!(session.tab("b").is_none() && session.tab("f").is_some());
        assert!(!session.delete_space("home"));
    }

    #[test]
    fn folders_nest_rename_and_go_with_what_is_inside() {
        let mut session = sample();
        let outer = session.create_folder(&["a".to_owned()]).unwrap();
        let inner = session.create_nested_folder(&outer).unwrap();
        assert_eq!(session.folder_tabs(&outer), vec!["a".to_owned()]);
        assert!(session.set_folder_title(&inner, "  Reading "));
        assert!(
            session
                .rows("work")
                .pinned
                .iter()
                .any(|row| matches!(row, SidebarRow::Folder { title, depth: 1, .. } if title == "Reading"))
        );
        assert!(session.delete_folder(&outer));
        assert!(session.folders.is_empty());
    }

    #[test]
    fn a_folder_moves_first_into_another_space_with_its_tabs() {
        let mut session = sample();
        let folder = session.create_folder(&["a".to_owned()]).unwrap();
        assert!(session.move_folder_to_space(&folder, "home"));
        assert_eq!(session.tab("a").map(Tab::space_id), Some("home"));
        assert!(matches!(session.rows("home").pinned.first(), Some(SidebarRow::Folder { id, .. }) if *id == folder));
        assert!(session.rows("work").pinned.is_empty());
        // First over what the other Space already has, as it is read again too, whatever rank it had.
        let there = session.create_empty_folder("home");
        let last = session.create_empty_folder("work");
        assert!(session.move_folder_to_space(&last, "home"));
        let reread = Session::new(Some(session.snapshot()));
        let roots: Vec<String> = reread
            .rows("home")
            .pinned
            .into_iter()
            .filter_map(|row| match row {
                SidebarRow::Folder { id, depth: 0, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(roots, vec![last, folder, there]);
    }

    #[test]
    fn edit_pinned_url_keeps_an_address_for_pinned_tabs_and_favorites_only() {
        let mut session = sample();
        assert!(session.set_pinned_url("a", Some(" example.com/start ")));
        assert_eq!(
            session.tab("a").and_then(|tab| tab.record.pinned_url_string.clone()).as_deref(),
            Some("https://example.com/start")
        );
        assert!(!session.set_pinned_url("a", Some("https://example.com/start")));
        assert!(!session.set_pinned_url("a", Some("   ")));
        assert!(session.set_pinned_url("f", Some("https://f.example/home")));
        assert!(!session.set_pinned_url("b", Some("https://b.example/other")));
    }

    #[test]
    fn separating_a_pinned_tab_opens_its_page_first_among_the_others() {
        let mut session = sample();
        assert!(session.set_pinned_url("a", Some("https://a.example/")));
        assert!(session.separate_from_pinned_tab("a").is_none(), "at its pinned page");
        session.set_url("a", "https://a.example/other");
        let page = session.separate_from_pinned_tab("a").expect("a new tab");
        assert_eq!(session.tab(&page).map(Tab::url), Some("https://a.example/other"));
        assert_eq!(session.rows("work").temporary.first(), Some(&page));
        assert_eq!(session.shown_tab().map(Tab::id), Some(page.as_str()));
        assert_eq!(session.tab("a").map(Tab::url), Some("https://a.example/"));
    }

    #[test]
    fn a_duplicated_folder_comes_right_below_with_copies_inside() {
        let mut session = sample();
        let folder = session.create_folder(&["a".to_owned()]).unwrap();
        let copy = session.duplicate_folder(&folder).unwrap();
        let rows = session.rows("work").pinned;
        let titles: Vec<String> = rows
            .iter()
            .map(|row| match row {
                SidebarRow::Folder { id, .. } => {
                    if *id == folder {
                        "folder".into()
                    } else if *id == copy {
                        "copy".into()
                    } else {
                        id.clone()
                    }
                }
                SidebarRow::Tab { id, .. } => session.tab(id).map(Tab::url).unwrap_or_default().to_owned(),
            })
            .collect();
        assert_eq!(titles, ["folder", "https://a.example/", "copy", "https://a.example/"]);
    }

    #[test]
    fn remove_pin_puts_the_tab_last_among_the_others() {
        let mut session = sample();
        assert!(session.unpin("a"));
        let rows = session.rows("work");
        assert!(rows.pinned.is_empty());
        assert_eq!(rows.temporary, vec!["b".to_owned(), "c".to_owned(), "a".to_owned()]);
        assert!(!session.unpin("b"));
    }

    #[test]
    fn snapshot_records_each_spaces_shown_row() {
        let mut session = sample();
        session.select_tab("c");
        let snapshot = session.snapshot();
        let work = snapshot.spaces.unwrap().into_iter().find(|space| space.id == "work").unwrap();
        assert_eq!(work.selected_tab_index, Some(2));
        assert_eq!(snapshot.tabs.len(), 5);
    }

    #[test]
    fn typed_text_resolves_through_the_core() {
        let session = sample();
        assert_eq!(session.resolve("example.com").unwrap().resolved_url, "https://example.com");
        assert!(session.resolve("two words").unwrap().resolved_url.starts_with("https://www.google.com/search?"));
        assert!(session.resolve("  ").is_none());
    }

    #[test]
    fn dragging_a_tab_moves_it_before_the_target() {
        let mut session = sample();
        assert!(session.move_tab_before("c", "b"));
        assert_eq!(session.rows("work").temporary, vec!["c".to_owned(), "b".to_owned()]);
        assert!(session.move_tab_before("b", "a"));
        let rows = session.rows("work");
        assert_eq!(
            rows.pinned,
            vec![SidebarRow::Tab { id: "b".into(), depth: 0 }, SidebarRow::Tab { id: "a".into(), depth: 0 }]
        );
        assert_eq!(rows.temporary, vec!["c".to_owned()]);
    }

    #[test]
    fn a_download_only_tab_leaves_the_previous_split_and_selection_intact() {
        let mut session = Session::new(None);
        let left = session.open_tab("https://left.example/");
        let right = session.open_tab("https://right.example/");
        session.open_in_split(&right, &left).unwrap();
        let source = "https://files.example/report";
        let download = session.open_tab_at_top(source);
        session.set_url(&download, BLANK_PAGE);
        assert!(session.can_close_download_tab(&download, source));
        assert!(session.close_tab(&download));
        assert_eq!(session.shown_tab().unwrap().id(), right);
        assert_eq!(session.split_panes(&right), vec![left, right]);
        assert!(!session.can_close_download_tab(&download, source));
    }

    #[test]
    fn a_link_that_only_downloaded_returns_to_its_favorite() {
        let mut session = sample();
        session.select_tab("f");
        let source = "https://files.example/report";
        let download = session.open_page_tab(source, true);
        assert!(session.can_close_download_tab(&download, source));
        session.restore_download_favorite(&download);
        assert!(session.close_tab(&download));
        assert_eq!(session.shown_tab().map(Tab::id), Some("f"));
    }

    #[test]
    fn a_download_cannot_close_a_restored_reused_or_edited_tab() {
        let mut session = Session::new(None);
        let source = "https://files.example/report";
        let id = session.open_tab(source);
        assert!(!Session::new(Some(session.snapshot())).can_close_download_tab(&id, source));
        assert!(!session.can_close_download_tab(&id, "https://other.example/"));
        session.set_url(&id, "https://forms.example/");
        session.set_url(&id, source);
        assert!(!session.can_close_download_tab(&id, source));
        let named = session.open_tab(source);
        session.set_user_title(&named, "Keep");
        assert!(!session.can_close_download_tab(&named, source));
        let pinned = session.open_tab(source);
        session.pin(&pinned);
        assert!(!session.can_close_download_tab(&pinned, source));
        let history = session.open_tab(source);
        session.set_loading(&history, false, true, false);
        session.set_loading(&history, false, false, false);
        assert!(!session.can_close_download_tab(&history, source));
    }

    #[test]
    fn the_blank_start_page_keeps_the_tabs_address_and_title() {
        let mut session = sample();
        session.set_title("b", "Bee");
        session.set_url("b", "about:blank");
        session.set_title("b", "about:blank");
        assert_eq!(session.tab("b").unwrap().url(), "https://b.example/");
        assert_eq!(session.tab("b").unwrap().display_title(), "Bee");
    }

    #[test]
    fn ids_look_like_uuids() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(id.matches('-').count(), 4);
    }

    #[test]
    fn the_runtime_suffix_is_cleaned_as_the_mac_app_cleans_it() {
        let suffix = |argument: &str| runtime_suffix(vec!["openarc".to_owned(), argument.to_owned()]);
        assert_eq!(suffix("--runtime-suffix=parity-gpui").as_deref(), Some("parity-gpui"));
        assert_eq!(suffix("--runtime-suffix= my copy!! ").as_deref(), Some("my-copy"));
        assert_eq!(suffix("--runtime-suffix=..."), None);
        assert_eq!(suffix("--other"), None);
    }

    #[test]
    fn reset_finds_pinned_tabs_away_from_their_pages_as_the_core_compares_them() {
        let mut session = sample();
        let a = session.tabs.iter_mut().find(|tab| tab.id() == "a").unwrap();
        a.record.pinned_url_string = Some("https://a.example".to_owned());
        // The same page with and without its trailing slash is not away.
        assert!(session.resettable_tabs("work").is_empty());
        session.set_url("a", "https://elsewhere.example/");
        assert_eq!(session.resettable_tabs("work"), vec!["a".to_owned()]);
        assert!(session.resettable_tabs("home").is_empty());
    }

    #[test]
    fn a_space_moves_to_its_place_within_bounds() {
        let mut session = sample();
        assert!(session.move_space("work", 5));
        assert_eq!(session.spaces.iter().map(|space| space.id.as_str()).collect::<Vec<_>>(), ["home", "work"]);
        assert!(!session.move_space("work", 1));
        assert!(session.move_space("work", 0));
        assert_eq!(session.spaces[0].id, "work");
    }

    #[test]
    fn a_created_space_comes_last_and_shows() {
        let mut session = sample();
        assert_eq!(session.create_space("   ", None, None), None);
        let id = session.create_space(" Reading ", Some("book"), None).unwrap();
        assert_eq!(
            session.spaces.last().map(|space| (space.id.clone(), space.title.clone())),
            Some((id.clone(), "Reading".to_owned()))
        );
        assert_eq!(session.spaces.last().unwrap().system_image_name, "book");
        assert_eq!(session.selected_space().id, id);
    }

    #[test]
    fn space_offset_wraps() {
        let mut session = sample();
        session.select_space_offset(-1);
        assert_eq!(session.selected_space().id, "home");
        session.select_space_offset(1);
        assert_eq!(session.selected_space().id, "work");
    }

    #[test]
    fn a_theme_without_colors_leaves_the_space_neutral() {
        use openarc_core::space_theme::{from_stored, moving_key, removing_color};
        let mut session = sample();
        let mut theme = from_stored("{}".to_owned()).unwrap_or_else(|| {
            openarc_core::space_theme::preset(
                openarc_core::import::sidebar::CoreThemeColor { red: 0.2, green: 0.4, blue: 0.8 },
                1,
                openarc_core::space_theme::CoreThemeWheel::Complementary,
            )
        });
        theme = moving_key(theme, 40., 10.);
        assert!(session.set_space_theme("work", &theme));
        assert!(!session.set_space_theme("work", &theme));
        let space = session.spaces.iter().find(|space| space.id == "work").unwrap();
        assert_eq!(from_stored(space.color_name.clone().unwrap()).unwrap().colors, theme.colors);
        assert!(session.set_space_theme("work", &removing_color(theme)));
        assert_eq!(session.spaces.iter().find(|space| space.id == "work").unwrap().color_name, None);
    }

    #[test]
    fn favorites_keep_the_window_profile_even_on_the_same_site_as_a_space_tab() {
        let mut session = sample();
        assert!(session.set_space_profile("work", "Profile 1"));
        let mut second = Session::for_profile("Profile 2", Some(session.snapshot()));
        second.set_url("a", "https://f.example/elsewhere");
        for (id, folder) in
            [("a", "Profile 1"), ("b", "Profile 1"), ("c", "Profile 1"), ("d", "Profile 2"), ("f", "Profile 2")]
        {
            assert_eq!(second.tab_profile(second.tab(id).unwrap()).as_deref(), Some(folder));
        }
    }

    #[test]
    fn downloads_and_small_windows_follow_favorites_and_empty_spaces() {
        let mut session = sample();
        assert!(session.set_space_profile("work", "Profile 1"));
        session.select_tab("a");
        assert_eq!(session.shown_page_profile(), "Profile 1");
        session.select_tab("f");
        assert_eq!(session.selected_space().id, "work");
        assert_eq!(session.shown_page_profile(), crate::profiles::WINDOW_PROFILE);
        let empty = session.create_space("Empty", None, None).unwrap();
        assert!(session.set_space_profile(&empty, "Profile 2"));
        assert!(session.shown_tab().is_none());
        assert_eq!(session.shown_page_profile(), "Profile 2");
    }

    #[test]
    fn a_window_profile_survives_switches_and_the_stored_space_overrides() {
        let mut session = Session::for_profile("Profile 1", Some(sample().snapshot()));
        let storage = ProfileStorage {
            store: CoreSessionStore::new(":memory:".into(), DEFAULT_SPACE_TITLE.into()).unwrap(),
            path: PathBuf::new(),
            today_groups: TodayGroupsPlace::File(PathBuf::new()),
        };
        session.select_tab("b");
        assert_eq!(session.shown_page_profile(), "Profile 1");
        assert!(!session.set_space_profile("work", "Profile 1"));
        let original = session.tab_profiles();
        assert_eq!(original["a"].as_deref(), Some("Profile 1"));
        assert_eq!(original["b"].as_deref(), Some("Profile 1"));
        assert_eq!(original["f"].as_deref(), Some("Profile 1"));

        for (target, stored, page) in [
            ("Default", Some("Default"), None),
            ("Profile 2", Some("Profile 2"), Some("Profile 2")),
            ("Profile 1", None, Some("Profile 1")),
        ] {
            let before = session.tab_profiles();
            assert!(session.set_space_profile("work", target));
            assert!(!session.set_space_profile("work", target));
            let mut changed = session.changed_profiles(&before);
            changed.sort();
            assert_eq!(changed, ["a", "b", "c"]);
            storage.save(session.snapshot()).unwrap();
            session = Session::for_profile("Profile 1", storage.load().unwrap());
            assert_eq!(session.selected_space().profile_directory.as_deref(), stored);
            assert_eq!(session.space_profile("work").as_deref(), page);
            assert_eq!(session.tab_profile(session.tab("a").unwrap()).as_deref(), page);
            session.select_tab("b");
            assert_eq!(session.shown_page_profile(), target);
            session.select_tab("f");
            assert_eq!(session.shown_page_profile(), "Profile 1");
            assert_eq!(session.tab_profile(session.tab("f").unwrap()).as_deref(), Some("Profile 1"));
            assert_eq!(session.space_profile("home").as_deref(), Some("Profile 1"));
        }
        assert_eq!(session.tab_profiles(), original);
    }

    #[test]
    fn a_stored_default_and_an_unassigned_space_are_distinct_in_another_window_profile() {
        let mut snapshot = sample().snapshot();
        snapshot.spaces.as_mut().unwrap()[0].profile_directory = Some("Default".into());
        let mut session = Session::for_profile("Profile 1", Some(snapshot.clone()));
        assert_eq!(session.space_profile("work"), None);
        assert_eq!(session.space_profile("home").as_deref(), Some("Profile 1"));
        session.show_nothing();
        assert_eq!(session.shown_page_profile(), "Default");
        session.select_space("home");
        session.show_nothing();
        assert_eq!(session.shown_page_profile(), "Profile 1");
        let mut peer = session.clone();
        assert!(peer.set_space_profile("home", "Profile 2"));
        session.follow_peer(peer.snapshot(), Vec::new());
        assert_eq!(session.shown_page_profile(), "Profile 2");
        assert_eq!(session.tab_profiles()["f"].as_deref(), Some("Profile 1"));
        let default = Session::new(Some(snapshot));
        assert_eq!(default.space_profile("work"), None);
        assert_eq!(default.space_profile("home"), None);
        assert_eq!(default.tab_profiles()["f"], None);
    }

    #[test]
    fn a_space_keeps_its_profile_and_the_window_profile_as_none() {
        let mut session = sample();
        assert_eq!(session.space_profile("work"), None);
        assert!(session.set_space_profile("work", "Profile 2"));
        assert_eq!(session.space_profile("work").as_deref(), Some("Profile 2"));
        assert!(!session.set_space_profile("work", "Profile 2"));
        // Back to the window's own profile: kept as none, as the Mac app keeps it.
        assert!(session.set_space_profile("work", crate::profiles::WINDOW_PROFILE));
        assert_eq!(session.spaces.iter().find(|space| space.id == "work").unwrap().profile_directory, None);
    }
}
