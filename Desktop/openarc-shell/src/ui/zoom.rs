//! Page zoom as View ▸ Zoom In (⌘=), Zoom Out (⌘-) and Zoom to Actual Size (⌘0) step through it, in the browser
//! window, the small window and a Peek card, and the note that shows the new zoom at the page's top trailing corner
//! for five seconds (`BrowserCaptureToastView.showZoom`).

use std::time::Duration;

use gpui::{Div, Rgba, SharedString, div, prelude::*, px};

use crate::clock::Instant;

gpui::actions!(openarc, [ZoomIn, ZoomOut, ZoomToActualSize]);

/// The zoom commands' keys, as AppKit's View menu gives them.
pub fn key_bindings(primary: &str) -> Vec<gpui::KeyBinding> {
    let key = |name: &str| crate::ui::keys(format!("{primary}-{name}"));
    vec![
        gpui::KeyBinding::new(key("="), ZoomIn, None),
        gpui::KeyBinding::new(key("-"), ZoomOut, None),
        gpui::KeyBinding::new(key("0"), ZoomToActualSize, None),
    ]
}

/// The zoom steps, in percent, as the browser's.
pub const PERCENTAGES: [i64; 17] = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

/// The step nearest an engine zoom level (0 is 100 %, each step of 1 a factor of 1.2).
pub fn percent(level: f64) -> i64 {
    let exact = 100. * 1.2_f64.powf(level);
    PERCENTAGES
        .into_iter()
        .min_by(|left, right| (*left as f64 - exact).abs().total_cmp(&(*right as f64 - exact).abs()))
        .unwrap_or(100)
}

/// The engine's zoom level for a percentage.
pub fn level(percent: i64) -> f64 {
    (percent as f64 / 100.).ln() / 1.2_f64.ln()
}

/// Keeps the zoom keys from a page, which would zoom by itself.
pub fn reserve(view: &gpui::NativeView) {
    view.reserve_action::<ZoomIn>();
    view.reserve_action::<ZoomOut>();
    view.reserve_action::<ZoomToActualSize>();
}

/// Which way a zoom command goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    In,
    Out,
    ActualSize,
}

/// The zoom after `step` from `percent`, `None` past the last step either way.
pub fn stepped(percent: i64, step: Step) -> Option<i64> {
    match step {
        Step::In => PERCENTAGES.into_iter().find(|candidate| *candidate > percent),
        Step::Out => PERCENTAGES.into_iter().rev().find(|candidate| *candidate < percent),
        Step::ActualSize => Some(100),
    }
}

/// How long the note stays, then how long it fades.
const NOTE_HOLD: Duration = Duration::from_millis(4800);
const NOTE_FADE: Duration = Duration::from_millis(200);
/// The note's height, its distance from the page's trailing edge and top, and its text's inset.
const NOTE_HEIGHT: f32 = 41.5;
/// The note's corners.
pub const NOTE_RADIUS: gpui::Pixels = px(12.);
const PANEL_INSET: f32 = 8.;
const NOTE_PADDING: f32 = 10.5;

/// The note showing a page's new zoom since a moment.
#[derive(Clone, Copy, Debug)]
pub struct ZoomNote {
    pub percent: i64,
    pub since: Instant,
}

impl ZoomNote {
    pub fn new(percent: i64) -> Self {
        Self { percent, since: Instant::now() }
    }

    /// How opaque the note is now; `None` once it has gone.
    pub fn opacity(&self) -> Option<f32> {
        opacity_after(self.since.elapsed())
    }

    /// Whether the note is fading, so its view draws every frame.
    pub fn fading(&self) -> bool {
        let elapsed = self.since.elapsed();
        (elapsed >= NOTE_HOLD && elapsed < NOTE_HOLD + NOTE_FADE)
            || (!super::motion::reduce_motion() && super::motion::entry_progress(elapsed) < 1.)
    }

    /// When the note starts to fade, for a timer that draws its view again then.
    pub fn hold() -> Duration {
        NOTE_HOLD
    }

    /// The panel owns the note, including the space above its page.
    pub fn render_panel(&self, dark: bool) -> Option<Div> {
        let (fill, ink) = panel_colors(dark);
        let note = self.render(fill, ink)?.relative().child(crate::platform::over_pages::marker_rounded(NOTE_RADIUS));
        Some(div().absolute().top(px(PANEL_INSET)).right(px(PANEL_INSET)).child(note))
    }

    /// The note: "110%" in a rounded card of `fill`, its text in `ink`, absolutely placed by the caller.
    pub fn render(&self, fill: Rgba, ink: Rgba) -> Option<Div> {
        let progress =
            if super::motion::reduce_motion() { 1. } else { super::motion::entry_progress(self.since.elapsed()) };
        let scale = 0.78 + progress * 0.22;
        let opacity = self.opacity()? * (progress * 1.5).min(1.);
        Some(
            div()
                .h(px(NOTE_HEIGHT * scale))
                // The label's own inset of 2 pt each side, as AppKit measures the text with 4 pt more.
                .px(px(NOTE_PADDING + 2.))
                .pt(px(1.))
                .flex()
                .items_center()
                .rounded(NOTE_RADIUS)
                .bg(fill)
                .opacity(opacity)
                .text_size(px(14. * scale))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(ink)
                .whitespace_nowrap()
                .child(SharedString::from(format!("{}%", self.percent))),
        )
    }
}

fn opacity_after(elapsed: Duration) -> Option<f32> {
    if elapsed < NOTE_HOLD {
        Some(1.)
    } else if elapsed < NOTE_HOLD + NOTE_FADE {
        Some(1. - (elapsed - NOTE_HOLD).as_secs_f32() / NOTE_FADE.as_secs_f32())
    } else {
        None
    }
}

/// The note's fill and ink in a small window or a Peek card: the window's bar color, as AppKit's panel gives its note.
pub fn panel_colors(dark: bool) -> (Rgba, Rgba) {
    if dark {
        (Rgba { r: 0.17, g: 0.17, b: 0.17, a: 1. }, gpui::white().into())
    } else {
        (Rgba { r: 0.93, g: 0.93, b: 0.93, a: 1. }, gpui::black().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_through_the_browsers_percentages() {
        assert_eq!(stepped(100, Step::In), Some(110));
        assert_eq!(stepped(100, Step::Out), Some(90));
        assert_eq!(stepped(500, Step::In), None);
        assert_eq!(stepped(25, Step::Out), None);
        assert_eq!(stepped(250, Step::ActualSize), Some(100));
        assert_eq!(percent(level(125)), 125);
        assert_eq!(percent(0.), 100);
    }

    #[test]
    fn the_note_holds_then_fades() {
        assert_eq!(opacity_after(Duration::from_secs(1)), Some(1.));
        let fading = opacity_after(Duration::from_millis(4900)).expect("fading");
        assert!((fading - 0.5).abs() < 0.01);
        assert_eq!(opacity_after(Duration::from_secs(6)), None);
    }
}
