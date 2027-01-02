//! One history per profile. A window follows the selected Space, but a transfer stays with its source page.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::engine::{Download, DownloadState, PageId};
use gpui::EntityId;
use openarc_core::{
    downloads::{self, CoreDownloadItem, CoreDownloadState, CoreDownloadUpdate},
    sync::mobile_tabs::REFERENCE_DATE_SINCE_1970,
};

const FILE: &str = "OpenArc Downloads.json";

fn time(date: f64) -> SystemTime {
    Duration::try_from_secs_f64(date + REFERENCE_DATE_SINCE_1970)
        .ok()
        .and_then(|duration| UNIX_EPOCH.checked_add(duration))
        .unwrap_or(UNIX_EPOCH)
}

/// A row number is local to this run. Only the original engine number can cancel a transfer.
#[derive(Clone, Copy)]
struct Source {
    row: u32,
    engine: Option<u32>,
    page: PageId,
}

#[derive(Clone)]
pub struct Row {
    pub download: Download,
    pub engine: Option<u32>,
    pub started: SystemTime,
    pub date: SystemTime,
}

impl std::ops::Deref for Row {
    type Target = Download;
    fn deref(&self) -> &Download {
        &self.download
    }
}

#[derive(Default)]
struct Profile {
    file: Option<PathBuf>,
    items: Vec<CoreDownloadItem>,
    sources: HashMap<String, Source>,
}

impl Profile {
    fn load(root: Option<&Path>, profile: &str, next: &mut u32) -> Self {
        // A directory supplied by a session must be one folder inside the profile root.
        let file = root
            .filter(|_| Path::new(profile).file_name() == Some(profile.as_ref()))
            .map(|root| root.join(profile).join(FILE));
        let items = file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .map(|data| downloads::history_read(data.into()))
            .unwrap_or_default();
        let sources = items
            .iter()
            .map(|item| {
                *next += 1;
                (item.id.clone(), Source { row: *next, engine: None, page: 0 })
            })
            .collect();
        Self { file, items, sources }
    }

    fn row(&self, item: &CoreDownloadItem) -> Row {
        let source = self.sources[&item.id];
        Row {
            download: Download {
                profile_path: None,
                page: source.page,
                id: source.row,
                file_name: item.file_name.clone(),
                url: item.url_string.clone(),
                path: item.full_path.clone().unwrap_or_default(),
                received_bytes: item.received_bytes,
                total_bytes: item.total_bytes,
                bytes_per_second: item.current_speed_bytes_per_second,
                state: match item.state {
                    CoreDownloadState::InProgress => DownloadState::InProgress,
                    CoreDownloadState::Completed => DownloadState::Complete,
                    CoreDownloadState::Canceled => DownloadState::Canceled,
                    CoreDownloadState::Interrupted => DownloadState::Interrupted,
                },
                insecure: false,
                harmful: false,
            },
            engine: source.engine,
            started: time(item.started_at),
            date: time(item.finished_at.unwrap_or(item.started_at)),
        }
    }

    fn save(&mut self, record: Option<CoreDownloadItem>) {
        let (running, mut finished) =
            std::mem::take(&mut self.items).into_iter().partition(|item| item.state == CoreDownloadState::InProgress);
        if let Some(item) = record {
            finished = downloads::history_record(finished, item).expect("only finished transfers are recorded");
        }
        if let Some(file) = &self.file
            && let Some(data) = downloads::history_write(finished.clone())
            && let Err(error) = openarc_core::chat::files::write_atomically(file, &data)
        {
            log::warn!("cannot save the download history: {error}");
        }
        self.items = downloads::downloads_merge_history(running, finished);
        let kept: HashSet<_> = self.items.iter().map(|item| &item.id).collect();
        self.sources.retain(|id, _| kept.contains(id));
    }
}

pub enum Origin<'a> {
    New,
    Known(&'a str, u32),
    Ambiguous,
}

#[derive(Debug, PartialEq)]
pub enum PrivateRoute {
    Session(Option<EntityId>),
    Other,
    Discard,
}

#[derive(Default)]
pub struct Histories {
    root: Option<PathBuf>,
    profiles: HashMap<String, Profile>,
    // A transfer can first report after its tab or Peek closed. Keep IDs only, never the source window.
    private_pages: HashMap<PageId, EntityId>,
    next: u32,
}

impl Histories {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root, ..Self::default() }
    }

    pub fn note_private_page(&mut self, page: PageId, owner: EntityId) {
        self.private_pages.insert(page, owner);
    }

    pub fn private_owner(&self, page: PageId) -> Option<EntityId> {
        self.private_pages.get(&page).copied()
    }

    pub fn private_route(&self, download: &Download, public: Option<&Histories>) -> PrivateRoute {
        if let Some(owner) = self.private_owner(download.page) {
            return if download.profile_path.is_none() {
                PrivateRoute::Session(Some(owner))
            } else {
                PrivateRoute::Discard
            };
        }
        if download.page != 0 || download.profile_path.is_some() || !self.knows(download) {
            return PrivateRoute::Other;
        }
        // Older engines can lose the page. Never decide a tie by window order.
        if public.is_some_and(|store| store.knows(download)) {
            return PrivateRoute::Discard;
        }
        PrivateRoute::Session(None)
    }

    /// Read the store itself, even if the window has not received its change notification yet.
    pub fn running(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.profiles.values().flat_map(|profile| {
            profile.items.iter().filter_map(|item| {
                let source = profile.sources[&item.id];
                (item.state == CoreDownloadState::InProgress).then_some((source.row, source.engine?))
            })
        })
    }

    fn profile(&mut self, name: &str) -> &mut Profile {
        self.profiles
            .entry(name.to_owned())
            .or_insert_with(|| Profile::load(self.root.as_deref(), name, &mut self.next))
    }

    /// Quit cancels transfers even in a profile no window is showing.
    pub fn has_active_downloads(&self) -> bool {
        self.profiles
            .values()
            .any(|profile| profile.items.iter().any(|item| item.state == CoreDownloadState::InProgress))
    }

    pub fn rows(&mut self, name: &str) -> Vec<Row> {
        let profile = self.profile(name);
        profile.items.iter().map(|item| profile.row(item)).collect()
    }

    /// A page can go away before completion, or its Space can take a different profile. A restored row
    /// never claims an event, even if its original download used this number and URL.
    pub fn source(&self, download: &Download) -> Origin<'_> {
        let mut running = Origin::New;
        let mut finished = Origin::New;
        for (name, profile) in &self.profiles {
            if download.page == 0
                && let Some(path) = &download.profile_path
                && self.manager_profile(path) != Some(name.as_str())
            {
                continue;
            }
            for (key, source) in &profile.sources {
                if source.engine != Some(download.id) {
                    continue;
                }
                if download.page != 0 {
                    if source.page == download.page {
                        return Origin::Known(name, source.row);
                    }
                    continue;
                }
                // The number identifies an active transfer within its manager even after a redirect.
                // Without a manager two profiles can reuse both the number and the URL.
                let Some(item) = profile.items.iter().find(|item| item.id == *key) else { continue };
                if item.url_string != download.url
                    && !(download.profile_path.is_some() && item.state == CoreDownloadState::InProgress)
                {
                    continue;
                }
                let candidate = if item.state == CoreDownloadState::InProgress {
                    &mut running
                } else if download.state != DownloadState::InProgress {
                    &mut finished
                } else {
                    continue;
                };
                *candidate = match candidate {
                    Origin::New => Origin::Known(name, source.row),
                    _ => Origin::Ambiguous,
                };
            }
        }
        if matches!(running, Origin::New) { finished } else { running }
    }

    pub fn knows(&self, download: &Download) -> bool {
        !matches!(self.source(download), Origin::New)
    }

    pub fn apply(&mut self, name: &str, download: &Download, now: SystemTime) -> Row {
        let profile = self.profile(name);
        let previous = profile.items.iter().position(|item| profile.sources[&item.id].row == download.id);
        let existing = previous.map(|i| profile.items.remove(i));
        let update = CoreDownloadUpdate {
            id: download.id.to_string(),
            file_name: download.file_name.clone(),
            url_string: download.url.clone(),
            full_path: (!download.path.is_empty()).then(|| download.path.clone()),
            received_bytes: download.received_bytes,
            total_bytes: download.total_bytes,
            current_speed_bytes_per_second: download.bytes_per_second,
            state: match download.state {
                DownloadState::InProgress => CoreDownloadState::InProgress,
                DownloadState::Complete => CoreDownloadState::Completed,
                DownloadState::Canceled => CoreDownloadState::Canceled,
                DownloadState::Interrupted => CoreDownloadState::Interrupted,
            },
        };
        let now = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() - REFERENCE_DATE_SINCE_1970;
        let item = downloads::download_applied(
            existing,
            update,
            now,
            crate::ui::settings::strings::t("browser.downloads.default_file_name"),
        );
        let row = profile.row(&item);
        if item.state == CoreDownloadState::InProgress {
            profile.items.insert(previous.unwrap_or(0), item);
        } else {
            profile.save(Some(item));
        }
        row
    }

    // An off-the-record history has no root. A manager path must name one direct child of our root.
    fn manager_profile<'a>(&self, path: &'a str) -> Option<&'a str> {
        let name = Path::new(path).file_name()?.to_str()?;
        (self.root.as_ref()?.join(name).as_os_str() == path).then_some(name)
    }

    pub fn identify(&mut self, fallback: &str, download: &mut Download) -> Option<String> {
        let manager = match download.profile_path.as_deref() {
            Some(path) => Some(self.manager_profile(path)?),
            None => None,
        };
        match self.source(download) {
            Origin::Known(name, row) => {
                if manager.is_some_and(|owner| owner != name) {
                    return None;
                }
                download.id = row;
                return Some(name.to_owned());
            }
            Origin::Ambiguous => return None,
            Origin::New if download.page == 0 && manager.is_none() => return None,
            Origin::New => {}
        }
        let fallback = manager.unwrap_or(fallback);
        self.profile(fallback);
        self.next += 1;
        let source = Source { row: self.next, engine: Some(download.id), page: download.page };
        download.id = source.row;
        self.profile(fallback).sources.insert(source.row.to_string(), source);
        Some(fallback.to_owned())
    }

    pub fn remove(&mut self, name: &str, row: Option<u32>) {
        let profile = self.profile(name);
        profile.items.retain(|item| {
            item.state == CoreDownloadState::InProgress || row.is_some_and(|row| profile.sources[&item.id].row != row)
        });
        profile.save(None);
    }

    pub fn rename(&mut self, row: u32, from: &str, to: &str) -> Option<String> {
        for (name, profile) in &mut self.profiles {
            if let Some(item) = profile.items.iter_mut().find(|item| {
                profile.sources[&item.id].row == row
                    && item.state == CoreDownloadState::Completed
                    && item.full_path.as_deref() == Some(from)
            }) {
                item.full_path = Some(to.to_owned());
                item.file_name = Path::new(to).file_name()?.to_string_lossy().into_owned();
                profile.save(None);
                return Some(name.clone());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("openarc-downloads-{}", openarc_core::sync::uuid::random())))
        }

        fn launch(&self) -> Histories {
            Histories::new(Some(self.0.clone()))
        }

        fn read(&self, name: &str) -> Vec<CoreDownloadItem> {
            downloads::history_read(std::fs::read(self.0.join(name).join(FILE)).unwrap().into())
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn update(state: DownloadState) -> Download {
        Download {
            profile_path: None,
            id: 7,
            page: 42,
            file_name: "a.zip".into(),
            url: "https://example.test/a.zip".into(),
            path: "/synthetic/a.zip".into(),
            received_bytes: 45,
            total_bytes: 100,
            bytes_per_second: 5,
            state,
            insecure: false,
            harmful: false,
        }
    }

    fn send(store: &mut Histories, name: &str, mut event: Download, now: SystemTime) -> Row {
        let owner = store.identify(name, &mut event).unwrap();
        store.apply(&owner, &event, now)
    }

    #[test]
    fn quit_checks_hidden_profiles_without_changing_the_visible_list() {
        use openarc_core::quit_warning::{CoreQuitWarning, quit_warning};

        let mut store = Histories::default();
        let now = SystemTime::now();
        send(&mut store, "Profile 1", update(DownloadState::InProgress), now);
        assert!(store.rows("Default").is_empty());
        let warning = |store: &Histories| quit_warning(false, 0, u64::from(store.has_active_downloads()));
        assert_eq!(warning(&store), CoreQuitWarning::Downloads);
        assert_eq!(store.rows("Profile 1").len(), 1);
        assert!(store.rows("Default").is_empty());
        send(&mut store, "Default", update(DownloadState::Complete), now);
        assert_eq!(warning(&store), CoreQuitWarning::None);
        assert!(store.rows("Default").is_empty());
    }

    #[test]
    fn a_hidden_panel_download_blocks_idle_install_until_its_detached_completion() {
        use openarc_core::idle_install::{CoreIdleInstallState, idle_install_due};

        let root = Root::new();
        let mut store = root.launch();
        let now = SystemTime::now();
        let due = |store: &Histories| {
            idle_install_due(CoreIdleInstallState {
                update_ready: true,
                idle_seconds: Some(600.),
                media_active: false,
                downloads_active: store.has_active_downloads(),
            })
        };
        let mut panel = update(DownloadState::InProgress);
        panel.profile_path = Some(root.0.join("Profile 1").to_string_lossy().into_owned());
        let running = send(&mut store, "Default", panel.clone(), now);
        assert!(store.rows("Default").is_empty());
        assert!(!due(&store));
        panel.page = 0;
        panel.state = DownloadState::Complete;
        assert_eq!(send(&mut store, "Default", panel, now).id, running.id);
        assert!(due(&store));
        assert_eq!(root.read("Profile 1").len(), 1);
        assert!(!root.0.join("Default").exists());
    }

    #[test]
    fn appkit_history_and_a_reused_engine_number_survive_a_round_trip() {
        let root = Root::new();
        let profile = root.0.join("Default");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(
            profile.join("OpenArc Downloads.json"),
            br#"[{"id":"chrome-7","fileName":"old.zip",
            "urlString":"https://example.test/a.zip","fullPath":"/synthetic/old.zip","receivedBytes":12,
            "totalBytes":12,"currentSpeedBytesPerSecond":0,"state":"completed","startedAt":1727999999,
            "updatedAt":1728000001,"finishedAt":1728000001}]"#,
        )
        .unwrap();
        let mut store = root.launch();
        let rows = store.rows("Default");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].engine, None);
        assert_eq!(rows[0].date, UNIX_EPOCH + Duration::from_secs(1_728_000_001));
        let now = UNIX_EPOCH + Duration::from_secs(1_728_000_002);
        let live = send(&mut store, "Default", update(DownloadState::InProgress), now);
        assert_ne!(live.id, rows[0].id);
        assert_eq!(live.engine, Some(7));
        assert_eq!(root.read("Default").len(), 1);
        send(&mut store, "Default", update(DownloadState::Complete), now);
        let kept = root.read("Default");
        assert_eq!(kept.len(), 2);
        assert_ne!(kept[0].id, kept[1].id);
        assert!(kept.iter().all(|item| item.id.starts_with("kept-")));
        assert_eq!(kept[0].current_speed_bytes_per_second, 0);
        assert_eq!(kept[1].file_name, "old.zip");
        let rows = root.launch().rows("Default");
        assert_eq!(rows[0].path, "/synthetic/a.zip");
        assert_eq!(rows[1].path, "/synthetic/old.zip");
    }

    #[test]
    fn completion_after_midnight_stays_in_the_original_profile_and_keeps_its_first_finish() {
        let root = Root::new();
        let mut store = root.launch();
        let midnight = UNIX_EPOCH + Duration::from_secs(20_000 * 86_400);
        let start = midnight - Duration::from_secs(1);
        let end = midnight + Duration::from_secs(1);
        let running = send(&mut store, "Profile 1", update(DownloadState::InProgress), start);
        assert_eq!(running.date, start);
        assert!(store.rows("Default").is_empty());
        let mut event = update(DownloadState::Complete);
        event.page = 0;
        event.path.clear();
        let finished = send(&mut store, "Default", event.clone(), end);
        assert_eq!(finished.id, running.id);
        assert_eq!(finished.date, end);
        send(&mut store, "Default", event, end + Duration::from_secs(86_400));
        assert!(store.rows("Default").is_empty());
        assert!(!root.0.join("Default").exists());
        for rows in [store.rows("Profile 1"), root.launch().rows("Profile 1")] {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].started, start);
            assert_eq!(rows[0].date, end);
            assert_eq!(rows[0].path, "/synthetic/a.zip");
        }
    }

    #[test]
    fn rename_remove_and_clear_only_change_the_intended_profile() {
        let root = Root::new();
        let mut store = root.launch();
        let now = SystemTime::now();
        let first = send(&mut store, "Default", update(DownloadState::Complete), now);
        let mut other = update(DownloadState::Interrupted);
        other.page += 1;
        send(&mut store, "Profile 1", other, now);
        assert_eq!(store.rename(first.id, &first.path, "/synthetic/new.zip").as_deref(), Some("Default"));
        assert_eq!(root.launch().rows("Default")[0].file_name, "new.zip");
        store.remove("Default", Some(first.id));
        assert!(root.read("Default").is_empty());
        assert_eq!(root.read("Profile 1")[0].state, CoreDownloadState::Interrupted);
        send(&mut store, "Profile 1", update(DownloadState::InProgress), now);
        store.remove("Profile 1", None);
        assert_eq!(store.rows("Profile 1").len(), 1);
        assert!(root.read("Profile 1").is_empty());
    }

    #[test]
    fn simultaneous_downloads_with_identical_numbers_and_urls_need_a_source_page() {
        let mut store = Histories::default();
        let now = SystemTime::now();
        let first = send(&mut store, "Default", update(DownloadState::InProgress), now);
        let mut other = update(DownloadState::InProgress);
        other.page += 1;
        let second = send(&mut store, "Profile 1", other, now);
        assert_ne!(first.id, second.id);
        let mut event = update(DownloadState::Complete);
        event.page = 0;
        assert!(store.identify("Default", &mut event).is_none());
        event.page = first.page;
        assert_eq!(send(&mut store, "Profile 1", event, now).id, first.id);
        assert_eq!(store.rows("Profile 1")[0].state, DownloadState::InProgress);
        assert_eq!(store.rows("Default")[0].state, DownloadState::Complete);
    }

    #[test]
    fn a_redirect_after_tab_close_finishes_the_same_transfer() {
        let root = Root::new();
        let mut store = root.launch();
        let now = SystemTime::now();
        let mut event = update(DownloadState::InProgress);
        event.profile_path = Some(root.0.join("Profile 1").to_string_lossy().into_owned());
        let running = send(&mut store, "Default", event.clone(), now);
        event.page = 0;
        event.url.push_str("?final");
        event.state = DownloadState::Complete;
        assert_eq!(send(&mut store, "Default", event, now).id, running.id);
        assert_eq!(store.rows("Profile 1").len(), 1);
        assert!(!root.0.join("Default").exists());
    }

    #[test]
    fn unknown_downloads_need_an_owner_before_the_first_update() {
        let root = Root::new();
        let mut event = update(DownloadState::Complete);
        event.page = 0;
        assert!(root.launch().identify("Default", &mut event).is_none());
        assert!(Histories::default().identify("Default", &mut event).is_none());
        assert!(!root.0.exists());
    }

    #[test]
    fn detached_chrome_downloads_stay_with_their_manager_even_when_numbers_and_urls_match() {
        let root = Root::new();
        let mut store = root.launch();
        let now = SystemTime::now();
        let home = send(&mut store, "Default", update(DownloadState::InProgress), now);
        let mut detached = update(DownloadState::InProgress);
        detached.page = 0;
        detached.profile_path = Some(root.0.join("Profile 1").to_string_lossy().into_owned());
        let work = send(&mut store, "Default", detached.clone(), now);
        assert_ne!(home.id, work.id);
        detached.state = DownloadState::Complete;
        assert_eq!(send(&mut store, "Default", detached.clone(), now).id, work.id);
        assert_eq!(root.read("Profile 1").len(), 1);
        assert_eq!(store.rows("Default")[0].state, DownloadState::InProgress);
        assert!(!root.0.join("Default").exists());
        detached.page = home.page;
        assert!(store.identify("Default", &mut detached).is_none());
        detached.page = 0;
        assert!(Histories::default().identify("Default", &mut detached).is_none());
        detached.profile_path = Some("/outside/Profile 1".into());
        assert!(store.identify("Default", &mut detached).is_none());
    }

    #[test]
    fn a_private_transfer_outlives_its_page_but_not_its_session() {
        let mut private = Histories::default();
        let mut event = update(DownloadState::InProgress);
        private.note_private_page(event.page, 23.into());
        let now = SystemTime::now();
        let row = send(&mut private, "Default", event.clone(), now);
        assert_eq!(private.running().collect::<Vec<_>>(), [(row.id, event.id)]);
        assert_eq!(private.private_owner(event.page), Some(23.into()));
        let mut next = Histories::default();
        assert_eq!(next.private_owner(event.page), None);
        assert!(next.rows("Default").is_empty());
        event.state = DownloadState::Complete;
        assert_eq!(send(&mut private, "Default", event.clone(), now).id, row.id);
        assert_eq!(send(&mut private, "Default", event, now).id, row.id);
        assert_eq!(private.rows("Default").len(), 1);
        assert_eq!(private.running().count(), 0);
    }

    #[test]
    fn unscoped_completion_never_chooses_between_matching_public_and_private_rows() {
        let mut private = Histories::default();
        let root = Root::new();
        let mut public = root.launch();
        let mut event = update(DownloadState::InProgress);
        let now = SystemTime::now();
        private.note_private_page(event.page, 23.into());
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Session(Some(23.into())));
        let running = send(&mut private, "Default", event.clone(), now);
        event.page = 0;
        event.state = DownloadState::Canceled;
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Session(None));
        let mut regular = update(DownloadState::InProgress);
        regular.page += 1;
        send(&mut public, "Default", regular, now);
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Discard);
        event.profile_path = Some(root.0.join("Default").to_string_lossy().into_owned());
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Other);
        event.page = running.page;
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Discard);
        event.profile_path = None;
        assert_eq!(private.private_route(&event, Some(&public)), PrivateRoute::Session(Some(23.into())));
        assert_eq!(send(&mut private, "Default", event, now).id, running.id);
        assert_eq!(private.running().count(), 0);
        assert_eq!(public.running().count(), 1);
        assert!(!root.0.exists());
    }

    #[test]
    fn windows_without_a_history_file_keep_only_their_own_downloads() {
        let mut private = Histories::default();
        send(&mut private, "Default", update(DownloadState::Canceled), SystemTime::now());
        assert_eq!(private.rows("Default")[0].state, DownloadState::Canceled);
        assert!(Histories::default().rows("Default").is_empty());
        let root = Root::new();
        let mut store = root.launch();
        send(&mut store, "a/../Default", update(DownloadState::Complete), SystemTime::now());
        assert!(!root.0.exists());
    }
}
