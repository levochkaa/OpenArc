//! A Space's card dragged along the Library's strip of cards to reorder the Spaces, as the AppKit interface's
//! `BrowserLibraryNSView` does it: the other cards make room where it would land, that place is outlined, each new
//! place taps the trackpad (on the Mac), and the card lands in it once let go. Outside the strip the card dims and
//! goes back; Exit (Escape) puts it back too. Held near the strip's side edge it scrolls the cards. The core's
//! `library` finds the place and the cards' order for both interfaces.

use std::{collections::HashMap, time::Duration};

use gpui::{Bounds, Context, Pixels, Point, Task, px};
use openarc_core::library::{CoreSpaceStrip, space_drop_place, space_places};

use super::{SPACE_CARD_GAP, SPACE_CARD_INSET, SPACE_CARD_LEADING, SPACE_CARD_WIDTH};
use crate::ui::{
    motion::{Animated, Curve, DROP_LEAD},
    window::{BrowserWindow, sidebar_drag::autoscroll_speed},
};

/// A place: a card and the gap after it.
const STEP: f32 = SPACE_CARD_WIDTH + SPACE_CARD_GAP;
/// A press that moves this far drags the card instead of opening its Space.
const DRAG_DISTANCE: f32 = 4.;
/// A held card is this faint where it may not be dropped.
const REFUSED_OPACITY: f32 = 0.5;
const AUTOSCROLL_TICK: Duration = Duration::from_millis(16);

/// The strip as it shows: how far its cards are scrolled, and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct StripView {
    pub scroll: f32,
    pub width: f32,
    pub height: f32,
}

impl StripView {
    /// A card's corner, along the cards and down from the strip's top, kept inside what shows.
    fn clamp(&self, left: f32, top: f32) -> (f32, f32) {
        let card_height = (self.height - SPACE_CARD_INSET * 2.).max(0.);
        (
            left.max(self.scroll).min((self.scroll + self.width - SPACE_CARD_WIDTH).max(self.scroll)),
            top.max(0.).min((self.height - card_height).max(0.)),
        )
    }
}

/// A Space card held down.
struct Held {
    space: String,
    /// The Spaces as the press found them: another order ends the drag.
    order: Vec<String>,
    from: usize,
    /// The press and the pointer, along the strip's cards and down from its top.
    press: (f32, f32),
    pointer: (f32, f32),
    /// The pointer in the window, for the cards that scroll under it.
    window_pointer: Point<Pixels>,
    /// Moved far enough to be a drag rather than a click.
    moved: bool,
    /// The place the card would take; none where it may not be dropped.
    target: Option<u32>,
}

/// The card held or landing: 1 while held, falling to 0 as it lands; and whether it was let go where it may not be
/// dropped.
struct Lift {
    space: String,
    amount: Animated,
    refused: bool,
}

/// What a pointer move did to a held card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Moved {
    /// Something to draw changed.
    pub changed: bool,
    /// The card took a new place.
    pub ticked: bool,
}

/// A card let go: the Space to move, if it takes another place, and where every card showed.
pub(super) struct Release {
    pub space: String,
    pub to: Option<usize>,
    shown: Vec<(String, f32, f32)>,
}

/// How a card is drawn away from its place in the strip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CardPlace {
    /// From its place, along the strip and down.
    pub offset: (f32, f32),
    /// Held or landing, over the other cards: its shadow's and backing's share of full, and its own opacity.
    pub lifted: Option<(f32, f32)>,
}

#[derive(Default)]
pub(super) struct SpaceDrag {
    held: Option<Held>,
    /// The click that ends a drag opens nothing.
    dragged: bool,
    /// How far each Space's card stands from its place: beside a held card, and landing.
    shift: HashMap<String, (Animated, Animated)>,
    lift: Option<Lift>,
    /// The outlined place, as a distance along the strip from the first place.
    marker: Animated,
    autoscroll: Option<(f32, Task<()>)>,
}

impl SpaceDrag {
    /// A card pressed; it is not dragged until the pointer moves.
    pub fn press(&mut self, space: &str, order: Vec<String>, at: (f32, f32), window_pointer: Point<Pixels>) {
        self.dragged = false;
        let Some(from) = order.iter().position(|id| id == space) else { return };
        // A card still landing lies down first, so it can be picked up again at once.
        self.settle();
        self.held = Some(Held {
            space: space.to_owned(),
            order,
            from,
            press: at,
            pointer: at,
            window_pointer,
            moved: false,
            target: Some(from as u32),
        });
    }

    /// Whether a card is held down, dragged or not yet.
    pub fn is_pressed(&self) -> bool {
        self.held.is_some()
    }

    /// Whether a card is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.moved)
    }

    /// Whether the click that follows a press should open nothing: the press dragged the card.
    pub fn take_dragged(&mut self) -> bool {
        std::mem::take(&mut self.dragged) || self.is_dragging()
    }

    /// The pointer in the window, as last seen.
    pub fn window_pointer(&self) -> Option<Point<Pixels>> {
        self.held.as_ref().map(|held| held.window_pointer)
    }

    /// The place the dragged card would take.
    pub fn target(&self) -> Option<u32> {
        self.held.as_ref().filter(|held| held.moved).and_then(|held| held.target)
    }

    /// The Spaces changed under the held card: it goes back among them.
    pub fn check_order(&mut self, order: &[String]) {
        if self.held.as_ref().is_some_and(|held| held.order != order) {
            self.settle();
        }
    }

    /// The pointer moved to `at` along the strip; `accepted` is whether it is over the strip.
    pub fn pointer_moved(&mut self, at: (f32, f32), window_pointer: Point<Pixels>, accepted: bool) -> Moved {
        let Some(held) = &mut self.held else { return Moved::default() };
        held.pointer = at;
        held.window_pointer = window_pointer;
        let started = !held.moved && (at.0 - held.press.0).hypot(at.1 - held.press.1) >= DRAG_DISTANCE;
        if !held.moved && !started {
            return Moved::default();
        }
        held.moved = true;
        let count = held.order.len() as u32;
        let old = held.target;
        held.target = if accepted {
            let strip = CoreSpaceStrip {
                leading: f64::from(SPACE_CARD_LEADING),
                card_width: f64::from(SPACE_CARD_WIDTH),
                gap: f64::from(SPACE_CARD_GAP),
                count,
            };
            space_drop_place(strip, f64::from(at.0), old)
        } else {
            None
        };
        let target = held.target;
        if started || target != old {
            // The others make room at the held card's place, or close it where it may not be dropped.
            let places = space_places(count, held.from as u32, target.unwrap_or(held.from as u32));
            for (index, id) in held.order.iter().enumerate() {
                if index != held.from {
                    let x = (places[index] as f32 - index as f32) * STEP;
                    self.shift.entry(id.clone()).or_default().0.set(x, Curve::ROW_MOVE);
                }
            }
            if let Some(target) = target {
                let x = target as f32 * STEP;
                if started || old.is_none() {
                    // It appears in place, then moves with the cards.
                    self.marker.jump(x);
                } else {
                    self.marker.set(x, Curve::ROW_MOVE);
                }
            }
            self.lift =
                Some(Lift { space: held.space.clone(), amount: Animated::new(1.), refused: target.is_none() });
        }
        Moved { changed: true, ticked: target.is_some() && target != old }
    }

    /// The pointer let go, or the drag cancelled: the card heads for its place. None for a press that never dragged.
    pub fn release(&mut self, cancelled: bool, view: StripView) -> Option<Release> {
        self.autoscroll = None;
        let held = self.held.take()?;
        if !held.moved {
            return None;
        }
        self.dragged = true;
        let shown = held
            .order
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let place = SPACE_CARD_LEADING + index as f32 * STEP;
                if index == held.from {
                    let (left, top) = held.card_corner(view);
                    (id.clone(), left, top - SPACE_CARD_INSET)
                } else {
                    let x = self.shift.get(id).map_or(0., |shift| shift.0.value());
                    (id.clone(), place + x, 0.)
                }
            })
            .collect();
        let to = held.target.filter(|_| !cancelled).map(|target| target as usize).filter(|to| *to != held.from);
        Some(Release { space: held.space, to, shown })
    }

    /// The cards go from where they showed to their places in `order`, the Spaces after the drop.
    pub fn land(&mut self, release: Release, order: &[String]) {
        for (id, left, down) in release.shown {
            let Some(index) = order.iter().position(|candidate| *candidate == id) else {
                self.shift.remove(&id);
                continue;
            };
            let shift = self.shift.entry(id.clone()).or_default();
            shift.0.jump(left - (SPACE_CARD_LEADING + index as f32 * STEP));
            shift.1.jump(down);
            if id == release.space {
                // The landing starts with the drop, as the rows making room do.
                shift.0.set_ahead(0., Curve::ROW_LIST, DROP_LEAD);
                shift.1.set_ahead(0., Curve::ROW_LIST, DROP_LEAD);
            } else {
                shift.0.set(0., Curve::ROW_MOVE);
            }
        }
        if let Some(lift) = self.lift.as_mut().filter(|lift| lift.space == release.space) {
            lift.amount.set_ahead(0., Curve::ROW_LIST, DROP_LEAD);
        }
    }

    /// Every card lies in its place at once.
    pub fn settle(&mut self) {
        self.held = None;
        self.shift.clear();
        self.lift = None;
        self.autoscroll = None;
    }

    /// How the card of the Space at `index` is drawn.
    pub fn card_place(&self, id: &str, index: usize, view: StripView) -> CardPlace {
        let lifted = self.lift.as_ref().filter(|lift| lift.space == id).map(|lift| {
            let amount = lift.amount.value();
            // Only the card dims: what it lies on stays solid, so the cards under it do not show through.
            (amount, if lift.refused { 1. - (1. - REFUSED_OPACITY) * amount } else { 1. })
        });
        if let Some(held) = self.held.as_ref().filter(|held| held.moved && held.space == id) {
            let (left, top) = held.card_corner(view);
            return CardPlace {
                offset: (left - (SPACE_CARD_LEADING + index as f32 * STEP), top - SPACE_CARD_INSET),
                lifted,
            };
        }
        let offset = self.shift.get(id).map_or((0., 0.), |shift| (shift.0.value(), shift.1.value()));
        CardPlace { offset, lifted }
    }

    /// Where the outlined place starts, along the strip from the first place.
    pub fn marker(&self) -> Option<f32> {
        self.target().map(|_| self.marker.value())
    }

    /// Whether a card still moves; the strip asks for another frame while one does.
    pub fn is_animating(&self) -> bool {
        self.marker.is_running()
            || self.lift.as_ref().is_some_and(|lift| lift.amount.is_running())
            || self.shift.values().any(|shift| shift.0.is_running() || shift.1.is_running())
    }

    /// Forgets the cards that lie in their places again.
    pub fn prune(&mut self) {
        self.shift.retain(|_, shift| {
            shift.0.is_running() || shift.1.is_running() || shift.0.target() != 0. || shift.1.target() != 0.
        });
        if self.held.is_none() && self.lift.as_ref().is_some_and(|lift| !lift.amount.is_running()) {
            self.lift = None;
        }
    }
}

impl Held {
    /// The dragged card's corner, along the cards and down from the strip's top: under the pointer by the point it
    /// was picked up at, kept inside the strip.
    fn card_corner(&self, view: StripView) -> (f32, f32) {
        view.clamp(
            SPACE_CARD_LEADING + self.from as f32 * STEP + self.pointer.0 - self.press.0,
            SPACE_CARD_INSET + self.pointer.1 - self.press.1,
        )
    }
}

impl BrowserWindow {
    /// Where the strip was drawn last, and how it shows.
    fn space_strip(&self) -> (Bounds<Pixels>, StripView) {
        let bounds = self.library.spaces_scroll.bounds();
        let view = StripView {
            scroll: -f32::from(self.library.spaces_scroll.offset().x),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        };
        (bounds, view)
    }

    pub(super) fn space_strip_view(&self) -> StripView {
        self.space_strip().1
    }

    /// A window point along the strip's cards and down from its top.
    fn strip_point(&self, position: Point<Pixels>) -> ((f32, f32), bool) {
        let (bounds, view) = self.space_strip();
        let at = (f32::from(position.x - bounds.origin.x) + view.scroll, f32::from(position.y - bounds.origin.y));
        (at, bounds.contains(&position))
    }

    pub(super) fn card_pressed(&mut self, space: &str, position: Point<Pixels>) {
        let order = self.session.spaces.iter().map(|space| space.id.clone()).collect();
        let (at, _) = self.strip_point(position);
        self.library.cards.press(space, order, at, position);
    }

    /// The pointer moving or let go while a card is held: the card follows it, the others make room where it would
    /// land, and let go over the strip it takes that place.
    pub(super) fn card_pointer(&mut self, position: Point<Pixels>, released: bool, cx: &mut Context<Self>) {
        if !self.library.cards.is_pressed() {
            return;
        }
        let (at, accepted) = self.strip_point(position);
        let moved = self.library.cards.pointer_moved(at, position, accepted);
        if moved.ticked
            && cfg!(target_os = "macos")
            && !cfg!(test)
            && crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::HAPTIC_FEEDBACK, true)
        {
            openarc_native::haptic_alignment();
        }
        if released {
            self.end_card_drag(false, cx);
            return;
        }
        if self.library.cards.is_dragging() {
            let (bounds, _) = self.space_strip();
            let inside_height = position.y >= bounds.origin.y && position.y <= bounds.bottom();
            let speed = if inside_height {
                autoscroll_speed(f32::from(position.x), f32::from(bounds.origin.x), f32::from(bounds.right()))
            } else {
                0.
            };
            self.set_card_autoscroll(speed, cx);
        }
        if moved.changed {
            cx.notify();
        }
    }

    /// Exit while a card is dragged puts it back. Returns whether one was.
    pub(in crate::ui::window) fn cancel_card_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let dragging = self.library.cards.is_dragging();
        if self.library.cards.is_pressed() {
            self.end_card_drag(true, cx);
        }
        dragging
    }

    fn end_card_drag(&mut self, cancelled: bool, cx: &mut Context<Self>) {
        let view = self.space_strip_view();
        let Some(release) = self.library.cards.release(cancelled, view) else { return };
        if let Some(to) = release.to
            && self.session.move_space(&release.space, to)
        {
            self.schedule_save(cx);
        }
        let order: Vec<String> = self.session.spaces.iter().map(|space| space.id.clone()).collect();
        self.library.cards.land(release, &order);
        cx.notify();
    }

    /// Scrolls the cards at `speed` points a second while a card is dragged near the strip's side edge.
    fn set_card_autoscroll(&mut self, speed: f32, cx: &mut Context<Self>) {
        if speed == 0. {
            self.library.cards.autoscroll = None;
            return;
        }
        if let Some((current, _)) = &mut self.library.cards.autoscroll {
            *current = speed;
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTOSCROLL_TICK).await;
                let going = this
                    .update(cx, |this, cx| {
                        let Some((speed, _)) = &this.library.cards.autoscroll else { return false };
                        if !this.library.cards.is_dragging() {
                            return false;
                        }
                        let scroll = this.library.spaces_scroll.clone();
                        let offset = scroll.offset();
                        let x = (offset.x - px(speed * AUTOSCROLL_TICK.as_secs_f32()))
                            .min(px(0.))
                            .max(-scroll.max_offset().x);
                        if x != offset.x {
                            scroll.set_offset(gpui::point(x, offset.y));
                            // The cards scrolled under a still pointer.
                            if let Some(position) = this.library.cards.window_pointer() {
                                let (at, accepted) = this.strip_point(position);
                                this.library.cards.pointer_moved(at, position, accepted);
                            }
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !going {
                    this.update(cx, |this, _| this.library.cards.autoscroll = None).ok();
                    break;
                }
            }
        });
        self.library.cards.autoscroll = Some((speed, task));
    }
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    const VIEW: StripView = StripView { scroll: 0., width: 1188., height: 700. };

    fn order() -> Vec<String> {
        ["a", "b", "c", "d"].map(str::to_owned).to_vec()
    }

    /// The middle of the card at a place.
    fn center(place: usize) -> (f32, f32) {
        (SPACE_CARD_LEADING + place as f32 * STEP + SPACE_CARD_WIDTH / 2., 350.)
    }

    fn held(space: &str) -> SpaceDrag {
        let mut drag = SpaceDrag::default();
        let from = order().iter().position(|id| id == space).unwrap();
        drag.press(space, order(), center(from), point(px(0.), px(0.)));
        drag
    }

    fn move_to(drag: &mut SpaceDrag, at: (f32, f32)) -> Moved {
        drag.pointer_moved(at, point(px(at.0), px(at.1)), true)
    }

    fn shifts(drag: &SpaceDrag, ids: [&str; 3]) -> [f32; 3] {
        ids.map(|id| drag.shift.get(id).map_or(0., |shift| shift.0.target()))
    }

    #[test]
    fn a_press_drags_once_it_moves_four_points() {
        let mut drag = held("a");
        let (x, y) = center(0);
        assert_eq!(move_to(&mut drag, (x + 3., y)), Moved::default());
        assert!(!drag.is_dragging());
        assert!(!drag.take_dragged(), "a press that stays put is a click");
        assert_eq!(move_to(&mut drag, (x + 4., y)), Moved { changed: true, ticked: false });
        assert!(drag.is_dragging());
        assert_eq!(drag.target(), Some(0), "a card starts in its own place, without a tap");
        assert_eq!(drag.marker(), Some(0.));
    }

    #[test]
    fn the_others_make_room_at_the_place_under_the_pointer() {
        let mut drag = held("a");
        assert!(move_to(&mut drag, center(2)).changed);
        assert_eq!(drag.target(), Some(2));
        assert_eq!(shifts(&drag, ["b", "c", "d"]), [-STEP, -STEP, 0.]);
        // The card stays under the pointer by the point it was picked up at.
        assert_eq!(drag.card_place("a", 0, VIEW).offset, (2. * STEP, 0.));
        assert_eq!(drag.card_place("a", 0, VIEW).lifted, Some((1., 1.)));

        assert_eq!(move_to(&mut drag, (center(2).0 + 40., 360.)), Moved { changed: true, ticked: false });
        assert_eq!(move_to(&mut drag, center(1)), Moved { changed: true, ticked: true });
        assert_eq!(shifts(&drag, ["b", "c", "d"]), [-STEP, 0., 0.]);
        assert_eq!(drag.marker.target(), STEP);
    }

    #[test]
    fn outside_the_strip_the_card_dims_and_has_no_place() {
        let mut drag = held("a");
        move_to(&mut drag, center(2));
        let moved = drag.pointer_moved((-60., 300.), point(px(52.), px(300.)), false);
        assert_eq!(moved, Moved { changed: true, ticked: false });
        assert_eq!(drag.target(), None);
        assert_eq!(drag.marker(), None);
        assert_eq!(shifts(&drag, ["b", "c", "d"]), [0., 0., 0.], "the others close the room they made");
        let place = drag.card_place("a", 0, VIEW);
        assert_eq!(place.lifted, Some((1., REFUSED_OPACITY)));
        assert_eq!(place.offset.0, -SPACE_CARD_LEADING, "the card stays inside the strip");

        // Let go there, it moves no Space.
        let release = drag.release(false, VIEW).unwrap();
        assert_eq!(release.to, None);
        // Back over the strip it would have had a place again, with a tap.
        let mut drag = held("a");
        move_to(&mut drag, center(2));
        drag.pointer_moved((-60., 300.), point(px(52.), px(300.)), false);
        assert!(move_to(&mut drag, center(2)).ticked);
    }

    #[test]
    fn a_drop_names_the_place_and_cancelling_names_none() {
        let mut drag = held("a");
        move_to(&mut drag, center(2));
        let release = drag.release(false, VIEW).unwrap();
        assert_eq!((release.space.as_str(), release.to), ("a", Some(2)));
        assert!(drag.take_dragged(), "the click that ends a drag opens nothing");
        assert!(!drag.take_dragged());

        let mut drag = held("a");
        move_to(&mut drag, center(2));
        assert_eq!(drag.release(true, VIEW).unwrap().to, None);

        // In its own place it moves nothing; a press that never moved is no drag.
        let mut drag = held("b");
        move_to(&mut drag, center(3));
        move_to(&mut drag, center(1));
        assert_eq!(drag.release(false, VIEW).unwrap().to, None);
        let mut drag = held("b");
        assert!(drag.release(false, VIEW).is_none());
    }

    #[test]
    fn the_cards_land_from_where_they_showed() {
        let mut drag = held("a");
        move_to(&mut drag, (center(2).0 - 30., 374.));
        let release = drag.release(false, VIEW).unwrap();
        let after = ["b", "c", "a", "d"].map(str::to_owned);
        drag.land(release, &after);
        // The let-go card starts 30 pt before and 24 pt below its new place, and heads for it.
        let shift = &drag.shift["a"];
        assert_eq!((shift.0.target(), shift.1.target()), (0., 0.));
        assert!(drag.is_animating() || crate::ui::motion::reduce_motion());
        assert!(drag.card_place("a", 2, VIEW).lifted.is_some(), "it stays over the others on its way");
        for id in ["b", "c", "d"] {
            assert_eq!(drag.shift[id].0.target(), 0., "{id}");
        }
        drag.settle();
        assert_eq!(drag.card_place("a", 2, VIEW), CardPlace::default());
    }

    #[test]
    fn spaces_changed_under_a_held_card_end_the_drag() {
        let mut drag = held("a");
        move_to(&mut drag, center(2));
        drag.check_order(&order());
        assert!(drag.is_dragging());
        drag.check_order(&["d", "a", "b", "c"].map(str::to_owned));
        assert!(!drag.is_pressed());
        assert_eq!(drag.card_place("b", 2, VIEW), CardPlace::default());
    }

    #[test]
    fn a_held_card_stays_inside_the_strip() {
        let view = StripView { scroll: 100., width: 588., height: 700. };
        assert_eq!(view.clamp(40., -20.), (100., 0.));
        assert_eq!(view.clamp(900., 300.), (100. + 588. - SPACE_CARD_WIDTH, 2. * SPACE_CARD_INSET));
        assert_eq!(view.clamp(300., 60.), (300., 60.));
    }
}
