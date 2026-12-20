//! The desktop's sync against OpenArc's own server over real HTTP, through the code the shell runs: a window's
//! [`Session`] makes the changes, [`ProfileStorage`] saves them with their sync rows in one write, the core's
//! `CoreSyncService` runs the pulls and pushes, `crate::sync` sends them, and a pulled session reaches the window as
//! `ui::window::windows::apply_synced_session` hands it over ([`synced_for_windows`], [`Session::follow_peer`]).
//!
//! `script/test_shell_sync.sh` starts the server, its PostgreSQL and the fixture's proxy
//! (`Backend/tests/swift-sync-fixture.ts`), names the fixture in `OPENARC_SYNC_HTTP_FIXTURE` and checks that every
//! scenario completed. Without that variable the scenarios do not run: they pass at once, saying so.

mod archive;
mod boosts;
mod folders;
mod pending;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use openarc_core::{
    boosts::{CoreBoost, CoreBoostSyncEdits, boost_local_sync_entries, boost_sync_edits},
    store::{
        CoreSessionStore,
        records::{CoreSyncOwner, CoreSyncSpaceRename},
    },
    sync::{
        model::{
            CoreFolderSnapshot, CoreQueuedMutation, CoreSessionSnapshot, CoreSpaceSnapshot, CoreTabPlacement,
            CoreTabSnapshot,
        },
        service::{CoreAuthSession, CoreSyncEffect, CoreSyncEffectResult, CoreSyncJob, CoreSyncPhase, CoreSyncService},
    },
};
use serde_json::{Value, json};

use crate::{
    boosts::BoostStore,
    session::{ProfileStorage, Session, SessionStorage, TabId, synced_for_windows},
    sync::{self as transport, HostEvent, HostInputs, SaveWatch, SyncCommand, SyncHost},
};

/// The time the scenarios' tabs were last used: 2027-01-15.
const SEED_TIME: f64 = 1_800_000_000.;

// MARK: - The fixture

#[derive(Clone)]
struct Device {
    device_id: String,
    user_id: String,
    access_token: String,
}

struct Account {
    scenario: String,
    user_id: String,
    devices: Vec<Device>,
}

/// The server behind the fixture's proxy, and the proxy's controls: lose or hold an acknowledgement, hold a pull,
/// read what the account's rows are on the server.
struct Fixture {
    base_url: String,
    control_url: String,
    control_token: String,
    accounts: Vec<Account>,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_else(|| panic!("no {key} in {value}")).to_owned()
}

fn device(value: &Value) -> Device {
    Device {
        device_id: text(value, "deviceID"),
        user_id: text(value, "userID"),
        access_token: text(value, "accessToken"),
    }
}

impl Fixture {
    /// The fixture `OPENARC_SYNC_HTTP_FIXTURE` names; `None` when the run is not `script/test_shell_sync.sh`'s.
    fn load() -> Option<Self> {
        let Some(path) = std::env::var_os("OPENARC_SYNC_HTTP_FIXTURE").filter(|path| !path.is_empty()) else {
            eprintln!("skipped: run script/test_shell_sync.sh for the scenarios against the server");
            return None;
        };
        let fixture: Value = serde_json::from_slice(&std::fs::read(path).expect("the fixture file")).expect("JSON");
        let url = |key: &str| text(&fixture, key).trim_end_matches('/').to_owned();
        let (base_url, control_url) = (url("baseURL"), url("controlURL"));
        assert!([&base_url, &control_url].iter().all(|url| url.starts_with("http://127.0.0.1:")), "a loopback fixture");
        let accounts = fixture["accounts"]
            .as_array()
            .expect("accounts")
            .iter()
            .map(|account| Account {
                scenario: text(account, "scenario"),
                user_id: text(account, "userID"),
                devices: account["devices"].as_array().expect("devices").iter().map(device).collect(),
            })
            .collect();
        Some(Self { base_url, control_url, control_token: text(&fixture, "controlToken"), accounts })
    }

    fn account(&self, scenario: &str) -> &Account {
        let account = self
            .accounts
            .iter()
            .find(|account| account.scenario == scenario)
            .unwrap_or_else(|| panic!("the fixture has no account for {scenario}"));
        assert_eq!(account.devices.len(), 2);
        account
    }

    fn send(&self, command: Value) -> Value {
        let authorization = format!("Bearer {}", self.control_token);
        let headers = [("Content-Type", "application/json"), ("Authorization", authorization.as_str())];
        let body = command.to_string();
        let (status, answer) = openarc_native::request("POST", &self.control_url, &headers, Some(body.as_bytes()))
            .unwrap_or_else(|| panic!("the fixture did not answer {command}"));
        assert_eq!(status, 200, "{command}: {}", String::from_utf8_lossy(&answer));
        serde_json::from_slice(&answer).unwrap_or(Value::Null)
    }

    fn inspect(&self, account: &Account) -> Inspection {
        Inspection(self.send(json!({"action": "inspect", "userID": account.user_id})))
    }

    /// `drop` loses the device's next acknowledgements after the server committed them, `hold` keeps them back,
    /// `release` ends either; `releasepull` lets a held pull go.
    fn command(&self, action: &str, device_id: &str) {
        self.send(json!({"action": action, "deviceID": device_id}));
    }

    /// The scenario ran to its end; the fixture checks what it sent.
    fn complete(&self, account: &Account) {
        self.send(json!({"action": "complete", "scenario": account.scenario}));
    }

    fn hold_pull(&self, device_id: &str, cursor: i64) {
        self.send(json!({"action": "holdpull", "deviceID": device_id, "cursor": cursor}));
    }

    fn set_capabilities(&self, versions: &[i64], account: &Account) {
        self.send(json!({"action": "setcapabilities", "userID": account.user_id, "versions": versions}));
    }

    fn rotate_device(&self, account: &Account) -> Device {
        device(&self.send(json!({"action": "rotate", "userID": account.user_id})))
    }

    fn wait_until(&self, account: &Account, what: &str, held: impl Fn(&Inspection) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if held(&self.inspect(account)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{what} was not held");
    }

    fn wait_for_held_pull(&self, account: &Account, device_id: &str) {
        self.wait_until(account, "the pull", |state| state.names("heldPullDeviceIDs").contains(&device_id.to_owned()));
    }
}

/// What the server holds for an account, and what its devices sent.
struct Inspection(Value);

struct ServerTab {
    id: String,
    space_id: String,
    placement: String,
    url: String,
    title: Option<String>,
    pinned_folder_id: Option<String>,
    deleted: bool,
    tombstoned: bool,
}

struct ServerFolder {
    id: String,
    space_id: String,
    parent_folder_id: Option<String>,
    title: String,
    icon: Option<String>,
    deleted: bool,
}

struct ServerBoost {
    id: String,
    host: String,
    css: String,
    java_script: String,
    enabled: bool,
    title: Option<String>,
    deleted: bool,
    tombstoned: bool,
}

struct Attempt {
    device_id: String,
    mutation_id: String,
    protocol_version: i64,
    digest: String,
    status: i64,
}

struct ObservedPull {
    protocol_version: i64,
    cursor: i64,
    status: i64,
    event_count: Option<i64>,
    response_cursor: Option<i64>,
}

impl Inspection {
    fn count(&self, key: &str) -> i64 {
        self.0[key].as_i64().unwrap_or_else(|| panic!("no {key}"))
    }

    fn event_count(&self) -> i64 {
        self.count("eventCount")
    }

    fn receipt_count(&self) -> i64 {
        self.count("receiptCount")
    }

    fn names(&self, key: &str) -> Vec<String> {
        self.0[key].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(str::to_owned)).collect()
    }

    fn rows(&self, key: &str) -> &[Value] {
        self.0[key].as_array().map_or(&[], Vec::as_slice)
    }

    fn tabs(&self) -> Vec<ServerTab> {
        let optional = |row: &Value, key: &str| row[key].as_str().map(str::to_owned);
        self.rows("tabs")
            .iter()
            .map(|row| ServerTab {
                id: text(row, "id"),
                space_id: text(row, "spaceID"),
                placement: text(row, "placement"),
                url: text(row, "urlString"),
                title: optional(row, "title"),
                pinned_folder_id: optional(row, "pinnedFolderID"),
                deleted: row["deleted"] == true,
                tombstoned: row["tombstoned"] == true,
            })
            .collect()
    }

    fn tab(&self, id: &str) -> ServerTab {
        self.tabs().into_iter().find(|tab| tab.id == id).unwrap_or_else(|| panic!("the server has no tab {id}"))
    }

    /// The tabs the account still has in a Space's list, in the server's order.
    fn listed(&self, space: &str, placement: &str) -> Vec<String> {
        self.tabs()
            .into_iter()
            .filter(|tab| !tab.deleted && tab.space_id == space && tab.placement == placement)
            .map(|tab| tab.id)
            .collect()
    }

    fn folders(&self) -> Vec<ServerFolder> {
        let optional = |row: &Value, key: &str| row[key].as_str().map(str::to_owned);
        self.rows("folders")
            .iter()
            .map(|row| ServerFolder {
                id: text(row, "id"),
                space_id: text(row, "spaceID"),
                parent_folder_id: optional(row, "parentFolderID"),
                title: text(row, "title"),
                icon: optional(row, "systemImageName"),
                deleted: row["deleted"] == true,
            })
            .collect()
    }

    fn folder(&self, id: &str) -> ServerFolder {
        self.folders().into_iter().find(|folder| folder.id == id).unwrap_or_else(|| panic!("no folder {id}"))
    }

    fn boosts(&self) -> Vec<ServerBoost> {
        self.rows("boosts")
            .iter()
            .map(|row| ServerBoost {
                id: text(row, "id"),
                host: text(row, "host"),
                css: text(row, "css"),
                java_script: text(row, "javaScript"),
                enabled: row["isEnabled"].as_bool().unwrap_or(false),
                title: row["title"].as_str().map(str::to_owned),
                deleted: row["deleted"].as_bool().unwrap_or(false),
                tombstoned: row["tombstoned"].as_bool().unwrap_or(false),
            })
            .collect()
    }

    fn boost(&self, id: &str) -> ServerBoost {
        let found = self.boosts().into_iter().find(|boost| boost.id.eq_ignore_ascii_case(id));
        found.unwrap_or_else(|| panic!("the server has no boost {id}"))
    }

    fn attempts(&self) -> Vec<Attempt> {
        self.rows("attempts")
            .iter()
            .map(|row| Attempt {
                device_id: text(row, "deviceID"),
                mutation_id: text(row, "mutationID"),
                protocol_version: row["protocolVersion"].as_i64().unwrap_or(0),
                digest: text(row, "digest"),
                status: row["status"].as_i64().unwrap_or(0),
            })
            .collect()
    }

    fn attempts_of(&self, mutation_id: &str) -> Vec<Attempt> {
        self.attempts().into_iter().filter(|attempt| attempt.mutation_id == mutation_id).collect()
    }

    fn pulls_of(&self, device_id: &str) -> Vec<ObservedPull> {
        self.rows("observedPulls")
            .iter()
            .filter(|row| row["deviceID"] == device_id)
            .map(|row| ObservedPull {
                protocol_version: row["protocolVersion"].as_i64().unwrap_or(0),
                cursor: row["cursor"].as_i64().unwrap_or(-1),
                status: row["status"].as_i64().unwrap_or(0),
                event_count: row["eventCount"].as_i64(),
                response_cursor: row["responseCursor"].as_i64(),
            })
            .collect()
    }
}

// MARK: - A device's profile

/// A folder for a scenario's profiles, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("openarc-shell-sync-{}", crate::session::new_id()));
        std::fs::create_dir_all(&path).expect("a scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// A device's profile as the shell keeps and syncs it: the profile's database through [`ProfileStorage`], the core's
/// service over it, and the shell's host and transport. What `ui::sync` does on GPUI's loop with timers happens here
/// when the scenario says so, on the calling thread.
struct Profile {
    storage: ProfileStorage,
    store: Arc<CoreSessionStore>,
    service: Arc<CoreSyncService>,
    host: Arc<SyncHost>,
    session: CoreAuthSession,
    owner: CoreSyncOwner,
    directory: PathBuf,
    /// The profile's first window, when the scenario has one open.
    window: Option<Window>,
    /// What the steps asked of the interface, besides the session they showed.
    renames: Vec<CoreSyncSpaceRename>,
    failures: Vec<CoreSyncPhase>,
    retries: usize,
    /// Whether the window's last save failed, as `BrowserWindow` keeps it.
    watch: SaveWatch,
    /// The app's Boosts, the edits of them that wait for their pause, and whether a step queued some to send.
    boosts: BoostStore,
    boost_edits: CoreBoostSyncEdits,
    boosts_to_send: bool,
}

/// A window of the profile without its pages: the session it shows, and which of its tabs have a page open here
/// with the address and title the page reports.
struct Window {
    session: Session,
    live: HashMap<TabId, (String, Option<String>)>,
    /// The tabs another device made, which the window loads in the background.
    arrived: Vec<TabId>,
    /// How often the account's session was shown here.
    applied: usize,
    /// The window took the account's session and has not stored what it shows since.
    followed: bool,
}

impl Profile {
    /// The profile of `device` in `root`, bound to the device's account as Settings ▸ Accounts binds it.
    fn open(fixture: &Fixture, device: &Device, root: &Path) -> Self {
        Self::open_database(fixture, device, root, &device.device_id)
    }

    /// The same, over the database another device of the account left (`database`: that device's id).
    fn open_database(fixture: &Fixture, device: &Device, root: &Path, database: &str) -> Self {
        let profile = Self::open_local(fixture, device, root, database);
        profile.bind();
        profile
    }

    /// The device's profile before it has an account: [`Self::bind`] signs it in.
    fn open_local(fixture: &Fixture, device: &Device, root: &Path, database: &str) -> Self {
        let directory = root.join(database);
        std::fs::create_dir_all(&directory).expect("the profile's folder");
        let storage = ProfileStorage::open(&directory).expect("the profile's database");
        let store = storage.core_store().expect("the core's store");
        let session = CoreAuthSession {
            access_token: device.access_token.clone(),
            user_id: device.user_id.clone(),
            user_email: None,
            device_id: device.device_id.clone(),
            server_url: Some(fixture.base_url.clone()),
        };
        let host = SyncHost::for_session(fixture.base_url.clone(), session.clone());
        let service = CoreSyncService::new(store.clone(), host.clone(), false, 60., 300.);
        let owner = CoreSyncOwner { base_url: fixture.base_url.clone(), user_id: device.user_id.clone() };
        Self {
            storage,
            store,
            service,
            host,
            session,
            owner,
            directory,
            window: None,
            renames: Vec::new(),
            failures: Vec::new(),
            retries: 0,
            watch: SaveWatch::default(),
            boosts: BoostStore::with(Vec::new(), true),
            boost_edits: CoreBoostSyncEdits::default(),
            boosts_to_send: false,
        }
    }

    /// Settings ▸ Accounts turns sync on for the device's account.
    fn bind(&self) {
        self.service.enable_sync(self.session.clone()).expect("the profile binds to the account");
    }

    fn database(&self) -> PathBuf {
        self.directory.join(crate::session::DATABASE_FILE_NAME)
    }

    /// The account's session is the app's, and the app is in use: a pull, then what is queued goes up.
    fn activate(&mut self) {
        self.service.account_session_did_change(Some(self.session.clone()));
        self.service.set_runtime_active(true);
        self.pull();
    }

    /// The same without the first pull's wait, for a scenario that holds it on the server.
    fn sign_in(&mut self) {
        self.service.account_session_did_change(Some(self.session.clone()));
        self.service.set_runtime_active(true);
    }

    /// Signed out or paused: nothing moves until [`Self::activate`].
    fn suspend(&mut self) {
        self.service.account_session_did_change(None);
        self.settle();
    }

    fn pull(&mut self) {
        if let Some(context) = self.service.current_context() {
            self.service.request_pull(context);
        }
        self.settle();
    }

    /// A window saved the session (`SyncCommand::LocalSaved`), without the wait before a push.
    fn saved(&mut self) {
        if !self.service.has_supported_push_versions() {
            return self.pull();
        }
        if let Some(context) = self.service.current_context() {
            self.service.request_push(context);
        }
        self.settle();
    }

    /// Saves `snapshot` as a window saves its session, and sends what that queued.
    fn save_and_send(&mut self, snapshot: CoreSessionSnapshot) {
        self.storage.save(snapshot).expect("the session saves");
        self.saved();
    }

    /// Runs what is pending. A window that took the account's session then stores what it shows
    /// (`schedule_store`), and that save wakes the push like any other.
    fn settle(&mut self) {
        for _ in 0..8 {
            self.process();
            let mut send = std::mem::take(&mut self.boosts_to_send);
            if let Some(window) = self.window.as_mut().filter(|window| window.followed) {
                window.followed = false;
                let snapshot = window.session.snapshot();
                self.storage.save(snapshot).expect("the followed session saves");
                send |= !self.queue().is_empty();
            }
            let Some(context) = self.service.current_context().filter(|_| send) else { return };
            self.service.request_push(context);
        }
        panic!("the window and the account never agreed");
    }

    /// The worker: the core's jobs one at a time, a pull before a push, until none is left.
    fn process(&mut self) {
        let (service, host, store) = (self.service.clone(), self.host.clone(), self.store.clone());
        let inputs = self.inputs();
        drive(&service, &host, &store, &inputs, &mut |event| self.perform(event));
    }

    /// What the interface knows before a step resumes (`ui::sync::prepare`): the app's Boosts, and when Today tabs
    /// may expire, with the tabs the window shows kept, while a window keeps the profile's session.
    fn inputs(&self) -> HostInputs {
        let expiry = self.window.as_ref().and_then(|window| {
            let shown = window.session.shown_tab().map(|tab| window.session.split_panes(tab.id())).unwrap_or_default();
            crate::ui::window::auto_archive::scheduling_state(&self.store, shown)
        });
        HostInputs { boosts: boost_local_sync_entries(self.boosts.boosts().to_vec()), expiry }
    }

    /// The worker on a thread of its own, for a step the fixture holds on the server. What its steps asked of
    /// the interface waits in the answer until [`Self::finish`].
    fn process_in_background(&self) -> Background {
        let (service, host, store) = (self.service.clone(), self.host.clone(), self.store.clone());
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = events.clone();
        let inputs = self.inputs();
        let worker = std::thread::spawn(move || {
            drive(&service, &host, &store, &inputs, &mut |event| sink.lock().expect("the events").push(event));
        });
        Background { worker, events }
    }

    /// The held step ended: what it asked of the interface is done now.
    fn finish(&mut self, background: Background) {
        background.worker.join().expect("the worker ends");
        let events = std::mem::take(&mut *background.events.lock().expect("the events"));
        for event in events {
            self.perform(event);
        }
        self.settle();
    }

    fn perform(&mut self, event: HostEvent) {
        match event {
            HostEvent::Snapshot(snapshot) => {
                if let Some(window) = &mut self.window {
                    window.show_synced(snapshot);
                }
            }
            HostEvent::SpacesRenamed(renames) => {
                if let Some(window) = &mut self.window {
                    window.session.spaces_renamed(&renames);
                }
                self.renames.extend(renames);
            }
            HostEvent::Failed(phase, _) => self.failures.push(phase),
            HostEvent::ScheduleRetry(_) => self.retries += 1,
            HostEvent::BoostsChanged => self.show_synced_boosts(),
            HostEvent::ArchiveChanged
            | HostEvent::MobileTabsChanged
            | HostEvent::Succeeded(_)
            | HostEvent::ClearRetry => {}
        }
    }

    // MARK: Boosts

    /// The person edits the app's Boosts; what changed waits for its pause (`ui::sync::boosts_edited`).
    fn edit_boosts<T>(&mut self, change: impl FnOnce(&mut BoostStore) -> T) -> T {
        let previous = self.boosts.boosts().to_vec();
        let result = change(&mut self.boosts);
        let current = self.boosts.boosts().to_vec();
        self.boost_edits = boost_sync_edits(previous, current, std::mem::take(&mut self.boost_edits));
        result
    }

    /// The pause after the last Boost edit ended: the edits are queued; whether there is something to send.
    fn flush_boosts(&mut self) -> bool {
        let edits = std::mem::take(&mut self.boost_edits);
        edits != CoreBoostSyncEdits::default()
            && transport::queue_boost_edits(&self.store, edits, self.boosts.boosts().to_vec())
    }

    /// The same, and what was queued goes up.
    fn send_boosts(&mut self) {
        if self.flush_boosts() {
            self.saved();
        }
    }

    /// A launch (`ui::sync::reconcile_boosts`): the Boosts sync never saw go up, and the synced ones show.
    fn launch_boosts(&mut self) {
        self.boosts_to_send |= transport::queue_unknown_boosts(&self.store, self.boosts.boosts().to_vec());
        self.show_synced_boosts();
        self.settle();
    }

    /// Sync's Boosts changed (`ui::sync::apply_synced_boosts`): the app takes them, which is no edit of its own.
    fn show_synced_boosts(&mut self) {
        self.boosts_to_send |= self.flush_boosts();
        if let Some(merged) = transport::synced_boosts(&self.store, self.boosts.boosts().to_vec()) {
            self.boosts.replace_synced(merged, &[]);
        }
    }

    fn boost(&self, id: &str) -> Option<CoreBoost> {
        self.boosts.boost(id).cloned()
    }

    // MARK: The window

    /// Opens the profile's first window on the stored session, as a launch does.
    fn open_window(&mut self) {
        let snapshot = self.storage.load().expect("the stored session");
        self.window = Some(Window {
            session: Session::new(snapshot),
            live: HashMap::new(),
            arrived: Vec::new(),
            applied: 0,
            followed: false,
        });
    }

    fn window(&mut self) -> &mut Window {
        self.window.as_mut().expect("an open window")
    }

    /// The window's session, to change as the person does.
    fn edit<T>(&mut self, change: impl FnOnce(&mut Session) -> T) -> T {
        change(&mut self.window().session)
    }

    /// The window saves its session (`BrowserWindow::save_now`); whether the write took. Sync is told as the
    /// window tells it; when what was saved goes up is the scenario's to say ([`Self::saved`], [`Self::activate`]).
    fn save_window(&mut self) -> bool {
        let (snapshot, moved) = (self.window().session.snapshot(), self.window().session.sync_moves());
        let saved = self.storage.save_moved(snapshot, moved).is_ok();
        if saved {
            self.window().session.clear_sync_moves();
        }
        for command in self.watch.note(saved) {
            // `ui::sync::handle`, without its timers.
            if let SyncCommand::PersistenceBlocked(blocked) = command {
                self.service.set_local_persistence_blocked(blocked);
            }
        }
        saved
    }

    /// The window closes a Today tab into the Archive (`BrowserWindow::close_tab_id_with`): by the person, with
    /// Undo, or by itself when the tab expired. The Archive entry's id; `None` when the write failed.
    fn close_to_archive(&mut self, id: &str, by_person: bool) -> Option<String> {
        let Self { window, storage, .. } = self;
        let session = &mut window.as_mut().expect("an open window").session;
        let record = session.tab_record(id).expect("the tab");
        let title = session.tab(id).expect("the tab").display_title();
        let place = session.place_of(id);
        assert!(place.is_some() && session.close_tab(id));
        session.archive_closed(&*storage, record, title, place, by_person).ok()
    }

    /// Undo or Redo of the window's latest closed tab (`BrowserWindow::perform_undo_step`): the tab that came back,
    /// or none when the step closed one.
    fn undo_closed_tab(&mut self, redo: bool) -> Option<TabId> {
        use crate::session::UndoStep;
        let entry = self.window().session.take_undo(redo).expect("a step to undo");
        let (inverse, reopened) = match entry.step.clone() {
            UndoStep::Reopen(closed) => {
                let Self { window, storage, .. } = self;
                let session = &mut window.as_mut().expect("an open window").session;
                match session.reopen_closed(Some(&*storage), &closed) {
                    Ok(Some(id)) => {
                        (Some(UndoStep::Close { tab: id.clone(), archives: closed.archive_id.is_some() }), Some(id))
                    }
                    _ => (None, None),
                }
            }
            UndoStep::Close { tab, archives } => {
                if archives {
                    self.close_to_archive(&tab, true);
                } else {
                    assert!(self.window().session.remove_tab_with_undo(&tab));
                }
                (self.window().session.take_closed_while_applying().map(UndoStep::Reopen), None)
            }
            other => panic!("not a closed tab's step: {other:?}"),
        };
        self.window().session.finish_undo(redo, &entry, inverse);
        reopened
    }

    /// Restore from the Archive in the window (`Session::restore_persisted`): the new tab's id; `Ok(None)` when
    /// its Space is gone, an error when the write failed or the entry is no longer there.
    fn restore_from_archive(
        &mut self,
        entry: &openarc_core::sync::model::CoreTabArchiveEntry,
    ) -> anyhow::Result<Option<TabId>> {
        let Self { window, storage, .. } = self;
        let session = &mut window.as_mut().expect("an open window").session;
        session.restore_persisted(&*storage, &entry.id, |draft| draft.restore_archived_tab(&entry.tab))
    }

    fn archive(&self) -> Vec<openarc_core::sync::model::CoreTabArchiveEntry> {
        self.store.load_archive_page(String::new(), None, 100).expect("the Archive").entries
    }

    /// Runs SQL on the profile's database from outside the app, as another process would.
    fn sql(&self, statement: &str) {
        let output = std::process::Command::new("/usr/bin/sqlite3")
            .arg(self.database())
            .arg(statement)
            .output()
            .expect("sqlite3 runs");
        assert!(output.status.success(), "{statement}: {}", String::from_utf8_lossy(&output.stderr));
    }

    // MARK: The store

    fn stored(&self) -> CoreSessionSnapshot {
        self.store.load_snapshot().expect("the store answers").unwrap_or_default()
    }

    fn queue(&self) -> Vec<CoreQueuedMutation> {
        self.store.pending_sync_queue(self.owner.clone(), 100).expect("the queue")
    }

    /// The queued rows as the store keeps them: unchanged bytes mean the same request goes out again.
    fn queued_payloads(&self) -> Vec<String> {
        self.queue().iter().map(|row| format!("{row:?}")).collect()
    }

    fn cursor(&self) -> i64 {
        self.store.sync_cursor(self.owner.clone()).expect("the cursor")
    }

    fn pull_version(&self) -> i64 {
        self.store.sync_pull_protocol_version(self.owner.clone()).expect("the pull version")
    }
}

/// A worker on its own thread, and what its steps have asked of the interface so far.
struct Background {
    worker: std::thread::JoinHandle<()>,
    events: Arc<std::sync::Mutex<Vec<HostEvent>>>,
}

impl Background {
    /// Whether a step has handed the interface the account's session yet.
    fn showed_a_session(&self) -> bool {
        self.events.lock().expect("the events").iter().any(|event| matches!(event, HostEvent::Snapshot(_)))
    }
}

/// The core's jobs one at a time, a pull before a push, until none is left for the service's generation, as
/// `ui::sync`'s worker runs them: each effect is answered by the shell's transport, and what a step asked of the
/// interface is handed over once it pauses.
fn drive(
    service: &Arc<CoreSyncService>,
    host: &SyncHost,
    store: &CoreSessionStore,
    inputs: &HostInputs,
    perform: &mut dyn FnMut(HostEvent),
) {
    for _ in 0..64 {
        let generation = service.generation();
        let mut ran = false;
        while let Some(job) = service.clone().next_job(generation) {
            run(&job, host, store, inputs, perform);
            ran = true;
        }
        if !ran || !service.has_pending_work() {
            return;
        }
    }
    panic!("sync never came to rest");
}

fn run(
    job: &CoreSyncJob,
    host: &SyncHost,
    store: &CoreSessionStore,
    inputs: &HostInputs,
    perform: &mut dyn FnMut(HostEvent),
) {
    let mut result = CoreSyncEffectResult::Start;
    loop {
        host.set_inputs(inputs.clone());
        let effect = job.resume(result);
        host.take_events().into_iter().for_each(&mut *perform);
        result = match effect {
            CoreSyncEffect::Finished => return,
            CoreSyncEffect::WaitForInputPause => CoreSyncEffectResult::InputPaused,
            effect => transport::answer(effect, host.base_url(), store).expect("an answer").0,
        };
    }
}

impl Window {
    /// The account's session shows here, as in every window of the profile (`apply_synced_session`).
    fn show_synced(&mut self, snapshot: CoreSessionSnapshot) {
        let known: HashSet<TabId> = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        let (snapshot, arrived) = synced_for_windows(snapshot, &self.live, &known);
        let today = self.session.today_groups().to_vec();
        self.session.follow_peer(snapshot, today);
        self.arrived.extend(arrived);
        self.applied += 1;
        self.followed = true;
    }

    fn tab_ids(&self) -> Vec<String> {
        self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect()
    }
}

// MARK: - Sessions to start from

fn space(id: &str, title: &str, icon: &str) -> CoreSpaceSnapshot {
    CoreSpaceSnapshot {
        id: id.to_owned(),
        title: title.to_owned(),
        system_image_name: icon.to_owned(),
        is_pinned_section_collapsed: false,
        selected_tab_index: None,
        color_name: None,
        profile_directory: None,
    }
}

fn tab(id: &str, space: &str) -> CoreTabSnapshot {
    CoreTabSnapshot {
        id: Some(id.to_owned()),
        url_string: format!("https://{id}.example"),
        pinned_url_string: None,
        user_title_override: None,
        placement: CoreTabPlacement::Temporary,
        space_id: Some(space.to_owned()),
        pinned_folder_id: None,
        pinned_sibling_rank: None,
        last_activity_timestamp: Some(SEED_TIME),
        page_title: None,
        system_image_name: None,
    }
}

fn pinned(id: &str, space: &str, folder: Option<&str>) -> CoreTabSnapshot {
    let mut tab = tab(id, space);
    tab.pinned_url_string = Some(tab.url_string.clone());
    tab.placement = CoreTabPlacement::SpacePinned;
    tab.pinned_folder_id = folder.map(str::to_owned);
    tab
}

fn favorite(id: &str, space: &str) -> CoreTabSnapshot {
    let mut tab = tab(id, space);
    tab.placement = CoreTabPlacement::App;
    tab
}

fn folder(id: &str, space: &str, title: &str) -> CoreFolderSnapshot {
    CoreFolderSnapshot {
        id: id.to_owned(),
        space_id: space.to_owned(),
        parent_folder_id: None,
        title: title.to_owned(),
        system_image_name: None,
        is_expanded: true,
        pinned_sibling_rank: None,
    }
}

fn session(
    spaces: Vec<CoreSpaceSnapshot>,
    folders: Vec<CoreFolderSnapshot>,
    tabs: Vec<CoreTabSnapshot>,
) -> CoreSessionSnapshot {
    CoreSessionSnapshot { spaces: Some(spaces), pinned_tab_folders: Some(folders), tabs, split_groups: None }
}

/// Two Spaces, `source` and `target`, with Today tabs by id; a tab's title when `titles` names one.
fn two_spaces(source: &[&str], target: &[&str], titles: &[(&str, &str)]) -> CoreSessionSnapshot {
    let mut spaces = vec![space("source", "Source", "globe"), space("target", "Target", "star")];
    spaces[0].selected_tab_index = (!source.is_empty()).then_some(0);
    spaces[1].selected_tab_index = (!target.is_empty()).then_some(0);
    let tabs = [("source", source), ("target", target)]
        .into_iter()
        .flat_map(|(space, ids)| {
            ids.iter().map(move |id| {
                let mut tab = tab(id, space);
                tab.user_title_override =
                    titles.iter().find(|(titled, _)| titled == id).map(|(_, title)| (*title).to_owned());
                tab
            })
        })
        .collect();
    session(spaces, Vec::new(), tabs)
}

/// Two Spaces; in `source` a Favorite and the pinned tabs a, b, c and d, with b and c in the folder `root` when
/// `with_folder`.
fn folder_seed(with_folder: bool) -> CoreSessionSnapshot {
    let in_root = |id: &str| (with_folder && ["b", "c"].contains(&id)).then_some("root");
    let tabs = std::iter::once(favorite("favorite", "source"))
        .chain(["a", "b", "c", "d"].into_iter().map(|id| pinned(id, "source", in_root(id))))
        .collect();
    let folders = if with_folder { vec![folder("root", "source", "Root")] } else { Vec::new() };
    session(vec![space("source", "Source", "globe"), space("target", "Target", "star")], folders, tabs)
}

/// A Space's pinned rows outside any folder.
fn pinned_rows(space: &str) -> openarc_core::sidebar::CoreSidebarContainer {
    openarc_core::sidebar::CoreSidebarContainer {
        section: openarc_core::sidebar::CoreSidebarSection::SpacePinned,
        space_id: Some(space.to_owned()),
        folder_id: None,
    }
}

fn ids(tabs: &[CoreTabSnapshot]) -> Vec<String> {
    tabs.iter().filter_map(|tab| tab.id.clone()).collect()
}

fn id_set<'a>(ids: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    ids.into_iter().map(str::to_owned).collect()
}

fn stored_tab(snapshot: &CoreSessionSnapshot, id: &str) -> CoreTabSnapshot {
    snapshot
        .tabs
        .iter()
        .find(|tab| tab.id.as_deref() == Some(id))
        .unwrap_or_else(|| panic!("the stored session has no tab {id}"))
        .clone()
}

/// What sync carries of a session's tabs and folders: where each is and what it is called, in the stored order.
fn synced_records(snapshot: &CoreSessionSnapshot) -> Vec<String> {
    let folders = snapshot.pinned_tab_folders.iter().flatten().map(|folder| {
        format!(
            "folder {} in {} under {:?}: {} {:?}",
            folder.id, folder.space_id, folder.parent_folder_id, folder.title, folder.system_image_name
        )
    });
    let tabs = snapshot.tabs.iter().map(|tab| {
        format!(
            "tab {:?} in {:?} {:?} folder {:?}: {} {:?} {:?}",
            tab.id,
            tab.space_id,
            tab.placement,
            tab.pinned_folder_id,
            tab.url_string,
            tab.pinned_url_string,
            tab.user_title_override
        )
    });
    folders.chain(tabs).collect()
}

/// The stored tabs as sync sees them, in order: id, Space and the title the person gave.
fn tab_list(snapshot: &CoreSessionSnapshot) -> Vec<(String, String, Option<String>)> {
    snapshot
        .tabs
        .iter()
        .map(|tab| {
            (
                tab.id.clone().unwrap_or_default(),
                tab.space_id.clone().unwrap_or_default(),
                tab.user_title_override.clone(),
            )
        })
        .collect()
}

fn mutation_id(row: &CoreQueuedMutation) -> String {
    match row {
        CoreQueuedMutation::Legacy { id, .. }
        | CoreQueuedMutation::Semantic { id, .. }
        | CoreQueuedMutation::Folders { id, .. }
        | CoreQueuedMutation::Expiry { id, .. }
        | CoreQueuedMutation::Boosts { id, .. }
        | CoreQueuedMutation::MobileTabs { id, .. } => id.clone(),
    }
}

// MARK: - Joining an account

/// A device signs in to an account whose own default Space another device deleted: its Space, with the tabs, the
/// Favorite and the folder in it, takes a new identity and stays, here and on the other device; nothing of it is
/// deleted, the profile from before the join is kept beside its database, and signing in again joins nothing twice.
/// (The second device's first sign-in once deleted its 18 tabs.)
#[test]
fn a_joining_device_keeps_its_default_space_after_another_device_deleted_its_own() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("join-deleted-space");
    let scratch = Scratch::new();
    let default_space = openarc_core::sync::model::DEFAULT_SPACE_ID;
    let default = || space(default_space, crate::session::DEFAULT_SPACE_TITLE, "square.grid.2x2");

    // The first device syncs the Space every fresh profile starts with, then deletes it.
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    let account_space = space("account-space", "Account", "star");
    let old = tab("old", default_space);
    let kept = tab("account-tab", "account-space");
    first
        .storage
        .save(session(vec![default(), account_space.clone()], Vec::new(), vec![old, kept.clone()]))
        .expect("the first session");
    first.activate();
    first.save_and_send(session(vec![account_space], Vec::new(), vec![kept]));
    assert!(fixture.inspect(account).tab("old").tombstoned);

    // The second device signs in with a default Space of its own in use, in a window.
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let own = ["favorite", "pinned", "today"];
    second
        .storage
        .save(session(
            vec![default()],
            vec![folder("folder", default_space, "Folder")],
            vec![
                favorite("favorite", default_space),
                pinned("pinned", default_space, Some("folder")),
                tab("today", default_space),
            ],
        ))
        .expect("the second session");
    second.open_window();
    second.activate();

    assert_eq!(second.renames.len(), 1);
    let renamed = second.renames[0].to.clone();
    assert!(second.renames[0].from == default_space && renamed != default_space);
    first.pull();
    for profile in [&second, &first] {
        let stored = profile.stored();
        let spaces = stored.spaces.clone().unwrap_or_default();
        assert_eq!(
            spaces.iter().map(|space| space.id.clone()).collect::<HashSet<_>>(),
            id_set(["account-space", renamed.as_str()])
        );
        assert_eq!(spaces.iter().find(|space| space.id == renamed).map(|space| space.title.as_str()), Some("Space 1"));
        assert_eq!(
            ids(&stored.tabs).into_iter().collect::<HashSet<_>>(),
            id_set(own.into_iter().chain(["account-tab"]))
        );
        for id in own {
            assert_eq!(stored_tab(&stored, id).space_id.as_deref(), Some(renamed.as_str()), "{id}");
        }
        let folders = stored.pinned_tab_folders.clone().unwrap_or_default();
        assert_eq!(folders.len(), 1);
        assert!(folders[0].id == "folder" && folders[0].space_id == renamed);
        assert_eq!(stored_tab(&stored, "pinned").pinned_folder_id.as_deref(), Some("folder"));
    }
    // The window is in its Space under the new identity, with every tab it had.
    let window = second.window();
    assert_eq!(window.session.selected_space().id, renamed);
    assert!(own.iter().all(|id| window.session.tab(id).is_some_and(|tab| tab.space_id() == renamed)));

    let state = fixture.inspect(account);
    for id in own {
        let row = state.tab(id);
        assert!(!row.deleted && !row.tombstoned && row.space_id == renamed, "{id}");
    }
    assert_eq!(state.tab("pinned").pinned_folder_id.as_deref(), Some("folder"));
    let folders = state.folders();
    assert_eq!(folders.len(), 1);
    assert!(folders[0].id == "folder" && folders[0].space_id == renamed && !folders[0].deleted);

    // The profile as it was before the join is kept beside its database.
    let restore_points = std::fs::read_dir(second.directory.join("Restore Points")).expect("the restore points");
    assert!(restore_points.flatten().any(|entry| entry.path().extension().is_some_and(|kind| kind == "sqlite")));

    // Signing in again joins nothing a second time.
    second.suspend();
    second.activate();
    assert_eq!(second.renames.len(), 1);
    assert_eq!(fixture.inspect(account).tabs().len(), state.tabs().len());
    first.suspend();
    second.suspend();
    fixture.complete(account);
}
