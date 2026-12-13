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

/// X11 without a compositor draws transparent pixels black. Keep the video visible between controls, including
/// around round buttons. Round both edges at the display's scale so adjacent controls share a pixel boundary.
#[cfg(target_os = "linux")]
pub fn clip(window: &Window, controls: &[(gpui::Bounds<gpui::Pixels>, f32)]) -> bool {
    let Some(overlay) = overlay_view(window) else { return false };
    let physical = |n: gpui::Pixels| (f32::from(n) * window.scale_factor()).round() as i32;
    let mut rows = Vec::new();
    for (rect, radius) in controls {
        let x = physical(rect.origin.x);
        let y = physical(rect.origin.y);
        let width = physical(rect.origin.x + rect.size.width) - x;
        let height = physical(rect.origin.y + rect.size.height) - y;
        rounded_rows(&mut rows, [x, y, width, height], physical(gpui::px(*radius)));
    }
    openarc_native::overlay::clip(overlay as usize as u64, Some(&rows))
}

/// One rectangle for the middle and a pair of symmetric spans per corner row, sampled at pixel centers.
#[cfg(target_os = "linux")]
fn rounded_rows(rows: &mut Vec<[i32; 4]>, [x, y, w, h]: [i32; 4], radius: i32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let r = radius.clamp(0, w.min(h) / 2);
    for row in 0..r {
        let dy = (r - row) as f32 - 0.5;
        let inset = (r as f32 - ((r * r) as f32 - dy * dy).sqrt()).round() as i32;
        rows.push([x + inset, y + row, w - 2 * inset, 1]);
        rows.push([x + inset, y + h - 1 - row, w - 2 * inset, 1]);
    }
    if h > 2 * r {
        rows.push([x, y + r, w, h - 2 * r]);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::rounded_rows;

    #[test]
    fn bare_x11_preserves_video_outside_the_controls() {
        let mut rows = Vec::new();
        rounded_rows(&mut rows, [154, 76, 48, 48], 24);
        let covers = |x, y| rows.iter().any(|&[l, t, w, h]| x >= l && x < l + w && y >= t && y < t + h);
        for y in 75..=124 {
            for x in 153..=202 {
                let dx = x as f32 + 0.5 - 178.;
                let dy = y as f32 + 0.5 - 100.;
                assert_eq!(covers(x, y), dx * dx + dy * dy <= 24. * 24.);
            }
        }
        rows.clear();
        rounded_rows(&mut rows, [8, 146, 340, 20], 5);
        assert!(rows.contains(&[8, 151, 340, 10]));
    }
}
