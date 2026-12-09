//! Developer Tools docked beside the page, as the AppKit interface docks them on the Mac (`BrowserTabController`'s
//! "Docked Developer Tools", `BrowserDevToolsDockSide`): the window the engine opens the tools in after a request
//! becomes a borderless child of the browser window, at the right, bottom or left of the page (Settings' key
//! `browser.devtools.dockSide`), 32.35 % of the page's frame and at least 240 pt, the page shrinking beside it. Its
//! handle drags the share, a double click gives the first one back, its menu docks the tools to another side or
//! undocks them into a window of their own; View ▸ Developer ▸ Dock Developer Tools to Right docks them again. The
//! tools close with their tab and hide while it does not show; in a Split View each pane's tools lie in its pane,
//! under its bar. Tools the engine opens without a request (the Chrome engine's own page menu's Inspect, or tools
//! that came after a request stopped waiting) dock beside the page on screen whose address their window's title
//! names.

use std::{cell::Cell, collections::HashMap};

use gpui::{Bounds, Context, Pixels, Task, Window, point, px, size};

use super::BrowserWindow;
use crate::session::TabId;

const SIDE_KEY: &str = "browser.devtools.dockSide";
const DEFAULT_FRACTION: f64 = 0.3235;
const MINIMUM: f64 = 240.;

thread_local! {
    /// The tools' share of the page's frame, for every window, as `gDockedDevToolsFraction`.
    static FRACTION: Cell<f64> = const { Cell::new(DEFAULT_FRACTION) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DockSide {
    Right,
    Bottom,
    Left,
    /// A window of their own, as the engine opens them.
    Window,
}

/// The side the tools dock to, read each time, so a change shows at once.
pub(crate) fn dock_side() -> DockSide {
    match crate::ui::settings::prefs::defaults_double(SIDE_KEY, 0.) as i32 {
        1 => DockSide::Bottom,
        2 => DockSide::Left,
        3 => DockSide::Window,
        _ => DockSide::Right,
    }
}

fn set_dock_side(side: i32, cx: &mut gpui::App) {
    crate::ui::settings::prefs::set_defaults_double(SIDE_KEY, f64::from(side));
    crate::ui::window::windows::redraw_all(cx);
    crate::ui::app_menu::refresh(cx);
    // Tools in a window of their own dock beside their page again.
    if side != 3 {
        openarc_native::devtools::rescan();
    }
}

/// Whether a tools window's title names the page at `url`: once loaded, the tools title their window "DevTools - "
/// and the page's address without `http://` or `https://` and without its fragment.
fn title_inspects(title: &str, url: &str) -> bool {
    let address = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let without_fragment = address.split_once('#').map_or(address, |(page, _)| page);
    [address, without_fragment]
        .iter()
        .any(|address| !address.is_empty() && title.strip_suffix(address).is_some_and(|before| before.ends_with(' ')))
}

/// Watches for tools the engine opens without a request, for the process: each docks beside the shown page whose
/// address its title names, in the first window showing it.
pub(crate) fn watch_unrequested(cx: &mut gpui::App) {
    let (sender, receiver) = async_channel::unbounded::<(usize, String)>();
    openarc_native::devtools::watch(move |tools, title| {
        sender.try_send((tools, title)).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok((tools, title)) = receiver.recv().await {
            cx.update(|cx| {
                if dock_side() == DockSide::Window {
                    return;
                }
                for handle in crate::ui::window::windows::browser_windows(cx) {
                    let docked = handle
                        .update(cx, |this, _, cx| this.dock_unrequested_devtools(tools, &title, cx))
                        .unwrap_or(false);
                    if docked {
                        break;
                    }
                }
            });
        }
    })
    .detach();
}

/// The tools' width (or height, at the bottom) in a frame `extent` long.
fn tools_extent(extent: f64) -> f64 {
    let minimum = MINIMUM.min((extent / 2.).floor());
    (extent * FRACTION.with(Cell::get)).round().max(minimum).min(extent - minimum)
}

/// The tools' frame and the page's in `pane`, for `side`.
fn split(pane: Bounds<Pixels>, side: DockSide) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let (x, y) = (f64::from(f32::from(pane.origin.x)), f64::from(f32::from(pane.origin.y)));
    let (width, height) = (f64::from(f32::from(pane.size.width)), f64::from(f32::from(pane.size.height)));
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        Bounds::new(point(px(x as f32), px(y as f32)), size(px(w.max(0.) as f32), px(h.max(0.) as f32)))
    };
    match side {
        DockSide::Bottom => {
            let tools = tools_extent(height);
            (rect(x, y + height - tools, width, tools), rect(x, y, width, height - tools))
        }
        DockSide::Left => {
            let tools = tools_extent(width);
            (rect(x, y, tools, height), rect(x + tools, y, width - tools, height))
        }
        _ => {
            let tools = tools_extent(width);
            (rect(x + width - tools, y, tools, height), rect(x, y, width - tools, height))
        }
    }
}

enum Message {
    Found(TabId, Option<usize>),
    Event(TabId, openarc_native::devtools::Event),
}

#[derive(Default)]
pub(super) struct DockedDevTools {
    /// Each tab's docked tools window.
    tools: HashMap<TabId, usize>,
    /// The tab waiting for its tools window.
    pending: Option<TabId>,
    /// Each shown tab's page frame in the window the last time the tools were laid out, which a drag of its tools'
    /// handle measures against.
    panes: HashMap<TabId, Bounds<Pixels>>,
    messages: Option<async_channel::Sender<Message>>,
    _listen: Option<Task<()>>,
}

impl BrowserWindow {
    fn devtools_messages(&mut self, cx: &mut Context<Self>) -> async_channel::Sender<Message> {
        if let Some(sender) = &self.docked_devtools.messages {
            return sender.clone();
        }
        let (sender, receiver) = async_channel::unbounded::<Message>();
        self.docked_devtools._listen = Some(cx.spawn(async move |this, cx| {
            while let Ok(message) = receiver.recv().await {
                if this.update(cx, |this, cx| this.devtools_message(message, cx)).is_err() {
                    break;
                }
            }
        }));
        self.docked_devtools.messages = Some(sender.clone());
        sender
    }

    /// Before a request for the shown tab's tools: the window the engine opens is docked beside its page, unless the
    /// tools open in a window of their own or are docked already (the request closes them then).
    pub(super) fn expect_devtools(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        if dock_side() == DockSide::Window || self.docked_devtools.tools.contains_key(&tab) {
            return;
        }
        self.docked_devtools.pending = Some(tab.clone());
        let messages = self.devtools_messages(cx);
        openarc_native::devtools::expect(move |window| {
            messages.try_send(Message::Found(tab, window)).ok();
        });
    }

    fn devtools_message(&mut self, message: Message, cx: &mut Context<Self>) {
        use openarc_native::devtools::Event;
        match message {
            Message::Found(tab, window) => {
                if self.docked_devtools.pending.as_ref() != Some(&tab) {
                    return;
                }
                self.docked_devtools.pending = None;
                let Some(window) = window else { return };
                self.dock_devtools(tab, window, cx);
            }
            Message::Event(tab, Event::Closed) => {
                self.docked_devtools.tools.remove(&tab);
            }
            Message::Event(tab, Event::Dragged(x, y)) => {
                let Some(pane) = self.docked_devtools.panes.get(&tab).copied() else { return };
                let (left, top) = (f64::from(f32::from(pane.origin.x)), f64::from(f32::from(pane.origin.y)));
                let (width, height) = (f64::from(f32::from(pane.size.width)), f64::from(f32::from(pane.size.height)));
                let fraction = match dock_side() {
                    DockSide::Bottom if height > 0. => (top + height - y) / height,
                    DockSide::Left if width > 0. => (x - left) / width,
                    DockSide::Right if width > 0. => (left + width - x) / width,
                    _ => return,
                };
                FRACTION.with(|share| share.set(fraction.clamp(0., 1.)));
                crate::ui::window::windows::redraw_all(cx);
            }
            Message::Event(_, Event::Reset) => {
                FRACTION.with(|share| share.set(DEFAULT_FRACTION));
                crate::ui::window::windows::redraw_all(cx);
            }
            Message::Event(_, Event::Side(side)) => set_dock_side(side, cx),
        }
        cx.notify();
    }

    /// Docks the engine's tools window `window` beside `tab`'s page; false when the tab has no page or tools already.
    fn dock_devtools(&mut self, tab: TabId, window: usize, cx: &mut Context<Self>) -> bool {
        if !self.pages.contains_key(&tab) || self.docked_devtools.tools.contains_key(&tab) {
            return false;
        }
        let messages = self.devtools_messages(cx);
        let key = tab.clone();
        // SAFETY: a tools window the engine opened and has not closed, on the main thread.
        unsafe {
            openarc_native::devtools::dock(window, move |event| {
                messages.try_send(Message::Event(key.clone(), event)).ok();
            })
        };
        self.docked_devtools.tools.insert(tab, window);
        true
    }

    /// Tools the engine opened without a request, titled `title`: docked beside a page this window shows when the
    /// title names it, a Split View's panes included. True once they are docked in any window.
    fn dock_unrequested_devtools(&mut self, tools: usize, title: &str, cx: &mut Context<Self>) -> bool {
        if self.docked_devtools.tools.values().any(|docked| *docked == tools) {
            return true;
        }
        // A request waiting for its tools takes them itself.
        if self.docked_devtools.pending.is_some() {
            return false;
        }
        let shown: Vec<TabId> = match self.displayed_split() {
            Some(group) => group.tab_ids.clone(),
            None => self.session.shown_tab().map(|tab| vec![tab.id().to_owned()]).unwrap_or_default(),
        };
        let Some(tab) =
            shown.into_iter().find(|id| self.session.tab(id).is_some_and(|tab| title_inspects(title, tab.url())))
        else {
            return false;
        };
        let docked = self.dock_devtools(tab, tools, cx);
        cx.notify();
        docked
    }

    /// The page's frame beside the shown tab's docked tools, in its frame `width` by `height`.
    pub(super) fn page_beside_devtools(&self, width: Pixels, height: Pixels) -> Option<Bounds<Pixels>> {
        self.pane_page_beside_devtools(self.session.shown_tab()?.id(), width, height)
    }

    /// The page's frame beside `tab`'s docked tools, in its frame `width` by `height`.
    pub(super) fn pane_page_beside_devtools(&self, tab: &str, width: Pixels, height: Pixels) -> Option<Bounds<Pixels>> {
        let side = dock_side();
        // A page in fullscreen fills the window without its tools.
        (side != DockSide::Window && !self.is_page_fullscreen() && self.docked_devtools.tools.contains_key(tab))
            .then(|| split(Bounds::new(point(px(0.), px(0.)), size(width, height)), side).1)
    }

    /// Lays the shown tab's docked tools beside its page, whose frame is `pane` in the window (none in fullscreen),
    /// rounding the corners they share with it, and puts the others away; tools of a window of their own are
    /// undocked.
    pub(super) fn place_devtools(&mut self, pane: Option<Bounds<Pixels>>, rounded: bool, window: &mut Window) {
        let panes = pane
            .zip(self.session.shown_tab())
            .map(|(pane, tab)| DevToolsPane { tab: tab.id().to_owned(), page: pane, ring: 0., split: false })
            .into_iter()
            .collect::<Vec<_>>();
        self.place_pane_devtools(&panes, rounded, window);
    }

    /// Lays each pane's docked tools beside its page, and puts the others away; tools of a window of their own are
    /// undocked. A Split View's tools round only the pane's bottom corners they share, and keep off the focused
    /// pane's ring.
    pub(super) fn place_pane_devtools(&mut self, panes: &[DevToolsPane], rounded: bool, window: &mut Window) {
        if self.docked_devtools.tools.is_empty() {
            return;
        }
        let side = dock_side();
        if side == DockSide::Window {
            for (_, tools) in self.docked_devtools.tools.drain() {
                // SAFETY: a docked window that has not closed, on the main thread.
                unsafe { openarc_native::devtools::undock(tools) };
            }
            return;
        }
        self.docked_devtools.panes = panes.iter().map(|pane| (pane.tab.clone(), pane.page)).collect();
        let view = crate::platform::native_view(window);
        for (tab, tools) in &self.docked_devtools.tools {
            match (panes.iter().find(|pane| pane.tab == *tab), view) {
                (Some(pane), Some(view)) => {
                    let frame = pane.inset_from_ring(split(pane.page, side).0, side);
                    let (code, corners) = match (side, pane.split) {
                        (DockSide::Bottom, _) => (1, 4 | 8),
                        (DockSide::Left, false) => (2, 1 | 4),
                        (DockSide::Left, true) => (2, 4),
                        (_, false) => (0, 2 | 8),
                        (_, true) => (0, 8),
                    };
                    let value = |pixels: Pixels| f64::from(f32::from(pixels));
                    // SAFETY: a docked window that has not closed and the browser window's view, on the main thread.
                    unsafe {
                        openarc_native::devtools::place(
                            *tools,
                            view,
                            (
                                value(frame.origin.x),
                                value(frame.origin.y),
                                value(frame.size.width),
                                value(frame.size.height),
                            ),
                            code,
                            f64::from(f32::from(crate::ui::theme::CONTENT_RADIUS)),
                            if rounded { corners } else { 0 },
                        )
                    };
                }
                // SAFETY: a docked window that has not closed, on the main thread.
                _ => unsafe { openarc_native::devtools::hide(*tools) },
            }
        }
    }
}

/// A page that may have docked tools: its tab, its frame in the window, and in a Split View the focus ring's width
/// along the pane's edges.
pub(super) struct DevToolsPane {
    pub tab: TabId,
    pub page: Bounds<Pixels>,
    pub ring: f32,
    pub split: bool,
}

impl DevToolsPane {
    /// The tools' frame kept inside the ring on the pane's outer edges.
    fn inset_from_ring(&self, frame: Bounds<Pixels>, side: DockSide) -> Bounds<Pixels> {
        let ring = px(self.ring);
        let (mut origin, mut extent) = (frame.origin, frame.size);
        extent.height -= ring;
        match side {
            DockSide::Left => {
                origin.x += ring;
                extent.width -= ring;
            }
            DockSide::Bottom => {
                origin.x += ring;
                extent.width -= ring * 2.;
            }
            _ => extent.width -= ring,
        }
        Bounds::new(origin, size(extent.width.max(px(0.)), extent.height.max(px(0.))))
    }
}

/// View ▸ Developer ▸ Dock Developer Tools to Right, offered while the tools open in a window of their own.
pub(crate) fn dock_again(cx: &mut gpui::App) {
    set_dock_side(0, cx);
}

#[cfg(test)]
mod tests {
    use super::title_inspects;

    #[test]
    fn tools_the_engine_opened_by_themselves_name_their_page_in_their_title() {
        assert!(title_inspects("DevTools - example.com/", "https://example.com/"));
        assert!(title_inspects("DevTools - example.com/path?q=a%20b", "https://example.com/path?q=a%20b#x"));
        assert!(title_inspects("DevTools - localhost:8080/", "http://localhost:8080/"));
        assert!(title_inspects("DevTools - file:///tmp/a.html", "file:///tmp/a.html"));
        assert!(!title_inspects("DevTools", "https://example.com/"), "not loaded yet");
        assert!(!title_inspects("DevTools - example.com/", "https://www.example.com/"));
        assert!(!title_inspects("DevTools - notexample.com/", "https://example.com/"));
        assert!(!title_inspects("DevTools - ", ""));
    }
}
