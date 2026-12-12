//! Holding Command (Control on Windows and Linux) alone for a moment shows on each of the first eight Favorites the
//! number the shortcut takes to it (⌘1–⌘8, the sidebar's first items), until the key is let go or another key or a
//! click comes, as the Mac app's `BrowserNativeSidebarNSView.followCommandHold` does. On the Mac a native monitor sees
//! the key in pages too; on Windows and Linux the window sees it while it has the keyboard, and asks the system
//! whether Control is still down, as a page keeps its release.

use std::time::Duration;

use gpui::{App, Context, ModifiersChangedEvent, Window};

use super::BrowserWindow;

/// How long the key is held before the numbers show.
const HOLD: Duration = Duration::from_millis(500);

/// Starts following the key for every browser window, once for the app (macOS).
pub(crate) fn install(cx: &mut App) {
    let (sender, receiver) = async_channel::unbounded::<bool>();
    openarc_native::commands::watch_command_hold(move |alone| {
        sender.try_send(alone).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok(alone) = receiver.recv().await {
            cx.update(|cx| {
                // The window in front shows them: the active one, else the first.
                let handles = super::windows::handles(cx);
                let active = handles
                    .iter()
                    .find(|handle| handle.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false))
                    .copied();
                let front = active.or_else(|| handles.first().copied());
                for handle in handles {
                    let shows = alone && Some(handle) == front;
                    handle.update(cx, |view, _, cx| view.command_hold_changed(shows, cx)).ok();
                }
            });
        }
    })
    .detach();
}

impl BrowserWindow {
    /// The window's own modifiers, where no native monitor reports them (Windows, Linux).
    pub(super) fn command_hold_modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cfg!(target_os = "macos") {
            return;
        }
        let modifiers = event.modifiers;
        let alone =
            modifiers.control && !modifiers.shift && !modifiers.alt && !modifiers.platform && !modifiers.function;
        self.command_hold_changed(alone, cx);
    }

    pub(super) fn command_hold_changed(&mut self, alone: bool, cx: &mut Context<Self>) {
        if !alone {
            self.command_hold = None;
            if self.favorite_numbers {
                self.favorite_numbers = false;
                cx.notify();
            }
            return;
        }
        if self.command_hold.is_some() || self.favorite_numbers {
            return;
        }
        self.command_hold = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update(cx, |this, cx| {
                this.favorite_numbers = true;
                cx.notify();
            })
            .ok();
            // A page with the keyboard keeps the key's release: the system says when Control is up (Windows, Linux).
            while openarc_native::control_down().is_some() {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if openarc_native::control_down() == Some(true) {
                    continue;
                }
                this.update(cx, |this, cx| {
                    this.favorite_numbers = false;
                    this.command_hold = None;
                    cx.notify();
                })
                .ok();
                break;
            }
        }));
    }
}
