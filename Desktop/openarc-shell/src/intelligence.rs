//! The model behind Summarize, New Boost from Description, Notify Me and the Max features, with the Mac app's tasks:
//! their requests and answers as JSON, whichever model writes them. Two serve:
//!
//! - Apple Intelligence on the Mac: the Mac app's own tasks on the model on this Mac (`openarc_native::intelligence`).
//! - The person's ChatGPT plan, signed in as in the chat (`chatgpt`, docs/max.md): the same prompts on a light model
//!   of the plan, through OpenAI's Responses API. Windows and Linux always use it; on the Mac Settings ▸ Max picks it.
//!
//! Where the chosen model cannot answer (Apple Intelligence off, no sign-in) each feature shows what happens without
//! it, as the Mac app does.

mod chatgpt;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use gpui::App;
use serde_json::Value;

pub use openarc_native::intelligence::{InputEvent, StreamEvent, shift_down, watch_input};

use crate::ui::settings::{
    prefs,
    strings::{current_language, t},
};

/// Which model Max uses on the Mac (`apple` or `chatGPT`); Windows and Linux have only ChatGPT.
pub const PROVIDER_KEY: &str = "browser.settings.maxProvider";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Apple Intelligence, on this Mac.
    Apple,
    /// The person's ChatGPT plan.
    ChatGPT,
}

/// Whether this system can have Apple Intelligence: macOS 26 and later. Elsewhere Max runs only on ChatGPT.
pub fn apple_possible() -> bool {
    #[cfg(target_os = "macos")]
    return crate::platform::system_version()
        .is_none_or(|system| system >= openarc_core::system_requirements::CoreSystemVersion::new(26, 0, 0));
    #[cfg(not(target_os = "macos"))]
    false
}

/// The model Max uses now.
pub fn provider() -> Provider {
    if !apple_possible() {
        return Provider::ChatGPT;
    }
    match prefs::choice(PROVIDER_KEY, &["apple", "chatGPT"], "apple") {
        "chatGPT" => Provider::ChatGPT,
        _ => Provider::Apple,
    }
}

pub fn set_provider(provider: Provider) {
    prefs::set_text(PROVIDER_KEY, Some(if provider == Provider::ChatGPT { "chatGPT" } else { "apple" }));
}

/// Whether the model can answer now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    /// Apple Intelligence is off in System Settings.
    NotEnabled,
    /// Apple Intelligence is still downloading or getting ready.
    NotReady,
    /// This Mac cannot run Apple Intelligence.
    NotEligible,
    /// No Apple Intelligence here: a shell outside the Mac app.
    Unsupported,
    /// ChatGPT: nobody signed in.
    SignedOut,
}

/// Whether the chosen model can answer now; asked each time, as Apple Intelligence or the sign-in can change
/// meanwhile.
pub fn availability() -> Availability {
    use openarc_native::intelligence::Availability as Apple;
    match provider() {
        // The same on every computer.
        _ if crate::WINDOWLESS => Availability::Available,
        Provider::ChatGPT if chatgpt::signed_in() => Availability::Available,
        Provider::ChatGPT => Availability::SignedOut,
        Provider::Apple => match openarc_native::intelligence::availability() {
            Apple::Available => Availability::Available,
            Apple::NotEnabled => Availability::NotEnabled,
            Apple::NotReady => Availability::NotReady,
            Apple::NotEligible => Availability::NotEligible,
            Apple::Unsupported => Availability::Unsupported,
        },
    }
}

/// The model is there and ready.
pub fn is_available() -> bool {
    availability() == Availability::Available
}

/// What Settings and the sheets say while the model cannot run; `None` while it can.
pub fn unavailable_message() -> Option<String> {
    match availability() {
        Availability::Available => None,
        Availability::SignedOut => Some(t("browser.max.chatgpt.signed_out")),
        Availability::Unsupported => Some(t("browser.max.unavailable.not_eligible")),
        _ => openarc_native::intelligence::unavailable_message(),
    }
}

/// Whether what the model reads stays on this computer: incognito windows send nothing anywhere else.
pub fn stays_on_device() -> bool {
    provider() == Provider::Apple
}

/// The text of `key` in the words of the model in use: `key.chatgpt` beside it names ChatGPT instead of Apple
/// Intelligence.
pub fn text(key: &str) -> String {
    if provider() == Provider::ChatGPT {
        let chatgpt = format!("{key}.chatgpt");
        let text = t(&chatgpt);
        if text != chatgpt {
            return text;
        }
    }
    t(key)
}

/// The model ChatGPT tasks use, once one was chosen; for the checks' control file.
pub fn chosen_model() -> Option<String> {
    (provider() == Provider::ChatGPT).then(chatgpt::chosen_model).flatten()
}

/// The last summary Summarize wrote in full, for the checks' control file.
pub fn last_summary() -> Option<String> {
    LAST_SUMMARY.lock().ok().and_then(|summary| summary.clone())
}

static LAST_SUMMARY: Mutex<Option<String>> = Mutex::new(None);

/// Runs `task` and waits for its answer: the answer, or why there is none. It blocks: run it off the main thread
/// (which delivers Apple Intelligence's answer).
pub fn ask_blocking(task: &str, request: &Value) -> Result<Value, Option<String>> {
    #[cfg(feature = "ui-check")]
    if crate::WINDOWLESS {
        return crate::stand_in_model::answer(task, request);
    }
    if provider() == Provider::ChatGPT {
        return chatgpt::run(task, request);
    }
    let answer = openarc_native::intelligence::run_blocking(task, &request.to_string())?;
    serde_json::from_str(&answer).map_err(|_| None)
}

/// Runs `task`; the answer, or why there is none, comes on the main thread.
pub async fn ask(task: &str, request: &Value) -> Result<Value, Option<String>> {
    #[cfg(feature = "ui-check")]
    if crate::WINDOWLESS {
        return crate::stand_in_model::answer(task, request);
    }
    if provider() == Provider::ChatGPT {
        let (sender, receiver) = async_channel::bounded(1);
        let (task, request) = (task.to_owned(), request.clone());
        std::thread::spawn(move || {
            let _ = sender.try_send(chatgpt::run(&task, &request));
        });
        return receiver.recv().await.unwrap_or(Err(None));
    }
    let (sender, receiver) = async_channel::bounded(1);
    openarc_native::intelligence::run(task, &request.to_string(), move |answer| {
        let _ = sender.try_send(answer);
    });
    let answer = receiver.recv().await.unwrap_or(Err(None))?;
    serde_json::from_str(&answer).map_err(|_| None)
}

/// A streamed answer; dropping it stops the model.
pub struct Stream {
    _apple: Option<openarc_native::intelligence::Stream>,
    stopped: Option<Arc<AtomicBool>>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(stopped) = &self.stopped {
            stopped.store(true, Ordering::Relaxed);
        }
    }
}

/// Streams the text `task` writes for `request` to `event`, on the main thread: `Partial`s, then one `Finished`.
/// `None` where there is no model. Call it on the main thread.
fn stream(task: &str, request: Value, mut event: impl FnMut(StreamEvent) + 'static, cx: &App) -> Option<Stream> {
    #[cfg(feature = "ui-check")]
    if crate::WINDOWLESS {
        let text = crate::stand_in_model::text(task, &request);
        cx.spawn(async move |_| {
            event(StreamEvent::Partial(text));
            event(StreamEvent::Finished(None));
        })
        .detach();
        return Some(Stream { _apple: None, stopped: None });
    }
    if provider() == Provider::Apple {
        let apple = openarc_native::intelligence::stream(task, &request.to_string(), event)?;
        return Some(Stream { _apple: Some(apple), stopped: None });
    }
    if !chatgpt::signed_in() {
        return None;
    }
    let stopped = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = async_channel::unbounded::<StreamEvent>();
    {
        let (task, stopped) = (task.to_owned(), stopped.clone());
        std::thread::spawn(move || chatgpt::stream(&task, &request, &stopped, &sender));
    }
    let shown = stopped.clone();
    cx.spawn(async move |_| {
        while let Ok(next) = receiver.recv().await {
            if shown.load(Ordering::Relaxed) {
                break;
            }
            let finished = matches!(next, StreamEvent::Finished(_));
            event(next);
            if finished {
                break;
            }
        }
    })
    .detach();
    Some(Stream { _apple: None, stopped: Some(stopped) })
}

/// Notify Me: what to tell the person about a watched page whose text changed, or `None` when what they wait for did
/// not happen. Without the model any change is told. It blocks: run it off the main thread.
pub fn page_watch_verdict(condition: &str, previous: &str, current: &str) -> Option<String> {
    if !is_available() {
        return Some(crate::page_watches::changed());
    }
    let request = serde_json::json!({ "condition": condition, "previous": previous, "current": current });
    ask_blocking("pageWatchVerdict", &request)
        .ok()
        .and_then(|answer| answer.get("message").and_then(Value::as_str).map(str::to_owned))
}

/// A Boost the model wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct WrittenBoost {
    pub name: String,
    pub css: String,
    pub java_script: String,
}

/// New Boost from Description: the Boost for `request` on `host`, from the page's outline.
pub async fn write_boost(request: &str, host: &str, outline: Option<String>) -> Result<WrittenBoost, Option<String>> {
    let answer = ask("boost", &serde_json::json!({ "request": request, "host": host, "outline": outline })).await?;
    let text = |key: &str| answer.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok(WrittenBoost { name: text("name"), css: text("css"), java_script: text("javaScript") })
}

/// The script New Boost from Description reads the page's outline with, as the Mac app runs it.
pub fn boost_outline_script() -> Option<String> {
    match provider() {
        Provider::Apple => openarc_native::intelligence::script("boostOutline"),
        Provider::ChatGPT => Some(openarc_core::max_chatgpt::BOOST_OUTLINE_SCRIPT.to_owned()),
    }
}

/// Streams the summary of a page's `text` in the app's language (Summarize). Call it on the main thread.
pub fn stream_summary(
    title: Option<&str>,
    text: &str,
    mut event: impl FnMut(StreamEvent) + 'static,
    cx: &App,
) -> Option<Stream> {
    let mut written = String::new();
    let (code, language) = current_language();
    stream(
        "summary",
        serde_json::json!({ "title": title, "text": text, "language": language, "languageCode": code }),
        move |next| {
            match &next {
                StreamEvent::Partial(text) => written.clone_from(text),
                StreamEvent::Finished(None) => {
                    if let Ok(mut summary) = LAST_SUMMARY.lock() {
                        *summary = Some(written.clone());
                    }
                }
                StreamEvent::Finished(Some(_)) => {}
            }
            event(next);
        },
        cx,
    )
}

/// Streams the answer to a question about a page's `text` (Ask on Page). Call it on the main thread.
pub fn stream_page_answer(
    question: &str,
    title: Option<&str>,
    text: &str,
    event: impl FnMut(StreamEvent) + 'static,
    cx: &App,
) -> Option<Stream> {
    stream("askOnPage", serde_json::json!({ "question": question, "title": title, "text": text }), event, cx)
}

/// The Mac app's message for a task that failed without one of its own.
pub fn failure_message() -> String {
    text("browser.max.answer.failed")
}

/// Tidy Tabs: headings for Today tabs, each a name and the places of its tabs in `tabs` (title, host).
pub async fn tidy_tabs(tabs: &[(String, String)]) -> Result<Vec<(String, Vec<usize>)>, Option<String>> {
    let tabs: Vec<Value> =
        tabs.iter().map(|(title, host)| serde_json::json!({ "title": title, "host": host })).collect();
    let answer = ask("tidyTabs", &serde_json::json!({ "tabs": tabs })).await?;
    let groups = answer.get("groups").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(groups
        .iter()
        .filter_map(|group| {
            let name = group.get("name")?.as_str()?.to_owned();
            let tabs =
                group.get("tabs")?.as_array()?.iter().filter_map(Value::as_u64).map(|tab| tab as usize).collect();
            Some((name, tabs))
        })
        .collect())
}

/// Tidy Tab Titles: a shorter title for a newly pinned tab, or `None` to keep the page's own.
pub async fn tidy_title(title: &str, url: &str) -> Result<Option<String>, Option<String>> {
    let answer = ask("tidyTitle", &serde_json::json!({ "title": title, "url": url })).await?;
    Ok(answer.get("title").and_then(Value::as_str).map(str::to_owned).filter(|title| !title.is_empty()))
}

/// Tidy Downloads: a clearer name for a finished download, keeping its extension, or `None` to keep it.
pub async fn tidy_download_name(
    file_name: &str,
    source_url: &str,
    page_title: Option<&str>,
) -> Result<Option<String>, Option<String>> {
    let request = serde_json::json!({ "fileName": file_name, "sourceURL": source_url, "pageTitle": page_title });
    let answer = ask("tidyDownloadName", &request).await?;
    Ok(answer.get("name").and_then(Value::as_str).map(str::to_owned).filter(|name| !name.is_empty()))
}

/// A 5-Second Preview's summary of a page's HTML: the page's title, its main point and a few facts.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkSummary {
    pub title: Option<String>,
    pub headline: String,
    pub points: Vec<String>,
}

pub async fn link_summary(url: &str, html: &str) -> Result<LinkSummary, Option<String>> {
    let (code, language) = current_language();
    let request = serde_json::json!({ "url": url, "html": html, "language": language, "languageCode": code });
    let answer = ask("linkSummary", &request).await?;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Ok(LinkSummary {
        title: answer.get("title").and_then(text).filter(|title| !title.is_empty()),
        headline: answer.get("headline").and_then(text).unwrap_or_default(),
        points: answer
            .get("points")
            .and_then(Value::as_array)
            .map(|points| points.iter().filter_map(text).collect())
            .unwrap_or_default(),
    })
}

/// How Instant Links opens what a search asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstantLinksLayout {
    Tabs,
    Split,
    Folder,
}

/// Instant Links' plan for typed text: the searches, how many results of each open, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct InstantLinksPlan {
    pub searches: Vec<String>,
    pub results_per_search: usize,
    pub layout: InstantLinksLayout,
    pub folder_name: String,
}

impl InstantLinksPlan {
    /// One search for the text, its top result in a tab: what happens without the model's plan.
    pub fn single(query: &str) -> Self {
        Self {
            searches: vec![query.to_owned()],
            results_per_search: 1,
            layout: InstantLinksLayout::Tabs,
            folder_name: String::new(),
        }
    }
}

pub async fn instant_links_plan(query: &str) -> Result<InstantLinksPlan, Option<String>> {
    let answer = ask("instantLinks", &serde_json::json!({ "query": query })).await?;
    let searches: Vec<String> = answer
        .get("searches")
        .and_then(Value::as_array)
        .map(|searches| searches.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if searches.is_empty() {
        return Err(None);
    }
    Ok(InstantLinksPlan {
        searches,
        results_per_search: answer.get("resultsPerSearch").and_then(Value::as_u64).unwrap_or(1).max(1) as usize,
        layout: match answer.get("layout").and_then(Value::as_str) {
            Some("split") => InstantLinksLayout::Split,
            Some("folder") => InstantLinksLayout::Folder,
            _ => InstantLinksLayout::Tabs,
        },
        folder_name: answer.get("folderName").and_then(Value::as_str).unwrap_or_default().to_owned(),
    })
}
