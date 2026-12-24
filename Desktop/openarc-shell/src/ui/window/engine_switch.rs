//! A window's tabs move to the engine their pages open on: after an engine switch (docs/engine-switching.md), as the
//! Mac app's `moveTabsToActiveEngine` moves them, and after a site's engine rule or the streaming settings change,
//! as its `reapplyEnginePolicy` does. A navigation to a site of another engine takes its tab there, and View ▸ Open
//! Page in WebKit (or in Chromium) keeps the other engine for the shown page's site.

use std::time::Duration;

use gpui::{App, Context, Focusable as _, Window};
use openarc_core::page_engine::{CorePageEngine, site};

use super::BrowserWindow;
use crate::engine::{EngineKind, PageId};

gpui::actions!(openarc, [OpenPageInOtherEngine]);

/// How long a tab moving to WebKit waits for its site's cookies, as the Mac app's tabs wait at most.
const COOKIE_WAIT: Duration = Duration::from_secs(3);

thread_local! {
    /// Tabs waiting for their site's cookies before they move to WebKit.
    static CARRYING: std::cell::RefCell<std::collections::HashMap<PageId, String>> = Default::default();
}

fn moves_on_navigation(current: EngineKind, wanted: EngineKind, app_load: bool) -> bool {
    current != wanted && (app_load || wanted == EngineKind::WebKit)
}

/// Keep the original page visible until WebKit receives the cookies or the transfer times out.
pub(crate) fn carry_cookies(
    engines: &std::rc::Rc<crate::engine::PageEngines>,
    from: PageId,
    url: &str,
    profile_path: Option<&str>,
    private: bool,
    cx: &App,
) -> async_channel::Receiver<()> {
    let (sender, carried) = async_channel::bounded::<()>(2);
    let timeout = sender.clone();
    engines.copy_cookies_to_webkit(
        from,
        url,
        profile_path,
        private,
        Box::new(move || {
            sender.try_send(()).ok();
        }),
    );
    let timer = cx.background_executor().timer(COOKIE_WAIT);
    cx.background_executor()
        .spawn(async move {
            timer.await;
            timeout.try_send(()).ok();
        })
        .detach();
    carried
}

impl BrowserWindow {
    /// Keep a working page when a changed site rule would send the tab to an engine without its store.
    fn can_move_to_engine(&self, tab: &str, target: EngineKind) -> bool {
        let Some(tab) = self.session.tab(tab) else { return false };
        if self.windows.incognito {
            return true;
        }
        let Some(profile) = self.session.tab_profile(tab) else { return true };
        #[cfg(not(target_os = "macos"))]
        if target == EngineKind::Chrome && !openarc_chrome::embed::has_profiles() {
            return false;
        }
        target.supports_window_profile(&profile) && crate::profiles::path(Some(&profile)).is_some()
    }

    /// The address bar already knows the destination. Avoid loading it in the wrong profile first or copying
    /// cookies from the site being left. Links and redirects still arrive through AddressChanged.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn switch_for_address(
        &mut self,
        tab: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(engines), Some(live)) = (crate::engine::engines(), self.pages.get(tab)) else { return false };
        if !engines.supports_site_rules(self.windows.incognito) {
            return false;
        }
        let wanted = engines.kind_for_url(url, self.windows.incognito);
        if !moves_on_navigation(engines.kind_of(live.page), wanted, true)
            || !self.can_move_to_engine(tab, wanted)
            || (wanted == EngineKind::WebKit && !engines.prepare_site_webview())
        {
            return false;
        }
        let previous = live.page;
        self.create_tab_page(tab, url, true, window, cx);
        self.pages.get(tab).is_some_and(|live| live.page != previous)
    }

    /// Each tab whose page another engine draws than the one its address opens on gets a page there at its address:
    /// the old page closes, and the new one loads shown or in the background as the old one was. Tabs without a page
    /// get one when they wake.
    pub(crate) fn move_pages_to_active_engine(
        &mut self,
        only_site: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engines) = crate::engine::engines() else { return };
        let incognito = self.windows.incognito;
        if only_site.is_some() && !engines.supports_site_rules(incognito) {
            return;
        }
        let moving: Vec<String> = self
            .pages
            .iter()
            .filter(|(tab, live)| {
                let url = self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default();
                let target = engines.kind_for_url(&url, incognito);
                // A link may deliberately have stayed on the system view. Leave unrelated tabs there.
                only_site.is_none_or(|wanted| site(url.clone()).as_deref() == Some(wanted))
                    && engines.kind_of(live.page) != target
                    && self.can_move_to_engine(tab, target)
            })
            .map(|(tab, _)| tab.clone())
            .collect();
        if moving.is_empty() {
            return;
        }
        log::info!("moving {} tabs to the engines their sites open on", moving.len());
        // A page that had the keyboard hands it to the page that replaces it: the old one's slot is gone, and the
        // window's actions (its menu commands, their shortcuts) would find no way to the window from it.
        let page_had_keyboard = window
            .focused(cx)
            .is_some_and(|focused| self.pages.values().any(|live| live.surface.focus_handle(cx) == focused));
        let (carrying, now): (Vec<String>, Vec<String>) =
            moving.into_iter().partition(|tab| self.carries_cookies_to_webkit(tab));
        for tab in &now {
            self.unload_page(tab);
        }
        for tab in &now {
            self.load_page(tab, true, window, cx);
        }
        self.show_current_tab(window, cx);
        if page_had_keyboard && self.command_bar.is_none() {
            self.focus_page(window, cx);
        }
        for tab in carrying {
            self.move_tab_after_cookies(tab, window, cx);
        }
    }

    /// Whether the tab's page moves from a Chromium engine to WebKit, which takes the site's cookies along first.
    fn carries_cookies_to_webkit(&self, tab: &str) -> bool {
        let (Some(engines), Some(live), Some(url)) =
            (crate::engine::engines(), self.pages.get(tab), self.session.tab(tab).map(|tab| tab.url().to_owned()))
        else {
            return false;
        };
        engines.kind_of(live.page).is_chromium()
            && engines.kind_for_url(&url, self.windows.incognito) == EngineKind::WebKit
    }

    /// Moves the tab's page to WebKit once its site's cookies are in WebKit's store, or after [`COOKIE_WAIT`]; the old
    /// page shows meanwhile. Nothing moves when the tab lost or changed its page by then.
    fn move_tab_after_cookies(&mut self, tab: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(engines), Some(from)) = (crate::engine::engines(), self.pages.get(&tab).map(|live| live.page)) else {
            return;
        };
        let Some(found) = self.session.tab(&tab) else { return };
        let url = found.url().to_owned();
        if CARRYING.with(|carrying| carrying.borrow_mut().insert(from, url.clone()).as_ref() == Some(&url)) {
            return;
        }
        let profile = self.session.tab_profile(found);
        let profile_path = crate::profiles::path(profile.as_deref());
        let carried = carry_cookies(&engines, from, &url, profile_path.as_deref(), self.windows.incognito, cx);
        cx.spawn_in(window, async move |this, cx| {
            carried.recv().await.ok();
            let current = CARRYING.with(|carrying| {
                let mut carrying = carrying.borrow_mut();
                carrying.get(&from) == Some(&url) && carrying.remove(&from).is_some()
            });
            if !current {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                if this.pages.get(&tab).is_none_or(|live| live.page != from)
                    || this
                        .session
                        .tab(&tab)
                        .is_none_or(|found| found.url() != url || this.session.tab_profile(found) != profile)
                    || !this.carries_cookies_to_webkit(&tab)
                {
                    return;
                }
                #[cfg(target_os = "macos")]
                {
                    let shown = this.session.shown_tab().is_some_and(|shown| shown.id() == tab);
                    this.unload_page(&tab);
                    this.load_page(&tab, !shown, window, cx);
                }
                #[cfg(not(target_os = "macos"))]
                this.create_tab_page(&tab, &url, true, window, cx);
                this.show_current_tab(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The tab's page went to `url`, whose site opens on another engine: the page closes and the tab opens anew there,
    /// as the Mac app's tabs move. A navigation the page started moves only to WebKit (a streaming site, the person's
    /// rule); one the app loaded moves either way. True when the tab moved.
    pub(super) fn follow_site_engine(
        &mut self,
        tab: &str,
        page: PageId,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(engines) = crate::engine::engines() else { return false };
        let app_load = engines.take_app_load(page, url);
        let wanted = engines.kind_for_url(url, self.windows.incognito);
        if !moves_on_navigation(engines.kind_of(page), wanted, app_load) || !self.can_move_to_engine(tab, wanted) {
            return false;
        }
        if !self.pages.get(tab).is_some_and(|live| live.page == page) {
            return false;
        }
        log::info!("moving tab to {}", wanted.key());
        if self.carries_cookies_to_webkit(tab) {
            self.move_tab_after_cookies(tab.to_owned(), window, cx);
            return true;
        }
        let shown = self.session.shown_tab().is_some_and(|shown| shown.id() == tab);
        self.unload_page(tab);
        self.load_page(tab, !shown, window, cx);
        self.show_current_tab(window, cx);
        true
    }

    /// View ▸ Open Page in WebKit, or in Chromium: whether the shown page can move, and whether WebKit draws it now.
    /// Only web pages have a site to keep the engine for, and nothing moves while WebKit draws every page.
    pub(super) fn page_engine_switch(&self) -> Option<bool> {
        let engines = crate::engine::engines()?;
        let tab = self.session.shown_tab()?;
        let page = self.pages.get(tab.id())?.page;
        site(tab.url().to_owned())?;
        let on_webkit = engines.kind_of(page) == EngineKind::WebKit;
        let target = if on_webkit { engines.kind_for_new_page(self.windows.incognito) } else { EngineKind::WebKit };
        (engines.supports_site_rules(self.windows.incognito) && self.can_move_to_engine(tab.id(), target))
            .then_some(on_webkit)
    }

    /// Opens the shown page on the other engine and keeps that engine for its site, as the Mac app's
    /// `openActiveTabInEngine` does.
    pub(super) fn open_page_in_other_engine(
        &mut self,
        _: &OpenPageInOtherEngine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(on_webkit) = self.page_engine_switch() else { return };
        let Some(url) = self.session.shown_tab().map(|tab| tab.url().to_owned()) else {
            return;
        };
        #[cfg(not(target_os = "macos"))]
        if !on_webkit && !crate::engine::engines().is_some_and(|engines| engines.prepare_site_webview()) {
            cx.notify();
            return;
        }
        crate::engine::set_site_engine(&url, if on_webkit { CorePageEngine::Chromium } else { CorePageEngine::WebKit });
        let only_site = if cfg!(target_os = "macos") { None } else { site(url) };
        self.move_pages_to_active_engine(only_site.as_deref(), window, cx);
        // The site's other tabs, in every window.
        cx.defer(move |cx| {
            super::windows::move_pages_to_active_engine(only_site.as_deref(), cx);
            crate::ui::app_menu::refresh(cx);
        });
    }
}

/// A site's engine rule or the streaming settings changed: every window's tabs move to the engines their sites open
/// on now.
pub(crate) fn reapply_site_engines(cx: &mut App) {
    // Not while a window's own control asks: that window is away until it answered.
    cx.defer(|cx| super::windows::move_pages_to_active_engine(None, cx));
}

#[cfg(test)]
mod tests {
    use super::{EngineKind::*, moves_on_navigation};

    #[test]
    fn page_links_move_only_to_the_system_view_and_typed_addresses_move_both_ways() {
        for app_load in [false, true] {
            assert!(moves_on_navigation(Chrome, WebKit, app_load));
            assert!(!moves_on_navigation(Chrome, Chrome, app_load));
            assert!(!moves_on_navigation(WebKit, WebKit, app_load));
            assert_eq!(moves_on_navigation(WebKit, Chrome, app_load), app_load);
        }
    }
}
