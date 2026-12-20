//! Pinned folders a window makes, moves, renames and deletes, against the server.

use openarc_core::sync::model::{
    CoreFolderOperation, CorePatch, CoreQueuedMutation, CoreSemanticOperation, CoreSyncEntityType, CoreSyncTabPatch,
};

use super::*;

/// The folder `root` alone, as the item a version 4 move names.
fn moves_only_the_folder(row: &CoreQueuedMutation) -> bool {
    let CoreQueuedMutation::Folders { operations, .. } = row else { return false };
    let moved: Vec<_> = operations
        .iter()
        .filter_map(|operation| match operation {
            CoreFolderOperation::Move { items, .. } => Some(items),
            _ => None,
        })
        .flatten()
        .collect();
    !moved.is_empty()
        && moved.iter().all(|item| item.entity_type == CoreSyncEntityType::Folder && item.entity_id == "root")
}

fn is_folder_row(row: &CoreQueuedMutation) -> bool {
    matches!(row, CoreQueuedMutation::Folders { .. })
}

/// Folders a window makes (one around two pinned tabs, one inside it, one that ends up empty), a rename and an icon
/// go up as version 4 rows frozen while signed out, reach a second device as the same records, and survive that
/// device's restart with nothing sent again.
#[test]
fn folders_a_window_makes_sync_with_an_empty_one_and_survive_a_restart() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-roundtrip");
    let scratch = Scratch::new();
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    first.activate();
    assert_eq!(first.pull_version(), 4);
    first.save_and_send(folder_seed(false));
    first.suspend();

    first.open_window();
    let (root, nested, empty) = first.edit(|session| {
        session.select_space("source");
        let root = session.create_folder(&["b".to_owned(), "c".to_owned()]).expect("a folder around b and c");
        let nested = session.create_nested_folder(&root).expect("a folder inside it");
        let empty = session.create_folder(&["d".to_owned()]).expect("a folder around d");
        // d goes back among the pinned rows: its folder stays, empty.
        assert!(session.drop_tab_into("d", pinned_rows("source"), None));
        assert!(session.set_folder_title(&root, "Research"));
        assert!(session.set_folder_icon(&root, Some("book".to_owned())));
        assert!(session.folder_tabs(&empty).is_empty());
        (root, nested, empty)
    });
    assert!(first.save_window());
    let frozen = first.queue();
    assert!(!frozen.is_empty() && frozen.iter().all(is_folder_row), "{frozen:?}");
    first.activate();
    assert!(first.queue().is_empty());

    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    let first_saved = first.stored();
    assert_eq!(synced_records(&second.stored()), synced_records(&first_saved));
    assert_eq!(second.stored().pinned_tab_folders.map(|folders| folders.len()), Some(3));
    let state = fixture.inspect(account);
    assert_eq!(state.folder(&root).title, "Research");
    assert_eq!(state.folder(&root).icon.as_deref(), Some("book"));
    assert_eq!(state.folder(&nested).parent_folder_id.as_deref(), Some(root.as_str()));
    assert!(!state.folder(&empty).deleted);
    assert_eq!(state.tab("b").pinned_folder_id.as_deref(), Some(root.as_str()));
    assert_eq!(state.tab("c").pinned_folder_id.as_deref(), Some(root.as_str()));
    assert_eq!(state.tab("d").pinned_folder_id, None);

    // The second device starts again: its window shows the same folders, and nothing is queued or sent.
    second.suspend();
    drop(second);
    let mut reopened = Profile::open(&fixture, &account.devices[1], &scratch.0);
    reopened.open_window();
    reopened.edit(|session| {
        assert_eq!(session.folder_tabs(&root), ["b", "c"]);
        assert!(session.folder_tabs(&empty).is_empty());
        let nested_parent = session.snapshot().pinned_tab_folders.unwrap_or_default();
        let nested = nested_parent.iter().find(|folder| folder.id == nested).expect("the nested folder");
        assert_eq!(nested.parent_folder_id.as_deref(), Some(root.as_str()));
    });
    assert!(reopened.save_window());
    assert!(reopened.queue().is_empty(), "{:?}", reopened.queue());
    reopened.activate();
    assert_eq!(synced_records(&reopened.stored()), synced_records(&first_saved));
    let after_restart = fixture.inspect(account);
    assert_eq!(after_restart.event_count(), state.event_count());
    assert_eq!(after_restart.receipt_count(), state.receipt_count());
    first.suspend();
    reopened.suspend();
    fixture.complete(account);
}

/// A folder moved to another Space while signed out goes up as the folder alone, with what is in it then: a tab
/// another device took out of it meanwhile stays where that device put it, and deleting the folder later deletes
/// only what is still inside.
#[test]
fn an_offline_folder_move_carries_its_current_tabs_and_its_deletion_spares_the_one_taken_out() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-race");
    let scratch = Scratch::new();
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    first.activate();
    first.save_and_send(folder_seed(true));
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();

    first.suspend();
    first.open_window();
    assert!(first.edit(|session| session.move_folder_to_space("root", "target")));
    assert!(first.save_window());
    let queued = first.queue();
    assert!(queued.first().is_some_and(moves_only_the_folder), "{queued:?}");

    second.suspend();
    second.open_window();
    assert!(second.edit(|session| {
        session.select_space("source");
        session.drop_tab_into("b", pinned_rows("source"), None)
    }));
    assert!(second.save_window());
    second.activate();
    first.activate();
    second.pull();
    let moved = fixture.inspect(account);
    assert_eq!(moved.folder("root").space_id, "target");
    assert!(moved.tab("b").space_id == "source" && moved.tab("b").pinned_folder_id.is_none());
    assert_eq!(moved.tab("c").space_id, "target");

    first.suspend();
    assert!(first.edit(|session| session.delete_folder("root")));
    assert!(first.save_window());
    first.activate();
    second.pull();
    let deleted = fixture.inspect(account);
    assert!(deleted.folder("root").deleted);
    assert!(deleted.tab("c").tombstoned);
    assert!(!deleted.tab("b").deleted);
    assert!(!deleted.tab("favorite").deleted);
    assert_eq!(synced_records(&first.stored()), synced_records(&second.stored()));
    assert!(first.queue().is_empty() && second.queue().is_empty());
    // Both windows show what the account has.
    for profile in [&mut first, &mut second] {
        let tabs: HashSet<String> = profile.window().tab_ids().into_iter().collect();
        assert_eq!(tabs, id_set(["favorite", "a", "b", "d"]));
    }
    first.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A folder's rename whose answer is lost after the server committed it stays queued unchanged, also across a
/// restart, and goes out again as the same request: the server keeps one event and one receipt.
#[test]
fn a_folder_rename_with_a_lost_answer_goes_out_again_unchanged_after_a_restart() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-lost-ack");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    first.activate();
    first.save_and_send(folder_seed(true));
    first.suspend();
    first.open_window();
    assert!(first.edit(|session| session.set_folder_title("root", "Durable rename")));
    assert!(first.save_window());
    let frozen = first.queued_payloads();
    assert_eq!(frozen.len(), 1);
    let frozen_id = mutation_id(&first.queue()[0]);

    fixture.command("drop", &device.device_id);
    first.activate();
    assert_eq!(first.queued_payloads(), frozen);
    let committed = fixture.inspect(account);
    assert_eq!(committed.folder("root").title, "Durable rename");
    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);

    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.activate();
    assert!(reopened.queue().is_empty());
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    let last = fixture.inspect(account);
    assert_eq!(last.event_count(), committed.event_count());
    assert_eq!(last.receipt_count(), committed.receipt_count());
    let attempts = last.attempts_of(&frozen_id);
    assert!(attempts.len() >= 2, "sent {} times", attempts.len());
    assert_eq!(attempts.iter().map(|attempt| attempt.digest.as_str()).collect::<HashSet<_>>().len(), 1);
    assert_eq!(synced_records(&reopened.stored()), synced_records(&second.stored()));
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A profile whose account moves to folders (version 4) while a long history is read in pages: the half-read
/// bootstrap never reaches the window, edits made meanwhile are queued in the version the profile still speaks and
/// reach the server, and the folder the device already had comes out once, with those edits.
#[test]
fn folder_adoption_reads_every_page_and_keeps_the_edits_made_meanwhile() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-adoption-paged");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    first.activate();
    assert_eq!(first.pull_version(), 2);
    first.save_and_send(folder_seed(true));
    assert!(fixture.inspect(account).folders().is_empty());
    assert_eq!(first.stored().pinned_tab_folders.unwrap_or_default()[0].id, "root");

    // A long genuine history, rather than fabricated pages, takes the server and the service across their
    // 500-event page.
    let history = CoreQueuedMutation::Semantic {
        id: crate::session::new_id(),
        operations: (0..520)
            .map(|index| CoreSemanticOperation::PatchTab {
                id: "a".to_owned(),
                fields: CoreSyncTabPatch {
                    title: CorePatch::Set { value: format!("Historical page {index}") },
                    ..Default::default()
                },
            })
            .collect(),
    };
    transport::push(&fixture.base_url, &first.session, &history).expect("the history goes up");
    first.pull();
    let page = transport::pull(&fixture.base_url, &first.session, 0, 2).expect("the first page");
    assert_eq!(page.events.len(), 500);
    let boundary = page.cursor;
    let cursor_before = first.cursor();
    assert!(cursor_before > boundary);

    first.open_window();
    fixture.set_capabilities(&[2, 3, 4], account);
    fixture.hold_pull(&device.device_id, boundary);
    let context = first.service.current_context().expect("signed in");
    first.service.request_pull(context);
    let held = first.process_in_background();
    fixture.wait_for_held_pull(account, &device.device_id);
    assert_eq!(first.cursor(), cursor_before);
    assert_eq!(first.pull_version(), 2);
    assert!(!held.showed_a_session(), "a half-read bootstrap must never reach the window");

    first.edit(|session| {
        assert!(session.set_folder_title("root", "Edited during bootstrap"));
        assert!(session.set_user_title("a", "Local edit wins"));
    });
    assert!(first.save_window());
    let frozen = first.queue();
    assert!(
        !frozen.is_empty() && frozen.iter().all(|row| matches!(row, CoreQueuedMutation::Semantic { .. })),
        "{frozen:?}"
    );
    assert_eq!(first.pull_version(), 2);
    assert!(!held.showed_a_session());
    fixture.command("releasepull", &device.device_id);
    first.finish(held);
    // The edit asks for another pull, which may already have sent the queued rows and adopted the folders.
    first.pull();
    assert_eq!(first.pull_version(), 4);
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    let inspection = fixture.inspect(account);
    for row in &frozen {
        assert!(
            inspection.attempts_of(&mutation_id(row)).iter().any(|attempt| attempt.protocol_version == 3),
            "{row:?}"
        );
    }

    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    let last = fixture.inspect(account);
    let folders = last.folders();
    assert!(folders.len() == 1 && folders[0].id == "root", "{} folders", folders.len());
    assert_eq!(folders[0].title, "Edited during bootstrap");
    assert_eq!(last.tab("a").title.as_deref(), Some("Local edit wins"));
    let in_root: HashSet<String> = last
        .tabs()
        .into_iter()
        .filter(|tab| tab.pinned_folder_id.as_deref() == Some("root") && !tab.deleted)
        .map(|tab| tab.id)
        .collect();
    assert_eq!(in_root, id_set(["b", "c"]));
    let pulls = last.pulls_of(&device.device_id);
    assert!(pulls.iter().any(|pull| {
        pull.protocol_version == 4
            && pull.cursor == 0
            && pull.event_count == Some(500)
            && pull.response_cursor == Some(boundary)
    }));
    assert!(pulls.iter().any(|pull| pull.protocol_version == 4 && pull.cursor == boundary && pull.status == 201));
    assert_eq!(synced_records(&first.stored()), synced_records(&second.stored()));
    // The window shows the folder with the edits made here.
    first.edit(|session| {
        let folders = session.snapshot().pinned_tab_folders.unwrap_or_default();
        assert!(folders.len() == 1 && folders[0].title == "Edited during bootstrap");
        assert_eq!(session.tab("a").map(|tab| tab.display_title()).as_deref(), Some("Local edit wins"));
    });

    first.suspend();
    drop(first);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    reopened.activate();
    let after_restart = fixture.inspect(account);
    assert_eq!(after_restart.receipt_count(), last.receipt_count());
    assert_eq!(after_restart.event_count(), last.event_count());
    assert!(reopened.queue().is_empty());
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// The profile's database under a new device of the same account: the server refuses the old device's place in
/// the log, the profile reads it again from zero, and the rename it still owed goes out under the receipt the
/// server already has for it.
#[test]
fn a_new_device_of_the_account_reads_from_zero_and_sends_the_owed_rename_once() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-device-rotation");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    first.activate();
    first.save_and_send(folder_seed(true));
    first.suspend();
    first.open_window();
    assert!(first.edit(|session| session.set_folder_title("root", "Receipt belongs to account")));
    assert!(first.save_window());
    let frozen = first.queued_payloads();
    assert!(frozen.len() == 1 && is_folder_row(&first.queue()[0]));
    let frozen_id = mutation_id(&first.queue()[0]);
    let old_cursor = first.cursor();
    fixture.command("drop", &device.device_id);
    first.activate();
    assert_eq!(first.queued_payloads(), frozen);
    let committed = fixture.inspect(account);
    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);

    let rotated = fixture.rotate_device(account);
    assert!(rotated.device_id != device.device_id && rotated.user_id == account.user_id);
    let mut reopened = Profile::open_database(&fixture, &rotated, &scratch.0, &device.device_id);
    assert_eq!(reopened.pull_version(), 4);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.activate();
    let last = fixture.inspect(account);
    let pulls = last.pulls_of(&rotated.device_id);
    assert!(pulls[0].cursor == old_cursor && pulls[0].status == 409);
    assert!(pulls[1].cursor == 0 && pulls[1].protocol_version == 4);
    assert_eq!(last.event_count(), committed.event_count());
    assert_eq!(last.receipt_count(), committed.receipt_count());
    let attempts = last.attempts_of(&frozen_id);
    assert!(attempts.iter().any(|attempt| attempt.device_id == rotated.device_id && attempt.status == 201));
    assert_eq!(attempts.iter().map(|attempt| attempt.digest.as_str()).collect::<HashSet<_>>().len(), 1);
    assert_eq!(reopened.stored().pinned_tab_folders.unwrap_or_default()[0].title, "Receipt belongs to account");
    assert!(reopened.queue().is_empty());
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    assert_eq!(synced_records(&reopened.stored()), synced_records(&second.stored()));
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A folder another device made, moved and then deleted here before its tabs' pages were loaded: the move and the
/// deletion go up as two rows, the tabs do not come back in the window or after a restart, and the server
/// tombstones them.
#[test]
fn deleting_a_folder_before_its_tabs_pages_load_cannot_bring_them_back() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("folder-pending-delete");
    let scratch = Scratch::new();
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    first.activate();
    let seed = folder_seed(true);
    let only_a = session(seed.spaces.clone().unwrap_or_default(), Vec::new(), vec![stored_tab(&seed, "a")]);
    first.save_and_send(only_a);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    second.open_window();
    first.save_and_send(seed);
    second.pull();
    // The folder and its tabs are in the window; their pages wait to be loaded in the background.
    let window = second.window();
    assert!(["b", "c"].iter().all(|id| window.arrived.contains(&(*id).to_owned())), "{:?}", window.arrived);
    assert!(window.live.is_empty());
    assert_eq!(window.session.folder_tabs("root"), ["b", "c"]);

    second.suspend();
    assert!(second.edit(|session| session.move_folder_to_space("root", "target")));
    assert!(second.save_window());
    let moved_queue = second.queued_payloads();
    assert_eq!(moved_queue.len(), 1);
    assert!(moves_only_the_folder(&second.queue()[0]), "{:?}", second.queue());
    let moved = second.stored();
    for id in ["b", "c"] {
        let tab = stored_tab(&moved, id);
        assert!(tab.space_id.as_deref() == Some("target") && tab.pinned_folder_id.as_deref() == Some("root"));
    }
    assert!(second.edit(|session| session.delete_folder("root")));
    assert!(second.save_window());
    let frozen = second.queued_payloads();
    assert_eq!(frozen.len(), 2);
    assert_eq!(frozen[0], moved_queue[0]);
    assert!(
        matches!(&second.queue()[1], CoreQueuedMutation::Folders { operations, .. }
            if matches!(operations.as_slice(), [CoreFolderOperation::DeleteFolder { id }] if id == "root")),
        "{:?}",
        second.queue()[1]
    );
    assert!(!ids(&second.stored().tabs).iter().any(|id| id == "b" || id == "c"));
    assert!(!second.window().tab_ids().iter().any(|id| id == "b" || id == "c"));
    assert!(second.window().session.tab("favorite").is_some());
    assert_eq!(second.queued_payloads(), frozen);

    second.activate();
    first.pull();
    let last = fixture.inspect(account);
    assert!(last.folder("root").deleted);
    assert!(["b", "c"].iter().all(|id| last.tab(id).deleted && last.tab(id).tombstoned));
    assert!(!last.tab("favorite").deleted);
    assert_eq!(synced_records(&first.stored()), synced_records(&second.stored()));
    assert!(!second.window().tab_ids().iter().any(|id| id == "b" || id == "c"));

    second.suspend();
    drop(second);
    let mut reopened = Profile::open(&fixture, &account.devices[1], &scratch.0);
    reopened.open_window();
    assert_eq!(reopened.window().tab_ids().into_iter().collect::<HashSet<_>>(), id_set(["a", "d", "favorite"]));
    assert!(reopened.window().session.snapshot().pinned_tab_folders.unwrap_or_default().is_empty());
    assert!(reopened.queue().is_empty());
    reopened.activate();
    let after_restart = fixture.inspect(account);
    assert_eq!(after_restart.event_count(), last.event_count());
    assert_eq!(after_restart.receipt_count(), last.receipt_count());
    reopened.suspend();
    first.suspend();
    fixture.complete(account);
}
