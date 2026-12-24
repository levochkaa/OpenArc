//! Linux: the X11 window a page sits in (`shim/openarc_native_x11.c`).

/// Screen position, in physical pixels, of the first pixel inside the window decorations.
pub fn client_origin(owner: u64) -> Option<(i32, i32)> {
    let (mut x, mut y) = (0, 0);
    // SAFETY: both outputs live through the call and X11 validates the window ID.
    let found = unsafe { oa_native_x11_client_origin(owner, &mut x, &mut y) };
    (found != 0).then_some((x, y))
}

/// Xlib needs its locks before GTK creates its first display and resource database.
/// Enabling them later, at the first page holder, leaves Xcursor reading an
/// unlocked database with a null mutex on older libX11.
pub fn init_x11_threads() -> bool {
    // SAFETY: XInitThreads takes no arguments and returns nonzero on success.
    unsafe { XInitThreads() != 0 }
}

unsafe extern "C" {
    fn XInitThreads() -> i32;
    fn oa_native_x11_client_origin(owner: u64, x: *mut i32, y: *mut i32) -> i32;
    fn oa_native_x11_holder_create(parent: u64) -> u64;
    fn oa_native_x11_holder_place(
        holder: u64,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        radius: i32,
        corners: i32,
        holes: *const i32,
        count: i32,
        page: *const i32,
    );
    fn oa_native_x11_holder_frame(holder: u64, frame: *mut i32) -> i32;
    fn oa_native_x11_holder_reparent(holder: u64, parent: u64) -> i32;
    fn oa_native_x11_holder_release(holder: u64);
    fn oa_native_x11_holder_pass_input(holder: u64, pass: i32);
    fn oa_native_x11_stack_popup_owner(popup: u64, owner: u64);
    fn oa_native_x11_return_popup_focus(popup: u64, owner: u64);
    fn oa_native_x11_keyboard_is_elsewhere(window: u64) -> i32;
    fn oa_native_x11_holder_yield_focus(holder: u64);
    fn oa_native_x11_holder_destroy(holder: u64);
    fn oa_native_x11_control_down() -> i32;
    fn oa_native_x11_blur_available() -> i32;
    fn oa_native_x11_set_blur_behind(window: u64, on: i32);
    fn oa_native_x11_compositing() -> i32;
    fn oa_native_x11_window_manager_name(name: *mut u8, capacity: i32) -> i32;
    fn oa_native_x11_set_mutter_hints(window: u64, hints: *const std::ffi::c_char);
    fn oa_native_x11_follow(overlay: u64, target: u64, geometry: *mut i32) -> i32;
    fn oa_native_x11_set_visible(window: u64, visible: i32);
    fn oa_native_x11_supports_above() -> i32;
    fn oa_native_x11_toggle_above(window: u64);
    fn oa_native_x11_pointer(x: *mut i32, y: *mut i32) -> i32;
    fn oa_native_x11_clip(window: u64, rects: *const i32, count: i32);
    fn oa_native_x11_pass_pointer(window: u64);
}

/// Whether the default X11 screen has a compositing manager.
pub fn x11_compositing() -> bool {
    // SAFETY: an X11 query on the shim's own connection.
    unsafe { oa_native_x11_compositing() == 1 }
}

/// Where no compositing manager runs, limits what `window` shows to `rects` (x, y, width, height in pixels), since
/// X draws transparent pixels black there. `None` clears the mask. Returns false with a compositor.
pub fn clip_window(window: u64, rects: Option<&[[i32; 4]]>) -> bool {
    if x11_compositing() {
        return false;
    }
    let flat: Vec<i32> = rects.unwrap_or_default().iter().flatten().copied().collect();
    let count = rects.map_or(-1, |rects| rects.len() as i32);
    // SAFETY: `count` rectangles of four values that outlive the call; a bad id only makes X report an error.
    unsafe { oa_native_x11_clip(window, flat.as_ptr(), count) };
    true
}

/// Makes a window that only shows something (a tooltip) pass the pointer to the window under it: what the pointer
/// rests on below keeps its hover, and loses it when the pointer leaves.
pub fn pass_pointer_through(window: u64) {
    // SAFETY: an X11 call on a window id; a bad id only makes X report an error, which the shim ignores.
    unsafe { oa_native_x11_pass_pointer(window) };
}

/// Keeps the window `overlay` over `target`, at its place and size (Picture in Picture's controls): the target's
/// screen frame in pixels while it shows, `Some(None)` while it exists unshown, `None` once it is gone.
pub fn follow_window(overlay: u64, target: u64) -> Option<Option<[i32; 4]>> {
    let mut geometry = [0i32; 4];
    // SAFETY: X11 calls on window ids; a bad id only makes X report an error, which the shim ignores.
    match unsafe { oa_native_x11_follow(overlay, target, geometry.as_mut_ptr()) } {
        1 => Some(Some(geometry)),
        2 => Some(None),
        _ => None,
    }
}

/// Maps or unmaps `window` without changing its geometry.
pub fn set_window_visible(window: u64, visible: bool) {
    // SAFETY: as above.
    unsafe { oa_native_x11_set_visible(window, i32::from(visible)) };
}

/// Menu state is computed on every frame. Query the window manager's supported states only once.
pub fn supports_stay_on_top() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // SAFETY: reads an X11 root property, with no caller-owned memory.
    *SUPPORTED.get_or_init(|| unsafe { oa_native_x11_supports_above() != 0 })
}

pub fn toggle_stay_on_top(window: u64) {
    // SAFETY: an XID, passed by value.
    unsafe { oa_native_x11_toggle_above(window) };
}

/// The pointer's place on the screen, in pixels.
pub fn pointer() -> Option<(i32, i32)> {
    let (mut x, mut y) = (0, 0);
    // SAFETY: two values the shim writes.
    (unsafe { oa_native_x11_pointer(&mut x, &mut y) } != 0).then_some((x, y))
}

/// How the desktop blurs what lies behind a window ([`blur_behind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurBehind {
    /// KWin's blur effect, asked for with `_KDE_NET_WM_BLUR_BEHIND_REGION`.
    KWin,
    /// GNOME Shell's Blur my Shell extension with its application blur on and its Opacity at the full 255, in a
    /// release (up to 59, GNOME 40 to 46) that blurs a window asking with `_MUTTER_HINTS` `blur-provider=…`.
    MutterHint,
    /// Blur my Shell's application blur listing the browser's class (`WM_CLASS`) itself: any release blurs such a
    /// window, and from 60 on that is the only way (no request from a window).
    Listed,
}

/// Whether the compositor can blur what lies behind a window of class `class` (`WM_CLASS`'s class half), and how:
/// a compositing manager runs and announces KWin's blur, or it is GNOME Shell (whose Mutter blurs nothing behind a
/// window by itself) with Blur my Shell's application blur on, asked over GNOME Shell's extension interface and the
/// extension's settings. None elsewhere.
pub fn blur_behind(class: &str) -> Option<BlurBehind> {
    // SAFETY: X11 queries on the shim's own connection.
    if unsafe { oa_native_x11_blur_available() } == 1 {
        return Some(BlurBehind::KWin);
    }
    if !x11_compositing() || window_manager_name() != "GNOME Shell" {
        return None;
    }
    blur_my_shell(class)
}

/// Asks the compositor to blur what lies behind all of the X11 window `window` the way `how` says
/// ([`blur_behind`]), or to stop (`None`).
pub fn set_blur_behind(window: u64, how: Option<BlurBehind>) {
    // SAFETY: X11 calls on a window id; a bad id only makes X report an error, which the shim ignores.
    unsafe {
        oa_native_x11_set_blur_behind(window, i32::from(how == Some(BlurBehind::KWin)));
        if how == Some(BlurBehind::MutterHint) {
            // The extension's own blur strength and brightness: the window lays its tint over the blur itself.
            oa_native_x11_set_mutter_hints(window, c"blur-provider=default".as_ptr());
        } else {
            oa_native_x11_set_mutter_hints(window, std::ptr::null());
        }
    }
}

/// Keep the popup above the window that will receive the keys after dismissal.
pub fn stack_popup_owner(popup: u64, owner: u64) {
    // SAFETY: both XIDs are top-level windows of the calling thread.
    unsafe { oa_native_x11_stack_popup_owner(popup, owner) }
}

/// Keep dismissal in the same window on an unmanaged X11 display.
pub fn return_popup_focus(popup: u64, owner: u64) {
    // SAFETY: XIDs only, both windows belong to the calling thread.
    unsafe { oa_native_x11_return_popup_focus(popup, owner) }
}

/// Whether a window other than `window`, and none inside it, has the keyboard, as the X server has it now.
pub fn keyboard_is_elsewhere(window: u64) -> bool {
    // SAFETY: an XID only.
    unsafe { oa_native_x11_keyboard_is_elsewhere(window) != 0 }
}

/// Whether an X11 window manager has identified itself to clients.
pub fn x11_has_window_manager() -> bool {
    !window_manager_name().is_empty()
}

/// The running window manager's name ("KWin", "GNOME Shell"), empty without one.
fn window_manager_name() -> String {
    let mut name = [0u8; 128];
    // SAFETY: the buffer outlives the call and its length is given.
    let length = unsafe { oa_native_x11_window_manager_name(name.as_mut_ptr(), name.len() as i32) };
    String::from_utf8_lossy(&name[..length.clamp(0, 128) as usize]).into_owned()
}

const BLUR_MY_SHELL: &str = "blur-my-shell@aunetx";
const BLUR_MY_SHELL_SCHEMA: &str = "org.gnome.shell.extensions.blur-my-shell";

/// Blur my Shell's application blur for a window of class `class`, when GNOME Shell runs the extension: its state,
/// release and folder from GNOME Shell's `GetExtensionInfo`, its settings (the person's, else the defaults of the
/// schema it ships) through `gsettings` (`gdbus` and `gsettings` come with every GNOME desktop).
fn blur_my_shell(class: &str) -> Option<BlurBehind> {
    let info = command(
        "gdbus",
        &[
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.gnome.Shell",
            "--object-path",
            "/org/gnome/Shell",
            "--method",
            "org.gnome.Shell.Extensions.GetExtensionInfo",
            BLUR_MY_SHELL,
        ],
    )?;
    // `ExtensionState.ENABLED` (`ACTIVE` from GNOME 45) is 1.
    if gvariant_number(&info, "state")? != 1. {
        return None;
    }
    let release = gvariant_number(&info, "version")?;
    let schemas = format!("{}/schemas", gvariant_string(&info, "path")?);
    let setting = |schema: &str, key: &str| {
        command("gsettings", &["--schemadir", &schemas, "get", schema, key]).map(|value| value.trim().to_owned())
    };
    let applications = format!("{BLUR_MY_SHELL_SCHEMA}.applications");
    // The application blur's switch: a schema of its own from release 34, a key of the extension's before.
    let on = setting(&applications, "blur")
        .or_else(|| setting(BLUR_MY_SHELL_SCHEMA, "applications-blur"))
        .or_else(|| setting(BLUR_MY_SHELL_SCHEMA, "blur-applications"));
    if on.as_deref() != Some("true") {
        return None;
    }
    if release <= 59. {
        // The extension lays every blurred window at its Opacity setting (230 of 255 unless changed), pages and all:
        // a window asks for it only where that keeps the page opaque. A window the person listed takes it anyway.
        let opacity =
            setting(&applications, "opacity").or_else(|| setting(BLUR_MY_SHELL_SCHEMA, "applications-opacity"));
        if opacity.as_deref() == Some("255") {
            return Some(BlurBehind::MutterHint);
        }
    }
    let list = |key: &str| setting(&applications, key).map(|value| gvariant_strings(&value)).unwrap_or_default();
    let listed = |patterns: &[String]| !class.is_empty() && patterns.iter().any(|pattern| matches(pattern, class));
    let all = setting(&applications, "enable-all").as_deref() == Some("true");
    let blurred = if all { !listed(&list("blacklist")) } else { listed(&list("whitelist")) };
    blurred.then_some(BlurBehind::Listed)
}

/// What a command printed, when it ran and succeeded.
fn command(program: &str, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The number after `'key': <` in a printed GVariant dictionary (`'state': <1.0>`, `'version': <47.0>`).
fn gvariant_number(text: &str, key: &str) -> Option<f64> {
    let start = text.find(&format!("'{key}': <"))? + key.len() + 5;
    let rest = &text[start..];
    rest[..rest.find('>')?].trim().trim_start_matches("uint32 ").trim_start_matches("int32 ").parse().ok()
}

/// The string after `'key': <'` in a printed GVariant dictionary (`'path': <'/usr/share/…'>`).
fn gvariant_string(text: &str, key: &str) -> Option<String> {
    let start = text.find(&format!("'{key}': <'"))? + key.len() + 6;
    let rest = &text[start..];
    Some(rest[..rest.find('\'')?].to_owned())
}

/// The strings of a printed GVariant string array (`['Openarc', 'kitty']`, `@as []`).
fn gvariant_strings(text: &str) -> Vec<String> {
    text.split('\'').skip(1).step_by(2).map(str::to_owned).collect()
}

/// Whether `class` matches a list entry as Blur my Shell compares them: `*` and `?` as wildcards, case ignored; a
/// `title:` entry names a title, which a class never matches.
fn matches(pattern: &str, class: &str) -> bool {
    fn glob(pattern: &[char], text: &[char]) -> bool {
        match pattern.split_first() {
            None => text.is_empty(),
            Some(('*', rest)) => (0..=text.len()).any(|skip| glob(rest, &text[skip..])),
            Some((&first, rest)) => {
                text.split_first().is_some_and(|(&head, tail)| (first == '?' || first == head) && glob(rest, tail))
            }
        }
    }
    if pattern.starts_with("title:") {
        return false;
    }
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let class: Vec<char> = class.to_lowercase().chars().collect();
    glob(&pattern, &class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blur_my_shell_answers() {
        let info = "({'uuid': <'blur-my-shell@aunetx'>, 'name': <'Blur my Shell'>, 'state': <1.0>, \
                    'version': <47.0>, 'type': <2.0>},)";
        assert_eq!(gvariant_number(info, "state"), Some(1.));
        assert_eq!(gvariant_number(info, "version"), Some(47.));
        let info = "({'path': <'/home/a/.local/share/gnome-shell/extensions/blur-my-shell@aunetx'>},)";
        assert_eq!(
            gvariant_string(info, "path").as_deref(),
            Some("/home/a/.local/share/gnome-shell/extensions/blur-my-shell@aunetx")
        );
        assert_eq!(gvariant_strings("['Openarc', 'kitty']\n"), vec!["Openarc", "kitty"]);
        assert!(gvariant_strings("@as []").is_empty());
        assert!(matches("openarc", "OpenArc"));
        assert!(matches("open*", "OpenArc"));
        assert!(matches("?penarc", "OpenArc"));
        assert!(!matches("title:OpenArc", "OpenArc"));
        assert!(!matches("firefox", "OpenArc"));
    }
}

/// Whether a Control key is down now, whichever window has the keyboard; `None` without a display.
pub fn control_down() -> Option<bool> {
    // SAFETY: an X11 query on the shim's own connection.
    match unsafe { oa_native_x11_control_down() } {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Every corner of a holder ([`PageHolder::place_rounding`]).
pub const ALL_CORNERS: i32 = 1 | 2 | 4 | 8;

#[derive(Default)]
struct TrackedPage {
    holders: Vec<u64>,
    /// True after an unconfirmed close arrived: forbid reparenting while keeping holders until exit.
    closing: bool,
}

/// A page may finish closing before or after its native window. Keep detached holders
/// until both are gone. Empty entries represent live pages whose holder is still attached.
#[derive(Default)]
struct DetachedHolders(std::collections::HashMap<u64, TrackedPage>);

impl DetachedHolders {
    fn track(&mut self, page: u64) {
        self.0.entry(page).or_default();
    }

    fn is_live(&self, page: u64) -> bool {
        self.0.get(&page).is_some_and(|entry| !entry.closing)
    }

    fn mark_closing(&mut self, page: u64) {
        if let Some(entry) = self.0.get_mut(&page) {
            entry.closing = true;
        }
    }

    /// False means the engine already confirmed closure, so the caller can destroy the holder.
    fn detach(&mut self, page: u64, holder: u64) -> bool {
        let Some(entry) = self.0.get_mut(&page) else { return false };
        entry.holders.push(holder);
        true
    }

    fn closed(&mut self, page: u64) -> Vec<u64> {
        self.0.remove(&page).map(|entry| entry.holders).unwrap_or_default()
    }

    fn engine_ended(&mut self, tag: u64) -> Vec<u64> {
        self.0.extract_if(|page, _| page & tag != 0).flat_map(|(_, entry)| entry.holders).collect()
    }
}

thread_local! {
    // Only IDs, no destructors. At process exit the engine may still be closing its children.
    static PAGE_HOLDERS: std::cell::RefCell<DetachedHolders> = std::cell::RefCell::default();
}

#[test]
fn release_waits_for_the_right_page_and_handles_both_close_orders() {
    let mut holders = DetachedHolders::default();
    holders.track(4);
    holders.track(9);
    assert!(holders.detach(4, 11));
    holders.track(4);
    assert!(holders.detach(4, 12));
    assert!(holders.closed(9).is_empty());
    assert!(!holders.detach(9, 13));
    assert_eq!(holders.closed(4), [11, 12]);
    assert!(holders.closed(4).is_empty());
    assert!(holders.0.is_empty());
}

#[test]
fn an_ended_engine_frees_only_its_own_holders() {
    const TAG: u64 = 2 << 40;
    let mut holders = DetachedHolders::default();
    for page in [4, TAG | 4, TAG | 5] {
        holders.track(page);
    }
    assert!(holders.is_live(TAG | 4));
    holders.mark_closing(TAG | 4);
    assert!(!holders.is_live(TAG | 4));
    assert!(holders.detach(4, 11));
    assert!(holders.detach(TAG | 4, 12));
    assert_eq!(holders.engine_ended(TAG), [12]);
    // The page's surface was still attached. It can now destroy its holder itself.
    assert!(!holders.detach(TAG | 5, 13));
    assert_eq!(holders.closed(4), [11]);
}

/// An X11 window inside a GPUI window that an engine's page window goes into.
pub struct PageHolder {
    window: u64,
    released: std::cell::Cell<bool>,
    page: std::cell::Cell<Option<u64>>,
}

impl PageHolder {
    /// A holder inside the X11 window `parent`; `None` without a display.
    pub fn new(parent: u64) -> Option<Self> {
        // SAFETY: an X11 call on a window id; a bad id only makes X report an error.
        let holder = unsafe { oa_native_x11_holder_create(parent) };
        (holder != 0).then(|| Self::from_window(holder))
    }

    fn from_window(window: u64) -> Self {
        Self { window, released: Default::default(), page: Default::default() }
    }

    /// Register only pages whose engine confirms closure on the UI thread.
    pub fn track_page(&self, page: u64) {
        self.page.set(Some(page));
        PAGE_HOLDERS.with_borrow_mut(|pages| pages.track(page));
    }

    /// A still-attached holder belongs to its surface until it detaches.
    pub fn page_closed(page: u64) {
        for holder in PAGE_HOLDERS.with_borrow_mut(|pages| pages.closed(page)) {
            // SAFETY: release transferred the XID to this entry, and the engine has finished.
            unsafe { oa_native_x11_holder_destroy(holder) }
        }
    }

    /// An unconfirmed close arrived: forbid reparenting while keeping detached holders until engine exit.
    pub fn page_closing(page: u64) {
        PAGE_HOLDERS.with_borrow_mut(|pages| pages.mark_closing(page));
    }

    /// The process of the engine whose page ids carry `tag` has exited, and its X11 windows with it.
    pub fn engine_ended(tag: u64) {
        for holder in PAGE_HOLDERS.with_borrow_mut(|pages| pages.engine_ended(tag)) {
            // SAFETY: as in `page_closed`.
            unsafe { oa_native_x11_holder_destroy(holder) }
        }
    }

    pub fn window(&self) -> u64 {
        self.window
    }

    /// Places the holder in its parent in device pixels, its corners rounded by `radius` device pixels and `holes`
    /// (x, y, width, height in device pixels from its top left) cut out of it, where the window draws over the page;
    /// an empty size takes it off the screen.
    pub fn place(&self, bounds: (i32, i32, i32, i32), radius: i32, holes: &[(i32, i32, i32, i32)]) {
        self.place_rounding(bounds, radius, ALL_CORNERS, holes, None);
    }

    /// [`Self::place`], rounding only the corners `corners` names (1 top left, 2 top right, 4 bottom left, 8 bottom
    /// right); the others stay square, as a frame's corners beside docked tools are. `page` (x, y, width, height from
    /// the place's top left) is where the engine's window goes, for an engine that leaves that to the shell: the holder
    /// takes its size and shows only `bounds` of it.
    pub fn place_rounding(
        &self,
        bounds: (i32, i32, i32, i32),
        radius: i32,
        corners: i32,
        holes: &[(i32, i32, i32, i32)],
        page: Option<(i32, i32, i32, i32)>,
    ) {
        if self.released.get() {
            return;
        }
        let flat: Vec<i32> = holes.iter().flat_map(|hole| [hole.0, hole.1, hole.2, hole.3]).collect();
        let page = page.map(|page| [page.0, page.1, page.2, page.3]);
        // SAFETY: the holder lives while `self` does; `flat` holds four ints per hole, `page` four, and both outlive
        // the call.
        unsafe {
            oa_native_x11_holder_place(
                self.window,
                bounds.0,
                bounds.1,
                bounds.2,
                bounds.3,
                radius,
                corners,
                flat.as_ptr(),
                holes.len() as i32,
                page.as_ref().map_or(std::ptr::null(), |page| page.as_ptr()),
            )
        }
    }

    /// Where the holder shows in its parent now, as the X server has it (x, y, width, height in device pixels);
    /// `None` while it is off the screen.
    pub fn frame(&self) -> Option<(i32, i32, i32, i32)> {
        if self.released.get() {
            return None;
        }
        let mut frame = [0i32; 4];
        // SAFETY: the holder lives while `self` does; `frame` takes four ints.
        let mapped = unsafe { oa_native_x11_holder_frame(self.window, frame.as_mut_ptr()) } == 1;
        mapped.then_some((frame[0], frame[1], frame[2], frame[3]))
    }

    /// Lets the parent handle input over this page while a field in the same window has focus.
    pub fn pass_input(&self, pass: bool) {
        if !self.released.get() {
            // SAFETY: the holder lives while `self` does.
            unsafe { oa_native_x11_holder_pass_input(self.window, i32::from(pass)) }
        }
    }

    /// Gives keyboard focus held by the page inside to the GPUI window, before the page closes and takes it
    /// along.
    pub fn yield_focus(&self) {
        // SAFETY: the holder lives while `self` does.
        if !self.released.get() {
            unsafe { oa_native_x11_holder_yield_focus(self.window) }
        }
    }

    /// Change only the shell parent. Keep the engine child, XID and close registration.
    pub fn reparent(&self, parent: u64) -> bool {
        // Closed reaches the registry before its per-window event can remove the old LivePage.
        if self.released.get()
            || self.page.get().is_some_and(|page| !PAGE_HOLDERS.with_borrow(|pages| pages.is_live(page)))
        {
            return false;
        }
        // SAFETY: both arguments are window ids. The server checks the move before we give up the old owner.
        unsafe { oa_native_x11_holder_reparent(self.window, parent) != 0 }
    }

    /// Detach before GPUI destroys the parent. Leave untracked windows alive through engine shutdown.
    pub fn release(&self) {
        if self.released.replace(true) {
            return;
        }
        if let Some(page) = self.page.get()
            && !PAGE_HOLDERS.with_borrow_mut(|pages| pages.detach(page, self.window))
        {
            // Closed arrived first. No live engine child needs a round trip to detach.
            // SAFETY: the holder is ours, or GPUI has already destroyed its parent.
            unsafe { oa_native_x11_holder_destroy(self.window) }
            return;
        }
        // SAFETY: the holder is ours, or GPUI has already destroyed the parent.
        unsafe { oa_native_x11_holder_release(self.window) }
    }
}

impl Drop for PageHolder {
    fn drop(&mut self) {
        if self.page.get().is_some() {
            // An asynchronous task can lose its window before it receives Closed.
            self.release();
        } else if !self.released.get() {
            // SAFETY: balances `new` for holders not assigned to a page.
            unsafe { oa_native_x11_holder_destroy(self.window) }
        }
    }
}
