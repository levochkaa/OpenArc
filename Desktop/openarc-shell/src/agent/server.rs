//! The agent socket: one JSON request a line on a Unix socket only this user can open, as the AppKit interface's
//! `BrowserAgentServer`. Each client has a thread that reads its lines and waits for the window's answers; nothing
//! listens on the network. Windows has Unix sockets too (AF_UNIX, through `uds_windows`).

#[cfg(unix)]
use std::os::unix::{
    fs::MetadataExt as _,
    net::{UnixListener, UnixStream},
};
use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

/// A connection's descriptor or socket, to tell it apart in the list of clients.
fn handle_of(stream: &UnixStream) -> u64 {
    #[cfg(unix)]
    return std::os::fd::AsRawFd::as_raw_fd(stream) as u64;
    #[cfg(windows)]
    return std::os::windows::io::AsRawSocket::as_raw_socket(stream);
}

/// The socket file's inode, so stopping removes no other app's (Unix); Windows answers 0 for any.
fn inode_of(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    return std::fs::metadata(path).map(|metadata| metadata.ino()).ok();
    #[cfg(windows)]
    return std::fs::metadata(path).ok().map(|_| 0);
}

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
        // Only this user may connect, from the moment the path exists (Unix; on Windows the user's own temporary
        // folder keeps it).
        let mask = openarc_native::agent::umask(0o177);
        let bound = UnixListener::bind(path);
        openarc_native::agent::umask(mask);
        let listener = bound.map_err(|error| Refusal::Failed(error.to_string()))?;
        Self::serve(listener, path, requests)
    }

    /// Answers the clients of a socket bound to `path`.
    fn serve(listener: UnixListener, path: &Path, requests: async_channel::Sender<Incoming>) -> Result<Self, Refusal> {
        let inode = inode_of(path);
        let stopped = Arc::new(AtomicBool::new(false));
        let clients = Arc::new(Mutex::new(Vec::new()));
        let (stop, list) = (stopped.clone(), clients.clone());
        std::thread::Builder::new()
            .name("openarc-agent-socket".into())
            .spawn(move || {
                // Blocks until a client comes, so a command waits for nothing and an idle app never wakes for this;
                // `stop` connects to wake it.
                loop {
                    let next = listener.accept();
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    match next {
                        Ok((stream, _)) => accept(stream, &requests, &list),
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
        if self.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        // Wakes the thread waiting for clients, which then ends.
        drop(UnixStream::connect(&self.path));
        if self.inode.is_some() && inode_of(&self.path) == self.inode {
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
    #[cfg(unix)]
    let peer = {
        let descriptor = std::os::fd::AsRawFd::as_raw_fd(&stream);
        openarc_native::agent::no_sigpipe(descriptor);
        openarc_native::agent::peer_pid(descriptor)
    };
    #[cfg(windows)]
    let peer = openarc_native::agent::socket_peer_pid(std::os::windows::io::AsRawSocket::as_raw_socket(&stream));
    let Ok(registered) = stream.try_clone() else { return };
    // The list's own copy, closed with the connection.
    let key = handle_of(&registered);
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
            list.retain(|client| handle_of(client) != key);
        }
    });
    if spawned.is_err() {
        log::error!("cannot serve an agent connection");
    }
}

#[cfg(test)]
mod tests {
    use super::{Server, UnixListener, UnixStream};
    use std::io::{BufRead as _, BufReader, Write as _};

    #[test]
    fn answers_at_once_and_stops_waiting_when_closed() {
        let path = std::env::temp_dir().join(format!("openarc-agent-test-{}.sock", std::process::id()));
        let (sender, requests) = async_channel::unbounded();
        // Not `start`: its umask is the whole process's, other tests' files included.
        let server = Server::serve(UnixListener::bind(&path).unwrap(), &path, sender).unwrap_or_else(|_| panic!());
        let mut client = UnixStream::connect(&path).unwrap();
        client.write_all(b"hello\n").unwrap();
        let incoming = requests.recv_blocking().unwrap();
        assert_eq!(incoming.line, "hello");
        incoming.reply.send("hi".into()).unwrap();
        let mut answer = String::new();
        BufReader::new(client).read_line(&mut answer).unwrap();
        assert_eq!(answer, "hi\n");
        server.stop();
        // The threads hold the channel's senders, so it closes once they ended.
        assert!(requests.recv_blocking().is_err());
        assert!(!path.exists());
    }
}
