//! What a tab dragged in the sidebar does besides landing at the line, as the Mac app's `BrowserSidebarDragState`
//! and `BrowserNativeSidebarNSView` do it: near the list's top or bottom edge the list scrolls, up to 480 pt a second
//! deeper into the edge's 32 pt; resting in the sidebar's side margin beside the rows switches to the Space on that
//! side after 0.5 s, and on every 0.9 s while it stays; resting 0.5 s on the middle half of another tab's row offers
//! a Split View with it, the row showing the half the tab will take; and Option held at the drop copies the tab there
//! instead of moving it. Files dragged in from other apps find the same line and open as background tabs there,
//! pinned in a pinned section or folder, as the Mac app's sidebar takes links (`BrowserSidebarLinkDrop`).

use std::time::Duration;

use gpui::{Bounds, Context, Pixels, Point, ScrollHandle, Task, Window, div, prelude::*, px};
use openarc_core::sidebar::{CoreSidebarItem, CoreSidebarSection};

use super::{
    BrowserWindow,
    sidebar_drop::{self, DropProposal},
};
use crate::{
    session::SplitInsertion,
    ui::theme::{self, Theme},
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
    /// A drag moved over or beside the selected Space's list (`list`, scrolled by `scroll`): scrolls it near its
    /// edges, waits on a side margin and on the middle of a row. Returns whether a split is offered, which takes the
    /// place of the line.
    pub(super) fn sidebar_drag_moved(
        &mut self,
        dragged: &str,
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
        // The middle of another tab's row offers a split after a rest.
        let candidate = list.contains(&position).then(|| {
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
        self.drag_extras = SidebarDragExtras::default();
    }

    /// A tab let go over the list: into the split it offered, a copy of it at the line with Option held, or itself
    /// at the line. Returns whether it handled the drop.
    pub(super) fn drop_with_extras(
        &mut self,
        dragged: &str,
        proposal: Option<DropProposal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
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
        let Some(copy) = self.session.duplicate_tab(dragged) else { return true };
        self.session.drop_tab_into(&copy, proposal.container, proposal.before);
        // The copy of the tab on screen takes its place on screen; any other copy leaves the shown tab shown.
        match shown {
            Some(shown) if shown == dragged => self.session.select_tab(&copy),
            Some(shown) => self.session.select_tab(&shown),
            None => {}
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
        true
    }

    /// Where files dragged `y` down the selected Space's list would open: the line a tab would take, but for the
    /// Favorites, which take none.
    pub(super) fn link_drop_proposal(&self, y: f32) -> Option<DropProposal> {
        let slots = sidebar_drop::slots(
            &self.drop_rows,
            f32::from(theme::SIDEBAR_LIST_SPACING),
            |container| self.session.sidebar_items(container.clone()),
            |folder| self.session.folder_and_descendants(folder),
        );
        sidebar_drop::proposal(&slots, &self.drop_rows, y, self.sidebar_drop.as_ref())
            .filter(|proposal| proposal.container.section != CoreSidebarSection::App)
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
                .h(theme::ROW_HEIGHT)
                .child(
                    div().absolute().left(px(0.)).w(half).h_full().rounded(theme::ROW_RADIUS).bg(fill(split.leading)),
                )
                .child(
                    div()
                        .absolute()
                        .left(half + gap)
                        .w(half)
                        .h_full()
                        .rounded(theme::ROW_RADIUS)
                        .bg(fill(!split.leading)),
                )
                .into_any_element(),
        )
    }
}

/// A dropped file's address, `file://` and percent-encoded where it must be.
fn file_url(path: &std::path::Path) -> Option<String> {
    let text = path.to_str()?;
    if !text.starts_with('/') {
        return None;
    }
    let mut url = String::from("file://");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(url)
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
        assert_eq!(file_url(std::path::Path::new("/tmp/a b/é.html")).as_deref(), Some("file:///tmp/a%20b/%C3%A9.html"));
        assert_eq!(file_url(std::path::Path::new("relative")), None);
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
