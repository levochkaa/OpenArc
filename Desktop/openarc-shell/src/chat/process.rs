//! One chat's agent (`BrowserChatAgentProcess`): pi in RPC mode, a child process that reads one JSON command per
//! line on its standard input and writes responses and session events on its standard output. Threads read and
//! write its pipes; responses and events come back to the main thread.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{App, AsyncApp};
use openarc_core::chat::{prompt::Launch, rpc};
use serde_json::{Map, Value};

type Answer = Result<Map<String, Value>, String>;

pub struct AgentProcess {
    child: RefCell<Option<Child>>,
    /// Lines for the agent's standard input; dropping it closes the input.
    input: RefCell<Option<async_channel::Sender<String>>>,
    next_id: Cell<u64>,
    pending: RefCell<HashMap<String, async_channel::Sender<Answer>>>,
    running: Cell<bool>,
    /// The end of what it wrote on standard error.
    errors: Arc<Mutex<Vec<u8>>>,
}

enum Output {
    Record(Vec<u8>),
    Closed,
}

impl AgentProcess {
    /// Starts the agent; `on_event` hears each event and question, `on_exit` the end of its standard error once
    /// it ended, both on the main thread.
    pub fn spawn(
        launch: &Launch,
        on_event: impl Fn(Map<String, Value>, &mut App) + 'static,
        on_exit: impl FnOnce(String, &mut App) + 'static,
        cx: &mut App,
    ) -> std::io::Result<Rc<Self>> {
        #[cfg(feature = "ui-check")]
        if crate::WINDOWLESS {
            return Ok(Self::stand_in(launch, on_event, on_exit, cx));
        }
        Self::start(launch, on_event, on_exit, cx)
    }

    /// The windowless check's assistant in place of the agent.
    #[cfg(feature = "ui-check")]
    fn stand_in(
        launch: &Launch,
        on_event: impl Fn(Map<String, Value>, &mut App) + 'static,
        on_exit: impl FnOnce(String, &mut App) + 'static,
        cx: &mut App,
    ) -> Rc<Self> {
        let (lines, input) = async_channel::unbounded::<String>();
        let (sender, output) = async_channel::unbounded::<Output>();
        let launch = launch.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let write = move |record: Value| _ = sender.try_send(Output::Record(record.to_string().into_bytes()));
            crate::stand_in_chat::serve(launch, input, write, cx).await;
        })
        .detach();
        Self::follow(None, lines, output, Arc::default(), on_event, on_exit, cx)
    }

    fn start(
        launch: &Launch,
        on_event: impl Fn(Map<String, Value>, &mut App) + 'static,
        on_exit: impl FnOnce(String, &mut App) + 'static,
        cx: &mut App,
    ) -> std::io::Result<Rc<Self>> {
        let mut command = Command::new(&launch.executable);
        command
            .args(&launch.arguments)
            .env_clear()
            .envs(launch.environment.iter().map(|(name, value)| (name.as_str(), value.as_str())))
            .current_dir(&launch.directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // No console window of its own.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        log::info!("chat: the agent started ({})", launch.executable.display());
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (lines, input) = async_channel::unbounded::<String>();
        if let Some(mut stdin) = stdin {
            std::thread::Builder::new().name("openarc-chat-input".into()).spawn(move || {
                while let Ok(line) = input.recv_blocking() {
                    if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;
        }
        let (sender, output) = async_channel::unbounded::<Output>();
        if let Some(stdout) = stdout {
            std::thread::Builder::new().name("openarc-chat-output".into()).spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut buffer = Vec::new();
                loop {
                    let chunk = match reader.fill_buf() {
                        Ok([]) | Err(_) => break,
                        Ok(chunk) => chunk.to_vec(),
                    };
                    reader.consume(chunk.len());
                    buffer.extend_from_slice(&chunk);
                    for record in rpc::records(&mut buffer) {
                        if sender.send_blocking(Output::Record(record)).is_err() {
                            return;
                        }
                    }
                }
                sender.send_blocking(Output::Closed).ok();
            })?;
        }
        let errors = Arc::new(Mutex::new(Vec::new()));
        if let Some(mut stderr) = stderr {
            let tail = errors.clone();
            std::thread::Builder::new().name("openarc-chat-errors".into()).spawn(move || {
                let mut chunk = [0u8; 4096];
                while let Ok(read) = stderr.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    if let Ok(mut tail) = tail.lock() {
                        tail.extend_from_slice(&chunk[..read]);
                        let excess = tail.len().saturating_sub(8192);
                        tail.drain(..excess);
                    }
                }
            })?;
        }
        Ok(Self::follow(Some(child), lines, output, errors, on_event, on_exit, cx))
    }

    /// Hears what the agent writes until it closes its output.
    fn follow(
        child: Option<Child>,
        lines: async_channel::Sender<String>,
        output: async_channel::Receiver<Output>,
        errors: Arc<Mutex<Vec<u8>>>,
        on_event: impl Fn(Map<String, Value>, &mut App) + 'static,
        on_exit: impl FnOnce(String, &mut App) + 'static,
        cx: &mut App,
    ) -> Rc<Self> {
        let process = Rc::new(Self {
            child: RefCell::new(child),
            input: RefCell::new(Some(lines)),
            next_id: Cell::new(0),
            pending: RefCell::new(HashMap::new()),
            running: Cell::new(true),
            errors,
        });
        let reader = process.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(Output::Record(record)) = output.recv().await {
                match rpc::parse(&record) {
                    Some(rpc::Record::Response { id, answer }) => {
                        if let Some(waiting) = reader.pending.borrow_mut().remove(&id) {
                            waiting.try_send(answer).ok();
                        }
                    }
                    Some(rpc::Record::Event(event)) => cx.update(|cx| on_event(event, cx)),
                    None => {}
                }
            }
            reader.finish();
            log::info!("chat: the agent ended");
            let errors =
                reader.errors.lock().map(|tail| String::from_utf8_lossy(&tail).into_owned()).unwrap_or_default();
            cx.update(|cx| on_exit(errors, cx));
        })
        .detach();
        process
    }

    pub fn is_running(&self) -> bool {
        self.running.get()
    }

    /// Sends a command and waits for its response's data; a response with `success: false` is its error.
    pub fn send(&self, command: Map<String, Value>) -> impl std::future::Future<Output = Answer> + 'static {
        let (sender, receiver) = async_channel::bounded(1);
        if self.running.get() {
            let id = self.next_id.get() + 1;
            self.next_id.set(id);
            let id = format!("openarc-{id}");
            let line = rpc::command_line(command, &id);
            let sent = self.input.borrow().as_ref().is_some_and(|input| input.try_send(line).is_ok());
            if sent {
                self.pending.borrow_mut().insert(id, sender);
            } else {
                sender.try_send(Err(stopped())).ok();
            }
        } else {
            sender.try_send(Err(stopped())).ok();
        }
        async move { receiver.recv().await.unwrap_or_else(|_| Err(stopped())) }
    }

    /// Writes a record that gets no response, such as the answer to an extension's question.
    pub fn post(&self, record: Map<String, Value>) {
        let mut line = serde_json::to_string(&Value::Object(record)).unwrap_or_default();
        line.push('\n');
        if let Some(input) = self.input.borrow().as_ref() {
            input.try_send(line).ok();
        }
    }

    fn close_input(&self) -> Option<Child> {
        self.input.borrow_mut().take();
        self.child.borrow_mut().take()
    }

    /// A detached cleanup thread cannot outlive the browser. Give all agents the same grace period
    /// inside GPUI's 200 ms shutdown deadline, including agents waiting for a reply to a question.
    pub fn stop_on_quit<'a>(processes: impl Iterator<Item = &'a Self>, cx: &App) -> gpui::Task<()> {
        let children: Vec<_> = processes.filter_map(Self::close_input).collect();
        if children.is_empty() {
            return gpui::Task::ready(());
        }
        let grace = cx.background_executor().timer(Duration::from_millis(100));
        cx.background_executor().spawn(async move {
            grace.await;
            for mut child in children {
                if let Ok(None) = child.try_wait()
                    && child.kill().is_ok()
                {
                    let _ = child.wait();
                }
            }
        })
    }

    /// Closes the agent's input, which asks it to finish its work and exit; it is killed if it has not after 5 s.
    pub fn stop(&self) {
        if let Some(mut child) = self.close_input() {
            std::thread::Builder::new()
                .name("openarc-chat-stop".into())
                .spawn(move || {
                    for _ in 0..50 {
                        if child.try_wait().ok().flatten().is_some() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                })
                .ok();
        }
    }

    fn finish(&self) {
        self.running.set(false);
        self.input.borrow_mut().take();
        if let Some(mut child) = self.child.borrow_mut().take() {
            let _ = child.wait();
        }
        for (_, waiting) in self.pending.borrow_mut().drain() {
            waiting.try_send(Err(stopped())).ok();
        }
    }
}

fn stopped() -> String {
    crate::ui::settings::strings::t("browser.chat.agent_stopped")
}
