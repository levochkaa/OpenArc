//! The page engines behind the shell: OpenArc's Chrome engine, WebKit (the system's web view on Windows and Linux)
//! and Ladybird implement the same trait. An engine reports what its pages do as [`PageEvent`]s on a channel the
//! window reads, so its callbacks never run inside a GPUI update.

use std::ffi::c_void;

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod ladybird;
#[cfg(any(target_os = "linux", windows))]
pub mod ladybird_host;
pub(crate) mod site_engines;
pub mod switching;
pub mod webkit;

#[cfg(target_os = "macos")]
pub use ladybird::LadybirdEngine;
pub use ladybird::invalidate_lists as invalidate_ladybird_lists;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub use ladybird::{
    PAGE_TAG as LADYBIRD_PAGE_TAG, content_blocker_changed as ladybird_content_blocker_changed,
    install_scheme_pages as install_ladybird_scheme_pages, note_address as ladybird_note_address,
    note_loading as ladybird_note_loading, scripts_after_load as ladybird_scripts_after_load,
};
pub use site_engines::set_rule as set_site_engine;
pub use switching::{EngineKind, PageEngines, apply_preferred_engine, engines};
pub use webkit::WebKitEngine;

pub type PageId = u64;

pub(crate) fn history_url(url: &str) -> bool {
    !url.starts_with("https:")
        && !url.starts_with("http:")
        && openarc_core::web::internal_urls::internal_url_host(url.to_owned()).as_deref() == Some("history")
}

pub use openarc_chrome::{Download, DownloadState, Notification};

/// A script that answers the image at `url` as base64 (empty when it cannot): the page's own loaded picture drawn into
/// a canvas, else the address read synchronously in the page's origin. Both stay within what the page may read.
fn image_bytes_script(url: &str) -> String {
    let url = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r#"(function () {{
  const source = {url};
  try {{
    const image = Array.from(document.images).find((image) => image.currentSrc === source || image.src === source);
    if (image && image.complete && image.naturalWidth > 0) {{
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth;
      canvas.height = image.naturalHeight;
      canvas.getContext("2d").drawImage(image, 0, 0);
      return canvas.toDataURL("image/png").split(",")[1] || "";
    }}
  }} catch (error) {{}}
  try {{
    const request = new XMLHttpRequest();
    request.open("GET", source, false);
    request.overrideMimeType("text/plain; charset=x-user-defined");
    request.send();
    if (request.status >= 200 && request.status < 300) {{
      let binary = "";
      for (let index = 0; index < request.responseText.length; index++) {{
        binary += String.fromCharCode(request.responseText.charCodeAt(index) & 0xff);
      }}
      return btoa(binary);
    }}
  }} catch (error) {{}}
  return "";
}})()"#
    )
}

/// Any picture the image library reads (PNG, JPEG, WebP, …) as PNG data, as the Mac's engine hands Capture Image
/// its picture.
pub fn png_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(bytes).ok()?;
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
    /// WebView2 could not start the environment or create this page's controller in the requested profile.
    #[cfg(windows)]
    WebViewCreationFailed(PageId),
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
    /// The engine opened a page with its contents (`window.open`, a link with a target); the shell gives it a
    /// tab and a place with [`PageEngine::attach_page`].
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
    /// What the page plays: `playing` while one of its players plays (or `paused` while one can resume), `video`
    /// when one has a picture, `title` the Media Session's or empty. Engines that report only sound send
    /// [`Self::AudibleChanged`].
    MediaChanged {
        page: PageId,
        audible: bool,
        playing: bool,
        paused: bool,
        video: bool,
        title: String,
    },
    /// The link under the pointer, empty once it leaves one (5-Second Previews); engines that do not tell send none.
    StatusChanged(PageId, String),
    /// The page's connection as Chromium's security_state::SecurityLevel numbers it (0 none, 3 secure, 5 dangerous,
    /// 6 warning); `None` where the engine can't say, so the shell leaves the lock hidden.
    SecurityChanged {
        page: PageId,
        url: String,
        level: Option<i32>,
    },
    /// A video of the page went into Picture in Picture or came out.
    PictureInPictureChanged {
        page: PageId,
        active: bool,
    },
    /// The page started or stopped recording the camera or the microphone.
    CaptureChanged {
        page: PageId,
        video: bool,
        audio: bool,
    },
    /// A find in the page ([`PageEngine::find`]) counted `matches`; `active` is the selected one, from 1.
    FindResult {
        page: PageId,
        matches: i64,
        active: i64,
        final_update: bool,
    },
    /// The page asks for permissions (`kinds`: camera, microphone, location, notifications, …); the shell shows
    /// its prompt and answers with [`PageEngine::answer_permission`].
    PermissionRequested {
        page: PageId,
        prompt: u64,
        origin: String,
        kinds: Vec<String>,
    },
    /// The engine withdrew the prompt unanswered (the page navigated or closed).
    PermissionWithdrawn {
        page: PageId,
        prompt: u64,
    },
    /// A sign-in the page sent; the shell asks whether to keep it. `url` is the sending frame's address.
    PasswordSubmitted {
        page: PageId,
        url: String,
        username: String,
        password: String,
    },
    /// A frame of the page has a password form; the shell offers a kept sign-in with
    /// [`PageEngine::fill_password`].
    PasswordFormFound {
        page: PageId,
        frame: String,
        url: String,
    },
    /// A download started or changed.
    DownloadUpdated(Download),
    Closed(PageId),
    /// Every page closed after [`PageEngine::quit`].
    AllClosed,
    /// A key kept with [`PageEngine::replace_reserved_keys`] was pressed in this page, which never saw it.
    ReservedKey(PageId, u32),
    /// The page's renderer crashed or was killed; `status` is Chromium's termination status, shown as the crash
    /// page's error code. Only the Mac's Chrome engine tells.
    RenderProcessGone {
        page: PageId,
        status: i32,
    },
    /// The page entered or left fullscreen through the Fullscreen API (`element.requestFullscreen()`, a player's
    /// fullscreen button); while it is in, the window shows it alone. [`PageEngine::exit_fullscreen`] ends it.
    FullscreenChanged {
        page: PageId,
        fullscreen: bool,
    },
    /// A key press goes to the page before the window's menus (`unhandled` false), or comes back from it (the Mac's
    /// Chrome engine): the key code, its characters without modifiers (lowercased) and `NSEventModifierFlags`. One of
    /// the window's shortcuts that does not come back is one the page kept for itself.
    KeyOffered {
        page: PageId,
        key_code: u16,
        characters: String,
        modifiers: u64,
        unhandled: bool,
    },
    /// A context menu was asked for in the page, which shows none of its own: the shell shows its menu from what is
    /// under the pointer, and acts with [`PageEngine::context_command`]. Only the Chrome engine on Windows and Linux.
    ContextMenu(PageId, ContextMenuParams),
    /// Control, Shift, Alt or the Windows key went up while the page had the keyboard (ends the tab switcher).
    ModifierReleased(PageId),
    /// The page shows a JavaScript dialog; the shell shows it and answers with [`PageEngine::answer_dialog`].
    DialogRequested {
        page: PageId,
        dialog: u64,
        kind: PageDialogKind,
        message: String,
        default_text: String,
        origin: String,
    },
    /// The engine took the dialog away unanswered (the page navigated or closed).
    DialogClosed {
        page: PageId,
        dialog: u64,
    },
    /// The page asks to be shown (`window.focus()`, a notification's click handler): its tab shows and its window
    /// comes forward.
    ActivateRequested(PageId),
    /// The person stayed on a page that [`PageEngine::close_asking`] was closing.
    CloseKept(PageId),
    /// A site's notification the Chrome engine hands the shell to post as the system's own
    /// (`ui::site_notifications`).
    NotificationShown(Notification),
    /// The site or the engine took it away.
    NotificationClosed(u64),
    /// The page's getDisplayMedia(): the window shows its picker and answers with
    /// [`PageEngine::answer_display_media`]. `origin` is the asking frame's.
    DisplayMediaRequested {
        page: PageId,
        request: u64,
        origin: String,
        /// DesktopMediaList's snapshot of this request's sources. macOS enumerates in its native picker.
        sources_json: String,
    },
    /// The page started, moved or stopped sharing a tab: `shared` is the page now shared, `None` once it shares none.
    /// The window's other tabs offer Share This Tab Instead meanwhile ([`PageEngine::share_tab_instead`]).
    TabShareChanged {
        page: PageId,
        shared: Option<PageId>,
    },
}

/// What the screen share picker chose for a page's getDisplayMedia().
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplaySource {
    /// A screen or window as Chromium's DesktopMediaID writes it (`screen:<id>:0`, `window:<id>:0`).
    Media(String),
    /// A page of the engine, shared as a tab.
    Tab(PageId),
}

/// A page's JavaScript dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDialogKind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
    /// An HTTP sign-in prompt: `origin` is the authority asking, `message` the engine's explanation; answered with
    /// [`PageEngine::answer_sign_in`].
    SignIn,
}

/// One row supplied by Chrome. The opaque key is valid only in the menu that issued it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextCommand {
    pub key: String,
    pub group: String,
    pub title: String,
    pub depth: i32,
    pub enabled: bool,
    pub checked: bool,
    pub submenu: bool,
}

impl ContextCommand {
    fn parse(row: &serde_json::Value) -> Option<Self> {
        Some(Self {
            key: row["key"].as_str()?.to_owned(),
            group: row["group"].as_str()?.to_owned(),
            title: row["title"].as_str()?.to_owned(),
            depth: row["depth"].as_u64()?.min(8) as i32,
            enabled: row["enabled"].as_bool().unwrap_or(false),
            checked: row["checked"].as_bool().unwrap_or(false),
            submenu: row["submenu"].as_bool().unwrap_or(false),
        })
    }
}

/// What a page's context menu was asked over, as the engine tells it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextMenuParams {
    pub commands: Vec<ContextCommand>,
    /// Offset from the page's top-left in logical points, except WebKitGTK reports device pixels.
    pub x: i32,
    pub y: i32,
    pub link_url: String,
    pub link_text: String,
    pub src_url: String,
    /// Copy Image can copy the picture.
    pub has_image_contents: bool,
    /// none, image, video, audio, canvas, file or plugin.
    pub media_type: String,
    pub selection_text: String,
    pub is_editable: bool,
    pub is_password_field: bool,
    pub spellcheck_enabled: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_delete: bool,
    pub can_select_all: bool,
    pub can_edit_richly: bool,
    pub misspelled_word: String,
    pub dictionary_suggestions: Vec<String>,
    pub frame_url: String,
    pub page_url: String,
}

impl ContextMenuParams {
    /// From the JSON the Chrome engine's table reports (`openarc_embed.h`, `context_menu`).
    pub fn from_json(json: &str) -> Self {
        let value: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let text = |key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
        let flag = |key: &str| value.get(key).and_then(|v| v.as_bool()).unwrap_or_default();
        let number = |key: &str| value.get(key).and_then(|v| v.as_i64()).unwrap_or_default() as i32;
        let edit = |key: &str| {
            value.get("edit_flags").and_then(|flags| flags.get(key)).and_then(|v| v.as_bool()).unwrap_or_default()
        };
        Self {
            commands: value["commands"].as_array().into_iter().flatten().filter_map(ContextCommand::parse).collect(),
            x: number("x"),
            y: number("y"),
            link_url: text("link_url"),
            link_text: text("link_text"),
            src_url: text("src_url"),
            has_image_contents: flag("has_image_contents"),
            media_type: text("media_type"),
            selection_text: text("selection_text"),
            is_editable: flag("is_editable"),
            is_password_field: flag("is_password_field"),
            spellcheck_enabled: flag("spellcheck_enabled"),
            can_undo: edit("can_undo"),
            can_redo: edit("can_redo"),
            can_cut: edit("can_cut"),
            can_copy: edit("can_copy"),
            can_paste: edit("can_paste"),
            can_delete: edit("can_delete"),
            can_select_all: edit("can_select_all"),
            can_edit_richly: edit("can_edit_richly"),
            misspelled_word: text("misspelled_word"),
            dictionary_suggestions: value
                .get("dictionary_suggestions")
                .and_then(|v| v.as_array())
                .map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            frame_url: text("frame_url"),
            page_url: text("page_url"),
        }
    }
}

impl PageEvent {
    /// A new document may ask for scripts before the window reads its event channel.
    /// Register the child on the engine callback, with both ids in the shell's namespace.
    pub(crate) fn inherit_page_privacy(&self) {
        match self {
            Self::Opened { opener, page, .. } if crate::userscripts::is_private_page(*opener) => {
                crate::userscripts::note_private_page(*page);
            }
            Self::Opened { opener, page, .. } => crate::content_blocking::inherit_profile(*opener, *page),
            Self::Closed(page) => crate::content_blocking::forget_page(*page),
            _ => {}
        }
    }

    /// The event with each page it names passed through `map`: the ids an engine gave, as [`PageEngines`] tells
    /// the engines' pages apart.
    pub fn map_pages(self, map: impl Fn(PageId) -> PageId) -> Self {
        match self {
            Self::Created(page) => Self::Created(map(page)),
            #[cfg(windows)]
            Self::WebViewCreationFailed(page) => Self::WebViewCreationFailed(map(page)),
            Self::AddressChanged(page, url) => Self::AddressChanged(map(page), url),
            Self::TitleChanged(page, title) => Self::TitleChanged(map(page), title),
            Self::FaviconChanged(page, url) => Self::FaviconChanged(map(page), url),
            Self::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                Self::LoadingChanged { page: map(page), loading, can_go_back, can_go_forward }
            }
            Self::OpenRequested { opener, url, foreground } => {
                Self::OpenRequested { opener: map(opener), url, foreground }
            }
            Self::Opened { opener, page, url, foreground } => {
                Self::Opened { opener: map(opener), page: map(page), url, foreground }
            }
            Self::Focused(page) => Self::Focused(map(page)),
            Self::ExtensionPanel { page, url, open, contextual } => {
                Self::ExtensionPanel { page: map(page), url, open, contextual }
            }
            #[cfg(target_os = "macos")]
            Self::ActionPopup { page, url, request } => Self::ActionPopup { page: map(page), url, request },
            Self::AudibleChanged { page, audible } => Self::AudibleChanged { page: map(page), audible },
            Self::MediaChanged { page, audible, playing, paused, video, title } => {
                Self::MediaChanged { page: map(page), audible, playing, paused, video, title }
            }
            Self::StatusChanged(page, url) => Self::StatusChanged(map(page), url),
            Self::SecurityChanged { page, url, level } => Self::SecurityChanged { page: map(page), url, level },
            Self::PictureInPictureChanged { page, active } => Self::PictureInPictureChanged { page: map(page), active },
            Self::CaptureChanged { page, video, audio } => Self::CaptureChanged { page: map(page), video, audio },
            Self::FindResult { page, matches, active, final_update } => {
                Self::FindResult { page: map(page), matches, active, final_update }
            }
            Self::PermissionRequested { page, prompt, origin, kinds } => {
                Self::PermissionRequested { page: map(page), prompt, origin, kinds }
            }
            Self::PermissionWithdrawn { page, prompt } => Self::PermissionWithdrawn { page: map(page), prompt },
            Self::PasswordSubmitted { page, url, username, password } => {
                Self::PasswordSubmitted { page: map(page), url, username, password }
            }
            Self::PasswordFormFound { page, frame, url } => Self::PasswordFormFound { page: map(page), frame, url },
            Self::DownloadUpdated(mut download) => {
                if download.page != 0 {
                    download.page = map(download.page);
                }
                Self::DownloadUpdated(download)
            }
            Self::Closed(page) => Self::Closed(map(page)),
            Self::AllClosed => Self::AllClosed,
            Self::ReservedKey(page, id) => Self::ReservedKey(map(page), id),
            Self::RenderProcessGone { page, status } => Self::RenderProcessGone { page: map(page), status },
            Self::FullscreenChanged { page, fullscreen } => Self::FullscreenChanged { page: map(page), fullscreen },
            Self::KeyOffered { page, key_code, characters, modifiers, unhandled } => {
                Self::KeyOffered { page: map(page), key_code, characters, modifiers, unhandled }
            }
            Self::ContextMenu(page, params) => Self::ContextMenu(map(page), params),
            Self::ModifierReleased(page) => Self::ModifierReleased(map(page)),
            Self::DialogRequested { page, dialog, kind, message, default_text, origin } => {
                Self::DialogRequested { page: map(page), dialog, kind, message, default_text, origin }
            }
            Self::DialogClosed { page, dialog } => Self::DialogClosed { page: map(page), dialog },
            Self::ActivateRequested(page) => Self::ActivateRequested(map(page)),
            Self::CloseKept(page) => Self::CloseKept(map(page)),
            Self::NotificationShown(mut notification) => {
                if notification.page != 0 {
                    notification.page = map(notification.page);
                }
                Self::NotificationShown(notification)
            }
            Self::NotificationClosed(id) => Self::NotificationClosed(id),
            Self::DisplayMediaRequested { page, request, origin, sources_json } => {
                Self::DisplayMediaRequested { page: map(page), request, origin, sources_json }
            }
            Self::TabShareChanged { page, shared } => {
                Self::TabShareChanged { page: map(page), shared: shared.map(&map) }
            }
        }
    }
}

/// A media control the mini player sends a page, as its Media Session takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    Play,
    Pause,
    PreviousTrack,
    NextTrack,
    ToggleMicrophone,
    ToggleCamera,
}

impl MediaAction {
    /// The Media Session's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Pause => "pause",
            Self::PreviousTrack => "previoustrack",
            Self::NextTrack => "nexttrack",
            Self::ToggleMicrophone => "togglemicrophone",
            Self::ToggleCamera => "togglecamera",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCommand {
    Back,
    Forward,
    Reload,
    Stop,
}

/// What the shell asks of an engine. Every call runs on the main thread.
pub trait PageEngine {
    fn name(&self) -> &'static str;

    /// The name of the engine that draws `page` ("chrome", "webkit", "ladybird"): [`PageEngines`] runs
    /// several in one process.
    fn page_engine_name(&self, page: PageId) -> &'static str {
        let _ = page;
        self.name()
    }

    /// Creates a page filling `parent`, the platform's handle from
    /// [`crate::platform::PageSurface::parent`], and starts loading `url`.
    ///
    /// # Safety
    ///
    /// `parent` must be a live handle of the kind the engine embeds into on this platform.
    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId>;
    /// As [`Self::create_page`], with data kept in `profile_path`. Only the physical Default store uses `None`.
    /// Engines without per-page profiles must decline a named store before opening the URL.
    ///
    /// # Safety
    ///
    /// As [`Self::create_page`].
    unsafe fn create_page_in_profile(
        &self,
        parent: *mut c_void,
        size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
    ) -> Option<PageId> {
        if profile_path.is_some() {
            return None;
        }
        // SAFETY: the caller vouches for `parent`.
        unsafe { self.create_page(parent, size, url, hidden) }
    }
    /// A page that keeps no data, for an incognito window; `None` where the engine has no such pages.
    ///
    /// # Safety
    ///
    /// As [`Self::create_page`].
    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        let _ = (parent, url, hidden);
        None
    }
    /// Whether the engine makes pages that keep no data ([`Self::create_private_page`]).
    fn has_private_pages(&self) -> bool {
        false
    }
    fn load(&self, page: PageId, url: &str);
    fn command(&self, page: PageId, command: PageCommand);
    fn set_hidden(&self, page: PageId, hidden: bool);
    /// A covered, selected page. The engine still decides whether to paint for PiP and capture.
    #[cfg(target_os = "linux")]
    fn set_occluded(&self, _page: PageId, _occluded: bool) {}
    fn set_focus(&self, page: PageId, focus: bool);
    /// Places a page's own window inside its parent, in device pixels, where the platform needs it.
    fn set_bounds(&self, page: PageId, bounds: (i32, i32, i32, i32));
    /// Places the page inside its own window, which the shell sizes (`platform::page_window`). False for an engine
    /// whose pages only fill their window.
    #[cfg(not(target_os = "macos"))]
    fn set_frame(&self, _page: PageId, _frame: (i32, i32, i32, i32)) -> bool {
        false
    }
    #[cfg(target_os = "linux")]
    fn set_device_scale(&self, _page: PageId, _scale: f32) {}
    #[cfg(target_os = "linux")]
    fn request_frame(&self, _page: PageId, done: openarc_chrome::embed::FrameDone) {
        done(None);
    }
    /// Asked right before [`Self::request_frame`]: the same answer means the same pixels, 0 that only a read can tell.
    #[cfg(target_os = "linux")]
    fn frame_serial(&self, _page: PageId) -> u64 {
        0
    }
    #[cfg(target_os = "linux")]
    fn page_input(&self, _page: PageId, _input: &openarc_chrome::embed::PageInput) {}

    fn close(&self, page: PageId);
    /// Puts a page the engine opened itself ([`PageEvent::Opened`]) into `parent`.
    ///
    /// # Safety
    ///
    /// As for [`Self::create_page`].
    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        let _ = (page, parent);
        false
    }
    /// Install both passes together. Out-of-process engines send a single snapshot on a rebind.
    fn replace_page_shortcuts(&self, reserved: &[(gpui::Keystroke, u32)], unhandled: &[(gpui::Keystroke, u32)]) {
        self.replace_reserved_keys(reserved);
        for (key, id) in unhandled {
            self.reserve_unhandled_key(key, *id);
        }
    }
    /// Replaces all keys kept from pages. A press reports the assigned id in `PageEvent::ReservedKey`.
    fn replace_reserved_keys(&self, _keys: &[(gpui::Keystroke, u32)]) {}
    /// Reports `keystroke` as [`PageEvent::ReservedKey`] with `id` when a page leaves it alone: the page sees it
    /// first, and its own use of it (a web app's Ctrl+S) wins. Returns false when the engine cannot.
    fn reserve_unhandled_key(&self, keystroke: &gpui::Keystroke, id: u32) -> bool {
        let _ = (keystroke, id);
        false
    }
    /// Finds `text` in the page, forward or back; `find_next` moves on from the current match of the same text.
    /// [`PageEvent::FindResult`] reports the matches.
    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        let _ = (page, text, forward, find_next);
    }
    /// Ends a find and its highlighting.
    fn stop_finding(&self, page: PageId) {
        let _ = page;
    }
    /// A direct import into a regular profile. Only engines without that API use a page instead.
    fn import_profile_cookies(
        &self,
        _profile_path: Option<&str>,
        _cookies: &[openarc_core::import::CoreImportedCookie],
    ) -> Option<usize> {
        None
    }
    /// Silences the page's sound, or lets it play.
    /// The profile's extensions as JSON, as the engine lists them for the Mac app; `None` where it lists none.
    fn installed_extensions(&self, profile_path: &str) -> Option<String> {
        let _ = profile_path;
        None
    }
    /// Remove from OpenArc: whether the extension went.
    fn remove_extension(&self, profile_path: &str, extension_id: &str) -> bool {
        let _ = (profile_path, extension_id);
        false
    }
    /// Turns an extension on or off: whether it did. Engines that cannot leave it as it is.
    fn set_extension_enabled(&self, profile_path: &str, extension_id: &str, enabled: bool) -> bool {
        let _ = (profile_path, extension_id, enabled);
        false
    }
    /// Runs an extension's toolbar action: what it did, as JSON.
    fn run_extension_action(&self, profile_path: &str, extension_id: &str) -> Option<String> {
        let _ = (profile_path, extension_id);
        None
    }
    /// Runs one of an extension's named commands, as its shortcut does: whether the engine could.
    fn run_extension_command(&self, profile_path: &str, extension_id: &str, command: &str) -> bool {
        let _ = (profile_path, extension_id, command);
        false
    }
    /// Sets the scripts each frame's new document runs as it starts, in the page's own world, from the frame's
    /// address (a site's Boost). Engines without such a hook run none.
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        let _ = provider;
    }
    /// Whether the engine handled the change in its own document-start script world.
    fn set_document_dark_mode(&self, _page: PageId, _on: bool) -> bool {
        false
    }
    /// Runs `script` in the page; `done` gets its value as text, `None` where the engine cannot run scripts.
    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let _ = (page, script);
        done(None);
    }
    /// The process that renders the page, for the task manager; `None` where the engine does not say.
    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        let _ = page;
        None
    }
    /// The whole page at most `pixel_width` pixels wide as PNG data, for the tab switcher; `None` where the engine
    /// cannot picture it.
    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let _ = (page, pixel_width);
        done(None);
    }
    /// An image of the page (`url`, the address its context menu named) at its own size as PNG data, for Capture
    /// Image; `None` where the page cannot hand it over. Engines without their own way read it in the page: the
    /// shown picture drawn into a canvas, else the address loaded in the page's origin, both of which a picture from
    /// another site without CORS refuses.
    fn download_image(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        self.download_image_via_canvas(page, url, done);
    }
    fn download_image_via_canvas(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        self.evaluate(
            page,
            &image_bytes_script(url),
            Box::new(move |answer| {
                let encoded = answer.and_then(|answer| serde_json::from_str::<String>(&answer).ok().or(Some(answer)));
                done(
                    encoded
                        .filter(|encoded| !encoded.is_empty())
                        .and_then(|encoded| openarc_core::base64::decode(&encoded).and_then(|bytes| png_bytes(&bytes))),
                )
            }),
        );
    }
    /// A part of the page as shown, at full size, as PNG data: `fraction` is x, y, width and height as fractions of
    /// the page's view, y downward (Capture Area); `None` where the engine cannot picture it.
    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let _ = (page, fraction);
        done(None);
    }
    fn set_muted(&self, page: PageId, muted: bool) {
        let _ = (page, muted);
    }
    /// Translates the page in place into `language`: 0 when the engine can't, 1 when it started, 2 when the page is
    /// already in it.
    fn translate(&self, page: PageId, language: &str) -> i32 {
        let _ = (page, language);
        0
    }
    fn revert_translation(&self, page: PageId) {
        let _ = page;
    }
    /// 0: not translated, 1: translating, 2: translated.
    fn translation_state(&self, page: PageId) -> i32 {
        let _ = page;
        0
    }
    /// Plays, pauses or skips the page's media, or toggles its call's microphone or camera.
    fn control_media(&self, page: PageId, action: MediaAction) {
        let _ = (page, action);
    }
    /// The volume of the page's audio and video, from 0 to 1.
    fn set_media_volume(&self, page: PageId, volume: f64) {
        let _ = (page, volume);
    }
    /// Puts the page's playing video in Picture in Picture, or takes it out; [`PageEvent::PictureInPictureChanged`]
    /// follows when it went.
    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        let _ = (page, active);
    }
    /// The explicit View command can open a paused video. Automatic tab switches must not.
    fn toggle_picture_in_picture(&self, page: PageId, currently_open: bool) {
        self.set_picture_in_picture(page, !currently_open);
    }

    /// Answers `page`'s [`PageEvent::DisplayMediaRequested`]: what the picker chose, or `None` when it was cancelled.
    fn answer_display_media(&self, page: PageId, request: u64, source: Option<DisplaySource>) {
        let _ = (page, request, source);
    }

    /// Shares `tab` in place of the tab `page` shares now (Share This Tab Instead); false when it shares none.
    fn share_tab_instead(&self, page: PageId, tab: PageId) -> bool {
        let _ = (page, tab);
        false
    }

    /// Takes the page out of fullscreen ([`PageEvent::FullscreenChanged`]) when it is in.
    fn exit_fullscreen(&self, _page: PageId) {}
    /// Acts on the page's last [`PageEvent::ContextMenu`]: `command` is inspect, copy_image, save_image, save_link,
    /// undo, redo, cut, copy, paste, paste_plain, delete, select_all, replace_misspelling, add_to_dictionary or
    /// devtools; `argument` the address or word it takes; `point` the menu's point.
    fn context_command(&self, page: PageId, command: &str, argument: &str, point: (i32, i32)) {
        let _ = (page, command, argument, point);
    }
    /// Answers [`PageEvent::DialogRequested`]: OK (`accepted`) or Cancel, with a prompt's text.
    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        let _ = (dialog, accepted, text);
    }
    /// Answers a [`PageDialogKind::SignIn`] prompt with a username and password, or `None` to cancel it.
    fn answer_sign_in(&self, dialog: u64, credentials: Option<(String, String)>) {
        let _ = (dialog, credentials);
    }
    /// Only system web views opting into the shell's media settings can confirm a regular store.
    fn permission_matches(&self, _page: PageId, _prompt: u64, _profile: &str) -> bool {
        false
    }
    /// Answers [`PageEvent::PermissionRequested`]: allow, block, or `None` to close the prompt unanswered.
    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        let _ = (prompt, allowed);
    }
    /// Cancels a download [`PageEvent::DownloadUpdated`] reported.
    fn cancel_download(&self, id: u32) {
        let _ = id;
    }
    /// Lets a download reported with [`Download::insecure`] or [`Download::harmful`] finish; [`Self::cancel_download`]
    /// refuses it.
    fn accept_insecure_download(&self, id: u32) {
        let _ = id;
    }
    /// Fills a saved sign-in only while the frame still has the exact origin supplied in `url_prefix`.
    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        let _ = (page, frame, url_prefix, username, password);
    }
    /// Runs a DevTools protocol method on the page with `params` (JSON); `done` gets the result's JSON, `None` where
    /// the engine has no DevTools or the method failed.
    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let _ = (page, method, params);
        done(None);
    }
    /// Closes the page after its own question, if it has one (`beforeunload`): [`PageEvent::Closed`] follows, or
    /// [`PageEvent::CloseKept`] when the person stays. The engine itself gives up on a page that does not answer.
    /// `false` for a page with nothing to ask and an engine that cannot; the page is then as it was.
    fn close_asking(&self, page: PageId) -> bool {
        let _ = page;
        false
    }
    /// The page profile's content setting `kind` (`location`, `sound`, …) for the site of `url`, or the profile's
    /// default for an empty `url`, numbered as Chromium's `ContentSetting`; `None` where the engine can't say.
    fn content_setting(&self, page: PageId, url: &str, kind: &str) -> Option<i32> {
        let _ = (page, url, kind);
        None
    }
    /// Sets the page profile's content setting `kind` for the site of `url`; 0 is the profile's default.
    fn set_content_setting(&self, page: PageId, url: &str, kind: &str, value: i32) {
        let _ = (page, url, kind, value);
    }
    /// Reloads the page past its cache.
    fn reload_ignoring_cache(&self, page: PageId) {
        self.command(page, PageCommand::Reload);
    }
    /// The page's zoom level: 0 is 100 %, each step of 1 a factor of 1.2; 0 where the engine has no zoom.
    fn zoom_level(&self, page: PageId) -> f64 {
        let _ = page;
        0.
    }
    fn set_zoom_level(&self, page: PageId, level: f64) {
        let _ = (page, level);
    }
    /// Prints the page through the engine's own print preview, where it has one.
    fn print(&self, page: PageId) {
        let _ = page;
    }
    fn can_cast(&self, page: PageId) -> bool {
        self.page_engine_name(page) == "chrome"
    }
    /// Offers the page to a cast device through the engine's own dialog, where it has one (the Chrome engine's).
    fn cast(&self, page: PageId) {
        let _ = page;
    }
    /// The page's certificate chain, leaf first, as DER; empty where the engine can't say.
    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        let _ = page;
        Vec::new()
    }
    /// Shows the page's Developer Tools on `panel` ("console", "network", "inspect"); `None` opens or closes them.
    /// Engines without their own tools show none.
    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        let _ = (page, panel);
    }
    /// Sends a text action such as `copyToFindPboard:` to the engine's own view of the page, as AppKit's menus
    /// send it; whether a view took it.
    fn send_action(&self, page: PageId, selector: &str) -> bool {
        let _ = (page, selector);
        false
    }
    /// Saves the page to `path`: `format` 0 is the complete page with its files, 1 a single file, 2 its HTML only;
    /// whether the engine started it.
    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        let _ = (page, path, format);
        false
    }
    /// Closes every page; [`PageEvent::AllClosed`] follows and the engine's message loop returns.
    fn quit(&self);
}

/// The address a Chrome engine page loads for `url`: openarc:// addresses of Chromium's own pages (extensions,
/// settings, version) load those pages.
fn chrome_load_url(url: &str) -> String {
    openarc_core::web::internal_urls::chrome_engine_load_url(url.to_owned())
}

/// The address a Chrome engine page shows for the one it committed: chrome:// pages show under openarc://.
fn chrome_display_url(url: String) -> String {
    openarc_core::web::internal_urls::chrome_engine_display_url(url)
}

/// The Windows virtual-key code and modifier flags (shift 1, control 2, alt 4, command 8, as OpenArc's Chrome layer
/// numbers them) engines report a GPUI keystroke with, on every platform.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn reserved_key(keystroke: &gpui::Keystroke) -> Option<(i32, u32)> {
    let code = windows_key_code(&keystroke.key)?;
    let modifiers = &keystroke.modifiers;
    let flags = [(modifiers.shift, 1), (modifiers.control, 2), (modifiers.alt, 4), (modifiers.platform, 8)]
        .into_iter()
        .filter(|(down, _)| *down)
        .fold(0, |flags, (_, flag)| flags | flag);
    Some((code, flags))
}

/// The Windows virtual-key code Chromium reports for a GPUI key name, on every platform.
fn windows_key_code(key: &str) -> Option<i32> {
    let code = match key {
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "tab" => 0x09,
        "enter" => 0x0d,
        "escape" => 0x1b,
        "space" => 0x20,
        "backspace" => 0x08,
        "delete" => 0x2e,
        "[" => 0xdb,
        "]" => 0xdd,
        "," => 0xbc,
        "." => 0xbe,
        "/" => 0xbf,
        "`" => 0xc0,
        ";" => 0xba,
        "'" => 0xde,
        "\\" => 0xdc,
        "-" => 0xbd,
        "=" => 0xbb,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(char), None) if char.is_ascii_alphanumeric() => char.to_ascii_uppercase() as i32,
                _ => match key.strip_prefix('f').and_then(|number| number.parse::<i32>().ok()) {
                    Some(number @ 1..=24) => 0x6f + number,
                    _ => return None,
                },
            }
        }
    };
    Some(code)
}

/// The store's extension actions and the icon in Chromium's own pages.
fn chrome_product_script(url: &str, icon: impl FnOnce() -> Option<Vec<u8>>) -> Option<String> {
    if url.starts_with("chrome://") {
        return Some(
            include_str!("engine/product_logo.js")
                .replace("__VERSION__", &serde_json::to_string(&crate::ui::whats_new::current_version().0).ok()?)
                .replace("__ICON__", &openarc_core::share::png_data_url(&icon()?)),
        );
    }
    if url.starts_with("https://chromewebstore.google.com/") {
        return Some(include_str!("engine/web_store.js").to_owned());
    }
    None
}

/// All Chrome windows share one callback. Keep the blocker's styles on private pages,
/// but never consult the regular profile's Boosts or userscripts, including for subframes.
fn chrome_document_scripts(
    page: PageId,
    frame_url: &str,
    document_url: &str,
    main_frame: bool,
    boosts: &dyn Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let mut scripts: Vec<String> =
        crate::content_blocking::hiding_script(page, frame_url, document_url, main_frame).into_iter().collect();
    if main_frame {
        scripts.extend(chrome_product_script(frame_url, || crate::ui::assets::application_icon_png(128., 2.)));
    }
    if crate::userscripts::is_private_page(page) {
        return scripts;
    }
    if main_frame {
        #[cfg(target_os = "macos")]
        scripts.extend(crate::ui::space_theme::sharing::script(page));
        scripts.push(crate::protocol_handlers::page_script());
    }
    scripts.extend(boosts(frame_url));
    scripts.extend(crate::userscripts::page_scripts(page, main_frame));
    scripts
}

/// BrowserChromeEngine.importCookies takes Chromium's original clock, SameSite value and domain attribute.
#[cfg(any(target_os = "macos", test))]
fn chrome_cookie(cookie: &openarc_core::import::CoreImportedCookie) -> serde_json::Value {
    let scheme = if cookie.is_secure { "https" } else { "http" };
    let host = cookie.host.strip_prefix('.').unwrap_or(&cookie.host);
    serde_json::json!({
        "url": format!("{scheme}://{host}{}", cookie.path),
        "domain": if cookie.host.starts_with('.') { cookie.host.as_str() } else { "" },
        "name": cookie.name,
        "value": cookie.value,
        "path": cookie.path,
        "expires": cookie.expires,
        "secure": cookie.is_secure,
        "httpOnly": cookie.is_http_only,
        "sameSite": cookie.same_site,
    })
}

#[test]
fn chrome_profile_import_keeps_host_only_cookies_separate_and_preserves_expiry() {
    let mut cookie = openarc_core::import::CoreImportedCookie {
        host: "example.test".into(),
        name: "__Host-id".into(),
        value: "fixture".into(),
        path: "/".into(),
        expires: 13_554_321_123_456_789,
        is_secure: true,
        is_http_only: true,
        same_site: 1,
    };
    let host = chrome_cookie(&cookie);
    assert_eq!(host["url"], "https://example.test/");
    assert_eq!(host["domain"], "");
    assert_eq!(host["expires"].as_i64(), Some(cookie.expires));
    assert_eq!(host["sameSite"], 1);
    assert_eq!(host["httpOnly"], true);
    cookie.host = ".example.test".into();
    cookie.name = "id".into();
    cookie.path = "/app".into();
    cookie.is_secure = false;
    let domain = chrome_cookie(&cookie);
    assert_eq!(domain["url"], "http://example.test/app");
    assert_eq!(domain["domain"], ".example.test");
}

/// OpenArc's Chrome engine: Chrome's own framework with OpenArc's layer (docs/chrome-engine.md).
#[cfg(target_os = "macos")]
pub struct ChromeEngine;

#[cfg(target_os = "macos")]
impl ChromeEngine {
    pub fn event(event: openarc_chrome::PageEvent) -> PageEvent {
        use openarc_chrome::PageEvent as Chrome;
        match event {
            Chrome::Created(page) => PageEvent::Created(page),
            // Chromium's own pages show under openarc://, as the AppKit interface's tabs show them.
            Chrome::AddressChanged(page, url) if page & LADYBIRD_PAGE_TAG != 0 => {
                PageEvent::AddressChanged(page, ladybird::display_url(url))
            }
            Chrome::AddressChanged(page, url) => PageEvent::AddressChanged(page, chrome_display_url(url)),
            Chrome::TitleChanged(page, title) => PageEvent::TitleChanged(page, title),
            Chrome::FaviconChanged(page, url) => PageEvent::FaviconChanged(page, url),
            Chrome::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward }
            }
            Chrome::OpenRequested { opener, url, foreground } => PageEvent::OpenRequested { opener, url, foreground },
            Chrome::Opened { opener, page, url, foreground } => {
                let opened = PageEvent::Opened { opener, page, url, foreground };
                opened.inherit_page_privacy();
                opened
            }
            Chrome::Focused(page) => PageEvent::Focused(page),
            Chrome::ExtensionPanel { page, url, open, contextual } => {
                PageEvent::ExtensionPanel { page, url, open, contextual }
            }
            Chrome::ActionPopup { page, url, request } => PageEvent::ActionPopup { page, url, request },
            Chrome::AudibleChanged { page, audible } => PageEvent::AudibleChanged { page, audible },
            Chrome::MediaChanged { page, audible, playing, paused, video, title } => {
                PageEvent::MediaChanged { page, audible, playing, paused, video, title }
            }
            Chrome::StatusChanged(page, url) => PageEvent::StatusChanged(page, url),
            Chrome::SecurityChanged { page, url, level } => PageEvent::SecurityChanged { page, url, level },
            Chrome::RenderProcessGone { page, status } => PageEvent::RenderProcessGone { page, status },
            Chrome::PictureInPictureChanged { page, active } => PageEvent::PictureInPictureChanged { page, active },
            Chrome::CaptureChanged { page, video, audio } => PageEvent::CaptureChanged { page, video, audio },
            Chrome::FindResult { page, matches, active, final_update } => {
                PageEvent::FindResult { page, matches, active, final_update }
            }
            Chrome::PermissionRequested { page, prompt, origin, kinds } => {
                PageEvent::PermissionRequested { page, prompt, origin, kinds }
            }
            Chrome::PermissionWithdrawn { page, prompt } => PageEvent::PermissionWithdrawn { page, prompt },
            Chrome::PasswordSubmitted { page, url, username, password } => {
                PageEvent::PasswordSubmitted { page, url, username, password }
            }
            Chrome::PasswordFormFound { page, frame, url } => PageEvent::PasswordFormFound { page, frame, url },
            Chrome::DownloadUpdated(download) => PageEvent::DownloadUpdated(download),
            Chrome::Closed(page) => {
                crate::content_blocking::forget_page(page);
                PageEvent::Closed(page)
            }
            Chrome::AllClosed => PageEvent::AllClosed,
            Chrome::ReservedKey(page, id) => PageEvent::ReservedKey(page, id),
            Chrome::FullscreenChanged { page, fullscreen } => PageEvent::FullscreenChanged { page, fullscreen },
            Chrome::KeyOffered { page, key_code, characters, modifiers, unhandled } => {
                PageEvent::KeyOffered { page, key_code, characters, modifiers, unhandled }
            }
            Chrome::ContextMenu(page, json) => PageEvent::ContextMenu(page, ContextMenuParams::from_json(&json)),
            Chrome::ModifierReleased { page, .. } => PageEvent::ModifierReleased(page),
            Chrome::DialogRequested { page, dialog, kind, origin, message, default_text } => {
                PageEvent::DialogRequested { page, dialog, kind: dialog_kind(kind), message, default_text, origin }
            }
            Chrome::DialogClosed { page, dialog } => PageEvent::DialogClosed { page, dialog },
            Chrome::ActivateRequested(page) => PageEvent::ActivateRequested(page),
            Chrome::CloseKept(page) => PageEvent::CloseKept(page),
            Chrome::NotificationShown(notification) => PageEvent::NotificationShown(notification),
            Chrome::NotificationClosed(id) => PageEvent::NotificationClosed(id),
            Chrome::DisplayMediaRequested { page, request, origin, sources_json } => {
                PageEvent::DisplayMediaRequested { page, request, origin, sources_json }
            }
            Chrome::TabShareChanged { page, shared } => {
                PageEvent::TabShareChanged { page, shared: (shared != 0).then_some(shared) }
            }
        }
    }
}

/// The shell's kind of a Chrome engine dialog.
fn dialog_kind(kind: openarc_chrome::DialogKind) -> PageDialogKind {
    match kind {
        openarc_chrome::DialogKind::Alert => PageDialogKind::Alert,
        openarc_chrome::DialogKind::Confirm => PageDialogKind::Confirm,
        openarc_chrome::DialogKind::Prompt => PageDialogKind::Prompt,
        openarc_chrome::DialogKind::BeforeUnload => PageDialogKind::BeforeUnload,
        openarc_chrome::DialogKind::SignIn => PageDialogKind::SignIn,
    }
}

#[cfg(target_os = "macos")]
impl PageEngine for ChromeEngine {
    fn name(&self) -> &'static str {
        "chrome"
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { self.create_page_in_profile(parent, size, url, hidden, None) }
    }

    unsafe fn create_page_in_profile(
        &self,
        parent: *mut c_void,
        _size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
    ) -> Option<PageId> {
        crate::extensions::prepare_profile(profile_path);
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::create_page(parent, &chrome_load_url(url), hidden, profile_path) }
            .inspect(|page| crate::content_blocking::note_page(*page, profile_path))
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        let page = unsafe { openarc_chrome::create_ephemeral_page(parent, &chrome_load_url(url), hidden) };
        if let Some(page) = page {
            crate::userscripts::note_private_page(page);
        }
        page
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    fn load(&self, page: PageId, url: &str) {
        openarc_chrome::load_url(page, &chrome_load_url(url));
    }

    fn command(&self, page: PageId, command: PageCommand) {
        openarc_chrome::command(
            page,
            match command {
                PageCommand::Back => 0,
                PageCommand::Forward => 1,
                PageCommand::Reload => 2,
                PageCommand::Stop => 3,
            },
        );
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        openarc_chrome::set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        openarc_chrome::set_focus(page, focus);
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        openarc_chrome::find(page, text, forward, find_next);
    }

    fn stop_finding(&self, page: PageId) {
        openarc_chrome::stop_finding(page);
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_chrome::evaluate(page, script, done);
    }
    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        openarc_chrome::renderer_process_id(page)
    }
    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        openarc_chrome::capture_preview(page, pixel_width, done);
    }
    fn download_image(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        openarc_chrome::download_image(page, url, done);
    }
    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        openarc_chrome::capture_region(page, fraction, done);
    }
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        openarc_chrome::set_document_scripts(move |page, frame_url, document_url, main_frame| {
            chrome_document_scripts(page, frame_url, document_url, main_frame, &*provider)
        });
    }
    fn import_profile_cookies(
        &self,
        profile_path: Option<&str>,
        cookies: &[openarc_core::import::CoreImportedCookie],
    ) -> Option<usize> {
        let batch = serde_json::Value::Array(cookies.iter().map(chrome_cookie).collect());
        Some(openarc_chrome::import_cookies(profile_path, &batch.to_string()))
    }
    fn installed_extensions(&self, profile_path: &str) -> Option<String> {
        crate::extensions::installed_on_mac(profile_path)
    }
    fn run_extension_action(&self, profile_path: &str, extension_id: &str) -> Option<String> {
        openarc_chrome::run_extension_action(profile_path, extension_id)
    }
    fn run_extension_command(&self, profile_path: &str, extension_id: &str, command: &str) -> bool {
        openarc_chrome::run_extension_command(profile_path, extension_id, command)
    }
    fn remove_extension(&self, profile_path: &str, extension_id: &str) -> bool {
        openarc_chrome::remove_extension(profile_path, extension_id)
    }
    fn set_extension_enabled(&self, profile_path: &str, extension_id: &str, enabled: bool) -> bool {
        openarc_chrome::set_extension_enabled(profile_path, extension_id, enabled)
    }
    fn set_muted(&self, page: PageId, muted: bool) {
        openarc_chrome::set_muted(page, muted);
    }
    fn translate(&self, page: PageId, language: &str) -> i32 {
        openarc_chrome::translate(page, language)
    }
    fn revert_translation(&self, page: PageId) {
        openarc_chrome::revert_translation(page);
    }
    fn translation_state(&self, page: PageId) -> i32 {
        openarc_chrome::translation_state(page)
    }
    fn control_media(&self, page: PageId, action: MediaAction) {
        openarc_chrome::control_media(page, action.name());
    }
    fn set_media_volume(&self, page: PageId, volume: f64) {
        openarc_chrome::set_media_volume(page, volume);
    }
    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        openarc_chrome::set_picture_in_picture(page, active);
    }

    fn toggle_picture_in_picture(&self, page: PageId, _currently_open: bool) {
        openarc_chrome::toggle_picture_in_picture(page);
    }

    fn answer_display_media(&self, _page: PageId, request: u64, source: Option<DisplaySource>) {
        match source {
            Some(DisplaySource::Tab(tab)) => openarc_chrome::display_media_answer(request, None, Some(tab)),
            Some(DisplaySource::Media(id)) => openarc_chrome::display_media_answer(request, Some(&id), None),
            None => openarc_chrome::display_media_answer(request, None, None),
        }
    }

    fn share_tab_instead(&self, page: PageId, tab: PageId) -> bool {
        openarc_chrome::share_tab_instead(page, tab)
    }

    fn exit_fullscreen(&self, page: PageId) {
        openarc_chrome::exit_fullscreen(page);
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        openarc_chrome::answer_permission(prompt, allowed);
    }

    fn cancel_download(&self, id: u32) {
        openarc_chrome::cancel_download(id);
    }

    fn accept_insecure_download(&self, id: u32) {
        openarc_chrome::accept_insecure_download(id);
    }

    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        openarc_chrome::fill_password(page, frame, url_prefix, username, password);
    }

    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_chrome::devtools(page, method, params, done);
    }

    fn close_asking(&self, page: PageId) -> bool {
        openarc_chrome::close_asking(page)
    }

    fn content_setting(&self, page: PageId, url: &str, kind: &str) -> Option<i32> {
        openarc_chrome::content_setting(page, url, kind)
    }

    fn set_content_setting(&self, page: PageId, url: &str, kind: &str, value: i32) {
        openarc_chrome::set_content_setting(page, url, kind, value);
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        openarc_chrome::reload_ignoring_cache(page);
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        openarc_chrome::zoom_level(page)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        openarc_chrome::set_zoom_level(page, level);
    }

    fn print(&self, page: PageId) {
        openarc_chrome::print(page);
    }

    fn cast(&self, page: PageId) {
        openarc_chrome::cast(page);
    }

    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        openarc_chrome::certificate_chain(page)
    }

    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        openarc_chrome::show_devtools(page, panel);
    }

    fn send_action(&self, page: PageId, selector: &str) -> bool {
        openarc_chrome::send_action(page, selector)
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        openarc_chrome::save_page(page, path, format)
    }

    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {}

    fn close(&self, page: PageId) {
        openarc_chrome::close(page);
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::attach_page(page, parent) }
    }

    fn quit(&self) {
        openarc_chrome::quit();
    }
}

/// OpenArc's Chrome engine on Windows and Linux: the shell runs inside Chrome's process, which loaded it, and drives
/// pages through the engine's table (openarc_chrome::embed, Chromium/engine/openarc/openarc_embed.h).
#[cfg(not(target_os = "macos"))]
pub struct EmbeddedChromeEngine;

#[cfg(not(target_os = "macos"))]
impl EmbeddedChromeEngine {
    pub fn event(event: openarc_chrome::PageEvent) -> PageEvent {
        use openarc_chrome::PageEvent as Chrome;
        match event {
            Chrome::Created(page) => PageEvent::Created(page),
            // Chromium's own pages show under openarc://, as the AppKit interface's tabs show them.
            Chrome::AddressChanged(page, url) => PageEvent::AddressChanged(page, chrome_display_url(url)),
            Chrome::TitleChanged(page, title) => PageEvent::TitleChanged(page, title),
            Chrome::FaviconChanged(page, url) => PageEvent::FaviconChanged(page, url),
            Chrome::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward }
            }
            Chrome::OpenRequested { opener, url, foreground } => PageEvent::OpenRequested { opener, url, foreground },
            Chrome::Opened { opener, page, url, foreground } => {
                let opened = PageEvent::Opened { opener, page, url, foreground };
                opened.inherit_page_privacy();
                opened
            }
            Chrome::Focused(page) => PageEvent::Focused(page),
            Chrome::ExtensionPanel { page, url, open, contextual } => {
                PageEvent::ExtensionPanel { page, url, open, contextual }
            }
            Chrome::AudibleChanged { page, audible } => PageEvent::AudibleChanged { page, audible },
            Chrome::MediaChanged { page, audible, playing, paused, video, title } => {
                PageEvent::MediaChanged { page, audible, playing, paused, video, title }
            }
            Chrome::StatusChanged(page, url) => PageEvent::StatusChanged(page, url),
            Chrome::SecurityChanged { page, url, level } => PageEvent::SecurityChanged { page, url, level },
            Chrome::RenderProcessGone { page, status } => PageEvent::RenderProcessGone { page, status },
            Chrome::PictureInPictureChanged { page, active } => PageEvent::PictureInPictureChanged { page, active },
            Chrome::CaptureChanged { page, video, audio } => PageEvent::CaptureChanged { page, video, audio },
            Chrome::FindResult { page, matches, active, final_update } => {
                PageEvent::FindResult { page, matches, active, final_update }
            }
            Chrome::PermissionRequested { page, prompt, origin, kinds } => {
                PageEvent::PermissionRequested { page, prompt, origin, kinds }
            }
            Chrome::PermissionWithdrawn { page, prompt } => PageEvent::PermissionWithdrawn { page, prompt },
            Chrome::PasswordSubmitted { page, url, username, password } => {
                PageEvent::PasswordSubmitted { page, url, username, password }
            }
            Chrome::PasswordFormFound { page, frame, url } => PageEvent::PasswordFormFound { page, frame, url },
            Chrome::DownloadUpdated(download) => PageEvent::DownloadUpdated(download),
            Chrome::Closed(page) => {
                crate::content_blocking::forget_page(page);
                PageEvent::Closed(page)
            }
            Chrome::AllClosed => PageEvent::AllClosed,
            Chrome::ReservedKey(page, id) => PageEvent::ReservedKey(page, id),
            Chrome::FullscreenChanged { page, fullscreen } => PageEvent::FullscreenChanged { page, fullscreen },
            Chrome::KeyOffered { page, key_code, characters, modifiers, unhandled } => {
                PageEvent::KeyOffered { page, key_code, characters, modifiers, unhandled }
            }
            Chrome::ContextMenu(page, json) => PageEvent::ContextMenu(page, ContextMenuParams::from_json(&json)),
            Chrome::ModifierReleased { page, .. } => PageEvent::ModifierReleased(page),
            Chrome::DialogRequested { page, dialog, kind, origin, message, default_text } => {
                PageEvent::DialogRequested { page, dialog, kind: dialog_kind(kind), message, default_text, origin }
            }
            Chrome::DialogClosed { page, dialog } => PageEvent::DialogClosed { page, dialog },
            Chrome::ActivateRequested(page) => PageEvent::ActivateRequested(page),
            Chrome::CloseKept(page) => PageEvent::CloseKept(page),
            Chrome::NotificationShown(notification) => PageEvent::NotificationShown(notification),
            Chrome::NotificationClosed(id) => PageEvent::NotificationClosed(id),
            Chrome::DisplayMediaRequested { page, request, origin, sources_json } => {
                PageEvent::DisplayMediaRequested { page, request, origin, sources_json }
            }
            Chrome::TabShareChanged { page, shared } => {
                PageEvent::TabShareChanged { page, shared: (shared != 0).then_some(shared) }
            }
        }
    }
}

/// The explicit View command, matching Chrome's Mac togglePictureInPicture. Unlike a tab switch, it
/// can take a paused video too. The engine's regular Picture in Picture callback reports the result.
#[cfg(any(not(target_os = "macos"), test))]
fn manual_picture_in_picture(currently_open: bool, has_devtools: bool) -> Option<serde_json::Value> {
    if currently_open || !has_devtools {
        return None;
    }
    Some(serde_json::json!({
        "userGesture": true,
        "expression": r#"(() => {
            if (document.pictureInPictureElement) return;
            const video = [...document.querySelectorAll('video')].find(v => !v.paused) || document.querySelector('video');
            if (video) video.requestPictureInPicture().catch(() => {});
        })()"#,
    }))
}

/// A part of a picture of a page's whole viewport as PNG: `fraction` of it (x, y, width, height, y downward), made
/// `pixel_width` pixels wide when it is wider. None for a picture that does not decode.
#[cfg(any(not(target_os = "macos"), test))]
fn cut_picture(picture: &[u8], fraction: [f64; 4], pixel_width: Option<f64>) -> Option<Vec<u8>> {
    let image = image::load_from_memory(picture).ok()?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    let [x, y, part_width, part_height] = fraction;
    let left = ((x * f64::from(width)).round() as u32).min(width - 1);
    let top = ((y * f64::from(height)).round() as u32).min(height - 1);
    let cut_width = ((part_width * f64::from(width)).round() as u32).clamp(1, width - left);
    let cut_height = ((part_height * f64::from(height)).round() as u32).clamp(1, height - top);
    let mut part = image.crop_imm(left, top, cut_width, cut_height);
    if let Some(pixels) = pixel_width.map(|pixels| pixels.round().max(1.) as u32)
        && pixels < cut_width
    {
        let scaled_height = (f64::from(cut_height) * f64::from(pixels) / f64::from(cut_width)).round().max(1.) as u32;
        part = part.thumbnail_exact(pixels, scaled_height);
    }
    let mut png = Vec::new();
    part.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// A part of a Chrome page as PNG through DevTools (the page's own session): a picture of the viewport as it is, cut
/// and scaled here. Pictures the page as it renders, so nothing asks for screen recording. DevTools is never asked
/// for a clip or a scale: for either it resizes the page's view to the clip and emulates the scale until the picture
/// comes, and a page hidden meanwhile gives none, so it came back shrunk in a corner of its place.
#[cfg(not(target_os = "macos"))]
fn devtools_capture(
    page: PageId,
    fraction: [f64; 4],
    pixel_width: Option<f64>,
    done: Box<dyn FnOnce(Option<Vec<u8>>)>,
) {
    // A preview is scaled down anyway: JPEG comes and decodes sooner. A part kept at its own size stays lossless.
    let params = if pixel_width.is_some() {
        serde_json::json!({ "format": "jpeg", "quality": 80, "captureBeyondViewport": false })
    } else {
        serde_json::json!({ "format": "png", "captureBeyondViewport": false })
    };
    openarc_chrome::embed::devtools(
        page,
        "Page.captureScreenshot",
        &params.to_string(),
        Box::new(move |result| {
            let picture = result
                .and_then(|result| serde_json::from_str::<serde_json::Value>(&result).ok())
                .and_then(|result| result.get("data")?.as_str().map(str::to_owned))
                .and_then(|data| openarc_core::base64::decode(&data))
                .filter(|picture| !picture.is_empty());
            let whole = fraction == [0., 0., 1., 1.] && pixel_width.is_none();
            done(
                picture.and_then(
                    |picture| if whole { Some(picture) } else { cut_picture(&picture, fraction, pixel_width) },
                ),
            );
        }),
    );
}

#[cfg(not(target_os = "macos"))]
impl PageEngine for EmbeddedChromeEngine {
    fn name(&self) -> &'static str {
        "chrome"
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        unsafe { self.create_page_in_profile(parent, size, url, hidden, None) }
    }

    /// A Space's pages keep the data of its profile, from an engine that has profiles (a version 10 table).
    unsafe fn create_page_in_profile(
        &self,
        parent: *mut c_void,
        size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
    ) -> Option<PageId> {
        let parent = parent as usize as u64;
        let url = chrome_load_url(url);
        // An older engine table returns None here. Never retry the URL in Default.
        let page = if profile_path.is_some() {
            openarc_chrome::embed::create_page_in_profile(parent, size, &url, hidden, profile_path, false)
        } else {
            openarc_chrome::embed::create_page(parent, size, &url, hidden)
        };
        page.inspect(|page| crate::content_blocking::note_page(*page, profile_path))
    }

    /// An incognito window's pages: the off-the-record profile's, which keeps nothing.
    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        let page = openarc_chrome::embed::create_page_in_profile(
            parent as usize as u64,
            (1, 1),
            &chrome_load_url(url),
            hidden,
            None,
            true,
        );
        if let Some(page) = page {
            crate::userscripts::note_private_page(page);
        }
        page
    }

    fn has_private_pages(&self) -> bool {
        openarc_chrome::embed::has_profiles()
    }

    fn load(&self, page: PageId, url: &str) {
        openarc_chrome::embed::load(page, &chrome_load_url(url));
    }

    fn command(&self, page: PageId, command: PageCommand) {
        openarc_chrome::embed::command(
            page,
            match command {
                PageCommand::Back => 0,
                PageCommand::Forward => 1,
                PageCommand::Reload => 2,
                PageCommand::Stop => 3,
            },
        );
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        // On Windows showing a page's widget activates and focuses windows, whose messages reach the shell's window
        // at once: from the message loop, outside the GPUI update that asked.
        #[cfg(windows)]
        openarc_native::on_message_loop(move || {
            if hidden {
                openarc_chrome::embed::set_hidden(page, true);
            } else {
                openarc_native::show_page_preserving_popup(|| openarc_chrome::embed::set_hidden(page, false));
            }
        });
        #[cfg(not(windows))]
        openarc_chrome::embed::set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        #[cfg(windows)]
        openarc_native::on_message_loop(move || openarc_chrome::embed::set_focus(page, focus));
        #[cfg(not(windows))]
        openarc_chrome::embed::set_focus(page, focus);
    }

    #[cfg(target_os = "linux")]
    fn set_device_scale(&self, page: PageId, scale: f32) {
        openarc_chrome::embed::page_scale(page, scale);
    }

    #[cfg(target_os = "linux")]
    fn request_frame(&self, page: PageId, done: openarc_chrome::embed::FrameDone) {
        openarc_chrome::embed::request_frame(page, done);
    }
    #[cfg(target_os = "linux")]
    fn set_occluded(&self, page: PageId, occluded: bool) {
        openarc_chrome::embed::set_occluded(page, occluded);
    }
    #[cfg(target_os = "linux")]
    fn frame_serial(&self, page: PageId) -> u64 {
        openarc_chrome::embed::frame_serial(page)
    }
    #[cfg(target_os = "linux")]
    fn page_input(&self, page: PageId, input: &openarc_chrome::embed::PageInput) {
        openarc_chrome::embed::page_input(page, input);
    }

    fn set_bounds(&self, page: PageId, bounds: (i32, i32, i32, i32)) {
        openarc_chrome::embed::set_bounds(page, bounds);
    }

    fn set_frame(&self, page: PageId, frame: (i32, i32, i32, i32)) -> bool {
        openarc_chrome::embed::set_frame(page, frame)
    }

    fn close(&self, page: PageId) {
        openarc_chrome::embed::close(page);
    }

    fn close_asking(&self, page: PageId) -> bool {
        // An engine whose DevTools do not answer closes the page unasked; one already gone is ignored.
        let closed = move |answer: Option<String>| {
            if answer.is_none() {
                openarc_chrome::embed::close(page);
            }
        };
        openarc_chrome::embed::devtools(page, "Page.close", "{}", Box::new(closed));
        true
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        // Hidden at first: the shell shows it and gives it its size once it has a place.
        openarc_chrome::embed::attach_page(page, parent as usize as u64, (1, 1), true)
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        openarc_chrome::embed::find(page, text, forward, find_next);
    }

    fn stop_finding(&self, page: PageId) {
        openarc_chrome::embed::stop_finding(page);
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        openarc_chrome::embed::answer_permission(prompt, allowed);
    }

    fn cancel_download(&self, id: u32) {
        openarc_chrome::embed::cancel_download(id);
    }

    fn accept_insecure_download(&self, id: u32) {
        openarc_chrome::embed::accept_insecure_download(id);
    }

    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        openarc_chrome::embed::fill_password(page, frame, url_prefix, username, password);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        openarc_chrome::embed::set_muted(page, muted);
    }

    fn installed_extensions(&self, profile_path: &str) -> Option<String> {
        openarc_chrome::embed::installed_extensions(profile_path)
    }

    fn run_extension_action(&self, profile_path: &str, extension_id: &str) -> Option<String> {
        openarc_chrome::embed::run_extension_action(profile_path, extension_id)
    }

    fn run_extension_command(&self, profile_path: &str, extension_id: &str, command: &str) -> bool {
        openarc_chrome::embed::run_extension_command(profile_path, extension_id, command)
    }

    fn remove_extension(&self, profile_path: &str, extension_id: &str) -> bool {
        openarc_chrome::embed::remove_extension(profile_path, extension_id)
    }

    fn set_extension_enabled(&self, profile_path: &str, extension_id: &str, enabled: bool) -> bool {
        openarc_chrome::embed::set_extension_enabled(profile_path, extension_id, enabled)
    }

    fn replace_reserved_keys(&self, keys: &[(gpui::Keystroke, u32)]) {
        openarc_chrome::embed::clear_reserved_keys();
        for (keystroke, id) in keys {
            if let Some((code, flags)) = reserved_key(keystroke) {
                openarc_chrome::embed::reserve_key(code, flags, *id);
            } else if keystroke.key != "+" {
                // Ctrl++ also has a Ctrl+Shift+= binding for the engine.
                log::warn!("cannot keep {:?} from Chrome pages", keystroke.key);
            }
        }
    }

    fn reserve_unhandled_key(&self, keystroke: &gpui::Keystroke, id: u32) -> bool {
        let Some((code, flags)) = reserved_key(keystroke) else {
            return false;
        };
        // An engine older than the flag keeps the key under modifiers no press has: it never reports it.
        openarc_chrome::embed::reserve_key(code, flags | openarc_chrome::embed::KEY_UNHANDLED, id);
        true
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        openarc_chrome::embed::command(page, 4);
    }

    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        openarc_chrome::embed::set_document_scripts(move |page, frame_url, document_url, main_frame| {
            chrome_document_scripts(page, frame_url, document_url, main_frame, &*provider)
        });
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_chrome::embed::evaluate(page, script, done);
    }

    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_chrome::embed::devtools(page, method, params, done);
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        devtools_capture(page, [0., 0., 1., 1.], Some(pixel_width), done);
    }

    fn download_image(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        if openarc_chrome::embed::can_download_image() {
            openarc_chrome::embed::download_image(page, url, done);
        } else {
            self.download_image_via_canvas(page, url, done);
        }
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        devtools_capture(page, fraction, None, done);
    }

    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        openarc_chrome::embed::renderer_process_id(page)
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        openarc_chrome::embed::control_media(page, action.name());
    }

    fn set_media_volume(&self, page: PageId, volume: f64) {
        openarc_chrome::embed::set_media_volume(page, volume);
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        openarc_chrome::embed::set_picture_in_picture(page, active);
    }

    fn toggle_picture_in_picture(&self, page: PageId, currently_open: bool) {
        if let Some(request) = manual_picture_in_picture(currently_open, openarc_chrome::embed::has_page_devtools()) {
            self.devtools(page, "Runtime.evaluate", &request.to_string(), Box::new(|_| {}));
        } else {
            self.set_picture_in_picture(page, !currently_open);
        }
    }

    fn answer_display_media(&self, _page: PageId, request: u64, source: Option<DisplaySource>) {
        use openarc_chrome::embed::display_media_answer;
        match source {
            Some(DisplaySource::Tab(tab)) => display_media_answer(request, None, Some(tab)),
            Some(DisplaySource::Media(id)) => display_media_answer(request, Some(&id), None),
            None => display_media_answer(request, None, None),
        }
    }

    fn share_tab_instead(&self, page: PageId, tab: PageId) -> bool {
        openarc_chrome::embed::share_tab_instead(page, tab)
    }

    fn exit_fullscreen(&self, page: PageId) {
        openarc_chrome::embed::exit_fullscreen(page);
    }

    fn context_command(&self, page: PageId, command: &str, argument: &str, point: (i32, i32)) {
        openarc_chrome::embed::context_command(page, command, argument, point);
    }

    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        openarc_chrome::embed::answer_dialog(dialog, accepted, text.as_deref().unwrap_or_default());
    }

    fn answer_sign_in(&self, dialog: u64, credentials: Option<(String, String)>) {
        let credentials = credentials.as_ref().map(|(username, password)| (username.as_str(), password.as_str()));
        openarc_chrome::embed::answer_sign_in(dialog, credentials);
    }

    fn print(&self, page: PageId) {
        openarc_chrome::embed::print(page);
    }

    fn cast(&self, page: PageId) {
        openarc_chrome::embed::cast(page);
    }

    fn content_setting(&self, page: PageId, url: &str, kind: &str) -> Option<i32> {
        openarc_chrome::embed::content_setting(page, url, kind)
    }

    fn set_content_setting(&self, page: PageId, url: &str, kind: &str, value: i32) {
        openarc_chrome::embed::set_content_setting(page, url, kind, value);
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        openarc_chrome::embed::zoom_level(page)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        openarc_chrome::embed::set_zoom_level(page, level);
    }

    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        // Chrome's own Developer Tools, in a window of their own; their panel is the one last shown.
        let _ = panel;
        openarc_chrome::embed::context_command(page, "devtools", "", (0, 0));
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        openarc_chrome::embed::save_page(page, path, format)
    }

    fn quit(&self) {
        openarc_chrome::embed::quit();
    }
}

/// No engine: pages are never made. For checks of the window alone (`--openarc-shell-ui-only`).
pub struct NoEngine;

impl PageEngine for NoEngine {
    fn name(&self) -> &'static str {
        "none"
    }

    unsafe fn create_page(&self, _parent: *mut c_void, _size: (i32, i32), _url: &str, _hidden: bool) -> Option<PageId> {
        None
    }

    fn load(&self, _page: PageId, _url: &str) {}
    fn command(&self, _page: PageId, _command: PageCommand) {}
    fn set_hidden(&self, _page: PageId, _hidden: bool) {}
    fn set_focus(&self, _page: PageId, _focus: bool) {}
    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {}
    fn close(&self, _page: PageId) {}
    fn quit(&self) {}
}

#[cfg(test)]
mod tests {
    use super::{PageEvent, cut_picture, windows_key_code};

    #[test]
    fn private_chrome_children_are_marked_before_the_window_receives_the_event() {
        #[cfg(target_os = "macos")]
        use super::ChromeEngine as Engine;
        #[cfg(not(target_os = "macos"))]
        use super::EmbeddedChromeEngine as Engine;
        let opener = 765_432;
        crate::userscripts::note_private_page(opener);
        for (from, page, private) in [(opener, 765_433, true), (765_433, 765_434, true), (765_435, 765_436, false)] {
            let event = Engine::event(openarc_chrome::PageEvent::Opened {
                opener: from,
                page,
                url: String::new(),
                foreground: false,
            });
            assert!(matches!(event, PageEvent::Opened { page: id, .. } if id == page));
            assert_eq!(crate::userscripts::is_private_page(page), private);
        }
    }

    #[test]
    fn internal_icon_and_store_button_are_scoped_to_their_documents() {
        let script = super::chrome_product_script("chrome://history/", || Some(vec![0])).unwrap();
        assert!(script.contains("data:image/png;base64,AA=="));
        assert!(!script.contains("__ICON__"));
        assert!(
            super::chrome_product_script("https://chromewebstore.google.com/detail/x", || panic!())
                .unwrap()
                .contains("Add to OpenArc")
        );
        for url in ["https://chromewebstore.google.com.example.org/", "https://site.test/chrome://settings"] {
            assert!(super::chrome_product_script(url, || panic!()).is_none());
        }
    }

    #[test]
    fn private_chrome_documents_only_get_blocker_styles() {
        let page = u64::MAX - 421;
        let document = "https://private.example.test/";
        crate::userscripts::note_private_page(page);
        for (url, main) in [(document, true), ("https://frame.example.test/", false)] {
            let expected: Vec<_> =
                crate::content_blocking::hiding_script(page, url, document, main).into_iter().collect();
            let scripts =
                super::chrome_document_scripts(page, url, document, main, &|_| panic!("private Boost lookup"));
            assert_eq!(scripts, expected);
        }
    }

    #[test]
    fn sharing_maps_both_pages_but_keeps_the_picker_request_id() {
        let request = PageEvent::DisplayMediaRequested {
            page: 1,
            request: 9,
            origin: "https://example.org".into(),
            sources_json: "[]".into(),
        };
        assert!(matches!(
            request.map_pages(|page| page + 100),
            PageEvent::DisplayMediaRequested { page: 101, request: 9, .. }
        ));
        for shared in [Some(2), None] {
            let event = PageEvent::TabShareChanged { page: 1, shared };
            assert!(matches!(
                event.map_pages(|page| page + 100),
                PageEvent::TabShareChanged { page: 101, shared: target } if target == shared.map(|page| page + 100)
            ));
        }
    }

    #[test]
    fn manual_picture_in_picture_keeps_the_menu_gesture_and_can_choose_a_paused_video() {
        assert!(super::manual_picture_in_picture(true, true).is_none());
        assert!(super::manual_picture_in_picture(false, false).is_none());
        let request = super::manual_picture_in_picture(false, true).unwrap();
        assert_eq!(request["userGesture"], true);
        let expression = request["expression"].as_str().unwrap();
        assert!(expression.contains("|| document.querySelector('video')"));
        assert!(expression.contains("video.requestPictureInPicture()"));
    }

    #[test]
    fn a_viewport_picture_is_cut_and_scaled_here() {
        let mut viewport = image::RgbaImage::new(200, 100);
        for (x, _, pixel) in viewport.enumerate_pixels_mut() {
            *pixel = image::Rgba(if x < 100 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(viewport)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        // The right half at its own size.
        let part = image::load_from_memory(&cut_picture(&png, [0.5, 0., 0.5, 1.], None).unwrap()).unwrap().into_rgba8();
        assert_eq!((part.width(), part.height()), (100, 100));
        assert_eq!(part.get_pixel(0, 0).0, [0, 0, 255, 255]);
        // A preview 50 pixels wide of the whole, and never wider than the picture itself.
        let preview = image::load_from_memory(&cut_picture(&png, [0., 0., 1., 1.], Some(50.)).unwrap()).unwrap();
        assert_eq!((preview.width(), preview.height()), (50, 25));
        let same = image::load_from_memory(&cut_picture(&png, [0., 0., 1., 1.], Some(900.)).unwrap()).unwrap();
        assert_eq!((same.width(), same.height()), (200, 100));
        assert_eq!(cut_picture(b"not a picture", [0., 0., 1., 1.], None), None);
    }

    #[test]
    fn key_names_map_to_windows_key_codes() {
        assert_eq!(windows_key_code("`"), Some(0xc0));
        assert_eq!(windows_key_code("t"), Some(0x54));
        assert_eq!(windows_key_code("1"), Some(0x31));
        assert_eq!(windows_key_code("["), Some(0xdb));
        assert_eq!(windows_key_code("right"), Some(0x27));
        assert_eq!(windows_key_code("f5"), Some(0x74));
        assert_eq!(windows_key_code("f25"), None);
        assert_eq!(windows_key_code("home"), Some(0x24));
        assert_eq!(windows_key_code("end"), Some(0x23));
        assert_eq!(windows_key_code("pageup"), Some(0x21));
        assert_eq!(windows_key_code("pagedown"), Some(0x22));
        assert_eq!(windows_key_code("unknown"), None);
    }
}
