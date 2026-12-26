//! Peek over the window (`ui/peek.rs` draws the card): a Shift-clicked link of the window's page opens in a card over
//! it. The page behind steps back and dims as the AppKit interface's does: the compositor scales its view about its
//! middle (`PageSurface::set_scale`), and on macOS the view itself fades with it. Showing another tab
//! puts the card away with its page; showing the tab again brings it back in place.

use std::collections::HashMap;

use gpui::{App, Bounds, Context, Pixels, Point, Subscription, Window, WindowHandle, point, prelude::*, px, size};

use super::{BrowserWindow, windows};
use crate::{
    engine::PageId,
    session::{Session, TabId},
    ui::{
        motion::Animated,
        peek::{self, PageProfile, PeekEvent, PeekPanel, PeekSpace, Placement},
    },
};

struct PinnedPage {
    current: String,
    home: Option<String>,
}

thread_local! {
    /// Chromium asks synchronously while GPUI cannot be entered. Keep the tab's live and pinned addresses together.
    static PINNED_PAGES: std::cell::RefCell<HashMap<PageId, PinnedPage>> = Default::default();
}

/// A pinned tab or Favorite supplies its current address and optional home. Unpinning or closing removes both.
pub(super) fn note_pinned_page(page: PageId, pinned: Option<(&str, Option<&str>)>) {
    PINNED_PAGES.with_borrow_mut(|pages| {
        let Some((current, home)) = pinned else {
            pages.remove(&page);
            return;
        };
        if pages.get(&page).is_none_or(|old| old.current != current || old.home.as_deref() != home) {
            pages.insert(page, PinnedPage { current: current.to_owned(), home: home.map(str::to_owned) });
        }
    });
}

fn other_site(page: PageId, from: Option<&str>, url: &str) -> bool {
    PINNED_PAGES.with_borrow(|pages| {
        pages.get(&page).is_some_and(|pinned| {
            openarc_core::link_routing::peeks_link_from_pinned_tab(
                from.unwrap_or(&pinned.current),
                url,
                pinned.home.as_deref(),
            )
        })
    })
}

#[cfg(target_os = "macos")]
pub(super) fn peeks_link(page: PageId, from: &str, url: &str) -> bool {
    crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::PEEK_OTHER_SITES, false)
        && other_site(page, Some(from), url)
}

/// The embedded engine only offers CURRENT_TAB after checking the gesture, transition and frame.
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn peeks_embedded_link(
    page: PageId,
    url: &str,
    disposition: i32,
    gesture: bool,
    flag: impl Fn(&str, bool) -> bool,
) -> bool {
    use crate::ui::settings::prefs::key;
    const CURRENT_TAB: i32 = 1;
    const NEW_WINDOW: i32 = 6;
    gesture
        && match disposition {
            NEW_WINDOW => flag(key::PEEK, true),
            CURRENT_TAB => flag(key::PEEK_OTHER_SITES, false) && other_site(page, None, url),
            _ => false,
        }
}

/// Each window keeps its own cards even when its session is shared with another window.
pub(super) type PeekState = HashMap<TabId, Card>;

pub(super) struct Card {
    panel: WindowHandle<PeekPanel>,
    id: gpui::EntityId,
    state: CardState,
    /// The page area and the window's height the card was last placed for.
    place: (Bounds<Pixels>, Pixels),
    _events: Subscription,
    _address: Subscription,
    _release: Subscription,
}

struct CardState {
    source: PageId,
    directory: Option<String>,
    url: String,
    hidden: bool,
    closing: bool,
    /// 0 the page as it is, 1 stepped back and dimmed.
    back: Animated,
    #[cfg(target_os = "macos")]
    fade: Option<openarc_native::pip::PeekPageFade>,
}

impl CardState {
    fn new(source: PageId, directory: Option<String>, url: String) -> Self {
        Self {
            source,
            directory,
            url,
            hidden: false,
            closing: false,
            back: Animated::new(0.),
            #[cfg(target_os = "macos")]
            fade: None,
        }
    }

    /// A closed or handed-off page no longer owns a card, even if its row is still in the sidebar.
    fn belongs_to(&self, session: &Session, tab: &str, page: Option<PageId>) -> bool {
        page == Some(self.source) && session.tab(tab).is_some_and(|tab| session.tab_profile(tab) == self.directory)
    }

    /// A new tab takes the selected Space's profile. A hidden card, or a Favorite from the window's
    /// profile shown in a Space using another one, cannot silently open a page there.
    fn can_open_tab(&self, session: &Session) -> bool {
        !self.hidden && !self.closing && self.directory == session.space_profile(&session.selected_space().id)
    }

    fn close_by_user(&mut self, session: &mut Session, tab: &str, url: &str) {
        if !self.closing {
            self.close(peek::ClosePhase::Requested);
            session.record_peek_closed(tab, url);
        }
    }

    fn active_url(&self) -> Option<&str> {
        (!self.closing).then_some(self.url.as_str())
    }

    fn close(&mut self, phase: peek::ClosePhase) {
        self.closing = true;
        #[cfg(target_os = "macos")]
        self.fade.take();
        if let peek::ClosePhase::Animating(start) = phase
            && !self.hidden
        {
            self.back.set(0., peek::CARD_OPENS);
            if let Some(start) = start {
                self.back.value_at(start);
            }
        }
    }

    /// Switching tabs skips both springs, even if the card was still opening.
    fn set_hidden(&mut self, hidden: bool) -> bool {
        if self.hidden == hidden || (!hidden && self.closing) {
            return false;
        }
        self.hidden = hidden;
        #[cfg(target_os = "macos")]
        self.fade.take();
        self.back.jump(if hidden { 0. } else { 1. });
        true
    }
}

impl Card {
    fn dispose(&self, cx: &mut App) {
        windows::remove_page_owner(self.id, cx);
        let panel = self.panel;
        cx.defer(move |cx| {
            panel
                .update(cx, |panel, popup, _| {
                    panel.close_page();
                    popup.remove_window();
                })
                .ok();
        });
    }
}

/// Only one layer fades a page. A native view that returns without a card must also restore its opacity.
pub(super) fn page_fade(
    behind: Option<(Point<Pixels>, f32, f32)>,
    native: bool,
) -> (f32, Option<(Point<Pixels>, f32, f32)>) {
    if native { (behind.map_or(1., |(_, _, opacity)| opacity), None) } else { (1., behind) }
}

/// Sample the same spring used to shrink the page. Both animations begin when the card's layers commit.
#[cfg(any(target_os = "macos", test))]
fn opening_page_opacity() -> Vec<f64> {
    let curve = peek::CARD_CLOSES;
    let steps = (curve.duration() * 240.).ceil() as u32;
    (0..=steps)
        .map(|step| {
            let t = curve.duration() * f64::from(step) / f64::from(steps);
            1. - (1. - f64::from(peek::PAGE_OPACITY)) * curve.value(t)
        })
        .collect()
}

impl BrowserWindow {
    fn shown_peek(&self) -> Option<&Card> {
        let tab = self.session.shown_tab()?.id();
        self.peek
            .get(tab)
            .filter(|card| !card.state.hidden && card.state.belongs_to(&self.session, tab, self.shown_page()))
    }

    pub(crate) fn shown_peek_panel(&self) -> Option<WindowHandle<PeekPanel>> {
        self.shown_peek().filter(|card| !card.state.closing).map(|card| card.panel)
    }

    /// The source tab of a link the visible card wants to open in this window.
    pub(super) fn peek_opener(&self, id: gpui::EntityId) -> Option<PageId> {
        let card = self.shown_peek()?;
        (card.id == id && card.state.can_open_tab(&self.session)).then_some(card.state.source)
    }

    pub(super) fn zoom_peek(&mut self, step: crate::ui::zoom::Step, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.shown_peek() else { return false };
        card.panel.update(cx, |panel, _, cx| panel.zoom(step, cx)).is_ok()
    }

    pub(super) fn restore_peek(
        &mut self,
        tab: &str,
        source: PageId,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Switching directly between two cards keeps the page behind them dimmed. Capture the
        // presentation before selecting the new owner hides the old card and resets its animation.
        #[cfg(target_os = "macos")]
        let back = self.shown_peek().map(|card| card.state.back.value());
        self.select_tab(tab, window, cx);
        self.open_peek(source, url, window, cx);
        #[cfg(target_os = "macos")]
        if let Some(back) = back
            && let Some(card) = self.peek.get_mut(tab)
            && card.state.source == source
            && !card.state.hidden
            && !card.state.closing
        {
            card.state.back.jump(back);
            card.state.back.set(1., peek::CARD_CLOSES);
        }
    }

    /// The click and the focus change in a split can arrive in either order. A late click from a page
    /// already put away must never load its address over the tab that replaced it.
    pub(super) fn open_peek(&mut self, source: PageId, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs_by_page.get(&source).cloned() else { return };
        if self.pane_pages.contains(&source) && self.live_split().is_some_and(|group| group.tab_ids.contains(&tab)) {
            self.focus_split_pane(&tab, window, cx);
        }
        if self.shown_page() != Some(source) || self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
            return;
        }
        let Some(owner) = self.session.tab(&tab) else { return };
        let state = CardState::new(source, self.session.tab_profile(owner), url);
        if !crate::engine::switching::opens_small_windows() {
            // The fallback tab is created in the selected Space, which need not own this Favorite.
            if state.can_open_tab(&self.session) {
                self.open_in_new_tab(&state.url, window, cx);
            }
            return;
        }
        self.sync_peeks(window, cx);
        if let Some(card) = self.peek.get(&tab) {
            if !card.state.closing && card.panel.update(cx, |panel, _, cx| panel.load(state.url.clone(), cx)).is_ok() {
                return;
            }
            self.remove_peek(&tab, cx);
        }
        self.present_peek(state, tab, window, cx);
    }

    fn present_peek(&mut self, mut state: CardState, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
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
        let path = crate::profiles::path(state.directory.as_deref());
        if state.directory.is_some() && path.is_none() {
            return;
        }
        let profile = PageProfile {
            incognito: self.windows.incognito,
            path,
            directory: state.directory.clone().unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned()),
        };
        let url = state.url.clone();
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(panel_bounds)),
            titlebar: None,
            kind: crate::ui::panel_kind(window, panel_bounds.origin - origin),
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
                    title: if space.title.is_empty() {
                        crate::ui::settings::t("browser.share.kind.space")
                    } else {
                        space.title.clone()
                    },
                    icon: space.system_image_name.clone(),
                })
                .collect()
        };
        let engine = self.engine.clone();
        let (sender, receiver) = async_channel::unbounded();
        let parent = crate::platform::native_view(window);
        let owner = crate::platform::native_window(window);
        let opened = cx.open_window_sync(options, move |popup, cx| {
            cx.new(|cx| PeekPanel::new(engine, url, profile, placement, spaces, receiver, popup, cx))
        });
        let Ok(handle) = opened else { return };
        crate::ui::transient::overlay(window, handle, cx);
        let Ok(panel) = handle.update(cx, |panel, popup, cx| {
            // A clear borderless window without the system's shadow: the card draws its own.
            crate::platform::clear_popup_frame(popup);
            #[cfg(target_os = "macos")]
            if let Some(view) = crate::platform::native_view(popup) {
                // SAFETY: the card's own live window, on the main thread.
                unsafe { openarc_native::pip::clear_window(view) };
                // Unseen until the card has drawn its first frame.
                // SAFETY: as above.
                unsafe { openarc_native::pip::set_window_alpha(view, 0.) };
                // The card takes the keyboard, without bringing the app forward.
                // SAFETY: as above.
                unsafe { openarc_native::pip::make_key_window(view) };
            }
            if let Some(parent) = parent {
                crate::platform::attach_child_window(parent, popup);
            }
            crate::platform::own_popup(popup, owner, area.origin.x, px(0.));
            let focus = gpui::Focusable::focus_handle(panel, cx);
            popup.focus(&focus, cx);
            cx.entity()
        }) else {
            return;
        };
        let Some(page) = panel.read(cx).page_id() else {
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            return;
        };
        self.note_private_download_page(page, cx);
        windows::note_peek_owner(page, cx.entity_id(), panel.entity_id(), state.directory.as_deref(), cx);
        let weak = panel.downgrade();
        windows::add_page_owner(
            panel.entity_id(),
            move |page, cx| weak.upgrade().is_some_and(|panel| panel.read(cx).owns_page(page)),
            sender,
            cx,
        );
        let owner = tab.clone();
        let events = cx.subscribe_in(&panel, window, move |this, panel, event: &PeekEvent, window, cx| {
            this.peek_event(&owner, panel.entity_id(), event.clone(), window, cx);
        });
        let owner = tab.clone();
        let address = cx.observe(&panel, move |this, panel, cx| {
            let Some(card) = this.peek.get_mut(&owner).filter(|card| card.id == panel.entity_id()) else { return };
            let url = panel.read(cx).url();
            if card.state.url != url {
                card.state.url = url.to_owned();
                cx.notify();
            }
        });
        let owner = tab.clone();
        let id = panel.entity_id();
        let release = cx.observe_release(&panel, move |this, _, cx| {
            if this.peek.get(&owner).is_some_and(|card| card.id == id) {
                this.remove_peek(&owner, cx);
            }
        });
        // Where the card cannot wait unseen it sprang out as it was made, before this heard it.
        if !cfg!(target_os = "macos") {
            state.back.set(1., peek::CARD_CLOSES);
        }
        self.peek.insert(
            tab,
            Card {
                panel: handle,
                id,
                state,
                place: (area, viewport.height),
                _events: events,
                _address: address,
                _release: release,
            },
        );
        #[cfg(target_os = "macos")]
        handle.update(cx, |panel, popup, cx| panel.present_live(popup, cx)).ok();
        cx.notify();
    }

    fn peek_event(
        &mut self,
        tab: &str,
        id: gpui::EntityId,
        event: PeekEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.peek.get_mut(tab).filter(|card| card.id == id) else { return };
        if !card.state.belongs_to(&self.session, tab, self.pages.get(tab).map(|live| live.page)) {
            self.remove_peek(tab, cx);
            return;
        }
        let shown = !card.state.hidden && self.session.shown_tab().is_some_and(|shown| shown.id() == tab);
        match event {
            PeekEvent::Opening(start) => {
                if shown {
                    // A direct switch between two cards already has a dimmed page.
                    #[cfg(target_os = "macos")]
                    if start.is_some()
                        && !card.state.closing
                        && card.state.back.value() == 0.
                        && !crate::ui::motion::reduce_motion()
                        && !self.pane_pages.contains(&card.state.source)
                        && let Some(page) = self.pages.get(tab)
                    {
                        let opacity = opening_page_opacity();
                        // SAFETY: the tab still owns this live page on the main thread.
                        card.state.fade = unsafe {
                            openarc_native::pip::peek_page_fade(
                                page.surface.parent(),
                                &opacity,
                                peek::CARD_CLOSES.duration(),
                            )
                        };
                    }
                    card.state.back.set(1., peek::CARD_CLOSES);
                    if let Some(start) = start {
                        card.state.back.value_at(start);
                    }
                }
            }
            PeekEvent::CloseByUser(url) => card.state.close_by_user(&mut self.session, tab, &url),
            PeekEvent::Closing(phase) => card.state.close(phase),
            // A renderer crash or the page closing itself is not a user action.
            PeekEvent::Closed => self.remove_peek(tab, cx),
            PeekEvent::RestoreLastClosedTab => {
                if shown {
                    window.dispatch_action(Box::new(super::menu_commands::RestoreLastClosedTab), cx);
                }
            }
            // An Open In menu can return after its tab went away. Never apply it to the new tab.
            _ if !shown => self.remove_peek(tab, cx),
            PeekEvent::OpenInTab(url) => {
                self.remove_peek(tab, cx);
                self.open_in_new_tab(&url, window, cx);
            }
            PeekEvent::OpenInSpace(url, space) => {
                self.remove_peek(tab, cx);
                if !self.session.spaces.iter().any(|item| item.id == space) {
                    return;
                }
                if self.session.selected_space().id != space {
                    self.select_space(&space, window, cx);
                }
                self.open_in_new_tab(&url, window, cx);
            }
            PeekEvent::OpenInSplit(url) => {
                self.remove_peek(tab, cx);
                let opened = self.session.open_tab(&url);
                self.session.open_in_split_at(
                    &opened,
                    tab,
                    crate::session::SplitInsertion::After,
                    openarc_core::sync::model::CoreTabSplitOrientation::Horizontal,
                );
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn remove_peek(&mut self, tab: &str, cx: &mut Context<Self>) {
        if let Some(card) = self.peek.remove(tab) {
            card.dispose(cx);
            cx.notify();
        }
    }

    pub(super) fn close_peeks(&mut self, cx: &mut App) {
        for (_, card) in self.peek.drain() {
            card.dispose(cx);
        }
    }

    pub(super) fn track_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_peeks(window, cx);
        if let Some(card) = self.shown_peek() {
            if card.state.back.is_running() {
                window.request_animation_frame();
            }
            // The parent link no longer has the pointer. Cancel its delayed pill too.
            self.clear_link_status(cx);
        }
    }

    /// Each frame, once the page area is known: the open card stays over the page as the window, its sidebar or
    /// its bars change size.
    pub(super) fn follow_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(area) = self.split_area else { return };
        let place = (area, window.viewport_size().height);
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let Some(card) = self.peek.get_mut(&tab) else { return };
        if card.state.hidden || card.state.closing || card.place == place {
            return;
        }
        card.place = place;
        let panel = card.panel;
        cx.defer_in(window, move |_, window, cx| {
            panel.update(cx, |panel, popup, cx| panel.follow(area, window, popup, cx)).ok();
        });
    }

    #[cfg(target_os = "macos")]
    pub(super) fn present_closing_peek(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.shown_peek().filter(|card| card.state.closing)
            && card.panel.update(cx, |panel, popup, _| panel.present_close(popup)).unwrap_or(false)
        {
            window.request_animation_frame();
        }
    }

    fn sync_peeks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.is_empty() {
            return;
        }
        let shown = self.session.shown_tab().map(|tab| tab.id());
        self.peek.retain(|tab, card| {
            if !card.state.belongs_to(&self.session, tab, self.pages.get(tab).map(|live| live.page)) {
                card.dispose(cx);
                return false;
            }
            let visible = shown == Some(tab.as_str());
            if card.state.set_hidden(!visible) {
                let handle = card.panel;
                let tab = tab.clone();
                cx.defer_in(window, move |this, window, cx| {
                    if this.peek.get(&tab).is_none_or(|card| card.panel != handle || card.state.hidden == visible) {
                        return;
                    }
                    handle
                        .update(cx, |panel, popup, cx| {
                            panel.set_visible(visible, window, this.split_area, popup, cx);
                        })
                        .ok();
                });
            }
            true
        });
    }

    /// Every tab with a card keeps its own badge, including while the card is put away.
    pub(super) fn peek_page(&self, tab: &str) -> Option<&str> {
        self.peek.get(tab)?.state.active_url()
    }

    /// The page behind the card while it steps back, in its frame of `width` x `height`: how far its view shows from
    /// the frame's corner, how large, and how much of it shows through the dimming.
    pub(super) fn peek_page_behind(&self, width: Pixels, height: Pixels) -> Option<(Point<Pixels>, f32, f32)> {
        let back = self.shown_peek()?.state.back.value();
        if back == 0. {
            return None;
        }
        let scale = 1. - (1. - peek::PAGE_SCALE) * back;
        let opacity = 1. - (1. - peek::PAGE_OPACITY) * back;
        Some((point(width * ((1. - scale) / 2.), height * ((1. - scale) / 2.)), scale, opacity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_peek_keeps_navigation_and_shift_click_preferences_independent() {
        use crate::ui::settings::prefs::key;
        let page = 31;
        let click = |url, disposition, gesture, setting: &str| {
            peeks_embedded_link(page, url, disposition, gesture, |key, _| key == setting)
        };
        let external = "https://example.org/article";
        let pinned = key::PEEK_OTHER_SITES;
        assert!(!click(external, 1, true, pinned));
        note_pinned_page(page, Some(("https://current.test", Some("https://home.test"))));
        assert!(click(external, 1, true, pinned));
        assert!(!click("https://current.test/read", 1, true, pinned));
        assert!(!click("https://home.test/read", 1, true, pinned));
        assert!(!click(external, 1, false, pinned));
        assert!(!click(external, 3, true, pinned));
        assert!(!click(external, 4, true, pinned));
        assert!(!click(external, 6, true, pinned));
        assert!(!click(external, 1, true, key::PEEK));
        assert!(click(external, 6, true, key::PEEK));
        note_pinned_page(page, None);
        assert!(!click(external, 1, true, pinned));
    }

    #[test]
    fn page_fade_matches_the_retreat_at_every_sample() {
        let opacity = opening_page_opacity();
        assert!(opacity.len() > 2);
        assert_eq!(opacity[0], 1.);
        assert_eq!(*opacity.last().unwrap(), f64::from(peek::PAGE_OPACITY));
        for (index, alpha) in opacity.iter().enumerate() {
            let elapsed = index as f64 / (opacity.len() - 1) as f64 * peek::CARD_CLOSES.duration();
            let back = peek::CARD_CLOSES.value(elapsed) as f32;
            assert!((*alpha as f32 - (1. - (1. - peek::PAGE_OPACITY) * back)).abs() < 0.00001);
        }
    }

    #[test]
    fn the_page_fades_once_and_returns_opaque() {
        for opacity in [peek::PAGE_OPACITY, 0.5, 1.] {
            let behind = Some((point(px(2.), px(1.)), peek::PAGE_SCALE, opacity));
            assert_eq!(page_fade(behind, true), (opacity, None));
            assert_eq!(page_fade(behind, false), (1., behind));
        }
        assert_eq!(page_fade(None, true), (1., None));
        assert_eq!(page_fade(None, false), (1., None));
    }

    #[test]
    fn dismissing_a_card_locks_it_before_the_picture_but_keeps_the_page_dimmed() {
        let mut card = CardState::new(1, None, "https://example.org/card".into());
        card.back.jump(1.);
        card.close(peek::ClosePhase::Requested);
        assert!(card.closing);
        assert_eq!(card.back.target(), 1.);
        assert!(!card.back.is_running());

        card.close(peek::ClosePhase::Animating(None));
        assert_eq!(card.back.target(), 0.);
    }

    #[test]
    fn a_picture_arriving_after_a_tab_switch_does_not_animate_the_new_page() {
        let mut card = CardState::new(1, None, "https://example.org/card".into());
        card.back.jump(1.);
        card.close(peek::ClosePhase::Requested);
        assert!(card.set_hidden(true));
        card.close(peek::ClosePhase::Animating(None));
        assert!(!card.set_hidden(false));
        assert!(!card.back.is_running());
        assert_eq!(card.back.value(), 0.);
    }

    #[test]
    fn a_late_parent_frame_uses_the_card_clock() {
        let mut card = CardState::new(1, None, "https://example.org/card".into());
        card.back.jump(1.);
        let start = crate::clock::Instant::now();
        card.close(peek::ClosePhase::Animating(Some(start)));
        let later = start + std::time::Duration::from_secs_f64(peek::CARD_OPENS.duration());
        assert_eq!(card.back.value_at(later), 0.);
    }

    #[test]
    fn switching_spaces_keeps_each_card_and_skips_the_opening_spring() {
        let mut session = Session::new(None);
        let c = session.open_page_tab("https://example.org/c", true);
        let space = session.create_space("Work", None, None).unwrap();
        assert!(session.set_space_profile(&space, "Profile 1"));
        let d = session.open_page_tab("https://example.org/d", true);
        let mut first = CardState::new(1, None, "https://example.org/peek-c".into());
        let mut second = CardState::new(2, Some("Profile 1".into()), "https://example.org/peek-d".into());

        assert!(first.set_hidden(true));
        assert!(first.belongs_to(&session, &c, Some(1)));
        assert!(second.belongs_to(&session, &d, Some(2)));
        assert!(!first.belongs_to(&session, &d, Some(2)));
        assert_eq!(first.back.value(), 0.);

        session.select_tab(&c);
        assert!(second.set_hidden(true));
        assert!(first.set_hidden(false));
        assert_eq!(first.url, "https://example.org/peek-c");
        assert_eq!(first.back.value(), 1.);
        assert!(!first.back.is_running());
        assert!(!first.set_hidden(false));
        assert_eq!(second.url, "https://example.org/peek-d");
        assert_eq!(second.back.value(), 0.);
        second.closing = true;
        assert!(!second.set_hidden(false));
        assert_eq!(first.back.value(), 1.);
    }

    #[test]
    fn only_user_dismissal_registers_the_address_and_allows_reopening_before_the_animation_ends() {
        let mut session = Session::new(None);
        let tab = session.open_page_tab("https://example.org/source", true);
        let previous = session.undo_name(false);
        let mut crashed = CardState::new(1, None, "https://example.org/crash".into());
        crashed.close(peek::ClosePhase::Requested);
        crashed.close(peek::ClosePhase::Animating(None));
        assert_eq!(session.undo_name(false), previous);

        let shown = "https://example.org/shown";
        let mut card = CardState::new(1, None, shown.into());
        assert_eq!(card.active_url(), Some(shown));
        card.close_by_user(&mut session, &tab, shown);
        assert_eq!(card.active_url(), None);
        card.url = "https://example.org/late".into();
        card.close_by_user(&mut session, &tab, "https://example.org/duplicate");
        card.close(peek::ClosePhase::Animating(None));
        let entry = session.take_undo(false).unwrap();
        let crate::session::UndoStep::ReopenPeek { tab: owner, directory, url } = &entry.step else { panic!() };
        assert_eq!(owner, &tab);
        assert!(directory.is_none());
        assert_eq!(url, shown);
        session.finish_undo(false, &entry, None);
        assert_eq!(session.undo_name(false), previous);
    }

    #[test]
    fn a_hidden_card_expires_with_its_page_tab_or_profile() {
        let mut session = Session::new(None);
        let tab = session.open_page_tab("https://example.org/c", true);
        let space = session.selected_space().id.clone();
        let mut card = CardState::new(1, None, "https://example.org/peek".into());
        card.set_hidden(true);
        assert!(card.belongs_to(&session, &tab, Some(1)));
        assert!(!card.belongs_to(&session, &tab, None));
        assert!(!card.belongs_to(&session, &tab, Some(2)));
        assert!(session.set_space_profile(&space, "Profile 1"));
        assert!(!card.belongs_to(&session, &tab, Some(1)));
        assert!(session.set_space_profile(&space, crate::profiles::WINDOW_PROFILE));
        assert!(session.close_tab(&tab));
        assert!(!card.belongs_to(&session, &tab, Some(1)));
    }

    #[test]
    fn a_secondary_windows_card_does_not_follow_a_space_into_default() {
        let mut session = Session::for_profile("Profile 1", None);
        let tab = session.open_page_tab("https://example.org", true);
        let space = session.selected_space().id.clone();
        let card = CardState::new(1, Some("Profile 1".into()), "https://example.org/peek".into());
        assert!(card.belongs_to(&session, &tab, Some(1)));
        assert!(card.can_open_tab(&session));
        assert!(session.set_space_profile(&space, "Default"));
        assert!(!card.belongs_to(&session, &tab, Some(1)));
        assert!(!card.can_open_tab(&session));
        assert!(CardState::new(2, None, "https://example.org/peek".into()).can_open_tab(&session));
    }

    #[test]
    fn a_card_can_open_tabs_only_while_visible_in_its_profile() {
        let mut session = Session::new(None);
        let mut card = CardState::new(1, None, "https://example.org/peek".into());
        assert!(card.can_open_tab(&session));
        card.set_hidden(true);
        assert!(!card.can_open_tab(&session));
        card.set_hidden(false);
        let space = session.create_space("Work", None, None).unwrap();
        assert!(session.set_space_profile(&space, "Profile 1"));
        assert!(!card.can_open_tab(&session));
        let mut work = CardState::new(2, Some("Profile 1".into()), "https://example.org/work".into());
        assert!(work.can_open_tab(&session));
        work.closing = true;
        assert!(!work.can_open_tab(&session));
    }

    #[test]
    fn undo_remembers_the_owner_when_a_close_finishes_on_another_tab() {
        let mut session = Session::new(None);
        let tab = session.open_page_tab("https://example.org/c", true);
        let space = session.selected_space().id.clone();
        session.set_space_profile(&space, "Profile 1");
        session.create_space("Other", None, None).unwrap();
        session.open_page_tab("https://example.org/d", true);
        session.record_peek_closed(&tab, "https://example.org/peek");
        let crate::session::UndoStep::ReopenPeek { tab: owner, directory, url } =
            session.take_undo(false).unwrap().step
        else {
            panic!("expected a Peek close");
        };
        assert_eq!(owner, tab);
        assert_eq!(directory.as_deref(), Some("Profile 1"));
        assert_eq!(url, "https://example.org/peek");
    }
}
