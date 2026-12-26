//! The chat's assistant of a windowless check ([`crate::ui_check`]): it installs at once, signs in by itself and
//! answers here, in the words of the agent's protocol, with no process, model or network behind it. What it does
//! with a message is `script/gpui_shell/chat_stub.py`'s: `open <address>` opens a tab, `run <command>` asks first,
//! `show …` shows a page in the chat. `think …` answers a word a second, long enough to stop; anything else it quotes.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gpui::AsyncApp;
use openarc_core::chat::{prompt::Launch, sign_in};
use serde_json::{Map, Value, json};

/// Between two words of an answer.
const WORD: Duration = Duration::from_millis(20);
const SLOW_WORD: Duration = Duration::from_secs(1);
/// How long the person's sign-in on OpenAI's page takes.
const SIGN_IN: Duration = Duration::from_secs(1);
/// The catalogue's models, and the levels each reasons at. The first is newer than the app: the agent lists it only
/// once it has asked for the catalogue again.
const MODELS: [(&str, &str, &[&str]); 8] = [
    ("gpt-6.4-vega", "GPT-6.4 Vega", &["low", "medium", "high", "xhigh"]),
    ("chat-latest", "Chat Latest", &["off"]),
    ("o3", "o3", &["off"]),
    ("gpt-6.1-terra", "GPT-6.1 Terra", &["low", "medium", "high"]),
    ("gpt-6.3-astra", "GPT-6.3 Astra", &["low", "medium", "high", "xhigh"]),
    ("gpt-6.2-sol", "GPT-6.2 Sol", &["low", "medium", "high"]),
    ("gpt-6-healthcare", "GPT-6 Healthcare", &["medium"]),
    ("gpt-6-cyber", "GPT-6 Cyber", &["medium"]),
];
const PROVIDER: &str = "openai";
const ALLOW: &str = "Allow";
const ALLOW_IN_CHAT: &str = "Allow in This Chat";
const DENY: &str = "Don't Allow";

/// Puts an empty program where the agent's would be.
pub(crate) fn install(program: &Path) -> Result<(), String> {
    let folder = program.parent().ok_or("no folder")?;
    std::fs::create_dir_all(folder).and_then(|()| std::fs::write(program, [])).map_err(|error| error.to_string())
}

/// The sign-in once the person is through OpenAI's page.
pub(crate) async fn signed_in(
    now: f64,
    cancelled: &AtomicBool,
    cx: &AsyncApp,
) -> Result<(Value, Option<String>), sign_in::Failure> {
    cx.background_executor().timer(SIGN_IN).await;
    if cancelled.load(Ordering::Relaxed) {
        return Err(sign_in::Failure::InvalidCallback(String::new()));
    }
    let answer = json!({
        "access_token": "stand-in", "refresh_token": "stand-in", "expires_in": 360_000,
        "scope": "openid offline_access chatgpt.tokens.use.direct",
    });
    Ok((sign_in::credential(&answer.to_string(), "stand-in", now)?, Some("parity@example.com".into())))
}

struct Assistant {
    /// Writes one record of the agent's output.
    output: Box<dyn Fn(Value)>,
    /// Where the conversation is kept, and the session its tabs belong to.
    file: PathBuf,
    session: String,
    messages: RefCell<Vec<Value>>,
    model: RefCell<String>,
    level: RefCell<String>,
    asked_for_models: Cell<bool>,
    commands_allowed: Cell<bool>,
    /// The questions that wait for the person.
    questions: RefCell<HashMap<String, async_channel::Sender<String>>>,
    last: Cell<u32>,
    aborted: Cell<bool>,
}

/// Serves the chat `launch` is of: reads its commands until `input` closes and writes each answer and event.
pub(crate) async fn serve(
    launch: Launch,
    input: async_channel::Receiver<String>,
    output: impl Fn(Value) + 'static,
    cx: &mut AsyncApp,
) {
    let assistant = Rc::new(Assistant::new(&launch, Box::new(output)));
    while let Ok(line) = input.recv().await {
        let Ok(Value::Object(command)) = serde_json::from_str(&line) else { continue };
        assistant.clone().obey(&command, cx);
    }
}

impl Assistant {
    fn new(launch: &Launch, output: Box<dyn Fn(Value)>) -> Self {
        let argument = |name: &str| {
            let place = launch.arguments.iter().position(|argument| argument == name);
            place.and_then(|place| launch.arguments.get(place + 1)).cloned().unwrap_or_default()
        };
        let read = |file: &Path| {
            std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or_default()
        };
        let settings = read(&Path::new(&argument("--agent-dir")).join("settings.json"));
        let file = Path::new(&argument("--session-dir")).join(format!("{}.json", argument("--session-id")));
        let stored = read(&file);
        // A chat goes on with the model it was on; a new one starts with the person's last choice.
        let kept = |key: &str, default: &str| {
            stored[key].as_str().or_else(|| settings[default].as_str()).unwrap_or_default().to_owned()
        };
        let session = launch.environment.iter().find(|(name, _)| name == "OPENARC_SESSION");
        Self {
            output,
            session: session.map(|(_, value)| value.clone()).unwrap_or_default(),
            messages: RefCell::new(stored["messages"].as_array().cloned().unwrap_or_default()),
            model: RefCell::new(kept("model", "defaultModel")),
            level: RefCell::new(kept("level", "defaultThinkingLevel")),
            file,
            asked_for_models: Cell::new(false),
            commands_allowed: Cell::new(false),
            questions: RefCell::default(),
            last: Cell::new(0),
            aborted: Cell::new(false),
        }
    }

    fn number(&self) -> u32 {
        self.last.set(self.last.get() + 1);
        self.last.get()
    }

    fn tell(&self, event: Value) {
        (self.output)(event);
    }

    fn save(&self) {
        let kept =
            json!({"messages": *self.messages.borrow(), "model": *self.model.borrow(), "level": *self.level.borrow()});
        std::fs::write(&self.file, kept.to_string()).ok();
    }

    fn levels(&self) -> &'static [&'static str] {
        MODELS.iter().find(|(id, ..)| *id == *self.model.borrow()).map_or(&["off"], |(_, _, levels)| levels)
    }

    fn obey(self: Rc<Self>, command: &Map<String, Value>, cx: &mut AsyncApp) {
        let text = |key: &str| command.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let kind = text("type");
        let described = |(id, name, _): &(&str, &str, &[&str])| json!({"provider": PROVIDER, "id": id, "name": name});
        let data = match kind.as_str() {
            "extension_ui_response" => {
                if let Some(waiting) = self.questions.borrow_mut().remove(&text("id")) {
                    waiting.try_send(text("value")).ok();
                }
                return;
            }
            "get_messages" => json!({"messages": *self.messages.borrow()}),
            "get_available_models" => {
                let known = usize::from(!self.asked_for_models.replace(true));
                json!({"models": MODELS[known..].iter().map(described).collect::<Vec<_>>()})
            }
            "get_state" => {
                let model = MODELS.iter().find(|(id, ..)| *id == *self.model.borrow()).map(described);
                json!({"model": model, "thinkingLevel": *self.level.borrow()})
            }
            "get_available_thinking_levels" => json!({"levels": self.levels()}),
            "set_model" => {
                *self.model.borrow_mut() = text("modelId");
                let levels = self.levels();
                if !levels.contains(&self.level.borrow().as_str()) {
                    *self.level.borrow_mut() = levels.last().copied().unwrap_or("off").to_owned();
                }
                json!({})
            }
            "set_thinking_level" => {
                *self.level.borrow_mut() = text("level");
                json!({})
            }
            "abort" => {
                self.aborted.set(true);
                self.questions.borrow_mut().clear();
                json!({})
            }
            "prompt" => {
                let (this, message) = (self.clone(), text("message"));
                cx.spawn(async move |cx| this.turn(&message, cx).await).detach();
                json!({})
            }
            _ => json!({}),
        };
        self.tell(json!({"type": "response", "id": text("id"), "success": true, "data": data}));
    }

    /// Answers a message.
    async fn turn(&self, message: &str, cx: &mut AsyncApp) {
        self.aborted.set(false);
        self.tell(json!({"type": "agent_start"}));
        let user = json!({"role": "user", "content": [{"type": "text", "text": message}]});
        self.tell(json!({"type": "message_start", "message": user}));
        self.tell(json!({"type": "message_end", "message": user}));
        self.messages.borrow_mut().push(user);
        let after = |word: &str| message.split_once(word).map(|(_, rest)| rest.trim().to_owned());
        let said = if let Some(url) = after("open ") {
            self.tool("mcp__openarc__browser_open", json!({"url": url}), cx).await
        } else if let Some(command) = after("run ") {
            self.tool("bash", json!({"command": command}), cx).await
        } else if after("show ").is_some() {
            let page = "<!doctype html><title>Bars</title><h3>Bars</h3>";
            self.tool("show_html", json!({"title": "Bars", "html": page}), cx).await
        } else {
            None
        };
        let slow = message.starts_with("think ");
        let answer = match said {
            Some(said) => format!("Done. The browser said: {said}"),
            None if slow => "One two three four five six seven eight nine ten.".to_owned(),
            None => format!("You wrote **{message}** to {} at {}.", self.model.borrow(), self.level.borrow()),
        };
        self.say(&answer, if slow { SLOW_WORD } else { WORD }, cx).await;
        self.save();
        self.tell(json!({"type": "agent_settled"}));
    }

    async fn say(&self, answer: &str, pace: Duration, cx: &mut AsyncApp) {
        self.tell(json!({"type": "message_start", "message": {"role": "assistant", "content": []}}));
        let mut text = String::new();
        for word in answer.split_inclusive(' ') {
            let mut waited = Duration::ZERO;
            while waited < pace && !self.aborted.get() {
                cx.background_executor().timer(WORD).await;
                waited += WORD;
            }
            if self.aborted.get() {
                break;
            }
            text.push_str(word);
            let event = json!({"type": "text_delta", "delta": word});
            self.tell(json!({"type": "message_update", "assistantMessageEvent": event}));
        }
        let reason = if self.aborted.get() { "aborted" } else { "stop" };
        let message = json!({"role": "assistant", "content": [{"type": "text", "text": text}], "stopReason": reason});
        self.tell(json!({"type": "message_end", "message": message}));
        self.messages.borrow_mut().push(message);
    }

    /// Runs a tool, asking for one the person must allow; the first line of what it said.
    async fn tool(&self, name: &str, arguments: Value, cx: &mut AsyncApp) -> Option<String> {
        let id = format!("call-{}", self.number());
        let call = json!({"type": "toolCall", "id": id, "name": name, "arguments": arguments});
        self.messages.borrow_mut().push(json!({"role": "assistant", "content": [call], "stopReason": "toolUse"}));
        self.tell(json!({"type": "tool_execution_start", "toolCallId": id, "toolName": name, "args": arguments}));
        let result = match name {
            "bash" if !self.allowed(&arguments, cx).await => Err("The person did not allow this.".to_owned()),
            "bash" => Ok("ran".to_owned()),
            "show_html" => Ok("Shown to the person in the chat.".to_owned()),
            _ => {
                let mut params = arguments.as_object().cloned().unwrap_or_default();
                params.insert("session".into(), self.session.clone().into());
                crate::agent::service::handle_for_chat(cx, "open".into(), params).await.map(|_| "opened".to_owned())
            }
        };
        let failed = result.is_err();
        let output = result.unwrap_or_else(|error| error);
        let content = json!([{"type": "text", "text": output}]);
        let ended =
            json!({"type": "tool_execution_end", "toolCallId": id, "isError": failed, "result": {"content": content}});
        self.tell(ended);
        let stored = json!({"role": "toolResult", "toolCallId": id, "content": content, "isError": failed});
        self.messages.borrow_mut().push(stored);
        output.lines().next().map(str::to_owned)
    }

    /// Asks as the agent's extension does (`Support/ChatAgent/extensions/openarc-chat.ts`).
    async fn allowed(&self, arguments: &Value, cx: &mut AsyncApp) -> bool {
        if self.commands_allowed.get() {
            return true;
        }
        let id = format!("question-{}", self.number());
        let (sender, answer) = async_channel::bounded(1);
        self.questions.borrow_mut().insert(id.clone(), sender);
        let title = format!("Run a command on this Mac?\n{}", arguments["command"].as_str().unwrap_or_default());
        let options = [ALLOW, ALLOW_IN_CHAT, DENY];
        cx.background_executor().timer(WORD).await;
        self.tell(
            json!({"type": "extension_ui_request", "id": id, "method": "select", "title": title, "options": options}),
        );
        // An answer that never came is a chat the person stopped.
        let answer = answer.recv().await.unwrap_or_default();
        self.commands_allowed.set(answer == ALLOW_IN_CHAT);
        answer == ALLOW || answer == ALLOW_IN_CHAT
    }
}
