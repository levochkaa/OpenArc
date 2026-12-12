//! Sites' notifications from the Chrome engine on Windows and Linux (`openarc_embed.h`, version 11), which Chrome
//! would show as its own popups: posted as the system's own under OpenArc's name and icon, as Ladybird's are. A
//! click shows the page's tab and runs the site's click handler.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
};

use gpui::{App, SystemNotification, SystemNotificationAction};

use crate::engine::{Notification, PageId};

const TAG: &str = "chrome-";
const BUTTON: &str = "button-";

struct Posted {
    page: PageId,
    title: String,
    icon: Option<PathBuf>,
}

thread_local! {
    static POSTED: RefCell<BTreeMap<u64, Posted>> = const { RefCell::new(BTreeMap::new()) };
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

/// The titles of the notifications posted and not yet taken away, oldest first (the check's control file).
pub(crate) fn titles() -> Vec<String> {
    POSTED.with_borrow(|posted| posted.values().map(|posted| posted.title.clone()).collect())
}

/// The newest notification posted with `title`.
pub(crate) fn find(title: &str) -> Option<u64> {
    POSTED.with_borrow(|posted| posted.iter().rev().find(|(_, posted)| posted.title == title).map(|(id, _)| *id))
}

fn listen(cx: &mut App) {
    if LISTENING.replace(true) {
        return;
    }
    cx.on_system_notification_response(|response, cx| {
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
