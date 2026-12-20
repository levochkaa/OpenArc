//! One bounded file per browser launch. Only allowlisted events can enter the
//! log. The attachment is built independently, never by uploading a local file.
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
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: usize = 10 * 1024 * 1024;
const KEEP: usize = 5;
// POST /v1/issues accepts up to 8192 characters including the version header.
const ATTACHMENT_LIMIT: usize = 8192;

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
        let mut dir = fs::DirBuilder::new();
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            dir.mode(0o700);
            options.mode(0o600);
        }
        if let Err(e) = dir.create(&folder)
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
}

fn version() -> String {
    #[cfg(target_os = "macos")]
    let version = super::super::menu_commands::application_info();
    #[cfg(not(target_os = "macos"))]
    let version = format!("OpenArc {} ({})\n{}", openarc_update::VERSION, openarc_update::BUILD, std::env::consts::OS);
    format!("{version} {}\n", std::env::consts::ARCH)
}

struct SessionLog {
    start: Instant,
    sender: Option<SyncSender<String>>,
}
fn writer() -> &'static SessionLog {
    static LOG: OnceLock<SessionLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let start = Instant::now();
        let sender = crate::profiles::session_root().and_then(|root| {
            let header = version();
            let (tx, rx) = mpsc::sync_channel::<String>(4096);
            std::thread::Builder::new()
                .name("session-log".into())
                .spawn(move || {
                    let result = LogFile::create(root, header).and_then(|mut log| {
                        for line in rx {
                            log.append(&line)?;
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
    recent: String,
}
impl Journal {
    pub(in super::super) fn new(private: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Self { window: if private { 0 } else { NEXT.fetch_add(1, Ordering::Relaxed) }, recent: String::new() }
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
            let _ = tx.try_send(format!("W{}  {line}", self.window));
        }
        self.recent.push_str(&line);
        trim_lines(&mut self.recent, ATTACHMENT_LIMIT);
    }
    pub(super) fn attachment(&self) -> String {
        if self.window == 0 {
            return String::new();
        }
        let mut header = version();
        let mut lines = self.recent.clone();
        trim_lines(&mut lines, ATTACHMENT_LIMIT.saturating_sub(header.len()));
        header.push_str(&lines);
        header
    }
}

// Lines contain only ASCII event names, numbers and engine keys.
fn trim_lines(lines: &mut String, limit: usize) {
    if lines.len() > limit {
        let offset = lines.len() - limit;
        let end = lines[offset - 1..].find('\n').map_or(lines.len(), |i| offset + i);
        lines.drain(..end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_windows_do_not_record_events() {
        let mut journal = Journal::new(true);
        journal.push(Event::RendererExited, None);
        assert!(journal.recent.is_empty() && journal.attachment().is_empty());
    }
    #[test]
    fn the_attachment_keeps_whole_lines_and_fits_the_server_limit() {
        let mut lines = "abcdef\nghi\njkl\n".to_owned();
        trim_lines(&mut lines, 8);
        assert_eq!(lines, "ghi\njkl\n");
        trim_lines(&mut lines, 3);
        assert_eq!(lines, "");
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
        log.file.rewind().unwrap();
        let mut text = String::new();
        log.file.read_to_string(&mut text).unwrap();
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
