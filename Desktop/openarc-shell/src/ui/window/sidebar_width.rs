//! How wide the sidebar is: with titles, from `SIDEBAR_MIN_WIDTH` to `SIDEBAR_MAX_WIDTH`, or the rail, which shows
//! only icons (`SIDEBAR_RAIL_WIDTH`). Dragging the edge past the least width turns the sidebar into the rail, farther
//! still hides it; View ▸ Show Only Icons in Sidebar switches between the two. The choice outlives the launch.
//!
//! What needs room for text opens the rail while it lasts: renaming a row, and setting up a new Space.

use gpui::{Context, Pixels, SharedString, Window, px};

use super::BrowserWindow;
use crate::ui::{
    motion::{Animated, Curve},
    settings::prefs,
    theme,
    tooltip::{Placement, TooltipContent, TooltipTarget},
};

gpui::actions!(
    openarc,
    [
        /// View ▸ Show Only Icons in Sidebar, or Show Titles in Sidebar.
        ToggleSidebarRail
    ]
);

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
    /// The edge dragged to `x` from the sidebar's window edge. The floating sidebar never hides this way.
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
    width: Animated,
    drawn_rail: bool,
}

impl SidebarSizing {
    pub(super) fn new(size: SidebarSize) -> Self {
        Self {
            size,
            before_drag: None,
            after_hiding: None,
            width: Animated::new(f32::from(if size.rail { theme::SIDEBAR_RAIL_WIDTH } else { size.full })),
            drawn_rail: size.rail,
        }
    }
}

/// Where the rows put what they show: beside their titles, or alone in the middle of the rail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RowPlan {
    pub(super) rail: bool,
    /// How far the icons and titles stand after their places beside a title, as the sidebar turns into the rail or back.
    pub(super) shift: Pixels,
}

impl BrowserWindow {
    pub(super) fn row_plan(&self) -> RowPlan {
        let rail = self.sidebar_rail();
        let titled = if self.sidebar_sizing.width.is_running() {
            let (from, to) = (theme::SIDEBAR_RAIL_WIDTH, theme::SIDEBAR_MIN_WIDTH);
            ((self.sidebar_width - from) / (to - from)).clamp(0., 1.)
        } else if rail {
            0.
        } else {
            1.
        };
        let shift = (theme::SIDEBAR_RAIL_ROW_WIDTH - theme::row_leading_column()) / 2. * (1. - titled);
        RowPlan { rail, shift }
    }

    /// Where a tooltip of the rail goes: beside it, over the page.
    pub(super) fn rail_tip_placement(&self) -> Placement {
        if self.sidebar_on_right { Placement::BelowLeading } else { Placement::TrailingCapsule }
    }

    /// The tooltip of a row: in the rail the row's only title, so it comes as soon as a button's.
    pub(super) fn row_tip(&self, title: SharedString) -> (TooltipContent, TooltipTarget) {
        let content = TooltipContent::new(title);
        if self.sidebar_rail() {
            (content.placed(self.rail_tip_placement()), TooltipTarget::Button)
        } else {
            (content, TooltipTarget::Row)
        }
    }

    /// The sidebar shows only icons now.
    pub(super) fn sidebar_rail(&self) -> bool {
        self.sidebar_sizing.size.rail && self.renaming.is_none() && self.space_draft.is_none()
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
        let rail = self.sidebar_rail();
        let target = f32::from(self.sidebar_rest_width());
        let shows = self.sidebar_visible || self.hover_sidebar.value() > 0.;
        let sizing = &mut self.sidebar_sizing;
        if sizing.width.target() != target {
            if sizing.drawn_rail != rail && shows {
                sizing.width.set(target, Curve::SIDEBAR);
            } else {
                sizing.width.jump(target);
            }
        }
        sizing.drawn_rail = rail;
        if sizing.width.is_running() {
            window.request_animation_frame();
        }
        self.sidebar_width = px(sizing.width.value());
    }

    pub(super) fn set_sidebar_full_width(&mut self, width: Pixels) {
        self.sidebar_sizing.size =
            SidebarSize { full: width.clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH), rail: false };
    }

    pub(super) fn take_sidebar_size(&mut self, size: SidebarSize) {
        self.sidebar_sizing = SidebarSizing::new(size);
        self.sidebar_width = self.sidebar_rest_width();
    }

    /// Gives back the size the sidebar had before the drag that hid it.
    pub(super) fn restore_sidebar_size(&mut self) {
        if let Some(size) = self.sidebar_sizing.after_hiding.take() {
            self.sidebar_sizing.size = size;
        }
    }

    pub(super) fn begin_sidebar_drag(&mut self) {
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

    pub(super) fn end_sidebar_drag(&mut self) {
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
        crate::ui::tooltip::dismiss(self, cx);
        // Asked for while the sidebar is away, it comes back as asked.
        if !self.sidebar_visible {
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
