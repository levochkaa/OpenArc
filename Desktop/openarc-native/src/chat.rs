//! Chat (macOS, docs/chat.md): the chats, their agent, its sign-in and the panel are the AppKit interface's, in the
//! Mac app the shell runs in (`shim/openarc_native_chat_mac.m`, `BrowserGPUIChat.swift`). The shell places each
//! window's panel view beside its page and serves the chats' browser socket. Every call is on the main thread.

use std::ffi::{CStr, CString, c_char, c_void};

mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_chat_configure(
            socket: extern "C" fn(*mut c_void) -> *const c_char,
            open_page: extern "C" fn(*mut c_void, *const c_char) -> u64,
            close_page: extern "C" fn(*mut c_void, u64),
            changed: extern "C" fn(*mut c_void),
            context: *mut c_void,
        ) -> bool;
        pub fn oa_chat_make_panel(
            event: extern "C" fn(*mut c_void, *const c_char, *const c_char),
            context: *mut c_void,
        ) -> *mut c_void;
        pub fn oa_chat_release_panel(panel: *mut c_void);
        pub fn oa_chat_show(panel: *mut c_void, chat: *const c_char);
        pub fn oa_chat_set_chrome(
            panel: *mut c_void,
            theme: *const c_char,
            blurred: bool,
            floating: bool,
            bounds: *const f32,
            vertical_padding: f32,
        );
        pub fn oa_chat_focus(panel: *mut c_void) -> bool;
        pub fn oa_chat_new_id() -> *mut c_char;
        pub fn oa_chat_is_written(chat: *const c_char) -> bool;
        pub fn oa_chat_send(prompt: *const c_char, chat: *const c_char);
        pub fn oa_chat_delete(chat: *const c_char);
        pub fn oa_chat_signed_in() -> bool;
        pub fn oa_chat_settings_text(which: i32) -> *mut c_char;
        pub fn oa_chat_command(name: *const c_char);
        pub fn oa_chat_free(text: *mut c_char);
        pub fn oa_chat_dictation_languages() -> *mut c_char;
        pub fn oa_chat_dictation_key() -> *mut c_char;
        pub fn oa_chat_set_dictation_key(key: *const c_char);
    }
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

fn take(pointer: *mut c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated string the shim made with strdup, freed once here.
    let text = unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
    // SAFETY: as above.
    unsafe { ffi::oa_chat_free(pointer) };
    text
}

fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: NUL-terminated UTF-8 the bridge passes for the call.
    unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
}

/// The shell's side of the app's chats.
pub trait Host {
    /// Opens the chats' browser socket and answers its path.
    fn start_socket(&self) -> Option<String>;
    /// Opens the sign-in page in a tab of the front window; answers a token for [`Host::close_page`].
    fn open_page(&self, url: &str) -> u64;
    /// The person is back from the sign-in page: its tab closes.
    fn close_page(&self, token: u64);
    /// The chats, the account or the agent's installation changed.
    fn changed(&self);
}

struct Configured {
    host: Box<dyn Host>,
    /// The socket's path, kept for the bridge to read.
    path: Option<CString>,
}

extern "C" fn start_socket(context: *mut c_void) -> *const c_char {
    // SAFETY: the box `configure` leaked, alive for the process, used on the main thread only.
    let configured = unsafe { &mut *(context as *mut Configured) };
    configured.path = configured.host.start_socket().map(|path| c(&path));
    configured.path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr())
}

extern "C" fn open_page(context: *mut c_void, url: *const c_char) -> u64 {
    // SAFETY: as in `start_socket`.
    let configured = unsafe { &*(context as *const Configured) };
    configured.host.open_page(&text(url))
}

extern "C" fn close_page(context: *mut c_void, token: u64) {
    // SAFETY: as in `start_socket`.
    let configured = unsafe { &*(context as *const Configured) };
    configured.host.close_page(token);
}

extern "C" fn changed(context: *mut c_void) {
    // SAFETY: as in `start_socket`.
    let configured = unsafe { &*(context as *const Configured) };
    configured.host.changed();
}

/// Sets the app's chats up with the shell's side; false where there is no chat (a shell outside the Mac app).
pub fn configure(host: impl Host + 'static) -> bool {
    let context = Box::into_raw(Box::new(Configured { host: Box::new(host), path: None }));
    // SAFETY: the context lives for the process; the bridge calls back on the main thread.
    unsafe { ffi::oa_chat_configure(start_socket, open_page, close_page, changed, context.cast()) }
}

/// What a panel's buttons ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelEvent {
    Close,
    NewChat,
    Select(String),
    Delete(String),
    OpenLink(String),
}

type Handler = Box<dyn Fn(PanelEvent)>;

extern "C" fn panel_event(context: *mut c_void, kind: *const c_char, argument: *const c_char) {
    // SAFETY: the handler `Panel::new` leaked, alive for the process: a panel may report while it goes.
    let handler = unsafe { &*(context as *const Handler) };
    let argument = text(argument);
    let event = match text(kind).as_str() {
        "close" => PanelEvent::Close,
        "new" => PanelEvent::NewChat,
        "select" => PanelEvent::Select(argument),
        "delete" => PanelEvent::Delete(argument),
        "link" => PanelEvent::OpenLink(argument),
        _ => return,
    };
    handler(event);
}

/// A window's chat panel view (`BrowserChatPanelView`), released when dropped.
pub struct Panel(std::ptr::NonNull<c_void>);

impl Panel {
    /// A new panel; `handler` hears of its buttons on the main thread.
    pub fn new(handler: impl Fn(PanelEvent) + 'static) -> Option<Self> {
        let context = Box::into_raw(Box::new(Box::new(handler) as Handler));
        // SAFETY: the handler lives for the process; on the main thread.
        std::ptr::NonNull::new(unsafe { ffi::oa_chat_make_panel(panel_event, context.cast()) }).map(Self)
    }

    /// The panel's NSView.
    pub fn view(&self) -> std::ptr::NonNull<c_void> {
        self.0
    }

    /// Shows the chat's conversation under its title.
    pub fn show(&self, chat: &str) {
        // SAFETY: the panel's own view and a C string for the call.
        unsafe { ffi::oa_chat_show(self.0.as_ptr(), c(chat).as_ptr()) };
    }

    /// The window backdrop in the panel's coordinates, or a separate material for the floating panel.
    pub fn set_chrome(&self, theme: &str, blurred: bool, floating: bool, bounds: [f32; 4], vertical_padding: f32) {
        // SAFETY: the panel is live on the main thread. Both buffers are borrowed only for this call.
        unsafe {
            ffi::oa_chat_set_chrome(
                self.0.as_ptr(),
                c(theme).as_ptr(),
                blurred,
                floating,
                bounds.as_ptr(),
                vertical_padding,
            )
        }
    }

    /// Gives the message field the keyboard.
    pub fn focus(&self) -> bool {
        // SAFETY: the panel's own view.
        unsafe { ffi::oa_chat_focus(self.0.as_ptr()) }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: the reference `oa_chat_make_panel` gave, given back once.
        unsafe { ffi::oa_chat_release_panel(self.0.as_ptr()) };
    }
}

/// A new chat's ID; it is listed once the person writes in it.
pub fn new_chat() -> String {
    // SAFETY: on the main thread.
    take(unsafe { ffi::oa_chat_new_id() })
}

/// Whether the chat has a message yet.
pub fn is_written(chat: &str) -> bool {
    // SAFETY: a C string for the call.
    unsafe { ffi::oa_chat_is_written(c(chat).as_ptr()) }
}

pub fn send(prompt: &str, chat: &str) {
    // SAFETY: C strings for the call.
    unsafe { ffi::oa_chat_send(c(prompt).as_ptr(), c(chat).as_ptr()) };
}

pub fn delete(chat: &str) {
    // SAFETY: a C string for the call.
    unsafe { ffi::oa_chat_delete(c(chat).as_ptr()) };
}

pub fn signed_in() -> bool {
    // SAFETY: on the main thread.
    unsafe { ffi::oa_chat_signed_in() }
}

/// A Settings row as the AppKit pane words it: its title and its buttons (title, command).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsRow {
    pub title: String,
    pub detail: String,
    pub buttons: Vec<(String, String)>,
}

fn row(which: i32, detail: i32) -> SettingsRow {
    // SAFETY: on the main thread.
    let lines = take(unsafe { ffi::oa_chat_settings_text(which) });
    let mut parts = lines.split('\n').map(str::to_owned);
    let title = parts.next().unwrap_or_default();
    let rest: Vec<String> = parts.collect();
    SettingsRow {
        title,
        // SAFETY: on the main thread.
        detail: take(unsafe { ffi::oa_chat_settings_text(detail) }),
        buttons: rest.chunks(2).filter(|pair| pair.len() == 2).map(|pair| (pair[0].clone(), pair[1].clone())).collect(),
    }
}

/// Settings › Chat: the agent's row, then the account's.
pub fn settings_rows() -> [SettingsRow; 2] {
    [row(1, 3), row(0, 2)]
}

/// Dictation Language's choices: each language's identifier (empty for Automatic) and title.
pub fn dictation_languages() -> Vec<(String, String)> {
    // SAFETY: on the main thread.
    let lines = take(unsafe { ffi::oa_chat_dictation_languages() });
    let parts: Vec<&str> = lines.split('\n').collect();
    parts.chunks(2).filter(|pair| pair.len() == 2).map(|pair| (pair[0].to_owned(), pair[1].to_owned())).collect()
}

/// The Whisper key, from this copy's keychain item, or empty.
pub fn dictation_key() -> String {
    // SAFETY: on the main thread.
    take(unsafe { ffi::oa_chat_dictation_key() })
}

/// Keeps the Whisper key, or removes it when empty.
pub fn set_dictation_key(key: &str) {
    // SAFETY: a C string for the call.
    unsafe { ffi::oa_chat_set_dictation_key(c(key).as_ptr()) };
}

/// A Settings button's command ("signIn", "installAgent", …).
pub fn command(name: &str) {
    // SAFETY: a C string for the call.
    unsafe { ffi::oa_chat_command(c(name).as_ptr()) };
}
