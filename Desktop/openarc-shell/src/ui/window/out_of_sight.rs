//! Picture in Picture on leaving the window: a playing video follows the person when they go to another app, another
//! Space or minimize the window, and returns to its page when they come back.

use std::time::Duration;

use gpui::{Context, Window};

use super::BrowserWindow;

/// Passing over the window (switching apps through it, a Space swipe that turns back) moves no video.
const SETTLE: Duration = Duration::from_millis(300);
/// The share of the page the front app's windows cover from which its video counts as out of sight. Less, such as
/// two windows side by side, leaves the video in view.
#[cfg(target_os = "macos")]
const COVERED: f64 = 0.5;

impl BrowserWindow {
    pub(super) fn observe_sight(window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_visibility(window, |this, _, window, cx| this.sight_may_change(window, cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| this.sight_may_change(window, cx)).detach();
    }

    fn sight_may_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            self.sight_check = None;
            self.set_out_of_sight(false, cx);
            return;
        }
        self.sight_check = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update_in(cx, |this, window, cx| {
                if let Some(out) = this.is_out_of_sight(window) {
                    this.set_out_of_sight(out, cx);
                }
            })
            .ok();
        }));
    }

    /// Whether the person cannot see the page: another app covers it, or the window is in the Dock or on another
    /// Space. `None` while the screen is locked or asleep, which hides every window but is not leaving this one.
    fn is_out_of_sight(&self, window: &Window) -> Option<bool> {
        #[cfg(target_os = "macos")]
        {
            if openarc_native::screen_away() {
                return None;
            }
            let (left, width) = self.page_frame_at_rest(window.viewport_size().width);
            if crate::platform::covered_by_front_app(window, left, width) >= COVERED {
                return Some(true);
            }
        }
        Some(!window.visibility().is_visible())
    }

    fn set_out_of_sight(&mut self, out: bool, cx: &mut Context<Self>) {
        if self.out_of_sight == out {
            return;
        }
        self.out_of_sight = out;
        let mut visible = self.visible_tab_ids();
        if !out {
            for tab in self.tab_media.picture_in_picture_on_returning_to_window(&visible) {
                if let Some(live) = self.pages.get(&tab) {
                    self.engine.set_picture_in_picture(live.page, false);
                }
            }
            return;
        }
        // Going to Picture in Picture would end the page's fullscreen, which has a Space of its own to come back to.
        if self.is_page_fullscreen() || !openarc_native::defaults_bool("browser.settings.pictureInPictureEnabled", true)
        {
            return;
        }
        if let Some(shown) = self.session.shown_tab() {
            visible.sort_by_key(|tab| tab != shown.id());
        }
        if let Some(tab) = self.tab_media.picture_in_picture_on_leaving_window(&visible) {
            self.ask_picture_in_picture(tab, cx);
        }
    }
}
