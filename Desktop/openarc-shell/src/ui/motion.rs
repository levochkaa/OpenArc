//! The chrome's timing contracts (docs/animations.md): their cubic curves and damped springs, and values that move
//! along them.
//!
//! GPUI lays the window out every frame, so a moving thing is a value read while rendering: [`Animated`] gives
//! the value at a moment and keeps going from where it is shown when its target changes, as AppKit's owners do.
//! A view whose values run asks for the next frame (`window.request_animation_frame()`).

use std::{cell::Cell, time::Duration};

use crate::clock::Instant;

/// A timing curve: how far a change has gone, 0 to 1 (a spring overshoots), at a time after its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// Ease-in-out over the duration in seconds: timing (0.42, 0, 0.58, 1).
    EaseInOut(f64),
    /// Ease-out over the duration in seconds: timing (0, 0, 0.58, 1).
    EaseOut(f64),
    /// A damped spring; `response` is its period in seconds, `damping` its ratio (1 is critical).
    Spring { response: f64, damping: f64 },
    /// A cubic timing curve through (x1, y1) and (x2, y2) over `duration` seconds.
    Bezier { duration: f64, x1: f64, y1: f64, x2: f64, y2: f64 },
}

const fn bezier(duration: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> Curve {
    Curve::Bezier { duration, x1, y1, x2, y2 }
}

const fn spring(response: f64, damping: f64) -> Curve {
    Curve::Spring { response, damping }
}

impl Curve {
    /// Page, sidebar and bar geometry.
    pub const SIDEBAR: Curve = bezier(0.08, 0.25, 0.46, 0.45, 0.94);
    /// The theme cross-fading to a chosen Space.
    pub const SPACE_THEME: Curve = bezier(0.19, 0.215, 0.61, 0.355, 1.);
    /// Spaces sliding to a chosen Space or settling after a swipe: critically damped.
    pub const SPACE_SELECT: Curve = spring(0.2, 0.995);
    /// The Library sliding in and out.
    pub const LIBRARY: Curve = spring(0.2, 0.995);
    /// A pinned row's title making room for its caption, and the caption fading.
    pub const CAPTION: Curve = Curve::EaseInOut(0.1);
    /// Rows placed by a drag.
    pub const ROW_MOVE: Curve = bezier(0.12, 0., 0., 0.58, 1.);
    /// Rows making room when a tab opens or closes; rows appearing and leaving; a drop landing.
    pub const ROW_LIST: Curve = bezier(0.12, 0.25, 0.1, 0.25, 1.);
    /// Rows closing up under a folder that collapses.
    pub const FOLDER_COLLAPSE: Curve = bezier(0.2, 0., 0., 0.58, 1.);
    /// Rows making room for a folder that expands; the folder icon.
    pub const STANDARD: Curve = bezier(0.25, 0.25, 0.1, 0.25, 1.);
    /// The chevron turning open or closed, with its overshoot.
    pub const DISCLOSURE: Curve = spring(0.3, 0.6);
    /// A dock button pressed and released.
    pub const DOCK_PRESS: Curve = bezier(0.13, 0.215, 0.61, 0.355, 1.);
    /// A dock button's hover background.
    pub const DOCK_HOVER: Curve = bezier(0.25, 0.25, 0.1, 0.25, 1.);
    /// A tooltip replaced or dismissed by a press.
    pub const TOOLTIP_OUT: Curve = Curve::EaseOut(0.1);
    /// A tooltip left behind by the pointer.
    pub const TOOLTIP_FADE: Curve = Curve::EaseOut(0.3);
    /// Hover fills of chrome buttons and bookmarks.
    pub const HOVER: Curve = Curve::EaseOut(0.1);
    /// Element appearance.
    pub const APPEARANCE: Curve = Curve::EaseOut(0.15);
    /// Chrome, folder and app-tile presses.
    pub const PRESS: Curve = spring(0.23, 0.72);
    /// Presses on sidebar rows, with a visible bounce.
    pub const ROW_PRESS: Curve = spring(0.2, 0.5);
    /// A row's close button turning from a cross to a minus, and the dock's plus into a cross.
    pub const CLOSE_GLYPH: Curve = spring(0.3, 0.6);
    /// The hover sidebar sliding in and out.
    pub const FLOATING_SIDEBAR: Curve = spring(0.17, 0.8);
    /// The address row's search prompt and its magnifier sliding in, or the address sliding back.
    pub const ADDRESS_PLACEHOLDER: Curve = bezier(0.2, 0.2, 0.8, 0.2, 1.);
    /// The circle past the last Space filling once a swipe has pulled far enough.
    pub const SPACE_PULL_READY: Curve = bezier(0.12, 0.25, 0.1, 0.25, 1.);
    /// The circle fading as the pages slide on to the new Space or back.
    pub const SPACE_PULL_FADE: Curve = bezier(0.15, 0., 0., 1., 1.);
    /// The address of the link under the pointer appearing.
    pub const LINK_STATUS: Curve = Curve::EaseOut(0.2);
    /// Reload and Stop dissolving into each other.
    pub const RELOAD_DISSOLVE: Curve = Curve::EaseInOut(0.1);
    /// Copy Link's link turning into a check, and back.
    pub const COPY: Curve = bezier(0.4, 0., 0., 1., 1.);
    pub const COPY_RESET: Curve = bezier(0.3, 0., 0., 1., 1.);
    /// Clear's arrow dropping in.
    pub const CLEAR_ARROW_DROP: Curve = bezier(0.25, 0.215, 0.61, 0.355, 1.);
    /// Clear's color as the pointer comes and goes.
    pub const CLEAR_HOVER: Curve = Curve::EaseInOut(0.12);
    /// The floating menu opening and closing.
    pub const MENU_IN: Curve = bezier(0.1, 0.215, 0.61, 0.355, 1.);
    pub const MENU_OUT: Curve = bezier(0.07, 0.215, 0.61, 0.355, 1.);
    /// Clear showing and hiding.
    pub const CLEAR: Curve = Curve::EaseOut(0.1);
    /// The command bar's selected row scrolling into view.
    pub const COMMAND_SCROLL: Curve = Curve::EaseInOut(0.05);

    /// Seconds until the curve is at rest.
    pub fn duration(&self) -> f64 {
        match *self {
            Curve::Bezier { duration, .. } | Curve::EaseInOut(duration) | Curve::EaseOut(duration) => duration,
            // Near critical damping the tail decays slower than the envelope alone.
            Curve::Spring { response, damping } => {
                -(0.001f64.ln()) / (damping * 2. * std::f64::consts::PI / response)
                    * if damping >= 0.9 { 1.5 } else { 1. }
            }
        }
    }

    /// Progress `elapsed` seconds after the start: 0 before, 1 at the end and after.
    pub fn value(&self, elapsed: f64) -> f64 {
        if elapsed >= self.duration() {
            return 1.;
        }
        if elapsed <= 0. {
            return 0.;
        }
        match *self {
            Curve::Spring { response, damping } => {
                let omega = 2. * std::f64::consts::PI / response;
                if damping >= 1. {
                    // Critically damped (or over): no oscillation.
                    return 1. - (-omega * elapsed).exp() * (1. + omega * elapsed);
                }
                let frequency = omega * (1. - damping * damping).sqrt();
                1. - (-damping * omega * elapsed).exp()
                    * ((frequency * elapsed).cos() + damping * omega / frequency * (frequency * elapsed).sin())
            }
            Curve::EaseInOut(duration) => bezier_value(elapsed / duration, 0.42, 0., 0.58, 1.),
            Curve::EaseOut(duration) => bezier_value(elapsed / duration, 0., 0., 0.58, 1.),
            Curve::Bezier { duration, x1, y1, x2, y2 } => bezier_value(elapsed / duration, x1, y1, x2, y2),
        }
    }
}

/// y of a cubic timing curve at x, found by bisection as `BrowserNativeAnimation` does.
fn bezier_value(x: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let (mut low, mut high) = (0f64, 1f64);
    for _ in 0..18 {
        let t = (low + high) / 2.;
        let position = 3. * (1. - t) * (1. - t) * t * x1 + 3. * (1. - t) * t * t * x2 + t * t * t;
        if position < x {
            low = t;
        } else {
            high = t;
        }
    }
    let t = (low + high) / 2.;
    3. * (1. - t) * (1. - t) * t * y1 + 3. * (1. - t) * t * t * y2 + t * t * t
}

/// How far along a drop's motions show in their first frame: AppKit's start with the drop and first show a frame
/// later, where GPUI draws the frame the drop is handled in.
pub const DROP_LEAD: Duration = Duration::from_micros(16_667);

/// Moves `value` to `target` on `curve`; the drop's curve shows its first frame a frame along, as AppKit's rows do.
pub fn move_on(value: &mut Animated, target: f32, curve: Curve) {
    if curve == Curve::ROW_MOVE {
        value.set_ahead(target, curve, DROP_LEAD);
    } else {
        value.set(target, curve);
    }
}

/// Whether the system asks for less motion; changes then apply at once.
pub fn reduce_motion() -> bool {
    openarc_native::reduce_motion()
}

const ENTRY: Duration = Duration::from_millis(280);
pub(crate) fn entry_progress(elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / ENTRY.as_secs_f32()).min(1.);
    1. - (1. - t).powi(3)
}

/// A number that moves to its target along a curve. Its clock starts when the value is first read for a frame, so
/// work done before that frame (the rest of the update that set it, laying out the window) eats none of the motion.
#[derive(Clone, Debug)]
pub struct Animated {
    from: f32,
    to: f32,
    curve: Curve,
    moving: bool,
    start: Cell<Option<Instant>>,
    /// Seconds after its clock starts that the motion begins; less than none begins it that far along.
    delay: f64,
}

impl Default for Animated {
    fn default() -> Self {
        Self::new(0.)
    }
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { from: value, to: value, curve: Curve::HOVER, moving: false, start: Cell::new(None), delay: 0. }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Moves to `target` from where the value is shown now. The same target again changes nothing, so a
    /// render that repeats it does not restart the motion.
    pub fn set(&mut self, target: f32, curve: Curve) {
        self.set_after(target, curve, Duration::ZERO);
    }

    /// As [`Animated::set`], starting after `delay`.
    pub fn set_after(&mut self, target: f32, curve: Curve, delay: Duration) {
        self.set_shifted(target, curve, delay.as_secs_f64());
    }

    /// As [`Animated::set`], its first frame drawn `lead` along the curve, as a motion AppKit starts with a change
    /// shows on the screen: its first frame comes a frame after the change, its clock running since.
    pub fn set_ahead(&mut self, target: f32, curve: Curve, lead: Duration) {
        self.set_shifted(target, curve, -lead.as_secs_f64());
    }

    fn set_shifted(&mut self, target: f32, curve: Curve, delay: f64) {
        if target == self.to {
            return;
        }
        let now = Instant::now();
        if reduce_motion() {
            self.jump(target);
            return;
        }
        self.from = self.value_at(now);
        self.to = target;
        self.curve = curve;
        self.moving = true;
        self.start.set(None);
        self.delay = delay;
    }

    /// Takes `value` at once.
    pub fn jump(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.moving = false;
        self.start.set(None);
    }

    pub fn value(&self) -> f32 {
        self.value_at(Instant::now())
    }

    pub fn value_at(&self, now: Instant) -> f32 {
        if !self.moving {
            return self.to;
        }
        let start = self.start.get().unwrap_or_else(|| {
            self.start.set(Some(now));
            now
        });
        let elapsed = now.saturating_duration_since(start).as_secs_f64() - self.delay;
        let progress = self.curve.value(elapsed) as f32;
        self.from + (self.to - self.from) * progress
    }

    /// Whether the value still moves; a view asks for another frame while it does.
    pub fn is_running(&self) -> bool {
        self.moving
            && self.start.get().is_none_or(|start| start.elapsed().as_secs_f64() < self.delay + self.curve.duration())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_zero_and_end_at_one() {
        for curve in [Curve::SIDEBAR, Curve::SPACE_SELECT, Curve::ROW_PRESS, Curve::HOVER, Curve::DISCLOSURE] {
            assert_eq!(curve.value(0.), 0.);
            assert_eq!(curve.value(curve.duration()), 1.);
        }
    }

    #[test]
    fn bezier_matches_its_control_points() {
        // Ease-out (0, 0, 0.58, 1) is past halfway at half its time; ease-in-out is at half.
        assert!(Curve::EaseOut(1.).value(0.5) > 0.6);
        assert!((Curve::EaseInOut(1.).value(0.5) - 0.5).abs() < 0.01);
        let sidebar_half = Curve::SIDEBAR.value(0.04);
        assert!(sidebar_half > 0.5 && sidebar_half < 0.9);
    }

    #[test]
    fn underdamped_springs_overshoot_and_critical_ones_do_not() {
        let overshoot =
            |curve: Curve| (1..200).map(|i| curve.value(i as f64 / 200. * curve.duration())).fold(0., f64::max);
        assert!(overshoot(Curve::ROW_PRESS) > 1.1);
        assert!(overshoot(Curve::SPACE_SELECT) <= 1.0001);
    }

    #[test]
    fn spring_durations_follow_the_envelope() {
        // -ln(0.001) / (0.5 · 2π / 0.2) ≈ 0.44 s for the row press.
        assert!((Curve::ROW_PRESS.duration() - 0.44).abs() < 0.01);
        // Critical damping: the envelope's time, half again.
        assert!((Curve::SPACE_SELECT.duration() - 0.33).abs() < 0.01);
    }

    #[test]
    fn a_motion_set_ahead_shows_its_first_frame_along_the_curve() {
        let curve = Curve::Bezier { duration: 1., x1: 0., y1: 0., x2: 1., y2: 1. };
        let mut value = Animated::new(0.);
        value.set_ahead(100., curve, Duration::from_millis(250));
        let first = value.value();
        assert!((first - 25.).abs() < 2., "{first}");
        assert!(value.is_running());
    }

    #[test]
    fn a_new_target_starts_from_the_shown_value() {
        let mut value = Animated::new(0.);
        value.set(100., Curve::Bezier { duration: 10., x1: 0., y1: 0., x2: 1., y2: 1. });
        let shown = value.value();
        value.set(0., Curve::Bezier { duration: 10., x1: 0., y1: 0., x2: 1., y2: 1. });
        assert!((value.value() - shown).abs() < 1.);
        assert_eq!(value.target(), 0.);
    }

    #[test]
    fn the_same_target_keeps_the_motion() {
        let mut value = Animated::new(0.);
        value.set(1., Curve::Bezier { duration: 10., x1: 0., y1: 0., x2: 1., y2: 1. });
        assert!(value.is_running());
        value.set(1., Curve::HOVER);
        assert!(value.is_running());
        value.jump(1.);
        assert!(!value.is_running());
        assert_eq!(value.value(), 1.);
    }
}
