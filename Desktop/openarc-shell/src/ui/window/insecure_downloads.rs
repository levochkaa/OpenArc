//! The question about a file that comes over plain http ([`Download::insecure`]) or could harm the computer
//! ([`Download::harmful`]), one for both, as the Android app asks it: Chrome holds such a download until it is told to
//! finish. The window with its page asks, else the one in front; a window that closes answers no, and so does the
//! browser with no window left.

use std::{collections::HashMap, rc::Rc};

use gpui::{App, ClipboardItem, Global, Task};

use crate::{
    engine::{Download, PageEngine},
    ui::{
        dialogs,
        settings::{t, tf, ts},
    },
};

/// The questions open now, by the engine's number of their download.
#[derive(Default)]
struct Asked(HashMap<u32, Task<()>>);
impl Global for Asked {}

/// Refuses the download unless its question was answered with yes.
struct Held {
    engine: Rc<dyn PageEngine>,
    id: u32,
    accepted: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.accepted {
            self.engine.cancel_download(self.id);
        }
    }
}

/// Asks about a download the engine holds, once, and takes the question away when the engine holds it no longer.
pub(super) fn follow(download: &Download, cx: &mut App) {
    if !download.insecure && !download.harmful {
        if cx.has_global::<Asked>() {
            cx.global_mut::<Asked>().0.remove(&download.id);
        }
        return;
    }
    if cx.default_global::<Asked>().0.contains_key(&download.id) {
        return;
    }
    let Some((engine, _)) = super::windows::engine(cx) else { return };
    let mut held = Held { engine, id: download.id, accepted: false };
    let Some(window) = super::windows::window_for_download(download.page, cx) else { return };
    let (title, message) = words(download);
    let url = download.url.clone();
    let asked = window.update(cx, |_, window, cx| {
        window.spawn(cx, async move |cx| {
            let buttons = [ts("browser.downloads.confirm.download"), ts("browser.tab.copy_link_action")];
            match dialogs::ask(cx, &title, &message, &buttons).await {
                Some(0) => {
                    held.accepted = true;
                    held.engine.accept_insecure_download(held.id);
                }
                // Instead of the file: the transfer is dropped.
                Some(1) => {
                    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(url))).ok();
                }
                _ => {}
            }
        })
    });
    if let Ok(task) = asked {
        cx.global_mut::<Asked>().0.insert(download.id, task);
    }
}

fn words(download: &Download) -> (String, String) {
    let source = crate::boosts::host_of_url(&download.url).map(|host| tf("browser.downloads.confirm.source", &[&host]));
    let harmful = download.harmful.then(|| t("browser.downloads.confirm.harmful"));
    let insecure = download.insecure.then(|| t("browser.downloads.confirm.unencrypted"));
    let message: Vec<String> = [source, harmful, insecure].into_iter().flatten().collect();
    (tf("browser.downloads.confirm.title", &[&download.file_name]), message.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DownloadState;

    #[test]
    fn one_question_gives_every_reason_the_file_is_held_for() {
        let harm = t("browser.downloads.confirm.harmful");
        let plain = t("browser.downloads.confirm.unencrypted");
        for (insecure, harmful) in [(true, false), (false, true), (true, true)] {
            let (title, message) = words(&Download {
                page: 1,
                profile_path: None,
                id: 1,
                file_name: "setup.ini".into(),
                url: "http://files.example/setup.ini".into(),
                path: String::new(),
                received_bytes: 0,
                total_bytes: 0,
                bytes_per_second: 0,
                state: DownloadState::InProgress,
                insecure,
                harmful,
            });
            assert!(title.contains("setup.ini"));
            assert!(message.lines().next().is_some_and(|line| line.contains("files.example")));
            assert_eq!(message.contains(&harm), harmful);
            assert_eq!(message.contains(&plain), insecure);
        }
    }
}
