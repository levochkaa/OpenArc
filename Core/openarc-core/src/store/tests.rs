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
fn a_projection_preserves_only_intact_split_groups_and_local_fields() {
    let stored = session();
    let projection = CoreSessionSnapshot { split_groups: None, ..session() };
    assert!(session_rows::is_stored_unchanged(&stored, &projection));
    let mut changed = projection.clone();
    changed.tabs[0].page_title = None;
    assert!(!session_rows::is_stored_unchanged(&stored, &changed));
    let mut changed = projection.clone();
    changed.spaces.as_mut().unwrap()[0].profile_directory = Some("Work".into());
    assert!(!session_rows::is_stored_unchanged(&stored, &changed));
    for members in [vec!["a"], vec!["a", "a"], vec!["a", "missing"], vec!["a", "b", "a"]] {
        let mut broken = session();
        broken.split_groups.as_mut().unwrap()[0].tab_ids = members.into_iter().map(String::from).collect();
        assert!(!session_rows::is_stored_unchanged(&broken, &projection));
    }
    let mut many = session();
    many.tabs.extend([tab("c", "https://c.example/"), tab("d", "https://d.example/")]);
    let groups = many.split_groups.as_mut().unwrap();
    groups[0].id = "é".into();
    let mut second = groups[0].clone();
    second.id = "e\u{301}".into();
    second.tab_ids = vec!["c".into(), "d".into()];
    second.focused_tab_id = None;
    groups.push(second);
    let projection = CoreSessionSnapshot { split_groups: None, ..many.clone() };
    assert!(!session_rows::is_stored_unchanged(&many, &projection));
    many.split_groups.as_mut().unwrap()[1].id = "second".into();
    assert!(session_rows::is_stored_unchanged(&many, &projection));
    many.split_groups.as_mut().unwrap()[1].tab_ids[0] = "b".into();
    assert!(!session_rows::is_stored_unchanged(&many, &projection));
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
    assert_eq!(entry.closed_by, Some(CoreTabArchiveCloseKind::Manual));
    assert!(entry.group.is_none());
    assert_eq!(entry.tab.placement, CoreTabPlacement::Temporary);
    store.archive_page(entry.clone()).unwrap();
    let page = store.load_archive_page(String::new(), None, 10).unwrap();
    assert!(page.entries.iter().any(|stored| stored.id == "entry" && stored.tab.url_string == "https://example.com/a"));
    // The session keeps its tabs, and the same entry twice is refused.
    assert!(session_rows::is_stored_unchanged(&store.load_snapshot().unwrap().unwrap(), &session()));
    assert!(store.archive_page(entry).is_err());
}

fn folder(id: &str, parent: Option<&str>, rank: f64) -> CoreFolderSnapshot {
    CoreFolderSnapshot {
        id: id.into(),
        space_id: "s".into(),
        parent_folder_id: parent.map(Into::into),
        title: format!("Folder {id}"),
        system_image_name: None,
        is_expanded: true,
        pinned_sibling_rank: Some(rank),
    }
}

fn pinned(id: &str, folder: &str, rank: f64) -> CoreTabSnapshot {
    CoreTabSnapshot {
        placement: CoreTabPlacement::SpacePinned,
        pinned_folder_id: Some(folder.into()),
        pinned_sibling_rank: Some(rank),
        pinned_url_string: Some(format!("https://{id}.example/")),
        ..tab(id, &format!("https://{id}.example/"))
    }
}

#[test]
fn archived_splits_are_local_to_the_deleted_container() {
    let mut before = session();
    before.pinned_tab_folders = Some(vec![folder("f", None, 1.)]);
    before.tabs.extend([pinned("x", "f", 1.), pinned("y", "f", 2.)]);
    let folder_entry = |snapshot| {
        archive::tab_archive_group_entry(snapshot, CoreTabArchiveGroupKind::Folder, "f".into(), "entry".into(), 2.)
            .unwrap()
    };
    let legacy = folder_entry(before.clone());
    // A group without splits still has the digest stored by versions without split recovery.
    assert_eq!(
        archive::fingerprint(&legacy).unwrap(),
        [
            0x3a, 0xc0, 0x60, 0x7f, 0x90, 0x84, 0xdd, 0x09, 0x9c, 0x94, 0xe9, 0xa3, 0xe2, 0x6d, 0x20, 0x00, 0x19, 0xeb,
            0x92, 0xfa, 0x60, 0xa6, 0xaa, 0xcd, 0x87, 0x7d, 0xe6, 0x49, 0x6b, 0x44, 0xe3, 0x39,
        ]
    );
    assert!(legacy.group.unwrap().split_groups.is_none());
    let mut split = before.split_groups.as_ref().unwrap()[0].clone();
    split.id = "pair".into();
    split.tab_ids = vec!["y".into(), "x".into()];
    split.focused_tab_id = Some("x".into());
    let mut partial = split.clone();
    partial.tab_ids.push("a".into());
    partial.title = Some("Other Space".into());
    let mut mixed = before.clone();
    mixed.split_groups = Some(vec![partial]);
    assert!(folder_entry(mixed).group.unwrap().split_groups.is_none());
    before.split_groups.as_mut().unwrap().push(split);
    let entry = folder_entry(before);
    let json = codec::archive_entry(&entry).write(crate::sync::json::Format::DEFAULT).unwrap();
    let value = crate::sync::json::parse(&json).unwrap();
    assert_eq!(value["group"]["splitGroups"].as_array().unwrap().len(), 1);
    assert_eq!(value["group"]["splitGroups"][0]["tabIDs"], serde_json::json!(["y", "x"]));
    let mut decoded = codec::archive_entry_value(&value).unwrap();
    assert_eq!(archive::fingerprint(&entry), archive::fingerprint(&decoded));
    let restore = |id: &str| {
        archive::tab_archive_group_restore(
            entry.group.clone().unwrap(),
            vec!["F".into(), "X".into(), "Y".into(), id.into()],
            Some("s".into()),
            None,
            3.,
        )
    };
    assert!(restore("pair").is_none());
    assert!(restore("X").is_none());
    let plan = restore("PAIR").unwrap();
    assert_eq!(plan.split_groups[0].tab_ids, ["Y", "X"]);
    assert_eq!(plan.split_groups[0].focused_tab_id.as_deref(), Some("X"));
    let group = decoded.group.as_mut().unwrap();
    group.split_groups.as_mut().unwrap()[0].tab_ids[0] = "a".into();
    assert!(archive::validate(&decoded).is_err());
}

#[test]
fn a_deleted_folder_is_one_archive_entry_that_comes_back_whole() {
    let path = temporary("group");
    let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let before = CoreSessionSnapshot {
        pinned_tab_folders: Some(vec![folder("f", None, 1.), folder("n", Some("f"), 2.), folder("o", None, 3.)]),
        tabs: vec![
            pinned("p1", "f", 1.),
            pinned("p2", "n", 1.),
            pinned("p3", "o", 1.),
            tab("t", "https://today.example/"),
        ],
        split_groups: None,
        ..session()
    };
    store.write_session_batch(vec![local(before.clone())]).unwrap();
    let entry = crate::sync::archive::tab_archive_group_entry(
        before.clone(),
        CoreTabArchiveGroupKind::Folder,
        "f".into(),
        "entry".into(),
        1_800_000_100.,
    )
    .unwrap();
    let group = entry.group.clone().unwrap();
    assert_eq!(group.folders.iter().map(|folder| folder.id.as_str()).collect::<Vec<_>>(), ["f", "n"]);
    assert_eq!(group.tabs.iter().map(|tab| tab.id.clone().unwrap()).collect::<Vec<_>>(), ["p1", "p2"]);
    assert_eq!(entry.tab.url_string, "https://p1.example/");
    assert_eq!(entry.title.as_deref(), Some("Folder f"));

    // The folder's tabs must leave the session with the entry.
    let mut kept = local(before.clone());
    kept.archive_action = Some(CoreTabArchiveAction::Insert { entry: entry.clone() });
    assert!(store.write_session_batch(vec![kept]).is_err());

    let after = CoreSessionSnapshot {
        pinned_tab_folders: Some(vec![folder("o", None, 3.)]),
        tabs: vec![pinned("p3", "o", 1.), tab("t", "https://today.example/")],
        ..before.clone()
    };
    let mut write = local(after);
    write.archive_action = Some(CoreTabArchiveAction::Insert { entry: entry.clone() });
    let mut stale = write.clone();
    if let Some(CoreTabArchiveAction::Insert { entry }) = &mut stale.archive_action {
        entry.group.as_mut().unwrap().tabs.pop();
    }
    assert_eq!(store.write_session_batch(vec![stale]), Err(CoreStoreError::InvalidArchiveTransition));
    assert!(store.load_archive_entry("entry".into()).unwrap().is_none());
    store.write_session_batch(vec![write]).unwrap();

    // Stored with its group and close kind, and found by a tab inside a nested folder.
    let page = store.load_archive_page("p2.example".into(), None, 10).unwrap();
    assert_eq!(page.entries.len(), 1);
    let stored = &page.entries[0];
    assert_eq!(stored.closed_by, Some(CoreTabArchiveCloseKind::DeletedContainer));
    assert_eq!(stored.group.as_ref().unwrap().tabs.len(), 2);
    assert_eq!(
        crate::sync::archive::tab_archive_entry_close_kind(stored.clone()),
        CoreTabArchiveCloseKind::DeletedContainer
    );

    let restored = crate::sync::archive::tab_archive_group_restore(
        stored.group.clone().unwrap(),
        vec!["F".into(), "N".into(), "P1".into(), "P2".into()],
        Some("s".into()),
        None,
        1_800_000_200.,
    )
    .unwrap();
    assert!(restored.space.is_none());
    assert_eq!(restored.folders[0].id, "F");
    assert_eq!(restored.folders[0].parent_folder_id, None);
    assert_eq!(restored.folders[0].pinned_sibling_rank, Some(1.));
    assert_eq!(restored.folders[1].parent_folder_id.as_deref(), Some("F"));
    assert_eq!(restored.tabs[0].pinned_folder_id.as_deref(), Some("F"));
    assert_eq!(restored.tabs[1].pinned_folder_id.as_deref(), Some("N"));
    assert_eq!(restored.tabs[1].id.as_deref(), Some("P2"));
    // Too few ids restores nothing.
    assert!(
        crate::sync::archive::tab_archive_group_restore(group, vec!["F".into()], Some("s".into()), None, 0.).is_none()
    );
    assert!(store.remove_archive_entry("entry".into()).unwrap());
}

#[test]
fn a_deleted_space_keeps_its_today_tabs_but_not_its_favorites() {
    let mut favorite = tab("fav", "https://fav.example/");
    favorite.placement = CoreTabPlacement::App;
    let snapshot = CoreSessionSnapshot {
        pinned_tab_folders: Some(vec![folder("f", None, 1.)]),
        tabs: vec![favorite, pinned("p1", "f", 1.), tab("t", "https://today.example/")],
        split_groups: None,
        ..session()
    };
    let entry = crate::sync::archive::tab_archive_group_entry(
        snapshot,
        CoreTabArchiveGroupKind::Space,
        "s".into(),
        "entry".into(),
        1.,
    )
    .unwrap();
    let group = entry.group.clone().unwrap();
    assert_eq!(group.space_index, Some(0));
    assert_eq!(group.tabs.iter().map(|tab| tab.id.clone().unwrap()).collect::<Vec<_>>(), ["p1", "t"]);
    assert!(crate::sync::archive::validate(&entry).is_ok());
    let restored = crate::sync::archive::tab_archive_group_restore(
        group,
        vec!["S".into(), "F".into(), "P1".into(), "T".into()],
        None,
        None,
        5.,
    )
    .unwrap();
    let space = restored.space.unwrap();
    assert_eq!((space.id.as_str(), space.title.as_str(), space.color_name.as_deref()), ("S", "Work", Some("blue")));
    assert!(restored.tabs.iter().all(|tab| tab.space_id.as_deref() == Some("S")));
    assert_eq!(restored.tabs[1].last_activity_timestamp, Some(5.));
    // The JSON keeps every part.
    let json = crate::sync::codec::archive_entry(&entry).write(crate::sync::json::Format::DEFAULT).unwrap();
    let decoded = crate::sync::codec::archive_entry_value(&crate::sync::json::parse(&json).unwrap()).unwrap();
    assert_eq!(decoded.group.unwrap().space.unwrap().title, "Work");
    assert_eq!(decoded.closed_by, Some(CoreTabArchiveCloseKind::DeletedContainer));
}

#[test]
fn archived_space_splits_survive_reopening_and_restore_atomically() {
    let path = temporary("archive-splits");
    let open = || CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let store = open();
    let owner = CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() };
    store.bind_sync_owner(owner).unwrap();
    store.connection().execute("UPDATE browser_sync_state SET new_mutation_version=4 WHERE id=1", []).unwrap();
    let mut before = session();
    let split = &mut before.split_groups.as_mut().unwrap()[0];
    split.title = Some("Private split label".into());
    split.system_image_name = Some("local-icon".into());
    let mut home = before.spaces.as_ref().unwrap()[0].clone();
    home.id = "home".into();
    before.spaces.as_mut().unwrap().push(home.clone());
    let mut after = session();
    after.spaces = Some(vec![home]);
    for (tab, id) in after.tabs.iter_mut().zip(["c", "d"]) {
        tab.id = Some(id.into());
        tab.space_id = Some("home".into());
    }
    let other = &mut after.split_groups.as_mut().unwrap()[0];
    other.id = "other".into();
    other.tab_ids = vec!["c".into(), "d".into()];
    other.focused_tab_id = None;
    before.tabs.extend(after.tabs.clone());
    before.split_groups.as_mut().unwrap().push(other.clone());
    store.write_session_batch(vec![local(before.clone())]).unwrap();
    let entry =
        archive::tab_archive_group_entry(before, CoreTabArchiveGroupKind::Space, "s".into(), "entry".into(), 2.)
            .unwrap();
    let mut delete = local(after.clone());
    delete.archive_action = Some(CoreTabArchiveAction::Insert { entry: entry.clone() });
    store.write_session_batch(vec![delete]).unwrap();
    drop(store);

    let store = open();
    let stored = store.load_archive_entry("entry".into()).unwrap().unwrap();
    assert_eq!(archive::fingerprint(&stored), archive::fingerprint(&entry));
    let plan = archive::tab_archive_group_restore(
        stored.group.unwrap(),
        vec!["S".into(), "A".into(), "B".into(), "G".into()],
        None,
        None,
        3.,
    )
    .unwrap();
    assert_eq!(plan.focused_today_tab_id.as_deref(), Some("B"));
    let mut restore = local(after);
    restore.archive_action = Some(CoreTabArchiveAction::Restore { archive_id: "entry".into(), tab_id: "A".into() });
    restore.snapshot.spaces.as_mut().unwrap().push(plan.space.unwrap());
    restore.snapshot.tabs.extend(plan.tabs);
    assert_eq!(store.write_session_batch(vec![restore.clone()]), Err(CoreStoreError::InvalidArchiveTransition));
    restore.snapshot.split_groups.as_mut().unwrap().extend(plan.split_groups);
    let mut wrong = restore.clone();
    wrong.snapshot.split_groups.as_mut().unwrap()[1].tab_ids.reverse();
    assert_eq!(store.write_session_batch(vec![wrong]), Err(CoreStoreError::InvalidArchiveTransition));
    let mut collision = restore.clone();
    collision.snapshot.split_groups.as_mut().unwrap()[1].id = "other".into();
    assert_eq!(store.write_session_batch(vec![collision]), Err(CoreStoreError::InvalidArchiveTransition));
    assert!(store.load_archive_entry("entry".into()).unwrap().is_some());
    store.write_session_batch(vec![restore]).unwrap();
    drop(store);

    let store = open();
    assert!(store.load_archive_entry("entry".into()).unwrap().is_none());
    let snapshot = store.load_snapshot().unwrap().unwrap();
    assert_eq!(snapshot.spaces.unwrap()[1].selected_tab_index, Some(1));
    let saved = snapshot.split_groups.unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].id, "other");
    let split = &saved[1];
    assert_eq!(split.id, "G");
    assert_eq!(split.tab_ids, ["A", "B"]);
    assert_eq!(split.focused_tab_id.as_deref(), Some("B"));
    assert_eq!(split.orientation, CoreTabSplitOrientation::Vertical);
    assert_eq!(split.fractions, Some(vec![0.25, 0.75]));
    assert_eq!(split.title.as_deref(), Some("Private split label"));
    assert_eq!(split.system_image_name.as_deref(), Some("local-icon"));
    let (queued, leaked): (i64, i64) = store
        .connection()
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE instr(payload, 'Private split label') > 0
            OR instr(payload, 'local-icon') > 0 OR instr(payload, 'splitGroups') > 0) FROM browser_sync_outbox",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(queued > 0);
    assert_eq!(leaked, 0);
}

#[test]
fn restoring_a_group_is_atomic_with_sync_and_cannot_reuse_tombstones() {
    let store =
        CoreSessionStore::new(temporary("group-sync").to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let owner = CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() };
    store.bind_sync_owner(owner.clone()).unwrap();
    store.connection().execute("UPDATE browser_sync_state SET new_mutation_version=4 WHERE id=1", []).unwrap();
    let mut before = session();
    before.pinned_tab_folders = Some(vec![folder("f", None, 1.), folder("n", Some("f"), 1.)]);
    before.tabs = vec![pinned("a", "f", 1.), pinned("b", "n", 1.), tab("c", "https://c.example/")];
    before.split_groups = None;
    store.write_session_batch(vec![local(before.clone())]).unwrap();
    let entry = archive::tab_archive_group_entry(
        before.clone(),
        CoreTabArchiveGroupKind::Folder,
        "f".into(),
        "entry".into(),
        2.,
    )
    .unwrap();
    let group = entry.group.clone().unwrap();
    let mut after = before.clone();
    after.pinned_tab_folders = None;
    after.tabs.drain(..2);
    let mut deletion = local(after.clone());
    deletion.archive_action = Some(CoreTabArchiveAction::Insert { entry });
    store.write_session_batch(vec![deletion.clone()]).unwrap();
    let queue = store.pending_sync_queue(owner.clone(), 100).unwrap();
    assert!(queue.iter().any(|item| matches!(item, CoreQueuedMutation::Folders { operations, .. }
        if operations.iter().any(|op| matches!(op, CoreFolderOperation::DeleteFolder {id} if id == "f")))));
    let plan = archive::tab_archive_group_restore(
        group,
        vec!["F".into(), "N".into(), "A".into(), "B".into()],
        Some("s".into()),
        None,
        3.,
    )
    .unwrap();
    let mut restored = local(after);
    restored.archive_action = Some(CoreTabArchiveAction::Restore { archive_id: "entry".into(), tab_id: "A".into() });
    restored.snapshot.pinned_tab_folders = Some(plan.folders);
    restored.snapshot.tabs.extend(plan.tabs);
    let mut partial = restored.clone();
    partial.snapshot.tabs.pop();
    assert!(store.write_session_batch(vec![partial]).is_err());
    let mut stale = restored.clone();
    stale.snapshot.tabs.last_mut().unwrap().id = Some("b".into());
    assert!(store.write_session_batch(vec![stale]).is_err());
    store.connection().execute_batch("CREATE TRIGGER fail_restore BEFORE INSERT ON browser_sync_outbox BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(store.write_session_batch(vec![restored.clone()]).is_err());
    assert_eq!(store.pending_sync_queue(owner.clone(), 100).unwrap().len(), queue.len());
    assert_eq!(store.load_snapshot().unwrap().unwrap().tabs.len(), 1);
    assert!(store.load_archive_entry("entry".into()).unwrap().is_some());
    store.connection().execute_batch("DROP TRIGGER fail_restore;").unwrap();
    store.write_session_batch(vec![restored.clone()]).unwrap();
    assert!(store.load_archive_entry("entry".into()).unwrap().is_none());
    let mut later = restored.snapshot.clone();
    later.tabs.push(tab("later", "https://later.example/"));
    store.write_session_batch(vec![local(later), deletion, restored]).unwrap();
    let saved = store.load_snapshot().unwrap().unwrap();
    assert_eq!(saved.tabs.len(), 4);
    assert_eq!(saved.tabs[2].pinned_folder_id.as_deref(), Some("N"));
    assert!(store.pending_sync_queue(owner, 100).unwrap().iter().any(|item| matches!(item,
        CoreQueuedMutation::Folders {operations,..} if operations.iter().any(|op| matches!(op,
            CoreFolderOperation::CreateTab {id,..} if id=="B")))));
}

#[test]
fn close_filters_recognize_legacy_entries_and_automatic_recovery() {
    let legacy = serde_json::json!({"id":"old", "archivedAt":1, "tab":{"id":"t", "urlString":"https://example.org/", "placement":"temporary"}});
    let mut entry = codec::archive_entry_value(&legacy).unwrap();
    assert_eq!(archive::tab_archive_entry_close_kind(entry.clone()), CoreTabArchiveCloseKind::Manual);
    entry.id = "sync-expiry-abc-local-0".into();
    assert_eq!(archive::tab_archive_entry_close_kind(entry.clone()), CoreTabArchiveCloseKind::Automatic);
    entry.closed_by = Some(CoreTabArchiveCloseKind::Manual);
    assert_eq!(archive::tab_archive_entry_close_kind(entry), CoreTabArchiveCloseKind::Manual);
}

#[test]
fn restoring_a_space_with_a_selected_tab_and_a_nested_folder_keeps_all_pages() {
    let store =
        CoreSessionStore::new(temporary("space-selection").to_string_lossy().into_owned(), "Space 1".into()).unwrap();
    let mut before = session();
    let mut home = before.spaces.as_ref().unwrap()[0].clone();
    home.id = "home".into();
    before.spaces.as_mut().unwrap().push(home.clone());
    before.pinned_tab_folders = Some(vec![folder("f", None, 1.)]);
    before.tabs[0] = pinned("a", "f", 1.);
    before.split_groups = None;
    store.write_session_batch(vec![local(before.clone())]).unwrap();
    let entry =
        archive::tab_archive_group_entry(before, CoreTabArchiveGroupKind::Space, "s".into(), "entry".into(), 2.)
            .unwrap();
    let plan = archive::tab_archive_group_restore(
        entry.group.clone().unwrap(),
        vec!["S".into(), "F".into(), "A".into(), "B".into()],
        None,
        None,
        3.,
    )
    .unwrap();
    let mut deletion = local(CoreSessionSnapshot { spaces: Some(vec![home.clone()]), ..Default::default() });
    deletion.archive_action = Some(CoreTabArchiveAction::Insert { entry });
    store.write_session_batch(vec![deletion]).unwrap();
    let mut space = plan.space.unwrap();
    space.selected_tab_index = Some(1);
    let mut restore = local(CoreSessionSnapshot {
        spaces: Some(vec![space, home]),
        pinned_tab_folders: Some(plan.folders),
        tabs: plan.tabs,
        split_groups: None,
    });
    restore.archive_action = Some(CoreTabArchiveAction::Restore { archive_id: "entry".into(), tab_id: "A".into() });
    store.write_session_batch(vec![restore]).unwrap();
    assert!(store.load_archive_entry("entry".into()).unwrap().is_none());
    let snapshot = store.load_snapshot().unwrap().unwrap();
    assert_eq!(snapshot.tabs.len(), 2);
    assert_eq!(snapshot.tabs[0].pinned_folder_id.as_deref(), Some("F"));
    assert_eq!(snapshot.spaces.unwrap()[0].selected_tab_index, Some(1));
}

#[test]
fn a_reader_blocking_clear_leaves_all_the_tabs_and_no_archive_receipts() {
    let path = temporary("busy-clear");
    {
        let store = CoreSessionStore::new(path.to_string_lossy().into_owned(), "Space 1".into()).unwrap();
        let mut next = CoreSessionSnapshot {
            tabs: vec![
                tab("a", "https://a.example/"),
                tab("b", "https://b.example/"),
                tab("keep", "https://kept.example/"),
            ],
            ..session()
        };
        next.spaces.as_mut().unwrap()[0].selected_tab_index = Some(2);
        let mut before = next.clone();
        store.write_session_batch(vec![local(before.clone())]).unwrap();
        let entries: Vec<_> = next
            .tabs
            .drain(..2)
            .enumerate()
            .map(|(i, tab)| CoreTabArchiveEntry {
                id: format!("blocked-{i}"),
                tab,
                archived_at: 1_800_000_001.,
                title: None,
                closed_by: Some(CoreTabArchiveCloseKind::Manual),
                group: None,
            })
            .collect();
        next.split_groups = None;
        next.spaces.as_mut().unwrap()[0].selected_tab_index = Some(0);
        assert!(matches!(
            store.archive_temporary_tabs(next.clone(), &entries),
            Err(CoreStoreError::InvalidArchiveTransition)
        ));
        before.split_groups = Some(Vec::new());
        store.write_session_batch(vec![local(before)]).unwrap();
        let reader = Connection::open(&path).unwrap();
        reader.execute_batch("BEGIN; SELECT id FROM browser_tabs;").unwrap();
        let result = store.archive_temporary_tabs(next.clone(), &entries);
        assert!(matches!(result, Err(CoreStoreError::Database { code: 5, .. })), "{result:?}");
        reader.execute_batch("ROLLBACK").unwrap();
        assert_eq!(store.load_snapshot().unwrap().unwrap().tabs.len(), 3);
        assert!(store.load_archive_entry("blocked-0".into()).unwrap().is_none());
        // A retry with the same receipt ids can commit once the reader leaves.
        store.archive_temporary_tabs(next, &entries).unwrap();
        assert_eq!(store.load_snapshot().unwrap().unwrap().tabs.len(), 1);
        assert_eq!(store.load_archive_page(String::new(), None, 10).unwrap().entries.len(), 2);
    }
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn clearing_today_commits_the_tabs_receipts_and_sync_deletes_together() {
    for version in [2, 3, 4] {
        let store = CoreSessionStore::new(":memory:".into(), "Space 1".into()).unwrap();
        let owner = CoreSyncOwner { base_url: "https://sync.example".into(), user_id: "user".into() };
        store.bind_sync_owner(owner.clone()).unwrap();
        store
            .connection()
            .execute("UPDATE browser_sync_state SET new_mutation_version=? WHERE id=1", [version])
            .unwrap();

        // The shell sends empty lists. Reading empty lists from the store gives None.
        let mut before = CoreSessionSnapshot {
            pinned_tab_folders: Some(vec![]),
            split_groups: Some(vec![]),
            tabs: vec![
                tab("a", "https://same.example/"),
                tab("b", "https://same.example/"),
                tab("keep", "https://keep.example/"),
            ],
            ..session()
        };
        before.spaces.as_mut().unwrap()[0].selected_tab_index = Some(2);
        store.write_session_batch(vec![local(before.clone())]).unwrap();
        let original = store.load_snapshot().unwrap().unwrap();
        let queued = || store.pending_sync_queue(owner.clone(), 100).unwrap().len();
        let previous = queued();
        let mut after = before.clone();
        after.tabs.drain(..2);
        after.spaces.as_mut().unwrap()[0].selected_tab_index = Some(0);
        let entries: Vec<_> = before.tabs[..2]
            .iter()
            .enumerate()
            .map(|(index, tab)| CoreTabArchiveEntry {
                id: format!("entry-{index}"),
                tab: tab.clone(),
                archived_at: 1_800_000_010. + index as f64,
                title: Some("local archive title".into()),
                closed_by: Some(CoreTabArchiveCloseKind::Manual),
                group: None,
            })
            .collect();
        after.tabs[0].last_activity_timestamp = Some(1_800_000_002.);
        let clear = |entries: Vec<CoreTabArchiveEntry>| store.archive_temporary_tabs(after.clone(), &entries);
        let mut changed = entries.clone();
        changed[1].tab.page_title = Some("not the saved tab".into());
        assert!(clear(changed).is_err());
        let mut stale = after.clone();
        stale.tabs[0].last_activity_timestamp = None;
        assert!(store.archive_temporary_tabs(stale, &entries).is_err());

        let mut repeated = entries.clone();
        repeated[1].tab = repeated[0].tab.clone();
        assert!(clear(repeated).is_err());
        let mut collision = entries.clone();
        collision[1].id = collision[0].id.clone();
        assert!(clear(collision).is_err());
        // A peer changed a survivor. Matching only the closing tabs would erase that change.
        let mut newer = before.clone();
        newer.tabs[2].page_title = Some("changed by a peer".into());
        store.write_session_batch(vec![local(newer)]).unwrap();
        assert!(clear(entries.clone()).is_err());
        assert_eq!(store.load_snapshot().unwrap().unwrap().tabs[2].page_title.as_deref(), Some("changed by a peer"));
        store.write_session_batch(vec![local(before.clone())]).unwrap();

        store.connection().execute_batch(
            "CREATE TRIGGER fail_clear BEFORE INSERT ON browser_sync_outbox BEGIN SELECT RAISE(ABORT,'injected'); END;"
        ).unwrap();
        assert!(clear(entries.clone()).is_err());
        store.connection().execute_batch("DROP TRIGGER fail_clear").unwrap();
        assert!(session_rows::is_stored_unchanged(&original, &store.load_snapshot().unwrap().unwrap()));
        assert_eq!(queued(), previous);
        assert_eq!(store.archive_clear_boundary().unwrap(), 0);
        assert!(sync_rows::read_baseline(&store.connection()).unwrap().deleted.is_empty());

        // A receipt outlives a removed entry. Skipping just that insert would lose tab b.
        let mut replay = entries.clone();
        replay[1].id = "used".into();
        store.archive_page(replay[1].clone()).unwrap();
        assert!(store.remove_archive_entry("used".into()).unwrap());
        assert!(clear(replay).is_err());
        assert!(store.load_archive_entry("entry-0".into()).unwrap().is_none());
        assert!(session_rows::is_stored_unchanged(&original, &store.load_snapshot().unwrap().unwrap()));
        assert_eq!(queued(), previous);

        // Reusing the same receipt IDs also verifies that a failed write left no receipts behind.
        clear(entries.clone()).unwrap();
        let saved = store.load_snapshot().unwrap().unwrap();
        assert_eq!(saved.tabs.len(), 1);
        assert_eq!(saved.tabs[0].id.as_deref(), Some("keep"));
        assert_eq!(saved.spaces.unwrap()[0].selected_tab_index, Some(0));
        assert_eq!(queued(), previous + 1);
        let deleted = sync_rows::read_baseline(&store.connection()).unwrap().deleted;
        assert_eq!(deleted, ["tab:a".to_string(), "tab:b".to_string()].into_iter().collect());
        let leaked: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM browser_sync_outbox WHERE instr(payload, 'local archive title') > 0",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(leaked, 0);
        let archived = store.load_archive_page("local archive title".into(), None, 10).unwrap().entries;
        assert_eq!(archived.len(), 2);
        for (entry, expected) in archived.iter().zip(entries.iter().rev()) {
            assert_eq!(archive::fingerprint(entry), archive::fingerprint(expected));
        }
    }
}

fn opened(name: &str) -> std::sync::Arc<CoreSessionStore> {
    CoreSessionStore::new(temporary(name).to_string_lossy().into_owned(), "Space 1".into()).unwrap()
}

#[test]
fn a_note_is_saved_changed_and_deleted_with_its_pictures() {
    let store = opened("notes");
    let note = |id: &str, title: &str, updated_at: f64| CoreNote {
        id: id.into(),
        title: title.into(),
        markdown: format!("# {title}\n👋"),
        created_at: 1.,
        updated_at,
    };
    store.save_note(note("a", "First", 1.)).unwrap();
    store.save_note(note("b", "Other", 1.)).unwrap();
    // A later save keeps the day the note was made.
    store.save_note(CoreNote { created_at: 99., ..note("a", "Renamed", 2.) }).unwrap();
    let mut notes = store.load_notes().unwrap();
    notes.sort_by(|one, two| one.id.cmp(&two.id));
    let shown: Vec<_> = notes.iter().map(|note| (note.title.as_str(), note.created_at, note.updated_at)).collect();
    assert_eq!(shown, [("Renamed", 1., 2.), ("Other", 1., 1.)]);
    assert_eq!(notes[0].markdown, "# Renamed\n👋");

    let pictures = |ids: &[&str]| ids.iter().map(|id| ((*id).to_owned(), Bytes(vec![1, 2, 3]))).collect();
    store.save_note_images(pictures(&["one", "two"]), "a".into()).unwrap();
    store.save_note_images(pictures(&["three"]), "b".into()).unwrap();
    store.save_note_images(pictures(&[]), "b".into()).unwrap();
    // What the text no longer shows goes; another note's stays.
    store.delete_note_images("a".into(), vec!["two".into()]).unwrap();
    let kept = |id: &str| store.load_note_image(id.into()).unwrap().is_some();
    assert_eq!([kept("one"), kept("two"), kept("three")], [false, true, true]);
    store.delete_note("a".into()).unwrap();
    assert_eq!(store.load_notes().unwrap().len(), 1);
    assert_eq!([kept("two"), kept("three")], [false, true]);
}

/// Hands over `session` with one more tab each time it is asked.
struct Import(std::sync::atomic::AtomicUsize);

impl CoreSessionImport for Import {
    fn snapshot(&self, stored: Option<CoreSessionSnapshot>) -> Result<CoreSessionSnapshot> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(stored.is_none());
        Ok(session())
    }
}

#[test]
fn a_session_is_imported_once_and_what_was_closed_since_stays_closed() {
    let store = opened("import-once");
    let import = std::sync::Arc::new(Import(Default::default()));
    assert!(!store.has_completed_session_import("first".into()).unwrap());
    assert!(store.import_session_once("first".into(), import.clone()).unwrap());
    assert!(store.has_completed_session_import("first".into()).unwrap());
    let mut fewer = session();
    fewer.tabs.truncate(1);
    fewer.split_groups = None;
    store.write_session_batch(vec![local(fewer)]).unwrap();
    assert!(!store.import_session_once("first".into(), import.clone()).unwrap());
    assert_eq!(store.load_snapshot().unwrap().unwrap().tabs.len(), 1);
    assert_eq!(import.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(!store.has_completed_session_import("second".into()).unwrap());
}

#[test]
fn archival_settings_hold_only_values_the_app_knows() {
    let store = opened("archival");
    let settings = store.load_automatic_tab_archival_settings().unwrap();
    assert_eq!((settings.enabled, settings.lifetime), (false, None));
    store.save_automatic_tab_archival(true, "7d".into()).unwrap();
    let settings = store.load_automatic_tab_archival_settings().unwrap();
    assert_eq!((settings.enabled, settings.lifetime.as_deref()), (true, Some("7d")));
    // A value of a newer version, or a damaged one, is an error and no silent "never".
    store.save_automatic_tab_archival(true, "2 years".into()).unwrap();
    assert_eq!(store.load_automatic_tab_archival_settings().unwrap_err(), CoreStoreError::InvalidSettings);
}

#[test]
fn a_phones_tabs_are_kept_in_order_and_replaced_whole() {
    let store = opened("mobile-tabs");
    let entry = |id: &str, title: Option<&str>| CoreSyncMobileTabEntry {
        id: id.into(),
        record: CoreSyncMobileTabRecord {
            url_string: format!("https://{id}.example/?q=ü"),
            title: title.map(str::to_owned),
            created_at: 700_000_000.25,
            last_activity_at: None,
        },
    };
    assert_eq!(store.load_mobile_tabs().unwrap(), None);
    let tabs = vec![entry("b", Some("Second")), entry("a", None)];
    // Without an account nothing is queued for the server.
    let queued = vec![CoreSyncMobileTabOperation::Delete { id: uuid::random() }];
    assert!(!store.save_mobile_tabs(tabs.clone(), queued, None, None).unwrap());
    let kept = store.load_mobile_tabs().unwrap().unwrap();
    assert_eq!(kept.iter().map(|tab| tab.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    assert_eq!(kept[0].record.title.as_deref(), Some("Second"));
    assert_eq!(kept[1].record.url_string, "https://a.example/?q=ü");
    store.save_mobile_tabs(Vec::new(), Vec::new(), None, None).unwrap();
    assert_eq!(store.load_mobile_tabs().unwrap(), Some(Vec::new()));
    // An archived tab that is not there changes nothing.
    let missing = store.save_mobile_tabs(tabs, Vec::new(), None, Some("nowhere".into()));
    assert_eq!(missing.unwrap_err(), CoreStoreError::ArchiveEntryMissing);
    assert_eq!(store.load_mobile_tabs().unwrap(), Some(Vec::new()));
}
