//! A page in fullscreen through the Fullscreen API (`element.requestFullscreen()`, a player's fullscreen button), as
//! the Mac app's `followPageFullscreen` shows it: the window goes into full screen and the page fills it alone, with
//! no docked sidebar, bars or panels; the sidebar still floats out over the page from the screen's edge. Leaving brings the window back if the page took it there. Escape (the engines' layers
//! take it before the page), the page's own `exitFullscreen()`, leaving the window's full screen, and another tab
//! showing all end it.

use gpui::{Context, Window};

use super::BrowserWindow;
use crate::engine::PageId;

#[derive(Default)]
pub(super) struct PageFullscreen {
    /// The page in fullscreen and its tab.
    shown: Option<(PageId, String)>,
    /// The window went into full screen for the page, and leaves it with the page.
    entered_window_fullscreen: bool,
    /// The window was in full screen at the last frame, so leaving it by its button or a shortcut ends the page's.
    window_was_fullscreen: bool,
}

impl BrowserWindow {
    /// Whether a page fills the window in fullscreen.
    pub(super) fn is_page_fullscreen(&self) -> bool {
        self.page_fullscreen.shown.is_some()
    }

    /// The sidebar stands beside the page. A page in fullscreen covers it, and with the tabs along the window's top it
    /// has no such place: then it floats out over the page.
    pub(super) fn sidebar_docked(&self) -> bool {
        self.sidebar_visible && !self.is_page_fullscreen() && !self.keeps_tabs_on_top()
    }

    /// Sends the floating sidebar away at once.
    pub(super) fn drop_hover_sidebar(&mut self) {
        self.hover_sidebar_task = None;
        self.hover_sidebar.jump(0.);
    }

    /// The page in fullscreen, if one is.
    pub(super) fn fullscreen_page(&self) -> Option<PageId> {
        self.page_fullscreen.shown.as_ref().map(|(page, _)| *page)
    }

    /// The engine says a page entered or left fullscreen.
    pub(super) fn page_fullscreen_changed(
        &mut self,
        page: PageId,
        fullscreen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if fullscreen {
            let tab = self.tabs_by_page.get(&page).cloned();
            // Only the tab on screen takes the window; any other page goes back at once, as in the Mac app.
            let Some(tab) = tab.filter(|tab| self.session.shown_tab().is_some_and(|shown| shown.id() == tab)) else {
                self.engine.exit_fullscreen(page);
                return;
            };
            if let Some((other, _)) = self.page_fullscreen.shown.take()
                && other != page
            {
                self.engine.exit_fullscreen(other);
            }
            self.page_fullscreen.shown = Some((page, tab));
            self.drop_hover_sidebar();
            self.show_page_tool_note(crate::ui::settings::t("browser.toast.exit_full_screen"), cx);
            // The window counts as in full screen from the frame it shows so, not while it is still going there.
            let already = window.is_fullscreen();
            self.page_fullscreen.window_was_fullscreen = already;
            if !already {
                self.page_fullscreen.entered_window_fullscreen = true;
                window.toggle_fullscreen();
            }
        } else if self.page_fullscreen.shown.as_ref().is_some_and(|(shown, _)| *shown == page) {
            self.leave_page_fullscreen(window);
        }
        cx.notify();
    }

    /// Each frame: another tab showing, or the window leaving full screen, takes the page out of fullscreen.
    pub(super) fn follow_page_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let window_fullscreen = window.is_fullscreen();
        let was = std::mem::replace(&mut self.page_fullscreen.window_was_fullscreen, window_fullscreen);
        if was && !window_fullscreen {
            self.drop_full_screen_note();
        }
        let Some((page, tab)) = self.page_fullscreen.shown.clone() else {
            if window_fullscreen && !was {
                let key = if cfg!(target_os = "macos") {
                    "browser.fullscreen.exit_note"
                } else {
                    "browser.toast.exit_full_screen_f11"
                };
                self.show_page_tool_note(crate::ui::settings::t(key), cx);
            }
            return;
        };
        let still_shown = self.session.shown_tab().is_some_and(|shown| shown.id() == tab.as_str())
            && self.tabs_by_page.get(&page).is_some_and(|owner| *owner == tab);
        if !still_shown {
            self.engine.exit_fullscreen(page);
            self.leave_page_fullscreen(window);
        } else if was && !window_fullscreen {
            // The window's own full screen ended: the page's ends with it, and the window stays where it went.
            self.page_fullscreen.entered_window_fullscreen = false;
            self.page_fullscreen.shown = None;
            self.engine.exit_fullscreen(page);
        }
    }

    /// The page is out of fullscreen: the window comes back out of full screen if the page took it there.
    fn leave_page_fullscreen(&mut self, window: &mut Window) {
        self.page_fullscreen.shown = None;
        self.drop_full_screen_note();
        if std::mem::take(&mut self.page_fullscreen.entered_window_fullscreen) && window.is_fullscreen() {
            crate::platform::leave_full_screen(window);
        }
    }
}
