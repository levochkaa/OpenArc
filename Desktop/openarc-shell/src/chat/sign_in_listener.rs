//! The loopback address OpenAI's sign-in page sends the browser back to (`BrowserChatGPTCallbackServer`): 127.0.0.1
//! port 1455, open only during a sign-in, answering the callback with a short page and handing its address over.

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use openarc_core::chat::sign_in::{self, Failure};

/// Listens for the callback on a thread of its own until it comes or `cancelled` is set; the request's target,
/// or why none came.
pub fn wait_for_callback(cancelled: Arc<AtomicBool>, page: String) -> async_channel::Receiver<Result<String, Failure>> {
    let (sender, receiver) = async_channel::bounded(1);
    let address = format!("127.0.0.1:{}", sign_in::CALLBACK_PORT);
    let listener = match TcpListener::bind(&address) {
        Ok(listener) => listener,
        Err(_) => {
            sender.try_send(Err(Failure::PortInUse)).ok();
            return receiver;
        }
    };
    if listener.set_nonblocking(true).is_err() {
        sender.try_send(Err(Failure::PortInUse)).ok();
        return receiver;
    }
    let spawned = std::thread::Builder::new().name("openarc-chat-sign-in".into()).spawn(move || {
        while !cancelled.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Some(target) = serve(stream, &page) {
                        sender.send_blocking(Ok(target)).ok();
                        return;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    });
    if spawned.is_err() {
        return async_channel::bounded(1).1;
    }
    receiver
}

/// Answers one connection: the callback gets the page and its target comes back; anything else, "Not found".
fn serve(mut stream: TcpStream, page: &str) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut request = Vec::new();
    let mut chunk = [0u8; 4096];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") && request.len() < 16384 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    let text = String::from_utf8_lossy(&request).into_owned();
    match sign_in::callback_target(&text) {
        Some(target) => {
            let _ = stream.write_all(&sign_in::callback_page(page));
            Some(target.to_owned())
        }
        None => {
            let _ = stream.write_all(&sign_in::callback_page("Not found"));
            None
        }
    }
}
