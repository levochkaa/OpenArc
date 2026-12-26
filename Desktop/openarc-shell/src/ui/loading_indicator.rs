//! The thin bar above the page while it loads, as the AppKit interface's `BrowserPageLoadingIndicatorView` draws
//! it: it breathes at first; a load that takes longer opens it into a track with a highlight passing over it, and
//! the end of the load closes it.

use crate::clock::Instant;

use gpui::{AnyElement, Rgba, Window, div, prelude::*, px};

use super::motion::{Curve, reduce_motion};

/// The bar's size at full width.
pub const WIDTH: f32 = 128.;
pub const HEIGHT: f32 = 4.;
/// From the window's top.
pub const TOP: f32 = 3.;

const PULSE: f64 = 1.63;
const WAITING_PULSES: f64 = 2.;
const SWEEP: f64 = 1.13;
const SWEEP_TRAVEL: f64 = 0.73;
const FINISH: f64 = 0.33;
/// Stiffness 61.7 and damping 14.5 at unit mass.
const OPEN: Curve = Curve::Spring { response: 0.8, damping: 0.923 };
const PULSE_EASE: Curve = Curve::Bezier { duration: 1., x1: 0.3, y1: 0., x2: 0.7, y2: 1. };
const CLOSE_EASE: Curve = Curve::Bezier { duration: 1., x1: 0.42, y1: 0., x2: 1., y2: 1. };

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    Waiting(Instant),
    Running(Instant),
    /// Closing from the width and opacity it showed.
    Closing {
        since: Instant,
        width: f32,
        opacity: f32,
    },
}

pub struct LoadingIndicator {
    phase: Phase,
}

impl Default for LoadingIndicator {
    fn default() -> Self {
        Self { phase: Phase::Idle }
    }
}

impl LoadingIndicator {
    pub fn set_loading(&mut self, loading: bool) {
        let now = Instant::now();
        match (loading, self.phase) {
            (true, Phase::Idle | Phase::Closing { .. }) => self.phase = Phase::Waiting(now),
            (false, Phase::Waiting(_) | Phase::Running(_)) => {
                let (width, opacity) = self.shown(now);
                self.phase = if reduce_motion() || opacity <= 0.01 {
                    Phase::Idle
                } else {
                    Phase::Closing { since: now, width, opacity }
                };
            }
            _ => {}
        }
    }

    /// The pill's width and opacity now, and whether it is in its running look.
    fn shown(&self, now: Instant) -> (f32, f32) {
        match self.phase {
            Phase::Idle => (0., 0.),
            Phase::Waiting(since) => {
                if reduce_motion() {
                    return (48., 0.72);
                }
                let elapsed = now.saturating_duration_since(since).as_secs_f64();
                let cycle = (elapsed % PULSE) / PULSE;
                // Up over the first half, down over the second, eased in each.
                let half = if cycle < 0.5 { cycle * 2. } else { (cycle - 0.5) * 2. };
                let eased = PULSE_EASE.value(half) as f32;
                let level = if cycle < 0.5 { eased } else { 1. - eased };
                (42. + 6. * level, 0.72 * level)
            }
            Phase::Running(since) => {
                let elapsed = now.saturating_duration_since(since).as_secs_f64();
                let progress = OPEN.value(elapsed) as f32;
                (42. + (WIDTH - 42.) * progress, 0.92 * progress)
            }
            Phase::Closing { since, width, opacity } => {
                let elapsed = now.saturating_duration_since(since).as_secs_f64();
                let left = 1. - CLOSE_EASE.value(elapsed / FINISH) as f32;
                (width * left, opacity * left)
            }
        }
    }

    /// The bar centered at `center_x`, or nothing while no page loads.
    pub fn render(
        &mut self,
        center_x: gpui::Pixels,
        top: gpui::Pixels,
        color: Rgba,
        window: &mut Window,
    ) -> Option<AnyElement> {
        let now = Instant::now();
        if let Phase::Waiting(since) = self.phase
            && now.saturating_duration_since(since).as_secs_f64() >= PULSE * WAITING_PULSES
            && !reduce_motion()
        {
            self.phase = Phase::Running(now);
        }
        if let Phase::Closing { since, .. } = self.phase
            && now.saturating_duration_since(since).as_secs_f64() >= FINISH
        {
            self.phase = Phase::Idle;
        }
        if self.phase == Phase::Idle {
            return None;
        }
        if !reduce_motion() {
            window.request_animation_frame();
        }
        let (width, opacity) = self.shown(now);
        let running = matches!(self.phase, Phase::Running(_)) || matches!(self.phase, Phase::Closing { .. });
        let mut pill = div()
            .absolute()
            .left(center_x - px(width / 2.))
            .top(top)
            .w(px(width))
            .h(px(HEIGHT))
            .rounded(px(HEIGHT / 2.))
            .overflow_hidden()
            .opacity(opacity)
            .bg(Rgba { a: if running { 0.2 } else { 1. }, ..color });
        if let Phase::Running(since) = self.phase {
            // A highlight as wide as the track crosses it in 0.73 s of every 1.13 s.
            let elapsed = now.saturating_duration_since(since).as_secs_f64() % SWEEP;
            let travel = (elapsed / SWEEP_TRAVEL).min(1.) as f32;
            let center = -WIDTH / 2. + (WIDTH * 2.) * travel;
            pill = pill.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(center - WIDTH / 2.))
                    .w(px(WIDTH))
                    .h(px(HEIGHT))
                    .bg(Rgba { a: 0.8, ..color }),
            );
        }
        Some(pill.into_any_element())
    }
}
