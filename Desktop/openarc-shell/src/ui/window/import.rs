//! What an import from another browser changes in a window (`ui::settings::import`): its Spaces, pinned tabs,
//! folders and Favorites, and the sign-ins its pages' profiles keep, as the Mac app's `BrowserChromeModel` takes
//! them in `importProfiles`.

use gpui::{Context, Task, Window};
use openarc_core::import::{
    CoreImportedCookie,
    sidebar::{CoreImportedSidebar, CoreImportedSidebarNode},
};

use super::{BrowserWindow, reserve_shortcuts};
use crate::platform::PageSurface;
use crate::session::{ProfileChoice, SidebarImportCounts};

/// Seconds between 1601, Chromium's cookie clock, and 1970.
const SECONDS_FROM_1601_TO_1970: i64 = 11_644_473_600;

impl BrowserWindow {
    /// Adds another browser's Spaces and Favorites; the shown Space and tab stay as they are.
    pub(crate) fn import_sidebar(
        &mut self,
        sidebar: &CoreImportedSidebar,
        profiles: &ProfileChoice,
        cx: &mut Context<Self>,
    ) -> SidebarImportCounts {
        let counts = self.session.import_sidebar(sidebar, profiles, &crate::ui::symbols::exists);
        if !counts.is_empty() {
            self.schedule_save(cx);
            cx.notify();
        }
        counts
    }

    /// Another browser's pinned tabs and folders, after the shown Space's own.
    pub(crate) fn import_pinned_rows(
        &mut self,
        rows: &[CoreImportedSidebarNode],
        cx: &mut Context<Self>,
    ) -> SidebarImportCounts {
        let counts = self.session.add_pinned_rows(rows, &crate::ui::symbols::exists);
        if counts.pinned_tabs > 0 {
            self.schedule_save(cx);
            cx.notify();
        }
        counts
    }

    /// A Space for each imported profile no Space uses yet, named after it, so its sign-ins have pages to use them.
    pub(crate) fn import_profile_spaces(&mut self, profiles: &[(String, String)], cx: &mut Context<Self>) {
        let mut added = false;
        for (title, profile) in profiles {
            added |= self.session.add_profile_space(title, profile);
        }
        if added {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    /// Check the active engine before allocating a destination for a batch of sign-ins.
    pub(crate) fn supports_profile_cookie_import(&self) -> bool {
        let kind = self.engine.name();
        #[cfg(not(target_os = "macos"))]
        if kind == "chrome" && !openarc_chrome::embed::has_profiles() {
            return false;
        }
        !self.windows.incognito && kind != "ladybird"
    }

    /// For engines without direct import, keep a hidden page in a profile without tabs until the engine
    /// acknowledges the batch. Never send a secondary profile's cookies to a shared store.
    pub(crate) fn import_cookies(
        &mut self,
        profile: Option<&str>,
        cookies: &[CoreImportedCookie],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<usize> {
        // The import picker uses None for this window, the engine for the physical Default store.
        let directory = self.session.page_profile(profile);
        let profile = directory.as_deref();
        let path = crate::profiles::path(profile);
        let kind = self.engine.name();
        if cookies.is_empty()
            || self.windows.incognito
            || (profile.is_some() && (path.is_none() || !self.supports_profile_cookie_import()))
        {
            return Task::ready(0);
        }
        // A page created for a new Chrome profile can return before the profile loads. Import directly
        // where supported. Zero is a final failure, never a reason to try the window profile.
        if let Some(count) = self.engine.import_profile_cookies(path.as_deref(), cookies) {
            return Task::ready(count);
        }
        let live = self.pages.iter().find_map(|(tab, live)| {
            let tab = self.session.tab(tab)?;
            let target = self.session.tab_profile(tab);
            (target.as_deref() == profile && self.engine.page_engine_name(live.page) == kind).then_some(live.page)
        });
        let (page, temporary) = if let Some(page) = live {
            (page, None)
        } else {
            let Ok(surface) = PageSurface::new(window, cx, reserve_shortcuts) else { return Task::ready(0) };
            // SAFETY: the task keeps the surface alive through the reply and the window retains it during close.
            let page = unsafe {
                self.engine.create_page_in_profile(surface.parent(), (800, 600), "about:blank", true, path.as_deref())
            };
            let Some(page) = page else { return Task::ready(0) };
            #[cfg(target_os = "linux")]
            surface.detach_background_page(page);
            (page, Some(surface))
        };
        let params = serde_json::json!({ "cookies": cookies.iter().map(cookie_param).collect::<Vec<_>>() });
        let (sender, receiver) = async_channel::bounded(1);
        let count = cookies.len();
        let engine = self.engine.clone();
        engine.devtools(
            page,
            "Network.setCookies",
            &params.to_string(),
            Box::new(move |answer| {
                sender.try_send(answer.is_some()).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let accepted = receiver.recv().await.unwrap_or(false);
            if let Some(surface) = temporary {
                engine.close(page);
                this.update_in(cx, |this, _, _| {
                    this.closing.insert(page, surface);
                })
                .ok();
            }
            if accepted { count } else { 0 }
        })
    }
}

/// A cookie as DevTools' `Network.CookieParam` gives it: a domain cookie with its domain, a host-only one with the
/// address it belongs to (`BrowserImportedCookie.domainAttribute`, `urlString`).
fn cookie_param(cookie: &CoreImportedCookie) -> serde_json::Value {
    let mut param = serde_json::json!({
        "name": cookie.name,
        "value": cookie.value,
        "path": cookie.path,
        "secure": cookie.is_secure,
        "httpOnly": cookie.is_http_only,
    });
    let bare = cookie.host.trim_start_matches('.');
    if cookie.host.starts_with('.') {
        param["domain"] = cookie.host.clone().into();
    } else {
        let scheme = if cookie.is_secure { "https" } else { "http" };
        param["url"] = format!("{scheme}://{bare}{}", cookie.path).into();
    }
    if cookie.expires > 0 {
        param["expires"] = (cookie.expires as f64 / 1_000_000.0 - SECONDS_FROM_1601_TO_1970 as f64).into();
    }
    if let Some(same_site) = match cookie.same_site {
        0 => Some("None"),
        1 => Some("Lax"),
        2 => Some("Strict"),
        _ => None,
    } {
        param["sameSite"] = same_site.into();
    }
    param
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_keep_the_window_profile_distinct_from_an_explicit_default() {
        let window = crate::session::Session::for_profile("Profile 1", None);
        assert_eq!(window.page_profile(None).as_deref(), Some("Profile 1"));
        assert_eq!(window.page_profile(Some("Default")), None);
        assert_eq!(window.page_profile(Some("Profile 2")).as_deref(), Some("Profile 2"));
    }

    fn cookie(host: &str, expires: i64, same_site: i64) -> CoreImportedCookie {
        CoreImportedCookie {
            host: host.to_owned(),
            name: "id".to_owned(),
            value: "1".to_owned(),
            path: "/app".to_owned(),
            expires,
            is_secure: true,
            is_http_only: true,
            same_site,
        }
    }

    #[test]
    fn a_domain_cookie_keeps_its_domain_and_a_host_cookie_its_address() {
        let domain = cookie_param(&cookie(".example.com", 0, -1));
        assert_eq!(domain["domain"], ".example.com");
        assert!(domain.get("url").is_none() && domain.get("expires").is_none() && domain.get("sameSite").is_none());
        // 2001-01-01 in Chromium's clock.
        let host = cookie_param(&cookie("www.example.com", 12_622_780_800_000_000, 1));
        assert_eq!(host["url"], "https://www.example.com/app");
        assert_eq!(host["expires"], 978_307_200.0);
        assert_eq!(host["sameSite"], "Lax");
        assert!(host.get("domain").is_none());
    }
}
