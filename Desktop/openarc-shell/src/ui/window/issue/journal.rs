//! One bounded file per browser launch. Only allowlisted events can enter the
//! log. The writer snapshots its open file after processing all queued events.
use crate::clock::Instant;
use crate::engine::EngineKind;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: usize = 10 * 1024 * 1024;
const KEEP: usize = 5;
#[derive(Clone, Copy, Debug)]
pub(in super::super) enum Event {
    WindowOpened,
    WindowClosed,
    PageCreated,
    LoadStarted,
    LoadFinished,
    RendererExited,
    TabSelected,
    TabClosed,
    SaveFailed,
    SaveRecovered,
}

struct LogFile {
    file: File,
    len: usize,
    header: String,
}

impl LogFile {
    fn create(root: &Path, header: String) -> io::Result<Self> {
        let folder = root.join("Diagnostics");
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        let create = {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            options.mode(0o600);
            fs::DirBuilder::new().mode(0o700).create(&folder)
        };
        #[cfg(not(unix))]
        let create = fs::create_dir(&folder);
        if let Err(e) = create
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        if !folder.symlink_metadata()?.is_dir() {
            return Err(io::Error::other("invalid diagnostics directory"));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let name = format!("session-{now:020}-{}.log", std::process::id());
        let mut file = options.create_new(true).read(true).write(true).open(folder.join(&name))?;
        file.write_all(header.as_bytes())?;
        let mut previous = Vec::new();
        for entry in fs::read_dir(folder)?.flatten() {
            let Ok(other) = entry.file_name().into_string() else { continue };
            let Some((stamp, pid)) =
                other.strip_prefix("session-").and_then(|n| n.strip_suffix(".log")).and_then(|n| n.split_once('-'))
            else {
                continue;
            };
            if other != name
                && stamp.len() == 20
                && stamp.parse::<u128>().is_ok()
                && pid.parse::<u32>().is_ok()
                && entry.file_type().is_ok_and(|t| t.is_file())
            {
                previous.push(entry.path());
            }
        }
        previous.sort();
        for old in previous.iter().rev().skip(KEEP - 1) {
            let _ = fs::remove_file(old);
        }
        Ok(Self { file, len: header.len(), header })
    }

    fn append(&mut self, line: &str) -> io::Result<()> {
        if self.len + line.len() > MAX_BYTES {
            // Reclaim a quarter at a time, keeping complete lines and the header.
            self.file.seek(SeekFrom::Start((MAX_BYTES / 4) as u64))?;
            let mut tail = Vec::new();
            (&mut self.file).take(MAX_BYTES as u64).read_to_end(&mut tail)?;
            let start = tail.iter().position(|b| *b == b'\n').map_or(tail.len(), |i| i + 1);
            self.file.seek(SeekFrom::Start(self.header.len() as u64))?;
            self.file.write_all(&tail[start..])?;
            self.len = self.header.len() + tail.len() - start;
            self.file.set_len(self.len as u64)?;
        }
        self.file.write_all(line.as_bytes())?;
        self.len += line.len();
        Ok(())
    }
    fn snapshot(&mut self) -> io::Result<Vec<u8>> {
        // Never resolve a filename supplied by the caller or select a previous launch.
        self.file.rewind()?;
        let mut bytes = Vec::with_capacity(self.len);
        let read = (&mut self.file).take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes);
        self.file.seek(SeekFrom::Start(self.len as u64))?;
        read?;
        let valid = bytes.len() == self.len
            && bytes.ends_with(b"\n")
            && bytes
                .strip_prefix(self.header.as_bytes())
                .and_then(|events| std::str::from_utf8(events).ok())
                .is_some_and(|events| events.lines().all(valid_event));
        if !valid {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected diagnostic file contents"));
        }
        Ok(bytes)
    }
}

// A file may have been edited since it was written. Reject unknown fields,
// including free text, even when its length and version header still match.
fn valid_event(line: &str) -> bool {
    let Some((window, rest)) = line.strip_prefix('W').and_then(|s| s.split_once("  +")) else { return false };
    let Some((time, details)) = rest.split_once("s  ") else { return false };
    let Some((seconds, ms)) = time.split_once('.') else { return false };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(window) || !digits(seconds) || ms.len() != 3 || !digits(ms) {
        return false;
    }
    let event = match details.split_once(' ') {
        Some((name, "chrome" | "webkit" | "ladybird" | "none")) => name,
        Some(_) => return false,
        None => details,
    };
    matches!(
        event,
        "WindowOpened"
            | "WindowClosed"
            | "PageCreated"
            | "LoadStarted"
            | "LoadFinished"
            | "RendererExited"
            | "TabSelected"
            | "TabClosed"
            | "SaveFailed"
            | "SaveRecovered"
    )
}

fn version() -> String {
    #[cfg(target_os = "macos")]
    let version = super::super::menu_commands::application_info();
    #[cfg(not(target_os = "macos"))]
    let version = format!("OpenArc {} ({})\n{}", openarc_update::VERSION, openarc_update::BUILD, std::env::consts::OS);
    format!("{version} {}\n", std::env::consts::ARCH)
}

enum Command {
    Append(String),
    Snapshot(mpsc::Sender<io::Result<Vec<u8>>>),
}

struct SessionLog {
    start: Instant,
    sender: Option<SyncSender<Command>>,
}
fn writer() -> &'static SessionLog {
    static LOG: OnceLock<SessionLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let start = Instant::now();
        let sender = crate::profiles::session_root().and_then(|root| {
            let header = version();
            let (tx, rx) = mpsc::sync_channel::<Command>(4096);
            std::thread::Builder::new()
                .name("session-log".into())
                .spawn(move || {
                    let result = LogFile::create(root, header).and_then(|mut log| {
                        for command in rx {
                            match command {
                                Command::Append(line) => log.append(&line)?,
                                Command::Snapshot(reply) => {
                                    let _ = reply.send(log.snapshot());
                                }
                            }
                        }
                        Ok(())
                    });
                    if let Err(error) = result {
                        log::warn!("session log unavailable: {}", error.kind());
                    }
                })
                .ok()?;
            Some(tx)
        });
        SessionLog { start, sender }
    })
}

pub(in super::super) struct Journal {
    window: usize,
}
impl Journal {
    pub(in super::super) fn new(private: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Self { window: if private { 0 } else { NEXT.fetch_add(1, Ordering::Relaxed) } }
    }
    pub(in super::super) fn push(&mut self, event: Event, engine: Option<EngineKind>) {
        if self.window == 0 {
            return;
        }
        let log = writer();
        let mut line = format!("+{:.3}s  {event:?}", log.start.elapsed().as_secs_f64());
        if let Some(engine) = engine {
            line.push(' ');
            line.push_str(engine.key());
        }
        line.push('\n');
        if let Some(tx) = &log.sender {
            let _ = tx.try_send(Command::Append(format!("W{}  {line}", self.window)));
        }
    }
    pub(super) fn available(&self) -> bool {
        self.window != 0 && writer().sender.as_ref().is_some()
    }
}

// Called only on a background thread after the user chooses Send with diagnostics enabled.
pub(super) fn attachment() -> Option<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    writer().sender.as_ref()?.send(Command::Snapshot(tx)).ok()?;
    rx.recv().ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_windows_do_not_record_events() {
        let mut journal = Journal::new(true);
        journal.push(Event::RendererExited, None);
        assert!(!journal.available());
    }

    #[test]
    fn only_typed_diagnostics_can_leave_the_device() {
        assert!(valid_event("W2  +123.456s  TabClosed"));
        assert!(valid_event("W1  +0.123s  LoadFinished chrome"));
        for bad in [
            "W1  +0.123s  LoadFinished https://example.org",
            "W2  +0.123s  user@example.org",
            "W1  +0.000s  TabClosed /tmp",
            "W1  +0.000s  TabClosed\0",
        ] {
            assert!(!valid_event(bad));
        }
    }

    #[test]
    fn one_file_per_launch_keeps_recent_complete_events_after_ten_mib() {
        let root = std::env::temp_dir().join(format!("openarc-log-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let dir = root.join("Diagnostics");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("session-user.log"), "keep").unwrap();
        for _ in 0..KEEP + 2 {
            LogFile::create(&root, "header\n".into()).unwrap();
        }
        let mut log = LogFile::create(&root, "header\n".into()).unwrap();
        let block = "W1  +0.125s  LoadStarted chrome\n".repeat(256);
        for _ in 0..MAX_BYTES / block.len() {
            log.append(&block).unwrap();
        }
        log.append("W2  +1.234s  RendererExited webkit\n").unwrap();
        let text = String::from_utf8(log.snapshot().unwrap()).unwrap();
        assert_eq!(
            text.as_bytes(),
            fs::read_dir(&dir).unwrap().flatten().filter_map(|f| fs::read(f.path()).ok()).max_by_key(Vec::len).unwrap()
        );
        log.append("W3  +2.456s  WindowOpened\n").unwrap();
        assert!(log.snapshot().unwrap().ends_with(b"W3  +2.456s  WindowOpened\n"));
        log.append("W3  +3.456s  LoadStarted https://example.org\n").unwrap();
        assert!(log.snapshot().is_err());
        assert!(text.len() <= MAX_BYTES && text.len() > MAX_BYTES / 2);
        assert!(text.starts_with("header\nW1  +0.125s  LoadStarted chrome\n"));
        assert!(text.ends_with("W2  +1.234s  RendererExited webkit\n"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), KEEP + 1);
        assert!(dir.join("session-user.log").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(log.file.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        drop(log);
        fs::remove_dir_all(root).unwrap();
    }
}
