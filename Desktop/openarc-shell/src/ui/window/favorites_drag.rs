//! The Favorites while a tab is dragged over them, as AppKit's sidebar shows its app grid (`BrowserSidebarDragGeometry`
//! and the grid's projection in `BrowserNativeSidebarNSView`): the tiles take the order the drop would give them, the
//! dragged tab's tile at its place among them, moving on the list's curve (0.12 s), and the grid grows a row when the
//! tab needs one. Leaving the grid puts the tiles back at once but keeps the grid as tall as it got until the drag
//! ends, so the list below does not move away from the pointer; after the drag it settles to its height. A drag that
//! starts on a tile carries a tile-shaped preview.

use std::collections::HashMap;

use gpui::{Bounds, Pixels, Point, point, px, size};
use openarc_core::sidebar::CoreSidebarItem;

use crate::session::TabId;
use crate::ui::motion::{Animated, Curve};

/// Up to four tiles a row, two rows, 8 pt apart, as `BrowserSidebarAppTabGridLayout`; when the sidebar is too
/// narrow for comfortable 4-column tiles, fold to 2 columns with balanced card height instead of flat strips.
pub(super) const COLUMNS: usize = 4;
pub(super) const ROWS: usize = 2;
const NARROW_COLUMNS: usize = 2;
const MIN_FOUR_COLUMN_TILE: f32 = 38.;
const NARROW_TILE_MIN_HEIGHT: f32 = 40.;
const NARROW_TILE_MAX_HEIGHT: f32 = 46.;
pub(super) const SPACING: f32 = 8.;
/// How far from a slot's middle a point between slots still reaches it, as the list's gaps.
const SNAP_DISTANCE: f32 = 36. * 0.62;
/// With no Favorites, the guide a tab carried up shows under the header's 8 pt gap, as AppKit's `emptyAppGuide`
/// (`sidebarEmptySectionDropZoneHeight`); the gap and the guide are where a drop makes the first Favorite.
pub(super) const GUIDE_HEIGHT: f32 = 14.;
pub(super) const GUIDE_GAP: f32 = 8.;
pub(super) const ENTRY_HEIGHT: f32 = GUIDE_GAP + GUIDE_HEIGHT;

fn columns_for_width(width: f32) -> usize {
    let four_side = (width - SPACING * (COLUMNS - 1) as f32) / COLUMNS as f32;
    if four_side < MIN_FOUR_COLUMN_TILE { NARROW_COLUMNS } else { COLUMNS }
}

fn max_rows_for(columns: usize) -> usize {
    (COLUMNS * ROWS).div_ceil(columns)
}

/// The tiles' frames for `count` Favorites in a grid `width` wide: square tiles a quarter of the width less the gaps
/// at regular widths, folding to 2 balanced cards per row at narrow sidebar widths.
pub(super) fn tile_frames(count: usize, width: f32) -> Vec<Bounds<Pixels>> {
    let count = count.min(COLUMNS * ROWS);
    let columns = columns_for_width(width);
    let max_rows = max_rows_for(columns);
    let side = tile_height(width, columns);
    let mut frames = Vec::with_capacity(count);
    let mut remaining = count;
    let mut row = 0;
    while remaining > 0 && row < max_rows {
        let in_row = remaining.min(columns);
        let tile_width = (width - SPACING * (in_row - 1) as f32) / in_row as f32;
        for column in 0..in_row {
            frames.push(Bounds::new(
                point(px((tile_width + SPACING) * column as f32), px((side + SPACING) * row as f32)),
                size(px(tile_width), px(side)),
            ));
        }
        remaining -= in_row;
        row += 1;
    }
    frames
}

fn tile_height(width: f32, columns: usize) -> f32 {
    if columns == NARROW_COLUMNS {
        let two_width = ((width - SPACING) / 2.).max(0.);
        (two_width * 0.68).clamp(NARROW_TILE_MIN_HEIGHT, NARROW_TILE_MAX_HEIGHT)
    } else {
        ((width - SPACING * (COLUMNS - 1) as f32) / COLUMNS as f32).max(0.)
    }
}

/// The grid's height for `count` Favorites.
pub(super) fn grid_height(count: usize, width: f32) -> f32 {
    let columns = columns_for_width(width);
    let max_rows = max_rows_for(columns);
    let rows = count.div_ceil(columns).min(max_rows);
    if rows == 0 {
        return 0.;
    }
    tile_height(width, columns) * rows as f32 + SPACING * (rows - 1) as f32
}

/// Where in the Favorites a drop would go: before `before`, or last; `slot` is the place among the tiles left.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GridSlot {
    pub(super) before: Option<String>,
    pub(super) slot: usize,
}

/// The slot a point (in the grid, `height` tall now) is over, as AppKit's geometry finds it: the frames the grid
/// would have with the dragged tab among `remaining` (the Favorites without it), cut by the grid's height; a full
/// row's last 6 pt when the tab is no Favorite yet, which lets it start a new row; between slots, the nearest within
/// reach. A slot the pointer stays near (3 pt) keeps it.
pub(super) fn grid_slot(
    at: Point<Pixels>,
    remaining: &[TabId],
    original_count: usize,
    width: f32,
    height: f32,
    previous: Option<&GridSlot>,
) -> Option<GridSlot> {
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    if x < 0. || x > width || y < 0. || y > height {
        return None;
    }
    // Each slot: its place, the part of the grid it covers, and its middle.
    let mut slots: Vec<(usize, (f32, f32, f32, f32))> = Vec::new();
    let frames = tile_frames(remaining.len() + 1, width);
    for (index, frame) in frames.iter().enumerate() {
        let (left, top) = (f32::from(frame.origin.x), f32::from(frame.origin.y));
        let (right, bottom) = (left + f32::from(frame.size.width), (top + f32::from(frame.size.height)).min(height));
        if bottom > top {
            slots.push((index, (left, top, right, bottom)));
        }
    }
    let columns = columns_for_width(width);
    if original_count > 0
        && original_count.is_multiple_of(columns)
        && remaining.len() == original_count
        && frames.len() > original_count
    {
        let bottom = grid_height(original_count, width);
        slots.push((remaining.len(), (0., bottom - 6., width, bottom)));
    }
    let make = |slot: usize| GridSlot { before: remaining.get(slot).cloned(), slot };
    let inside = |(left, top, right, bottom): (f32, f32, f32, f32), grow: f32| {
        x >= left && x <= right && y >= top - grow && y <= bottom + grow
    };
    if let Some(previous) = previous
        && slots.iter().any(|(slot, rect)| *slot == previous.slot && inside(*rect, 3.))
    {
        return Some(make(previous.slot));
    }
    // The slots under the point, or else those within reach of it; the one whose middle is nearest wins.
    let distance = |(_, top, _, bottom): &(f32, f32, f32, f32)| (y - (top + bottom) / 2.).abs();
    let direct: Vec<_> = slots.iter().filter(|(_, rect)| inside(*rect, 0.)).collect();
    let candidates: Vec<_> = if direct.is_empty() {
        slots
            .iter()
            .filter(|(_, rect @ (left, _, right, _))| {
                x >= left - 8. && x <= right + 8. && distance(rect) <= SNAP_DISTANCE
            })
            .collect()
    } else {
        direct
    };
    candidates.into_iter().min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b))).map(|(slot, _)| make(*slot))
}

/// The Favorites' order with the dragged tab at `slot` among the others.
pub(super) fn projected_order(favorites: &[TabId], dragged: &str, slot: usize) -> Vec<TabId> {
    let mut order: Vec<TabId> = favorites.iter().filter(|id| *id != dragged).cloned().collect();
    order.insert(slot.min(order.len()), dragged.to_owned());
    order.truncate(COLUMNS * ROWS);
    order
}

/// A tile on its way to its place, and fading in or out.
pub(super) struct TilePlace {
    pub(super) x: Animated,
    pub(super) y: Animated,
    pub(super) width: Animated,
    pub(super) height: Animated,
    pub(super) opacity: Animated,
}

impl TilePlace {
    fn at(frame: Bounds<Pixels>, opacity: f32) -> Self {
        Self {
            x: Animated::new(f32::from(frame.origin.x)),
            y: Animated::new(f32::from(frame.origin.y)),
            width: Animated::new(f32::from(frame.size.width)),
            height: Animated::new(f32::from(frame.size.height)),
            opacity: Animated::new(opacity),
        }
    }

    /// Moves to `frame`, on `curve` or at once.
    pub(super) fn go(&mut self, frame: Bounds<Pixels>, animated: bool, curve: Curve) {
        let targets = [
            (&mut self.x, f32::from(frame.origin.x)),
            (&mut self.y, f32::from(frame.origin.y)),
            (&mut self.width, f32::from(frame.size.width)),
            (&mut self.height, f32::from(frame.size.height)),
        ];
        for (value, target) in targets {
            if animated {
                crate::ui::motion::move_on(value, target, curve);
            } else {
                value.jump(target);
            }
        }
    }

    pub(super) fn frame(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x.value()), px(self.y.value())),
            size(px(self.width.value()), px(self.height.value())),
        )
    }

    pub(super) fn is_running(&self) -> bool {
        [&self.x, &self.y, &self.width, &self.height, &self.opacity].iter().any(|value| value.is_running())
    }
}

/// The Favorites' motion, kept across drags.
#[derive(Default)]
pub(super) struct FavoritesMotion {
    /// The slot the dragged tab is over now, with the tab.
    pub(super) projection: Option<(TabId, GridSlot)>,
    was_projecting: bool,
    /// The height the grid takes during a drag: never less than it got.
    reserved: f32,
    height: Option<Animated>,
    pub(super) places: HashMap<TabId, TilePlace>,
    /// With no Favorites: a single tab is held above the guide's bottom, so the guide shows.
    pub(super) guide_reached: bool,
    /// With no Favorites: the room above the list, the guide's or the grid's, moving on the list's curve.
    room: Option<Animated>,
}

/// What the empty Favorites take this frame: their room above the list, and whether the guide shows in it.
pub(super) struct EmptyRoom {
    pub(super) height: f32,
    pub(super) guide: bool,
    pub(super) running: bool,
}

/// What the grid draws this frame: its height and each tile's frame and opacity, leaving tiles included.
pub(super) struct GridFrame {
    pub(super) height: f32,
    pub(super) tiles: Vec<(TabId, Bounds<Pixels>, f32)>,
    pub(super) running: bool,
}

impl FavoritesMotion {
    /// Lays the grid out for `order` (the Favorites, projected while a drag is over them), `dragging` while a tab is
    /// held anywhere in the window; tiles and height move on `curve` (the list's, or a drop's after one), tiles fade on
    /// the list's.
    pub(super) fn layout(&mut self, order: &[TabId], width: f32, dragging: bool, curve: Curve) -> GridFrame {
        let projecting = self.projection.is_some();
        // Leaving the grid during a drag freezes it as it is: the tiles go back at once, the height stays.
        let leaving = self.was_projecting && !projecting && dragging;
        self.was_projecting = projecting && dragging;
        let natural = grid_height(order.len(), width);
        let height = self.height.get_or_insert_with(|| Animated::new(natural));
        if leaving {
            let now = height.value();
            height.jump(now);
            self.reserved = now;
        }
        if dragging {
            self.reserved = self.reserved.max(natural);
            crate::ui::motion::move_on(height, self.reserved, curve);
        } else {
            self.reserved = 0.;
            crate::ui::motion::move_on(height, natural, curve);
        }
        let mut running = height.is_running();
        let height = height.value();
        let frames = tile_frames(order.len(), width);
        let mut tiles = Vec::new();
        for (id, frame) in order.iter().zip(frames) {
            let mut fresh = false;
            let place = self.places.entry(id.clone()).or_insert_with(|| {
                fresh = true;
                TilePlace::at(frame, 0.)
            });
            place.go(frame, !leaving && !fresh, curve);
            place.opacity.set(1., Curve::ROW_LIST);
            running |= place.is_running();
            tiles.push((id.clone(), place.frame(), place.opacity.value()));
        }
        // A tile no longer in the grid fades where it was.
        let mut gone = Vec::new();
        for (id, place) in &mut self.places {
            if order.contains(id) {
                continue;
            }
            place.opacity.set(0., Curve::ROW_LIST);
            if !place.opacity.is_running() && place.opacity.value() <= 0. {
                gone.push(id.clone());
                continue;
            }
            running = true;
            tiles.push((id.clone(), place.frame(), place.opacity.value()));
        }
        for id in gone {
            self.places.remove(&id);
        }
        GridFrame { height, tiles, running }
    }

    /// The tiles appear where they are, with no motion, as the window's first layout places them.
    pub(super) fn place_at_once(&mut self, order: &[TabId], width: f32) {
        // A grid a drag holds open without tiles keeps its height.
        if !self.places.is_empty() || (order.is_empty() && self.height.is_some()) {
            return;
        }
        for (id, frame) in order.iter().zip(tile_frames(order.len(), width)) {
            self.places.insert(id.clone(), TilePlace::at(frame, 1.));
        }
        self.height = Some(Animated::new(grid_height(order.len(), width)));
    }

    /// With no Favorites, a tab carried into their place opens the grid from the room the guide took, so the list
    /// goes on down from there.
    pub(super) fn open_from_guide(&mut self, order: &[TabId], width: f32) {
        if !self.places.is_empty() || order.is_empty() {
            return;
        }
        let room = self.room.as_ref().map_or(0., Animated::value);
        self.place_at_once(order, width);
        if let Some(height) = &mut self.height {
            height.jump((room - GUIDE_GAP).max(0.));
        }
    }

    /// The room the Favorites take above the list while there are none, as AppKit lays them out: the guide's while a
    /// single tab is held above its bottom, the grid's while a drag holds it open (`grid`, its height this frame),
    /// else none; it moves on `curve`, and follows the grid's own motion.
    pub(super) fn empty_room(&mut self, grid: f32, dragging: bool, curve: Curve) -> EmptyRoom {
        if !dragging {
            self.guide_reached = false;
        }
        let holds_grid = dragging && (self.projection.is_some() || self.reserved > 0.);
        let guide = self.guide_reached && !holds_grid;
        let room = self.room.get_or_insert_with(|| Animated::new(if grid > 0. { GUIDE_GAP + grid } else { 0. }));
        if holds_grid {
            room.jump(GUIDE_GAP + grid);
        } else {
            room.set(if guide { ENTRY_HEIGHT } else { 0. }, curve);
        }
        EmptyRoom { height: room.value(), guide, running: room.is_running() }
    }

    /// There are Favorites again: their grid takes its own room.
    pub(super) fn end_empty_room(&mut self) {
        self.room = None;
        self.guide_reached = false;
    }

    /// Where a drop lands now: before this Favorite, or last.
    pub(super) fn drop_before(&self) -> Option<Option<CoreSidebarItem>> {
        let (_, slot) = self.projection.as_ref()?;
        Some(slot.before.clone().map(|id| CoreSidebarItem::Tab { id }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<TabId> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn narrow_sidebar_folds_favorites_to_balanced_two_column_cards() {
        let frames = tile_frames(4, 136.);
        assert_eq!(frames.len(), 4);
        assert_eq!(f32::from(frames[0].size.width), 64.);
        let height = f32::from(frames[0].size.height);
        assert!((40.0..=46.0).contains(&height), "height={height}");
        assert_eq!(f32::from(frames[2].origin.y), height + SPACING);
        assert_eq!(grid_height(4, 136.), height * 2. + SPACING);
        // Normal 228pt sidebar (inner 212pt) stays 4-column square tiles.
        let wide = tile_frames(4, 212.);
        assert_eq!(f32::from(wide[0].size.width), 47.);
        assert_eq!(f32::from(wide[0].size.height), 47.);
    }

    #[test]
    fn a_shorter_row_shares_its_width() {
        let frames = tile_frames(5, 248.);
        assert_eq!(frames.len(), 5);
        assert_eq!(f32::from(frames[0].size.width), 56.);
        assert_eq!(f32::from(frames[4].size.width), 248.);
        assert_eq!(f32::from(frames[4].origin.y), 64.);
        assert_eq!(grid_height(5, 248.), 120.);
        assert_eq!(grid_height(9, 248.), 120.);
    }

    #[test]
    fn the_slot_under_the_pointer_is_where_the_tab_goes() {
        // Two Favorites and a tab from the list: three slots across one row.
        let remaining = ids(&["a", "b"]);
        let slot = |x: f32| grid_slot(point(px(x), px(20.)), &remaining, 2, 248., 56., None);
        assert_eq!(slot(10.), Some(GridSlot { before: Some("a".into()), slot: 0 }));
        assert_eq!(slot(120.), Some(GridSlot { before: Some("b".into()), slot: 1 }));
        assert_eq!(slot(240.), Some(GridSlot { before: None, slot: 2 }));
        assert_eq!(grid_slot(point(px(10.), px(80.)), &remaining, 2, 248., 56., None), None);
    }

    #[test]
    fn a_full_row_lets_a_tab_start_the_next_from_its_bottom_edge() {
        let remaining = ids(&["a", "b", "c", "d"]);
        let at_edge = grid_slot(point(px(30.), px(53.)), &remaining, 4, 248., 56., None);
        assert_eq!(at_edge, Some(GridSlot { before: None, slot: 4 }));
        // Once the grid has grown, the new row's slot is the place.
        let grown = grid_slot(point(px(30.), px(100.)), &remaining, 4, 248., 120., None);
        assert_eq!(grown, Some(GridSlot { before: None, slot: 4 }));
    }

    #[test]
    fn the_dragged_tab_takes_its_slot_among_the_others() {
        assert_eq!(projected_order(&ids(&["a", "b", "c"]), "a", 2), ids(&["b", "c", "a"]));
        assert_eq!(projected_order(&ids(&["a", "b"]), "x", 0), ids(&["x", "a", "b"]));
    }

    #[test]
    fn with_no_favorites_the_guide_makes_room_and_the_grid_opens_from_it() {
        let mut motion = FavoritesMotion::default();
        let target = |motion: &FavoritesMotion| motion.room.as_ref().map(Animated::target);
        motion.place_at_once(&[], 248.);
        let grid = motion.layout(&[], 248., true, Curve::ROW_LIST);
        assert!(!motion.empty_room(grid.height, true, Curve::ROW_LIST).guide);
        assert_eq!(target(&motion), Some(0.));
        // Held above the guide's bottom, the guide shows and the list makes room for it.
        motion.guide_reached = true;
        assert!(motion.empty_room(0., true, Curve::ROW_LIST).guide);
        assert_eq!(target(&motion), Some(ENTRY_HEIGHT));
        // Over its place the grid opens with the tab's tile, in place of the guide, and the room follows the grid.
        motion.projection = Some(("x".into(), GridSlot { before: None, slot: 0 }));
        let order = ids(&["x"]);
        motion.open_from_guide(&order, 248.);
        let grid = motion.layout(&order, 248., true, Curve::ROW_LIST);
        let room = motion.empty_room(grid.height, true, Curve::ROW_LIST);
        assert!(!room.guide);
        assert_eq!(target(&motion), Some(GUIDE_GAP + grid.height));
        // The grid grows on the list's curve (0.12 s).
        std::thread::sleep(std::time::Duration::from_millis(150));
        let grid = motion.layout(&order, 248., true, Curve::ROW_LIST);
        assert_eq!(grid.height, grid_height(1, 248.));
        motion.empty_room(grid.height, true, Curve::ROW_LIST);
        // Carried away, the grid keeps its room until the drag ends; then the room goes.
        motion.projection = None;
        let grid = motion.layout(&[], 248., true, Curve::ROW_LIST);
        assert!(!motion.empty_room(grid.height, true, Curve::ROW_LIST).guide);
        assert!(target(&motion).is_some_and(|room| room > GUIDE_GAP));
        let grid = motion.layout(&[], 248., false, Curve::ROW_LIST);
        motion.empty_room(grid.height, false, Curve::ROW_LIST);
        assert_eq!(target(&motion), Some(0.));
        assert!(!motion.guide_reached);
    }

    #[test]
    fn leaving_the_grid_keeps_its_height_until_the_drag_ends() {
        let mut motion = FavoritesMotion::default();
        motion.place_at_once(&ids(&["a", "b", "c", "d"]), 248.);
        motion.projection = Some(("x".into(), GridSlot { before: None, slot: 4 }));
        let grown = motion.layout(&ids(&["a", "b", "c", "d", "x"]), 248., true, Curve::ROW_LIST);
        assert!(grown.running);
        motion.projection = None;
        let left = motion.layout(&ids(&["a", "b", "c", "d"]), 248., true, Curve::ROW_LIST);
        // Frozen where it was, which is more than a row.
        assert!(left.height >= 56.);
        assert_eq!(motion.layout(&ids(&["a", "b", "c", "d"]), 248., true, Curve::ROW_LIST).height, left.height);
    }
}
