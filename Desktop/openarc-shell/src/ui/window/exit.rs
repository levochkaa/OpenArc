//! Exit (Settings ▸ Shortcuts, Escape by default) leaves the window's top layer. A permission prompt takes
//! Escape immediately. Otherwise a website takes the first Escape and a second within half a second runs
//! Exit. The window's own text fields keep theirs. Elsewhere Exit runs at once (`core_escape_runs_exit`).

use std::cell::Cell;

use gpui::{Context, KeyDownEvent, Window};
use openarc_core::shortcuts::{CoreEscapeTarget, escape_runs_exit};

use super::BrowserWindow;
#[cfg(target_os = "macos")]
use crate::clock::Instant;

/// Exit, as an action a shortcut other than plain Escape is bound to.
#[derive(Clone, Debug, Default, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct Exit;

/// What the page's Escape watch reads between frames: whether there is a layer to leave, and the last plain Escape.
#[derive(Default)]
pub(super) struct ExitWatch {
    can_exit: Cell<bool>,
    #[cfg(target_os = "macos")]
    permission: Cell<Option<(crate::engine::PageId, u64)>>,
    #[cfg(target_os = "macos")]
    last_escape: Cell<Option<Instant>>,
}

/// Whether plain Escape is Exit's shortcut: it is unless Settings gave Exit another one.
fn escape_is_exit() -> bool {
    crate::ui::settings::shortcuts::overridden()
        .into_iter()
        .find(|(command, ..)| command == "exit")
        .is_none_or(|(_, _, shortcut)| shortcut.key_equivalent == "\u{1b}" && shortcut.modifiers == 0)
}

impl BrowserWindow {
    /// Whether Exit has a layer to leave.
    fn can_exit(&self) -> bool {
        self.portrait.is_some()
            || self.shows_bookmark_panel()
            || self.command_bar.is_some()
            || self.space_draft.is_some()
            || self.permissions.open.is_some()
            || self.find_bar.is_some()
            || self.is_page_fullscreen()
            || self.library.section.is_some()
            || self.vacant_split.is_some()
            || self.expanded_split_pane.is_some() && self.expanded_split_pane == self.shown_tab_id()
    }

    fn shown_tab_id(&self) -> Option<String> {
        self.session.shown_tab().map(|tab| tab.id().to_owned())
    }

    /// Exit: leaves the top layer; false when none shows.
    pub(super) fn perform_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.portrait.is_some() {
            self.dismiss_portrait(window, cx);
        } else if self.cancel_card_drag(cx) {
            // A Space card dragged in the Library goes back to its place; the Library stays.
        } else if self.close_last_bookmark_panel(cx) {
            // One folder panel at a time, the innermost first.
        } else if self.command_bar.is_some() {
            self.dismiss_command_bar(window, cx);
        } else if self.space_draft.is_some() {
            self.cancel_creating_space(window, cx);
        } else if let Some((page, prompt)) = self.permissions.showing(cx) {
            self.permissions.dismiss(page, prompt);
            self.sync_permission_prompt(window, cx);
        } else if self.find_bar.is_some() {
            self.dismiss_find_bar(cx);
            self.focus_page(window, cx);
        } else if let Some(page) = self.fullscreen_page() {
            self.engine.exit_fullscreen(page);
        } else if self.library.section.is_some() {
            self.close_library(cx);
        } else if self.vacant_split.is_some() {
            self.vacant_split = None;
        } else if self.can_exit() {
            self.expanded_split_pane = None;
            self.show_current_tab(window, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn exit(&mut self, _: &Exit, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_exit(window, cx);
    }

    /// Plain Escape that reached the window's root, no element before it having taken it: the window's own, so Exit
    /// runs at once when it is Exit's shortcut.
    pub(super) fn exit_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key != "escape" || keystroke.modifiers.modified() || event.is_held || !escape_is_exit() {
            return;
        }
        if escape_runs_exit(CoreEscapeTarget::Browser, None) && self.perform_exit(window, cx) {
            cx.stop_propagation();
        }
    }

    /// Keeps the page's Escape watch up to date, and on the Mac starts it once: Escape in a page goes there before
    /// the page sees it, and a second one within half a second runs Exit when there is a layer to leave.
    pub(super) fn watch_exit_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let watch = self.exit_watch.clone().unwrap_or_default();
        watch.can_exit.set(self.can_exit());
        #[cfg(target_os = "macos")]
        watch.permission.set(self.permissions.showing(cx));
        if self.exit_watch.is_some() {
            return;
        }
        self.exit_watch = Some(watch.clone());
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            let (sender, receiver) = async_channel::unbounded();
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::watch_page_escape(view, openarc_native::EscapeScope::Page, move |same_page| {
                    if !escape_is_exit() || !watch.can_exit.get() {
                        watch.last_escape.set(None);
                        return false;
                    }
                    if let Some(request) = watch.permission.get() {
                        watch.last_escape.set(None);
                        return sender.try_send(Some(request)).is_ok();
                    }
                    let now = Instant::now();
                    let since = watch.last_escape.replace(Some(now)).map(|last| (now - last).as_secs_f64());
                    if !same_page || !escape_runs_exit(CoreEscapeTarget::Page, since) {
                        return false;
                    }
                    watch.last_escape.set(None);
                    sender.try_send(None).is_ok()
                })
            };
            cx.spawn_in(window, async move |this, cx| {
                while let Ok(request) = receiver.recv().await {
                    // Never dismiss the next request with an Escape queued for its predecessor.
                    if this
                        .update_in(cx, |this, window, cx| {
                            if this.permissions.showing(cx) == request {
                                this.perform_exit(window, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, cx);
    }
}
