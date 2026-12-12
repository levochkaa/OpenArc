//! Mail previews: a pinned Gmail tab or Favorite lists its unread mail on hover and shows a dot while there is
//! some, as the Mac app's `BrowserMailPreviews` read Gmail's Atom feed. The feed is read with the window profile's
//! cookies for it, which a blank hidden page of that profile reports; nothing about mail is kept or sent anywhere.

use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui::{Context, Window};
use openarc_core::{
    mail_feed::{CoreMailPreview, CoreUnreadMail, mail_feed_url, mail_preview},
    sync::model::CoreTabPlacement,
};

use super::{BrowserWindow, folder_preview::PreviewItem, reserve_shortcuts};
use crate::{
    platform::PageSurface,
    ui::settings::{prefs, t},
};

/// A tab's feed is read at most this often (`mailRefreshInterval`).
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
/// The blank page is asked whether it is ready this often, this many times (`pollInterval`, 25 attempts).
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const ATTEMPTS: usize = 26;
/// Gmail's own pages, which the feed's cookies belong to.
const FIRST_PARTY: &str = "https://mail.google.com/";

/// What a Gmail tab has to say (`BrowserMailPreview`). It stays in memory.
#[derive(Clone, Debug, PartialEq)]
enum MailPreview {
    Loading,
    SignedOut,
    Unread { count: i64, messages: Vec<CoreUnreadMail> },
}

thread_local! {
    /// By tab: the last answer and when its feed was last asked for.
    static PREVIEWS: RefCell<HashMap<String, (MailPreview, Instant)>> = RefCell::default();
}

/// The `Cookie` header DevTools' `Network.getCookies` answer makes for the address it was asked about.
fn cookie_header(answer: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(answer).ok()?;
    let pairs: Vec<String> = value
        .get("cookies")?
        .as_array()?
        .iter()
        .filter_map(|cookie| Some(format!("{}={}", cookie.get("name")?.as_str()?, cookie.get("value")?.as_str()?)))
        .collect();
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

/// Reads the feed with `cookies`, off the main thread: its text, `None` when Gmail refused it.
fn read_feed(feed: &str, cookies: Option<&str>) -> Option<String> {
    let mut headers = vec![("Accept", "application/atom+xml")];
    if let Some(cookies) = cookies {
        headers.push(("Cookie", cookies));
    }
    let (status, body) = openarc_native::request("GET", feed, &headers, None)?;
    (200..300).contains(&status).then(|| String::from_utf8_lossy(&body).into_owned())
}

impl BrowserWindow {
    /// The feed of a pinned Gmail tab or Favorite while Mail previews are on (`mailFeedURLString(forTab:)`).
    pub(super) fn mail_feed(&self, tab_id: &str) -> Option<String> {
        let tab = self.session.tab(tab_id)?;
        if tab.record.placement == CoreTabPlacement::Temporary {
            return None;
        }
        let address = tab.record.pinned_url_string.as_deref().unwrap_or(tab.url());
        let feed = mail_feed_url(address.to_owned())?;
        prefs::sidebar_preview_shows(address, Some(tab_id)).then_some(feed)
    }

    /// How many unread messages the tab's dot stands for (`unreadMailCount`).
    pub(super) fn unread_mail(&self, tab_id: &str) -> i64 {
        if self.mail_feed(tab_id).is_none() {
            return 0;
        }
        PREVIEWS.with(|previews| match previews.borrow().get(tab_id) {
            Some((MailPreview::Unread { count, .. }, _)) => *count,
            _ => 0,
        })
    }

    /// The preview's rows (`mailPreviewItems`): the unread messages, or one row saying why there are none, each
    /// opening in the tab, with the tab's icon.
    pub(super) fn mail_preview_items(&self, tab_id: &str) -> Vec<PreviewItem> {
        let Some(tab) = self.session.tab(tab_id) else { return Vec::new() };
        let home = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
        let item = |title: String, url: String| PreviewItem {
            tab: tab_id.to_owned(),
            url: Some(url),
            title,
            page_url: tab.url().to_owned(),
            subtitle: None,
        };
        let preview = PREVIEWS.with(|previews| previews.borrow().get(tab_id).map(|(preview, _)| preview.clone()));
        match preview.unwrap_or(MailPreview::Loading) {
            MailPreview::Loading => vec![item(t("browser.mail_preview.loading"), home)],
            MailPreview::SignedOut => vec![item(t("browser.mail_preview.sign_in"), home)],
            MailPreview::Unread { messages, .. } if messages.is_empty() => {
                vec![item(t("browser.mail_preview.empty"), home)]
            }
            MailPreview::Unread { messages, .. } => messages
                .into_iter()
                .map(|message| {
                    let title = if message.sender.is_empty() {
                        message.title
                    } else {
                        format!("{} · {}", message.title, message.sender)
                    };
                    item(title, message.url)
                })
                .collect(),
        }
    }

    /// Every Gmail tab of the window, each no more than once a minute (`refreshMailPreviews`).
    pub(super) fn refresh_mail_previews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<String> = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        for tab in tabs {
            self.refresh_mail_preview(&tab, window, cx);
        }
    }

    /// Reads the tab's feed through a blank hidden page of the window's profile, unless it did within the minute
    /// (`refreshMailPreview(forTabID:)`).
    pub(super) fn refresh_mail_preview(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(feed) = self.mail_feed(tab_id) else { return };
        let due = PREVIEWS.with(|previews| {
            let mut previews = previews.borrow_mut();
            match previews.get_mut(tab_id) {
                Some((_, asked)) if asked.elapsed() < REFRESH_INTERVAL => false,
                Some((_, asked)) => {
                    *asked = Instant::now();
                    true
                }
                None => {
                    previews.insert(tab_id.to_owned(), (MailPreview::Loading, Instant::now()));
                    true
                }
            }
        });
        if !due {
            return;
        }
        let surface = match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for a mail preview: {error:#}");
                return;
            }
        };
        // SAFETY: the surface's handle is live while the surface is, which outlives the page here.
        let page =
            unsafe { self.engine.create_page_in_profile(surface.parent(), (800, 600), "about:blank", true, None) };
        let Some(page) = page else { return };
        let engine = self.engine.clone();
        let tab_id = tab_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let mut ready = false;
            for _ in 0..ATTEMPTS {
                cx.background_executor().timer(POLL_INTERVAL).await;
                let (sender, receiver) = async_channel::bounded(1);
                engine.evaluate(
                    page,
                    "'READY'",
                    Box::new(move |value| {
                        sender.try_send(value).ok();
                    }),
                );
                if receiver.recv().await.ok().flatten().as_deref().is_some_and(|value| value.contains("READY")) {
                    ready = true;
                    break;
                }
            }
            let mut preview = MailPreview::SignedOut;
            if ready {
                let (sender, receiver) = async_channel::bounded(1);
                let params = serde_json::json!({ "urls": [feed, FIRST_PARTY] }).to_string();
                engine.devtools(
                    page,
                    "Network.getCookies",
                    &params,
                    Box::new(move |answer| {
                        sender.try_send(answer).ok();
                    }),
                );
                let cookies = receiver.recv().await.ok().flatten().as_deref().and_then(cookie_header);
                let text = cx.background_executor().spawn(async move { read_feed(&feed, cookies.as_deref()) }).await;
                preview = match mail_preview(text) {
                    CoreMailPreview::SignedOut => MailPreview::SignedOut,
                    CoreMailPreview::Unread { count, messages } => MailPreview::Unread { count, messages },
                };
            }
            this.update_in(cx, |this, window, cx| {
                engine.close(page);
                this.closing.insert(page, surface);
                PREVIEWS.with(|previews| {
                    if let Some(entry) = previews.borrow_mut().get_mut(&tab_id) {
                        entry.0 = preview;
                    }
                });
                this.mail_preview_changed(&tab_id, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cookies_devtools_reports_make_one_header() {
        let answer = r#"{"cookies":[{"name":"SID","value":"a"},{"name":"HSID","value":"b","domain":".google.com"}]}"#;
        assert_eq!(cookie_header(answer).as_deref(), Some("SID=a; HSID=b"));
        assert_eq!(cookie_header(r#"{"cookies":[]}"#), None);
        assert_eq!(cookie_header("nonsense"), None);
    }
}
