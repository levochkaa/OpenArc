//! `openarc settings` and `openarc chat`: OpenArc's own settings and chats, without its interface.

use std::time::Duration;

use gpui::{App, AsyncApp, WindowHandle};
use openarc_core::chat::transcript::{Item, Text};
use serde_json::{Value, json};

use super::{Answer, Caller, Params, flag, required, sleep, text, ui};
use crate::clock::Instant;
use crate::{
    chat::{self, Chats, SessionState},
    ui::{
        settings::{registry, t},
        window::{BrowserWindow, windows},
    },
};

/// How long `chat send --wait` waits for the answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(600);
/// How long a sent message takes to show in its chat, which starts the agent first.
const SEND_LIMIT: Duration = Duration::from_secs(60);
const POLL_MS: u64 = 50;

fn owner(cx: &App) -> Result<WindowHandle<BrowserWindow>, String> {
    windows::agent_windows(cx).first().copied().ok_or_else(|| "OpenArc has no window open.".to_owned())
}

pub(super) fn settings(cx: &AsyncApp, method: &str, params: &Params) -> Answer {
    cx.update(|cx| {
        let owner = owner(cx)?;
        match method {
            "settings.list" => registry::list(owner, text(params, "query"), cx),
            "settings.get" => registry::get(owner, required(params, "key")?, cx),
            "settings.set" => {
                let (key, value) = (required(params, "key")?, required(params, "value")?);
                ui::as_agent(|| registry::set(owner, key, value, !ui::tests_protected(), cx))
            }
            _ => Err(format!("Unknown command {}. Run `openarc settings help`.", method.replace('.', " "))),
        }
    })
}

pub(super) async fn chats(cx: &AsyncApp, method: &str, params: &Params, caller: Option<&Caller>) -> Answer {
    // The chat's agent would write to itself.
    if caller.is_some_and(|caller| caller.key == "chat") {
        return Err("This chat can't start or write to chats.".into());
    }
    if !cx.update(|cx| crate::ui::chat::available(cx)) {
        return Err("The chat is not available here.".into());
    }
    match method {
        "chat.list" => Ok(cx.update(|cx| {
            let chats = cx.global::<Chats>();
            let list: Vec<Value> = chats
                .chats
                .iter()
                .map(|chat| {
                    let running = chats.session(&chat.id).is_some_and(|session| session.transcript.is_running);
                    json!({"id": chat.id, "title": chat.title, "running": running})
                })
                .collect();
            json!({"chats": list})
        })),
        "chat.new" => {
            ready(cx)?;
            let id = chat::new_chat();
            LATEST.set(Some(id.clone()));
            match text(params, "text") {
                Some(message) => send(cx, &id, message, flag(params, "wait")).await,
                None => {
                    cx.update(|cx| chat::start(&id, cx));
                    Ok(json!({"chat": id}))
                }
            }
        }
        "chat.send" => {
            ready(cx)?;
            let id = match text(params, "chat") {
                None if cx.update(|cx| latest(cx)).is_none() => chat::new_chat(),
                chat => chosen(cx, chat)?,
            };
            LATEST.set(Some(id.clone()));
            send(cx, &id, required(params, "text")?, flag(params, "wait")).await
        }
        "chat.read" => {
            let id = chosen(cx, text(params, "chat"))?;
            cx.update(|cx| chat::start(&id, cx));
            until(cx, SEND_LIMIT, |cx| {
                let state = cx.global::<Chats>().session(&id).map(|session| session.state.clone());
                matches!(state, Some(SessionState::Ready | SessionState::Failed(_))).then_some(())
            })
            .await;
            Ok(cx.update(|cx| messages(&id, 0, cx)))
        }
        _ => Err(format!("Unknown command {}. Run `openarc chat help`.", method.replace('.', " "))),
    }
}

fn ready(cx: &AsyncApp) -> Result<(), String> {
    cx.update(|cx| {
        let chats = cx.global::<Chats>();
        if !chats.is_installed() {
            Err("The chat's agent is not installed: the person sets it up in the chat.".into())
        } else if !chats.is_signed_in() {
            Err("Nobody signed in to the chat: the person does it in the chat.".into())
        } else {
            Ok(())
        }
    })
}

thread_local! {
    /// The chat a command last started or wrote to: a new one is in no list until its first message.
    static LATEST: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The chat a command without one means.
fn latest(cx: &App) -> Option<String> {
    let chats = cx.global::<Chats>();
    LATEST
        .with_borrow(Clone::clone)
        .filter(|id| chats.chat(id).is_some() || chats.session(id).is_some())
        .or_else(|| chats.chats.iter().max_by(|a, b| a.updated_at.total_cmp(&b.updated_at)).map(|chat| chat.id.clone()))
}

/// The chat named, or the latest.
fn chosen(cx: &AsyncApp, id: Option<&str>) -> Result<String, String> {
    cx.update(|cx| {
        let chats = cx.global::<Chats>();
        match id {
            Some(id) if chats.chat(id).is_some() || chats.session(id).is_some() => Ok(id.to_owned()),
            Some(id) => Err(format!("No chat {id}. `openarc chat list` shows them.")),
            None => latest(cx).ok_or_else(|| "No chats yet: `openarc chat new` starts one.".to_owned()),
        }
    })
}

/// Reads until `found` answers or `limit` passes.
async fn until<T>(cx: &AsyncApp, limit: Duration, found: impl Fn(&App) -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(answer) = cx.update(|cx| found(cx)) {
            return Some(answer);
        }
        if start.elapsed() >= limit {
            return None;
        }
        sleep(cx, POLL_MS).await;
    }
}

async fn send(cx: &AsyncApp, id: &str, message: &str, wait: bool) -> Answer {
    let shown = |cx: &App| cx.global::<Chats>().session(id).map_or(0, |session| session.transcript.items.len());
    cx.update(|cx| chat::start(id, cx));
    // The chat's stored messages come in as its agent starts; what is sent goes after them.
    let started = until(cx, SEND_LIMIT, |cx| match &cx.global::<Chats>().session(id)?.state {
        SessionState::Ready => Some(Ok(())),
        SessionState::Failed(reason) => Some(Err(reason.clone())),
        _ => None,
    })
    .await;
    started.unwrap_or_else(|| Err("The chat's agent did not start.".to_owned()))?;
    let before = cx.update(|cx| shown(cx));
    cx.update(|cx| chat::send(id, message, cx));
    if until(cx, SEND_LIMIT, |cx| (shown(cx) > before).then_some(())).await.is_none() {
        return Err("The chat did not take the message.".into());
    }
    if !wait {
        return Ok(json!({"chat": id}));
    }
    // Done, or stopped at a question, which the person answers.
    let settled = until(cx, ANSWER_LIMIT, |cx| {
        let transcript = &cx.global::<Chats>().session(id)?.transcript;
        (!transcript.is_running || transcript.open_question().is_some()).then_some(())
    })
    .await;
    if settled.is_none() {
        return Err("The chat still works on its answer: `openarc chat read` shows it later.".into());
    }
    Ok(cx.update(|cx| messages(id, before, cx)))
}

fn messages(id: &str, from: usize, cx: &App) -> Value {
    let words = |text: &Text| match text {
        Text::Key(key) => t(key),
        Text::Plain(text) => text.clone(),
    };
    let session = cx.global::<Chats>().session(id);
    let items = session.map(|session| session.transcript.items.as_slice()).unwrap_or_default();
    let messages: Vec<Value> = items
        .iter()
        .skip(from)
        .map(|item| match item {
            Item::User { text, .. } => json!({"from": "person", "text": text}),
            Item::Assistant { text, .. } => json!({"from": "chat", "text": text}),
            Item::Tool(tool) => json!({
                "from": "tool",
                "text": format!("{} {}", words(&tool.verb), tool.object).trim(),
                "state": format!("{:?}", tool.state).to_lowercase(),
            }),
            Item::Question(question) => json!({
                "from": "question",
                "text": format!("{} {}", question.title, question.detail).trim(),
                "answer": question.answer,
                "waits": question.answer.is_none(),
            }),
            Item::Notice { text, is_error, .. } => {
                json!({"from": if *is_error { "error" } else { "notice" }, "text": words(text)})
            }
        })
        .collect();
    let failed = session.and_then(|session| match &session.state {
        SessionState::Failed(reason) => Some(reason.clone()),
        _ => None,
    });
    json!({
        "chat": id,
        "running": session.is_some_and(|session| session.transcript.is_running),
        "failed": failed,
        "messages": messages,
    })
}
