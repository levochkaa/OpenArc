//! Peek over the window (`ui/peek.rs` draws the card): a Shift-clicked link of the window's page opens in a card over
//! it. The page behind steps back and dims as the AppKit interface's does: the compositor scales its view about its
//! middle (`PageSurface::set_scale`), and the window paints the dimming and its corners over it. Showing another tab
//! puts the card away with its page; showing the tab again brings it back in place.

use gpui::{Bounds, Context, Pixels, Point, Subscription, Window, WindowHandle, point, prelude::*, px, size};

use super::{BrowserWindow, windows};
use crate::ui::{
    motion::Animated,
    peek::{self, PageProfile, PeekEvent, PeekPanel, PeekSpace, Placement},
};

#[cfg(target_os = "macos")]
thread_local! {
    /// The pages of pinned tabs and Favorites on screen, with their tabs' pinned addresses, for the setting that opens
    /// their links to other sites in Peek.
    static PINNED_PAGES: std::cell::RefCell<std::collections::HashMap<crate::engine::PageId, Option<String>>> =
        std::cell::RefCell::default();
}

#[cfg(target_os = "macos")]
/// Notes whether `page` shows a pinned tab or a Favorite (`Some`, with its pinned address) or another tab (`None`).
pub(super) fn note_pinned_page(page: crate::engine::PageId, pinned: Option<Option<String>>) {
    PINNED_PAGES.with(|pages| match pinned {
        Some(home) => {
            pages.borrow_mut().insert(page, home);
        }
        None => {
            pages.borrow_mut().remove(&page);
        }
    });
}

#[cfg(target_os = "macos")]
/// Whether a link clicked in `page`, which shows `from`, opens in Peek instead (`peeksNavigation`): with Settings'
/// Peek for links to other sites on, a pinned tab's or a Favorite's link to another site than the one it shows and
/// its pinned one.
pub(super) fn peeks_link(page: crate::engine::PageId, from: &str, url: &str) -> bool {
    if !openarc_native::defaults_bool(crate::ui::settings::prefs::key::PEEK_OTHER_SITES, false) {
        return false;
    }
    let Some(home) = PINNED_PAGES.with(|pages| pages.borrow().get(&page).cloned()) else { return false };
    openarc_core::link_routing::peeks_link_from_pinned_tab(from, url, home.as_deref())
}

/// The window's Peek card and how far the page behind it has stepped back.
pub(super) struct PeekState {
    panel: Option<WindowHandle<PeekPanel>>,
    panel_id: Option<gpui::EntityId>,
    /// The tab whose page the card covers: showing another puts the card away until the tab shows again.
    tab: Option<String>,
    /// The card is put away while another tab shows.
    hidden: bool,
    /// 0 the page as it is, 1 stepped back and dimmed.
    back: Animated,
    /// The card's address, for the Peek badge on its tab's row.
    page_url: Option<String>,
    _events: Option<Subscription>,
    _address: Option<Subscription>,
}

impl Default for PeekState {
    fn default() -> Self {
        Self {
            panel: None,
            panel_id: None,
            tab: None,
            hidden: false,
            back: Animated::new(0.),
            page_url: None,
            _events: None,
            _address: None,
        }
    }
}

impl BrowserWindow {
    /// The zoom commands while a Peek card shows over the shown tab: they zoom the card's page, as the Mac app's card
    /// takes them, and the page behind keeps its zoom. False without a card.
    pub(super) fn zoom_peek(&mut self, step: crate::ui::zoom::Step, cx: &mut Context<Self>) -> bool {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let Some(panel) = self.peek.panel.filter(|_| !self.peek.hidden && self.peek.tab == shown) else { return false };
        panel.update(cx, |panel, _, cx| panel.zoom(step, cx)).is_ok()
    }
}

impl BrowserWindow {
    /// A Shift-clicked link of the window's page opens in Peek; another Shift-click replaces the card's page.
    pub(crate) fn open_peek(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::engine::switching::opens_small_windows() {
            self.open_in_new_tab(&url, window, cx);
            return;
        }
        if let Some(panel) = self.peek.panel {
            panel.update(cx, |panel, _, cx| panel.load(url, cx)).ok();
            return;
        }
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        self.present_peek(url, tab, window, cx);
    }

    fn present_peek(&mut self, url: String, tab: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(area) = self.split_area else { return };
        // The card's window covers the page's column of the window, top to bottom: the sidebar stays usable.
        let viewport = window.viewport_size();
        let origin = window.bounds().origin;
        let panel_bounds = Bounds::new(origin + point(area.origin.x, px(0.)), size(area.size.width, viewport.height));
        // Where the pointer is now, not where the click was: the card grows around it.
        #[cfg(target_os = "macos")]
        let pointer_y = px(openarc_native::pip::mouse_location().1 as f32) - origin.y;
        #[cfg(not(target_os = "macos"))]
        let pointer_y = window.mouse_position().y;
        let placement = Placement { area: Bounds::new(point(px(0.), area.origin.y), area.size), pointer_y };
        let profile = {
            let tab = self.session.tab(&tab);
            let directory =
                tab.filter(|tab| !tab.is_favorite()).and_then(|tab| self.session.space_profile(tab.space_id()));
            PageProfile { incognito: self.windows.incognito, path: crate::profiles::path(directory.as_deref()) }
        };
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(panel_bounds)),
            titlebar: None,
            kind: gpui::WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        // Open In offers the window's Spaces, none in a window without them.
        let spaces: Vec<PeekSpace> = if self.is_spaceless() {
            Vec::new()
        } else {
            self.session
                .spaces
                .iter()
                .map(|space| PeekSpace {
                    id: space.id.clone(),
                    title: if space.title.is_empty() { "Space".to_owned() } else { space.title.clone() },
                    icon: space.system_image_name.clone(),
                })
                .collect()
        };
        let engine = self.engine.clone();
        let (sender, receiver) = async_channel::unbounded();
        let parent = crate::platform::native_view(window);
        let opened = cx.open_window(options, move |popup, cx| {
            cx.new(|cx| PeekPanel::new(engine, url, profile, placement, spaces, receiver, popup, cx))
        });
        let Ok(handle) = opened else { return };
        let Ok(panel) = handle.update(cx, |panel, popup, cx| {
            // A clear borderless window without the system's shadow: the card draws its own.
            #[cfg(target_os = "macos")]
            if let Some(view) = crate::platform::native_view(popup) {
                // SAFETY: the card's own live window, on the main thread.
                unsafe { openarc_native::pip::clear_window(view) };
                // Unseen until its page's document has arrived (`PeekPanel::start_opening`).
                // SAFETY: as above.
                unsafe { openarc_native::pip::set_window_alpha(view, 0.) };
                // The card takes the keyboard, without bringing the app forward.
                // SAFETY: as above.
                unsafe { openarc_native::pip::make_key_window(view) };
            }
            if let Some(parent) = parent {
                crate::platform::attach_child_window(parent, popup);
            }
            let focus = gpui::Focusable::focus_handle(panel, cx);
            popup.focus(&focus, cx);
            cx.entity()
        }) else {
            return;
        };
        let weak = panel.downgrade();
        windows::add_page_owner(
            panel.entity_id(),
            move |page, cx| weak.upgrade().is_some_and(|panel| panel.read(cx).owns_page(page)),
            sender,
            cx,
        );
        self.peek._events = Some(cx.subscribe_in(&panel, window, |this, _, event: &PeekEvent, window, cx| {
            this.peek_event(event.clone(), window, cx);
        }));
        // The row of the card's tab shows the card's site while its close button does not.
        self.peek.page_url = Some(panel.read(cx).url().to_owned());
        self.peek._address = Some(cx.observe(&panel, |this, panel, cx| {
            let url = panel.read(cx).url().to_owned();
            if this.peek.page_url.as_deref() != Some(url.as_str()) {
                this.peek.page_url = Some(url);
                cx.notify();
            }
        }));
        // Where the card cannot wait unseen it sprang out as it was made, before this heard it.
        if !cfg!(target_os = "macos") {
            self.peek.back.set(1., peek::CARD_CLOSES);
        }
        self.peek.panel = Some(handle);
        self.peek.panel_id = Some(panel.entity_id());
        self.peek.tab = Some(tab);
        self.peek.hidden = false;
        cx.notify();
    }

    fn peek_event(&mut self, event: PeekEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // The page behind moves on the spring the card does not use.
            PeekEvent::Opening => self.peek.back.set(1., peek::CARD_CLOSES),
            PeekEvent::Closing => self.peek.back.set(0., peek::CARD_OPENS),
            PeekEvent::Closed => {
                // Undo, or Restore Last Closed Tab, opens the card again on the page it showed.
                if let Some(url) =
                    self.peek.panel.and_then(|panel| panel.update(cx, |panel, _, _| panel.url().to_owned()).ok())
                {
                    self.session.record_peek_closed(&url);
                }
                self.remove_peek(cx);
            }
            PeekEvent::OpenInTab(url) => {
                self.dismiss_peek(cx);
                self.session.open_tab(&url);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            PeekEvent::OpenInSpace(url, space) => {
                self.dismiss_peek(cx);
                if self.session.selected_space().id != space {
                    self.select_space(&space, window, cx);
                }
                self.session.open_tab(&url);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            PeekEvent::OpenInSplit(url) => {
                let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
                self.dismiss_peek(cx);
                let opened = self.session.open_tab(&url);
                if let Some(shown) = shown {
                    self.session.open_in_split_at(
                        &opened,
                        &shown,
                        crate::session::SplitInsertion::After,
                        openarc_core::sync::model::CoreTabSplitOrientation::Horizontal,
                    );
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
        }
        cx.notify();
    }

    /// The card leaves at once, its page with it, and the page behind comes back as it is.
    fn dismiss_peek(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = self.peek.panel {
            panel.update(cx, |panel, _, _| panel.close_page()).ok();
        }
        self.remove_peek(cx);
        self.peek.back.jump(0.);
    }

    fn remove_peek(&mut self, cx: &mut Context<Self>) {
        self.peek._events = None;
        self.peek._address = None;
        self.peek.page_url = None;
        self.peek.tab = None;
        self.peek.hidden = false;
        if let Some(id) = self.peek.panel_id.take() {
            windows::remove_page_owner(id, cx);
        }
        if let Some(panel) = self.peek.panel.take() {
            cx.defer(move |cx| {
                panel.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
        cx.notify();
    }

    /// Each frame: the page behind keeps moving, and a card whose tab the window no longer shows is put away with
    /// its page, as the AppKit interface's `hideForOtherTab`; it comes back in place, without its opening motion,
    /// once the tab shows again.
    pub(super) fn track_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.back.is_running() {
            window.request_animation_frame();
        }
        let Some(panel) = self.peek.panel else { return };
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let away = self.peek.tab != shown;
        if away == self.peek.hidden {
            return;
        }
        self.peek.hidden = away;
        self.peek.back.jump(if away { 0. } else { 1. });
        let parent = crate::platform::native_view(window);
        cx.defer(move |cx| {
            panel
                .update(cx, |panel, popup, cx| {
                    if away {
                        crate::platform::put_away_child_window(popup);
                    } else {
                        if let Some(parent) = parent {
                            crate::platform::bring_back_child_window(parent, popup);
                        }
                        panel.focus_page(popup, cx);
                    }
                })
                .ok();
        });
    }

    /// The address in the card over `tab`'s page, shown or put away with its tab (`peekPagesByTabID`): its row shows
    /// a Peek badge with the site's icon.
    pub(super) fn peek_page(&self, tab: &str) -> Option<&str> {
        self.peek.panel.as_ref()?;
        (self.peek.tab.as_deref() == Some(tab)).then(|| self.peek.page_url.as_deref().unwrap_or_default())
    }

    /// The page behind the card while it steps back, in its frame of `width` x `height`: how far its view shows from
    /// the frame's corner, how large, and how much of it shows through the dimming.
    pub(super) fn peek_page_behind(&self, width: Pixels, height: Pixels) -> Option<(Point<Pixels>, f32, f32)> {
        let back = self.peek.back.value();
        if back == 0. {
            return None;
        }
        let scale = 1. - (1. - peek::PAGE_SCALE) * back;
        let opacity = 1. - (1. - peek::PAGE_OPACITY) * back;
        Some((point(width * ((1. - scale) / 2.), height * ((1. - scale) / 2.)), scale, opacity))
    }
}
