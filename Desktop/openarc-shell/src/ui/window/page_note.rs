//! One transient note in the top trailing corner. New actions replace the previous note.
//! Undo belongs to the specific edit that created the note.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{AnyElement, Context, Pixels, Rgba, SharedString, Task, Window, div, prelude::*, px, svg};

use super::BrowserWindow;
use crate::ui::{
    settings::strings::t,
    symbols::{Weight, display_symbol},
};

const NOTE_HOLD: Duration = Duration::from_secs(4);
const COPIED_HOLD: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(200);
/// All notes use the same corner, including those with a shortcut or a picture.
const NOTE_HEIGHT: f32 = 41.;
const NOTE_INSET: Pixels = px(8.);
const COPIED_HEIGHT: f32 = 42.;
/// An action's note is as tall as Copy URL's.
const ACTION_HOLD: Duration = Duration::from_secs(5);
const ACTION_HEIGHT: f32 = 46.;

/// How long one of the window's shortcuts may stay with a page before the page counts as having kept it.
const SHORTCUT_WAIT: Duration = Duration::from_millis(600);
/// Text starts this far in; the label's own inset of 2 pt each side comes on top, as AppKit measures it 4 pt wider.
const LEADING: f32 = 12.;

/// What the note says.
#[derive(Clone)]
pub(super) enum PageNoteKind {
    Text(String),
    Zoom(i64),
    /// A capture copied to the clipboard, its PNG for Save and Share.
    Copied(Arc<Vec<u8>>),
    /// What just happened and the button that follows it up.
    Action {
        text: String,
        button: String,
        action: NoteAction,
    },
}

/// What an action note's button does.
#[derive(Clone)]
pub(super) enum NoteAction {
    /// Undo: the archived tab comes back, as Restore Last Closed Tab brings it.
    UndoArchive(u64),
    ShareUrl(String),
    #[cfg(any(target_os = "macos", windows))]
    ShareLinks(String),
    SyncSettings,
    LinkSettings,
    SiteSearch(String),
    Quote(String, String),
    #[cfg(target_os = "macos")]
    BatterySettings,
    OpenSharedLink(std::rc::Rc<super::share::PublishedLink>),
    ExportError(String),
    ShowSidebar,
    ViewFolder(String),
    /// Go to Space: shows the Space the tab moved to, with the tab.
    GoToSpace {
        space: String,
        tab: String,
    },
    /// Edit Shortcut: Settings ▸ Shortcuts.
    EditShortcuts,
}

#[derive(Default)]
pub(super) struct PageNoteState {
    note: Option<(PageNoteKind, Instant)>,
    timer: Option<Task<()>>,
    /// Sites and keys whose kept shortcut this window already noted.
    noted_shortcuts: std::collections::HashSet<String>,
    /// One of the window's shortcuts on its way through a page (macOS): the page, its key and when it went.
    pub(super) pending_shortcut: Option<(crate::engine::PageId, u16, Instant)>,
}

impl PageNoteKind {
    fn hold(&self) -> Duration {
        match self {
            Self::Text(_) => NOTE_HOLD,
            Self::Zoom(_) => crate::ui::zoom::ZoomNote::hold(),
            Self::Copied(_) => COPIED_HOLD,
            Self::Action { .. } => ACTION_HOLD,
        }
    }

    /// How opaque it is `elapsed` after it showed; `None` once it has gone. A copied picture's note goes at once.
    fn opacity(&self, elapsed: Duration) -> Option<f32> {
        let hold = self.hold();
        match self {
            _ if elapsed < hold => Some(1.),
            Self::Text(_) | Self::Zoom(_) | Self::Action { .. } if elapsed < hold + FADE => {
                Some(1. - (elapsed - hold).as_secs_f32() / FADE.as_secs_f32())
            }
            _ => None,
        }
    }
}

/// The address bar can sit behind a note. Keep the developer controls clear.
fn note_corner(edge: Pixels, developer_bottom: Option<Pixels>, trailing: Pixels) -> (Pixels, Pixels) {
    (developer_bottom.unwrap_or(edge) + NOTE_INSET, trailing + NOTE_INSET)
}

impl BrowserWindow {
    /// The capture overlay lives in a separate window but uses the owning window's colors.
    pub(super) fn page_note_colors(&self, dark: bool) -> (Rgba, Rgba) {
        let fill = if dark {
            Rgba { r: 0.26, g: 0.26, b: 0.26, a: 0.97 }
        } else {
            self.shown_space_theme()
                .and_then(|theme| theme.colors.first().cloned())
                .map(|key| {
                    let pale = openarc_core::space_theme::palette(key).tinted_light;
                    Rgba { r: pale.red as f32, g: pale.green as f32, b: pale.blue as f32, a: 1. }
                })
                .unwrap_or(Rgba { r: 0.93, g: 0.93, b: 0.93, a: 1. })
        };
        let ink: Rgba = if dark { gpui::white() } else { gpui::black() }.into();
        (fill, ink)
    }

    pub(super) fn note_site_search(&mut self, cx: &mut Context<Self>) {
        use crate::ui::settings::{prefs, site_searches, strings::tf};
        use openarc_core::site_search;
        if self.is_incognito() || self.page_note_text().is_some() || prefs::flag("browser.tips.siteSearch", false) {
            return;
        }
        let Some(tab) = self.session.shown_tab() else { return };
        let url = tab.url();
        if let Some(site) = site_searches().into_iter().find(|site| {
            site_search::is_usable(&site.keyword, &site.url_template)
                && site_search::results_prefix(&site.url_template)
                    .is_some_and(|prefix| url.starts_with(&prefix) && url != prefix)
        }) {
            prefs::set_flag("browser.tips.siteSearch", true);
            let name = site_search::display_name(&site.name, &site.keyword);
            self.show_action_note(
                tf("browser.toast.site_tip", &[&name]),
                t("browser.toast.site_learn"),
                NoteAction::SiteSearch(site.keyword),
                cx,
            );
        }
    }

    pub(super) fn note_toolbar_copy(&mut self, url: &str, cx: &mut Context<Self>) {
        use crate::ui::settings::{prefs, shortcuts, strings::tf};
        if self.is_incognito() || !openarc_core::share::is_web_address(url) {
            return;
        }
        if !prefs::flag("browser.tips.copyShortcut", false)
            && let Some(keys) = shortcuts::command_label("copyLink")
        {
            prefs::set_flag("browser.tips.copyShortcut", true);
            self.show_page_tool_note(tf("browser.toast.copy_tip", &[&keys]), cx);
            return;
        }
        if prefs::flag("browser.tips.quote", false) {
            return;
        }
        let Some(page) = self.shown_page_id() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        let (id, url) = (tab.id().to_owned(), url.to_owned());
        let Some((_, since)) = self.page_note.note.as_ref() else { return };
        let since = *since;
        let (tx, rx) = async_channel::bounded(1);
        self.engine.evaluate(
            page,
            "Boolean(window.getSelection()?.toString().trim())",
            Box::new(move |value| {
                tx.try_send(value).ok();
            }),
        );
        cx.spawn(async move |this, cx| {
            if rx.recv().await.ok().flatten().as_deref() != Some("true") {
                return;
            }
            this.update(cx, |view, cx| {
                if view.page_note.note.as_ref().is_some_and(|(_, start)| *start == since)
                    && view.session.shown_tab().is_some_and(|tab| tab.id() == id && tab.url() == url)
                    && !prefs::flag("browser.tips.quote", false)
                {
                    prefs::set_flag("browser.tips.quote", true);
                    view.show_action_note(
                        t("browser.toast.quote_tip"),
                        t("browser.menu.copy_link_as_quote"),
                        NoteAction::Quote(id, url),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows the note in place of the one showing.
    pub(super) fn show_page_note(&mut self, kind: PageNoteKind, cx: &mut Context<Self>) {
        let until = kind.hold() + FADE;
        self.page_note.note = Some((kind, Instant::now()));
        self.page_note.timer = Some(cx.spawn(async move |this, cx| {
            // Drawn again as it starts to fade and once it has gone.
            cx.background_executor().timer(until - FADE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
            cx.background_executor().timer(FADE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
        cx.notify();
    }

    /// A page tool's line of text.
    pub(super) fn show_page_tool_note(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.show_page_note(PageNoteKind::Text(text.into()), cx);
    }

    /// An action note: what just happened and the button that follows it up.
    pub(super) fn show_action_note(
        &mut self,
        text: impl Into<String>,
        button: impl Into<String>,
        action: NoteAction,
        cx: &mut Context<Self>,
    ) {
        self.show_page_note(PageNoteKind::Action { text: text.into(), button: button.into(), action }, cx);
    }

    pub(super) fn show_archive_note(&mut self, text: String, token: u64, cx: &mut Context<Self>) {
        if self.session.archive_undo_token() == Some(token) {
            self.show_action_note(text, t("browser.toast.undo"), NoteAction::UndoArchive(token), cx);
        }
    }

    /// Move to sent a tab to another Space: Go to Space shows it there.
    pub(super) fn note_moved_to_space(&mut self, tab: &str, space: &str, cx: &mut Context<Self>) {
        let Some(title) = self.session.spaces().iter().find(|candidate| candidate.id == space).map(|s| s.title.clone())
        else {
            return;
        };
        self.show_action_note(
            t("browser.toast.moved_to_space").replace("%@", &title),
            t("browser.toast.go_to_space"),
            NoteAction::GoToSpace { space: space.to_owned(), tab: tab.to_owned() },
            cx,
        );
    }

    pub(super) fn sidebar_shows_tab_changes(&self) -> bool {
        self.sidebar_visible && !self.is_page_fullscreen()
    }

    pub(super) fn note_restored_tab(&mut self, tab: String, cx: &mut Context<Self>) {
        let space = self.session.selected_space();
        self.show_action_note(
            crate::ui::settings::tf("browser.toast.restored_in_space", &[&space.title]),
            t("browser.toast.view_restored_tab"),
            NoteAction::GoToSpace { space: space.id.clone(), tab },
            cx,
        );
    }

    pub(super) fn note_opened_in_background(&mut self, tab: &str, cx: &mut Context<Self>) {
        if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) {
            return;
        }
        let Some(created) = self.session.tab(tab) else { return };
        if created.space_id() != self.session.selected_space().id {
            if let Some(space) = self.session.spaces().iter().find(|space| space.id == created.space_id()) {
                self.show_action_note(
                    crate::ui::settings::tf("browser.toast.new_tab_in", &[&space.title]),
                    t("browser.toast.show_tab"),
                    NoteAction::GoToSpace { space: space.id.clone(), tab: tab.to_owned() },
                    cx,
                );
            }
        } else if !self.sidebar_shows_tab_changes() {
            self.show_page_tool_note(t("browser.toast.opened_in_background"), cx);
        }
    }

    /// A key press reached a page before the window's menus, or came back from it (the Mac's Chrome engine, whose
    /// pages see the window's shortcuts the slot does not keep from them). One of the window's shortcuts that does not
    /// come back within 0.6 s is one the page kept for itself, as the Mac app's `pageKeyOffered` tells it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn page_key_offered(
        &mut self,
        page: crate::engine::PageId,
        key_code: u16,
        characters: &str,
        modifiers: u64,
        unhandled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if unhandled {
            if self.page_note.pending_shortcut.is_some_and(|(pending, code, _)| pending == page && code == key_code) {
                self.page_note.pending_shortcut = None;
            }
            return;
        }
        const SHIFT: u64 = 1 << 17;
        const CONTROL: u64 = 1 << 18;
        const OPTION: u64 = 1 << 19;
        const COMMAND: u64 = 1 << 20;
        if modifiers & (COMMAND | CONTROL) == 0 || characters.is_empty() || !characters.is_ascii() {
            return;
        }
        let keystroke = gpui::Keystroke {
            modifiers: gpui::Modifiers {
                control: modifiers & CONTROL != 0,
                alt: modifiers & OPTION != 0,
                shift: modifiers & SHIFT != 0,
                platform: modifiers & COMMAND != 0,
                function: false,
            },
            key: characters.to_owned(),
            key_char: None,
        };
        let context = window.context_stack();
        let ours =
            !cx.key_bindings().borrow().bindings_for_input(std::slice::from_ref(&keystroke), &context).0.is_empty();
        let Some(site) = self
            .tabs_by_page
            .get(&page)
            .and_then(|tab| self.session.tab(tab))
            .and_then(|tab| openarc_core::search::text::address(tab.url()))
            .and_then(|address| address.split('/').next().map(str::to_owned))
            .filter(|site| !site.is_empty())
        else {
            return;
        };
        if !ours {
            return;
        }
        let mut keys = String::new();
        for (flag, glyph) in [(CONTROL, "⌃"), (OPTION, "⌥"), (SHIFT, "⇧"), (COMMAND, "⌘")] {
            if modifiers & flag != 0 {
                keys.push_str(glyph);
            }
        }
        keys.push_str(&characters.to_uppercase());
        let started = Instant::now();
        self.page_note.pending_shortcut = Some((page, key_code, started));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHORTCUT_WAIT).await;
            this.update(cx, |this, cx| {
                if this.page_note.pending_shortcut == Some((page, key_code, started)) {
                    this.page_note.pending_shortcut = None;
                    this.note_shortcut_captured(&site, &keys, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The page kept one of the window's shortcuts for itself: once per site and keys, Edit Shortcut opens Settings ▸
    /// Shortcuts.
    pub(super) fn note_shortcut_captured(&mut self, site: &str, keys: &str, cx: &mut Context<Self>) {
        if !self.page_note.noted_shortcuts.insert(format!("{site} {keys}")) {
            return;
        }
        self.show_action_note(
            t("browser.toast.shortcut_captured").replace("%@", keys),
            t("browser.toast.edit_shortcut"),
            NoteAction::EditShortcuts,
            cx,
        );
    }

    /// The note's line while it shows, for the control file's `state`.
    pub(super) fn page_note_text(&self) -> Option<String> {
        let (kind, since) = self.page_note.note.as_ref()?;
        kind.opacity(since.elapsed())?;
        Some(match kind {
            PageNoteKind::Text(text) | PageNoteKind::Action { text, .. } => text.clone(),
            PageNoteKind::Zoom(percent) => format!("{percent}%"),
            PageNoteKind::Copied(_) => t("browser.capture.toast_copied"),
        })
    }

    /// Presses the button of the action note showing, as a click does; false without one.
    pub(super) fn press_page_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((kind, since)) = self.page_note.note.clone() else { return false };
        let PageNoteKind::Action { action, .. } = &kind else { return false };
        if kind.opacity(since.elapsed()).is_none() {
            return false;
        }
        self.run_note_action(action.clone(), window, cx);
        true
    }

    /// The button of an action note, pressed.
    fn run_note_action(&mut self, action: NoteAction, window: &mut Window, cx: &mut Context<Self>) {
        self.page_note.note = None;
        cx.notify();
        match action {
            NoteAction::UndoArchive(token) => {
                if self.session.archive_undo_token() == Some(token) {
                    self.undo_browser_step(false, window, cx);
                }
            }
            NoteAction::OpenSharedLink(link) => self.open_published_link(&link, window, cx),
            NoteAction::ExportError(message) => {
                #[cfg(not(target_os = "macos"))]
                window
                    .spawn(cx, async move |cx| {
                        crate::ui::dialogs::alert(cx, &t("browser.notes.transfer_failed"), &message, &[]).await;
                    })
                    .detach();
                #[cfg(target_os = "macos")]
                if let Some(view) = crate::platform::native_view(window) {
                    // SAFETY: the front window still owns this view.
                    unsafe {
                        openarc_native::commands::alert_sheet(view, &t("browser.notes.transfer_failed"), &message)
                    };
                }
            }
            NoteAction::ShowSidebar => {
                if !self.sidebar_visible {
                    self.toggle_sidebar(&super::ToggleSidebar, window, cx);
                }
            }
            NoteAction::ViewFolder(id) => self.view_restored_folder(&id, window, cx),
            #[cfg(target_os = "macos")]
            NoteAction::BatterySettings => crate::ui::settings::open(Some(crate::ui::settings::Pane::General), cx),
            NoteAction::LinkSettings => crate::ui::settings::open(Some(crate::ui::settings::Pane::Links), cx),
            NoteAction::SiteSearch(keyword) => {
                self.show_page_tool_note(crate::ui::settings::strings::tf("browser.toast.site_how", &[&keyword]), cx);
            }
            NoteAction::Quote(id, url) => {
                if self.session.shown_tab().is_some_and(|tab| tab.id() == id && tab.url() == url) {
                    window.dispatch_action(Box::new(super::menu_commands::CopyUrlAsQuote), cx);
                }
            }
            NoteAction::SyncSettings => crate::ui::settings::open(Some(crate::ui::settings::Pane::Accounts), cx),
            #[cfg(any(target_os = "macos", windows))]
            NoteAction::ShareLinks(text) => {
                let at = window.mouse_position();
                let rect = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)), 1., 1.);
                crate::platform::share_text(window, rect, &text);
            }
            NoteAction::ShareUrl(url) => crate::platform::share(window, gpui::Bounds::default(), &url),
            NoteAction::GoToSpace { space, tab } => {
                if self.session.tab(&tab).is_some_and(|target| target.space_id() == space) {
                    self.close_library(cx);
                    self.select_space(&space, window, cx);
                    self.select_tab(&tab, window, cx);
                }
            }
            NoteAction::EditShortcuts => crate::ui::settings::open(Some(crate::ui::settings::Pane::Shortcuts), cx),
        }
    }

    pub(super) fn render_page_note(
        &mut self,
        content_left: Pixels,
        content_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (kind, since) = self.page_note.note.clone()?;
        let Some(opacity) = kind.opacity(since.elapsed()) else {
            self.page_note.note = None;
            return None;
        };
        let progress =
            if crate::ui::motion::reduce_motion() { 1. } else { crate::ui::motion::entry_progress(since.elapsed()) };
        let scale = 0.78 + progress * 0.22;
        let opacity = opacity * (progress * 1.5).min(1.);
        if opacity < 1. || progress < 1. {
            window.request_animation_frame();
        }
        let dark = super::Theme::for_browser_window(window, self.is_incognito()).dark;
        let (fill, ink) = self.page_note_colors(dark);
        let button_fill = Rgba { r: 1., g: 1., b: 1., a: if dark { 0.1 } else { 0.5 } };
        let label = |text: SharedString| {
            div()
                .px(px(2.))
                .min_w(px(0.))
                .truncate()
                .text_size(px(14. * scale))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(ink)
                .whitespace_nowrap()
                .child(text)
        };
        let (top, right) = note_corner(
            self.content_edge(),
            self.bars.developer.then(|| self.page_top()),
            window.viewport_size().width - content_left - content_width,
        );
        let corner = div()
            .id("browser.page-note.corner")
            .role(gpui::Role::Status)
            .accessibility_id("browser.page-note")
            .aria_label(self.page_note_text().unwrap_or_default())
            .absolute()
            .top(top)
            .right(right);
        let share_icon = || {
            let icon = display_symbol("square.and.arrow.up", 13., Weight::Semibold, window.scale_factor());
            svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(ink)
        };
        let card = match kind {
            PageNoteKind::Zoom(percent) => {
                use crate::ui::zoom;
                return Some(
                    corner
                        .child(
                            zoom::ZoomNote { percent, since }
                                .render(fill, ink)?
                                .relative()
                                // Rounded as the card: a square hole would show the page's frame in its corners.
                                .child(crate::platform::over_pages::marker_rounded(zoom::NOTE_RADIUS)),
                        )
                        .into_any_element(),
                );
            }
            PageNoteKind::Text(text) => div()
                .id("browser.page-note")
                .h(px(NOTE_HEIGHT * scale))
                .px(px(LEADING))
                .flex()
                .items_center()
                .child(label(text.into())),
            PageNoteKind::Action { text, button, action } => {
                let undo = matches!(action, NoteAction::UndoArchive(_));
                let share = match action {
                    NoteAction::ShareUrl(_) => true,
                    #[cfg(any(target_os = "macos", windows))]
                    NoteAction::ShareLinks(_) => true,
                    _ => false,
                };
                let caption = if undo { t("browser.toast.undo_leading").replace("%@", &text) } else { text };
                let button_text = if undo {
                    if cfg!(target_os = "macos") { "⌘Z" } else { "Ctrl+Z" }.to_owned()
                } else {
                    button.clone()
                };
                div()
                    .id("browser.page-note")
                    .h(px((if undo { 47. } else { ACTION_HEIGHT }) * scale))
                    .pl(px(10. * scale))
                    .pr(px(if share { 12. } else { 10. } * scale))
                    .flex()
                    .items_center()
                    .child(label(caption.into()))
                    .child(
                        div()
                            .id("browser.page-note.action")
                            .ml(px(if undo {
                                4.
                            } else if share {
                                6.
                            } else {
                                10.
                            }))
                            .flex_none()
                            .when_else(
                                share,
                                |button| button.w(px(32.)).h(px(28. * scale)).child(share_icon()),
                                |button| {
                                    button
                                        .h(px(27. * scale))
                                        .min_w(px(if undo { 37. } else { 48. }))
                                        .px(px(if undo { 8. } else { 10. }))
                                        .child(button_text)
                                },
                            )
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(Rgba { a: if undo { 0. } else { 0.12 }, ..ink })
                            .bg(button_fill)
                            .cursor_pointer()
                            .text_size(px(13. * scale))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .whitespace_nowrap()
                            .role(gpui::Role::Button)
                            .accessibility_id("browser.page-note.action")
                            .aria_label(button)
                            .on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.run_note_action(action.clone(), window, cx)
                                }),
                            ),
                    )
                    .when(undo, |card| {
                        card.child(label(t("browser.toast.undo_trailing").into()).ml(px(4.)).flex_none())
                    })
            }
            PageNoteKind::Copied(png) => {
                let button = |id: &'static str, label: String| {
                    div()
                        .id(id)
                        .role(gpui::Role::Button)
                        .accessibility_id(id)
                        .aria_label(label)
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(Rgba { a: 0.12, ..ink })
                        .bg(button_fill)
                        .cursor_pointer()
                };
                let save_png = png.clone();
                div()
                    .id("browser.page-note")
                    .h(px(COPIED_HEIGHT))
                    .pl(px(LEADING))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .child(label(t("browser.capture.toast_copied").into()))
                    .child(
                        button("browser.page-note.save", t("browser.capture.toast_save"))
                            .ml(px(10.))
                            .w(px(48.))
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .child(t("browser.capture.toast_save"))
                            .on_click(cx.listener(move |this, _, window, cx| this.save_copied(&save_png, window, cx))),
                    )
                    .when(crate::platform::SHARES, |note| {
                        note.child(
                            button("browser.page-note.share", t("browser.tab.share_action"))
                                .ml(px(6.))
                                .w(px(32.))
                                .child(share_icon())
                                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                    this.share_copied(&png, event.position(), window, cx)
                                })),
                        )
                    })
            }
        };
        Some(
            corner
                .opacity(opacity)
                .occlude()
                .child(
                    card.max_w((window.viewport_size().width - right - NOTE_INSET).max(px(0.)))
                        .rounded(px(12.))
                        .shadow_lg()
                        .bg(fill)
                        .relative()
                        .child(crate::platform::over_pages::marker_rounded(px(12.))),
                )
                .into_any_element(),
        )
    }

    /// Save: the copied picture to a file the person names.
    fn save_copied(&mut self, png: &Arc<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        let directory = crate::ui::downloads::folder().0;
        let name = format!("{}.png", t("browser.capture.file_name"));
        let panel = crate::ui::dialogs::FilePanel { types: &["public.png"], title: "", message: "" };
        let chosen = crate::ui::dialogs::save_path(window, cx, &name, &panel, &directory);
        let png = png.clone();
        cx.spawn(async move |this, cx| {
            if let Some(path) = chosen.await
                && std::fs::write(&path, png.as_slice()).is_err()
            {
                this.update(cx, |view, cx| view.show_page_tool_note(t("browser.toast.capture_save_failed"), cx)).ok();
            }
        })
        .detach();
    }

    /// Share: the system's share picker with the picture as a file.
    fn share_copied(
        &mut self,
        png: &Arc<Vec<u8>>,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = std::env::temp_dir().join(format!("{}.png", t("browser.capture.file_name")));
        if std::fs::write(&path, png.as_slice()).is_err() {
            self.show_page_tool_note(t("browser.toast.capture_save_failed"), cx);
            return;
        }
        let url = crate::ui::file_viewer::file_url(&path);
        crate::platform::share(window, gpui::Bounds::new(position, gpui::size(px(1.), px(1.))), &url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_position_depends_on_the_developer_bar_and_content_edges() {
        let edge = crate::ui::theme::CONTENT_EDGE_INSET;
        assert_eq!(note_corner(edge, None, edge), (px(18.), px(18.)));
        let developer = edge + px(super::super::developer_toolbar::HEIGHT);
        assert_eq!(note_corner(edge, Some(developer), edge), (px(58.), px(18.)));
        assert_eq!(note_corner(edge, None, px(240.)), (px(18.), px(248.)));
        assert_eq!(note_corner(px(0.), None, px(0.)), (px(8.), px(8.)));
    }

    #[test]
    fn notes_expand_once_and_stop_at_full_size() {
        use crate::ui::motion::entry_progress;
        let duration = Duration::from_millis(280);
        assert_eq!(entry_progress(Duration::ZERO), 0.);
        assert!((0.5..1.).contains(&entry_progress(duration / 2)));
        assert_eq!(entry_progress(duration), 1.);
        assert_eq!(entry_progress(NOTE_HOLD), 1.);
    }

    #[test]
    fn a_note_holds_then_fades_and_a_copied_picture_goes_at_once() {
        let note = PageNoteKind::Text("Hi".into());
        assert_eq!(note.opacity(Duration::from_secs(1)), Some(1.));
        assert!((note.opacity(Duration::from_millis(4100)).unwrap() - 0.5).abs() < 0.01);
        assert_eq!(note.opacity(Duration::from_millis(4300)), None);
        let copied = PageNoteKind::Copied(Arc::new(Vec::new()));
        assert_eq!(copied.opacity(Duration::from_millis(4900)), Some(1.));
        assert_eq!(copied.opacity(Duration::from_millis(5050)), None);
    }
}
