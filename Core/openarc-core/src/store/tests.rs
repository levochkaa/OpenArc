//! The store against the schema GRDB's migrator leaves (`tests/fixtures/session-schema.txt`, written by
//! the app's migrator), and its basic round trips. `OPENARC_SCHEMA_STEPS` can name a folder of databases
//! the app's migrator left after each migration; each must upgrade here to the same schema.

use std::path::PathBuf;

use rusqlite::Connection;

use super::*;
use crate::sync::uuid;

const SCHEMA: &str = include_str!("../../tests/fixtures/session-schema.txt");

fn schema(connection: &Connection) -> String {
    let mut statement = connection
        .prepare(
            "SELECT type, name, tbl_name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_autoindex%' ORDER BY type, name",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok(format!(
                "{} {} {}\n{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?.unwrap_or_default()
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join("\n\n")
}

fn temporary(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("openarc-store-{}-{name}", uuid::random()));
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("OpenArc.sqlite")
}

#[test]
fn new_databases_have_the_apps_schema() {
    let path = temporary("schema");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    assert_eq!(schema(&store.connection()), SCHEMA);
    let applied: Vec<String> = {
        let connection = store.connection();
        let mut statement = connection.prepare("SELECT identifier FROM grdb_migrations").unwrap();
        statement.query_map([], |row| row.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    };
    let mut expected: Vec<String> = migration_identifiers().map(str::to_owned).collect();
    expected.sort();
    let mut applied = applied;
    applied.sort();
    assert_eq!(applied, expected);
}

#[test]
fn databases_of_every_earlier_schema_upgrade() {
    let Ok(folder) = std::env::var("OPENARC_SCHEMA_STEPS") else { return };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "sqlite"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    for path in paths {
        let copy = temporary("upgrade");
        std::fs::copy(&path, &copy).unwrap();
        let store = CoreSessionStore::new(copy.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
        assert_eq!(schema(&store.connection()), SCHEMA, "{}", path.display());
    }
}

fn tab(id: &str, url: &str) -> CoreTabSnapshot {
    CoreTabSnapshot {
        id: Some(id.into()),
        url_string: url.into(),
        pinned_url_string: None,
        user_title_override: None,
        placement: CoreTabPlacement::Temporary,
        space_id: Some("s".into()),
        pinned_folder_id: None,
        pinned_sibling_rank: None,
        last_activity_timestamp: Some(1_800_000_000.5),
        page_title: Some("Page".into()),
        system_image_name: None,
    }
}

fn session() -> CoreSessionSnapshot {
    CoreSessionSnapshot {
        spaces: Some(vec![CoreSpaceSnapshot {
            id: "s".into(),
            title: "Work".into(),
            system_image_name: "folder".into(),
            is_pinned_section_collapsed: false,
            selected_tab_index: Some(1),
            color_name: Some("blue".into()),
            profile_directory: None,
        }]),
        pinned_tab_folders: None,
        tabs: vec![tab("a", "https://a.example/"), tab("b", "https://b.example/")],
        split_groups: Some(vec![CoreTabSplitGroup {
            id: "g".into(),
            tab_ids: vec!["a".into(), "b".into()],
            orientation: CoreTabSplitOrientation::Vertical,
            fractions: Some(vec![0.25, 0.75]),
            focused_tab_id: Some("b".into()),
            title: None,
            system_image_name: None,
        }]),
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

#[test]
fn sessions_round_trip_with_split_groups_and_local_fields() {
    let path = temporary("session");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    assert!(store.load_snapshot().unwrap().is_none());
    store.write_session_batch(vec![local(session())]).unwrap();
    let stored = store.load_snapshot().unwrap().unwrap();
    assert!(session_rows::is_stored_unchanged(&stored, &session()));
    // A session without split state keeps the stored groups.
    store.write_session_batch(vec![local(CoreSessionSnapshot { split_groups: None, ..session() })]).unwrap();
    assert_eq!(store.load_snapshot().unwrap().unwrap().split_groups.unwrap().len(), 1);
    // A group needs two members still present.
    let mut one_tab = session();
    one_tab.tabs.truncate(1);
    one_tab.split_groups = None;
    store.write_session_batch(vec![local(one_tab)]).unwrap();
    assert!(store.load_snapshot().unwrap().unwrap().split_groups.is_none());
}

#[test]
fn binding_an_account_queues_the_session_and_acknowledgements_drain_it() {
    let path = temporary("sync");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    store.write_session_batch(vec![local(session())]).unwrap();
    let owner = CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() };
    store.require_sync_sign_in().unwrap();
    assert_eq!(store.bind_sync_owner(owner.clone()), Err(CoreStoreError::AuthenticationRequired));
    store.complete_sync_authentication(owner.clone()).unwrap();
    store.bind_sync_owner(owner.clone()).unwrap();
    let queue = store.pending_sync_queue(owner.clone(), 100).unwrap();
    assert_eq!(queue.len(), 1);
    let CoreQueuedMutation::Legacy { id, changes } = &queue[0] else { panic!("a v2 row") };
    assert_eq!(changes.len(), 3);
    let foreign = CoreSyncOwner { user_id: "other".into(), ..owner.clone() };
    assert_eq!(store.pending_sync_queue(foreign, 100).err(), Some(CoreStoreError::OwnerMismatch));
    let events: Vec<CoreSyncEvent> = changes
        .iter()
        .enumerate()
        .map(|(index, change)| {
            let data = codec::change_json(change).write(Format::DEFAULT).unwrap();
            let mut value: serde_json::Value = serde_json::from_slice(&data).unwrap();
            let mut payload = value["data"].take();
            payload["id"] = change.entity_id.clone().into();
            codec::event(&serde_json::json!({
                "serverSeq": index + 1, "entityType": change.entity_type.raw(), "entityID": change.entity_id,
                "op": "upsert", "data": payload, "createdAt": "2026-11-28T00:00:00Z",
            }))
            .unwrap()
        })
        .collect();
    let projected = store.acknowledge_sync_mutation(id.clone(), 2, events, owner.clone()).unwrap();
    assert!(store.pending_sync_queue(owner.clone(), 100).unwrap().is_empty());
    assert_eq!(projected.tabs.len(), 2);
    assert_eq!(store.sync_cursor(owner.clone()).unwrap(), 0);
    assert_eq!(store.sync_pull_protocol_version(owner).unwrap(), 2);
}

/// `OPENARC_STORE_PROFILE` names a copy of a real profile database: every stored record must read, every
/// archive entry must give the digest its receipt holds, and saving the stored session again must queue
/// nothing.
#[test]
fn a_real_profile_reads_and_saves_unchanged() {
    let Ok(source) = std::env::var("OPENARC_STORE_PROFILE") else { return };
    let path = temporary("profile");
    std::fs::copy(&source, &path).unwrap();
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let snapshot = store.load_snapshot().unwrap().expect("a stored session");
    let owner = store.sync_owner().unwrap();
    let mut archived = 0;
    let mut cursor = None;
    loop {
        let page = store.load_archive_page(String::new(), cursor, 100).unwrap();
        for entry in &page.entries {
            let stored: Vec<u8> = store
                .connection()
                .query_row("SELECT entry_digest FROM browser_tab_archive_receipts WHERE id = ?", [&entry.id], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(archive_rows::fingerprint(entry).unwrap(), stored, "{}", entry.id);
        }
        archived += page.entries.len();
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    store.load_mobile_tabs().unwrap();
    store.load_sync_boost_state().unwrap();
    store.load_sync_mobile_tab_state().unwrap();
    store.load_notes().unwrap();
    let queued = match &owner {
        Some(owner) => {
            let queue = store.pending_sync_queue(owner.clone(), 10_000).unwrap();
            store.sync_cursor(owner.clone()).unwrap();
            queue.len()
        }
        None => 0,
    };
    store.write_session_batch(vec![local(snapshot.clone())]).unwrap();
    assert!(session_rows::is_stored_unchanged(&store.load_snapshot().unwrap().unwrap(), &snapshot));
    if let Some(owner) = owner {
        assert_eq!(store.pending_sync_queue(owner, 10_000).unwrap().len(), queued);
    }
    eprintln!(
        "profile: {} tabs, {} Spaces, {archived} archive entries with matching digests, {queued} queued rows",
        snapshot.tabs.len(),
        snapshot.spaces.map_or(0, |spaces| spaces.len()),
    );
}

#[test]
fn a_small_windows_page_goes_to_the_archive_without_a_tab() {
    use crate::sync::archive::small_window_archive_entry;
    let path = temporary("small-window-archive");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    store.write_session_batch(vec![local(session())]).unwrap();
    // Blank and internal pages have nothing to bring back.
    for url in ["", "about:blank", "openarc://settings", "chrome://history"] {
        assert!(small_window_archive_entry("e".into(), "t".into(), url.into(), None, None, 1.0).is_none(), "{url}");
    }
    let entry = small_window_archive_entry(
        "entry".into(),
        "page".into(),
        "https://example.com/a".into(),
        Some("  Example  ".into()),
        Some("space".into()),
        1_700_000_000.0,
    )
    .unwrap();
    assert_eq!(entry.title.as_deref(), Some("Example"));
    assert_eq!(entry.tab.placement, CoreTabPlacement::Temporary);
    store.archive_page(entry.clone()).unwrap();
    let page = store.load_archive_page(String::new(), None, 10).unwrap();
    assert!(page.entries.iter().any(|stored| stored.id == "entry" && stored.tab.url_string == "https://example.com/a"));
    // The session keeps its tabs, and the same entry twice is refused.
    assert!(session_rows::is_stored_unchanged(&store.load_snapshot().unwrap().unwrap(), &session()));
    assert!(store.archive_page(entry).is_err());
}
