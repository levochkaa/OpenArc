//! Today tabs archived by themselves once nobody looked at them for the time Settings ▸ Profiles ▸ Temporary Tabs
//! gives them, as the Mac app archives them. Without an account the profile's first window looks every hour and as
//! it comes forward (`archiveExpiredTemporaryTabs`): the selected Space's Today tabs last shown that long ago go to
//! the Archive, without an Undo step, the shown tab and its Split View kept. With an account sync's expiry sweeps
//! archive them on every device alike (the core's `CoreSyncService`), on the schedule the synced setting gives
//! (`expirySchedulingState`), the tabs the profile's windows show kept.

use std::time::Duration;

use gpui::{App, Context, Window};
use openarc_core::{store::records::CoreSyncExpirySchedulingState, sync::model::CoreTabPlacement};

use super::BrowserWindow;
use crate::session::TabId;

/// How often a window looks for expired tabs (`automaticArchivalCheckInterval`).
const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// The most tabs one pass archives.
const PASS_LIMIT: usize = 100;
/// The local setting's keys, kept with the session: the lifetime, and Never.
pub(crate) const TEMPORARY_TAB_LIFETIME: &str = "browser.settings.temporaryTabLifetime";
pub(crate) const LOCAL_ARCHIVAL_OFF: &str = "browser.settings.localAutomaticTabArchivalOff";
/// The lifetimes Settings offers, as stored, and the one taken without a stored one.
pub(crate) const LIFETIMES: [&str; 5] = ["12h", "24h", "3d", "7d", "30d"];
const DEFAULT_LIFETIME: &str = "30d";

/// A stored lifetime in seconds (`BrowserTemporaryTabLifetime.timeInterval`).
pub(crate) fn lifetime_seconds(raw: &str) -> Option<i64> {
    Some(match raw {
        "12h" => 12 * 3600,
        "24h" => 24 * 3600,
        "3d" => 3 * 86_400,
        "7d" => 7 * 86_400,
        "30d" => 30 * 86_400,
        _ => return None,
    })
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(f64::NAN, |since| since.as_secs_f64())
}

impl BrowserWindow {
    /// Looks for expired tabs every hour while the window is open.
    pub(super) fn start_automatic_archival(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_INTERVAL).await;
                if this.update_in(cx, |this, window, cx| this.archive_expired_today_tabs(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The tabs the window shows: the shown one and the panes of its Split View.
    fn shown_pane_ids(&self) -> Vec<TabId> {
        self.session.shown_tab().map(|tab| self.session.split_panes(tab.id())).unwrap_or_default()
    }

    /// Archives the selected Space's expired Today tabs on this device, when this window keeps the profile's session,
    /// no account syncs it (sync's sweeps do that then) and the setting is not Never.
    pub(super) fn archive_expired_today_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.windows.additional || self.windows.incognito || self.windows.blank {
            return;
        }
        let Some(storage) = self.storage.clone() else { return };
        if storage.preference(LOCAL_ARCHIVAL_OFF).as_deref() == Some("1") {
            return;
        }
        // A synced profile's tabs expire through sync, so every device archives the same ones.
        let store = storage.core_store();
        if store.as_ref().is_none_or(|store| !matches!(store.sync_owner(), Ok(None))) {
            return;
        }
        let lifetime = storage
            .preference(TEMPORARY_TAB_LIFETIME)
            .as_deref()
            .and_then(lifetime_seconds)
            .or_else(|| lifetime_seconds(DEFAULT_LIFETIME));
        let (Some(lifetime), now) = (lifetime, now()) else { return };
        if !now.is_finite() {
            return;
        }
        let visible = self.shown_pane_ids();
        let space = self.session.selected_space().id.clone();
        let expired: Vec<TabId> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| {
                tab.record.placement == CoreTabPlacement::Temporary
                    && tab.space_id() == space
                    && !visible.iter().any(|shown| shown == tab.id())
                    && tab
                        .record
                        .last_activity_timestamp
                        .is_some_and(|activity| activity.is_finite() && activity <= now - lifetime as f64)
            })
            .take(PASS_LIMIT)
            .map(|tab| tab.id().to_owned())
            .collect();
        let count = expired.iter().filter(|tab| self.close_tab_id_with(tab, false, window, cx)).count();
        if count != 0 {
            self.show_page_tool_note(crate::ui::settings::tf("browser.toast.auto_archived", &[&count.to_string()]), cx);
        }
    }
}

/// The schedule sync's expiry sweeps follow (`expirySchedulingState`): the synced setting's lifetime while the
/// profile has an account and the setting is on, and the tabs the profile's windows show, which never expire.
/// `None` while no window keeps the profile's session or its settings do not read.
pub(crate) fn expiry_scheduling_state(cx: &App) -> Option<CoreSyncExpirySchedulingState> {
    let mut store = None;
    let mut protected = Vec::new();
    for handle in super::windows::browser_windows(cx) {
        let Ok(view) = handle.read(cx) else { continue };
        if view.windows.incognito || view.windows.blank {
            continue;
        }
        protected.extend(view.shown_pane_ids());
        if store.is_none() {
            store = view.storage.as_ref().and_then(|storage| storage.core_store());
        }
    }
    let store = store?;
    let settings = store.load_automatic_tab_archival_settings().ok()?;
    let owner = store.sync_owner().ok()?;
    let inactive_for_seconds = (owner.is_some() && settings.enabled)
        .then(|| lifetime_seconds(settings.lifetime.as_deref().unwrap_or(DEFAULT_LIFETIME)))
        .flatten();
    protected.sort();
    protected.dedup();
    Some(CoreSyncExpirySchedulingState { inactive_for_seconds, protected_tab_ids: protected })
}
