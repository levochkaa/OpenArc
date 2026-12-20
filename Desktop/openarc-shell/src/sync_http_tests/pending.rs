//! A window's moves, deletions and navigations against what another device does meanwhile, and a session that
//! cannot be saved.

use openarc_core::sync::model::{CoreQueuedMutation, CoreSemanticOperation, CoreTabPlacement};

use super::*;

fn semantic(row: &CoreQueuedMutation) -> &[CoreSemanticOperation] {
    match row {
        CoreQueuedMutation::Semantic { operations, .. } => operations,
        other => panic!("not a version 3 row: {other:?}"),
    }
}

/// The row moves `id` within Today of `source`, between `after` and `before`.
fn moves_tab(row: &CoreQueuedMutation, id: &str, before: &str, after: &str) -> bool {
    semantic(row).iter().any(|operation| {
        matches!(operation, CoreSemanticOperation::MoveTabs { ids, destination, before_id, after_id }
            if ids.as_slice() == [id]
                && destination.space_id == "source"
                && destination.placement == CoreTabPlacement::Temporary
                && before_id.as_deref() == Some(before)
                && after_id.as_deref() == Some(after))
    })
}

/// A tab dragged within its Space here while another device moved the same tab to another Space and renamed it:
/// the tab keeps its identity and the other device's title, and is where the later of the two moves put it, on
/// both devices and on the server. Run with either device first.
fn a_window_drop_against_a_move_elsewhere(local_first: bool) {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account(if local_first { "explicit-local-first" } else { "explicit-remote-first" });
    let scratch = Scratch::new();
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    first.activate();
    first.save_and_send(two_spaces(&["a", "b", "c"], &["anchor"], &[]));
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    first.suspend();
    second.suspend();

    // The window's own drop: a goes between b and c, and the window stays on the tab it showed.
    first.open_window();
    let shown = first.edit(|session| {
        session.select_space("source");
        let shown = session.shown_tab().map(|tab| tab.id().to_owned());
        assert!(session.move_tab_before("a", "c"));
        assert_eq!(session.shown_tab().map(|tab| tab.id().to_owned()), shown);
        shown
    });
    assert!(shown.is_some());
    assert!(first.save_window());
    let local = first.queue();
    assert_eq!(local.len(), 1, "{local:?}");
    assert!(moves_tab(&local[0], "a", "c", "b"), "{local:?}");
    assert_eq!(ids(&first.stored().tabs), ["b", "a", "c", "anchor"]);

    // Elsewhere a went to the other Space and got a title.
    second.open_window();
    second.edit(|session| {
        assert!(session.move_tab_to_space("a", "target"));
        assert!(session.set_user_title("a", "remote metadata survives"));
    });
    assert!(second.save_window());
    let remote = second.queue();
    assert!(remote.len() == 1 && matches!(remote[0], CoreQueuedMutation::Semantic { .. }), "{remote:?}");
    let moved_elsewhere = tab_list(&second.stored());

    if local_first {
        first.activate();
        second.activate();
    } else {
        second.activate();
        first.activate();
    }
    first.pull();
    second.pull();
    let title = Some("remote metadata survives".to_owned());
    let expected = if local_first {
        moved_elsewhere
    } else {
        vec![
            ("b".to_owned(), "source".to_owned(), None),
            ("a".to_owned(), "source".to_owned(), title.clone()),
            ("c".to_owned(), "source".to_owned(), None),
            ("anchor".to_owned(), "target".to_owned(), None),
        ]
    };
    assert_eq!(tab_list(&first.stored()), expected);
    assert_eq!(tab_list(&second.stored()), expected);
    assert!(first.queue().is_empty() && second.queue().is_empty());
    // Both windows show it, with every tab they had.
    for profile in [&mut first, &mut second] {
        let window = profile.window();
        assert_eq!(window.tab_ids().len(), 4);
        let a = window.session.tab("a").expect("a");
        assert_eq!(a.space_id(), if local_first { "target" } else { "source" });
        assert_eq!(a.display_title(), "remote metadata survives");
    }
    let state = fixture.inspect(account);
    let a = state.tab("a");
    assert_eq!(a.space_id, if local_first { "target" } else { "source" });
    assert!(a.title == title && !a.deleted && !a.tombstoned);
    let (local_id, remote_id) = (mutation_id(&local[0]), mutation_id(&remote[0]));
    let delivered: Vec<Attempt> = state
        .attempts()
        .into_iter()
        .filter(|attempt| attempt.mutation_id == local_id || attempt.mutation_id == remote_id)
        .collect();
    let order: Vec<&str> = delivered.iter().map(|attempt| attempt.mutation_id.as_str()).collect();
    assert_eq!(order, if local_first { [&local_id, &remote_id] } else { [&remote_id, &local_id] });
    assert!(delivered.iter().all(|attempt| attempt.protocol_version == 3 && attempt.status == 201));
    first.suspend();
    second.suspend();
    fixture.complete(account);
}

#[test]
fn a_window_drop_keeps_the_tab_when_the_move_elsewhere_arrives_after_it() {
    a_window_drop_against_a_move_elsewhere(true);
}

#[test]
fn a_window_drop_keeps_the_tab_when_the_move_elsewhere_arrives_before_it() {
    a_window_drop_against_a_move_elsewhere(false);
}

/// The window's session cannot be saved (the database refuses the write): sync stops, so nothing stored or sent
/// replaces what the window still has to save, whatever asks for a pull or a push. The drop, the rename and the
/// close made meanwhile are saved together once the write takes, go up as one request, which goes out again
/// unchanged after its answer is lost, and a stale rename another device made offline of the tab closed here does
/// not bring it back.
#[test]
fn a_session_that_cannot_be_saved_stops_sync_and_its_edits_go_up_once_it_saves() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("persistence-retry");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    first.activate();
    first.save_and_send(two_spaces(&["a", "b", "c"], &["anchor"], &[]));
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    second.suspend();

    first.open_window();
    let durable_before = tab_list(&first.stored());
    let cursor_before = first.cursor();
    let server_before = fixture.inspect(account);
    assert!(first.queue().is_empty());
    first.sql(
        "CREATE TRIGGER fail_http_session_write BEFORE INSERT ON browser_spaces \
         BEGIN SELECT RAISE(ABORT, 'injected HTTP profile write failure'); END",
    );
    first.edit(|session| {
        session.select_space("source");
        assert!(session.move_tab_before("a", "c"));
    });
    assert!(!first.save_window(), "the write is refused");
    assert!(first.watch.failed());
    first.edit(|session| {
        assert!(session.set_user_title("a", "renamed while blocked"));
        assert!(session.close_tab("c"));
    });
    assert!(!first.save_window());
    assert_eq!(first.window().tab_ids(), ["b", "a", "anchor"]);

    // Neither a poll nor a save's wake gets past the failed write.
    first.pull();
    first.saved();
    let blocked = fixture.inspect(account);
    assert_eq!(blocked.event_count(), server_before.event_count());
    assert_eq!(blocked.receipt_count(), server_before.receipt_count());
    assert_eq!(blocked.attempts().len(), server_before.attempts().len());
    assert_eq!(blocked.listed("source", "temporary"), ["a", "b", "c"]);
    assert_eq!(blocked.listed("target", "temporary"), ["anchor"]);
    assert_eq!(tab_list(&first.stored()), durable_before);
    assert_eq!(first.cursor(), cursor_before);
    assert!(first.queue().is_empty());
    assert_eq!(first.window().applied, 0);
    assert_eq!(first.window().tab_ids(), ["b", "a", "anchor"], "the window keeps what it has to save");

    // The other device, offline, renames the tab that is about to go.
    second.storage.save(two_spaces(&["a", "b", "c"], &["anchor"], &[("c", "stale offline rename")])).expect("saved");
    let stale = second.queue();
    assert_eq!(stale.len(), 1);

    fixture.command("drop", &device.device_id);
    first.sql("DROP TRIGGER fail_http_session_write");
    assert!(first.save_window(), "the write takes again");
    assert!(!first.watch.failed());
    let queue = first.queue();
    assert_eq!(queue.len(), 1, "{queue:?}");
    let row = semantic(&queue[0]);
    assert!(
        moves_tab(&queue[0], "a", "c", "b") || moves_tab(&queue[0], "a", "anchor", "b") || {
            // The drop is told with the neighbours it has once c is gone.
            row.iter().any(
                |operation| matches!(operation, CoreSemanticOperation::MoveTabs { ids, .. } if ids.as_slice() == ["a"]),
            )
        },
        "{row:?}"
    );
    assert!(
        row.iter().any(|operation| matches!(operation, CoreSemanticOperation::PatchTab { id, fields }
            if id == "a" && matches!(&fields.user_title_override, openarc_core::sync::model::CorePatch::Set { value }
                if value == "renamed while blocked"))),
        "{row:?}"
    );
    assert!(
        row.iter().any(|operation| matches!(operation, CoreSemanticOperation::DeleteTab { id } if id == "c")),
        "{row:?}"
    );
    let frozen = first.queued_payloads();
    let frozen_id = mutation_id(&queue[0]);
    first.saved();
    let after_drop = fixture.inspect(account);
    let committed = after_drop.attempts_of(&frozen_id);
    let committed = committed.last().expect("the request reached the server");
    assert!(committed.protocol_version == 3 && committed.status == 201);
    assert_eq!(first.queued_payloads(), frozen, "its answer was lost: it stays queued as it was");

    fixture.command("release", &device.device_id);
    first.saved();
    second.activate();
    first.pull();
    second.pull();
    let expected = vec![
        ("b".to_owned(), "source".to_owned(), None),
        ("a".to_owned(), "source".to_owned(), Some("renamed while blocked".to_owned())),
        ("anchor".to_owned(), "target".to_owned(), None),
    ];
    assert_eq!(tab_list(&first.stored()), expected);
    assert_eq!(tab_list(&second.stored()), expected);
    assert_eq!(first.window().tab_ids(), ["b", "a", "anchor"]);
    assert!(first.queue().is_empty() && second.queue().is_empty());
    let last = fixture.inspect(account);
    let retried = last.attempts_of(&frozen_id);
    assert!(retried.len() >= 2);
    assert!(retried.iter().all(|attempt| attempt.digest == committed.digest));
    assert_eq!(last.listed("source", "temporary"), ["b", "a"]);
    assert_eq!(last.listed("target", "temporary"), ["anchor"]);
    assert!(last.tab("c").tombstoned);
    assert!(last.attempts_of(&mutation_id(&stale[0])).iter().any(|attempt| attempt.status == 201));
    first.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A Space deleted here right after another device put a tab and a Favorite into it, before their pages were
/// loaded: the deletion goes up as one request naming the Space alone, the tab is gone on both devices and
/// tombstoned on the server, and the Favorite, which belongs to every Space, stays with its title.
#[test]
fn deleting_a_space_before_its_new_tabs_pages_load_keeps_only_the_favorite() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("pending-parent-delete");
    let scratch = Scratch::new();
    let mut first = Profile::open(&fixture, &account.devices[0], &scratch.0);
    first.activate();
    first.save_and_send(two_spaces(&[], &["anchor"], &[]));
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    second.activate();
    first.open_window();
    assert_eq!(first.window().tab_ids(), ["anchor"]);

    let mut with_child = two_spaces(&["child"], &["anchor"], &[("child", "Remote child")]);
    let mut global = favorite("favorite", "source");
    global.user_title_override = Some("Global Favorite".to_owned());
    with_child.tabs.insert(0, global);
    second.save_and_send(with_child);
    first.pull();
    // Both are in the window, their pages still to be loaded.
    let window = first.window();
    assert!(window.arrived.iter().any(|id| id == "child") && window.arrived.iter().any(|id| id == "favorite"));
    assert!(window.live.is_empty());
    let before_deletion = fixture.inspect(account);
    assert!(first.queue().is_empty(), "{:?}", first.queue());

    assert!(first.edit(|session| session.delete_space("source")));
    assert!(first.save_window());
    let queue = first.queue();
    assert_eq!(queue.len(), 1, "{queue:?}");
    assert!(matches!(semantic(&queue[0]), [CoreSemanticOperation::DeleteSpace { id }] if id == "source"), "{queue:?}");
    assert_eq!(ids(&first.stored().tabs).into_iter().collect::<HashSet<_>>(), id_set(["favorite", "anchor"]));
    let window = first.window();
    assert_eq!(window.tab_ids(), ["favorite", "anchor"]);
    let kept = window.session.tab("favorite").expect("the Favorite");
    assert!(kept.is_favorite() && kept.space_id() == "target" && kept.display_title() == "Global Favorite");
    let deletion = mutation_id(&queue[0]);

    first.saved();
    second.pull();
    first.pull();
    for profile in [&first, &second] {
        let saved = profile.stored();
        let spaces: Vec<String> = saved.spaces.iter().flatten().map(|space| space.id.clone()).collect();
        assert_eq!(spaces, ["target"]);
        assert_eq!(ids(&saved.tabs), ["favorite", "anchor"]);
        let kept = stored_tab(&saved, "favorite");
        assert!(kept.placement == CoreTabPlacement::App);
        assert_eq!(kept.user_title_override.as_deref(), Some("Global Favorite"));
        assert!(profile.queue().is_empty());
    }
    assert_eq!(first.window().tab_ids(), ["favorite", "anchor"]);
    let last = fixture.inspect(account);
    let alive: HashSet<String> = last.tabs().into_iter().filter(|tab| !tab.deleted).map(|tab| tab.id).collect();
    assert_eq!(alive, id_set(["favorite", "anchor"]));
    let favorites: Vec<String> =
        last.tabs().into_iter().filter(|tab| !tab.deleted && tab.placement == "app").map(|tab| tab.id).collect();
    assert_eq!(favorites, ["favorite"]);
    assert_eq!(last.listed("target", "temporary"), ["anchor"]);
    assert!(last.tab("child").tombstoned);
    assert!(!last.tab("favorite").tombstoned);
    assert_eq!(last.receipt_count(), before_deletion.receipt_count() + 1);
    let sent: Vec<Attempt> = last.attempts().into_iter().skip(before_deletion.attempts().len()).collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].mutation_id == deletion && sent[0].status == 201);
    first.suspend();
    second.suspend();
    fixture.complete(account);
}

/// A tab another device made and then sent elsewhere before its page was loaded here: the window takes each new
/// address without sending anything back, a tab the other device deleted meanwhile does not appear, and a
/// navigation and a rename made here then go up as two requests and win on both devices.
#[test]
fn a_tab_not_loaded_yet_follows_the_other_devices_address_without_an_echo() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("pending-navigation");
    let scratch = Scratch::new();
    let device = &account.devices[0];
    let mut first = Profile::open(&fixture, device, &scratch.0);
    let mut second = Profile::open(&fixture, &account.devices[1], &scratch.0);
    let (first_url, remote_url, local_url) = (
        "https://pending.example/first",
        "https://pending.example/remote",
        "https://example.com/pending-navigation/local",
    );
    let snapshot = |url: Option<&str>, with_child: bool| {
        let source: &[&str] = match (url, with_child) {
            (None, _) => &[],
            (Some(_), true) => &["pending", "child"],
            (Some(_), false) => &["pending"],
        };
        let mut session = two_spaces(source, &["anchor"], &[]);
        if let (Some(url), Some(tab)) = (url, session.tabs.iter_mut().find(|tab| tab.id.as_deref() == Some("pending")))
        {
            tab.url_string = url.to_owned();
        }
        session
    };
    first.activate();
    first.save_and_send(snapshot(None, false));
    second.activate();

    // The window shows the anchor, whose page is open.
    first.open_window();
    first.edit(|session| session.select_tab("anchor"));
    let window = first.window();
    window.live.insert("anchor".to_owned(), ("https://anchor.example".to_owned(), Some("Anchor".to_owned())));
    assert!(first.save_window());
    first.saved();
    let shown = |profile: &mut Profile| profile.window().session.shown_tab().map(|tab| tab.id().to_owned());
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.queue().is_empty(), "{:?}", first.queue());

    second.save_and_send(snapshot(Some(first_url), false));
    first.pull();
    let window = first.window();
    assert_eq!(window.session.tab("pending").map(|tab| tab.url().to_owned()).as_deref(), Some(first_url));
    assert!(window.arrived.iter().any(|id| id == "pending") && !window.live.contains_key("pending"));
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));

    // Its page is not loaded yet. A later pull replaces its address here and in the store, with no echo.
    second.save_and_send(snapshot(Some(remote_url), true));
    let before_apply = fixture.inspect(account);
    first.pull();
    let window = first.window();
    assert_eq!(window.session.tab("pending").map(|tab| tab.url().to_owned()).as_deref(), Some(remote_url));
    assert!(window.session.tab("child").is_some());
    assert_eq!(stored_tab(&first.stored(), "pending").url_string, remote_url);
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    let after_apply = fixture.inspect(account);
    assert_eq!(after_apply.event_count(), before_apply.event_count());
    assert_eq!(after_apply.receipt_count(), before_apply.receipt_count());
    assert_eq!(after_apply.attempts().len(), before_apply.attempts().len());

    // The other device deletes the child before its page was loaded here: it goes, and nothing is sent.
    second.save_and_send(snapshot(Some(remote_url), false));
    let before_deleted = fixture.inspect(account);
    first.pull();
    assert!(first.window().session.tab("child").is_none());
    assert!(!ids(&first.stored().tabs).iter().any(|id| id == "child"));
    assert_eq!(shown(&mut first).as_deref(), Some("anchor"));
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    let after_deleted = fixture.inspect(account);
    assert_eq!(after_deleted.event_count(), before_deleted.event_count());
    assert_eq!(after_deleted.receipt_count(), before_deleted.receipt_count());
    assert_eq!(after_deleted.attempts().len(), before_deleted.attempts().len());
    assert!(after_deleted.tab("child").tombstoned);

    // The person goes to the tab and sends it to another address, then renames it.
    first.edit(|session| {
        session.select_tab("pending");
        session.set_url("pending", local_url);
    });
    first.window().live.insert("pending".to_owned(), (local_url.to_owned(), None));
    assert!(first.save_window());
    assert_eq!(stored_tab(&first.stored(), "pending").url_string, local_url);
    let navigation = first.queue();
    assert_eq!(navigation.len(), 1, "{navigation:?}");
    assert!(
        semantic(&navigation[0]).iter().any(|operation| matches!(operation,
            CoreSemanticOperation::PatchTab { id, fields } if id == "pending" && fields.url_string.as_deref() == Some(local_url))),
        "{navigation:?}"
    );
    assert!(first.edit(|session| session.set_user_title("pending", "Locally renamed")));
    assert!(first.save_window());
    let queue = first.queue();
    assert_eq!(queue.len(), 2, "{queue:?}");
    assert!(
        matches!(semantic(&queue[1]), [CoreSemanticOperation::PatchTab { id, fields }]
            if id == "pending" && matches!(&fields.user_title_override,
                openarc_core::sync::model::CorePatch::Set { value } if value == "Locally renamed")),
        "{queue:?}"
    );
    let (navigation_id, rename_id) = (mutation_id(&queue[0]), mutation_id(&queue[1]));
    first.saved();
    second.pull();
    first.pull();
    for profile in [&first, &second] {
        let saved = profile.stored();
        assert_eq!(ids(&saved.tabs).into_iter().collect::<HashSet<_>>(), id_set(["anchor", "pending"]));
        let pending = stored_tab(&saved, "pending");
        assert_eq!(pending.url_string, local_url);
        assert_eq!(pending.user_title_override.as_deref(), Some("Locally renamed"));
        assert!(profile.queue().is_empty(), "{:?}", profile.queue());
    }
    let last = fixture.inspect(account);
    assert_eq!(last.tab("pending").url, local_url);
    assert_eq!(last.tab("pending").title.as_deref(), Some("Locally renamed"));
    assert!(last.tab("child").deleted && last.tab("child").tombstoned);
    assert_eq!(last.receipt_count(), after_deleted.receipt_count() + 2);
    let sent: Vec<Attempt> = last.attempts().into_iter().skip(after_deleted.attempts().len()).collect();
    assert_eq!(
        sent.iter().map(|attempt| attempt.mutation_id.as_str()).collect::<Vec<_>>(),
        [&navigation_id, &rename_id]
    );
    assert!(sent.iter().all(|attempt| {
        attempt.device_id == device.device_id && attempt.protocol_version == 3 && attempt.status == 201
    }));
    assert_eq!(shown(&mut first).as_deref(), Some("pending"));
    first.suspend();
    second.suspend();
    fixture.complete(account);
}
