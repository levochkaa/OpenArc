//! OpenArc's Chrome engine for the GPUI shell (docs/chrome-engine.md, docs/gpui-shell.md).
//!
//! - macOS ([`mac`]): the shell owns the process and loads Chrome's framework with OpenArc's layer, driven through
//!   the contract in `Sources/Browser/ChromeEngine`.
//! - Windows and Linux ([`embed`]): Chrome owns the process and loads the shell's library, which drives pages
//!   through the table in `Chromium/engine/openarc/openarc_embed.h`.

pub type PageId = u64;

static PROCESS_ARGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Windows and Linux: keeps the command line Chrome hands the shell as it attaches (`openarc_shell_attach`). In
/// Chrome's process `std::env::args()` can't be trusted: on Linux Chrome rewrites its process title over the
/// arguments' memory, which then reads as one string. Set once, before anything reads [`process_args`].
pub fn set_process_args(args: Vec<String>) {
    PROCESS_ARGS.set(args).ok();
}

/// The process's command line: the one the engine handed over when the shell runs in Chrome's process, else
/// `std::env::args()`.
pub fn process_args() -> Vec<String> {
    PROCESS_ARGS.get().cloned().unwrap_or_else(|| std::env::args().collect())
}

/// Where a download stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    InProgress,
    Complete,
    Canceled,
    Interrupted,
}

/// Whether the engine's state of a download is a [`Download::insecure`] one (`OA_CHROME_DOWNLOAD_INSECURE`,
/// `OA_CHROME_DOWNLOAD_INSECURE_HARMFUL`).
pub(crate) fn insecure_download(state: i32) -> bool {
    matches!(state, 4 | 6)
}

/// Whether it is a [`Download::harmful`] one (`OA_CHROME_DOWNLOAD_HARMFUL`, `OA_CHROME_DOWNLOAD_INSECURE_HARMFUL`).
pub(crate) fn harmful_download(state: i32) -> bool {
    matches!(state, 5 | 6)
}

impl DownloadState {
    pub(crate) fn from_raw(state: i32) -> Self {
        match state {
            1 => Self::Complete,
            2 => Self::Canceled,
            3 => Self::Interrupted,
            _ => Self::InProgress,
        }
    }
}

/// A download as the engine reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    /// The page that started it, 0 for none of the shell's.
    pub page: PageId,
    /// A regular profile confirmed by Chrome's download manager. None conveys no privacy information.
    pub profile_path: Option<String>,
    pub id: u32,
    pub file_name: String,
    pub url: String,
    pub path: String,
    pub received_bytes: i64,
    /// 0 when unknown.
    pub total_bytes: i64,
    pub bytes_per_second: i64,
    pub state: DownloadState,
    /// It comes over plain http and Chrome holds it: `accept_insecure_download` lets it finish.
    pub insecure: bool,
    /// Its kind or its address could harm the computer and Chrome holds it, to be let go the same way.
    pub harmful: bool,
}

/// A page's JavaScript dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// The page's beforeunload asks before it leaves or reloads (`message` "leave" or "reload").
    BeforeUnload,
    /// An HTTP sign-in prompt (`origin` the authority asking), answered with `embed::answer_sign_in`.
    SignIn,
}

impl DialogKind {
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn from_raw(kind: i32) -> Self {
        match kind {
            1 => Self::Confirm,
            2 => Self::Prompt,
            3 => Self::BeforeUnload,
            4 => Self::SignIn,
            _ => Self::Alert,
        }
    }
}

/// What a page reports.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
    /// A find in the page counted `matches`; `active` is the selected one, from 1.
    FindResult {
        page: PageId,
        matches: i64,
        active: i64,
        final_update: bool,
    },
    AddressChanged(PageId, String),
    TitleChanged(PageId, String),
    FaviconChanged(PageId, String),
    LoadingChanged {
        page: PageId,
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    OpenRequested {
        opener: PageId,
        url: String,
        foreground: bool,
    },
    /// Chrome opened a page with its contents (a link with `target`, `window.open`); it waits for a place.
    Opened {
        opener: PageId,
        page: PageId,
        url: String,
        foreground: bool,
    },
    Focused(PageId),
    ExtensionPanel {
        page: PageId,
        url: String,
        open: bool,
        contextual: bool,
    },
    #[cfg(target_os = "macos")]
    ActionPopup {
        page: PageId,
        url: String,
        request: u64,
    },
    /// The page started or stopped making sound.
    AudibleChanged {
        page: PageId,
        audible: bool,
    },
    /// What the page plays: `playing` while one of its players plays, `video` when one has a picture, `title`
    /// the Media Session's or empty.
    MediaChanged {
        page: PageId,
        audible: bool,
        playing: bool,
        paused: bool,
        video: bool,
        title: String,
    },
    /// The link under the pointer, empty once it leaves one.
    StatusChanged(PageId, String),
    /// The page's connection as Chromium's security_state::SecurityLevel numbers it (0 none, 3 secure, 5 dangerous,
    /// 6 warning); `None` where the engine can't say, so the shell leaves the lock hidden.
    SecurityChanged {
        page: PageId,
        url: String,
        level: Option<i32>,
    },
    /// The page's renderer crashed or was killed; `status` is Chromium's termination status.
    RenderProcessGone {
        page: PageId,
        status: i32,
    },
    /// A video of the page went into Picture in Picture or came out.
    PictureInPictureChanged {
        page: PageId,
        active: bool,
    },
    /// Video (camera or display) or microphone capture changed.
    CaptureChanged {
        page: PageId,
        video: bool,
        audio: bool,
    },
    /// The page asks for permissions (`kinds`: camera, microphone, location, notifications, …); the shell answers
    /// with `answer_permission`.
    PermissionRequested {
        page: PageId,
        prompt: u64,
        origin: String,
        kinds: Vec<String>,
    },
    /// Chrome withdrew the prompt unanswered (the page navigated or closed).
    PermissionWithdrawn {
        page: PageId,
        prompt: u64,
    },
    /// A sign-in the page sent that Chrome would ask to save; the shell asks and keeps it. `url` is the address of
    /// the frame whose form sent it.
    PasswordSubmitted {
        page: PageId,
        url: String,
        username: String,
        password: String,
    },
    /// A frame of the page has a password form; `frame` names it for `fill_password`.
    PasswordFormFound {
        page: PageId,
        frame: String,
        url: String,
    },
    /// A download started or changed.
    DownloadUpdated(Download),
    Closed(PageId),
    AllClosed,
    /// A reserved key was pressed before dispatch or after the page left it unhandled (`embed::reserve_key`).
    ReservedKey(PageId, u32),
    /// The page entered or left fullscreen through the Fullscreen API.
    FullscreenChanged {
        page: PageId,
        fullscreen: bool,
    },
    /// A key press goes to the page before the menus (`unhandled` false), or comes back from it (macOS): its
    /// key code, characters without modifiers (lowercased) and `NSEventModifierFlags`.
    KeyOffered {
        page: PageId,
        key_code: u16,
        characters: String,
        modifiers: u64,
        unhandled: bool,
    },
    /// A context menu was asked for in the page, which shows none: what is under the pointer, as the JSON
    /// `openarc_embed.h` describes (Windows and Linux).
    ContextMenu(PageId, String),
    /// Control, Shift, Alt or the Windows key went up in the page; `modifiers` (`embed::key_modifiers`) are those
    /// still down (Windows and Linux).
    ModifierReleased {
        page: PageId,
        modifiers: u32,
    },
    /// The page shows a JavaScript dialog; the shell answers with `embed::answer_dialog` (Windows and Linux).
    DialogRequested {
        page: PageId,
        dialog: u64,
        kind: DialogKind,
        origin: String,
        message: String,
        default_text: String,
    },
    /// The engine took the dialog away unanswered (the page navigated or closed).
    DialogClosed {
        page: PageId,
        dialog: u64,
    },
    /// The page asks to be shown (`window.focus()`, a notification's click handler focusing its page): its tab shows
    /// and its window comes forward (Windows and Linux).
    ActivateRequested(PageId),
    /// The person stayed on a page that was closing (`mac::close_asking`).
    CloseKept(PageId),
    /// A site's notification for the shell to post as the system's own (Windows and Linux).
    NotificationShown(Notification),
    /// The site or Chrome took the notification away.
    NotificationClosed(u64),
    /// The page's getDisplayMedia(): the shell shows its picker and answers with `display_media_answer`. `origin` is
    /// the asking frame's.
    DisplayMediaRequested {
        page: PageId,
        request: u64,
        origin: String,
        /// DesktopMediaList's snapshot of this request's sources. macOS enumerates in its native picker.
        sources_json: String,
    },
    /// The page started, moved or stopped sharing a tab: `shared` is the page now shared, 0 once it shares none. The
    /// shell offers Share This Tab Instead on its other tabs meanwhile (`share_tab_instead`).
    TabShareChanged {
        page: PageId,
        shared: PageId,
    },
}

/// A site's notification the engine hands the shell (`embed::notification_click` and `embed::notification_close`
/// answer it).
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    /// The engine's number for it; a later one with the same number replaces it.
    pub id: u64,
    /// The page that made it, or one showing its site; 0 when none is open.
    pub page: PageId,
    pub origin: String,
    pub title: String,
    pub body: String,
    /// Its icon as PNG, empty when it has none.
    pub icon_png: Vec<u8>,
    /// Its action buttons' titles.
    pub buttons: Vec<String>,
    pub silent: bool,
}

// The macOS framework's quit lets go of a DevTools client's hold itself (`Chromium/engine/openarc/engine_main.mm`).
#[cfg(any(not(target_os = "macos"), test))]
mod devtools;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(any(not(target_os = "macos"), test))]
pub mod embed;
#[cfg(any(not(target_os = "macos"), test))]
pub mod embed_version;
#[cfg(not(target_os = "macos"))]
pub use embed::set_sign_in_callback;
