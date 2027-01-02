//! The engine of a windowless check ([`crate::ui_check`]): pages that load the fixture files at once and draw nothing.
//! They keep a history, find words, ask questions, play media, open pages and download files, and tell the shell so in
//! the events a real engine sends. An agent's commands reach them through the few DevTools methods those use; page scripts
//! do not run.

mod page;

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    path::{Path, PathBuf},
};

use openarc_core::web::instant_links;
use serde_json::{Value, json};

use crate::engine::{Download, DownloadState, MediaAction, PageCommand, PageDialogKind, PageEngine, PageEvent, PageId};
use page::{Document, Media, Reaction};

pub(crate) struct Pages {
    fixtures: PathBuf,
    /// Where downloads go now.
    downloads: Box<dyn Fn() -> PathBuf>,
    events: async_channel::Sender<PageEvent>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// The last number given to a page, a document, a prompt or a download.
    last: u32,
    pages: HashMap<PageId, Page>,
    /// The page each permission prompt is of, and what its answers make the title.
    prompts: HashMap<u64, (PageId, &'static str, &'static str)>,
    /// The page each open dialog is of, and what its answer does.
    dialogs: HashMap<u64, (PageId, Answered)>,
    /// The downloads that have not finished.
    downloads: HashMap<u32, Download>,
}

/// What a dialog's answer leads to.
#[derive(Clone)]
enum Answered {
    /// The next question, with what its field holds.
    Asks(&'static str, &'static str),
    /// The page says it in its title.
    Says,
    Goes(String),
    Closes,
}

#[derive(Default)]
struct Page {
    /// The addresses it has been to, and which of them it shows.
    entries: Vec<String>,
    at: usize,
    opened_by_a_page: bool,
    hidden: bool,
    /// Tells its documents apart, as `performance.timeOrigin` does.
    document: u32,
    text: String,
    html: String,
    /// The selectors DevTools was asked for; a node's id is its place here, from 1.
    nodes: Vec<String>,
    clicks: u32,
    find: Option<(String, i64)>,
    media: Option<Media>,
    /// Its media start when it is shown.
    waits: bool,
    /// It asks before it goes.
    armed: bool,
    /// Its server has not answered in full.
    loading: bool,
    /// How often it loaded, for the fixture that counts.
    loads: u32,
    zoom: f64,
}

impl State {
    fn number(&mut self) -> u32 {
        self.last += 1;
        self.last
    }
}

impl Page {
    fn url(&self) -> &str {
        self.entries.get(self.at).map_or("", String::as_str)
    }
}

/// The side of the square each node stands in, one under another, so that a click's place tells its node.
const NODE_SIDE: f64 = 10.;

impl Pages {
    pub(crate) fn new(
        fixtures: PathBuf,
        downloads: impl Fn() -> PathBuf + 'static,
        events: async_channel::Sender<PageEvent>,
    ) -> Self {
        Self { fixtures, downloads: Box::new(downloads), events, state: RefCell::default() }
    }

    fn send(&self, event: PageEvent) {
        self.events.try_send(event).ok();
    }

    fn create(&self, url: &str, hidden: bool, opened_by_a_page: bool) -> PageId {
        let id = {
            let mut state = self.state.borrow_mut();
            let id = PageId::from(state.number());
            state.pages.insert(id, Page { hidden, opened_by_a_page, ..Page::default() });
            id
        };
        self.send(PageEvent::Created(id));
        self.visit(id, url);
        id
    }

    /// Asks in a dialog of the page.
    fn ask(&self, id: PageId, kind: PageDialogKind, message: &str, default_text: &str, then: Answered) {
        let (dialog, origin) = {
            let mut state = self.state.borrow_mut();
            let dialog = u64::from(state.number());
            state.dialogs.insert(dialog, (id, then));
            (dialog, state.pages.get(&id).map(|page| origin(page.url())).unwrap_or_default())
        };
        let (message, default_text) = (message.to_owned(), default_text.to_owned());
        self.send(PageEvent::DialogRequested { page: id, dialog, kind, message, default_text, origin });
    }

    /// Whether the page asks before it goes; its dialog is then open.
    fn holds_back(&self, id: PageId, then: Answered) -> bool {
        let armed = self.state.borrow().pages.get(&id).is_some_and(|page| page.armed);
        if armed {
            self.ask(id, PageDialogKind::BeforeUnload, "", "", then);
        }
        armed
    }

    /// Tells how the page's media are now, `paused` or playing.
    fn play(&self, id: PageId, paused: bool) {
        let Some(media) = self.state.borrow().pages.get(&id).and_then(|page| page.media) else { return };
        let title = if paused { media.paused } else { media.playing }.to_owned();
        let audible = media.audible && !paused;
        self.send(PageEvent::TitleChanged(id, title.clone()));
        self.send(PageEvent::AudibleChanged { page: id, audible });
        let video = media.video;
        self.send(PageEvent::MediaChanged { page: id, audible, playing: !paused, paused, video, title });
    }

    /// Starts the media of a page the person has seen; one opened behind another waits until it is shown.
    fn start(&self, id: PageId) {
        let starts = {
            let mut state = self.state.borrow_mut();
            let Some(page) = state.pages.get_mut(&id) else { return };
            page.waits = page.media.is_some() && page.hidden;
            !page.waits
        };
        if starts {
            self.play(id, false);
        }
    }

    /// Goes to a new address, which drops the ones ahead.
    fn visit(&self, id: PageId, url: &str) {
        if self.holds_back(id, Answered::Goes(url.to_owned())) {
            return;
        }
        let opened_by_a_page = self.state.borrow().pages.get(&id).is_some_and(|page| page.opened_by_a_page);
        if let Document::File = page::document(url, &self.fixtures, opened_by_a_page) {
            self.download(id, url, "");
            // The page stays where it was, which on a new one is nowhere.
            let (can_go_back, can_go_forward) = self.reach(id);
            return self.send(PageEvent::LoadingChanged { page: id, loading: false, can_go_back, can_go_forward });
        }
        if let Some(page) = self.state.borrow_mut().pages.get_mut(&id) {
            page.entries.truncate(page.at + 1);
            page.entries.push(url.to_owned());
            page.at = page.entries.len() - 1;
        }
        self.show(id);
    }

    /// Whether the page has somewhere to go back and forward to.
    fn reach(&self, id: PageId) -> (bool, bool) {
        let state = self.state.borrow();
        state.pages.get(&id).map_or((false, false), |page| (page.at > 0, page.at + 1 < page.entries.len()))
    }

    fn step(&self, id: PageId, forward: bool) {
        {
            let mut state = self.state.borrow_mut();
            let Some(page) = state.pages.get_mut(&id) else { return };
            let to = if forward { page.at + 1 } else { page.at.wrapping_sub(1) };
            if to >= page.entries.len() {
                return;
            }
            page.at = to;
        }
        self.show(id);
    }

    /// Loads the document of the address the page is at.
    fn show(&self, id: PageId) {
        let (can_go_back, can_go_forward) = self.reach(id);
        let (url, title) = {
            let mut state = self.state.borrow_mut();
            let document = state.number();
            let Some(page) = state.pages.get_mut(&id) else { return };
            let url = page.url().to_owned();
            let Document::Page { title, text, html } = page::document(&url, &self.fixtures, page.opened_by_a_page)
            else {
                return;
            };
            (page.document, page.text, page.html) = (document, text, html);
            (page.clicks, page.find, page.armed) = (0, None, false);
            page.media = page::media(page::file_name(&url));
            page.nodes.clear();
            // Only the counting page counts, as its session storage does.
            page.loads += u32::from(page::file_name(&url) == "loads.html");
            page.loading = page::never_ends(page::file_name(&url));
            (url, page::counted(title, page.loads))
        };
        self.send(PageEvent::LoadingChanged { page: id, loading: true, can_go_back, can_go_forward });
        self.send(PageEvent::AddressChanged(id, url.clone()));
        self.send(PageEvent::TitleChanged(id, title));
        if self.state.borrow().pages.get(&id).is_some_and(|page| page.loading) {
            return;
        }
        self.send(PageEvent::LoadingChanged { page: id, loading: false, can_go_back, can_go_forward });
        self.start(id);
        if let Some(selector) = page::clicked_on_load(page::file_name(&url)) {
            self.click(id, selector);
        }
    }

    /// A click on the element `selector` names: its link, then what the page's script does with it.
    fn click(&self, id: PageId, selector: &str) {
        let (url, link, reaction) = {
            let mut state = self.state.borrow_mut();
            let Some(page) = state.pages.get_mut(&id) else { return };
            page.clicks += 1;
            let url = page.url().to_owned();
            let reaction = page::reaction(page::file_name(&url), page.clicks);
            (url, page::element(&page.html, selector), reaction)
        };
        let link = link.unwrap_or_default();
        if let Some(href) = page::value(&link, "href") {
            let to = page::resolved(&url, href);
            if let Some(name) = page::value(&link, "download") {
                self.download(id, &to, name);
            } else if page::value(&link, "target") == Some("_blank") {
                self.open_from(id, &to, page::value(&link, "rel") == Some("opener"));
            } else {
                self.visit(id, &to);
            }
        }
        match reaction {
            Some(Reaction::Opens { file, answered }) => {
                self.open_from(id, &page::resolved(&url, file), true);
                self.send(PageEvent::TitleChanged(id, answered.into()));
            }
            Some(Reaction::Asks { kind, asked, allowed, blocked }) => {
                self.send(PageEvent::TitleChanged(id, asked.into()));
                let prompt = {
                    let mut state = self.state.borrow_mut();
                    let prompt = u64::from(state.number());
                    state.prompts.insert(prompt, (id, allowed, blocked));
                    prompt
                };
                let kinds = vec![kind.to_owned()];
                self.send(PageEvent::PermissionRequested { page: id, prompt, origin: origin(&url), kinds });
            }
            Some(Reaction::TakesTheWindow { inside }) => {
                self.send(PageEvent::FullscreenChanged { page: id, fullscreen: true });
                self.send(PageEvent::TitleChanged(id, inside.into()));
            }
            Some(Reaction::Confirms { question, then, answer }) => {
                self.ask(id, PageDialogKind::Confirm, question, "", Answered::Asks(then, answer));
            }
            Some(Reaction::Arms { title }) => {
                if let Some(page) = self.state.borrow_mut().pages.get_mut(&id) {
                    page.armed = true;
                }
                self.send(PageEvent::TitleChanged(id, title.into()));
            }
            Some(Reaction::Closes) => self.close(id),
            None => {}
        }
    }

    fn open_from(&self, opener: PageId, url: &str, keeps_opener: bool) {
        let id = {
            let mut state = self.state.borrow_mut();
            let id = PageId::from(state.number());
            state.pages.insert(id, Page { opened_by_a_page: keeps_opener, ..Page::default() });
            id
        };
        // The shell knows the page once it gave it a tab, and only then takes its title.
        self.send(PageEvent::Opened { opener, page: id, url: url.to_owned(), foreground: true });
        self.visit(id, url);
    }

    /// Copies the fixture into the person's folder. A file the fixtures lack stays under way, as from a slow server,
    /// until it is cancelled. `name` is what the link calls it, empty for the file's own.
    fn download(&self, id: PageId, url: &str, name: &str) {
        let file = page::file_name(url);
        let source = self.fixtures.join(file);
        let name = if name.is_empty() { file } else { name }.to_owned();
        let folder = (self.downloads)();
        let path = folder.join(&name);
        let size = std::fs::metadata(&source).map_or(0, |file| i64::try_from(file.len()).unwrap_or(i64::MAX));
        let mut download = Download {
            page: id,
            profile_path: None,
            id: self.state.borrow_mut().number(),
            file_name: name,
            url: url.to_owned(),
            path: path.to_string_lossy().into_owned(),
            received_bytes: 0,
            total_bytes: size,
            bytes_per_second: 0,
            state: DownloadState::InProgress,
            // As Chrome, which trusts this computer's own servers.
            insecure: url.starts_with("http://") && !crate::saved_logins::host(url).ends_with("localhost"),
            // A kind Chrome holds on Windows.
            harmful: file.ends_with(".ini"),
        };
        if !source.is_file() || download.insecure || download.harmful {
            download.received_bytes = 1024;
            self.send(PageEvent::DownloadUpdated(download.clone()));
            self.state.borrow_mut().downloads.insert(download.id, download);
            return;
        }
        self.send(PageEvent::DownloadUpdated(download.clone()));
        self.finish(download, &source);
    }

    fn finish(&self, mut download: Download, source: &Path) {
        let path = PathBuf::from(&download.path);
        let saved = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(source, &path));
        download.received_bytes = saved.as_ref().map_or(0, |_| download.total_bytes);
        download.state = if saved.is_ok() { DownloadState::Complete } else { DownloadState::Interrupted };
        self.send(PageEvent::DownloadUpdated(download));
    }

    /// The value of the few scripts an agent's command asks a page; an error for any other.
    fn script(&self, id: PageId, script: &str) -> Value {
        let value = {
            let state = self.state.borrow();
            let Some(page) = state.pages.get(&id) else { return Value::Null };
            match script {
                "performance.timeOrigin" => json!(page.document),
                "document.visibilityState" => json!(if page.hidden { "hidden" } else { "visible" }),
                "history.back()" | "history.forward()" => Value::Null,
                _ if script.starts_with("[document.readyState, performance.timeOrigin") => {
                    json!(["complete", page.document, page.url()])
                }
                _ => return json!({"exceptionDetails": {"text": "The pages of a windowless check run no scripts."}}),
            }
        };
        if script.starts_with("history.") {
            self.step(id, script == "history.forward()");
        }
        json!({"result": {"value": value}})
    }

    fn answer(&self, id: PageId, method: &str, params: &Value) -> Option<Value> {
        // A node is named by its id or, once resolved, by the same number as an object.
        let node = || {
            params["nodeId"].as_u64().or_else(|| params["objectId"].as_str()?.parse().ok()).and_then(|node| {
                let index = usize::try_from(node).ok()?.checked_sub(1)?;
                self.state.borrow().pages.get(&id)?.nodes.get(index).cloned().map(|selector| (node, selector))
            })
        };
        Some(match method {
            "Runtime.evaluate" => self.script(id, params["expression"].as_str()?),
            "Page.reload" => {
                self.show(id);
                json!({})
            }
            "Page.getNavigationHistory" => {
                let state = self.state.borrow();
                let page = state.pages.get(&id)?;
                let entries: Vec<Value> = page.entries.iter().map(|url| json!({"url": url})).collect();
                json!({"currentIndex": page.at, "entries": entries})
            }
            "DOM.enable" | "DOM.scrollIntoViewIfNeeded" | "Emulation.setFocusEmulationEnabled" => json!({}),
            "DOM.getDocument" => json!({"root": {"nodeId": 0}}),
            "DOM.querySelector" => {
                let selector = params["selector"].as_str()?;
                let mut state = self.state.borrow_mut();
                let page = state.pages.get_mut(&id)?;
                if page::element(&page.html, selector).is_none() {
                    return Some(json!({"nodeId": 0}));
                }
                page.nodes.push(selector.to_owned());
                json!({"nodeId": page.nodes.len()})
            }
            "DOM.getContentQuads" => {
                let (node, _) = node()?;
                let (top, bottom) = (node as f64 * NODE_SIDE, (node + 1) as f64 * NODE_SIDE);
                json!({"quads": [[0., top, NODE_SIDE, top, NODE_SIDE, bottom, 0., bottom]]})
            }
            "DOM.resolveNode" => json!({"object": {"objectId": node()?.0.to_string()}}),
            "Runtime.callFunctionOn" => {
                let (_, selector) = node()?;
                // A page behind the shown one takes its click from a script. The other call asks whether something
                // covers or disables the element, and nothing does.
                if params["functionDeclaration"].as_str() == Some(&openarc_core::agent::click_script()) {
                    self.click(id, &selector);
                }
                json!({"result": {"value": {}}})
            }
            "Input.dispatchMouseEvent" => {
                match params["type"].as_str()? {
                    "mousePressed" => self.send(PageEvent::Focused(id)),
                    "mouseReleased" => {
                        let index = (params["y"].as_f64()? / NODE_SIDE) as usize;
                        let selector = self.state.borrow().pages.get(&id)?.nodes.get(index.checked_sub(1)?).cloned()?;
                        self.click(id, &selector);
                    }
                    _ => {}
                }
                json!({})
            }
            _ => return None,
        })
    }
}

fn origin(url: &str) -> String {
    url.split('/').take(3).collect::<Vec<_>>().join("/")
}

impl PageEngine for Pages {
    fn name(&self) -> &'static str {
        "none"
    }

    unsafe fn create_page(&self, _parent: *mut c_void, _size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        Some(self.create(url, hidden, false))
    }

    /// Every page keeps nothing here, and no profile's pages see another's.
    unsafe fn create_page_in_profile(
        &self,
        _parent: *mut c_void,
        _size: (i32, i32),
        url: &str,
        hidden: bool,
        _profile_path: Option<&str>,
    ) -> Option<PageId> {
        Some(self.create(url, hidden, false))
    }

    unsafe fn create_private_page(&self, _parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        Some(self.create(url, hidden, false))
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    unsafe fn attach_page(&self, page: PageId, _parent: *mut c_void) -> bool {
        self.state.borrow().pages.contains_key(&page)
    }

    fn load(&self, page: PageId, url: &str) {
        self.visit(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        match command {
            PageCommand::Back => self.step(page, false),
            PageCommand::Forward => self.step(page, true),
            PageCommand::Reload => {
                let url = self.state.borrow().pages.get(&page).map(|page| page.url().to_owned()).unwrap_or_default();
                if !self.holds_back(page, Answered::Goes(url)) {
                    self.show(page);
                }
            }
            PageCommand::Stop => {
                let mut state = self.state.borrow_mut();
                let stopped = state.pages.get_mut(&page).is_some_and(|page| std::mem::take(&mut page.loading));
                drop(state);
                if stopped {
                    let (can_go_back, can_go_forward) = self.reach(page);
                    self.send(PageEvent::LoadingChanged { page, loading: false, can_go_back, can_go_forward });
                }
            }
        }
    }

    fn set_hidden(&self, id: PageId, hidden: bool) {
        let starts = {
            let mut state = self.state.borrow_mut();
            let Some(page) = state.pages.get_mut(&id) else { return };
            page.hidden = hidden;
            page.waits && !hidden
        };
        if starts {
            self.start(id);
        }
    }

    fn set_focus(&self, _page: PageId, _focus: bool) {}
    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {}

    fn close_asking(&self, page: PageId) -> bool {
        if !self.holds_back(page, Answered::Closes) {
            self.close(page);
        }
        true
    }

    fn close(&self, page: PageId) {
        if self.state.borrow_mut().pages.remove(&page).is_some() {
            self.send(PageEvent::Closed(page));
        }
    }

    fn find(&self, id: PageId, text: &str, forward: bool, find_next: bool) {
        let (matches, active) = {
            let mut state = self.state.borrow_mut();
            let Some(page) = state.pages.get_mut(&id) else { return };
            let words = text.to_lowercase();
            let matches = if words.is_empty() { 0 } else { page.text.to_lowercase().matches(&words).count() as i64 };
            let active = match &page.find {
                _ if matches == 0 => 0,
                // From the last match to the first and back.
                Some((before, active)) if find_next && *before == words => {
                    (active - 1 + if forward { 1 } else { -1 }).rem_euclid(matches) + 1
                }
                _ => 1,
            };
            page.find = Some((words, active));
            (matches, active)
        };
        self.send(PageEvent::FindResult { page: id, matches, active, final_update: true });
    }

    fn stop_finding(&self, page: PageId) {
        if let Some(page) = self.state.borrow_mut().pages.get_mut(&page) {
            page.find = None;
        }
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        let answered = self.state.borrow_mut().prompts.remove(&prompt);
        if let (Some((page, granted, denied)), Some(allowed)) = (answered, allowed) {
            self.send(PageEvent::TitleChanged(page, if allowed { granted } else { denied }.into()));
        }
    }

    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        let answered = self.state.borrow_mut().dialogs.remove(&dialog);
        let Some((page, then)) = answered else { return };
        self.send(PageEvent::DialogClosed { page, dialog });
        let disarm = || {
            if let Some(page) = self.state.borrow_mut().pages.get_mut(&page) {
                page.armed = false;
            }
        };
        match then {
            Answered::Asks(question, answer) if accepted => {
                self.ask(page, PageDialogKind::Prompt, question, answer, Answered::Says);
            }
            Answered::Asks(..) => self.send(PageEvent::TitleChanged(page, "Declined".into())),
            Answered::Says => {
                let name = text.filter(|_| accepted).unwrap_or_else(|| "nothing".to_owned());
                self.send(PageEvent::TitleChanged(page, format!("Confirmed {name}")));
            }
            Answered::Goes(url) if accepted => {
                disarm();
                let here = self.state.borrow().pages.get(&page).is_some_and(|page| page.url() == url);
                if here { self.show(page) } else { self.visit(page, &url) }
            }
            Answered::Closes if accepted => self.close(page),
            Answered::Closes => self.send(PageEvent::CloseKept(page)),
            Answered::Goes(_) => {}
        }
    }

    fn exit_fullscreen(&self, page: PageId) {
        self.send(PageEvent::FullscreenChanged { page, fullscreen: false });
        self.send(PageEvent::TitleChanged(page, "Fullscreen out".into()));
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        match action {
            MediaAction::Play => self.play(page, false),
            MediaAction::Pause => self.play(page, true),
            _ => {}
        }
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        let video = self.state.borrow().pages.get(&page).and_then(|page| page.media).is_some_and(|media| media.video);
        if video {
            self.send(PageEvent::PictureInPictureChanged { page, active });
        }
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        self.state.borrow().pages.get(&page).map_or(0., |page| page.zoom)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        if let Some(page) = self.state.borrow_mut().pages.get_mut(&page) {
            page.zoom = level;
        }
    }

    fn cancel_download(&self, id: u32) {
        let running = self.state.borrow_mut().downloads.remove(&id);
        if let Some(download) = running {
            self.send(PageEvent::DownloadUpdated(Download { state: DownloadState::Canceled, ..download }));
        }
    }

    fn accept_insecure_download(&self, id: u32) {
        let held = self.state.borrow_mut().downloads.remove(&id);
        if let Some(download) = held {
            let source = self.fixtures.join(page::file_name(&download.url));
            self.finish(Download { insecure: false, harmful: false, ..download }, &source);
        }
    }

    /// Of the shell's own scripts two have an answer: Instant Links', whose every search finds the same three sites,
    /// and the one that reads a page's language.
    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let answer = if script == instant_links::results_script(crate::ui::settings::prefs::search_engine()) {
            Some(json!(["https://first.example/", "https://second.example/", "https://third.example/"]))
        } else if script == openarc_core::translation::LANGUAGE_SAMPLE_SCRIPT {
            let state = self.state.borrow();
            state.pages.get(&page).map(|page| json!({"lang": page::language(&page.html), "text": page.text}))
        } else {
            None
        };
        done(answer.map(|answer| answer.to_string()));
    }

    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let params = serde_json::from_str(params).unwrap_or_default();
        done(self.answer(page, method, &params).map(|answer| answer.to_string()));
    }

    fn quit(&self) {
        self.state.borrow_mut().pages.clear();
        self.send(PageEvent::AllClosed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Check {
        pages: Pages,
        events: async_channel::Receiver<PageEvent>,
        folder: PathBuf,
    }

    impl Drop for Check {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.folder).ok();
        }
    }

    const SITE: &str = "http://check.localhost";

    impl Check {
        fn new() -> Self {
            let fixtures = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../script/gpui_shell/parity/pages"));
            let folder =
                std::env::temp_dir().join(format!("openarc-stand-in-pages-{}", openarc_core::sync::uuid::random()));
            let (sender, events) = async_channel::unbounded();
            let downloads = folder.clone();
            Self { pages: Pages::new(fixtures, move || downloads.clone(), sender), events, folder }
        }

        fn open(&self, file: &str) -> PageId {
            self.pages.create(&format!("{SITE}/{file}"), false, false)
        }

        fn events(&self) -> Vec<PageEvent> {
            std::iter::from_fn(|| self.events.try_recv().ok()).collect()
        }

        /// The last title the page took since the events were last read.
        fn title(&self) -> Option<String> {
            self.events().into_iter().rev().find_map(|event| match event {
                PageEvent::TitleChanged(_, title) => Some(title),
                _ => None,
            })
        }

        fn found(&self) -> Option<(i64, i64)> {
            self.events().into_iter().find_map(|event| match event {
                PageEvent::FindResult { matches, active, .. } => Some((active, matches)),
                _ => None,
            })
        }

        fn downloaded(&self) -> Vec<Download> {
            self.events()
                .into_iter()
                .filter_map(|event| match event {
                    PageEvent::DownloadUpdated(download) => Some(download),
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn a_page_goes_back_and_forward_and_a_new_address_drops_the_ones_ahead() {
        let check = Check::new();
        let page = check.open("red.html");
        assert_eq!(check.title().as_deref(), Some("Red"));
        check.pages.load(page, &format!("{SITE}/green.html"));
        assert_eq!(check.pages.reach(page), (true, false));
        check.events();
        check.pages.command(page, PageCommand::Back);
        assert_eq!(check.title().as_deref(), Some("Red"));
        assert_eq!(check.pages.reach(page), (false, true));
        // Nothing lies further back.
        check.pages.command(page, PageCommand::Back);
        assert!(check.events().is_empty());
        check.pages.load(page, &format!("{SITE}/blue.html"));
        assert_eq!(check.pages.reach(page), (true, false));
    }

    #[test]
    fn find_counts_the_words_and_goes_around() {
        let check = Check::new();
        let page = check.open("engine-permission.html");
        let words = check.pages.state.borrow().pages[&page].text.to_lowercase().matches('a').count() as i64;
        assert!(words > 1);
        check.events();
        check.pages.find(page, "A", true, false);
        assert_eq!(check.found(), Some((1, words)));
        check.pages.find(page, "a", true, true);
        assert_eq!(check.found(), Some((2, words)));
        check.pages.find(page, "a", false, true);
        check.events();
        check.pages.find(page, "a", false, true);
        assert_eq!(check.found(), Some((words, words)));
        check.pages.find(page, "no such words", true, false);
        assert_eq!(check.found(), Some((0, 0)));
    }

    #[test]
    fn a_page_learns_the_answer_to_its_question_once() {
        let check = Check::new();
        for (allowed, title) in [(true, "Location granted"), (false, "Location error 1")] {
            let page = check.open("engine-location.html");
            check.events();
            check.pages.click(page, "body");
            let asked = check.events().into_iter().find_map(|event| match event {
                PageEvent::PermissionRequested { prompt, origin, kinds, .. } => Some((prompt, origin, kinds)),
                _ => None,
            });
            let (prompt, origin, kinds) = asked.expect("the page asks");
            assert_eq!((origin.as_str(), kinds), (SITE, vec!["location".to_owned()]));
            check.pages.answer_permission(prompt, Some(allowed));
            assert_eq!(check.title().as_deref(), Some(title));
            check.pages.answer_permission(prompt, Some(!allowed));
            assert_eq!(check.title(), None);
        }
    }

    #[test]
    fn a_page_asks_once_more_when_it_was_told_to_go_on() {
        let check = Check::new();
        let page = check.open("engine-dialog.html");
        let asked = || {
            check.events().into_iter().find_map(|event| match event {
                PageEvent::DialogRequested { dialog, message, .. } => Some((dialog, message)),
                _ => None,
            })
        };
        check.pages.click(page, "body");
        let (dialog, message) = asked().unwrap();
        assert_eq!(message, "Keep going?");
        check.pages.answer_dialog(dialog, true, None);
        let (dialog, message) = asked().unwrap();
        assert_eq!(message, "Your name?");
        check.pages.answer_dialog(dialog, true, Some("Ada".into()));
        assert_eq!(check.title().as_deref(), Some("Confirmed Ada"));
    }

    #[test]
    fn an_armed_page_goes_only_when_told_to() {
        let check = Check::new();
        let page = check.open("engine-beforeunload.html");
        check.pages.click(page, "body");
        check.events();
        for (accepted, title) in [(false, None), (true, Some("Before unload"))] {
            check.pages.command(page, PageCommand::Reload);
            let dialog = check.events().into_iter().find_map(|event| match event {
                PageEvent::DialogRequested { dialog, kind: PageDialogKind::BeforeUnload, .. } => Some(dialog),
                _ => None,
            });
            check.pages.answer_dialog(dialog.unwrap(), accepted, None);
            assert_eq!(check.title().as_deref(), title);
        }
    }

    #[test]
    fn a_slow_page_loads_until_it_is_stopped_and_a_counting_one_counts() {
        let check = Check::new();
        let page = check.open("slow.html");
        let ends =
            || check.events().iter().any(|event| matches!(event, PageEvent::LoadingChanged { loading: false, .. }));
        assert!(!ends());
        check.pages.command(page, PageCommand::Stop);
        assert!(ends());
        let page = check.open("loads.html");
        assert_eq!(check.title().as_deref(), Some("Loads: 1"));
        check.pages.command(page, PageCommand::Reload);
        assert_eq!(check.title().as_deref(), Some("Loads: 2"));
    }

    #[test]
    fn media_behind_another_page_wait_until_they_are_shown() {
        let check = Check::new();
        let page = check.pages.create(&format!("{SITE}/audio.html"), true, false);
        assert_eq!(check.title().as_deref(), Some("Audio"));
        check.pages.set_hidden(page, false);
        assert_eq!(check.title().as_deref(), Some("Audio running"));
    }

    #[test]
    fn a_video_plays_on_load_and_pauses_when_asked() {
        let check = Check::new();
        let page = check.open("video.html");
        assert_eq!(check.title().as_deref(), Some("Video playing"));
        check.pages.control_media(page, MediaAction::Pause);
        assert_eq!(check.title().as_deref(), Some("Video paused"));
    }

    #[test]
    fn a_download_arrives_in_the_folder_and_its_new_page_goes_nowhere() {
        let check = Check::new();
        let page = check.open("archive.zip");
        let states: Vec<_> = check.downloaded().into_iter().map(|download| download.state).collect();
        assert_eq!(states, [DownloadState::InProgress, DownloadState::Complete]);
        let original = std::fs::read(check.pages.fixtures.join("archive.zip")).unwrap();
        assert_eq!(std::fs::read(check.folder.join("archive.zip")).unwrap(), original);
        let history = check.pages.answer(page, "Page.getNavigationHistory", &json!({})).unwrap();
        assert_eq!(history, json!({"currentIndex": 0, "entries": []}));
    }

    #[test]
    fn a_download_without_an_end_stops_when_cancelled() {
        let check = Check::new();
        check.open("download-slow.html");
        let started = check.downloaded();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].state, DownloadState::InProgress);
        check.pages.cancel_download(started[0].id);
        assert_eq!(check.downloaded()[0].state, DownloadState::Canceled);
        check.pages.cancel_download(started[0].id);
        assert!(check.downloaded().is_empty());
    }

    #[test]
    fn a_file_over_plain_http_or_a_harmful_one_waits_for_the_answer() {
        let check = Check::new();
        for (url, accepted) in [
            ("http://plain.example/archive.zip", true),
            ("http://plain.example/archive.zip", false),
            ("http://files.localhost/harmful.ini", true),
            ("http://plain.example/harmful.ini", false),
        ] {
            let file = page::file_name(url);
            check.pages.create(url, false, false);
            let held = check.downloaded();
            assert_eq!(held.len(), 1);
            assert_eq!(held[0].insecure, url.contains("plain.example"));
            assert_eq!(held[0].harmful, file == "harmful.ini");
            assert_eq!(held[0].state, DownloadState::InProgress);
            assert!(!check.folder.join(file).exists());
            if accepted {
                check.pages.accept_insecure_download(held[0].id);
                assert_eq!(check.downloaded()[0].state, DownloadState::Complete);
                std::fs::remove_file(check.folder.join(file)).unwrap();
            } else {
                check.pages.cancel_download(held[0].id);
                assert_eq!(check.downloaded()[0].state, DownloadState::Canceled);
            }
        }
    }

    #[test]
    fn a_script_the_pages_do_not_know_is_an_error() {
        let check = Check::new();
        let page = check.open("red.html");
        assert!(check.pages.script(page, "document.title").get("exceptionDetails").is_some());
        assert_eq!(check.pages.answer(page, "Network.enable", &json!({})), None);
    }
}
