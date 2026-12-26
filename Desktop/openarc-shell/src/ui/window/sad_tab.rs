//! The crash page, as the AppKit interface's `BrowserSadTabView` shows it over a tab whose renderer crashed or was
//! killed: a triangle, "Tab crashed. Maybe reload the page?" with "reload" as a link, and Chromium's termination
//! status below as the error code. As in Chrome, a tab whose renderer went away while it was not on screen loads
//! again when it is shown, and a split pane beside it shows the crash page instead (`BrowserChromeModel+CrashedTabs`).
//! When the Mac app was replaced on disk while it runs, the page says that an update is ready instead, as AppKit's.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, Focusable as _, HighlightStyle, InteractiveText, SharedString, StyledText, UnderlineStyle,
    div, prelude::*, px, svg,
};

use super::BrowserWindow;
use crate::{
    engine::{PageCommand, PageId},
    ui::{
        symbols::{Weight, symbol},
        theme::Theme,
    },
};

/// The message's widest, inside 24 pt on each side.
const MAX_WIDTH: f32 = 360.;

#[derive(Default)]
pub(super) struct Crashes {
    /// Tabs on screen whose renderer went away, with Chromium's termination status (0 for one revealed later).
    codes: HashMap<String, i32>,
    /// Tabs whose renderer went away while they were not on screen.
    reload_when_shown: HashSet<String>,
}

impl Crashes {
    /// A tab that loads again, or closed, has no crash page; whether it showed one.
    pub(super) fn forget(&mut self, tab: &str) -> bool {
        self.reload_when_shown.remove(tab);
        self.codes.remove(tab).is_some()
    }

    pub(super) fn code(&self, tab: &str) -> Option<i32> {
        self.codes.get(tab).copied()
    }

    #[cfg(target_os = "linux")]
    pub(super) fn is_crashed(&self, tab: &str) -> bool {
        self.codes.contains_key(tab) || self.reload_when_shown.contains(tab)
    }
}

/// The link's color, as the system draws links.
fn link_color(dark: bool) -> gpui::Hsla {
    if dark { gpui::rgb(0x419cff).into() } else { gpui::rgb(0x0068da).into() }
}

impl BrowserWindow {
    /// The selected tab and the panes shown beside it.
    fn visible_tabs(&self) -> Vec<String> {
        self.session.shown_tab().map(|tab| self.session.shown_split_panes(tab.id())).unwrap_or_default()
    }

    /// The engine says a page's renderer went away. The window takes the keyboard from a page shown, whose view
    /// would swallow its keys with no renderer to hand them to.
    pub(super) fn page_gone(&mut self, page: PageId, status: i32, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs_by_page.get(&page).cloned() else { return };
        self.tab_media.forget(&tab);
        self.audible.remove(&tab);
        if self.visible_tabs().contains(&tab) {
            self.crashes.codes.insert(tab.clone(), status);
            if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) {
                window.focus(&self.focus_handle, cx);
            }
        } else {
            self.crashes.reload_when_shown.insert(tab);
        }
        cx.notify();
    }

    /// Each frame: a crashed page's view that has the keyboard gives it to the window. The crash page stands in the
    /// view's place, so the view is not in the frame and the window's shortcuts and menu actions would find no
    /// element to start from; the platform hands the view the keyboard again as its window becomes key, as when a
    /// small window over it closes.
    pub(super) fn keep_keyboard_from_crashed_pages(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.crashes.codes.is_empty() {
            return;
        }
        let focused = self.visible_tabs().into_iter().any(|tab| {
            self.crashes.codes.contains_key(&tab)
                && self.pages.get(&tab).is_some_and(|live| live.surface.focus_handle(cx).is_focused(window))
        });
        if focused {
            cx.defer_in(window, |this, window, cx| window.focus(&this.focus_handle, cx));
        }
    }

    /// A tab that crashed out of sight loads again as it is selected; a pane shown beside it shows the crash page.
    pub(super) fn reveal_crashed_tabs(&mut self, cx: &mut Context<Self>) {
        if self.crashes.reload_when_shown.is_empty() {
            return;
        }
        let selected = self.session.shown_tab().map(|tab| tab.id().to_owned());
        for tab in self.visible_tabs() {
            if !self.crashes.reload_when_shown.remove(&tab) {
                continue;
            }
            if Some(&tab) == selected.as_ref() {
                if let Some(live) = self.pages.get(&tab) {
                    self.engine.command(live.page, PageCommand::Reload);
                }
            } else {
                self.crashes.codes.insert(tab, 0);
            }
        }
        cx.notify();
    }

    /// The crash page's reload: the tab takes the focus and loads again.
    fn reload_crashed_tab(&mut self, tab: &str, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.crashes.codes.remove(tab).is_none() {
            return;
        }
        if self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
            self.select_tab(tab, window, cx);
        }
        if let Some(live) = self.pages.get(tab) {
            self.engine.command(live.page, PageCommand::Reload);
        }
        cx.notify();
    }

    /// The crash page in place of `tab`'s page, if its renderer went away.
    pub(super) fn sad_tab_element(&self, tab: &str, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Page creation is synchronous. A visible tab without a page after
        // load_page needs another attempt, even if no renderer ever existed.
        // Split placeholders, the built-in editors and a tab whose page another window took intentionally have none.
        let missing = !self.pages.contains_key(tab)
            && self.session.tab(tab).is_some()
            && !self.shows_editor(tab)
            && !self.moved_pages.contains_key(tab);
        let code = if missing { 0 } else { self.crashes.code(tab)? };
        let icon = symbol("exclamationmark.triangle", 28., Weight::Regular);
        // The Mac app replaced on disk under this process: no page process starts until the relaunch the update
        // toast offers, so the page says an update is ready in place of the crash and its code.
        let replaced = openarc_native::updates::bundle_replaced();
        // The message with its reload link in the place the translation gives it.
        let (template, link) = if replaced {
            let (title, detail) = (
                crate::ui::settings::t("browser.updates.ready.title"),
                crate::ui::settings::t("browser.updates.ready_detail"),
            );
            (format!("{title}\n{detail}"), String::new())
        } else if missing {
            use crate::ui::settings::t;
            let title = t("browser.tab.creation_failed.title");
            let message = t("browser.tab.creation_failed.message");
            (format!("{title}\n{message} %@"), t("browser.tab.creation_failed.retry"))
        } else {
            (crate::ui::settings::t("browser.sad_tab.message"), crate::ui::settings::t("browser.sad_tab.reload"))
        };
        let link_range = template.find("%@").filter(|_| !replaced).map(|start| start..start + link.len());
        let color = link_color(theme.dark);
        let highlight = HighlightStyle {
            color: Some(color),
            underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }),
            ..HighlightStyle::default()
        };
        let text = StyledText::new(template.replacen("%@", &link, 1))
            .with_highlights(link_range.clone().map(|range| (range, highlight)));
        let this = cx.entity().downgrade();
        let reload_tab = tab.to_owned();
        let message = InteractiveText::new(SharedString::from(format!("browser.sad-tab.message.{tab}")), text)
            .on_click(link_range.into_iter().collect(), move |_, window, cx| {
                this.update(cx, |this, cx| {
                    if missing {
                        if this.session.shown_tab().is_some_and(|shown| shown.id() == reload_tab) {
                            this.show_current_tab(window, cx);
                        } else if this.session.tab(&reload_tab).is_some() {
                            this.select_tab(&reload_tab, window, cx);
                        }
                    } else {
                        this.reload_crashed_tab(&reload_tab, window, cx);
                    }
                })
                .ok();
            });
        Some(
            div()
                .id(SharedString::from(format!("browser.sad-tab.{tab}")))
                .accessibility_id("browser.sad-tab")
                .size_full()
                // Its corners are the page frame's, so what lies behind them shows, the blurred background too.
                .rounded(crate::ui::theme::CONTENT_RADIUS)
                .bg(theme.content_background)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(24.))
                .child(div().size(px(32.)).flex().items_center().justify_center().child(
                    svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.secondary_text),
                ))
                .child(
                    div()
                        .mt(px(12.))
                        .w_full()
                        .max_w(px(MAX_WIDTH))
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .text_center()
                        .text_color(theme.primary_text)
                        .child(message),
                )
                .when(code != 0 && !replaced, |page| {
                    page.child(
                        div()
                            .mt(px(6.))
                            .h(px(16.))
                            .text_size(px(11.))
                            .text_color(theme.secondary_text)
                            .child(crate::ui::settings::tf("browser.sad_tab.error_code", &[&code.to_string()])),
                    )
                })
                .into_any_element(),
        )
    }
}
