//! A trackpad's sideways swipes over the sidebar and the Library: between Spaces, into the Library from the first
//! Space, and back out of it. One handler on the window follows each gesture from its start to the last of its
//! inertia and hands its parts to the pager (`sidebar.rs`) and the Library (`library.rs`).
//!
//! The handler is the window's, not the sidebar's or the Library's own: either leaves the frame while its swipe is
//! under way (the sidebar once the Library is all the way in, the Library once it is all the way out), and the
//! Library moves away from under a pointer that stays where it is. A handler that went with them missed the
//! gesture's end and left the swipe standing.

use gpui::{AnyElement, Context, IntoElement as _, Styled as _, Window};

use super::{BrowserWindow, scroll_gestures::Part};

impl BrowserWindow {
    /// Takes the window's trackpad scrolls before anything under the pointer does. Drawn first, so its handler is the
    /// first to see an event.
    pub(super) fn swipe_events(&self, cx: &mut Context<Self>) -> AnyElement {
        let browser = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let taken = browser.update(cx, |this, cx| this.swipe_scroll(event, window, cx)).unwrap_or(false);
                    if taken {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    /// A scroll anywhere in the window: whether a swipe takes it. A mouse wheel's lines are never a swipe.
    fn swipe_scroll(&mut self, event: &gpui::ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.record_scroll(event);
        let gpui::ScrollDelta::Pixels(delta) = event.delta else { return false };
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        match self.touch.part(event.touch_phase, std::time::Instant::now()) {
            Part::Start => {
                // A gesture whose end never came (the system took it without telling) ends where it stands.
                self.end_pager_swipe(false, window, cx);
                self.end_library_swipe(cx);
                self.begin_pager_swipe(event.position);
                self.begin_library_swipe(window);
                // Windows starts a gesture with its first move (Direct Manipulation tells the start with the first
                // change of its viewport). The start itself goes on to the lists, which begin their own gesture.
                if (dx != 0. || dy != 0.) && !self.pager_swipe_moved(dx, dy, cx) {
                    self.library_swipe_moved(dx, dy, false, window, cx);
                }
                false
            }
            Part::Fingers => self.pager_swipe_moved(dx, dy, cx) || self.library_swipe_moved(dx, dy, false, window, cx),
            Part::End { cancelled } => {
                let pager = self.end_pager_swipe(!cancelled, window, cx);
                let library = self.end_library_swipe(cx);
                if pager || library {
                    self.touch.end_taken();
                }
                pager || library
            }
            // What a swipe still moves after the fingers lifted moves nothing: the lift decided where it goes.
            Part::Inertia { taken } => taken,
            Part::Loose => self.library_swipe_moved(dx, dy, true, window, cx),
        }
    }

    /// Whether the Library follows the fingers now: pulled in over the first Space, or swiped back out.
    pub(super) fn library_follows_fingers(&self) -> bool {
        self.pager_swipe.as_ref().is_some_and(|swipe| swipe.pulls_library()) || self.library.follows_swipe()
    }
}
