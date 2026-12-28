//! How wide the sidebar is: with titles, from `SIDEBAR_MIN_WIDTH` to `SIDEBAR_MAX_WIDTH`, or the rail, which shows
//! only icons (`SIDEBAR_RAIL_WIDTH`). Dragging the edge past the least width turns the sidebar into the rail, farther
//! still hides it; View ▸ Show Only Icons in Sidebar switches between the two. The choice outlives the launch.
//!
//! The rail opens while the pointer rests in it, and while a row is renamed: over the page, which stays where it is.
//! Its buttons, Favorites, icons and dock keep their places, and the titles come out beside them. Setting up a new
//! Space turns it into the sidebar with titles while that lasts.
//!
//! Hidden, the sidebar floats out over the page as it was left, the rail as icons. There the pointer does not open it.

use std::time::Duration;

use gpui::{Context, Pixels, SharedString, Task, Window, px};

use super::BrowserWindow;
use crate::ui::{
    motion::{Animated, Curve},
    settings::prefs,
    theme,
    tooltip::{self, Placement, TooltipContent, TooltipTarget},
};

gpui::actions!(
    openarc,
    [
        /// View ▸ Show Only Icons in Sidebar, or Show Titles in Sidebar.
        ToggleSidebarRail
    ]
);

/// How long the pointer rests in the rail before it opens: a pointer on its way elsewhere passes, and a tooltip has not
/// come yet.
const OPEN_DELAY: Duration = Duration::from_millis(250);
/// How long the pointer may stray from the opened rail.
const CLOSE_DELAY: Duration = Duration::from_millis(150);

/// What the person chose: the width with titles, kept while the rail shows, and whether the rail shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarSize {
    pub full: Pixels,
    pub rail: bool,
}

/// Where a drag of the edge takes the sidebar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum EdgeDrag {
    Hide,
    Rail,
    Full(Pixels),
}

impl EdgeDrag {
    /// The edge dragged to `x` from the sidebar's window edge. The floating sidebar is hidden already.
    pub(super) fn at(x: Pixels, floating: bool) -> Self {
        if x < theme::SIDEBAR_COLLAPSE_DRAG_WIDTH && !floating {
            Self::Hide
        } else if x < (theme::SIDEBAR_RAIL_WIDTH + theme::SIDEBAR_MIN_WIDTH) / 2. {
            Self::Rail
        } else {
            Self::Full(x.clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH))
        }
    }
}

impl Default for SidebarSize {
    fn default() -> Self {
        Self { full: theme::SIDEBAR_WIDTH, rail: false }
    }
}

impl SidebarSize {
    fn stored(width: Option<&str>, rail: bool) -> Self {
        let full = width
            .and_then(|width| width.parse::<f32>().ok())
            .filter(|width| width.is_finite())
            .map_or(theme::SIDEBAR_WIDTH, |width| px(width).clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH));
        Self { full, rail }
    }

    pub(super) fn load() -> Self {
        Self::stored(
            prefs::text(prefs::key::SIDEBAR_WIDTH).as_deref(),
            prefs::flag(prefs::key::SIDEBAR_ICONS_ONLY, false),
        )
    }

    fn save(self) {
        prefs::set_text(prefs::key::SIDEBAR_WIDTH, Some(&f32::from(self.full).round().to_string()));
        prefs::set_flag(prefs::key::SIDEBAR_ICONS_ONLY, self.rail);
    }
}

pub(super) struct SidebarSizing {
    pub(super) size: SidebarSize,
    /// The size a drag of the edge began at. A drag that ends up hiding the sidebar gives it back.
    before_drag: Option<SidebarSize>,
    /// The size to take once the sidebar has slid away, so it does not change on the way.
    after_hiding: Option<SidebarSize>,
    /// The room the page leaves the sidebar.
    width: Animated,
    drawn_rail: bool,
    /// How far the rail is open, 0 to 1.
    opening: Animated,
    hover: RailHover,
    /// This frame's widths: what the page leaves the sidebar, and what it covers.
    room: Pixels,
    covered: Pixels,
}

/// The pointer's part in opening the rail.
#[derive(Default)]
struct RailHover {
    open: bool,
    /// The pointer left the open rail for good: it closes once nothing holds it open.
    left: bool,
    /// The sidebar turned into the rail under the pointer, which has to leave it once before it opens.
    blocked: bool,
    task: Option<Task<()>>,
}

/// The open rail's width: the page gives nothing for it, so its titles have at least the usual room.
fn open_rail_width(full: Pixels) -> Pixels {
    full.max(theme::SIDEBAR_WIDTH)
}

/// How much of the sidebar shows while the rail is open by `opening`: from its own width to all of it, or the `room`
/// the page leaves, if that is more.
fn covered_width(opening: f32, room: Pixels, full: Pixels) -> Pixels {
    if opening <= 0. {
        return room;
    }
    let rail = theme::SIDEBAR_RAIL_WIDTH;
    (rail + (open_rail_width(full) - rail) * opening.min(1.)).max(room)
}

impl SidebarSizing {
    pub(super) fn new(size: SidebarSize) -> Self {
        let width = if size.rail { theme::SIDEBAR_RAIL_WIDTH } else { size.full };
        Self {
            size,
            before_drag: None,
            after_hiding: None,
            width: Animated::new(f32::from(width)),
            drawn_rail: size.rail,
            opening: Animated::new(0.),
            hover: RailHover::default(),
            room: width,
            covered: width,
        }
    }

    /// The rail shows titles now: it is open, or on its way there or back.
    fn is_open(&self) -> bool {
        self.opening.target() == 1. || self.opening.value() > 0.
    }
}

/// Where the rows put what they show: beside their titles, alone in the middle of the rail, or there with their titles
/// beside them while the rail is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RowPlan {
    /// Icons alone.
    pub(super) rail: bool,
    /// The rail, with its titles or without: its rows keep their places and heights as it opens.
    pub(super) in_rail: bool,
    /// How far the icons and titles stand after their places beside a title in the sidebar with titles.
    pub(super) shift: Pixels,
    /// How much of a nested row's indent it takes, 0 to 1: none of it in the rail, whose icons share one column.
    pub(super) nesting: f32,
}

impl RowPlan {
    /// The rail, open.
    pub(super) fn open_rail(&self) -> bool {
        self.in_rail && !self.rail
    }
}

impl BrowserWindow {
    pub(super) fn row_plan(&self) -> RowPlan {
        let in_rail = self.sidebar_rail();
        let rail = self.shows_only_icons();
        let titled = if in_rail && !rail {
            0.
        } else if self.sidebar_sizing.width.is_running() {
            let (from, to) = (theme::SIDEBAR_RAIL_WIDTH, theme::SIDEBAR_MIN_WIDTH);
            ((self.sidebar_sizing.room - from) / (to - from)).clamp(0., 1.)
        } else if rail {
            0.
        } else {
            1.
        };
        let shift = (theme::SIDEBAR_RAIL_ROW_WIDTH - theme::row_leading_column()) / 2. * (1. - titled);
        let nesting = match (in_rail, rail) {
            (_, true) => 0.,
            (true, false) => self.sidebar_sizing.opening.value().clamp(0., 1.),
            (false, false) => 1.,
        };
        RowPlan { rail, in_rail, shift, nesting }
    }

    /// Where a tooltip of the rail goes: beside it, over the page.
    pub(super) fn rail_tip_placement(&self) -> Placement {
        if self.sidebar_on_right { Placement::BelowLeading } else { Placement::TrailingCapsule }
    }

    /// The tooltip of a row: in the rail the row's only title, so it comes as soon as a button's.
    pub(super) fn row_tip(&self, title: SharedString) -> (TooltipContent, TooltipTarget) {
        let content = TooltipContent::new(title);
        if self.shows_only_icons() {
            (content.placed(self.rail_tip_placement()), TooltipTarget::Button)
        } else {
            (content, TooltipTarget::Row)
        }
    }

    /// The sidebar is the rail now, open or not.
    pub(super) fn sidebar_rail(&self) -> bool {
        self.sidebar_sizing.size.rail && self.space_draft.is_none()
    }

    /// The hidden sidebar is out over the page, or on its way there or back.
    fn sidebar_floats(&self) -> bool {
        !self.sidebar_docked() && (self.hover_sidebar.target() == 1. || self.hover_sidebar.value() > 0.)
    }

    /// The sidebar shows only icons now: the rail while it is not open.
    pub(super) fn shows_only_icons(&self) -> bool {
        self.sidebar_rail() && !self.sidebar_sizing.is_open()
    }

    /// The rail is open over the page.
    pub(super) fn rail_open(&self) -> bool {
        self.sidebar_sizing.is_open()
    }

    /// What the page leaves the docked sidebar this frame.
    pub(super) fn sidebar_room(&self) -> Pixels {
        self.sidebar_sizing.room
    }

    /// What the sidebar covers this frame: as much as its room, and with the open rail more.
    pub(super) fn sidebar_covered(&self) -> Pixels {
        self.sidebar_sizing.covered
    }

    /// The width of what the rail keeps in place as it opens, or of the sidebar's rows.
    pub(super) fn sidebar_column_width(&self) -> Pixels {
        if self.sidebar_rail() {
            theme::SIDEBAR_RAIL_ROW_WIDTH
        } else {
            self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.
        }
    }

    /// Where that column starts after the rows: the rail on the right opens to the left, and the column stays at the
    /// window's edge.
    pub(super) fn sidebar_column_left(&self) -> Pixels {
        if self.sidebar_on_right && self.sidebar_rail() && self.rail_open() {
            self.sidebar_covered() - theme::SIDEBAR_RAIL_WIDTH
        } else {
            px(0.)
        }
    }

    /// The rail is to be open: docked under the pointer, or for the name of a row being changed.
    fn rail_opens(&self) -> bool {
        let docked = self.sidebar_docked();
        self.sidebar_rail()
            && (docked || self.sidebar_floats())
            && self.library.section.is_none()
            && self.sidebar_pin.is_none()
            && !self.resizing_sidebar
            && ((docked && self.sidebar_sizing.hover.open) || self.renaming.is_some())
    }

    /// ⌘S keeps the titles the open rail shows instead of hiding them.
    pub(super) fn keeps_rail_titles(&self) -> bool {
        self.sidebar_docked() && self.rail_opens() && self.sidebar_sizing.after_hiding.is_none()
    }

    /// The sidebar's button gives the rail its titles: the pointer that presses it has opened the rail, or was quicker.
    /// Where the pointer does not open it, the button hides it.
    pub(super) fn button_shows_titles(&self) -> bool {
        self.sidebar_rail() && self.sidebar_docked() && !self.sidebar_sizing.hover.blocked
    }

    /// The window's strip over the open rail, whose own part starts under it.
    pub(super) fn in_strip_over_rail(&self, at: gpui::Point<Pixels>) -> bool {
        self.rail_open()
            && self.header_in_strip()
            && !self.sidebar_on_right
            && (px(0.)..self.strip_height()).contains(&at.y)
            && (px(0.)..self.sidebar_covered()).contains(&at.x)
    }

    /// What was opened from the rail's titles stands at them: they stay with the pointer over it.
    fn holds_rail_open(&self) -> bool {
        self.site_controls.is_open()
            || self.extension_popup.is_some()
            || self.command_bar.as_ref().is_some_and(|open| open.anchor == Some(super::CommandBarAnchor::Sidebar))
    }

    /// The pointer came into the sidebar or left it, with a dragged tab or folder too.
    pub(super) fn set_sidebar_hovered(&mut self, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        self.sidebar_hovered = hovered;
        cx.notify();
        let opens = self.sidebar_rail() && self.sidebar_docked();
        let hover = &mut self.sidebar_sizing.hover;
        hover.task = None;
        hover.left = false;
        if !hovered {
            hover.blocked = false;
            if hover.open {
                hover.task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(CLOSE_DELAY).await;
                    this.update(cx, |this, cx| {
                        this.sidebar_sizing.hover.left = true;
                        cx.notify();
                    })
                    .ok();
                }));
            }
        } else if opens && !hover.open && !hover.blocked && crate::agent::shows_hover(window) {
            hover.task = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(OPEN_DELAY).await;
                    let waits = this.update(cx, |this, cx| {
                        // On the edge it waits: the pointer may be there to drag it.
                        let on_edge = this.sidebar_handle.hover_task.is_some();
                        if !on_edge && this.sidebar_rail() && !this.resizing_sidebar {
                            this.sidebar_sizing.hover.open = true;
                            tooltip::dismiss(this, cx);
                            cx.notify();
                        }
                        on_edge
                    });
                    if !matches!(waits, Ok(true)) {
                        return;
                    }
                }
            }));
        }
    }

    /// Closes the rail until the pointer comes anew: `under_pointer` tells whether it is in the sidebar now.
    fn close_rail(&mut self, under_pointer: bool) {
        self.sidebar_sizing.hover = RailHover { blocked: under_pointer, ..RailHover::default() };
    }

    /// The sidebar comes or goes. The floating one docks under the pointer as it is, and the rail then stays closed
    /// until the pointer comes anew.
    pub(super) fn close_rail_for_toggle(&mut self, floating: bool, window: &Window) {
        let x = window.mouse_position().x;
        let x = if self.sidebar_on_right { window.viewport_size().width - x } else { x };
        self.close_rail(floating && (px(0.)..self.sidebar_width).contains(&x));
    }

    /// The width the sidebar has, or is moving to.
    pub(super) fn sidebar_rest_width(&self) -> Pixels {
        if self.sidebar_rail() { theme::SIDEBAR_RAIL_WIDTH } else { self.sidebar_sizing.size.full }
    }

    /// The width a row has with its title: what a dragged row is carried as.
    pub(super) fn full_row_width(&self) -> Pixels {
        self.sidebar_sizing.size.full - theme::SIDEBAR_OUTER_PADDING * 2.
    }

    /// This frame's width: a drag moves it with the pointer, and the rail comes and goes on the sidebar's curve.
    pub(super) fn track_sidebar_width(&mut self, window: &mut Window) {
        if !self.sidebar_visible && !self.sidebar_hidden.is_running() {
            self.restore_sidebar_size();
        }
        if self.sidebar_sizing.hover.left && !self.holds_rail_open() {
            self.sidebar_sizing.hover = RailHover::default();
        }
        let rail = self.sidebar_rail();
        let opens = self.rail_opens();
        let target = f32::from(self.sidebar_rest_width());
        let docked = self.sidebar_docked();
        let shown = docked || self.sidebar_floats();
        let resizing = self.resizing_sidebar;
        let sizing = &mut self.sidebar_sizing;
        let was_open = sizing.is_open();
        if sizing.width.target() != target {
            // The open rail's edge is where the page is to end: dragged, it takes the page along at once.
            if sizing.drawn_rail != rail && shown && !(resizing && was_open) {
                sizing.width.set(target, Curve::SIDEBAR);
            } else {
                sizing.width.jump(target);
            }
        }
        sizing.drawn_rail = rail;
        if opens {
            sizing.opening.set(1., Curve::SIDEBAR);
        } else if rail && shown {
            sizing.opening.set(0., Curve::SIDEBAR);
        } else if docked && was_open && sizing.width.is_running() {
            // Turned into the sidebar with titles while open, it goes to their width while the page makes room.
            let rail = theme::SIDEBAR_RAIL_WIDTH;
            sizing.opening.set((sizing.size.full - rail) / (open_rail_width(sizing.size.full) - rail), Curve::SIDEBAR);
        } else {
            sizing.opening.jump(0.);
        }
        if sizing.width.is_running() || sizing.opening.is_running() {
            window.request_animation_frame();
        }
        sizing.room = px(sizing.width.value());
        sizing.covered = covered_width(sizing.opening.value(), sizing.room, sizing.size.full);
        // Opening uncovers the titles where they stay: they are laid out for the whole width from the first frame.
        self.sidebar_width = if sizing.is_open() { open_rail_width(sizing.size.full) } else { sizing.room };
    }

    pub(super) fn set_sidebar_full_width(&mut self, width: Pixels) {
        self.sidebar_sizing.size =
            SidebarSize { full: width.clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH), rail: false };
    }

    pub(super) fn take_sidebar_size(&mut self, size: SidebarSize) {
        self.sidebar_sizing = SidebarSizing::new(size);
        self.sidebar_width = self.sidebar_sizing.room;
    }

    /// Gives back the size the sidebar had before the drag that hid it.
    pub(super) fn restore_sidebar_size(&mut self) {
        if let Some(size) = self.sidebar_sizing.after_hiding.take() {
            self.sidebar_sizing.size = size;
        }
    }

    pub(super) fn begin_sidebar_drag(&mut self) {
        self.sidebar_sizing.hover = RailHover::default();
        self.sidebar_sizing.before_drag = Some(self.sidebar_sizing.size);
    }

    /// The edge was dragged to `x`; whether that hides the sidebar.
    pub(super) fn drag_sidebar_edge(&mut self, x: Pixels) -> bool {
        let before = self.sidebar_sizing.before_drag.unwrap_or(self.sidebar_sizing.size);
        match EdgeDrag::at(x, !self.sidebar_docked()) {
            EdgeDrag::Hide => {
                self.sidebar_sizing.after_hiding = Some(before);
                return true;
            }
            EdgeDrag::Rail => self.sidebar_sizing.size = SidebarSize { full: before.full, rail: true },
            EdgeDrag::Full(width) => {
                let width = self.sidebar_handle.snap_width(width, theme::SIDEBAR_WIDTH);
                self.set_sidebar_full_width(width);
            }
        }
        false
    }

    /// The edge was let go, `under_pointer` telling whether the pointer is over the sidebar.
    pub(super) fn end_sidebar_drag(&mut self, under_pointer: bool) {
        self.close_rail(under_pointer);
        self.sidebar_sizing.before_drag = None;
        self.sidebar_sizing.after_hiding.unwrap_or(self.sidebar_sizing.size).save();
    }

    pub(super) fn reset_sidebar_width(&mut self) {
        self.set_sidebar_full_width(theme::SIDEBAR_WIDTH);
        self.sidebar_sizing.size.save();
    }

    pub(super) fn toggle_sidebar_rail(&mut self, _: &ToggleSidebarRail, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_sidebar_size();
        self.sidebar_sizing.size.rail = !self.sidebar_sizing.size.rail;
        self.sidebar_sizing.size.save();
        self.close_rail(self.sidebar_hovered);
        tooltip::dismiss(self, cx);
        // Asked for while the sidebar is away, it comes back as asked.
        if !self.sidebar_shows() {
            self.toggle_sidebar(&super::ToggleSidebar, window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_narrows_to_the_least_width_then_to_the_rail_then_hides() {
        assert_eq!(EdgeDrag::at(px(300.), false), EdgeDrag::Full(px(300.)));
        assert_eq!(EdgeDrag::at(px(900.), false), EdgeDrag::Full(theme::SIDEBAR_MAX_WIDTH));
        assert_eq!(EdgeDrag::at(theme::SIDEBAR_MIN_WIDTH - px(20.), false), EdgeDrag::Full(theme::SIDEBAR_MIN_WIDTH));
        assert_eq!(EdgeDrag::at(theme::SIDEBAR_RAIL_WIDTH, false), EdgeDrag::Rail);
        assert_eq!(EdgeDrag::at(px(10.), false), EdgeDrag::Hide);
        assert_eq!(EdgeDrag::at(px(10.), true), EdgeDrag::Rail);
        assert_eq!(EdgeDrag::at(px(300.), true), EdgeDrag::Full(px(300.)));
    }

    #[test]
    fn the_open_rail_covers_the_page_and_never_less_than_its_room() {
        let (rail, full) = (theme::SIDEBAR_RAIL_WIDTH, theme::SIDEBAR_WIDTH);
        assert_eq!(covered_width(0., rail, full), rail);
        assert_eq!(covered_width(0.5, rail, full), (rail + full) / 2.);
        assert_eq!(covered_width(1., rail, full), full);
        // With titles for good, it waits at its width for the page.
        assert_eq!(covered_width(1., px(120.), full), full);
        assert_eq!(covered_width(0.1, px(200.), full), px(200.));
        // A narrow sidebar still opens to the usual width.
        assert_eq!(covered_width(1., rail, theme::SIDEBAR_MIN_WIDTH), full);
    }

    #[test]
    fn a_stored_width_stays_within_the_limits() {
        assert_eq!(SidebarSize::stored(None, false), SidebarSize::default());
        assert_eq!(SidebarSize::stored(Some("words"), true), SidebarSize { full: theme::SIDEBAR_WIDTH, rail: true });
        assert_eq!(SidebarSize::stored(Some("NaN"), false).full, theme::SIDEBAR_WIDTH);
        assert_eq!(SidebarSize::stored(Some("20"), false).full, theme::SIDEBAR_MIN_WIDTH);
        assert_eq!(SidebarSize::stored(Some("5000"), false).full, theme::SIDEBAR_MAX_WIDTH);
        assert_eq!(SidebarSize::stored(Some("200"), false).full, px(200.));
    }
}
