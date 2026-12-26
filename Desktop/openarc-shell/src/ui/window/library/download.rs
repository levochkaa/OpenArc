//! The Library's next section, download-only tabs, and the badge that lands on the Library button.

use crate::clock::Instant;

use super::{BrowserWindow, Download, DownloadState, LibrarySection, LibraryState, Theme, Weight, symbol};
use gpui::{AnyElement, Context, Window, div, prelude::*, px, svg};

/// A failed or malformed history read never authorizes a close. A fresh engine page can have one bootstrap entry.
fn blank_history(answer: &str) -> bool {
    let Ok(history) = serde_json::from_str::<serde_json::Value>(answer) else { return false };
    let Some(entries) = history["entries"].as_array() else { return false };
    match entries.as_slice() {
        [] => matches!(history["currentIndex"].as_i64(), Some(-1 | 0)),
        [entry] => history["currentIndex"] == 0 && matches!(entry["url"].as_str(), Some("" | "about:blank")),
        _ => false,
    }
}

impl LibraryState {
    /// Keep the open section and its query intact until the Library closes.
    pub(super) fn prepare_downloads(&mut self) {
        if std::mem::take(&mut self.reveal_download) && self.last == LibrarySection::Downloads {
            self.spaces.jump(0.);
            self.search = None;
            self.filter = None;
            self.download_scroll.set_offset(Default::default());
        }
    }

    fn note_download(&mut self, id: u32, state: DownloadState) {
        if !self.seen.contains_key(&id) && matches!(state, DownloadState::InProgress | DownloadState::Complete) {
            self.last = LibrarySection::Downloads;
            self.reveal_download = true;
            if self.section.is_none() {
                self.prepare_downloads();
            }
            self.flight = Some(Flight { id, path: None, pop: None });
        }
    }
}

impl BrowserWindow {
    pub(in crate::ui::window) fn note_download_update(
        &mut self,
        download: &Download,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        if visible {
            self.library.note_download(download.id, download.state);
        }
        // Once the transfer ends, the engine no longer needs the page to report its progress.
        let page = download.page;
        if download.state == DownloadState::InProgress || page == 0 {
            return;
        }
        let Some(tab) = self.tabs_by_page.get(&page).cloned() else { return };
        if !self.session.can_close_download_tab(&tab, &download.url)
            || self.downloads.iter().any(|old| old.id == download.id && (old.page != page || old.url != download.url))
        {
            return;
        }
        let Some(owner) = super::super::windows::browser_handle(cx.entity_id(), cx) else { return };
        let source = download.url.clone();
        let (send, receive) = async_channel::bounded(1);
        self.engine.devtools(
            page,
            "Page.getNavigationHistory",
            "{}",
            Box::new(move |answer| {
                send.try_send(answer).ok();
            }),
        );
        cx.spawn(async move |_, cx| {
            let Ok(Some(history)) = receive.recv().await else { return };
            if !blank_history(&history) {
                return;
            }
            owner
                .update(cx, |this, window, cx| {
                    // The person could have reused, moved, or pinned this tab while the engine answered.
                    if this.tabs_by_page.get(&page) == Some(&tab)
                        && this.session.can_close_download_tab(&tab, &source)
                        && this.session.tab(&tab).is_some_and(|tab| !tab.loading)
                    {
                        this.session.restore_download_favorite(&tab);
                        this.close_tab_quietly(&tab, window, cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(in crate::ui::window) fn render_download_flight(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut flight = self.library.flight.take()?;
        let download = self.downloads.iter().find(|item| item.id == flight.id)?;
        let state = download.state;
        if matches!(state, DownloadState::Canceled | DownloadState::Interrupted) {
            return None;
        }
        let reduced = crate::ui::motion::reduce_motion();
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let target = self
            .tooltips
            .anchors
            .borrow()
            .get("browser.sidebar.library")
            .filter(|_| self.sidebar_docked() && self.library.section.is_none())
            .map(|bounds| bounds.center());
        let (x, y) = target.map_or_else(
            || (if self.sidebar_on_right { width - 34. } else { 34. }, height - 37.),
            |center| (f32::from(center.x) + 10., f32::from(center.y) - 12.),
        );
        let (started, path) = flight.path.get_or_insert_with(|| {
            let pointer = window.mouse_position();
            let (u, v) = (f32::from(pointer.x), f32::from(pointer.y));
            let source = if (0.0..width).contains(&u) && (0.0..height).contains(&v) {
                (u, (v - 19.).max(0.))
            } else {
                (width / 2., height / 2.)
            };
            (Instant::now(), Projectile { source, target: (x, y) })
        });
        let time = started.elapsed().as_secs_f32();
        if !reduced && time < path.duration() {
            let (x, y, side) = path.badge(time);
            let arrow = symbol("arrow.down", 12., Weight::Bold);
            self.library.flight = Some(flight);
            window.request_animation_frame();
            return Some(
                div()
                    .absolute()
                    .left(px(x - side / 2.))
                    .top(px(y - side / 2.))
                    .size(px(side))
                    .rounded_full()
                    .bg(gpui::rgb(0x121212))
                    .border_1()
                    .border_color(gpui::white())
                    .flex()
                    .justify_center()
                    .items_center()
                    .opacity((time / 0.05).min(1.))
                    .child(svg().path(arrow.path).size(px(side / 2.)).text_color(gpui::white()))
                    .into_any_element(),
            );
        }
        if state == DownloadState::InProgress {
            // A later engine update wakes the window when the transfer finishes.
            self.library.flight = Some(flight);
            return None;
        }
        let time = flight.pop.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        if time >= 0.4 || download.path.is_empty() {
            return None;
        }
        let name = download.file_name.clone();
        let side = if reduced { 32. } else { 32. * (0.35 + 0.65 * (time / 0.08).min(1.)) };
        let y = if reduced { y } else { y + interpolate(time, &[(0.08, -2.), (0.15, 12.), (0.3, -1.5), (0.45, 0.)]) };
        self.library.flight = Some(flight);
        window.request_animation_frame();
        Some(
            div()
                .absolute()
                .left(px(x - side / 2.))
                .top(px(y - side / 2.))
                .size(px(side))
                .opacity(((0.4 - time) / 0.1).min(1.))
                .child(self.file_icon(&name, 24., window, theme, cx))
                .into_any_element(),
        )
    }
}

pub(super) struct Flight {
    id: u32,
    path: Option<(Instant, Projectile)>,
    pop: Option<Instant>,
}

/// The same gravity, travel time and diameter keyframes as BrowserDownloadProjectile.
struct Projectile {
    source: (f32, f32),
    target: (f32, f32),
}

impl Projectile {
    fn duration(&self) -> f32 {
        0.84 + 0.000228 * (self.target.0 - self.source.0).hypot(self.target.1 - self.source.1)
    }

    fn badge(&self, time: f32) -> (f32, f32, f32) {
        let duration = self.duration();
        let progress = (time / duration).clamp(0., 1.);
        let x = self.source.0 + (self.target.0 - self.source.0) * progress;
        let y = self.source.1 + (self.target.1 - self.source.1) * progress + 1267. * time * (time - duration);
        let keys = [(0., 26.), (0.18, 38.), (0.46, 27.), (0.6, 21.), (0.8, 14.), (1., 8.)];
        (x, y, interpolate(progress, &keys))
    }
}

fn interpolate(time: f32, keys: &[(f32, f32)]) -> f32 {
    for (&(start, a), &(end, b)) in keys.iter().zip(keys.iter().skip(1)) {
        if time < end {
            return a + (b - a) * ((time - start) / (end - start)).max(0.);
        }
    }
    keys.last().map_or(0., |key| key.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicitly_empty_history_allows_removal() {
        assert!(blank_history(r#"{"currentIndex":0,"entries":[]}"#));
        assert!(blank_history(r#"{"currentIndex":0,"entries":[{"url":"about:blank"}]}"#));
        for history in [
            "",
            "{}",
            r#"{"entries":[]}"#,
            r#"{"currentIndex":0,"entries":[{}]}"#,
            r#"{"currentIndex":0,"entries":[{"url":"https://files.example/report"}]}"#,
            r#"{"currentIndex":0,"entries":[{"url":"about:blank"},{"url":"https://forms.example/"}]}"#,
        ] {
            assert!(!blank_history(history), "{history}");
        }
    }

    #[test]
    fn a_new_download_changes_the_next_visit_only_once() {
        let mut library = LibraryState { section: Some(LibrarySection::Archive), ..Default::default() };
        library.note_download(7, DownloadState::InProgress);
        assert_eq!(library.section, Some(LibrarySection::Archive));
        assert_eq!(library.last, LibrarySection::Downloads);
        library.seen.insert(7, std::time::SystemTime::now());
        library.section = None;
        library.prepare_downloads();
        assert!(!library.reveal_download);
        library.note_download(8, DownloadState::Complete);
        library.last = LibrarySection::Media;
        library.note_download(7, DownloadState::Complete);
        assert_eq!(library.last, LibrarySection::Media);
        assert_eq!(library.flight.unwrap().id, 8);
    }

    #[test]
    fn the_badge_lands_on_the_library_button_on_either_side() {
        for x in [34., 1246.] {
            let path = Projectile { source: (640., 415.), target: (x, 740.) };
            assert_eq!(path.badge(0.), (640., 415., 26.));
            assert_eq!(path.badge(path.duration()), (x, 740., 8.));
        }
    }
}
