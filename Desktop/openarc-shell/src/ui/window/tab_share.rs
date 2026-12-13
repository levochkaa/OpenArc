//! Screen sharing for a page's getDisplayMedia(), and Share This Tab Instead. The engine hands the request to the
//! window, which shows the picker: the Mac app's own sheet on macOS (`openarc_native::screen_share`), the shell's in
//! the dialogs' look on Windows and Linux (`ui::page_sheets::screen_share_sheet`), with the entire screen and the
//! window's other tabs. While a page shares a tab, the engine says which, and every other web page's row offers to be
//! shared in its place, as the Mac app's rows do (`BrowserChromeModel+TabShare.swift`).

use gpui::{Context, Window};

use super::BrowserWindow;
#[cfg(target_os = "macos")]
use crate::engine::DisplaySource;
use crate::engine::PageId;

/// A tab the picker offers: its page, title, address and icon.
pub(crate) struct PickerTab {
    #[cfg(not(target_os = "macos"))]
    pub incognito: bool,
    pub page: PageId,
    pub title: String,
    pub url: String,
    /// The Mac's sheet takes the icon as PNG; the shell's own draws it from the icon store.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub icon_png: Option<Vec<u8>>,
}

impl BrowserWindow {
    fn share_profile(&self, tab: &crate::session::Tab) -> Option<String> {
        if tab.is_favorite() { None } else { self.session.space_profile(tab.space_id()) }
    }

    /// A page asks to capture: the picker over the window, its answer to the engine.
    pub(super) fn display_media_requested(
        &mut self,
        page: PageId,
        request: u64,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(capturer) = self.tabs_by_page.get(&page).and_then(|id| self.session.tab(id)) else {
            self.engine.answer_display_media(page, request, None);
            return;
        };
        let profile = self.share_profile(capturer);
        let tabs: Vec<PickerTab> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| tab.id() != capturer.id() && self.share_profile(tab) == profile)
            .filter_map(|tab| {
                let live = self.pages.get(tab.id())?;
                if self.engine.page_engine_name(live.page) != self.engine.page_engine_name(page) {
                    return None;
                }
                openarc_core::meet::offers_share_tab_instead(tab.url().to_owned(), false, false).then(|| PickerTab {
                    page: live.page,
                    title: tab.display_title(),
                    url: tab.url().to_owned(),
                    #[cfg(not(target_os = "macos"))]
                    incognito: self.is_incognito(),
                    icon_png: if cfg!(target_os = "macos") && !self.is_incognito() {
                        crate::ui::favicons::png(tab.url(), 64)
                    } else {
                        None
                    },
                })
            })
            .collect();
        let engine = self.engine.clone();
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            let pages: Vec<PageId> = tabs.iter().map(|tab| tab.page).collect();
            let Some(view) = crate::platform::native_view(window) else {
                engine.answer_display_media(page, request, None);
                return;
            };
            let native: Vec<openarc_native::screen_share::ShareTab> = tabs
                .into_iter()
                .map(|tab| openarc_native::screen_share::ShareTab {
                    title: tab.title,
                    url: tab.url,
                    icon_png: tab.icon_png,
                })
                .collect();
            // SAFETY: the window's own content view, on the main thread.
            unsafe {
                openarc_native::screen_share::pick(view, &origin, &native, move |choice| {
                    let source = choice.and_then(|choice| match choice {
                        openarc_native::screen_share::ShareChoice::Media(id) => Some(DisplaySource::Media(id)),
                        openarc_native::screen_share::ShareChoice::Tab(index) => {
                            pages.get(index).map(|page| DisplaySource::Tab(*page))
                        }
                    });
                    engine.answer_display_media(page, request, source);
                });
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            // The origin's host, as the Mac's sheet names it.
            let host = openarc_core::web::display::url_host(&origin).unwrap_or(origin);
            crate::ui::page_sheets::screen_share_sheet(
                window,
                host,
                tabs,
                move |source, _| engine.answer_display_media(page, request, source),
                cx,
            );
        }
    }

    /// Only an eligible web page of the call's engine can replace the current source.
    pub(super) fn share_recipient_page(&self, tab: &str) -> Option<PageId> {
        let capturer = self.tab_media.share_recipient(tab)?;
        let page = self.pages.get(capturer)?.page;
        let candidate = self.session.tab(tab)?;
        if candidate.is_favorite()
            || self.share_profile(candidate) != self.share_profile(self.session.tab(capturer)?)
            || !openarc_core::meet::offers_share_tab_instead(candidate.url().to_owned(), false, false)
        {
            return None;
        }
        let kind = self.pages.get(tab).map_or_else(
            || {
                crate::engine::engines().map_or(self.engine.name(), |engines| {
                    engines.kind_for_url(candidate.url(), self.windows.incognito).key()
                })
            },
            |live| self.engine.page_engine_name(live.page),
        );
        (kind == self.engine.page_engine_name(page)).then_some(page)
    }

    pub(super) fn share_tab_instead(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(capturer_page) = self.share_recipient_page(tab) else { return };
        if !self.pages.contains_key(tab) {
            // A tab not loaded yet gets its page, hidden, before it can be shared.
            let Some(url) = self.session.tab(tab).map(|record| record.url().to_owned()) else { return };
            self.create_tab_page(tab, &url, true, window, cx);
        }
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        if !self.engine.share_tab_instead(capturer_page, page) {
            log::info!("share tab instead: the engine shares no tab of page {capturer_page}");
        }
    }
}
