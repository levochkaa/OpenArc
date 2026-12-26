//! A trackpad's gestures for checks, where no system lets a script make them (Windows has no call that synthesizes a
//! precision touchpad's scroll): the control file's `gesture` plays scroll events into the window as the platform
//! delivers them, `trace` records where each drawn frame put the Library and where the page's own window then stood,
//! `state` tells what the gestures drive, and `gesture-record` keeps what a real device sends, in `gesture`'s own
//! steps, so a swipe made on a touchpad can be read and played again.
//!
//! The sequences worth playing differ by platform. Windows (Direct Manipulation): a start that already carries a
//! delta, moves, the end as the fingers lift, then the inertia as further moves and nothing after them; a swipe let
//! go slowly has no inertia; a new touch during the inertia starts the next gesture with no end between. macOS: a
//! start without a delta (twice, when the fingers rested first), moves, the end, then momentum as moves. A mouse
//! wheel: moves in lines, no phases.

use std::{fmt::Write as _, time::Duration};

use gpui::{Context, Pixels, TouchPhase, Window, point, px};

use super::BrowserWindow;

/// The pause before each played event: a display's frame at 60 Hz, as the events of a trackpad come.
const EVENT_INTERVAL: Duration = Duration::from_millis(16);

/// One step of a played gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// A scroll in points: the fingers' part by its phase, inertia as moves after the end.
    Scroll(TouchPhase, f32, f32),
    /// A mouse wheel's notch, in lines.
    Lines(f32, f32),
    Wait(Duration),
}

/// `s<dx>,<dy>` a start, `m<dx>,<dy>` a move, `e` the end, `c` a cancel, `l<dx>,<dy>` a wheel's lines, `w<ms>` a wait.
fn parse_step(token: &str) -> Option<Step> {
    let mut characters = token.chars();
    let kind = characters.next()?;
    let rest = characters.as_str();
    let pair = || {
        if rest.is_empty() {
            return Some((0., 0.));
        }
        let (x, y) = rest.split_once(',')?;
        Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
    };
    match kind {
        's' => pair().map(|(x, y)| Step::Scroll(TouchPhase::Started, x, y)),
        'm' => pair().map(|(x, y)| Step::Scroll(TouchPhase::Moved, x, y)),
        'e' => pair().map(|(x, y)| Step::Scroll(TouchPhase::Ended, x, y)),
        'c' => pair().map(|(x, y)| Step::Scroll(TouchPhase::Cancelled, x, y)),
        'l' => pair().map(|(x, y)| Step::Lines(x, y)),
        'w' => rest.parse().ok().map(|milliseconds| Step::Wait(Duration::from_millis(milliseconds))),
        _ => None,
    }
}

/// What a frame laid out, in the window's points: how far the Library is in, whether its spring runs, the edge of
/// its panel on the page's side, and the page's leading edge and width.
#[derive(Clone, Copy, Debug)]
pub(super) struct PageLayout {
    pub shown: f32,
    pub moving: bool,
    pub library_edge: Pixels,
    pub page_left: Pixels,
    pub page_width: Pixels,
}

/// A device's scroll events as they came, while a check records them.
#[derive(Default)]
pub(super) struct GestureRecord {
    position: Option<gpui::Point<Pixels>>,
    last: Option<crate::clock::Instant>,
    steps: Vec<String>,
}

/// A scroll event as a step of `gesture`.
fn step_text(event: &gpui::ScrollEvent) -> String {
    match event.delta {
        gpui::ScrollDelta::Pixels(delta) => {
            let phase = match event.touch_phase {
                TouchPhase::Started => 's',
                TouchPhase::Moved => 'm',
                TouchPhase::Ended => 'e',
                TouchPhase::Cancelled => 'c',
            };
            format!("{phase}{:.1},{:.1}", f32::from(delta.x), f32::from(delta.y))
        }
        gpui::ScrollDelta::Lines(lines) => format!("l{:.2},{:.2}", lines.x, lines.y),
    }
}

/// The frames drawn while a check records them.
pub(super) struct MotionTrace {
    started: crate::clock::Instant,
    /// The frame drawn last and when, until the next frame tells where the page's window stood after it.
    drawn: Option<(f32, PageLayout)>,
    samples: Vec<String>,
}

impl BrowserWindow {
    /// `gesture <x> <y> <step>…`: plays the steps at that point of the window, one each 16 ms.
    pub(super) fn play_gesture(&mut self, argument: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let mut parts = argument.split_whitespace();
        let place =
            (parts.next().and_then(|x| x.parse::<f32>().ok()), parts.next().and_then(|y| y.parse::<f32>().ok()));
        let (Some(x), Some(y)) = place else { return "error: gesture <x> <y> <step>…".to_owned() };
        let mut steps = Vec::new();
        for token in parts {
            match parse_step(token) {
                Some(step) => steps.push(step),
                None => return format!("error: no step {token}"),
            }
        }
        let position = point(px(x), px(y));
        let handle = window.window_handle();
        self.gestures_playing += 1;
        cx.spawn(async move |this, cx| {
            for step in steps {
                let (delta, touch_phase) = match step {
                    Step::Wait(time) => {
                        cx.background_executor().timer(time).await;
                        continue;
                    }
                    Step::Scroll(phase, dx, dy) => (gpui::ScrollDelta::Pixels(point(px(dx), px(dy))), phase),
                    Step::Lines(dx, dy) => (gpui::ScrollDelta::Lines(point(dx, dy)), TouchPhase::Moved),
                };
                cx.background_executor().timer(EVENT_INTERVAL).await;
                let event = gpui::ScrollEvent { position, delta, touch_phase, ..Default::default() };
                // Between the window's updates, as the system's event comes.
                handle.update(cx, |_, window, cx| window.dispatch_event(gpui::PlatformInput::Scroll(event), cx)).ok();
            }
            this.update(cx, |this, _| this.gestures_playing -= 1).ok();
        })
        .detach();
        "ok".to_owned()
    }

    /// `gesture-record start` keeps the scroll events that reach the window from now on; `gesture-record` gives
    /// them and stops: the point of the first, then each as a step of `gesture`, a wait between two that came more
    /// than a frame and a half apart.
    pub(super) fn gesture_record_command(&mut self, argument: &str) -> String {
        if argument == "start" {
            self.gesture_record = Some(GestureRecord::default());
            return "ok".to_owned();
        }
        let Some(record) = self.gesture_record.take() else { return "error: no record runs".to_owned() };
        let Some(position) = record.position else { return "none".to_owned() };
        format!("{:.0} {:.0} {}", f32::from(position.x), f32::from(position.y), record.steps.join(" "))
    }

    /// Keeps a scroll event that reached the window, while a check records them.
    pub(super) fn record_scroll(&mut self, event: &gpui::ScrollEvent) {
        let Some(record) = &mut self.gesture_record else { return };
        let now = crate::clock::Instant::now();
        let gap = record.last.map_or(0, |last| now.saturating_duration_since(last).as_millis());
        // Played back, each step waits a frame by itself.
        if gap > 24 {
            record.steps.push(format!("w{}", gap - 16));
        }
        record.last = Some(now);
        record.position.get_or_insert(event.position);
        record.steps.push(step_text(event));
    }

    /// `trace start` records the frames drawn from now on; `trace` gives them and stops: `; ` between frames, each
    /// `ms shown moving library-edge page-left page-width placed-x placed-width` in the window's points, the last two
    /// where the page's own window stood once the frame was drawn (`-` while it is hidden, and on the Mac).
    pub(super) fn trace_command(&mut self, argument: &str, cx: &mut Context<Self>) -> String {
        if argument == "start" {
            self.motion_trace =
                Some(MotionTrace { started: crate::clock::Instant::now(), drawn: None, samples: Vec::new() });
            cx.notify();
            return "ok".to_owned();
        }
        self.motion_trace.take().map_or_else(|| "error: no trace runs".to_owned(), |trace| trace.samples.join("; "))
    }

    /// Notes what this frame lays out; while a trace runs, the next frame samples where the page then stands.
    pub(super) fn note_page_layout(&mut self, layout: PageLayout, window: &mut Window, cx: &mut Context<Self>) {
        self.page_layout = Some(layout);
        let Some(trace) = &mut self.motion_trace else { return };
        trace.drawn = Some((trace.started.elapsed().as_secs_f32() * 1000., layout));
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            view.update(cx, |this, _| this.sample_motion(window)).ok();
        });
    }

    fn sample_motion(&mut self, window: &Window) {
        let placed = self.placed_page_frame(window);
        let Some(trace) = &mut self.motion_trace else { return };
        let Some((at, layout)) = trace.drawn.take() else { return };
        let mut sample = format!(
            "{at:.0} {:.4} {} {:.1} {:.1} {:.1}",
            layout.shown,
            u8::from(layout.moving),
            f32::from(layout.library_edge),
            f32::from(layout.page_left),
            f32::from(layout.page_width),
        );
        match placed {
            Some([x, _, width, _]) => {
                let _ = write!(sample, " {x:.1} {width:.1}");
            }
            None => sample.push_str(" - -"),
        }
        trace.samples.push(sample);
    }

    /// Where the shown page's own window stands in the window, in its points, as the system has it.
    fn placed_page_frame(&self, window: &Window) -> Option<[f32; 4]> {
        let live = self.session.shown_tab().and_then(|tab| self.pages.get(tab.id()))?;
        let (x, y, width, height) = live.surface.placed_frame()?;
        let scale = window.scale_factor();
        Some([x, y, width, height].map(|length| length as f32 / scale))
    }

    /// What the gestures drive, as members of `state`'s JSON.
    pub(super) fn gesture_state(&self, window: &Window) -> String {
        let number = |value: f32| format!("{value:.4}");
        let frame = |frame: Option<[f32; 4]>| {
            frame.map_or("null".to_owned(), |[x, y, width, height]| format!("[{x:.1},{y:.1},{width:.1},{height:.1}]"))
        };
        let layout = self.page_layout;
        let space = &self.session.selected_space().id;
        let list = self.sidebar_scroll.get(space).map_or(0., |scroll| f32::from(scroll.offset().y));
        let stretch =
            self.sidebar_elastic.get(space).map_or(0., |elastic| elastic.stretch(crate::clock::Instant::now()));
        format!(
            ",\"library_shown\":{},\"library_moving\":{},\"library_swipe\":{},\"pager_swipe\":{},\"library_pull\":{},\
             \"pager\":{},\"pager_moving\":{},\"gesture_playing\":{},\"page_frame\":{},\"page_left\":{},\
             \"page_width\":{},\"library_edge\":{},\"list_offset\":{},\"list_stretch\":{}",
            number(self.library.shown.value()),
            self.library.shown.is_running() || self.library.spaces.is_running(),
            self.library.swipe_state().map_or("null".to_owned(), |state| format!("\"{state}\"")),
            self.pager_swipe.is_some(),
            self.pager_swipe.as_ref().is_some_and(|swipe| swipe.pulls_library()),
            number(self.space_pager.value()),
            self.space_pager.is_running(),
            self.gestures_playing > 0,
            frame(self.placed_page_frame(window)),
            layout.map_or("null".to_owned(), |layout| number(f32::from(layout.page_left))),
            layout.map_or("null".to_owned(), |layout| number(f32::from(layout.page_width))),
            layout.map_or("null".to_owned(), |layout| number(f32::from(layout.library_edge))),
            number(list),
            number(stretch),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_event_plays_as_itself() {
        let scroll = |delta, touch_phase| gpui::ScrollEvent { delta, touch_phase, ..Default::default() };
        let pixels = |x: f32, y: f32| gpui::ScrollDelta::Pixels(point(px(x), px(y)));
        for (event, step) in [
            (scroll(pixels(24., 0.), TouchPhase::Started), Step::Scroll(TouchPhase::Started, 24., 0.)),
            (scroll(pixels(-38.4, 2.5), TouchPhase::Moved), Step::Scroll(TouchPhase::Moved, -38.4, 2.5)),
            (scroll(pixels(0., 0.), TouchPhase::Ended), Step::Scroll(TouchPhase::Ended, 0., 0.)),
            (scroll(pixels(0., 0.), TouchPhase::Cancelled), Step::Scroll(TouchPhase::Cancelled, 0., 0.)),
            (scroll(gpui::ScrollDelta::Lines(point(0., -3.)), TouchPhase::Moved), Step::Lines(0., -3.)),
        ] {
            assert_eq!(parse_step(&step_text(&event)), Some(step));
        }
    }

    #[test]
    fn steps_read_as_the_platforms_events() {
        assert_eq!(parse_step("s12,-3.5"), Some(Step::Scroll(TouchPhase::Started, 12., -3.5)));
        assert_eq!(parse_step("s"), Some(Step::Scroll(TouchPhase::Started, 0., 0.)));
        assert_eq!(parse_step("m-40,0"), Some(Step::Scroll(TouchPhase::Moved, -40., 0.)));
        assert_eq!(parse_step("e"), Some(Step::Scroll(TouchPhase::Ended, 0., 0.)));
        assert_eq!(parse_step("c"), Some(Step::Scroll(TouchPhase::Cancelled, 0., 0.)));
        assert_eq!(parse_step("l0,-3"), Some(Step::Lines(0., -3.)));
        assert_eq!(parse_step("w300"), Some(Step::Wait(Duration::from_millis(300))));
        assert_eq!(parse_step("m4"), None);
        assert_eq!(parse_step("x1,2"), None);
        assert_eq!(parse_step(""), None);
    }
}
