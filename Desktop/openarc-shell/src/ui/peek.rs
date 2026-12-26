//! Peek: a Shift-clicked link opens in a card over the window, as the AppKit interface's `BrowserPeekPanel` over a
//! window. The card is a clear window of its own over the window's page, its child: the page's host in a 36 pt bar
//! with Close, Open in Split View and Open as Tab, and the page under it. It springs out of a strip of its top around
//! the pointer, as wide as the page behind, which steps back and dims ([`PAGE_SCALE`], [`PAGE_OPACITY`]); closing
//! springs it back into that strip as it fades. Escape, ⌘W, Close or a click beside the card close it; ⌘O and Open as
//! Tab make its page a tab of the window, and Open as Tab's menu (or ⇧⌘O) a tab of another Space. ⌘F finds in its
//! page and the zoom commands zoom it, as in a tab.

use super::panel_actions::{self, Panel as _};
use std::{rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, Pixels,
    RenderImage, Role, Task, Window, actions, div, img, point, prelude::*, px, size, svg,
};

use crate::ui::settings::ts;
use crate::{
    engine::{PageEngine, PageEvent, PageId},
    platform::PageSurface,
    ui::{
        find_bar::{self, FindBar, FindEvent},
        motion::{Animated, Curve},
        page_link,
        symbols::{Weight, symbol},
        theme::{self, Theme},
        window::{CopyUrl, CopyUrlAsMarkdown, FindInPage, menu_commands::RestoreLastClosedTab},
        zoom::{self, ZoomNote},
    },
};

actions!(openarc, [ClosePeek, OpenPeekInTab, ShowPeekSpaces]);

const KEY_CONTEXT: &str = "Peek";
const BAR_HEIGHT: f32 = 36.;
const BUTTON: f32 = 28.;
const CORNER_RADIUS: f32 = 12.;
/// The card grows from a strip of its top this tall.
const STRIP_HEIGHT: f32 = 133.5;
/// The card's width against the page behind it.
const WIDTH_FRACTION: f32 = 0.804;
/// The card opens on a spring of stiffness 657.7 and damping 44.37 (mass 1), and closes on one of 779.82 and 49.99.
pub const CARD_OPENS: Curve = Curve::Spring { response: 0.245, damping: 0.865 };
pub const CARD_CLOSES: Curve = Curve::Spring { response: 0.225, damping: 0.895 };
/// How far the page behind steps back, about its center, and how far it fades.
pub const PAGE_SCALE: f32 = 0.9881;
pub const PAGE_OPACITY: f32 = 0.3;
/// How long after its document arrives the card springs out, its first paint near by then, and the longest it waits.
const OPENS_AFTER_DOCUMENT: std::time::Duration = std::time::Duration::from_millis(30);
const OPENS_WITHOUT_DOCUMENT: std::time::Duration = std::time::Duration::from_millis(250);

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", ClosePeek, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-w")), ClosePeek, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-o")), OpenPeekInTab, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-shift-o")), ShowPeekSpaces, Some(KEY_CONTEXT)),
    ]
}

/// The card's frame for a page area: 0.804 of its width, 4 pt shorter, centered.
pub fn card_frame(area: Bounds<Pixels>) -> Bounds<Pixels> {
    let width = (f32::from(area.size.width) * WIDTH_FRACTION).round();
    let height = f32::from(area.size.height) - 4.;
    let center = area.center();
    Bounds::new(
        point(px((f32::from(center.x) - width / 2.).round()), px((f32::from(center.y) - height / 2.).round())),
        size(px(width), px(height)),
    )
}

/// Dismissal blocks actions immediately. The springs start together once the card can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosePhase {
    Requested,
    Animating(Option<crate::clock::Instant>),
}

/// What the card asks of its window.
#[derive(Clone, Debug, PartialEq)]
pub enum PeekEvent {
    /// The card started springing out: the page behind steps back.
    Opening(Option<crate::clock::Instant>),
    /// Capture the address when the user closes the card, before a late redirect or the closing animation.
    CloseByUser(String),
    Closing(ClosePhase),
    /// The card is gone.
    Closed,
    /// Restore in the owning browser window, even when the card has the keyboard.
    RestoreLastClosedTab,
    /// Open as Tab, with the card's address.
    OpenInTab(String),
    /// Open in Split View, beside the page behind.
    OpenInSplit(String),
    /// Open In ▸ a Space: the card's address, as a tab of that Space.
    OpenInSpace(String, String),
}

/// A Space Open In offers: its id, title and symbol, in the sidebar's order.
#[derive(Clone, Debug)]
pub struct PeekSpace {
    pub id: String,
    pub title: String,
    pub icon: String,
}

/// How the card's page is made: in the window's profile, or kept nowhere for an incognito window.
#[derive(Clone, Debug, Default)]
pub struct PageProfile {
    pub directory: String,
    pub incognito: bool,
    pub path: Option<String>,
}

/// Where the card goes: the page area it covers and the pointer's height, in the panel's coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub area: Bounds<Pixels>,
    pub pointer_y: Pixels,
}

pub struct PeekPanel {
    regular_profile: Option<String>,
    #[cfg(target_os = "macos")]
    form_prompt: Option<crate::ui::forms::Prompt>,
    permissions: crate::ui::permission_prompt::Permissions,
    engine: Rc<dyn PageEngine>,
    page: Option<(PageId, PageSurface)>,
    navigation: panel_actions::Navigation,
    url: String,
    title: String,
    placement: Placement,
    card: Bounds<Pixels>,
    /// 0 the strip, 1 the card in place.
    progress: Animated,
    closing: bool,
    hidden: bool,
    /// The card's page as it was when the card started closing, which shrinks with it.
    picture: Option<Arc<RenderImage>>,
    /// The card waits, unseen, for its page's document to arrive, so it springs out with the page drawn in it rather
    /// than the engine's blank page; it goes after [`OPENS_WITHOUT_DOCUMENT`] without one.
    waiting: bool,
    /// On macOS the controls and page can move together on their common layer.
    common_layer: bool,
    #[cfg(target_os = "macos")]
    compositor_opening: bool,
    /// The owner's page starts stepping back when the host is ready, before creating the card's page.
    panel_ready: crate::clock::Instant,
    /// The panel's current display cadence, including changes after moving to another screen.
    refresh_interval: Option<std::time::Duration>,
    /// The window's Spaces, for Open In.
    spaces: Vec<PeekSpace>,
    /// Find in the card's page, over its top trailing corner as in a tab.
    find_bar: Option<(gpui::Entity<FindBar>, gpui::Subscription)>,
    /// The note showing the page's new zoom, and the timer that draws it again as it starts to fade.
    zoom_note: Option<ZoomNote>,
    link_status: crate::ui::window::link_status::LinkStatus,
    zoom_note_task: Option<Task<()>>,
    _opening: Option<Task<()>>,
    focus_handle: FocusHandle,
    _events: Task<()>,
    _closed: Option<Task<()>>,
}

impl EventEmitter<PeekEvent> for PeekPanel {}

impl panel_actions::Panel for PeekPanel {
    fn panel_page(&self) -> Option<panel_actions::Page<'_>> {
        if self.hidden || self.closing {
            return None;
        }
        Some(panel_actions::Page {
            engine: &self.engine,
            id: self.page.as_ref()?.0,
            url: &self.url,
            title: &self.title,
            find: self.find_bar.as_ref().map(|(bar, _)| bar),
            navigation: self.navigation,
        })
    }
}

impl PeekPanel {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: Rc<dyn PageEngine>,
        url: String,
        profile: PageProfile,
        placement: Placement,
        spaces: Vec<PeekSpace>,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        panel_actions::watch(window, cx);
        cx.on_release(|this, _| this.close_page()).detach();
        let events = crate::ui::window::windows::listen(
            events,
            engine.clone(),
            window,
            cx,
            |owner, page| !owner.hidden && !owner.closing && owner.owns_page(page),
            Self::page_event,
        );
        let card = card_frame(placement.area);
        let progress = Animated::new(0.);
        let mut this = Self {
            #[cfg(target_os = "macos")]
            form_prompt: None,
            regular_profile: (!profile.incognito).then(|| profile.directory.clone()),
            permissions: crate::ui::permission_prompt::Permissions::new(cx, |owner| &mut owner.permissions),
            engine,
            page: None,
            url: url.clone(),
            title: String::new(),
            placement,
            card,
            progress,
            closing: false,
            hidden: false,
            picture: None,
            // Elsewhere the card's window cannot be unseen: it springs out at once.
            waiting: cfg!(target_os = "macos"),
            common_layer: false,
            #[cfg(target_os = "macos")]
            compositor_opening: false,
            panel_ready: crate::clock::Instant::now(),
            refresh_interval: None,
            spaces,
            navigation: Default::default(),
            find_bar: None,
            zoom_note: None,
            link_status: Default::default(),
            zoom_note_task: None,
            _opening: None,
            focus_handle: cx.focus_handle(),
            _events: events,
            _closed: None,
        };
        this.create_page(&url, &profile, window, cx);
        if !this.waiting {
            this.waiting = true;
            this.start_opening(window, cx);
            return this;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OPENS_WITHOUT_DOCUMENT).await;
            this.update_in(cx, |this, window, cx| this.start_opening(window, cx)).ok();
        })
        .detach();
        this
    }

    /// Start once the owner is listening. A shared live layer can reveal a loading page just as it is.
    #[cfg(target_os = "macos")]
    pub(super) fn present_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = crate::platform::native_view(window) {
            // SAFETY: this is the new card's own GPUI view, on the main thread.
            self.common_layer = unsafe { openarc_native::pip::prepare_peek(view) };
            if self.common_layer {
                self.start_opening(window, cx);
            }
        }
    }

    /// The card springs out of its strip, and the page behind steps back with it.
    fn start_opening(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.waiting || self.closing {
            return;
        }
        self.waiting = false;
        // The engine and GPUI's first layout run synchronously. The owner only subscribes afterwards.
        let start = self.common_layer.then_some(self.panel_ready);
        #[cfg(target_os = "macos")]
        let card_start = if self.common_layer
            && !crate::ui::motion::reduce_motion()
            && let Some(view) = crate::platform::native_view(window)
        {
            // The page behind us is drawn on the owner's next frame. Core Animation starts
            // immediately, so backdating it through page creation would skip the opening strip.
            let frames = opening_frames(self.card, self.placement);
            let now = crate::clock::Instant::now();
            // SAFETY: present_live prepared this panel on the main thread.
            self.compositor_opening = unsafe { openarc_native::pip::open_peek(view, &frames, CARD_OPENS.duration()) };
            if self.compositor_opening { Some(now) } else { start }
        } else {
            start
        };
        #[cfg(not(target_os = "macos"))]
        let card_start = start;
        let settle = open_card(&mut self.progress, card_start);
        cx.emit(PeekEvent::Opening(start));
        // The window shows once its first frame of the motion has drawn the card in its strip.
        #[cfg(target_os = "macos")]
        window.on_next_frame(|window, _| {
            if let Some(view) = crate::platform::native_view(window) {
                // SAFETY: the card's own live window, on the main thread.
                unsafe { openarc_native::pip::set_window_alpha(view, 1.) };
            }
        });
        // The page takes the keyboard once the card is in place.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(settle).await;
            this.update_in(cx, |this, window, cx| {
                if this.find_bar.is_none() {
                    this.focus_page(window, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn create_page(&mut self, url: &str, profile: &PageProfile, window: &mut Window, cx: &mut Context<Self>) {
        let surface = match PageSurface::new(window, cx, |view| {
            view.reserve_action::<ClosePeek>();
            view.reserve_action::<RestoreLastClosedTab>();
            view.reserve_action::<OpenPeekInTab>();
            view.reserve_action::<ShowPeekSpaces>();
            view.reserve_action::<FindInPage>();
            view.reserve_action::<CopyUrl>();
            view.reserve_action::<CopyUrlAsMarkdown>();
            panel_actions::reserve(view);
            zoom::reserve(view);
        }) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for Peek: {error:#}");
                return;
            }
        };
        let background = Theme::for_window(window).content_background;
        surface.set_background(gpui::Hsla::from(background), cx);
        let size = (f32::from(self.card.size.width) as i32, (f32::from(self.card.size.height) - BAR_HEIGHT) as i32);
        // SAFETY: the surface's handle is live while the surface is.
        let page = unsafe {
            #[cfg(target_os = "macos")]
            openarc_native::pip::set_peek_page_background(surface.parent(), [background.r, background.g, background.b]);
            if profile.incognito {
                self.engine.create_private_page(surface.parent(), url, false)
            } else {
                self.engine.create_page_in_profile(surface.parent(), size, url, false, profile.path.as_deref())
            }
        };
        if let Some(page) = page {
            surface.set_page(page, self.engine.clone());
            self.page = Some((page, surface));
        }
    }

    /// The address the card shows now.
    pub fn url(&self) -> &str {
        &self.url
    }

    pub(super) fn page_id(&self) -> Option<PageId> {
        self.page.as_ref().map(|(page, _)| *page)
    }

    /// Whether an engine event about `page` is this card's.
    pub fn owns_page(&self, page: PageId) -> bool {
        self.page_id() == Some(page)
    }

    /// Switching tabs keeps the live document, zoom and find bar. Finish a pending opening out of sight:
    /// neither the document timer nor the spring should run again when the tab comes back.
    pub(super) fn set_visible(
        &mut self,
        visible: bool,
        parent: &Window,
        area: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hidden = !visible;
        if self.hidden {
            self.link_status = Default::default();
            crate::platform::put_away_child_window(window);
            if !self.closing {
                self.waiting = false;
                self._opening = None;
                self.progress.jump(1.);
            }
        } else if !self.closing {
            if let Some(area) = area {
                self.place(area, parent, window);
            }
            #[cfg(target_os = "macos")]
            if let Some(view) = crate::platform::native_view(window) {
                // SAFETY: the card's own live window, on the main thread.
                unsafe {
                    if self.common_layer {
                        openarc_native::pip::present_peek(view, None);
                    }
                    openarc_native::pip::set_window_alpha(view, 1.);
                }
            }
            crate::platform::bring_back_child_window(parent, window);
            if let Some((bar, _)) = &self.find_bar {
                crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
            } else {
                self.focus_page(window, cx);
            }
        }
        cx.notify();
    }

    /// The page area of the window changed size or moved under the open card, which goes with it. An opening
    /// spring was sampled for the old frame, so it ends there and then.
    pub(super) fn follow(
        &mut self,
        area: Bounds<Pixels>,
        parent: &Window,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hidden || self.closing {
            return;
        }
        if self.progress.is_running() {
            self.progress.jump(1.);
        }
        self.place(area, parent, window);
        cx.notify();
    }

    /// Puts the card's window over the page's column of its owner's window and the card over `area`.
    fn place(&mut self, area: Bounds<Pixels>, parent: &Window, window: &mut Window) {
        self.placement.area = Bounds::new(point(px(0.), area.origin.y), area.size);
        self.card = card_frame(self.placement.area);
        let origin = parent.bounds().origin + point(area.origin.x, px(0.));
        let bounds = Bounds::new(origin, size(area.size.width, parent.viewport_size().height));
        crate::platform::place_window(window, bounds);
        crate::platform::own_popup(window, crate::platform::native_window(parent), area.origin.x, px(0.));
    }

    /// Another Shift-click replaces the card's page.
    pub fn load(&mut self, url: String, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.url = url;
        self.title.clear();
        if let Some((page, _)) = &self.page {
            self.engine.load(*page, &self.url);
        }
        cx.notify();
    }

    fn page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let site = match &event {
            PageEvent::PermissionRequested { page, .. } if self.owns_page(*page) => {
                self.regular_profile.as_deref().map(|profile| (profile, self.url.as_str()))
            }
            _ => None,
        };
        self.permissions.event(&event, &self.engine, site);
        match event {
            PageEvent::StatusChanged(page, status) if self.owns_page(page) && !self.closing && !self.hidden => {
                self.link_status.update(&status, cx, |panel| &mut panel.link_status);
            }
            PageEvent::TitleChanged(page, title) if self.owns_page(page) => self.title = title,
            PageEvent::AddressChanged(page, url) if self.owns_page(page) && url != "about:blank" => {
                self.url = url;
                if self.waiting && self._opening.is_none() {
                    self._opening = Some(cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(OPENS_AFTER_DOCUMENT).await;
                        this.update_in(cx, |this, window, cx| this.start_opening(window, cx)).ok();
                    }));
                }
            }
            PageEvent::ReservedKey(page, id) if self.owns_page(page) && !self.hidden => {
                if !self.closing {
                    super::page_shortcuts::Panel::Peek.dispatch(id, window, cx);
                } else if let Some(keys) = cx.try_global::<super::page_shortcuts::PageShortcuts>()
                    && keys.is_bound_to::<RestoreLastClosedTab>(id)
                {
                    cx.emit(PeekEvent::RestoreLastClosedTab);
                }
            }
            PageEvent::Created(page) => {
                if let Some((own, surface)) = &self.page
                    && *own == page
                {
                    surface.page_created();
                }
            }
            PageEvent::Closed(page) if self.owns_page(page) => {
                self.page = None;
                self.closing = true;
                cx.emit(PeekEvent::Closed);
            }
            // A crashed page would leave an empty card: it closes, as the Mac app's does
            // (`BrowserPeekChromePageDelegate`), without a picture of the page to shrink.
            PageEvent::RenderProcessGone { page, .. } if self.owns_page(page) && !self.closing => {
                self.closing = true;
                cx.emit(PeekEvent::Closing(ClosePhase::Requested));
                if self.hidden || crate::ui::motion::reduce_motion() {
                    self.finish(cx);
                } else {
                    self.start_closing(cx);
                }
            }
            PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward } if self.owns_page(page) => {
                self.navigation = panel_actions::Navigation { loading, back: can_go_back, forward: can_go_forward };
            }
            PageEvent::FindResult { page, matches, active, .. } => {
                if self.owns_page(page)
                    && let Some((bar, _)) = &self.find_bar
                {
                    bar.update(cx, |bar, cx| bar.set_matches(matches, active, cx));
                }
            }
            _ => {}
        }
        let shown = self.page.as_ref().filter(|_| !self.closing).map(|(id, _)| *id);
        let origin = self.card.origin + point(px(0.), px(BAR_HEIGHT));
        self.permissions.sync(shown, origin, window, cx, |owner| &mut owner.permissions);
        cx.notify();
    }

    pub(super) fn copy_link(&self, markdown: bool, cx: &mut App) {
        if !self.closing {
            page_link::copy(&self.url, markdown.then_some(self.title.as_str()), cx);
        }
    }

    /// ⌘F: the find bar over the card's page, at its top trailing corner, or the keyboard back in it.
    fn find_in_page(&mut self, _: &FindInPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_none() || self.closing {
            return;
        }
        if let Some((_, surface)) = &self.page {
            surface.yield_focus();
        }
        if let Some((bar, _)) = &self.find_bar {
            bar.update(cx, |bar, cx| bar.select_text(cx));
            crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
            return;
        }
        let bar = cx.new(|cx| FindBar::new(Theme::for_window(window), cx));
        let subscription = cx.subscribe_in(&bar, window, |this, _, event: &FindEvent, window, cx| {
            let Some(page) = this.page.as_ref().map(|(page, _)| *page) else { return };
            match event {
                FindEvent::Find { text, forward, next } => {
                    if text.is_empty() {
                        this.engine.stop_finding(page);
                    } else {
                        this.engine.find(page, text, *forward, *next);
                    }
                }
                // No Ask on Page here: Command-Return finds the next match.
                FindEvent::Ask(text) => {
                    if !text.is_empty() {
                        this.engine.find(page, text, true, true);
                    }
                }
                FindEvent::Dismissed => {
                    this.engine.stop_finding(page);
                    this.find_bar = None;
                    this.focus_page(window, cx);
                    cx.notify();
                }
            }
        });
        crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
        self.find_bar = Some((bar, subscription));
        cx.notify();
    }

    /// Zoom In, Zoom Out and Zoom to Actual Size on the card's page, its new zoom in a note at the page's top
    /// trailing corner (`BrowserPeekPanel.zoom(step:)`).
    pub(crate) fn zoom(&mut self, step: zoom::Step, cx: &mut Context<Self>) {
        let Some((page, _)) = &self.page else { return };
        let page = *page;
        let Some(percent) = zoom::stepped(zoom::percent(self.engine.zoom_level(page)), step) else { return };
        self.engine.set_zoom_level(page, zoom::level(percent));
        self.zoom_note = Some(ZoomNote::new(percent));
        self.zoom_note_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ZoomNote::hold()).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
        cx.notify();
    }

    /// Open In: a menu of the window's Spaces under its header, at `position` in the card's window; the Space
    /// chosen takes the page as a tab, as AppKit's Open as Tab menu does.
    fn show_open_in(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        if self.hidden || self.closing || self.url.is_empty() || self.url == "about:blank" || self.spaces.is_empty() {
            return;
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let mut items = vec![MenuItem::new(ts("browser.peek.open_in"), false)];
        items.extend(self.spaces.iter().map(|space| MenuItem::new(space.title.clone(), true).symbol(&space.icon)));
        let spaces = self.spaces.clone();
        // The menu runs its own event loop, so it shows outside this update.
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            let Some(space) = chosen.checked_sub(1).and_then(|index| spaces.get(index)) else { return };
            let space = space.id.clone();
            this.update(cx, |this, cx| {
                if !this.closing && !this.hidden {
                    this.closing = true;
                    cx.emit(PeekEvent::OpenInSpace(this.url.clone(), space));
                }
            })
            .ok();
        })
        .detach();
    }

    fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden || self.closing {
            return;
        }
        let focus =
            self.page.as_ref().map_or_else(|| self.focus_handle.clone(), |(_, surface)| surface.focus_handle(cx));
        window.focus(&focus, cx);
    }

    /// Closes the card back into its strip, its page's picture shrinking with it, then reports it gone. Reduce Motion
    /// closes at once.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.permissions.clear(cx);
        cx.emit(PeekEvent::CloseByUser(self.url.clone()));
        if self.hidden || crate::ui::motion::reduce_motion() {
            self.finish(cx);
            return;
        }
        if self.common_layer {
            self.start_closing(cx);
            return;
        }
        let Some((page, _)) = &self.page else {
            self.start_closing(cx);
            return;
        };
        let (sender, receiver) = async_channel::bounded(1);
        let width = f64::from(f32::from(self.card.size.width)) * 2.;
        self.engine.capture_preview(
            *page,
            width,
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        cx.spawn(async move |this, cx| {
            let png = receiver.recv().await.ok().flatten();
            this.update(cx, |this, cx| {
                this.picture = png.as_deref().and_then(picture);
                this.start_closing(cx);
            })
            .ok();
        })
        .detach();
    }

    fn start_closing(&mut self, cx: &mut Context<Self>) {
        self.progress.set(0., CARD_CLOSES);
        let start = self.common_layer.then(|| live_close_start(crate::clock::Instant::now(), self.refresh_interval));
        if let Some(start) = start {
            self.progress.value_at(start);
        }
        cx.emit(PeekEvent::Closing(ClosePhase::Animating(start)));
        cx.notify();
        let duration = std::time::Duration::from_secs_f64(CARD_CLOSES.duration());
        let duration = start.map_or(duration, |start| duration.saturating_sub(start.elapsed()));
        self._closed = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| this.finish(cx)).ok();
        }));
    }

    /// The panel and its owner have independent display links. On a live close only the owner
    /// writes the card layer, after it has updated the page behind it for the same frame.
    #[cfg(target_os = "macos")]
    pub(super) fn present_close(&self, popup: &Window) -> bool {
        if !self.common_layer || self.hidden || !self.closing || self._closed.is_none() {
            return false;
        }
        self.present_layer(popup, self.progress.value(), false);
        self.progress.is_running()
    }

    #[cfg(target_os = "macos")]
    fn present_layer(&self, popup: &Window, progress: f32, settled: bool) {
        if let Some(view) = crate::platform::native_view(popup) {
            let movement = motion(self.card, self.placement, progress);
            let frame = layer_frame(self.card, movement, progress, self.closing, settled);
            // SAFETY: present_live prepared this live panel's root layer on this thread.
            unsafe { openarc_native::pip::present_peek(view, frame) };
        }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.close_page();
        cx.emit(PeekEvent::Closed);
    }

    /// The card's page closes with it.
    pub fn close_page(&mut self) {
        if let Some((page, surface)) = self.page.take() {
            surface.release();
            self.engine.close(page);
        }
    }

    fn open_in_tab(&mut self, cx: &mut Context<Self>) {
        if self.hidden || self.closing || self.url.is_empty() || self.url == "about:blank" {
            return;
        }
        self.closing = true;
        cx.emit(PeekEvent::OpenInTab(self.url.clone()));
    }

    fn open_in_split(&mut self, cx: &mut Context<Self>) {
        if self.hidden || self.closing || self.url.is_empty() || self.url == "about:blank" {
            return;
        }
        self.closing = true;
        cx.emit(PeekEvent::OpenInSplit(self.url.clone()));
    }

    /// A bar button at `x` of a card `scale` times its size.
    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        &self,
        id: &'static str,
        symbol_name: &str,
        label: &'static str,
        x: f32,
        scale: f32,
        theme: &Theme,
        on_press: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = symbol(symbol_name, 14., Weight::Semibold);
        let hover = theme.current_url_button_hover;
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(label)
            .absolute()
            .left(px(x * scale))
            .top(px((BAR_HEIGHT - BUTTON) / 2. * scale))
            .size(px(BUTTON * scale))
            .rounded(px(9. * scale))
            .flex()
            .items_center()
            .justify_center()
            .hover(move |style| style.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| on_press(this, cx)))
            .child(
                svg()
                    .path(glyph.path)
                    .w(glyph.size.width * scale)
                    .h(glyph.size.height * scale)
                    .text_color(theme.sidebar_chrome_foreground),
            )
            .into_any_element()
    }
}

/// A PNG as GPUI's BGRA picture.
fn picture(png: &[u8]) -> Option<Arc<RenderImage>> {
    let mut image = image::load_from_memory(png).ok()?.into_rgba8();
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}

/// A live panel counts time since its animation started. A panel waiting for its document starts with
/// the first frame after that wait. Focus follows the end of the same spring.
fn open_card(progress: &mut Animated, start: Option<crate::clock::Instant>) -> std::time::Duration {
    let duration = std::time::Duration::from_secs_f64(CARD_OPENS.duration());
    progress.set(1., CARD_OPENS);
    if let Some(start) = start {
        progress.value_at(start);
        duration.saturating_sub(start.elapsed())
    } else {
        duration
    }
}

/// The page meets the bar at the top and shares the card's bottom corners.
fn page_corners(reveal: f32) -> gpui::Corners<Pixels> {
    let radius = px(CORNER_RADIUS * reveal);
    gpui::Corners { bottom_left: radius, bottom_right: radius, ..Default::default() }
}

/// Where the card shows `progress` of the way from its strip to its place, and how large: its top `mask` of its
/// height shows, `scale` times its size, `dy` below where that scale leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    scale: f32,
    dy: f32,
    mask: f32,
}

fn motion(card: Bounds<Pixels>, placement: Placement, progress: f32) -> Motion {
    let (width, height) = (f32::from(card.size.width), f32::from(card.size.height));
    let area = placement.area;
    let start_scale = (f32::from(area.size.width) / width.max(1.)).max(1.);
    let half = STRIP_HEIGHT * start_scale / 2.;
    let lowest = f32::from(area.bottom()) - half;
    let highest = f32::from(area.top()) + half + 4.;
    let target = f32::from(placement.pointer_y).min(lowest).max(highest);
    // The strip's middle lands on the pointer's height.
    let start_dy = target - f32::from(card.top()) - height / 2. - start_scale * (STRIP_HEIGHT / 2. - height / 2.);
    Motion {
        scale: start_scale + (1. - start_scale) * progress,
        dy: start_dy * (1. - progress),
        mask: STRIP_HEIGHT + (height - STRIP_HEIGHT) * progress,
    }
}

/// Sample the card's spring at 240 Hz so the compositor can interpolate between display frames.
#[cfg(any(target_os = "macos", test))]
fn opening_frames(card: Bounds<Pixels>, placement: Placement) -> Vec<[f64; 9]> {
    let duration = CARD_OPENS.duration();
    let steps = (duration * 240.).ceil() as u32;
    (0..=steps)
        .map(|step| {
            let progress = CARD_OPENS.value(f64::from(step) / f64::from(steps) * duration) as f32;
            layer_frame(card, motion(card, placement, progress), progress, false, false).unwrap()
        })
        .collect()
}

/// A common layer carries the moving clip and the fade. Its children keep their settled geometry.
/// An opening that has finished releases the clip. A closing that has finished must stay invisible.
#[cfg(any(target_os = "macos", test))]
fn layer_frame(card: Bounds<Pixels>, motion: Motion, progress: f32, closing: bool, settled: bool) -> Option<[f64; 9]> {
    if settled {
        return None;
    }
    let reveal = progress.clamp(0., 1.);
    Some(
        [
            f32::from(card.left()),
            f32::from(card.top()),
            f32::from(card.size.width),
            f32::from(card.size.height),
            motion.scale,
            motion.dy,
            motion.mask,
            CORNER_RADIUS * reveal,
            if closing { reveal } else { 1. },
        ]
        .map(f64::from),
    )
}

impl Focusable for PeekPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The owner submits the live card and the dimmed page together for the next display refresh.
/// Advance both springs from one origin, with at most one 60 Hz frame of lead on slow screens.
fn live_close_start(now: crate::clock::Instant, interval: Option<std::time::Duration>) -> crate::clock::Instant {
    let lead = interval.unwrap_or_default().min(std::time::Duration::from_secs_f64(1. / 60.));
    now.checked_sub(lead).unwrap_or(now)
}

#[cfg(target_os = "macos")]
impl crate::ui::forms::Host for PeekPanel {
    fn form_site(&self, page: PageId) -> Option<(&str, String)> {
        if !self.owns_page(page) || self.hidden || self.closing {
            return None;
        }
        Some((&self.url, self.regular_profile.clone()?))
    }
    fn form_prompt(&mut self) -> &mut Option<crate::ui::forms::Prompt> {
        &mut self.form_prompt
    }
}

impl Render for PeekPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        let form_overlay = crate::ui::forms::overlay(self);
        #[cfg(not(target_os = "macos"))]
        let form_overlay = None::<gpui::Entity<crate::ui::password_prompt::PasswordPrompt>>;
        if self.common_layer && !self.closing {
            self.refresh_interval = window.refresh_interval(cx);
        }
        let theme = Theme::for_window(window);
        let progress = self.progress.value();
        let moving = self.progress.is_running();
        if moving && !(self.common_layer && self.closing) {
            window.request_animation_frame();
        }
        // Waiting, the card sits in place in its unseen window, its page drawing.
        let settled = !moving && !self.closing;
        let card = self.card;
        let (width, height) = (f32::from(card.size.width), f32::from(card.size.height));
        let resting = Motion { scale: 1., dy: 0., mask: height };
        #[cfg(target_os = "macos")]
        if self.common_layer && !self.closing && (!self.compositor_opening || settled) {
            self.present_layer(window, progress, settled);
        }
        let Motion { scale, dy, mask } =
            if settled || self.common_layer { resting } else { motion(card, self.placement, progress) };
        let shown = Bounds::new(
            point(card.origin.x + px(width / 2. * (1. - scale)), card.origin.y + px(height / 2. * (1. - scale) + dy)),
            size(px(width * scale), px(mask * scale)),
        );
        let reveal = if settled || self.common_layer { 1. } else { progress.clamp(0., 1.) };
        // The window's own background, as the small window's bar shows it.
        let background = if theme.dark { gpui::rgba(0x1b1b1bff) } else { gpui::rgba(0xececebff) };
        let host = page_link::panel_address(&self.url);
        let close = self.bar_button(
            "browser.peek.close",
            "xmark",
            ts("browser.command_bar.close"),
            6.,
            scale,
            &theme,
            |this, cx| this.close(cx),
            cx,
        );
        let open = self.bar_button(
            "browser.peek.open-in-tab",
            "arrow.up.left.and.arrow.down.right",
            ts("browser.peek.open_in_tab"),
            width - 6. - BUTTON,
            scale,
            &theme,
            |this, cx| this.open_in_tab(cx),
            cx,
        );
        let split = self.bar_button(
            "browser.peek.open-in-split",
            "rectangle.split.2x1",
            ts("browser.peek.open_in_split_view"),
            width - 6. - BUTTON * 2. - 2.,
            scale,
            &theme,
            |this, cx| this.open_in_split(cx),
            cx,
        );
        let open_in_at = point(
            card.origin.x + px(width - 6. - BUTTON),
            card.origin.y + px((BAR_HEIGHT - BUTTON) / 2. + BUTTON + 4.),
        );
        if self.zoom_note.is_some_and(|note| note.fading()) {
            window.request_animation_frame();
        }
        let zoom_note = self.zoom_note.and_then(|note| note.render_panel(theme.dark));
        if zoom_note.is_none() {
            self.zoom_note = None;
        }
        let label_x = 6. + BUTTON + 8.;
        let label_width = (width - 6. - BUTTON * 2. - 2. - 8. - label_x).max(0.);
        let page_top = BAR_HEIGHT * scale;
        let page_height = (height - BAR_HEIGHT) * scale;
        // The native view scales its own corners. The card, page fill and closing picture draw at the shown size.
        let corners = page_corners(reveal);
        let shown_radius = corners.max() * scale;
        // The page shows live as the card grows, scaled with it: its view keeps the size it has in place and the
        // compositor scales it (`PageSurface::set_scale`), clipped to the part of the card that shows. Closing, its
        // picture shrinks and fades with the card.
        let page: AnyElement = match (&self.page, &self.picture) {
            (_, Some(picture)) if self.closing => {
                img(picture.clone()).size_full().rounded_b(shown_radius).into_any_element()
            }
            (Some((_, surface)), _) => {
                #[cfg(target_os = "linux")]
                surface
                    .pass_input(self.find_bar.as_ref().is_some_and(|(bar, _)| bar.focus_handle(cx).is_focused(window)));
                surface.set_scale(scale, cx);
                surface.set_corner_radii(corners, cx);
                div()
                    .size_full()
                    .relative()
                    .rounded_b(shown_radius)
                    .bg(theme.content_background)
                    .child(
                        div()
                            .w(px(width))
                            .h(px((mask - BAR_HEIGHT).max(0.)))
                            .overflow_hidden()
                            .child(div().w(px(width)).h(px(height - BAR_HEIGHT)).child(surface.element())),
                    )
                    .into_any_element()
            }
            _ => div().size_full().rounded_b(shown_radius).bg(theme.content_background).into_any_element(),
        };
        div()
            .id("browser.peek")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .child(crate::platform::over_pages::frame_start())
            .relative()
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .on_action(cx.listener(|this, _: &ClosePeek, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &RestoreLastClosedTab, _, cx| {
                // The card can still have the keyboard while it shrinks.
                if !this.hidden {
                    cx.emit(PeekEvent::RestoreLastClosedTab);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenPeekInTab, _, cx| this.open_in_tab(cx)))
            .on_action(cx.listener(move |this, _: &ShowPeekSpaces, window, cx| {
                // Under Open as Tab, as AppKit pops its menu up below the button.
                this.show_open_in(open_in_at, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyUrl, _, cx| this.copy_link(false, cx)))
            .on_action(cx.listener(|this, _: &CopyUrlAsMarkdown, _, cx| this.copy_link(true, cx)))
            .on_action(cx.listener(Self::find_in_page))
            .map(|root| self.page_actions(root, window, cx))
            .when(self.page.is_some(), |root| {
                root.on_action(cx.listener(|this, _: &zoom::ZoomIn, _, cx| this.zoom(zoom::Step::In, cx)))
                    .on_action(cx.listener(|this, _: &zoom::ZoomOut, _, cx| this.zoom(zoom::Step::Out, cx)))
                    .on_action(
                        cx.listener(|this, _: &zoom::ZoomToActualSize, _, cx| this.zoom(zoom::Step::ActualSize, cx)),
                    )
            })
            // A click beside the card, on the page behind, closes it.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close(cx)))
            .child(
                // The card's shadow stays where the card ends up and fades in with it.
                div()
                    .absolute()
                    .left(card.origin.x)
                    .top(card.origin.y)
                    .w(card.size.width)
                    .h(card.size.height)
                    .rounded(px(CORNER_RADIUS))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.3 * reveal),
                        offset: point(px(0.), px(8.)),
                        blur_radius: px(24.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .child(
                div()
                    .id("browser.peek.card")
                    .absolute()
                    .left(shown.origin.x)
                    .top(shown.origin.y)
                    .w(shown.size.width)
                    .h(shown.size.height)
                    .rounded(shown_radius)
                    .overflow_hidden()
                    .bg(background)
                    .when(self.closing && !self.common_layer, |card| card.opacity(progress.clamp(0., 1.)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(close)
                    .child(
                        div()
                            .id("browser.peek.address")
                            .role(Role::Label)
                            .accessibility_id("browser.peek.address")
                            .aria_value(host.clone())
                            .absolute()
                            .left(px(label_x * scale))
                            .top(px((BAR_HEIGHT - 16.) / 2. * scale))
                            .w(px(label_width * scale))
                            .h(px(16. * scale))
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .text_size(px(12. * scale))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.secondary_text)
                            .child(page_link::panel_label(&self.url)),
                    )
                    .child(split)
                    .child(open)
                    // Open as Tab's menu, from a right click on it.
                    .child(
                        div()
                            .absolute()
                            .left(px((width - 6. - BUTTON) * scale))
                            .top(px((BAR_HEIGHT - BUTTON) / 2. * scale))
                            .size(px(BUTTON * scale))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.show_open_in(event.position, window, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("browser.peek.page")
                            .absolute()
                            .left(px(0.))
                            .top(px(page_top))
                            .w(px(width * scale))
                            .h(px(page_height))
                            .child(page),
                    )
                    // Over the page's top trailing corner: the find bar, the zoom note.
                    .children(self.permissions.overlay(px(0.), px(page_top)).filter(|_| settled))
                    .children(form_overlay.filter(|_| settled).map(|prompt| {
                        div()
                            .absolute()
                            .right(crate::ui::password_prompt::INSET)
                            .top(px(page_top) + crate::ui::password_prompt::INSET)
                            .child(prompt)
                    }))
                    .children(self.find_bar.as_ref().filter(|_| settled).map(|(bar, _)| {
                        div()
                            .absolute()
                            .top(px(page_top) + find_bar::INSET)
                            .right(find_bar::INSET)
                            .child(find_bar::panel(bar))
                    }))
                    .children(zoom_note.filter(|_| settled)),
            )
            .when(settled && !self.hidden, |root| {
                root.children(self.link_status.render_panel(card.left(), card.size.width, card.bottom(), window))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Bounds<Pixels> {
        Bounds::new(point(px(300.), px(8.)), size(px(1000.), px(800.)))
    }

    #[test]
    fn live_close_uses_the_refresh_interval_and_bounds_the_first_step() {
        use crate::clock::Instant;
        use std::time::Duration;
        let now = Instant::now();
        let frame = Duration::from_secs_f64(1. / 60.);
        assert_eq!(live_close_start(now, None), now);
        for interval in [frame / 2, frame, frame * 2] {
            assert_eq!(now - live_close_start(now, Some(interval)), interval.min(frame));
        }
    }

    #[test]
    fn a_live_card_counts_page_creation_once_but_a_waiting_card_keeps_its_full_spring() {
        let duration = std::time::Duration::from_secs_f64(CARD_OPENS.duration());
        let ready = crate::clock::Instant::now() - duration;
        let mut card = Animated::new(0.);
        assert_eq!(open_card(&mut card, Some(ready)), std::time::Duration::ZERO);
        assert_eq!(card.value(), 1.);

        let mut waiting = Animated::new(0.);
        assert_eq!(open_card(&mut waiting, None), duration);
        assert_eq!(waiting.value(), if crate::ui::motion::reduce_motion() { 1. } else { 0. });
    }

    #[test]
    fn compositor_opening_keeps_the_strip_and_full_card_on_the_same_spring() {
        let area = area();
        let card = card_frame(area);
        let placement = Placement { area, pointer_y: px(400.) };
        let frames = opening_frames(card, placement);
        assert_eq!(frames[0][6], f64::from(STRIP_HEIGHT));
        assert_eq!(&frames.last().unwrap()[4..], &[1., 0., 796., f64::from(CORNER_RADIUS), 1.]);
        for (i, frame) in frames.iter().enumerate() {
            let time = CARD_OPENS.duration() * i as f64 / (frames.len() - 1) as f64;
            let progress = CARD_OPENS.value(time);
            let height = f64::from(STRIP_HEIGHT) + (796. - f64::from(STRIP_HEIGHT)) * progress;
            assert!((frame[6] - height).abs() < 0.001);
        }
    }

    #[test]
    fn both_layers_keep_the_same_card_bounds_throughout_the_reveal() {
        let area = area();
        let card = card_frame(area);
        let placement = Placement { area, pointer_y: px(400.) };
        for step in 0..=60 {
            let progress = step as f32 / 60.;
            let moving = motion(card, placement, progress);
            let frame = layer_frame(card, moving, progress, false, false).unwrap();
            assert_eq!(&frame[..4], &[398., 10., 804., 796.]);
            assert_eq!(frame[4], f64::from(moving.scale));
            assert_eq!(frame[5], f64::from(moving.dy));
            assert_eq!(frame[6], f64::from(moving.mask));
            assert_eq!(frame[8], 1.);
        }
    }

    #[test]
    fn an_open_card_releases_the_clip_and_a_closed_card_stays_hidden() {
        let area = area();
        let card = card_frame(area);
        let placement = Placement { area, pointer_y: px(400.) };
        assert!(layer_frame(card, motion(card, placement, 1.), 1., false, true).is_none());
        let closing = layer_frame(card, motion(card, placement, 0.5), 0.5, true, false).unwrap();
        assert_eq!(closing[8], 0.5);
        let end = layer_frame(card, motion(card, placement, 0.), 0., true, false).unwrap();
        assert_eq!(end[6], f64::from(STRIP_HEIGHT));
        assert_eq!(end[8], 0.);
    }

    #[test]
    fn the_page_meets_the_bar_square_and_rounds_with_the_card() {
        assert_eq!(page_corners(0.), gpui::Corners::default());
        assert_eq!(page_corners(0.5).max(), px(6.));
        assert_eq!(
            page_corners(1.),
            gpui::Corners { bottom_left: px(12.), bottom_right: px(12.), ..Default::default() }
        );
    }

    #[test]
    fn the_card_takes_most_of_the_page_area() {
        let card = card_frame(area());
        assert_eq!(card, Bounds::new(point(px(398.), px(10.)), size(px(804.), px(796.))));
    }

    #[test]
    fn the_card_grows_from_a_strip_as_wide_as_the_page_around_the_pointer() {
        let area = area();
        let card = card_frame(area);
        let placement = Placement { area, pointer_y: px(400.) };
        let start = motion(card, placement, 0.);
        assert!((start.scale - 1000. / 804.).abs() < 0.001);
        assert_eq!(start.mask, STRIP_HEIGHT);
        // The strip's middle sits at the pointer.
        let top = f32::from(card.top()) + 796. / 2. * (1. - start.scale) + start.dy;
        assert!((top + STRIP_HEIGHT * start.scale / 2. - 400.).abs() < 0.01);
        assert_eq!(motion(card, placement, 1.), Motion { scale: 1., dy: 0., mask: 796. });
    }

    #[test]
    fn the_strip_stays_inside_the_page() {
        let area = area();
        let card = card_frame(area);
        let start = motion(card, Placement { area, pointer_y: px(0.) }, 0.);
        let top = f32::from(card.top()) + 796. / 2. * (1. - start.scale) + start.dy;
        assert!((top - (8. + 4.)).abs() < 0.01);
    }
}
