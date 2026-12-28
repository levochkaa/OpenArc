//! The mouse beyond its main buttons, over the window's own views: the side buttons (Back, Forward) go through the
//! page's history outside the page, which takes them itself; a mouse's sideways scrolling over the sidebar (a tilted
//! wheel, or Shift with the wheel) goes through the Spaces as a trackpad's sideways swipe does; and a Space's icon
//! dragged sideways in the dock moves the Space, as the Mac app's `BrowserSpaceDockNSView` does.

use std::time::Duration;

use gpui::{Bounds, Context, Pixels, ScrollDelta, ScrollEvent, Window, px};

use super::BrowserWindow;
use crate::clock::Instant;
use crate::engine::PageCommand;

/// How far a held icon moves sideways before it is dragged rather than pressed.
const DRAG_THRESHOLD: f32 = 4.;
/// The wheel's turn that moves one Space: a notch of a mouse's wheel (Windows reports three lines a notch, X11 one).
const WHEEL_STEP_LINES: f32 = 1.;
/// After a switch the wheel rests this long, so one flick moves one Space and a turn of the wheel a few.
const WHEEL_REST: Duration = Duration::from_millis(120);
/// A pause this long starts the wheel's turn afresh.
const WHEEL_RESET: Duration = Duration::from_millis(400);

/// A Space's icon held in the dock: its Space, its place, where the press began and where the pointer is.
#[derive(Clone, Debug)]
pub(super) struct SpaceDrag {
    pub id: String,
    pub index: usize,
    start_x: Pixels,
    pub x: Pixels,
    /// Whether it moved far enough to be dragged.
    pub dragging: bool,
}

/// A mouse's sideways scrolling over the sidebar since it last moved a Space.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SidebarWheel {
    turned: f32,
    last_event: Option<Instant>,
    last_switch: Option<Instant>,
}

impl SidebarWheel {
    /// None leaves the event for the list or trackpad. Some(0) consumes a partial notch or a flick's tail.
    fn turn(&mut self, event: &ScrollEvent, dock: bool, now: Instant) -> Option<i64> {
        let ScrollDelta::Lines(lines) = event.delta else { return None };
        let keys = event.modifiers;
        if keys.control || keys.alt || keys.platform {
            return None;
        }
        let distance = super::space_wheel::axis(lines.x, lines.y, keys.shift, dock)?;
        if self.last_event.is_none_or(|last| now.duration_since(last) > WHEEL_RESET) {
            self.turned = 0.;
        }
        self.last_event = Some(now);
        if self.last_switch.is_some_and(|last| now.duration_since(last) < WHEEL_REST) {
            return Some(0);
        }
        self.turned += distance;
        if self.turned.abs() < WHEEL_STEP_LINES {
            return Some(0);
        }
        let direction = if self.turned < 0. { 1 } else { -1 };
        self.turned = 0.;
        self.last_switch = Some(now);
        Some(direction)
    }
}

/// Short rows are centered. A longer row starts at the viewport's left, then scrolls.
fn dock_inset(width: Pixels, item: Pixels, count: usize) -> Pixels {
    ((width - item * count as f32) / 2.).max(px(0.))
}

/// The slot a held icon's center is over among `count` icons `item` wide, centered in a dock `width` wide, for its
/// center `x` from the dock's left edge.
pub(super) fn target_slot(x: Pixels, width: Pixels, item: Pixels, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let origin = dock_inset(width, item, count);
    let slot = ((x - origin) / item).floor();
    (slot.max(0.) as usize).min(count - 1)
}

/// The icons' order while one is held: the others make room at its target slot.
pub(super) fn display_order(count: usize, held: Option<(usize, usize)>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    if let Some((index, target)) = held
        && index < count
    {
        order.remove(index);
        order.insert(target.min(count - 1), index);
    }
    order
}

/// The width of an icon's slot in a dock `width` wide: icons that almost fit stand closer instead of scrolling.
pub(super) fn dock_item_width(width: Pixels, count: usize) -> Pixels {
    let (full, least) = (crate::ui::theme::SIDEBAR_DOCK_ITEM_WIDTH, crate::ui::theme::SIDEBAR_DOCK_ITEM_MIN_WIDTH);
    let share = width / count.max(1) as f32;
    if share < least { full } else { share.min(full) }
}

impl BrowserWindow {
    /// A side button let go over the window's own views: the page's history, as in other browsers; over the page the
    /// engine takes it itself.
    pub(super) fn navigation_button(
        &mut self,
        forward: bool,
        position: gpui::Point<Pixels>,
        page_frame: Bounds<Pixels>,
    ) {
        if !page_frame.contains(&position) {
            self.page_command(if forward { PageCommand::Forward } else { PageCommand::Back });
        }
    }

    fn can_switch_space_with_mouse(&self, cx: &Context<Self>) -> bool {
        !self.is_spaceless()
            && self.session.spaces.len() > 1
            && self.space_draft.is_none()
            && !self.resizing_sidebar
            && self.library.section.is_none()
            && !self.space_drag.as_ref().is_some_and(|drag| drag.dragging)
            && !cx.has_active_drag()
    }

    pub(super) fn mouse_space(&mut self, offset: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_switch_space_with_mouse(cx) {
            let previous = self.session.selected_space().id.clone();
            self.session.select_space_offset(offset);
            self.space_selected(previous, window, cx);
            cx.stop_propagation();
        }
    }

    /// One capture listener owns the whole sidebar, including the dock.
    pub(super) fn sidebar_scrolled(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_switch_space_with_mouse(cx) {
            return false;
        }
        let dock = cfg!(any(target_os = "windows", target_os = "linux"))
            && self.dock_scroll.bounds().contains(&event.position);
        let Some(offset) = self.sidebar_wheel.turn(event, dock, Instant::now()) else { return false };
        if offset != 0 {
            self.mouse_space(offset, window, cx);
        }
        true
    }

    /// The left button went down on the icon of the Space at `index`.
    pub(super) fn press_space_icon(&mut self, id: &str, index: usize, x: Pixels) {
        self.space_drag = Some(SpaceDrag { id: id.to_owned(), index, start_x: x, x, dragging: false });
    }

    /// The pointer moved while an icon is held: past the threshold it drags the icon, and the others make room.
    pub(super) fn space_icon_moved(&mut self, x: Pixels, held: bool, count: usize, cx: &mut Context<Self>) {
        if !held {
            // The button came up somewhere the release never reached the dock.
            if self.space_drag.take().is_some_and(|drag| drag.dragging) {
                cx.notify();
            }
            return;
        }
        let Some(drag) = self.space_drag.as_mut() else { return };
        if !drag.dragging {
            if count < 2 || (x - drag.start_x).abs() <= px(DRAG_THRESHOLD) {
                return;
            }
            drag.dragging = true;
        }
        drag.x = x;
        cx.notify();
    }

    /// The button came up: a dragged icon moves its Space to the slot it is over. Returns whether it was dragged, so
    /// the press selects no Space.
    pub(super) fn release_space_icon(&mut self, count: usize, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.space_drag.take() else { return false };
        if !drag.dragging {
            return false;
        }
        if let Some(target) = self.held_space_target(count, &drag)
            && target != drag.index
            && self.session.move_space(&drag.id, target)
        {
            self.schedule_save(cx);
        }
        // The release that ended the drag selects nothing.
        self.space_drag_released = true;
        cx.notify();
        true
    }

    /// The held icon's target slot among `count` icons.
    pub(super) fn held_space_target(&self, count: usize, drag: &SpaceDrag) -> Option<usize> {
        let dock = self.dock_scroll.bounds();
        let x = drag.x - dock.origin.x - self.dock_scroll.offset().x;
        (dock.size.width > px(0.))
            .then(|| target_slot(x, dock.size.width, dock_item_width(dock.size.width, count), count))
    }

    /// The held icon's left edge in the dock, under the pointer and within the icons' row.
    pub(super) fn held_space_left(&self, count: usize) -> Option<Pixels> {
        let drag = self.space_drag.as_ref().filter(|drag| drag.dragging)?;
        let dock = self.dock_scroll.bounds();
        let item = dock_item_width(dock.size.width, count);
        let origin = dock_inset(dock.size.width, item, count);
        let left = drag.x - dock.origin.x - self.dock_scroll.offset().x - item / 2.;
        Some(left.max(origin).min(origin + item * (count.max(1) - 1) as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_icon_takes_the_slot_under_its_center() {
        // Four icons 30 wide in a dock 200 wide start at 40.
        assert_eq!(target_slot(px(10.), px(200.), px(30.), 4), 0);
        assert_eq!(target_slot(px(75.), px(200.), px(30.), 4), 1);
        assert_eq!(target_slot(px(159.), px(200.), px(30.), 4), 3);
        assert_eq!(target_slot(px(400.), px(200.), px(30.), 4), 3);
        assert_eq!(display_order(4, Some((0, 2))), vec![1, 2, 0, 3]);
        assert_eq!(display_order(4, Some((3, 0))), vec![3, 0, 1, 2]);
        assert_eq!(display_order(3, None), vec![0, 1, 2]);
    }

    #[test]
    fn icons_that_almost_fit_stand_closer() {
        assert_eq!(dock_item_width(px(148.), 3), px(34.));
        assert_eq!(dock_item_width(px(90.), 3), px(30.));
        // Too many for that scroll at their full width.
        assert_eq!(dock_item_width(px(90.), 4), px(34.));
    }

    #[test]
    fn wide_docks_use_scrolled_content_coordinates() {
        let width = px(144.);
        let item = px(34.);
        assert_eq!(dock_inset(width, item, 4), px(4.));
        for count in [6, 24] {
            assert_eq!(dock_inset(width, item, count), px(0.));
            assert_eq!(target_slot(px(17.), width, item, count), 0);
            let offset = width - item * count as f32;
            assert_eq!(target_slot(width - px(17.) - offset, width, item, count), count - 1);
            assert_eq!(target_slot(width - px(51.) - offset, width, item, count), count - 2);
        }
    }

    #[test]
    fn a_sideways_wheel_notch_moves_one_space() {
        let start = Instant::now();
        let mut wheel = SidebarWheel::default();
        let mut event = ScrollEvent { delta: ScrollDelta::Lines(gpui::point(-3., 0.)), ..Default::default() };
        assert_eq!(wheel.turn(&event, false, start), Some(1));
        assert_eq!(wheel.turn(&event, true, start + Duration::from_millis(50)), Some(0));
        event.delta = ScrollDelta::Lines(gpui::point(3., 0.));
        assert_eq!(wheel.turn(&event, false, start + Duration::from_millis(300)), Some(-1));
    }

    #[test]
    fn the_sidebar_leaves_modified_wheels_and_trackpad_swipes_alone() {
        let now = Instant::now();
        let mut wheel = SidebarWheel::default();
        let mut event = ScrollEvent { delta: ScrollDelta::Lines(gpui::point(0., -3.)), ..Default::default() };
        assert_eq!(wheel.turn(&event, false, now), None);
        event.modifiers.control = true;
        assert_eq!(wheel.turn(&event, true, now), None);
        event.modifiers.control = false;
        event.modifiers.shift = true;
        assert_eq!(wheel.turn(&event, false, now), Some(1));
        event.delta = ScrollDelta::Pixels(gpui::point(px(-80.), px(0.)));
        assert_eq!(wheel.turn(&event, true, now), None);
    }
}
