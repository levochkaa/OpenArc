//! Live Folders ▸ GitHub: a pinned folder the window keeps filled with the person's open pull requests, read from
//! GitHub's page in a hidden page of the window's profile, as the Mac app's `BrowserGitHubLiveFolderFetcher` and
//! `refreshGitHubLiveFolders` do. The folders are the Mac app's setting (`gitHubLiveFolderIDs`).

use std::time::Duration;

use gpui::{Context, Window};

use super::{BrowserWindow, reserve_shortcuts};
use crate::clock::Instant;
use crate::{
    platform::PageSurface,
    session::{GITHUB_LOGIN_URL, GITHUB_PULLS_EXPRESSION, GITHUB_PULLS_URL, LiveOutcome, live_outcome},
};

const LIVE_FOLDER_IDS: &str = "browser.settings.gitHubLiveFolderIDs";
/// GitHub's list changes slowly: coming back to the window looks again, at most this often.
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
/// The page is asked once a second, this many times, before the round gives up.
const ATTEMPTS: usize = 26;

/// The browser owns the hidden page even while its refresh task is suspended.
pub(super) struct LiveFetch {
    page: crate::engine::PageId,
    surface: PageSurface,
    _task: gpui::Task<()>,
}

impl BrowserWindow {
    /// Live Folders ▸ GitHub: an empty folder named GitHub that the window fills; the first round asks to sign in.
    pub(super) fn create_github_live_folder(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.session.create_empty_folder(space_id);
        self.session.set_folder_title_now(&folder, "GitHub");
        let mut ids = openarc_native::defaults_strings(LIVE_FOLDER_IDS);
        if !ids.contains(&folder) {
            ids.push(folder);
            openarc_native::set_defaults_strings(LIVE_FOLDER_IDS, &ids);
        }
        self.schedule_save(cx);
        cx.notify();
        self.refresh_live_folders(true, window, cx);
    }

    /// The window came to the front: the folders look again once their last round is old enough, and the mail tabs'
    /// mail and the calendars' meetings with them (`refreshLiveFoldersIfDue`).
    pub(super) fn refresh_live_folders_if_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.live_refreshed.is_some_and(|last| last.elapsed() < REFRESH_INTERVAL) {
            return;
        }
        self.refresh_mail_previews(window, cx);
        self.refresh_calendars(REFRESH_INTERVAL, window, cx);
        self.refresh_live_folders(false, window, cx);
    }

    /// One round: GitHub's page opens hidden, is asked until it answers, and every live folder of the window lists
    /// what it gave. Signed out, `opening_login` opens GitHub's sign-in page in a tab; later rounds stay quiet.
    fn refresh_live_folders(&mut self, opening_login: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.live_fetch.is_some() {
            return;
        }
        let ids: Vec<String> = openarc_native::defaults_strings(LIVE_FOLDER_IDS)
            .into_iter()
            .filter(|id| self.session.folders.iter().any(|folder| folder.id == *id))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.live_refreshed = Some(Instant::now());
        let surface = match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for the live folders: {error:#}");
                return;
            }
        };
        // SAFETY: the surface's handle is live while the surface is, which outlives the page here.
        let page =
            unsafe { self.engine.create_page_in_profile(surface.parent(), (800, 600), GITHUB_PULLS_URL, true, None) };
        let Some(page) = page else { return };
        #[cfg(target_os = "linux")]
        surface.set_page(page, self.engine.clone());
        let engine = self.engine.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut outcome = LiveOutcome::Failed;
            for _ in 0..ATTEMPTS {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let (sender, receiver) = async_channel::bounded(1);
                engine.evaluate(
                    page,
                    GITHUB_PULLS_EXPRESSION,
                    Box::new(move |value| {
                        sender.try_send(value).ok();
                    }),
                );
                let value = receiver.recv().await.ok().flatten();
                if let Some(answer) = live_outcome(value.as_deref()) {
                    outcome = answer;
                    break;
                }
            }
            this.update_in(cx, |this, window, cx| {
                this.close_live_fetch();
                match outcome {
                    LiveOutcome::Pages(pages) => {
                        let shown = this.session.shown_tab().map(|tab| tab.id().to_owned());
                        for id in &ids {
                            for gone in this.session.sync_live_folder(id, &pages, shown.as_deref()) {
                                this.unload_page(&gone);
                            }
                        }
                        this.schedule_save(cx);
                        cx.notify();
                    }
                    LiveOutcome::SignedOut if opening_login => {
                        this.session.open_tab(GITHUB_LOGIN_URL);
                        this.show_current_tab(window, cx);
                        this.schedule_save(cx);
                    }
                    LiveOutcome::SignedOut | LiveOutcome::Failed => {}
                }
            })
            .ok();
        });
        self.live_fetch = Some(LiveFetch { page, surface, _task: task });
    }

    pub(super) fn close_live_fetch(&mut self) {
        if let Some(fetch) = self.live_fetch.take() {
            self.engine.close(fetch.page);
            self.closing.insert(fetch.page, fetch.surface);
        }
    }
}
