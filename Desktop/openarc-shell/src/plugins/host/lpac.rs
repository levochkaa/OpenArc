//! Only the native launcher can construct an LPAC job. Do not put plugin bytes on
//! an inherited descriptor, the command line, or a path the child can reopen.
use std::io::{self, Read, Write};

use super::MAX_FETCH;

fn handshake(reader: &mut impl Read) -> io::Result<()> {
    const EXPECTED: &[u8] = b"openarc-lpac-v1\n";
    let mut greeting = [0; EXPECTED.len()];
    reader.read_exact(&mut greeting)?;
    if greeting != EXPECTED {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn write_source(writer: &mut impl Write, source: Option<&str>) -> io::Result<()> {
    if source.is_some_and(|text| text.is_empty() || text.len() > MAX_FETCH) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = source.unwrap_or_default().as_bytes();
    writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
    writer.write_all(bytes)
}

#[cfg(windows)]
pub(in crate::plugins) use runtime::{Connection, Launch, shutdown};

#[cfg(windows)]
mod runtime {
    use std::{io::BufReader, sync::Condvar, thread};

    use openarc_native::plugin_sandbox::{self, Sandbox};

    use super::super::*;
    use super::{Write, handshake, io, write_source};

    pub(in crate::plugins) enum Launch {
        Repl,
        Plugin(PathBuf),
        // Declarative additions require the same checks. Release the job after its greeting.
        Probe,
    }

    const LIMIT: Duration = Duration::from_secs(5);
    const QUEUE: usize = 8;

    #[derive(Default)]
    struct State {
        stopped: bool,
        job: Option<Sandbox>,
        startup: Option<Instant>,
        write: Option<Instant>,
    }

    #[derive(Default)]
    pub(in crate::plugins::host) struct Control {
        state: Mutex<State>,
        changed: Condvar,
    }

    impl Control {
        pub(in crate::plugins::host) fn stop(&self) {
            self.state.lock().unwrap().stopped = true;
            self.changed.notify_one();
        }

        fn acknowledge(&self) -> io::Result<()> {
            let mut state = self.state.lock().unwrap();
            if state.stopped || !state.startup.take().is_some_and(|deadline| deadline > Instant::now()) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.changed.notify_one();
            Ok(())
        }

        // Anonymous pipes are synchronous. Killing the whole job also unblocks a stalled
        // read or write. Never count the idle time between requests against the deadline.
        fn watch(&self) {
            let mut state = self.state.lock().unwrap();
            while !state.stopped {
                match state.startup.or(state.write) {
                    Some(end) => {
                        let Some(left) = end.checked_duration_since(Instant::now()) else {
                            state.stopped = true;
                            break;
                        };
                        state = self.changed.wait_timeout(state, left).unwrap().0;
                    }
                    None => state = self.changed.wait(state).unwrap(),
                }
            }
            // The native drop terminates the job and waits for it before removing
            // the package and staging folder. Never do that work on the UI thread.
            let job = state.job.take();
            drop(state);
            drop(job);
        }
    }

    pub(in crate::plugins) struct Connection {
        pub(in crate::plugins::host) control: Arc<Control>,
        pub(in crate::plugins::host) probe: bool,
        queue: async_channel::Sender<Vec<u8>>,
    }

    impl Connection {
        pub(in crate::plugins::host) fn send(&self, message: &Value) -> bool {
            let mut line = message.to_string().into_bytes();
            if line.len() >= MAX_FETCH {
                return false;
            }
            line.push(b'\n');
            self.queue.try_send(line).is_ok()
        }

        pub(in crate::plugins::host) fn stop(&self) {
            self.queue.close();
            self.control.stop();
        }
    }

    // Attached Chromium does not drop GPUI globals on quit. Track the jobs independently
    // of the host map, including REPLs and jobs already stopping after a reload.
    struct Worker {
        control: std::sync::Weak<Control>,
        finished: async_channel::Receiver<()>,
    }

    thread_local! {
        static WORKERS: RefCell<Vec<Worker>> = const { RefCell::new(Vec::new()) };
    }

    pub(in crate::plugins) fn shutdown() -> impl Future<Output = ()> {
        let workers = WORKERS.with(|all| all.take());
        for worker in &workers {
            if let Some(control) = worker.control.upgrade() {
                control.stop();
            }
        }
        async move {
            for worker in workers {
                let _ = worker.finished.recv().await;
            }
        }
    }

    impl Host {
        pub(in crate::plugins) fn spawn_windows(
            name: &str,
            binary: PathBuf,
            launch: Launch,
        ) -> Result<(Self, async_channel::Receiver<Event>), String> {
            let shared = Arc::new(Mutex::new(Shared { next_call: 1, ..Shared::default() }));
            let (events, receiver) = async_channel::bounded(QUEUE + 2);
            let (queue, outgoing) = async_channel::bounded(QUEUE);
            let control = Arc::new(Control::default());
            let connection = Connection { control: control.clone(), probe: matches!(launch, Launch::Probe), queue };
            let state = shared.clone();
            let (done, finished) = async_channel::bounded(1);
            thread::Builder::new()
                .name(format!("OpenArc plugin {name}"))
                .spawn(move || {
                    let result = serve(&binary, launch, &control, &state, &events, outgoing, done.clone());
                    control.stop();
                    if let Err(error) = result {
                        if mark_closed(&state) {
                            log::info!("Windows JavaScript host stopped: {error}");
                        }
                        let _ = events.try_send(Event::Exit(error.raw_os_error().unwrap_or(-1)));
                    }
                })
                .map_err(|e| e.to_string())?;
            WORKERS.with_borrow_mut(|all| {
                all.retain(|worker| !worker.finished.is_closed());
                all.push(Worker { control: Arc::downgrade(&connection.control), finished });
            });
            Ok((Self { shared, connection }, receiver))
        }
    }

    fn serve(
        binary: &std::path::Path,
        launch: Launch,
        control: &Arc<Control>,
        shared: &Arc<Mutex<Shared>>,
        events: &async_channel::Sender<Event>,
        outgoing: async_channel::Receiver<Vec<u8>>,
        done: async_channel::Sender<()>,
    ) -> io::Result<()> {
        {
            let mut state = control.state.lock().unwrap();
            if state.stopped {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.startup = Some(Instant::now() + LIMIT);
        }
        let watchdog = control.clone();
        thread::Builder::new().name("OpenArc LPAC deadline".into()).spawn(move || {
            watchdog.watch();
            drop(done);
        })?;
        let (job, input, mut output) = plugin_sandbox::spawn(binary)?;
        {
            let mut state = control.state.lock().unwrap();
            if state.stopped {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.job = Some(job);
        }
        let mut reader = BufReader::new(input);
        handshake(&mut reader)?;
        {
            let mut state = shared.lock().unwrap();
            if state.closed {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.confined = true;
        }
        match launch {
            Launch::Probe => {
                control.acknowledge()?;
                mark_ready(shared);
                let _ = events.try_send(Event::Confined);
                return Ok(());
            }
            Launch::Repl => write_source(&mut output, None)?,
            Launch::Plugin(path) => {
                let source = read_plugin_file(&path, MAX_FETCH)?;
                write_source(&mut output, Some(&source))?;
            }
        }
        let writer = control.clone();
        thread::Builder::new().name("OpenArc LPAC writer".into()).spawn(move || {
            while let Ok(line) = outgoing.recv_blocking() {
                {
                    let mut state = writer.state.lock().unwrap();
                    if state.stopped {
                        break;
                    }
                    state.write = Some(Instant::now() + LIMIT);
                    writer.changed.notify_one();
                }
                if output.write_all(&line).is_err() {
                    writer.stop();
                    break;
                }
                writer.state.lock().unwrap().write = None;
            }
        })?;
        let mut line = Vec::new();
        while read_reply(&mut reader, &mut line) {
            if events.is_closed() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let message = serde_json::from_slice::<Value>(&line)?;
            if message.get("ready") == Some(&Value::Bool(true)) {
                if message.get("reply").is_some() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                control.acknowledge()?;
                mark_ready(shared);
                let _ = events.try_send(Event::Confined);
            } else {
                // Keep slots for the readiness notification and Exit. Diagnostic
                // bursts must not displace requests or synchronous hook replies.
                if message.get("reply").is_none() {
                    if message.get("log").is_some() && events.len() >= QUEUE / 2 {
                        continue;
                    }
                    if events.len() >= QUEUE {
                        return Err(io::ErrorKind::WouldBlock.into());
                    }
                }
                handle(shared, events, message);
            }
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

#[test]
fn only_the_exact_private_greeting_allows_the_source_frame() {
    for input in ["", "openarc-lpac-v1", "openarc-lpac-v0\n", "openarc-seccomp-v1\n", "{\"ready\":true}\n"] {
        assert!(handshake(&mut input.as_bytes()).is_err());
    }
    let mut input = b"openarc-lpac-v1\n{}\n".as_slice();
    handshake(&mut input).unwrap();
    assert_eq!(input, b"{}\n");
    let mut data = vec![];
    for invalid in ["", &"a".repeat(MAX_FETCH + 1)] {
        assert!(write_source(&mut data, Some(invalid)).is_err());
        assert!(data.is_empty());
    }
    write_source(&mut data, None).unwrap();
    write_source(&mut data, Some("π\n")).unwrap();
    assert_eq!(data, b"\0\0\0\0\x03\0\0\0\xcf\x80\n");
}
