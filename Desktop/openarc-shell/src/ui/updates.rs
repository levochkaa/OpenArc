//! Updates, as the Mac app runs them: Sparkle and the AppKit interface's policy in the app the shell runs in
//! (`openarc_native::updates`), which reports the toast every window draws above its dock (`window/update_toast.rs`)
//! and answers OpenArc ▸ Check for Updates…. Windows, Linux and a shell outside the Mac app have no updater.

use gpui::{App, Global, actions};

pub use openarc_native::updates::Toast;

actions!(openarc, [CheckForUpdates]);

#[derive(Default)]
struct Updates {
    toast: Option<Toast>,
}

impl Global for Updates {}

/// Starts the updater, as the Mac app does once its first window shows.
pub fn start(cx: &mut App) {
    cx.on_action(|_: &CheckForUpdates, _| openarc_native::updates::check());
    let (sender, receiver) = async_channel::unbounded();
    if !openarc_native::updates::start(move |toast| {
        sender.try_send(toast).ok();
    }) {
        return;
    }
    cx.set_global(Updates::default());
    cx.spawn(async move |cx| {
        while let Ok(toast) = receiver.recv().await {
            cx.update(|cx| {
                cx.global_mut::<Updates>().toast = toast;
                crate::ui::window::windows::redraw_all(cx);
            });
        }
    })
    .detach();
}

/// The toast to show, if an update is ready or failed.
pub fn toast(cx: &App) -> Option<Toast> {
    cx.try_global::<Updates>().and_then(|updates| updates.toast.clone())
}
