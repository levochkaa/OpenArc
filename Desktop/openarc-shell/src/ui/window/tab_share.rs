//! Screen sharing for a page's getDisplayMedia(), and Share This Tab Instead. The engine hands the request to the
//! window, which shows the picker: the Mac app's own sheet on macOS (`openarc_native::screen_share`), the shell's in
//! the dialogs' look on Windows and Linux (`ui::page_sheets::screen_share_sheet`), with individual screens, windows and the
//! window's other tabs. While a page shares a tab, the engine says which, and every other web page's row offers to be
//! shared in its place, as the Mac app's rows do (`BrowserChromeModel+TabShare.swift`).

use gpui::{Context, Window};

use super::BrowserWindow;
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

/// Rows retain the exact source id Chromium supplied for this request. No selection ever means all monitors.
#[cfg(any(not(target_os = "macos"), test))]
pub(crate) enum PickerSource {
    Screen { id: String, title: String },
    Window { id: String, title: String },
    Tab(PickerTab),
}

#[cfg(any(not(target_os = "macos"), test))]
impl PickerSource {
    pub(crate) fn title(&self) -> &str {
        match self {
            Self::Screen { title, .. } | Self::Window { title, .. } => title,
            Self::Tab(tab) => &tab.title,
        }
    }

    pub(crate) fn choice(&self) -> DisplaySource {
        match self {
            Self::Screen { id, .. } | Self::Window { id, .. } => DisplaySource::Media(id.clone()),
            Self::Tab(tab) => DisplaySource::Tab(tab.page),
        }
    }
}

#[cfg(any(not(target_os = "macos"), test))]
fn picker_sources(json: &str, tabs: Vec<PickerTab>) -> Vec<PickerSource> {
    let sources = serde_json::from_str::<Vec<serde_json::Value>>(json).unwrap_or_default();
    sources
        .iter()
        .filter_map(|entry| {
            let title = entry.get("name")?.as_str()?.trim().to_owned();
            let id = entry.get("id")?.as_str()?.to_owned();
            let mut fields = id.split(':');
            let kind = fields.next()?;
            let native = fields.next()?.parse::<i64>().ok()?;
            let window = fields.next()?.parse::<i64>().ok()?;
            if title.is_empty() || fields.next().is_some() || kind != entry.get("kind")?.as_str()? {
                return None;
            }
            match kind {
                "screen" if native != -1 => Some(PickerSource::Screen { id, title }),
                "window" if native != 0 || window != 0 => Some(PickerSource::Window { id, title }),
                _ => None,
            }
        })
        .chain(tabs.into_iter().map(PickerSource::Tab))
        .collect()
}

impl BrowserWindow {
    /// A page asks to capture: the picker over the window, its answer to the engine.
    pub(super) fn display_media_requested(
        &mut self,
        page: PageId,
        request: u64,
        origin: String,
        sources_json: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(capturer) = self.tabs_by_page.get(&page).and_then(|id| self.session.tab(id)) else {
            self.engine.answer_display_media(page, request, None);
            return;
        };
        let profile = self.session.tab_profile(capturer);
        let tabs: Vec<PickerTab> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| tab.id() != capturer.id() && self.session.tab_profile(tab) == profile)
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
            let _ = (cx, sources_json);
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
            let sources = picker_sources(&sources_json, tabs);
            if sources.is_empty() {
                engine.answer_display_media(page, request, None);
                return;
            }
            crate::ui::page_sheets::screen_share_sheet(
                window,
                host,
                sources,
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
            || self.session.tab_profile(candidate) != self.session.tab_profile(self.session.tab(capturer)?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_window_selections_keep_their_ids_even_when_titles_match() {
        let rows = picker_sources(
            r#"[
            {"kind":"screen","id":"screen:0:0","name":"Screen 1"},
            {"kind":"screen","id":"screen:17:0","name":"Screen 2"},
            {"kind":"window","id":"window:20:0","name":"Editor"},
            {"kind":"window","id":"window:21:0","name":"Editor"}
        ]"#,
            vec![PickerTab {
                #[cfg(not(target_os = "macos"))]
                incognito: false,
                page: 56,
                title: "Other tab".into(),
                url: "https://example.org/".into(),
                icon_png: None,
            }],
        );
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[1].title(), "Screen 2");
        assert_eq!(rows[1].choice(), DisplaySource::Media("screen:17:0".into()));
        assert_eq!(rows[2].title(), rows[3].title());
        assert_eq!(rows[3].choice(), DisplaySource::Media("window:21:0".into()));
        assert_eq!(rows[4].choice(), DisplaySource::Tab(56));
    }

    #[test]
    fn no_all_monitor_fallback_for_missing_or_invalid_capture_sources() {
        assert!(picker_sources("", vec![]).is_empty());
        assert!(
            picker_sources(
                r#"[
            {"kind":"screen","id":"screen:-1:0","name":"All"},
            {"kind":"window","id":"screen:2:0","name":"Wrong kind"},
            {"kind":"window","id":"window:0:0","name":"Missing"},
            {"kind":"window","id":"window:2:0:s","name":"Delegated"}
        ]"#,
                vec![]
            )
            .is_empty()
        );
    }
}
