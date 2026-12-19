//! Whether a folder is open, synced with the folder (`docs/sync-folders.md`): what a profile takes from the
//! account, what it gives, and what it keeps to itself with a server that does not carry the state.

use std::path::PathBuf;

use super::*;
use crate::sync::uuid;

const SPACE: &str = "SPACE";
const CREATED_AT: &str = "2026-12-19T00:00:00Z";

fn owner() -> CoreSyncOwner {
    CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() }
}

fn temporary(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("openarc-folder-state-{}-{name}", uuid::random()));
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("OpenArc.sqlite")
}

fn event(seq: i64, entity_type: CoreSyncEntityType, id: &str, data: CoreSyncEventData) -> CoreSyncEvent {
    CoreSyncEvent {
        server_seq: seq,
        device_id: None,
        entity_type: entity_type.raw().into(),
        entity_id: id.into(),
        op: "upsert".into(),
        data,
        created_at: CREATED_AT.into(),
    }
}

fn space_event(seq: i64) -> CoreSyncEvent {
    let data = CoreSyncEventSpaceData {
        id: SPACE.into(),
        title: Some("Space".into()),
        system_image_name: Some(DEFAULT_SPACE_ICON.into()),
        rank: Some(0.0),
        is_pinned_section_collapsed: Some(false),
        selected_tab_id: None,
    };
    event(seq, CoreSyncEntityType::Space, SPACE, CoreSyncEventData::Space { data })
}

/// A folder at the root of the Space as the account has it: open, closed, or with no state yet.
fn folder_event(seq: i64, id: &str, rank: f64, is_expanded: Option<bool>) -> CoreSyncEvent {
    let data = CoreSyncEventFolderData {
        id: id.into(),
        space_id: Some(SPACE.into()),
        parent_folder_id: None,
        title: Some(format!("Folder {id}")),
        system_image_name: None,
        rank: Some(rank),
        is_expanded,
    };
    event(seq, CoreSyncEntityType::Folder, id, CoreSyncEventData::Folder { data })
}

/// An account with three folders: `open`, `closed`, and `unknown`, which only an older client wrote. A server
/// that does not carry the state has none for any of them.
fn account(carries_state: bool) -> Vec<CoreSyncEvent> {
    vec![
        space_event(1),
        folder_event(2, "open", 0.0, carries_state.then_some(true)),
        folder_event(3, "closed", 1.0, carries_state.then_some(false)),
        folder_event(4, "unknown", 2.0, None),
    ]
}

/// A profile with nothing of its own, bound and taken through its bootstrap against a server that does or
/// does not carry folder state.
fn bootstrapped(name: &str, offered: bool) -> Arc<CoreSessionStore> {
    let store = CoreSessionStore::new(temporary(name).to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    store.bind_sync_owner(owner()).unwrap();
    store.set_sync_folder_state_offered(owner(), offered).unwrap();
    store.complete_sync_bootstrap(account(offered), 4, owner(), 7, Vec::new(), Vec::new()).unwrap();
    store
}

fn open(snapshot: &CoreSessionSnapshot, id: &str) -> Option<bool> {
    snapshot.pinned_tab_folders.iter().flatten().find(|folder| folder.id == id).map(|folder| folder.is_expanded)
}

fn stored(store: &CoreSessionStore) -> CoreSessionSnapshot {
    store.load_snapshot().unwrap().unwrap()
}

/// Saves the session with `id` opened or closed, as a window does when its person clicks the folder.
fn toggle(store: &CoreSessionStore, id: &str, is_expanded: bool) {
    let mut snapshot = stored(store);
    for folder in snapshot.pinned_tab_folders.iter_mut().flatten().filter(|folder| folder.id == id) {
        folder.is_expanded = is_expanded;
    }
    store
        .write_session_batch(vec![CoreSessionWrite {
            snapshot,
            origin: CoreSessionWriteOrigin::Local { sync_move: None },
            archive_action: None,
            archive_projection_snapshot: None,
        }])
        .unwrap();
}

fn queued(store: &CoreSessionStore) -> Vec<CoreFolderOperation> {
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

/// The folders the queued rows open or close, and nothing else in those rows.
fn queued_states(store: &CoreSessionStore) -> Vec<(String, bool)> {
    queued(store)
        .into_iter()
        .map(|operation| match operation {
            CoreFolderOperation::PatchFolder { id, fields } => {
                assert!(fields.title.is_none() && fields.system_image_name.is_unchanged());
                (id, fields.is_expanded.expect("a patch of the state"))
            }
            other => panic!("a patch of a folder's state, not {other:?}"),
        })
        .collect()
}

fn state(store: &CoreSessionStore) -> Option<String> {
    store.preference(migrations::SYNC_FOLDER_STATE.into()).unwrap()
}

/// The server's answer to the first queued row: each patched folder as the account now has it.
fn acknowledge(store: &CoreSessionStore, seq: i64, folders: &[(&str, f64, Option<bool>)]) -> CoreSessionSnapshot {
    let mutation = store.pending_sync_queue(owner(), 1).unwrap().remove(0);
    let events = folders
        .iter()
        .enumerate()
        .map(|(index, (id, rank, is_expanded))| folder_event(seq + index as i64, id, *rank, *is_expanded))
        .collect();
    store.acknowledge_sync_mutation(mutation.id().to_owned(), mutation.protocol_version(), events, owner()).unwrap()
}

#[test]
fn a_new_device_takes_the_accounts_state_and_folders_without_one_arrive_closed() {
    let store = bootstrapped("takes", true);
    let snapshot = stored(&store);
    assert_eq!(open(&snapshot, "open"), Some(true));
    assert_eq!(open(&snapshot, "closed"), Some(false));
    assert_eq!(open(&snapshot, "unknown"), Some(false), "No state in the account: closed, as before");
    assert_eq!(state(&store).as_deref(), Some("on"));
    assert!(queued(&store).is_empty(), "A device gives the account nothing about folders it was just given");
}

#[test]
fn opening_a_folder_queues_its_state_and_a_pull_before_the_answer_keeps_it() {
    let store = bootstrapped("toggle", true);
    toggle(&store, "closed", true);
    toggle(&store, "open", false);
    assert_eq!(queued_states(&store), [("closed".to_owned(), true), ("open".to_owned(), false)]);

    // Another device renames a third folder meanwhile: the folders toggled here stay as they were left.
    let renamed = folder_event(5, "unknown", 2.0, None);
    let pulled = store.apply_remote_sync_events(vec![renamed], 5, owner(), true).unwrap();
    assert_eq!((open(&pulled, "closed"), open(&pulled, "open")), (Some(true), Some(false)));

    let first = acknowledge(&store, 6, &[("closed", 1.0, Some(true))]);
    assert_eq!((open(&first, "closed"), open(&first, "open")), (Some(true), Some(false)));
    let second = acknowledge(&store, 7, &[("open", 0.0, Some(false))]);
    assert_eq!((open(&second, "closed"), open(&second, "open")), (Some(true), Some(false)));
    assert!(queued(&store).is_empty());

    // Saving the same session again says nothing.
    toggle(&store, "closed", true);
    assert!(queued(&store).is_empty());
}

#[test]
fn another_devices_toggle_opens_and_closes_the_folder_here() {
    let store = bootstrapped("remote", true);
    let closed = store.apply_remote_sync_events(vec![folder_event(5, "open", 0.0, Some(false))], 5, owner(), true);
    assert_eq!(open(&closed.unwrap(), "open"), Some(false));
    let opened = store.apply_remote_sync_events(vec![folder_event(6, "open", 0.0, Some(true))], 6, owner(), true);
    assert_eq!(open(&opened.unwrap(), "open"), Some(true));
    // A folder an older client wrote gets its first state from another device.
    let known = store.apply_remote_sync_events(vec![folder_event(7, "unknown", 2.0, Some(true))], 7, owner(), true);
    assert_eq!(open(&known.unwrap(), "unknown"), Some(true));
    assert!(queued(&store).is_empty(), "Showing the account's state is no change of this device's");
}

#[test]
fn two_devices_toggling_at_once_end_as_the_server_committed_last() {
    // This device opens the folder while another closes it. The server commits the other's last: its event
    // follows this device's own in the log, and the folder ends closed on both.
    let store = bootstrapped("race", true);
    toggle(&store, "closed", true);
    let own = acknowledge(&store, 5, &[("closed", 1.0, Some(true))]);
    assert_eq!(open(&own, "closed"), Some(true));
    let events = vec![folder_event(5, "closed", 1.0, Some(true)), folder_event(6, "closed", 1.0, Some(false))];
    let pulled = store.apply_remote_sync_events(events, 6, owner(), true).unwrap();
    assert_eq!(open(&pulled, "closed"), Some(false));
    assert!(queued(&store).is_empty());

    // Committed in the other order, this device's toggle is the later one: the receipt carries it.
    toggle(&store, "closed", true);
    let other = store.apply_remote_sync_events(vec![folder_event(7, "closed", 1.0, Some(false))], 7, owner(), true);
    assert_eq!(open(&other.unwrap(), "closed"), Some(true), "The queued toggle still shows");
    let own = acknowledge(&store, 8, &[("closed", 1.0, Some(true))]);
    assert_eq!(open(&own, "closed"), Some(true));
}

#[test]
fn a_server_that_does_not_carry_the_state_gets_none_and_each_device_keeps_its_own() {
    let store = bootstrapped("old-server", false);
    assert_eq!(state(&store), None);
    let snapshot = stored(&store);
    // This server says nothing of any folder: they arrive closed.
    assert_eq!((open(&snapshot, "open"), open(&snapshot, "unknown")), (Some(false), Some(false)));
    toggle(&store, "unknown", true);
    assert!(queued(&store).is_empty(), "Opening a folder is the device's own business");
    // A pull leaves the folder as this device has it.
    let pulled = store.apply_remote_sync_events(vec![folder_event(5, "open", 0.0, None)], 5, owner(), true).unwrap();
    assert_eq!((open(&pulled, "open"), open(&pulled, "unknown")), (Some(false), Some(true)));

    // A folder made here goes up without a state, as an older client sends it.
    let mut snapshot = stored(&store);
    snapshot.pinned_tab_folders.get_or_insert_default().push(CoreFolderSnapshot {
        id: "made-here".into(),
        space_id: SPACE.into(),
        parent_folder_id: None,
        title: "Made here".into(),
        system_image_name: None,
        is_expanded: true,
        pinned_sibling_rank: Some(3.0),
    });
    let write = CoreSessionWrite {
        snapshot,
        origin: CoreSessionWriteOrigin::Local { sync_move: None },
        archive_action: None,
        archive_projection_snapshot: None,
    };
    store.write_session_batch(vec![write]).unwrap();
    let operations = queued(&store);
    assert!(!crate::sync::folders::carries_state(&operations));
    assert!(matches!(&operations[..], [CoreFolderOperation::CreateFolder { id, data, .. }]
        if id == "made-here" && data.is_expanded.is_none()));
}

#[test]
fn the_first_sync_with_an_updated_server_gives_the_account_the_state_it_does_not_have() {
    // The device synced with a server from before folder state, and its person opened two of three folders.
    let store = bootstrapped("adoption", false);
    toggle(&store, "open", true);
    toggle(&store, "unknown", true);
    assert!(queued(&store).is_empty());

    // The server is updated. Another device was first: it said `closed` is open, and made a folder.
    store.set_sync_folder_state_offered(owner(), true).unwrap();
    assert_eq!(state(&store).as_deref(), Some("offered"));
    let events = vec![folder_event(5, "closed", 1.0, Some(true)), folder_event(6, "arrived", 3.0, Some(false))];
    let pulled = store.apply_remote_sync_events(events, 6, owner(), true).unwrap();
    assert_eq!(state(&store).as_deref(), Some("on"));

    // The account's states win where it has them; where it has none, the device's go up.
    assert_eq!(open(&pulled, "closed"), Some(true), "The account says open");
    assert_eq!(open(&pulled, "arrived"), Some(false));
    assert_eq!((open(&pulled, "open"), open(&pulled, "unknown")), (Some(true), Some(true)), "The device's own");
    assert_eq!(queued_states(&store), [("open".to_owned(), true), ("unknown".to_owned(), true)]);

    // It happens once: the next pull queues nothing more.
    store.set_sync_folder_state_offered(owner(), true).unwrap();
    store.apply_remote_sync_events(Vec::new(), 6, owner(), true).unwrap();
    assert_eq!(queued_states(&store).len(), 2);
    let acknowledged = acknowledge(&store, 7, &[("open", 0.0, Some(true)), ("unknown", 2.0, Some(true))]);
    assert_eq!((open(&acknowledged, "open"), open(&acknowledged, "unknown")), (Some(true), Some(true)));
    assert!(queued(&store).is_empty());
}

#[test]
fn a_server_rolled_back_stops_the_writing_and_its_return_starts_over() {
    let store = bootstrapped("rollback", true);
    store.set_sync_folder_state_offered(owner(), false).unwrap();
    store.apply_remote_sync_events(Vec::new(), 4, owner(), true).unwrap();
    assert_eq!(state(&store), None);
    toggle(&store, "unknown", true);
    toggle(&store, "open", false);
    assert!(queued(&store).is_empty(), "No row carries a state the server would refuse");
    // Meanwhile the folders stay as this device has them, whatever the account last said.
    let meanwhile = store.apply_remote_sync_events(Vec::new(), 4, owner(), true).unwrap();
    assert_eq!((open(&meanwhile, "open"), open(&meanwhile, "unknown")), (Some(false), Some(true)));

    // The server carries it again: the account's states are back, and the one it lacks goes up.
    store.set_sync_folder_state_offered(owner(), true).unwrap();
    let pulled = store.apply_remote_sync_events(Vec::new(), 4, owner(), true).unwrap();
    assert_eq!(open(&pulled, "open"), Some(true));
    assert_eq!(queued_states(&store), [("unknown".to_owned(), true)]);
}

#[test]
fn forgetting_the_account_forgets_what_its_server_carried() {
    let store = bootstrapped("forget", true);
    store.forget_sync_account().unwrap();
    assert_eq!(state(&store), None);
    assert_eq!(open(&stored(&store), "open"), Some(true), "The folders stay as they were");
}
