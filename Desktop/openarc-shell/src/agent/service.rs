//! The agent protocol over the shell's windows, as the AppKit interface's `BrowserAgentService`: each request finds
//! its tab (the agent conversation's own, or the one the person looks at), reads the page through DevTools and the
//! core's outline, acts with DevTools' input, and answers with what changed. The person is asked before a program's
//! first request (`BrowserAgentGate`).

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::OnceLock,
    time::Duration,
};

use gpui::{App, AsyncApp, WindowHandle};
use openarc_core::agent::{
    self as core, CoreAgentFrame, CoreAgentRef, CoreAgentTree, html_read,
    report::{self, CoreAgentRefLabel},
    sessions::{self, AgentSessions},
};
use serde_json::{Map, Value, json};

use super::{
    Agents, Caller,
    server::{self, Incoming, Server},
};
use crate::clock::Instant;
use crate::{
    engine::PageId,
    ui::{
        settings::{
            prefs::{self, key},
            strings::{t, tf},
        },
        window::{BrowserWindow, agent::AgentTab, windows},
    },
};

mod browser;
mod customize;
mod data;
mod own;
mod repl;
mod ui;
pub(super) use repl::Repl;
pub(crate) use ui::{Known, clicks as ui_clicks, holds_control as ui_holds_control, press_known};
pub(super) use ui::{acting as ui_acting, points_in as ui_points_in};

pub(crate) type Params = Map<String, Value>;
pub(crate) type Answer = Result<Value, String>;
pub(crate) type Pending<'a> = Pin<Box<dyn Future<Output = Answer> + 'a>>;

/// How long to wait for a DevTools answer: a script may take a while, a stalled page never answers.
const DEVTOOLS_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a question stays up before the request is refused, so an agent isn't left waiting.
const ANSWER_TIMEOUT: f64 = 120.;
/// How long the page must go without a DOM change or a finished request to count as settled, in ms; the longest wait
/// for that, and the longest while requests the action sent are still out, in seconds.
const QUIET_SPAN_MS: u32 = 30;
const IDLE_SPAN_MS: u32 = 15;
const LOCAL_QUIET_SPAN_MS: u32 = 20;
const LOCAL_IDLE_SPAN_MS: u32 = 10;
const QUIET_LIMIT: f64 = 1.5;
const PENDING_LIMIT: f64 = 5.;
/// How long a click waits for a disabled control to turn on.
const ENABLED_LIMIT: f64 = 1.5;
/// The most child frames a snapshot reads, and the most labels an annotated screenshot draws.
const MAXIMUM_FRAMES: usize = 20;
const MAXIMUM_LABELS: usize = 300;
/// The node of the placeholder ref that carries numbering over to a new document; no DOM node has it.
const NUMBERING_NODE: i64 = -1;
/// A node on an engine without DevTools' DOM (WebKit, Ladybird): the script expression that finds the element in the
/// page, and what to say when it finds none.
const SCRIPT_NODE: &str = "openArcScript";
const SCRIPT_MISSING: &str = "openArcMissing";
/// The most file bytes an upload hands a page without DevTools' DOM, as a script.
const SCRIPT_UPLOAD_LIMIT: usize = 50 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Service {
    server: Option<Server>,
    /// The chats' own socket (docs/chat.md), open from the first chat whether or not agent access is on.
    chat_server: Option<Server>,
    /// When and why the socket last failed to open: another app may hold its path, so it is tried again only now
    /// and then, and said once.
    refused: Option<(Instant, server::Refusal)>,
    requests: Option<async_channel::Sender<Incoming>>,
    sessions: AgentSessions,
    /// The refs of the interface's own controls (`openarc ui`).
    ui: ui::Refs,
    /// The sessions' JavaScript interpreters (`openarc repl`), by session.
    repls: HashMap<String, std::rc::Rc<Repl>>,
    /// Refs by DOM node, for the document their snapshot read.
    refs: HashMap<String, (String, Vec<CoreAgentRef>)>,
    /// What each ref showed in its tab's snapshots.
    labels: HashMap<String, HashMap<String, CoreAgentRefLabel>>,
    /// The highest ref number a tab handed out, over all its documents.
    floor: HashMap<String, i64>,
    /// Refs of a tab's earlier documents.
    retired: HashMap<String, HashSet<String>>,
    /// Each tab's last outline per scope, on its address, for the next snapshot's diff.
    outlines: HashMap<String, (String, HashMap<String, String>)>,
    /// Last interactive outline per tab/URL so consecutive actions reuse `before` without a second AX-tree pass.
    cached_interactive: HashMap<String, (String, String)>,
    ax_enabled: HashSet<String>,
    dom_enabled: HashSet<String>,
    lean_tabs: HashSet<String>,
    /// Tabs whose refs the page keeps (`window[store_key()]`), on an engine without DevTools' accessibility tree,
    /// with the document they belong to.
    script_refs: HashMap<String, String>,
    focus_emulated: HashSet<String>,
    /// Closing the socket invalidates outstanding sign-in approvals, even if it is immediately reopened.
    signin_epoch: u64,
    /// When the person last let each agent (`Caller::key`) use their saved passwords, for `data::SIGN_IN_GRANT`.
    /// Kept in memory alone, so it ends with the app.
    signin_grants: HashMap<String, std::time::SystemTime>,
    /// Sign-ins waiting for one answer about the same agent.
    signin_asking: HashMap<String, Vec<async_channel::Sender<bool>>>,
    sealed: HashMap<String, HashSet<String>>,
    sensitive_fields: HashMap<String, HashSet<i64>>,
    callers: HashMap<i32, Caller>,
    allowed: HashSet<i32>,
    denied: HashSet<i32>,
    /// Requests waiting for the person's answer, by the caller it is about.
    asking: HashMap<String, Vec<(i32, async_channel::Sender<bool>)>>,
}

impl Service {
    pub(super) fn owner_of_tab(&self, tab: &str) -> Option<String> {
        self.sessions.owner(tab).map(str::to_owned)
    }

    pub(super) fn adopt_child(&mut self, tab: &str, session: &str) {
        self.sessions.adopt_child(tab, session);
    }

    pub(super) fn owned_tabs(&self) -> HashSet<String> {
        self.sessions.owned_tabs()
    }

    /// Asks again before the agent's next sign-in with a saved password.
    pub(super) fn forget_signins(&mut self, key: &str) {
        self.signin_grants.remove(key);
    }
}

/// Seconds since the service's clock started, for the sessions' idle time.
fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The keys the page's own helpers keep their state under, the same for the run.
fn store_key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        format!("__openArcAgentRefs{:08x}", (nanos as u32) ^ std::process::id())
    })
}

fn quiet_key() -> String {
    format!("{}Quiet", store_key())
}

fn dialog_key() -> String {
    format!("{}Dialogs", store_key())
}

pub(super) fn start(cx: &mut App) {
    let (sender, requests) = async_channel::unbounded::<Incoming>();
    cx.global_mut::<Agents>().service.requests = Some(sender);
    cx.spawn(async move |cx| {
        while let Ok(incoming) = requests.recv().await {
            let cx2 = cx.clone();
            cx.spawn(async move |_| serve(incoming, cx2).await).detach();
        }
    })
    .detach();
    // A quiet session must expire even if the agent never sends another command.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            touch(cx, &Params::new());
        }
    })
    .detach();
    // The setting may change in Settings or from the pill: the socket follows it.
    cx.spawn(async move |cx| {
        loop {
            cx.update(refresh_access);
            cx.background_executor().timer(Duration::from_millis(500)).await;
        }
    })
    .detach();
}

/// Opens the socket while agent access is on, and closes it, with every connection, once it is off.
pub(super) fn refresh_access(cx: &mut App) {
    let enabled = super::access_enabled();
    let Some(agents) = super::agents_mut(cx) else { return };
    let service = &mut agents.service;
    match (enabled, service.server.is_some()) {
        (true, false) => {
            if service.refused.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(10)) {
                return;
            }
            let (path, chosen) = socket_path();
            let Some(requests) = service.requests.clone() else { return };
            match Server::start(&path, requests) {
                Ok(server) => {
                    service.server = Some(server);
                    service.refused = None;
                }
                Err(refusal) => {
                    if service.refused.as_ref().is_none_or(|(_, earlier)| *earlier != refusal) {
                        match &refusal {
                            server::Refusal::Served => {
                                log::error!("another app serves agents at {}; this one does not", path.display())
                            }
                            server::Refusal::Failed(error) => {
                                log::error!("no agent socket at {}: {error}", path.display())
                            }
                        }
                    }
                    service.refused = Some((Instant::now(), refusal));
                }
            }
            // A copy on a socket of its own, such as an automated check, leaves the shell's `openarc` with the
            // browser on the default socket.
            if service.server.is_some() && !chosen {
                install_command_line_tool(super::access_chosen());
            }
        }
        (false, true) => {
            if let Some(server) = service.server.take() {
                log::info!("agent socket at {} closed", server.path().display());
                service.signin_epoch = service.signin_epoch.wrapping_add(1);
                service.signin_grants.clear();
                repl::stop_all(service);
            }
        }
        _ => {}
    }
}

/// `--agent-socket=<path>`, else one of its own for a copy started with `--runtime-suffix`, so an isolated copy
/// never goes near the person's, else the browser's own socket; whether the path was chosen.
fn socket_path() -> (PathBuf, bool) {
    socket_path_for(crate::launch::args(), &socket_directory())
}

#[cfg(target_os = "linux")]
pub(super) fn socket_path_of(arguments: Vec<String>) -> PathBuf {
    socket_path_for(arguments, &socket_directory()).0
}

/// Where the browser's socket lives: the Mac app's Application Support folder, else the data folder the `openarc`
/// command line looks in (`client::socket_path`).
fn socket_directory() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Library/Application Support/OpenArc")
    } else {
        crate::launch::data_directory()
    }
}

fn socket_path_for(arguments: Vec<String>, directory: &std::path::Path) -> (PathBuf, bool) {
    if let Some(path) = arguments.iter().find_map(|argument| argument.strip_prefix("--agent-socket=")) {
        return (PathBuf::from(path), true);
    }
    if let Some(suffix) = crate::session::runtime_suffix(arguments) {
        return (directory.join(format!("agent-{suffix}.sock")), true);
    }
    (directory.join("agent.sock"), false)
}

/// Links `openarc` where shells look. Never replaces a file it didn't make. Only the Mac app carries the tool in its
/// bundle; on Windows and Linux the installed program is `openarc` itself. A link OpenArc made before moves to this
/// app; a new one is made only with `create`, once the person turned agent access on themselves, so the default
/// writes nothing outside the app's own folders.
fn install_command_line_tool(create: bool) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let Some(tool) = std::env::current_exe()
        .ok()
        .and_then(|executable| Some(executable.parent()?.parent()?.join("Resources/bin/openarc")))
        .filter(|tool| tool.is_file())
    else {
        return;
    };
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    let directory = home.join(".local/bin");
    let link = directory.join("openarc");
    if let Ok(existing) = std::fs::read_link(&link) {
        if existing == tool || !existing.to_string_lossy().ends_with("Contents/Resources/bin/openarc") {
            return;
        }
        let _ = std::fs::remove_file(&link);
    } else if link.exists() || !create {
        return;
    }
    let _ = std::fs::create_dir_all(&directory);
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&tool, &link);
}

// MARK: - Callers and consent

fn caller_of(pid: i32) -> Caller {
    let executables = if pid > 0 { openarc_native::agent::process_chain(pid) } else { Vec::new() };
    let found = core::caller::caller(executables);
    let place = found
        .app_path
        .as_deref()
        .and_then(openarc_native::agent::bundle_identifier)
        .or_else(|| found.app_path.clone())
        .or_else(|| found.program.clone());
    let app_name = found
        .app_path
        .as_deref()
        .map(|path| openarc_native::agent::app_name(path).unwrap_or_else(|| sessions::app_name(path)));
    let title = sessions::caller_title(
        found.agent.as_deref(),
        app_name.as_deref(),
        found.program.as_deref(),
        &t("browser.agent.caller_unknown"),
        |agent, app| tf("browser.agent.caller_in_app", &[agent, app]),
    );
    Caller {
        key: sessions::approval_key(found.agent.as_deref(), place.as_deref()),
        agent: found.agent,
        app_path: found.app_path,
        title,
    }
}

/// Whether `caller`, running as process `pid`, may drive the browser now: the person allowed it for good or for
/// this process, or lets every agent in; else they are asked, once for every request waiting on the same caller.
async fn admit(caller: &Caller, pid: i32, cx: &AsyncApp) -> bool {
    enum Gate {
        Open,
        Closed,
        Wait(async_channel::Receiver<bool>),
        Ask(async_channel::Receiver<bool>),
    }
    let gate = cx.update_global::<Agents, _>(|agents, _| {
        let service = &mut agents.service;
        let stored = prefs::data(key::AGENT_APPROVALS);
        let standing = standing_admission(
            prefs::flag(key::AGENT_AUTO_APPROVE, false)
                || service.allowed.contains(&pid)
                || sessions::approvals_contain(stored.as_deref(), &caller.key),
            service.denied.contains(&pid),
            crate::headless::enabled(),
            crate::headless::agents_allowed(),
        );
        match standing {
            Some(true) => return Gate::Open,
            Some(false) => return Gate::Closed,
            None => {}
        }
        let (sender, receiver) = async_channel::bounded(1);
        let waiting = service.asking.entry(caller.key.clone()).or_default();
        waiting.push((pid, sender));
        if waiting.len() == 1 { Gate::Ask(receiver) } else { Gate::Wait(receiver) }
    });
    let receiver = match gate {
        Gate::Open => return true,
        Gate::Closed => return false,
        Gate::Wait(receiver) => receiver,
        Gate::Ask(receiver) => {
            let (answered, answer) = async_channel::bounded(1);
            // A copy an automated check runs stays behind the person's apps.
            let activate = cx.update(|cx| windows::engine(cx).is_some_and(|(_, activate)| activate));
            #[cfg(not(target_os = "macos"))]
            let _ = activate;
            #[cfg(not(target_os = "macos"))]
            ask_in_window(
                cx.update(|cx| windows::agent_windows(cx).first().copied()),
                &tf("browser.agent.consent_title", &[&caller.title]),
                &t("browser.agent.consent_detail"),
                &[
                    &t("browser.agent.consent_deny"),
                    &t("browser.agent.consent_allow_once"),
                    &t("browser.agent.consent_allow"),
                ],
                cx,
                move |choice| {
                    answered.try_send(consent_answer(choice)).ok();
                },
            );
            #[cfg(target_os = "macos")]
            openarc_native::agent::ask(
                &tf("browser.agent.consent_title", &[&caller.title]),
                &t("browser.agent.consent_detail"),
                caller.app_path.as_deref(),
                [
                    &t("browser.agent.consent_allow"),
                    &t("browser.agent.consent_allow_once"),
                    &t("browser.agent.consent_deny"),
                ],
                ANSWER_TIMEOUT,
                activate,
                move |choice| {
                    answered.try_send(choice).ok();
                },
            );
            let choice = answer.recv().await.unwrap_or(openarc_native::agent::Answer::Unanswered);
            cx.update_global::<Agents, _>(|agents, _| {
                use openarc_native::agent::Answer;
                let service = &mut agents.service;
                let admitted = match choice {
                    Answer::Always => {
                        let unix = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0., |since| since.as_secs_f64());
                        let stored = prefs::data(key::AGENT_APPROVALS);
                        let data = sessions::approvals_adding(
                            stored.as_deref(),
                            &caller.key,
                            &caller.title,
                            caller.app_path.as_deref(),
                            unix,
                        );
                        prefs::set_data(key::AGENT_APPROVALS, Some(&data));
                        true
                    }
                    Answer::Once => {
                        service.allowed.insert(pid);
                        true
                    }
                    Answer::Deny => {
                        service.denied.insert(pid);
                        false
                    }
                    Answer::Unanswered => false,
                };
                for (process, waiting) in service.asking.remove(&caller.key).unwrap_or_default() {
                    let permitted = admitted && (!matches!(choice, Answer::Once) || process == pid);
                    waiting.try_send(permitted).ok();
                }
            });
            receiver
        }
    };
    receiver.recv().await.unwrap_or(false)
}

/// What a request gets without a question: let in by an approval that stands (the setting, an earlier answer),
/// refused by an earlier answer, or, in headless mode, decided by `serve --allow-agents`, since nobody is there to
/// ask. `None` asks the person.
fn standing_admission(approved: bool, denied: bool, headless: bool, headless_agents: bool) -> Option<bool> {
    if approved || (headless && headless_agents) {
        Some(true)
    } else if denied || headless {
        Some(false)
    } else {
        None
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn consent_answer(choice: Option<usize>) -> openarc_native::agent::Answer {
    use openarc_native::agent::Answer;
    match choice {
        Some(2) => Answer::Always,
        Some(1) => Answer::Once,
        Some(_) => Answer::Deny,
        None => Answer::Unanswered,
    }
}

/// Windows and Linux use the shell's dialog. The first button refuses access on Return or Escape.
/// A timeout or missing window also refuses access. A late click cannot approve a timed-out request.
#[cfg(not(target_os = "macos"))]
fn ask_in_window(
    window: Option<WindowHandle<BrowserWindow>>,
    title: &str,
    detail: &str,
    buttons: &[&str],
    cx: &AsyncApp,
    done: impl FnOnce(Option<usize>) + 'static,
) {
    let Some(window) = window else {
        done(None);
        return;
    };
    let (title, detail) = (title.to_owned(), detail.to_owned());
    let buttons: Vec<String> = buttons.iter().copied().map(str::to_owned).collect();
    let task = cx.update(|cx| {
        window.update(cx, |_, window, cx| {
            window.spawn(cx, async move |cx| {
                let labels: Vec<&str> = buttons.iter().map(String::as_str).collect();
                let timeout = cx.background_executor().timer(Duration::from_secs_f64(ANSWER_TIMEOUT));
                prompt_until(crate::ui::dialogs::choose_for_person(cx, &title, &detail, &labels, 0), timeout).await
            })
        })
    });
    cx.spawn(async move |_| {
        done(match task {
            Ok(task) => task.await,
            Err(_) => None,
        });
    })
    .detach();
}

// Dropping the pending dialog closes its own popup. Expiry wins even if a
// late click arrived in the same turn of the event loop.
#[cfg(not(target_os = "macos"))]
async fn prompt_until(choice: impl Future<Output = Option<usize>>, timeout: impl Future<Output = ()>) -> Option<usize> {
    let mut timeout = std::pin::pin!(timeout);
    let mut choice = std::pin::pin!(choice);
    std::future::poll_fn(|cx| {
        if timeout.as_mut().poll(cx).is_ready() { std::task::Poll::Ready(None) } else { choice.as_mut().poll(cx) }
    })
    .await
}

#[cfg(all(test, not(target_os = "macos")))]
#[test]
fn expired_agent_prompt_closes_the_receiver_and_rejects_late_answers() {
    use std::future::{pending, ready};
    use std::task::{Context, Poll, Waker};
    let mut cx = Context::from_waker(Waker::noop());
    let (send, receive) = async_channel::bounded(1);
    let choice = async move { receive.recv().await.ok() };
    assert_eq!(std::pin::pin!(prompt_until(choice, ready(()))).poll(&mut cx), Poll::Ready(None));
    assert!(send.is_closed());
    assert_eq!(std::pin::pin!(prompt_until(ready(Some(1)), ready(()))).poll(&mut cx), Poll::Ready(None));
    assert_eq!(std::pin::pin!(prompt_until(ready(Some(1)), pending())).poll(&mut cx), Poll::Ready(Some(1)));
}

/// Opens the chats' socket at `path` once, and answers it; its requests need no consent and the pill names "Chat",
/// as `BrowserAgentService.respondAsChat` answers the AppKit interface's chats.
pub(super) fn start_chat_socket(path: &std::path::Path, cx: &mut App) -> bool {
    // The windowless check's assistant asks in this process.
    if crate::WINDOWLESS {
        return false;
    }
    let Some(agents) = super::agents_mut(cx) else { return false };
    if agents.service.chat_server.is_some() {
        return true;
    }
    let (sender, requests) = async_channel::unbounded::<Incoming>();
    let Ok(server) = Server::start(path, sender) else { return false };
    agents.service.chat_server = Some(server);
    cx.spawn(async move |cx| {
        while let Ok(incoming) = requests.recv().await {
            let cx2 = cx.clone();
            cx.spawn(async move |_| serve_chat(incoming, cx2).await).detach();
        }
    })
    .detach();
    true
}

async fn serve_chat(incoming: Incoming, cx: AsyncApp) {
    let response = match sessions::parse_request(&incoming.line) {
        Err(error) => sessions::encode_response(None, Err(error)),
        Ok(request) => {
            let answer = handle_for_chat(&cx, request.method, request.params).await;
            sessions::encode_response(request.id.as_ref(), answer)
        }
    };
    incoming.reply.send(response).ok();
}

/// Serves a request of a chat's assistant.
pub(crate) async fn handle_for_chat(cx: &AsyncApp, method: String, params: Params) -> Answer {
    let caller = Caller { agent: None, app_path: None, key: "chat".to_owned(), title: t("browser.chat.caller") };
    handle(cx, method, params, Some(caller)).await
}

async fn serve(incoming: Incoming, cx: AsyncApp) {
    let response = match sessions::parse_request(&incoming.line) {
        Err(error) => sessions::encode_response(None, Err(error)),
        Ok(request) => {
            let peer = incoming.peer;
            let caller = cx.update_global::<Agents, _>(|agents, _| {
                agents.service.callers.entry(peer).or_insert_with(|| caller_of(peer)).clone()
            });
            if admit(&caller, peer, &cx).await {
                let answer = handle(&cx, request.method, request.params, Some(caller)).await;
                sessions::encode_response(request.id.as_ref(), answer)
            } else if crate::headless::enabled() {
                sessions::encode_response(request.id.as_ref(), Err(crate::headless::REFUSAL.to_owned()))
            } else {
                sessions::encode_response(
                    request.id.as_ref(),
                    Err(tf("browser.agent.consent_refused", &[&caller.title])),
                )
            }
        }
    };
    incoming.reply.send(response).ok();
}

// MARK: - The account, without a window

/// `openarc account …` in headless mode: the account's state, a sign-in with a code sent by email, a sign-out. A
/// browser with a window signs in in Settings ▸ Accounts, where the person sees what they join.
async fn account(cx: &AsyncApp, method: &str, params: &Params) -> Answer {
    use crate::ui::settings::accounts;
    if !crate::headless::enabled() {
        return Err("This OpenArc has a window: sign in and out in Settings > Accounts.".into());
    }
    match method {
        "account.status" => Ok(cx.update(accounts::command_line_status)),
        "account.signin" => accounts::command_line_send_code(required(params, "email")?.to_owned(), cx).await,
        "account.verify" => {
            let email = text(params, "email").map(str::to_owned);
            accounts::command_line_verify_code(required(params, "code")?.to_owned(), email, cx).await
        }
        "account.signout" => Ok(cx.update(accounts::command_line_sign_out)),
        _ => Err(format!("Unknown command {method}. Run `openarc account help`.")),
    }
}

// MARK: - Dispatch

pub(crate) fn handle<'a>(cx: &'a AsyncApp, method: String, params: Params, caller: Option<Caller>) -> Pending<'a> {
    Box::pin(async move {
        // Check even requests naming a tab directly: they need not go through front().
        require_default_profile(&params)?;
        touch(cx, &params);
        // Resolve once, before any observation can yield to another request or a tab switch.
        let mut params = params;
        if matches!(
            method.as_str(),
            "click"
                | "dblclick"
                | "fill"
                | "type"
                | "press"
                | "mouse"
                | "scroll"
                | "hover"
                | "choose"
                | "check"
                | "uncheck"
                | "upload"
        ) {
            let id = target(cx, &params)?.tab.id;
            params.insert("tab".into(), id.into());
        }
        let caller = caller.as_ref();
        match method.as_str() {
            "status" => Ok(status(cx)),
            "tabs" => tab_list(cx, &params),
            "profiles" => Ok(profile_list(cx)),
            "open" => open(cx, &params).await,
            "select" => select(cx, &params),
            "use" => use_tab(cx, &params),
            "handoff" => handoff(cx, &params).await,
            "close" => close(cx, &params),
            "navigate" => navigate(cx, &params).await,
            "back" => history(cx, &params, false).await,
            "forward" => history(cx, &params, true).await,
            "reload" => reload(cx, &params).await,
            "read" => read(cx, &params).await,
            "form" | "find" => {
                let (target, page) = loaded_target(cx, &params).await?;
                let query = if method == "find" { Some(required(&params, "query")?.to_owned()) } else { None };
                let (text, _) = outline(cx, &params, &target, page).await?;
                let filtered = report::filtered_outline(text, query, method == "form");
                let mut result = summary(cx, &target.tab.id);
                result.insert("snapshot".into(), report::budget(filtered, report::snapshot_budget()).into());
                Ok(result.into())
            }
            "snapshot" => snapshot(cx, &params).await,
            "here" => here(cx, &params).await,
            "click" => reporting(cx, &params, caller, false, click(cx, &params, 1)).await,
            "dblclick" => reporting(cx, &params, caller, false, click(cx, &params, 2)).await,
            "fill" => reporting(cx, &params, caller, true, fill(cx, &params)).await,
            "type" => reporting(cx, &params, caller, true, type_text(cx, &params)).await,
            "press" | "mouse" => reporting(cx, &params, caller, false, input(cx, &params, &method)).await,
            "scroll" => reporting(cx, &params, caller, false, scroll(cx, &params)).await,
            "hover" => reporting(cx, &params, caller, false, hover(cx, &params)).await,
            "choose" => reporting(cx, &params, caller, true, choose(cx, &params)).await,
            "check" => reporting(cx, &params, caller, true, check(cx, &params, true)).await,
            "uncheck" => reporting(cx, &params, caller, true, check(cx, &params, false)).await,
            "screenshot" => screenshot(cx, &params).await,
            "pdf" => pdf(cx, &params).await,
            "viewport" => viewport(cx, &params).await,
            "eval" => evaluate(cx, &params).await,
            "wait" => wait(cx, &params).await,
            "dialog" => dialog(cx, &params).await,
            "spaces" => space_list(cx, &params),
            "space.new" => new_space(cx, &params),
            "space.select" => select_space(cx, &params),
            "space.update" => update_space(cx, &params),
            "pin" => pin(cx, &params),
            "batch" | "ui.run" => batch(cx, &params, caller).await,
            "repl" => repl::repl(cx, &params, caller).await,
            "history" => data::history(cx, &params).await,
            "notes" => data::notes(cx, &params),
            "note" => data::note(cx, &params),
            "downloads" => data::downloads(cx, &params),
            "download" => data::download(cx, &params).await,
            "logins" => data::logins(cx, &params).await,
            "signin" => data::sign_in(cx, &params, caller).await,
            "logins.add" => data::add_login(cx, &params).await,
            "logins.remove" => data::remove_login(cx, &params).await,
            method if method.starts_with("account.") => account(cx, method, &params).await,
            "bookmarks" => browser::bookmarks(cx, &params),
            "split" => browser::split(cx, &params),
            "commandbar" => browser::command_bar(cx, &params),
            "commands" => browser::commands(cx, &params),
            "command" => browser::command(cx, &params),
            "upload" => reporting(cx, &params, caller, false, upload(cx, &params)).await,
            method if method.starts_with("ui.") => ui::ui(cx, method, &params, caller).await,
            method if method.starts_with("settings.") => own::settings(cx, method, &params),
            method if method.starts_with("chat.") => own::chats(cx, method, &params, caller).await,
            method if method.starts_with("scripts.") => customize::scripts(cx, method, &params).await,
            method if method.starts_with("themes.") => customize::themes(cx, method, &params),
            method if method.starts_with("plugins.") => customize::plugins(cx, method, &params).await,
            _ => Err(format!("Unknown command {method}. Run `openarc help`.")),
        }
    })
}

/// Notes that the request's session is active, and closes the tabs of sessions that went quiet, unless the person is
/// looking at one.
fn touch(cx: &AsyncApp, params: &Params) {
    let session = sessions::session_name(params);
    let quiet = cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.touch(session.as_deref(), now()));
    for tab in quiet {
        let focused = cx.update_global::<Agents, _>(|agents, _| agents.service.focus_emulated.remove(&tab));
        cx.update(|cx| {
            let Some(found) = find(&tab, cx) else { return };
            found
                .window
                .update(cx, |view, window, cx| {
                    if found.tab.pinned || view.agent_tab_visible(&tab) {
                        view.agent_mute(&tab, false, cx);
                        if let Some(page) = found.tab.page {
                            cx.spawn(async move |_, cx| restore_page(cx, page, focused).await).detach();
                        }
                    } else {
                        view.agent_close(&tab, window, cx);
                    }
                    cx.notify();
                })
                .ok();
        });
    }
    // An interpreter goes with its session.
    cx.update_global::<Agents, _>(|agents, _| {
        let service = &mut agents.service;
        let gone: Vec<String> =
            service.repls.keys().filter(|name| service.sessions.get(name).is_none()).cloned().collect();
        for name in gone {
            if let Some(repl) = service.repls.remove(&name) {
                repl.stop();
            }
        }
    });
}

async fn batch(cx: &AsyncApp, params: &Params, caller: Option<&Caller>) -> Answer {
    let steps =
        params.get("steps").and_then(Value::as_array).filter(|steps| !steps.is_empty()).ok_or("Missing steps.")?;
    let keep_going = params.get("keepGoing").and_then(Value::as_bool).unwrap_or(false);
    let mut answers = Vec::new();
    let mut failed = false;
    for step in steps {
        let method = step.get("method").and_then(Value::as_str).unwrap_or_default().to_owned();
        let mut step_params = step.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
        for name in ["profile", "session"] {
            if !step_params.contains_key(name)
                && let Some(value) = params.get(name)
            {
                step_params.insert(name.into(), value.clone());
            }
        }
        let mut answer = Map::new();
        answer.insert("method".into(), method.clone().into());
        answer.insert("line".into(), step.get("line").cloned().unwrap_or_else(|| method.clone().into()));
        if step_params.get("showDiff") == Some(&Value::Bool(true)) {
            answer.insert("showDiff".into(), true.into());
        }
        if failed {
            answer.insert("skipped".into(), true.into());
        } else if method == "batch" || method == "ui.run" {
            answer.insert("error".into(), "A batch can't hold another batch.".into());
            failed = !keep_going;
        } else {
            let refused = step.get("refused") == Some(&Value::Bool(true));
            match handle(cx, method, step_params, caller.cloned()).await {
                Err(refusal) if refused => {
                    answer.insert("refused".into(), refusal.into());
                }
                Ok(_) if refused => {
                    answer.insert("error".into(), "OpenArc did it; it was to refuse.".into());
                    failed = !keep_going;
                }
                Ok(result) => {
                    answer.insert("result".into(), result);
                }
                Err(error) => {
                    answer.insert("error".into(), error.into());
                    failed = !keep_going;
                }
            }
        }
        answers.push(Value::Object(answer));
    }
    Ok(answers.into())
}

// MARK: - Windows and tabs

#[derive(Clone)]
struct Target {
    window: WindowHandle<BrowserWindow>,
    index: usize,
    tab: AgentTab,
}

fn text<'a>(params: &'a Params, name: &str) -> Option<&'a str> {
    params.get(name).and_then(Value::as_str).filter(|value| !value.is_empty())
}

fn required<'a>(params: &'a Params, name: &str) -> Result<&'a str, String> {
    text(params, name).ok_or_else(|| format!("Missing {name}."))
}

fn flag(params: &Params, name: &str) -> bool {
    params.get(name).and_then(Value::as_bool).unwrap_or(false)
}

/// The agent service only exposes Default. An unknown profile must never retarget a command to Default.
fn require_default_profile(params: &Params) -> Result<(), String> {
    let Some(profile) = params.get("profile") else { return Ok(()) };
    let wanted = profile.as_str().ok_or("Invalid profile.")?;
    if !wanted.eq_ignore_ascii_case(crate::profiles::WINDOW_PROFILE) {
        return Err(format!("No open window has the profile {}. See `openarc profiles`.", wanted.to_lowercase()));
    }
    Ok(())
}

fn front(params: &Params, cx: &App) -> Result<WindowHandle<BrowserWindow>, String> {
    require_default_profile(params)?;
    windows::agent_windows(cx).into_iter().next().ok_or_else(|| "OpenArc has no window open.".to_owned())
}

fn all_tabs(cx: &App) -> Vec<Target> {
    windows::agent_windows(cx)
        .into_iter()
        .enumerate()
        .flat_map(|(index, window)| {
            let tabs = window.read(cx).map(BrowserWindow::agent_tabs).unwrap_or_default();
            tabs.into_iter().map(move |tab| Target { window, index, tab })
        })
        .collect()
}

/// The tab `id` in any window.
fn find(id: &str, cx: &App) -> Option<Target> {
    all_tabs(cx).into_iter().find(|target| target.tab.id == id)
}

fn session_of(params: &Params) -> Option<String> {
    sessions::session_name(params)
}

/// The tab a request acts on: the one it names, its conversation's own, or the one the person looks at.
fn target(cx: &AsyncApp, params: &Params) -> Result<Target, String> {
    cx.update(|cx| {
        if let Some(id) = text(params, "tab") {
            return find(id, cx).ok_or_else(|| format!("No tab {id}. Run `openarc tabs`."));
        }
        if let Some(session) = session_of(params) {
            let current = cx.global::<Agents>().service.sessions.get(&session).and_then(|state| state.current.clone());
            return current.and_then(|id| find(&id, cx)).ok_or_else(|| {
                "This agent has no tab yet. `openarc open <url>` opens one in the background; `openarc here` takes the \
                 page the person is looking at; `--tab <id>` picks one from `openarc tabs`."
                    .to_owned()
            });
        }
        let window = front(params, cx)?;
        let index = 0;
        let tab = window.read(cx).ok().and_then(|view| view.agent_tabs().into_iter().find(|tab| tab.selected));
        tab.map(|tab| Target { window, index, tab })
            .ok_or_else(|| "No tab is selected. Run `openarc open <url>`.".into())
    })
}

async fn sleep(cx: &AsyncApp, milliseconds: u64) {
    cx.background_executor().timer(Duration::from_millis(milliseconds)).await;
}

/// The tab with its page started, as a pinned tab not shown yet has none.
async fn loaded_target(cx: &AsyncApp, params: &Params) -> Result<(Target, PageId), String> {
    let target = target(cx, params)?;
    if let Some(page) = target.tab.page {
        return Ok((target, page));
    }
    let id = target.tab.id.clone();
    cx.update(|cx| target.window.update(cx, |view, window, cx| view.agent_load(&id, window, cx)).ok());
    for _ in 0..75 {
        if let Some(found) = cx.update(|cx| find(&id, cx))
            && let Some(page) = found.tab.page
        {
            return Ok((found, page));
        }
        sleep(cx, 200).await;
    }
    Err("That tab's page did not start in time.".into())
}

fn summary(cx: &AsyncApp, tab: &str) -> Map<String, Value> {
    let found = cx.update(|cx| find(tab, cx));
    let mut summary = Map::new();
    summary.insert("tab".into(), tab.into());
    summary.insert("title".into(), found.as_ref().map_or("", |found| found.tab.title.as_str()).into());
    summary.insert("url".into(), found.as_ref().map_or("", |found| found.tab.url.as_str()).into());
    summary
}

fn status(cx: &AsyncApp) -> Value {
    cx.update(|cx| {
        let windows = windows::agent_windows(cx);
        let tabs = all_tabs(cx);
        let selected =
            tabs.iter().find(|target| target.index == 0 && target.tab.selected).map(|target| target.tab.id.clone());
        json!({"app": "OpenArc", "windows": windows.len(), "tabs": tabs.len(), "selectedTab": selected})
    })
}

fn tab_list(cx: &AsyncApp, params: &Params) -> Answer {
    let session = session_of(params);
    cx.update(|cx| {
        let agent = session.as_ref().and_then(|session| cx.global::<Agents>().service.sessions.get(session).cloned());
        Ok(all_tabs(cx)
            .into_iter()
            .map(|target| {
                let mut row = json!({
                    "id": target.tab.id,
                    "title": target.tab.title,
                    "url": target.tab.url,
                    "window": target.index,
                    "profile": "Default",
                    "selected": target.tab.selected,
                    "loaded": target.tab.page.is_some(),
                    "pinned": target.tab.pinned,
                });
                if let Some(agent) = &agent {
                    row["yours"] = agent.owned.contains(&target.tab.id).into();
                    row["current"] = (agent.current.as_deref() == Some(target.tab.id.as_str())).into();
                }
                row
            })
            .collect::<Vec<_>>()
            .into())
    })
}

fn profile_list(cx: &AsyncApp) -> Value {
    cx.update(|cx| {
        let windows = windows::agent_windows(cx);
        if windows.is_empty() {
            return json!([]);
        }
        let tabs = windows.first().and_then(|window| window.read(cx).ok()).map_or(0, |view| view.agent_tabs().len());
        json!([{"id": "Default", "name": "Default", "default": true, "windows": windows.len(), "tabs": tabs, "selected": true}])
    })
}

/// An address OpenArc opens for an agent: script addresses would get around scripts being off after a sign-in.
fn web_url(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    let refused = || format!("{text} is not an address OpenArc will open for an agent.");
    let url = match trimmed.split_once(':') {
        Some((scheme, _))
            if !scheme.is_empty()
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                && trimmed.contains("://")
                || trimmed.starts_with("about:") =>
        {
            trimmed.to_owned()
        }
        _ => {
            let resolved =
                openarc_core::web::navigation::resolve_navigation(trimmed.to_owned(), prefs::search_engine())
                    .ok_or_else(refused)?;
            if resolved.kind != openarc_core::web::navigation::CoreNavigationKind::Url {
                return Err(refused());
            }
            resolved.resolved_url
        }
    };
    let scheme = url.split(':').next().unwrap_or_default().to_lowercase();
    if ["http", "https", "file", "openarc"].contains(&scheme.as_str()) { Ok(url) } else { Err(refused()) }
}

async fn open(cx: &AsyncApp, params: &Params) -> Answer {
    let url = web_url(required(params, "url")?)?;
    let session = session_of(params);
    // A background tab leaves the page the person is looking at on screen; an agent's tabs always open there.
    let background = flag(params, "background") || session.is_some();
    let (window, tab) = cx.update(|cx| {
        let window = front(params, cx)?;
        let tab = window
            .update(cx, |view, window, cx| view.agent_open(&url, background, window, cx))
            .map_err(|_| "OpenArc has no window open.".to_owned())?;
        Ok::<_, String>((window, tab))
    })?;
    // The id names no tab when a `tab.opening` hook stopped it (`Session::open_tab_now`).
    if cx.update(|cx| find(&tab, cx)).is_none() {
        return Err("A plugin's tab.opening hook stopped this tab.".into());
    }
    if let Some(session) = &session {
        cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.adopt(&tab, session, true));
        // An agent's page plays no sound over the person's.
        cx.update(|cx| {
            window
                .update(cx, |view, _, cx| {
                    view.agent_mute(&tab, true, cx);
                    cx.notify();
                })
                .ok()
        });
    }
    let lean = flag(params, "lean");
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < 15. {
        if let Some(page) = cx.update(|cx| find(&tab, cx)).and_then(|found| found.tab.page) {
            if lean {
                apply_lean_mode(cx, true, &tab, page).await;
            }
            wait_for_document(cx, &tab, page, 15., None, Some(&url)).await;
            return Ok(opened(cx, window, &tab, page, url, session.as_deref()).into());
        }
        let delay = if start.elapsed().as_millis() < 300 { 10 } else { 40 };
        sleep(cx, delay).await;
    }
    Err("The new tab did not start in time.".into())
}

/// What `open` answers. An address that only downloads has no page to show: its download is named too, and once its tab
/// has closed by itself, the session goes back to the tab it had before.
fn opened(
    cx: &AsyncApp,
    window: WindowHandle<BrowserWindow>,
    tab: &str,
    page: PageId,
    url: String,
    session: Option<&str>,
) -> Map<String, Value> {
    let mut answer = summary(cx, tab);
    if cx.update(|cx| find(tab, cx)).is_none() {
        answer.remove("tab");
        answer.insert("url".into(), url.into());
        if let Some(session) = session {
            cx.update_global::<Agents, _>(|agents, cx| {
                agents.service.sessions.release(tab, session, |tab| find(tab, cx).is_some());
            });
        }
    }
    if let Some(download) = cx.update(|cx| data::download_of(window, page, cx)) {
        answer.insert("download".into(), download);
    }
    answer
}

fn use_tab(cx: &AsyncApp, params: &Params) -> Answer {
    let session = session_of(params).ok_or("use needs an agent session and a tab id.")?;
    required(params, "tab")?;
    let id = target(cx, params)?.tab.id;
    cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.adopt(&id, &session, false));
    Ok(summary(cx, &id).into())
}

async fn handoff(cx: &AsyncApp, params: &Params) -> Answer {
    let target = target(cx, params)?;
    let id = target.tab.id;
    let session = session_of(params).ok_or("handoff needs an agent session.")?;
    if !cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.owns(&session, &id)) {
        return Err("Only the agent that opened this tab can hand it off.".into());
    }
    let focused = cx.update_global::<Agents, _>(|agents, cx| {
        agents.service.sessions.release(&id, &session, |tab| find(tab, cx).is_some());
        agents.service.focus_emulated.remove(&id)
    });
    cx.update(|cx| {
        target
            .window
            .update(cx, |view, _, cx| {
                view.agent_mute(&id, false, cx);
                cx.notify();
            })
            .ok()
    });
    if let Some(page) = target.tab.page {
        restore_page(cx, page, focused).await;
    }
    Ok(summary(cx, &id).into())
}

async fn restore_page(cx: &AsyncApp, page: PageId, focused: bool) {
    if focused {
        devtools(cx, page, "Emulation.setFocusEmulationEnabled", json!({"enabled": false})).await.ok();
    }
    run(cx, page, &report::dialog_take_script(dialog_key(), true)).await.ok();
}

fn select(cx: &AsyncApp, params: &Params) -> Answer {
    let target = target(cx, params)?;
    if let Some(session) = session_of(params) {
        cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.adopt(&target.tab.id, &session, false));
    }
    let id = target.tab.id.clone();
    cx.update(|cx| target.window.update(cx, |view, window, cx| view.agent_select(&id, window, cx)).ok());
    Ok(summary(cx, &id).into())
}

fn close(cx: &AsyncApp, params: &Params) -> Answer {
    let target = target(cx, params)?;
    let id = target.tab.id.clone();
    if let Some(session) = session_of(params) {
        let owned = cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.owns(&session, &id));
        if !owned {
            return Err("That is the person's tab. An agent closes only the tabs it opened.".into());
        }
        cx.update_global::<Agents, _>(|agents, cx| {
            agents.service.sessions.release(&id, &session, |tab| find(tab, cx).is_some());
        });
    }
    cx.update(|cx| target.window.update(cx, |view, window, cx| view.agent_close(&id, window, cx)).ok());
    cx.update_global::<Agents, _>(|agents, cx| {
        let service = &mut agents.service;
        service.refs.remove(&id);
        service.labels.remove(&id);
        service.focus_emulated.remove(&id);
        if find(&id, cx).is_none() {
            service.sealed.remove(&id);
            service.sensitive_fields.remove(&id);
        }
        service.outlines.remove(&id);
        service.cached_interactive.remove(&id);
        service.ax_enabled.remove(&id);
        service.dom_enabled.remove(&id);
        service.lean_tabs.remove(&id);
        service.script_refs.remove(&id);
    });
    Ok(json!({"closed": id}))
}

async fn apply_lean_mode(cx: &AsyncApp, lean: bool, tab: &str, page: PageId) {
    if lean {
        let already = cx.update_global::<Agents, _>(|agents, _| agents.service.lean_tabs.contains(tab));
        if already {
            return;
        }
        devtools(cx, page, "Network.enable", json!({})).await.ok();
        if devtools(cx, page, "Network.setBlockedURLs", json!({"urls": report::lean_blocked_urls()})).await.is_ok() {
            cx.update_global::<Agents, _>(|agents, _| agents.service.lean_tabs.insert(tab.to_owned()));
        }
    } else if cx.update_global::<Agents, _>(|agents, _| agents.service.lean_tabs.remove(tab)) {
        devtools(cx, page, "Network.setBlockedURLs", json!({"urls": []})).await.ok();
    }
}

async fn navigate(cx: &AsyncApp, params: &Params) -> Answer {
    let url = web_url(required(params, "url")?)?;
    let (target, page) = loaded_target(cx, params).await?;
    let id = target.tab.id.clone();
    cx.update_global::<Agents, _>(|agents, _| agents.service.cached_interactive.remove(&id));
    let previous_origin = run(cx, page, "performance.timeOrigin").await.ok().and_then(|value| value.as_f64());
    if let Some(lean) = params.get("lean").and_then(Value::as_bool) {
        apply_lean_mode(cx, lean, &id, page).await;
    }
    cx.update(|cx| target.window.update(cx, |view, _, cx| view.agent_navigate(&id, &url, cx)).ok());
    wait_for_load(cx, &id, page, 15., previous_origin).await;
    Ok(summary(cx, &id).into())
}

async fn history(cx: &AsyncApp, params: &Params, forward: bool) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    cx.update_global::<Agents, _>(|agents, _| agents.service.cached_interactive.remove(&target.tab.id));
    let previous_origin = run(cx, page, "performance.timeOrigin").await.ok().and_then(|value| value.as_f64());
    run(cx, page, if forward { "history.forward()" } else { "history.back()" }).await?;
    wait_for_load(cx, &target.tab.id, page, 15., previous_origin).await;
    Ok(summary(cx, &target.tab.id).into())
}

async fn reload(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    cx.update_global::<Agents, _>(|agents, _| agents.service.cached_interactive.remove(&target.tab.id));
    let previous_origin = run(cx, page, "performance.timeOrigin").await.ok().and_then(|value| value.as_f64());
    devtools(cx, page, "Page.reload", json!({})).await?;
    wait_for_load(cx, &target.tab.id, page, 15., previous_origin).await;
    Ok(summary(cx, &target.tab.id).into())
}

/// Takes the page the person is looking at as the session's tab, and answers with what can be acted on there.
async fn here(cx: &AsyncApp, params: &Params) -> Answer {
    let tab = cx.update(|cx| {
        let window = front(params, cx)?;
        window
            .read(cx)
            .ok()
            .and_then(|view| view.agent_tabs().into_iter().find(|tab| tab.selected))
            .map(|tab| tab.id)
            .ok_or_else(|| "The person has no tab open.".to_owned())
    })?;
    if let Some(session) = session_of(params) {
        cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.adopt(&tab, &session, false));
    }
    let mut snapshot_params = Map::new();
    snapshot_params.insert("tab".into(), tab.into());
    snapshot_params.insert("interactive".into(), true.into());
    snapshot(cx, &snapshot_params).await
}

// MARK: - Spaces

fn space_list(cx: &AsyncApp, params: &Params) -> Answer {
    cx.update(|cx| {
        let window = front(params, cx)?;
        let spaces = window.read(cx).map(BrowserWindow::agent_spaces).unwrap_or_default();
        Ok(spaces
            .into_iter()
            .map(|space| json!({"id": space.id, "title": space.title, "icon": space.icon, "selected": space.selected}))
            .collect::<Vec<_>>()
            .into())
    })
}

/// A Space theme from one color, as #rrggbb.
fn theme_of(params: &Params) -> Option<openarc_core::space_theme::CoreSpaceTheme> {
    let color = core::color(text(params, "color")?.to_owned())?;
    Some(openarc_core::space_theme::preset(
        openarc_core::import::sidebar::CoreThemeColor { red: color.red, green: color.green, blue: color.blue },
        3,
        openarc_core::space_theme::CoreThemeWheel::Analogous,
    ))
}

fn new_space(cx: &AsyncApp, params: &Params) -> Answer {
    let title = text(params, "title").unwrap_or_default().to_owned();
    let theme = theme_of(params);
    cx.update(|cx| {
        let window = front(params, cx)?;
        let id = window
            .update(cx, |view, window, cx| {
                view.agent_new_space(&title, text(params, "icon"), theme.as_ref(), window, cx)
            })
            .ok()
            .flatten()
            .ok_or_else(|| "The Space was not made.".to_owned())?;
        Ok(json!({"id": id}))
    })
}

fn space_id(params: &Params, window: WindowHandle<BrowserWindow>, cx: &App) -> Result<String, String> {
    let wanted = required(params, "space")?;
    window
        .read(cx)
        .map(BrowserWindow::agent_spaces)
        .unwrap_or_default()
        .into_iter()
        .find(|space| space.id == wanted || space.title.to_lowercase() == wanted.to_lowercase())
        .map(|space| space.id)
        .ok_or_else(|| format!("No Space {wanted}. See `openarc spaces`."))
}

fn select_space(cx: &AsyncApp, params: &Params) -> Answer {
    cx.update(|cx| {
        let window = front(params, cx)?;
        let id = space_id(params, window, cx)?;
        window.update(cx, |view, window, cx| view.agent_select_space(&id, window, cx)).ok();
        Ok(json!({"selected": id}))
    })
}

fn update_space(cx: &AsyncApp, params: &Params) -> Answer {
    let theme = theme_of(params);
    cx.update(|cx| {
        let window = front(params, cx)?;
        let id = space_id(params, window, cx)?;
        window
            .update(cx, |view, _, cx| {
                view.agent_update_space(&id, text(params, "title"), text(params, "icon"), theme.as_ref(), cx)
            })
            .ok();
        Ok(json!({"updated": id}))
    })
}

fn pin(cx: &AsyncApp, params: &Params) -> Answer {
    let target = target(cx, params)?;
    let id = target.tab.id.clone();
    let pinned = cx.update(|cx| {
        target.window.update(cx, |view, window, cx| view.agent_toggle_pin(&id, window, cx)).unwrap_or(false)
    });
    Ok(json!({"tab": id, "pinned": pinned}))
}

// MARK: - DevTools

/// Runs a DevTools method on the page and reads its answer.
async fn devtools(cx: &AsyncApp, page: PageId, method: &str, params: Value) -> Result<Map<String, Value>, String> {
    let engine = cx.update(|cx| windows::engine(cx).map(|(engine, _)| engine)).ok_or("OpenArc has no window open.")?;
    let (sender, answers) = async_channel::bounded::<Option<Option<String>>>(2);
    let timeout = sender.clone();
    engine.devtools(
        page,
        method,
        &params.to_string(),
        Box::new(move |answer| {
            sender.try_send(Some(answer)).ok();
        }),
    );
    let timer = cx.background_executor().timer(DEVTOOLS_TIMEOUT);
    cx.background_executor()
        .spawn(async move {
            timer.await;
            timeout.try_send(None).ok();
        })
        .detach();
    match answers.recv().await {
        Ok(Some(Some(text))) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(answer)) => Ok(answer),
            _ => Err(format!("The page did not answer {method}.")),
        },
        Ok(Some(None)) => Err(format!("The page did not answer {method}.")),
        _ => Err(format!(
            "The page did not answer {method} in {} seconds. It may be showing a dialog of its own: `openarc select` \
             shows the tab to the person.",
            DEVTOOLS_TIMEOUT.as_secs()
        )),
    }
}

/// Runs a script in the page and returns its value.
async fn run(cx: &AsyncApp, page: PageId, script: &str) -> Answer {
    let result = devtools(
        cx,
        page,
        "Runtime.evaluate",
        json!({"expression": script, "returnByValue": true, "awaitPromise": true}),
    )
    .await?;
    if let Some(details) = result.get("exceptionDetails") {
        let described = details.pointer("/exception/description").and_then(Value::as_str);
        return Err(described
            .or_else(|| details.get("text").and_then(Value::as_str))
            .unwrap_or("The script failed.")
            .to_owned());
    }
    Ok(result.get("result").and_then(|result| result.get("value")).cloned().unwrap_or(Value::Null))
}

/// The script expression of a node on an engine without DevTools' DOM, and what to say when it finds nothing.
fn script_node(node: &Value) -> Option<(&str, &str)> {
    let expression = node.get(SCRIPT_NODE)?.as_str()?;
    Some((expression, node.get(SCRIPT_MISSING).and_then(Value::as_str).unwrap_or("That element is gone.")))
}

/// Runs `function` with the element as `this` and returns its value.
async fn call(cx: &AsyncApp, page: PageId, function: &str, arguments: Vec<Value>, node: &Value) -> Answer {
    if let Some((expression, missing)) = script_node(node) {
        let answer = run(
            cx,
            page,
            &format!(
                "(() => {{ const e = {expression}; if (!e) return {{found: false}};\nreturn {{found: true, value: \
                 ({function}).apply(e, {})}}; }})()",
                Value::from(arguments)
            ),
        )
        .await?;
        if answer.get("found").and_then(Value::as_bool) != Some(true) {
            return Err(missing.to_owned());
        }
        return Ok(answer.get("value").cloned().unwrap_or(Value::Null));
    }
    let resolved = devtools(cx, page, "DOM.resolveNode", node.clone()).await?;
    let object = resolved
        .get("object")
        .and_then(|object| object.get("objectId"))
        .and_then(Value::as_str)
        .ok_or("That element is gone. Take a fresh snapshot.")?;
    let arguments: Vec<Value> = arguments.into_iter().map(|value| json!({"value": value})).collect();
    let result = devtools(
        cx,
        page,
        "Runtime.callFunctionOn",
        json!({"objectId": object, "functionDeclaration": function, "arguments": arguments, "returnByValue": true}),
    )
    .await?;
    if let Some(details) = result.get("exceptionDetails") {
        return Err(details
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .unwrap_or("The element refused that.")
            .to_owned());
    }
    Ok(result.get("result").and_then(|result| result.get("value")).cloned().unwrap_or(Value::Null))
}

async fn wait_for_load(cx: &AsyncApp, tab: &str, page: PageId, timeout: f64, previous_origin: Option<f64>) {
    wait_for_document(cx, tab, page, timeout, previous_origin, None).await;
}

// A new view's initial about:blank is already complete. Check the URL in the same document as
// readyState, even after a loading notification. A redirect need not match the requested URL.
fn document_ready(items: &[Value], requested: Option<&str>) -> bool {
    items.first().and_then(Value::as_str) == Some("complete")
        && (requested.is_none_or(|url| url.starts_with("about:"))
            || items.get(2).and_then(Value::as_str).is_some_and(|url| !url.is_empty() && url != "about:blank"))
}

async fn wait_for_document(
    cx: &AsyncApp,
    tab: &str,
    page: PageId,
    timeout: f64,
    previous_origin: Option<f64>,
    requested: Option<&str>,
) {
    let script = if requested.is_some() {
        "[document.readyState, performance.timeOrigin, location.href]"
    } else {
        "[document.readyState, performance.timeOrigin]"
    };
    let start = Instant::now();
    let mut saw_loading = false;
    while start.elapsed().as_secs_f64() < timeout {
        let elapsed = start.elapsed().as_secs_f64();
        let Some(target) = cx.update(|cx| find(tab, cx)) else { return };
        let loading = target.tab.loading;
        if loading {
            saw_loading = true;
        }
        // An address that only downloads shows no document.
        if !loading && requested.is_some() && cx.update(|cx| data::download_of(target.window, page, cx)).is_some() {
            return;
        }
        if !loading
            && let Ok(probe) = run(cx, page, script).await
            && let Some(items) = probe.as_array()
            && document_ready(items, requested)
        {
            let origin = items.get(1).and_then(Value::as_f64);
            match previous_origin {
                Some(prev) if origin != Some(prev) || saw_loading || elapsed >= 0.08 => return,
                None => return,
                _ => {}
            }
        }
        let delay = if elapsed < 0.2 {
            10
        } else if elapsed < 1.0 {
            25
        } else {
            80
        };
        sleep(cx, delay).await;
    }
}

/// Reads the document identity and whether any sensitive input matches the DOM in one JS call.
async fn document_probe(cx: &AsyncApp, page: PageId, url: &str) -> (String, Option<bool>) {
    let selector = core::javascript_literal(core::sensitive_selector());
    if let Ok(Value::Array(items)) =
        run(cx, page, &format!("[performance.timeOrigin, !!document.querySelector({selector})]")).await
        && let Some(Value::Number(origin)) = items.first()
    {
        return (origin.to_string(), items.get(1).and_then(Value::as_bool));
    }
    (document_id(cx, page, url).await, None)
}

// MARK: - Reading

/// The document a page shows now: `performance.timeOrigin` is new with every document, the address is not.
async fn document_id(cx: &AsyncApp, page: PageId, url: &str) -> String {
    match run(cx, page, "performance.timeOrigin").await {
        Ok(Value::Number(origin)) => origin.to_string(),
        _ => url.to_owned(),
    }
}

/// Moves a tab's refs to its earlier documents, when it shows a new one.
fn retire(service: &mut Service, tab: &str) {
    let labels: Vec<String> = service.labels.remove(tab).map(|labels| labels.into_keys().collect()).unwrap_or_default();
    service.retired.entry(tab.to_owned()).or_default().extend(labels);
}

async fn tree(cx: &AsyncApp, page: PageId, params: Value) -> Result<std::sync::Arc<CoreAgentTree>, String> {
    // The tree goes to the core as DevTools answered it.
    let answer = devtools(cx, page, "Accessibility.getFullAXTree", params).await?;
    core::agent_tree(Value::Object(answer).to_string())
        .ok_or_else(|| "The page did not answer Accessibility.getFullAXTree.".into())
}

/// The accessibility trees of the page's same-site frames, under their frame elements' nodes.
async fn frame_trees(cx: &AsyncApp, page: PageId, tree: &CoreAgentTree) -> Vec<CoreAgentFrame> {
    let mut frames = Vec::new();
    for element in tree.frame_elements().into_iter().take(MAXIMUM_FRAMES) {
        let Ok(described) = devtools(cx, page, "DOM.describeNode", json!({"backendNodeId": element})).await else {
            continue;
        };
        let Some(frame) = described.get("node").and_then(|node| node.get("frameId")).and_then(Value::as_str) else {
            continue;
        };
        let Ok(mut frame_tree) = self::tree(cx, page, json!({"frameId": frame})).await else { continue };
        // A frame builds its tree a moment after the page turns accessibility on.
        if frame_tree.node_count() < 2 {
            sleep(cx, 250).await;
            if let Ok(again) = self::tree(cx, page, json!({"frameId": frame})).await {
                frame_tree = again;
            }
        }
        if frame_tree.node_count() > 0 {
            frames.push(CoreAgentFrame { element, tree: frame_tree });
        }
    }
    frames
}

async fn backend_id(cx: &AsyncApp, page: PageId, node: &Value) -> Result<i64, String> {
    if let Some(id) = node.get("backendNodeId").and_then(Value::as_i64) {
        return Ok(id);
    }
    let described = devtools(cx, page, "DOM.describeNode", node.clone()).await?;
    described
        .get("node")
        .and_then(|node| node.get("backendNodeId"))
        .and_then(Value::as_i64)
        .ok_or_else(|| "That element is gone. Take a fresh snapshot.".into())
}

/// The whole outline of the page or of the element `params` names, and the last one taken with the same scope and
/// filter on the same page, for a diff.
async fn outline(
    cx: &AsyncApp,
    params: &Params,
    target: &Target,
    page: PageId,
) -> Result<(String, Option<String>), String> {
    let interactive = flag(params, "interactive");
    let tab = target.tab.id.clone();
    let (document, has_sensitive) = document_probe(cx, page, &target.tab.url).await;
    let ax_ok = if cx.update_global::<Agents, _>(|agents, _| agents.service.ax_enabled.contains(&tab)) {
        true
    } else if devtools(cx, page, "Accessibility.enable", json!({})).await.is_ok() {
        cx.update_global::<Agents, _>(|agents, _| agents.service.ax_enabled.insert(tab.clone()));
        true
    } else {
        false
    };
    let (outline, refs) = if ax_ok {
        let found = accessibility_outline(cx, params, target, page, &document, interactive, has_sensitive).await?;
        (found.text, Some(found.refs))
    } else {
        (script_outline(cx, params, target, page, &document, interactive).await?, None)
    };
    let key = format!(
        "{interactive} {} {}",
        text(params, "ref").unwrap_or_default(),
        text(params, "selector").unwrap_or_default()
    );
    let url = target.tab.url.clone();
    let unscoped_interactive = interactive && !params.contains_key("ref") && !params.contains_key("selector");
    let previous = cx.update_global::<Agents, _>(|agents, _| {
        let service = &mut agents.service;
        match refs {
            Some(refs) => {
                service.refs.insert(tab.clone(), (document, refs));
                service.script_refs.remove(&tab);
            }
            None => {
                service.refs.remove(&tab);
                service.script_refs.insert(tab.clone(), document);
            }
        }
        let labels = service.labels.entry(tab.clone()).or_default();
        for label in report::ref_labels(outline.clone()) {
            if let Some(number) = label.reference.get(1..).and_then(|digits| digits.parse::<i64>().ok()) {
                let floor = service.floor.entry(tab.clone()).or_default();
                *floor = (*floor).max(number);
            }
            labels.insert(label.reference.clone(), label);
        }
        if unscoped_interactive {
            service.cached_interactive.insert(tab.clone(), (url.clone(), outline.clone()));
        }
        let outlines = service.outlines.entry(tab.clone()).or_insert_with(|| (url.clone(), HashMap::new()));
        if outlines.0 != url {
            *outlines = (url.clone(), HashMap::new());
        }
        outlines.1.insert(key, outline.clone())
    });
    Ok((outline, previous))
}

/// The outline from DevTools' accessibility tree, as Chromium gives it.
async fn masked_fields(cx: &AsyncApp, page: PageId, tab: &str) -> Option<Vec<i64>> {
    let document = devtools(cx, page, "DOM.getDocument", json!({"depth":0})).await.ok()?;
    let root = document["root"]["nodeId"].as_i64()?;
    let fields = devtools(
        cx,
        page,
        "DOM.querySelectorAll",
        json!({
            "nodeId": root, "selector": core::sensitive_selector()
        }),
    )
    .await
    .ok()?;
    let mut ids = vec![];
    for node in fields["nodeIds"].as_array()? {
        ids.push(backend_id(cx, page, &json!({"nodeId":node})).await.ok()?);
    }
    Some(cx.update_global::<Agents, _>(|agents, _| {
        let known = agents.service.sensitive_fields.entry(tab.to_owned()).or_default();
        known.extend(ids);
        known.iter().copied().collect()
    }))
}

async fn accessibility_outline(
    cx: &AsyncApp,
    params: &Params,
    target: &Target,
    page: PageId,
    document: &str,
    interactive: bool,
    has_sensitive: Option<bool>,
) -> Result<core::CoreAgentOutline, String> {
    let tab = target.tab.id.clone();
    let tree = tree(cx, page, json!({})).await?;
    let known = cx.update_global::<Agents, _>(|agents, _| {
        let service = &mut agents.service;
        match service.refs.get(&tab) {
            Some((known, refs)) if known == document => refs.clone(),
            _ => {
                retire(service, &tab);
                // A placeholder ref on no node carries the numbering on from the tab's earlier documents.
                let floor = service.floor.get(&tab).copied().unwrap_or(0);
                if floor > 0 {
                    vec![CoreAgentRef { node: NUMBERING_NODE, name: format!("e{floor}") }]
                } else {
                    Vec::new()
                }
            }
        }
    });
    let scope = if params.contains_key("ref") || params.contains_key("selector") {
        let node = node(cx, params, target, page, true).await?;
        Some(backend_id(cx, page, &node).await?)
    } else {
        None
    };
    let frames = frame_trees(cx, page, &tree).await;
    let masked = if tree.has_text_field() {
        if has_sensitive == Some(false) {
            Some(cx.update_global::<Agents, _>(|agents, _| {
                agents.service.sensitive_fields.get(&tab).map(|s| s.iter().copied().collect()).unwrap_or_default()
            }))
        } else {
            masked_fields(cx, page, &tab).await
        }
    } else {
        Some(vec![])
    };
    core::outline(tree, frames, interactive, known, scope, masked)
        .ok_or_else(|| "That element is not in the page's accessibility tree.".into())
}

/// The outline from the page's own DOM, for an engine without DevTools' accessibility tree (WebKit, Ladybird), as
/// the Mac app's agent takes it there: the page keeps the elements by ref in `window[store_key()]`, so refs last as
/// long as its document.
async fn script_outline(
    cx: &AsyncApp,
    params: &Params,
    target: &Target,
    page: PageId,
    document: &str,
    interactive: bool,
) -> Result<String, String> {
    let tab = target.tab.id.clone();
    let root = if params.contains_key("ref") || params.contains_key("selector") {
        let node = node(cx, params, target, page, true).await?;
        script_node(&node).map(|(expression, _)| format!("(({expression}) ?? null)"))
    } else {
        None
    };
    let (known, floor) = cx.update_global::<Agents, _>(|agents, _| {
        let service = &agents.service;
        (service.script_refs.get(&tab).cloned(), service.floor.get(&tab).copied().unwrap_or(0))
    });
    if known.as_deref() != Some(document) {
        cx.update_global::<Agents, _>(|agents, _| retire(&mut agents.service, &tab));
        // The page's store numbers refs on from the tab's earlier documents.
        let store = core::javascript_literal(store_key().to_owned());
        run(
            cx,
            page,
            &format!("window[{store}] ??= {{byRef: new Map(), refOf: new WeakMap(), next: {}}}; true", floor + 1),
        )
        .await
        .ok();
    }
    let script = core::page_outline_script(store_key().to_owned(), interactive, root);
    match run(cx, page, &script).await? {
        Value::String(text) => Ok(text),
        _ => Err("That element is not on the page.".into()),
    }
}

async fn snapshot(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let (outline, previous) = outline(cx, params, &target, page).await?;
    // An agent reads a budget of the page, what it can act on first; `full` lifts it.
    let full = flag(params, "full");
    let limit = if full { core::maximum_length() } else { report::snapshot_budget() };
    let mut result = summary(cx, &target.tab.id);
    let diff = previous.as_ref().map_or_else(|| outline.clone(), |prev| core::diff(prev.clone(), outline.clone()));
    if !full
        && !flag(params, "showDiff")
        && let Some(prev) = previous
        && let Some(compact) = report::auto_diff(prev, outline.clone(), limit)
    {
        result.insert("snapshot".into(), compact.into());
        result.insert("autoDiff".into(), true.into());
    } else {
        result.insert("snapshot".into(), report::budget(outline, limit).into());
    }
    result.insert("diff".into(), report::budget(diff, limit).into());
    Ok(result.into())
}

/// A page's text: one element's with a selector, else the page's main content; `urls` reads each address via fast
/// concurrent HTTP fetch + HTML extraction, falling back to lean background tabs for JS-rendered pages.
async fn read(cx: &AsyncApp, params: &Params) -> Answer {
    if let Some(urls) = params.get("urls").and_then(Value::as_array).filter(|urls| !urls.is_empty()) {
        let with_links = flag(params, "links");
        let limit = if flag(params, "full") { core::maximum_length() } else { report::read_budget() };
        let lean = flag(params, "lean");
        let addresses: Vec<String> = urls.iter().filter_map(Value::as_str).map(str::to_owned).collect();
        let mut tasks = Vec::with_capacity(addresses.len());
        for (index, address) in addresses.iter().enumerate() {
            let url = address.clone();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.subsec_nanos());
            let temp = std::env::temp_dir()
                .join(format!("openarc-read-{}-{index}-{nanos:08x}.html", std::process::id()))
                .to_string_lossy()
                .into_owned();
            tasks.push(cx.background_executor().spawn(async move {
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return None;
                }
                let raw = openarc_native::agent::download(&url, "", "", "", &temp);
                let html = std::fs::read_to_string(&temp).ok();
                let _ = std::fs::remove_file(&temp);
                let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
                let status = parsed.get("status").and_then(Value::as_i64).unwrap_or(0);
                if !(200..300).contains(&status) || parsed.get("error").is_some() {
                    return None;
                }
                let content_type = parsed.get("contentType").and_then(Value::as_str).unwrap_or_default().to_lowercase();
                if !content_type.is_empty() && !content_type.contains("html") && !content_type.contains("xml") {
                    return None;
                }
                let html = html?;
                let final_url = parsed.get("url").and_then(Value::as_str).filter(|u| !u.is_empty()).unwrap_or(&url);
                let extracted = html_read::extract_html(html, final_url.to_owned(), with_links, limit);
                if extracted.needs_browser {
                    return None;
                }
                Some(format!("## {} — {final_url}\n{}", extracted.title, extracted.text))
            }));
        }
        let mut sections: Vec<Option<String>> = Vec::with_capacity(addresses.len());
        for task in tasks {
            sections.push(task.await);
        }
        for (index, address) in addresses.iter().enumerate() {
            if sections[index].is_some() {
                continue;
            }
            let mut opened = params.clone();
            opened.insert("url".into(), address.as_str().into());
            opened.insert("background".into(), true.into());
            if lean {
                opened.insert("lean".into(), true.into());
            }
            opened.remove("session");
            opened.remove("urls");
            let page = open(cx, &opened).await?;
            let Some(id) = page.get("tab").and_then(Value::as_str).map(str::to_owned) else { continue };
            let mut reading = params.clone();
            reading.remove("urls");
            reading.remove("session");
            reading.insert("tab".into(), id.clone().into());
            let result = Box::pin(read(cx, &reading)).await;
            cx.update(|cx| {
                if let Some(found) = find(&id, cx) {
                    found.window.update(cx, |view, window, cx| view.agent_close(&id, window, cx)).ok();
                }
            });
            let result = result?;
            let field = |name: &str| result.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
            let url = if field("url").is_empty() { address.clone() } else { field("url") };
            sections[index] = Some(format!("## {} — {url}\n{}", field("title"), field("text")));
        }
        let joined = sections.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        return Ok(json!({"text": joined}));
    }
    let (target, page) = loaded_target(cx, params).await?;
    let limit = if flag(params, "full") { core::maximum_length() } else { report::read_budget() };
    let text = match text(params, "selector") {
        Some(selector) => {
            let literal = core::javascript_literal(selector.to_owned());
            run(cx, page, &format!("(document.querySelector({literal})||{{}}).innerText||''")).await?
        }
        None => run(cx, page, &report::read_script(flag(params, "links"), limit)).await?,
    };
    let text: String = text.as_str().unwrap_or_default().chars().take(limit as usize).collect();
    let mut result = summary(cx, &target.tab.id);
    result.insert("text".into(), text.into());
    Ok(result.into())
}

// MARK: - Acting

/// A DOM node from a snapshot ref or a CSS selector, in DevTools' terms. A ref names the element the agent saw: one
/// from an earlier document, gone from the page or turned into another control is refused with what happened.
/// `reading` lets a read find the same control again when the page redrew it.
fn node<'a>(
    cx: &'a AsyncApp,
    params: &'a Params,
    target: &'a Target,
    page: PageId,
    reading: bool,
) -> Pin<Box<dyn Future<Output = Answer> + 'a>> {
    Box::pin(async move {
        if let Some(reference) = text(params, "ref") {
            return ref_node(cx, reference, target, page, reading).await;
        }
        let selector = required(params, "selector")?;
        let dom_ok = if cx.update_global::<Agents, _>(|agents, _| agents.service.dom_enabled.contains(&target.tab.id)) {
            true
        } else if devtools(cx, page, "DOM.enable", json!({})).await.is_ok() {
            cx.update_global::<Agents, _>(|agents, _| agents.service.dom_enabled.insert(target.tab.id.clone()));
            true
        } else {
            false
        };
        if !dom_ok {
            let literal = core::javascript_literal(selector.to_owned());
            return Ok(json!({
                SCRIPT_NODE: format!("document.querySelector({literal})"),
                SCRIPT_MISSING: format!("Nothing matches {selector}."),
            }));
        }
        let document = devtools(cx, page, "DOM.getDocument", json!({"depth": 0})).await?;
        let root = document
            .get("root")
            .and_then(|root| root.get("nodeId"))
            .and_then(Value::as_i64)
            .ok_or("The page has no document yet.")?;
        let found = devtools(cx, page, "DOM.querySelector", json!({"nodeId": root, "selector": selector}))
            .await
            .map_err(|_| format!("Nothing matches {selector}."))?;
        match found.get("nodeId").and_then(Value::as_i64) {
            Some(id) if id != 0 => Ok(json!({"nodeId": id})),
            _ => Err(format!("Nothing matches {selector}.")),
        }
    })
}

async fn ref_node(cx: &AsyncApp, reference: &str, target: &Target, page: PageId, reading: bool) -> Answer {
    let name = reference.strip_prefix('@').unwrap_or(reference).to_owned();
    let tab = target.tab.id.clone();
    let (known, label, earlier) = cx.update_global::<Agents, _>(|agents, _| {
        let service = &agents.service;
        (
            service.refs.get(&tab).cloned(),
            service.labels.get(&tab).and_then(|labels| labels.get(&name)).cloned(),
            service.retired.get(&tab).is_some_and(|retired| retired.contains(&name)),
        )
    });
    let seen = label.as_ref().map_or(String::new(), |label| {
        format!(
            " (it was {}{})",
            label.role,
            if label.name.is_empty() { String::new() } else { format!(" \"{}\"", label.name) }
        )
    });
    let earlier_error = format!(
        "{reference} is from an earlier page: the tab loaded a new document since that snapshot. Take a fresh snapshot \
         (`snapshot -i`)."
    );
    let gone = format!("{reference} is gone from the page{seen}. Take a fresh snapshot (`snapshot -i`).");
    let unknown = format!("No {reference} on this page. Take a snapshot first (`snapshot -i`).");
    let Some((document, refs)) = known else {
        if earlier {
            return Err(earlier_error);
        }
        // The page keeps the element itself, so it can't become another one; it can only leave the page.
        let script_document = cx.update_global::<Agents, _>(|agents, _| agents.service.script_refs.get(&tab).cloned());
        let Some(script_document) = script_document else { return Err(unknown) };
        if document_id(cx, page, &target.tab.url).await != script_document {
            return Err(earlier_error);
        }
        let store = core::javascript_literal(store_key().to_owned());
        let literal = core::javascript_literal(name.clone());
        return Ok(json!({
            SCRIPT_NODE: format!("((e) => e && e.isConnected ? e : null)(window[{store}]?.byRef.get({literal}))"),
            // A ref no snapshot showed is unknown rather than gone.
            SCRIPT_MISSING: if label.is_none() { unknown } else { gone },
        }));
    };
    let Some(backend) =
        refs.iter().find(|known| known.name == name && known.node != NUMBERING_NODE).map(|known| known.node)
    else {
        return Err(if earlier {
            earlier_error
        } else {
            format!("No {reference} on this page. Take a snapshot first (`snapshot -i`).")
        });
    };
    if document_id(cx, page, &target.tab.url).await != document {
        return Err(earlier_error);
    }
    if !cx.update_global::<Agents, _>(|agents, _| agents.service.dom_enabled.contains(&tab)) {
        devtools(cx, page, "DOM.enable", json!({})).await?;
        cx.update_global::<Agents, _>(|agents, _| agents.service.dom_enabled.insert(tab.clone()));
    }
    let node = json!({"backendNodeId": backend});
    let heal = async |label: &CoreAgentRefLabel| -> Option<Value> {
        let mut fresh = Map::new();
        fresh.insert("interactive".into(), true.into());
        let (outline, _) = outline(cx, &fresh, target, page).await.ok()?;
        let matches: Vec<CoreAgentRefLabel> = report::ref_labels(outline)
            .into_iter()
            .filter(|found| found.role == label.role && found.name == label.name)
            .collect();
        let [found] = matches.as_slice() else { return None };
        if found.reference == label.reference {
            return None;
        }
        Box::pin(ref_node(cx, &format!("@{}", found.reference), target, page, false)).await.ok()
    };
    // One call tells both: a node out of the page has no accessibility node, and one that has shows its role and
    // name now.
    let answer = devtools(
        cx,
        page,
        "Accessibility.getPartialAXTree",
        json!({"backendNodeId": backend, "fetchRelatives": false}),
    )
    .await;
    let current = match &answer {
        Ok(answer) => answer.get("nodes").and_then(Value::as_array).and_then(|nodes| nodes.first()).cloned(),
        Err(_) => {
            if reading
                && let Some(label) = &label
                && let Some(healed) = heal(label).await
            {
                return Ok(healed);
            }
            return Err(gone);
        }
    };
    if current.as_ref().and_then(|node| node.get("ignored")).and_then(Value::as_bool) == Some(true) {
        if reading
            && let Some(label) = &label
            && let Some(healed) = heal(label).await
        {
            return Ok(healed);
        }
        return Err(gone);
    }
    if let (Some(current), Some(label)) = (current, &label) {
        let value = |name: &str| {
            current.pointer(&format!("/{name}/value")).and_then(Value::as_str).unwrap_or_default().to_owned()
        };
        let (role, now) = (value("role"), value("name"));
        if report::ref_drifted(label.role.clone(), label.name.clone(), role.clone(), now.clone()) {
            if reading && let Some(healed) = heal(label).await {
                return Ok(healed);
            }
            let quoted = |text: &str| if text.is_empty() { String::new() } else { format!(" \"{text}\"") };
            return Err(format!(
                "{reference} is now {role}{}, not the {}{} of your snapshot, so nothing was done. Take a fresh \
                 snapshot (`snapshot -i`).",
                quoted(&now),
                label.role,
                quoted(&label.name)
            ));
        }
    }
    Ok(node)
}

async fn center(cx: &AsyncApp, page: PageId, node: &Value) -> Result<(f64, f64), String> {
    if let Some((expression, missing)) = script_node(node) {
        let value = run(
            cx,
            page,
            &format!(
                "(() => {{ const e = {expression}; if (!e) return null;\ntry {{ e.scrollIntoView({{block: 'center', \
                 inline: 'center', behavior: 'instant'}}); }} catch (_) {{ e.scrollIntoView(); }}\nconst r = \
                 e.getClientRects()[0]; return r ? [r.left + r.width / 2, r.top + r.height / 2] : []; }})()"
            ),
        )
        .await?;
        let Value::Array(point) = value else { return Err(missing.to_owned()) };
        return match point.as_slice() {
            [x, y] => Ok((x.as_f64().unwrap_or(0.), y.as_f64().unwrap_or(0.))),
            _ => Err("That element has no place on screen.".into()),
        };
    }
    devtools(cx, page, "DOM.scrollIntoViewIfNeeded", node.clone()).await.ok();
    let quads = devtools(cx, page, "DOM.getContentQuads", node.clone()).await?;
    let quad: Vec<f64> = quads
        .get("quads")
        .and_then(Value::as_array)
        .and_then(|quads| quads.first())
        .and_then(Value::as_array)
        .map(|quad| quad.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    if quad.len() != 8 {
        return Err("That element has no place on screen.".into());
    }
    Ok(((quad[0] + quad[2] + quad[4] + quad[6]) / 4., (quad[1] + quad[3] + quad[5] + quad[7]) / 4.))
}

/// Waits a moment for a disabled control to turn on, as a form often enables its button after the last field.
async fn wait_until_enabled(cx: &AsyncApp, page: PageId, node: &Value, count: i64) -> Result<(), String> {
    let start = Instant::now();
    loop {
        let args = vec![(-1).into(), (-1).into(), quiet_key().into(), count.into()];
        let check = call(cx, page, &report::click_check_function(), args, node).await?;
        if check.get("disabled").and_then(Value::as_bool) != Some(true) {
            return Ok(());
        }
        if start.elapsed().as_secs_f64() >= ENABLED_LIMIT {
            return Err("That control is disabled. Fill what the form still needs first.".into());
        }
        sleep(cx, 35).await;
    }
}

/// Where a click lands: the element's centre, once it is enabled and nothing covers that point; a covered element is
/// scrolled to the middle once first.
async fn click_point(
    cx: &AsyncApp,
    params: &Params,
    target: &Target,
    page: PageId,
    node: &Value,
    count: i64,
) -> Result<(f64, f64), String> {
    let mut point = center(cx, page, node).await?;
    let start = Instant::now();
    let mut scrolled = false;
    loop {
        let args = vec![point.0.into(), point.1.into(), quiet_key().into(), count.into()];
        let check = call(cx, page, &report::click_check_function(), args, node).await?;
        if check.get("disabled").and_then(Value::as_bool) == Some(true) {
            if start.elapsed().as_secs_f64() >= ENABLED_LIMIT {
                return Err("That control is disabled. Fill what the form still needs first.".into());
            }
            sleep(cx, 35).await;
            continue;
        }
        let Some(covered) = check.get("covered").and_then(Value::as_str) else { return Ok(point) };
        if scrolled {
            let name = text(params, "ref").or_else(|| text(params, "selector")).unwrap_or("That element");
            let mut buttons = String::new();
            if let Some(names) = check.get("buttons").and_then(Value::as_array)
                && !names.is_empty()
                && let Some(text) = controls(cx, target, page).await
            {
                buttons =
                    report::cover_buttons(text, names.iter().filter_map(Value::as_str).map(str::to_owned).collect());
            }
            return Err(format!(
                "{name} is covered by {covered}. Close or answer that first (`snapshot -i` lists its controls), or \
                 scroll the page.{buttons}"
            ));
        }
        scrolled = true;
        call(
            cx,
            page,
            "function() { this.scrollIntoView({block: 'center', inline: 'center', behavior: 'instant'}); }",
            Vec::new(),
            node,
        )
        .await?;
        point = center(cx, page, node).await?;
    }
}

async fn click(cx: &AsyncApp, params: &Params, count: i64) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let node = node(cx, params, &target, page, false).await?;
    click_node(cx, &node, params, &target, page, count).await
}

async fn click_node(cx: &AsyncApp, node: &Value, params: &Params, target: &Target, page: PageId, count: i64) -> Answer {
    // A Chrome page behind the shown one draws nothing, so the engine can't aim a pointer press at it: the element
    // gets the same events from a script instead. A WebKit or Ladybird page's view takes the press where it is.
    let chrome =
        crate::engine::engines().is_none_or(|engines| engines.kind_of(page) == crate::engine::EngineKind::Chrome);
    let hidden = chrome && run(cx, page, "document.visibilityState").await?.as_str() == Some("hidden");
    if hidden {
        wait_until_enabled(cx, page, node, count).await?;
        call(cx, page, &core::click_script(), vec![count.into()], node).await?;
        return Ok(summary(cx, &target.tab.id).into());
    }
    let (x, y) = click_point(cx, params, target, page, node, count).await?;
    let mut events = vec![("mouseMoved", 0, 0)];
    for click in 1..=count {
        events.push(("mousePressed", 1, click));
        events.push(("mouseReleased", 0, click));
    }
    for (index, (kind, buttons, click_count)) in events.into_iter().enumerate() {
        let mut event = json!({"type": kind, "x": x, "y": y, "buttons": buttons});
        if kind != "mouseMoved" {
            event["button"] = "left".into();
            event["clickCount"] = click_count.into();
        }
        let sent = devtools(cx, page, "Input.dispatchMouseEvent", event).await;
        // An engine that takes no input of DevTools' gets the same events from a script.
        if sent.is_err() && index == 0 {
            call(cx, page, &core::click_script(), vec![count.into()], node).await?;
            break;
        }
        sent?;
    }
    Ok(summary(cx, &target.tab.id).into())
}

async fn fill(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let node = node(cx, params, &target, page, false).await?;
    let value = text(params, "text").unwrap_or_default();
    let filled = call(cx, page, &core::clear_field_function(), vec![json!(value)], &node).await?;
    if filled != true && !value.is_empty() {
        devtools(cx, page, "Input.insertText", json!({"text": value})).await?;
    }
    Ok(summary(cx, &target.tab.id).into())
}

async fn type_text(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    devtools(cx, page, "Input.insertText", json!({"text": required(params, "text")?})).await?;
    Ok(summary(cx, &target.tab.id).into())
}

async fn input(cx: &AsyncApp, params: &Params, method: &str) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let events = core::input::events(method, &Value::Object(params.clone()))
        .ok_or_else(|| format!("Invalid {method} input. See openarc help."))?;
    let command = if method == "press" { "Input.dispatchKeyEvent" } else { "Input.dispatchMouseEvent" };
    for (index, event) in events.iter().enumerate() {
        if let Err(error) = devtools(cx, page, command, event.clone()).await {
            if index > 1 && index < events.len() - 1 {
                devtools(cx, page, command, events[events.len() - 1].clone()).await.ok();
            }
            return Err(error);
        }
    }
    Ok(summary(cx, &target.tab.id).into())
}

async fn scroll(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let delta = |name: &str, fallback: f64| params.get(name).and_then(Value::as_f64).unwrap_or(fallback);
    devtools(
        cx,
        page,
        "Input.dispatchMouseEvent",
        json!({"type": "mouseWheel", "x": 200, "y": 200, "deltaX": delta("dx", 0.), "deltaY": delta("dy", 600.)}),
    )
    .await?;
    Ok(summary(cx, &target.tab.id).into())
}

async fn hover(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let node = node(cx, params, &target, page, false).await?;
    let (x, y) = center(cx, page, &node).await?;
    devtools(cx, page, "Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "buttons": 0})).await?;
    Ok(summary(cx, &target.tab.id).into())
}

/// Picks options of a list box by value or by their text.
async fn choose(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let values: Vec<Value> = match params.get("values").and_then(Value::as_array) {
        Some(values) => values.clone(),
        None => text(params, "value").map(|value| vec![value.into()]).unwrap_or_default(),
    };
    if values.is_empty() {
        return Err("Missing value.".into());
    }
    let node = node(cx, params, &target, page, false).await?;
    let chosen = call(
        cx,
        page,
        "function(wanted) {
  if (!(this instanceof HTMLSelectElement)) throw new Error('That element is not a list box.');
  const options = [...this.options];
  const picked = wanted.map(w => options.find(o => o.value === w)
    || options.find(o => o.label.trim() === w) || options.find(o => o.label.trim().includes(w)));
  const missing = wanted.filter((w, i) => !picked[i]);
  if (missing.length) throw new Error('No option ' + missing.join(', ') + '. Options: '
    + options.map(o => o.label.trim()).join(', '));
  if (!this.multiple && picked.length > 1) throw new Error('This list box takes one option.');
  for (const o of options) o.selected = picked.includes(o);
  this.dispatchEvent(new Event('input', {bubbles: true}));
  this.dispatchEvent(new Event('change', {bubbles: true}));
  return picked.map(o => o.value);
}",
        vec![values.into()],
        &node,
    )
    .await?;
    let mut result = summary(cx, &target.tab.id);
    result.insert("selected".into(), if chosen.is_null() { json!([]) } else { chosen });
    Ok(result.into())
}

/// Puts files into a file field, as if the person picked them. The target may be the field, or a button, label or
/// drop zone standing for it: a field inside it or named by its label, else the one the page opens when it is
/// clicked, caught before the file picker shows. The engine's DevTools give the field the files.
async fn upload(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let files: Vec<String> = params
        .get("files")
        .and_then(Value::as_array)
        .map(|files| files.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if files.is_empty() {
        return Err("Missing files.".into());
    }
    if let Some(file) = files.iter().find(|file| !(file.starts_with('/') && std::path::Path::new(file).exists())) {
        return Err(format!("No file at {file}. Give full paths."));
    }
    let node = node(cx, params, &target, page, false).await?;
    let key = format!("{}Upload", store_key());
    let literal = openarc_core::agent::javascript_literal(key.clone());
    let found =
        call(cx, page, &openarc_core::agent::report::file_field_function(key.clone()), Vec::new(), &node).await?;
    if found.as_bool() != Some(true) {
        run(cx, page, &openarc_core::agent::report::file_chooser_watch_script(key.clone())).await?;
        let clicked = click(cx, params, 1).await;
        let mut caught = false;
        if clicked.is_ok() {
            for _ in 0..20 {
                caught = run(cx, page, &format!("!!window[{literal}]?.input")).await?.as_bool() == Some(true);
                if caught {
                    break;
                }
                sleep(cx, 50).await;
            }
        }
        run(cx, page, &format!("window[{literal}]?.restore?.()")).await.ok();
        clicked?;
        if !caught {
            return Err("That element is no file field and opened none when clicked. Point upload at the field or \
                        the button that picks files (`snapshot -i`)."
                .into());
        }
    }
    if devtools(cx, page, "DOM.enable", json!({})).await.is_err() {
        // Without DevTools' DOM the page gets the files' bytes.
        let mut payload = Vec::new();
        let mut total = 0;
        for file in &files {
            let data = std::fs::read(file).map_err(|error| format!("{file}: {error}"))?;
            total += data.len();
            if total > SCRIPT_UPLOAD_LIMIT {
                return Err("This engine takes up to 50 MB of files at once.".into());
            }
            let path = std::path::Path::new(file);
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
            payload.push(json!({
                "name": name,
                "type": media_type(extension.as_deref().unwrap_or_default()),
                "data": openarc_core::base64::encode(&data),
            }));
        }
        let script = report::file_fill_script(key.clone(), Value::from(payload).to_string());
        if run(cx, page, &script).await?.as_bool() != Some(true) {
            return Err("The file field is gone from the page.".into());
        }
        let mut result = summary(cx, &target.tab.id);
        result.insert("files".into(), files.into());
        return Ok(result.into());
    }
    let field =
        devtools(cx, page, "Runtime.evaluate", json!({"expression": format!("window[{literal}].input")})).await?;
    let object = field
        .get("result")
        .and_then(|result| result.get("objectId"))
        .and_then(Value::as_str)
        .ok_or("The file field is gone from the page.")?;
    let described = devtools(cx, page, "DOM.describeNode", json!({"objectId": object})).await?;
    let backend = described
        .get("node")
        .and_then(|node| node.get("backendNodeId"))
        .and_then(Value::as_i64)
        .ok_or("The file field is gone from the page.")?;
    devtools(cx, page, "DOM.setFileInputFiles", json!({"files": files, "backendNodeId": backend})).await?;
    let mut result = summary(cx, &target.tab.id);
    result.insert("files".into(), files.into());
    Ok(result.into())
}

/// A file's media type by its extension, for a page that takes the file's bytes from a script.
fn media_type(extension: &str) -> &'static str {
    match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// Clicks a check box, radio button or switch when it isn't already in the wanted state.
async fn check(cx: &AsyncApp, params: &Params, wanted: bool) -> Answer {
    const STATE: &str = "function() {
  if ('checked' in this && (this.type === 'checkbox' || this.type === 'radio')) return this.checked;
  const aria = this.getAttribute('aria-checked') ?? this.getAttribute('aria-pressed');
  if (aria !== null) return aria === 'true';
  throw new Error('That element is not a check box, radio button or switch.');
}";
    let (target, page) = loaded_target(cx, params).await?;
    let node = node(cx, params, &target, page, false).await?;
    if call(cx, page, STATE, Vec::new(), &node).await?.as_bool() != Some(wanted) {
        click_node(cx, &node, params, &target, page, 1).await?;
        if call(cx, page, STATE, Vec::new(), &node).await?.as_bool() != Some(wanted) {
            return Err(format!("The page kept it {}.", if wanted { "unchecked" } else { "checked" }));
        }
    }
    let mut result = summary(cx, &target.tab.id);
    result.insert("checked".into(), wanted.into());
    Ok(result.into())
}

async fn evaluate(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let sealed = cx.update_global::<Agents, _>(|agents, _| agents.service.sealed.get(&target.tab.id).cloned());
    if let Some(sealed) = sealed {
        let origin = run(cx, page, "performance.timeOrigin").await.ok();
        if !matches!(origin, Some(Value::Number(n)) if !sealed.contains(&n.to_string())) {
            return Err(
                "Scripts are off on this page after a sign-in filled its password. Load another page first.".into()
            );
        }
    }
    let value = run(cx, page, required(params, "script")?).await?;
    Ok(json!({"value": value}))
}

async fn wait(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let timeout = params.get("timeout").and_then(Value::as_f64).unwrap_or(15.);
    if let Some(ms) = params.get("ms").and_then(Value::as_f64) {
        sleep(cx, ms.clamp(0., 60_000.) as u64).await;
        return Ok(json!({"waited": ms}));
    }
    let selector = text(params, "selector").map(str::to_owned);
    let wanted_text = text(params, "text").map(str::to_owned);
    if selector.is_none() && wanted_text.is_none() {
        wait_for_load(cx, &target.tab.id, page, timeout, None).await;
        return Ok(summary(cx, &target.tab.id).into());
    }
    let start = Instant::now();
    loop {
        let remaining = timeout - start.elapsed().as_secs_f64();
        if remaining <= 0. {
            return Err(format!("Nothing matched in {} seconds.", timeout as i64));
        }
        let remaining_ms = (remaining * 1000.).clamp(50., 60_000.) as u32;
        let script = report::wait_script(selector.clone(), wanted_text.clone(), remaining_ms);
        match run(cx, page, &script).await {
            Ok(Value::Bool(true)) => return Ok(summary(cx, &target.tab.id).into()),
            Ok(_) => return Err(format!("Nothing matched in {} seconds.", timeout as i64)),
            Err(_) => {
                wait_for_load(cx, &target.tab.id, page, remaining.max(1.), None).await;
            }
        }
    }
}

/// Arms the answer to the page's next `confirm` or `prompt`, which the agent's next action meets.
async fn dialog(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let accept = flag(params, "accept");
    run(cx, page, &report::dialog_shim_script(dialog_key())).await?;
    let script = report::dialog_arm_script(dialog_key(), accept, text(params, "text").map(str::to_owned));
    if run(cx, page, &script).await?.as_bool() != Some(true) {
        return Err("This page can't take an answer for its dialogs.".into());
    }
    let mut result = summary(cx, &target.tab.id);
    result.insert("armed".into(), if accept { "accept" } else { "dismiss" }.into());
    Ok(result.into())
}

/// Where a file the page gave goes: the path asked for, or a new one in the temporary folder.
fn output_path(params: &Params, extension: &str) -> String {
    text(params, "path").map(str::to_owned).unwrap_or_else(|| {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.subsec_nanos());
        std::env::temp_dir()
            .join(format!("openarc-{:08x}.{extension}", nanos ^ std::process::id()))
            .to_string_lossy()
            .into_owned()
    })
}

async fn clip(cx: &AsyncApp, page: PageId, node: &Value) -> Answer {
    if let Some((expression, missing)) = script_node(node) {
        let value = run(
            cx,
            page,
            &format!(
                "(() => {{ const e = {expression}; if (!e) return null; e.scrollIntoView({{block: 'nearest'}});\nconst \
                 r = e.getBoundingClientRect(); return [r.left + scrollX, r.top + scrollY, r.width, r.height]; }})()"
            ),
        )
        .await?;
        let Value::Array(rect) = value else { return Err(missing.to_owned()) };
        let rect: Vec<f64> = rect.iter().filter_map(Value::as_f64).collect();
        let [x, y, width, height] = rect.as_slice() else { return Err("That element has no place on screen.".into()) };
        if *width < 1. || *height < 1. {
            return Err("That element has no size.".into());
        }
        return Ok(json!({"x": x, "y": y, "width": width, "height": height, "scale": 1}));
    }
    devtools(cx, page, "DOM.scrollIntoViewIfNeeded", node.clone()).await.ok();
    let quads = devtools(cx, page, "DOM.getContentQuads", node.clone()).await?;
    let quad: Vec<f64> = quads
        .get("quads")
        .and_then(Value::as_array)
        .and_then(|quads| quads.first())
        .and_then(Value::as_array)
        .map(|quad| quad.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    if quad.len() != 8 {
        return Err("That element has no place on screen.".into());
    }
    let xs = [quad[0], quad[2], quad[4], quad[6]];
    let ys = [quad[1], quad[3], quad[5], quad[7]];
    let (min_x, max_x) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
    let (min_y, max_y) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
    let metrics = devtools(cx, page, "Page.getLayoutMetrics", json!({})).await?;
    let viewport = metrics.get("cssVisualViewport");
    let page_x = viewport.and_then(|viewport| viewport.get("pageX")).and_then(Value::as_f64).unwrap_or(0.);
    let page_y = viewport.and_then(|viewport| viewport.get("pageY")).and_then(Value::as_f64).unwrap_or(0.);
    if max_x - min_x < 1. || max_y - min_y < 1. {
        return Err("That element has no size.".into());
    }
    Ok(json!({"x": min_x + page_x, "y": min_y + page_y, "width": max_x - min_x, "height": max_y - min_y, "scale": 1}))
}

/// Takes an interactive snapshot and draws each ref's box and name over the page; the refs drawn.
async fn show_ref_labels(cx: &AsyncApp, target: &Target, page: PageId) -> Result<Vec<String>, String> {
    let mut params = Map::new();
    params.insert("tab".into(), target.tab.id.clone().into());
    params.insert("interactive".into(), true.into());
    snapshot(cx, &params).await?;
    let scripted = cx.update_global::<Agents, _>(|agents, _| agents.service.script_refs.contains_key(&target.tab.id));
    if scripted {
        // The page keeps its refs: it measures them itself.
        let store = core::javascript_literal(store_key().to_owned());
        let boxes = run(
            cx,
            page,
            &format!(
                "[...(window[{store}]?.byRef ?? new Map()).entries()].filter(([, e]) => e.isConnected)\n.map(([ref, e]) => \
                 {{ const r = e.getBoundingClientRect(); return {{ref, x: r.left, y: r.top, width: r.width, height: \
                 r.height}}; }})\n.filter((b) => b.width > 0 && b.height > 0 && b.y < innerHeight && b.y + b.height > \
                 0).slice(0, {MAXIMUM_LABELS})"
            ),
        )
        .await?;
        let boxes = boxes.as_array().cloned().unwrap_or_default();
        run(cx, page, &core::show_labels_script(Value::from(boxes.clone()).to_string())).await?;
        return Ok(boxes
            .iter()
            .filter_map(|item| item.get("ref").and_then(Value::as_str).map(str::to_owned))
            .collect());
    }
    let mut refs = cx
        .update_global::<Agents, _>(|agents, _| agents.service.refs.get(&target.tab.id).map(|(_, refs)| refs.clone()))
        .unwrap_or_default();
    refs.sort_by_key(|known| known.name.get(1..).and_then(|digits| digits.parse::<i64>().ok()).unwrap_or(0));
    let mut boxes = Vec::new();
    for known in refs {
        if known.node == NUMBERING_NODE || boxes.len() >= MAXIMUM_LABELS {
            continue;
        }
        let Ok(quads) = devtools(cx, page, "DOM.getContentQuads", json!({"backendNodeId": known.node})).await else {
            continue;
        };
        let quad: Vec<f64> = quads
            .get("quads")
            .and_then(Value::as_array)
            .and_then(|quads| quads.first())
            .and_then(Value::as_array)
            .map(|quad| quad.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        if quad.len() != 8 {
            continue;
        }
        let xs = [quad[0], quad[2], quad[4], quad[6]];
        let ys = [quad[1], quad[3], quad[5], quad[7]];
        let (min_x, max_x) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
        let (min_y, max_y) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
        boxes.push(json!({"ref": known.name, "x": min_x, "y": min_y, "width": max_x - min_x, "height": max_y - min_y}));
    }
    run(cx, page, &core::show_labels_script(Value::from(boxes.clone()).to_string())).await?;
    Ok(boxes.iter().filter_map(|item| item.get("ref").and_then(Value::as_str).map(str::to_owned)).collect())
}

fn screenshot_format(params: &Params) -> &'static str {
    if let Some(explicit) = text(params, "format") {
        match explicit.to_ascii_lowercase().as_str() {
            "png" => return "png",
            "jpg" | "jpeg" => return "jpeg",
            "webp" => return "webp",
            _ => {}
        }
    }
    if let Some(path) = text(params, "path")
        && let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str())
    {
        match ext.to_ascii_lowercase().as_str() {
            "png" => return "png",
            "jpg" | "jpeg" => return "jpeg",
            "webp" => return "webp",
            _ => {}
        }
    }
    "webp"
}

/// How long a picture may take before the page is made to draw again.
const FRAME_WAIT: Duration = Duration::from_millis(250);
/// Draws a few frames that look the same, without touching the document.
const DRAW_SCRIPT: &str = "document.documentElement?.animate?.({opacity: [1, .999]}, 100); 0";

/// Takes the page's picture. Chrome gives it once the frame drawn for it was shown or replaced by a later one. On
/// Linux nothing shows a background tab's frames, and a page that stands still draws no later one, so the page is made
/// to draw until the picture comes.
async fn capture_page(cx: &AsyncApp, page: PageId, capture: Value) -> Result<Map<String, Value>, String> {
    let drawing = async {
        loop {
            cx.background_executor().timer(FRAME_WAIT).await;
            run(cx, page, DRAW_SCRIPT).await.ok();
        }
    };
    beside(devtools(cx, page, "Page.captureScreenshot", capture), drawing).await
}

/// Runs `helper` until `work` is done.
async fn beside<T>(work: impl Future<Output = T>, helper: impl Future<Output = ()>) -> T {
    let mut work = std::pin::pin!(work);
    let mut helper = std::pin::pin!(helper);
    let mut helping = true;
    std::future::poll_fn(|cx| {
        let done = work.as_mut().poll(cx);
        if done.is_pending() && helping {
            helping = helper.as_mut().poll(cx).is_pending();
        }
        done
    })
    .await
}

#[test]
fn a_helper_runs_only_until_the_work_is_done() {
    use std::{
        cell::Cell,
        future::{pending, ready},
        task::{Context, Poll, Waker},
    };
    let mut cx = Context::from_waker(Waker::noop());
    let helped = Cell::new(0);
    let help = async || helped.set(helped.get() + 1);
    assert_eq!(std::pin::pin!(beside(ready(1), help())).poll(&mut cx), Poll::Ready(1));
    assert_eq!(helped.get(), 0);
    let mut waiting = std::pin::pin!(beside(pending::<()>(), help()));
    assert!(waiting.as_mut().poll(&mut cx).is_pending());
    assert!(waiting.as_mut().poll(&mut cx).is_pending());
    assert_eq!(helped.get(), 1);
}

async fn screenshot(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let mut format = screenshot_format(params);
    let mut capture = json!({
        "format": format,
        "optimizeForSpeed": true,
        "captureBeyondViewport": flag(params, "fullPage")
    });
    if format != "png" {
        let quality = params.get("quality").and_then(Value::as_i64).unwrap_or(75).clamp(1, 100);
        capture["quality"] = quality.into();
    }
    if params.contains_key("ref") || params.contains_key("selector") {
        let node = node(cx, params, &target, page, true).await?;
        capture["clip"] = clip(cx, page, &node).await?;
        capture["captureBeyondViewport"] = true.into();
    }
    let annotated = flag(params, "annotate");
    let labels = if annotated { show_ref_labels(cx, &target, page).await? } else { Vec::new() };
    let mut shot = capture_page(cx, page, capture.clone()).await;
    if (shot.is_err() || shot.as_ref().ok().and_then(|s| s.get("data")).is_none()) && format != "png" {
        format = "png";
        capture["format"] = "png".into();
        if let Some(obj) = capture.as_object_mut() {
            obj.remove("quality");
        }
        shot = capture_page(cx, page, capture).await;
    }
    let viewport_script = if annotated {
        format!(
            "(() => {{ ({}); return [innerWidth, innerHeight, devicePixelRatio]; }})()",
            core::remove_labels_script()
        )
    } else {
        "[innerWidth, innerHeight, devicePixelRatio]".to_owned()
    };
    let viewport = run(cx, page, &viewport_script).await.ok();
    let base64 = shot?.get("data").and_then(Value::as_str).map(str::to_owned);
    let data = base64
        .as_deref()
        .and_then(openarc_core::base64::decode)
        .ok_or("The page gave no picture. A background tab may need `openarc select` first.")?;
    let ext = if format == "jpeg" { "jpg" } else { format };
    let bytes = data.len();
    let mut result = summary(cx, &target.tab.id);
    // The REPL's screenshot goes back with its answer and writes no file (`"save": false`).
    if params.get("save") != Some(&Value::Bool(false)) {
        let path = output_path(params, ext);
        std::fs::write(&path, data).map_err(|error| error.to_string())?;
        result.insert("path".into(), path.into());
    }
    result.insert("format".into(), format.into());
    result.insert("bytes".into(), bytes.into());
    if let Some(Value::Array(viewport)) = viewport
        && let [width, height, scale] = viewport.as_slice()
    {
        result.insert("viewport".into(), json!({"width": width, "height": height, "scale": scale}));
    }
    if annotated {
        result.insert("refs".into(), labels.into());
    }
    if flag(params, "includeData") {
        result.insert("data".into(), base64.into());
    }
    Ok(result.into())
}

async fn pdf(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let mut options = json!({"printBackground": true, "landscape": flag(params, "landscape")});
    if let Some(ranges) = text(params, "pageRanges") {
        options["pageRanges"] = ranges.into();
    }
    let printed = devtools(cx, page, "Page.printToPDF", options).await?;
    let data = printed
        .get("data")
        .and_then(Value::as_str)
        .and_then(openarc_core::base64::decode)
        .ok_or("The page gave no PDF.")?;
    let path = output_path(params, "pdf");
    let bytes = data.len();
    std::fs::write(&path, data).map_err(|error| error.to_string())?;
    let mut result = summary(cx, &target.tab.id);
    result.insert("path".into(), path.into());
    result.insert("bytes".into(), bytes.into());
    Ok(result.into())
}

/// Lays the page out at a width and height, as a phone or a small window would; `reset` undoes it.
async fn viewport(cx: &AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    if flag(params, "reset") {
        devtools(cx, page, "Emulation.clearDeviceMetricsOverride", json!({})).await?;
        return Ok(summary(cx, &target.tab.id).into());
    }
    let size = |name: &str| params.get(name).and_then(Value::as_f64).filter(|value| (100. ..=10_000.).contains(value));
    let (Some(width), Some(height)) = (size("width"), size("height")) else {
        return Err("Give a width and a height between 100 and 10000.".into());
    };
    let mobile = flag(params, "mobile");
    devtools(
        cx,
        page,
        "Emulation.setDeviceMetricsOverride",
        json!({"width": width as i64, "height": height as i64, "deviceScaleFactor": if mobile { 3 } else { 0 }, "mobile": mobile}),
    )
    .await?;
    let mut result = summary(cx, &target.tab.id);
    result.insert("viewport".into(), json!({"width": width as i64, "height": height as i64, "mobile": mobile}));
    Ok(result.into())
}

// MARK: - Settling and reporting changes

/// Runs an action, waits for the page to settle and adds what it changed, unless `changes` is false. The window
/// shows who is acting, with Stop.
async fn reporting(
    cx: &AsyncApp,
    params: &Params,
    caller: Option<&Caller>,
    fast_local: bool,
    action: impl Future<Output = Answer>,
) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let window = cx.update(|cx| target.window.entity(cx).ok().map(|view| view.entity_id()));
    let show = |cx: &AsyncApp| {
        if let (Some(window), Some(caller)) = (window, caller) {
            cx.update(|cx| super::show_presence(window, caller, cx));
        }
    };
    show(cx);
    let reports = params.get("changes").and_then(Value::as_bool).unwrap_or(true);
    let start_url = target.tab.url.clone();
    let tabs_before: HashSet<String> = cx.update(|cx| all_tabs(cx).into_iter().map(|found| found.tab.id).collect());
    let before = if reports {
        let cached = cx.update_global::<Agents, _>(|agents, _| {
            agents
                .service
                .cached_interactive
                .get(&target.tab.id)
                .filter(|(url, _)| *url == start_url)
                .map(|(_, outline)| outline.clone())
        });
        match cached {
            Some(outline) => Some(outline),
            None => controls(cx, &target, page).await,
        }
    } else {
        None
    };
    let emulated = cx.update_global::<Agents, _>(|agents, _| agents.service.focus_emulated.contains(&target.tab.id));
    if !emulated && devtools(cx, page, "Emulation.setFocusEmulationEnabled", json!({"enabled": true})).await.is_ok() {
        cx.update_global::<Agents, _>(|agents, _| agents.service.focus_emulated.insert(target.tab.id.clone()));
    }
    // Watching starts before the action, so the requests it sends count, and so do its dialogs.
    let owner = session_of(params).filter(|session| {
        cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.owns(session, &target.tab.id))
    });
    // A link to a new tab in the agent's own tab is caught in the page and opened here on WebKit and Ladybird. The
    // Chrome engine opens it itself, with its referrer, and the shell finds the agent's tab that opened it
    // (`asks_agent_opener`).
    let chrome =
        crate::engine::engines().is_none_or(|engines| engines.kind_of(page) == crate::engine::EngineKind::Chrome);
    let combined_setup = format!(
        "({}, {}, 0)",
        report::quiet_watch_script(quiet_key(), owner.is_some() && !chrome),
        report::dialog_shim_script(dialog_key())
    );
    run(cx, page, &combined_setup).await.ok();
    let result = action.await;
    let agent_tab = cx.update_global::<Agents, _>(|agents, _| agents.service.sessions.is_agent_tab(&target.tab.id));
    if !agent_tab {
        if cx.update_global::<Agents, _>(|agents, _| agents.service.focus_emulated.remove(&target.tab.id)) {
            devtools(cx, page, "Emulation.setFocusEmulationEnabled", json!({"enabled": false})).await.ok();
        }
        if !matches!(&result, Ok(Value::Object(_))) {
            run(cx, page, &report::dialog_take_script(dialog_key(), true)).await.ok();
        }
    }
    let mut result = match result {
        Ok(Value::Object(result)) => result,
        Ok(other) => {
            stop_watching(cx, page).await;
            show(cx);
            return Ok(other);
        }
        Err(error) => {
            stop_watching(cx, page).await;
            show(cx);
            return Err(error);
        }
    };
    let link = settle(cx, &target.tab.id, page, &start_url, fast_local).await;
    show(cx);
    // A queued click can reach the page after the action returns. Only the final poll can
    // reliably include its link, and that poll also removes the watcher.
    if !chrome
        && let Some(owner) = owner.as_deref()
        && let Some(link) = link
        && cx.update(|cx| cx.global::<Agents>().service.sessions.owns(owner, &target.tab.id))
    {
        let child = cx.update(|cx| {
            target.window.update(cx, |view, window, cx| {
                let child = view.agent_open(&link, true, window, cx);
                view.agent_mute(&child, true, cx);
                child
            })
        });
        if let Ok(child) = child {
            cx.update(|cx| super::adopt_child(&child, owner, cx));
        } else {
            return Err("Could not open the link in a background tab.".into());
        }
    }
    // The person's own tab gets its dialogs back; an agent's tab keeps answering them. This is the last thing the
    // action asks the page: a print() it held opens the print dialog now, and Chromium's print preview holds the
    // page until it closes, so the controls are read before.
    let take_dialogs = async || -> Option<String> {
        match run(cx, page, &report::dialog_take_script(dialog_key(), !agent_tab)).await {
            Ok(Value::Array(dialogs)) if !dialogs.is_empty() => {
                Some(report::dialog_report(Value::from(dialogs).to_string()))
            }
            _ => None,
        }
    };
    if !reports {
        cx.update_global::<Agents, _>(|agents, _| agents.service.cached_interactive.remove(&target.tab.id));
        take_dialogs().await;
        return Ok(result.into());
    }
    let mut report_lines = Vec::new();
    for opened in cx.update(|cx| all_tabs(cx)) {
        if !tabs_before.contains(&opened.tab.id)
            && cx.update(|cx| {
                let sessions = &cx.global::<Agents>().service.sessions;
                match &owner {
                    Some(owner) => sessions.owns(owner, &opened.tab.id),
                    None => !sessions.is_agent_tab(&opened.tab.id),
                }
            })
        {
            report_lines.push(format!("opened tab {}: {}", opened.tab.id, opened.tab.url));
        }
    }
    let Some(current) = cx.update(|cx| find(&target.tab.id, cx)) else {
        report_lines.push("the tab closed".into());
        result.insert("changes".into(), report_lines.join("\n").into());
        return Ok(result.into());
    };
    result.extend(summary(cx, &target.tab.id));
    if current.tab.url != start_url {
        report_lines.push(format!("url: {start_url} → {}", current.tab.url));
        if let Some(after) = controls(cx, &current, page).await {
            report_lines.push(if after.is_empty() {
                "(the page has no controls; `read` prints its text)".to_owned()
            } else {
                report::budget(after, report::page_change_budget())
            });
        }
    } else if let (Some(before), Some(after)) = (before, controls(cx, &current, page).await) {
        report_lines.push(report::changes(before, after, report::changes_budget()));
    }
    if let Some(dialogs) = take_dialogs().await {
        report_lines.insert(0, dialogs);
    }
    result.insert("changes".into(), report_lines.join("\n").into());
    Ok(result.into())
}

/// The page's `-i` outline, whole.
async fn controls(cx: &AsyncApp, target: &Target, page: PageId) -> Option<String> {
    let mut params = Map::new();
    params.insert("tab".into(), target.tab.id.clone().into());
    params.insert("interactive".into(), true.into());
    outline(cx, &params, target, page).await.ok().map(|(outline, _)| outline)
}

/// Waits for a navigation the action started, then for the requests it sent to finish and the DOM to stay unchanged
/// for a brief quiet window, polled from here, as a hidden tab runs the page's own timers late.
async fn settle(cx: &AsyncApp, tab: &str, page: PageId, url: &str, fast_local: bool) -> Option<String> {
    let (initial_ms, quiet_ms, idle_ms, poll_ms) = if fast_local {
        (10, LOCAL_QUIET_SPAN_MS, LOCAL_IDLE_SPAN_MS, 10)
    } else {
        (15, QUIET_SPAN_MS, IDLE_SPAN_MS, 15)
    };
    sleep(cx, initial_ms).await;
    // pushState or a fragment can change the URL between releases without replacing
    // the document. After waiting for a load, keep polling any surviving watcher.
    let mut waited_for_load = false;
    let start = Instant::now();
    let script = report::quiet_settle_script(quiet_key(), quiet_ms, idle_ms);

    loop {
        if !waited_for_load
            && cx.update(|cx| find(tab, cx)).is_some_and(|found| found.tab.loading || found.tab.url != url)
        {
            wait_for_load(cx, tab, page, 15., None).await;
            waited_for_load = true;
        }
        let elapsed = start.elapsed().as_secs_f64();
        let state = run(cx, page, &script).await.ok()?;
        if state.get("done")?.as_bool()? {
            return captured_link(&state);
        }
        let pending = state.get("pending").and_then(Value::as_i64).unwrap_or(0);
        if elapsed >= if pending > 0 { PENDING_LIMIT } else { QUIET_LIMIT } {
            break;
        }
        sleep(cx, poll_ms).await;
    }
    stop_watching(cx, page).await
}

async fn stop_watching(cx: &AsyncApp, page: PageId) -> Option<String> {
    let state = run(cx, page, &report::quiet_poll_script(quiet_key(), true)).await.ok()?;
    captured_link(&state)
}

fn captured_link(state: &Value) -> Option<String> {
    let link = state.get("link")?.as_str()?;
    (link.starts_with("https://") || link.starts_with("http://")).then(|| link.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tabs_wait_past_the_blank_document_and_allow_redirects() {
        let blank = [json!("complete"), json!(1), json!("about:blank")];
        let destination = [json!("complete"), json!(2), json!("https://example.test/redirect")];
        let requested = Some("https://example.test/");
        assert!(!document_ready(&blank, requested));
        assert!(!document_ready(&blank[..2], requested));
        assert!(document_ready(&destination, requested));
        assert!(document_ready(&blank, Some("about:blank")));
        assert!(document_ready(&blank[..2], None));
        assert!(!document_ready(&[json!("loading"), json!(3), destination[2].clone()], requested));
    }

    #[test]
    fn a_link_can_first_appear_in_the_final_click_poll() {
        assert_eq!(captured_link(&json!({"done": false, "link": null})), None);
        let final_poll = json!({"done": true, "link": "https://example.test/"});
        assert_eq!(captured_link(&final_poll).as_deref(), Some("https://example.test/"));
        assert_eq!(captured_link(&json!({"link": "file:///tmp/example"})), None);
    }

    #[test]
    fn a_request_for_another_profile_cannot_reach_default_by_tab_id() {
        let mut params = Params::new();
        params.insert("tab".into(), json!("same-id"));
        assert!(require_default_profile(&params).is_ok());
        for value in [json!("Default"), json!("default")] {
            params.insert("profile".into(), value);
            assert!(require_default_profile(&params).is_ok());
        }
        for value in [json!("Profile 1"), json!(""), json!(null), json!(false)] {
            params.insert("profile".into(), value);
            assert!(require_default_profile(&params).is_err());
        }
    }

    #[test]
    fn agent_access_requires_an_explicit_choice() {
        use openarc_native::agent::Answer;
        assert_eq!(consent_answer(Some(0)), Answer::Deny);
        assert_eq!(consent_answer(None), Answer::Unanswered);
        assert_eq!(consent_answer(Some(3)), Answer::Deny);
        assert_eq!(consent_answer(Some(1)), Answer::Once);
        assert_eq!(consent_answer(Some(2)), Answer::Always);
    }

    #[test]
    fn nobody_is_asked_where_nobody_can_answer() {
        // A window: an approval or a refusal that stands, else the question.
        assert_eq!(standing_admission(true, false, false, false), Some(true));
        assert_eq!(standing_admission(false, true, false, false), Some(false));
        assert_eq!(standing_admission(false, false, false, false), None);
        // The headless flag alone changes nothing in a window.
        assert_eq!(standing_admission(false, false, false, true), None);
        // Headless: `--allow-agents` lets programs in; without it only earlier approvals do, and nothing waits.
        assert_eq!(standing_admission(false, false, true, true), Some(true));
        assert_eq!(standing_admission(false, false, true, false), Some(false));
        assert_eq!(standing_admission(true, false, true, false), Some(true));
    }

    #[test]
    fn an_isolated_copy_serves_a_socket_of_its_own() {
        let directory = std::path::Path::new("/Users/a/Library/Application Support/OpenArc");
        let arguments = |list: &[&str]| list.iter().map(|argument| (*argument).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            socket_path_for(arguments(&["openarc", "--runtime-suffix=gpui-shell"]), directory),
            (directory.join("agent-gpui-shell.sock"), true)
        );
        assert_eq!(
            socket_path_for(arguments(&["openarc", "--runtime-suffix=x", "--agent-socket=/tmp/a.sock"]), directory),
            (PathBuf::from("/tmp/a.sock"), true)
        );
        assert_eq!(socket_path_for(arguments(&["openarc"]), directory), (directory.join("agent.sock"), false));
    }
}
