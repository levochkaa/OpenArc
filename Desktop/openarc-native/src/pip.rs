//! Picture in Picture on macOS: the engine's video windows, which post their state and take commands as
//! notifications on the window (`shim/openarc_native_pip_mac.m`, docs/picture-in-picture.md), and the shell's
//! controls kept over them. A video window is named by its address, which nothing here reads once it is gone.

use std::ffi::{CStr, CString, c_char, c_void};

/// What a video window plays and offers, as the engine posts it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub visible: bool,
    pub closed: bool,
    pub playing: bool,
    pub ended: bool,
    pub play_pause: bool,
    pub playback_controls: bool,
    pub live: bool,
    pub muted: bool,
    pub mute_control: bool,
    pub previous_track: bool,
    pub next_track: bool,
    pub skip_ad: bool,
    pub microphone: bool,
    pub microphone_muted: bool,
    pub camera: bool,
    pub camera_on: bool,
    pub hang_up: bool,
    /// The site's address stays on screen until the window has been used.
    pub title_required: bool,
    /// The engine's own prompt is in the window and takes the clicks.
    pub prompt_shown: bool,
    pub position: f64,
    pub duration: f64,
    pub rate: f64,
    /// From 0 to 1, or none while unknown.
    pub volume: Option<f64>,
    /// Seconds between the engine taking `position` and the state reaching the shell.
    pub position_age: f64,
    pub natural_size: (f64, f64),
    pub source_title: String,
}

#[repr(C)]
struct RawState {
    visible: bool,
    closed: bool,
    playing: bool,
    ended: bool,
    play_pause: bool,
    playback_controls: bool,
    live: bool,
    muted: bool,
    mute_control: bool,
    previous_track: bool,
    next_track: bool,
    skip_ad: bool,
    microphone: bool,
    microphone_muted: bool,
    camera: bool,
    camera_on: bool,
    hang_up: bool,
    title_required: bool,
    prompt_shown: bool,
    has_volume: bool,
    position: f64,
    duration: f64,
    rate: f64,
    volume: f64,
    position_age: f64,
    natural_width: f64,
    natural_height: f64,
    source_title: *const c_char,
}

/// x, y, width and height in points from the primary screen's top left, as GPUI counts.
pub type Frame = (f64, f64, f64, f64);

unsafe extern "C" {
    fn oa_native_pip_observe(callback: extern "C" fn(*mut c_void, usize, *const RawState), context: *mut c_void);
    fn oa_native_pip_send(window: usize, command: *const c_char, has_value: bool, value: f64);
    fn oa_native_pip_frames(window: usize, frame: *mut f64, visible: *mut f64) -> bool;
    fn oa_native_pip_set_frame(window: usize, x: f64, y: f64, width: f64, height: f64, animate: bool);
    fn oa_native_pip_mouse_location(x: *mut f64, y: *mut f64);
    fn oa_native_pip_hide_cursor();
    fn oa_native_pip_attach(window: usize, overlay: *mut c_void);
    fn oa_native_pip_detach(window: usize, overlay: *mut c_void, forget: bool);
    fn oa_native_clear_window(view: *mut c_void);
    fn oa_native_set_window_alpha(view: *mut c_void, alpha: f64);
    fn oa_native_set_peek_page_background(view: *mut c_void, red: f32, green: f32, blue: f32);
    fn oa_native_prepare_peek(view: *mut c_void) -> bool;
    fn oa_native_present_peek(view: *mut c_void, frame: *const f64);
    fn oa_native_open_peek(view: *mut c_void, frames: *const [f64; 9], count: usize, duration: f64) -> bool;
    fn oa_native_peek_page_fade(view: *mut c_void, alpha: *const f64, count: usize, duration: f64) -> *mut c_void;
    fn oa_native_end_peek_page_fade(handle: *mut c_void);
    fn oa_native_make_key_window(view: *mut c_void);
}

type Callback = Box<dyn Fn(usize, State)>;

extern "C" fn state_changed(context: *mut c_void, window: usize, raw: *const RawState) {
    // SAFETY: the context is the callback `observe` leaked for the process; the state lives for this call.
    let (callback, raw) = unsafe { (&*(context as *const Callback), &*raw) };
    let source_title = if raw.source_title.is_null() {
        String::new()
    } else {
        // SAFETY: a NUL-terminated string alive for this call.
        unsafe { CStr::from_ptr(raw.source_title) }.to_string_lossy().into_owned()
    };
    callback(
        window,
        State {
            visible: raw.visible,
            closed: raw.closed,
            playing: raw.playing,
            ended: raw.ended,
            play_pause: raw.play_pause,
            playback_controls: raw.playback_controls,
            live: raw.live,
            muted: raw.muted,
            mute_control: raw.mute_control,
            previous_track: raw.previous_track,
            next_track: raw.next_track,
            skip_ad: raw.skip_ad,
            microphone: raw.microphone,
            microphone_muted: raw.microphone_muted,
            camera: raw.camera,
            camera_on: raw.camera_on,
            hang_up: raw.hang_up,
            title_required: raw.title_required,
            prompt_shown: raw.prompt_shown,
            position: raw.position,
            duration: raw.duration,
            rate: raw.rate,
            volume: raw.has_volume.then_some(raw.volume.max(0.)),
            position_age: raw.position_age,
            natural_size: (raw.natural_width, raw.natural_height),
            source_title,
        },
    );
}

/// Hands every video window's state to `callback` on the main thread, from now on. Once per process.
pub fn observe(callback: impl Fn(usize, State) + 'static) {
    let callback: Box<Callback> = Box::new(Box::new(callback));
    // SAFETY: the context is leaked for the process, as the observer lives for it.
    unsafe { oa_native_pip_observe(state_changed, Box::into_raw(callback).cast()) };
}

/// Sends `command` (`attach`, `playPause`, `seekTo`…) to the video window.
pub fn send(window: usize, command: &str, value: Option<f64>) {
    let Ok(command) = CString::new(command) else { return };
    // SAFETY: a live string; the shim checks the window is one it knows.
    unsafe { oa_native_pip_send(window, command.as_ptr(), value.is_some(), value.unwrap_or(0.)) };
}

/// The video window's frame and its screen's visible frame; none once it is gone.
pub fn frames(window: usize) -> Option<(Frame, Frame)> {
    let mut frame = [0f64; 4];
    let mut visible = [0f64; 4];
    // SAFETY: two arrays of four the shim writes into.
    unsafe { oa_native_pip_frames(window, frame.as_mut_ptr(), visible.as_mut_ptr()) }
        .then_some(((frame[0], frame[1], frame[2], frame[3]), (visible[0], visible[1], visible[2], visible[3])))
}

/// Moves and sizes the video window; the controls follow it.
pub fn set_frame(window: usize, frame: Frame, animate: bool) {
    // SAFETY: the shim checks the window is one it knows.
    unsafe { oa_native_pip_set_frame(window, frame.0, frame.1, frame.2, frame.3, animate) };
}

/// Where the pointer is, in GPUI's coordinates.
pub fn mouse_location() -> (f64, f64) {
    let (mut x, mut y) = (0., 0.);
    // SAFETY: two values the shim writes.
    unsafe { oa_native_pip_mouse_location(&mut x, &mut y) };
    (x, y)
}

/// Hides the pointer until it moves.
pub fn hide_cursor() {
    // SAFETY: no arguments; main thread.
    unsafe { oa_native_pip_hide_cursor() };
}

/// Keeps the window of `overlay` (a GPUI window's content view) over the video window, moving with it.
///
/// # Safety
/// `overlay` is the view of a live window, on the main thread.
pub unsafe fn attach(window: usize, overlay: *mut c_void) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_pip_attach(window, overlay) };
}

/// Takes the controls off the video window; `forget` when the controls window is being removed.
///
/// # Safety
/// `overlay` is the view of a live window, on the main thread.
pub unsafe fn detach(window: usize, overlay: *mut c_void, forget: bool) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_pip_detach(window, overlay, forget) };
}

/// Makes the window of `view` clear and borderless without the system's shadow, so only what it draws shows:
/// Picture in Picture's controls and Peek's card.
///
/// # Safety
/// `view` is the view of a live window, on the main thread.
pub unsafe fn clear_window(view: *mut c_void) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_clear_window(view) };
}

/// Sets the opacity of the window of `view`: at none it stays on screen, so the pages in it keep drawing.
///
/// # Safety
/// `view` is the view of a live window, on the main thread.
pub unsafe fn set_window_alpha(view: *mut c_void, alpha: f64) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_set_window_alpha(view, alpha) };
}

/// Backs the page of a transparent Peek panel with an opaque sRGB color while its document paints.
///
/// # Safety
/// `view` is the live page container of the card, on the main thread.
pub unsafe fn set_peek_page_background(view: *mut c_void, rgb: [f32; 3]) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_set_peek_page_background(view, rgb[0], rgb[1], rgb[2]) };
}

/// Checks for a common, untransformed layer for the card's controls and the native page.
///
/// # Safety
/// `view` is the GPUI view of a live Peek window, on the main thread.
pub unsafe fn prepare_peek(view: *mut c_void) -> bool {
    // SAFETY: as the caller promises.
    unsafe { oa_native_prepare_peek(view) }
}

/// The card's unscaled frame, scale, vertical shift, visible height, corner radius and opacity.
/// None restores the full window after the motion.
///
/// # Safety
/// `view` is the GPUI view of a live Peek window that passed [`prepare_peek`], on the main thread.
pub unsafe fn present_peek(view: *mut c_void, frame: Option<[f64; 9]>) {
    // SAFETY: the shim reads the values only during this call.
    unsafe { oa_native_present_peek(view, frame.as_ref().map_or(std::ptr::null(), |values| values.as_ptr())) };
}

/// Plays the sampled spring on the compositor until the next call to [`present_peek`].
///
/// # Safety
/// `view` must be a prepared live Peek view on the main thread.
pub unsafe fn open_peek(view: *mut c_void, frames: &[[f64; 9]], duration: f64) -> bool {
    // SAFETY: Core Animation copies all samples before this call returns.
    unsafe { oa_native_open_peek(view, frames.as_ptr(), frames.len(), duration) }
}

/// Dropping this guard interrupts only this card's animation, even if the page has been reused.
pub struct PeekPageFade(std::ptr::NonNull<c_void>);

impl Drop for PeekPageFade {
    fn drop(&mut self) {
        // SAFETY: the shim retained this cancellation block for us. The guard stays on the UI thread.
        unsafe { oa_native_end_peek_page_fade(self.0.as_ptr()) }
    }
}

/// Start the fade on the page behind the opening card.
///
/// # Safety
/// `view` must be the live page container on the main thread.
pub unsafe fn peek_page_fade(view: *mut c_void, alpha: &[f64], duration: f64) -> Option<PeekPageFade> {
    // SAFETY: Core Animation copies the samples synchronously. The block holds the layer weakly.
    let handle = unsafe { oa_native_peek_page_fade(view, alpha.as_ptr(), alpha.len(), duration) };
    std::ptr::NonNull::new(handle).map(PeekPageFade)
}

/// Makes the window of `view` the key window; a panel that does not activate leaves the app where it is.
///
/// # Safety
/// `view` is the view of a live window, on the main thread.
pub unsafe fn make_key_window(view: *mut c_void) {
    // SAFETY: as the caller promises.
    unsafe { oa_native_make_key_window(view) };
}
