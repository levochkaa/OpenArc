//! What an import from another browser changes in a window (`ui::settings::import`): its Spaces, pinned tabs,
//! folders and Favorites, and the sign-ins its pages' profiles keep, as the Mac app's `BrowserChromeModel` takes
//! them in `importProfiles`.

use gpui::Context;
use openarc_core::import::{CoreImportedCookie, sidebar::CoreImportedSidebar};

use super::BrowserWindow;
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

    /// Sets `cookies` in the profile `profile` (`None`: the window's own) through one of its open pages, as the
    /// engine's cookie store takes them. Returns how many went out: none without such a page.
    pub(crate) fn import_cookies(&self, profile: Option<&str>, cookies: &[CoreImportedCookie]) -> usize {
        if cookies.is_empty() {
            return 0;
        }
        let page = self.pages.iter().find_map(|(tab, live)| {
            let space = self.session.tab(tab)?.space_id().to_owned();
            let space_profile =
                if self.session.tab(tab)?.is_favorite() { None } else { self.session.space_profile(&space) };
            (space_profile.as_deref() == profile).then_some(live.page)
        });
        let Some(page) = page else { return 0 };
        let params = serde_json::json!({ "cookies": cookies.iter().map(cookie_param).collect::<Vec<_>>() });
        self.engine.devtools(page, "Network.setCookies", &params.to_string(), Box::new(|_| {}));
        cookies.len()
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
