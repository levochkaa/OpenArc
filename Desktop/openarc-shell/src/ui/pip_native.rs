//! Picture in Picture's controls on Windows and Linux: the Chrome engine's video windows report their state and take
//! commands through the embedding table (`openarc_embed.h`, version 12), and the shell keeps its controls' window
//! over the video window with `openarc_native::overlay`. The same calls as the Mac's `openarc_native::pip`, which
//! `ui/pip.rs` is written against; a video window is known by the number the engine gives it.

use std::{cell::RefCell, collections::HashMap, ffi::c_void};

use gpui::Window;
pub use openarc_chrome::embed::PipState as State;

/// x, y, width and height in DIPs from the screen's top left, as GPUI counts.
pub type Frame = (f64, f64, f64, f64);

thread_local! {
    /// Each video window's own handle (HWND, X11 window), from its last state.
    static NATIVE_WINDOWS: RefCell<HashMap<usize, u64>> = RefCell::new(HashMap::new());
    /// The controls' window kept over each video window.
    static OVERLAYS: RefCell<HashMap<usize, u64>> = RefCell::new(HashMap::new());
    /// The screen's pixels per DIP, measured on the video window as it was last followed.
    static SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.) };
}

/// Hands every video window's state to `callback` on the main thread, from now on. Once per process.
pub fn observe(callback: impl Fn(usize, State) + 'static) {
    openarc_chrome::embed::observe_picture_in_picture(move |window, state| {
        let video = window as usize;
        NATIVE_WINDOWS.with(|windows| {
            let mut windows = windows.borrow_mut();
            if state.closed {
                windows.remove(&video);
            } else if state.native_window != 0 {
                windows.insert(video, state.native_window);
            }
        });
        callback(video, state);
    });
}

/// Sends `command` (`attach`, `playPause`, `seekTo`…) to the video window.
pub fn send(video: usize, command: &str, value: Option<f64>) {
    openarc_chrome::embed::pip_command(video as u64, command, value);
}

/// The video window's frame and its screen's visible frame; none once it is gone.
pub fn frames(video: usize) -> Option<(Frame, Frame)> {
    openarc_chrome::embed::pip_frames(video as u64)
        .map(|(frame, area)| ((frame[0], frame[1], frame[2], frame[3]), (area[0], area[1], area[2], area[3])))
}

/// Moves and sizes the video window; the controls follow it ([`follow`]). Windows and Linux move it at once.
pub fn set_frame(video: usize, frame: Frame, _animate: bool) {
    openarc_chrome::embed::pip_set_frame(video as u64, [frame.0, frame.1, frame.2, frame.3]);
}

/// Where the pointer is, in DIPs as the frames count.
pub fn mouse_location() -> (f64, f64) {
    let scale = SCALE.with(std::cell::Cell::get).max(0.1);
    openarc_native::overlay::pointer().map_or((0., 0.), |(x, y)| (f64::from(x) / scale, f64::from(y) / scale))
}

/// Hides the pointer until it moves.
pub fn hide_cursor() {
    openarc_native::overlay::hide_cursor();
}

/// The handle `attach` and `detach` take for the controls' GPUI window.
pub fn overlay_view(window: &Window) -> Option<*mut c_void> {
    Some(crate::platform::native_window(window)).filter(|handle| !handle.is_null())
}

/// Keeps the window of `overlay` over the video window from the next [`follow`] on.
///
/// # Safety
/// `overlay` is the handle of a live window, on the main thread.
pub unsafe fn attach(video: usize, overlay: *mut c_void) {
    OVERLAYS.with(|overlays| overlays.borrow_mut().insert(video, overlay as usize as u64));
}

/// Takes the controls off the video window; `forget` when the controls window is being removed.
///
/// # Safety
/// `overlay` is the handle of a live window, on the main thread.
pub unsafe fn detach(video: usize, overlay: *mut c_void, forget: bool) {
    OVERLAYS.with(|overlays| overlays.borrow_mut().remove(&video));
    if !forget {
        openarc_native::overlay::hide(overlay as usize as u64);
    }
}

/// Puts the attached controls where the video window is now, over it: false once the video window is gone. Call it
/// outside any GPUI update of the controls' window: moving a window sends it messages at once.
pub fn follow(video: usize) -> bool {
    let Some(target) = NATIVE_WINDOWS.with(|windows| windows.borrow().get(&video).copied()) else { return false };
    let Some(overlay) = OVERLAYS.with(|overlays| overlays.borrow().get(&video).copied()) else { return true };
    match openarc_native::overlay::follow(overlay, target) {
        None => false,
        Some(None) => true,
        Some(Some(pixels)) => {
            if let Some((frame, _)) = frames(video)
                && frame.2 > 0.
            {
                SCALE.with(|scale| scale.set(f64::from(pixels[2]) / frame.2));
            }
            true
        }
    }
}

/// What the controls' window shows where the system cannot draw it clear (Linux without a compositing manager): its
/// controls' places, in points, while they show.
pub fn clip(window: &Window, controls: &[gpui::Bounds<gpui::Pixels>], shown: bool) {
    let Some(overlay) = overlay_view(window) else { return };
    let scale = window.scale_factor();
    let rects: Vec<[i32; 4]> = if shown {
        controls
            .iter()
            .map(|rect| {
                let (x, y) = (f32::from(rect.origin.x) * scale, f32::from(rect.origin.y) * scale);
                let (width, height) = (f32::from(rect.size.width) * scale, f32::from(rect.size.height) * scale);
                [x.floor() as i32, y.floor() as i32, width.ceil() as i32 + 1, height.ceil() as i32 + 1]
            })
            .collect()
    } else {
        Vec::new()
    };
    openarc_native::overlay::clip(overlay as usize as u64, Some(&rects));
}
