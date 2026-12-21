//! What a chat shows (`BrowserChatTranscript`): the person's messages, the assistant's answers, each tool it ran,
//! and the questions it waits on. It is rebuilt from the agent's stored messages when a chat opens, then follows the
//! agent's events. Words the interface shows are localization keys ([`Text::Key`]) for it to look up.

use serde_json::{Map, Value};

/// The agent's tool that shows HTML in the chat (`openarc-chat.ts`).
pub const SHOW_HTML_TOOL: &str = "show_html";
/// The two answers of a confirmation, by their localization keys.
pub const ALLOW: &str = "browser.chat.allow";
pub const DENY: &str = "browser.chat.deny";

/// Text to show: a localization key, or the words as they came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Key(&'static str),
    Plain(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub id: String,
    pub name: String,
    /// "Opened example.com", in the person's terms: the verb's key, or the tool's own name, and what it acted on.
    pub verb: Text,
    pub object: String,
    pub state: ToolState,
    /// The tool's text result, for the row's tooltip.
    pub output: String,
    /// What `show_html` shows inline: its document and title.
    pub html: Option<String>,
    pub html_title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// The options as shown; a confirmation's are [`ALLOW`] and [`DENY`], keys to look up.
    pub options: Vec<String>,
    pub confirm: bool,
    /// The person's choice; empty once the agent stopped waiting.
    pub answer: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    User { id: String, text: String },
    Assistant { id: String, text: String, thinking: String },
    Tool(Tool),
    Question(Question),
    Notice { id: String, text: Text, is_error: bool },
}

impl Item {
    pub fn id(&self) -> String {
        match self {
            Self::User { id, .. } | Self::Assistant { id, .. } | Self::Notice { id, .. } => id.clone(),
            Self::Tool(tool) => format!("tool-{}", tool.id),
            Self::Question(question) => format!("question-{}", question.id),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    pub items: Vec<Item>,
    /// The agent is answering: from its start until it settles.
    pub is_running: bool,
    streaming_assistant: Option<usize>,
    counter: u64,
}

impl Transcript {
    /// The transcript of messages the agent stored, as `get_messages` returns them.
    pub fn from_messages(messages: &[Value]) -> Self {
        let mut transcript = Self::default();
        for message in messages {
            match message.get("role").and_then(Value::as_str) {
                Some("user") => {
                    let text = text(message.get("content"));
                    if !text.is_empty() {
                        let id = transcript.next_id();
                        transcript.items.push(Item::User { id, text });
                    }
                }
                Some("assistant") => transcript.append_assistant(message, false, None),
                Some("toolResult") => transcript.finish_tool(
                    message.get("toolCallId").and_then(Value::as_str).unwrap_or(""),
                    text(message.get("content")),
                    message.get("isError").and_then(Value::as_bool) == Some(true),
                ),
                _ => {}
            }
        }
        // A tool the agent never finished, as when the app quit during it.
        for item in &mut transcript.items {
            if let Item::Tool(tool) = item
                && tool.state == ToolState::Running
            {
                tool.state = ToolState::Failed;
            }
        }
        transcript
    }

    /// The question the agent is waiting on, if any.
    pub fn open_question(&self) -> Option<&Question> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Question(question) if question.answer.is_none() => Some(question),
            _ => None,
        })
    }

    pub fn has_user_message(&self) -> bool {
        self.items.iter().any(|item| matches!(item, Item::User { .. }))
    }

    /// Follows one event from the agent's output.
    pub fn apply(&mut self, event: &Map<String, Value>) {
        let string = |key: &str| event.get(key).and_then(Value::as_str);
        match string("type") {
            Some("agent_start") => self.is_running = true,
            Some("agent_settled") => {
                self.is_running = false;
                self.streaming_assistant = None;
                for item in &mut self.items {
                    if let Item::Question(question) = item
                        && question.answer.is_none()
                    {
                        question.answer = Some(String::new());
                    }
                }
            }
            Some("message_start") => {
                let Some(message) = event.get("message") else { return };
                match message.get("role").and_then(Value::as_str) {
                    Some("user") => {
                        let text = text(message.get("content"));
                        if !text.is_empty() {
                            let id = self.next_id();
                            self.items.push(Item::User { id, text });
                        }
                    }
                    Some("assistant") => {
                        self.streaming_assistant = Some(self.items.len());
                        let id = self.next_id();
                        self.items.push(Item::Assistant { id, text: String::new(), thinking: String::new() });
                    }
                    _ => {}
                }
            }
            Some("message_update") => {
                let (Some(update), Some(index)) = (event.get("assistantMessageEvent"), self.streaming_assistant) else {
                    return;
                };
                let delta = update.get("delta").and_then(Value::as_str).unwrap_or("");
                if let Some(Item::Assistant { text, thinking, .. }) = self.items.get_mut(index) {
                    match update.get("type").and_then(Value::as_str) {
                        Some("text_delta") => text.push_str(delta),
                        Some("thinking_delta") => thinking.push_str(delta),
                        _ => {}
                    }
                }
            }
            Some("message_end") => {
                let Some(message) = event.get("message") else { return };
                if message.get("role").and_then(Value::as_str) != Some("assistant") {
                    return;
                }
                let Some(index) = self.streaming_assistant.take() else { return };
                if index < self.items.len() {
                    self.items.remove(index);
                }
                self.append_assistant(message, true, Some(index));
            }
            Some("tool_execution_start") => {
                let id = string("toolCallId").map(str::to_owned).unwrap_or_else(|| self.next_id());
                let name = string("toolName").unwrap_or("");
                let empty = Map::new();
                let arguments = event.get("args").and_then(Value::as_object).unwrap_or(&empty);
                let key = format!("tool-{id}");
                if !self.items.iter().any(|item| item.id() == key) {
                    self.items.push(Item::Tool(tool(&id, name, arguments)));
                }
            }
            Some("tool_execution_end") => self.finish_tool(
                string("toolCallId").unwrap_or(""),
                text(event.get("result").and_then(|result| result.get("content"))),
                event.get("isError").and_then(Value::as_bool) == Some(true),
            ),
            Some("extension_ui_request") => self.apply_question(event),
            Some("extension_error") => {
                let message = string("error").unwrap_or("").to_owned();
                self.append_notice(Text::Plain(message), true);
            }
            Some("auto_retry_end") => {
                if event.get("success").and_then(Value::as_bool) == Some(false)
                    && let Some(error) = string("finalError")
                {
                    self.append_notice(Text::Plain(error.to_owned()), true);
                }
            }
            _ => {}
        }
    }

    /// Records the person's answer to a question.
    pub fn answer(&mut self, question_id: &str, option: &str) {
        for item in &mut self.items {
            if let Item::Question(question) = item
                && question.id == question_id
            {
                question.answer = Some(option.to_owned());
            }
        }
    }

    pub fn append_notice(&mut self, text: Text, is_error: bool) {
        let id = self.next_id();
        self.items.push(Item::Notice { id, text, is_error });
    }

    fn next_id(&mut self) -> String {
        self.counter += 1;
        format!("item-{}", self.counter)
    }

    /// An assistant message's text, its tool calls as rows, and its error, if it ended with one.
    fn append_assistant(&mut self, message: &Value, streaming: bool, at: Option<usize>) {
        let mut added = Vec::new();
        let blocks: Vec<&Value> =
            message.get("content").and_then(Value::as_array).map(|blocks| blocks.iter().collect()).unwrap_or_default();
        let of_kind = |kind: &str, key: &str| {
            blocks
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some(kind))
                .filter_map(|block| block.get(key).and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = of_kind("text", "text");
        let thinking = of_kind("thinking", "thinking");
        if !text.is_empty() || !thinking.is_empty() {
            let id = self.next_id();
            added.push(Item::Assistant { id, text, thinking });
        }
        // Live, a tool's row comes from its execution events; stored, from the call.
        if !streaming {
            for block in blocks.iter().filter(|block| block.get("type").and_then(Value::as_str) == Some("toolCall")) {
                let id = block.get("id").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| self.next_id());
                let empty = Map::new();
                let arguments = block.get("arguments").and_then(Value::as_object).unwrap_or(&empty);
                added.push(Item::Tool(tool(&id, block.get("name").and_then(Value::as_str).unwrap_or(""), arguments)));
            }
        }
        match message.get("stopReason").and_then(Value::as_str) {
            Some("error") => {
                let text = message
                    .get("errorMessage")
                    .and_then(Value::as_str)
                    .map_or(Text::Key("browser.chat.agent_failed"), |error| Text::Plain(error.to_owned()));
                let id = self.next_id();
                added.push(Item::Notice { id, text, is_error: true });
            }
            Some("aborted") => {
                let id = self.next_id();
                added.push(Item::Notice { id, text: Text::Key("browser.chat.stopped"), is_error: false });
            }
            _ => {}
        }
        let index = at.unwrap_or(self.items.len()).min(self.items.len());
        self.items.splice(index..index, added);
    }

    fn finish_tool(&mut self, id: &str, output: String, failed: bool) {
        let key = format!("tool-{id}");
        if let Some(Item::Tool(tool)) = self.items.iter_mut().find(|item| item.id() == key) {
            tool.state = if failed { ToolState::Failed } else { ToolState::Done };
            tool.output = output;
        }
    }

    fn apply_question(&mut self, event: &Map<String, Value>) {
        let Some(id) = event.get("id").and_then(Value::as_str) else { return };
        let method = event.get("method").and_then(Value::as_str);
        match method {
            Some("confirm" | "select") => {
                let title = event.get("title").and_then(Value::as_str).unwrap_or("");
                let (first, rest) = title.split_once('\n').map_or((title, None), |(first, rest)| (first, Some(rest)));
                let confirm = method == Some("confirm");
                let options = if confirm {
                    vec![ALLOW.to_owned(), DENY.to_owned()]
                } else {
                    event
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|options| options.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default()
                };
                let detail = rest
                    .map(str::to_owned)
                    .unwrap_or_else(|| event.get("message").and_then(Value::as_str).unwrap_or("").to_owned());
                self.items.push(Item::Question(Question {
                    id: id.to_owned(),
                    title: first.to_owned(),
                    detail,
                    options,
                    confirm,
                    answer: None,
                }));
            }
            Some("notify") => {
                if let Some(message) = event.get("message").and_then(Value::as_str) {
                    let is_error = event.get("notifyType").and_then(Value::as_str) == Some("error");
                    self.append_notice(Text::Plain(message.to_owned()), is_error);
                }
            }
            _ => {}
        }
    }
}

/// The record that answers a question: `confirmed` for a confirmation, else the chosen `value`.
pub fn answer_record(question: &Question, option: &str) -> Map<String, Value> {
    let mut response = Map::new();
    response.insert("type".into(), "extension_ui_response".into());
    response.insert("id".into(), question.id.clone().into());
    if question.confirm {
        response.insert("confirmed".into(), (option == ALLOW).into());
    } else {
        response.insert("value".into(), option.into());
    }
    response
}

/// A tool row, with the HTML `show_html` was called with.
pub fn tool(id: &str, name: &str, arguments: &Map<String, Value>) -> Tool {
    let is_html = name == SHOW_HTML_TOOL;
    let (verb, object) = title(name, arguments);
    let string = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    Tool {
        id: id.to_owned(),
        name: name.to_owned(),
        verb,
        object,
        state: ToolState::Running,
        output: String::new(),
        html: is_html.then(|| string("html")),
        html_title: if is_html { string("title") } else { String::new() },
    }
}

/// "Opened" and "sbb.ch": a tool call in the person's terms.
pub fn title(tool_name: &str, arguments: &Map<String, Value>) -> (Text, String) {
    let name = tool_name.strip_prefix("mcp__openarc__browser_").unwrap_or(tool_name);
    let argument = |keys: &[&str]| {
        keys.iter()
            .filter_map(|key| arguments.get(*key).and_then(Value::as_str))
            .find(|value| !value.is_empty())
            .map(shortened)
            .unwrap_or_default()
    };
    let key = |key: &'static str, object: String| (Text::Key(key), object);
    if let Some(name) = tool_name.strip_prefix("mcp__computer__") {
        return match name {
            "list_apps" | "list_windows" | "get_accessibility_tree" | "get_window_state" | "zoom" | "verify_state" => {
                key("browser.chat.tool.apps", String::new())
            }
            "get_desktop_state" => key("browser.chat.tool.screenshot", String::new()),
            "launch_app" => key("browser.chat.tool.open", argument(&["name", "bundle_id"])),
            "click" | "double_click" | "right_click" => key("browser.chat.tool.click", String::new()),
            "type_text" | "set_value" => key("browser.chat.tool.type", argument(&["text", "value"])),
            "press_key" => key("browser.chat.tool.press", argument(&["key"])),
            "hotkey" => {
                let keys = arguments.get("keys").and_then(Value::as_array).into_iter().flatten();
                key("browser.chat.tool.press", keys.filter_map(Value::as_str).collect::<Vec<_>>().join("+"))
            }
            "get_guide" | "check_permissions" => key("browser.chat.tool.apps_ready", String::new()),
            _ => key("browser.chat.tool.app", String::new()),
        };
    }
    match name {
        // Only Cua Driver's tools load through tool_search in the chat (`openarc-chat.ts`).
        "tool_search" => key("browser.chat.tool.apps_ready", String::new()),
        "navigate" | "open" => key("browser.chat.tool.open", argument(&["url"])),
        "read" if tool_name != "read" => {
            let target = argument(&["url", "selector", "target"]);
            if target.is_empty() {
                key("browser.chat.tool.read_page", target)
            } else {
                key("browser.chat.tool.read", target)
            }
        }
        "snapshot" => key("browser.chat.tool.snapshot", String::new()),
        "eval" => key("browser.chat.tool.script", String::new()),
        "screenshot" => key("browser.chat.tool.screenshot", String::new()),
        "click" | "double_click" => key("browser.chat.tool.click", argument(&["target", "ref"])),
        "fill" | "type" => key("browser.chat.tool.type", argument(&["text", "value"])),
        "press" => key("browser.chat.tool.press", argument(&["key", "keys"])),
        "history" => key("browser.chat.tool.history", String::new()),
        "note" | "notes" => key("browser.chat.tool.notes", String::new()),
        "tabs" => key("browser.chat.tool.tabs", String::new()),
        "here" => key("browser.chat.tool.here", String::new()),
        "bash" | "powershell" => key("browser.chat.tool.command", argument(&["command"])),
        "edit" | "write" => key("browser.chat.tool.write", argument(&["path"])),
        "read" => key("browser.chat.tool.read_file", argument(&["path"])),
        _ => (Text::Plain(capitalized(&name.replace('_', " "))), String::new()),
    }
}

/// Each word with its first letter in upper case and the rest in lower, as `capitalized` does.
fn capitalized(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text of message content: a string, or the text blocks of a list.
fn text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn shortened(text: &str) -> String {
    let mut text = text.replace('\n', " ");
    for prefix in ["https://", "http://", "www."] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.to_owned();
        }
    }
    if text.chars().count() > 60 { format!("{}…", text.chars().take(59).collect::<String>()) } else { text }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn stored_messages_rebuild_the_chat() {
        let messages = [
            json!({"role": "user", "content": [{"type": "text", "text": "Open sbb"}]}),
            json!({"role": "assistant", "content": [
                {"type": "text", "text": "Opening"},
                {"type": "toolCall", "id": "t1", "name": "mcp__openarc__browser_open", "arguments": {"url": "https://www.sbb.ch"}},
                {"type": "toolCall", "id": "t2", "name": "bash", "arguments": {"command": "ls"}}
            ]}),
            json!({"role": "toolResult", "toolCallId": "t1", "content": [{"type": "text", "text": "ok"}]}),
            json!({"role": "assistant", "content": [], "stopReason": "aborted"}),
        ];
        let transcript = Transcript::from_messages(&messages);
        assert_eq!(transcript.items.len(), 5);
        let Item::Tool(open) = &transcript.items[2] else { panic!() };
        assert_eq!(
            (open.verb.clone(), open.object.as_str(), open.state),
            (Text::Key("browser.chat.tool.open"), "sbb.ch", ToolState::Done)
        );
        let Item::Tool(bash) = &transcript.items[3] else { panic!() };
        assert_eq!(bash.state, ToolState::Failed);
        assert!(matches!(&transcript.items[4], Item::Notice { text: Text::Key("browser.chat.stopped"), .. }));
    }

    #[test]
    fn events_stream_into_the_chat() {
        let mut transcript = Transcript::default();
        transcript.apply(&event(json!({"type": "agent_start"})));
        transcript.apply(&event(json!({"type": "message_start", "message": {"role": "user", "content": "Hi"}})));
        transcript.apply(&event(json!({"type": "message_start", "message": {"role": "assistant"}})));
        transcript.apply(&event(
            json!({"type": "message_update", "assistantMessageEvent": {"type": "thinking_delta", "delta": "hm"}}),
        ));
        transcript.apply(&event(
            json!({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "Hel"}}),
        ));
        transcript.apply(&event(
            json!({"type": "message_update", "assistantMessageEvent": {"type": "text_delta", "delta": "lo"}}),
        ));
        assert!(
            matches!(&transcript.items[1], Item::Assistant { text, thinking, .. } if text == "Hello" && thinking == "hm")
        );
        transcript.apply(&event(json!({"type": "tool_execution_start", "toolCallId": "s", "toolName": "show_html", "args": {"html": "<p>x</p>", "title": "T"}})));
        transcript.apply(&event(json!({"type": "message_end", "message": {"role": "assistant", "content": [{"type": "text", "text": "Hello!"}]}})));
        transcript.apply(&event(json!({"type": "tool_execution_end", "toolCallId": "s", "result": {"content": [{"type": "text", "text": "Shown"}]}})));
        transcript.apply(&event(json!({"type": "extension_ui_request", "id": "q", "method": "select", "title": "Run a command?\nls -la", "options": ["Allow", "Allow in This Chat", "Don't Allow"]})));
        assert!(transcript.is_running);
        assert!(matches!(&transcript.items[1], Item::Assistant { text, .. } if text == "Hello!"));
        let Item::Tool(html) = &transcript.items[2] else { panic!() };
        assert_eq!(
            (html.html.as_deref(), html.html_title.as_str(), html.state),
            (Some("<p>x</p>"), "T", ToolState::Done)
        );
        let question = transcript.open_question().unwrap().clone();
        assert_eq!(
            (question.title.as_str(), question.detail.as_str(), question.options.len()),
            ("Run a command?", "ls -la", 3)
        );
        assert_eq!(answer_record(&question, "Allow")["value"], "Allow");
        transcript.apply(&event(json!({"type": "agent_settled"})));
        assert!(!transcript.is_running);
        assert!(transcript.open_question().is_none());
    }

    #[test]
    fn tools_read_in_the_persons_terms() {
        let args = |value: Value| value.as_object().unwrap().clone();
        assert_eq!(
            title("mcp__openarc__browser_read", &Map::new()),
            (Text::Key("browser.chat.tool.read_page"), String::new())
        );
        assert_eq!(
            title("read", &args(json!({"path": "/x"}))),
            (Text::Key("browser.chat.tool.read_file"), "/x".into())
        );
        assert_eq!(
            title("mcp__openarc__browser_get_cookies", &Map::new()),
            (Text::Plain("Get Cookies".into()), String::new())
        );
        let computer = |name: &str, arguments: Value| title(name, arguments.as_object().unwrap());
        assert_eq!(computer("tool_search", json!({"query": "windows"})).0, Text::Key("browser.chat.tool.apps_ready"));
        assert_eq!(
            computer("mcp__computer__get_window_state", json!({"pid": 1})).0,
            Text::Key("browser.chat.tool.apps")
        );
        assert_eq!(
            computer("mcp__computer__launch_app", json!({"name": "Notes"})),
            (Text::Key("browser.chat.tool.open"), "Notes".into())
        );
        assert_eq!(
            computer("mcp__computer__hotkey", json!({"keys": ["cmd", "s"]})),
            (Text::Key("browser.chat.tool.press"), "cmd+s".into())
        );
        // The driver's click names no target the person would know.
        assert_eq!(
            computer("mcp__computer__click", json!({"element_token": "s1:4"})),
            (Text::Key("browser.chat.tool.click"), String::new())
        );
        assert_eq!(computer("mcp__computer__run_steps", json!({"steps": []})).0, Text::Key("browser.chat.tool.app"));
        let long = "x".repeat(80);
        for shell in ["bash", "powershell"] {
            assert_eq!(
                title(shell, &args(json!({"command": long}))),
                (Text::Key("browser.chat.tool.command"), format!("{}…", "x".repeat(59)))
            );
        }
        let confirm = Question {
            id: "q".into(),
            title: String::new(),
            detail: String::new(),
            options: vec![],
            confirm: true,
            answer: None,
        };
        assert_eq!(answer_record(&confirm, ALLOW)["confirmed"], true);
    }
}
