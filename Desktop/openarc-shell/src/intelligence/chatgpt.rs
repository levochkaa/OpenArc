//! Max on the person's ChatGPT plan (docs/max.md): the Mac app's tasks (`openarc_core::max_chatgpt`) sent to OpenAI's
//! Responses API with the chat's Sign in with ChatGPT, read from the chat's `auth.json` and renewed there when it
//! expired, as the agent renews it. The model is the lightest of the plan's, chosen once a day and kept beside the
//! sign-in (`max-model.json`), never the chat's; background tasks are rate limited. Every request blocks: run them
//! off the main thread. `OPENARC_MAX_OPENAI_URL` sends them to a stand-in for checks.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use openarc_core::{
    chat::{
        files::{ChatFiles, Credential},
        sign_in,
    },
    max_chatgpt::{self as tasks, EventReader, Kind, ModelChoice, RateLimiter, StreamEvent as Event, TaskError},
};
use serde_json::Value;

use super::StreamEvent;
use crate::ui::settings::strings::t;

/// How often the sign-in is read again from disk, as features ask whether they can run while drawing.
const SIGN_IN_CHECK: Duration = Duration::from_secs(2);
/// A partial answer goes to the card at most this often.
const PARTIAL_INTERVAL: Duration = Duration::from_millis(100);

/// Why a task gave no answer.
#[derive(Debug)]
enum Failure {
    SignedOut,
    /// Rate limited: too many tasks lately.
    Limited,
    Task(TaskError),
    /// OpenAI answered with an error, and its reason.
    Answered(u16, Option<String>),
    /// The stream ended with OpenAI's reason.
    Stopped(String),
    Unreachable(String),
    Cancelled,
}

impl Failure {
    /// What the person reads, or `None` for the feature's own words.
    fn message(&self) -> Option<String> {
        match self {
            Failure::SignedOut => Some(t("browser.max.chatgpt.signed_out")),
            Failure::Task(TaskError::NoText) => Some(t("browser.max.ask_on_page.no_text")),
            Failure::Task(TaskError::EmptyBoost) => Some(super::text("browser.boost_description.empty")),
            Failure::Task(TaskError::Refused) => Some(super::text("browser.max.answer.refused")),
            Failure::Answered(status, reason) => {
                Some(reason.clone().unwrap_or_else(|| format!("OpenAI answered {status}.")))
            }
            Failure::Stopped(reason) => Some(reason.clone()),
            Failure::Unreachable(reason) => {
                log::info!("Max: no answer from OpenAI: {reason}");
                Some(t("browser.max.chatgpt.unreachable"))
            }
            Failure::Limited | Failure::Task(_) | Failure::Cancelled => None,
        }
    }
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64())
}

/// The API's address: OpenAI's, or a stand-in's for a check.
fn base_url() -> String {
    std::env::var("OPENARC_MAX_OPENAI_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| sign_in::RESOURCE.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

/// Whether the chat holds a ChatGPT sign-in, read again from disk every two seconds at most.
pub fn signed_in() -> bool {
    static CHECKED: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let Ok(mut checked) = CHECKED.lock() else { return false };
    match *checked {
        Some((at, signed_in)) if at.elapsed() < SIGN_IN_CHECK => signed_in,
        _ => {
            let signed_in = crate::chat::files().is_signed_in();
            *checked = Some((Instant::now(), signed_in));
            signed_in
        }
    }
}

static MODEL: Mutex<Option<ModelChoice>> = Mutex::new(None);

/// The model chosen last, if any.
pub fn chosen_model() -> Option<String> {
    let mut model = MODEL.lock().ok()?;
    if model.is_none() {
        *model = Some(read_choice(&crate::chat::files()));
    }
    model.as_ref()?.model.clone()
}

fn read_choice(files: &ChatFiles) -> ModelChoice {
    std::fs::read_to_string(files.max_model_file()).map(|text| ModelChoice::from_json(&text)).unwrap_or_default()
}

fn save_choice(files: &ChatFiles, choice: &ModelChoice) {
    let _ = openarc_core::chat::files::write_atomically(&files.max_model_file(), choice.to_json().as_bytes());
}

/// The plan's models, or `None` when the list does not load.
fn plan_models(token: &str) -> Option<Vec<String>> {
    let authorization = format!("Bearer {token}");
    let (status, body) = openarc_native::request(
        "GET",
        &format!("{}/models", base_url()),
        &[("Authorization", &authorization), ("Accept", "application/json")],
        None,
    )?;
    let ids = tasks::model_ids(&String::from_utf8_lossy(&body));
    ((200..300).contains(&status) && !ids.is_empty()).then_some(ids)
}

/// The model for a task: the choice of the last day, or the lightest of the plan's list read again.
fn model(files: &ChatFiles, token: &str) -> String {
    let mut model = MODEL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let choice = model.get_or_insert_with(|| read_choice(files));
    if !choice.is_current(now()) {
        let ids = plan_models(token);
        choice.choose(ids.as_deref(), now());
        log::info!(
            "Max: {} from the plan's {} models",
            choice.model.as_deref().unwrap_or("-"),
            ids.map_or(0, |ids| ids.len())
        );
        save_choice(files, choice);
    }
    choice.model.clone().unwrap_or_else(|| tasks::FALLBACK_MODELS[0].to_owned())
}

/// The model answered it is not the plan's: the next lightest is chosen.
fn model_failed(files: &ChatFiles, token: &str) {
    let mut model = MODEL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let choice = model.get_or_insert_with(|| read_choice(files));
    let ids = plan_models(token);
    choice.model_failed(ids.as_deref(), now());
    log::info!("Max: the model failed, now {}", choice.model.as_deref().unwrap_or("-"));
    save_choice(files, choice);
}

/// A working access token: the stored one, or one renewed with the refresh token (`renew`, or when it expired).
fn token(files: &ChatFiles, renew: bool) -> Result<String, Failure> {
    let credential = files.credential().ok_or(Failure::SignedOut)?;
    if !renew && credential.is_fresh(now() + 30.) {
        return Ok(credential.access);
    }
    // One renewal at a time: a refresh token serves once, and tasks run side by side.
    static RENEWING: Mutex<()> = Mutex::new(());
    let _renewing = RENEWING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let current = files.credential().ok_or(Failure::SignedOut)?;
    if current.refresh != credential.refresh && current.is_fresh(now() + 30.) {
        // Another task, or the chat's agent, renewed it meanwhile.
        return Ok(current.access);
    }
    renewed(files, &current).map(|credential| credential.access)
}

fn renewed(files: &ChatFiles, credential: &Credential) -> Result<Credential, Failure> {
    if credential.client_id.is_empty() {
        return Err(Failure::SignedOut);
    }
    let body = sign_in::refresh_request_body(&credential.refresh, &credential.client_id);
    let answer = openarc_native::request(
        "POST",
        &crate::chat::token_url(),
        &[("Accept", "application/json"), ("Content-Type", "application/x-www-form-urlencoded")],
        Some(body.as_bytes()),
    );
    let text = match answer {
        None => return Err(Failure::Unreachable("no answer to the token request".into())),
        Some((status, body)) if (200..300).contains(&status) => String::from_utf8_lossy(&body).into_owned(),
        Some((400 | 401 | 403, _)) => return Err(Failure::SignedOut),
        Some((status, body)) => {
            return Err(Failure::Answered(status, tasks::error_message(&String::from_utf8_lossy(&body))));
        }
    };
    let stored = sign_in::credential(&text, &credential.client_id, now()).map_err(|_| Failure::SignedOut)?;
    match files.save_renewed_credential(&credential.refresh, stored) {
        Ok(Some(kept)) => Ok(kept),
        _ => Err(Failure::SignedOut),
    }
}

/// Whether a task of this kind may run now.
fn allowed(kind: Kind) -> bool {
    static LIMITS: Mutex<Option<(RateLimiter, RateLimiter)>> = Mutex::new(None);
    let mut limits = LIMITS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (asked, background) = limits.get_or_insert_with(|| (RateLimiter::asked(), RateLimiter::background()));
    match kind {
        Kind::Asked => asked.allow(now()),
        Kind::Background => background.allow(now()),
    }
}

/// Sends a prompt and reads the answer's text as it streams, handing what is written so far to `written`.
fn complete(prompt: &tasks::Prompt, stopped: &AtomicBool, written: &mut dyn FnMut(&str)) -> Result<String, Failure> {
    let files = crate::chat::files();
    let mut token = token(&files, false)?;
    let (mut renewed_once, mut switched_model) = (false, false);
    loop {
        let model = model(&files, &token);
        let body = tasks::responses_body(&model, prompt).to_string();
        let authorization = format!("Bearer {token}");
        let mut reader = EventReader::default();
        let (mut text, mut raw) = (String::new(), Vec::new());
        let (mut events, mut refused, mut failed) = (0, false, None);
        let mut handle = |event: Event, text: &mut String| {
            events += 1;
            match event {
                Event::Delta(delta) => {
                    text.push_str(&delta);
                    written(text);
                }
                Event::Refused => refused = true,
                Event::Failed(reason) => failed = Some(reason),
                Event::Completed => {}
            }
        };
        let status = openarc_native::stream_request(
            "POST",
            &format!("{}/responses", base_url()),
            &[("Authorization", &authorization), ("Content-Type", "application/json"), ("Accept", "text/event-stream")],
            Some(body.as_bytes()),
            &mut |status, bytes| {
                if stopped.load(Ordering::Relaxed) {
                    return false;
                }
                if raw.len() < 1 << 20 {
                    raw.extend_from_slice(bytes);
                }
                if (200..300).contains(&status) {
                    for event in reader.push(bytes) {
                        handle(event, &mut text);
                    }
                }
                true
            },
        );
        if stopped.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        let status = status.map_err(Failure::Unreachable)?;
        let raw = String::from_utf8_lossy(&raw).into_owned();
        if (200..300).contains(&status) {
            for event in reader.finish() {
                handle(event, &mut text);
            }
        }
        match status {
            401 if !renewed_once => {
                renewed_once = true;
                token = self::token(&files, true)?;
            }
            401 => return Err(Failure::SignedOut),
            status if !switched_model && tasks::is_model_error(status, &raw) => {
                switched_model = true;
                model_failed(&files, &token);
            }
            200..=299 => {
                if refused {
                    return Err(Failure::Task(TaskError::Refused));
                }
                if let Some(reason) = failed {
                    return Err(Failure::Stopped(reason));
                }
                // An answer that came whole rather than as events.
                if events == 0 {
                    text = tasks::output_text(&raw).unwrap_or_default();
                }
                return Ok(text);
            }
            status => {
                log::info!("Max: OpenAI answered {status}");
                return Err(Failure::Answered(status, tasks::error_message(&raw)));
            }
        }
    }
}

/// Runs a task that answers at once: the answer the Mac app's bridge gives, or why there is none.
pub fn run(task: &str, request: &Value) -> Result<Value, Option<String>> {
    let result = (|| {
        let kind = tasks::kind(task).ok_or(Failure::Task(TaskError::BadRequest))?;
        let prompt = tasks::prompt(task, request).map_err(Failure::Task)?;
        if !allowed(kind) {
            return Err(Failure::Limited);
        }
        let text = complete(&prompt, &AtomicBool::new(false), &mut |_| {})?;
        tasks::answer(task, request, &text).map_err(Failure::Task)
    })();
    result.map_err(|failure| {
        log::info!("Max: {task}: {failure:?}");
        failure.message()
    })
}

/// Runs a task whose text streams, sending what is written so far, then the end, until `stopped`.
pub fn stream(task: &str, request: &Value, stopped: &AtomicBool, events: &async_channel::Sender<StreamEvent>) {
    let result = (|| {
        let prompt = tasks::stream_prompt(task, request).map_err(Failure::Task)?;
        if !allowed(Kind::Asked) {
            return Err(Failure::Limited);
        }
        let mut sent = Instant::now() - PARTIAL_INTERVAL;
        complete(&prompt, stopped, &mut |text| {
            if sent.elapsed() >= PARTIAL_INTERVAL {
                sent = Instant::now();
                let _ = events.try_send(StreamEvent::Partial(tasks::cleaned_stream(task, text)));
            }
        })
    })();
    match result {
        Ok(text) => {
            let _ = events.try_send(StreamEvent::Partial(tasks::cleaned_stream(task, &text)));
            let _ = events.try_send(StreamEvent::Finished(None));
        }
        Err(Failure::Cancelled) => {}
        Err(failure) => {
            log::info!("Max: {task}: {failure:?}");
            let message = failure.message().unwrap_or_else(super::failure_message);
            let _ = events.try_send(StreamEvent::Finished(Some(message)));
        }
    }
}
