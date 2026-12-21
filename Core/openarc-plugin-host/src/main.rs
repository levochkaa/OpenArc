//! The browser starts QuickJS inside its platform sandbox. Unix uses descriptor 3, Windows uses
//! private pipes after verifying LPAC. Both speak newline-delimited JSON. The host has
//! no network, file or process API: QuickJS gets only the SDK in `prelude.js`, which turns every call into a
//! request the browser checks against the plugin's manifest. A script that runs one job for more than five
//! seconds is interrupted; memory is capped.

// LPAC cannot initialize the console subsystem (STATUS_DLL_INIT_FAILED), even with
// CREATE_NO_WINDOW. Explicit standard handles still work with the Windows subsystem.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(unix)]
use std::os::fd::FromRawFd;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::File,
    io::Write,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use rquickjs::{CatchResultExt, Context, Ctx, Function, Runtime};

#[cfg(target_os = "linux")]
mod linux;
mod repl;
#[cfg(windows)]
#[path = "../../../Desktop/openarc-native/src/plugin_sandbox/token.rs"]
mod token;
mod transport;
#[cfg(any(windows, test))]
mod windows;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::run(std::env::args_os().skip(1))
}

const PRELUDE: &str = include_str!("prelude.js");
#[cfg(unix)]
const CHANNEL_FD: i32 = 3;
/// The longest one job may run before it is stopped.
const JOB_LIMIT: Duration = Duration::from_secs(5);
/// The longest line either side may send.
const LINE_LIMIT: usize = 8 << 20;

#[cfg(unix)]
struct Options {
    main: String,
    #[cfg(target_os = "linux")]
    folder: String,
    memory_mb: usize,
}

#[cfg(unix)]
fn options() -> Result<Options, String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| arguments.iter().position(|a| a == flag).and_then(|i| arguments.get(i + 1)).cloned();
    // An older host must reject Linux launches, even before the channel handshake.
    #[cfg(target_os = "linux")]
    let (folder, main) = (
        value("--linux-folder").ok_or("missing plugin folder")?,
        value("--linux-entry").ok_or("missing plugin entry")?,
    );
    #[cfg(not(target_os = "linux"))]
    let main = value("--main").ok_or("usage: openarc-plugin-host --main <file> [--memory-mb N]")?;
    let memory_mb = value("--memory-mb").and_then(|text| text.parse().ok()).unwrap_or(128usize).clamp(16, 1024);
    Ok(Options {
        main,
        memory_mb,
        #[cfg(target_os = "linux")]
        folder,
    })
}

fn now_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn report(ctx: &Ctx<'_>, writer: &Rc<RefCell<File>>, what: &str, error: rquickjs::CaughtError<'_>) {
    let _ = ctx;
    let line = serde_json::json!({ "log": format!("{what}: {error}"), "level": "error" }).to_string();
    let _ = writeln!(writer.borrow_mut(), "{line}");
}

#[cfg(unix)]
fn main() {
    #[cfg(target_os = "linux")]
    linux::prepare();
    if std::env::args().nth(1).as_deref() == Some("--agent-repl") {
        // SAFETY: like the plugin channel below, the browser owns the other end.
        let channel = unsafe { File::from_raw_fd(CHANNEL_FD) };
        let _ = repl::run(channel);
        return;
    }
    let options = match options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    #[cfg(target_os = "linux")]
    let source = linux::read_main(&options.folder, &options.main);
    #[cfg(not(target_os = "linux"))]
    let source = std::fs::read_to_string(&options.main);
    let source = match source {
        Ok(source) => source,
        Err(error) => {
            eprintln!("can't read {}: {error}", options.main);
            std::process::exit(2);
        }
    };
    // SAFETY: the browser hands the channel over as descriptor 3 and nothing else in this process owns it.
    let channel = unsafe { File::from_raw_fd(CHANNEL_FD) };
    let reader = match channel.try_clone() {
        Ok(reader) => reader,
        Err(error) => {
            eprintln!("descriptor 3 isn't the browser's channel: {error}");
            std::process::exit(2);
        }
    };
    run_plugin(reader, channel, source, options.memory_mb);
}

fn run_plugin(reader: File, channel: File, source: String, memory_mb: usize) {
    #[cfg(target_os = "linux")]
    let reader_fd = std::os::fd::AsRawFd::as_raw_fd(&reader);
    let writer = Rc::new(RefCell::new(channel));

    // Lines from the browser, read on their own thread; `None` when the channel closes.
    #[cfg(windows)]
    let (lines_in, lines) = mpsc::sync_channel::<Option<String>>(1);
    // Unix still writes from the browser's UI thread. Keep draining the socket
    // while QuickJS is running a command so that a burst of replies cannot block it.
    #[cfg(unix)]
    let (lines_in, lines) = mpsc::channel::<Option<String>>();
    #[cfg(target_os = "linux")]
    let (reader_started, started) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        // Finish libc and Rust thread initialization before TSYNC removes startup-only syscalls.
        #[cfg(target_os = "linux")]
        reader_started.send(()).unwrap();
        transport::read_messages(reader, |line| lines_in.send(line).is_ok());
    });

    #[cfg(target_os = "linux")]
    if started.recv().is_err()
        || !linux::confine(reader_fd)
        || writer.borrow_mut().write_all(b"openarc-seccomp-v1\n").is_err()
    {
        std::process::exit(2);
    }

    let runtime = Runtime::new().expect("QuickJS starts");
    runtime.set_memory_limit(memory_mb << 20);
    runtime.set_max_stack_size(1 << 20);
    let started = Instant::now();
    // When the running job began, in ms since `started`; 0 while idle.
    let job_began = Arc::new(AtomicU64::new(0));
    {
        let job_began = job_began.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let began = job_began.load(Ordering::Relaxed);
            began != 0 && now_ms(started).saturating_sub(began) > JOB_LIMIT.as_millis() as u64
        })));
    }
    let context = Context::full(&runtime).expect("QuickJS makes a context");
    // Timer id → when it is due.
    let timers: Rc<RefCell<BTreeMap<u64, Instant>>> = Rc::new(RefCell::new(BTreeMap::new()));

    let begin = |job_began: &AtomicU64| job_began.store(now_ms(started).max(1), Ordering::Relaxed);
    let end = |job_began: &AtomicU64| job_began.store(0, Ordering::Relaxed);

    let loaded = context.with(|ctx| {
        let globals = ctx.globals();
        let send_writer = writer.clone();
        let send = Function::new(ctx.clone(), move |line: String| {
            let _ = transport::write_message(&mut *send_writer.borrow_mut(), &line);
        })
        .expect("send");
        let arm_timers = timers.clone();
        let arm = Function::new(ctx.clone(), move |id: f64, ms: f64| {
            let delay = Duration::from_millis(ms.clamp(0.0, 86_400_000.0) as u64);
            arm_timers.borrow_mut().insert(id as u64, Instant::now() + delay);
        })
        .expect("timer");
        let clear_timers = timers.clone();
        let clear = Function::new(ctx.clone(), move |id: f64| {
            clear_timers.borrow_mut().remove(&(id as u64));
        })
        .expect("clear");
        globals.set("__host_send", send).expect("globals");
        globals.set("__host_timer", arm).expect("globals");
        globals.set("__host_clear", clear).expect("globals");
        begin(&job_began);
        let prelude = ctx.eval::<(), _>(PRELUDE).catch(&ctx);
        if let Err(error) = prelude {
            report(&ctx, &writer, "the SDK didn't load", error);
            end(&job_began);
            return false;
        }
        let main = ctx.eval::<(), _>(source.as_str()).catch(&ctx);
        if let Err(error) = main {
            report(&ctx, &writer, "the plugin's main threw", error);
            end(&job_began);
            return false;
        }
        let ready: Function = ctx.globals().get("__openarc_ready").expect("SDK");
        let _ = ready.call::<_, ()>(());
        end(&job_began);
        true
    });
    if !loaded {
        std::process::exit(1);
    }

    loop {
        // Promise jobs first, under the job limit; a job that throws is reported and the rest still run.
        context.with(|ctx| {
            loop {
                begin(&job_began);
                let drained = ctx.drain_jobs();
                end(&job_began);
                match drained {
                    Ok(()) => break,
                    Err(error) => {
                        let line = serde_json::json!({ "log": format!("a job threw: {error}"), "level": "error" });
                        let _ = writeln!(writer.borrow_mut(), "{line}");
                    }
                }
            }
        });
        let next_timer = timers.borrow().values().min().copied();
        let wait = next_timer.map_or(Duration::from_secs(3600), |due| due.saturating_duration_since(Instant::now()));
        match lines.recv_timeout(wait) {
            Ok(Some(line)) => context.with(|ctx| {
                let receive: Function = ctx.globals().get("__openarc_receive").expect("SDK");
                begin(&job_began);
                if let Err(error) = receive.call::<_, ()>((line,)).catch(&ctx) {
                    report(&ctx, &writer, "a message failed", error);
                }
                end(&job_began);
            }),
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        let due: Vec<u64> = timers.borrow().iter().filter(|(_, at)| **at <= now).map(|(id, _)| *id).collect();
        for id in due {
            timers.borrow_mut().remove(&id);
            context.with(|ctx| {
                let fire: Function = ctx.globals().get("__openarc_timer").expect("SDK");
                begin(&job_began);
                if let Err(error) = fire.call::<_, ()>((id as f64,)).catch(&ctx) {
                    report(&ctx, &writer, "a timer failed", error);
                }
                end(&job_began);
            });
        }
    }
}
