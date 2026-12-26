//! Split View in the window: the panes of the shown tab's group side by side, or one above the other, as the
//! AppKit interface's `BrowserSplitPaneLayout` and `BrowserSplitPaneBarsView` lay them out: a content inset apart,
//! each with a 40 pt developer bar or a 32 pt bar over its page (back, forward, reload on the focused pane, the site in the middle that
//! copies the link, close), the focused pane ringed; the dividers between them drag the sizes, snapping to equal
//! halves within 14 pt and keeping panes at least 220 pt, and a double click evens a pair.

use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, Pixels, Role, SharedString, Window, div, point, prelude::*,
    px, size, svg,
};
use openarc_core::split_view::{CoreSplitPrompt, split_prompt};
use openarc_core::sync::model::{CoreTabSplitGroup, CoreTabSplitOrientation};

use super::{BrowserWindow, PageCommand};
use crate::session::SplitInsertion;
use crate::ui::settings::ts;
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    motion::{Animated, Curve},
    symbols::{Weight, symbol},
    theme::{self, Theme},
};

pub const PANE_BAR: f32 = 32.;
/// The empty pane Add Split View shows while its command bar asks for the page (`placeholderTabID`).
pub const PLACEHOLDER: &str = "openarc.split.placeholder";
const EMPTY_ANCHOR: &str = "openarc.split.empty-anchor";

fn is_placeholder(tab: &str) -> bool {
    matches!(tab, PLACEHOLDER | EMPTY_ANCHOR)
}

#[derive(Clone, Copy)]
pub(super) struct SplitPlace {
    pub insertion: SplitInsertion,
    pub orientation: CoreTabSplitOrientation,
    pub other_pane: Option<SplitInsertion>,
    pub pair_index: Option<usize>,
}

pub(super) struct VacantSplit {
    pub anchor: String,
    pub insertion: SplitInsertion,
    pub orientation: CoreTabSplitOrientation,
}

/// The top edges meet the pane bar. A page beside docked tools rounds only the bottom corners it still reaches.
fn pane_page_corners(beside: Option<Bounds<Pixels>>, width: Pixels, height: Pixels) -> gpui::Corners<Pixels> {
    super::frame_corners(beside, width, height, true)
}

const MINIMUM_PANE: f32 = 220.;
const EQUAL_SNAP: f32 = 14.;
const FOCUS_RING: f32 = 2.;

/// Keeps a pane's ring over its page on Windows and Linux, where the page's own window covers what the shell draws.
fn ring_over_page() -> impl IntoElement {
    crate::platform::over_pages::marker_border(theme::CONTENT_RADIUS, px(FOCUS_RING))
}

/// A page's edges take a tab dropped there this far in, at most (`pageDropMaximumWidth`, `pageDropMaximumHeight`).
const PAGE_DROP_WIDTH: f32 = 80.;
const PAGE_DROP_HEIGHT: f32 = 50.;

/// The side of a page a dropped tab takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDropEdge {
    Leading,
    Trailing,
    Top,
    Bottom,
}

impl PageDropEdge {
    fn orientation(self) -> CoreTabSplitOrientation {
        match self {
            Self::Leading | Self::Trailing => CoreTabSplitOrientation::Horizontal,
            Self::Top | Self::Bottom => CoreTabSplitOrientation::Vertical,
        }
    }

    /// The place a page moved aside leaves in `pane` for the dropped tab: half of it, less a gap, on this side.
    fn place(self, pane: Bounds<f32>, gap: f32) -> Bounds<f32> {
        let (w, h) = ((pane.size.width - gap) / 2., (pane.size.height - gap) / 2.);
        let (right, bottom) = (pane.origin.x + pane.size.width, pane.origin.y + pane.size.height);
        match self {
            Self::Leading => Bounds::new(pane.origin, size(w, pane.size.height)),
            Self::Trailing => Bounds::new(point(right - w, pane.origin.y), size(w, pane.size.height)),
            Self::Top => Bounds::new(pane.origin, size(pane.size.width, h)),
            Self::Bottom => Bounds::new(point(pane.origin.x, bottom - h), size(pane.size.width, h)),
        }
    }

    /// The half of `pane` the dropped tab will take.
    fn half(self, pane: Bounds<f32>) -> Bounds<f32> {
        let (w, h) = (pane.size.width / 2., pane.size.height / 2.);
        match self {
            Self::Leading => Bounds::new(pane.origin, size(w, pane.size.height)),
            Self::Trailing => Bounds::new(point(pane.origin.x + w, pane.origin.y), size(w, pane.size.height)),
            Self::Top => Bounds::new(pane.origin, size(pane.size.width, h)),
            Self::Bottom => Bounds::new(point(pane.origin.x, pane.origin.y + h), size(pane.size.width, h)),
        }
    }
}

/// The edge of `pane` the point is nearest to, within a third of the pane and the most a page's edge takes; none
/// in the middle (`BrowserSplitPaneLayout.pageDropEdge`).
pub fn page_drop_edge(at: gpui::Point<f32>, pane: Bounds<f32>) -> Option<PageDropEdge> {
    let (min_x, min_y) = (pane.origin.x, pane.origin.y);
    let (max_x, max_y) = (min_x + pane.size.width, min_y + pane.size.height);
    if at.x < min_x || at.x >= max_x || at.y < min_y || at.y >= max_y {
        return None;
    }
    let horizontal = (pane.size.width / 3.).min(PAGE_DROP_WIDTH);
    let vertical = (pane.size.height / 3.).min(PAGE_DROP_HEIGHT);
    [
        (PageDropEdge::Leading, (at.x - min_x) / horizontal),
        (PageDropEdge::Trailing, (max_x - at.x) / horizontal),
        (PageDropEdge::Top, (at.y - min_y) / vertical),
        (PageDropEdge::Bottom, (max_y - at.y) / vertical),
    ]
    .into_iter()
    .filter(|(_, distance)| *distance < 1.)
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(edge, _)| edge)
}

/// A tab from the sidebar held over the page: the pane it would join, on which side, and the half it would take.
#[derive(Clone, Debug, PartialEq)]
pub struct PageDrop {
    pub anchor: String,
    /// In the middle of a shown split's pane: the tab takes that pane's place.
    pub replaces: bool,
    pub insertion: crate::session::SplitInsertion,
    pub orientation: CoreTabSplitOrientation,
    /// In window coordinates.
    pub preview: Bounds<Pixels>,
    /// Over a page not split: the side the tab takes, the page moving aside to the other half.
    pub aside: Option<PageDropEdge>,
}

/// The curve a page moves aside on and back: 0.2 s, timing (0.2, 0.9, 0.3, 1).
const PAGE_ASIDE: Curve = Curve::Bezier { duration: 0.2, x1: 0.2, y1: 0.9, x2: 0.3, y2: 1. };

/// A page not split moving aside for a tab held over it, as AppKit's `movePageAsideForDrop`: the side the tab takes,
/// kept while the page comes back, and how far the page has gone, 0 at rest and 1 aside.
pub(super) struct PageAside {
    edge: Option<PageDropEdge>,
    progress: Animated,
}

impl Default for PageAside {
    fn default() -> Self {
        Self { edge: None, progress: Animated::new(0.) }
    }
}

impl PageAside {
    /// Where the page shows in its `width` by `height` frame, keeping its size: its clip's frame, from the whole
    /// frame at rest to the other half, a pane gap away, aside (`pageAsideFrame`). The page sits at the clip's top
    /// left. None at rest.
    pub(super) fn clip(&self, width: Pixels, height: Pixels) -> Option<Bounds<Pixels>> {
        let edge = self.edge?;
        let progress = self.progress.value();
        if progress == 0. && self.progress.target() == 0. {
            return None;
        }
        let gap = theme::CONTENT_EDGE_INSET;
        let (half_width, half_height) = ((width - gap) / 2., (height - gap) / 2.);
        let aside = match edge {
            PageDropEdge::Leading => Bounds::new(point(width - half_width, px(0.)), size(half_width, height)),
            PageDropEdge::Trailing => Bounds::new(point(px(0.), px(0.)), size(half_width, height)),
            PageDropEdge::Top => Bounds::new(point(px(0.), height - half_height), size(width, half_height)),
            PageDropEdge::Bottom => Bounds::new(point(px(0.), px(0.)), size(width, half_height)),
        };
        let between = |from: Pixels, to: Pixels| from + (to - from) * progress;
        Some(Bounds::new(
            point(between(px(0.), aside.origin.x), between(px(0.), aside.origin.y)),
            size(between(width, aside.size.width), between(height, aside.size.height)),
        ))
    }

    pub(super) fn is_running(&self) -> bool {
        self.progress.is_running()
    }
}

/// The sizes as fractions of the room the panes share: the group's own when they fit, else equal shares.
fn weights(fractions: Option<&[f64]>, count: usize) -> Vec<f64> {
    match fractions {
        Some(sizes) if sizes.len() == count && sizes.iter().all(|size| size.is_finite() && *size > 0.) => {
            let total: f64 = sizes.iter().sum();
            sizes.iter().map(|size| size / total).collect()
        }
        _ => vec![1. / count as f64; count],
    }
}

/// Each pane's frame in a `width` by `height` area, `gap` apart, in pane order, edges rounded so neighbors never
/// overlap or leave a seam (`BrowserSplitPaneLayout.frames`).
pub fn pane_frames(
    width: f32,
    height: f32,
    gap: f32,
    count: usize,
    vertical: bool,
    fractions: Option<&[f64]>,
) -> Vec<Bounds<f32>> {
    if count == 0 {
        return Vec::new();
    }
    let length = if vertical { height } else { width };
    let available = (length - gap * (count as f32 - 1.)).max(0.);
    let mut edges = vec![0f32];
    let mut total = 0f64;
    for weight in weights(fractions, count) {
        total += weight;
        edges.push((available * total.min(1.) as f32).round());
    }
    edges[count] = available;
    (0..count)
        .map(|index| {
            let start = edges[index] + gap * index as f32;
            let extent = (edges[index + 1] - edges[index]).max(0.);
            if vertical {
                Bounds::new(point(0., start), size(width, extent))
            } else {
                Bounds::new(point(start, 0.), size(extent, height))
            }
        })
        .collect()
}

/// The sizes after divider `index` moved so its gap centers on `position` along the axis: only its two panes
/// change, each kept at least 220 pt, snapping to equal within 14 pt (`BrowserSplitPaneLayout.fractions`).
pub fn moving_divider(
    index: usize,
    position: f32,
    length: f32,
    gap: f32,
    count: usize,
    fractions: Option<&[f64]>,
) -> Option<Vec<f64>> {
    if count < 2 || index + 1 >= count {
        return None;
    }
    let available = (length - gap * (count as f32 - 1.)) as f64;
    if available <= 0. {
        return None;
    }
    let mut weights = weights(fractions, count);
    let start = weights[..index].iter().sum::<f64>() * available;
    let end = weights[..=index + 1].iter().sum::<f64>() * available;
    let minimum = (MINIMUM_PANE as f64).min((end - start) / 2.);
    let mut edge = ((position - gap * index as f32 - gap / 2.) as f64).max(start + minimum).min(end - minimum);
    let middle = (start + end) / 2.;
    if (edge - middle).abs() <= EQUAL_SNAP as f64 {
        edge = middle;
    }
    weights[index] = (edge - start) / available;
    weights[index + 1] = (end - edge) / available;
    Some(weights)
}

/// The sizes after a divider's double click: its two neighbors even, the others kept.
pub fn evening_divider(index: usize, count: usize, fractions: Option<&[f64]>) -> Option<Vec<f64>> {
    if count < 2 || index + 1 >= count {
        return None;
    }
    let mut weights = weights(fractions, count);
    let pair = weights[index] + weights[index + 1];
    weights[index] = pair / 2.;
    weights[index + 1] = pair / 2.;
    Some(weights)
}

/// A host as the pane bar shows it: without `www.`, or the whole address when it has none.
fn bar_host(url: &str) -> String {
    openarc_core::web::display::url_host(url)
        .map(openarc_core::web::display::host_display_string)
        .unwrap_or_else(|| url.to_owned())
}

/// Add the command bar's pane to a copy of the live layout. No placeholder enters the session.
fn preview_split(
    group: Option<CoreTabSplitGroup>,
    shown: Option<&str>,
    insertion: SplitInsertion,
    orientation: CoreTabSplitOrientation,
    placeholder: &str,
) -> Option<CoreTabSplitGroup> {
    let mut group = group.unwrap_or_else(|| CoreTabSplitGroup {
        id: PLACEHOLDER.to_owned(),
        tab_ids: shown.into_iter().map(str::to_owned).collect(),
        orientation,
        fractions: None,
        focused_tab_id: None,
        title: None,
        system_image_name: None,
    });
    let focused = shown.and_then(|tab| group.tab_ids.iter().position(|id| id == tab)).unwrap_or_default();
    let prompt = split_prompt(group.tab_ids.len() as u32, focused as u32, insertion, shown.is_none())?;
    if prompt.other_pane.is_some() {
        group.tab_ids.push(EMPTY_ANCHOR.to_owned());
    }
    group.tab_ids.insert(prompt.placeholder_index as usize, placeholder.to_owned());
    group.fractions = None;
    Some(group)
}

impl BrowserWindow {
    /// Where a tab dragged from the sidebar would join the page at `position`, as the AppKit bars'
    /// `pageDropTarget`: a page not split takes it on the half nearer the pointer, or on the edge it is near; a
    /// split takes it on a pane's edge along its own orientation.
    pub(super) fn page_drop_at(&self, dragged: &str, position: gpui::Point<Pixels>) -> Option<PageDrop> {
        let area = self.split_area?;
        let at = point(f32::from(position.x - area.origin.x), f32::from(position.y - area.origin.y));
        let split = self.live_split();
        let panes: Vec<(String, Bounds<f32>)> = match &split {
            Some(group) => {
                let frames = pane_frames(
                    f32::from(area.size.width),
                    f32::from(area.size.height),
                    f32::from(theme::CONTENT_EDGE_INSET),
                    group.tab_ids.len(),
                    group.orientation == CoreTabSplitOrientation::Vertical,
                    group.fractions.as_deref(),
                );
                group.tab_ids.iter().cloned().zip(frames).collect()
            }
            None => vec![(
                self.session.shown_tab()?.id().to_owned(),
                Bounds::new(point(0., 0.), size(f32::from(area.size.width), f32::from(area.size.height))),
            )],
        };
        let (anchor, pane) = panes.into_iter().find(|(_, frame)| {
            at.x >= frame.origin.x
                && at.x < frame.origin.x + frame.size.width
                && at.y >= frame.origin.y
                && at.y < frame.origin.y + frame.size.height
        })?;
        let nearer = (pane.origin.x + pane.size.width / 2. > at.x)
            .then_some(PageDropEdge::Leading)
            .unwrap_or(PageDropEdge::Trailing);
        let Some(edge) = page_drop_edge(at, pane).or(split.is_none().then_some(nearer)) else {
            // The middle of a split's pane: the tab takes its place.
            if is_placeholder(&anchor) || !self.session.can_replace_split_pane(&anchor, dragged) {
                return None;
            }
            return Some(PageDrop {
                anchor,
                replaces: true,
                insertion: crate::session::SplitInsertion::End,
                orientation: CoreTabSplitOrientation::Horizontal,
                preview: Bounds::new(
                    area.origin + point(px(pane.origin.x), px(pane.origin.y)),
                    size(px(pane.size.width), px(pane.size.height)),
                ),
                aside: None,
            });
        };
        if split.as_ref().is_some_and(|group| group.orientation != edge.orientation())
            || is_placeholder(&anchor)
            || !self.session.can_open_in_split(dragged, &anchor)
        {
            return None;
        }
        // A page not split moves aside, leaving its place for the tab: half of it less a pane gap.
        let aside = split.is_none().then_some(edge);
        let half =
            if aside.is_some() { edge.place(pane, f32::from(theme::CONTENT_EDGE_INSET)) } else { edge.half(pane) };
        Some(PageDrop {
            anchor,
            replaces: false,
            insertion: if matches!(edge, PageDropEdge::Leading | PageDropEdge::Top) {
                crate::session::SplitInsertion::Before
            } else {
                crate::session::SplitInsertion::After
            },
            orientation: edge.orientation(),
            preview: Bounds::new(
                area.origin + point(px(half.origin.x), px(half.origin.y)),
                size(px(half.size.width), px(half.size.height)),
            ),
            aside,
        })
    }

    /// The page moves aside for the held tab's drop zone, or back once none is left: AppKit's
    /// `movePageAsideForDrop`, on its own curve, at once with reduced motion.
    pub(super) fn update_page_aside(&mut self) {
        let edge = self.page_drop.as_ref().and_then(|drop| drop.aside);
        match edge {
            Some(edge) => {
                if self.page_aside.edge != Some(edge) && self.page_aside.progress.value() > 0. {
                    // Another side: the page goes there from where it shows.
                    self.page_aside.progress.jump(0.);
                }
                self.page_aside.edge = Some(edge);
                self.page_aside.progress.set(1., PAGE_ASIDE);
            }
            None => self.page_aside.progress.set(0., PAGE_ASIDE),
        }
    }

    /// The tab let go over the page joins it where the preview showed.
    pub(super) fn drop_on_page(&mut self, dragged: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drop) = self.page_drop.take() else { return false };
        // The page takes its pane in the split at once.
        self.page_aside = PageAside::default();
        let done = if drop.replaces {
            self.session.replace_split_pane(&drop.anchor, dragged)
        } else {
            self.session.open_in_split_at(dragged, &drop.anchor, drop.insertion, drop.orientation).is_some()
        };
        if done {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
        true
    }

    /// The half a held tab would take: the accent color at 12 % inside a 2 pt ring of it, as the bars draw it; the
    /// place a page moved aside left, light and empty, in a 1.5 pt ring of white at 45 %.
    pub(super) fn render_page_drop(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drop = self.page_drop.as_ref()?;
        let accent: gpui::Rgba = theme::accent_color().into();
        let zone = div()
            .id("browser.split.page-drop")
            // The half is under the pointer and over everything else there: the drop lands on it.
            .on_drop(cx.listener(|this, dragged: &super::DraggedTab, window, cx| {
                this.drop_on_page(&dragged.tab, window, cx);
            }))
            .absolute()
            .left(drop.preview.origin.x)
            .top(drop.preview.origin.y)
            .w(drop.preview.size.width)
            .h(drop.preview.size.height)
            .rounded(theme::CONTENT_RADIUS);
        Some(
            if drop.aside.is_some() {
                zone.border(px(1.5)).border_color(gpui::hsla(0., 0., 1., 0.45))
            } else {
                zone.bg(gpui::Rgba { a: 0.12, ..accent })
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .rounded(theme::CONTENT_RADIUS)
                            .border(px(FOCUS_RING))
                            .border_color(accent),
                    )
                    .child(ring_over_page())
            }
            .into_any_element(),
        )
    }

    /// Read the live selection even when the menu still describes the previous Space.
    pub(super) fn split_prompt(&self, insertion: SplitInsertion) -> Option<CoreSplitPrompt> {
        let shown = self.session.shown_tab();
        let panes = shown.map(|tab| self.session.split_panes(tab.id())).unwrap_or_default();
        let focused = shown.and_then(|tab| panes.iter().position(|id| id == tab.id())).unwrap_or_default();
        split_prompt(panes.len() as u32, focused as u32, insertion, !self.is_spaceless() && self.space_draft.is_none())
    }

    /// Add Split View: the command bar asks for the page that joins the shown tab.
    pub(super) fn add_split_view(&mut self, _: &super::AddSplitView, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        if self.split_prompt(SplitInsertion::End).is_none() {
            self.show_page_tool_note(crate::ui::settings::t("browser.toast.cannot_add_pane"), cx);
            return;
        }
        self.vacant_split = None;
        self.pending_split_place = None;
        self.pending_split_anchor = Some(shown);
        window.dispatch_action(Box::new(super::NewTab), cx);
    }

    /// Close this Split Pane: the focused pane's tab closes as Close Tab closes it, the next pane taking focus.
    pub(super) fn close_split_pane(&mut self, _: &super::CloseSplitPane, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.shown_split() else { return };
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let index = group.tab_ids.iter().position(|id| *id == shown).unwrap_or(0);
        let sibling = group
            .tab_ids
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|before| group.tab_ids.get(before)))
            .cloned();
        self.session.separate_tab(&shown);
        if let Some(sibling) = sibling {
            self.session.select_tab(&sibling);
        }
        self.close_tab_id(&shown, window, cx);
        self.show_current_tab(window, cx);
    }

    /// Separate Page from Split View: the focused pane's tab leaves the group and stays shown.
    pub(super) fn separate_from_split(
        &mut self,
        _: &super::SeparateFromSplit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        if self.session.separate_tab(&shown) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// Separate All Tabs: the group goes; its tabs stay.
    pub(super) fn separate_split(&mut self, _: &super::SeparateSplit, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.shown_split() else { return };
        if self.session.separate_group(&group.id) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// Convert to Vertical (or Horizontal) Split View.
    pub(super) fn toggle_split_orientation(
        &mut self,
        _: &super::ToggleSplitOrientation,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.shown_split() else { return };
        let next = if group.orientation == CoreTabSplitOrientation::Horizontal {
            CoreTabSplitOrientation::Vertical
        } else {
            CoreTabSplitOrientation::Horizontal
        };
        if self.session.set_split_orientation(&group.id, next) {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    /// Expand Current Split: the focused pane alone, or every pane again.
    pub(super) fn expand_current_split(
        &mut self,
        _: &super::ExpandCurrentSplit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown_split().is_none() {
            return;
        }
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        self.expanded_split_pane = if self.expanded_split_pane == shown { None } else { shown };
        self.show_current_tab(window, cx);
    }

    /// The Split View the window shows: the shown tab's group, when it has its panes.
    pub(super) fn shown_split(&self) -> Option<CoreTabSplitGroup> {
        let shown = self.session.shown_tab()?;
        self.session.split_group_of(shown.id()).filter(|group| group.tab_ids.len() > 1)
    }

    /// The shown Split View as the window lays it out: without the pinned panes closed back to their rows, as the
    /// Mac app's engine leaves out panes with no page; none when fewer than two panes are left.
    pub(super) fn live_split(&self) -> Option<CoreTabSplitGroup> {
        let shown = self.session.shown_tab()?.id().to_owned();
        let mut group = self.shown_split()?;
        let panes = self.session.shown_split_panes(&shown);
        if panes.len() != group.tab_ids.len() {
            group.tab_ids = panes;
            group.fractions = None;
        }
        (group.tab_ids.len() > 1).then_some(group)
    }

    /// What the content area lays out: the shown Split View, with Add Split View's empty pane after its last one
    /// while the command bar asks for the page, or the shown page beside that empty pane; Add Split View to Top,
    /// Bottom, Left or Right puts it before or after the shown page, a new split taking that orientation, as the
    /// page chosen will go (`open_in_split_at_now`).
    pub(super) fn displayed_split(&self) -> Option<CoreTabSplitGroup> {
        let group = self.live_split();
        if !self.opens_new_tab() || (self.pending_split_anchor.is_none() && self.pending_split_place.is_none()) {
            if let Some(vacant) = &self.vacant_split
                && group.is_none()
                && self.session.shown_tab().is_some_and(|tab| tab.id() == vacant.anchor)
            {
                return preview_split(None, Some(&vacant.anchor), vacant.insertion, vacant.orientation, EMPTY_ANCHOR);
            }
            return group;
        }
        let shown = self.session.shown_tab().map(|tab| tab.id());
        if shown != self.pending_split_anchor.as_deref() {
            return group;
        }
        let insertion = self.pending_split_place.map_or(SplitInsertion::End, |place| place.insertion);
        let orientation =
            self.pending_split_place.map_or(CoreTabSplitOrientation::Horizontal, |place| place.orientation);
        if self.split_prompt(insertion).is_none() {
            return group;
        }
        // With a pinned sibling unloaded the remaining pane keeps the group's orientation.
        let orientation = self.shown_split().map_or(orientation, |split| split.orientation);
        preview_split(group, shown, insertion, orientation, PLACEHOLDER)
    }

    /// Fullscreen pages and expanded panes use the single page layout, including for captures.
    pub(super) fn visible_split(&self) -> Option<CoreTabSplitGroup> {
        if self.is_page_fullscreen()
            || self.session.shown_tab().is_some_and(|tab| self.expanded_split_pane.as_deref() == Some(tab.id()))
        {
            return None;
        }
        self.displayed_split()
    }

    /// The panes of the shown Split View in the content area, `width` by `height`, with their pages.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_split(
        &mut self,
        group: &CoreTabSplitGroup,
        theme: &Theme,
        left: Pixels,
        width: Pixels,
        height: Pixels,
        controls_in_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let gap = f32::from(theme::CONTENT_EDGE_INSET);
        let vertical = group.orientation == CoreTabSplitOrientation::Vertical;
        let (w, h) = (f32::from(width), f32::from(height));
        let frames = pane_frames(w, h, gap, group.tab_ids.len(), vertical, group.fractions.as_deref());
        // The empty pane holds the focus while it shows.
        let focused = if group.tab_ids.iter().any(|id| id == PLACEHOLDER) {
            Some(PLACEHOLDER.to_owned())
        } else {
            self.session.shown_tab().map(|tab| tab.id().to_owned())
        };
        let show_ring = frames.len() > 1
            && crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::SPLIT_FOCUS_RING, true);
        let bar_heights: Vec<_> = group.tab_ids.iter().map(|tab| self.pane_bar_height(tab)).collect();
        // Each pane's docked Developer Tools lie in its pane, under its bar, as the Mac app lays them.
        {
            let top = self.page_top();
            let panes: Vec<super::devtools_dock::DevToolsPane> = group
                .tab_ids
                .iter()
                .zip(&frames)
                .zip(&bar_heights)
                .map(|((tab, frame), &bar)| super::devtools_dock::DevToolsPane {
                    tab: tab.clone(),
                    page: gpui::Bounds::new(
                        point(left + px(frame.origin.x), top + px(frame.origin.y + bar)),
                        gpui::size(px(frame.size.width), px((frame.size.height - bar).max(0.))),
                    ),
                    ring: if focused.as_deref() == Some(tab.as_str()) && show_ring { FOCUS_RING } else { 0. },
                    split: true,
                })
                .collect();
            self.place_pane_devtools(&panes, true, window);
        }
        let mut area = div().id("browser.split").absolute().left(left).w(width).top(self.page_top()).h(height);
        for (index, (tab_id, frame)) in group.tab_ids.iter().zip(&frames).enumerate() {
            let bar_height = bar_heights[index];
            let is_focused = focused.as_deref() == Some(tab_id.as_str());
            let page_width = px(frame.size.width);
            let page_height = px((frame.size.height - bar_height).max(0.));
            let beside = self.pane_devtools_page(tab_id, page_width, page_height);
            // A pane whose renderer went away shows the crash page under its bar.
            let crashed = self.sad_tab_element(tab_id, theme, cx);
            let page = self.pages.get(tab_id).filter(|_| crashed.is_none() && !self.shows_editor(tab_id)).map(|live| {
                // Open in Split can reuse the page before it has drawn a frame without its Peek card.
                live.surface.set_alpha(1.);
                live.surface.set_scale(1., cx);
                live.surface.set_offset(point(px(0.), px(0.)), cx);
                live.surface.set_corner_radii(pane_page_corners(beside, page_width, page_height), cx);
                live.surface.element()
            });
            let page = page.or(crashed);
            // A note's pane shows its editor under the pane's bar.
            let page = page.or_else(|| {
                let size = gpui::size(page_width, page_height);
                self.history_element(tab_id)
                    .or_else(|| self.note_element(tab_id, size, cx))
                    .or_else(|| self.easel_element(tab_id, size, cx))
            });
            let placeholder = is_placeholder(tab_id);
            // Pane frames start at the top left for either orientation. Only its bar makes room
            // for the Mac window buttons. The native page below still fills the entire pane.
            let controls = if controls_in_split && index == 0 {
                crate::ui::window_controls::window_controls(window, cx)
            } else {
                None
            };
            let inset = controls
                .as_ref()
                .map_or(px(0.), |_| theme::SIDEBAR_OUTER_PADDING + crate::ui::window_controls::width());
            let bar_width = (page_width - inset).max(px(0.));
            let developer = !placeholder && bar_height == super::developer_toolbar::HEIGHT;
            let bar = if placeholder {
                div()
                    .absolute()
                    .w_full()
                    .h(px(PANE_BAR))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .child(crate::ui::settings::strings::t("browser.command_bar.placeholder"))
                    .into_any_element()
            } else if developer {
                let frame = Bounds::new(point(px(0.), px(0.)), size(page_width, px(bar_height)));
                self.render_developer_bar(tab_id, frame, Some(inset), window, cx)
            } else {
                self.render_pane_bar(tab_id, is_focused, bar_width, theme, window, cx)
            };
            let bar = if let Some(controls) = controls {
                let bar = if developer {
                    bar
                } else {
                    div().absolute().top(px(0.)).left(inset).w(bar_width).h_full().child(bar).into_any_element()
                };
                div()
                    .absolute()
                    .w_full()
                    .h(px(bar_height))
                    .flex()
                    .items_center()
                    .pl(theme::SIDEBAR_OUTER_PADDING)
                    .child(bar)
                    // Pressing a window button must not select the pane behind it.
                    .child(controls.on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    }))
                    .into_any_element()
            } else {
                bar
            };
            let pane_id = SharedString::from(format!("browser.split.pane.{tab_id}"));
            let focus_tab = tab_id.clone();
            // The focused pane's white glow, outside it: drawn under the pane, so the page covers its inside.
            if is_focused && show_ring {
                area = area.child(
                    div()
                        .absolute()
                        .left(px(frame.origin.x))
                        .top(px(frame.origin.y))
                        .w(px(frame.size.width))
                        .h(px(frame.size.height))
                        .rounded(theme::CONTENT_RADIUS)
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::Hsla::from(theme.split_focused_pane_glow).opacity(0.33),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(7.),
                            spread_radius: px(0.),
                            inset: false,
                        }]),
                );
            }
            // Where a pane dragged by its grip would land: outlined in the accent color.
            let drop_target =
                self.pane_drag.as_ref().is_some_and(|(_, target)| target.as_deref() == Some(tab_id.as_str()));
            area = area.child(
                div()
                    .id(pane_id.clone())
                    .accessibility_id(pane_id)
                    .when(tab_id == EMPTY_ANCHOR && self.vacant_split.is_some(), |pane| {
                        let entity = cx.entity().downgrade();
                        pane.role(Role::Button)
                            .accessibility_id("browser.split.empty")
                            .aria_label(crate::ui::settings::strings::t("browser.command_bar.placeholder"))
                            .on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| {
                                entity
                                    .update(cx, |this, cx| {
                                        if let Some(vacant) = &this.vacant_split {
                                            this.add_split_at(vacant.insertion, vacant.orientation, window, cx);
                                        }
                                    })
                                    .ok();
                            })
                    })
                    .absolute()
                    .left(px(frame.origin.x))
                    .top(px(frame.origin.y))
                    .w(px(frame.size.width))
                    .h(px(frame.size.height))
                    .rounded(theme::CONTENT_RADIUS)
                    .bg(theme.content_background)
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.25),
                        offset: point(px(0.), px(-1.)),
                        blur_radius: px(3.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(bar)
                    .children(page.map(|page| {
                        let beside = beside.unwrap_or_else(|| {
                            gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(page_width, page_height))
                        });
                        div()
                            .absolute()
                            .left(beside.origin.x)
                            .top(px(bar_height) + beside.origin.y)
                            .w(beside.size.width)
                            .h(beside.size.height)
                            .child(page)
                    }))
                    // The focused pane's ring, over its page's edge; the empty pane has no grip.
                    .when(is_focused && show_ring, |pane| {
                        pane.child(
                            div()
                                .absolute()
                                .size_full()
                                .rounded(theme::CONTENT_RADIUS)
                                .border(px(FOCUS_RING))
                                .border_color(theme.split_focused_pane_border),
                        )
                        .child(ring_over_page())
                    })
                    // The grip remains available when the focus ring is off.
                    .when(
                        is_focused
                            && !placeholder
                            && frames.len() > 1
                            && !group.tab_ids.iter().any(|id| id == EMPTY_ANCHOR),
                        |pane| {
                            let grip_tab = focus_tab.clone();
                            let dragging = self.pane_drag.is_some();
                            pane.child(
                                div()
                                    .id(SharedString::from(format!("browser.split.pane-bar.grip.{grip_tab}")))
                                    .role(Role::Splitter)
                                    .accessibility_id(format!("browser.split.pane-bar.grip.{grip_tab}"))
                                    .aria_label(crate::ui::settings::strings::t("browser.split.move_pane"))
                                    .absolute()
                                    .left(px(((frame.size.width - 56.) / 2.).round()))
                                    .top(px(0.))
                                    .w(px(56.))
                                    .h(px(if bar_height == super::developer_toolbar::HEIGHT { 6. } else { 8. }))
                                    .cursor(if dragging {
                                        gpui::CursorStyle::ClosedHand
                                    } else {
                                        gpui::CursorStyle::OpenHand
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(div().w(px(24.)).h(px(2.)).rounded(px(1.)).bg(if dragging {
                                        theme.primary_text
                                    } else {
                                        theme.secondary_text
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            this.pane_drag = Some((grip_tab.clone(), None));
                                            cx.stop_propagation();
                                            cx.notify();
                                        }),
                                    ),
                            )
                        },
                    )
                    .when(drop_target, |pane| {
                        let accent: gpui::Rgba = theme::accent_color().into();
                        pane.child(
                            div()
                                .absolute()
                                .size_full()
                                .rounded(theme::CONTENT_RADIUS)
                                .bg(gpui::Rgba { a: 0.12, ..accent })
                                .border(px(FOCUS_RING))
                                .border_color(accent),
                        )
                        .child(ring_over_page())
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            if focus_tab == EMPTY_ANCHOR
                                && let Some(vacant) = &this.vacant_split
                            {
                                window.prevent_default();
                                this.add_split_at(vacant.insertion, vacant.orientation, window, cx);
                            } else if !is_placeholder(&focus_tab)
                                && this.session.shown_tab().is_none_or(|tab| tab.id() != focus_tab)
                            {
                                window.prevent_default();
                                this.focus_split_pane(&focus_tab, window, cx);
                            }
                        }),
                    ),
            );
            // The divider after this pane: its whole gap takes the drag.
            if index + 1 < frames.len() {
                area = area.child(self.render_divider_between(group, index, frame, &frames[index + 1], vertical, cx));
            }
        }
        area.into_any_element()
    }

    fn render_divider_between(
        &mut self,
        group: &CoreTabSplitGroup,
        index: usize,
        first: &Bounds<f32>,
        second: &Bounds<f32>,
        vertical: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (x, y, w, h) = if vertical {
            let top = first.origin.y + first.size.height;
            (first.origin.x, top, first.size.width, second.origin.y - top)
        } else {
            let left = first.origin.x + first.size.width;
            (left, first.origin.y, second.origin.x - left, first.size.height)
        };
        let group_id = group.id.clone();
        let even_group = group.id.clone();
        let count = group.tab_ids.len();
        let fractions = group.fractions.clone();
        let weights = weights(group.fractions.as_deref(), count);
        // How far across the split it stands.
        let before = weights.iter().take(index + 1).sum::<f64>() / weights.iter().sum::<f64>();
        div()
            .id(SharedString::from(format!("browser.split.divider.{index}")))
            .role(Role::Splitter)
            .accessibility_id(format!("browser.split.divider.{index}"))
            .aria_value(format!("{:.0}%", before * 100.))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .when(vertical, |divider| divider.cursor_row_resize())
            .when(!vertical, |divider| divider.cursor_col_resize())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        if let Some(even) = evening_divider(index, count, fractions.as_deref())
                            && this.session.set_split_fractions(&even_group, even)
                        {
                            this.schedule_save(cx);
                        }
                    } else {
                        this.split_divider = Some((group_id.clone(), index));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The pointer moved with a pane's grip held: the pane it would land on lights up; let go, it moves there,
    /// the pane under the pointer along the split's axis, or the first or last past either end.
    pub(super) fn drag_split_pane(&mut self, position: gpui::Point<Pixels>, released: bool, cx: &mut Context<Self>) {
        let Some((dragged, _)) = self.pane_drag.clone() else { return };
        let Some(group) = self.live_split() else {
            self.pane_drag = None;
            return;
        };
        let Some(area) = self.split_area else { return };
        let vertical = group.orientation == CoreTabSplitOrientation::Vertical;
        let gap = f32::from(theme::CONTENT_EDGE_INSET);
        let frames = pane_frames(
            f32::from(area.size.width),
            f32::from(area.size.height),
            gap,
            group.tab_ids.len(),
            vertical,
            group.fractions.as_deref(),
        );
        let along =
            if vertical { f32::from(position.y - area.origin.y) } else { f32::from(position.x - area.origin.x) };
        // The nearest pane center wins, so the gaps between panes split evenly.
        let index = frames
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let center = |frame: &Bounds<f32>| {
                    if vertical {
                        frame.origin.y + frame.size.height / 2.
                    } else {
                        frame.origin.x + frame.size.width / 2.
                    }
                };
                (center(a) - along).abs().total_cmp(&(center(b) - along).abs())
            })
            .map(|(index, _)| index);
        let target = index.and_then(|index| group.tab_ids.get(index).cloned()).filter(|target| *target != dragged);
        if released {
            self.pane_drag = None;
            // The place among every pane, unshown ones included.
            let index = target
                .as_ref()
                .and_then(|target| self.session.split_panes(&dragged).iter().position(|id| id == target));
            if let Some(index) = index
                && self.session.move_split_pane(&dragged, index)
            {
                self.schedule_save(cx);
            }
        } else {
            self.pane_drag = Some((dragged, target));
        }
        cx.notify();
    }

    /// The pointer moved with a divider held: the two panes beside it take the room on either side of it.
    pub(super) fn drag_split_divider(&mut self, position: gpui::Point<Pixels>, released: bool, cx: &mut Context<Self>) {
        let Some((group_id, index)) = self.split_divider.clone() else { return };
        if released {
            self.split_divider = None;
            self.schedule_save(cx);
            return;
        }
        // Sizes belong to every pane: with some unshown, the dividers stay.
        let Some(group) = self.live_split().filter(|group| {
            group.id == group_id && self.shown_split().is_some_and(|all| all.tab_ids.len() == group.tab_ids.len())
        }) else {
            return;
        };
        let Some(area) = self.split_area else { return };
        let vertical = group.orientation == CoreTabSplitOrientation::Vertical;
        let gap = f32::from(theme::CONTENT_EDGE_INSET);
        let (along, length) = if vertical {
            (f32::from(position.y - area.origin.y), f32::from(area.size.height))
        } else {
            (f32::from(position.x - area.origin.x), f32::from(area.size.width))
        };
        if let Some(fractions) =
            moving_divider(index, along, length, gap, group.tab_ids.len(), group.fractions.as_deref())
            && self.session.set_split_fractions(&group_id, fractions)
        {
            cx.notify();
        }
    }

    /// A pane's bar: back and forward, reload on the focused pane, the site in the middle, which copies the link,
    /// and close at the end.
    fn render_pane_bar(
        &mut self,
        tab_id: &str,
        focused: bool,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self.session.tab(tab_id).cloned() else { return div().into_any_element() };
        let style = ButtonStyle::current_url(theme);
        let button = |name: &'static str, symbol_name: &'static str, label: &'static str, enabled: bool| {
            (format!("browser.split.pane-bar.{name}.{tab_id}"), symbol_name, label, enabled)
        };
        let buttons = [
            button("back", "chevron.left", ts("browser.context.back"), tab.can_go_back),
            button("forward", "chevron.right", ts("browser.context.forward"), tab.can_go_forward),
        ];
        let y = px(((PANE_BAR - 28.) / 2.).round());
        let mut bar = div()
            .id(SharedString::from(format!("browser.split.pane-bar.{tab_id}")))
            .role(Role::Toolbar)
            .accessibility_id(format!("browser.split.pane-bar.{tab_id}"))
            .aria_label(tab.display_title())
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .w(width)
            .h(px(PANE_BAR));
        let mut x = px(4.);
        let navigation_end = x + px(28.) * if focused { 3. } else { 2. };
        let trailing = width - px(36.);
        let show_navigation = navigation_end + px(4. + 50.) <= trailing;
        for (id, symbol_name, label, enabled) in buttons.into_iter().filter(|_| show_navigation) {
            let action = if symbol_name == "chevron.left" { PageCommand::Back } else { PageCommand::Forward };
            let pane = tab_id.to_owned();
            bar = bar.child(
                chrome_button(id.clone(), symbol_name, style, PressEffect::None, enabled, theme, window, cx)
                    .role(Role::Button)
                    .accessibility_id(id)
                    .aria_label(label)
                    .absolute()
                    .left(x)
                    .top(y)
                    .on_click(cx.listener(move |this, _, _, _| this.pane_command(&pane, action))),
            );
            x += px(28.);
        }
        if focused && show_navigation {
            let pane = tab_id.to_owned();
            let loading = tab.loading;
            let id = format!("browser.split.pane-bar.reload.{tab_id}");
            bar = bar.child(
                chrome_button(
                    id.clone(),
                    if loading { "xmark" } else { "arrow.clockwise" },
                    style,
                    PressEffect::None,
                    true,
                    theme,
                    window,
                    cx,
                )
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(if loading { ts("browser.navigation.stop_loading") } else { ts("browser.context.reload") })
                .absolute()
                .left(x)
                .top(y)
                .on_click(cx.listener(move |this, _, _, _| {
                    this.pane_command(&pane, if loading { PageCommand::Stop } else { PageCommand::Reload })
                })),
            );
        }
        let close_id = format!("browser.split.pane-bar.close.{tab_id}");
        let close_tab = tab_id.to_owned();
        bar = bar.child(
            chrome_button(close_id.clone(), "xmark", style, PressEffect::None, true, theme, window, cx)
                .role(Role::Button)
                .accessibility_id(close_id)
                .aria_label(crate::ui::settings::strings::t("browser.split.close_pane"))
                .absolute()
                .right(px(4.))
                .top(y)
                .on_click(cx.listener(move |this, _, window, cx| this.close_tab_asking(&close_tab, window, cx))),
        );
        // The site in the middle, between the buttons on either side.
        let leading = if show_navigation { navigation_end + px(4.) } else { x };
        // Keep a wide pane's host centered on the pane. Narrow ones use the full gap between buttons.
        let centered = leading >= px(36.) && width - leading * 2. >= px(50.);
        let available = if centered { width - leading * 2. } else { trailing - leading };
        if available < px(18.) {
            return bar.into_any_element();
        }
        let link = symbol("link", 11., Weight::Semibold);
        let copy_url = tab.url().to_owned();
        let host_id = format!("browser.split.pane-bar.copy-url.{tab_id}");
        bar.child(
            div().absolute().left(leading).w(available).top(y).h(px(28.)).flex().justify_center().child(
                div()
                    .id(SharedString::from(host_id.clone()))
                    .role(Role::Button)
                    .accessibility_id(host_id)
                    .aria_label(crate::ui::settings::strings::t("browser.library.capture.copy_url"))
                    .max_w(available)
                    .overflow_hidden()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().w(px(14.)).flex().justify_center().child(
                        svg().path(link.path).w(link.size.width).h(link.size.height).text_color(theme.secondary_text),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if focused { theme.primary_text } else { theme.secondary_text })
                            .truncate()
                            .child(bar_host(tab.url())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.copy_tab_link(&copy_url, None, cx);
                    })),
            ),
        )
        .into_any_element()
    }

    fn pane_command(&self, tab_id: &str, command: PageCommand) {
        if let Some(live) = self.pages.get(tab_id) {
            self.engine.command(live.page, command);
        }
    }

    /// A pane takes the window's focus: it is the tab the window shows and acts on.
    pub(super) fn focus_split_pane(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab(tab_id, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_pages_round_only_the_bottom_corners_away_from_tools() {
        let page = |x, w, h| Some(Bounds::new(point(px(x), px(0.)), size(px(w), px(h))));
        let radius = theme::CONTENT_RADIUS;
        for (beside, left, right) in [
            (None, radius, radius),
            (page(80., 220., 200.), px(0.), radius),
            (page(0., 220., 200.), radius, px(0.)),
            (page(0., 300., 100.), px(0.), px(0.)),
        ] {
            let corners = pane_page_corners(beside, px(300.), px(200.));
            assert_eq!((corners.top_left, corners.top_right), (px(0.), px(0.)));
            assert_eq!((corners.bottom_left, corners.bottom_right), (left, right));
        }
    }

    #[test]
    fn directional_prompt_in_an_empty_space_has_two_distinct_placeholders() {
        use CoreTabSplitOrientation::*;
        use SplitInsertion::*;
        for orientation in [Horizontal, Vertical] {
            assert!(preview_split(None, None, End, orientation, PLACEHOLDER).is_none());
            for (direction, ids) in [(Before, [PLACEHOLDER, EMPTY_ANCHOR]), (After, [EMPTY_ANCHOR, PLACEHOLDER])] {
                let preview = preview_split(None, None, direction, orientation, PLACEHOLDER).unwrap();
                assert_eq!(preview.orientation, orientation);
                assert_eq!(preview.tab_ids, ids);
                assert!(preview.tab_ids.iter().all(|id| is_placeholder(id)));
                let other = split_prompt(0, 0, direction, true).unwrap().other_pane.unwrap();
                let idle = preview_split(None, Some("page"), other, orientation, EMPTY_ANCHOR).unwrap();
                let picking = preview_split(None, Some("page"), other, orientation, PLACEHOLDER).unwrap();
                let first = ids.iter().position(|id| *id == PLACEHOLDER).unwrap();
                assert_eq!(idle.tab_ids[first], "page");
                assert_eq!(idle.tab_ids[1 - first], EMPTY_ANCHOR);
                assert_eq!(picking.tab_ids[first], "page");
                assert_eq!(picking.tab_ids[1 - first], PLACEHOLDER);
            }
        }
    }

    #[test]
    fn a_page_takes_a_dropped_tab_on_the_edge_it_is_near() {
        use super::{PageDropEdge, page_drop_edge};
        let pane = gpui::Bounds::new(gpui::point(0., 0.), gpui::size(900., 600.));
        assert_eq!(page_drop_edge(gpui::point(30., 300.), pane), Some(PageDropEdge::Leading));
        assert_eq!(page_drop_edge(gpui::point(880., 300.), pane), Some(PageDropEdge::Trailing));
        assert_eq!(page_drop_edge(gpui::point(450., 20.), pane), Some(PageDropEdge::Top));
        assert_eq!(page_drop_edge(gpui::point(450., 590.), pane), Some(PageDropEdge::Bottom));
        // The middle, past 80 pt from the sides and 50 pt from the top and bottom, is no edge.
        assert_eq!(page_drop_edge(gpui::point(450., 300.), pane), None);
        assert_eq!(page_drop_edge(gpui::point(90., 300.), pane), None);
    }

    #[test]
    fn panes_share_the_room_and_dividers_keep_their_rules() {
        let frames = pane_frames(1000., 600., 10., 2, false, None);
        assert_eq!(frames[0].origin.x, 0.);
        assert_eq!(frames[0].size.width, 495.);
        assert_eq!(frames[1].origin.x, 505.);
        assert_eq!(frames[1].size.width, 495.);
        // Near the middle the divider snaps to equal panes; far off, a pane keeps at least 220 pt.
        let snapped = moving_divider(0, 505., 1000., 10., 2, None).unwrap();
        assert!((snapped[0] - 0.5).abs() < 1e-9);
        let squeezed = moving_divider(0, 10., 1000., 10., 2, None).unwrap();
        assert!((squeezed[0] * 990. - 220.).abs() < 1e-6, "{squeezed:?}");
        let even = evening_divider(0, 2, Some(&[0.3, 0.7])).unwrap();
        assert_eq!(even, vec![0.5, 0.5]);
        assert_eq!(bar_host("http://[::1]:47731/A.html"), "::1");
        assert_eq!(bar_host("https://www.example.com/a"), "example.com");
        assert_eq!(bar_host("http://openarc-parity.localhost:47731/x"), "openarc-parity.localhost");
    }
}
