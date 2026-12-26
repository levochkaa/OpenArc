//! What a tab dragged in the sidebar does besides landing at the line, as the Mac app's `BrowserSidebarDragState`
//! and `BrowserNativeSidebarNSView` do it: near the list's top or bottom edge the list scrolls, up to 480 pt a second
//! deeper into the edge's 32 pt; resting in the sidebar's side margin beside the rows switches to the Space on that
//! side after 0.5 s, and on every 0.9 s while it stays; resting 0.5 s on the middle half of another tab's row offers
//! a Split View with it, the row showing the half the tab will take; and Option held at the drop copies the tab there
//! instead of moving it. Files dragged in from other apps find the same line and open as background tabs there,
//! pinned in a pinned section or folder, as the Mac app's sidebar takes links (`BrowserSidebarLinkDrop`); so do links
//! dragged from pages and other apps. The drag preview lies in the sidebar as AppKit's does, cut by its edges, while
//! the pointer is over it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, ScrollHandle, SharedString, Task, Window, WindowId, anchored, deferred, div, point,
    prelude::*, px,
};
use openarc_core::sidebar::{CoreSidebarItem, CoreSidebarSection};

use super::{
    BrowserWindow,
    sidebar_drop::{self, DropProposal},
};
use crate::{
    session::SplitInsertion,
    ui::{
        folder_icon,
        motion::{Animated, Curve},
        theme::{self, Theme},
    },
};

/// The autoscroll's reach into the list from its edge, its top speed, and how often it moves.
const AUTOSCROLL_EDGE: f32 = 32.;
const AUTOSCROLL_SPEED: f32 = 480.;
const AUTOSCROLL_TICK: Duration = Duration::from_millis(16);
/// A drag resting in a side margin switches Spaces after this, then on after the repeat while it stays.
const EDGE_SPRING_DELAY: Duration = Duration::from_millis(500);
const EDGE_SPRING_REPEAT: Duration = Duration::from_millis(900);
/// Resting this long on the middle of a row offers the split; the middle is this share of the row's height.
const SPLIT_DELAY: Duration = Duration::from_millis(500);
const SPLIT_BAND: f32 = 0.5;

thread_local! {
    /// Each window's sidebar, where it was drawn this frame: none while it is away.
    static SIDEBAR: RefCell<HashMap<WindowId, Bounds<Pixels>>> = RefCell::default();
    /// Where each window's drag preview was drawn last, and its sidebar.
    static PREVIEW: RefCell<HashMap<WindowId, Bounds<Pixels>>> = RefCell::default();
    static LAST_SIDEBAR: RefCell<HashMap<WindowId, Bounds<Pixels>>> = RefCell::default();
}

/// Where the window's sidebar was drawn last, in the window.
pub(super) fn last_sidebar_bounds(window: &Window) -> Option<Bounds<Pixels>> {
    LAST_SIDEBAR.with_borrow(|sidebars| sidebars.get(&window.window_handle().window_id()).copied())
}

/// The window draws no sidebar until its sidebar says where it is, later in the same frame.
pub(super) fn forget_sidebar_bounds(window: &Window) {
    SIDEBAR.with_borrow_mut(|sidebars| sidebars.remove(&window.window_handle().window_id()));
}

/// As AppKit's drag preview: the row's icon and title on the window's color at 0.7, so the insertion line shows
/// through, a faint outline and a shadow 14 pt soft and 8 pt down.
pub(super) fn tab_preview(title: &SharedString, url: &str, width: Pixels, theme: &Theme) -> Div {
    let icon = div()
        .absolute()
        .left((theme::row_leading_column() - theme::FAVICON_SIZE) / 2.)
        .top((theme::row_height() - theme::FAVICON_SIZE) / 2.)
        .size(theme::FAVICON_SIZE)
        .child(super::sidebar::page_icon(url, theme));
    row_preview(title, icon, gpui::FontWeight::NORMAL, width, theme)
}

/// A folder's drag preview: its row's closed icon and semibold title on the same card.
pub(super) fn folder_preview(title: &SharedString, width: Pixels, theme: &Theme) -> Div {
    let side = folder_icon::SIDE + 2. * folder_icon::MARGIN;
    let icon =
        folder_icon::icon(0., false, theme.sidebar_folder_stroke, theme.sidebar_folder_back, theme.sidebar_folder_fill);
    let icon = div()
        .absolute()
        .left((theme::row_leading_column() - px(side)) / 2.)
        .top((theme::row_height() - px(side)) / 2.)
        .size(px(side))
        .child(gpui::img(icon).size_full());
    row_preview(title, icon, gpui::FontWeight::SEMIBOLD, width, theme)
}

fn row_preview(title: &SharedString, icon: Div, weight: gpui::FontWeight, width: Pixels, theme: &Theme) -> Div {
    let outline = theme.sidebar_drop_indicator;
    div()
        .relative()
        .h(theme::row_height())
        .w(width)
        .rounded(theme::row_radius())
        .bg(gpui::Rgba { a: 0.7, ..theme.solid_background })
        .border_1()
        .border_color(gpui::Rgba { a: 0.28, ..outline })
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.32),
            offset: point(px(0.), px(8.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        // The row inside it drawn selected, as AppKit's preview shows the tab's row.
        .child(div().absolute().inset_0().rounded(theme::row_radius()).bg(theme.row_selected))
        .child(icon)
        .child(
            div()
                .absolute()
                .left(theme::row_title_x() + px(2.))
                .right(theme::ROW_PADDING)
                .top(px(0.))
                .h(theme::row_height())
                .flex()
                .items_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(theme::row_font_size())
                .font_weight(weight)
                .text_color(theme.sidebar_row_text)
                .child(title.clone()),
        )
}

/// A Favorite's drag preview, or a tab landing on the Favorites: the tile's look (its page's icon on the field fill)
/// on the preview's translucent card, as AppKit's preview shows a row view laid out as a tile.
pub(super) fn tile_preview(url: &str, size: gpui::Size<Pixels>, theme: &Theme) -> Div {
    let outline = theme.sidebar_drop_indicator;
    div()
        .relative()
        .w(size.width)
        .h(size.height)
        .rounded(theme::row_radius())
        .bg(gpui::Rgba { a: 0.7, ..theme.solid_background })
        .border_1()
        .border_color(gpui::Rgba { a: 0.28, ..outline })
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.32),
            offset: point(px(0.), px(8.)),
            blur_radius: px(14.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(theme::row_radius())
                .bg(theme.current_url_row)
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(18.)).child(super::sidebar::page_icon(url, theme))),
        )
}

/// A tab let go in the list: its preview travels from where it was let go to the tab's row on the drop landing's
/// curve (0.12 s), and the row shows once it arrives, as AppKit's drop lands. Let go on the Favorites it turns into a
/// tile and lands on its tile; inside a closed folder, or a closed pinned section, it travels to the folder's row (the
/// Space's title) fading as it goes, and with no place to show it fades where it was.
pub(super) struct Landing {
    pub(super) tab: String,
    from: Bounds<Pixels>,
    /// Where the row is in the window, as it was drawn last.
    pub(super) to: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// `to` is a row standing in for the tab's own, which shows on: the preview fades on the way.
    pub(super) stand_in: Rc<Cell<bool>>,
    /// It lands on a Favorite's tile, looking like one.
    tile: bool,
    progress: Animated,
    title: SharedString,
    url: String,
    /// `tab` is a folder's id: the folder lands on its own row, with its tabs under it.
    pub(super) folder: bool,
}

impl Landing {
    pub(super) fn is_landing(&self) -> bool {
        self.progress.is_running() || self.progress.value() < 1.
    }
}

/// A layer filling the sidebar that notes where it is, for the drag preview's clip.
pub(super) fn sidebar_bounds_watch() -> impl IntoElement {
    gpui::canvas(
        |bounds, window, _| {
            let id = window.window_handle().window_id();
            SIDEBAR.with_borrow_mut(|sidebars| sidebars.insert(id, bounds));
            LAST_SIDEBAR.with_borrow_mut(|sidebars| sidebars.insert(id, bounds));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A tab's drag preview, cut by the sidebar's edges while the pointer is over the sidebar: AppKit's preview is a view
/// in the sidebar until the drag leaves it.
pub(super) fn clip_to_sidebar(preview: AnyElement, window: &Window) -> ClippedPreview {
    let sidebar = SIDEBAR.with_borrow(|sidebars| sidebars.get(&window.window_handle().window_id()).copied());
    ClippedPreview {
        clip: sidebar.filter(|sidebar| sidebar.contains(&window.mouse_position())),
        preview,
        records: true,
    }
}

pub(super) struct ClippedPreview {
    clip: Option<Bounds<Pixels>>,
    preview: AnyElement,
    /// The drag's own preview notes where it is, for the landing.
    records: bool,
}

impl Element for ClippedPreview {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.preview.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.records {
            PREVIEW.with_borrow_mut(|previews| previews.insert(window.window_handle().window_id(), bounds));
        }
        self.preview.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match self.clip {
            Some(bounds) => {
                window.with_content_mask(Some(ContentMask { bounds }), |window| self.preview.paint(window, cx))
            }
            None => self.preview.paint(window, cx),
        }
    }
}

/// Where a split offered by a resting drag puts the dragged tab: the row's tab, and whether before it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SplitTarget {
    pub tab: String,
    pub leading: bool,
}

/// The extras' state during a drag.
#[derive(Default)]
pub(super) struct SidebarDragExtras {
    /// The scroll's speed (points a second, down positive) and the loop that moves it.
    autoscroll: Option<(f32, Task<()>)>,
    /// The side margin the drag rests in (-1 left, 1 right) and the switch waiting for it.
    edge: Option<(i32, Task<()>)>,
    /// The row the drag rests on, and the wait before it offers the split.
    candidate: Option<(SplitTarget, Task<()>)>,
    /// The split the drag offers now.
    pub(super) split: Option<SplitTarget>,
    /// A drop landing in the list.
    pub(super) landing: Option<Landing>,
}

/// The autoscroll's speed for a pointer `y` in a list from `top` to `bottom`: toward the edge it is near, faster
/// deeper in; none away from both or outside the list (past 8 pt).
pub(super) fn autoscroll_speed(y: f32, top: f32, bottom: f32) -> f32 {
    if y < top - 8. || y > bottom + 8. {
        return 0.;
    }
    let edge = AUTOSCROLL_EDGE.min((bottom - top) / 4.);
    if edge <= 0. {
        return 0.;
    }
    if y < top + edge {
        -((top + edge - y) / edge).min(1.) * AUTOSCROLL_SPEED
    } else if y > bottom - edge {
        ((y - bottom + edge) / edge).min(1.) * AUTOSCROLL_SPEED
    } else {
        0.
    }
}

/// The side margin a point is in: beside the list (`list`), within the sidebar's padding and the list's height.
pub(super) fn margin_direction(point: Point<Pixels>, list: Bounds<Pixels>, padding: Pixels) -> Option<i32> {
    if point.y < list.origin.y || point.y > list.bottom() {
        return None;
    }
    if point.x >= list.origin.x - padding && point.x < list.origin.x {
        Some(-1)
    } else if point.x > list.right() && point.x <= list.right() + padding {
        Some(1)
    } else {
        None
    }
}

impl BrowserWindow {
    /// A tab let go in the list lands there from where its preview was.
    pub(super) fn begin_landing(&mut self, dragged: &super::DraggedTab, tile: bool, window: &Window) {
        self.land(dragged.tab.clone(), dragged.title.clone(), dragged.url.clone(), tile, false, window);
    }

    /// So does a folder.
    pub(super) fn begin_folder_landing(&mut self, dragged: &super::DraggedFolder, window: &Window) {
        self.land(dragged.folder.clone(), dragged.title.clone(), String::new(), false, true, window);
    }

    fn land(&mut self, id: String, title: SharedString, url: String, tile: bool, folder: bool, window: &Window) {
        let Some(from) = PREVIEW.with_borrow(|previews| previews.get(&window.window_handle().window_id()).copied())
        else {
            return;
        };
        let mut progress = Animated::new(0.);
        // The landing starts with the drop, as the rows making room do.
        progress.set_ahead(1., Curve::ROW_LIST, crate::ui::motion::DROP_LEAD);
        self.drag_extras.landing = Some(Landing {
            tab: id,
            from,
            to: Rc::default(),
            stand_in: Rc::default(),
            tile,
            progress,
            title,
            url,
            folder,
        });
    }

    /// The landing preview on its way to its row, over the sidebar and cut by its edges.
    pub(super) fn render_landing(&mut self, theme: &Theme, window: &mut Window) -> Option<AnyElement> {
        let landing = self.drag_extras.landing.as_ref()?;
        if !landing.is_landing() {
            self.drag_extras.landing = None;
            return None;
        }
        window.request_animation_frame();
        let progress = landing.progress.value();
        let target = landing.to.get();
        let (from, to) = (landing.from, target.unwrap_or(landing.from));
        let origin = from.origin + (to.origin - from.origin) * progress;
        let width = from.size.width + (to.size.width - from.size.width) * progress;
        let clip = LAST_SIDEBAR.with_borrow(|sidebars| sidebars.get(&window.window_handle().window_id()).copied());
        let preview = if landing.tile {
            let height = from.size.height + (to.size.height - from.size.height) * progress;
            tile_preview(&landing.url, gpui::size(width, height), theme)
        } else if landing.folder {
            folder_preview(&landing.title, width, theme)
        } else {
            tab_preview(&landing.title, &landing.url, width, theme)
        };
        // Onto a row standing in for it, or nowhere to be seen, it fades on its way.
        let fades = target.is_none() || landing.stand_in.get();
        let preview = preview.opacity(if fades { 1. - progress } else { 1. }).into_any_element();
        Some(
            deferred(anchored().position(origin).child(ClippedPreview { clip, preview, records: false }))
                .into_any_element(),
        )
    }

    /// A drag moved over or beside the selected Space's list (`list`, scrolled by `scroll`): scrolls it near its
    /// edges, waits on a side margin and on the middle of a row. Returns whether a split is offered, which takes the
    /// place of the line.
    pub(super) fn sidebar_drag_moved(
        &mut self,
        dragged: &str,
        single: bool,
        position: Point<Pixels>,
        list: Bounds<Pixels>,
        scroll: &ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Autoscroll, along the list's own width.
        let inside_width = position.x >= list.origin.x && position.x <= list.right();
        let speed = if inside_width {
            autoscroll_speed(f32::from(position.y), f32::from(list.origin.y), f32::from(list.bottom()))
        } else {
            0.
        };
        self.set_drag_autoscroll(speed, scroll.clone(), cx);
        // The side margins switch Spaces.
        let direction = margin_direction(position, list, theme::SIDEBAR_OUTER_PADDING);
        if self.drag_extras.edge.as_ref().map(|(direction, _)| *direction) != direction {
            self.drag_extras.edge =
                direction.map(|direction| (direction, self.edge_spring(direction, EDGE_SPRING_DELAY, window, cx)));
        }
        // The middle of another tab's row offers a split after a rest, to a single tab.
        let candidate = (single && list.contains(&position)).then(|| {
            let y = f32::from(position.y - list.origin.y - scroll.offset().y);
            self.split_candidate(dragged, y, f32::from(position.x - list.origin.x), f32::from(list.size.width))
        });
        let candidate = candidate.flatten();
        match (&candidate, &self.drag_extras.candidate) {
            (None, _) => {
                self.drag_extras.candidate = None;
                if self.drag_extras.split.take().is_some() {
                    cx.notify();
                }
            }
            (Some(next), Some((current, _))) if next.tab == current.tab => {
                // Between the halves of one row only the side changes.
                if let Some(split) = &mut self.drag_extras.split
                    && split.leading != next.leading
                {
                    split.leading = next.leading;
                    cx.notify();
                }
                if let Some((current, _)) = &mut self.drag_extras.candidate {
                    current.leading = next.leading;
                }
            }
            (Some(next), _) => {
                if self.drag_extras.split.take().is_some() {
                    cx.notify();
                }
                let target = next.tab.clone();
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SPLIT_DELAY).await;
                    this.update(cx, |this, cx| {
                        if let Some((candidate, _)) = &this.drag_extras.candidate
                            && candidate.tab == target
                        {
                            this.drag_extras.split = Some(candidate.clone());
                            this.sidebar_drop = None;
                            cx.notify();
                        }
                    })
                    .ok();
                });
                self.drag_extras.candidate = Some((next.clone(), task));
            }
        }
        self.drag_extras.split.is_some()
    }

    /// The row under `y` (in the list) whose middle half the pointer is in, when the dragged tab can open in a split
    /// with it; the side is the half of the row `x` is in.
    fn split_candidate(&self, dragged: &str, y: f32, x: f32, width: f32) -> Option<SplitTarget> {
        let row = self.drop_rows.iter().find(|row| y >= row.top && y < row.top + row.height)?;
        let CoreSidebarItem::Tab { id } = &row.item else { return None };
        if id == dragged || row.container.section == CoreSidebarSection::App {
            return None;
        }
        let band = row.height * (1. - SPLIT_BAND) / 2.;
        if y < row.top + band || y > row.top + row.height - band || !self.session.can_open_in_split(dragged, id) {
            return None;
        }
        Some(SplitTarget { tab: id.clone(), leading: x < width / 2. })
    }

    /// Scrolls the list at `speed` until the speed changes or the drag ends.
    fn set_drag_autoscroll(&mut self, speed: f32, scroll: ScrollHandle, cx: &mut Context<Self>) {
        if speed == 0. {
            self.drag_extras.autoscroll = None;
            return;
        }
        if let Some((current, _)) = &mut self.drag_extras.autoscroll {
            *current = speed;
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTOSCROLL_TICK).await;
                let going = this
                    .update(cx, |this, cx| {
                        let Some((speed, _)) = &this.drag_extras.autoscroll else { return false };
                        if !cx.has_active_drag() {
                            return false;
                        }
                        let step = speed * AUTOSCROLL_TICK.as_secs_f32();
                        let offset = scroll.offset();
                        let limit = scroll.max_offset().y;
                        let y = (offset.y - px(step)).min(px(0.)).max(-limit);
                        if y != offset.y {
                            scroll.set_offset(gpui::point(offset.x, y));
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !going {
                    this.update(cx, |this, _| this.drag_extras.autoscroll = None).ok();
                    break;
                }
            }
        });
        self.drag_extras.autoscroll = Some((speed, task));
    }

    /// After `delay`, the Space beside the selected one that way shows, and the next after the repeat while the drag
    /// stays in the margin.
    fn edge_spring(&self, direction: i32, delay: Duration, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update_in(cx, |this, window, cx| {
                if !cx.has_active_drag() || this.drag_extras.edge.as_ref().map(|(d, _)| *d) != Some(direction) {
                    return;
                }
                let spaces: Vec<String> = this.session.spaces().iter().map(|space| space.id.clone()).collect();
                let selected = this.session.selected_space().id.clone();
                let Some(index) = spaces.iter().position(|id| *id == selected) else { return };
                let Some(next) =
                    index.checked_add_signed(direction as isize).and_then(|next| spaces.get(next)).cloned()
                else {
                    return;
                };
                this.select_space(&next, window, cx);
                let task = this.edge_spring(direction, EDGE_SPRING_REPEAT, window, cx);
                this.drag_extras.edge = Some((direction, task));
            })
            .ok();
        })
    }

    /// The drag ended, dropped or not: nothing of it waits any longer.
    pub(super) fn end_sidebar_drag_extras(&mut self) {
        // A landing outlives the drag it ends.
        let landing = self.drag_extras.landing.take();
        self.drag_extras = SidebarDragExtras { landing, ..SidebarDragExtras::default() };
    }

    /// A tab let go over the list: into the split it offered, a copy of it at the line with Option held, or itself
    /// at the line. Returns whether it handled the drop.
    pub(super) fn drop_with_extras(
        &mut self,
        held: &super::DraggedTab,
        proposal: Option<DropProposal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let dragged = held.tab.as_str();
        let split = self.drag_extras.split.take();
        self.end_sidebar_drag_extras();
        if let Some(split) = split {
            let insertion = if split.leading { SplitInsertion::Before } else { SplitInsertion::After };
            let orientation = openarc_core::sync::model::CoreTabSplitOrientation::Horizontal;
            if self.session.open_in_split_at(dragged, &split.tab, insertion, orientation).is_some() {
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            cx.notify();
            return true;
        }
        if !window.modifiers().alt {
            return false;
        }
        let Some(proposal) = proposal else { return true };
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        // Each tab carried leaves a copy; the copies land together at the line.
        let copies: Vec<(String, String)> = held
            .tabs
            .iter()
            .filter_map(|tab| self.session.duplicate_tab(tab).map(|copy| (tab.clone(), copy)))
            .collect();
        let Some(primary) =
            copies.iter().find(|(tab, _)| tab == dragged).or(copies.first()).map(|(_, copy)| copy.clone())
        else {
            return true;
        };
        self.rows_follow_drop();
        let ids: Vec<String> = copies.iter().map(|(_, copy)| copy.clone()).collect();
        self.session.drop_tabs_into(&primary, &ids, proposal.container, proposal.before);
        // The copy of the tab on screen takes its place on screen; any other copy leaves the shown tab shown.
        match shown {
            Some(shown) => match copies.iter().find(|(tab, _)| *tab == shown) {
                Some((_, copy)) => self.session.select_tab(copy),
                None => self.session.select_tab(&shown),
            },
            None => {}
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
        true
    }

    /// Shared insertion target for tabs, links and files in the selected Space.
    pub(super) fn list_drop_proposal(&self, y: f32) -> Option<DropProposal> {
        if let Some(proposal) = sidebar_drop::empty_today_drop(
            &self.session.selected_space().id,
            self.empty_today_top,
            y,
            f32::from(theme::sidebar_list_spacing()),
        ) {
            return Some(proposal);
        }
        let slots = sidebar_drop::slots(
            &self.drop_rows,
            f32::from(theme::sidebar_list_spacing()),
            |container| self.session.sidebar_items(container.clone()),
            |folder| self.session.folder_and_descendants(folder),
        );
        sidebar_drop::proposal(&slots, &self.drop_rows, y, self.sidebar_drop.as_ref())
    }

    /// Links and files can never land in Favorites.
    pub(super) fn link_drop_proposal(&self, y: f32) -> Option<DropProposal> {
        self.list_drop_proposal(y).filter(|proposal| proposal.container.section != CoreSidebarSection::App)
    }

    /// Files let go over the list open as background tabs at the line, in their order; the shown tab stays.
    pub(super) fn drop_files(&mut self, paths: &gpui::ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let urls: Vec<String> = paths.paths().iter().filter_map(|path| file_url(path)).collect();
        self.open_dropped_urls(&urls, window, cx);
    }

    /// Links from pages and other apps, as files.
    pub(super) fn drop_links(&mut self, links: &gpui::ExternalLinks, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dropped_urls(&sidebar_drop::link_urls(links), window, cx);
    }

    fn open_dropped_urls(&mut self, urls: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let Some(proposal) = self.sidebar_drop.take() else { return };
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        for url in urls {
            let tab = self.session.open_background_tab(url);
            self.session.drop_tab_into(&tab, proposal.container.clone(), proposal.before.clone());
            // It loads at once, hidden, as the Mac app's dropped tab does: its title and icon show in its row.
            self.load_page(&tab, true, window, cx);
        }
        if let Some(shown) = shown {
            self.session.select_tab(&shown);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
    }

    /// A row offered as a split shows its two halves, the one the tab will take filled as the selection.
    pub(super) fn split_drop_halves(
        &self,
        tab: &str,
        indent: Pixels,
        width: Pixels,
        theme: &Theme,
    ) -> Option<gpui::AnyElement> {
        let split = self.drag_extras.split.as_ref().filter(|split| split.tab == tab)?;
        let gap = px(4.);
        let half = ((width - indent - gap) / 2.).max(px(0.));
        let fill = |active: bool| if active { theme.row_selected } else { theme.row_hover };
        Some(
            div()
                .absolute()
                .left(indent)
                .top(px(0.))
                .w(width - indent)
                .h(theme::row_height())
                .child(
                    div().absolute().left(px(0.)).w(half).h_full().rounded(theme::row_radius()).bg(fill(split.leading)),
                )
                .child(
                    div()
                        .absolute()
                        .left(half + gap)
                        .w(half)
                        .h_full()
                        .rounded(theme::row_radius())
                        .bg(fill(!split.leading)),
                )
                .into_any_element(),
        )
    }
}

/// A dropped file's address, `file://` and percent-encoded where it must be.
fn file_url(path: &std::path::Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Component::Prefix(prefix) = path.components().next()? else { return None };
        if !matches!(
            prefix.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
        ) {
            return None;
        }
    }
    Some(crate::instance::file_url(path.to_str()?))
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn the_list_scrolls_faster_deeper_into_its_edges() {
        assert_eq!(autoscroll_speed(300., 100., 600.), 0.);
        assert_eq!(autoscroll_speed(100., 100., 600.), -480.);
        assert_eq!(autoscroll_speed(116., 100., 600.), -240.);
        assert_eq!(autoscroll_speed(584., 100., 600.), 240.);
        assert_eq!(autoscroll_speed(605., 100., 600.), 480.);
        assert_eq!(autoscroll_speed(620., 100., 600.), 0.);
        // A short list's edge is a quarter of it.
        assert_eq!(autoscroll_speed(110., 100., 140.), -0.);
    }

    #[test]
    fn a_dropped_file_opens_at_its_address() {
        use std::path::Path;
        assert_eq!(file_url(Path::new("relative")), None);
        #[cfg(not(windows))]
        {
            assert_eq!(file_url(Path::new("/tmp/a b/é.html")).as_deref(), Some("file:///tmp/a%20b/%C3%A9.html"));
            assert_eq!(file_url(Path::new(r"/tmp/a\b#1")).as_deref(), Some("file:///tmp/a%5Cb%231"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn explorer_drops_open_drive_and_share_paths_in_order() {
        use std::path::Path;
        let paths = [
            r"C:\a b\é#1.pdf",
            r"C:relative",
            r"\\server\docs\a%.html",
            r"\\?\D:\one.xhtml",
            r"\\?\UNC\host\share\two",
            r"\\.\COM1",
            r"\rooted",
        ];
        let urls: Vec<_> = paths.iter().filter_map(|path| file_url(Path::new(path))).collect();
        assert_eq!(
            urls,
            [
                "file:///C:/a%20b/%C3%A9%231.pdf",
                "file://server/docs/a%25.html",
                "file:///D:/one.xhtml",
                "file://host/share/two"
            ]
        );
    }

    #[test]
    fn the_margins_beside_the_rows_lead_to_the_spaces_on_either_side() {
        let list = Bounds::new(point(px(8.), px(100.)), gpui::size(px(240.), px(500.)));
        assert_eq!(margin_direction(point(px(3.), px(200.)), list, px(8.)), Some(-1));
        assert_eq!(margin_direction(point(px(252.), px(200.)), list, px(8.)), Some(1));
        assert_eq!(margin_direction(point(px(100.), px(200.)), list, px(8.)), None);
        assert_eq!(margin_direction(point(px(3.), px(50.)), list, px(8.)), None);
    }
}
