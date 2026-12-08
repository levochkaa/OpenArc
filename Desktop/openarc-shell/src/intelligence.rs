//! Apple Intelligence in the shell: the Mac app's own tasks (`openarc_native::intelligence`), with their requests and
//! answers as JSON, for Summarize, New Boost from Description, Notify Me and the Max features. Every task runs on the
//! model on this Mac; where there is none (Windows, Linux) each feature shows what happens without it, as the Mac app
//! does without Apple Intelligence.

use serde_json::Value;

pub use openarc_native::intelligence::{
    Availability, InputEvent, Stream, StreamEvent, availability, shift_down, unavailable_message, watch_input,
};

/// The model is there and ready.
pub fn is_available() -> bool {
    availability().is_available()
}

/// Runs `task` and waits for its answer, off the main thread (which delivers it): the answer, or why there is none.
pub fn ask_blocking(task: &str, request: &Value) -> Result<Value, Option<String>> {
    let answer = openarc_native::intelligence::run_blocking(task, &request.to_string())?;
    serde_json::from_str(&answer).map_err(|_| None)
}

/// Runs `task`; the answer, or why there is none, comes on the main thread.
pub async fn ask(task: &str, request: &Value) -> Result<Value, Option<String>> {
    let (sender, receiver) = async_channel::bounded(1);
    openarc_native::intelligence::run(task, &request.to_string(), move |answer| {
        let _ = sender.try_send(answer);
    });
    let answer = receiver.recv().await.unwrap_or(Err(None))?;
    serde_json::from_str(&answer).map_err(|_| None)
}

/// Notify Me: what to tell the person about a watched page whose text changed, or `None` when what they wait for did
/// not happen. Without the model any change is told. It blocks: run it off the main thread.
pub fn page_watch_verdict(condition: &str, previous: &str, current: &str) -> Option<String> {
    if availability() == Availability::Unsupported {
        return Some(crate::page_watches::CHANGED.to_owned());
    }
    let request = serde_json::json!({ "condition": condition, "previous": previous, "current": current });
    ask_blocking("pageWatchVerdict", &request)
        .ok()
        .and_then(|answer| answer.get("message").and_then(Value::as_str).map(str::to_owned))
}

/// A Boost Apple Intelligence wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct WrittenBoost {
    pub name: String,
    pub css: String,
    pub java_script: String,
}

/// New Boost from Description: the Boost for `request` on `host`, from the page's outline.
pub async fn write_boost(request: &str, host: &str, outline: Option<String>) -> Result<WrittenBoost, Option<String>> {
    let answer =
        ask("boost", &serde_json::json!({ "request": request, "host": host, "outline": outline })).await?;
    let text = |key: &str| answer.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok(WrittenBoost { name: text("name"), css: text("css"), java_script: text("javaScript") })
}

/// The script New Boost from Description reads the page's outline with.
pub fn boost_outline_script() -> Option<String> {
    openarc_native::intelligence::script("boostOutline")
}

/// Streams the summary of a page's `text` (Summarize). Call it on the main thread.
pub fn stream_summary(title: Option<&str>, text: &str, event: impl FnMut(StreamEvent) + 'static) -> Option<Stream> {
    openarc_native::intelligence::stream(
        "summary",
        &serde_json::json!({ "title": title, "text": text }).to_string(),
        event,
    )
}

/// Streams the answer to a question about a page's `text` (Ask on Page). Call it on the main thread.
pub fn stream_page_answer(
    question: &str,
    title: Option<&str>,
    text: &str,
    event: impl FnMut(StreamEvent) + 'static,
) -> Option<Stream> {
    openarc_native::intelligence::stream(
        "askOnPage",
        &serde_json::json!({ "question": question, "title": title, "text": text }).to_string(),
        event,
    )
}

/// The Mac app's message for a task that failed without one of its own.
pub fn failure_message() -> String {
    crate::ui::settings::strings::t("browser.max.answer.failed")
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
    let answer = ask("linkSummary", &serde_json::json!({ "url": url, "html": html })).await?;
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
