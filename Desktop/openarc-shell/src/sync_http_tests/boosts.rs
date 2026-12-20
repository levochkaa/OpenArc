//! The app's Boosts across two devices: what `ui::sync` queues for an edit, takes from the account and shows.

use crate::boosts::{BoostTarget, new_boost};

use super::*;

/// A new Boost for `host` with `css`; its identity.
fn add_boost(profile: &mut Profile, host: &str, change: impl FnOnce(&mut CoreBoost)) -> String {
    profile.edit_boosts(|boosts| {
        let target = BoostTarget::new(host);
        boosts.update(&target, &[], change);
        target.id
    })
}

fn change_boost(profile: &mut Profile, id: &str, change: impl FnOnce(&mut CoreBoost)) {
    let target = BoostTarget::of(&profile.boost(id).unwrap_or_else(|| panic!("no boost {id} here")));
    profile.edit_boosts(|boosts| {
        boosts.update(&target, &[], change);
    });
}

fn boost_ids(profile: &Profile) -> HashSet<String> {
    profile.boosts.boosts().iter().map(|boost| boost.sync_id.to_lowercase()).collect()
}

/// How many version 6 rows of `device` the server took.
fn boost_writes(fixture: &Fixture, account: &Account, device: &Device) -> usize {
    let attempts = fixture.inspect(account).attempts();
    attempts
        .iter()
        .filter(|attempt| {
            attempt.device_id == device.device_id && attempt.protocol_version == 6 && attempt.status == 201
        })
        .count()
}

/// Boosts made before the account carried any go up when boost sync starts and show on the other device, a script
/// among them off until it is turned on there; two devices' Boosts for one site both stay; an edit shows on the
/// other device; a deleted Boost stays deleted against a later edit of it and a copy of it that comes back; and a
/// server that stops carrying Boosts keeps tabs in sync and this device's Boosts, which return with it.
#[test]
fn boosts_reach_the_other_device_deletions_stay_and_a_server_without_them_keeps_the_rest() {
    let Some(fixture) = Fixture::load() else { return };
    let account = fixture.account("boosts");
    let (device_a, device_b) = (&account.devices[0], &account.devices[1]);
    let scratch = Scratch::new();

    // The first device has two Boosts before it has an account: nothing is queued for them.
    let mut first = Profile::open_local(&fixture, device_a, &scratch.0, &device_a.device_id);
    let style = add_boost(&mut first, "style.example", |boost| {
        boost.css = "body { color: red }".into();
        boost.title = Some("Reader".into());
    });
    let script = add_boost(&mut first, "script.example", |boost| boost.java_script = "console.log(1)".into());
    assert!(!first.flush_boosts(), "No account yet");
    first.bind();
    assert!(first.store.load_sync_boost_state().expect("the store answers").is_none());
    first.activate();
    first.save_and_send(two_spaces(&["a", "b"], &["anchor"], &[]));
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    assert!(first.pull_version() >= 6);
    let state = fixture.inspect(account);
    let uploaded = state.boost(&style);
    assert_eq!((uploaded.host.as_str(), uploaded.css.as_str()), ("style.example", "body { color: red }"));
    assert_eq!(uploaded.title.as_deref(), Some("Reader"));
    assert!(uploaded.enabled && !uploaded.deleted);
    let uploaded = state.boost(&script);
    assert_eq!(uploaded.java_script, "console.log(1)");
    assert!(uploaded.enabled, "A script that runs here is on for the account");
    assert_eq!(boost_writes(&fixture, account, device_a), 1, "The first upload is one row");

    // The second device made a Boost for the same site before it signed in: it keeps its own beside the account's.
    let mut second = Profile::open_local(&fixture, device_b, &scratch.0, &device_b.device_id);
    let own = add_boost(&mut second, "style.example", |boost| boost.css = "p { margin: 0 }".into());
    second.bind();
    second.activate();
    let everything: HashSet<String> = [&style, &script, &own].into_iter().map(|id| id.to_lowercase()).collect();
    assert_eq!(boost_ids(&second), everything);
    assert_eq!(second.boosts.matching("https://style.example/").len(), 2, "A site keeps both Boosts");
    let arrived = second.boost(&style).expect("the account's Boost");
    assert_eq!((arrived.css.as_str(), arrived.title.as_deref()), ("body { color: red }", Some("Reader")));
    assert!(arrived.is_enabled);
    let held = second.boost(&script).expect("the account's script");
    assert!(!held.is_enabled && held.holds_script(), "Another device's JavaScript waits to be turned on here");
    assert!(second.boosts.document_scripts("https://script.example/").is_empty());
    assert!(second.queue().is_empty(), "{:?}", second.queue());
    first.pull();
    assert_eq!(boost_ids(&first), everything);
    assert_eq!(first.boost(&own).map(|boost| boost.css), Some("p { margin: 0 }".into()));
    assert!(first.boost(&script).is_some_and(|boost| boost.is_enabled), "The held copy turns nothing off elsewhere");
    assert!(fixture.inspect(account).boost(&script).enabled);

    // An edit, a name and a switch on the second device show on the first.
    change_boost(&mut second, &style, |boost| {
        boost.css = "body { color: blue }".into();
        boost.title = Some("Night".into());
        boost.zapped_selectors = vec!["#ad".into()];
        boost.is_enabled = false;
    });
    second.send_boosts();
    first.pull();
    let edited = first.boost(&style).expect("the edited Boost");
    assert_eq!(Some(&edited), second.boost(&style).as_ref());
    assert_eq!((edited.css.as_str(), edited.title.as_deref()), ("body { color: blue }", Some("Night")));
    assert_eq!(edited.zapped_selectors, ["#ad"]);
    assert!(!edited.is_enabled);
    let state = fixture.inspect(account);
    assert_eq!(state.boost(&style).css, "body { color: blue }");
    assert_eq!(state.boost(&own).css, "p { margin: 0 }", "The site's other Boost is as it was");

    // The first device removes the Boost, which goes up at once; the second, not knowing, still edits it.
    first.edit_boosts(|boosts| {
        boosts.remove(&style, &[]);
    });
    first.send_boosts();
    let gone = fixture.inspect(account).boost(&style);
    assert!(gone.deleted && gone.tombstoned);
    change_boost(&mut second, &style, |boost| boost.css = "late".into());
    second.send_boosts();
    second.pull();
    assert!(second.boost(&style).is_none(), "The deletion wins over the later edit");
    assert!(second.queue().is_empty(), "{:?}", second.queue());
    first.pull();
    assert!(first.boost(&style).is_none());
    let gone = fixture.inspect(account).boost(&style);
    assert!(gone.deleted && gone.tombstoned && gone.css != "late");

    // The server stops carrying Boosts: tabs go on syncing, and each device keeps the Boosts it has.
    fixture.set_capabilities(&[2, 3, 4, 5], account);
    first.pull();
    assert_eq!(first.pull_version(), 5);
    assert!(first.store.load_sync_boost_state().expect("the store answers").is_none());
    let kept: HashSet<String> = [&script, &own].into_iter().map(|id| id.to_lowercase()).collect();
    assert_eq!(boost_ids(&first), kept, "This device keeps its Boosts meanwhile");
    let meanwhile = add_boost(&mut first, "meanwhile.example", |boost| boost.css = "a { color: green }".into());
    // A copy of the deleted Boost comes back with its identity, as a list brought from another browser has it.
    first.edit_boosts(|boosts| {
        boosts.import(vec![CoreBoost {
            sync_id: style.clone(),
            css: "body { color: red }".into(),
            ..new_boost("style.example")
        }]);
    });
    assert!(first.boost(&style).is_some());
    assert!(!first.flush_boosts(), "Nothing is queued for a server without Boosts");
    first.save_and_send(two_spaces(&["a", "b", "c"], &["anchor"], &[]));
    second.pull();
    assert_eq!(second.pull_version(), 5);
    assert_eq!(ids(&second.stored().tabs), ["a", "b", "c", "anchor"], "Tabs sync without Boosts");
    assert_eq!(boost_ids(&second), kept);

    // Boosts return: the log is read from zero, the Boost made meanwhile goes up, what the server has is not sent
    // again, and the deleted one neither shows nor goes up.
    fixture.set_capabilities(&[], account);
    let sent = boost_writes(&fixture, account, device_a);
    first.pull();
    assert!(first.pull_version() >= 6);
    let pulls = fixture.inspect(account).pulls_of(&device_a.device_id);
    assert!(pulls.last().is_some_and(|pull| pull.protocol_version >= 6), "Read at the newest version again");
    let without = pulls.iter().position(|pull| pull.protocol_version == 5).expect("a pull without Boosts");
    assert!(pulls[without..].iter().any(|pull| pull.protocol_version >= 6 && pull.cursor == 0));
    assert!(first.queue().is_empty(), "{:?}", first.queue());
    assert_eq!(boost_writes(&fixture, account, device_a), sent + 1, "Only the Boost made meanwhile goes up");
    assert!(first.boost(&style).is_none(), "A deleted Boost does not come back with a copy of it");
    let all: HashSet<String> = [&script, &own, &meanwhile].into_iter().map(|id| id.to_lowercase()).collect();
    assert_eq!(boost_ids(&first), all);
    assert!(first.boost(&script).is_some_and(|boost| boost.is_enabled && !boost.holds_script()));
    let state = fixture.inspect(account);
    assert!(state.boost(&style).deleted);
    assert_eq!(state.boost(&meanwhile).css, "a { color: green }");

    second.pull();
    assert!(second.pull_version() >= 6);
    assert_eq!(boost_ids(&second), all);
    assert!(second.boost(&script).is_some_and(|boost| boost.holds_script()), "Still waiting to be turned on here");
    assert!(second.queue().is_empty(), "{:?}", second.queue());

    // A launch sends nothing more and shows the same Boosts.
    first.launch_boosts();
    assert_eq!(boost_ids(&first), all);
    assert_eq!(boost_writes(&fixture, account, device_a), sent + 1);
    fixture.complete(account);
}
