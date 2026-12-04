//! The page engine behind the shell. CEF is the first; Chrome's engine and others implement the same
//! trait. An engine reports what its pages do as [`PageEvent`]s on a channel the window reads, so its
//! callbacks never run inside a GPUI update.

use std::ffi::c_void;

pub type PageId = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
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
    Closed(PageId),
    /// Every page closed after [`PageEngine::quit`].
    AllClosed,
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

    /// Creates a page filling `parent`, the platform's handle from
    /// [`crate::platform::PageSurface::parent`], and starts loading `url`.
    ///
    /// # Safety
    ///
    /// `parent` must be a live handle of the kind the engine embeds into on this platform.
    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId>;
    fn load(&self, page: PageId, url: &str);
    fn command(&self, page: PageId, command: PageCommand);
    fn set_hidden(&self, page: PageId, hidden: bool);
    fn set_focus(&self, page: PageId, focus: bool);
    /// Places a page's own window inside its parent, in device pixels, where the platform needs it.
    fn set_bounds(&self, page: PageId, bounds: (i32, i32, i32, i32));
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
    /// Closes every page; [`PageEvent::AllClosed`] follows and the engine's message loop returns.
    fn quit(&self);
}

/// Chromium Embedded Framework.
pub struct CefEngine;

impl CefEngine {
    pub fn event(event: openarc_cef::PageEvent) -> PageEvent {
        use openarc_cef::PageEvent as Cef;
        match event {
            Cef::Created(page) => PageEvent::Created(page),
            Cef::AddressChanged(page, url) => PageEvent::AddressChanged(page, url),
            Cef::TitleChanged(page, title) => PageEvent::TitleChanged(page, title),
            Cef::FaviconChanged(page, url) => PageEvent::FaviconChanged(page, url),
            Cef::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward }
            }
            Cef::OpenRequested { opener, url, foreground } => PageEvent::OpenRequested { opener, url, foreground },
            Cef::Focused(page) => PageEvent::Focused(page),
            Cef::Closed(page) => PageEvent::Closed(page),
            Cef::AllClosed => PageEvent::AllClosed,
        }
    }
}

impl PageEngine for CefEngine {
    fn name(&self) -> &'static str {
        "cef"
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_cef::create_page(parent, size, url, hidden) }
    }

    fn load(&self, page: PageId, url: &str) {
        openarc_cef::load(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        openarc_cef::command(
            page,
            match command {
                PageCommand::Back => openarc_cef::PageCommand::Back,
                PageCommand::Forward => openarc_cef::PageCommand::Forward,
                PageCommand::Reload => openarc_cef::PageCommand::Reload,
                PageCommand::Stop => openarc_cef::PageCommand::Stop,
            },
        );
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        openarc_cef::set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        openarc_cef::set_focus(page, focus);
    }

    fn set_bounds(&self, page: PageId, (x, y, width, height): (i32, i32, i32, i32)) {
        openarc_cef::set_bounds(page, x, y, width, height);
    }

    fn close(&self, page: PageId) {
        openarc_cef::close(page);
    }

    fn quit(&self) {
        openarc_cef::quit();
    }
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
            Chrome::AddressChanged(page, url) => PageEvent::AddressChanged(page, url),
            Chrome::TitleChanged(page, title) => PageEvent::TitleChanged(page, title),
            Chrome::FaviconChanged(page, url) => PageEvent::FaviconChanged(page, url),
            Chrome::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward }
            }
            Chrome::OpenRequested { opener, url, foreground } => PageEvent::OpenRequested { opener, url, foreground },
            Chrome::Opened { opener, page, url, foreground } => PageEvent::Opened { opener, page, url, foreground },
            Chrome::Focused(page) => PageEvent::Focused(page),
            Chrome::Closed(page) => PageEvent::Closed(page),
            Chrome::AllClosed => PageEvent::AllClosed,
        }
    }
}

#[cfg(target_os = "macos")]
impl PageEngine for ChromeEngine {
    fn name(&self) -> &'static str {
        "chrome"
    }

    unsafe fn create_page(&self, parent: *mut c_void, _size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::create_page(parent, url, hidden) }
    }

    fn load(&self, page: PageId, url: &str) {
        openarc_chrome::load_url(page, url);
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
