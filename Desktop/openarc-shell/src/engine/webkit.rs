//! WebKit (macOS): a WKWebView in each page's container, on GPUI's own loop, set up as the Mac app's
//! `BrowserWebKitPage` sets up its own (`Desktop/openarc-webkit`). Find, zoom, scripts, pictures, downloads, the
//! shell's permission prompts, private pages, Boosts, userscripts and the blocker's lists (as WebKit's content rules)
//! all work as in the Mac app's WebKit tabs.
//!
//! On Windows and Linux the same engine is the system's web view (`Desktop/openarc-webview`, which has the same
//! calls): WebView2 on Windows, WebKitGTK on Linux, in the page holder as the Chromium engines' pages are, on the
//! launch engine's UI thread and loop. It keeps the WebKit engine's key (`webkit`) in the settings and site rules.

use std::{cell::RefCell, ffi::c_void};

use openarc_core::{
    content_blocking::extra::FilterList,
    web::internal_pages::{
        CoreInternalPageEngine, CoreInternalPageKind, internal_page, internal_page_html, is_password_settings_url,
        message_page_html, password_settings_url,
    },
};
#[cfg(not(target_os = "macos"))]
use openarc_webview as openarc_webkit;

use openarc_webkit::InternalPage;
pub(crate) use openarc_webkit::clear_site_data;

use super::{Download, DownloadState, MediaAction, PageCommand, PageEngine, PageEvent, PageId};

thread_local! {
    static SHARE_LINKS: RefCell<Option<async_channel::Sender<(PageId, String)>>> = const { RefCell::new(None) };
    /// Whether the layer runs, so the blocker's settings reach it.
    static STARTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keep the clicked page with its link. A handler runs synchronously during the engine's navigation decision.
pub(crate) fn set_share_sender(sender: async_channel::Sender<(PageId, String)>) {
    SHARE_LINKS.with_borrow_mut(|links| *links = Some(sender));
}

/// How often a new page reads the profile's extensions again at most, so one Chromium installed or switched since
/// reaches WebKit's pages.
const EXTENSIONS_REREAD: std::time::Duration = std::time::Duration::from_secs(5);

thread_local! {
    /// When each profile's extensions went to the layer last.
    static EXTENSIONS_SYNCED: RefCell<std::collections::HashMap<String, std::time::Instant>> = RefCell::default();
}

/// The window profile's data folder under Chromium's user data `cache_root`: `<cache_root>/Default`, the folder the
/// Mac app's WebKit pages key the profile's WebKit store and extensions by (`BrowserRuntimeConfiguration.cachePath`).
pub fn window_profile_folder(cache_root: &str) -> String {
    std::path::Path::new(cache_root).join(crate::profiles::WINDOW_PROFILE).to_string_lossy().into_owned()
}

/// Hands the layer the extensions the profile at `profile` runs in WebKit pages (the core's
/// `webkit_pages::page_extensions`: its Firefox add-ons and Chromium's enabled extensions), as the Mac app's
/// `BrowserWebKitExtensionHost.syncChromiumExtensions` does; at most every [`EXTENSIONS_REREAD`] unless `force`.
pub fn sync_extensions(profile: &str, force: bool) {
    let now = std::time::Instant::now();
    let due = EXTENSIONS_SYNCED.with(|synced| {
        let mut synced = synced.borrow_mut();
        // The profile's add-ons are checked for updates once a launch, as its pages first run them.
        #[cfg(target_os = "macos")]
        if !synced.contains_key(profile) {
            crate::ui::window::check_addon_updates(profile);
        }
        let due = force || synced.get(profile).is_none_or(|last| now.duration_since(*last) >= EXTENSIONS_REREAD);
        if due {
            synced.insert(profile.to_owned(), now);
        }
        due
    });
    if !due {
        return;
    }
    let extensions = openarc_core::extensions::webkit_pages::page_extensions(std::path::Path::new(profile));
    #[cfg(target_os = "macos")]
    let extensions = {
        let mut enabled = extensions;
        if !crate::extensions::ICLOUD_HELPER_SUPPORTED {
            enabled.retain(|extension| !crate::extensions::ICLOUD_PASSWORDS.contains(&extension.id.as_str()));
        }
        enabled
    };
    openarc_webkit::set_extensions(profile, &openarc_core::extensions::webkit_pages::page_extensions_json(&extensions));
}

/// Chromium's extensions changed (one installed, removed, or turned on or off): every profile whose pages run
/// extensions takes the change at once, as the Mac app's hosts do on `browserChromiumExtensionsDidChange`.
#[cfg(target_os = "macos")]
pub fn chromium_extensions_changed() {
    let profiles: Vec<String> = EXTENSIONS_SYNCED.with(|synced| synced.borrow().keys().cloned().collect());
    for profile in profiles {
        sync_extensions(&profile, true);
    }
}

/// The engine's name as Settings and the log show it: WebKit on the Mac, the system's web view elsewhere.
pub fn display_name() -> &'static str {
    #[cfg(target_os = "macos")]
    return "WebKit";
    #[cfg(not(target_os = "macos"))]
    openarc_webkit::display_name()
}

/// Linux: WebKitGTK shares the launch engine's UI thread, and its GLib context runs when its descriptor turns
/// readable, watched by the Chrome engine's loop as GPUI's is. (On Windows the thread's message loop runs WebView2.)
/// On GPUI's own loop, without Chromium, [`pump_on_gpui_loop`] runs it.
#[cfg(target_os = "linux")]
pub fn attach_loop(launch: super::EngineKind) -> bool {
    let Some(descriptor) = openarc_webkit::loop_descriptor() else {
        log::error!("no descriptor for {}'s main context", display_name());
        return false;
    };
    if launch != super::EngineKind::Chrome {
        return false;
    }
    openarc_chrome::embed::watch_fd(descriptor, 16, openarc_webkit::pump);
    true
}

/// Linux, WebKitGTK as the launch engine on GPUI's own loop: GLib's main context runs every few milliseconds there,
/// since GPUI's loop does not watch its descriptor (which the layer still makes: its pump runs only once it has one).
#[cfg(target_os = "linux")]
pub fn pump_on_gpui_loop(cx: &mut gpui::App) {
    if openarc_webkit::loop_descriptor().is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
            openarc_webkit::pump();
        }
    })
    .detach();
}

/// Raised when the content rules the core writes change, so stored lists compile again.
const RULES_VERSION: u32 = 1;

pub struct WebKitEngine {
    /// The bit WebKit's page ids carry in the shell (`switching::WEBKIT_PAGE_TAG` beside another engine, 0 when
    /// WebKit is the launch engine).
    tag: PageId,
    /// The data folder of the window's own profile (`…/CEF-<suffix>/Default`, [`window_profile_folder`]): WebKit
    /// keeps the store and runs the extensions the Mac app's WebKit pages of that profile keep and run.
    default_profile: Option<String>,
}

impl WebKitEngine {
    /// Starts the layer where it runs: always on the Mac, where the system's web view is installed and starts on
    /// Windows and Linux.
    pub fn try_start(
        tag: PageId,
        cache_root: Option<String>,
        events: async_channel::Sender<PageEvent>,
    ) -> Option<Self> {
        #[cfg(not(target_os = "macos"))]
        {
            if !openarc_webkit::available() {
                log::error!("{} does not run here", display_name());
                return None;
            }
            #[cfg(target_os = "linux")]
            if crate::platform::is_wayland() {
                openarc_webkit::set_clipboard_sink(crate::platform::wayland::copied);
            }
            openarc_webkit::set_data_directory(&crate::launch::data_directory().to_string_lossy());
            openarc_webkit::set_download_directory_resolver(|key| {
                let profile = match key {
                    Some(path) => std::path::Path::new(path).file_name()?.to_str()?,
                    None => crate::profiles::WINDOW_PROFILE,
                };
                Some(crate::ui::downloads::folder_of(profile).0)
            });
            // The built-in blocker's settings and lists, which a launch on GPUI's own loop has not read yet; WebView2
            // has no content rules, so the blocker filters its requests.
            openarc_webkit::set_request_filter(move |page, url, source, document, kind| {
                crate::content_blocking::with_profile(page | tag, |profile| {
                    crate::content_blocking::should_block(url, source, document, kind, profile)
                })
            });
        }
        // A standalone system web view starts before any Chromium setup.
        if tag == 0 {
            crate::content_blocking::reload_settings();
        }
        Some(Self::start(tag, cache_root, events))
    }

    /// Starts the layer: its pages' events go to `events` with ids carrying `tag`; `cache_root` is Chromium's user
    /// data folder.
    pub fn start(tag: PageId, cache_root: Option<String>, events: async_channel::Sender<PageEvent>) -> Self {
        let default_profile = cache_root.as_deref().map(window_profile_folder);
        openarc_webkit::set_events(move |event| {
            for event in Self::events(event) {
                events.try_send(Self::tag_event(event, tag)).ok();
            }
        });
        use crate::ui::settings::strings::t;
        openarc_webkit::set_dialog_strings(
            &t("browser.webkit.dialog.ok"),
            &t("browser.webkit.dialog.cancel"),
            &t("browser.webkit.dialog.title"),
        );
        openarc_webkit::set_content_rule_lists(move |page, url| {
            crate::content_blocking::enabled_lists_for(page | tag, url)
                .into_iter()
                .map(|list| list.name().to_owned())
                .collect()
        });
        STARTED.with(|started| started.set(true));
        content_rules_changed();
        Self { tag, default_profile }
    }

    fn tag_event(event: PageEvent, tag: PageId) -> PageEvent {
        let event = event.map_pages(|page| page | tag);
        event.inherit_page_privacy();
        event
    }

    /// The shell's events for one of the layer's.
    pub fn events(event: openarc_webkit::PageEvent) -> Vec<PageEvent> {
        use openarc_webkit::PageEvent as WebKit;
        vec![match event {
            WebKit::Created(page) => PageEvent::Created(page),
            #[cfg(windows)]
            WebKit::CreationFailed(page) => PageEvent::WebViewCreationFailed(page),
            #[cfg(windows)]
            WebKit::BrowserProcessExited(page) => PageEvent::RenderProcessGone { page, status: -1 },
            WebKit::AddressChanged(page, url) => PageEvent::AddressChanged(page, url),
            WebKit::SecurityChanged { page, url, level } => {
                PageEvent::SecurityChanged { page, url, level: Some(level) }
            }
            WebKit::TitleChanged(page, title) => PageEvent::TitleChanged(page, title),
            WebKit::FaviconChanged(page, url) => PageEvent::FaviconChanged(page, url),
            WebKit::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward }
            }
            WebKit::OpenRequested { opener, url, foreground } => PageEvent::OpenRequested { opener, url, foreground },
            WebKit::Opened { opener, page, url, foreground } => PageEvent::Opened { opener, page, url, foreground },
            WebKit::Focused(page) => PageEvent::Focused(page),
            // WebKit counts all matches at once.
            WebKit::FindResult { page, matches, active } => {
                PageEvent::FindResult { page, matches, active, final_update: true }
            }
            // The sidebar's sound mark and the mini player hear the same report, as from the Chrome layer.
            WebKit::MediaChanged { page, audible, playing, paused, video, title } => {
                return vec![
                    PageEvent::AudibleChanged { page, audible },
                    PageEvent::MediaChanged { page, audible, playing, paused, video, title },
                ];
            }
            WebKit::PictureInPictureChanged { page, active } => PageEvent::PictureInPictureChanged { page, active },
            WebKit::CaptureChanged { page, video, audio } => PageEvent::CaptureChanged { page, video, audio },
            WebKit::StatusChanged(page, url) => PageEvent::StatusChanged(page, url),
            WebKit::PermissionRequested { page, prompt, origin, kinds } => {
                PageEvent::PermissionRequested { page, prompt, origin, kinds }
            }
            WebKit::PermissionWithdrawn { page, prompt } => PageEvent::PermissionWithdrawn { page, prompt },
            WebKit::DownloadUpdated(download) => PageEvent::DownloadUpdated(Download {
                profile_path: download.profile_path,
                page: download.page,
                id: download.id,
                file_name: download.file_name,
                url: download.url,
                path: download.path,
                received_bytes: download.received_bytes,
                total_bytes: download.total_bytes,
                bytes_per_second: download.bytes_per_second,
                state: match download.state {
                    1 => DownloadState::Complete,
                    2 => DownloadState::Canceled,
                    3 => DownloadState::Interrupted,
                    _ => DownloadState::InProgress,
                },
                insecure: false,
                harmful: false,
            }),
            #[cfg(not(target_os = "macos"))]
            WebKit::ReservedKey(page, id) => PageEvent::ReservedKey(page, id),
            #[cfg(not(target_os = "macos"))]
            WebKit::FullscreenChanged { page, fullscreen } => PageEvent::FullscreenChanged { page, fullscreen },
            // Windows and Linux: the shell shows the page's dialogs and context menu itself.
            #[cfg(not(target_os = "macos"))]
            WebKit::DialogRequested { page, dialog, kind, message, default_text, origin } => {
                PageEvent::DialogRequested {
                    page,
                    dialog,
                    kind: match kind {
                        1 => super::PageDialogKind::Confirm,
                        2 => super::PageDialogKind::Prompt,
                        3 => super::PageDialogKind::BeforeUnload,
                        _ => super::PageDialogKind::Alert,
                    },
                    message,
                    default_text,
                    origin,
                }
            }
            #[cfg(not(target_os = "macos"))]
            WebKit::DialogClosed { page, dialog } => PageEvent::DialogClosed { page, dialog },
            #[cfg(not(target_os = "macos"))]
            WebKit::ContextMenu(page, json) => PageEvent::ContextMenu(page, super::ContextMenuParams::from_json(&json)),
            WebKit::Closed(page) => PageEvent::Closed(page),
        }]
    }
}

/// WebKit's pages show the app's `openarc://` pages as the Mac app's WebKit tabs do (`BrowserWebKitInternalPages`):
/// the Easel's and the note's empty pages, the credits, the passwords page that points at Settings, and a short page
/// for Chromium's own pages, which WebKit has no counterpart for. The passwords page's link runs `open_passwords`.
pub fn install_internal_pages(open_passwords: impl Fn() + 'static) {
    // The bundle's resources on the Mac; the program's folder on Windows and Linux.
    let resources = std::env::current_exe()
        .ok()
        .and_then(|program| {
            program
                .ancestors()
                .find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
                .map(|contents| contents.join("Resources"))
                .or_else(|| {
                    (!cfg!(target_os = "macos")).then(|| program.parent().map(std::path::Path::to_path_buf)).flatten()
                })
        })
        .unwrap_or_default();
    openarc_webkit::set_app_link_handler(|page, url| {
        let page = super::switching::webkit_page_id(page);
        if openarc_core::share::link_id(url).is_some() {
            SHARE_LINKS.with_borrow(|links| {
                if let Some(sender) = links {
                    sender.try_send((page, url.to_owned())).ok();
                }
            });
            return true;
        }
        crate::app_links::app_scheme(url).is_some() && crate::protocol_handlers::open_with_handler(page, url)
    });
    openarc_webkit::set_internal_pages(move |url| {
        if crate::protocol_handlers::take_handoff(url) {
            return InternalPage::Taken;
        }
        if is_password_settings_url(url.to_owned()) {
            open_passwords();
            return InternalPage::Taken;
        }
        internal_page_for(url, &resources)
    });
}

fn internal_page_for(url: &str, resources: &std::path::Path) -> InternalPage {
    use crate::ui::settings::strings::t;
    let not_found = || InternalPage::Html(404, internal_page_html(CoreInternalPageKind::NotFound).unwrap_or_default());
    if super::history_url(url) {
        // The enclosing GPUI window owns the profile. A frame requesting this URL gets no data.
        return InternalPage::Html(200, "<!doctype html>".into());
    }
    match internal_page(url.to_owned(), CoreInternalPageEngine::WebKit) {
        CoreInternalPageKind::Credits => ["ChromiumCredits.html", "Credits.html"]
            .iter()
            .find_map(|name| std::fs::read_to_string(resources.join(name)).ok())
            .map_or_else(not_found, |html| InternalPage::Html(200, html)),
        CoreInternalPageKind::Passwords => InternalPage::Html(
            200,
            message_page_html(
                t("browser.settings.passwords"),
                t("browser.internal_page.passwords_in_settings"),
                Some(t("browser.share.open_settings")),
                Some(password_settings_url()),
            ),
        ),
        CoreInternalPageKind::Unavailable | CoreInternalPageKind::UnavailableOnLadybird => InternalPage::Html(
            200,
            // The text names the engine: WebKit on the Mac, the system's web view on Windows and Linux.
            message_page_html(
                t("browser.webkit_engine.internal_page.title").replace("WebKit", display_name()),
                t("browser.webkit_engine.internal_page").replace("WebKit", display_name()),
                None,
                None,
            ),
        ),
        CoreInternalPageKind::NotFound => not_found(),
        page @ (CoreInternalPageKind::Easel | CoreInternalPageKind::Note) => {
            internal_page_html(page).map_or_else(not_found, |html| InternalPage::Html(200, html))
        }
    }
}

/// The blocker's settings or lists changed: WebKit's pages take the lists the settings turn on from their next
/// navigation, each compiled once into WebKit's store, away from the main thread.
pub fn content_rules_changed() {
    if !STARTED.with(std::cell::Cell::get) {
        return;
    }
    // WebView2 has no content rules: it asks the blocker about each request.
    #[cfg(not(target_os = "macos"))]
    if !openarc_webkit::uses_content_rules() {
        return;
    }
    for list in crate::content_blocking::enabled_lists() {
        std::thread::Builder::new()
            .name("webkit content rules".into())
            .spawn(move || {
                let Some(text) = crate::content_blocking::list_text(list) else { return };
                let name = list.name();
                let identifier = format!("openarc-shell.{name}.{RULES_VERSION}.{:016x}", digest(&text));
                openarc_webkit::run_on_main(move || {
                    openarc_webkit::has_content_rules(&identifier.clone(), move |found| {
                        if found {
                            openarc_webkit::set_content_rules(name, &identifier, None);
                            return;
                        }
                        compile(list, text, identifier);
                    });
                });
            })
            .ok();
    }
}

/// Writes the list's content rules away from the main thread, then hands them to WebKit to compile.
fn compile(list: FilterList, text: String, identifier: String) {
    std::thread::Builder::new()
        .name("webkit content rules".into())
        .spawn(move || {
            let json = openarc_core::content_blocking::content_rules_json_for_text(text);
            openarc_webkit::run_on_main(move || {
                openarc_webkit::set_content_rules(list.name(), &identifier, Some(&json));
            });
        })
        .ok();
}

/// FNV-1a: a list's digest, the same on every launch.
fn digest(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The shell's page id already carries the engine tag. A private window's popups inherit it, too.
fn webkit_document_scripts(
    page: PageId,
    frame_url: &str,
    _document_url: &str,
    main_frame: bool,
    provider: &dyn Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let mut scripts = Vec::new();
    if !crate::userscripts::is_private_page(page) {
        scripts.extend(provider(frame_url));
        if main_frame {
            #[cfg(target_os = "macos")]
            scripts.extend(crate::ui::space_theme::sharing::script(page));
            scripts.push(crate::protocol_handlers::page_script());
        }
        scripts.extend(crate::userscripts::page_scripts(page, main_frame));
    }
    // WebView2 has no content rules: the blocker's hiding style comes as a script, as in Chromium's pages.
    #[cfg(not(target_os = "macos"))]
    if !openarc_webkit::uses_content_rules() {
        scripts.extend(crate::content_blocking::hiding_script(page, frame_url, _document_url, main_frame));
    }
    scripts
}

impl PageEngine for WebKitEngine {
    fn name(&self) -> &'static str {
        "webkit"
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
        let profile = profile_path.or(self.default_profile.as_deref());
        // WebKitGTK runs no extensions.
        #[cfg(not(target_os = "linux"))]
        if let Some(profile) = profile {
            sync_extensions(profile, false);
        }
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_webkit::create_page(parent, url, hidden, profile) }
            .inspect(|page| crate::content_blocking::note_page(*page | self.tag, profile))
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        // A private window's pages run the window profile's extensions allowed in private browsing.
        let profile = self.default_profile.as_deref();
        #[cfg(not(target_os = "linux"))]
        if let Some(profile) = profile {
            sync_extensions(profile, false);
        }
        // SAFETY: the caller vouches for `parent`.
        let page = unsafe { openarc_webkit::create_ephemeral_page(parent, url, hidden, profile) }?;
        crate::userscripts::note_private_page(page | self.tag);
        Some(page)
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    fn load(&self, page: PageId, url: &str) {
        openarc_webkit::load(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        openarc_webkit::command(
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
        openarc_webkit::set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        openarc_webkit::set_focus(page, focus);
    }

    /// The Mac's views fill their container; elsewhere the page's own window is placed in its holder.
    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {
        #[cfg(not(target_os = "macos"))]
        openarc_webkit::set_bounds(_page, _bounds);
    }

    #[cfg(target_os = "linux")]
    fn set_device_scale(&self, page: PageId, scale: f32) {
        openarc_webkit::set_device_scale(page, scale);
    }

    #[cfg(target_os = "linux")]
    fn request_frame(&self, page: PageId, done: openarc_chrome::embed::FrameDone) {
        done(openarc_webkit::page_frame(page).map(|(width, height, bgra)| openarc_chrome::embed::PageFrame {
            width,
            height,
            bgra: bgra.into(),
        }));
    }

    #[cfg(target_os = "linux")]
    fn page_input(&self, page: PageId, input: &openarc_chrome::embed::PageInput) {
        openarc_webkit::page_input(
            page,
            openarc_webkit::PageInput {
                kind: input.kind,
                x: input.x,
                y: input.y,
                dx: input.dx,
                dy: input.dy,
                button: input.button,
                clicks: input.clicks,
                modifiers: input.modifiers,
                key_code: input.key_code,
                text: &input.text,
            },
        );
    }

    /// Windows and Linux: the window's shortcuts reach the shell before the page, as the Chrome engine keeps them; the
    /// Mac keeps them on the page's slot.
    fn replace_reserved_keys(&self, _keys: &[(gpui::Keystroke, u32)]) {
        #[cfg(not(target_os = "macos"))]
        {
            openarc_webkit::clear_reserved_keys();
            for (keystroke, id) in _keys {
                if let Some((code, modifiers)) = super::reserved_key(keystroke) {
                    openarc_webkit::reserve_key(code, modifiers, *id);
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn reserve_unhandled_key(&self, keystroke: &gpui::Keystroke, id: u32) -> bool {
        let Some((code, flags)) = super::reserved_key(keystroke) else { return false };
        openarc_webkit::reserve_key(code, flags | openarc_webkit::KEY_UNHANDLED, id);
        true
    }

    fn close(&self, page: PageId) {
        openarc_webkit::close(page);
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_webkit::attach_page(page, parent) }
    }

    /// WebKit moves on from the selected match on its own, and ignores case as the find bar does.
    fn find(&self, page: PageId, text: &str, forward: bool, _find_next: bool) {
        openarc_webkit::find(page, text, forward);
    }

    fn stop_finding(&self, page: PageId) {
        openarc_webkit::stop_finding(page);
    }

    /// A site's Boost and the userscripts, as each frame's document starts; private pages run neither, as the Mac
    /// app's private WebKit pages. The blocker's hiding comes with its content rules.
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        let tag = self.tag;
        openarc_webkit::set_document_scripts(move |page, frame_url, _document_url, main_frame| {
            webkit_document_scripts(page | tag, frame_url, _document_url, main_frame, &*provider)
        });
    }

    #[cfg(target_os = "macos")]
    fn set_document_dark_mode(&self, page: PageId, on: bool) -> bool {
        openarc_webkit::set_dark_mode(page, on)
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_webkit::evaluate(page, script, done);
    }

    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        openarc_webkit::process_id(page)
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        openarc_webkit::capture_preview(page, pixel_width, done);
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        openarc_webkit::capture_region(page, fraction, done);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        openarc_webkit::set_muted(page, muted);
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        openarc_webkit::control_media(page, action.name());
    }

    fn set_media_volume(&self, page: PageId, volume: f64) {
        openarc_webkit::set_media_volume(page, volume);
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        openarc_webkit::set_picture_in_picture(page, active);
    }

    #[cfg(not(target_os = "macos"))]
    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        openarc_webkit::answer_dialog(dialog, accepted, text.as_deref());
    }

    #[cfg(not(target_os = "macos"))]
    fn context_command(&self, page: PageId, command: &str, argument: &str, _point: (i32, i32)) {
        openarc_webkit::context_command(page, command, argument);
    }

    /// WebView2 hands the Fullscreen API's fullscreen to the window; WebKit shows its own.
    #[cfg(not(target_os = "macos"))]
    fn exit_fullscreen(&self, page: PageId) {
        openarc_webkit::exit_fullscreen(page);
    }

    fn permission_matches(&self, page: PageId, prompt: u64, profile: &str) -> bool {
        openarc_webkit::permission_matches(page, prompt, profile)
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        openarc_webkit::answer_permission(prompt, allowed);
    }

    fn cancel_download(&self, id: u32) {
        openarc_webkit::cancel_download(id);
    }

    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        openarc_webkit::devtools(page, method, params, done);
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        openarc_webkit::command(page, 4);
    }

    /// Chromium's zoom level from WebKit's page zoom: 0 is 100 %, each step a factor of 1.2.
    fn zoom_level(&self, page: PageId) -> f64 {
        let zoom = openarc_webkit::zoom(page);
        if zoom > 0. { zoom.ln() / 1.2_f64.ln() } else { 0. }
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        openarc_webkit::set_zoom(page, 1.2_f64.powf(level));
    }

    fn print(&self, page: PageId) {
        openarc_webkit::print(page);
    }

    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        openarc_webkit::certificate_chain(page)
    }

    /// Web Inspector, WebKit's Developer Tools.
    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        openarc_webkit::show_devtools(page, panel);
    }

    fn send_action(&self, page: PageId, selector: &str) -> bool {
        openarc_webkit::send_action(page, selector)
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        openarc_webkit::save_page(page, path, format)
    }

    /// No engine loop to end: the app quits with GPUI.
    fn quit(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_lost_browser_reports_a_tagged_crash_instead_of_changing_engines() {
        let events = WebKitEngine::events(openarc_webkit::PageEvent::BrowserProcessExited(9));
        let tag = crate::engine::switching::WEBKIT_PAGE_TAG;
        assert_eq!(
            events[0].clone().map_pages(|page| page | tag),
            PageEvent::RenderProcessGone { page: 9 | tag, status: -1 }
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_controller_keeps_the_system_page_tag() {
        let events = WebKitEngine::events(openarc_webkit::PageEvent::CreationFailed(7));
        let tag = crate::engine::switching::WEBKIT_PAGE_TAG;
        assert_eq!(events[0].clone().map_pages(|page| page | tag), PageEvent::WebViewCreationFailed(7 | tag));
    }

    #[test]
    fn opened_pages_inherit_privacy_only_in_their_own_engine() {
        let tag = crate::engine::switching::WEBKIT_PAGE_TAG;
        for (opener, child, mask) in [(623_410, 623_411, tag), (623_420, 623_421, 0)] {
            crate::userscripts::note_private_page(opener | mask);
            for (from, page) in [(opener, child), (child, child + 1)] {
                let event =
                    openarc_webkit::PageEvent::Opened { opener: from, page, url: String::new(), foreground: true };
                let [event] = WebKitEngine::events(event).try_into().unwrap();
                WebKitEngine::tag_event(event, mask);
                assert!(crate::userscripts::is_private_page(page | mask));
                assert!(!crate::userscripts::is_private_page(page | (mask ^ tag)));
                for main in [true, false] {
                    let scripts = webkit_document_scripts(
                        page | mask,
                        "https://frame.test/",
                        "https://site.test/",
                        main,
                        &|_| panic!("private Boost lookup"),
                    );
                    #[cfg(windows)]
                    assert_eq!(
                        scripts,
                        crate::content_blocking::hiding_script(
                            page | mask,
                            "https://frame.test/",
                            "https://site.test/",
                            main
                        )
                        .into_iter()
                        .collect::<Vec<_>>()
                    );
                    #[cfg(not(windows))]
                    assert!(scripts.is_empty());
                }
            }
        }
    }

    #[test]
    fn media_reports_reach_the_sound_mark_and_the_mini_player() {
        let events = WebKitEngine::events(openarc_webkit::PageEvent::MediaChanged {
            page: 3,
            audible: true,
            playing: true,
            paused: false,
            video: true,
            title: "Song".into(),
        });
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], PageEvent::AudibleChanged { page: 3, audible: true });
    }

    #[test]
    fn downloads_keep_the_layers_state() {
        let events = WebKitEngine::events(openarc_webkit::PageEvent::DownloadUpdated(openarc_webkit::Download {
            page: 2,
            profile_path: Some("cache/Profile 1".into()),
            id: openarc_webkit::DOWNLOAD_TAG | 1,
            file_name: "a.zip".into(),
            url: String::new(),
            path: String::new(),
            received_bytes: 5,
            total_bytes: 5,
            bytes_per_second: 0,
            state: 1,
        }));
        let [PageEvent::DownloadUpdated(download)] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!(download.state, DownloadState::Complete);
        assert_eq!(download.profile_path.as_deref(), Some("cache/Profile 1"));
    }

    #[test]
    fn history_is_empty_in_the_renderer_and_other_chromium_pages_keep_their_message() {
        let resources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Sources/Browser/Resources");
        let InternalPage::Html(200, history) = internal_page_for("openarc://history/", &resources) else {
            panic!("no page for history")
        };
        assert_eq!(history, "<!doctype html>");
        let InternalPage::Html(200, extensions) = internal_page_for("openarc://extensions/", &resources) else {
            panic!("no page for extensions")
        };
        let engine = match std::env::consts::OS {
            "windows" => "Edge WebView2",
            "linux" => "WebKitGTK",
            _ => "WebKit",
        };
        let localized = |key| crate::ui::settings::strings::t(key).replace("WebKit", engine);
        assert_eq!(
            extensions,
            openarc_core::web::internal_pages::message_page_html(
                localized("browser.webkit_engine.internal_page.title"),
                localized("browser.webkit_engine.internal_page"),
                None,
                None,
            )
        );
        assert!(matches!(internal_page_for("openarc://credits/", &resources), InternalPage::Html(200, _)));
    }

    #[test]
    fn digests_stay_the_same() {
        assert_eq!(digest(""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(digest("a"), digest("b"));
    }
}
