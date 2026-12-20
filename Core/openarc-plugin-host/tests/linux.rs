#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::{net::UnixStream, process::CommandExt};
use std::process::Command;
use std::time::Duration;

#[test]
fn confined_quickjs_answers_on_descriptor_three() {
    let host = env!("CARGO_BIN_EXE_openarc-plugin-host");
    assert!(Command::new(host).arg("--probe-linux-v1").status().unwrap().success());
    let dir = std::env::temp_dir().join(format!("openarc-quickjs-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("main.js"),
        "definePlugin({commands:{sum: () => new Promise(done => setTimeout(() => done(40+2), 10))}})",
    )
    .unwrap();
    let (mut channel, mut child) =
        spawn(Command::new(host).arg("--linux-folder").arg(&dir).args(["--linux-entry", "main.js"]));
    let mut lines = BufReader::new(channel.try_clone().unwrap()).lines().map(Result::unwrap);
    assert_eq!(lines.next().as_deref(), Some("openarc-seccomp-v1"));
    let mut next = || serde_json::from_str::<serde_json::Value>(&lines.next().unwrap()).unwrap();
    assert_eq!(next()["ready"], true);
    // After TSYNC, discard a whole oversized command rather than dispatching its suffix.
    channel.write_all(&vec![b' '; 8 << 20]).unwrap();
    channel.write_all(b"{\"call\":6,\"command\":\"sum\"}\n").unwrap();
    channel.write_all(b"{\"call\":7,\"command\":\"sum\"}\n").unwrap();
    assert_eq!(next(), serde_json::json!({"reply": 7, "result": 42}));
    channel.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(child.wait().unwrap().success());
    std::fs::remove_dir_all(dir).unwrap();
}

fn spawn(command: &mut Command) -> (UnixStream, std::process::Child) {
    let (channel, peer) = UnixStream::pair().unwrap();
    channel.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    channel.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    command.env_clear();
    let fd = peer.as_raw_fd();
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn().unwrap();
    drop(peer);
    (channel, child)
}

#[test]
fn repl_confines_before_reading_and_remembers_bindings() {
    let (mut channel, mut child) = spawn(Command::new(env!("CARGO_BIN_EXE_openarc-plugin-host")).arg("--agent-repl"));
    let mut lines = BufReader::new(channel.try_clone().unwrap()).lines().map(Result::unwrap);
    assert_eq!(lines.next().as_deref(), Some("openarc-seccomp-v1"));
    let mut next = || serde_json::from_str::<serde_json::Value>(&lines.next().unwrap()).unwrap();
    assert_eq!(next()["ready"], true);
    for (id, code) in [(1, "const answer = 42"), (2, "display(answer)")] {
        writeln!(channel, "{}", serde_json::json!({"call":id, "code":code})).unwrap();
        let reply = next();
        assert_eq!(reply["reply"], id);
        assert_eq!(reply["result"]["text"], if id == 1 { "" } else { "42" });
    }
    channel.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(child.wait().unwrap().success());
}
