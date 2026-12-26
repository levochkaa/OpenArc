//! A trackpad's two-finger gestures over the sidebar and the Library: which part of a gesture an event is, which
//! axis a gesture takes, and the elastic edges of a list that scrolls up and down. Past its top or bottom a list
//! follows the fingers held back by a rubber band and springs back once they lift; a fling that reaches an edge runs
//! on past it a little and comes back. A list whose rows fit moves only that way, as a native scroll view with
//! elasticity does.

use std::time::Duration;

use gpui::TouchPhase;
use openarc_core::overscroll;

use crate::clock::Instant;

/// Moves that follow a gesture's end are its inertia while they keep coming: a pause longer than this ends it, and
/// what moves after that belongs to no gesture. A frame that takes long to draw stays well within it.
const INERTIA_PAUSE: Duration = Duration::from_millis(500);

/// The part of a trackpad's gesture a scroll event is. The platforms tell the fingers' part by its phases and send
/// what the gesture moves on after them as plain moves: macOS its momentum, Windows the inertia of its Direct
/// Manipulation viewport, neither with an end of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The fingers came down, or began to move.
    Start,
    /// The fingers move.
    Fingers,
    /// The fingers lifted, or the system took the gesture away.
    End { cancelled: bool },
    /// The gesture moves on after its end. `taken` when a swipe had taken it: its inertia then moves nothing, starts
    /// nothing and never reaches the views under the pointer.
    Inertia { taken: bool },
    /// A move outside any gesture, from a device that tells no phases.
    Loose,
}

/// Follows a window's trackpad gestures from event to event.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Touch {
    fingers: bool,
    /// The last event of the gesture that ended, and whether a swipe had taken that gesture.
    ended: Option<(Instant, bool)>,
}

impl Touch {
    /// The part of a gesture an event with this phase is.
    pub(super) fn part(&mut self, phase: TouchPhase, now: Instant) -> Part {
        match phase {
            TouchPhase::Started => {
                self.fingers = true;
                self.ended = None;
                Part::Start
            }
            TouchPhase::Moved if self.fingers => Part::Fingers,
            TouchPhase::Moved => match &mut self.ended {
                Some((last, taken)) if now.saturating_duration_since(*last) <= INERTIA_PAUSE => {
                    *last = now;
                    Part::Inertia { taken: *taken }
                }
                _ => {
                    self.ended = None;
                    Part::Loose
                }
            },
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.fingers = false;
                self.ended = Some((now, false));
                Part::End { cancelled: phase == TouchPhase::Cancelled }
            }
        }
    }

    /// Whether the fingers are on the trackpad, as far as its events told.
    pub(super) fn fingers(&self) -> bool {
        self.fingers
    }

    /// A swipe had taken the gesture that just ended.
    pub(super) fn end_taken(&mut self) {
        if let Some((_, taken)) = &mut self.ended {
            *taken = true;
        }
    }
}

/// Gives a gesture its axis from its first point that moves, leaning sideways since a swipe rarely starts level
/// (`BrowserSwipeAxisLock`); a gesture that began scrolling a list stays a scroll, so a drift never takes it over.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AxisLock {
    sideways: Option<bool>,
}

impl AxisLock {
    /// Whether the gesture this event belongs to goes sideways; `None` until a point of it moves.
    pub(super) fn sideways(&mut self, phase: TouchPhase, dx: f32, dy: f32) -> Option<bool> {
        if phase == TouchPhase::Started {
            self.sideways = None;
        }
        if self.sideways.is_none() && (dx != 0. || dy != 0.) {
            self.sideways = Some(dx.abs() >= dy.abs() * 0.8);
        }
        self.sideways
    }

    /// Leaves the rest of this gesture to the views under the pointer.
    pub(super) fn yield_gesture(&mut self) {
        self.sideways = Some(false);
    }
}

/// How the elastic edge moves back, a critically damped spring this stiff (per second): quickly once the fingers let
/// go of a pull, more slowly after a fling ran past the edge, as AppKit's sidebar list does.
const RELEASE_SPRING: f32 = 16.;
const BOUNCE_SPRING: f32 = 10.;
/// The spring has come to rest after this long.
const SPRING_DURATION: f32 = 0.7;
/// The rubber band of a pull past an edge: it shows at most this far, and this much of a short pull. AppKit's list
/// shows a 300-point pull 26 points past its edge and a 900-point one 58.
const ELASTIC_LIMIT: f32 = 150.;
const STIFFNESS: f32 = 0.105;
/// A fling reaching an edge runs past it with this share of its speed, at most this far.
const BOUNCE_SPEED: f32 = 0.4;
const MAXIMUM_OVERSHOOT: f32 = 80.;
/// The events of a trackpad's fling come this often.
const EVENT_INTERVAL: f32 = 1. / 60.;

/// How far a pull of `distance` past an end shows, held back toward `limit` on the overscroll hyperbola
/// (`rubberBandDistance`).
pub(super) fn rubber_band(distance: f32, limit: f32, stiffness: f32) -> f32 {
    overscroll::offset(distance.into(), limit.into(), stiffness.into()) as f32
}

/// The pull whose rubber band shows `shown`, for fingers that take hold of an edge moving back.
fn unbanded(shown: f32, limit: f32, stiffness: f32) -> f32 {
    overscroll::distance(shown.into(), limit.into(), stiffness.into()) as f32
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    from: f32,
    velocity: f32,
    stiffness: f32,
    start: Instant,
}

impl Spring {
    fn elapsed(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32()
    }

    fn value(&self, now: Instant) -> f32 {
        let t = self.elapsed(now);
        let w = self.stiffness;
        (self.from + (self.velocity + w * self.from) * t) * (-w * t).exp()
    }

    fn done(&self, now: Instant) -> bool {
        self.elapsed(now) >= SPRING_DURATION
    }
}

/// The elastic edges of a list that scrolls up and down. Offsets are GPUI's: 0 at the top, down to `-max` at the
/// bottom; the stretch is how far the rows show moved down (past the top) or up (past the bottom, negative).
#[derive(Clone, Debug, Default)]
pub(super) struct ElasticScroll {
    axis: AxisLock,
    fingers: bool,
    /// The fingers' distance past an edge, before the rubber band.
    pull: f32,
    spring: Option<Spring>,
    /// The fling of this gesture ran past an edge: the rest of it goes into that bounce.
    bounced: bool,
}

impl ElasticScroll {
    /// A trackpad's scroll over the list at `offset` of `max`: the offset it moves to when the scroll is the list's, or
    /// `None` for one that goes sideways (the Space pager's) or has not moved yet.
    pub(super) fn scroll(
        &mut self,
        phase: TouchPhase,
        dx: f32,
        dy: f32,
        offset: f32,
        max: f32,
        now: Instant,
    ) -> Option<f32> {
        let max = max.max(0.);
        let offset = offset.clamp(-max, 0.);
        match phase {
            TouchPhase::Started => {
                self.fingers = true;
                self.bounced = false;
                // Fingers that come down on an edge moving back take hold of it where it shows.
                if let Some(spring) = self.spring.take()
                    && !spring.done(now)
                {
                    let shown = spring.value(now);
                    self.pull = shown.signum() * unbanded(shown.abs(), ELASTIC_LIMIT, STIFFNESS);
                }
                self.axis.sideways(phase, dx, dy);
                None
            }
            TouchPhase::Moved => {
                if self.axis.sideways(phase, dx, dy) != Some(false) {
                    return None;
                }
                if self.fingers {
                    return Some(self.follow(dy, offset, max));
                }
                // A fling: the list moves on to an edge, then runs past it and springs back; the rest of the fling
                // goes into that.
                if self.bounced {
                    return Some(offset);
                }
                let to = offset + dy;
                let shown = self.stretch(now);
                let outward = to > 0. || to < -max || (shown != 0. && shown.signum() == dy.signum());
                if !outward {
                    return Some(to.clamp(-max, 0.));
                }
                // The spring's peak is its starting speed over its stiffness times e.
                let limit = MAXIMUM_OVERSHOOT * BOUNCE_SPRING * std::f32::consts::E;
                let velocity = (dy / EVENT_INTERVAL * BOUNCE_SPEED).clamp(-limit, limit);
                self.spring = Some(Spring { from: shown, velocity, stiffness: BOUNCE_SPRING, start: now });
                self.bounced = true;
                Some(to.clamp(-max, 0.))
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.fingers = false;
                if self.pull != 0. {
                    let from = self.stretch(now);
                    self.pull = 0.;
                    self.spring = Some(Spring { from, velocity: 0., stiffness: RELEASE_SPRING, start: now });
                }
                None
            }
        }
    }

    /// The fingers move the list by `dy`: within its rows first, then past the edge they reach, and back.
    fn follow(&mut self, dy: f32, offset: f32, max: f32) -> f32 {
        if self.pull != 0. {
            let pull = self.pull + dy;
            if pull.signum() == self.pull.signum() {
                self.pull = pull;
                return offset;
            }
            // Back past the edge: the rest scrolls the rows.
            self.pull = 0.;
            return (offset + pull).clamp(-max, 0.);
        }
        let to = offset + dy;
        if to > 0. {
            self.pull = to;
            0.
        } else if to < -max {
            self.pull = to + max;
            -max
        } else {
            to
        }
    }

    /// How far the rows show moved past an edge now.
    pub(super) fn stretch(&self, now: Instant) -> f32 {
        if self.pull != 0. {
            return self.pull.signum() * rubber_band(self.pull.abs(), ELASTIC_LIMIT, STIFFNESS);
        }
        match self.spring {
            Some(spring) if !spring.done(now) => spring.value(now),
            _ => 0.,
        }
    }

    /// Whether the edge still moves back on its own, so the window draws its next frame.
    pub(super) fn is_moving(&self, now: Instant) -> bool {
        self.pull == 0. && self.spring.is_some_and(|spring| !spring.done(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_gestures_inertia_follows_its_end_and_belongs_to_it() {
        let now = Instant::now();
        let step = Duration::from_millis(16);
        let mut touch = Touch::default();
        // Windows: a start, moves, the end as the fingers lift, then the inertia and nothing after it.
        assert_eq!(touch.part(TouchPhase::Started, now), Part::Start);
        assert_eq!(touch.part(TouchPhase::Moved, now + step), Part::Fingers);
        assert_eq!(touch.part(TouchPhase::Ended, now + step * 2), Part::End { cancelled: false });
        touch.end_taken();
        assert_eq!(touch.part(TouchPhase::Moved, now + step * 3), Part::Inertia { taken: true });
        assert_eq!(touch.part(TouchPhase::Moved, now + step * 4), Part::Inertia { taken: true });
        // A new touch during the inertia starts the next gesture, whose own inertia nothing had taken.
        assert_eq!(touch.part(TouchPhase::Started, now + step * 5), Part::Start);
        assert!(touch.fingers());
        assert_eq!(touch.part(TouchPhase::Cancelled, now + step * 6), Part::End { cancelled: true });
        assert!(!touch.fingers());
        assert_eq!(touch.part(TouchPhase::Moved, now + step * 7), Part::Inertia { taken: false });
    }

    #[test]
    fn moves_long_after_a_gesture_belong_to_none() {
        let now = Instant::now();
        let mut touch = Touch::default();
        // A device without phases.
        assert_eq!(touch.part(TouchPhase::Moved, now), Part::Loose);
        touch.part(TouchPhase::Started, now);
        touch.part(TouchPhase::Ended, now);
        touch.end_taken();
        // The inertia may pause for a slow frame.
        let slow = now + Duration::from_millis(300);
        assert_eq!(touch.part(TouchPhase::Moved, slow), Part::Inertia { taken: true });
        assert_eq!(touch.part(TouchPhase::Moved, slow + Duration::from_millis(400)), Part::Inertia { taken: true });
        assert_eq!(touch.part(TouchPhase::Moved, slow + Duration::from_secs(2)), Part::Loose);
        assert_eq!(touch.part(TouchPhase::Moved, slow + Duration::from_secs(2)), Part::Loose);
    }

    #[test]
    fn a_vertical_gesture_is_the_lists_and_a_sideways_one_is_not() {
        let now = Instant::now();
        let mut list = ElasticScroll::default();
        list.scroll(TouchPhase::Started, 0., 0., 0., 500., now);
        assert_eq!(list.scroll(TouchPhase::Moved, 2., -30., 0., 500., now), Some(-30.));
        // A drift sideways later in the gesture stays a scroll.
        assert_eq!(list.scroll(TouchPhase::Moved, -40., -1., -30., 500., now), Some(-31.));
        list.scroll(TouchPhase::Ended, 0., 0., -31., 500., now);
        list.scroll(TouchPhase::Started, 0., 0., -31., 500., now);
        assert_eq!(list.scroll(TouchPhase::Moved, -20., -8., -31., 500., now), None);
    }

    #[test]
    fn the_rows_go_no_further_than_their_end() {
        let now = Instant::now();
        let mut list = ElasticScroll::default();
        list.scroll(TouchPhase::Started, 0., 0., -480., 500., now);
        // At the bottom the rest of the move pulls past the edge, held back by the rubber band as AppKit's list is.
        assert_eq!(list.scroll(TouchPhase::Moved, 0., -20., -480., 500., now), Some(-500.));
        assert_eq!(list.scroll(TouchPhase::Moved, 0., -300., -500., 500., now), Some(-500.));
        let stretch = list.stretch(now);
        assert!((-30. ..-20.).contains(&stretch), "{stretch}");
        assert_eq!(list.scroll(TouchPhase::Moved, 0., -600., -500., 500., now), Some(-500.));
        let stretch = list.stretch(now);
        assert!((-64. ..-52.).contains(&stretch), "{stretch}");
        // Back down: first the pull, then the rows.
        assert_eq!(list.scroll(TouchPhase::Moved, 0., 900., -500., 500., now), Some(-500.));
        assert_eq!(list.scroll(TouchPhase::Moved, 0., 30., -500., 500., now), Some(-470.));
        assert_eq!(list.stretch(now), 0.);
    }

    #[test]
    fn rows_that_fit_only_stretch_and_spring_back() {
        let now = Instant::now();
        let mut list = ElasticScroll::default();
        list.scroll(TouchPhase::Started, 0., 0., 0., 0., now);
        assert_eq!(list.scroll(TouchPhase::Moved, 0., -300., 0., 0., now), Some(0.));
        assert!(list.stretch(now) < 0.);
        list.scroll(TouchPhase::Ended, 0., 0., 0., 0., now);
        assert!(list.is_moving(now));
        let later = now + Duration::from_millis(100);
        assert!(list.stretch(later).abs() < list.stretch(now).abs() * 0.6);
        let rest = now + Duration::from_secs(1);
        assert_eq!(list.stretch(rest), 0.);
        assert!(!list.is_moving(rest));
    }

    #[test]
    fn a_fling_that_reaches_an_edge_runs_past_it_and_comes_back() {
        let now = Instant::now();
        let mut list = ElasticScroll::default();
        list.scroll(TouchPhase::Started, 0., 0., -200., 300., now);
        list.scroll(TouchPhase::Moved, 0., 20., -200., 300., now);
        list.scroll(TouchPhase::Ended, 0., 0., -180., 300., now);
        // The fling's events carry on with the fingers lifted.
        assert_eq!(list.scroll(TouchPhase::Moved, 0., 150., -180., 300., now), Some(-30.));
        assert_eq!(list.scroll(TouchPhase::Moved, 0., 40., -30., 300., now), Some(0.));
        let peak = list.stretch(now + Duration::from_millis(100));
        assert!(peak > 10. && peak <= MAXIMUM_OVERSHOOT, "{peak}");
        // The rest of the fling goes into the bounce.
        assert_eq!(list.scroll(TouchPhase::Moved, 0., 30., 0., 300., now), Some(0.));
        assert_eq!(list.stretch(now + Duration::from_secs(1)), 0.);
    }

    #[test]
    fn a_fling_away_from_a_stretched_edge_scrolls_the_rows() {
        let now = Instant::now();
        let mut list = ElasticScroll::default();
        list.scroll(TouchPhase::Started, 0., 0., 0., 300., now);
        list.scroll(TouchPhase::Moved, 0., 100., 0., 300., now);
        list.scroll(TouchPhase::Ended, 0., 0., 0., 300., now);
        assert_eq!(list.scroll(TouchPhase::Moved, 0., -40., 0., 300., now), Some(-40.));
    }
}
