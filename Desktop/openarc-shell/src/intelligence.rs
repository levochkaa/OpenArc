//! Apple Intelligence in the shell: the Mac app's own tasks (`openarc_native::intelligence`), with their requests and
//! answers as JSON, for Summarize, New Boost from Description, Notify Me and the Max features. Every task runs on the
//! model on this Mac; where there is none (Windows, Linux) each feature shows what happens without it, as the Mac app
//! does without Apple Intelligence.

use serde_json::Value;

pub use openarc_native::intelligence::{Availability, Stream, StreamEvent, availability, unavailable_message};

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
