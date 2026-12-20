//! Closing, removing and expiring tabs in a window, the Archive and Undo, against the server.

use openarc_core::sync::{
    codec::CoreSyncOutcomeStatus,
    model::{
        CoreFolderOperation, CoreQueuedMutation, CoreSyncEntityType, CoreSyncFolderCreate, CoreSyncFolderTabCreate,
        CoreSyncSpaceCreate, CoreSyncTabCreate, CoreSyncTabPatch, CoreTabPlacement,
    },
};

use super::*;

const LONG_AGO: &str = "2000-01-01T00:00:00Z";

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64())
}

/// A moment as the server writes it.
fn timestamp(seconds: f64) -> String {
    jiff::Timestamp::from_second(seconds as i64).expect("a time").to_string()
}

fn create_space(id: &str, title: &str) -> CoreFolderOperation {
    CoreFolderOperation::CreateSpace {
        id: id.to_owned(),
        data: CoreSyncSpaceCreate {
            title: title.to_owned(),
            system_image_name: "globe".to_owned(),
            is_pinned_section_collapsed: false,
            selected_tab_id: None,
        },
        before: None,
        after: None,
    }
}

/// A tab to create on the server: what it is, and the optional parts by name.
struct NewTab<'a> {
    id: &'a str,
    placement: CoreTabPlacement,
    url: &'a str,
    home: Option<&'a str>,
    page_title: Option<&'a str>,
    title: Option<&'a str>,
    used: &'a str,
    folder: Option<&'a str>,
}

impl<'a> NewTab<'a> {
    fn new(id: &'a str, placement: CoreTabPlacement, url: &'a str, used: &'a str) -> Self {
        Self { id, placement, url, home: None, page_title: None, title: None, used, folder: None }
    }

    fn create(&self) -> CoreFolderOperation {
        CoreFolderOperation::CreateTab {
            id: self.id.to_owned(),
            data: CoreSyncFolderTabCreate {
                base: CoreSyncTabCreate {
                    space_id: "source".to_owned(),
                    placement: self.placement,
                    url_string: self.url.to_owned(),
                    pinned_url_string: self.home.map(str::to_owned),
                    title: self.page_title.map(str::to_owned),
                    user_title_override: self.title.map(str::to_owned),
                    favicon_url_string: None,
                    last_activity_at: Some(self.used.to_owned()),
                },
                pinned_folder_id: self.folder.map(str::to_owned),
            },
            before: None,
            after: None,
        }
    }
}

/// Sends operations to the server as a device would, outside any profile.
fn send(
    fixture: &Fixture,
    profile: &Profile,
    operations: Vec<CoreFolderOperation>,
) -> openarc_core::sync::codec::CoreSyncPushResponse {
    let row = CoreQueuedMutation::Folders { id: crate::session::new_id(), operations };
    transport::push(&fixture.base_url, &profile.session, &row).expect("the server takes the request")
}

fn folder_operations(row: &CoreQueuedMutation) -> &[CoreFolderOperation] {
    match row {
        CoreQueuedMutation::Folders { operations, .. } => operations,
        other => panic!("not a version 4 row: {other:?}"),
    }
}

fn deletes_tab(row: &CoreQueuedMutation, id: &str) -> bool {
    matches!(folder_operations(row), [CoreFolderOperation::DeleteTab { id: deleted }] if deleted == id)
}

fn creates_tab(row: &CoreQueuedMutation, id: &str) -> bool {
    folder_operations(row)
        .iter()
        .any(|operation| matches!(operation, CoreFolderOperation::CreateTab { id: created, .. } if created == id))
}

fn folder_tabs(snapshot: &CoreSessionSnapshot, folder: &str) -> Vec<String> {
    snapshot
        .tabs
        .iter()
        .filter(|tab| tab.pinned_folder_id.as_deref() == Some(folder))
        .filter_map(|tab| tab.id.clone())
        .collect()
}

fn alive(state: &Inspection) -> HashSet<String> {
    state.tabs().into_iter().filter(|tab| !tab.deleted).map(|tab| tab.id).collect()
}

fn shown(profile: &mut Profile) -> Option<String> {
    profile.window().session.shown_tab().map(|tab| tab.id().to_owned())
}

/// The deleted events an answer names.
fn deleted_in(response: &openarc_core::sync::codec::CoreSyncPushResponse) -> HashSet<String> {
    response.events.iter().filter(|event| event.op == "delete").map(|event| event.entity_id.clone()).collect()
}

/// Closing the page of a Favorite changes nothing that syncs. Closing a pinned tab away from its pinned page puts
/// it back on that page under the same identity: when that cannot be saved, sync waits and the other device keeps
/// what it had; once it saves, the reset and the edit made meanwhile go up, the request goes out again unchanged
/// after its answer is lost and a restart, and no tab is deleted or archived anywhere.
#[test]
fn closing_a_pinned_tab_resets_it_to_its_page_and_keeps_its_identity() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-persistent-close");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let used = timestamp(now());
    let (home, away, favorite_url) = (
        "https://persistent-close.example/home",
        "https://persistent-close.example/away",
        "https://persistent-close.example/favorite",
    );
    send(
        &fixture,
        &first,
        vec![
            create_space("source", "Persistent Close"),
            NewTab {
                title: Some("Favorite title"),
                ..NewTab::new("favorite", CoreTabPlacement::App, favorite_url, &used)
            }
            .create(),
            NewTab {
                home: Some(home),
                title: Some("Pinned title"),
                ..NewTab::new("pinned", CoreTabPlacement::SpacePinned, away, &used)
            }
            .create(),
            NewTab::new("anchor", CoreTabPlacement::Temporary, "https://persistent-close.example/anchor", &used)
                .create(),
        ],
    );
    first.activate();
    second.activate();
    first.open_window();
    first.edit(|session| session.select_tab("anchor"));
    assert!(first.save_window());
    first.saved();
    second.pull();
    let before = first.stored();
    let ids = ids(&before.tabs);
    let initial = fixture.inspect(account);

    // The Favorite's page closes: the Favorite stays as it is, and nothing is queued or sent.
    assert!(first.edit(|session| session.close_tab("favorite")));
    assert!(first.save_window());
    assert_eq!(first.window().session.tab("favorite").map(|tab| tab.url().to_owned()).as_deref(), Some(favorite_url));
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert_eq!(first.window().tab_ids(), ids);
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    assert!(first.archive().is_empty());
    first.saved();
    let after_favorite = fixture.inspect(account);
    assert_eq!(after_favorite.event_count(), initial.event_count());
    assert_eq!(after_favorite.attempts().len(), initial.attempts().len());

    // The pinned tab closes while the store refuses the write.
    first.sql(
        "CREATE TRIGGER fail_persistent_home_reset BEFORE INSERT ON browser_sync_outbox \
         BEGIN SELECT RAISE(ABORT, 'injected persistent reset failure'); END",
    );
    assert!(first.edit(|session| session.close_tab("pinned")));
    let pinned = first.window().session.tab_record("pinned").expect("the pinned tab stays");
    assert!(pinned.url_string == home && pinned.pinned_url_string.as_deref() == Some(home));
    assert_eq!(first.window().tab_ids(), ids);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(!first.save_window());
    assert_eq!(stored_tab(&first.stored(), "pinned").url_string, away);
    assert!(first.queue().is_empty());
    assert!(first.edit(|session| session.set_user_title("anchor", "Edited while the reset waited")));
    assert!(!first.save_window());
    first.pull();
    first.saved();
    second.pull();
    let failed = fixture.inspect(account);
    assert_eq!(failed.event_count(), initial.event_count());
    assert_eq!(failed.attempts().len(), initial.attempts().len());
    assert_eq!(stored_tab(&second.stored(), "pinned").url_string, away);
    assert!(first.archive().is_empty());

    first.sql("DROP TRIGGER fail_persistent_home_reset");
    fixture.command("drop", &device.device_id);
    assert!(first.save_window());
    let pending = first.queue();
    assert_eq!(pending.len(), 1, "{pending:?}");
    let operations = folder_operations(&pending[0]);
    assert!(
        operations.iter().any(|operation| matches!(operation, CoreFolderOperation::PatchTab { id, fields }
            if id == "pinned" && fields.url_string.as_deref() == Some(home))),
        "{operations:?}"
    );
    assert!(
        operations.iter().any(|operation| matches!(operation, CoreFolderOperation::PatchTab { id, fields }
            if id == "anchor" && matches!(&fields.user_title_override,
                openarc_core::sync::model::CorePatch::Set { value } if value == "Edited while the reset waited"))),
        "{operations:?}"
    );
    assert!(!operations.iter().any(|operation| matches!(operation, CoreFolderOperation::DeleteTab { .. })));
    let reset = mutation_id(&pending[0]);
    // A later edit is a request of its own, behind the reset.
    assert!(first.edit(|session| session.set_user_title("anchor", "Later surviving edit")));
    assert!(first.save_window());
    let pending = first.queue();
    assert_eq!(pending.len(), 2, "{pending:?}");
    assert!(mutation_id(&pending[0]) == reset);
    let later = mutation_id(&pending[1]);
    let frozen = first.queued_payloads();
    assert_eq!(stored_tab(&first.stored(), "pinned").url_string, home);
    first.saved();
    second.pull();
    let sent = fixture.inspect(account);
    let lost = sent.attempts_of(&reset);
    let lost = lost.last().expect("the reset reached the server");
    assert!(lost.status == 201 && lost.protocol_version == 4);
    assert!(sent.tabs().iter().all(|tab| !tab.deleted && !tab.tombstoned));
    assert_eq!(stored_tab(&second.stored(), "pinned").url_string, home);
    assert_eq!(stored_tab(&second.stored(), "favorite").url_string, favorite_url);
    assert_eq!(first.queued_payloads(), frozen);
    assert!(second.archive().is_empty());

    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.open_window();
    reopened.activate();
    second.pull();
    let last = fixture.inspect(account);
    let retries = last.attempts_of(&reset);
    assert!(retries.len() >= 2 && retries.iter().all(|attempt| attempt.digest == lost.digest));
    assert!(last.attempts_of(&later).iter().any(|attempt| attempt.status == 201));
    let mut server_ids: Vec<String> = last.tabs().into_iter().map(|tab| tab.id).collect();
    server_ids.sort();
    assert_eq!(server_ids, ["anchor", "favorite", "pinned"]);
    assert!(last.tabs().iter().all(|tab| !tab.deleted && !tab.tombstoned));
    for profile in [&reopened, &second] {
        let snapshot = profile.stored();
        assert_eq!(super::ids(&snapshot.tabs), ids);
        let pinned = stored_tab(&snapshot, "pinned");
        assert!(pinned.url_string == home && pinned.pinned_url_string.as_deref() == Some(home));
        assert_eq!(pinned.user_title_override.as_deref(), Some("Pinned title"));
        let favorite = stored_tab(&snapshot, "favorite");
        assert!(favorite.url_string == favorite_url && favorite.placement == CoreTabPlacement::App);
        assert_eq!(stored_tab(&snapshot, "anchor").user_title_override.as_deref(), Some("Later surviving edit"));
        assert!(profile.queue().is_empty(), "{:?}", profile.queue());
        assert!(profile.archive().is_empty());
    }
    assert_eq!(reopened.window().tab_ids(), ids);
    assert_eq!(shown(&mut reopened).as_deref(), Some("anchor"));
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A pinned tab removed from its folder is deleted, not archived. Undo brings it back in its place under a new
/// identity, since the account has the old one as deleted; Redo removes that one, and Undo again brings a third.
/// The removal goes out again unchanged after its lost answer and a restart, stale creations of the two retired
/// identities are refused, and a fresh profile of either device reads only the last tab.
#[test]
fn removing_a_pinned_tab_and_undoing_it_never_brings_a_deleted_identity_back() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-persistent-removal");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let used = timestamp(now());
    let (home, away) = ("https://persistent-removal.example/home", "https://persistent-removal.example/current");
    let in_folder = |id: &'static str, url: &'static str| NewTab {
        folder: Some("folder"),
        ..NewTab::new(id, CoreTabPlacement::SpacePinned, url, &used)
    };
    let original = NewTab { home: Some(home), title: Some("Saved pinned title"), ..in_folder("pinned", away) };
    send(
        &fixture,
        &first,
        vec![
            create_space("source", "Persistent Removal"),
            CoreFolderOperation::CreateFolder {
                id: "folder".to_owned(),
                data: CoreSyncFolderCreate {
                    space_id: "source".to_owned(),
                    parent_folder_id: None,
                    title: "Folder".to_owned(),
                    system_image_name: None,
                    is_expanded: None,
                },
                before: None,
                after: None,
            },
            in_folder("left", "https://persistent-removal.example/left").create(),
            original.create(),
            in_folder("right", "https://persistent-removal.example/right").create(),
            NewTab::new("anchor", CoreTabPlacement::Temporary, "https://persistent-removal.example/anchor", &used)
                .create(),
        ],
    );
    first.activate();
    second.activate();
    first.open_window();
    first.edit(|session| session.select_tab("anchor"));
    assert!(first.save_window());
    first.saved();
    second.pull();
    assert_eq!(folder_tabs(&first.stored(), "folder"), ["left", "pinned", "right"]);

    fixture.command("drop", &device.device_id);
    assert!(first.edit(|session| session.remove_tab_with_undo("pinned")));
    assert!(first.window().session.tab("pinned").is_none());
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.save_window());
    assert!(first.archive().is_empty());
    let queue = first.queue();
    assert!(queue.len() == 1 && deletes_tab(&queue[0], "pinned"), "{queue:?}");
    let removal = mutation_id(&queue[0]);
    let removal_payloads = first.queued_payloads();
    first.saved();
    second.pull();
    let deleted = fixture.inspect(account);
    let lost = deleted.attempts_of(&removal);
    let lost = lost.last().expect("the removal reached the server");
    assert!(lost.status == 201 && deleted.tab("pinned").tombstoned);
    assert!(!super::ids(&second.stored().tabs).iter().any(|id| id == "pinned"));
    assert_eq!(first.queued_payloads(), removal_payloads);
    assert!(second.archive().is_empty());

    // Undo: the tab is back between its neighbours, as it was, under a new identity.
    let restored = first.undo_closed_tab(false).expect("Undo brings the tab back");
    assert_ne!(restored, "pinned");
    let check = |profile: &mut Profile, id: &str| {
        let record = profile.window().session.tab_record(id).expect("the restored tab");
        assert!(
            record.placement == CoreTabPlacement::SpacePinned && record.pinned_folder_id.as_deref() == Some("folder")
        );
        assert!(record.url_string == away && record.pinned_url_string.as_deref() == Some(home));
        assert_eq!(record.user_title_override.as_deref(), Some("Saved pinned title"));
        assert_eq!(profile.window().session.folder_tabs("folder"), ["left", id, "right"]);
    };
    check(&mut first, &restored);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.save_window());
    let restored_payloads = first.queued_payloads();
    assert_eq!(restored_payloads[..removal_payloads.len()], removal_payloads[..]);
    assert!(first.queue().iter().any(|row| creates_tab(row, &restored)), "{:?}", first.queue());
    assert!(first.archive().is_empty());

    // Redo removes it again; Undo brings a third identity.
    assert!(first.undo_closed_tab(true).is_none());
    assert!(first.window().session.tab(&restored).is_none());
    assert!(first.save_window());
    assert!(first.archive().is_empty());
    let last_tab = first.undo_closed_tab(false).expect("Undo brings the tab back again");
    assert!(last_tab != restored && last_tab != "pinned");
    check(&mut first, &last_tab);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.save_window());
    let pending = first.queue();
    assert_eq!(pending.len(), 4, "{pending:?}");
    assert!(deletes_tab(&pending[2], &restored), "{:?}", pending[2]);
    assert!(creates_tab(&pending[3], &last_tab), "{:?}", pending[3]);
    let frozen = first.queued_payloads();
    assert_eq!(frozen[..restored_payloads.len()], restored_payloads[..]);
    first.saved();
    assert_eq!(first.queued_payloads(), frozen);
    assert!(first.archive().is_empty());

    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.activate();
    second.pull();
    let converged = fixture.inspect(account);
    let retries = converged.attempts_of(&removal);
    assert!(retries.len() >= 2 && retries.iter().all(|attempt| attempt.digest == lost.digest));
    assert!(converged.tab("pinned").tombstoned && converged.tab(&restored).tombstoned);
    assert_eq!(alive(&converged), id_set(["left", "right", "anchor", last_tab.as_str()]));

    // A device that still thinks the two retired tabs exist cannot create them again.
    let stale = send(&fixture, &second, vec![original.create(), NewTab { id: &restored, ..original }.create()]);
    assert_eq!(stale.outcomes.len(), 2);
    assert!(stale.outcomes.iter().all(|outcome| outcome.status == CoreSyncOutcomeStatus::Deleted), "{stale:?}");
    assert_eq!(deleted_in(&stale), id_set(["pinned", restored.as_str()]));
    assert_eq!(fixture.inspect(account).event_count(), converged.event_count());
    reopened.suspend();
    second.suspend();

    // Both devices read the account into empty profiles: neither old identity nor any Archive entry appears.
    for device in &account.devices {
        let mut fresh = Profile::open_database(&fixture, device, &scratch.0, &format!("fresh-{}", device.device_id));
        fresh.activate();
        let snapshot = fresh.stored();
        assert_eq!(folder_tabs(&snapshot, "folder"), ["left", last_tab.as_str(), "right"]);
        let recovered = stored_tab(&snapshot, &last_tab);
        assert!(
            recovered.placement == CoreTabPlacement::SpacePinned && recovered.space_id.as_deref() == Some("source")
        );
        assert!(recovered.url_string == away && recovered.pinned_url_string.as_deref() == Some(home));
        assert_eq!(recovered.user_title_override.as_deref(), Some("Saved pinned title"));
        assert!(!super::ids(&snapshot.tabs).iter().any(|id| id == "pinned" || *id == restored));
        let folders: Vec<String> =
            snapshot.pinned_tab_folders.iter().flatten().map(|folder| folder.id.clone()).collect();
        assert_eq!(folders, ["folder"]);
        assert!(fresh.queue().is_empty() && fresh.archive().is_empty());
        assert_eq!(fresh.pull_version(), 7);
        fresh.suspend();
    }
    fixture.complete(account);
}

/// A Today tab the person closes goes to this device's Archive in the write that deletes it for the account: a
/// write that fails leaves the tab and sends nothing. Undo takes it back out of the Archive under a new identity,
/// Redo archives that one, Undo again brings a third. The deletion goes out again unchanged after its lost answer
/// and a restart, the other device never sees an Archive entry, and stale edits of the two retired identities are
/// refused.
#[test]
fn a_closed_tab_goes_to_the_archive_and_undo_brings_it_back_under_a_new_identity() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-confirmed-close");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let used = timestamp(now());
    let closing_url = "https://confirmed-close.example/closed";
    send(
        &fixture,
        &first,
        vec![
            create_space("source", "Confirmed Close"),
            NewTab {
                home: Some("https://confirmed-close.example/home"),
                ..NewTab::new("anchor", CoreTabPlacement::SpacePinned, "https://confirmed-close.example/anchor", &used)
            }
            .create(),
            NewTab {
                title: Some("Saved close title"),
                ..NewTab::new("closed", CoreTabPlacement::Temporary, closing_url, &used)
            }
            .create(),
        ],
    );
    first.activate();
    second.activate();
    first.open_window();
    first.edit(|session| {
        session.select_tab("closed");
        // What its page reports: the page title is this device's alone.
        session.set_title("closed", "Latest live page title");
    });
    assert!(first.save_window());
    first.saved();
    second.pull();
    let initial = first.stored();
    let before = fixture.inspect(account);

    // The store refuses the write: the tab stays, and nothing is archived, queued or sent.
    first.sql(
        "CREATE TRIGGER fail_confirmed_close BEFORE INSERT ON browser_sync_outbox \
         BEGIN SELECT RAISE(ABORT, 'injected close failure'); END",
    );
    assert!(first.close_to_archive("closed", true).is_none());
    assert_eq!(first.window().tab_ids().into_iter().collect::<HashSet<_>>(), id_set(["anchor", "closed"]));
    assert_eq!(synced_records(&first.stored()), synced_records(&initial));
    assert!(first.archive().is_empty() && first.queue().is_empty());
    first.sql("DROP TRIGGER fail_confirmed_close");
    assert!(first.save_window(), "the window has nothing the store lacks");
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    first.pull();
    second.pull();
    let after_failure = fixture.inspect(account);
    assert_eq!(after_failure.event_count(), before.event_count());
    assert_eq!(after_failure.attempts().len(), before.attempts().len());
    assert_eq!(tab_list(&second.stored()), tab_list(&initial));

    fixture.command("drop", &device.device_id);
    let first_entry = first.close_to_archive("closed", true).expect("the close is stored");
    assert_eq!(first.window().tab_ids(), ["anchor"]);
    let queue = first.queue();
    assert!(queue.len() == 1 && deletes_tab(&queue[0], "closed"), "{queue:?}");
    let deletion = queue[0].clone();
    let archive = first.archive();
    assert_eq!(archive.len(), 1);
    assert!(archive[0].id == first_entry && archive[0].tab.id.as_deref() == Some("closed"));
    assert!(archive[0].tab.url_string == closing_url);
    assert_eq!(archive[0].tab.user_title_override.as_deref(), Some("Saved close title"));
    assert_eq!(archive[0].title.as_deref(), Some("Saved close title"));
    let deletion_payloads = first.queued_payloads();
    first.saved();
    second.pull();
    let closed = fixture.inspect(account);
    let lost = closed.attempts_of(&mutation_id(&deletion));
    let lost = lost.last().expect("the deletion reached the server");
    assert!(lost.status == 201 && lost.protocol_version == 4);
    assert!(closed.tab("closed").tombstoned);
    assert_eq!(ids(&second.stored().tabs), ["anchor"]);
    assert!(second.archive().is_empty(), "a closed tab's Archive entry is this device's alone");
    assert_eq!(first.queued_payloads(), deletion_payloads);

    // Undo while the store refuses the write: the entry stays in the Archive and no tab appears.
    let closed_snapshot = synced_records(&first.stored());
    first.sql(
        "CREATE TRIGGER fail_confirmed_undo BEFORE INSERT ON browser_sync_outbox \
         BEGIN SELECT RAISE(ABORT, 'injected Undo failure'); END",
    );
    assert!(first.undo_closed_tab(false).is_none());
    assert_eq!(first.window().tab_ids(), ["anchor"]);
    assert_eq!(synced_records(&first.stored()), closed_snapshot);
    assert_eq!(first.archive().len(), 1);
    assert_eq!(first.queued_payloads(), deletion_payloads);
    first.sql("DROP TRIGGER fail_confirmed_undo");

    // The Undo step is spent, and the tab is still in the Archive: it comes back from there.
    let entry = first.archive().remove(0);
    let undone = first.restore_from_archive(&entry).expect("the restore is stored").expect("a restored tab");
    assert!(undone != "closed");
    let record = first.window().session.tab_record(&undone).expect("the restored tab");
    assert!(record.url_string == closing_url && record.user_title_override.as_deref() == Some("Saved close title"));
    assert_eq!(shown(&mut first).as_deref(), Some(undone.as_str()));
    assert!(first.archive().is_empty());
    let restoration = first.queue().into_iter().find(|row| creates_tab(row, &undone)).expect("the restoration row");
    let restored_payloads = first.queued_payloads();
    assert_eq!(restored_payloads[..deletion_payloads.len()], deletion_payloads[..]);

    // The person closes the restored tab: a new Archive entry. Undo brings a third identity.
    let second_entry = first.close_to_archive(&undone, true).expect("the second close is stored");
    let archive = first.archive();
    assert_eq!(archive.len(), 1);
    assert!(archive[0].id == second_entry && second_entry != first_entry);
    assert_eq!(archive[0].tab.id.as_deref(), Some(undone.as_str()));
    assert!(archive[0].tab.url_string == closing_url);
    assert_eq!(first.window().tab_ids(), ["anchor"]);
    let redo_deletion = first.queue().into_iter().find(|row| deletes_tab(row, &undone)).expect("the second deletion");
    let last_tab = first.undo_closed_tab(false).expect("Undo brings the tab back");
    assert!(last_tab != undone && last_tab != "closed");
    let record = first.window().session.tab_record(&last_tab).expect("the tab");
    assert!(record.url_string == closing_url && record.user_title_override.as_deref() == Some("Saved close title"));
    assert_eq!(shown(&mut first).as_deref(), Some(last_tab.as_str()));
    assert!(first.archive().is_empty());
    let last_restoration =
        first.queue().into_iter().find(|row| creates_tab(row, &last_tab)).expect("the last restoration row");
    let frozen = first.queued_payloads();
    assert_eq!(frozen[..restored_payloads.len()], restored_payloads[..]);
    first.saved();
    assert_eq!(first.queued_payloads(), frozen);

    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.open_window();
    reopened.activate();
    second.pull();
    let converged = fixture.inspect(account);
    let retries = converged.attempts_of(&mutation_id(&deletion));
    assert!(retries.len() >= 2 && retries.iter().all(|attempt| attempt.digest == lost.digest));
    for row in [&restoration, &redo_deletion, &last_restoration] {
        assert!(converged.attempts_of(&mutation_id(row)).iter().any(|attempt| attempt.status == 201), "{row:?}");
    }
    assert!(reopened.queue().is_empty(), "{:?}", reopened.queue());
    for profile in [&reopened, &second] {
        let snapshot = profile.stored();
        let tab = stored_tab(&snapshot, &last_tab);
        assert!(tab.url_string == closing_url && tab.user_title_override.as_deref() == Some("Saved close title"));
        assert!(!ids(&snapshot.tabs).iter().any(|id| id == "closed" || *id == undone));
        assert!(profile.archive().is_empty());
    }
    assert_eq!(shown(&mut reopened).as_deref(), Some(last_tab.as_str()));

    // The two deletions again from the other device, and stale edits of the retired identities: nothing new.
    let receipt = transport::push(&fixture.base_url, &second.session, &deletion).expect("the receipt");
    assert!(deleted_in(&receipt).contains("closed"));
    let redo_receipt = transport::push(&fixture.base_url, &second.session, &redo_deletion).expect("the receipt");
    assert!(deleted_in(&redo_receipt).contains(&undone));
    let patch = |id: &str, url: &str| CoreFolderOperation::PatchTab {
        id: id.to_owned(),
        fields: CoreSyncTabPatch { url_string: Some(url.to_owned()), ..Default::default() },
    };
    let stale = send(
        &fixture,
        &second,
        vec![
            patch("closed", "https://confirmed-close.example/stale"),
            patch(&undone, "https://confirmed-close.example/stale-undo"),
        ],
    );
    assert_eq!(stale.outcomes.len(), 2);
    assert!(stale.outcomes.iter().all(|outcome| outcome.status == CoreSyncOutcomeStatus::Deleted), "{stale:?}");
    assert_eq!(deleted_in(&stale), id_set(["closed", undone.as_str()]));
    reopened.pull();
    second.pull();
    let last = fixture.inspect(account);
    assert_eq!(last.event_count(), converged.event_count(), "old deletions and stale edits add no event");
    assert!(last.tab("closed").tombstoned && last.tab(&undone).tombstoned);
    assert_eq!(alive(&last), id_set(["anchor", last_tab.as_str()]));
    assert!(reopened.archive().is_empty());
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A Today tab the account expires (a version 5 request the service queues) leaves the window and comes to both
/// devices' Archives as the same entry. Restoring it here stores a new tab and takes the entry in one write: a
/// write that fails leaves both. The restoration goes out again unchanged after its lost answer and a restart, the
/// other device gets the new tab, and the expiry sent again restores or archives nothing twice.
#[test]
fn a_tab_the_account_expired_is_restored_from_the_archive_once() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-archive-restore");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let saved_url = "https://desktop-archive.example/saved";
    send(
        &fixture,
        &first,
        vec![
            create_space("source", "Desktop Archive"),
            NewTab {
                home: Some("https://desktop-archive.example/home"),
                ..NewTab::new(
                    "anchor",
                    CoreTabPlacement::SpacePinned,
                    "https://desktop-archive.example/anchor",
                    "2030-03-17T17:46:40Z",
                )
            }
            .create(),
            NewTab {
                page_title: Some("Canonical page title"),
                title: Some("Saved title"),
                ..NewTab::new("expired", CoreTabPlacement::Temporary, saved_url, LONG_AGO)
            }
            .create(),
        ],
    );
    first.activate();
    second.activate();
    assert!(first.pull_version() == 7 && second.pull_version() == 7);
    first.open_window();
    first.edit(|session| session.select_tab("anchor"));
    assert!(first.save_window());
    first.saved();

    // The account expires the tab: a conditional request on the row as the server has it.
    let current = transport::pull(&fixture.base_url, &first.session, 0, 5).expect("the log");
    let source = current
        .events
        .iter()
        .rev()
        .find(|event| event.entity_id == "expired" && event.op == "upsert")
        .expect("the tab's row");
    let expiry_id = first
        .service
        .enqueue_expiry(vec![openarc_core::sync::model::CoreSyncExpiryOperation {
            entity_id: "expired".to_owned(),
            expected_server_seq: source.server_seq,
            inactive_for_seconds: 43_200,
        }])
        .expect("the service queues it")
        .expect("a row");
    let expiry = first.queue().remove(0);
    assert!(matches!(expiry, CoreQueuedMutation::Expiry { .. }) && mutation_id(&expiry) == expiry_id, "{expiry:?}");
    first.settle();
    second.pull();
    let archive = first.archive();
    assert_eq!(archive.len(), 1);
    let entry = archive[0].clone();
    assert!(entry.tab.id.as_deref() == Some("expired") && entry.tab.url_string == saved_url);
    assert_eq!(entry.tab.user_title_override.as_deref(), Some("Saved title"));
    assert_eq!(entry.title.as_deref(), Some("Canonical page title"));
    let other = second.archive();
    assert!(other.len() == 1 && other[0].id == entry.id && other[0].tab.url_string == saved_url);
    assert_eq!(first.window().tab_ids(), ["anchor"]);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));

    // A restore whose write fails takes nothing out of the Archive and puts no tab in the window.
    first.sql(
        "CREATE TRIGGER fail_desktop_archive_restore BEFORE INSERT ON browser_tabs WHEN NEW.id != 'anchor' \
         BEGIN SELECT RAISE(ABORT, 'injected restore failure'); END",
    );
    assert!(first.restore_from_archive(&entry).is_err());
    assert_eq!(first.window().tab_ids(), ["anchor"]);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert_eq!(first.archive().len(), 1);
    assert!(first.queue().is_empty());
    first.sql("DROP TRIGGER fail_desktop_archive_restore");

    fixture.command("drop", &device.device_id);
    let restored = first.restore_from_archive(&entry).expect("the restore is stored").expect("a restored tab");
    assert_ne!(restored, "expired");
    let record = first.window().session.tab_record(&restored).expect("the restored tab");
    assert!(record.url_string == saved_url && record.user_title_override.as_deref() == Some("Saved title"));
    assert_eq!(shown(&mut first).as_deref(), Some(restored.as_str()));
    let anchor = first.window().session.tab_record("anchor").expect("the anchor");
    assert_eq!(anchor.pinned_url_string.as_deref(), Some("https://desktop-archive.example/home"));
    assert!(first.archive().is_empty());
    let restore_queue = first.queue();
    assert!(restore_queue.len() == 1 && creates_tab(&restore_queue[0], &restored), "{restore_queue:?}");
    let frozen = first.queued_payloads();
    assert_eq!(ids(&first.stored().tabs).iter().filter(|id| **id == restored).count(), 1);
    // The entry is gone: a second restore finds nothing.
    assert!(!matches!(first.restore_from_archive(&entry), Ok(Some(_))));
    assert_eq!(first.window().tab_ids().len(), 2);
    assert_eq!(first.queued_payloads(), frozen);

    first.saved();
    let lost_state = fixture.inspect(account);
    let lost = lost_state.attempts_of(&mutation_id(&restore_queue[0]));
    let lost = lost.last().expect("the restoration reached the server");
    assert!(lost.status == 201 && lost.protocol_version == 4);
    assert_eq!(first.queued_payloads(), frozen);
    second.pull();
    let other = second.stored();
    let arrived = stored_tab(&other, &restored);
    assert!(arrived.url_string == saved_url && arrived.user_title_override.as_deref() == Some("Saved title"));
    assert!(!ids(&other.tabs).iter().any(|id| id == "expired"));

    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.open_window();
    assert_eq!(shown(&mut reopened).as_deref(), Some(restored.as_str()));
    reopened.activate();
    let after_retry = fixture.inspect(account);
    let retries = after_retry.attempts_of(&mutation_id(&restore_queue[0]));
    assert!(retries.len() >= 2 && retries.iter().all(|attempt| attempt.digest == lost.digest));
    assert_eq!(after_retry.event_count(), lost_state.event_count());
    assert_eq!(after_retry.receipt_count(), lost_state.receipt_count());
    assert!(reopened.queue().is_empty() && reopened.archive().is_empty());

    // The expiry again, from either device: the same receipt, and nothing changes anywhere.
    let receipt = transport::push(&fixture.base_url, &reopened.session, &expiry).expect("the receipt");
    let replay = transport::push(&fixture.base_url, &second.session, &expiry).expect("the receipt");
    assert_eq!(format!("{receipt:?}"), format!("{replay:?}"));
    assert_eq!(receipt.outcomes.first().map(|outcome| outcome.status), Some(CoreSyncOutcomeStatus::Applied));
    reopened.pull();
    second.pull();
    assert!(reopened.archive().is_empty());
    let tabs = reopened.window().tab_ids();
    assert!(tabs.iter().filter(|id| **id == restored).count() == 1 && !tabs.iter().any(|id| id == "expired"));
    let last = fixture.inspect(account);
    assert_eq!(last.event_count(), after_retry.event_count());
    assert_eq!(last.receipt_count(), after_retry.receipt_count());
    assert!(last.tab("expired").tombstoned);
    assert_eq!(alive(&last), id_set(["anchor", restored.as_str()]));
    let stored = reopened.stored();
    assert!(ids(&stored.tabs).iter().filter(|id| **id == restored).count() == 1);
    assert!(!ids(&stored.tabs).iter().any(|id| id == "expired"));
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// Settings turn automatic archiving on for the account: the next step finds the Today tab nobody used for that
/// long, keeps the tab the window shows, and queues a conditional request. Until its receipt comes the tab stays in
/// the window and nothing is archived. Turning the setting off and quitting does not drop the request the server
/// may already have applied: it goes out again unchanged after the restart, the tab then leaves the window and
/// comes to both Archives, and restoring it makes a new tab on both devices.
#[test]
fn the_archiving_setting_expires_an_unused_tab_and_its_request_survives_off_and_a_restart() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-auto-archive");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let started = now();
    send(
        &fixture,
        &first,
        vec![
            create_space("source", "Desktop automatic Archive"),
            NewTab {
                home: Some("https://desktop-auto.example/home"),
                ..NewTab::new("pinned", CoreTabPlacement::SpacePinned, "https://desktop-auto.example/pinned", LONG_AGO)
            }
            .create(),
            NewTab::new("selected", CoreTabPlacement::Temporary, "https://desktop-auto.example/selected", LONG_AGO)
                .create(),
            NewTab {
                page_title: Some("Old page"),
                title: Some("Retained title"),
                ..NewTab::new("expired", CoreTabPlacement::Temporary, "https://desktop-auto.example/expired", LONG_AGO)
            }
            .create(),
        ],
    );
    first.activate();
    second.activate();
    first.open_window();
    first.edit(|session| {
        session.set_viewing(true);
        session.select_tab("selected");
    });
    assert!(first.save_window());
    first.saved();
    assert!(!first.store.load_automatic_tab_archival_settings().expect("the setting").enabled);
    first.pull();
    let state = first.inputs().expiry.expect("the window keeps the profile's session");
    assert!(state.inactive_for_seconds.is_none() && state.protected_tab_ids == ["selected"], "{state:?}");
    let refreshed = first.stored();
    assert!(stored_tab(&refreshed, "selected").last_activity_timestamp.is_some_and(|used| used >= started.floor()));
    assert_eq!(stored_tab(&refreshed, "expired").last_activity_timestamp, Some(946_684_800.));
    assert!(first.queue().is_empty(), "{:?}", first.queue());

    // The server commits; the answer is held. Only the setting drives this: a finished pull, the scan for tabs
    // that may expire, the queued request.
    fixture.command("hold", &device.device_id);
    first.store.save_automatic_tab_archival(true, "12h".to_owned()).expect("the setting saves");
    first.service.request_expiry_sweep();
    let context = first.service.current_context().expect("signed in");
    first.service.request_pull(context);
    let held = first.process_in_background();
    fixture.wait_until(account, "the answer", |state| state.names("heldDeviceIDs").contains(&device.device_id));
    let queued = first.queue();
    assert_eq!(queued.len(), 1, "{queued:?}");
    let attempted = queued[0].clone();
    let CoreQueuedMutation::Expiry { operations, .. } = &attempted else { panic!("not an expiry: {attempted:?}") };
    assert!(
        operations.len() == 1 && operations[0].entity_id == "expired" && operations[0].inactive_for_seconds == 43_200
    );
    let attempted_id = mutation_id(&attempted);
    assert!(!first.store.automatic_expiry_needs_validation(attempted_id.clone(), first.owner.clone()).expect("read"));
    let frozen = first.queued_payloads();
    let accepted = fixture.inspect(account);
    let last_attempt = accepted.attempts().pop().expect("an attempt");
    assert!(last_attempt.protocol_version == 5 && last_attempt.status == 201);
    assert!(accepted.tab("expired").tombstoned && !accepted.tab("selected").deleted);
    assert_eq!(first.window().tab_ids().into_iter().collect::<HashSet<_>>(), id_set(["pinned", "selected", "expired"]));
    assert!(first.archive().is_empty(), "nothing is archived before the receipt");
    assert_eq!(shown(&mut first).as_deref(), Some("selected"));

    // Off, and the app quits with the answer still held: the request stays.
    first.store.save_automatic_tab_archival(false, "12h".to_owned()).expect("the setting saves");
    assert_eq!(first.queued_payloads(), frozen);
    first.service.account_session_did_change(None);
    fixture.command("release", &device.device_id);
    first.finish(held);
    assert_eq!(first.queued_payloads(), frozen);
    drop(first);

    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    reopened.open_window();
    let settings = reopened.store.load_automatic_tab_archival_settings().expect("the setting");
    assert!(!settings.enabled && settings.lifetime.as_deref() == Some("12h"));
    assert_eq!(shown(&mut reopened).as_deref(), Some("selected"));
    reopened.activate();
    second.pull();
    let after_retry = fixture.inspect(account);
    let attempts = after_retry.attempts_of(&attempted_id);
    assert!(attempts.len() >= 2, "sent {} times", attempts.len());
    assert_eq!(attempts.iter().map(|attempt| attempt.digest.as_str()).collect::<HashSet<_>>().len(), 1);
    assert!(attempts.iter().all(|attempt| attempt.protocol_version == 5 && attempt.status == 201));
    assert_eq!(after_retry.event_count(), accepted.event_count());
    assert_eq!(after_retry.receipt_count(), accepted.receipt_count());
    assert!(reopened.queue().is_empty(), "{:?}", reopened.queue());
    assert_eq!(reopened.window().tab_ids(), ["pinned", "selected"]);
    assert_eq!(shown(&mut reopened).as_deref(), Some("selected"));
    let archive = reopened.archive();
    assert_eq!(archive.len(), 1);
    let entry = archive[0].clone();
    assert!(entry.tab.id.as_deref() == Some("expired"));
    assert_eq!(entry.tab.user_title_override.as_deref(), Some("Retained title"));
    let other = second.archive();
    assert!(other.len() == 1 && other[0].id == entry.id);

    // Restored from the Archive: a new tab here and on the other device, and the entry is gone.
    let fresh = reopened.restore_from_archive(&entry).expect("the restore is stored").expect("a restored tab");
    assert_ne!(fresh, "expired");
    reopened.saved();
    second.pull();
    for profile in [&reopened, &second] {
        let snapshot = profile.stored();
        let tab = stored_tab(&snapshot, &fresh);
        assert!(tab.url_string == entry.tab.url_string);
        assert_eq!(tab.user_title_override.as_deref(), Some("Retained title"));
        assert!(!ids(&snapshot.tabs).iter().any(|id| id == "expired"));
    }
    assert!(reopened.window().session.tab("selected").is_some());
    assert!(reopened.archive().is_empty());

    // The same request again from both devices changes nothing.
    let before_replay = fixture.inspect(account);
    let receipt = transport::push(&fixture.base_url, &reopened.session, &attempted).expect("the receipt");
    let replay = transport::push(&fixture.base_url, &second.session, &attempted).expect("the receipt");
    assert_eq!(format!("{receipt:?}"), format!("{replay:?}"));
    assert!(receipt.outcomes.len() == 1 && receipt.outcomes[0].status == CoreSyncOutcomeStatus::Applied);
    reopened.pull();
    second.pull();
    let last = fixture.inspect(account);
    assert_eq!(last.event_count(), before_replay.event_count());
    assert_eq!(last.receipt_count(), before_replay.receipt_count());
    assert!(last.tab("expired").tombstoned);
    assert_eq!(alive(&last), id_set(["pinned", "selected", fresh.as_str()]));
    let expiries: HashSet<String> = last
        .attempts()
        .into_iter()
        .filter(|attempt| attempt.protocol_version == 5)
        .map(|attempt| attempt.mutation_id)
        .collect();
    assert_eq!(expiries, id_set([attempted_id.as_str()]));
    assert!(!reopened.store.load_automatic_tab_archival_settings().expect("the setting").enabled);
    assert!(reopened.archive().is_empty());
    assert_eq!(ids(&reopened.stored().tabs).iter().filter(|id| **id == fresh).count(), 1);
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A profile without an account archives its expired Today tab by itself. While a write of its session fails,
/// turning sync on is refused, so the account is never given a session the store does not hold; an archive write
/// that fails leaves the tab. Once it is archived, the first sign-in gives the account only the tabs that are
/// left: the archived one is never created or deleted there, the seed goes out again unchanged after its lost
/// answer and a restart, and the Archive entry stays on this device alone.
#[test]
fn a_tab_archived_before_the_first_sign_in_never_reaches_the_account() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("desktop-local-auto-archive");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open_local(&fixture, device, &scratch.0, &device.device_id);
    let used = now() - 40. * 86_400.;
    let mut local = session(
        vec![space("source", "Local", "globe")],
        Vec::new(),
        vec![pinned("pinned", "source", None), tab("active", "source"), tab("expired", "source")],
    );
    for (tab, url) in local.tabs.iter_mut().zip(["pinned", "active", "expired"]) {
        tab.url_string = format!("https://local-expiry.example/{url}");
        tab.pinned_url_string = tab.pinned_url_string.as_ref().map(|_| tab.url_string.clone());
        tab.last_activity_timestamp = Some(used);
    }
    local.tabs[2].user_title_override = Some("Local expired title".to_owned());
    if let Some(spaces) = &mut local.spaces {
        spaces[0].selected_tab_index = Some(1);
    }
    first.storage.save(local).expect("the local session");
    first.open_window();
    assert_eq!(shown(&mut first).as_deref(), Some("active"));
    assert!(first.store.sync_owner().expect("read").is_none());
    let before = first.stored();
    let expired_record = stored_tab(&before, "expired");

    // The window's own sweep, after thirty days: the tab nobody used, not the one it shows.
    let sweep = |profile: &mut Profile| {
        let session = &profile.window().session;
        let visible = session.shown_tab().map(|tab| session.split_panes(tab.id())).unwrap_or_default();
        session.expired_today_tabs(&visible, 30 * 86_400, now(), 100)
    };
    assert_eq!(sweep(&mut first), ["expired"]);
    first.sql(
        "CREATE TRIGGER fail_local_automatic_archive BEFORE INSERT ON browser_tab_archive \
         BEGIN SELECT RAISE(ABORT, 'injected local automatic Archive failure'); END",
    );
    assert!(first.close_to_archive("expired", false).is_none());
    assert!(first.window().session.tab("expired").is_some(), "the tab stays when its Archive entry cannot be written");
    assert_eq!(synced_records(&first.stored()), synced_records(&before));
    assert!(first.archive().is_empty());
    assert_eq!(shown(&mut first).as_deref(), Some("active"));

    // A session that cannot be saved: sync cannot be turned on over it.
    first.sql(
        "CREATE TRIGGER fail_local_session BEFORE INSERT ON browser_spaces \
         BEGIN SELECT RAISE(ABORT, 'injected local session failure'); END",
    );
    assert!(first.edit(|session| session.set_user_title("active", "Survivor edited during local recovery")));
    assert!(!first.save_window());
    assert!(matches!(
        first.service.enable_sync(first.session.clone()),
        Err(openarc_core::sync::service::CoreSyncServiceError::LocalPersistenceBlocked)
    ));
    assert!(first.store.sync_owner().expect("read").is_none());
    assert_eq!(synced_records(&first.stored()), synced_records(&before));
    first.sign_in();
    first.pull();
    let blocked = fixture.inspect(account);
    assert!(blocked.attempts().is_empty() && blocked.tabs().is_empty());
    assert!(blocked.event_count() == 0 && blocked.receipt_count() == 0);
    assert!(blocked.rows("observedPulls").is_empty());
    first.suspend();

    first.sql("DROP TRIGGER fail_local_session");
    first.sql("DROP TRIGGER fail_local_automatic_archive");
    assert!(first.save_window());
    assert_eq!(sweep(&mut first), ["expired"]);
    let entry_id = first.close_to_archive("expired", false).expect("the tab is archived");
    assert!(first.store.sync_owner().expect("read").is_none());
    let recovered = first.stored();
    assert_eq!(ids(&recovered.tabs), ["pinned", "active"]);
    assert_eq!(
        stored_tab(&recovered, "active").user_title_override.as_deref(),
        Some("Survivor edited during local recovery")
    );
    let archive = first.archive();
    assert_eq!(archive.len(), 1);
    let entry = archive[0].clone();
    assert!(entry.id == entry_id && entry.tab.url_string == expired_record.url_string);
    assert_eq!(entry.tab.user_title_override.as_deref(), Some("Local expired title"));
    assert_eq!(entry.closed_by, Some(openarc_core::sync::model::CoreTabArchiveCloseKind::Automatic));
    // A tab that expired has no Undo: only the rename has.
    assert_eq!(first.window().session.undo_name(false), Some("browser.undo.rename_action"));

    // The first sign-in gives the account the two tabs that are left; its answer is lost.
    fixture.command("drop", &device.device_id);
    first.bind();
    assert!(first.store.sync_owner().expect("read").is_some());
    let seed = first.queue();
    assert_eq!(seed.len(), 1, "{seed:?}");
    let CoreQueuedMutation::Legacy { changes, .. } = &seed[0] else { panic!("not a version 2 row: {seed:?}") };
    let seeded: Vec<&str> = changes
        .iter()
        .filter(|change| change.entity_type == CoreSyncEntityType::Tab)
        .map(|change| change.entity_id.as_str())
        .collect();
    assert_eq!(seeded, ["pinned", "active"]);
    assert!(
        !changes.iter().any(|change| {
            change.entity_id == "expired" || change.op == openarc_core::sync::model::CoreSyncOp::Delete
        })
    );
    let seed_id = mutation_id(&seed[0]);
    let frozen = first.queued_payloads();
    first.activate();
    let sent = fixture.inspect(account);
    let lost = sent.attempts_of(&seed_id);
    let lost = lost.last().expect("the seed reached the server");
    assert!(lost.status == 201 && lost.protocol_version == 2);
    assert_eq!(first.queued_payloads(), frozen);
    assert_eq!(shown(&mut first).as_deref(), Some("active"));

    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    assert_eq!(ids(&second.stored().tabs), ["pinned", "active"]);
    assert!(second.archive().is_empty());
    first.suspend();
    drop(first);
    fixture.command("release", &device.device_id);
    let mut reopened = Profile::open(&fixture, device, &scratch.0);
    assert_eq!(reopened.queued_payloads(), frozen);
    assert!(reopened.archive().len() == 1 && reopened.archive()[0].id == entry.id);
    reopened.activate();
    second.pull();
    let last = fixture.inspect(account);
    let retries = last.attempts_of(&seed_id);
    assert!(retries.len() >= 2 && retries.iter().all(|attempt| attempt.digest == lost.digest));
    let mut server_ids: Vec<String> = last.tabs().into_iter().map(|tab| tab.id).collect();
    server_ids.sort();
    assert_eq!(server_ids, ["active", "pinned"]);
    assert!(last.tabs().iter().all(|tab| !tab.deleted && !tab.tombstoned));
    for profile in [&reopened, &second] {
        assert_eq!(profile.pull_version(), 7);
        assert!(profile.queue().is_empty(), "{:?}", profile.queue());
        let snapshot = profile.stored();
        assert_eq!(ids(&snapshot.tabs), ["pinned", "active"]);
        assert_eq!(
            stored_tab(&snapshot, "active").user_title_override.as_deref(),
            Some("Survivor edited during local recovery")
        );
    }
    assert!(reopened.archive().len() == 1 && reopened.archive()[0].id == entry.id);
    assert!(second.archive().is_empty());
    reopened.suspend();
    second.suspend();
    fixture.complete(account);
}
