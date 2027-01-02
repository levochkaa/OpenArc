//! Ladybird on Linux and Windows (docs/ladybird-engine.md): `openarc-ladybird`, a process of its own built from Ladybird
//! with OpenArc's layer (`Ladybird/engine/linux`, and `windows` for its Win32 side), plays the part the layer plays
//! inside the Mac app's process. On X11 and Win32 a child window presents the page and takes input. On Wayland the
//! shell presents its frames and forwards input. The shell drives the host over a socket (a socket pair
//! on Linux, a loopback TCP connection on Windows): one JSON object per line each way, commands (`"c"`) from here and
//! events (`"e"`) back, which a thread reads and [`dispatch`] turns into the windows' [`PageEvent`]s on the main
//! thread. Pages, permission prompts and dialogs carry [`PAGE_TAG`], downloads [`DOWNLOAD_TAG`], as on the Mac.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ffi::c_void,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::OnceLock,
    time::Duration,
};

#[cfg(target_os = "linux")]
use openarc_chrome::embed::{FrameDone, PageFrame, PageInput};
use serde_json::{Value, json};

use super::{Download, DownloadState, MediaAction, PageCommand, PageEngine, PageEvent, PageId};

pub use super::ladybird::PAGE_TAG;
/// The bit Ladybird's downloads carry, as the Mac's layer tags them.
pub const DOWNLOAD_TAG: u32 = 0x8000_0000;

/// What the host sent, waiting for the main thread.
enum Reply {
    Event(Value),
    #[cfg(target_os = "linux")]
    Frame(u64, Option<PageFrame<'static>>),
}

/// The frame header is an ordinary JSON line. The following packed bytes may include
/// newlines, so consume them from the same buffered reader before parsing the next event.
#[cfg(target_os = "linux")]
fn read_frame(header: &Value, reader: &mut impl Read) -> std::io::Result<Reply> {
    use std::io::ErrorKind::InvalidData;
    let id = header["id"].as_u64().ok_or(InvalidData)?;
    if header.get("w").is_none() && header.get("h").is_none() {
        return Ok(Reply::Frame(id, None));
    }
    let dimension =
        |key: &str| header[key].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0).ok_or(InvalidData);
    let width = dimension("w")?;
    let height = dimension("h")?;
    let pixels = width.checked_mul(height).filter(|&n| n <= 32 * 1024 * 1024).ok_or(InvalidData)?;
    let mut bgra = vec![0; pixels as usize * 4];
    reader.read_exact(&mut bgra)?;
    Ok(Reply::Frame(id, Some(PageFrame { width, height, bgra: bgra.into() })))
}

fn replies() -> &'static (async_channel::Sender<Reply>, async_channel::Receiver<Reply>) {
    static REPLIES: OnceLock<(async_channel::Sender<Reply>, async_channel::Receiver<Reply>)> = OnceLock::new();
    REPLIES.get_or_init(async_channel::unbounded)
}

/// Hands the host's events to [`dispatch`] on the main thread for the rest of the process. Call once, as the first
/// window opens.
pub fn run_dispatcher(cx: &mut gpui::App) {
    let receiver = replies().1.clone();
    cx.spawn(async move |cx| {
        while let Ok(message) = receiver.recv().await {
            match message {
                Reply::Event(value) => cx.update(|cx| dispatch(value, cx)),
                #[cfg(target_os = "linux")]
                Reply::Frame(id, frame) => {
                    let done = host().and_then(|host| host.frames.borrow_mut().remove(&id));
                    if let Some(done) = done {
                        done(frame);
                    }
                }
            }
        }
    })
    .detach();
}

/// The host's executable beside the shell's: `ladybird/bin/openarc-ladybird` (`.exe` on Windows) next to the `openarc`
/// executable or the Chrome engine's folder; `OPENARC_LADYBIRD_HOST` names another.
pub fn host_executable() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OPENARC_LADYBIRD_HOST").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let program = std::env::current_exe().ok()?;
    program
        .ancestors()
        .skip(1)
        .take(2)
        .map(|folder| folder.join(format!("ladybird/bin/openarc-ladybird{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
}

/// Whether this build carries Ladybird and a display it can show pages on.
pub fn available() -> bool {
    #[cfg(target_os = "linux")]
    if !crate::platform::is_wayland() && std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        return false;
    }
    host_executable().is_some()
}

type TextDone = Box<dyn FnOnce(Option<String>)>;
type BytesDone = Box<dyn FnOnce(Option<Vec<u8>>)>;

/// What the shell keeps about a page: what it needs to answer synchronously, and its sign-in's state.
#[derive(Default)]
struct PageState {
    zoom_level: f64,
    url: String,
    private: bool,
    loading: bool,
    /// A sign-in typed into the page: username, password, the address of its form, and whether the form was sent.
    sign_in: Option<(String, String, String, bool)>,
    reported_form: Option<String>,
    watching: bool,
}

struct Host {
    /// Lines to the host, written by a thread of its own so the main thread never waits on the socket.
    commands: std::sync::mpsc::Sender<String>,
    child: RefCell<Option<Child>>,
    events: async_channel::Sender<PageEvent>,
    next_page: Cell<u64>,
    next_request: Cell<u64>,
    history_supported: Cell<bool>,
    /// Whether the host answers `close` with `closed`, once the page's X11 window is gone from the server.
    confirms_close: Cell<bool>,
    created_private_page: Cell<bool>,
    texts: RefCell<HashMap<u64, TextDone>>,
    pictures: RefCell<HashMap<u64, BytesDone>>,
    #[cfg(target_os = "linux")]
    offscreen: Cell<bool>,
    #[cfg(target_os = "linux")]
    frames: RefCell<HashMap<u64, FrameDone>>,
    pages: RefCell<HashMap<PageId, PageState>>,
    /// Pages closed by the shell that have not yet received `closed` from the host.
    closing: RefCell<HashSet<PageId>>,
    /// The key each permission prompt's answer holds for (its kind and site).
    prompts: RefCell<HashMap<u64, String>>,
    /// Pages the host opened (`window.open`), until the shell places them.
    opened: RefCell<Vec<PageId>>,
}

thread_local! {
    static HOST: RefCell<Option<Rc<Host>>> = const { RefCell::new(None) };
    /// Only a confirmed exit makes it safe to retire surfaces closed after a host crash.
    static EXITED_EVENTS: RefCell<Option<async_channel::Sender<PageEvent>>> = const { RefCell::new(None) };
    /// Where a web sign-in's end (`openarc-auth://…`) goes.
    static SIGN_IN: RefCell<Option<Rc<dyn Fn(PageId, &str)>>> = const { RefCell::new(None) };
    /// Both passes of the shell's shortcuts, for the next host process.
    static SHORTCUTS: RefCell<Option<Value>> = const { RefCell::new(None) };
}

fn host() -> Option<Rc<Host>> {
    HOST.with_borrow(Clone::clone)
}

/// Where a web sign-in's callback goes (the account settings' handler), as Chrome's pages hand it over.
pub fn set_sign_in_callback(handler: impl Fn(PageId, &str) + 'static) {
    SIGN_IN.with_borrow_mut(|slot| *slot = Some(Rc::new(handler)));
}

/// Whether [`PageEvent::Closed`] of `page` means its X11 window is gone. An older Ladybird host only asks to close:
/// the holders of its pages stay until its process ends.
#[cfg(target_os = "linux")]
pub fn released_window(page: PageId) -> bool {
    page & PAGE_TAG == 0 || host().is_some_and(|host| host.confirms_close.get())
}

fn send(value: Value) {
    if let Some(host) = host() {
        host.send(value);
    }
}

impl Host {
    fn send(&self, value: Value) {
        self.commands.send(value.to_string()).ok();
    }

    fn request(&self) -> u64 {
        let id = self.next_request.get() + 1;
        self.next_request.set(id);
        id
    }

    fn event(&self, event: PageEvent) {
        self.events.try_send(event).ok();
    }
}

/// Ladybird has one persistent store, owned by Default regardless of the foreground Space.
fn download_folder() -> PathBuf {
    crate::ui::downloads::folder_of(crate::profiles::WINDOW_PROFILE).0
}

/// Starts the host with its profile in `data` (`Ladybird` or `Ladybird-<suffix>` beside Chromium's data) and
/// Ladybird's own switches; its pages report into `events`.
pub fn start(data: &Path, args: &[String], events: async_channel::Sender<PageEvent>) -> bool {
    if host().is_some() {
        return true;
    }
    let Some(executable) = host_executable() else {
        log::error!("this build has no Ladybird engine");
        return false;
    };
    let Some(mut channel) = Channel::new() else { return false };
    std::fs::create_dir_all(data).ok();
    let mut command = Command::new(&executable);
    command.arg(format!("--openarc-data={}", data.display())).args(args.iter().skip(1)).stdin(Stdio::null());
    // What Ladybird and its helpers print goes to a log in its profile, `openarc-ladybird.log`.
    if let Ok(log) = std::fs::File::create(data.join("openarc-ladybird.log")) {
        if let Ok(copy) = log.try_clone() {
            command.stdout(copy);
        }
        command.stderr(log);
    }
    #[cfg(target_os = "linux")]
    if crate::platform::is_wayland() {
        command.arg("--openarc-offscreen");
    }
    channel.pass_to(&mut command);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::error!("Ladybird did not start ({}): {error}", executable.display());
            return false;
        }
    };
    let (commands, lines) = std::sync::mpsc::channel::<String>();
    let (writers, writer) = std::sync::mpsc::channel::<Box<dyn Write + Send>>();
    std::thread::Builder::new()
        .name("ladybird-commands".into())
        .spawn(move || {
            // Commands wait until the host is connected.
            let Ok(mut writer) = writer.recv() else { return };
            while let Ok(line) = lines.recv() {
                if writer.write_all(line.as_bytes()).and_then(|()| writer.write_all(b"\n")).is_err() {
                    break;
                }
            }
        })
        .ok();
    let sender = replies().0.clone();
    std::thread::Builder::new()
        .name("ladybird-events".into())
        .spawn(move || {
            let Some(reader) = channel.open(&writers) else {
                sender.try_send(Reply::Event(json!({ "e": "gone" }))).ok();
                return;
            };
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            while let Ok(1..) = reader.read_line(&mut line) {
                match serde_json::from_str::<Value>(&line) {
                    #[cfg(target_os = "linux")]
                    Ok(value) if value["e"] == "frame" => match read_frame(&value, &mut reader) {
                        Ok(frame) => {
                            sender.try_send(frame).ok();
                        }
                        Err(error) => {
                            log::error!("Ladybird frame stream failed: {error}");
                            break;
                        }
                    },
                    Ok(value) => {
                        sender.try_send(Reply::Event(value)).ok();
                    }
                    Err(error) => log::warn!("Ladybird sent a line that is no JSON: {error}"),
                }
                line.clear();
            }
            // A malformed binary reply can end the read loop while the writer still owns a
            // descriptor. Signal EOF to the host before the main thread waits for it to exit.
            #[cfg(target_os = "linux")]
            let _ = reader.get_ref().shutdown(std::net::Shutdown::Both);
            sender.try_send(Reply::Event(json!({ "e": "gone" }))).ok();
        })
        .ok();
    EXITED_EVENTS.take();
    let host = Rc::new(Host {
        commands,
        child: RefCell::new(Some(child)),
        events,
        next_page: Cell::new(0),
        next_request: Cell::new(0),
        history_supported: Cell::new(false),
        confirms_close: Cell::new(false),
        created_private_page: Cell::new(false),
        texts: RefCell::new(HashMap::new()),
        pictures: RefCell::new(HashMap::new()),
        #[cfg(target_os = "linux")]
        offscreen: Cell::new(false),
        #[cfg(target_os = "linux")]
        frames: RefCell::new(HashMap::new()),
        pages: RefCell::new(HashMap::new()),
        closing: RefCell::new(HashSet::new()),
        prompts: RefCell::new(HashMap::new()),
        opened: RefCell::new(Vec::new()),
    });
    HOST.with_borrow_mut(|slot| *slot = Some(host.clone()));
    // Downloads go into the folder Settings chose, also after it changes.
    let sent = RefCell::new(None);
    let follow = move || {
        let folder = download_folder();
        if sent.borrow().as_ref() != Some(&folder) {
            send(json!({ "c": "download_dir", "path": folder.to_string_lossy() }));
            *sent.borrow_mut() = Some(folder);
        }
    };
    follow();
    openarc_native::settings::observe_defaults(follow);
    if let Some(command) = SHORTCUTS.with_borrow(Clone::clone) {
        host.send(command);
    }
    log::info!("Ladybird runs in its own process ({})", executable.display());
    true
}

/// The shell's end of the socket to the host, and how the host finds its own.
#[cfg(unix)]
struct Channel {
    shell_end: std::os::unix::net::UnixStream,
    host_end: Option<std::os::unix::net::UnixStream>,
}

#[cfg(unix)]
impl Channel {
    fn new() -> Option<Self> {
        match std::os::unix::net::UnixStream::pair() {
            Ok((shell_end, host_end)) => Some(Self { shell_end, host_end: Some(host_end) }),
            Err(error) => {
                log::error!("cannot talk to Ladybird: {error}");
                None
            }
        }
    }

    /// The host's end becomes its descriptor 3 (`--openarc-fd=3`).
    fn pass_to(&mut self, command: &mut Command) {
        use std::os::unix::{io::AsRawFd, process::CommandExt};
        // The few libc calls the child makes between fork and exec, without the libc crate.
        const F_GETFD: i32 = 1;
        const F_SETFD: i32 = 2;
        const FD_CLOEXEC: i32 = 1;
        unsafe extern "C" {
            #[link_name = "fcntl"]
            fn libc_fcntl(fd: i32, command: i32, argument: i32) -> i32;
            #[link_name = "dup2"]
            fn libc_dup2(old: i32, new: i32) -> i32;
        }
        let Some(host_end) = &self.host_end else { return };
        let host_fd = host_end.as_raw_fd();
        command.arg("--openarc-fd=3");
        // SAFETY: only async-signal-safe calls between fork and exec: the host's end becomes descriptor 3.
        unsafe {
            command.pre_exec(move || {
                if host_fd == 3 {
                    let flags = libc_fcntl(3, F_GETFD, 0);
                    libc_fcntl(3, F_SETFD, flags & !FD_CLOEXEC);
                } else if libc_dup2(host_fd, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    /// Once the host runs: hands the writing end to `writers` and returns the reading one.
    fn open(
        mut self,
        writers: &std::sync::mpsc::Sender<Box<dyn Write + Send>>,
    ) -> Option<std::os::unix::net::UnixStream> {
        // The host has its copy; the shell's would keep the socket open after the host ends.
        self.host_end = None;
        writers.send(Box::new(self.shell_end.try_clone().ok()?)).ok()?;
        Some(self.shell_end)
    }
}

/// Windows hands a process no socket at a descriptor number: the shell listens on the loopback interface, and the
/// host connects (`--openarc-port=`) and first sends the token it was started with (`--openarc-token=`), so no other
/// local process takes its place.
#[cfg(windows)]
struct Channel {
    listener: std::net::TcpListener,
    token: String,
}

#[cfg(windows)]
impl Channel {
    fn new() -> Option<Self> {
        use std::hash::{BuildHasher, Hasher};
        let listener = match std::net::TcpListener::bind(("127.0.0.1", 0)) {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("cannot talk to Ladybird: {error}");
                return None;
            }
        };
        // 128 random bits from the standard library's per-process hash keys, mixed with the time.
        let random = || {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u128(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos(),
            );
            hasher.finish()
        };
        Some(Self { listener, token: format!("{:016x}{:016x}", random(), random()) })
    }

    fn pass_to(&mut self, command: &mut Command) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let port = self.listener.local_addr().map(|address| address.port()).unwrap_or_default();
        command.arg(format!("--openarc-port={port}")).arg(format!("--openarc-token={}", self.token));
        command.creation_flags(CREATE_NO_WINDOW);
    }

    /// Waits for the host to connect (a minute at most) and checks its token; then hands the writing end to `writers`
    /// and returns the reading one.
    fn open(self, writers: &std::sync::mpsc::Sender<Box<dyn Write + Send>>) -> Option<Box<dyn Read + Send>> {
        self.listener.set_nonblocking(true).ok()?;
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let stream = loop {
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() > deadline {
                        log::error!("Ladybird did not connect");
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => {
                    log::error!("Ladybird did not connect: {error}");
                    return None;
                }
            }
        };
        stream.set_nonblocking(false).ok()?;
        stream.set_nodelay(true).ok();
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        let mut reading = &stream;
        while line.len() <= self.token.len() {
            if reading.read(&mut byte).ok()? == 0 {
                return None;
            }
            if byte[0] == b'\n' {
                break;
            }
            line.push(byte[0]);
        }
        if line != self.token.as_bytes() {
            log::error!("a process that is not the Ladybird the shell started connected");
            return None;
        }
        stream.set_read_timeout(None).ok()?;
        writers.send(Box::new(stream.try_clone().ok()?)).ok()?;
        Some(Box::new(stream))
    }
}

/// Hands the built-in blocker's lists turned on and the sites where nothing blocks to Ladybird's own blocker.
pub fn set_content_blocker(lists: &[(&str, &str)], sites: &[String]) {
    let lists: serde_json::Map<String, Value> =
        lists.iter().map(|(kind, text)| ((*kind).to_owned(), Value::String((*text).to_owned()))).collect();
    send(json!({ "c": "blocker", "lists": lists, "sites": sites }));
}

/// The pages close with the host, which pauses its downloads as the app quits.
pub fn quit() {
    send(json!({ "c": "quit" }));
}

/// The text of a JSON value as the engines' `evaluate` answers it: strings as they are, other values as JSON, `None`
/// for null.
fn answer_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// Runs `source` as Ladybird's console input in the page and answers its result as JSON text (`None` when the input
/// threw, did not parse or got no answer in 2 seconds).
fn console(page: PageId, source: &str, done: TextDone) {
    let Some(host) = host() else {
        done(None);
        return;
    };
    let id = host.request();
    host.texts.borrow_mut().insert(id, done);
    host.send(json!({ "c": "console", "page": page, "id": id, "source": source }));
}

/// The page's answer to `script` as `{"value": …}` or `{"error": "…"}`, as the Mac's layer gets it
/// (`evaluateRawScript:`): an expression runs inside a wrapper that keeps its value, or its promise's result, in the
/// page as JSON, read back until it settles (5 seconds at most); statements do not parse there and run as they are.
fn evaluate_raw(page: PageId, script: &str, done: TextDone) {
    let Some(host) = host() else {
        done(None);
        return;
    };
    let token = format!("__openArcEvaluation{}", host.request());
    let wrapped = format!(
        "window.{token} = {{ done: false }}; (() => {{ const box = window.{token};\
         const finish = (k, r) => {{ box.done = true; try {{ box.text = JSON.stringify(k === 'value' ? {{ value: r === undefined ? null : r }} : {{ error: String(r && r.message || r) }}); }}\
         catch (e) {{ box.text = JSON.stringify({{ value: String(r) }}); }} }};\
         try {{ Promise.resolve((\n{script}\n)).then((r) => finish('value', r), (e) => finish('error', e)); }} catch (e) {{ finish('error', e); }} }})(); 0"
    );
    let read = format!(
        "(() => {{ const box = window.{token}; if (!box || !box.done) return '__openArcPending__'; delete window.{token}; return box.text; }})()"
    );
    let script = script.to_owned();
    console(
        page,
        &wrapped,
        Box::new(move |answer| {
            if answer.is_some() {
                poll(page, read, std::time::Instant::now() + Duration::from_secs(5), done);
                return;
            }
            console(
                page,
                &script,
                Box::new(move |answer| {
                    let Some(answer) = answer else {
                        done(Some(r#"{"error":"The script threw or did not parse"}"#.to_owned()));
                        return;
                    };
                    let mut value: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
                    // The console describes undefined and the like as {"type": …}.
                    if value.get("type").is_some() {
                        value = Value::Null;
                    }
                    done(Some(json!({ "value": value }).to_string()));
                }),
            );
        }),
    );
}

fn poll(page: PageId, read: String, deadline: std::time::Instant, done: TextDone) {
    let again = read.clone();
    console(
        page,
        &read,
        Box::new(move |answer| {
            let text =
                answer.and_then(|answer| serde_json::from_str::<Value>(&answer).ok()).and_then(|value| match value {
                    Value::String(text) => Some(text),
                    _ => None,
                });
            if let Some(text) = text.filter(|text| text != "__openArcPending__") {
                done(Some(text));
                return;
            }
            if std::time::Instant::now() >= deadline {
                done(None);
                return;
            }
            later(Duration::from_millis(20), move || poll(page, again, deadline, done));
        }),
    );
}

/// Runs `then` on the main thread after `delay`, through the dispatcher's channel.
fn later(delay: Duration, then: impl FnOnce() + 'static) {
    thread_local! {
        static LATER: RefCell<HashMap<u64, Box<dyn FnOnce()>>> = RefCell::new(HashMap::new());
        static NEXT: Cell<u64> = const { Cell::new(0) };
    }
    let id = NEXT.with(|next| {
        next.set(next.get() + 1);
        next.get()
    });
    LATER.with_borrow_mut(|later| later.insert(id, Box::new(then)));
    let sender = replies().0.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        sender.try_send(Reply::Event(json!({ "e": "later", "id": id }))).ok();
    });
    fn run(id: u64) {
        if let Some(then) = LATER.with_borrow_mut(|later| later.remove(&id)) {
            then();
        }
    }
    RUN_LATER.with(|slot| slot.set(Some(run)));
}

thread_local! {
    static RUN_LATER: Cell<Option<fn(u64)>> = const { Cell::new(None) };
}

/// Runs `script` in the page and answers as the engines' `evaluate` does: strings as they are, other values as JSON,
/// `None` for undefined, null, an exception or no answer.
fn evaluate(page: PageId, script: &str, done: TextDone) {
    evaluate_raw(
        page,
        script,
        Box::new(move |json| {
            let value = json.and_then(|json| serde_json::from_str::<Value>(&json).ok());
            done(value.and_then(|value| value.get("value").and_then(answer_text)));
        }),
    );
}

/// Keeps what the page's sign-in fields hold, and whether a form with them was sent, in `window.__openArcSignIn`;
/// answers whether the document has a password field, and its address (the Mac's layer's script).
const SIGN_IN_WATCH: &str = "(() => { const field = (root) => [...(root || document).querySelectorAll('input[type=password]')];\
 const userFor = (pass) => { const inputs = [...(pass.form || document).querySelectorAll('input')];\
   return inputs.slice(0, inputs.indexOf(pass)).reverse().find((i) => i.autocomplete === 'username' || /^(text|email|tel)$/.test(i.type)); };\
 if (!window.__openArcSignIn) { window.__openArcSignIn = { u: '', p: '', submitted: false };\
   const grab = (root) => { const pass = field(root).find((i) => i.value); if (!pass) return false;\
     const user = userFor(pass); const state = window.__openArcSignIn;\
     state.u = user ? user.value : state.u; state.p = pass.value; state.url = location.href; return true; };\
   document.addEventListener('input', () => { grab(); }, true);\
   document.addEventListener('submit', (e) => { if (grab(e.target)) window.__openArcSignIn.submitted = true; }, true);\
   document.addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target && e.target.type === 'password' && grab()) window.__openArcSignIn.submitted = true; }, true);\
   document.addEventListener('click', (e) => { const b = e.target && e.target.closest && e.target.closest('button, input[type=submit]');\
     if (b && grab()) window.__openArcSignIn.submitted = true; }, true); }\
 return JSON.stringify({ form: field().length > 0, url: location.href, state: window.__openArcSignIn }); })()";

/// Looks at the page's sign-in fields: reports a password form once per address, keeps what was typed, hands a sent
/// sign-in over, and looks again each second while the page has a password field or typed one.
fn watch_sign_in(page: PageId) {
    let private = host().is_none_or(|running| running.pages.borrow().get(&page).is_none_or(|state| state.private));
    if private {
        return;
    }
    evaluate(
        page,
        SIGN_IN_WATCH,
        Box::new(move |text| {
            let Some(host) = host() else { return };
            let Some(answer) = text.and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
                if let Some(state) = host.pages.borrow_mut().get_mut(&page) {
                    state.watching = false;
                }
                return;
            };
            let form = answer.get("form").and_then(Value::as_bool).unwrap_or(false);
            let url = answer.get("url").and_then(Value::as_str).unwrap_or_default().to_owned();
            let mut report_form = None;
            let keep_watching;
            {
                let mut pages = host.pages.borrow_mut();
                let Some(state) = pages.get_mut(&page) else { return };
                if let Some(typed) = answer.get("state") {
                    let password = typed.get("p").and_then(Value::as_str).unwrap_or_default();
                    if !password.is_empty() {
                        state.sign_in = Some((
                            typed.get("u").and_then(Value::as_str).unwrap_or_default().to_owned(),
                            password.to_owned(),
                            typed.get("url").and_then(Value::as_str).unwrap_or(&url).to_owned(),
                            typed.get("submitted").and_then(Value::as_bool).unwrap_or(false),
                        ));
                    }
                }
                if form && state.reported_form.as_deref() != Some(&url) {
                    state.reported_form = Some(url.clone());
                    report_form = Some(url.clone());
                }
                keep_watching = form || state.sign_in.is_some();
                state.watching = keep_watching;
            }
            if let Some(url) = report_form {
                host.event(PageEvent::PasswordFormFound { page, frame: String::new(), url });
            }
            report_sign_in(page, false);
            if keep_watching {
                later(Duration::from_secs(1), move || watch_sign_in(page));
            }
        }),
    );
}

/// Hands a sent sign-in to the shell, which asks whether to keep it: one the page marked sent, or with `leaving`, the
/// last one typed into a page that is navigating away.
fn report_sign_in(page: PageId, leaving: bool) {
    let Some(host) = host() else { return };
    let taken = {
        let mut pages = host.pages.borrow_mut();
        let Some(state) = pages.get_mut(&page) else { return };
        match &state.sign_in {
            Some((_, _, _, sent)) if *sent || leaving => {
                state.reported_form = None;
                state.sign_in.take()
            }
            _ => None,
        }
    };
    let Some((username, password, url, sent)) = taken else { return };
    let reset = if sent {
        "(() => { window.__openArcSignIn = { u: '', p: '', submitted: false }; return 1; })()"
    } else {
        "(() => { window.__openArcSignIn = undefined; return 1; })()"
    };
    evaluate(page, reset, Box::new(|_| {}));
    host.event(PageEvent::PasswordSubmitted { page, url, username, password });
}

/// An earlier host used the last focused page, even after a private page closed. Before this
/// host process has seen any private page its only possible owner is the regular Default store.
/// Discard the unreliable page number too, so changing focus cannot split one transfer into two.
fn download_owner(page: PageId, private: Option<bool>, created_private_page: bool) -> Option<(PageId, bool)> {
    match private {
        None if !created_private_page => Some((0, false)),
        Some(private) if page & PAGE_TAG != 0 && page != PAGE_TAG => Some((page, private)),
        _ => None,
    }
}

/// What the host reported, on the main thread.
pub fn dispatch(message: Value, cx: &mut gpui::App) {
    let Some(host) = host() else { return };
    let name = message.get("e").and_then(Value::as_str).unwrap_or_default();
    let page = message.get("page").and_then(Value::as_u64).unwrap_or_default();
    let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let flag = |key: &str| message.get(key).and_then(Value::as_bool).unwrap_or(false);
    let number = |key: &str| message.get(key).and_then(Value::as_f64).unwrap_or_default();
    match name {
        "ready" => {
            // Older hosts silently ignore unknown commands.
            host.history_supported.set(flag("history"));
            host.confirms_close.set(flag("confirms_close"));
            #[cfg(target_os = "linux")]
            {
                host.offscreen.set(flag("offscreen"));
                if crate::platform::is_wayland() && !host.offscreen.get() {
                    log::error!("Ladybird host lacks Wayland support. Update the Linux engine package.");
                    host.send(json!({"c":"quit"}));
                    return;
                }
            }
            log::info!("Ladybird {} is ready", text("version"));
        }
        "later" => {
            if let (Some(run), Some(id)) = (RUN_LATER.with(Cell::get), message.get("id").and_then(Value::as_u64)) {
                run(id);
            }
        }
        "gone" => {
            log::error!("Ladybird's process ended");
            HOST.with_borrow_mut(|slot| *slot = None);
            let pages: Vec<PageId> = host.pages.borrow().keys().copied().collect();
            for page in pages {
                host.event(PageEvent::RenderProcessGone { page, status: 2 });
            }
            let texts: Vec<TextDone> = host.texts.borrow_mut().drain().map(|(_, done)| done).collect();
            for done in texts {
                done(None);
            }
            let pictures: Vec<BytesDone> = host.pictures.borrow_mut().drain().map(|(_, done)| done).collect();
            for done in pictures {
                done(None);
            }
            #[cfg(target_os = "linux")]
            for (_, done) in host.frames.take() {
                done(None);
            }
            if let Some(mut child) = host.child.borrow_mut().take()
                && child.wait().is_ok()
            {
                EXITED_EVENTS.set(Some(host.events.clone()));
                #[cfg(target_os = "linux")]
                openarc_native::PageHolder::engine_ended(PAGE_TAG);
                for page in host.closing.borrow_mut().drain() {
                    host.event(PageEvent::Closed(page));
                }
            }
        }
        "console" | "history" => {
            let id = message.get("id").and_then(Value::as_u64).unwrap_or_default();
            // Taken out first: the answer may run the next console input, which waits here too.
            let done = host.texts.borrow_mut().remove(&id);
            if let Some(done) = done {
                if name == "history" {
                    done(message.get("history").filter(|value| value.is_object()).map(Value::to_string));
                } else {
                    done(message.get("text").and_then(Value::as_str).map(str::to_owned));
                }
            }
        }
        "picture" => {
            let id = message.get("id").and_then(Value::as_u64).unwrap_or_default();
            let done = host.pictures.borrow_mut().remove(&id);
            if let Some(done) = done {
                done(message.get("png").and_then(Value::as_str).and_then(openarc_core::base64::decode));
            }
        }
        "address" => {
            let url = super::ladybird::display_url(text("url"));
            if let Some(state) = host.pages.borrow_mut().get_mut(&page) {
                state.url = url.clone();
            }
            host.event(PageEvent::AddressChanged(page, url));
        }
        "title" => host.event(PageEvent::TitleChanged(page, text("title"))),
        "favicon" => host.event(PageEvent::FaviconChanged(page, text("url"))),
        "loading" => {
            let loading = flag("loading");
            let was_loading =
                host.pages.borrow_mut().get_mut(&page).map(|state| std::mem::replace(&mut state.loading, loading));
            host.event(PageEvent::LoadingChanged {
                page,
                loading,
                can_go_back: flag("back"),
                can_go_forward: flag("forward"),
            });
            match (was_loading, loading) {
                // A sign-in form usually sends itself by navigating; what its fields held goes over first.
                (Some(false), true) => report_sign_in(page, true),
                (Some(true), false) => {
                    watch_sign_in(page);
                    // Pages that build their sign-in form with script get a second look.
                    later(Duration::from_millis(1500), move || {
                        if host_page_idle(page) {
                            watch_sign_in(page);
                        }
                    });
                }
                _ => {}
            }
        }
        "status" => host.event(PageEvent::StatusChanged(page, text("url"))),
        "opened" => {
            let opened = message.get("page").and_then(Value::as_u64).unwrap_or_default();
            let opener = message.get("opener").and_then(Value::as_u64).unwrap_or_default();
            let private = host.pages.borrow().get(&opener).is_some_and(|state| state.private);
            if private {
                crate::userscripts::note_private_page(opened);
            }
            host.pages.borrow_mut().insert(opened, PageState { private, ..PageState::default() });
            host.opened.borrow_mut().push(opened);
            host.event(PageEvent::Opened { opener, page: opened, url: text("url"), foreground: !flag("background") });
        }
        "open" => host.event(PageEvent::OpenRequested {
            opener: message.get("opener").and_then(Value::as_u64).unwrap_or_default(),
            url: text("url"),
            foreground: !flag("background"),
        }),
        "internal_url" => load_url(page, &text("url")),
        "hand_over" => {
            let url = text("url");
            if openarc_core::share::link_id(&url).is_some()
                && !host.pages.borrow().get(&page).is_some_and(|state| !state.private)
            {
                return;
            }
            if let Some(callback) = SIGN_IN.with_borrow(Clone::clone) {
                callback(page, &url);
            }
        }
        "focused" => host.event(PageEvent::Focused(page)),
        // `window.close()` only asks: the page is alive. It stays in `pages` until `closed`, so the windows hear
        // of it if the host ends first.
        "close_requested" if host.confirms_close.get() => host.send(json!({ "c": "close", "page": page })),
        "close_requested" => {
            host.send(json!({ "c": "close", "page": page }));
            host.pages.borrow_mut().remove(&page);
            host.opened.borrow_mut().retain(|opened| *opened != page);
            host.event(PageEvent::Closed(page));
        }
        // The holder goes when the windows' queue reaches this event: `Opened` may still wait there.
        "closed" => {
            host.pages.borrow_mut().remove(&page);
            host.closing.borrow_mut().remove(&page);
            host.opened.borrow_mut().retain(|opened| *opened != page);
            host.event(PageEvent::Closed(page));
        }
        "crashed" => host.event(PageEvent::RenderProcessGone { page, status: number("status") as i32 }),
        "permission" => {
            let prompt = message.get("prompt").and_then(Value::as_u64).unwrap_or_default();
            host.prompts.borrow_mut().insert(prompt, text("key"));
            host.event(PageEvent::PermissionRequested {
                page,
                prompt,
                origin: text("origin"),
                kinds: vec![text("kind")],
            });
        }
        "dialog" => {
            let dialog = message.get("dialog").and_then(Value::as_u64).unwrap_or_default() | PAGE_TAG;
            let kind = match number("kind") as i32 {
                1 => super::PageDialogKind::Confirm,
                2 => super::PageDialogKind::Prompt,
                _ => super::PageDialogKind::Alert,
            };
            host.event(PageEvent::DialogRequested {
                page,
                dialog,
                kind,
                origin: text("origin"),
                message: text("message"),
                default_text: text("default"),
            });
        }
        "dialog_closed" => {
            let dialog = message.get("dialog").and_then(Value::as_u64).unwrap_or_default() | PAGE_TAG;
            host.event(PageEvent::DialogClosed { page, dialog });
        }
        "download" => {
            let private = match message.get("private") {
                None => None,
                Some(Value::Bool(value)) => Some(*value),
                Some(_) => return,
            };
            let Some((page, private)) = download_owner(page, private, host.created_private_page.get()) else { return };
            let profile_path = if private {
                // After the last private window closes there must be no route to a public window.
                if !crate::userscripts::is_private_page(page) {
                    return;
                }
                None
            } else {
                let Some(path) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) else { return };
                Some(path)
            };
            let state = match number("state") as i32 {
                1 => DownloadState::Complete,
                2 => DownloadState::Canceled,
                3 => DownloadState::Interrupted,
                _ => DownloadState::InProgress,
            };
            host.event(PageEvent::DownloadUpdated(Download {
                profile_path,
                page,
                id: (number("id") as u32) | DOWNLOAD_TAG,
                file_name: text("name"),
                url: text("url"),
                path: text("path"),
                received_bytes: number("received") as i64,
                total_bytes: number("total") as i64,
                bytes_per_second: number("speed") as i64,
                state,
                insecure: false,
                harmful: false,
            }));
        }
        "fullscreen" => host.event(PageEvent::FullscreenChanged { page, fullscreen: flag("v") }),
        "find" => host.event(PageEvent::FindResult {
            page,
            matches: number("matches") as i64,
            active: number("active") as i64,
            final_update: true,
        }),
        "media" => {
            let playing = flag("playing");
            host.event(PageEvent::AudibleChanged { page, audible: flag("audible") });
            host.event(PageEvent::MediaChanged {
                page,
                audible: flag("audible"),
                playing,
                paused: !playing,
                video: false,
                title: String::new(),
            });
        }
        "reserved_key" => host.event(PageEvent::ReservedKey(page, number("id") as u32)),
        "context_menu" => host.event(PageEvent::ContextMenu(page, context_menu_params(&message))),
        "select" => {
            let request = number("request") as u64;
            let rows = message
                .get("items")
                .and_then(Value::as_array)
                .map(|items| items.iter().map(select_row).collect())
                .unwrap_or_default();
            crate::ui::window::page_select::show(
                page,
                number("x") as f32,
                number("y") as f32,
                rows,
                Box::new(move |chosen| {
                    send(json!({ "c": "select_answer", "page": page, "request": request, "id": chosen }))
                }),
                cx,
            );
        }
        "file_picker" => choose_files(page, message.get("request").cloned(), flag("multiple"), cx),
        "color_picker" => choose_color(page, message.get("request").cloned(), text("color"), cx),
        "print" => print_page(page, cx),
        "message" => crate::ui::dialogs::alert_then(cx, &text("title"), &text("text"), &["OK"], |_, _| {}),
        "notification" => {
            let id = message.get("id").and_then(Value::as_u64).unwrap_or_default();
            if let Some(replaced) = message.get("replaces").and_then(Value::as_u64) {
                cx.dismiss_system_notification(&format!("ladybird-{replaced}")).detach();
            }
            // The site under the title, as the Mac app's banners show it.
            let site = text("site");
            let body = if site.is_empty() { text("body") } else { format!("{site}\n{}", text("body")) };
            cx.show_system_notification(gpui::SystemNotification {
                tag: format!("ladybird-{id}").into(),
                title: text("title").into(),
                body: body.into(),
                actions: Vec::new(),
                image: None,
            });
        }
        "notification_closed" => {
            let id = message.get("id").and_then(Value::as_u64).unwrap_or_default();
            cx.dismiss_system_notification(&format!("ladybird-{id}")).detach();
        }
        "read_clipboard" => {
            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
            send(json!({ "c": "clipboard_answer", "id": message.get("id"), "text": text }));
        }
        "clipboard_image" => {
            if let Some(png) = message.get("png").and_then(Value::as_str).and_then(openarc_core::base64::decode) {
                let image = gpui::Image::from_bytes(gpui::ImageFormat::PNG, png);
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
            }
        }
        "clipboard" => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text("text"))),
        other => log::debug!("Ladybird reported {other}"),
    }
}

fn host_page_idle(page: PageId) -> bool {
    host().is_some_and(|host| host.pages.borrow().get(&page).is_some_and(|state| !state.loading && !state.watching))
}

/// What the host reported a context menu was asked over, as the Chrome engine reports it.
fn context_menu_params(message: &Value) -> super::ContextMenuParams {
    let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let flag = |key: &str| message.get(key).and_then(Value::as_bool).unwrap_or(false);
    let number = |key: &str| message.get(key).and_then(Value::as_f64).unwrap_or_default() as i32;
    super::ContextMenuParams {
        x: number("x"),
        y: number("y"),
        link_url: text("link_url"),
        src_url: text("src_url"),
        has_image_contents: flag("has_image_contents"),
        media_type: text("media_type"),
        selection_text: text("selection_text"),
        is_editable: flag("is_editable"),
        can_undo: flag("can_undo"),
        can_redo: flag("can_redo"),
        can_cut: flag("can_cut"),
        can_copy: flag("can_copy"),
        can_paste: flag("can_paste"),
        can_select_all: flag("can_select_all"),
        misspelled_word: text("misspelled_word"),
        dictionary_suggestions: message
            .get("dictionary_suggestions")
            .and_then(Value::as_array)
            .map(|words| words.iter().filter_map(|word| word.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        page_url: text("page_url"),
        frame_url: text("page_url"),
        ..super::ContextMenuParams::default()
    }
}

fn select_row(item: &Value) -> crate::ui::window::page_select::SelectRow {
    let flag = |key: &str| item.get(key).and_then(Value::as_bool).unwrap_or(false);
    crate::ui::window::page_select::SelectRow {
        label: item.get("label").or_else(|| item.get("header")).and_then(Value::as_str).unwrap_or_default().to_owned(),
        id: item.get("id").and_then(Value::as_u64).map(|id| id as u32),
        selected: flag("selected"),
        disabled: flag("disabled"),
        indent: flag("indent"),
        separator: flag("separator"),
    }
}

/// Runs `then` with an async context of the window in front, where the shell's dialogs show.
fn in_front_window(cx: &mut gpui::App, then: impl AsyncFnOnce(&mut gpui::AsyncWindowContext) + 'static) {
    let Some(window) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else { return };
    window
        .update(cx, |_, window, cx| {
            window.spawn(cx, async move |cx| then(cx).await).detach();
        })
        .ok();
}

/// A file input's files: the system's file dialog, or where it has none (no portal), a path typed into the shell's
/// prompt.
fn choose_files(page: PageId, request: Option<Value>, multiple: bool, cx: &mut gpui::App) {
    in_front_window(cx, async move |cx| {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple, prompt: None };
        let paths = crate::ui::dialogs::paths::choose(cx, options, "Choose a File", "").await.unwrap_or_default();
        let paths: Vec<String> = paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
        send(json!({ "c": "files", "page": page, "request": request, "paths": paths }));
    });
}

/// A colour input's colour, as `#rrggbb` in the shell's prompt, starting from the input's.
fn choose_color(page: PageId, request: Option<Value>, current: String, cx: &mut gpui::App) {
    in_front_window(cx, async move |cx| {
        let color = crate::ui::dialogs::prompt(cx, "Choose a Colour", &current).await;
        send(json!({ "c": "color", "page": page, "request": request, "color": color.unwrap_or_default() }));
    });
}

/// Prints the page as Ladybird draws it whole, as the Mac app's Ladybird tabs do: a PDF of it in the download folder,
/// which the system's viewer opens to print.
fn print_page(page: PageId, cx: &mut gpui::App) {
    let title =
        host().and_then(|host| host.pages.borrow().get(&page).map(|state| state.url.clone())).unwrap_or_default();
    let folder = download_folder();
    let (sender, receiver) = async_channel::bounded::<Option<Vec<u8>>>(1);
    picture(
        page,
        true,
        [0., 0., 1., 1.],
        0.,
        Box::new(move |png| {
            sender.try_send(png).ok();
        }),
    );
    cx.spawn(async move |cx| {
        let Ok(Some(png)) = receiver.recv().await else {
            log::warn!("Ladybird drew no picture of the page to print");
            return;
        };
        let name = print_file_name(&title);
        let path = folder.join(name);
        match pdf_of_png(&png).map(|pdf| std::fs::write(&path, pdf)) {
            // Under the control file (a check driving the shell) the PDF stays in the download folder: opened, it
            // would go to the person's own PDF viewer and take the front from the window under test.
            Some(Ok(())) if std::env::var_os("OPENARC_SHELL_CONTROL").is_some() => {
                log::info!("printed {}", path.display());
            }
            Some(Ok(())) => {
                cx.update(|cx| cx.open_with_system(&path));
            }
            _ => log::warn!("cannot write {}", path.display()),
        }
    })
    .detach();
}

/// The PDF's name: the page's host, else "Page", and the time, so prints never replace each other.
fn print_file_name(url: &str) -> String {
    let host = url.split("://").nth(1).and_then(|rest| rest.split(['/', '?', '#', ':']).next()).unwrap_or_default();
    let host: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{} {stamp}.pdf", if host.is_empty() { "Page" } else { &host })
}

/// A one-page PDF of a PNG picture, its pixels at 96 per inch.
fn pdf_of_png(png: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgb8();
    let (width, height) = image.dimensions();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&image).ok()?;
    let (page_width, page_height) = (width as f64 * 0.75, height as f64 * 0.75);
    let content = format!("q {page_width:.2} 0 0 {page_height:.2} 0 0 cm /Im0 Do Q");
    let mut pdf: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |pdf: &mut Vec<u8>, body: &[u8]| {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    };
    object(&mut pdf, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut pdf, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    object(
        &mut pdf,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_width:.2} {page_height:.2}] \
             /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        )
        .as_bytes(),
    );
    let mut image_object = format!(
        "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        jpeg.len()
    )
    .into_bytes();
    image_object.extend_from_slice(&jpeg);
    image_object.extend_from_slice(b"\nendstream");
    object(&mut pdf, &image_object);
    object(&mut pdf, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes());
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for offset in &offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes(),
    );
    Some(pdf)
}

/// Loads `url` in the page: the app's openarc:// pages come from the shell, Ladybird's settings from Ladybird.
fn load_url(page: PageId, url: &str) {
    if let Some(command) = load_command(page, url) {
        send(command);
    }
}

/// The command that loads `url` in `page`; `None` when the address goes elsewhere (the passwords page's link opens
/// Settings).
fn load_command(page: PageId, url: &str) -> Option<Value> {
    // Only the host's explicit hand_over carries a user gesture and its source page.
    if openarc_core::share::link_id(url).is_some() {
        return None;
    }
    let url = super::ladybird::document_url(url);
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("openarc://") || lower.starts_with("chrome://") {
        let host_name = lower.split("://").nth(1).unwrap_or_default().split(['/', '?', '#']).next().unwrap_or_default();
        // Ladybird's own pages for its settings and the like show under openarc://.
        if ["settings", "about", "newtab", "support"].contains(&host_name) {
            return Some(json!({ "c": "about", "page": page, "url": format!("about:{host_name}") }));
        }
        // The passwords page's Open Settings link opens Settings ▸ Passwords instead.
        return match super::ladybird::app_page(url) {
            super::ladybird::SchemePage::Html(_, html) => {
                Some(json!({ "c": "html", "page": page, "url": url, "html": html }))
            }
            super::ladybird::SchemePage::Taken => None,
        };
    }
    Some(json!({ "c": "load", "page": page, "url": url }))
}

/// Embed the resolved document in the create command. Other commands
/// (such as Ladybird's settings) need the page to exist first.
fn initial_load(create: &mut Value, page: PageId, url: &str) -> Option<Value> {
    let load = load_command(page, url)?;
    match load["c"].as_str() {
        Some("load" | "html") => {
            create["url"] = load["url"].clone();
            if let Some(html) = load.get("html") {
                create["html"] = html.clone();
            }
            None
        }
        _ => Some(load),
    }
}

/// The engine the windows hold for Ladybird's pages on Linux.
pub struct LadybirdHostEngine;

impl LadybirdHostEngine {
    fn create(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool, private: bool) -> Option<PageId> {
        let host = host()?;
        if private {
            host.created_private_page.set(true);
        }
        let page = PAGE_TAG | (host.next_page.get() + 1);
        host.next_page.set(host.next_page.get() + 1);
        host.pages.borrow_mut().insert(page, PageState { private, ..PageState::default() });
        let mut command = json!({
            "c": "create",
            "page": page,
            "parent": parent as usize as u64,
            "w": size.0.max(1),
            "h": size.1.max(1),
            "hidden": hidden,
            "private": private,
        });
        let follow_up = initial_load(&mut command, page, url);
        host.send(command);
        if let Some(other) = follow_up {
            host.send(other);
        }
        Some(page)
    }
}

impl PageEngine for LadybirdHostEngine {
    fn name(&self) -> &'static str {
        "ladybird"
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        self.create(parent, size, url, hidden, false)
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        let page = self.create(parent, (800, 600), url, hidden, true)?;
        crate::userscripts::note_private_page(page);
        Some(page)
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    /// Kept for `scripts_after_load`: Ladybird has no hook as a document starts.
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        super::ladybird::set_document_scripts(provider);
    }

    fn load(&self, page: PageId, url: &str) {
        load_url(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        let name = match command {
            PageCommand::Back => "back",
            PageCommand::Forward => "forward",
            PageCommand::Reload => "reload",
            PageCommand::Stop => "stop",
        };
        send(json!({ "c": name, "page": page }));
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        send(json!({ "c": "hidden", "page": page, "v": hidden }));
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        send(json!({ "c": "focus", "page": page, "v": focus }));
    }

    /// The page's window fills its holder, in device pixels.
    fn set_bounds(&self, page: PageId, (x, y, width, height): (i32, i32, i32, i32)) {
        send(json!({ "c": "bounds", "page": page, "x": x, "y": y, "w": width, "h": height }));
    }

    #[cfg(target_os = "linux")]
    fn set_device_scale(&self, page: PageId, scale: f32) {
        send(json!({ "c": "scale", "page": page, "v": scale }));
    }

    #[cfg(target_os = "linux")]
    fn request_frame(&self, page: PageId, done: FrameDone) {
        let Some(host) = host().filter(|host| host.offscreen.get()) else {
            return done(None);
        };
        let id = host.request();
        host.frames.borrow_mut().insert(id, done);
        host.send(json!({ "c": "frame", "page": page, "id": id }));
    }

    #[cfg(target_os = "linux")]
    fn page_input(&self, page: PageId, input: &PageInput) {
        send(json!({
            "c": "page_input", "page": page, "kind": input.kind, "x": input.x, "y": input.y,
            "dx": input.dx, "dy": input.dy, "button": input.button, "clicks": input.clicks,
            "mods": input.modifiers, "key": input.key_code, "text": input.text,
        }));
    }

    fn close(&self, page: PageId) {
        if let Some(host) = host() {
            host.send(json!({ "c": "close", "page": page }));
            host.pages.borrow_mut().remove(&page);
            host.opened.borrow_mut().retain(|opened| *opened != page);
            host.closing.borrow_mut().insert(page);
        } else {
            EXITED_EVENTS.with_borrow(|events| {
                if let Some(events) = events {
                    events.try_send(PageEvent::Closed(page)).ok();
                }
            });
        }
    }

    /// A page Ladybird opened gets its window once the shell gives it a place.
    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        let Some(host) = host() else { return false };
        host.opened.borrow_mut().retain(|opened| *opened != page);
        host.send(json!({ "c": "attach", "page": page, "parent": parent as usize as u64 }));
        true
    }

    fn replace_page_shortcuts(&self, reserved: &[(gpui::Keystroke, u32)], unhandled: &[(gpui::Keystroke, u32)]) {
        fn keys(strokes: &[(gpui::Keystroke, u32)]) -> Vec<Value> {
            strokes
                .iter()
                .map(|(keystroke, id)| {
                    let modifiers = &keystroke.modifiers;
                    let bits = u32::from(modifiers.control)
                        | (u32::from(modifiers.alt) << 1)
                        | (u32::from(modifiers.shift) << 2)
                        | (u32::from(modifiers.platform) << 3);
                    json!({ "key": keystroke.key, "mods": bits, "id": id })
                })
                .collect()
        }
        // Legacy hosts ignore the extra list and never preempt a shortcut belonging to the site.
        let command = json!({ "c": "reserve", "keys": keys(reserved), "unhandled": keys(unhandled) });
        send(command.clone());
        SHORTCUTS.set(Some(command));
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        send(json!({ "c": "find", "page": page, "text": text, "forward": forward, "next": find_next }));
    }

    fn stop_finding(&self, page: PageId) {
        send(json!({ "c": "stop_finding", "page": page }));
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        evaluate(page, script, done);
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        picture(page, false, [0., 0., 1., 1.], pixel_width, done);
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        picture(page, false, fraction, 0., done);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        send(json!({ "c": "mute", "page": page, "v": muted }));
    }

    /// Ladybird reports no media sessions; a page's players are driven by script.
    fn control_media(&self, page: PageId, action: MediaAction) {
        let script = match action.name() {
            "play" => "document.querySelectorAll('video, audio').forEach((m) => m.play())",
            "pause" => "document.querySelectorAll('video, audio').forEach((m) => m.pause())",
            _ => return,
        };
        evaluate(page, script, Box::new(|_| {}));
    }

    fn exit_fullscreen(&self, page: PageId) {
        send(json!({ "c": "exit_fullscreen", "page": page }));
    }

    /// Ladybird's prompts carry its pages' tag; the answer holds for the site until quit.
    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        let key = host().and_then(|host| host.prompts.borrow_mut().remove(&prompt)).unwrap_or_default();
        let answer = match allowed {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        };
        send(json!({ "c": "permission", "prompt": prompt, "answer": answer, "key": key }));
    }

    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        send(json!({ "c": "dialog", "dialog": dialog & !PAGE_TAG, "ok": accepted, "text": text.unwrap_or_default() }));
    }

    fn cancel_download(&self, id: u32) {
        send(json!({ "c": "cancel_download", "id": id & !DOWNLOAD_TAG }));
    }

    /// Fills a saved sign-in into the main frame while it is still on the sign-in's site, as typing would.
    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        if !frame.is_empty() {
            return;
        }
        let json = |text: &str| Value::String(text.to_owned()).to_string();
        let script = format!(
            "((origin, u, p) => {{ if (location.origin !== origin) return false;\
             const pass = [...document.querySelectorAll('input[type=password]')].find((i) => !i.disabled); if (!pass) return false;\
             const inputs = [...(pass.form || document).querySelectorAll('input')];\
             const user = inputs.slice(0, inputs.indexOf(pass)).reverse().find((i) => i.autocomplete === 'username' || /^(text|email|tel)$/.test(i.type));\
             const set = (el, v) => {{ el.focus(); el.value = v; el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); }};\
             if (user && u) set(user, u); set(pass, p); return true; }})({}, {}, {})",
            json(url_prefix),
            json(username),
            json(password)
        );
        evaluate(page, &script, Box::new(|_| {}));
    }

    /// The methods the agent socket and page tools use: `Runtime.evaluate`, `Page.captureScreenshot` (with
    /// `captureBeyondViewport`, the whole page as Ladybird draws it), `Page.getNavigationHistory`, `Page.reload` and
    /// the input methods, which reach the page as events of its own window.
    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let params: Value = serde_json::from_str(params).unwrap_or_else(|_| json!({}));
        match method {
            "Runtime.evaluate" => {
                let Some(expression) = params.get("expression").and_then(Value::as_str) else {
                    done(None);
                    return;
                };
                evaluate_raw(
                    page,
                    expression,
                    Box::new(move |json| {
                        let value = json.and_then(|json| serde_json::from_str::<Value>(&json).ok());
                        let answer = match value {
                            Some(value) if value.get("error").is_some() => {
                                let message = answer_text(&value["error"]).unwrap_or_default();
                                json!({ "exceptionDetails": { "text": message, "exception": { "description": message } } })
                            }
                            Some(value) => {
                                let result = value.get("value").cloned().unwrap_or(Value::Null);
                                let kind = match &result {
                                    Value::String(_) => "string",
                                    Value::Number(_) => "number",
                                    Value::Bool(_) => "boolean",
                                    _ => "object",
                                };
                                json!({ "result": { "type": kind, "value": result } })
                            }
                            None => {
                                json!({ "exceptionDetails": { "text": "No answer", "exception": { "description": "No answer" } } })
                            }
                        };
                        done(Some(answer.to_string()));
                    }),
                );
            }
            "Page.captureScreenshot" => {
                let full = params.get("captureBeyondViewport").and_then(Value::as_bool).unwrap_or(false);
                picture(
                    page,
                    full,
                    [0., 0., 1., 1.],
                    0.,
                    Box::new(move |png| {
                        done(png.map(|png| json!({ "data": openarc_core::base64::encode(&png) }).to_string()));
                    }),
                );
            }
            "Page.getNavigationHistory" => {
                let Some(host) = host().filter(|host| host.history_supported.get()) else {
                    done(None);
                    return;
                };
                let id = host.request();
                host.texts.borrow_mut().insert(id, done);
                host.send(json!({ "c": "history", "page": page, "id": id }));
            }
            "Page.reload" => {
                let nocache = params.get("ignoreCache").and_then(Value::as_bool).unwrap_or(false);
                send(json!({ "c": "reload", "page": page, "nocache": nocache }));
                done(Some("{}".to_owned()));
            }
            "Input.dispatchMouseEvent" | "Input.dispatchKeyEvent" | "Input.insertText" => {
                send(json!({ "c": "input", "page": page, "method": method, "params": params }));
                done(Some("{}".to_owned()));
            }
            _ => done(None),
        }
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        send(json!({ "c": "reload", "page": page, "nocache": true }));
    }

    /// What the shell's context menu chose over a Ladybird page.
    fn context_command(&self, page: PageId, command: &str, argument: &str, _point: (i32, i32)) {
        send(json!({ "c": "context", "page": page, "command": command, "argument": argument }));
    }

    /// Ladybird's own DevTools, which speak Firefox's protocol: Firefox opens on the page, or the shell says where to
    /// connect from it.
    fn show_devtools(&self, page: PageId, _panel: Option<&str>) {
        send(json!({ "c": "devtools", "page": page }));
    }

    /// The page as Ladybird draws it whole, in a PDF the system's viewer prints.
    fn print(&self, page: PageId) {
        // The main thread's dispatcher has the app to write and open the file with.
        replies().0.try_send(Reply::Event(json!({ "e": "print", "page": page }))).ok();
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        host().and_then(|host| host.pages.borrow().get(&page).map(|state| state.zoom_level)).unwrap_or_default()
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        if let Some(host) = host()
            && let Some(state) = host.pages.borrow_mut().get_mut(&page)
        {
            state.zoom_level = level;
        }
        send(json!({ "c": "zoom", "page": page, "level": level }));
    }

    fn quit(&self) {
        quit();
    }
}

/// A picture of the page as PNG: its frame (`fraction` of it, `pixel_width` wide, 0 for its own size), or with `full`
/// its whole content as Ladybird draws it.
fn picture(page: PageId, full: bool, fraction: [f64; 4], pixel_width: f64, done: BytesDone) {
    let Some(host) = host() else {
        done(None);
        return;
    };
    let id = host.request();
    host.pictures.borrow_mut().insert(id, done);
    host.send(
        json!({ "c": "picture", "page": page, "id": id, "full": full, "fraction": fraction, "width": pixel_width }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn frame_stream_is_binary_safe_and_length_checked() {
        let mut stream = &b"\n\0\xff\x80{}\n"[..];
        let header = json!({"id":5,"w":1,"h":1});
        let Reply::Frame(5, Some(frame)) = read_frame(&header, &mut stream).unwrap() else { panic!() };
        assert_eq!(frame.bgra.as_ref(), [10, 0, 255, 128]);
        assert_eq!(stream, b"{}\n");
        assert!(matches!(read_frame(&json!({"id":6}), &mut stream), Ok(Reply::Frame(6, None))));
        for bad in [json!({"id":1,"w":0,"h":2}), json!({"id":2,"w":u32::MAX,"h":2}), json!({"id":3,"w":1})] {
            assert!(read_frame(&bad, &mut stream).is_err());
        }
        assert_eq!(stream, b"{}\n");
        assert!(read_frame(&header, &mut stream).is_err());
    }

    #[test]
    fn new_tabs_use_the_same_history_document_as_existing_tabs() {
        for url in ["openarc://history/", "chrome://history", "https://example.test/"] {
            let mut create = json!({"c":"create", "page":1});
            assert!(initial_load(&mut create, 1, url).is_none());
            assert_eq!(create["url"], super::super::ladybird::document_url(url));
            assert!(create.get("html").is_none());
        }
        let mut create = json!({"c":"create", "page":1});
        assert_eq!(initial_load(&mut create, 1, "openarc://settings/").unwrap()["c"], "about");
        assert!(create.get("url").is_none());
    }

    #[test]
    fn a_restarted_host_gets_only_the_current_shortcuts_in_their_original_pass() {
        let reserved = [(gpui::Keystroke::parse("ctrl-shift-2").unwrap(), 1)];
        let unhandled = [(gpui::Keystroke::parse("ctrl-alt-n").unwrap(), 2)];
        LadybirdHostEngine.replace_page_shortcuts(&reserved, &unhandled);
        let command = SHORTCUTS.with_borrow(Clone::clone).unwrap();
        assert_eq!(command["keys"], json!([{ "key": "2", "mods": 5, "id": 1 }]));
        assert_eq!(command["unhandled"], json!([{ "key": "n", "mods": 3, "id": 2 }]));
        LadybirdHostEngine.replace_page_shortcuts(&[], &[]);
        assert_eq!(SHORTCUTS.take().unwrap(), json!({ "c": "reserve", "keys": [], "unhandled": [] }));
    }

    #[test]
    fn the_apps_pages_come_from_the_shell() {
        let page = PAGE_TAG | 1;
        let load = load_command(page, "https://example.com/").unwrap();
        assert_eq!(load["c"], "load");
        let settings = load_command(page, "openarc://settings").unwrap();
        assert_eq!(settings["c"], "about");
        assert_eq!(settings["url"], "about:settings");
        assert!(load_command(page, "openarc://share/AbCdEf1234").is_none());
        let easel = load_command(page, "openarc://easel/E1").unwrap();
        assert_eq!(easel["c"], "html");
        assert!(easel["html"].as_str().unwrap().contains("<title>Easel</title>"));
    }

    #[test]
    fn a_legacy_host_can_report_only_the_regular_store_before_its_first_private_page() {
        let a = PAGE_TAG | 3;
        let b = PAGE_TAG | 4;
        assert_eq!(download_owner(a, None, false), Some((0, false)));
        assert_eq!(download_owner(b, None, false), Some((0, false)));
        assert_eq!(download_owner(b, None, true), None);
        assert_eq!(download_owner(0, None, true), None);
    }

    #[test]
    fn downloads_keep_the_explicit_page_and_privacy_even_after_the_view_closes() {
        let a = PAGE_TAG | 3;
        let b = PAGE_TAG | 4;
        assert_eq!(download_owner(a, Some(true), true), Some((a, true)));
        assert_eq!(download_owner(b, Some(false), true), Some((b, false)));
        assert_eq!(download_owner(0, Some(true), true), None);
        assert_eq!(download_owner(PAGE_TAG, Some(false), false), None);
    }

    #[test]
    fn answers_values_as_the_engines_do() {
        assert_eq!(answer_text(&json!("text")), Some("text".to_owned()));
        assert_eq!(answer_text(&json!(3)), Some("3".to_owned()));
        assert_eq!(answer_text(&json!({ "a": 1 })), Some("{\"a\":1}".to_owned()));
        assert_eq!(answer_text(&Value::Null), None);
    }
}
