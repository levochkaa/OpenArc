//! The service's steps against a scripted server: which pulls a device joining an account makes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use openarc_sync_protocol::DEFAULT_PULL_LIMIT;

use super::codec::{CoreSyncOutcome, CoreSyncOutcomeStatus, CoreSyncPullResponse, CoreSyncPushResponse};
use super::model::*;
use super::service::*;
use super::uuid;
use crate::store::CoreSessionStore;
use crate::store::records::*;
use crate::store::snapshots::CoreSessionSnapshots;

const SERVER: &str = "https://sync.example";
const ACCOUNT_SPACE: &str = "ACCOUNT-SPACE";
const ACCOUNT_FOLDER: &str = "ACCOUNT-FOLDER";
/// Enough tabs for three pages of a pull.
const ACCOUNT_TABS: usize = 2 * DEFAULT_PULL_LIMIT + 200;

fn session() -> CoreAuthSession {
    CoreAuthSession {
        access_token: "token".into(),
        user_id: "user".into(),
        user_email: None,
        device_id: "device".into(),
        server_url: Some(SERVER.into()),
    }
}

#[derive(Default)]
struct Host {
    /// What the service asked of the app, in order.
    calls: Mutex<Vec<String>>,
    shown: Mutex<Option<CoreSessionSnapshot>>,
    renames: Mutex<Vec<CoreSyncSpaceRename>>,
    /// The failures a test said it expects (`expect_failures`); any other failure fails the test.
    failures: Mutex<Option<Vec<(CoreSyncPhase, CoreSyncFailure)>>>,
}

impl Host {
    fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }

    /// From here on failures are recorded for the test to check.
    fn expect_failures(&self) {
        self.failures.lock().unwrap().get_or_insert_default();
    }

    fn failures(&self) -> Vec<(CoreSyncPhase, CoreSyncFailure)> {
        self.failures.lock().unwrap().clone().unwrap_or_default()
    }
}

impl CoreSyncHost for Host {
    fn base_url(&self) -> String {
        SERVER.into()
    }

    fn load_session(&self) -> Option<CoreAuthSession> {
        Some(session())
    }

    fn now(&self) -> f64 {
        1_800_000_000.0
    }

    fn apply_snapshot(&self, snapshot: CoreSessionSnapshot) {
        self.note("snapshot");
        *self.shown.lock().unwrap() = Some(snapshot);
    }

    fn spaces_did_rename(&self, renames: Vec<CoreSyncSpaceRename>) {
        self.note("renames");
        self.renames.lock().unwrap().extend(renames);
    }

    fn archive_did_change(&self) {}

    fn boosts_did_change(&self) {}

    fn mobile_tabs_did_change(&self) {
        self.note("mobile");
    }

    fn local_boosts(&self) -> Vec<CoreSyncBoostEntry> {
        Vec::new()
    }

    fn local_mobile_tabs(&self) -> Vec<CoreSyncMobileTabEntry> {
        Vec::new()
    }

    fn expiry_scheduling_state(&self) -> Option<CoreSyncExpirySchedulingState> {
        None
    }

    fn refresh_expiry_activity(&self) -> bool {
        false
    }

    fn operation_did_succeed(&self, _: CoreSyncPhase) {}

    fn report_failure(&self, phase: CoreSyncPhase, failure: CoreSyncFailure) {
        match &mut *self.failures.lock().unwrap() {
            Some(failures) => failures.push((phase, failure)),
            None => panic!("{phase:?} failed: {failure:?}"),
        }
    }

    fn schedule_retry(&self, _: CoreSyncContext) {}

    fn clear_retry(&self) {}
}

fn event(seq: i64, entity_type: &str, id: &str, data: CoreSyncEventData) -> CoreSyncEvent {
    let op = if matches!(data, CoreSyncEventData::Deleted { .. }) { "delete" } else { "upsert" };
    CoreSyncEvent {
        server_seq: seq,
        device_id: None,
        entity_type: entity_type.into(),
        entity_id: id.into(),
        op: op.into(),
        data,
        created_at: "2026-11-28T00:00:00Z".into(),
    }
}

fn space_event(seq: i64, id: &str, title: &str, rank: f64) -> CoreSyncEvent {
    let data = CoreSyncEventSpaceData {
        id: id.into(),
        title: Some(title.into()),
        system_image_name: Some(DEFAULT_SPACE_ICON.into()),
        rank: Some(rank),
        is_pinned_section_collapsed: Some(false),
        selected_tab_id: None,
    };
    event(seq, "space", id, CoreSyncEventData::Space { data })
}

/// A folder at the root of the account's Space, open, closed, or with no state in the account.
fn folder_event(seq: i64, id: &str, title: &str, is_expanded: Option<bool>) -> CoreSyncEvent {
    let data = CoreSyncEventFolderData {
        id: id.into(),
        space_id: Some(ACCOUNT_SPACE.into()),
        parent_folder_id: None,
        title: Some(title.into()),
        system_image_name: None,
        rank: Some(0.0),
        is_expanded,
    };
    event(seq, "folder", id, CoreSyncEventData::Folder { data })
}

fn tab_event(seq: i64, id: &str, space: &str, placement: CoreTabPlacement, rank: f64, url: &str) -> CoreSyncEvent {
    let data = CoreSyncEventTabData {
        id: id.into(),
        space_id: Some(space.into()),
        placement: Some(placement),
        rank: Some(rank),
        url_string: Some(url.into()),
        pinned_url_string: None,
        title: None,
        user_title_override: None,
        favicon_url_string: None,
        last_activity_at: None,
        pinned_folder_id: None,
    };
    event(seq, "tab", id, CoreSyncEventData::Tab { data })
}

/// The account's server: its log, the versions it offers, and every pull it answered.
struct Server {
    log: Vec<CoreSyncEvent>,
    versions: Vec<i64>,
    /// What the pulls' answers list beyond versions; `None` as from a server before capabilities.
    capabilities: Option<Vec<String>>,
    pulls: Vec<(i64, i64)>,
    pushed: Vec<CoreSyncChange>,
    /// The account's folder: its title, and whether it is open once a device said.
    folder: (String, Option<bool>),
    /// What accepted pushes said of the folder's state, in order: `set` or `offer`, and the state.
    states: Vec<(&'static str, bool)>,
    /// How many pushes it refused, as a server whose schema does not know a field answers 400.
    refused: usize,
    /// The answer to each mutation it applied, by identity, with the content it applied: the same content
    /// again gets the same answer, other content a conflict.
    receipts: HashMap<String, (String, CoreSyncPushResponse)>,
    /// How many pushes it refused because their identity had a receipt for other content (409).
    conflicts: usize,
    /// The next push is applied and its answer never arrives, as when the connection is cut.
    loses_next_answer: bool,
}

/// What the server does with a push.
enum Answer {
    Receipt(CoreSyncPushResponse),
    /// No answer the client can read: the schema refused the row, or the answer was lost.
    Failed,
    /// The identity already has a receipt for other content.
    Conflict,
}

impl Server {
    /// An account with one Space of many tabs and a folder an older client made, which deleted the Space every
    /// fresh profile starts with.
    fn new(versions: &[i64]) -> Self {
        let mut log = vec![space_event(1, ACCOUNT_SPACE, "Account", -1.0)];
        for index in 0..ACCOUNT_TABS {
            let id = format!("account-{index}");
            let url = format!("https://{id}.example/");
            log.push(tab_event(
                log.len() as i64 + 1,
                &id,
                ACCOUNT_SPACE,
                CoreTabPlacement::Temporary,
                index as f64,
                &url,
            ));
        }
        log.push(folder_event(log.len() as i64 + 1, ACCOUNT_FOLDER, "Reading", None));
        let deleted = CoreSyncEventData::Deleted { id: DEFAULT_SPACE_ID.into(), auto_archive: None };
        log.push(event(log.len() as i64 + 1, "space", DEFAULT_SPACE_ID, deleted));
        Self {
            log,
            versions: versions.to_vec(),
            capabilities: None,
            pulls: Vec::new(),
            pushed: Vec::new(),
            folder: ("Reading".into(), None),
            states: Vec::new(),
            refused: 0,
            receipts: HashMap::new(),
            conflicts: 0,
            loses_next_answer: false,
        }
    }

    fn carries_folder_state(&self) -> bool {
        self.capabilities.as_ref().is_some_and(|capabilities| capabilities.iter().any(|name| name == "folderState"))
    }

    fn pull(&mut self, cursor: i64, version: i64) -> CoreSyncPullResponse {
        self.pulls.push((version, cursor));
        // Readers before version 4 get no folder events.
        let events: Vec<CoreSyncEvent> = self
            .log
            .iter()
            .filter(|event| event.server_seq > cursor && (version >= 4 || event.entity_type != "folder"))
            .take(DEFAULT_PULL_LIMIT)
            .cloned()
            .collect();
        CoreSyncPullResponse {
            protocol_version: Some(version),
            supported_push_versions: Some(self.versions.clone()),
            capabilities: self.capabilities.clone(),
            cursor: events.last().map_or(cursor, |event| event.server_seq),
            events,
        }
    }

    /// A push as the server takes it: the schema first, then the receipt of the identity, then the operations.
    fn push(&mut self, mutation: &CoreQueuedMutation) -> Answer {
        if let CoreQueuedMutation::Folders { operations, .. } = mutation
            && !self.carries_folder_state()
            && super::folders::carries_state(operations)
        {
            // A server that does not carry folder state refuses a row that names it, as its schema does.
            self.refused += 1;
            return Answer::Failed;
        }
        let content = format!("{mutation:?}");
        if let Some((applied, answer)) = self.receipts.get(mutation.id()) {
            if *applied == content {
                return Answer::Receipt(answer.clone());
            }
            self.conflicts += 1;
            return Answer::Conflict;
        }
        let answer = match mutation {
            CoreQueuedMutation::Legacy { id, changes } => self.push_records(id, changes),
            CoreQueuedMutation::Folders { id, operations } => self.push_folder_patches(id, operations),
            other => panic!("unexpected row {other:?}"),
        };
        self.receipts.insert(mutation.id().to_owned(), (content, answer.clone()));
        if std::mem::take(&mut self.loses_next_answer) { Answer::Failed } else { Answer::Receipt(answer) }
    }

    /// Version 4 rows here only patch the account's folder.
    fn push_folder_patches(&mut self, id: &str, operations: &[CoreFolderOperation]) -> CoreSyncPushResponse {
        let mut events = Vec::new();
        let mut outcomes = Vec::new();
        for (index, operation) in operations.iter().enumerate() {
            let CoreFolderOperation::PatchFolder { id, fields } = operation else {
                panic!("a patch of a folder, not {operation:?}")
            };
            assert_eq!(id, ACCOUNT_FOLDER);
            if let Some(title) = &fields.title {
                self.folder.0 = title.clone();
            }
            if let Some(open) = fields.is_expanded {
                self.folder.1 = Some(open);
                self.states.push(("set", open));
            } else if let Some(open) = fields.is_expanded_if_unset {
                // Taken only by a folder without a state.
                self.folder.1 = self.folder.1.or(Some(open));
                self.states.push(("offer", open));
            }
            events.push(self.write_folder());
            outcomes.push(CoreSyncOutcome {
                operation_index: index as i64,
                status: CoreSyncOutcomeStatus::Applied,
                reason: None,
            });
        }
        CoreSyncPushResponse {
            protocol_version: Some(4),
            mutation_id: Some(id.to_owned()),
            cursor: self.log.len() as i64,
            events,
            outcomes,
        }
    }

    /// Writes the account's folder to the log as it stands. A server that does not carry folder state writes
    /// its events without one, and keeps the state the folder has.
    fn write_folder(&mut self) -> CoreSyncEvent {
        let state = self.folder.1.filter(|_| self.carries_folder_state());
        let event = folder_event(self.log.len() as i64 + 1, ACCOUNT_FOLDER, &self.folder.0, state);
        self.log.push(event.clone());
        event
    }

    /// Another device renames the account's folder.
    fn rename_folder(&mut self, title: &str) {
        self.folder.0 = title.into();
        self.write_folder();
    }

    /// Another device opens or closes the account's folder.
    fn set_folder_open(&mut self, open: bool) {
        self.folder.1 = Some(open);
        self.write_folder();
    }

    /// A version 2 push of full records; none of them names a deleted identity here.
    fn push_records(&mut self, id: &str, changes: &[CoreSyncChange]) -> CoreSyncPushResponse {
        let mut events = Vec::new();
        for change in changes {
            assert_eq!(change.op, CoreSyncOp::Upsert);
            let seq = self.log.len() as i64 + 1;
            let stored = if let Some(data) = &change.space_data {
                space_event(seq, &change.entity_id, &data.title, data.rank)
            } else {
                let data = change.tab_data.as_ref().expect("a Space or a tab");
                tab_event(seq, &change.entity_id, &data.space_id, data.placement, data.rank, &data.url_string)
            };
            self.log.push(stored.clone());
            events.push(stored);
            self.pushed.push(change.clone());
        }
        CoreSyncPushResponse {
            protocol_version: Some(2),
            mutation_id: Some(id.to_owned()),
            cursor: self.log.len() as i64,
            events,
            outcomes: Vec::new(),
        }
    }
}

/// Runs the service's pending jobs against the server until none is left, as the app's worker does. Returns how
/// often they waited for a pause in input.
fn run(service: &Arc<CoreSyncService>, store: &CoreSessionStore, server: &mut Server) -> usize {
    let mut waits = 0;
    while let Some(job) = service.clone().next_job(service.generation()) {
        let mut result = CoreSyncEffectResult::Start;
        loop {
            result = match job.resume(result) {
                CoreSyncEffect::Pull { cursor, protocol_version, .. } => {
                    CoreSyncEffectResult::Pulled { response: server.pull(cursor, protocol_version) }
                }
                CoreSyncEffect::Push { mutation, .. } => match server.push(&mutation) {
                    Answer::Receipt(response) => CoreSyncEffectResult::Pushed { response },
                    Answer::Failed => CoreSyncEffectResult::PushFailed,
                    Answer::Conflict => CoreSyncEffectResult::PushConflicted,
                },
                CoreSyncEffect::WaitForInputPause => {
                    waits += 1;
                    CoreSyncEffectResult::InputPaused
                }
                CoreSyncEffect::ExpiryCandidates {
                    owner,
                    state,
                    now,
                    ignoring_mutation_id,
                    after,
                    excluding,
                    validating_entity_ids,
                } => match store.sync_expiry_candidates(
                    owner,
                    state,
                    now,
                    ignoring_mutation_id,
                    after,
                    excluding,
                    validating_entity_ids,
                ) {
                    Ok(batch) => CoreSyncEffectResult::Candidates { batch },
                    Err(error) => CoreSyncEffectResult::CandidatesFailed { error },
                },
                CoreSyncEffect::Finished => break,
            };
        }
    }
    waits
}

/// A fresh profile with a Today tab, signed in to the account and about to pull for the first time.
fn joining(name: &str) -> (Arc<CoreSessionStore>, Arc<Host>, Arc<CoreSyncService>, PathBuf) {
    let directory = std::env::temp_dir().join(format!("openarc-service-{}-{name}", uuid::random()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("OpenArc.sqlite");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let snapshot = CoreSessionSnapshot {
        spaces: Some(vec![CoreSpaceSnapshot {
            id: DEFAULT_SPACE_ID.into(),
            title: "Space 1".into(),
            system_image_name: DEFAULT_SPACE_ICON.into(),
            is_pinned_section_collapsed: false,
            selected_tab_index: None,
            color_name: None,
            profile_directory: None,
        }]),
        pinned_tab_folders: None,
        tabs: vec![CoreTabSnapshot {
            id: Some("own-tab".into()),
            url_string: "https://own.example/".into(),
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id: Some(DEFAULT_SPACE_ID.into()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: None,
            page_title: None,
            system_image_name: None,
        }],
        split_groups: None,
    };
    store
        .write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: None,
            archive_projection_snapshot: None,
        }])
        .unwrap();
    let host = Arc::new(Host::default());
    let service = CoreSyncService::new(store.clone(), host.clone(), true, 60.0, 300.0);
    service.account_session_did_change(Some(session()));
    service.enable_sync(session()).unwrap();
    service.request_pull(service.current_context().expect("a signed-in, enabled profile"));
    (store, host, service, path)
}

#[test]
fn a_first_join_reads_the_log_once_at_version_2_and_once_at_the_newest_version() {
    let (store, host, service, path) = joining("newest");
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    let end = server.log.len() as i64;
    run(&service, &store, &mut server);

    let limit = DEFAULT_PULL_LIMIT as i64;
    assert_eq!(
        server.pulls,
        [
            // The account's state, which the device's own session joins.
            (2, 0),
            (2, limit),
            (2, 2 * limit),
            // After the device's rows went up: its own events, then the upgrade, read once.
            (2, end),
            (7, 0),
            (7, limit),
            (7, 2 * limit),
        ]
    );
    let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
    assert_eq!(store.sync_pull_protocol_version(owner.clone()).unwrap(), 7);
    assert!(store.pending_sync_queue(owner, 10).unwrap().is_empty());

    // The device's Space went up under a new identity, and the app heard of it before it saw the session.
    let renames = host.renames.lock().unwrap().clone();
    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].from, DEFAULT_SPACE_ID);
    assert_eq!(host.calls.lock().unwrap()[..2], ["renames", "snapshot"]);
    assert_eq!(host.calls.lock().unwrap().iter().filter(|call| *call == "renames").count(), 1);
    assert!(server.pushed.iter().all(|change| change.entity_id != DEFAULT_SPACE_ID));
    assert!(
        server.pushed.iter().filter_map(|change| change.tab_data.as_ref()).all(|tab| tab.space_id == renames[0].to)
    );
    let stored = store.load_snapshot().unwrap().unwrap();
    assert_eq!(stored.tabs.len(), ACCOUNT_TABS + 1);
    let own = stored.tabs.iter().find(|tab| tab.id.as_deref() == Some("own-tab")).expect("the device's tab");
    assert_eq!(own.space_id.as_deref(), Some(renames[0].to.as_str()));
    let shown = host.shown.lock().unwrap().clone().expect("a shown session");
    assert_eq!(shown.tabs.len(), ACCOUNT_TABS + 1);

    // The profile as it was before the join is kept.
    assert_eq!(CoreSessionSnapshots::new(path.to_string_lossy().into_owned()).snapshots().len(), 1);
}

#[test]
fn the_mobile_feed_follows_the_signed_in_owner_and_server_capabilities() {
    let (store, host, service, _) = joining("mobile-feed");
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    server.log.truncate(1);
    run(&service, &store, &mut server);
    let data = CoreSyncEventMobileTabData {
        id: "phone".into(),
        url_string: Some("https://phone.example/".into()),
        title: Some("Phone".into()),
        created_at: Some("2026-11-28T00:00:00Z".into()),
        last_activity_at: None,
    };
    server.log.push(event(server.log.len() as i64 + 1, "mobileTab", "phone", CoreSyncEventData::MobileTab { data }));
    let poll = |server: &mut Server| {
        service.request_pull(service.current_context().unwrap());
        run(&service, &store, server);
    };
    poll(&mut server);
    assert_eq!(service.visible_mobile_tabs().unwrap()[0].id, "phone");
    let other = CoreSyncOwner { base_url: SERVER.into(), user_id: "other".into() };
    assert!(store.mobile_tab_state(Some(&other)).unwrap().is_none());
    let other = CoreSyncOwner { base_url: "https://other.example".into(), user_id: "user".into() };
    assert!(store.mobile_tab_state(Some(&other)).unwrap().is_none());
    let changes = || host.calls.lock().unwrap().iter().filter(|call| *call == "mobile").count();
    let before = changes();
    server.versions.retain(|v| *v != 7);
    poll(&mut server);
    assert_eq!(changes(), before + 1);
    assert!(service.visible_mobile_tabs().unwrap().is_empty());
    server.versions.push(7);
    poll(&mut server);
    assert_eq!(service.visible_mobile_tabs().unwrap()[0].id, "phone");
    let owner = store.sync_owner().unwrap().unwrap();
    store.pause_sync().unwrap();
    assert!(service.visible_mobile_tabs().unwrap().is_empty());
    store.resume_sync(owner).unwrap();
    service.account_session_did_change(None);
    assert!(service.visible_mobile_tabs().unwrap().is_empty());
    service.account_session_did_change(Some(session()));
    assert_eq!(service.visible_mobile_tabs().unwrap().len(), 1);
    store.forget_sync_account().unwrap();
    assert!(service.visible_mobile_tabs().unwrap().is_empty());
}

#[test]
fn an_upgrade_stops_at_the_newest_version_offered_without_a_gap() {
    for (versions, newest) in [(vec![2, 3, 4], 4), (vec![2, 3, 4, 5], 5), (vec![2, 3, 4, 5, 7], 5), (vec![2, 3], 2)] {
        let (store, _, service, _) = joining("gap");
        let mut server = Server::new(&versions);
        run(&service, &store, &mut server);
        let read: Vec<i64> = server.pulls.iter().map(|pull| pull.0).collect();
        let expected: Vec<i64> = if newest == 2 { vec![2; 4] } else { [vec![2; 4], vec![newest; 3]].concat() };
        assert_eq!(read, expected, "{versions:?}");
        let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
        assert_eq!(store.sync_pull_protocol_version(owner).unwrap(), newest, "{versions:?}");
    }
}

/// Saves the session with the account's folder changed, as a window does when its person opens, closes or
/// renames it.
fn edit_account_folder(store: &CoreSessionStore, edit: impl FnOnce(&mut CoreFolderSnapshot)) {
    let mut snapshot = store.load_snapshot().unwrap().unwrap();
    let folder = snapshot.pinned_tab_folders.iter_mut().flatten().find(|folder| folder.id == ACCOUNT_FOLDER);
    edit(folder.expect("the account's folder"));
    store
        .write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: None,
            archive_projection_snapshot: None,
        }])
        .unwrap();
}

#[test]
fn a_server_without_folder_state_gets_rows_without_it_and_the_rows_behind_them() {
    let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
    let queued = |store: &CoreSessionStore| store.pending_sync_queue(owner.clone(), 10).unwrap().len();
    let folder = |store: &CoreSessionStore| {
        let snapshot = store.load_snapshot().unwrap().unwrap();
        let folder = snapshot.pinned_tab_folders.into_iter().flatten().find(|folder| folder.id == ACCOUNT_FOLDER);
        folder.map(|folder| (folder.title, folder.is_expanded))
    };

    // A server from before folder state: opening a folder stays on the device. No step here fails.
    let (store, host, service, _) = joining("state-unknown");
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    run(&service, &store, &mut server);
    assert_eq!(folder(&store), Some(("Reading".into(), false)), "The account's folder arrived closed");
    edit_account_folder(&store, |folder| folder.is_expanded = true);
    assert_eq!(queued(&store), 0);

    // The server is updated: the next pull says so, and the device offers the account the state it lacks.
    server.capabilities = Some(vec!["folderState".into()]);
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.states, [("offer", true)]);
    assert_eq!((queued(&store), server.folder.1), (0, Some(true)));

    // The server is rolled back while two rows wait: the folder closed, then renamed. The device has not
    // pulled since and sends the first as it is; the server refuses it. This is the one failure.
    server.capabilities = None;
    edit_account_folder(&store, |folder| folder.is_expanded = false);
    edit_account_folder(&store, |folder| folder.title = "Articles".into());
    assert_eq!(queued(&store), 2);
    host.expect_failures();
    service.request_push(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!((server.refused, queued(&store)), (1, 2));
    assert_eq!(host.failures(), [(CoreSyncPhase::Push, CoreSyncFailure::Transport)]);

    // A pull learns the server no longer carries the state. The row that only closed the folder goes away
    // instead of standing at the head, and the rename behind it reaches the account.
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!((server.refused, queued(&store)), (1, 0), "Nothing the server would refuse, nothing left");
    assert_eq!(server.folder, ("Articles".into(), Some(true)));
    assert_eq!(folder(&store), Some(("Articles".into(), false)), "The folder stays as its person left it");
    assert_eq!(host.failures().len(), 1, "No failure since");

    // The server is updated again: what the person did meanwhile goes up as their choice.
    server.capabilities = Some(vec!["folderState".into()]);
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.states, [("offer", true), ("set", false)]);
    assert_eq!((queued(&store), server.folder.1), (0, Some(false)));
    assert_eq!(folder(&store), Some(("Articles".into(), false)));
    assert_eq!(host.failures().len(), 1);
}

/// A device that joined the account and whose server carries folder state; its folder is the account's.
fn joined_with_folder_state(name: &str) -> (Arc<CoreSessionStore>, Arc<Host>, Arc<CoreSyncService>, Server) {
    let (store, host, service, _) = joining(name);
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    server.capabilities = Some(vec!["folderState".into()]);
    run(&service, &store, &mut server);
    (store, host, service, server)
}

fn account_folder(store: &CoreSessionStore) -> (String, bool) {
    let snapshot = store.load_snapshot().unwrap().unwrap();
    let folder = snapshot.pinned_tab_folders.into_iter().flatten().find(|folder| folder.id == ACCOUNT_FOLDER);
    folder.map(|folder| (folder.title, folder.is_expanded)).expect("the account's folder")
}

#[test]
fn a_row_the_server_applied_before_its_rewrite_is_not_applied_again() {
    let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
    let queued = |store: &CoreSessionStore| store.pending_sync_queue(owner.clone(), 10).unwrap();
    let (store, host, service, mut server) = joined_with_folder_state("applied-before-rewrite");
    edit_account_folder(&store, |folder| folder.is_expanded = true);
    service.request_push(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!((queued(&store).len(), server.folder.clone()), (0, ("Reading".into(), Some(true))));

    // One row renames the folder and closes it. The server applies it, and the answer is lost: the server
    // is being rolled back and the connection is cut.
    edit_account_folder(&store, |folder| {
        folder.title = "Articles".into();
        folder.is_expanded = false;
    });
    let row = queued(&store);
    assert_eq!(row.len(), 1);
    host.expect_failures();
    server.loses_next_answer = true;
    service.request_push(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.folder, ("Articles".into(), Some(false)));
    assert_eq!(server.receipts.len(), 3, "The join's row, the first toggle and this row");
    assert_eq!(queued(&store).len(), 1, "The device does not know the row was applied");

    // The server from before folder state is up, and another device renames the folder.
    server.capabilities = None;
    server.rename_folder("Papers");
    let applied = server.log.len();

    // The device pulls, learns the server carries no state, and rewrites its row without it: what is left is
    // the rename to "Articles". Applied again it would undo the other device's rename. The row keeps its
    // identity, so the server finds the receipt of the row as it was, and refuses.
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.conflicts, 1);
    assert_eq!(server.log.len(), applied, "No operation ran a second time");
    assert_eq!(server.folder, ("Papers".into(), Some(false)));
    assert_eq!(server.receipts.len(), 3);

    // The row is gone with the pull that followed, and the device shows the account's folder.
    assert!(queued(&store).is_empty());
    assert_eq!(account_folder(&store), ("Papers".into(), false));
    assert_eq!(host.failures(), [(CoreSyncPhase::Push, CoreSyncFailure::Transport)], "Only the lost answer");
    for key in ["browser.sync.folderStateWithheld", "browser.sync.rowsApplied"] {
        assert_eq!(store.preference(key.into()).unwrap(), None);
    }

    // The queue goes on: the next edit reaches the server.
    edit_account_folder(&store, |folder| folder.title = "Reading list".into());
    service.request_push(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.folder.0, "Reading list");
    assert!(queued(&store).is_empty());

    // When the server carries the state again, the device has nothing to say: the account has its state.
    server.capabilities = Some(vec!["folderState".into()]);
    let said = server.states.len();
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.states.len(), said);
    assert_eq!((account_folder(&store).1, server.folder.1), (false, Some(false)));
    assert_eq!(host.failures().len(), 1);
}

#[test]
fn a_rewritten_row_the_server_never_saw_is_applied_once_and_acknowledged() {
    let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
    let queued = |store: &CoreSessionStore| store.pending_sync_queue(owner.clone(), 10).unwrap();
    let (store, host, service, mut server) = joined_with_folder_state("rewritten-once");
    // The row never left: the server is rolled back first, and a pull says so.
    edit_account_folder(&store, |folder| {
        folder.title = "Articles".into();
        folder.is_expanded = true;
    });
    let id = queued(&store)[0].id().to_owned();
    server.capabilities = None;
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!((server.refused, server.conflicts), (0, 0));
    assert_eq!(server.folder, ("Articles".into(), None), "The rename arrived, without the state");
    assert!(server.receipts.contains_key(&id), "Under the row's own identity");
    assert!(queued(&store).is_empty());
    assert_eq!(store.preference("browser.sync.folderStateWithheld".into()).unwrap(), None);
    assert_eq!(account_folder(&store), ("Articles".into(), true), "Open here, as its person left it");
    assert!(host.failures.lock().unwrap().is_none(), "No failure was expected, and none came");

    // With the state carried again, the folder's state goes up as the person's choice.
    server.capabilities = Some(vec!["folderState".into()]);
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.states.last(), Some(&("set", true)));
    assert_eq!((account_folder(&store).1, server.folder.1), (true, Some(true)));
}

#[test]
fn a_folders_state_survives_an_event_without_it_read_in_the_same_pull() {
    let (store, _, service, mut server) = joined_with_folder_state("state-in-one-pull");
    // The device closes the folder, and the account has it closed.
    edit_account_folder(&store, |folder| folder.is_expanded = true);
    edit_account_folder(&store, |folder| folder.is_expanded = false);
    service.request_push(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(server.folder.1, Some(false));

    // Another device opens it. Then the server is rolled back and someone renames the folder: that event
    // names no state. This device reads both in one pull, which keeps only the newer event of the folder.
    server.set_folder_open(true);
    server.capabilities = None;
    server.rename_folder("Papers");
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(account_folder(&store), ("Papers".into(), false), "Its own state while the server carries none");

    // The server carries the state again and nothing new happened to the folder. The device knows the
    // account has it open: it shows it open and says nothing.
    server.capabilities = Some(vec!["folderState".into()]);
    let said = server.states.len();
    service.request_pull(service.current_context().unwrap());
    run(&service, &store, &mut server);
    assert_eq!(account_folder(&store), ("Papers".into(), true));
    assert_eq!((server.states.len(), server.folder.1), (said, Some(true)));
}

#[test]
fn polls_that_bring_nothing_leave_the_database_and_the_person_typing_alone() {
    let (store, host, service, path) = joining("quiet-polls");
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    run(&service, &store, &mut server);
    // Another connection sees every commit that writes.
    let other = rusqlite::Connection::open(&path).unwrap();
    let version = || other.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0)).unwrap();
    let poll = |server: &mut Server| {
        let before = version();
        service.request_pull(service.current_context().unwrap());
        let waits = run(&service, &store, server);
        (waits, version() != before)
    };

    // The first poll finds the stored session is the account's; the next ones only ask the server.
    let shown = host.calls.lock().unwrap().len();
    let pulls = server.pulls.len();
    assert_eq!([poll(&mut server), poll(&mut server), poll(&mut server)], [(1, false), (0, false), (0, false)]);
    assert_eq!(server.pulls.len(), pulls + 3);
    assert_eq!(host.calls.lock().unwrap().len(), shown);

    // A change from another device is stored and shown.
    server.rename_folder("Papers");
    assert_eq!(poll(&mut server), (1, true));
    assert_eq!(account_folder(&store).0, "Papers");
    assert_eq!(host.calls.lock().unwrap().len(), shown + 1);
    assert_eq!([poll(&mut server), poll(&mut server)], [(1, false), (0, false)]);

    // A change made here goes up.
    edit_account_folder(&store, |folder| folder.title = "Articles".into());
    assert!(poll(&mut server).1);
    assert_eq!(server.folder.0, "Articles");
    assert_eq!([poll(&mut server), poll(&mut server)], [(1, false), (0, false)]);

    // A session another connection damaged is stored from the account's state again.
    assert_eq!(other.execute("DELETE FROM browser_tabs WHERE id = 'account-0'", []).unwrap(), 1);
    assert_eq!(poll(&mut server), (1, true));
    assert_eq!(store.load_snapshot().unwrap().unwrap().tabs.len(), ACCOUNT_TABS + 1);
    assert_eq!([poll(&mut server), poll(&mut server)], [(1, false), (0, false)]);

    // A write outside the session asks for one more look, and is kept.
    other.execute("INSERT INTO browser_notes VALUES ('note', 'Note', '', 0, 0)", []).unwrap();
    assert_eq!([poll(&mut server), poll(&mut server)], [(1, false), (0, false)]);
    assert_eq!(other.query_row("SELECT COUNT(*) FROM browser_notes", [], |row| row.get::<_, i64>(0)).unwrap(), 1);

    // An empty answer can still say the server now carries folder state.
    server.capabilities = Some(vec!["folderState".into()]);
    assert!(poll(&mut server).1);
    assert_eq!(server.states.len(), 1);
}

#[test]
fn quiet_polls_settle_with_intact_split_groups() {
    let (store, _, service, path) = joining("quiet-split-groups");
    let mut server = Server::new(&[2, 3, 4, 5, 6, 7]);
    run(&service, &store, &mut server);
    let mut snapshot = store.load_snapshot().unwrap().unwrap();
    let group = CoreTabSplitGroup {
        id: "split-1".into(),
        tab_ids: vec!["account-0".into(), "account-1".into()],
        orientation: CoreTabSplitOrientation::Horizontal,
        fractions: Some(vec![0.5, 0.5]),
        focused_tab_id: Some("account-0".into()),
        title: None,
        system_image_name: None,
    };
    snapshot.split_groups = Some(vec![group]);
    store
        .write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: None,
            archive_projection_snapshot: None,
        }])
        .unwrap();

    let other = rusqlite::Connection::open(&path).unwrap();
    let version = || other.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0)).unwrap();
    let poll = |server: &mut Server| {
        let before = version();
        service.request_pull(service.current_context().unwrap());
        let waits = run(&service, &store, server);
        (waits, version() != before)
    };

    // Even with a Split View group present, the first empty poll writes nothing and the next skips projection.
    assert_eq!([poll(&mut server), poll(&mut server)], [(1, false), (0, false)]);
    let groups = store.load_snapshot().unwrap().unwrap().split_groups.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, "split-1");
    assert_eq!(groups[0].tab_ids, ["account-0", "account-1"]);

    // A remote deletion of one member tab still prunes the Split View group.
    let deleted = CoreSyncEventData::Deleted { id: "account-0".into(), auto_archive: None };
    server.log.push(event(server.log.len() as i64 + 1, "tab", "account-0", deleted));
    assert_eq!(poll(&mut server), (1, true));
    assert!(store.load_snapshot().unwrap().unwrap().split_groups.is_none());
}

#[test]
fn an_empty_profile_notifies_the_host_without_writing_empty_tables() {
    let empty_dir = std::env::temp_dir().join(format!("openarc-service-empty-{}", uuid::random()));
    std::fs::create_dir_all(&empty_dir).unwrap();
    let empty_path = empty_dir.join("OpenArc.sqlite");
    let empty_store = CoreSessionStore::new(empty_path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let owner = CoreSyncOwner { base_url: SERVER.into(), user_id: "user".into() };
    empty_store.bind_sync_owner(owner.clone()).unwrap();
    empty_store.apply_remote_sync_events(Vec::new(), 0, owner.clone(), false).unwrap();
    let other = rusqlite::Connection::open(&empty_path).unwrap();
    let version = || other.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0)).unwrap();
    let before = version();
    let host = Arc::new(Host::default());
    let service = CoreSyncService::new(empty_store.clone(), host.clone(), true, 60.0, 300.0);
    service.account_session_did_change(Some(session()));
    let mut server = Server::new(&[2]);
    server.log.clear();
    for _ in 0..2 {
        service.request_pull(service.current_context().unwrap());
        assert_eq!(run(&service, &empty_store, &mut server), 1);
    }
    assert_eq!(version(), before);
    assert_eq!(host.calls.lock().unwrap()[..], ["snapshot", "snapshot"]);
    other
        .execute_batch(
            "INSERT INTO browser_pinned_tab_folders(id, space_id, title, position) VALUES ('f', 's', 'F', 0);
             INSERT INTO browser_tab_split_groups(id, position, payload) VALUES ('g', 0, X'00');",
        )
        .unwrap();
    empty_store.apply_remote_sync_events(Vec::new(), 0, owner.clone(), false).unwrap();
    for table in ["browser_pinned_tab_folders", "browser_tab_split_groups"] {
        let rows = other.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(rows, 0);
    }
    assert!(!empty_store.empty_pull_is_settled(owner.clone(), 0, false, false).unwrap());
    assert_eq!(
        empty_store.empty_pull_is_settled(owner, -1, false, false),
        Err(crate::store::CoreStoreError::InvalidCursor)
    );
}

#[test]
fn sign_in_asks_before_the_first_binding_and_refuses_another_account() {
    let (store, _, service, _) = joining("binding");
    assert_eq!(service.binding_state(session()).unwrap(), CoreSyncBindingState::Enabled);
    assert!(!service.requires_sign_in().unwrap());
    let other = CoreAuthSession { user_id: "somebody else".into(), ..session() };
    assert_eq!(service.binding_state(other.clone()).unwrap(), CoreSyncBindingState::DifferentAccount);
    // The app keeps one session; one it did not save starts nothing.
    assert!(matches!(service.enable_sync(other.clone()), Err(CoreSyncServiceError::Unavailable)));
    assert!(matches!(service.complete_authentication(other), Err(CoreSyncServiceError::ServerChanged)));
    let elsewhere = CoreAuthSession { server_url: Some("https://other.example".into()), ..session() };
    assert!(matches!(service.binding_state(elsewhere.clone()), Err(CoreSyncServiceError::ServerChanged)));
    assert!(matches!(service.resume_sync(elsewhere), Err(CoreSyncServiceError::ServerChanged)));
    service.resume_sync(session()).unwrap();
    service.complete_authentication(session()).unwrap();
    assert_eq!(store.sync_owner().unwrap().unwrap().user_id, "user");
}

#[test]
fn a_change_of_state_drops_the_work_that_waited() {
    let (_, _, service, _) = joining("dropped");
    assert!(service.has_pending_work());
    let context = service.current_context().unwrap();
    let before = service.generation();
    assert!(!service.set_runtime_active(true), "it already is");
    assert_eq!(service.generation(), before);
    assert!(service.set_runtime_active(false));
    assert!(!service.has_pending_work());
    assert!(!service.is_current(context.clone()));
    assert!(service.clone().next_job(before).is_none(), "a worker of the old state gets nothing");

    assert!(service.set_runtime_active(true));
    service.request_push(service.current_context().unwrap());
    assert!(service.set_local_persistence_blocked(true));
    assert!(!service.set_local_persistence_blocked(true));
    assert!(!service.has_pending_work());
    assert!(service.set_local_persistence_blocked(false));

    // Signed out, there is nobody to sync for.
    service.account_session_did_change(None);
    assert!(service.current_context().is_none());
    assert!(!service.is_current(context));
}

#[test]
fn an_expiry_waits_for_a_server_that_knows_it() {
    let (_, _, service, _) = joining("expiry-protocol");
    assert_eq!(service.enqueue_expiry(Vec::new()).unwrap(), None);
    assert!(!service.has_supported_push_versions());
}
