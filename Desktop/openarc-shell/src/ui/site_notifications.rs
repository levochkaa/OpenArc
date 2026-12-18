//! Sites' notifications from the Chrome engine on Windows and Linux (`openarc_embed.h`, version 11), which Chrome
//! would show as its own popups: posted as the system's own under OpenArc's name and icon, as Ladybird's are. A
//! click shows the page's tab and runs the site's click handler. The app's own notifications that open a page
//! (Notify Me's) go the same way there ([`post_link`]). Every notification's click comes to the one listener here,
//! the app's other notices' too (`default_browser_prompt`).

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
};

use gpui::{App, SystemNotification, SystemNotificationAction};

use crate::engine::{Notification, PageId};

const TAG: &str = "chrome-";
const BUTTON: &str = "button-";
const LINK: &str = "link-";

struct Posted {
    page: PageId,
    title: String,
    icon: Option<PathBuf>,
}

thread_local! {
    static POSTED: RefCell<BTreeMap<u64, Posted>> = const { RefCell::new(BTreeMap::new()) };
    /// The app's own notifications that open a page: by their tag, the title and the page's address, oldest first.
    static LINKS: RefCell<Vec<(String, String, String)>> = const { RefCell::new(Vec::new()) };
    static LISTENING: Cell<bool> = const { Cell::new(false) };
}

/// Posts the engine's notification; one with the same number replaces it.
pub(crate) fn show(notification: Notification, cx: &mut App) {
    listen(cx);
    let Notification { id, page, origin, title, body, icon_png, buttons, .. } = notification;
    let icon = icon_file(id, &icon_png);
    // The site under the title, as the Mac app's banners show it.
    let site = crate::boosts::host_of_url(&origin).unwrap_or_default();
    let text = if site.is_empty() { body } else { format!("{site}\n{body}") };
    let actions = buttons
        .iter()
        .enumerate()
        .map(|(index, label)| SystemNotificationAction {
            id: format!("{BUTTON}{index}").into(),
            label: label.clone().into(),
        })
        .collect();
    cx.show_system_notification(SystemNotification {
        tag: format!("{TAG}{id}").into(),
        title: title.clone().into(),
        body: text.into(),
        actions,
        image: icon.clone(),
    });
    log::info!("posted a notification from {origin}");
    if let Some(replaced) =
        POSTED.with_borrow_mut(|posted| posted.insert(id, Posted { page, title, icon: icon.clone() }))
        && replaced.icon != icon
        && let Some(old) = replaced.icon
    {
        std::fs::remove_file(old).ok();
    }
}

/// The site or the engine took the notification away.
pub(crate) fn closed(id: u64, cx: &mut App) {
    let Some(posted) = POSTED.with_borrow_mut(|posted| posted.remove(&id)) else { return };
    cx.dismiss_system_notification(&format!("{TAG}{id}")).detach();
    if let Some(icon) = posted.icon {
        std::fs::remove_file(icon).ok();
    }
}

/// The person clicked the notification, or one of its buttons: the page's tab shows, and the site's handler runs.
pub(crate) fn clicked(id: u64, button: Option<usize>, cx: &mut App) {
    let page = POSTED.with_borrow(|posted| posted.get(&id).map(|posted| posted.page)).unwrap_or_default();
    if page != 0 {
        crate::ui::window::windows::activate_page(page, cx);
    }
    #[cfg(not(target_os = "macos"))]
    openarc_chrome::embed::notification_click(id, button);
    #[cfg(target_os = "macos")]
    let _ = button;
}

/// Posts one of the app's own notifications, named `tag` (one with the same tag replaces it), whose click opens
/// `url` as a link from another app does: Notify Me's, as the Mac posts them through `openarc_native::page_tools`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn post_link(tag: &str, title: &str, body: &str, url: &str, cx: &mut App) {
    listen(cx);
    let tag = format!("{LINK}{tag}");
    cx.show_system_notification(SystemNotification {
        tag: tag.clone().into(),
        title: title.to_owned().into(),
        body: body.to_owned().into(),
        actions: Vec::new(),
        image: None,
    });
    LINKS.with_borrow_mut(|links| {
        links.retain(|(kept, ..)| *kept != tag);
        links.push((tag, title.to_owned(), url.to_owned()));
    });
}

/// The person clicked the app's own notification `tag`: its page opens.
fn link_clicked(tag: &str, cx: &mut App) {
    let link = LINKS.with_borrow_mut(|links| {
        let index = links.iter().position(|(kept, ..)| kept == tag)?;
        Some(links.remove(index))
    });
    if let Some((_, _, url)) = link {
        crate::ui::window::page_extras::open_link_from_elsewhere(url, cx);
    }
}

/// A click on the newest notification titled `title`, as the system reports one: a site's (its handler runs) or the
/// app's own (its page opens). False when none is up.
pub(crate) fn click_titled(title: &str, cx: &mut App) -> bool {
    if let Some(id) = find(title) {
        clicked(id, None, cx);
        return true;
    }
    let tag =
        LINKS.with_borrow(|links| links.iter().rev().find(|(_, kept, _)| kept == title).map(|link| link.0.clone()));
    match tag {
        Some(tag) => {
            link_clicked(&tag, cx);
            true
        }
        None => false,
    }
}

/// The titles of the notifications posted and not yet taken away, the sites' first, oldest first (the check's control
/// file).
pub(crate) fn titles() -> Vec<String> {
    let mut titles: Vec<String> =
        POSTED.with_borrow(|posted| posted.values().map(|posted| posted.title.clone()).collect());
    LINKS.with_borrow(|links| titles.extend(links.iter().map(|(_, title, _)| title.clone())));
    titles
}

/// The newest notification posted with `title`.
pub(crate) fn find(title: &str) -> Option<u64> {
    POSTED.with_borrow(|posted| posted.iter().rev().find(|(_, posted)| posted.title == title).map(|(id, _)| *id))
}

/// Starts hearing the clicks on the app's notifications, once.
pub(super) fn listen(cx: &mut App) {
    if LISTENING.replace(true) {
        return;
    }
    cx.on_system_notification_response(|response, cx| {
        #[cfg(not(target_os = "macos"))]
        if response.tag == super::default_browser_prompt::LOST_TAG {
            super::default_browser_prompt::lost_notice_clicked(response.action_id.as_deref(), cx);
            return;
        }
        if response.tag.starts_with(LINK) {
            link_clicked(&response.tag, cx);
            return;
        }
        let Some(id) = response.tag.strip_prefix(TAG).and_then(|id| id.parse::<u64>().ok()) else { return };
        let button = response
            .action_id
            .as_deref()
            .and_then(|action| action.strip_prefix(BUTTON))
            .and_then(|index| index.parse().ok());
        clicked(id, button, cx);
    });
}

/// The notification's icon in a file of its own, which the system reads; none without one.
fn icon_file(id: u64, png: &[u8]) -> Option<PathBuf> {
    if png.is_empty() {
        return None;
    }
    let folder = std::env::temp_dir().join(format!("openarc-notifications-{}", std::process::id()));
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(format!("{id}.png"));
    std::fs::write(&path, png).ok()?;
    Some(path)
}
