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
//!
//! On Windows and Linux the Chrome engine opens the tools in Chrome's own window as well (`devtools-undocked.patch`);
//! `openarc_native::devtools` there makes it a child of the browser window with Chrome's title bar and edges cut
//! away. The engine hands the window over before it shows it (`openarc_chrome::embed::set_devtools_shown`), out of
//! sight until laid out, and the docked tools show their frontend's close button; the shell also looks for new tools
//! windows (the system web views'), and for docked ones that closed, on a timer of its own. Their handle
//! is the window's own: the tools leave its 5 pt on their inner edge to the window (their window covers whatever the
//! window draws), where it drags, resets on a double click and offers the Mac's menu.

use std::{cell::Cell, collections::HashMap};

#[cfg(not(target_os = "macos"))]
use gpui::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div,
};
use gpui::{Bounds, Context, Pixels, Task, Window, point, px, size};

use super::BrowserWindow;
use crate::session::TabId;

const SIDE_KEY: &str = "browser.devtools.dockSide";
const DEFAULT_FRACTION: f64 = 0.3235;
const MINIMUM: f64 = 240.;
/// Windows and Linux: the handle's width on the tools' inner edge, as the Mac's.
#[cfg(not(target_os = "macos"))]
const HANDLE: f32 = 5.;
/// The handle's menu, by side (0 right, 1 bottom, 2 left, 3 a window of their own), as the Mac's: its titles' keys.
#[cfg(not(target_os = "macos"))]
const SIDE_TITLES: [&str; 4] = [
    "browser.devtools.dock_right",
    "browser.devtools.dock_bottom",
    "browser.devtools.dock_left",
    "browser.devtools.undock",
];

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
    #[cfg(target_os = "macos")]
    {
        // The open tools show their close button while docked (the Chrome engine's).
        openarc_chrome::set_devtools_dock_side(side);
        // Tools in a window of their own dock beside their page again (Windows and Linux look again on their timer).
        if side != 3 {
            openarc_native::devtools::rescan();
        }
    }
    #[cfg(not(target_os = "macos"))]
    if openarc_chrome::embed::attached() {
        openarc_chrome::embed::set_devtools_dock_side(side);
    }
}

/// Whether a tools window's title names the page at `url`: once loaded, the tools title their window "DevTools - "
/// and the page's address without `http://` or `https://` and without its fragment (WebKitGTK's inspector, on Linux,
/// "Web Inspector — " and the whole address).
fn title_inspects(title: &str, url: &str) -> bool {
    let address = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let without_fragment = address.split_once('#').map_or(address, |(page, _)| page);
    [address, without_fragment, url]
        .iter()
        .any(|address| !address.is_empty() && title.strip_suffix(address).is_some_and(|before| before.ends_with(' ')))
}

/// Docks tools the engine opened without a request, titled `title`, beside the shown page whose address the title
/// names, in the first window showing it.
fn dock_unrequested(tools: usize, title: &str, cx: &mut gpui::App) {
    if dock_side() == DockSide::Window {
        return;
    }
    for handle in crate::ui::window::windows::browser_windows(cx) {
        let docked = handle.update(cx, |this, _, cx| this.dock_unrequested_devtools(tools, title, cx)).unwrap_or(false);
        if docked {
            break;
        }
    }
}

/// Watches for tools the engine opens without a request, for the process: each docks beside the shown page whose
/// address its title names, in the first window showing it.
#[cfg(target_os = "macos")]
pub(crate) fn watch_unrequested(cx: &mut gpui::App) {
    let (sender, receiver) = async_channel::unbounded::<(usize, String)>();
    openarc_native::devtools::watch(move |tools, title| {
        sender.try_send((tools, title)).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok((tools, title)) = receiver.recv().await {
            cx.update(|cx| dock_unrequested(tools, &title, cx));
        }
    })
    .detach();
    // The Chrome engine hands its pages' tools over before they first show, invisible.
    let (sender, receiver) = async_channel::unbounded::<(crate::engine::PageId, usize)>();
    openarc_chrome::set_devtools_shown(move |page, tools| {
        sender.try_send((page, tools)).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok((page, tools)) = receiver.recv().await {
            cx.update(|cx| dock_handed_over(page, tools, cx));
        }
    })
    .detach();
}

/// Docks the tools the engine handed over for `page` beside it, in the window that holds it; with none (or while the
/// tools open in a window of their own), they become a window of their own.
fn dock_handed_over(page: crate::engine::PageId, tools: usize, cx: &mut gpui::App) {
    if dock_side() != DockSide::Window {
        for handle in crate::ui::window::windows::browser_windows(cx) {
            let docked = handle.update(cx, |this, _, cx| this.dock_page_devtools(page, tools, cx)).unwrap_or(false);
            if docked {
                return;
            }
        }
    }
    // SAFETY: the engine's tools window, shown and not closed; main thread.
    #[cfg(target_os = "macos")]
    unsafe {
        openarc_native::devtools::undock(tools)
    };
    // SAFETY: as above.
    #[cfg(not(target_os = "macos"))]
    unsafe {
        openarc_native::devtools::show_alone(tools)
    };
}

/// How often Windows and Linux look for tools windows of their own and for docked ones that closed.
#[cfg(not(target_os = "macos"))]
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(400);

/// Windows and Linux: the Chrome engine hands its pages' tools over before it shows them, and they dock beside their
/// page without showing on their own first; every [`LOOK_AGAIN`], tools windows of their own dock beside the page
/// their title names (WebView2's and WebKitGTK's, and tools of an engine without the hand-over), and docked ones that
/// closed leave their tab.
#[cfg(not(target_os = "macos"))]
pub(crate) fn watch_unrequested(cx: &mut gpui::App) {
    if openarc_chrome::embed::attached() {
        // The tools show their close button while docked.
        openarc_chrome::embed::set_devtools_dock_side(dock_side() as i32);
        let (sender, receiver) = async_channel::unbounded::<(crate::engine::PageId, usize)>();
        openarc_chrome::embed::set_devtools_shown(move |page, tools| {
            // Out of sight at once, while Chrome waits; docked from the shell's loop.
            // SAFETY: the engine's tools window, about to show; Chrome's UI thread, the shell's main thread.
            unsafe { openarc_native::devtools::hand_over(tools) };
            sender.try_send((page, tools)).ok();
        });
        cx.spawn(async move |cx| {
            while let Ok((page, tools)) = receiver.recv().await {
                cx.update(|cx| dock_handed_over(page, tools, cx));
            }
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK_AGAIN).await;
            cx.update(|cx| {
                for handle in crate::ui::window::windows::browser_windows(cx) {
                    handle.update(cx, |this, _, cx| this.forget_closed_devtools(cx)).ok();
                }
                for (tools, title) in openarc_native::devtools::tool_windows() {
                    dock_unrequested(tools, &title, cx);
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
    /// What a docked window's handle tells (the Mac's; Windows and Linux notice a closed window on their timer).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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
    /// Windows and Linux: each shown tab's handle in the window, laid out with its tools.
    #[cfg(not(target_os = "macos"))]
    handles: Vec<(TabId, Bounds<Pixels>)>,
    /// Each shown tab's tools frame in the window, as last laid out, for the checks.
    frames: HashMap<TabId, Bounds<Pixels>>,
    /// Windows and Linux: the tab whose handle the pointer holds.
    #[cfg(not(target_os = "macos"))]
    dragging: Option<TabId>,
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
        #[cfg(target_os = "macos")]
        openarc_native::devtools::expect(move |window| {
            messages.try_send(Message::Found(tab, window)).ok();
        });
        // Windows and Linux: the first tools window that was not there before, within 3 s.
        #[cfg(not(target_os = "macos"))]
        {
            let before: Vec<usize> =
                openarc_native::devtools::tool_windows().into_iter().map(|(tools, _)| tools).collect();
            cx.spawn(async move |_, cx| {
                for _ in 0..30 {
                    cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                    let new = openarc_native::devtools::tool_windows()
                        .into_iter()
                        .map(|(tools, _)| tools)
                        .find(|tools| !before.contains(tools));
                    if let Some(tools) = new {
                        messages.try_send(Message::Found(tab, Some(tools))).ok();
                        return;
                    }
                }
                messages.try_send(Message::Found(tab, None)).ok();
            })
            .detach();
        }
    }

    /// Windows and Linux: docked tools whose window closed (their tab's toggle, or Chrome's own close) leave it.
    #[cfg(not(target_os = "macos"))]
    fn forget_closed_devtools(&mut self, cx: &mut Context<Self>) {
        let closed: Vec<TabId> = self
            .docked_devtools
            .tools
            .iter()
            .filter(|(_, tools)| !openarc_native::devtools::is_open(**tools))
            .map(|(tab, _)| tab.clone())
            .collect();
        for tab in closed {
            if let Some(tools) = self.docked_devtools.tools.remove(&tab) {
                openarc_native::devtools::forget(tools);
            }
            cx.notify();
        }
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
            Message::Event(tab, Event::Dragged(x, y)) => self.drag_devtools(&tab, x, y, cx),
            Message::Event(_, Event::Reset) => {
                FRACTION.with(|share| share.set(DEFAULT_FRACTION));
                crate::ui::window::windows::redraw_all(cx);
            }
            Message::Event(_, Event::Side(side)) => set_dock_side(side, cx),
        }
        cx.notify();
    }

    /// The handle of `tab`'s tools dragged to (`x`, `y`) in the window: the tools' share of the page's frame follows,
    /// for every window.
    fn drag_devtools(&mut self, tab: &TabId, x: f64, y: f64, cx: &mut Context<Self>) {
        let Some(pane) = self.docked_devtools.panes.get(tab).copied() else { return };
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

    /// Windows and Linux: the handles of the tools laid out in the window, as the Mac's handle view on their edge: a
    /// drag resizes the tools (the held handle follows the pointer anywhere in the window), a double click gives
    /// them their first share back, and its menu docks them to another side or undocks them.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn render_devtools_handles(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let side = dock_side();
        let vertical = side == DockSide::Bottom;
        let mut elements: Vec<AnyElement> = self
            .docked_devtools
            .handles
            .iter()
            .map(|(tab, bounds)| {
                let pressed = tab.clone();
                let handle = div()
                    .id(gpui::SharedString::from(format!("browser.devtools.handle.{tab}")))
                    .role(gpui::Role::Splitter)
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    // Where it lies, for the checks (`anchor browser.devtools.handle`).
                    .child(crate::ui::tooltip::anchor(&self.tooltips.anchors, "browser.devtools.handle".into()))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                FRACTION.with(|share| share.set(DEFAULT_FRACTION));
                                crate::ui::window::windows::redraw_all(cx);
                            } else {
                                this.docked_devtools.dragging = Some(pressed.clone());
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_devtools_handle_menu(event.position, window, cx);
                        }),
                    );
                if vertical { handle.cursor_row_resize() } else { handle.cursor_col_resize() }.into_any_element()
            })
            .collect();
        if self.docked_devtools.dragging.is_some() {
            let browser = cx.entity().downgrade();
            let tracking = div()
                .absolute()
                .inset_0()
                .on_mouse_move(move |event: &gpui::MouseMoveEvent, _, cx| {
                    browser
                        .update(cx, |this, cx| {
                            let Some(tab) = this.docked_devtools.dragging.clone() else { return };
                            let (x, y) =
                                (f64::from(f32::from(event.position.x)), f64::from(f32::from(event.position.y)));
                            this.drag_devtools(&tab, x, y, cx);
                        })
                        .ok();
                })
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.docked_devtools.dragging = None;
                        cx.notify();
                    }),
                );
            elements.push(
                if vertical { tracking.cursor_row_resize() } else { tracking.cursor_col_resize() }.into_any_element(),
            );
        }
        elements
    }

    /// Windows and Linux: the handle's menu at `position`, the side in force checked, as the Mac's.
    #[cfg(not(target_os = "macos"))]
    fn show_devtools_handle_menu(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let current = dock_side() as usize;
        let mut menu = Vec::new();
        for (side, title) in SIDE_TITLES.iter().enumerate() {
            if side == 3 {
                menu.push(openarc_native::MenuItem::separator());
            }
            let mut item = openarc_native::MenuItem::new(crate::ui::settings::t(title), true);
            item.checked = side == current;
            menu.push(item);
        }
        cx.spawn_in(window, async move |_, cx| {
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            // The separator before Undock takes a place in the list.
            let side = if chosen >= 4 { 3 } else { chosen as i32 };
            cx.update(|_, cx| set_dock_side(side, cx)).ok();
        })
        .detach();
    }

    /// Docks the engine's tools window `window` beside `tab`'s page; false when the tab has no page or tools already.
    fn dock_devtools(&mut self, tab: TabId, window: usize, cx: &mut Context<Self>) -> bool {
        if !self.pages.contains_key(&tab) || self.docked_devtools.tools.contains_key(&tab) {
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            let messages = self.devtools_messages(cx);
            let key = tab.clone();
            // SAFETY: a tools window the engine opened and has not closed, on the main thread.
            unsafe {
                openarc_native::devtools::dock(window, move |event| {
                    messages.try_send(Message::Event(key.clone(), event)).ok();
                })
            };
        }
        self.docked_devtools.tools.insert(tab, window);
        // The next frame lays them out beside the page.
        cx.notify();
        true
    }

    /// The tools the engine handed over for `page` before they showed: docked beside it when this window holds it.
    /// True once they are docked here.
    fn dock_page_devtools(&mut self, page: crate::engine::PageId, tools: usize, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.pages.iter().find(|(_, live)| live.page == page).map(|(tab, _)| tab.clone()) else {
            return false;
        };
        // A request waiting for these tools has them now.
        if self.docked_devtools.pending.as_ref() == Some(&tab) {
            self.docked_devtools.pending = None;
        }
        // Shown again (an Inspect): the next frame lays them out and shows them.
        if self.docked_devtools.tools.get(&tab) == Some(&tools) || self.dock_devtools(tab, tools, cx) {
            cx.notify();
            return true;
        }
        false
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

    /// Windows and Linux: docked tools leave the window before it goes, which would take Chrome's window along.
    pub(super) fn release_devtools(&self) {
        #[cfg(not(target_os = "macos"))]
        for tools in self.docked_devtools.tools.values() {
            // SAFETY: a docked window, or one that closed, which the platform layer passes over; main thread.
            unsafe { openarc_native::devtools::undock(*tools) };
        }
    }

    /// Detach docked tools from this window's holder before a tab's live page moves to another X11 window.
    #[cfg(target_os = "linux")]
    pub(super) fn release_tab_devtools(&mut self, tab: &str) -> Option<usize> {
        if self.docked_devtools.pending.as_deref() == Some(tab) {
            self.docked_devtools.pending = None;
        }
        let tools = self.docked_devtools.tools.remove(tab)?;
        // SAFETY: a docked window, or one that closed, which the platform layer passes over; main thread.
        unsafe { openarc_native::devtools::undock(tools) };
        Some(tools)
    }

    /// Adopt an already-undocked DevTools window for a moved tab; the next render docks it in this window.
    #[cfg(target_os = "linux")]
    pub(super) fn attach_docked_devtools(&mut self, tab: TabId, tools: usize) {
        self.docked_devtools.tools.insert(tab, tools);
    }

    /// The shown tab's docked tools as last laid out, for the checks: their frame in the window's points and the
    /// window's pixels a point, "none" without.
    pub(super) fn docked_devtools_frame(&self, window: &Window) -> String {
        let frame = self.session.shown_tab().and_then(|tab| self.docked_devtools.frames.get(tab.id()));
        frame.map_or_else(
            || "none".to_owned(),
            |frame| {
                format!(
                    "{} {} {} {} {}",
                    f32::from(frame.origin.x),
                    f32::from(frame.origin.y),
                    f32::from(frame.size.width),
                    f32::from(frame.size.height),
                    window.scale_factor()
                )
            },
        )
    }

    /// How many of the window's tabs have docked tools, for the checks' state.
    pub(super) fn docked_devtools_count(&self) -> usize {
        self.docked_devtools.tools.len()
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
        #[cfg(not(target_os = "macos"))]
        self.docked_devtools.handles.clear();
        self.docked_devtools.frames.clear();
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
        #[cfg(target_os = "macos")]
        let view = crate::platform::native_view(window);
        #[cfg(not(target_os = "macos"))]
        let view = Some(crate::platform::native_window(window)).filter(|view| !view.is_null());
        #[cfg(not(target_os = "macos"))]
        let scale = f64::from(window.scale_factor());
        for (tab, tools) in &self.docked_devtools.tools {
            match (panes.iter().find(|pane| pane.tab == *tab), view) {
                (Some(pane), Some(view)) => {
                    let frame = pane.inset_from_ring(split(pane.page, side).0, side);
                    // Windows and Linux: the handle's strip on the inner edge is the window's.
                    #[cfg(not(target_os = "macos"))]
                    let frame = {
                        let (handle, rest) = handle_strip(frame, side);
                        self.docked_devtools.handles.push((tab.clone(), handle));
                        rest
                    };
                    self.docked_devtools.frames.insert(tab.clone(), frame);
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
                            #[cfg(not(target_os = "macos"))]
                            scale,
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

/// Windows and Linux: the handle's strip on the inner edge of the tools' `frame` at `side`, and what remains for them.
#[cfg(not(target_os = "macos"))]
fn handle_strip(frame: Bounds<Pixels>, side: DockSide) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let handle = px(HANDLE);
    let (origin, extent) = (frame.origin, frame.size);
    match side {
        DockSide::Bottom => (
            Bounds::new(origin, size(extent.width, handle)),
            Bounds::new(point(origin.x, origin.y + handle), size(extent.width, (extent.height - handle).max(px(0.)))),
        ),
        DockSide::Left => (
            Bounds::new(point(origin.x + extent.width - handle, origin.y), size(handle, extent.height)),
            Bounds::new(origin, size((extent.width - handle).max(px(0.)), extent.height)),
        ),
        _ => (
            Bounds::new(origin, size(handle, extent.height)),
            Bounds::new(point(origin.x + handle, origin.y), size((extent.width - handle).max(px(0.)), extent.height)),
        ),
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
        assert!(title_inspects("Web Inspector — https://example.com/a", "https://example.com/a"));
    }
}
