//! A device joining an account: its own session meets the account's state at the first stored pull. The
//! account here deleted the Space every fresh profile starts with, as another device's deletion leaves it.

use std::collections::HashSet;
use std::path::PathBuf;

use super::*;
use crate::sync::uuid;

const ACCOUNT_SPACE: &str = "ACCOUNT-SPACE";
const CREATED_AT: &str = "2026-11-28T00:00:00Z";

fn temporary(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("openarc-join-{}-{name}", uuid::random()));
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("OpenArc.sqlite")
}

fn owner() -> CoreSyncOwner {
    CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() }
}

fn space(id: &str, title: &str) -> CoreSpaceSnapshot {
    CoreSpaceSnapshot {
        id: id.into(),
        title: title.into(),
        system_image_name: DEFAULT_SPACE_ICON.into(),
        is_pinned_section_collapsed: false,
        selected_tab_index: None,
        color_name: Some("blue".into()),
        profile_directory: Some("Profile 2".into()),
    }
}

fn tab(id: &str, placement: CoreTabPlacement, space: &str, folder: Option<&str>) -> CoreTabSnapshot {
    CoreTabSnapshot {
        id: Some(id.into()),
        url_string: format!("https://{id}.example/"),
        pinned_url_string: (placement == CoreTabPlacement::SpacePinned).then(|| format!("https://{id}.example/")),
        user_title_override: None,
        placement,
        space_id: Some(space.into()),
        pinned_folder_id: folder.map(str::to_owned),
        pinned_sibling_rank: None,
        last_activity_timestamp: Some(1_800_000_000.0),
        page_title: Some(format!("Page {id}")),
        system_image_name: None,
    }
}

fn folder(id: &str, space: &str, parent: Option<&str>) -> CoreFolderSnapshot {
    CoreFolderSnapshot {
        id: id.into(),
        space_id: space.into(),
        parent_folder_id: parent.map(str::to_owned),
        title: format!("Folder {id}"),
        system_image_name: None,
        is_expanded: true,
        pinned_sibling_rank: None,
    }
}

/// A fresh profile in use: Favorites, pinned tabs at the root and in nested folders, and Today tabs, all in
/// the Space every fresh profile starts with.
fn fresh_profile() -> CoreSessionSnapshot {
    use CoreTabPlacement::{App, SpacePinned, Temporary};
    CoreSessionSnapshot {
        spaces: Some(vec![space(DEFAULT_SPACE_ID, "Space 1")]),
        pinned_tab_folders: Some(vec![
            folder("folder-1", DEFAULT_SPACE_ID, None),
            folder("folder-2", DEFAULT_SPACE_ID, Some("folder-1")),
        ]),
        tabs: vec![
            tab("favorite-1", App, DEFAULT_SPACE_ID, None),
            tab("favorite-2", App, DEFAULT_SPACE_ID, None),
            tab("pinned-1", SpacePinned, DEFAULT_SPACE_ID, Some("folder-1")),
            tab("pinned-2", SpacePinned, DEFAULT_SPACE_ID, Some("folder-2")),
            tab("pinned-3", SpacePinned, DEFAULT_SPACE_ID, None),
            tab("today-1", Temporary, DEFAULT_SPACE_ID, None),
            tab("today-2", Temporary, DEFAULT_SPACE_ID, None),
        ],
        split_groups: None,
    }
}

fn local(snapshot: CoreSessionSnapshot) -> CoreSessionWrite {
    CoreSessionWrite {
        snapshot,
        origin: CoreSessionWriteOrigin::Local { sync_move: None },
        archive_action: None,
        archive_projection_snapshot: None,
    }
}

fn event(seq: i64, entity_type: CoreSyncEntityType, id: &str, data: CoreSyncEventData) -> CoreSyncEvent {
    let op = if matches!(data, CoreSyncEventData::Deleted { .. }) { "delete" } else { "upsert" };
    CoreSyncEvent {
        server_seq: seq,
        device_id: None,
        entity_type: entity_type.raw().into(),
        entity_id: id.into(),
        op: op.into(),
        data,
        created_at: CREATED_AT.into(),
    }
}

fn deletion(seq: i64, entity_type: CoreSyncEntityType, id: &str) -> CoreSyncEvent {
    event(seq, entity_type, id, CoreSyncEventData::Deleted { id: id.into(), auto_archive: None })
}

/// The event the server writes for an accepted full record.
fn upsert(seq: i64, change: &CoreSyncChange) -> CoreSyncEvent {
    let data = if let Some(data) = &change.space_data {
        CoreSyncEventData::Space {
            data: CoreSyncEventSpaceData {
                id: change.entity_id.clone(),
                title: Some(data.title.clone()),
                system_image_name: Some(data.system_image_name.clone()),
                rank: Some(data.rank),
                is_pinned_section_collapsed: Some(data.is_pinned_section_collapsed),
                selected_tab_id: data.selected_tab_id.clone(),
            },
        }
    } else {
        let data = change.tab_data.as_ref().expect("a version 2 row holds Spaces and tabs");
        CoreSyncEventData::Tab {
            data: CoreSyncEventTabData {
                id: change.entity_id.clone(),
                space_id: Some(data.space_id.clone()),
                placement: Some(data.placement),
                rank: Some(data.rank),
                url_string: Some(data.url_string.clone()),
                pinned_url_string: data.pinned_url_string.clone(),
                title: data.title.clone(),
                user_title_override: data.user_title_override.clone(),
                favicon_url_string: data.favicon_url_string.clone(),
                last_activity_at: data.last_activity_at.clone(),
                pinned_folder_id: None,
            },
        }
    };
    event(seq, change.entity_type, &change.entity_id, data)
}

/// The account as its server holds it: the event log, and the tombstones no write gets past.
#[derive(Default)]
struct Account {
    log: Vec<CoreSyncEvent>,
    tombstones: HashSet<String>,
}

impl Account {
    /// An account with one Space and a tab in it, which deleted the fresh profile's Space and its tab.
    fn with_deleted_default_space() -> Self {
        let mut account = Self::default();
        account.accept(&[
            CoreSyncChange::space(
                ACCOUNT_SPACE,
                CoreSyncSpacePayload {
                    title: "Account".into(),
                    system_image_name: "star".into(),
                    // Before any Space of the device, whatever identity a renamed one takes.
                    rank: -1.0,
                    is_pinned_section_collapsed: false,
                    selected_tab_id: None,
                },
            ),
            account_tab("account-tab", ACCOUNT_SPACE),
            CoreSyncChange::space(
                DEFAULT_SPACE_ID,
                CoreSyncSpacePayload {
                    title: "Space 1".into(),
                    system_image_name: DEFAULT_SPACE_ICON.into(),
                    rank: 1.0,
                    is_pinned_section_collapsed: false,
                    selected_tab_id: None,
                },
            ),
            account_tab("old-tab", DEFAULT_SPACE_ID),
        ]);
        account.accept(&[
            CoreSyncChange::deleted(CoreSyncEntityType::Tab, "old-tab"),
            CoreSyncChange::deleted(CoreSyncEntityType::Space, DEFAULT_SPACE_ID),
        ]);
        account
    }

    fn next(&self) -> i64 {
        self.log.len() as i64 + 1
    }

    fn cursor(&self) -> i64 {
        self.log.len() as i64
    }

    fn delete(&mut self, entity_type: CoreSyncEntityType, id: &str) -> CoreSyncEvent {
        let event = deletion(self.next(), entity_type, id);
        self.tombstones.insert(key(entity_type, id));
        self.log.push(event.clone());
        event
    }

    fn tombstone(&self, entity_type: CoreSyncEntityType, id: &str) -> CoreSyncEvent {
        self.log
            .iter()
            .rev()
            .find(|event| event.op == "delete" && event.entity_type == entity_type.raw() && event.entity_id == id)
            .cloned()
            .expect("a tombstone has its event")
    }

    /// A version 2 push, as `Backend/src/sync/store.rs` applies its changes: an upsert of a deleted identity
    /// gets the tombstone back, and a tab in a deleted Space is deleted for good.
    fn accept(&mut self, changes: &[CoreSyncChange]) -> Vec<CoreSyncEvent> {
        let mut answer = Vec::new();
        for change in changes {
            let change_key = key_of(change);
            if change.op == CoreSyncOp::Delete {
                answer.push(if self.tombstones.contains(&change_key) {
                    self.tombstone(change.entity_type, &change.entity_id)
                } else {
                    self.delete(change.entity_type, &change.entity_id)
                });
            } else if self.tombstones.contains(&change_key) {
                answer.push(self.tombstone(change.entity_type, &change.entity_id));
            } else if let Some(tab) = &change.tab_data
                && tab.placement != CoreTabPlacement::App
                && self.tombstones.contains(&key(CoreSyncEntityType::Space, &tab.space_id))
            {
                answer.push(self.delete(CoreSyncEntityType::Tab, &change.entity_id));
            } else {
                let event = upsert(self.next(), change);
                self.log.push(event.clone());
                answer.push(event);
            }
        }
        answer
    }

    /// The newest event of each identity, as a pull from zero leaves them.
    fn events(&self) -> Vec<CoreSyncEvent> {
        let mut seen = HashSet::new();
        let mut events: Vec<CoreSyncEvent> = self
            .log
            .iter()
            .rev()
            .filter(|event| seen.insert((event.entity_type.clone(), event.entity_id.clone())))
            .cloned()
            .collect();
        events.reverse();
        events
    }

    fn deleted_tabs(&self) -> Vec<&str> {
        self.log
            .iter()
            .filter(|event| event.op == "delete" && event.entity_type == "tab" && event.entity_id != "old-tab")
            .map(|event| event.entity_id.as_str())
            .collect()
    }
}

fn account_tab(id: &str, space: &str) -> CoreSyncChange {
    CoreSyncChange::tab(
        id,
        CoreSyncTabPayload {
            space_id: space.into(),
            placement: CoreTabPlacement::Temporary,
            rank: 0.0,
            url_string: format!("https://{id}.example/"),
            pinned_url_string: None,
            title: None,
            user_title_override: None,
            favicon_url_string: None,
            last_activity_at: None,
            pinned_folder_id: None,
        },
    )
}

/// A profile with `session`, bound to the account and not yet synced.
fn bound(name: &str, session: CoreSessionSnapshot) -> Arc<CoreSessionStore> {
    let path = temporary(name);
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    store.write_session_batch(vec![local(session)]).unwrap();
    store.bind_sync_owner(owner()).unwrap();
    store
}

fn legacy_rows(store: &CoreSessionStore) -> Vec<(String, Vec<CoreSyncChange>)> {
    store
        .pending_sync_queue(owner(), 100)
        .unwrap()
        .into_iter()
        .map(|mutation| match mutation {
            CoreQueuedMutation::Legacy { id, changes } => (id, changes),
            other => panic!("a version 2 row, not {other:?}"),
        })
        .collect()
}

/// Sends every queued version 2 row to the account and stores its answers.
fn drain(store: &CoreSessionStore, account: &mut Account) -> CoreSessionSnapshot {
    let mut projected = None;
    for (id, changes) in legacy_rows(store) {
        // The server applies a row's upserts before its deletes.
        let mut ordered: Vec<CoreSyncChange> =
            changes.iter().filter(|change| change.op == CoreSyncOp::Upsert).cloned().collect();
        ordered.extend(changes.iter().filter(|change| change.op == CoreSyncOp::Delete).cloned());
        let events = account.accept(&ordered);
        projected = Some(store.acknowledge_sync_mutation(id, 2, events, owner()).unwrap());
    }
    projected.expect("a queued row")
}

fn ids(snapshot: &CoreSessionSnapshot) -> Vec<&str> {
    snapshot.tabs.iter().filter_map(|tab| tab.id.as_deref()).collect()
}

fn space_ids(snapshot: &CoreSessionSnapshot) -> Vec<&str> {
    snapshot.spaces.iter().flatten().map(|space| space.id.as_str()).collect()
}

const OWN_TABS: [&str; 7] = ["favorite-1", "favorite-2", "pinned-1", "pinned-2", "pinned-3", "today-1", "today-2"];

/// Everything the fresh profile held is in `snapshot`, in the Space `renamed`.
fn assert_kept(snapshot: &CoreSessionSnapshot, renamed: &str) {
    assert_ne!(renamed, DEFAULT_SPACE_ID);
    assert!(!space_ids(snapshot).contains(&DEFAULT_SPACE_ID));
    let own = snapshot.spaces.iter().flatten().find(|space| space.id == renamed).expect("the renamed Space");
    assert_eq!(own.title, "Space 1");
    assert_eq!(own.color_name.as_deref(), Some("blue"), "This device's color follows the Space");
    assert_eq!(own.profile_directory.as_deref(), Some("Profile 2"));
    for id in OWN_TABS {
        let tab = snapshot.tabs.iter().find(|tab| tab.id.as_deref() == Some(id)).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(tab.space_id.as_deref(), Some(renamed), "{id}");
        assert_eq!(tab.page_title.as_deref(), Some(format!("Page {id}").as_str()));
    }
    assert!(ids(snapshot).contains(&"account-tab"));
    let folders = snapshot.pinned_tab_folders.as_deref().unwrap_or_default();
    assert_eq!(folders.iter().map(|folder| folder.id.as_str()).collect::<Vec<_>>(), ["folder-1", "folder-2"]);
    assert!(folders.iter().all(|folder| folder.space_id == renamed));
    assert_eq!(folders[1].parent_folder_id.as_deref(), Some("folder-1"));
    let folder_of = |id: &str| {
        snapshot.tabs.iter().find(|tab| tab.id.as_deref() == Some(id)).and_then(|tab| tab.pinned_folder_id.clone())
    };
    assert_eq!(folder_of("pinned-1").as_deref(), Some("folder-1"));
    assert_eq!(folder_of("pinned-2").as_deref(), Some("folder-2"));
    assert_eq!(folder_of("pinned-3"), None);
}

/// The first pull of a joining device at version 2, and the Space its own content went to.
fn join(store: &CoreSessionStore, account: &Account, semantic: bool) -> (CoreSessionSnapshot, String) {
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), semantic).unwrap();
    let renames = store.take_sync_space_renames();
    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].from, DEFAULT_SPACE_ID);
    assert!(store.take_sync_space_renames().is_empty(), "The renames are handed over once");
    (projected, renames[0].to.clone())
}

#[test]
fn a_join_keeps_the_default_space_the_account_deleted() {
    let store = bound("deleted", fresh_profile());
    let mut account = Account::with_deleted_default_space();
    let (projected, renamed) = join(&store, &account, false);
    assert_kept(&projected, &renamed);
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE, renamed.as_str()]);
    assert!(session_rows::is_stored_unchanged(&store.load_snapshot().unwrap().unwrap(), &projected));

    // Nothing queued names the deleted identity: the server would delete every tab sent into it.
    let rows = legacy_rows(&store);
    assert_eq!(rows.len(), 1);
    let changes = &rows[0].1;
    assert_eq!(changes.len(), 8);
    assert!(changes.iter().all(|change| change.op == CoreSyncOp::Upsert));
    assert!(
        changes.iter().any(|change| change.entity_type == CoreSyncEntityType::Space && change.entity_id == renamed)
    );
    assert!(changes.iter().all(|change| change.entity_id != DEFAULT_SPACE_ID));
    assert!(changes.iter().filter_map(|change| change.tab_data.as_ref()).all(|tab| tab.space_id == renamed));

    let acknowledged = drain(&store, &mut account);
    assert_kept(&acknowledged, &renamed);
    assert!(account.deleted_tabs().is_empty(), "The account deleted none of this device's tabs");
    assert!(store.pending_sync_queue(owner(), 100).unwrap().is_empty());

    // The next pull brings this device's own events back and changes nothing.
    let pulled = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert_kept(&pulled, &renamed);
    assert!(store.take_sync_space_renames().is_empty());
    assert!(store.pending_sync_queue(owner(), 100).unwrap().is_empty());
}

#[test]
fn an_unmarked_profile_loses_the_space_as_before() {
    // What the join prevents, on a profile bound before the join was marked: the tombstone hides the Space
    // with its tabs and folders, and the server deletes the tabs sent into it.
    let store = bound("unmarked", fresh_profile());
    store.set_preference(migrations::SYNC_JOIN_PENDING.into(), None).unwrap();
    let mut account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(ids(&projected), ["favorite-1", "favorite-2", "account-tab"]);
    assert!(projected.pinned_tab_folders.unwrap_or_default().is_empty());
    drain(&store, &mut account);
    assert_eq!(account.deleted_tabs(), ["pinned-1", "pinned-2", "pinned-3", "today-1", "today-2"]);
}

#[test]
fn a_second_join_of_the_same_device_duplicates_nothing() {
    let store = bound("second", fresh_profile());
    let mut account = Account::with_deleted_default_space();
    let (_, renamed) = join(&store, &account, true);
    let queued: Vec<String> = legacy_rows(&store).into_iter().map(|row| row.0).collect();

    // The same pull again before anything went up, as after a lost answer.
    let again = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), true).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_kept(&again, &renamed);
    assert_eq!(legacy_rows(&store).into_iter().map(|row| row.0).collect::<Vec<_>>(), queued);

    // Signing in again on a bound profile is no join.
    store.bind_sync_owner(owner()).unwrap();
    assert_eq!(store.keep_sync_join_restore_point(owner(), 1_800_000_000.0), Ok(false));
    drain(&store, &mut account);
    let pulled = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), true).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_kept(&pulled, &renamed);
    assert_eq!(space_ids(&pulled).len(), 2);
    assert_eq!(ids(&pulled).len(), OWN_TABS.len() + 1);
    assert!(store.pending_sync_queue(owner(), 100).unwrap().is_empty());
}

#[test]
fn an_empty_default_space_is_dropped_and_its_favorites_move_to_a_space_that_exists() {
    use CoreTabPlacement::App;
    let mut session = fresh_profile();
    session.pinned_tab_folders = None;
    session.tabs.retain(|tab| tab.placement == App);
    let store = bound("empty", session);
    let mut account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty(), "No Space was renamed");
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(ids(&projected), ["favorite-1", "favorite-2", "account-tab"]);
    assert!(projected.tabs.iter().all(|tab| tab.space_id.as_deref() == Some(ACCOUNT_SPACE)));
    let rows = legacy_rows(&store);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.len(), 2);
    assert!(rows[0].1.iter().filter_map(|change| change.tab_data.as_ref()).all(|tab| tab.space_id == ACCOUNT_SPACE));
    let acknowledged = drain(&store, &mut account);
    assert_eq!(ids(&acknowledged), ["favorite-1", "favorite-2", "account-tab"]);
    assert!(account.deleted_tabs().is_empty());
}

#[test]
fn a_default_space_with_nothing_in_it_is_dropped_as_before() {
    let mut session = fresh_profile();
    session.pinned_tab_folders = None;
    session.tabs.clear();
    let store = bound("nothing", session);
    let queued: Vec<String> = legacy_rows(&store).into_iter().map(|row| row.0).collect();
    let account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(legacy_rows(&store).into_iter().map(|row| row.0).collect::<Vec<_>>(), queued, "The queue is untouched");
}

#[test]
fn a_live_default_space_takes_the_local_content_as_before() {
    let store = bound("live", fresh_profile());
    let queued: Vec<String> = legacy_rows(&store).into_iter().map(|row| row.0).collect();
    let mut account = Account::default();
    account.accept(&[
        CoreSyncChange::space(
            DEFAULT_SPACE_ID,
            CoreSyncSpacePayload {
                title: "Shared".into(),
                system_image_name: "star".into(),
                rank: 0.0,
                is_pinned_section_collapsed: false,
                selected_tab_id: None,
            },
        ),
        account_tab("account-tab", DEFAULT_SPACE_ID),
    ]);
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_eq!(space_ids(&projected), [DEFAULT_SPACE_ID]);
    assert_eq!(ids(&projected).len(), OWN_TABS.len() + 1);
    assert_eq!(projected.pinned_tab_folders.as_deref().unwrap_or_default().len(), 2);
    assert_eq!(legacy_rows(&store).into_iter().map(|row| row.0).collect::<Vec<_>>(), queued, "The queue is untouched");
    let acknowledged = drain(&store, &mut account);
    assert_eq!(space_ids(&acknowledged), [DEFAULT_SPACE_ID]);
    assert_eq!(ids(&acknowledged).len(), OWN_TABS.len() + 1);
    assert!(account.deleted_tabs().is_empty());
}

#[test]
fn tabs_without_a_space_row_join_under_a_new_space() {
    // The oldest sessions have ordinary tabs and no Space row: they belong to the default Space.
    let mut session = fresh_profile();
    session.spaces = None;
    session.pinned_tab_folders = None;
    for tab in &mut session.tabs {
        tab.space_id = None;
        tab.pinned_folder_id = None;
    }
    let store = bound("rowless", session);
    let mut account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    let renames = store.take_sync_space_renames();
    assert_eq!(renames.len(), 1);
    let renamed = renames[0].to.as_str();
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE, renamed]);
    for id in ["pinned-1", "pinned-2", "pinned-3", "today-1", "today-2"] {
        let tab = projected.tabs.iter().find(|tab| tab.id.as_deref() == Some(id)).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(tab.space_id.as_deref(), Some(renamed));
    }
    drain(&store, &mut account);
    assert!(account.deleted_tabs().is_empty());
}

#[test]
fn deletions_noted_before_the_join_do_not_hide_the_account() {
    // The person closes a tab between signing in and the first pull. A renamed session starts its queue
    // over: the closed tab goes nowhere, and no deletion of this device's own is left to hide account state.
    let store = bound("deletions", fresh_profile());
    let mut session = fresh_profile();
    session.tabs.retain(|tab| tab.id.as_deref() != Some("today-2"));
    store.write_session_batch(vec![local(session)]).unwrap();
    assert_eq!(legacy_rows(&store).len(), 2);
    let mut account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    let renamed = store.take_sync_space_renames()[0].to.clone();
    assert!(!ids(&projected).contains(&"today-2"));
    assert_eq!(ids(&projected).len(), OWN_TABS.len());
    let rows = legacy_rows(&store);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.iter().all(|change| change.op == CoreSyncOp::Upsert && change.entity_id != "today-2"));
    let acknowledged = drain(&store, &mut account);
    assert!(ids(&acknowledged).contains(&"today-1"));
    assert!(space_ids(&acknowledged).contains(&renamed.as_str()));
    assert!(account.deleted_tabs().is_empty());
}

#[test]
fn a_default_space_deleted_before_the_first_pull_leaves_the_accounts_alone() {
    // Between signing in and the first pull the person makes another Space and deletes the first one. That
    // deletion names the identity the account's own first Space has: sent, it would delete that Space with
    // every tab in it on every device.
    use CoreTabPlacement::Temporary;
    let store = bound("own-deletion", fresh_profile());
    let session = CoreSessionSnapshot {
        spaces: Some(vec![space("OWN-SPACE", "Mine")]),
        pinned_tab_folders: None,
        tabs: vec![tab("mine", Temporary, "OWN-SPACE", None)],
        split_groups: None,
    };
    store.write_session_batch(vec![local(session)]).unwrap();
    assert!(
        legacy_rows(&store)
            .iter()
            .flat_map(|row| &row.1)
            .any(|change| { change.op == CoreSyncOp::Delete && change.entity_type == CoreSyncEntityType::Space })
    );
    let mut account = Account::default();
    account.accept(&[
        CoreSyncChange::space(
            DEFAULT_SPACE_ID,
            CoreSyncSpacePayload {
                title: "Shared".into(),
                system_image_name: "star".into(),
                rank: -1.0,
                is_pinned_section_collapsed: false,
                selected_tab_id: None,
            },
        ),
        account_tab("account-tab", DEFAULT_SPACE_ID),
    ]);
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_eq!(space_ids(&projected), [DEFAULT_SPACE_ID, "OWN-SPACE"]);
    assert_eq!(ids(&projected), ["account-tab", "mine"]);
    let rows = legacy_rows(&store);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.iter().map(|change| change.entity_id.as_str()).collect::<Vec<_>>(), ["OWN-SPACE", "mine"]);
    assert!(rows[0].1.iter().all(|change| change.op == CoreSyncOp::Upsert));
    let acknowledged = drain(&store, &mut account);
    assert_eq!(ids(&acknowledged), ["account-tab", "mine"]);
    assert!(account.tombstones.is_empty(), "The account lost nothing");
}

#[test]
fn a_session_emptied_before_the_first_pull_sends_nothing() {
    let store = bound("emptied", fresh_profile());
    store.write_session_batch(vec![local(CoreSessionSnapshot::default())]).unwrap();
    assert!(store.load_snapshot().unwrap().is_none());
    let account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(ids(&projected), ["account-tab"]);
    assert!(store.pending_sync_queue(owner(), 100).unwrap().is_empty());
}

#[test]
fn a_profile_that_stored_account_state_already_does_not_join_again() {
    // An older version of the app took a marked profile through its first pull and left the mark.
    let store = bound("downgraded", fresh_profile());
    store.save_sync_cursor(3, owner()).unwrap();
    let account = Account::with_deleted_default_space();
    let projected = store.apply_remote_sync_events(account.events(), account.cursor(), owner(), false).unwrap();
    assert!(store.take_sync_space_renames().is_empty());
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(store.preference(migrations::SYNC_JOIN_PENDING.into()).unwrap(), None);
}

#[test]
fn the_join_keeps_a_restore_point_of_the_session_as_it_was() {
    let store = bound("restore", fresh_profile());
    let account = Account::with_deleted_default_space();
    assert_eq!(store.keep_sync_join_restore_point(owner(), 1_800_000_000.0), Ok(true));
    assert_eq!(store.keep_sync_join_restore_point(owner(), 1_800_000_060.0), Ok(false), "One for a retried pull");
    join(&store, &account, false);
    assert_eq!(store.keep_sync_join_restore_point(owner(), 1_800_000_120.0), Ok(false), "None once joined");

    let points = snapshots::CoreSessionSnapshots::new(store.path.clone()).snapshots();
    assert_eq!(points.len(), 1);
    let kept = CoreSessionStore::new(points[0].clone(), "Space 1".into()).unwrap().load_snapshot().unwrap().unwrap();
    assert_eq!(space_ids(&kept), [DEFAULT_SPACE_ID]);
    assert_eq!(ids(&kept), OWN_TABS);
    assert_eq!(kept.pinned_tab_folders.unwrap_or_default().len(), 2);

    // A profile with nothing of its own keeps none.
    let empty =
        CoreSessionStore::new(temporary("restore-empty").to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    empty.bind_sync_owner(owner()).unwrap();
    assert_eq!(empty.keep_sync_join_restore_point(owner(), 1_800_000_000.0), Ok(false));
}

fn folder_rows(store: &CoreSessionStore) -> Vec<CoreFolderOperation> {
    store
        .pending_sync_queue(owner(), 100)
        .unwrap()
        .into_iter()
        .flat_map(|mutation| match mutation {
            CoreQueuedMutation::Folders { operations, .. } => operations,
            other => panic!("a version 4 row, not {other:?}"),
        })
        .collect()
}

/// The joined profile's upgrade from version 2 to `version`: the bootstrap adopts its folders.
fn bootstraps_with_its_folders(name: &str, semantic: bool, version: i64) {
    let store = bound(name, fresh_profile());
    let mut account = Account::with_deleted_default_space();
    let (_, renamed) = join(&store, &account, semantic);
    drain(&store, &mut account);
    let projected = store
        .complete_sync_bootstrap(account.events(), account.cursor(), owner(), version, Vec::new(), Vec::new())
        .unwrap();
    assert_eq!(store.sync_pull_protocol_version(owner()).unwrap(), version);
    assert!(store.take_sync_space_renames().is_empty());
    assert_kept(&projected, &renamed);
    let operations = folder_rows(&store);
    let created: Vec<(&str, &str)> = operations
        .iter()
        .filter_map(|operation| match operation {
            CoreFolderOperation::CreateFolder { id, data, .. } => Some((id.as_str(), data.space_id.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(created, [("folder-1", renamed.as_str()), ("folder-2", renamed.as_str())]);
    let moved: Vec<&str> = operations
        .iter()
        .filter_map(|operation| match operation {
            CoreFolderOperation::Move { items, .. } => Some(items),
            _ => None,
        })
        .flatten()
        .map(|item| item.entity_id.as_str())
        .collect();
    assert_eq!(moved, ["pinned-1", "pinned-2"]);
}

#[test]
fn a_folder_the_account_brings_arrives_closed_and_the_devices_own_keep_their_state() {
    let store = bound("folder-arrives-closed", fresh_profile());
    let mut account = Account::with_deleted_default_space();
    join(&store, &account, true);
    drain(&store, &mut account);
    store.complete_sync_bootstrap(account.events(), account.cursor(), owner(), 7, Vec::new(), Vec::new()).unwrap();
    let cursor = account.cursor() + 1;
    let arrived = event(
        cursor,
        CoreSyncEntityType::Folder,
        "account-folder",
        CoreSyncEventData::Folder {
            data: CoreSyncEventFolderData {
                id: "account-folder".into(),
                space_id: Some(ACCOUNT_SPACE.into()),
                parent_folder_id: None,
                title: Some("Reading".into()),
                system_image_name: None,
                rank: Some(0.),
                is_expanded: None,
            },
        },
    );
    let projected = store.apply_remote_sync_events(vec![arrived], cursor, owner(), true).unwrap();
    let folders = projected.pinned_tab_folders.unwrap_or_default();
    let open = |id: &str| folders.iter().find(|folder| folder.id == id).map(|folder| folder.is_expanded);
    assert_eq!(open("account-folder"), Some(false), "A folder from the account arrives closed");
    assert_eq!(open("folder-1"), Some(true), "The device's own folder stays as it was");
}

#[test]
fn a_joining_devices_own_folders_go_up_with_their_state() {
    // The server carries whether a folder is open (`docs/sync-folders.md`). The device closed one of its two.
    let mut session = fresh_profile();
    session.pinned_tab_folders.as_mut().unwrap()[1].is_expanded = false;
    let store = bound("folder-state", session);
    let mut account = Account::with_deleted_default_space();
    let state = || store.preference(migrations::SYNC_FOLDER_STATE.into()).unwrap();
    store.set_sync_folder_state_offered(owner(), true).unwrap();
    join(&store, &account, true);
    assert_eq!(state().as_deref(), Some("offered"), "Version 2 and 3 rows carry no folders");
    assert!(legacy_rows(&store).iter().all(|row| row.1.iter().all(|change| change.folder_data.is_none())));
    drain(&store, &mut account);

    // The account has a folder an older client made, with no state.
    let mut events = account.events();
    let cursor = account.cursor() + 1;
    events.push(event(
        cursor,
        CoreSyncEntityType::Folder,
        "account-folder",
        CoreSyncEventData::Folder {
            data: CoreSyncEventFolderData {
                id: "account-folder".into(),
                space_id: Some(ACCOUNT_SPACE.into()),
                parent_folder_id: None,
                title: Some("Reading".into()),
                system_image_name: None,
                rank: Some(0.),
                is_expanded: None,
            },
        },
    ));
    let projected = store.complete_sync_bootstrap(events, cursor, owner(), 7, Vec::new(), Vec::new()).unwrap();
    assert_eq!(state().as_deref(), Some("on"));
    let operations = folder_rows(&store);
    let created: Vec<(&str, Option<bool>)> = operations
        .iter()
        .filter_map(|operation| match operation {
            CoreFolderOperation::CreateFolder { id, data, .. } => Some((id.as_str(), data.is_expanded)),
            _ => None,
        })
        .collect();
    assert_eq!(created, [("folder-1", Some(true)), ("folder-2", Some(false))]);
    assert!(
        !operations.iter().any(|operation| matches!(operation, CoreFolderOperation::PatchFolder { .. })),
        "The device says nothing of a folder it was just given"
    );
    let folders = projected.pinned_tab_folders.unwrap_or_default();
    let open = |id: &str| folders.iter().find(|folder| folder.id == id).map(|folder| folder.is_expanded);
    assert_eq!((open("folder-1"), open("folder-2")), (Some(true), Some(false)));
    assert_eq!(open("account-folder"), Some(false), "No state in the account: it arrives closed");
}

#[test]
fn a_joined_profile_bootstraps_version_4_with_its_folders() {
    bootstraps_with_its_folders("bootstrap-4", false, 4);
}

#[test]
fn a_joined_profile_bootstraps_version_7_with_its_folders() {
    bootstraps_with_its_folders("bootstrap-7", true, 7);
}

#[test]
fn edits_after_the_join_name_the_new_space_in_every_protocol_version() {
    use CoreTabPlacement::Temporary;
    for (name, semantic) in [("edit-2", false), ("edit-3", true)] {
        let store = bound(name, fresh_profile());
        let mut account = Account::with_deleted_default_space();
        let (_, renamed) = join(&store, &account, semantic);
        drain(&store, &mut account);
        let mut edited = store.load_snapshot().unwrap().unwrap();
        edited.tabs.push(tab("today-3", Temporary, &renamed, None));
        store.write_session_batch(vec![local(edited)]).unwrap();
        let queue = store.pending_sync_queue(owner(), 100).unwrap();
        assert_eq!(queue.len(), 1);
        match &queue[0] {
            CoreQueuedMutation::Legacy { changes, .. } => {
                assert!(!semantic);
                let created = changes.iter().find(|change| change.entity_id == "today-3").expect("the new tab");
                assert_eq!(created.tab_data.as_ref().unwrap().space_id, renamed);
                assert!(changes.iter().all(|change| change.op == CoreSyncOp::Upsert));
            }
            CoreQueuedMutation::Semantic { operations, .. } => {
                assert!(semantic);
                let created = operations.iter().find_map(|operation| match operation {
                    CoreSemanticOperation::CreateTab { id, data, .. } if id == "today-3" => Some(data),
                    _ => None,
                });
                assert_eq!(created.expect("the new tab").space_id, renamed);
                assert!(!operations.iter().any(|operation| matches!(
                    operation,
                    CoreSemanticOperation::DeleteTab { .. } | CoreSemanticOperation::DeleteSpace { .. }
                )));
            }
            other => panic!("unexpected row {other:?}"),
        }
        assert_eq!(ids(&store.load_snapshot().unwrap().unwrap()).len(), OWN_TABS.len() + 2);
    }
}

#[test]
fn an_empty_profile_joins_at_its_bootstrap() {
    // With nothing queued the first stored state is the bootstrap's, which ends the wait for the join.
    let path = temporary("empty-bootstrap");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    store.bind_sync_owner(owner()).unwrap();
    assert_eq!(store.preference(migrations::SYNC_JOIN_PENDING.into()).unwrap().as_deref(), Some("1"));
    let account = Account::with_deleted_default_space();
    let projected =
        store.complete_sync_bootstrap(account.events(), account.cursor(), owner(), 7, Vec::new(), Vec::new()).unwrap();
    assert_eq!(space_ids(&projected), [ACCOUNT_SPACE]);
    assert_eq!(store.preference(migrations::SYNC_JOIN_PENDING.into()).unwrap(), None);
    assert!(store.take_sync_space_renames().is_empty());
}

#[test]
fn forgetting_the_account_ends_the_wait_and_a_new_binding_starts_it() {
    let store = bound("forget", fresh_profile());
    store.forget_sync_account().unwrap();
    assert_eq!(store.preference(migrations::SYNC_JOIN_PENDING.into()).unwrap(), None);
    store.allow_sync_sign_in().unwrap();
    store.bind_sync_owner(owner()).unwrap();
    assert_eq!(store.preference(migrations::SYNC_JOIN_PENDING.into()).unwrap().as_deref(), Some("1"));
}
