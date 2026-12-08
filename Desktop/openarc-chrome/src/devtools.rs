//! Chrome started with remote debugging and without a start-up window (an automated copy) keeps running for its
//! DevTools client after its windows close, until that client sends `Browser.close`: quitting alone left the process
//! with the engine's hidden window. The shell's quit is that close, sent once the engine has begun closing its
//! windows; Chrome then ends as after any quit, writing out the profile first. Windows and Linux only: the macOS
//! framework's quit lets go itself (`Chromium/engine/openarc/engine_main.mm`). An engine built with `embed_main.cc`'s
//! own release is gone by then, and nothing answers; this goes once the Windows and Linux engines are rebuilt with it.

// macOS compiles it only for its tests.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

const PORT_SWITCH: &str = "--remote-debugging-port=";
const USER_DATA_SWITCH: &str = "--user-data-dir=";
const BROWSER_PATH: &str = "/devtools/browser";

/// Where the browser's DevTools endpoint is, from Chrome's switches: the port, and the endpoint's path when Chrome
/// wrote it down (a port it picked itself, `DevToolsActivePort`). None without remote debugging.
pub(crate) fn endpoint(
    args: &[String],
    active_port_file: impl Fn(&Path) -> Option<String>,
) -> Option<(u16, Option<String>)> {
    let port = args.iter().rev().find_map(|arg| arg.strip_prefix(PORT_SWITCH))?;
    let port: u16 = port.trim().parse().ok()?;
    if port != 0 {
        return Some((port, None));
    }
    let data = args.iter().rev().find_map(|arg| arg.strip_prefix(USER_DATA_SWITCH))?;
    let text = active_port_file(&Path::new(data).join("DevToolsActivePort"))?;
    let mut lines = text.lines();
    let port: u16 = lines.next()?.trim().parse().ok().filter(|port| *port != 0)?;
    let path = lines.next()?.trim();
    path.starts_with(BROWSER_PATH).then(|| (port, Some(path.to_owned())))
}

/// The browser endpoint's path in `/json/version`'s answer (`webSocketDebuggerUrl`).
pub(crate) fn browser_path(version: &str) -> Option<String> {
    let key = version.find("\"webSocketDebuggerUrl\"")?;
    let rest = &version[key..];
    let start = rest.find("ws://")? + "ws://".len();
    let url = &rest[start..];
    let url = &url[..url.find('"')?];
    let path = &url[url.find('/')?..];
    path.starts_with(BROWSER_PATH).then(|| path.to_owned())
}

/// One masked text frame, as a client sends it (RFC 6455).
pub(crate) fn text_frame(text: &str, mask: [u8; 4]) -> Vec<u8> {
    let payload = text.as_bytes();
    let mut frame = vec![0x81];
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | length as u8),
        length @ 126..=0xffff => {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(index, byte)| byte ^ mask[index % 4]));
    frame
}

fn connect(port: u16) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok(stream)
}

fn version(port: u16) -> Option<String> {
    let mut stream = connect(port).ok()?;
    let request = format!("GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    // Chrome's server keeps the connection open: read until the address has come.
    let mut answer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).ok().filter(|read| *read > 0)?;
        answer.extend_from_slice(&chunk[..read]);
        if let Some(path) = browser_path(&String::from_utf8_lossy(&answer)) {
            return Some(path);
        }
    }
}

fn send_close(port: u16, path: &str) -> Option<()> {
    let mut stream = connect(port).ok()?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: b3BlbmFyYy1zaGVsbC1xdWl0\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut answer = [0u8; 1024];
    let read = stream.read(&mut answer).ok()?;
    if !answer[..read].starts_with(b"HTTP/1.1 101") {
        return None;
    }
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.subsec_nanos());
    stream.write_all(&text_frame(r#"{"id":1,"method":"Browser.close"}"#, nanos.to_le_bytes())).ok()?;
    // Chrome answers, then drops the connection as it ends.
    let _ = stream.read(&mut answer);
    Some(())
}

/// Sends `Browser.close` to this process's own DevTools endpoint, if it has one, off the main thread: the engine
/// needs its loop meanwhile.
pub(crate) fn release_client(args: Vec<String>) {
    let Some((port, path)) = endpoint(&args, |file| std::fs::read_to_string(file).ok()) else {
        return;
    };
    std::thread::spawn(move || {
        let Some(path) = path.or_else(|| version(port)) else {
            return;
        };
        let _ = send_close(port, &path);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn no_remote_debugging_no_endpoint() {
        assert_eq!(endpoint(&args(&["OpenArc", "--no-startup-window"]), |_| None), None);
    }

    #[test]
    fn fixed_port_asks_for_the_path() {
        assert_eq!(endpoint(&args(&["OpenArc", "--remote-debugging-port=47790"]), |_| None), Some((47790, None)));
    }

    #[test]
    fn picked_port_reads_the_active_port_file() {
        let list = args(&["OpenArc", "--user-data-dir=/data", "--remote-debugging-port=0"]);
        let found = endpoint(&list, |file| {
            assert_eq!(file, Path::new("/data/DevToolsActivePort"));
            Some("53211\n/devtools/browser/abc\n".to_owned())
        });
        assert_eq!(found, Some((53211, Some("/devtools/browser/abc".to_owned()))));
        assert_eq!(endpoint(&list, |_| None), None);
        assert_eq!(endpoint(&list, |_| Some("0\n/devtools/browser/abc".to_owned())), None);
    }

    #[test]
    fn browser_path_from_version() {
        let answer = "HTTP/1.1 200 OK\r\n\r\n{\n   \"Browser\": \"Chrome/158.0.8127.108\",\n   \
                      \"webSocketDebuggerUrl\": \"ws://127.0.0.1:47790/devtools/browser/f8de9a3f\"\n}";
        assert_eq!(browser_path(answer), Some("/devtools/browser/f8de9a3f".to_owned()));
        assert_eq!(browser_path("{}"), None);
    }

    #[test]
    fn frame_is_masked_text() {
        let frame = text_frame("ab", [1, 2, 3, 4]);
        assert_eq!(frame, vec![0x81, 0x82, 1, 2, 3, 4, b'a' ^ 1, b'b' ^ 2]);
        let long = text_frame(&"x".repeat(200), [0; 4]);
        assert_eq!(&long[..4], &[0x81, 0x80 | 126, 0, 200]);
    }
}
