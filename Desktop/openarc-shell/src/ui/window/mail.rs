//! Mail previews: a pinned Gmail or Outlook tab or Favorite lists its unread mail on hover and shows a dot while there
//! is some, as the Mac app's `BrowserMailPreviews` do. Gmail's Atom feed is read with the window profile's cookies for
//! it, which a blank hidden page of that profile reports; Outlook's inbox opens in a hidden page of that profile and
//! is read there (`OUTLOOK_MAIL_EXPRESSION`). Nothing about mail is kept or sent anywhere.

use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use gpui::{Context, Window};
use openarc_core::{
    mail_feed::{
        CoreMailPreview, CoreUnreadMail, OUTLOOK_MAIL_EXPRESSION, mail_feed_url, mail_preview, outlook_mail_preview,
        outlook_mail_url,
    },
    sync::model::CoreTabPlacement,
};

use super::{BrowserWindow, folder_preview::PreviewItem, reserve_shortcuts};
use crate::clock::Instant;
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
/// An Outlook inbox is asked once a second, this many times, before the round gives up.
const OUTLOOK_ATTEMPTS: usize = 25;
const OUTLOOK_INTERVAL: Duration = Duration::from_secs(1);

/// Where a mail tab's unread mail is read.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum MailSource {
    /// Gmail's Atom feed of the tab's account.
    Gmail(String),
    /// The Outlook inbox the tab shows, read in a hidden page.
    Outlook(String),
}

/// What a Gmail tab has to say (`BrowserMailPreview`). It stays in memory.
#[derive(Clone, Debug, PartialEq)]
enum MailPreview {
    Loading,
    SignedOut,
    Unread { count: i64, messages: Vec<CoreUnreadMail> },
}

/// A preview belongs to one account in one Space profile, including while its request is running.
#[derive(Clone, Debug, PartialEq)]
struct Account {
    source: MailSource,
    profile: Option<String>,
}

#[derive(Default)]
pub(super) struct MailReads {
    previews: HashMap<String, (Account, MailPreview, Instant)>,
    reading_outlook: bool,
    pending: VecDeque<String>,
}

impl MailReads {
    fn preview(&self, tab: &str, account: &Account) -> Option<&MailPreview> {
        self.previews.get(tab).filter(|(current, ..)| current == account).map(|(_, preview, _)| preview)
    }

    fn finish(&mut self, tab: &str, asked: Instant, preview: MailPreview) {
        if let Some((_, result, started)) = self.previews.get_mut(tab)
            && *started == asked
        {
            *result = preview;
        }
    }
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
    /// Where a pinned Gmail or Outlook tab or Favorite's mail is read while Mail previews are on
    /// (`mailFeedURLString(forTab:)`, `outlookMailURLString(forTab:)`).
    pub(super) fn mail_source(&self, tab_id: &str) -> Option<MailSource> {
        let tab = self.session.tab(tab_id)?;
        if self.windows.incognito || tab.record.placement == CoreTabPlacement::Temporary {
            return None;
        }
        let address = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
        if !prefs::sidebar_preview_shows(&address, Some(tab_id)) {
            return None;
        }
        mail_feed_url(address.clone())
            .map(MailSource::Gmail)
            .or_else(|| outlook_mail_url(address).map(MailSource::Outlook))
    }

    fn mail_account(&self, tab_id: &str) -> Option<Account> {
        let source = self.mail_source(tab_id)?;
        let tab = self.session.tab(tab_id)?;
        let profile = self.session.tab_profile(tab);
        Some(Account { source, profile })
    }

    /// How many unread messages the tab's dot stands for.
    pub(super) fn unread_mail(&self, tab_id: &str) -> i64 {
        let Some(account) = self.mail_account(tab_id) else { return 0 };
        match self.mail_reads.preview(tab_id, &account) {
            Some(MailPreview::Unread { count, .. }) => *count,
            _ => 0,
        }
    }

    /// The preview's rows (`mailPreviewItems`): the unread messages, or one row saying why there are none, each
    /// opening in the tab, with the tab's icon.
    pub(super) fn mail_preview_items(&self, tab_id: &str) -> Vec<PreviewItem> {
        let Some(tab) = self.session.tab(tab_id) else { return Vec::new() };
        let sign_in = match self.mail_source(tab_id) {
            Some(MailSource::Outlook(_)) => "browser.mail_preview.sign_in_outlook",
            _ => "browser.mail_preview.sign_in",
        };
        let home = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
        let item = |title: String, url: String| PreviewItem {
            tab: tab_id.to_owned(),
            url: Some(url),
            title,
            page_url: tab.url().to_owned(),
            subtitle: None,
            opens: super::folder_preview::PreviewOpen::Tab,
        };
        let preview = self.mail_account(tab_id).and_then(|account| self.mail_reads.preview(tab_id, &account)).cloned();
        match preview.unwrap_or(MailPreview::Loading) {
            MailPreview::Loading => vec![item(t("browser.mail_preview.loading"), home)],
            MailPreview::SignedOut => vec![item(t(sign_in), home)],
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

    /// Every mail tab of the window, each no more than once a minute (`refreshMailPreviews`).
    pub(super) fn refresh_mail_previews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<String> = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        for tab in tabs {
            self.refresh_mail_preview(&tab, window, cx);
        }
    }

    /// Reads the tab's feed through a blank hidden page of the window's profile, unless it did within the minute
    /// (`refreshMailPreview(forTabID:)`).
    pub(super) fn refresh_mail_preview(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.mail_account(tab_id) else { return };
        let path = crate::profiles::path(account.profile.as_deref());
        if account.profile.is_some() && path.is_none() {
            return;
        }
        let previous = self.mail_reads.previews.get(tab_id).filter(|(current, ..)| current == &account);
        if previous.is_some_and(|(_, _, asked)| asked.elapsed() < REFRESH_INTERVAL) {
            return;
        }
        if matches!(account.source, MailSource::Outlook(_)) && self.mail_reads.reading_outlook {
            if !self.mail_reads.pending.iter().any(|tab| tab == tab_id) {
                self.mail_reads.pending.push_back(tab_id.to_owned());
            }
            return;
        }
        let asked = Instant::now();
        let preview = previous.map_or(MailPreview::Loading, |(_, preview, _)| preview.clone());
        self.mail_reads.previews.insert(tab_id.to_owned(), (account.clone(), preview, asked));
        let feed = match account.source {
            MailSource::Gmail(feed) => feed,
            MailSource::Outlook(inbox) => {
                self.read_outlook_inbox(tab_id, &inbox, path.as_deref(), asked, window, cx);
                return;
            }
        };
        let surface = match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for a mail preview: {error:#}");
                return;
            }
        };
        // SAFETY: the surface's handle is live while the surface is, which outlives the page here.
        let page = unsafe {
            self.engine.create_page_in_profile(surface.parent(), (800, 600), "about:blank", true, path.as_deref())
        };
        let Some(page) = page else { return };
        #[cfg(target_os = "linux")]
        surface.detach_background_page(page);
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
            engine.close(page);
            this.update_in(cx, |this, window, cx| {
                this.closing.insert(page, surface);
                this.mail_reads.finish(&tab_id, asked, preview);
                this.mail_preview_changed(&tab_id, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl BrowserWindow {
    /// Opens the Outlook inbox hidden in the window's profile and asks it for its unread mail once a second, as long
    /// as it takes to show its message list; a round that runs out keeps the last answer.
    fn read_outlook_inbox(
        &mut self,
        tab_id: &str,
        inbox: &str,
        profile: Option<&str>,
        asked: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let surface = match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for an Outlook preview: {error:#}");
                return;
            }
        };
        // SAFETY: the surface's handle is live while the surface is, which outlives the page here.
        let page = unsafe { self.engine.create_page_in_profile(surface.parent(), (1200, 800), inbox, true, profile) };
        let Some(page) = page else { return };
        #[cfg(target_os = "linux")]
        surface.detach_background_page(page);
        self.mail_reads.reading_outlook = true;
        let engine = self.engine.clone();
        let tab_id = tab_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let mut preview = None;
            for _ in 0..OUTLOOK_ATTEMPTS {
                cx.background_executor().timer(OUTLOOK_INTERVAL).await;
                let (sender, receiver) = async_channel::bounded(1);
                engine.evaluate(
                    page,
                    OUTLOOK_MAIL_EXPRESSION,
                    Box::new(move |value| {
                        sender.try_send(value).ok();
                    }),
                );
                if let Some(answer) = outlook_mail_preview(receiver.recv().await.ok().flatten()) {
                    preview = Some(match answer {
                        CoreMailPreview::SignedOut => MailPreview::SignedOut,
                        CoreMailPreview::Unread { count, messages } => MailPreview::Unread { count, messages },
                    });
                    break;
                }
            }
            engine.close(page);
            this.update_in(cx, |this, window, cx| {
                this.closing.insert(page, surface);
                this.mail_reads.reading_outlook = false;
                if let Some(preview) = preview {
                    this.mail_reads.finish(&tab_id, asked, preview);
                }
                while !this.mail_reads.reading_outlook {
                    let Some(next) = this.mail_reads.pending.pop_front() else { break };
                    this.refresh_mail_preview(&next, window, cx);
                }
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

    #[test]
    fn mail_is_scoped_to_the_current_inbox_and_profile() {
        let mut reads = MailReads::default();
        let inbox = Account { source: MailSource::Outlook("https://outlook.live.com/mail/0/".into()), profile: None };
        let asked = Instant::now();
        reads.previews.insert("t".into(), (inbox.clone(), MailPreview::Loading, asked));
        reads.finish("t", asked - Duration::from_secs(1), MailPreview::SignedOut);
        assert_eq!(reads.preview("t", &inbox), Some(&MailPreview::Loading));
        reads.finish("t", asked, MailPreview::SignedOut);
        assert_eq!(reads.preview("t", &inbox), Some(&MailPreview::SignedOut));
        assert!(reads.preview("t", &Account { profile: Some("other".into()), ..inbox.clone() }).is_none());
        assert!(
            reads
                .preview(
                    "t",
                    &Account { source: MailSource::Outlook("https://outlook.live.com/mail/1/".into()), ..inbox }
                )
                .is_none()
        );
    }
}
