//! Boosts: a site's own look and behavior (colors, a font, text size and case, its own CSS and JavaScript, and the
//! page elements the user zapped), kept where the Mac app keeps them (`BrowserUserPreferencesStore.boosts`): the
//! app's defaults under `browser.settings.boosts`, with the switch for all of them under
//! `browser.settings.boostsEnabled`. The Rust core reads and writes the list, matches a page to its boosts and makes
//! the scripts that add one to a page; this keeps the list and saves every change at once. No GPUI here, so it is
//! tested on its own.

use std::sync::Arc;

use openarc_core::{
    boosts::{self as core, CoreBoost, CoreBoostCatalog, CoreBoostRefresh},
    preferences,
};

const KEY: &str = "browser.settings.boosts";
const ENABLED_KEY: &str = "browser.settings.boostsEnabled";

/// The name of a Boost the user has not renamed.
pub fn default_title() -> &'static str {
    crate::ui::settings::ts("browser.boost.default_title")
}

/// The sizes the editor offers, 1 being the site's own.
pub const TEXT_ZOOM_LEVELS: [f64; 5] = [0.9, 1., 1.1, 1.25, 1.5];

/// The site of a web address: its lowercased host without a trailing dot or a leading `www.`; none for other schemes.
pub fn host_of_url(url: &str) -> Option<String> {
    core::host_of_url(url.to_owned())
}

/// The host, then each parent domain: `a.b.c`, `b.c`, `c`.
pub fn candidate_hosts(host: &str) -> Vec<String> {
    core::candidate_hosts(host.to_owned())
}

/// The name lists and the editor show.
pub fn display_title(boost: &CoreBoost) -> String {
    core::boost_display_title(boost.title.clone()).unwrap_or_else(|| default_title().to_owned())
}

/// The page's size, 1 when the site keeps its own.
pub fn zoom(boost: &CoreBoost) -> f64 {
    core::boost_facts(boost.clone()).zoom
}

/// Something to add to pages, whether or not the boost is on.
pub fn has_content(boost: &CoreBoost) -> bool {
    core::boost_facts(boost.clone()).has_content
}

/// An empty Boost for `host`, not saved yet, with a new identity across devices.
pub fn new_boost(host: &str) -> CoreBoost {
    CoreBoost {
        sync_id: crate::session::new_id(),
        host: host.to_owned(),
        is_enabled: true,
        css: String::new(),
        java_script: String::new(),
        zapped_selectors: Vec::new(),
        title: None,
        colors: None,
        font_family: None,
        text_case: None,
        text_zoom: None,
        script_held: false,
    }
}

/// The Boost an editor or zapping works on, as the Mac app's `BrowserBoostTarget`: its identity, and the site it is
/// for until it is saved. A site may keep several Boosts, each with its own identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostTarget {
    pub id: String,
    pub host: String,
}

impl BoostTarget {
    /// A new Boost for `host`, beside those the site has.
    pub fn new(host: &str) -> Self {
        Self { id: crate::session::new_id(), host: host.to_owned() }
    }

    pub fn of(boost: &CoreBoost) -> Self {
        Self { id: boost.sync_id.clone(), host: boost.host.clone() }
    }
}

thread_local! {
    static SHARED: std::rc::Rc<std::cell::RefCell<BoostStore>> =
        std::rc::Rc::new(std::cell::RefCell::new(BoostStore::load()));
}

/// The app's Boosts, read once, shared by every window and the pages' document scripts. Main thread only.
pub fn shared() -> std::rc::Rc<std::cell::RefCell<BoostStore>> {
    SHARED.with(std::rc::Rc::clone)
}

/// The app's Boosts: the list in the order they were made, and the switch that turns all of them off. Pages read
/// the active ones through [`BoostStore::document_scripts`] as their documents start.
pub struct BoostStore {
    boosts: Vec<CoreBoost>,
    enabled: bool,
    /// What pages apply: the boosts, or none while Boosts are off.
    active: Arc<CoreBoostCatalog>,
    /// Kept in memory only, as in tests.
    persists: bool,
}

impl BoostStore {
    /// The Mac app's Boosts, read from the app's defaults. Boosts saved before sync get their identities as they
    /// are read, and are saved again with them.
    pub fn load() -> Self {
        let stored = openarc_native::defaults_data(KEY).map(|data| preferences::boosts_read(data.into()));
        let enabled = openarc_native::defaults_bool(ENABLED_KEY, true);
        let needs_save = stored.as_ref().is_some_and(|stored| stored.needs_save);
        let mut store = Self::with(stored.map(|stored| stored.boosts).unwrap_or_default(), enabled);
        store.persists = true;
        if needs_save {
            store.save();
        }
        store
    }

    /// Boosts kept in memory only.
    pub fn with(boosts: Vec<CoreBoost>, enabled: bool) -> Self {
        let active = CoreBoostCatalog::new();
        active.update(if enabled { boosts.clone() } else { Vec::new() });
        Self { boosts, enabled, active, persists: false }
    }

    pub fn boosts(&self) -> &[CoreBoost] {
        &self.boosts
    }

    /// The Boost with this identity.
    pub fn boost(&self, id: &str) -> Option<&CoreBoost> {
        self.boosts.iter().find(|boost| boost.sync_id == id)
    }

    /// The Boost `target` names, or an empty one for its site that is not saved yet.
    pub fn boost_or_new(&self, target: &BoostTarget) -> CoreBoost {
        self.boost(&target.id)
            .cloned()
            .unwrap_or_else(|| CoreBoost { sync_id: target.id.clone(), ..new_boost(&target.host) })
    }

    /// The page's Boosts: those of its site, or of the closest domain above it that has any, on or off, in the
    /// order they were made.
    pub fn matching(&self, url: &str) -> Vec<&CoreBoost> {
        let Some(host) = host_of_url(url) else { return Vec::new() };
        candidate_hosts(&host)
            .iter()
            .map(|candidate| self.boosts.iter().filter(|boost| &boost.host == candidate).collect::<Vec<_>>())
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    /// The host whose Boosts a page edits: the closest one that has any, else the page's own site.
    pub fn editable_host(&self, url: &str) -> Option<String> {
        self.matching(url).first().map(|boost| boost.host.clone()).or_else(|| host_of_url(url))
    }

    /// Edit Boost and the page tools: the page's first Boost, or a new one for its site when it has none.
    pub fn page_target(&self, url: &str) -> Option<BoostTarget> {
        match self.matching(url).first() {
            Some(boost) => Some(BoostTarget::of(boost)),
            None => host_of_url(url).map(|host| BoostTarget::new(&host)),
        }
    }

    /// The scripts a new document of the address runs, stylesheet first.
    pub fn document_scripts(&self, url: &str) -> Vec<String> {
        self.active.document_scripts(url.to_owned())
    }

    /// Changes the Boost `target` names, creating it for its site first. A Boost left with nothing to add and no name
    /// goes; the site's other Boosts stay as they are. Returns what each of `urls` needs now, in order.
    pub fn update(
        &mut self,
        target: &BoostTarget,
        urls: &[String],
        change: impl FnOnce(&mut CoreBoost),
    ) -> Vec<CoreBoostRefresh> {
        let existing = self.boost(&target.id);
        let Some(host) = core::normalized_host(existing.map_or(&target.host, |boost| &boost.host).clone()) else {
            return vec![CoreBoostRefresh::None; urls.len()];
        };
        let mut boost = self.boost_or_new(target);
        change(&mut boost);
        // Turning a Boost on here also lets its synced JavaScript run here.
        if boost.is_enabled {
            boost.script_held = false;
        }
        boost.sync_id.clone_from(&target.id);
        let boosts = core::boosts_putting(self.boosts.clone(), boost, host);
        self.set(boosts, self.enabled, urls)
    }

    /// Check the current Boost when the window receives the editor's undo event.
    pub fn undo(
        &mut self,
        target: &BoostTarget,
        previous: Option<CoreBoost>,
        edited: Option<CoreBoost>,
        urls: &[String],
    ) -> Vec<CoreBoostRefresh> {
        let current = self.boost(&target.id).cloned();
        let restored = core::boost_undo(target.id.clone(), target.host.clone(), previous, edited, current.clone());
        if restored == current {
            return vec![CoreBoostRefresh::None; urls.len()];
        }
        self.restore(target, restored, urls)
    }

    /// Puts the Boost back as it was: `None` removes it.
    pub fn restore(
        &mut self,
        target: &BoostTarget,
        boost: Option<CoreBoost>,
        urls: &[String],
    ) -> Vec<CoreBoostRefresh> {
        match boost {
            Some(boost) => self.update(target, urls, |current| *current = boost),
            None => self.remove(&target.id, urls),
        }
    }

    /// Removes the Boost with this identity, leaving its site's others.
    pub fn remove(&mut self, id: &str, urls: &[String]) -> Vec<CoreBoostRefresh> {
        let boosts = self.boosts.iter().filter(|boost| boost.sync_id != id).cloned().collect();
        self.set(boosts, self.enabled, urls)
    }

    /// Adds Boosts brought from another browser after the person's own; one with an identity here already keeps its
    /// edits. Pages take them as their documents next start. Returns how many came.
    pub fn import(&mut self, imported: Vec<CoreBoost>) -> (usize, usize) {
        let fresh: Vec<CoreBoost> = imported
            .into_iter()
            .filter(|boost| !self.boosts.iter().any(|known| known.sync_id.eq_ignore_ascii_case(&boost.sync_id)))
            .collect();
        let count = fresh.len();
        let scripts = fresh.iter().filter(|boost| !boost.java_script.trim().is_empty()).count();
        if count > 0 {
            let boosts = self.boosts.iter().cloned().chain(fresh).collect();
            self.set(boosts, self.enabled, &[]);
        }
        (count, scripts)
    }

    /// Whether pages run the Boosts (Settings ▸ Advanced ▸ Boosts).
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Turns every Boost on or off at once; returns what each of `urls` needs now, in order.
    pub fn set_enabled(&mut self, enabled: bool, urls: &[String]) -> Vec<CoreBoostRefresh> {
        self.set(self.boosts.clone(), enabled, urls)
    }

    /// Takes the Boosts as sync has them now: not an edit here, so nothing goes back up. Returns what each of `urls`
    /// needs now, in order.
    pub fn replace_synced(&mut self, boosts: Vec<CoreBoost>, urls: &[String]) -> Vec<CoreBoostRefresh> {
        self.apply(boosts, self.enabled, urls)
    }

    /// The list as it is now, saved, and what each page needs for it. An edit of the list goes to sync.
    fn set(&mut self, boosts: Vec<CoreBoost>, enabled: bool, urls: &[String]) -> Vec<CoreBoostRefresh> {
        if self.persists && boosts != self.boosts {
            crate::sync::send(crate::sync::SyncCommand::BoostsEdited {
                previous: self.boosts.clone(),
                current: boosts.clone(),
            });
        }
        self.apply(boosts, enabled, urls)
    }

    fn apply(&mut self, boosts: Vec<CoreBoost>, enabled: bool, urls: &[String]) -> Vec<CoreBoostRefresh> {
        if boosts == self.boosts && enabled == self.enabled {
            return vec![CoreBoostRefresh::None; urls.len()];
        }
        self.boosts = boosts;
        self.enabled = enabled;
        self.save();
        let updated = CoreBoostCatalog::new();
        updated.update(if enabled { self.boosts.clone() } else { Vec::new() });
        let refreshes = self.active.refreshes(updated.clone(), urls.to_vec());
        self.active = updated;
        refreshes
    }

    fn save(&self) {
        if !self.persists {
            return;
        }
        // The core declines a list with a number that is not finite, as the Mac app's encoder throws; the stored
        // list stays as it was then.
        if let Some(data) = preferences::boosts_write(self.boosts.clone()) {
            openarc_native::set_defaults_data(KEY, Some(&data));
        }
    }
}

/// Zapping in one tab's page: each clicked element joins one of the site's Boosts.
#[derive(Clone, Debug, PartialEq)]
pub struct ZapSession {
    pub id: u64,
    pub tab: String,
    pub target: BoostTarget,
    pub missed_polls: u32,
}

impl ZapSession {
    pub const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
    /// Polls the page may miss in a row, such as while it is busy, before zapping ends.
    pub const MISSED_POLL_LIMIT: u32 = 8;
}

/// The page scripts of zapping: start, poll, stop.
pub fn zap_scripts() -> core::CoreBoostZapScripts {
    core::boost_zap_scripts()
}

/// A zap poll's answer: the selectors clicked since the last one, and whether zapping ended in the page.
pub fn zap_poll(answer: Option<String>) -> Option<core::CoreZapPoll> {
    core::zap_poll(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "http://openarc-parity.localhost:47731/red.html";

    fn target(id: &str, host: &str) -> BoostTarget {
        BoostTarget { id: id.to_owned(), host: host.to_owned() }
    }

    #[test]
    fn a_page_edits_its_own_site_until_a_parent_domain_has_a_boost() {
        let mut store = BoostStore::with(Vec::new(), true);
        assert_eq!(store.editable_host(PAGE).as_deref(), Some("openarc-parity.localhost"));
        assert_eq!(store.editable_host("https://www.example.com/a").as_deref(), Some("example.com"));
        assert_eq!(store.editable_host("openarc://notes/1"), None);
        store.update(&target("a", "example.com"), &[], |boost| boost.css = "body { color: red }".to_owned());
        assert_eq!(store.editable_host("https://docs.example.com/").as_deref(), Some("example.com"));
        assert_eq!(store.page_target("https://docs.example.com/"), Some(target("a", "example.com")));
        assert_eq!(store.page_target("openarc://notes/1"), None);
    }

    #[test]
    fn choosing_an_editor_target_does_not_enable_synced_javascript() {
        let mut boost = new_boost("example.com");
        boost.java_script = "run()".into();
        boost.is_enabled = false;
        boost.script_held = true;
        let store = BoostStore::with(vec![boost.clone()], true);
        let url = "https://docs.example.com/";
        assert_eq!(store.editable_host(url).as_deref(), Some("example.com"));
        let target = store.page_target(url).unwrap();
        assert_eq!(target, BoostTarget::of(&boost));
        assert!(store.boost_or_new(&target).holds_script());
        assert!(store.document_scripts(url).is_empty());
    }

    #[test]
    fn undo_keeps_script_edits_and_does_not_restore_a_deleted_boost() {
        let mut saved = new_boost("example.com");
        saved.java_script = "first()".into();
        saved.is_enabled = false;
        let target = BoostTarget::of(&saved);
        let edited = CoreBoost { is_enabled: true, css: "p {}".into(), ..saved.clone() };
        let mut store = BoostStore::with(vec![edited.clone()], true);
        store.undo(&target, Some(saved.clone()), Some(edited.clone()), &[]);
        assert_eq!(store.boost(&target.id), Some(&saved));
        let live = CoreBoost { java_script: "next()".into(), is_enabled: false, ..edited.clone() };
        store.replace_synced(vec![live.clone()], &[]);
        store.undo(&target, Some(saved.clone()), Some(edited.clone()), &[]);
        assert_eq!(store.boost(&target.id).unwrap().java_script, "next()");
        assert!(!store.boost(&target.id).unwrap().is_enabled);
        let other = CoreBoost { sync_id: "other".into(), ..new_boost("example.com") };
        store.replace_synced(vec![other.clone()], &[]);
        store.undo(&target, Some(saved.clone()), Some(edited), &[]);
        assert_eq!(store.boosts(), &[other]);
        store.replace_synced(vec![], &[]);
        store.undo(&target, Some(saved.clone()), None, &[]);
        assert_eq!(store.boost(&target.id), Some(&saved));
    }

    #[test]
    fn undo_keeps_synced_scripts_blocked_when_the_site_or_code_changed() {
        let mut previous = new_boost("news.example.com");
        previous.java_script = "first()".into();
        let target = BoostTarget::of(&previous);
        let urls = vec!["https://news.example.com/".into()];
        for (host, script) in
            [("example.com", "first()"), ("news.example.com", "second()"), ("news.example.com", "first()")]
        {
            let mut store = BoostStore::with(vec![previous.clone()], true);
            let incoming = CoreBoost {
                host: host.into(),
                java_script: script.into(),
                is_enabled: false,
                script_held: true,
                ..previous.clone()
            };
            store.replace_synced(vec![incoming.clone()], &urls);
            assert_eq!(
                store.undo(&target, Some(previous.clone()), Some(previous.clone()), &urls),
                vec![CoreBoostRefresh::None]
            );
            assert_eq!(store.boost(&target.id), Some(&incoming));
            assert!(store.document_scripts(&urls[0]).is_empty());
        }
    }

    #[test]
    fn an_edit_restyles_the_sites_pages_and_new_javascript_reloads_them() {
        let mut store = BoostStore::with(Vec::new(), true);
        let urls = vec![PAGE.to_owned(), "https://example.com/".to_owned()];
        let teal = target("teal", "openarc-parity.localhost");
        let refreshes = store.update(&teal, &urls, |boost| boost.css = "body { background: teal }".to_owned());
        assert!(matches!(refreshes[0], CoreBoostRefresh::Restyle { .. }));
        assert_eq!(refreshes[1], CoreBoostRefresh::None);
        assert_eq!(store.document_scripts(PAGE).len(), 1);
        let refreshes = store.update(&teal, &urls, |boost| boost.java_script = "1".to_owned());
        assert_eq!(refreshes[0], CoreBoostRefresh::Reload);
        assert_eq!(store.document_scripts(PAGE).len(), 2);
    }

    #[test]
    fn a_boost_left_empty_goes_and_an_unchanged_one_is_not_saved() {
        let mut store = BoostStore::with(Vec::new(), true);
        let site = target("a", "example.com");
        store.update(&site, &[], |_| {});
        assert!(store.boosts().is_empty());
        store.update(&site, &[], |boost| boost.zapped_selectors.push("#ad".to_owned()));
        assert_eq!(store.boosts().len(), 1);
        let before = store.boost("a").cloned();
        store.update(&site, &[], |boost| boost.zapped_selectors.clear());
        assert!(store.boosts().is_empty());
        store.restore(&site, before, &[]);
        assert_eq!(store.boost("a").map(|boost| boost.zapped_selectors.len()), Some(1));
    }

    #[test]
    fn a_site_keeps_several_boosts_each_on_its_own() {
        let mut store = BoostStore::with(Vec::new(), true);
        let first = target("first", "openarc-parity.localhost");
        let second = BoostTarget::new("openarc-parity.localhost");
        store.update(&first, &[], |boost| boost.css = "h1 { color: teal }".to_owned());
        store.update(&second, &[], |boost| {
            boost.css = "p { color: navy }".to_owned();
            boost.title = Some("Second".to_owned());
        });
        let ids: Vec<&str> = store.matching(PAGE).iter().map(|boost| boost.sync_id.as_str()).collect();
        assert_eq!(ids, ["first", second.id.as_str()], "Both apply, in the order they were made");
        let scripts = store.document_scripts(PAGE);
        assert!(scripts[0].contains("teal") && scripts[0].contains("navy"));
        // Edit Boost opens the first; a change of one leaves the other.
        assert_eq!(store.page_target(PAGE), Some(first.clone()));
        store.update(&second, &[], |boost| boost.is_enabled = false);
        assert!(store.boost("first").is_some_and(|boost| boost.is_enabled));
        assert!(!store.document_scripts(PAGE)[0].contains("navy"));
        store.remove("first", &[]);
        assert_eq!(store.boosts().len(), 1);
        assert_eq!(store.boost(&second.id).and_then(|boost| boost.title.as_deref()), Some("Second"));
    }

    #[test]
    fn boosts_turned_off_add_nothing_to_pages() {
        let mut boost = new_boost("openarc-parity.localhost");
        boost.css = "p {}".to_owned();
        let store = BoostStore::with(vec![boost], false);
        assert!(store.document_scripts(PAGE).is_empty());
        assert!(!store.matching(PAGE).is_empty());
    }

    #[test]
    fn a_boost_without_a_name_shows_the_default_one() {
        let mut boost = new_boost("example.com");
        assert_eq!(display_title(&boost), default_title());
        boost.title = Some("  ".to_owned());
        assert_eq!(display_title(&boost), default_title());
        boost.title = Some("Calm".to_owned());
        assert_eq!(display_title(&boost), "Calm");
    }
}
