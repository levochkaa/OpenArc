//! What agents reach of a browser window (`crate::agent`): its tabs and pages, its Spaces, and the pill at the top
//! of the page that names the agent acting in it, with Stop, as the AppKit interface's `BrowserAgentPresenceView`.

// Only macOS serves agents yet; elsewhere what serves them is unused.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, point, prelude::FluentBuilder as _, px, rgba,
};

use super::BrowserWindow;
use crate::{engine::PageId, session::TabId, ui::theme};

/// A tab as an agent lists it.
#[derive(Clone, Debug)]
pub(crate) struct AgentTab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub selected: bool,
    pub page: Option<PageId>,
    pub pinned: bool,
    pub loading: bool,
}

/// A Space as an agent lists it.
pub(crate) struct AgentSpace {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub selected: bool,
}

/// A note as an agent reads it.
pub(crate) struct AgentNote {
    pub id: String,
    pub title: String,
    /// Seconds since 1970.
    pub created: f64,
    pub updated: f64,
    pub markdown: String,
    /// The line around the query's first match, or the note's first words.
    pub snippet: String,
}

impl AgentNote {
    fn of(note: &crate::notes::Note, snippet: String) -> Self {
        Self {
            id: note.id.clone(),
            title: note.display_title(),
            created: note.created_at,
            updated: note.updated_at,
            markdown: note.markdown.clone(),
            snippet,
        }
    }
}

/// The pill's height, its distance below the page's top, and its padding.
const PRESENCE_HEIGHT: Pixels = px(30.);
const PRESENCE_TOP: Pixels = px(10.);
const PRESENCE_INSET: Pixels = px(10.);
const PRESENCE_SPACING: Pixels = px(8.);
const PRESENCE_STOP_PADDING: Pixels = px(10.);

impl BrowserWindow {
    pub(crate) fn agent_tabs(&self) -> Vec<AgentTab> {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        self.session
            .tabs()
            .iter()
            .map(|tab| AgentTab {
                id: tab.id().to_owned(),
                title: tab.display_title(),
                url: tab.url().to_owned(),
                selected: shown.as_deref() == Some(tab.id()),
                page: self.pages.get(tab.id()).map(|live| live.page),
                pinned: tab.is_pinned() || tab.is_favorite(),
                loading: tab.loading,
            })
            .collect()
    }

    pub(crate) fn agent_spaces(&self) -> Vec<AgentSpace> {
        let selected = self.session.selected_space().id.clone();
        self.session
            .spaces()
            .iter()
            .map(|space| AgentSpace {
                id: space.id.clone(),
                title: space.title.clone(),
                icon: space.system_image_name.clone(),
                selected: space.id == selected,
            })
            .collect()
    }

    /// Opens `url` in a new tab: behind the page the person looks at, its page loading hidden, or shown.
    pub(crate) fn agent_open(
        &mut self,
        url: &str,
        background: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let tab = if background { self.session.open_background_tab(url) } else { self.session.open_tab(url) };
        if background {
            self.load_page(&tab, true, window, cx);
        } else if self.session.tab(&tab).is_some() {
            self.dismiss_startup_bar(window, cx);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
        tab
    }

    /// Starts the tab's page where it has none, as a pinned tab not shown yet; hidden unless it is the one shown.
    pub(crate) fn agent_load(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.session.shown_tab().is_some_and(|shown| shown.id() == tab);
        self.load_page(tab, !shown, window, cx);
    }

    pub(crate) fn agent_select(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_startup_bar(window, cx);
        self.select_tab(tab, window, cx);
    }

    /// A foreground open or selection replaces the empty launch prompt. Background
    /// work, an explicit New Tab and text being composed must leave the field alone.
    pub(super) fn dismiss_startup_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_bar.as_ref().is_some_and(|open| open.startup && open.bar.read(cx).field(cx).is_empty()) {
            self.dismiss_command_bar(window, cx);
        }
    }

    pub(crate) fn agent_tab_visible(&self, tab: &str) -> bool {
        self.session
            .shown_tab()
            .is_some_and(|shown| self.session.shown_split_panes(shown.id()).iter().any(|id| id == tab))
    }

    pub(crate) fn agent_close(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_id(tab, window, cx);
    }

    pub(crate) fn agent_navigate(&mut self, tab: &str, url: &str, cx: &mut Context<Self>) {
        self.session.set_url(tab, url);
        if let Some(live) = self.pages.get(tab) {
            self.engine.load(live.page, url);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub(crate) fn agent_mute(&mut self, tab: &str, muted: bool, cx: &mut Context<Self>) {
        self.set_tab_muted(tab, muted, cx);
    }

    /// A new Space, selected, with an optional icon and theme.
    pub(crate) fn agent_new_space(
        &mut self,
        title: &str,
        icon: Option<&str>,
        theme: Option<&openarc_core::space_theme::CoreSpaceTheme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let previous = self.session.selected_space().id.clone();
        let id = self.session.create_space(title, icon, theme)?;
        self.space_selected(previous, window, cx);
        cx.notify();
        Some(id)
    }

    pub(crate) fn agent_update_space(
        &mut self,
        id: &str,
        title: Option<&str>,
        icon: Option<&str>,
        theme: Option<&openarc_core::space_theme::CoreSpaceTheme>,
        cx: &mut Context<Self>,
    ) {
        if let Some(title) = title {
            self.session.set_space_title(id, title);
        }
        if let Some(icon) = icon {
            self.session.set_space_icon(id, icon);
        }
        if let Some(theme) = theme {
            self.session.set_space_theme(id, theme);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub(crate) fn agent_select_space(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.select_space(id, window, cx);
    }

    /// Opens `url` in a new tab beside the tab shown, in a Split View with it, and shows them; false without a tab
    /// shown (`openURLInSplitView`).
    pub(crate) fn agent_split(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(anchor) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return false };
        let opened = self.session.open_tab(url);
        if opened != anchor {
            self.session.open_in_split(&opened, &anchor);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
        true
    }

    /// Shows the command bar with `query` typed in it, or closes it with `None`; whether it shows after, and what it
    /// lists as kind, title and address.
    pub(crate) fn agent_command_bar(
        &mut self,
        query: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Entity<crate::ui::command_bar::CommandBar>> {
        let Some(query) = query else {
            self.dismiss_command_bar(window, cx);
            return None;
        };
        if self.command_bar.is_none() {
            self.open_command_bar(crate::ui::command_bar::CommandBarMode::NewTab, window, cx);
        }
        let bar = self.command_bar.as_ref()?.bar.clone();
        let query = query.to_owned();
        bar.update(cx, |bar, cx| bar.set_query(&query, cx));
        Some(bar)
    }

    /// Pins a tab of the Space shown, or unpins a pinned one; whether it is pinned after.
    pub(crate) fn agent_toggle_pin(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let previous = self.pin_location(tab);
        let changed = if previous.is_some() { self.session.unpin(tab) } else { self.session.pin(tab) };
        if changed {
            self.note_pin_change(tab, previous, cx);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
            cx.notify();
        }
        self.session.tab(tab).is_some_and(|tab| tab.is_pinned())
    }

    /// The person's notes, read-only: those matching `query`, or the latest edited ones that have something in them.
    pub(crate) fn agent_notes(&self, query: &str, limit: usize) -> Vec<AgentNote> {
        let query = query.trim();
        let notes: Vec<&crate::notes::Note> = if query.is_empty() {
            self.notes.notes().into_iter().filter(|note| !note.is_empty()).take(limit).collect()
        } else {
            self.notes.search(query, limit)
        };
        notes
            .into_iter()
            .map(|note| {
                let snippet = (!query.is_empty())
                    .then(|| crate::notes::NotesStore::snippet(note, query))
                    .flatten()
                    .unwrap_or_else(|| {
                        openarc_core::notes::note_plain_text(note.markdown.clone())
                            .replace('\n', " ")
                            .chars()
                            .take(160)
                            .collect()
                    });
                AgentNote::of(note, snippet)
            })
            .collect()
    }

    pub(crate) fn agent_note(&self, id: &str) -> Option<AgentNote> {
        self.notes.note(id).map(|note| AgentNote::of(note, String::new()))
    }

    /// The profile's downloads, newest first, each with when it started (seconds since 1970) and the engine's name.
    pub(crate) fn agent_downloads(&self) -> Vec<(crate::engine::Download, Option<f64>, &'static str)> {
        self.downloads
            .iter()
            .map(|download| {
                let started =
                    download.started.duration_since(std::time::UNIX_EPOCH).ok().map(|time| time.as_secs_f64());
                let mut item = download.download.clone();
                let engine = if let Some(id) = download.engine {
                    item.id = id;
                    if item.page == 0 { self.engine.name() } else { self.engine.page_engine_name(item.page) }
                } else {
                    "kept"
                };
                (item, started, engine)
            })
            .collect()
    }

    /// An agent can only use Default's saved passwords on a live page of that profile.
    pub(crate) fn agent_can_sign_in(&self, page: PageId) -> bool {
        !self.is_incognito()
            && self.session.window_profile() == crate::profiles::WINDOW_PROFILE
            && self.owned_page_profile(page).as_deref() == Some(crate::profiles::WINDOW_PROFILE)
    }

    /// Fills a kept sign-in into the page's main frame while its address is still on `origin`. False where the
    /// engine fills none.
    pub(crate) fn agent_fill_password(&self, page: PageId, origin: &str, username: &str, password: &str) -> bool {
        // Chrome's and Ladybird's pages take kept sign-ins.
        if !self.agent_can_sign_in(page) || !matches!(self.engine.page_engine_name(page), "chrome" | "ladybird") {
            return false;
        }
        // The main frame is the one without an id.
        self.engine.fill_password(page, "", origin, username, password);
        true
    }

    /// The agent's pill at the top middle of the page, inside its corner, while one acts in this window.
    pub(super) fn render_agent_presence(
        &self,
        content_left: Pixels,
        content_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let presence = crate::agent::presence(cx.entity_id(), cx)?;
        let opacity = presence.opacity.value();
        if presence.opacity.is_running() {
            window.request_animation_frame();
        }
        if opacity <= 0. {
            return None;
        }
        let dark = theme::Theme::for_window(window).dark;
        let label = SharedString::from(presence.label.clone());
        let stop_title = SharedString::from(presence.stop.clone());
        // AppKit sizes the pill to its contents, at most the page less 32 pt.
        let text_style = window.text_style();
        let measure = |text: &SharedString, weight: gpui::FontWeight| {
            let run = gpui::TextRun {
                len: text.len(),
                font: gpui::Font { family: theme::ui_font_family().into(), weight, ..text_style.font() },
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text.clone(), px(12.), &[run], None).width
        };
        let label_width = measure(&label, gpui::FontWeight::MEDIUM).ceil();
        let stop_width = measure(&stop_title, gpui::FontWeight::SEMIBOLD).ceil() + PRESENCE_STOP_PADDING * 2.;
        let icon_width = if presence.icon.is_some() { px(16.) + PRESENCE_SPACING } else { px(0.) };
        let preferred =
            PRESENCE_INSET + icon_width + label_width + PRESENCE_SPACING * 2. + stop_width + PRESENCE_INSET / 2.;
        let width = preferred.min((content_width - px(32.)).max(px(0.)));
        let x = (content_left + content_width / 2. - width / 2.).round();
        let y = self.page_top() + PRESENCE_TOP;
        let fill = if dark { gpui::Rgba { r: 0.16, g: 0.16, b: 0.16, a: 0.96 } } else { rgba(0xfffffff5) };
        let stroke = gpui::Rgba {
            r: if dark { 1. } else { 0. },
            g: if dark { 1. } else { 0. },
            b: if dark { 1. } else { 0. },
            a: 0.12,
        };
        let text = if dark {
            gpui::Rgba { r: 1., g: 1., b: 1., a: 0.85 }
        } else {
            gpui::Rgba { r: 0., g: 0., b: 0., a: 0.85 }
        };
        // `NSColor.systemRed`.
        let red = if dark { rgba(0xff453aff) } else { rgba(0xff3b30ff) };
        let hovered = presence.stop_hovered;
        let entity = cx.entity_id();
        let pill = div()
            .id("browser.agent.presence")
            .role(Role::Group)
            .accessibility_id("browser.agent.presence")
            .aria_label(label.clone())
            .w(width)
            .h(PRESENCE_HEIGHT)
            .opacity(opacity)
            .rounded(PRESENCE_HEIGHT / 2.)
            .bg(fill)
            .border_1()
            .border_color(stroke)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::Hsla { h: 0., s: 0., l: 0., a: if dark { 0.4 } else { 0.16 } },
                offset: point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .flex()
            .items_center()
            .pl(PRESENCE_INSET)
            .pr(PRESENCE_INSET / 2.)
            .font_family(theme::ui_font_family())
            .text_size(px(12.))
            .when_some(presence.icon.clone(), |pill, icon| {
                pill.child(img(icon).flex_none().w(px(16.)).h(px(16.)).mr(PRESENCE_SPACING))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(text)
                    .child(label),
            )
            .child(
                div()
                    .id("browser.agent.presence.stop")
                    .role(Role::Button)
                    .accessibility_id("browser.agent.presence.stop")
                    .aria_label(stop_title.clone())
                    .flex_none()
                    .ml(PRESENCE_SPACING)
                    .h(PRESENCE_HEIGHT - px(8.))
                    .w(stop_width)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded((PRESENCE_HEIGHT - px(8.)) / 2.)
                    .bg(gpui::Rgba { a: if hovered { 0.22 } else { 0.12 }, ..red })
                    .text_color(red)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .on_hover(move |hovered, _, cx| crate::agent::set_stop_hovered(entity, *hovered, cx))
                    .on_click(|_, _, cx| crate::agent::stop_from_pill(cx))
                    .child(stop_title),
            )
            // On Windows and Linux the page is a window of its own over the browser window's drawing: its holder
            // leaves the pill's place out.
            .relative()
            .child(crate::platform::over_pages::marker_rounded(PRESENCE_HEIGHT / 2.));
        // Over the page, which GPUI draws under whatever it paints later.
        Some(gpui::deferred(gpui::anchored().position(point(x, y)).child(pill)).with_priority(1).into_any_element())
    }
}
