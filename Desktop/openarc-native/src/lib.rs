//! The platform views the GPUI shell puts pages in, for every engine (docs/gpui-shell.md).

#[cfg(target_os = "macos")]
pub mod agent;
#[cfg(not(target_os = "macos"))]
#[path = "agent_other.rs"]
pub mod agent;
#[cfg(windows)]
mod app_icon_windows;
#[cfg(any(windows, target_os = "linux", test))]
mod installed_icon;
#[cfg(not(target_os = "macos"))]
pub mod app_links;
pub mod bookmarks;
#[cfg(windows)]
mod credentials_windows;
#[cfg(target_os = "linux")]
mod default_browser_linux;
#[cfg(windows)]
mod default_browser_windows;
#[cfg(target_os = "linux")]
mod desktop_entry;
#[cfg(any(windows, target_os = "linux", test))]
mod file_previews;
#[cfg(windows)]
mod files_windows;
#[cfg(windows)]
pub use files_windows::single_link_file;
#[cfg(windows)]
#[path = "jump_list_windows.rs"]
pub mod jump_list;
#[cfg(windows)]
pub mod share_windows;
#[cfg(any(target_os = "linux", all(test, unix)))]
mod trash_linux;
#[cfg(windows)]
pub use default_browser_windows::app_id;
#[cfg(target_os = "macos")]
pub mod chat;
pub mod commands;
#[cfg(target_os = "macos")]
pub mod devtools;
#[cfg(not(target_os = "macos"))]
#[path = "devtools_other.rs"]
pub mod devtools;
pub mod idle;
pub mod intelligence;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod login_item;
pub mod microphone;
pub mod page_tools;
#[cfg(target_os = "macos")]
pub mod pip;
#[cfg(windows)]
pub mod plugin_sandbox;
#[cfg(target_os = "macos")]
pub mod plugins;
pub mod processes;
#[cfg(target_os = "linux")]
mod pulse;
pub mod screen_share;
pub mod settings;
#[cfg(any(windows, target_os = "linux", test))]
mod sound;
pub mod store_package;
#[cfg(any(windows, target_os = "linux"))]
pub use sound::play_capture_sound;
pub mod updates;
#[cfg(target_os = "macos")]
pub mod web_app;
#[cfg(not(target_os = "macos"))]
pub mod web_app_launcher;
pub mod writing_tools;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::pass_pointer_through;
#[cfg(target_os = "linux")]
pub use x11::{
    ALL_CORNERS, BlurBehind, PageHolder, blur_behind, client_origin, init_x11_threads, keyboard_is_elsewhere,
    return_popup_focus, set_blur_behind, stack_popup_owner, x11_compositing, x11_has_window_manager,
};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    PageContainer, caption_inset, cloak_window, drop_caption_frame, has_mica_backdrop, hide_window_frame, on_message_loop,
    order_window_back, pass_pointer_through, place_owned_popup, set_acrylic_backdrop, set_page_holes,
};

/// Whether a Control key is down now, whichever window or page has the keyboard (Windows, Linux): a page's own
/// window keeps the key's release from the shell. `None` where it can't tell.
pub fn control_down() -> Option<bool> {
    #[cfg(windows)]
    return windows::control_down();
    #[cfg(target_os = "linux")]
    return x11::control_down();
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}
mod http;
#[cfg(any(windows, target_os = "linux"))]
pub use http::plugin_request;
pub use http::{download, stream_request};
#[cfg(windows)]
pub use windows::{is_active_popup, reclaim_activation, show_page_preserving_popup, take_keyboard};

/// Windows and Linux: a window of the shell kept over another of the process's (Picture in Picture's controls over
/// the engine's video window), by their handles (HWND, X11 window).
#[cfg(any(windows, target_os = "linux"))]
pub mod overlay {
    /// Keeps `overlay` over `target`, at its place and size, without taking the activation: the target's frame on
    /// the screen in pixels while it shows, `Some(None)` while it exists unshown (the overlay hides too), `None` once
    /// it is gone. Call it from outside the overlay's own handlers: moving a window sends it messages at once.
    pub fn follow(overlay: u64, target: u64) -> Option<Option<[i32; 4]>> {
        #[cfg(windows)]
        // SAFETY: handles of this thread's windows, which the call checks are alive.
        return unsafe { super::windows::follow_window(overlay as usize as _, target as usize as _) };
        #[cfg(target_os = "linux")]
        return super::x11::follow_window(overlay, target);
    }

    pub fn hide(overlay: u64) {
        #[cfg(windows)]
        // SAFETY: as above.
        unsafe {
            super::windows::set_window_visible(overlay as usize as _, false)
        };
        #[cfg(target_os = "linux")]
        super::x11::set_window_visible(overlay, false);
    }

    /// Put a popup away or show it again without activating the app.
    pub fn set_visible(window: u64, visible: bool) {
        if window == 0 {
            return;
        }
        #[cfg(windows)]
        // Showing or hiding a window sends messages at once. Wait until GPUI has finished the update.
        super::windows::on_message_loop(move || {
            // SAFETY: this thread's popup, checked again in case it has since closed.
            unsafe { super::windows::set_window_visible(window as usize as _, visible) };
        });
        #[cfg(target_os = "linux")]
        super::x11::set_window_visible(window, visible);
    }

    /// The pointer's place on the screen, in pixels.
    pub fn pointer() -> Option<(i32, i32)> {
        #[cfg(windows)]
        return super::windows::pointer();
        #[cfg(target_os = "linux")]
        return super::x11::pointer();
    }

    /// Linux without a compositing manager: limits what `overlay` shows to `rects` (pixels in it), as X draws its
    /// clear pixels black there; `None` shows all of it. Returns whether to paint opaque backdrops inside the mask.
    pub fn clip(overlay: u64, rects: Option<&[[i32; 4]]>) -> bool {
        #[cfg(target_os = "linux")]
        return super::x11::clip_window(overlay, rects);
        #[cfg(windows)]
        {
            let _ = (overlay, rects);
            false
        }
    }

    /// Hides the pointer over the process's windows until it moves on (Windows); Linux keeps it.
    pub fn hide_cursor() {
        #[cfg(windows)]
        super::windows::hide_cursor();
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::c_void;

    unsafe extern "C" {
        pub fn oa_native_page_container_create() -> *mut c_void;
        pub fn oa_native_page_container_embed(container: *mut c_void, page_view: *mut c_void);
        pub fn oa_native_page_container_fit(container: *mut c_void);
        pub fn oa_native_release_view(view: *mut c_void);
        pub fn oa_native_order_window_back(view: *mut c_void);
        pub fn oa_native_covered_by_front_app(view: *mut c_void, x: f64, y: f64, width: f64, height: f64) -> f64;
        pub fn oa_native_screen_away() -> bool;
        pub fn oa_native_reduce_motion() -> bool;
        pub fn oa_native_order_windows_menu();
        pub fn oa_native_place_writing_tools();
        pub fn oa_native_leave_writing_tools();
        pub fn oa_native_window_number(view: *mut c_void) -> std::ffi::c_long;
        pub fn oa_native_window_number_at(x: f64, y: f64) -> std::ffi::c_long;
        pub fn oa_native_make_key_if_none(view: *mut c_void) -> bool;
        pub fn oa_native_set_app_appearance(preference: *const std::ffi::c_char);
        pub fn oa_native_send_message(path: *const std::ffi::c_char);
        pub fn oa_native_open_in_preview(path: *const std::ffi::c_char);
        pub fn oa_native_follow_appearance_preference();
        pub fn oa_native_symbol_png(
            name: *const std::ffi::c_char,
            point_size: f64,
            weight: f64,
            scale: f64,
            width: *mut f64,
            height: *mut f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_free(bytes: *mut c_void);
        pub fn oa_native_hide_window_buttons(view: *mut c_void);
        pub fn oa_native_allow_full_screen(view: *mut c_void);
        pub fn oa_native_exclude_from_windows_menu(view: *mut c_void);
        pub fn oa_native_keep_full_screen_after_center();
        pub fn oa_native_fetch(url: *const std::ffi::c_char, length: *mut usize) -> *mut u8;
        pub fn oa_native_request(
            method: *const std::ffi::c_char,
            url: *const std::ffi::c_char,
            headers: *const std::ffi::c_char,
            body: *const u8,
            body_length: usize,
            status: *mut i32,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_fetch_page(
            url: *const std::ffi::c_char,
            user_agent: *const std::ffi::c_char,
            accept: *const std::ffi::c_char,
            mime: *const std::ffi::c_char,
            limit: usize,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_popup_menu(
            view: *mut c_void,
            x: f64,
            y: f64,
            items: *const super::MenuEntry,
            count: i32,
            selected: i32,
        ) -> i32;
        pub fn oa_native_perform_close(view: *mut c_void);
        pub fn oa_native_ignore_mouse(view: *mut c_void);
        pub fn oa_native_watch_page_escape(
            view: *mut c_void,
            popup: bool,
            callback: extern "C" fn(*mut c_void, bool) -> bool,
            context: *mut c_void,
            destroy: extern "C" fn(*mut c_void),
        );
        pub fn oa_native_make_popover_window(view: *mut c_void);
        pub fn oa_native_make_utility_panel(view: *mut c_void);
        pub fn oa_native_popover_material(view: *mut c_void, tip: f64, arrow: f64, appearance: i32);
        pub fn oa_native_place_window(view: *mut c_void, x: f64, y: f64, width: f64, height: f64);
        pub fn oa_native_attach_child_window(parent: *mut c_void, child: *mut c_void);
        pub fn oa_native_refocus_within(view: *mut c_void);
        pub fn oa_native_set_view_alpha(view: *mut c_void, alpha: f64);
        pub fn oa_native_put_away_child_window(child: *mut c_void);
        pub fn oa_native_bring_back_child_window(parent: *mut c_void, child: *mut c_void);
        pub fn oa_native_can_present_sheet(view: *mut c_void) -> bool;
        pub fn oa_native_profile_name_sheet(
            view: *mut c_void,
            title: *const std::ffi::c_char,
            value: *const std::ffi::c_char,
            confirm: *const std::ffi::c_char,
            cancel: *const std::ffi::c_char,
            done: extern "C" fn(*mut c_void, *const std::ffi::c_char),
            context: *mut c_void,
        );
        pub fn oa_native_name_prompt(
            title: *const std::ffi::c_char,
            value: *const std::ffi::c_char,
            placeholder: *const std::ffi::c_char,
            confirm: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_char;
        pub fn oa_native_seconds_since_input() -> f64;
        pub fn oa_native_person_is_typing() -> bool;
        pub fn oa_native_copy_file(path: *const std::ffi::c_char);
        pub fn oa_native_space_creation_hero_png(scale: f64, length: *mut usize) -> *mut u8;
        pub fn oa_native_move_to_trash(path: *const std::ffi::c_char);
        pub fn oa_native_file_share_services(path: *const std::ffi::c_char) -> *mut std::ffi::c_char;
        pub fn oa_native_default_app_name(path: *const std::ffi::c_char) -> *mut std::ffi::c_char;
        pub fn oa_native_play_sound(path: *const std::ffi::c_char);
        pub fn oa_native_defaults_data(key: *const std::ffi::c_char, length: *mut usize) -> *mut u8;
        pub fn oa_native_set_defaults_data(key: *const std::ffi::c_char, bytes: *const u8, length: usize);
        pub fn oa_native_haptic_alignment();
        pub fn oa_native_haptic_level_change();
        pub fn oa_native_full_screen_shortcut();
        pub fn oa_native_leave_full_screen(view: *mut std::ffi::c_void);
        pub fn oa_native_prompt(
            title: *const std::ffi::c_char,
            value: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_char;
        pub fn oa_native_prompt_explained(
            title: *const std::ffi::c_char,
            message: *const std::ffi::c_char,
            value: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_char;
        pub fn oa_native_link_prompt(
            title: *const std::ffi::c_char,
            value: *const std::ffi::c_char,
            placeholder: *const std::ffi::c_char,
            confirm: *const std::ffi::c_char,
            remove: *const std::ffi::c_char,
            remove_last: i32,
            chosen: *mut i32,
        ) -> *mut std::ffi::c_char;
        pub fn oa_native_guard_touch_bar_finder();
        pub fn oa_native_on_quit_event(handle: extern "C" fn(*mut c_void), context: *mut c_void);
        pub fn oa_native_small_window_hot_key(pressed: extern "C" fn(*mut c_void), context: *mut c_void);
        pub fn oa_native_small_window_hot_key_registered() -> bool;
        pub fn oa_native_defaults_bool(key: *const std::ffi::c_char, fallback: bool) -> bool;
        pub fn oa_native_defaults_strings(key: *const std::ffi::c_char) -> *mut std::ffi::c_char;
        pub fn oa_native_is_picture(path: *const std::ffi::c_char, extension_only: bool) -> bool;
        pub fn oa_native_thumbnail_png(
            path: *const std::ffi::c_char,
            bytes: *const u8,
            count: usize,
            max_pixels: i32,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_file_icon_png(
            extension: *const std::ffi::c_char,
            points: f64,
            scale: f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_defaults_string(
            suite: *const std::ffi::c_char,
            key: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_char;
        pub fn oa_native_set_defaults_strings(key: *const std::ffi::c_char, lines: *const std::ffi::c_char);
        pub fn oa_native_quick_look_thumbnail_png(
            path: *const std::ffi::c_char,
            points: f64,
            scale: f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_preview_files(paths: *const std::ffi::c_char, selected: std::ffi::c_long);
        pub fn oa_native_set_space_preview(paths: *const std::ffi::c_char, selected: std::ffi::c_long);
        pub fn oa_native_set_defaults_bool(key: *const std::ffi::c_char, value: bool);
        pub fn oa_native_choice_sheet(
            view: *mut c_void,
            title: *const std::ffi::c_char,
            message: *const std::ffi::c_char,
            buttons: *const std::ffi::c_char,
            cancel: i32,
            destructive: i32,
            done: extern "C" fn(*mut c_void, i32),
            context: *mut c_void,
        );
        pub fn oa_native_confirm_sheet(
            view: *mut c_void,
            title: *const std::ffi::c_char,
            message: *const std::ffi::c_char,
            confirm: *const std::ffi::c_char,
            cancel: *const std::ffi::c_char,
            suppression: *const std::ffi::c_char,
            icon: *const std::ffi::c_char,
            destructive: bool,
            cancel_by_default: bool,
            done: extern "C" fn(*mut c_void, bool, bool),
            context: *mut c_void,
        );
        pub fn oa_native_share(
            view: *mut c_void,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            url: *const std::ffi::c_char,
        );
        pub fn oa_native_popover_appear(view: *mut c_void, x: f64, y: f64);
        pub fn oa_native_menu_appear(view: *mut c_void, x: f64, y: f64);
        pub fn oa_native_window_theme(
            view: *mut c_void,
            base: u32,
            theme: *const std::ffi::c_char,
            toward: *const std::ffi::c_char,
            progress: f32,
        ) -> bool;
        pub fn oa_native_window_backdrop(view: *mut c_void, blurred: bool, dark: bool);
        pub fn oa_native_material_view_create() -> *mut c_void;
        pub fn oa_native_material_view_set_dark(view: *mut c_void, dark: bool);
        pub fn oa_native_menu_disappear(view: *mut c_void, x: f64, y: f64);
        pub fn oa_native_dismiss_on_outside_click(
            view: *mut c_void,
            dismiss: extern "C" fn(*mut c_void),
            release: extern "C" fn(*mut c_void),
            context: *mut c_void,
        );
        pub fn oa_native_note_click(view: *mut c_void);
        pub fn oa_native_popover_disappear(view: *mut c_void, x: f64, y: f64, duration: f64);
        pub fn oa_native_show_certificates(
            view: *mut c_void,
            certificates: *const *const u8,
            lengths: *const usize,
            count: usize,
        );
    }
}

/// macOS: a view that holds one page, for GPUI to place as a native view. When GPUI focuses it, it gives
/// keyboard focus to the page's own view inside.
#[cfg(target_os = "macos")]
pub struct PageContainer(std::ptr::NonNull<std::ffi::c_void>);

#[cfg(target_os = "macos")]
impl PageContainer {
    pub fn new() -> Self {
        // SAFETY: returns a new retained NSView.
        let view = unsafe { ffi::oa_native_page_container_create() };
        Self(std::ptr::NonNull::new(view).expect("no page container"))
    }

    /// The NSView, retained by this container.
    pub fn view(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        self.0
    }

    /// Puts an engine's page view in the container, filling it.
    ///
    /// # Safety
    ///
    /// `page_view` must be a live NSView.
    pub unsafe fn embed(&self, page_view: *mut std::ffi::c_void) {
        // SAFETY: both views are live, on the main thread.
        unsafe { ffi::oa_native_page_container_embed(self.0.as_ptr(), page_view) }
    }

    /// Fits what an engine put into the container (the engine adds its view itself) to it.
    pub fn fit(&self) {
        // SAFETY: the view is alive while `self` is.
        unsafe { ffi::oa_native_page_container_fit(self.0.as_ptr()) }
    }
}

#[cfg(target_os = "macos")]
impl Default for PageContainer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
impl Drop for PageContainer {
    fn drop(&mut self) {
        // SAFETY: balances the retain from `new`.
        unsafe { ffi::oa_native_release_view(self.0.as_ptr()) }
    }
}

/// macOS: puts the window that holds `view` behind every other window without activating the app; it keeps
/// drawing as if shown.
///
/// # Safety
///
/// `view` must be a live NSView in a window.
#[cfg(target_os = "macos")]
pub unsafe fn order_window_back(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_order_window_back(view) }
}

/// macOS: how much of a rectangle of the view's window (points from the window's top left) the frontmost app's
/// windows cover, 0 to 1; 0 while this app is the frontmost one.
///
/// # Safety
///
/// `view` must be a live NSView.
#[cfg(target_os = "macos")]
pub unsafe fn covered_by_front_app(view: *mut std::ffi::c_void, x: f64, y: f64, width: f64, height: f64) -> f64 {
    // SAFETY: the caller vouches for the view; AppKit on the main thread.
    unsafe { ffi::oa_native_covered_by_front_app(view, x, y, width, height) }
}

/// macOS: whether nobody can look at the screen, locked or asleep.
#[cfg(target_os = "macos")]
pub fn screen_away() -> bool {
    // SAFETY: reads the session's record and the main display's state.
    unsafe { ffi::oa_native_screen_away() }
}

/// macOS: the app's appearance as Settings ▸ Appearance keeps it (`browser.settings.appearancePreference`: "system",
/// "light" or "dark"), on the app and its open windows, as the Mac app applies it. Elsewhere a no-op.
pub fn set_app_appearance(preference: &str) {
    #[cfg(target_os = "macos")]
    {
        let preference = std::ffi::CString::new(preference).unwrap_or_default();
        // SAFETY: the string lives through the call; AppKit on the main thread.
        unsafe { ffi::oa_native_set_app_appearance(preference.as_ptr()) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = preference;
}

/// macOS: Messages' compose window with the file at `path`. Elsewhere a no-op.
pub fn send_message(path: &str) {
    #[cfg(target_os = "macos")]
    {
        let path = std::ffi::CString::new(path).unwrap_or_default();
        // SAFETY: the string lives through the call; AppKit on the main thread.
        unsafe { ffi::oa_native_send_message(path.as_ptr()) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// macOS: opens the file at `path` in Preview, for its Markup. Elsewhere a no-op.
pub fn open_in_preview(path: &str) {
    #[cfg(target_os = "macos")]
    {
        let path = std::ffi::CString::new(path).unwrap_or_default();
        // SAFETY: the string lives through the call; AppKit on the main thread.
        unsafe { ffi::oa_native_open_in_preview(path.as_ptr()) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// macOS: applies the stored appearance setting and follows it from then on, also when another process (the
/// `defaults` tool) changes it. Call once on the main thread after the app starts. Elsewhere a no-op.
pub fn follow_appearance_preference() {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_native_follow_appearance_preference()
    }
}

/// macOS: lists the app's windows in the Window menu in the order they opened, after AppKit listed them anew for
/// menus just set. Elsewhere a no-op.
pub fn order_windows_menu() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; the shim works on the main queue.
    unsafe {
        ffi::oa_native_order_windows_menu()
    };
}

/// macOS: stops `place_writing_tools` for good, for an installed site's menus, where AppKit leaves Writing Tools at
/// the end of Edit. Elsewhere a no-op.
pub fn leave_writing_tools() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; called on the main thread.
    unsafe {
        ffi::oa_native_leave_writing_tools()
    };
}

/// macOS: puts the Edit menu's Writing Tools, which AppKit adds by itself, right after Find, as in the AppKit
/// interface's menu, for menus just set and whenever AppKit adds it again. Elsewhere a no-op.
pub fn place_writing_tools() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; the shim works on the main queue.
    unsafe {
        ffi::oa_native_place_writing_tools()
    };
}

/// macOS: the window number of the window holding `view` (an `NSView`).
///
/// # Safety
/// `view` is a live view, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn window_number(view: *mut std::ffi::c_void) -> i64 {
    // SAFETY: as the caller promises.
    i64::from(unsafe { ffi::oa_native_window_number(view) })
}

/// macOS: makes the window holding `view` (an `NSView`) key when none of the app's windows is, as AppKit makes the
/// next window key when the key one closes; true when it did. Elsewhere false: the system gives the keys itself.
///
/// # Safety
/// `view` is a live view, on the main thread.
pub unsafe fn make_key_if_none(view: *mut std::ffi::c_void) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises.
    return unsafe { ffi::oa_native_make_key_if_none(view) };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = view;
        false
    }
}

/// macOS: the number of the top window at a point in GPUI's coordinates, any app's, a child window counting as its
/// parent; 0 where none is.
#[cfg(target_os = "macos")]
pub fn window_number_at(x: f64, y: f64) -> i64 {
    // SAFETY: plain values; main thread.
    i64::from(unsafe { ffi::oa_native_window_number_at(x, y) })
}

/// macOS: where display `id` sits among the displays, `[x, y, width, height]` from the primary display's top left
/// with y down (`CGDisplayBounds`); none for a display that is gone, and none elsewhere.
pub fn display_frame(id: u32) -> Option<[f64; 4]> {
    #[cfg(target_os = "macos")]
    {
        #[repr(C)]
        struct Rect {
            x: f64,
            y: f64,
            width: f64,
            height: f64,
        }
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGDisplayBounds(display: u32) -> Rect;
        }
        // SAFETY: a plain query; an unknown display gives an empty rectangle.
        let rect = unsafe { CGDisplayBounds(id) };
        (rect.width > 0. && rect.height > 0.).then_some([rect.x, rect.y, rect.width, rect.height])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = id;
        None
    }
}

/// Whether the system asks for less motion: the chrome then changes at once instead of animating.
pub fn reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: reads a system setting.
        unsafe { ffi::oa_native_reduce_motion() }
    }
    #[cfg(windows)]
    {
        windows::client_area_animation_off()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // GNOME's org.gnome.desktop.interface enable-animations would need GSettings; none read yet.
        false
    }
}

/// macOS: an SF Symbol as a black PNG at `scale` pixels a point, and its size in points.
#[cfg(target_os = "macos")]
pub struct SymbolImage {
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
}

/// macOS: draws the system symbol `name` at `point_size` and `weight` (an `NSFontWeight`), or None when the
/// system has no such symbol.
#[cfg(target_os = "macos")]
pub fn symbol_image(name: &str, point_size: f64, weight: f64, scale: f64) -> Option<SymbolImage> {
    let name = std::ffi::CString::new(name).ok()?;
    let (mut width, mut height, mut length) = (0., 0., 0usize);
    // SAFETY: the out pointers are live; the bytes are freed below after the copy.
    let bytes = unsafe {
        ffi::oa_native_symbol_png(name.as_ptr(), point_size, weight, scale, &mut width, &mut height, &mut length)
    };
    if bytes.is_null() {
        return None;
    }
    // SAFETY: the layer returned `length` bytes it allocated.
    let png = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    // SAFETY: allocated by the layer with malloc.
    unsafe { ffi::oa_native_free(bytes.cast()) };
    Some(SymbolImage { png, width, height })
}

/// macOS: hides the system's window buttons of the window holding `view`.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn hide_window_buttons(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_hide_window_buttons(view) }
}

/// macOS: lets the window holding `view` go into full screen, which a window with its zoom button hidden no longer
/// offers by itself.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn allow_full_screen(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_allow_full_screen(view) }
}

/// macOS: leaves the window holding `view` out of the Window menu's list of windows.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn exclude_from_windows_menu(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_exclude_from_windows_menu(view) }
}

/// macOS: keeps the Window menu's Enter Full Screen right after the system's Fill and Center. Main thread only.
#[cfg(target_os = "macos")]
pub fn keep_full_screen_after_center() {
    // SAFETY: no arguments; the caller is on the main thread.
    unsafe { ffi::oa_native_keep_full_screen_after_center() }
}

/// macOS: closes the window holding `view` as its close button does.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn perform_close(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_perform_close(view) }
}

/// Fetches an address and waits for it (the system's URL loading on macOS; elsewhere `request` for a web address and
/// the address's own bytes for a `data:` one): the body of a successful answer. Call it off the main thread.
pub fn fetch(url: &str) -> Option<Vec<u8>> {
    if NO_NETWORK {
        return data_url_bytes(url).or_else(|| stand_in_suggestions(url));
    }
    #[cfg(target_os = "macos")]
    {
        let url = std::ffi::CString::new(url).ok()?;
        let mut length = 0usize;
        // SAFETY: the out pointer is live; the bytes are freed after the copy.
        let bytes = unsafe { ffi::oa_native_fetch(url.as_ptr(), &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the layer returned `length` bytes it allocated with malloc.
        let body = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(body)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(data) = data_url_bytes(url) {
            return Some(data);
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return None;
        }
        request("GET", url, &[], None).filter(|(status, _)| (200..300).contains(status)).map(|(_, body)| body)
    }
}

/// The bytes a `data:` address holds, base64 or percent-encoded, as the system's URL loading reads one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    let rest = url.get(..5).filter(|scheme| scheme.eq_ignore_ascii_case("data:")).map(|_| &url[5..])?;
    let (header, payload) = rest.split_once(',')?;
    let decoded = percent_decode(payload);
    if !header.to_ascii_lowercase().ends_with(";base64") {
        return Some(decoded);
    }
    let mut bytes = Vec::with_capacity(decoded.len() * 3 / 4);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in decoded {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        buffer = buffer << 6 | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    Some(bytes)
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (hex(index + 1), hex(index + 2))
        {
            out.push((high * 16 + low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    out
}

/// A windowless check asks nothing of the network: what it plays must be the same every time.
pub(crate) const NO_NETWORK: bool = cfg!(feature = "ui-check");

/// What the search engine suggests for a query in a windowless check: always the same.
fn stand_in_suggestions(url: &str) -> Option<Vec<u8>> {
    let (_, query) = url.split_once("suggestqueries.")?.1.split_once("&q=")?;
    let query = String::from_utf8(percent_decode(query)).ok()?;
    let ends: &[&str] = if query.contains("://") { &["business"] } else { &[" meaning", " near me"] };
    let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let suggested: Vec<String> = ends.iter().map(|end| quoted(&format!("{query}{end}"))).collect();
    Some(format!("[{},[{}]]", quoted(&query), suggested.join(",")).into_bytes())
}

/// Sends an HTTP request and waits for it, through the system's URL loading on macOS, WinHTTP on Windows and libcurl
/// on Linux: the answer's status and body, `None` when no answer came. Call it off the main thread.
pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Option<(u16, Vec<u8>)> {
    if NO_NETWORK {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let lines: Vec<String> = headers.iter().map(|(name, value)| format!("{name}: {value}")).collect();
        let [Ok(method), Ok(url), Ok(headers)] =
            [method, url, &lines.join("\n")].map(|text| std::ffi::CString::new(text.as_bytes()))
        else {
            return None;
        };
        let (body, body_length) = body.map_or((std::ptr::null(), 0), |body| (body.as_ptr(), body.len()));
        let (mut status, mut length) = (0i32, 0usize);
        // SAFETY: valid C strings, `body_length` readable bytes or NULL, and live out pointers; the answer's bytes are
        // freed after the copy.
        let bytes = unsafe {
            ffi::oa_native_request(
                method.as_ptr(),
                url.as_ptr(),
                headers.as_ptr(),
                body,
                body_length,
                &mut status,
                &mut length,
            )
        };
        let answer = if bytes.is_null() {
            Vec::new()
        } else {
            // SAFETY: the layer returned `length` bytes it allocated with malloc.
            let answer = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
            unsafe { ffi::oa_native_free(bytes.cast()) };
            answer
        };
        (status > 0).then(|| (status as u16, answer))
    }
    #[cfg(any(target_os = "linux", windows))]
    return http::request(method, url, headers, body);
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (method, url, headers, body);
        None
    }
}

/// Seconds since the last key, click, scroll or pointer move anywhere in the session (macOS); a long while elsewhere,
/// where nothing tells.
pub fn seconds_since_input() -> f64 {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; reads the session's input clock.
    return unsafe { ffi::oa_native_seconds_since_input() };
    #[cfg(not(target_os = "macos"))]
    f64::INFINITY
}

/// macOS: whether a key went down in the last second, or a mouse button is held, anywhere in the session.
#[cfg(target_os = "macos")]
pub fn person_is_typing() -> bool {
    // SAFETY: no arguments; reads the session's input clock.
    unsafe { ffi::oa_native_person_is_typing() }
}

/// Fetches a page as a browser would ask for it: its body when the answer succeeds, its type contains `mime` and it is
/// at most `limit` bytes. Call it off the main thread. Windows and Linux (WinHTTP, libcurl) tell the type from the
/// body's first bytes.
pub fn fetch_page(url: &str, user_agent: &str, accept: &str, mime: &str, limit: usize) -> Option<Vec<u8>> {
    if NO_NETWORK {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let strings = [url, user_agent, accept, mime].map(std::ffi::CString::new);
        let [Ok(url), Ok(user_agent), Ok(accept), Ok(mime)] = strings else { return None };
        let mut length = 0usize;
        // SAFETY: valid C strings and a live out pointer; the bytes are freed after the copy.
        let bytes = unsafe {
            ffi::oa_native_fetch_page(
                url.as_ptr(),
                user_agent.as_ptr(),
                accept.as_ptr(),
                mime.as_ptr(),
                limit,
                &mut length,
            )
        };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the layer returned `length` bytes it allocated with malloc.
        let body = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(body)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return None;
        }
        let (status, body) = request("GET", url, &[("User-Agent", user_agent), ("Accept", accept)], None)?;
        let wanted = mime.to_ascii_lowercase();
        ((200..300).contains(&status)
            && !body.is_empty()
            && body.len() <= limit
            && (wanted.is_empty() || sniffed_type(&body).contains(&wanted)))
        .then_some(body)
    }
}

/// The type of a fetched body by its first bytes, for [`fetch_page`] where the answer's own type is not at hand.
#[cfg(not(target_os = "macos"))]
fn sniffed_type(body: &[u8]) -> &'static str {
    let start = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
    let start = &start[start.iter().position(|byte| !byte.is_ascii_whitespace()).unwrap_or(start.len())..];
    if start.starts_with(b"\x89PNG") {
        "image/png"
    } else if start.starts_with(b"\xFF\xD8") {
        "image/jpeg"
    } else if start.starts_with(b"GIF8") {
        "image/gif"
    } else if start.len() > 12 && start.starts_with(b"RIFF") && &start[8..12] == b"WEBP" {
        "image/webp"
    } else if start.starts_with(b"<") {
        "text/html"
    } else {
        "application/octet-stream"
    }
}

/// An item of a context menu, as the shim takes it.
#[repr(C)]
pub struct MenuEntry {
    title: *const std::ffi::c_char,
    depth: i32,
    enabled: bool,
    checked: bool,
    key: *const std::ffi::c_char,
    modifiers: u32,
    symbol: *const std::ffi::c_char,
    share_url: *const std::ffi::c_char,
    share_subject: *const std::ffi::c_char,
    header: bool,
    share_file: *const std::ffi::c_char,
    share_service: *const std::ffi::c_char,
    alternate: bool,
    image: *const u8,
    image_length: usize,
}

/// A menu item's shortcut keys, as the shim takes them.
pub mod modifiers {
    pub const COMMAND: u32 = 1;
    pub const SHIFT: u32 = 2;
    pub const OPTION: u32 = 4;
    pub const CONTROL: u32 = 8;
}

/// A context menu's item, as [`popup_menu`] takes it: `depth` nests it under the last item one level up.
#[derive(Clone, Debug, Default)]
pub struct MenuItem {
    /// None for a separator.
    pub title: Option<String>,
    pub depth: i32,
    pub enabled: bool,
    pub checked: bool,
    /// The shortcut it shows: a key and [`modifiers`].
    pub shortcut: Option<(String, u32)>,
    /// The shortcut is the platform's own already. Without this Windows and Linux take it for the Mac's and show
    /// theirs in its place.
    pub own_shortcut: bool,
    /// An SF Symbol shown as its image.
    pub symbol: Option<String>,
    /// A picture (PNG) shown as its image at 16 pt, such as a page's icon.
    pub image: Option<Vec<u8>>,
    /// Makes it a submenu of the system's sharing services for this address, with this subject. A service chosen
    /// shares there and then.
    pub share: Option<(String, String)>,
    /// Makes it a section header over the items after it, as `NSMenuItem.sectionHeader` shows one.
    pub header: bool,
    /// Makes it a sharing service (its name, from [`file_share_services`]) for the file at this path, with the
    /// service's image. Chosen, it shares there and then.
    pub share_file: Option<(String, String)>,
    /// Makes it the item before it while Option (Alt) is held, as `NSMenuItem.isAlternate` shows one.
    pub alternate: bool,
}

impl MenuItem {
    pub fn new(title: impl Into<String>, enabled: bool) -> Self {
        Self { title: Some(title.into()), enabled, ..Self::default() }
    }

    pub fn separator() -> Self {
        Self::default()
    }

    pub fn nested(mut self, depth: i32) -> Self {
        self.depth = depth;
        self
    }

    pub fn shortcut(mut self, key: &str, modifiers: u32) -> Self {
        self.shortcut = Some((key.to_owned(), modifiers));
        self
    }

    pub fn symbol(mut self, name: &str) -> Self {
        self.symbol = Some(name.to_owned());
        self
    }

    pub fn image(mut self, png: Vec<u8>) -> Self {
        self.image = Some(png);
        self
    }

    /// Shown in place of the item before it while Option (Alt) is held.
    pub fn alternate(mut self) -> Self {
        self.alternate = true;
        self
    }

    /// A section header over the items after it.
    pub fn header(title: impl Into<String>) -> Self {
        Self { title: Some(title.into()), header: true, ..Self::default() }
    }
}

/// macOS: shows a native context menu at a point of `view` (points from its top left) and waits for the person's
/// choice: the index of the chosen item.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn popup_menu(
    view: *mut std::ffi::c_void,
    x: f64,
    y: f64,
    items: &[MenuItem],
    selected: Option<usize>,
) -> Option<usize> {
    use std::ffi::CString;
    let text = |value: Option<&str>| value.and_then(|value| CString::new(value).ok());
    let pointer = |value: &Option<CString>| value.as_ref().map_or(std::ptr::null(), |value| value.as_ptr());
    // Kept alive until the call returns.
    let strings: Vec<[Option<CString>; 7]> = items
        .iter()
        .map(|item| {
            [
                text(item.title.as_deref()),
                text(item.shortcut.as_ref().map(|(key, _)| key.as_str())),
                text(item.symbol.as_deref()),
                text(item.share.as_ref().map(|(url, _)| url.as_str())),
                text(item.share.as_ref().map(|(_, subject)| subject.as_str())),
                text(item.share_file.as_ref().map(|(path, _)| path.as_str())),
                text(item.share_file.as_ref().map(|(_, service)| service.as_str())),
            ]
        })
        .collect();
    let entries: Vec<MenuEntry> = items
        .iter()
        .zip(&strings)
        .map(|(item, [title, key, symbol, share_url, share_subject, share_file, share_service])| MenuEntry {
            title: pointer(title),
            depth: item.depth,
            enabled: item.enabled,
            checked: item.checked,
            key: pointer(key),
            modifiers: item.shortcut.as_ref().map_or(0, |(_, modifiers)| *modifiers),
            symbol: pointer(symbol),
            share_url: pointer(share_url),
            share_subject: pointer(share_subject),
            header: item.header,
            share_file: pointer(share_file),
            share_service: pointer(share_service),
            alternate: item.alternate,
            image: item.image.as_ref().map_or(std::ptr::null(), |image| image.as_ptr()),
            image_length: item.image.as_ref().map_or(0, Vec::len),
        })
        .collect();
    // SAFETY: the entries and their strings outlive the call; the caller vouches for the view.
    let chosen = unsafe {
        ffi::oa_native_popup_menu(view, x, y, entries.as_ptr(), entries.len() as i32, selected.map_or(-1, |i| i as i32))
    };
    usize::try_from(chosen).ok()
}

/// A browser only monitors its page. A transient extension panel owns Escape throughout the window.
#[cfg(target_os = "macos")]
pub enum EscapeScope {
    Page,
    ExtensionPopup,
}

/// macOS: offer plain Escape to `handle` before the page sees it. Its argument indicates that the
/// previous press targeted the same page. Returning true consumes the event.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn watch_page_escape(
    view: *mut std::ffi::c_void,
    scope: EscapeScope,
    handle: impl Fn(bool) -> bool + 'static,
) {
    type Handle = Box<dyn Fn(bool) -> bool>;
    extern "C" fn call(context: *mut std::ffi::c_void, same_page: bool) -> bool {
        // SAFETY: the window's handler owns the box and calls it only on the main thread.
        let handle = unsafe { &*context.cast::<Handle>() };
        handle(same_page)
    }
    extern "C" fn destroy(context: *mut std::ffi::c_void) {
        // SAFETY: the shim returns the original allocation once, including on registration failure.
        drop(unsafe { Box::from_raw(context.cast::<Handle>()) });
    }
    let handle: Box<Handle> = Box::new(Box::new(handle));
    // SAFETY: the caller vouches for the view. The shim takes ownership of the callback.
    unsafe {
        ffi::oa_native_watch_page_escape(
            view,
            matches!(scope, EscapeScope::ExtensionPopup),
            call,
            Box::into_raw(handle).cast(),
            destroy,
        )
    }
}

/// macOS: the window of `view` never takes the pointer, as a tooltip's panel.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn ignore_mouse(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_ignore_mouse(view) }
}

/// macOS: makes the window holding `view` a popover's: borderless, with the system's shadow around what it draws.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn make_popover_window(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_make_popover_window(view) }
}

/// macOS: makes the panel holding `view` a utility panel: its small title bar, at the normal level, taking keys only
/// when a control needs them and never activating the app.
///
/// # Safety
///
/// `view` must be a live NSView in an `NSPanel`, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn make_utility_panel(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_make_utility_panel(view) }
}

/// macOS: puts the system popover's material (the glass `NSPopover` shows on macOS 26) behind what a popover's
/// window draws, in its card's outline with an arrow `arrow` points tall at its top, the tip `tip` points from the
/// leading edge (none without a tip); `dark` picks the material's appearance, none follows the app's.
///
/// # Safety
///
/// `view` must be a live NSView in a window made with [`make_popover_window`], on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn popover_material(view: *mut std::ffi::c_void, tip: Option<f64>, arrow: f64, dark: Option<bool>) {
    let appearance = dark.map_or(-1, i32::from);
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_popover_material(view, tip.unwrap_or(-1.), arrow, appearance) }
}

/// macOS: the system's share picker for `url` below the rect `bounds` (x, y, width, height in points from the view's
/// top left) of `view`.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn share(view: *mut std::ffi::c_void, bounds: (f64, f64, f64, f64), url: &str) {
    let url = std::ffi::CString::new(url).unwrap_or_default();
    // SAFETY: the caller vouches for the view; the string lives through the call.
    unsafe { ffi::oa_native_share(view, bounds.0, bounds.1, bounds.2, bounds.3, url.as_ptr()) }
}

/// macOS: shows a popover's window as a popover appears: it fades in while what it draws grows from the point `x`,
/// `y` (its arrow's tip, points from the window's top left) on a spring.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn popover_appear(view: *mut std::ffi::c_void, x: f64, y: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_popover_appear(view, x, y) }
}

/// Paint the Space below both native and GPU content. A zero alpha selects the window material.
///
/// # Safety
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn window_theme(view: *mut std::ffi::c_void, base: u32, theme: &str, toward: &str, progress: f32) -> bool {
    let theme = std::ffi::CString::new(theme).unwrap_or_default();
    let toward = std::ffi::CString::new(toward).unwrap_or_default();
    // SAFETY: the caller vouches for the view. The strings are borrowed only for the call.
    unsafe { ffi::oa_native_window_theme(view, base, theme.as_ptr(), toward.as_ptr(), progress) }
}

/// macOS: puts what lies behind the window holding `view` under what it draws, blurred with the material the AppKit
/// interface's window background takes (the HUD window's in the dark, the sidebar's in the light, with their tint),
/// or takes it away. The window is to be transparent while it shows.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn window_backdrop(view: *mut std::ffi::c_void, blurred: bool, dark: bool) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_window_backdrop(view, blurred, dark) }
}

/// macOS: a view of the window's blurred background alone, the material `window_backdrop` puts behind the window, for
/// a panel floating over the page; released with the handle.
#[cfg(target_os = "macos")]
pub struct MaterialView(std::ptr::NonNull<std::ffi::c_void>);

#[cfg(target_os = "macos")]
impl MaterialView {
    pub fn new() -> Self {
        // SAFETY: the shim returns a new retained view.
        let view = unsafe { ffi::oa_native_material_view_create() };
        Self(std::ptr::NonNull::new(view).expect("a material view"))
    }

    pub fn view(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        self.0
    }

    /// The window's material in the dark (the HUD window's) or the light (the sidebar's).
    pub fn set_dark(&self, dark: bool) {
        // SAFETY: the handle's own view, on the main thread.
        unsafe { ffi::oa_native_material_view_set_dark(self.0.as_ptr(), dark) }
    }
}

#[cfg(target_os = "macos")]
impl Default for MaterialView {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
impl Drop for MaterialView {
    fn drop(&mut self) {
        // SAFETY: the view was retained for this handle.
        unsafe { ffi::oa_native_release_view(self.0.as_ptr()) }
    }
}

/// macOS: shows a floating menu's window as `BrowserFloatingMenu` opens: it fades in over 0.05 s while what it draws
/// grows from 0.95 around its tail at `x`, `y` (points from the window's top left) over 0.1 s; at once with Reduce
/// Motion.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn menu_appear(view: *mut std::ffi::c_void, x: f64, y: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_menu_appear(view, x, y) }
}

/// macOS: takes a floating menu's window away as `BrowserFloatingMenu` closes: it shrinks to 0.95 around its tail
/// and fades over 0.07 s; the window stays until the caller removes it.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn menu_disappear(view: *mut std::ffi::c_void, x: f64, y: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_menu_disappear(view, x, y) }
}

/// macOS: runs `dismiss` once on what closes a transient popover: a click in another of the app's windows, Escape
/// (which it keeps from the page), or the app going to the background; never once the popover's window has closed.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn dismiss_on_outside_click(view: *mut std::ffi::c_void, dismiss: impl FnOnce() + 'static) {
    type Dismiss = Option<Box<dyn FnOnce()>>;
    extern "C" fn run(context: *mut std::ffi::c_void) {
        // SAFETY: the box made below, alive until `release`.
        let dismiss = unsafe { &mut *context.cast::<Dismiss>() };
        if let Some(dismiss) = dismiss.take() {
            dismiss();
        }
    }
    extern "C" fn release(context: *mut std::ffi::c_void) {
        // SAFETY: the box made below, handed back once.
        drop(unsafe { Box::from_raw(context.cast::<Dismiss>()) });
    }
    let context: Box<Dismiss> = Box::new(Some(Box::new(dismiss)));
    // SAFETY: the caller vouches for the view; the box comes back once through `release`.
    unsafe { ffi::oa_native_dismiss_on_outside_click(view, run, release, Box::into_raw(context).cast()) }
}

/// macOS: a click sent to the window inside the app: the popovers of [`dismiss_on_outside_click`] outside it go.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn note_click(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_note_click(view) }
}

/// macOS: takes a popover's window away as a popover closes, shrinking toward `x`, `y` and fading over `duration`
/// seconds; the window stays until the caller removes it.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn popover_disappear(view: *mut std::ffi::c_void, x: f64, y: f64, duration: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_popover_disappear(view, x, y, duration) }
}

/// macOS: the system's certificate panel as a sheet on the window of `view`, for a chain of DER certificates, leaf
/// first.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn show_certificates(view: *mut std::ffi::c_void, chain: &[Vec<u8>]) {
    let pointers: Vec<*const u8> = chain.iter().map(|certificate| certificate.as_ptr()).collect();
    let lengths: Vec<usize> = chain.iter().map(Vec::len).collect();
    // SAFETY: the caller vouches for the view; the certificates live through the call.
    unsafe { ffi::oa_native_show_certificates(view, pointers.as_ptr(), lengths.as_ptr(), chain.len()) }
}

/// macOS: places the window holding `view` at `x`, `y` (its top left, in points from the primary screen's top left,
/// as GPUI counts) with `width` by `height`, keeping its top where it is put as it grows. It moves once the current
/// event is handled.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn place_window(view: *mut std::ffi::c_void, x: f64, y: f64, width: f64, height: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_place_window(view, x, y, width, height) }
}

/// macOS: the view's opacity, a page inside it included.
///
/// # Safety
///
/// A live NSView, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn set_view_alpha(view: *mut std::ffi::c_void, alpha: f64) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_set_view_alpha(view, alpha) }
}

/// macOS: the view inside `view` that has the keyboard takes it again, as if it had just come to it.
///
/// # Safety
///
/// A live NSView, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn refocus_within(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_refocus_within(view) }
}

/// macOS: keeps the window holding `child` over the one holding `parent`, moving with it.
///
/// # Safety
///
/// Both must be live NSViews in windows, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn attach_child_window(parent: *mut std::ffi::c_void, child: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the views.
    unsafe { ffi::oa_native_attach_child_window(parent, child) }
}

/// macOS: takes the window holding `child` off the screen and away from its parent window, keeping it.
///
/// # Safety
///
/// A live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn put_away_child_window(child: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_put_away_child_window(child) }
}

/// macOS: shows the window holding `child` put away by [`put_away_child_window`] over the one holding `parent`
/// again, its child, as the key window without bringing the app forward.
///
/// # Safety
///
/// Both must be live NSViews in windows, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn bring_back_child_window(parent: *mut std::ffi::c_void, child: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the views.
    unsafe { ffi::oa_native_bring_back_child_window(parent, child) }
}

/// macOS: asks for a name in a modal alert with `confirm` and Cancel, showing `placeholder` while the field is empty:
/// the text as typed, empty when left so, `None` when cancelled; `None` elsewhere. It runs its own event loop: call it
/// outside any GPUI update.
pub fn name_prompt(title: &str, value: &str, placeholder: &str, confirm: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let text = |value: &str| std::ffi::CString::new(value).ok();
        let (title, value, placeholder, confirm) = (text(title)?, text(value)?, text(placeholder)?, text(confirm)?);
        // SAFETY: valid C strings; the answer is a string the shim allocated, ours to free.
        let answer = unsafe {
            ffi::oa_native_name_prompt(title.as_ptr(), value.as_ptr(), placeholder.as_ptr(), confirm.as_ptr())
        };
        if answer.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let typed = unsafe { std::ffi::CStr::from_ptr(answer) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(answer.cast()) };
        Some(typed)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, value, placeholder, confirm);
        None
    }
}

/// Whether Settings can present a sheet now without displacing another one.
///
/// # Safety
/// `view` must be a live NSView on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn can_present_sheet(view: *mut std::ffi::c_void) -> bool {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_can_present_sheet(view) }
}

/// Answers with the text as typed or None if the sheet or its window went away.
///
/// # Safety
/// `view` must be a live NSView on the main thread for the duration of this call.
#[cfg(target_os = "macos")]
pub unsafe fn profile_name_sheet(
    view: *mut std::ffi::c_void,
    title: &str,
    value: &str,
    confirm: &str,
    cancel: &str,
    done: impl FnOnce(Option<String>) + 'static,
) {
    use std::ffi::{CStr, CString, c_char, c_void};
    type Reply = Box<dyn FnOnce(Option<String>)>;
    extern "C" fn finish(context: *mut c_void, text: *const c_char) {
        // SAFETY: the shim returns the box once and lends a NUL-terminated string through the callback.
        let done = unsafe { Box::from_raw(context.cast::<Reply>()) };
        done((!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()));
    }
    let [Ok(title), Ok(value), Ok(confirm), Ok(cancel)] = [title, value, confirm, cancel].map(CString::new) else {
        return done(None);
    };
    let reply: Reply = Box::new(done);
    // SAFETY: the caller vouches for the view. The shim copies the strings and calls finish exactly once.
    unsafe {
        ffi::oa_native_profile_name_sheet(
            view,
            title.as_ptr(),
            value.as_ptr(),
            confirm.as_ptr(),
            cancel.as_ptr(),
            finish,
            Box::into_raw(Box::new(reply)).cast(),
        );
    }
}

/// macOS: the Space creation page's picture as PNG bytes, 80 × 52 pt at `scale`.
pub fn space_creation_hero_png(scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0usize;
        // SAFETY: an out-parameter; the bytes are ours to free.
        let bytes = unsafe { ffi::oa_native_space_creation_hero_png(scale, &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the shim returned `length` bytes it allocated.
        let png = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        // SAFETY: allocated by the shim with malloc.
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = scale;
        None
    }
}

/// Puts the file at `path` on the clipboard as a file, as the file manager's Copy does: macOS with its image for a
/// picture, Windows as a dropped file (`CF_HDROP`); Linux has no such clipboard entry here. Returns whether it could.
pub fn copy_file(path: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let Ok(path) = std::ffi::CString::new(path) else { return false };
        // SAFETY: a valid C string, on the main thread.
        unsafe { ffi::oa_native_copy_file(path.as_ptr()) };
        true
    }
    #[cfg(windows)]
    {
        files_windows::copy_file(path)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = path;
        false
    }
}

/// Windows: drags the file at `path` out of the window `window` (an HWND) while the left button is held, into pages
/// and other apps; false where it cannot (the Mac drags from its view, `page_tools::begin_file_drag`).
pub fn drag_file_out(window: *mut std::ffi::c_void, path: &str) -> bool {
    #[cfg(windows)]
    {
        files_windows::drag_file(window, path)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, path);
        false
    }
}

/// Whether [`copy_file`] puts a file on this system's clipboard.
pub const COPIES_FILES: bool = cfg!(any(target_os = "macos", windows));

/// macOS: plays the sound file at `path`, as `NSSound` does, without waiting for it.
#[cfg(target_os = "macos")]
pub fn play_sound(path: &str) {
    if let Ok(path) = std::ffi::CString::new(path) {
        // SAFETY: a valid C string, copied by the call.
        unsafe { ffi::oa_native_play_sound(path.as_ptr()) };
    }
}

/// Moves the file at `path` to the Trash (macOS), the Recycle Bin (Windows) or the home's trash of the freedesktop
/// specification (Linux). Returns whether the system can (macOS) or did (Windows, Linux).
pub fn move_to_trash(path: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let Ok(path) = std::ffi::CString::new(path) else { return false };
        // SAFETY: a valid C string; the workspace recycles it on its own queue.
        unsafe { ffi::oa_native_move_to_trash(path.as_ptr()) };
        true
    }
    #[cfg(windows)]
    {
        files_windows::recycle(path)
    }
    #[cfg(target_os = "linux")]
    {
        trash_linux::trash(std::path::Path::new(path)).is_ok()
    }
}

/// macOS: the ways to send the file at `path` from the downloads tray, Messages and AirDrop where they can take it: each
/// service's name (for [`MenuItem::share_file`]) and its menu title. None elsewhere.
pub fn file_share_services(path: &str) -> Vec<(String, String)> {
    #[cfg(target_os = "macos")]
    if let Ok(path) = std::ffi::CString::new(path) {
        // SAFETY: a valid C string; the answer is a string the shim allocated, ours to free.
        let lines = unsafe { ffi::oa_native_file_share_services(path.as_ptr()) };
        if lines.is_null() {
            return Vec::new();
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(lines) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(lines.cast()) };
        return text
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(name, title)| (name.to_owned(), title.to_owned()))
            .collect();
    }
    let _ = path;
    Vec::new()
}

/// The name of the app that opens the file at `path` by default ("Preview", "Photos"), from the system's file
/// associations on macOS and Windows; none on Linux or when no app claims it.
pub fn default_app_name(path: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let path = std::ffi::CString::new(path).ok()?;
        // SAFETY: a valid C string; the answer is a string the shim allocated, ours to free.
        let name = unsafe { ffi::oa_native_default_app_name(path.as_ptr()) };
        if name.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(name.cast()) };
        Some(text)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW};
        let extension = std::path::Path::new(path).extension()?.to_string_lossy().into_owned();
        let key: Vec<u16> = format!(".{extension}").encode_utf16().chain(Some(0)).collect();
        let mut name = [0u16; 260];
        let mut length = name.len() as u32;
        // SAFETY: a NUL-terminated key and a buffer of `length` characters.
        let result = unsafe {
            AssocQueryStringW(
                ASSOCF_INIT_IGNOREUNKNOWN,
                ASSOCSTR_FRIENDLYAPPNAME,
                key.as_ptr(),
                std::ptr::null(),
                name.as_mut_ptr(),
                &mut length,
            )
        };
        if result != 0 {
            return None;
        }
        let end = name.iter().position(|&unit| unit == 0).unwrap_or(name.len());
        let text = String::from_utf16_lossy(&name[..end]);
        (!text.is_empty()).then_some(text)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = path;
        None
    }
}

/// The system offset east of UTC, in seconds. The system zone includes the daylight saving rules for the instant.
pub fn utc_offset_seconds() -> i64 {
    utc_offset_seconds_at(jiff::Timestamp::now().as_second())
}

/// A past date can have a different offset from today's, even in the same time zone.
pub fn utc_offset_seconds_at(unix_seconds: i64) -> i64 {
    jiff::Timestamp::from_second(unix_seconds)
        .map(|instant| i64::from(jiff::tz::TimeZone::system().to_offset(instant).seconds()))
        .unwrap_or_default()
}

/// macOS: the data the app's defaults hold under `key` (`NSUserDefaults`), as the AppKit interface stores it.
pub fn defaults_data(key: &str) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let key = std::ffi::CString::new(key).ok()?;
        let mut length = 0usize;
        // SAFETY: a valid C string and an out-parameter; the bytes are ours to free.
        let bytes = unsafe { ffi::oa_native_defaults_data(key.as_ptr(), &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the shim returned `length` bytes it allocated.
        let data = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        // SAFETY: allocated by the shim with malloc.
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(data)
    }
    #[cfg(not(target_os = "macos"))]
    match settings::file::get(key) {
        Some(settings::file::Value::Data(data)) => Some(data),
        _ => None,
    }
}

/// macOS: stores `data` in the app's defaults under `key`; `None` removes it.
pub fn set_defaults_data(key: &str, data: Option<&[u8]>) {
    #[cfg(target_os = "macos")]
    if let Ok(key) = std::ffi::CString::new(key) {
        let (bytes, length) = data.map_or((std::ptr::null(), 0), |data| (data.as_ptr(), data.len()));
        // SAFETY: a valid C string and `length` readable bytes or NULL.
        unsafe { ffi::oa_native_set_defaults_data(key.as_ptr(), bytes, length) };
    }
    #[cfg(not(target_os = "macos"))]
    settings::file::set(key, data.map(|data| settings::file::Value::Data(data.to_vec())));
}

/// macOS: the app's defaults' flag under `key`, or `fallback` when it has none (and elsewhere).
pub fn defaults_bool(key: &str, fallback: bool) -> bool {
    #[cfg(target_os = "macos")]
    if let Ok(key) = std::ffi::CString::new(key) {
        // SAFETY: a valid C string.
        return unsafe { ffi::oa_native_defaults_bool(key.as_ptr(), fallback) };
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(settings::file::Value::Flag(value)) = settings::file::get(key) {
        return value;
    }
    let _ = key;
    fallback
}

/// macOS: sets the app's defaults' flag under `key`.
pub fn set_defaults_bool(key: &str, value: bool) {
    #[cfg(target_os = "macos")]
    if let Ok(key) = std::ffi::CString::new(key) {
        // SAFETY: a valid C string.
        unsafe { ffi::oa_native_set_defaults_bool(key.as_ptr(), value) };
    }
    #[cfg(not(target_os = "macos"))]
    settings::file::set(key, Some(settings::file::Value::Flag(value)));
}

/// macOS: the app's defaults' list of strings under `key`, as the AppKit interface stores a set; empty elsewhere.
pub fn defaults_strings(key: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    if let Ok(key) = std::ffi::CString::new(key) {
        // SAFETY: a valid C string; the shim returns a string it allocated, ours to free.
        let lines = unsafe { ffi::oa_native_defaults_strings(key.as_ptr()) };
        if lines.is_null() {
            return Vec::new();
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(lines) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(lines.cast()) };
        return text.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(settings::file::Value::Texts(values)) = settings::file::get(key) {
        return values;
    }
    let _ = key;
    Vec::new()
}

/// macOS: the string the defaults hold under `key`, in another app's `suite` or the app's own; none elsewhere.
pub fn defaults_string(suite: Option<&str>, key: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let key = std::ffi::CString::new(key).ok()?;
        let suite = suite.map(std::ffi::CString::new).transpose().ok()?;
        // SAFETY: valid C strings or NULL; the answer is a string the shim allocated, ours to free.
        let value = unsafe {
            ffi::oa_native_defaults_string(suite.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()), key.as_ptr())
        };
        if value.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(value) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(value.cast()) };
        Some(text)
    }
    #[cfg(not(target_os = "macos"))]
    match (suite, settings::file::get(key)) {
        (None, Some(settings::file::Value::Text(value))) => Some(value),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
pub fn is_picture(name: &str, extension_only: bool) -> bool {
    let Ok(name) = std::ffi::CString::new(name) else { return false };
    // SAFETY: the name lives through the synchronous lookup.
    unsafe { ffi::oa_native_is_picture(name.as_ptr(), extension_only) }
}

pub fn thumbnail_png(path: &str, max_pixels: i32) -> Option<Vec<u8>> {
    thumbnail(Some(path), &[], max_pixels)
}

pub fn thumbnail_data_png(bytes: &[u8], max_pixels: i32) -> Option<Vec<u8>> {
    thumbnail(None, bytes, max_pixels)
}

fn thumbnail(path: Option<&str>, data: &[u8], max_pixels: i32) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let path = path.map(std::ffi::CString::new).transpose().ok()?;
        let mut length = 0;
        // SAFETY: the shim reads the path or data synchronously and returns owned PNG bytes.
        let bytes = unsafe {
            ffi::oa_native_thumbnail_png(
                path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()),
                data.as_ptr(),
                data.len(),
                max_pixels,
                &mut length,
            )
        };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the shim allocated length bytes with malloc.
        unsafe {
            let png = std::slice::from_raw_parts(bytes, length).to_vec();
            ffi::oa_native_free(bytes.cast());
            Some(png)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, data, max_pixels);
        None
    }
}

/// A system icon by extension, without consulting the file. On Windows and Linux call off the UI thread.
pub fn file_icon_png(extension: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let extension = std::ffi::CString::new(extension).ok()?;
        let mut length = 0usize;
        // SAFETY: a valid C string and an out-parameter; the bytes are ours to free.
        let bytes = unsafe { ffi::oa_native_file_icon_png(extension.as_ptr(), points, scale, &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the shim returned `length` bytes it allocated.
        let data = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        // SAFETY: allocated by the shim with malloc.
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(data)
    }
    #[cfg(any(windows, target_os = "linux"))]
    return file_previews::icon_png(extension, points, scale);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (extension, points, scale);
        None
    }
}

/// Quick Look on macOS, a bounded local raster preview on Windows and Linux. Call off the UI thread.
/// On failure show the file icon. Do not retry through a system handler or an unrestricted file read.
pub fn quick_look_thumbnail_png(path: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let path = std::ffi::CString::new(path).ok()?;
        let mut length = 0usize;
        // SAFETY: a valid C string and an out-parameter; the bytes are ours to free.
        let bytes = unsafe { ffi::oa_native_quick_look_thumbnail_png(path.as_ptr(), points, scale, &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the shim returned `length` bytes it allocated.
        let data = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        // SAFETY: allocated by the shim with malloc.
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(data)
    }
    #[cfg(any(windows, target_os = "linux"))]
    return file_previews::thumbnail_png(path, points, scale);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (path, points, scale);
        None
    }
}

/// Shows files in a preview over the window (macOS: the QuickLook panel), `selected` first, with arrows to the
/// others, as the Mac app's `BrowserDownloadPreview`. Returns false where there is no such preview, so the caller
/// opens the file instead. Main thread only.
pub fn preview_files(paths: &[String], selected: usize) -> bool {
    #[cfg(target_os = "macos")]
    if let Ok(lines) = std::ffi::CString::new(paths.join("\n")) {
        // SAFETY: a valid C string, on the main thread.
        unsafe { ffi::oa_native_preview_files(lines.as_ptr(), selected as std::ffi::c_long) };
        return true;
    }
    let _ = (paths, selected);
    false
}

/// Space previews `paths` as [`preview_files`] does, `selected` first, while the pointer rests on a finished download's
/// row (macOS, where Quick Look is); an empty list stops it once the pointer leaves. Elsewhere it does nothing: Space
/// stays the page's. Main thread only.
pub fn set_space_preview(paths: &[String], selected: usize) {
    #[cfg(target_os = "macos")]
    if let Ok(lines) = std::ffi::CString::new(paths.join("\n")) {
        // SAFETY: a valid C string, on the main thread.
        unsafe { ffi::oa_native_set_space_preview(lines.as_ptr(), selected as std::ffi::c_long) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (paths, selected);
}

/// macOS: sets the app's defaults' list of strings under `key`.
pub fn set_defaults_strings(key: &str, values: &[String]) {
    #[cfg(target_os = "macos")]
    if let (Ok(key), Ok(lines)) = (std::ffi::CString::new(key), std::ffi::CString::new(values.join("\n"))) {
        // SAFETY: valid C strings.
        unsafe { ffi::oa_native_set_defaults_strings(key.as_ptr(), lines.as_ptr()) };
    }
    #[cfg(not(target_os = "macos"))]
    settings::file::set(key, Some(settings::file::Value::Texts(values.to_vec())));
}

/// macOS: asks for a line of text in a modal alert with OK and Cancel: the text trimmed, `None` when cancelled or
/// left empty; `None` elsewhere. It runs its own event loop: call it outside any GPUI update.
pub fn prompt(title: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let (title, value) = (std::ffi::CString::new(title).ok()?, std::ffi::CString::new(value).ok()?);
        // SAFETY: valid C strings; the answer is a string the shim allocated, ours to free.
        let answer = unsafe { ffi::oa_native_prompt(title.as_ptr(), value.as_ptr()) };
        if answer.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(answer) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(answer.cast()) };
        Some(text)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, value);
        None
    }
}

/// macOS: [`prompt`] with `message` under the title; `None` elsewhere. It runs its own event loop: call it outside any
/// GPUI update.
pub fn prompt_explained(title: &str, message: &str, value: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let title = std::ffi::CString::new(title).ok()?;
        let message = std::ffi::CString::new(message).ok()?;
        let value = std::ffi::CString::new(value).ok()?;
        // SAFETY: valid C strings; the answer is a string the shim allocated, ours to free.
        let answer = unsafe { ffi::oa_native_prompt_explained(title.as_ptr(), message.as_ptr(), value.as_ptr()) };
        if answer.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let text = unsafe { std::ffi::CStr::from_ptr(answer) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { ffi::oa_native_free(answer.cast()) };
        Some(text)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, message, value);
        None
    }
}

/// What the link prompt gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkAnswer {
    /// The address typed, trimmed; empty when the field was left empty.
    Link(String),
    Remove,
}

/// Where a link prompt puts its Remove button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveButton {
    /// Between `confirm` and Cancel.
    Second,
    /// After Cancel.
    Last,
    /// None: the text has no link to remove.
    Hidden,
}

/// macOS: asks for an address in a modal alert with `confirm`, Cancel and `remove` where `place` puts it, the field
/// showing `placeholder` while empty; `None` when cancelled, and elsewhere. It runs its own event loop: call it outside
/// any GPUI update.
pub fn link_prompt(
    title: &str,
    value: &str,
    placeholder: &str,
    confirm: &str,
    remove: &str,
    place: RemoveButton,
) -> Option<LinkAnswer> {
    #[cfg(target_os = "macos")]
    {
        let remove = if place == RemoveButton::Hidden { "" } else { remove };
        let strings = [title, value, placeholder, confirm, remove].map(std::ffi::CString::new);
        let [Ok(title), Ok(value), Ok(placeholder), Ok(confirm), Ok(remove)] = strings else { return None };
        let mut chosen = -1;
        // SAFETY: valid C strings and a live out pointer; the answer is a string the shim allocated, ours to free.
        let answer = unsafe {
            ffi::oa_native_link_prompt(
                title.as_ptr(),
                value.as_ptr(),
                placeholder.as_ptr(),
                confirm.as_ptr(),
                remove.as_ptr(),
                i32::from(place == RemoveButton::Last),
                &mut chosen,
            )
        };
        let text = (!answer.is_null()).then(|| {
            // SAFETY: a NUL-terminated string the shim made with strdup.
            let text = unsafe { std::ffi::CStr::from_ptr(answer) }.to_string_lossy().into_owned();
            unsafe { ffi::oa_native_free(answer.cast()) };
            text
        });
        match chosen {
            0 => Some(LinkAnswer::Link(text.unwrap_or_default())),
            1 => Some(LinkAnswer::Remove),
            _ => None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, value, placeholder, confirm, remove, place);
        None
    }
}

/// macOS: keeps AppKit's Touch Bar finder from ending the app when it stops watching a view that moved (see the
/// shim); nothing elsewhere.
pub fn guard_touch_bar_finder() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; it wraps one AppKit method once.
    unsafe {
        ffi::oa_native_guard_touch_bar_finder()
    };
}

/// macOS: `quit` runs for the `quit` Apple event (the Dock's Quit, logout, an AppleScript `quit`) instead of
/// AppKit's `-terminate:`, which would end the app without its own quit; a later call replaces it. Nothing elsewhere.
pub fn on_quit_event(quit: impl Fn() + 'static) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;

        extern "C" fn handle(context: *mut c_void) {
            // SAFETY: the box below, which lives for the rest of the process.
            let quit = unsafe { &*(context as *const Box<dyn Fn()>) };
            quit();
        }
        let quit: Box<Box<dyn Fn()>> = Box::new(Box::new(quit));
        // SAFETY: the context stays valid for the process's life; the handler runs on the main thread.
        unsafe { ffi::oa_native_on_quit_event(handle, Box::into_raw(quit) as *mut c_void) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = quit;
}

/// macOS: New Small Window's shortcut from any app, held while Settings ▸ Links' switch is on; `pressed` runs on the
/// main thread for each press. Nothing elsewhere.
pub fn on_small_window_hot_key(pressed: impl Fn() + 'static) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;

        extern "C" fn handle(context: *mut c_void) {
            // SAFETY: the box below, which lives for the rest of the process.
            let pressed = unsafe { &*(context as *const Box<dyn Fn()>) };
            pressed();
        }
        let pressed: Box<Box<dyn Fn()>> = Box::new(Box::new(pressed));
        // SAFETY: the context stays valid for the process's life; the handler runs on the main thread.
        unsafe { ffi::oa_native_small_window_hot_key(handle, Box::into_raw(pressed) as *mut c_void) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = pressed;
}

/// macOS: whether the system holds that shortcut for the app now.
pub fn small_window_hot_key_registered() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; on the main thread.
    return unsafe { ffi::oa_native_small_window_hot_key_registered() };
    #[cfg(not(target_os = "macos"))]
    false
}

/// What a confirmation sheet asks.
pub struct Confirmation<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub confirm: &'a str,
    pub cancel: &'a str,
    /// Optional unchecked box. Its meaning belongs to the caller.
    pub suppression: Option<&'a str>,
}

/// Presentation options are independent of what the question asks.
#[derive(Clone, Copy, Default)]
pub struct ConfirmationStyle<'a> {
    /// The symbol in the tile over the title (an SF Symbol name), when the question has one.
    pub icon: Option<&'a str>,
    /// The confirming button is red: the answer deletes something.
    pub destructive: bool,
    /// Return cancels, leaving an irreversible choice to an explicit click.
    pub cancel_by_default: bool,
}

/// macOS: a warning sheet on `view`'s window (a modal alert while another sheet is up); `done` gets whether the
/// first button was chosen and whether the box was ticked. An empty `cancel` shows the first button alone. Elsewhere
/// `done` gets a negative answer without showing anything.
///
/// # Safety
///
/// `view` must be a live NSView.
pub unsafe fn confirm_sheet(
    view: *mut std::ffi::c_void,
    question: &Confirmation<'_>,
    done: impl FnOnce(bool, bool) + 'static,
) {
    // SAFETY: the caller vouches for the same view.
    unsafe { confirm_sheet_with_style(view, question, ConfirmationStyle::default(), done) }
}

/// As [`confirm_sheet`], with an optional symbol and a destructive button.
///
/// # Safety
///
/// `view` must be a live NSView.
pub unsafe fn confirm_sheet_with_style(
    view: *mut std::ffi::c_void,
    question: &Confirmation<'_>,
    style: ConfirmationStyle<'_>,
    done: impl FnOnce(bool, bool) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CString, c_void};
        extern "C" fn finish(context: *mut c_void, confirmed: bool, suppressed: bool) {
            // SAFETY: the box `confirm_sheet` leaked, handed back once.
            let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(bool, bool)>>()) };
            done(confirmed, suppressed);
        }
        let text = |value: &str| CString::new(value).unwrap_or_default();
        let (title, message, confirm, cancel) =
            (text(question.title), text(question.message), text(question.confirm), text(question.cancel));
        let suppression = question.suppression.map(text);
        let icon = style.icon.map(text);
        let done: Box<Box<dyn FnOnce(bool, bool)>> = Box::new(Box::new(done));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box
        // comes back once through `finish`.
        unsafe {
            ffi::oa_native_confirm_sheet(
                view,
                title.as_ptr(),
                message.as_ptr(),
                confirm.as_ptr(),
                cancel.as_ptr(),
                suppression.as_ref().map_or(std::ptr::null(), |value| value.as_ptr()),
                icon.as_ref().map_or(std::ptr::null(), |value| value.as_ptr()),
                style.destructive,
                style.cancel_by_default,
                finish,
                Box::into_raw(done).cast(),
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, question, style);
        done(false, false);
    }
}

/// macOS: an alert on `view`'s window, modal while another sheet is up. Return chooses the first button.
/// `actions` identifies the Escape button and any destructive action. `done` gets the chosen index on macOS
/// and the cancel index immediately elsewhere.
///
/// # Safety
///
/// `view` must be a live NSView.
pub unsafe fn choice_sheet(
    view: *mut std::ffi::c_void,
    title: &str,
    message: &str,
    buttons: &[&str],
    actions: settings::AlertActions,
    done: impl FnOnce(usize) + 'static,
) {
    let cancel = actions.resolve(None, buttons.len());
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CString, c_void};
        extern "C" fn finish(context: *mut c_void, index: i32) {
            // SAFETY: the box `choice_sheet` leaked, handed back once.
            let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(usize)>>()) };
            done(usize::try_from(index).unwrap_or(0));
        }
        let text = |value: &str| CString::new(value.replace('\0', "")).unwrap_or_default();
        let (title, message, buttons) = (text(title), text(message), text(&settings::button_lines(buttons)));
        let cancel = i32::try_from(cancel).unwrap_or(-1);
        let destructive = actions.destructive.and_then(|index| i32::try_from(index).ok()).unwrap_or(-1);
        let done: Box<Box<dyn FnOnce(usize)>> = Box::new(Box::new(done));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box
        // comes back once through `finish`.
        unsafe {
            ffi::oa_native_choice_sheet(
                view,
                title.as_ptr(),
                message.as_ptr(),
                buttons.as_ptr(),
                cancel,
                destructive,
                finish,
                Box::into_raw(done).cast(),
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, title, message);
        done(cancel);
    }
}

/// macOS: gives the app menus' Enter Full Screen its Control-Command-F again, after AppKit gave it Globe-F as the
/// menus were set; nothing elsewhere.
pub fn full_screen_shortcut() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; walks the app's main menu on the main thread.
    unsafe {
        ffi::oa_native_full_screen_shortcut()
    }
}

/// macOS: the trackpad's alignment tap, as a resize snapping to a width gives; nothing elsewhere.
pub fn haptic_alignment() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; AppKit's shared performer.
    unsafe {
        ffi::oa_native_haptic_alignment()
    }
}

/// Takes the view's window out of full screen, once a sheet on it is gone.
///
/// # Safety
/// `view` is a live view, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn leave_full_screen(view: *mut std::ffi::c_void) {
    // SAFETY: as the caller promises.
    unsafe { ffi::oa_native_leave_full_screen(view) }
}

/// macOS: the trackpad's level-change tap, as a swipe past the last Space gives once a new one is ready; nothing
/// elsewhere.
pub fn haptic_level_change() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; AppKit's shared performer.
    unsafe {
        ffi::oa_native_haptic_level_change()
    }
}

#[cfg(test)]
mod data_url_tests {
    use super::data_url_bytes;

    #[test]
    fn reads_a_data_address() {
        assert_eq!(data_url_bytes("data:image/png;base64,aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(data_url_bytes("DATA:text/plain;base64,aGk"), Some(b"hi".to_vec()));
        assert_eq!(data_url_bytes("data:image/svg+xml,<svg fill='%23f00'/>"), Some(b"<svg fill='#f00'/>".to_vec()));
        assert_eq!(data_url_bytes("https://example.com/icon.png"), None);
        assert_eq!(data_url_bytes("data:;base64,!!"), None);
    }
}

#[cfg(test)]
mod local_time_tests {
    use super::*;

    #[test]
    fn system_clock_and_past_events_use_local_time() {
        // Run in a fresh process: changing TZ in this test process would affect concurrent tests.
        if let Ok(zone) = std::env::var("OPENARC_TEST_CLOCK_ZONE") {
            match zone.as_str() {
                "Asia/Tbilisi" => {
                    assert_eq!(utc_offset_seconds(), 4 * 3600);
                    let midnight = 1_767_211_200; // 2025-12-31 20:00 UTC.
                    let local_day = |seconds| (seconds + utc_offset_seconds_at(seconds)).div_euclid(86_400);
                    assert_eq!(local_day(midnight - 1) + 1, local_day(midnight));
                }
                "America/New_York" => {
                    assert_eq!(utc_offset_seconds_at(1_735_689_600), -5 * 3600);
                    assert_eq!(utc_offset_seconds_at(1_751_328_000), -4 * 3600);
                }
                "Asia/Kathmandu" => assert_eq!(utc_offset_seconds(), 5 * 3600 + 45 * 60),
                _ => panic!("unexpected clock fixture"),
            }
            return;
        }
        for zone in ["Asia/Tbilisi", "America/New_York", "Asia/Kathmandu"] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "local_time_tests::system_clock_and_past_events_use_local_time"])
                .env("TZ", zone)
                .env("OPENARC_TEST_CLOCK_ZONE", zone)
                .status()
                .unwrap();
            assert!(status.success(), "local clock in {zone}");
        }
    }
}
