//! The chats on Windows and Linux (docs/chat.md), as the Mac app's `BrowserChatStore`: the chats' list, each chat's
//! agent (pi, installed on request), Sign in with ChatGPT, Fast and the models the menu lists. The logic shared with
//! every platform is the core's (`openarc_core::chat`); this runs it: the agent's process, the sign-in's loopback
//! listener and token request, the download. The Mac keeps the AppKit interface's chats (`ui::chat`) unless
//! `OPENARC_GPUI_CHAT=1` asks for these, for checking them there.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{App, AsyncApp, BorrowAppContext as _, Global};
use openarc_core::chat::{
    self as core, ChatSummary,
    files::{self, ChatFiles, Places},
    models::{self, ModelChoice},
    prompt,
    release::{self, AgentRelease, InstallFailure},
    sign_in::{self, Failure},
    transcript::{self, Text, Transcript},
};
use serde_json::{Map, Value, json};

use crate::ui::settings::strings::{t, tf};

pub mod dictation;
pub mod process;
mod sign_in_listener;

use process::AgentProcess;

/// The agent's extension, which the app carries and writes beside the agent's settings.
const EXTENSION: &str = include_str!("../../../../Support/ChatAgent/extensions/openarc-chat.ts");

#[derive(Clone, Debug, PartialEq)]
pub enum Account {
    SignedOut,
    SigningIn,
    SignedIn(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstallState {
    NotInstalled,
    /// The share of the download done, 0…1.
    Downloading(f64),
    Installing,
    Installed,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionState {
    Idle,
    Starting,
    Ready,
    Failed(String),
}

/// One chat: its agent, started when the chat is first shown or written to, and what it shows.
pub struct Session {
    pub transcript: Transcript,
    pub state: SessionState,
    pub model: Option<ModelChoice>,
    pub models: Vec<ModelChoice>,
    /// How hard the model reasons: "off", "low", "medium"…, as the agent names it.
    pub thinking_level: Option<String>,
    /// The levels the model offers; only "off" for one that does not reason.
    pub thinking_levels: Vec<String>,
    process: Option<Rc<AgentProcess>>,
    /// Which start the process is, so an old one's end is not taken for the current one's.
    serial: u64,
}

impl Session {
    fn new() -> Self {
        Self {
            transcript: Transcript::default(),
            state: SessionState::Idle,
            model: None,
            models: Vec::new(),
            thinking_level: None,
            thinking_levels: Vec::new(),
            process: None,
            serial: 0,
        }
    }

    fn shut_down(&mut self) {
        if let Some(process) = self.process.take() {
            process.stop();
        }
        self.state = SessionState::Idle;
    }
}

pub struct Chats {
    pub files: ChatFiles,
    agent_root: PathBuf,
    pub release: Option<AgentRelease>,
    pub install: InstallState,
    pub account: Account,
    /// Why the last sign-in failed, until the next one starts.
    pub sign_in_error: Option<String>,
    pub chats: Vec<ChatSummary>,
    sessions: HashMap<String, Session>,
    pub fast: bool,
    pub shown_models: Vec<String>,
    sign_in_cancel: Option<Arc<AtomicBool>>,
    /// The page the sign-in in progress sent the person to, for the checks' control file.
    sign_in_url: Option<String>,
    install_cancel: Option<Arc<AtomicBool>>,
    socket: Option<String>,
    next_serial: u64,
    /// The OpenAI key Whisper transcribes dictation with, as the credential store keeps it.
    pub dictation_key: Option<String>,
}

impl Global for Chats {}

/// Whether the person signed in, for what asks without the app (the command bar's Ask row).
static SIGNED_IN: AtomicBool = AtomicBool::new(false);

pub fn signed_in() -> bool {
    SIGNED_IN.load(Ordering::Relaxed)
}

/// "macos", "linux" or "windows".
fn os() -> &'static str {
    std::env::consts::OS
}

/// Whether this app runs these chats: always on Windows and Linux, on the Mac only when asked.
pub fn enabled() -> bool {
    !cfg!(target_os = "macos") || std::env::var_os("OPENARC_GPUI_CHAT").is_some_and(|value| value == "1")
}

/// The chat's folder and where its agent is installed. A check's copy keeps everything of the chat in a folder of its
/// own (`OPENARC_CHAT_ROOT`).
fn folders() -> (PathBuf, PathBuf) {
    let suffix = crate::session::runtime_suffix(crate::launch::args());
    let places = Places::current();
    match std::env::var_os("OPENARC_CHAT_ROOT").filter(|root| !root.is_empty()) {
        Some(root) => (PathBuf::from(&root).join("Chat"), PathBuf::from(root).join("ChatAgent")),
        None => (ChatFiles::root_for(&places, os(), suffix.as_deref()), ChatFiles::agent_root_for(&places, os())),
    }
}

/// The chat's files, wherever the chats serve from: Max reads its sign-in there, on the Mac the AppKit interface's
/// (the same folder).
pub fn files() -> ChatFiles {
    ChatFiles::new(folders().0)
}

/// Sets the chats up, once, at launch.
pub fn install(cx: &mut App) {
    if cx.has_global::<Chats>() {
        return;
    }
    let (root, agent_root) = folders();
    let files = ChatFiles::new(root);
    let release = release::current(os(), std::env::consts::ARCH);
    let installed = release.as_ref().is_some_and(|release| release.is_installed(&agent_root));
    let mut chats = Chats {
        chats: files.chats(),
        fast: files.is_fast_mode(),
        shown_models: files.shown_models(),
        files,
        agent_root,
        release,
        install: if installed { InstallState::Installed } else { InstallState::NotInstalled },
        account: Account::SignedOut,
        sign_in_error: None,
        sessions: HashMap::new(),
        sign_in_cancel: None,
        sign_in_url: None,
        install_cancel: None,
        socket: None,
        next_serial: 0,
        dictation_key: None,
    };
    chats.refresh_account();
    cx.set_global(chats);
    cx.on_app_quit(|cx| {
        let chats = cx.global::<Chats>();
        let processes = chats.sessions.values().filter_map(|session| session.process.as_deref());
        AgentProcess::stop_on_quit(processes, cx)
    })
    .detach();
    // The Mac dictates through the app's own recorder and keychain item.
    if !cfg!(target_os = "macos") {
        dictation::load_key(cx);
    }
}

fn chats(cx: &App) -> Option<&Chats> {
    cx.try_global::<Chats>()
}

/// Runs `body` on the chats and redraws what shows them.
fn update<R>(cx: &mut App, body: impl FnOnce(&mut Chats, &mut App) -> R) -> Option<R> {
    if !cx.has_global::<Chats>() {
        return None;
    }
    let result = cx.update_global::<Chats, _>(body);
    changed(cx);
    Some(result)
}

/// The windows and Settings show the chats as they are now.
fn changed(cx: &mut App) {
    crate::ui::window::windows::redraw_all(cx);
    crate::ui::settings::redraw(cx);
}

impl Chats {
    pub fn is_signed_in(&self) -> bool {
        matches!(self.account, Account::SignedIn(_))
    }

    pub fn is_installed(&self) -> bool {
        self.install == InstallState::Installed
    }

    /// Reads the sign-in again, as another copy of the agent may have changed it.
    pub fn refresh_account(&mut self) {
        if self.account == Account::SigningIn {
            return;
        }
        self.account = if self.files.is_signed_in() {
            Account::SignedIn(self.files.account().and_then(|account| account.email))
        } else {
            Account::SignedOut
        };
        SIGNED_IN.store(self.is_signed_in(), Ordering::Relaxed);
        // Another copy of the app may have switched Fast.
        self.fast = self.files.is_fast_mode();
    }

    pub fn chat(&self, id: &str) -> Option<&ChatSummary> {
        self.chats.iter().find(|chat| chat.id == id)
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.get(id)
    }

    /// The models the menu lists for a chat, newest first.
    pub fn menu_models(&self, id: &str) -> Vec<ModelChoice> {
        self.sessions
            .get(id)
            .map(|session| models::menu(&session.models, &self.shown_models, session.model.as_ref()))
            .unwrap_or_default()
    }

    fn shut_down_agents(&mut self) {
        for session in self.sessions.values_mut() {
            session.shut_down();
        }
    }

    fn record(&mut self, id: &str, title: String) {
        let now = now();
        match self.chats.iter_mut().find(|chat| chat.id == id) {
            Some(chat) => chat.title = title,
            None => self.chats.push(ChatSummary { id: id.to_owned(), title, created_at: now, updated_at: now }),
        }
        self.files.save_chats(&self.chats);
    }

    fn touch(&mut self, id: &str) {
        if let Some(chat) = self.chats.iter_mut().find(|chat| chat.id == id) {
            chat.updated_at = now();
            self.files.save_chats(&self.chats);
        }
    }

    /// How a chat's agent starts: pi from the agent's folder, in the chat's folder, with a clean environment.
    fn launch(&self, id: &str) -> Result<prompt::Launch, String> {
        let Some(release) = self.release.as_ref().filter(|release| release.is_installed(&self.agent_root)) else {
            return Err(t("browser.chat.agent_missing"));
        };
        if !self.files.is_signed_in() {
            return Err(t("browser.chat.sign_in_needed"));
        }
        let files = &self.files;
        files.make_directories();
        let _ = files.write_default_model();
        let agent = files.agent_directory();
        let extension = agent.join("openarc-chat.ts");
        std::fs::write(&extension, EXTENSION).map_err(|error| error.to_string())?;
        let inherited: Vec<(String, String)> = std::env::vars().collect();
        let home =
            PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
        let computer = openarc_agent_cli::cua_driver::find(os(), &home, &inherited, Path::is_file);
        let days = ((now() + openarc_native::utc_offset_seconds() as f64) / 86_400.).floor() as i64;
        let system = agent.join("openarc-system.md");
        let work = files.work_directory().to_string_lossy().into_owned();
        let text = prompt::system(&work, &prompt::day(days), os(), computer.is_some());
        std::fs::write(&system, text).map_err(|error| error.to_string())?;
        let guide = agent.join("openarc-guide.md");
        let guide = match openarc_agent_cli::command(vec!["skill".into()]) {
            openarc_agent_cli::CoreAgentCliCommand::Print { text } => std::fs::write(&guide, text).ok().map(|()| guide),
            _ => None,
        };
        let skills = crate::userscripts::config_folder().join("skills");
        let skills = skills.is_dir().then_some(skills);
        let executable = release.executable(&self.agent_root);
        let tool = tool_path();
        let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
        let temporary = std::env::temp_dir();
        Ok(prompt::launch(
            files,
            id,
            &prompt::LaunchContext {
                os: os(),
                executable: &executable,
                extension: &extension,
                tool: &tool,
                socket: self.socket.as_deref().unwrap_or(""),
                guide: guide.as_deref(),
                skills: skills.as_deref(),
                computer: computer.as_deref(),
                system_prompt: &system,
                inherited: &inherited,
                home: &home,
                user: &user,
                temporary: &temporary,
            },
        ))
    }
}

/// The `openarc` the agent runs as its browser tools' MCP server: the Mac app's own tool, the shell's executable
/// elsewhere (`agent::client`). On the Chrome engine the shell runs inside Chrome's process, from `chrome-engine`
/// beside the shell's executable.
fn tool_path() -> PathBuf {
    let executable = std::env::current_exe().unwrap_or_default();
    let directory = executable.parent().map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos")
        && let Some(contents) = directory.parent()
    {
        return contents.join("Resources/bin/openarc");
    }
    let name = if cfg!(windows) { "openarc.exe" } else { "openarc" };
    if executable.file_name().is_some_and(|file| file == name) {
        return executable;
    }
    [directory.join(name), directory.parent().map(|parent| parent.join(name)).unwrap_or_default()]
        .into_iter()
        .find(|candidate| candidate.is_file())
        .unwrap_or(executable)
}

/// Seconds since 1970.
fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64())
}

/// The chats' browser socket: in the temporary folder, as short as a socket path must be, the copy's own beside a
/// runtime suffix.
pub fn socket_path() -> PathBuf {
    // A socket's path is short (108 bytes on Linux): a long suffix is cut.
    let suffix = crate::session::runtime_suffix(crate::launch::args())
        .map(|suffix| format!("-{}", suffix.chars().take(24).collect::<String>()))
        .unwrap_or_default();
    #[cfg(unix)]
    let user = {
        unsafe extern "C" {
            fn getuid() -> u32;
        }
        // SAFETY: getuid has no preconditions.
        unsafe { getuid() }.to_string()
    };
    #[cfg(not(unix))]
    let user = std::env::var("USERNAME").unwrap_or_default();
    std::env::temp_dir().join(format!("openarc-chat-{user}-gpui{suffix}.sock"))
}

// MARK: - Chats

/// A new, empty chat. It is listed once the person writes in it.
pub fn new_chat() -> String {
    core::new_id()
}

pub fn is_written(id: &str, cx: &App) -> bool {
    chats(cx).is_some_and(|chats| chats.chat(id).is_some())
}

pub fn delete(id: &str, cx: &mut App) {
    update(cx, |chats, _| {
        if let Some(mut session) = chats.sessions.remove(id) {
            session.shut_down();
        }
        chats.chats.retain(|chat| chat.id != id);
        chats.files.save_chats(&chats.chats);
        chats.files.delete_conversation(id);
    });
}

/// Starts the chat's agent and shows the conversation it stored, unless it runs or starts already.
pub fn start(id: &str, cx: &mut App) {
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        start_session(&id, cx).await;
    })
    .detach();
}

/// Starts the agent and waits until it is ready; whether it is.
async fn start_session(id: &str, cx: &mut AsyncApp) -> bool {
    enum Start {
        Ready,
        Wait,
        Started(Rc<AgentProcess>),
        Failed,
    }
    let started = cx.update(|cx| {
        if !cx.has_global::<Chats>() {
            return Start::Failed;
        }
        let path = socket_path();
        let socket = crate::agent::start_chat_socket(&path, cx).then(|| path.to_string_lossy().into_owned());
        let launch = cx.update_global::<Chats, _>(|chats, _| {
            chats.socket = socket;
            let session = chats.sessions.entry(id.to_owned()).or_insert_with(Session::new);
            match &session.state {
                SessionState::Ready if session.process.as_ref().is_some_and(|process| process.is_running()) => {
                    return Err(Start::Ready);
                }
                SessionState::Starting => return Err(Start::Wait),
                _ => {}
            }
            session.state = SessionState::Starting;
            chats.next_serial += 1;
            let serial = chats.next_serial;
            if let Some(session) = chats.sessions.get_mut(id) {
                session.serial = serial;
            }
            Ok((chats.launch(id), serial))
        });
        let (launch, serial) = match launch {
            Err(start) => return start,
            Ok(launch) => launch,
        };
        let failed = |message: String, cx: &mut App| {
            update(cx, |chats, _| {
                if let Some(session) = chats.sessions.get_mut(id) {
                    session.state = SessionState::Failed(message);
                }
            });
            Start::Failed
        };
        let launch = match launch {
            Ok(launch) => launch,
            Err(message) => return failed(message, cx),
        };
        let events_id = id.to_owned();
        let exit_id = id.to_owned();
        let process = AgentProcess::spawn(
            &launch,
            move |event, cx| receive(&events_id, event, cx),
            move |errors, cx| process_ended(&exit_id, serial, &errors, cx),
            cx,
        );
        match process {
            Ok(process) => {
                update(cx, |chats, _| {
                    if let Some(session) = chats.sessions.get_mut(id) {
                        session.process = Some(process.clone());
                    }
                });
                Start::Started(process)
            }
            Err(error) => failed(error.to_string(), cx),
        }
    });
    let process = match started {
        Start::Ready => return true,
        Start::Failed => return false,
        Start::Wait => {
            // Another call starts it: wait for its outcome.
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let state =
                    cx.update(|cx| chats(cx).and_then(|chats| chats.session(id)).map(|session| session.state.clone()));
                match state {
                    Some(SessionState::Starting) => continue,
                    Some(SessionState::Ready) => return true,
                    _ => return false,
                }
            }
        }
        Start::Started(process) => process,
    };
    let command = |value: Value| value.as_object().cloned().unwrap_or_default();
    let result: Result<(), String> = async {
        let messages = process.send(command(json!({"type": "get_messages"}))).await?;
        let messages: Vec<Value> = messages.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
        let models = available_models(&process).await?;
        let (model, level, levels) = model_state(&process).await?;
        cx.update(|cx| {
            update(cx, |chats, _| {
                if let Some(session) = chats.sessions.get_mut(id) {
                    session.transcript = Transcript::from_messages(&messages);
                    session.models = models;
                    session.model = model;
                    session.thinking_level = level;
                    session.thinking_levels = levels;
                    session.state = SessionState::Ready;
                }
            })
        });
        Ok(())
    }
    .await;
    if let Err(message) = result {
        process.stop();
        cx.update(|cx| {
            update(cx, |chats, _| {
                if let Some(session) = chats.sessions.get_mut(id) {
                    session.process = None;
                    session.state = SessionState::Failed(message);
                }
            })
        });
        return false;
    }
    // pi can return the local catalog before the network refresh completes.
    let chat = id.to_owned();
    let weak = Rc::downgrade(&process);
    cx.spawn(async move |cx| {
        for delay in [3, 12] {
            cx.background_executor().timer(std::time::Duration::from_secs(delay)).await;
            let Some(process) = weak.upgrade() else { return };
            refresh_catalog(&chat, &process, cx).await;
        }
    })
    .detach();
    true
}

async fn available_models(process: &AgentProcess) -> Result<Vec<ModelChoice>, String> {
    let reply = process.send(json!({"type":"get_available_models"}).as_object().cloned().unwrap_or_default()).await?;
    Ok(reply.get("models").and_then(Value::as_array).map(|catalog| models::listed(catalog)).unwrap_or_default())
}

async fn refresh_catalog(chat: &str, process: &Rc<AgentProcess>, cx: &mut AsyncApp) {
    let Ok(models) = available_models(process).await else { return };
    if models.is_empty() {
        return;
    }
    cx.update(|cx| {
        update(cx, |chats, _| {
            if let Some(session) = chats.sessions.get_mut(chat)
                && session.process.as_ref().is_some_and(|current| Rc::ptr_eq(process, current))
            {
                session.models = models;
            }
        });
    });
}

pub fn refresh_models(chat: String, cx: &mut App) {
    if let Some(process) = process_of(&chat, cx) {
        cx.spawn(async move |cx| refresh_catalog(&chat, &process, cx).await).detach();
    }
}

/// The model in use, its reasoning level and the levels it offers.
async fn model_state(process: &AgentProcess) -> Result<(Option<ModelChoice>, Option<String>, Vec<String>), String> {
    let mut state = process.send(json!({"type": "get_state"}).as_object().cloned().unwrap_or_default()).await?;
    // Pi can restore a conversation’s previous model independently of the defaults.
    if state
        .get("model")
        .and_then(ModelChoice::from_json)
        .is_some_and(|model| !models::supported(&model.provider, &model.id))
    {
        let command =
            json!({"type": "set_model", "provider": files::OPENAI_PROVIDER, "modelId": files::DEFAULT_MODEL_ID});
        process.send(command.as_object().cloned().unwrap_or_default()).await?;
        state = process.send(json!({"type": "get_state"}).as_object().cloned().unwrap_or_default()).await?;
    }
    let model = state.get("model").and_then(ModelChoice::from_json);
    let level = state.get("thinkingLevel").and_then(Value::as_str).map(str::to_owned);
    let levels =
        process.send(json!({"type": "get_available_thinking_levels"}).as_object().cloned().unwrap_or_default()).await?;
    let levels = levels
        .get("levels")
        .and_then(Value::as_array)
        .map(|levels| levels.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    Ok((model, level, levels))
}

fn receive(id: &str, event: Map<String, Value>, cx: &mut App) {
    update(cx, |chats, _| {
        let Some(session) = chats.sessions.get_mut(id) else { return };
        if event.get("type").and_then(Value::as_str) == Some("thinking_level_changed")
            && let Some(level) = event.get("level").and_then(Value::as_str)
        {
            session.thinking_level = Some(level.to_owned());
        }
        session.transcript.apply(&event);
        if event.get("type").and_then(Value::as_str) == Some("agent_settled") {
            chats.touch(id);
        }
    });
}

fn process_ended(id: &str, serial: u64, errors: &str, cx: &mut App) {
    update(cx, |chats, _| {
        let Some(session) = chats.sessions.get_mut(id) else { return };
        if session.serial != serial || session.process.is_none() {
            return;
        }
        session.process = None;
        let reason =
            openarc_core::chat::rpc::last_error_line(errors).unwrap_or_else(|| t("browser.chat.agent_stopped"));
        session.state = SessionState::Failed(reason);
        session.transcript.append_notice(Text::Key("browser.chat.agent_stopped"), true);
    });
}

fn process_of(id: &str, cx: &App) -> Option<Rc<AgentProcess>> {
    chats(cx)?.session(id)?.process.clone()
}

/// Sends the person's message, starting the agent first when it does not run. While the agent works, it goes in
/// after the current step.
pub fn send(id: &str, text: &str, cx: &mut App) {
    let text = text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        if !start_session(&id, cx).await {
            return;
        }
        let Some((process, is_first, running)) = cx.update(|cx| {
            let session = chats(cx)?.session(&id)?;
            Some((session.process.clone()?, !session.transcript.has_user_message(), session.transcript.is_running))
        }) else {
            return;
        };
        let mut command = json!({"type": "prompt", "message": text});
        if running {
            command["streamingBehavior"] = json!("steer");
        }
        let sent = process.send(command.as_object().cloned().unwrap_or_default()).await;
        match sent {
            Ok(_) => {
                if is_first {
                    let title = core::title(&text).unwrap_or_else(|| t("browser.chat.untitled"));
                    cx.update(|cx| update(cx, |chats, _| chats.record(&id, title.clone())));
                    let _ = process
                        .send(
                            json!({"type": "set_session_name", "name": title}).as_object().cloned().unwrap_or_default(),
                        )
                        .await;
                }
                cx.update(|cx| update(cx, |chats, _| chats.touch(&id)));
            }
            Err(message) => {
                cx.update(|cx| {
                    update(cx, |chats, _| {
                        if let Some(session) = chats.sessions.get_mut(&id) {
                            session.transcript.append_notice(Text::Plain(message), true);
                        }
                    })
                });
            }
        }
    })
    .detach();
}

/// Stops the answer in progress.
pub fn stop(id: &str, cx: &mut App) {
    let Some(process) = process_of(id, cx) else { return };
    let open = chats(cx)
        .and_then(|chats| chats.session(id))
        .filter(|session| session.transcript.is_running)
        .map(|session| session.transcript.open_question().cloned());
    let Some(open) = open else { return };
    if let Some(question) = open {
        let deny = if question.confirm { transcript::DENY.to_owned() } else { t("browser.chat.deny") };
        answer(id, &question.id, &deny, cx);
    }
    let abort = process.send(json!({"type": "abort"}).as_object().cloned().unwrap_or_default());
    cx.spawn(async move |_| {
        let _ = abort.await;
    })
    .detach();
}

pub fn answer(id: &str, question_id: &str, option: &str, cx: &mut App) {
    let Some(process) = process_of(id, cx) else { return };
    update(cx, |chats, _| {
        let Some(session) = chats.sessions.get_mut(id) else { return };
        let question = session.transcript.items.iter().find_map(|item| match item {
            transcript::Item::Question(question) if question.id == question_id && question.answer.is_none() => {
                Some(question.clone())
            }
            _ => None,
        });
        let Some(question) = question else { return };
        session.transcript.answer(question_id, option);
        process.post(transcript::answer_record(&question, option));
    });
}

pub fn select_model(id: &str, choice: ModelChoice, cx: &mut App) {
    let Some(process) = process_of(id, cx) else { return };
    let previous = update(cx, |chats, _| {
        let session = chats.sessions.get_mut(id)?;
        if session.model.as_ref() == Some(&choice) {
            return None;
        }
        Some(session.model.replace(choice.clone()))
    })
    .flatten();
    let Some(previous) = previous else { return };
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        let command = json!({"type": "set_model", "provider": choice.provider, "modelId": choice.id});
        let result = async {
            process.send(command.as_object().cloned().unwrap_or_default()).await?;
            model_state(&process).await
        }
        .await;
        cx.update(|cx| {
            update(cx, |chats, _| {
                let Some(session) = chats.sessions.get_mut(&id) else { return };
                match result {
                    Ok((model, level, levels)) => {
                        session.model = model;
                        session.thinking_level = level;
                        session.thinking_levels = levels;
                        // The agent keeps a choice only for its own chat: the next chats start with it too.
                        let _ = chats.files.save_defaults(
                            chats.sessions.get(&id).and_then(|session| session.model.as_ref()),
                            chats.sessions.get(&id).and_then(|session| session.thinking_level.as_deref()),
                        );
                    }
                    Err(message) => {
                        session.model = previous;
                        session.transcript.append_notice(Text::Plain(message), true);
                    }
                }
            })
        });
    })
    .detach();
}

/// Sets how hard the model reasons; the next chats start with it too.
pub fn select_thinking_level(id: &str, level: &str, cx: &mut App) {
    let Some(process) = process_of(id, cx) else { return };
    let previous = update(cx, |chats, _| {
        let session = chats.sessions.get_mut(id)?;
        if session.thinking_level.as_deref() == Some(level) {
            return None;
        }
        Some(session.thinking_level.replace(level.to_owned()))
    })
    .flatten();
    let Some(previous) = previous else { return };
    let (id, level) = (id.to_owned(), level.to_owned());
    cx.spawn(async move |cx| {
        let result = process
            .send(json!({"type": "set_thinking_level", "level": level}).as_object().cloned().unwrap_or_default())
            .await;
        cx.update(|cx| {
            update(cx, |chats, _| match result {
                Ok(_) => {
                    let _ = chats.files.save_defaults(None, Some(&level));
                }
                Err(message) => {
                    if let Some(session) = chats.sessions.get_mut(&id) {
                        session.thinking_level = previous;
                        session.transcript.append_notice(Text::Plain(message), true);
                    }
                }
            })
        });
    })
    .detach();
}

pub fn set_fast(on: bool, cx: &mut App) {
    update(cx, |chats, _| {
        chats.fast = on;
        chats.files.set_fast_mode(on);
    });
}

pub fn set_shown_models(shown: Vec<String>, cx: &mut App) {
    update(cx, |chats, _| {
        chats.files.set_shown_models(&shown);
        chats.shown_models = shown;
    });
}

pub fn reset_shown_models(cx: &mut App) {
    set_shown_models(models::default_shown(), cx);
}

// MARK: - Sign in with ChatGPT

/// The token endpoint: OpenAI's, or `OPENARC_CHAT_TOKEN_URL` for a check against a stand-in.
pub(crate) fn token_url() -> String {
    std::env::var("OPENARC_CHAT_TOKEN_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| sign_in::TOKEN_URL.to_owned())
}

/// Opens OpenAI's sign-in page in a tab and waits for the person to come back from it.
pub fn sign_in(cx: &mut App) {
    let Some(prepared) = update(cx, |chats, _| {
        if chats.account == Account::SigningIn {
            return None;
        }
        chats.sign_in_error = None;
        let device = match chats.files.device_id() {
            Ok(device) => device,
            Err(error) => {
                chats.sign_in_error = Some(error.to_string());
                return None;
            }
        };
        chats.account = Account::SigningIn;
        let cancelled = Arc::new(AtomicBool::new(false));
        chats.sign_in_cancel = Some(cancelled.clone());
        let request = sign_in::request(&device);
        chats.sign_in_url = Some(request.url.clone());
        Some((request, cancelled))
    })
    .flatten() else {
        return;
    };
    let (request, cancelled) = prepared;
    let callback = sign_in_listener::wait_for_callback(cancelled.clone(), t("browser.chat.sign_in_callback_page"));
    log::info!("chat: signing in, waiting on 127.0.0.1:{}", sign_in::CALLBACK_PORT);
    // Once the person is back, the sign-in tab closes and the tab shown before shows again. It opens once the window
    // that asked, as from its own Settings or panel, is done with this turn.
    let page = Rc::new(std::cell::RefCell::new(None));
    let opened = page.clone();
    let url = request.url.clone();
    cx.defer(move |cx| *opened.borrow_mut() = crate::ui::window::windows::open_sign_in_tab(&url, cx));
    cx.spawn(async move |cx| {
        let target = callback.recv().await;
        let result: Result<(Value, Option<String>), Failure> = match target {
            Err(_) => Err(Failure::InvalidCallback(String::new())),
            Ok(Err(failure)) => Err(failure),
            Ok(Ok(target)) => match sign_in::callback(&target, &request.state) {
                Err(failure) => Err(failure),
                Ok(callback) => {
                    let body = sign_in::token_request_body(&callback, &request.verifier);
                    let url = token_url();
                    let answer = cx
                        .background_executor()
                        .spawn(async move {
                            openarc_native::request(
                                "POST",
                                &url,
                                &[
                                    ("Accept", "application/json"),
                                    ("Content-Type", "application/x-www-form-urlencoded"),
                                ],
                                Some(body.as_bytes()),
                            )
                        })
                        .await;
                    match answer {
                        None => Err(Failure::Unreachable),
                        Some((status, body)) if !(200..300).contains(&status) => Err(Failure::TokenRequest {
                            status,
                            body: String::from_utf8_lossy(&body[..body.len().min(400)]).into_owned(),
                        }),
                        Some((_, body)) => {
                            let text = String::from_utf8_lossy(&body).into_owned();
                            sign_in::credential(&text, &callback.client_id, now())
                                .map(|credential| (credential, sign_in::email(&text)))
                        }
                    }
                }
            },
        };
        let cancelled = cancelled.load(Ordering::Relaxed);
        let signed_in = result.is_ok();
        match &result {
            Ok(_) => log::info!("chat: signed in with ChatGPT"),
            Err(failure) => log::info!("chat: the sign-in ended: {failure:?}"),
        }
        cx.update(|cx| {
            update(cx, |chats, _| {
                chats.sign_in_cancel = None;
                chats.sign_in_url = None;
                match result {
                    Ok((credential, email)) => {
                        if let Err(error) = chats.files.save_sign_in(credential, &files::Account { email }) {
                            chats.sign_in_error = Some(error.to_string());
                        }
                        // Agents started before read the old sign-in.
                        chats.shut_down_agents();
                    }
                    Err(_) if cancelled => {}
                    Err(failure) => chats.sign_in_error = Some(failure_text(&failure)),
                }
                chats.account = Account::SignedOut;
                chats.refresh_account();
            });
            // Once signed in, the sign-in tab goes; a failed or cancelled sign-in leaves it, as the Mac app does.
            if signed_in && let Some((handle, previous, opened)) = page.borrow_mut().take() {
                crate::ui::window::windows::close_sign_in_tab(handle, previous, opened, cx);
            }
        });
    })
    .detach();
}

fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::Denied(reason) => tf("browser.chat.sign_in_denied", &[reason]),
        Failure::InvalidCallback(reason) | Failure::InvalidTokenResponse(reason) => reason.clone(),
        Failure::TokenRequest { status, body } => tf("browser.chat.sign_in_denied", &[&format!("{status}: {body}")]),
        Failure::PortInUse => t("browser.chat.sign_in_port_in_use"),
        Failure::Unreachable => t("browser.max.chatgpt.unreachable"),
    }
}

/// Whether a sign-in waits for the person on OpenAI's page.
pub fn signing_in(cx: &App) -> bool {
    chats(cx).is_some_and(|chats| chats.account == Account::SigningIn)
}

pub fn cancel_sign_in(cx: &mut App) {
    update(cx, |chats, _| {
        if let Some(cancelled) = chats.sign_in_cancel.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
        chats.account = Account::SignedOut;
        chats.refresh_account();
    });
}

pub fn sign_out(cx: &mut App) {
    update(cx, |chats, _| {
        chats.shut_down_agents();
        let _ = chats.files.sign_out();
        chats.refresh_account();
    });
}

/// Reads the sign-in again, as when a panel shows.
pub fn refresh_account(cx: &mut App) {
    let changed_now = cx.try_global::<Chats>().is_some_and(|chats| {
        let signed_in = chats.files.is_signed_in();
        chats.account != Account::SigningIn && signed_in != chats.is_signed_in()
            || chats.fast != chats.files.is_fast_mode()
    });
    if changed_now {
        update(cx, |chats, _| chats.refresh_account());
    }
}

// MARK: - The agent

/// Downloads the agent, checks it and unpacks it, on the person's request.
pub fn install_agent(cx: &mut App) {
    let Some(prepared) = update(cx, |chats, _| {
        if matches!(chats.install, InstallState::Downloading(_) | InstallState::Installing | InstallState::Installed) {
            return None;
        }
        let release = chats.release.clone()?;
        chats.install = InstallState::Downloading(0.);
        let cancelled = Arc::new(AtomicBool::new(false));
        chats.install_cancel = Some(cancelled.clone());
        Some((release, chats.agent_root.clone(), cancelled))
    })
    .flatten() else {
        return;
    };
    let (release, root, cancelled) = prepared;
    enum Progress {
        Downloaded(f64),
        Installing,
        Done(Result<(), String>),
    }
    let (sender, progress) = async_channel::unbounded::<Progress>();
    let flag = cancelled.clone();
    let spawned = std::thread::Builder::new().name("openarc-chat-install".into()).spawn(move || {
        let archive = std::env::temp_dir().join(format!("openarc-chat-agent-{}", files::uuid()));
        let size = release.size.max(1) as f64;
        let mut last = 0.;
        let status = openarc_native::download(&release.url, &archive, &mut |written| {
            let fraction = (written as f64 / size).min(1.);
            if fraction - last >= 0.01 {
                last = fraction;
                sender.send_blocking(Progress::Downloaded(fraction)).ok();
            }
            !flag.load(Ordering::Relaxed)
        });
        let result = match status {
            Ok(200..=299) => {
                sender.send_blocking(Progress::Installing).ok();
                release.install(&archive, &root).map_err(|failure| match failure {
                    InstallFailure::Checksum => t("browser.chat.install_checksum"),
                    InstallFailure::Unpack => t("browser.chat.install_unpack_failed"),
                })
            }
            Ok(status) => Err(tf("browser.chat.install_download_failed", &[&status.to_string()])),
            Err(_) if flag.load(Ordering::Relaxed) => Err(String::new()),
            Err(error) => Err(error),
        };
        sender.send_blocking(Progress::Done(result)).ok();
    });
    if spawned.is_err() {
        update(cx, |chats, _| chats.install = InstallState::Failed(tf("browser.chat.install_download_failed", &["0"])));
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(step) = progress.recv().await {
            cx.update(|cx| {
                update(cx, |chats, _| {
                    chats.install = match step {
                        Progress::Downloaded(fraction) => InstallState::Downloading(fraction),
                        Progress::Installing => InstallState::Installing,
                        Progress::Done(Ok(())) => InstallState::Installed,
                        // Cancelled.
                        Progress::Done(Err(reason)) if reason.is_empty() => InstallState::NotInstalled,
                        Progress::Done(Err(reason)) => InstallState::Failed(reason),
                    };
                    if !matches!(chats.install, InstallState::Downloading(_) | InstallState::Installing) {
                        chats.install_cancel = None;
                    }
                })
            });
        }
    })
    .detach();
}

pub fn cancel_install(cx: &mut App) {
    if let Some(chats) = cx.try_global::<Chats>()
        && let Some(cancelled) = &chats.install_cancel
    {
        cancelled.store(true, Ordering::Relaxed);
    }
}

/// Ends every chat's agent and removes every installed release.
pub fn remove_agent(cx: &mut App) {
    cancel_install(cx);
    update(cx, |chats, _| {
        chats.shut_down_agents();
        let _ = std::fs::remove_dir_all(&chats.agent_root);
        chats.install = InstallState::NotInstalled;
    });
}

/// Shows the chat's working folder in the system's file manager.
pub fn show_files(cx: &mut App) {
    let Some(folder) = chats(cx).map(|chats| {
        chats.files.make_directories();
        chats.files.work_directory()
    }) else {
        return;
    };
    cx.open_with_system(&folder);
}

/// Settings' rows, as the Mac app words them: the agent's, then the account's; each a title, a detail and its
/// buttons (title, command).
pub fn settings_rows(cx: &App) -> Vec<(String, String, Vec<(String, &'static str)>)> {
    let Some(chats) = chats(cx) else { return Vec::new() };
    let size = chats.release.as_ref().map_or(0, |release| release.size);
    let version = chats.release.as_ref().map_or(release::VERSION, |release| release.version);
    let agent = match &chats.install {
        InstallState::Installed => (
            tf("browser.settings.chat.agent_installed", &[version]),
            vec![(t("browser.settings.chat.agent_remove"), "removeAgent")],
        ),
        InstallState::Downloading(fraction) => (
            tf("browser.chat.install_downloading", &[&((fraction * 100.).round() as i64).to_string()]),
            vec![(t("browser.chat.sign_in_cancel"), "cancelInstall")],
        ),
        InstallState::Installing => (t("browser.chat.install_installing"), Vec::new()),
        InstallState::NotInstalled | InstallState::Failed(_) => {
            let title = match &chats.install {
                InstallState::Failed(reason) => reason.clone(),
                _ => t("browser.settings.chat.agent_not_installed"),
            };
            (title, vec![(tf("browser.chat.install_button", &[&byte_count(size)]), "installAgent")])
        }
    };
    let account = match &chats.account {
        Account::SignedIn(email) => (
            tf("browser.settings.chat.signed_in", &[email.as_deref().unwrap_or("ChatGPT")]),
            vec![
                (t("browser.settings.chat.show_files"), "showFiles"),
                (t("browser.settings.chat.sign_out"), "signOut"),
            ],
        ),
        Account::SigningIn => (t("browser.chat.signing_in"), vec![(t("browser.chat.sign_in_cancel"), "cancelSignIn")]),
        Account::SignedOut => {
            (t("browser.settings.chat.signed_out"), vec![(t("browser.chat.sign_in_button"), "signIn")])
        }
    };
    vec![
        (agent.0, t("browser.settings.chat.agent_detail"), agent.1),
        (account.0, t("browser.settings.chat.detail"), account.1),
    ]
}

/// A Settings button's command.
pub fn command(name: &str, cx: &mut App) {
    match name {
        "signIn" => sign_in(cx),
        "cancelSignIn" => cancel_sign_in(cx),
        "signOut" => sign_out(cx),
        "installAgent" => install_agent(cx),
        "cancelInstall" => cancel_install(cx),
        "removeAgent" => remove_agent(cx),
        "showFiles" => show_files(cx),
        _ => {}
    }
}

/// The chats as the checks' control file reports them (`ui/window/control.rs`): the account, the assistant, the
/// last sign-in error, and the chat's session with its items in words.
pub fn describe(chat: Option<&str>, cx: &App) -> Value {
    let Some(chats) = chats(cx) else { return Value::Null };
    let account = match &chats.account {
        Account::SignedOut => json!("signed-out"),
        Account::SigningIn => json!("signing-in"),
        Account::SignedIn(email) => json!(format!("signed-in {}", email.as_deref().unwrap_or(""))),
    };
    let install = match &chats.install {
        InstallState::NotInstalled => "not-installed".to_owned(),
        InstallState::Downloading(fraction) => format!("downloading {:.0}", fraction * 100.),
        InstallState::Installing => "installing".to_owned(),
        InstallState::Installed => "installed".to_owned(),
        InstallState::Failed(reason) => format!("failed {reason}"),
    };
    let session = chat.and_then(|chat| chats.session(chat));
    let items: Vec<String> = session
        .map(|session| {
            session
                .transcript
                .items
                .iter()
                .map(|item| match item {
                    transcript::Item::User { text, .. } => format!("user: {text}"),
                    transcript::Item::Assistant { text, .. } => format!("assistant: {text}"),
                    transcript::Item::Tool(tool) => {
                        format!("tool {:?}: {} {}", tool.state, text_of(&tool.verb), tool.object)
                    }
                    transcript::Item::Question(question) => format!("question: {}", question.title),
                    transcript::Item::Notice { text, .. } => format!("notice: {}", text_of(text)),
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "account": account,
        "install": install,
        "error": chats.sign_in_error,
        "sign_in_url": chats.sign_in_url,
        "chats": chats.chats.len(),
        "state": session.map(|session| format!("{:?}", session.state)),
        "model": session.and_then(|session| session.model.as_ref().map(ModelChoice::key)),
        "running": session.is_some_and(|session| session.transcript.is_running),
        "items": items,
    })
}

fn text_of(text: &Text) -> String {
    match text {
        Text::Key(key) => t(key),
        Text::Plain(text) => text.clone(),
    }
}

/// "48.2 MB", as `ByteCountFormatter` writes a file's size.
pub fn byte_count(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes < 1000. {
        return format!("{bytes} bytes");
    }
    for (unit, scale) in [("KB", 1e3), ("MB", 1e6), ("GB", 1e9)] {
        if bytes < scale * 1000. {
            let value = bytes / scale;
            let text = if value < 100. { format!("{value:.1}") } else { format!("{value:.0}") };
            return format!("{} {unit}", text.strip_suffix(".0").unwrap_or(&text));
        }
    }
    format!("{:.1} TB", bytes / 1e12)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_read_as_the_mac_writes_them() {
        assert_eq!(super::byte_count(48_179_247), "48.2 MB");
        assert_eq!(super::byte_count(62_045_181), "62 MB");
        assert_eq!(super::byte_count(512), "512 bytes");
    }
}
