//! The agent socket: one JSON request a line on a Unix socket only this user can open, as the AppKit interface's
//! `BrowserAgentServer`. Each client has a thread that reads its lines and waits for the window's answers; nothing
//! listens on the network.

use std::{
    io::{BufRead as _, BufReader, ErrorKind, Write as _},
    os::{
        fd::AsRawFd as _,
        unix::fs::MetadataExt as _,
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

/// A line from a client, the process it came from and where its answer goes.
pub(crate) struct Incoming {
    pub line: String,
    pub peer: i32,
    pub reply: mpsc::Sender<String>,
}

/// Why the socket did not open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Refusal {
    /// Another app answers on the path: taking it over would cut that app's agents off.
    Served,
    Failed(String),
}

pub(crate) struct Server {
    path: PathBuf,
    /// The socket file this server made, so stopping removes no other app's.
    inode: Option<u64>,
    stopped: Arc<AtomicBool>,
    clients: Arc<Mutex<Vec<UnixStream>>>,
}

impl Server {
    /// Listens on `path`; each line goes to `requests`. A path another app serves stays that app's.
    pub(crate) fn start(path: &Path, requests: async_channel::Sender<Incoming>) -> Result<Self, Refusal> {
        if let Some(directory) = path.parent() {
            let _ = std::fs::create_dir_all(directory);
        }
        // Another browser answering on the path keeps it: taking it over would cut that browser's agents off.
        if UnixStream::connect(path).is_ok() {
            return Err(Refusal::Served);
        }
        let _ = std::fs::remove_file(path);
        // Only this user may connect, from the moment the path exists.
        let mask = openarc_native::agent::umask(0o177);
        let bound = UnixListener::bind(path);
        openarc_native::agent::umask(mask);
        let listener = bound.map_err(|error| Refusal::Failed(error.to_string()))?;
        let inode = std::fs::metadata(path).map(|metadata| metadata.ino()).ok();
        listener.set_nonblocking(true).map_err(|error| Refusal::Failed(error.to_string()))?;
        let stopped = Arc::new(AtomicBool::new(false));
        let clients = Arc::new(Mutex::new(Vec::new()));
        let (stop, list) = (stopped.clone(), clients.clone());
        std::thread::Builder::new()
            .name("openarc-agent-socket".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => accept(stream, &requests, &list),
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })
            .map_err(|error| Refusal::Failed(error.to_string()))?;
        log::info!("agent socket at {}", path.display());
        Ok(Self { path: path.to_owned(), inode, stopped, clients })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Closes the socket and every client's connection.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if self.inode.is_some() && std::fs::metadata(&self.path).map(|metadata| metadata.ino()).ok() == self.inode {
            let _ = std::fs::remove_file(&self.path);
        }
        if let Ok(clients) = self.clients.lock() {
            for client in clients.iter() {
                let _ = client.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept(stream: UnixStream, requests: &async_channel::Sender<Incoming>, clients: &Arc<Mutex<Vec<UnixStream>>>) {
    if stream.set_nonblocking(false).is_err() {
        return;
    }
    openarc_native::agent::no_sigpipe(stream.as_raw_fd());
    let peer = openarc_native::agent::peer_pid(stream.as_raw_fd());
    let Ok(registered) = stream.try_clone() else { return };
    // The list's own copy, closed with the connection.
    let key = registered.as_raw_fd();
    if let Ok(mut list) = clients.lock() {
        list.push(registered);
    }
    let requests = requests.clone();
    let clients = clients.clone();
    let spawned = std::thread::Builder::new().name("openarc-agent-client".into()).spawn(move || {
        let Ok(mut writer) = stream.try_clone() else { return };
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            let (reply, answer) = mpsc::channel();
            if requests.send_blocking(Incoming { line, peer, reply }).is_err() {
                break;
            }
            let Ok(answer) = answer.recv() else { break };
            if writer.write_all(format!("{answer}\n").as_bytes()).is_err() {
                break;
            }
        }
        if let Ok(mut list) = clients.lock() {
            list.retain(|client| client.as_raw_fd() != key);
        }
    });
    if spawned.is_err() {
        log::error!("cannot serve an agent connection");
    }
}
