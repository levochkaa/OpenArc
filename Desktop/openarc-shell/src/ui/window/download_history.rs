//! Share profile history across windows, keeping private windows entirely in memory.

mod store;

use super::BrowserWindow;
use std::collections::HashMap;

use crate::engine::{Download, DownloadState, PageId};
use gpui::{App, Context, Entity, EventEmitter, Global, prelude::*};
pub(super) use store::{Histories, PrivateRoute, Row};

struct Shared(Entity<Histories>);
impl Global for Shared {}

pub(super) fn regular_downloads_active(cx: &App) -> bool {
    cx.try_global::<Shared>().is_some_and(|shared| shared.0.read(cx).has_active_downloads())
}

/// The page each running download began on, by the engine's number of the download. Chromium names it no longer once
/// that page shows another document, and the first tab of an empty window puts in its blank one after the start.
#[derive(Default)]
pub(super) struct SourcePages(HashMap<u32, PageId>);

impl SourcePages {
    /// Gives a download the page it began on while that one `lives`.
    pub(super) fn restore(&mut self, download: &mut Download, lives: impl Fn(PageId) -> bool) {
        let began = if download.state == DownloadState::InProgress {
            match download.page {
                0 => self.0.get(&download.id).copied(),
                page => self.0.insert(download.id, page),
            }
        } else {
            self.0.remove(&download.id)
        };
        if download.page == 0 {
            download.page = began.filter(|page| lives(*page)).unwrap_or_default();
        }
    }
}

struct Change {
    profile: String,
    progress: Option<Row>,
}
impl EventEmitter<Change> for Histories {}

fn record(store: &mut Histories, profile: String, download: &Download, cx: &mut Context<Histories>) {
    let row = store.apply(&profile, download, std::time::SystemTime::now());
    let progress = (row.state == DownloadState::InProgress).then_some(row);
    cx.emit(Change { profile, progress });
    // Panel and detached downloads bypass BrowserWindow::handle_page_event.
    #[cfg(target_os = "macos")]
    cx.defer(crate::ui::updates::report_activity);
}

/// Detached private transfers update the session directly, with no tab or window side effects.
pub(super) fn private_update(history: Entity<Histories>, mut download: Download, cx: &mut App) {
    history.update(cx, |store, cx| {
        if let Some(profile) = store.identify(crate::profiles::WINDOW_PROFILE, &mut download) {
            record(store, profile, &download, cx);
        }
    });
}

pub(super) fn public_history(cx: &App) -> Option<&Histories> {
    cx.try_global::<Shared>().map(|shared| shared.0.read(cx))
}

/// A regular Chrome download whose tab is gone needs no destination window.
pub(super) fn detached(mut download: Download, cx: &mut App) {
    let Some(history) = cx.try_global::<Shared>().map(|shared| shared.0.clone()) else { return };
    let Some(path) = download.profile_path.as_deref() else { return };
    let Some(owner) = crate::profiles::profiles()
        .into_iter()
        .find(|profile| crate::profiles::directory(&profile.directory_name).as_deref() == Some(path))
    else {
        return;
    };
    history.update(cx, |store, cx| {
        if let Some(profile) = store.identify(&owner.directory_name, &mut download) {
            record(store, profile, &download, cx);
        }
    });
}

impl BrowserWindow {
    pub(super) fn download_history(private: bool, cx: &mut Context<Self>) -> Entity<Histories> {
        let history = if private {
            super::windows::private_downloads(cx).unwrap_or_else(|| cx.new(|_| Histories::default()))
        } else if let Some(shared) = cx.try_global::<Shared>() {
            shared.0.clone()
        } else {
            let history = cx.new(|_| Histories::new(crate::profiles::root()));
            cx.set_global(Shared(history.clone()));
            history
        };
        cx.subscribe(&history, |this, _, change: &Change, cx| {
            if change.profile == this.download_profile {
                this.refresh_downloads(change.progress.as_ref(), cx);
            }
        })
        .detach();
        history
    }

    pub(super) fn note_private_download_page(&self, page: crate::engine::PageId, cx: &mut Context<Self>) {
        if self.is_incognito() {
            let owner = cx.entity_id();
            self.download_history.update(cx, |store, _| store.note_private_page(page, owner));
        }
    }

    pub(super) fn select_download_profile(&mut self, cx: &mut Context<Self>) {
        let name = self.session.shown_page_profile();
        if name != self.download_profile {
            self.download_profile = name;
            self.refresh_downloads(None, cx);
        }
    }

    fn refresh_downloads(&mut self, progress: Option<&Row>, cx: &mut Context<Self>) {
        if let Some(row) = progress {
            self.library.seen.insert(row.id, row.started);
            if let Some(old) = self.downloads.iter_mut().find(|old| old.id == row.id) {
                *old = row.clone();
            } else {
                self.downloads.insert(0, row.clone());
            }
        } else {
            self.downloads = self.download_history.update(cx, |store, _| store.rows(&self.download_profile));
            self.library.seen = self.downloads.iter().map(|row| (row.id, row.started)).collect();
        }
        if let Some(open) = &self.downloads_tray {
            let downloads = self.tray_downloads();
            open.view.update(cx, |tray, cx| tray.set_downloads(downloads, cx));
            self.fit_downloads_popup(cx);
        }
        cx.notify();
    }

    pub(super) fn tray_downloads(&self) -> Vec<Download> {
        self.downloads.iter().map(|row| row.download.clone()).collect()
    }

    pub(super) fn has_download(&self, download: &Download, cx: &App) -> bool {
        self.download_history.read(cx).knows(download)
    }

    pub(super) fn download_updated(&mut self, download: Download, cx: &mut Context<Self>) {
        let fallback = if self.tabs_by_page.contains_key(&download.page) {
            self.page_profile(download.page)
        } else {
            self.download_profile.clone()
        };
        self.download_updated_from(download, &fallback, cx);
    }

    pub(super) fn download_updated_from(&mut self, mut download: Download, fallback: &str, cx: &mut Context<Self>) {
        let Some(profile) = self.download_history.update(cx, |store, _| store.identify(fallback, &mut download)) else {
            return;
        };
        let visible = profile == self.download_profile;
        self.note_download_update(&download, visible, cx);
        self.max_download_updated(&mut download, cx);
        self.download_history.update(cx, |store, cx| record(store, profile, &download, cx));
    }

    pub(super) fn remove_downloads(&self, row: Option<u32>, cx: &mut Context<Self>) {
        let profile = self.download_profile.clone();
        self.download_history.update(cx, |store, cx| {
            store.remove(&profile, row);
            cx.emit(Change { profile, progress: None });
        });
    }

    pub(super) fn rename_download(&self, id: u32, from: &str, to: &str, cx: &mut Context<Self>) {
        self.download_history.update(cx, |store, cx| {
            if let Some(profile) = store.rename(id, from, to) {
                cx.emit(Change { profile, progress: None });
            }
        });
    }

    pub(super) fn cancel_download(&self, id: u32, cx: &App) {
        if let Some((_, engine)) = self.download_history.read(cx).running().find(|(row, _)| *row == id) {
            self.engine.cancel_download(engine);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(page: PageId, state: DownloadState) -> Download {
        Download {
            profile_path: None,
            id: 7,
            page,
            file_name: "a.zip".into(),
            url: "https://example.test/a.zip".into(),
            path: "/synthetic/a.zip".into(),
            received_bytes: 45,
            total_bytes: 100,
            bytes_per_second: 5,
            state,
            insecure: false,
            harmful: false,
        }
    }

    #[test]
    fn a_download_keeps_the_page_it_began_on_until_it_ends_or_the_page_closes() {
        let mut pages = SourcePages::default();
        let mut restored = |page, state, lives: bool| {
            let mut download = update(page, state);
            pages.restore(&mut download, |_| lives);
            download.page
        };
        assert_eq!(restored(0, DownloadState::InProgress, true), 0);
        assert_eq!(restored(42, DownloadState::InProgress, true), 42);
        assert_eq!(restored(0, DownloadState::InProgress, true), 42);
        assert_eq!(restored(0, DownloadState::InProgress, false), 0);
        assert_eq!(restored(0, DownloadState::Canceled, true), 42);
        assert_eq!(restored(0, DownloadState::Complete, true), 0);
    }
}
