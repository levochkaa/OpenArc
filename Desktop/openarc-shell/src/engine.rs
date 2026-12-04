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
