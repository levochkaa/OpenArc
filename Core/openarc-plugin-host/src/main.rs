//! `openarc-plugin-host --main <file> [--memory-mb N]`: runs one plugin's main in QuickJS. The browser starts it
//! inside its platform's sandbox with the channel on descriptor 3, newline-delimited JSON both ways. The host has
//! no network, file or process API: QuickJS gets only the SDK in `prelude.js`, which turns every call into a
//! request the browser checks against the plugin's manifest. A script that runs one job for more than five
//! seconds is interrupted; memory is capped.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::FromRawFd;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rquickjs::{CatchResultExt, Context, Ctx, Function, Runtime};

#[cfg(target_os = "linux")]
mod linux;

const PRELUDE: &str = include_str!("prelude.js");
const CHANNEL_FD: i32 = 3;
/// The longest one job may run before it is stopped.
const JOB_LIMIT: Duration = Duration::from_secs(5);
/// The longest line either side may send.
const LINE_LIMIT: usize = 8 << 20;

struct Options {
    main: String,
    #[cfg(target_os = "linux")]
    folder: String,
    memory_mb: usize,
}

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

/// Count the newline against the limit. Discard the rest of an oversized line without buffering
/// it or treating its tail as the next command. As with read_line, EOF may end the last message.
fn next_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    loop {
        let mut bytes = Vec::new();
        // Vec may double its capacity on a short socket read. Above half the limit, reserve
        // the remainder exactly so even a fragmented message never requests a larger buffer.
        let half = (LINE_LIMIT / 2) as u64;
        if reader.take(half).read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        if bytes.len() == LINE_LIMIT / 2 && !bytes.ends_with(b"\n") {
            bytes.reserve_exact(LINE_LIMIT - bytes.len());
            reader.take(half).read_until(b'\n', &mut bytes)?;
            if bytes.len() == LINE_LIMIT && !bytes.ends_with(b"\n") && reader.skip_until(b'\n')? != 0 {
                continue;
            }
        }
        let line = std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        return Ok(Some(line.trim_end().to_owned()));
    }
}

fn now_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn report(ctx: &Ctx<'_>, writer: &Rc<RefCell<File>>, what: &str, error: rquickjs::CaughtError<'_>) {
    let _ = ctx;
    let line = serde_json::json!({ "log": format!("{what}: {error}"), "level": "error" }).to_string();
    let _ = writeln!(writer.borrow_mut(), "{line}");
}

fn main() {
    #[cfg(target_os = "linux")]
    linux::prepare();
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
    #[cfg(target_os = "linux")]
    let reader_fd = std::os::fd::AsRawFd::as_raw_fd(&reader);
    let writer = Rc::new(RefCell::new(channel));

    // Lines from the browser, read on their own thread; `None` when the channel closes.
    let (lines_in, lines) = mpsc::channel::<Option<String>>();
    #[cfg(target_os = "linux")]
    let (reader_started, started) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        // Finish libc and Rust thread initialization before TSYNC removes startup-only syscalls.
        #[cfg(target_os = "linux")]
        reader_started.send(()).unwrap();
        let mut reader = BufReader::new(reader);
        while let Ok(Some(line)) = next_message(&mut reader) {
            if lines_in.send(Some(line)).is_err() {
                return;
            }
        }
        let _ = lines_in.send(None);
    });

    #[cfg(target_os = "linux")]
    if started.recv().is_err()
        || !linux::confine(reader_fd)
        || writer.borrow_mut().write_all(b"openarc-seccomp-v1\n").is_err()
    {
        std::process::exit(2);
    }

    let runtime = Runtime::new().expect("QuickJS starts");
    runtime.set_memory_limit(options.memory_mb << 20);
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
            if line.len() <= LINE_LIMIT {
                let mut writer = send_writer.borrow_mut();
                let _ = writer.write_all(line.as_bytes());
                let _ = writer.write_all(b"\n");
            }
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
        end(&job_began);
        if let Err(error) = main {
            report(&ctx, &writer, "the plugin's main threw", error);
            return false;
        }
        let ready: Function = ctx.globals().get("__openarc_ready").expect("SDK");
        let _ = ready.call::<_, ()>(());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_counts_bytes_including_lf_and_preserves_the_last_line_at_eof() {
        for ending in ["", "\n"] {
            let mut bytes = vec![b'x'; LINE_LIMIT - ending.len()];
            bytes.extend_from_slice(ending.as_bytes());
            let mut input = bytes.as_slice();
            assert_eq!(next_message(&mut input).unwrap().unwrap().len(), LINE_LIMIT - ending.len());
            assert_eq!(next_message(&mut input).unwrap(), None);
        }
        let mut invalid = b"\xff\n".as_slice();
        assert_eq!(next_message(&mut invalid).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(next_message(&mut vec![b'x'; LINE_LIMIT + 1].as_slice()).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn oversized_messages_are_discarded_through_the_delimiter_on_a_socket() {
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        let (mut sender, peer) = UnixStream::pair().unwrap();
        let timeout = Some(Duration::from_secs(5));
        sender.set_write_timeout(timeout).unwrap();
        peer.set_read_timeout(timeout).unwrap();
        let writer = std::thread::spawn(move || {
            sender.write_all(&vec![b' '; LINE_LIMIT]).unwrap();
            sender.write_all(b"\n").unwrap();
            // Splitting at the limit bisects a UTF-8 character. The next command starts after LF.
            sender.write_all(&vec![b'x'; LINE_LIMIT - 1]).unwrap();
            sender.write_all("é{}\n{\"call\":7}\r\n{}".as_bytes()).unwrap();
        });
        let mut reader = BufReader::new(File::from(OwnedFd::from(peer)));
        assert_eq!(next_message(&mut reader).unwrap().as_deref(), Some(r#"{"call":7}"#));
        assert_eq!(next_message(&mut reader).unwrap().as_deref(), Some("{}"));
        assert_eq!(next_message(&mut reader).unwrap(), None);
        writer.join().unwrap();
    }
}
