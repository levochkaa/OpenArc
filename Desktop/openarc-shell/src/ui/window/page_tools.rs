//! The page tools the site control center's tiles run, as the Mac app's `BrowserChromeModel+PageTools`: Reader,
//! Summarize, the video viewer and Dark Mode for This Site. The page side is the Mac app's own
//! `OpenArcPageTools.js` with Readability, evaluated before each call as the Mac app does; the window asks the page
//! what its buttons did while Reader or the video viewer shows. Adaptive Dark Mode and a site's exception are kept
//! where the Mac app keeps them, and the core decides them (`site_controls`). Summaries stream from the model Max uses
//! (`crate::intelligence`: Apple Intelligence, or the ChatGPT plan) with the Mac app's prompt: the article in Reader
//! with its summary on top, or a card over a page without an article; without the model, or in an incognito window
//! while the model is not on this computer, Reader offers no Summarize, and Summarize says why in the summary's
//! place.

use std::{collections::HashSet, rc::Rc, time::Duration};

use gpui::{Context, Window, actions};
use openarc_core::site_controls::{ReaderSettings, SiteDarkMode};

use super::BrowserWindow;
use crate::ui::settings::ts;
use crate::{
    engine::{PageEngine, PageId},
    session::TabId,
    ui::theme::Theme,
};

actions!(openarc, [ToggleReader, SummarizePage, ToggleVideoViewer, ToggleSiteDarkMode]);

const TOOLS: &str = include_str!("../../../../../Sources/Browser/Resources/OpenArcPageTools.js");
/// Adaptive Dark Mode for a page whose engine does not darken it itself (WebKit, the system's web view, Ladybird):
/// the script the iOS app runs too.
const ADAPTIVE_DARK_MODE: &str = include_str!("../../../../../Sources/Browser/Resources/OpenArcAdaptiveDarkMode.js");
/// The JSON viewer for sites in Developer Mode, the Mac app's own.
const JSON_VIEWER: &str = include_str!("../../../../../Sources/Browser/Resources/OpenArcJSONViewer.js");
/// Format JSON (the site control center's "…" menu), on unless turned off: the Mac app's `formatsJSON`.
pub(super) const FORMATS_JSON: &str = "browser.settings.formatsJSON";
const READABILITY: &str = include_str!("../../../../../Sources/BrowseriOS/Resources/Reader/Readability.js");
const READERABLE: &str = include_str!("../../../../../Sources/BrowseriOS/Resources/Reader/Readability-readerable.js");

const DARK_MODE_ENABLED: &str = "browser.adaptiveDarkMode.enabled";
const DARK_MODE_EXCLUDED: &str = "browser.adaptiveDarkMode.excludedHosts";
const READER_SETTINGS: &str = "browser.reader.settings";
/// Highlight Selection's highlights by page (`openarc_core::page_highlights`).
pub(super) const PAGE_HIGHLIGHTS: &str = "browser.pageHighlights";

/// The texts highlighted on the page at `url`.
pub(super) fn page_highlights(url: &str) -> Vec<String> {
    let stored = openarc_native::defaults_data(PAGE_HIGHLIGHTS).unwrap_or_default();
    openarc_core::page_highlights::texts(stored.into(), url.to_owned())
}
/// How often the shown page is asked what Reader's or the video viewer's buttons did.
const POLL_INTERVAL: Duration = Duration::from_millis(400);

/// Which of the window's pages show Reader, the video viewer or dark mode, by what tells the window's pages apart,
/// and the summary being written, with the page it is for.
pub(crate) struct PageToolsState<K = TabId> {
    reader: HashSet<K>,
    video: HashSet<K>,
    pub(super) dark: HashSet<K>,
    polling: bool,
    summary: Option<(K, crate::intelligence::Stream)>,
}

impl<K> Default for PageToolsState<K> {
    fn default() -> Self {
        Self { reader: HashSet::new(), video: HashSet::new(), dark: HashSet::new(), polling: false, summary: None }
    }
}

/// Why the model cannot summarize now, or `None` while it can: an incognito window (`private`) sends nothing off
/// this computer.
fn summary_unavailable(private: bool) -> Option<String> {
    use crate::intelligence;
    if private && !intelligence::stays_on_device() {
        return Some(crate::ui::settings::strings::t("browser.max.chatgpt.incognito"));
    }
    (!intelligence::is_available())
        .then(|| intelligence::unavailable_message().unwrap_or_else(intelligence::failure_message))
}

/// Shows `update` (`BrowserPageSummaryUpdate`) in the page's summary.
fn push_summary(engine: &dyn PageEngine, page: PageId, text: &str, finished: bool, error: Option<&str>) {
    let mut update = serde_json::json!({ "text": text, "finished": finished });
    if let Some(error) = error {
        update["error"] = error.into();
    }
    engine.evaluate(page, &call(&format!("window.__openArcMacTools.setSummary({update})"), false), Box::new(|_| {}));
}

/// The tools' script, then `expression`, whose value the page answers with.
pub(super) fn call(expression: &str, readability: bool) -> String {
    let mut parts = Vec::with_capacity(4);
    if readability {
        parts.push(READABILITY);
        parts.push(READERABLE);
    }
    parts.push(TOOLS);
    let tail = format!("(function () {{ return {expression}; }})()");
    parts.push(&tail);
    parts.join("\n;\n")
}

/// Adaptive Dark Mode as the Mac app keeps it.
pub(crate) fn site_dark_mode() -> SiteDarkMode {
    SiteDarkMode {
        enabled: openarc_native::defaults_bool(DARK_MODE_ENABLED, false),
        excluded_hosts: openarc_native::defaults_strings(DARK_MODE_EXCLUDED),
    }
}

fn save_site_dark_mode(dark: &SiteDarkMode) {
    openarc_native::set_defaults_bool(DARK_MODE_ENABLED, dark.enabled);
    openarc_native::set_defaults_strings(DARK_MODE_EXCLUDED, &dark.excluded_hosts);
}

/// Reader's settings as the Mac app keeps them (`BrowserReaderSettings`).
fn reader_settings() -> ReaderSettings {
    let stored = openarc_native::defaults_data(READER_SETTINGS)
        .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok());
    let field = |name: &str| stored.as_ref().and_then(|value| value.get(name).cloned());
    ReaderSettings::valid(
        field("theme").and_then(|value| value.as_str().map(str::to_owned)),
        field("font").and_then(|value| value.as_str().map(str::to_owned)),
        field("size").and_then(|value| value.as_i64()),
    )
}

fn save_reader_settings(settings: &ReaderSettings) {
    let data = serde_json::json!({ "theme": settings.theme, "font": settings.font, "size": settings.size });
    openarc_native::set_defaults_data(READER_SETTINGS, Some(data.to_string().as_bytes()));
}

/// What Reader is given: its settings, whether it offers a summary, and its words.
fn reader_options(can_summarize: bool, dark: bool) -> String {
    let settings = reader_settings();
    serde_json::json!({
        "theme": settings.theme,
        "font": settings.font,
        "size": settings.size,
        "canSummarize": can_summarize,
        "dark": dark,
        "labels": {
            "summarize": ts("browser.reader.summarize"),
            "summary": ts("browser.reader.summary"),
            "close": ts("browser.reader.close"),
            "appearance": ts("browser.reader.appearance"),
            "themes": {
                "light": ts("browser.reader.theme.light"),
                "sepia": ts("browser.reader.theme.sepia"),
                "gray": ts("browser.reader.theme.gray"),
                "dark": ts("browser.reader.theme.dark"),
            },
        },
    })
    .to_string()
}

/// A web page the tools work in.
pub(crate) fn is_web(url: &str) -> bool {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https"))
}

/// An engine's answer, handed to `entity` on its window's thread.
pub(crate) fn answer_to<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    then: impl FnOnce(&mut T, Option<String>, &mut Window, &mut Context<T>) + 'static,
) -> Box<dyn FnOnce(Option<String>)> {
    let entity = cx.entity().downgrade();
    let mut async_cx = window.to_async(cx);
    Box::new(move |answer| {
        async_cx
            .update(|window, cx| {
                entity.update(cx, |this, cx| then(this, answer, window, cx)).ok();
            })
            .ok();
    })
}

/// Summarize has its own fallback card even if the page has no readable article.
fn tool_failure(answer: Option<&str>, message: &'static str) -> Option<&'static str> {
    (answer != Some("opened")).then(|| ts(message))
}

/// A window whose pages the tools work in: the browser window's tabs, an installed site's pages (as the Mac app's
/// web-app windows run the same `BrowserChromeModel` tools).
pub(crate) trait PageToolsHost: Sized + 'static {
    /// What tells the window's pages apart.
    type Key: Clone + Eq + std::hash::Hash + 'static;

    fn page_tools(&mut self) -> &mut PageToolsState<Self::Key>;
    fn page_tools_ref(&self) -> &PageToolsState<Self::Key>;
    fn tools_engine(&self) -> Rc<dyn PageEngine>;
    fn tool_note(&mut self, text: &'static str, cx: &mut Context<Self>);
    /// The page shown, its engine page and its address.
    fn shown_tool_page(&self) -> Option<(Self::Key, PageId, String)>;
    /// Every page of the window with its engine page and address.
    fn tool_pages(&self) -> Vec<(Self::Key, PageId, String)>;

    /// Highlights are kept and shown again: not in an incognito window.
    fn keeps_highlights(&self) -> bool {
        true
    }

    /// An incognito window, whose pages go to no model off this computer.
    fn is_private_window(&self) -> bool {
        false
    }

    /// The shown page is a website the tools can work in.
    fn can_use_page_tools(&self) -> bool {
        self.shown_tool_page().is_some_and(|(_, _, url)| is_web(&url))
    }

    fn is_reader_shown(&self) -> bool {
        self.shown_tool_page().is_some_and(|(key, _, _)| self.page_tools_ref().reader.contains(&key))
    }

    /// Adaptive Dark Mode is on for the shown site, whatever the appearance.
    fn is_site_dark_mode_on(&self) -> bool {
        self.shown_tool_page().is_some_and(|(_, _, url)| site_dark_mode().is_on(&url))
    }

    /// The shown page, when it is a website.
    fn shown_web_page(&self) -> Option<(Self::Key, PageId)> {
        self.shown_tool_page().filter(|(_, _, url)| is_web(url)).map(|(key, page, _)| (key, page))
    }

    /// Show Reader: the page's article in Reader, or the page again.
    fn toggle_reader_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, page)) = self.shown_web_page() else { return };
        if self.page_tools().reader.remove(&key) {
            if self.page_tools_ref().summary.as_ref().is_some_and(|(summarized, _)| *summarized == key) {
                self.page_tools().summary = None;
            }
            self.tools_engine().evaluate(
                page,
                &call("window.__openArcMacTools.closeReader()", false),
                Box::new(|_| {}),
            );
            cx.notify();
        } else {
            self.open_reader(key, page, false, window, cx);
        }
    }

    /// Summarize Page: the article in Reader with its summary on top, or a card over a page that has no article.
    fn summarize_page_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, page)) = self.shown_web_page() else { return };
        if self.page_tools().reader.contains(&key) {
            self.start_summary(key, page, window, cx);
        } else {
            self.open_reader(key, page, true, window, cx);
        }
    }

    fn open_reader(
        &mut self,
        key: Self::Key,
        page: PageId,
        summarize: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dark = Theme::for_window(window).dark;
        let can_summarize = summary_unavailable(self.is_private_window()).is_none();
        let script =
            call(&format!("window.__openArcMacTools.openReader({})", reader_options(can_summarize, dark)), true);
        let done = answer_to(window, cx, move |this: &mut Self, answer, window, cx| {
            if let Some(reason) = tool_failure(answer.as_deref(), "browser.reader.unavailable") {
                if summarize {
                    this.show_summary_card(key, page, window, cx);
                } else if this.shown_web_page().is_some_and(|(_, current)| current == page) {
                    this.tool_note(reason, cx);
                }
                return;
            }
            this.page_tools().reader.insert(key.clone());
            if summarize {
                this.start_summary(key, page, window, cx);
            }
            this.schedule_page_tools_poll(window, cx);
            cx.notify();
        });
        self.tools_engine().evaluate(page, &script, done);
    }

    /// The summary in a card over a page that has no article.
    fn show_summary_card(&mut self, key: Self::Key, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let dark = Theme::for_window(window).dark;
        let script = call(&format!("window.__openArcMacTools.showSummaryCard({})", reader_options(true, dark)), false);
        let done = answer_to(window, cx, move |this: &mut Self, answer, window, cx| {
            if answer.as_deref() == Some("shown") {
                this.start_summary(key, page, window, cx);
            }
        });
        self.tools_engine().evaluate(page, &script, done);
    }

    /// Reads the article, or the page's text, and streams the model's summary of it into the page.
    fn start_summary(&mut self, key: Self::Key, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        self.page_tools().summary = None;
        let engine = self.tools_engine();
        if let Some(unavailable) = summary_unavailable(self.is_private_window()) {
            push_summary(engine.as_ref(), page, "", true, Some(&unavailable));
            return;
        }
        push_summary(engine.as_ref(), page, "", false, None);
        let done = answer_to(window, cx, move |this: &mut Self, answer, _, cx| {
            let article = answer.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
            let field = |name: &str| {
                article
                    .as_ref()
                    .and_then(|article| article.get(name))
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            };
            let (title, text) = (field("title"), field("text").unwrap_or_default());
            let engine = this.tools_engine();
            let shown = engine.clone();
            let mut written = String::new();
            let stream = crate::intelligence::stream_summary(
                title.as_deref(),
                &text,
                move |event| match event {
                    crate::intelligence::StreamEvent::Partial(text) => {
                        push_summary(shown.as_ref(), page, &text, false, None);
                        written = text;
                    }
                    crate::intelligence::StreamEvent::Finished(error) => {
                        push_summary(shown.as_ref(), page, &written, true, error.as_deref());
                    }
                },
                cx,
            );
            match stream {
                Some(stream) => this.page_tools().summary = Some((key, stream)),
                None => {
                    let unavailable = summary_unavailable(false).unwrap_or_else(crate::intelligence::failure_message);
                    push_summary(engine.as_ref(), page, "", true, Some(&unavailable));
                }
            }
        });
        self.tools_engine().evaluate(page, &call("window.__openArcMacTools.readerText()", true), done);
    }

    /// Show Video Viewer: the page's main video alone over the page; Escape puts it back.
    fn toggle_video_viewer_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, page)) = self.shown_web_page() else { return };
        if self.page_tools().video.remove(&key) {
            self.tools_engine().evaluate(
                page,
                &call("window.__openArcMacTools.closeVideoViewer()", false),
                Box::new(|_| {}),
            );
            cx.notify();
            return;
        }
        let labels = serde_json::json!({
            "summarize": ts("browser.reader.summarize"),
            "summary": ts("browser.reader.summary"),
            "close": ts("browser.reader.close"),
            "appearance": ts("browser.reader.appearance"),
            "themes": {
                "light": ts("browser.reader.theme.light"),
                "sepia": ts("browser.reader.theme.sepia"),
                "gray": ts("browser.reader.theme.gray"),
                "dark": ts("browser.reader.theme.dark"),
            },
        });
        let done = answer_to(window, cx, move |this: &mut Self, answer, window, cx| {
            if let Some(reason) = tool_failure(answer.as_deref(), "browser.video_viewer.no_video") {
                if this.shown_web_page().is_some_and(|(_, current)| current == page) {
                    this.tool_note(reason, cx);
                }
                return;
            }
            this.page_tools().video.insert(key);
            this.schedule_page_tools_poll(window, cx);
            cx.notify();
        });
        self.tools_engine().evaluate(
            page,
            &call(&format!("window.__openArcMacTools.openVideoViewer({labels})"), false),
            done,
        );
    }

    /// Dark Mode for This Site: turns Adaptive Dark Mode on when it is off, and otherwise off or back on for the
    /// site; the window's pages follow.
    fn toggle_site_dark_mode_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.shown_tool_page().map(|(_, _, url)| url).filter(|url| is_web(url)) else { return };
        let mut dark = site_dark_mode();
        if dark.toggle(&url) {
            save_site_dark_mode(&dark);
            self.apply_site_dark_mode(window);
            cx.notify();
        }
    }

    /// Pages show dark or light again after Adaptive Dark Mode, a site's exception or the appearance changed.
    fn apply_site_dark_mode(&mut self, window: &Window) {
        let appearance_dark = Theme::for_window(window).dark;
        let dark = site_dark_mode();
        for (key, page, url) in self.tool_pages().into_iter().filter(|(_, _, url)| is_web(url)) {
            let on = dark.shows_dark(&url, appearance_dark);
            if on || self.page_tools_ref().dark.contains(&key) {
                self.apply_dark_mode(&key, page, on);
            }
        }
    }

    /// A page that finished loading gets its site's dark mode again; Reader and the video viewer went with the
    /// document they showed over.
    fn page_tools_page_loaded(&mut self, key: &Self::Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, page, url)) = self.tool_pages().into_iter().find(|(page_key, _, _)| page_key == key) else {
            return;
        };
        if !is_web(&url) {
            return;
        }
        let on = site_dark_mode().shows_dark(&url, Theme::for_window(window).dark);
        self.page_tools().dark.remove(key);
        if on {
            self.apply_dark_mode(key, page, true);
        }
        if self.page_tools_ref().reader.contains(key) || self.page_tools_ref().video.contains(key) {
            self.schedule_page_tools_poll(window, cx);
        }
        // A JSON document of a site in Developer Mode shows as a tree.
        if openarc_native::defaults_bool(FORMATS_JSON, true)
            && super::site_controls::developer_mode_on(&url) == Some(true)
        {
            self.tools_engine().evaluate(page, JSON_VIEWER, Box::new(|_| {}));
        }
        // Its highlights, marked again.
        let highlights = if self.keeps_highlights() { page_highlights(&url) } else { Vec::new() };
        if !highlights.is_empty() {
            let texts = serde_json::to_string(&highlights).unwrap_or_default();
            self.tools_engine().evaluate(
                page,
                &call(&format!("window.__openArcMacTools.applyHighlights({texts})"), false),
                Box::new(|_| {}),
            );
        }
    }

    /// The Chrome engine darkens the page itself and sites with a dark theme of their own show it; a page whose
    /// engine has no such DevTools methods runs `OpenArcAdaptiveDarkMode.js`, which decides from the page's declared
    /// schemes and its backgrounds.
    fn apply_dark_mode(&mut self, key: &Self::Key, page: PageId, on: bool) {
        if on {
            self.page_tools().dark.insert(key.clone());
        } else {
            self.page_tools().dark.remove(key);
        }
        if self.tools_engine().set_document_dark_mode(page, on) {
            return;
        }
        let media =
            if on { r#"{"features":[{"name":"prefers-color-scheme","value":"dark"}]}"# } else { r#"{"features":[]}"# };
        let engine = self.tools_engine();
        self.tools_engine().devtools(
            page,
            "Emulation.setEmulatedMedia",
            media,
            Box::new(move |answer| {
                if answer.is_none() {
                    engine.evaluate(
                        page,
                        &format!("{ADAPTIVE_DARK_MODE}\n,\nwindow.__openArcAdaptiveDarkMode.set({on})"),
                        Box::new(|_| {}),
                    );
                    return;
                }
                let automatic = if on { r#"{"enabled":true}"# } else { "{}" };
                engine.devtools(page, "Emulation.setAutoDarkModeOverride", automatic, Box::new(|_| {}));
            }),
        );
    }

    fn schedule_page_tools_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = self.page_tools();
        if tools.polling || (tools.reader.is_empty() && tools.video.is_empty()) {
            return;
        }
        tools.polling = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(POLL_INTERVAL).await;
            this.update_in(cx, |this, window, cx| {
                this.page_tools().polling = false;
                this.poll_page_tools(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Asks the shown page whether Reader or the video viewer closed, Reader's appearance changed, or its
    /// Summarize was pressed.
    fn poll_page_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .shown_web_page()
            .filter(|(key, _)| self.page_tools_ref().reader.contains(key) || self.page_tools_ref().video.contains(key));
        let Some((key, page)) = shown else {
            self.schedule_page_tools_poll(window, cx);
            return;
        };
        let done = answer_to(window, cx, move |this: &mut Self, answer, window, cx| {
            if let Some(poll) = answer.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok()) {
                this.handle_page_tools_poll(&poll, &key, page, window, cx);
            }
            this.schedule_page_tools_poll(window, cx);
        });
        self.tools_engine().evaluate(page, &call("window.__openArcMacTools.poll()", false), done);
    }

    fn handle_page_tools_poll(
        &mut self,
        poll: &serde_json::Value,
        key: &Self::Key,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = poll.get("settings").filter(|settings| settings.is_object()) {
            let text = |name: &str| settings.get(name).and_then(|value| value.as_str()).map(str::to_owned);
            save_reader_settings(&ReaderSettings::valid(
                text("theme"),
                text("font"),
                settings.get("size").and_then(|value| value.as_i64()),
            ));
        }
        let flag = |name: &str| poll.get(name).and_then(|value| value.as_bool()).unwrap_or(false);
        if !flag("reader") && self.page_tools().reader.remove(key) {
            if self.page_tools_ref().summary.as_ref().is_some_and(|(summarized, _)| summarized == key) {
                self.page_tools().summary = None;
            }
            cx.notify();
        }
        if !flag("video") && self.page_tools().video.remove(key) {
            cx.notify();
        }
        if flag("summaryRequested") {
            self.start_summary(key.clone(), page, window, cx);
        }
    }
}

impl PageToolsHost for BrowserWindow {
    fn tool_note(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.show_page_tool_note(text, cx);
    }

    fn keeps_highlights(&self) -> bool {
        !self.is_incognito()
    }

    fn is_private_window(&self) -> bool {
        self.is_incognito()
    }

    type Key = TabId;

    fn page_tools(&mut self) -> &mut PageToolsState {
        &mut self.page_tools
    }

    fn page_tools_ref(&self) -> &PageToolsState {
        &self.page_tools
    }

    fn tools_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn shown_tool_page(&self) -> Option<(TabId, PageId, String)> {
        let tab = self.session.shown_tab()?;
        Some((tab.id().to_owned(), self.pages.get(tab.id())?.page, tab.url().to_owned()))
    }

    fn tool_pages(&self) -> Vec<(TabId, PageId, String)> {
        self.pages
            .iter()
            .filter_map(|(tab, live)| Some((tab.clone(), live.page, self.session.tab(tab)?.url().to_owned())))
            .collect()
    }
}

impl BrowserWindow {
    /// Show Reader.
    pub(super) fn toggle_reader(&mut self, _: &ToggleReader, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_reader_tool(window, cx);
    }

    /// Summarize Page.
    pub(super) fn summarize_page(&mut self, _: &SummarizePage, window: &mut Window, cx: &mut Context<Self>) {
        self.summarize_page_tool(window, cx);
    }

    /// Show Video Viewer.
    pub(super) fn toggle_video_viewer(&mut self, _: &ToggleVideoViewer, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_video_viewer_tool(window, cx);
    }

    /// Dark Mode for This Site.
    pub(super) fn toggle_site_dark_mode(
        &mut self,
        _: &ToggleSiteDarkMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_site_dark_mode_tool(window, cx);
    }

    /// A tab whose page finished loading: its site's dark mode, Reader's poll, and whether it offers an install.
    pub(super) fn tab_page_loaded(&mut self, tab: &TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.pages.get(tab).map(|live| live.page) {
            self.web_app_install_page_loaded(tab, page, window, cx);
        }
        self.page_tools_page_loaded(tab, window, cx);
        self.detect_page_language(tab, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_explain_an_unavailable_page_even_without_a_script_result() {
        assert_eq!(tool_failure(Some("opened"), "browser.reader.unavailable"), None);
        assert_eq!(
            tool_failure(Some("unavailable"), "browser.reader.unavailable"),
            Some("Reader is not available for this page")
        );
        assert_eq!(tool_failure(None, "browser.video_viewer.no_video"), Some("No video on this page"));
    }

    #[test]
    fn a_call_runs_the_tools_then_answers_with_the_expression() {
        let script = call("window.__openArcMacTools.poll()", false);
        assert!(script.starts_with(TOOLS));
        assert!(script.ends_with("(function () { return window.__openArcMacTools.poll(); })()"));
        assert!(call("1", true).starts_with(READABILITY));
        assert!(is_web("HTTPS://example.com") && !is_web("openarc://settings"));
    }
}
