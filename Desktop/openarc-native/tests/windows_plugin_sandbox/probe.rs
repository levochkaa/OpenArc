#[path = "launch.rs"]
mod launch;

use super::{
    REPLY, check_reply,
    plugin_sandbox::{
        self, Suspended,
        stage::{Package, directory},
    },
};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType, WriteFile},
    System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForSingleObject},
};
#[track_caller]
fn check(result: i32) {
    assert_ne!(result, 0, "{}", io::Error::last_os_error());
}

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Failed to remove {}: {error}", self.0.display());
            assert!(std::thread::panicking());
        }
    }
}

fn extra_event() -> OwnedHandle {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    // SAFETY: a fresh inheritable, unsignalled event, deliberately omitted from the handle list.
    let event = unsafe { CreateEventW(&security, 1, 0, std::ptr::null()) };
    assert!(!event.is_null());
    unsafe { OwnedHandle::from_raw_handle(event) }
}

/// Same synchronous call against the same numeric loopback endpoint in the
/// parent and child. No proxy, redirects, DNS lookup, account or external traffic.
fn loopback(port: u16) -> io::Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::Networking::WinHttp::*;
    struct Internet(HANDLE);
    impl Internet {
        fn new(handle: HANDLE) -> io::Result<Self> {
            if handle.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(handle)) }
        }
    }
    impl Drop for Internet {
        fn drop(&mut self) {
            // SAFETY: the probe owns one synchronous handle for this scope.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    // SAFETY: the wide strings are static, there is no payload, and the
    // session and connection live until after the send has finished.
    unsafe {
        let session = Internet::new(WinHttpOpen(
            windows_sys::w!("OpenArc isolation check"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 1500, 1500, 1500, 1500));
        let connection = Internet::new(WinHttpConnect(session.0, windows_sys::w!("127.0.0.1"), port, 0)).unwrap();
        let request = Internet::new(WinHttpOpenRequest(
            connection.0,
            windows_sys::w!("GET"),
            windows_sys::w!("/"),
            null(),
            null(),
            null(),
            0,
        ))
        .unwrap();
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0));
    }
    Ok(())
}

fn synthetic_child() {
    plugin_sandbox::verify_current_process().unwrap();
    let mut request = [0; 2];
    io::stdin().read_exact(&mut request).unwrap();
    let port = u16::from_le_bytes(request);
    let mut value = [0; 8];
    io::stdin().read_exact(&mut value).unwrap();
    let reply = u64::from_le_bytes(value) as HANDLE;
    // Windows constructs per-package environment values from the synthetic LOCALAPPDATA root.
    let root = std::env::current_dir().unwrap().join("Packages");
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    assert_eq!(local.parent().and_then(Path::parent), Some(root.as_path()));
    assert!(local.ends_with("AC"));
    for key in ["TEMP", "TMP"] {
        assert_eq!(PathBuf::from(std::env::var_os(key).unwrap()), local.join("Temp"));
    }
    for key in ["USERPROFILE", "APPDATA", "PATH", "CARGO_MANIFEST_DIR"] {
        assert!(std::env::var_os(key).is_none(), "inherited {key}");
    }
    assert_eq!(fs::read("public").unwrap(), b"visible");
    let denied = |error: io::Error| assert_eq!(error.raw_os_error(), Some(ERROR_ACCESS_DENIED as i32), "{error}");
    let write = |path| denied(fs::OpenOptions::new().write(true).open(path).unwrap_err());
    write("public");
    for path in ["../profile/marker", "../other/marker", "../shared/marker"] {
        denied(fs::File::open(path).unwrap_err());
        write(path);
    }
    if port != 0 {
        // The parent has already sent a request to the same listener.
        // This additional check locates the failure at WinHttpOpen. An
        // internal error alone does not establish denial. Require the token,
        // catalog refusals and failed sockets both before and after the call.
        use windows_sys::Win32::Networking::WinHttp::ERROR_WINHTTP_INTERNAL_ERROR;
        assert_eq!(loopback(port).unwrap_err().raw_os_error(), Some(ERROR_WINHTTP_INTERNAL_ERROR as i32));
        let payload = port.to_le_bytes();
        plugin_sandbox::verify_current_process().unwrap();
        let mut count = 0;
        // SAFETY: reply is a duplicated synchronous pipe owned by the probe.
        unsafe {
            check(WriteFile(reply, payload.as_ptr(), payload.len() as u32, &mut count, null_mut()));
        }
        assert_eq!(count, payload.len() as u32);
    }
    respond(reply);
}

fn respond(reply: HANDLE) {
    // SAFETY: the writer is a synchronous pipe. Write one fixed result, with the buffer live until return.
    let mut flags = 0;
    let mut written = 0;
    unsafe {
        check(GetHandleInformation(reply, &mut flags));
        assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
        assert_eq!(GetFileType(reply), FILE_TYPE_PIPE);
        check(WriteFile(reply, REPLY.as_ptr(), REPLY.len() as u32, &mut written, null_mut()));
    }
    assert_eq!(written as usize, REPLY.len());
}

#[test]
#[ignore = "requires a disposable Windows account and a local NTFS temp directory"]
fn appcontainer() {
    let image = std::env::current_exe().unwrap();
    if image.file_name() == Some(OsStr::new("probe.exe")) {
        return synthetic_child();
    }

    run(image, Check::Network);
}

#[test]
#[ignore = "requires a disposable Windows account and a local NTFS temp directory"]
fn local_resources() {
    run(std::env::current_exe().unwrap(), Check::Files);
}

#[test]
#[ignore = "stage openarc-plugin-host.exe beside this test in an isolated Windows account"]
fn quickjs() {
    let image = std::env::current_exe().unwrap().with_file_name("openarc-plugin-host.exe");
    run(image, Check::QuickJs);
}

#[derive(Clone, Copy, PartialEq)]
enum Check {
    Files,
    Network,
    QuickJs,
}

fn run(image: PathBuf, mode: Check) {
    let package = Package::fresh().unwrap();
    let other = Package::fresh().unwrap();
    let root = std::env::temp_dir().join(format!("openarc-{}", package.text().unwrap()));
    assert!(
        matches!(root.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    );
    // Let the package traverse the parent. Each sibling has to deny access on its own.
    directory(&root, &format!("(A;;0x20;;;{})", package.text().unwrap())).unwrap();
    let fixture = Fixture(root);
    let staged = fixture.0.join("code");
    directory(&staged, &format!("(A;OICI;GRGX;;;{})", package.text().unwrap())).unwrap();
    // Copy bytes only. The new image inherits the staging directory's ACL.
    io::copy(&mut fs::File::open(image).unwrap(), &mut fs::File::create_new(staged.join("probe.exe")).unwrap())
        .unwrap();
    fs::write(staged.join("public"), b"visible").unwrap();
    for (name, grant) in [
        ("profile", String::new()),
        ("other", format!("(A;OICI;GRGX;;;{})", other.text().unwrap())),
        ("shared", "(A;OICI;GRGX;;;AC)".to_owned()),
    ] {
        let path = fixture.0.join(name);
        directory(&path, &grant).unwrap();
        let marker = path.join("marker");
        fs::write(&marker, b"private").unwrap();
        assert_eq!(fs::read(&marker).unwrap(), b"private");
    }

    let listener = if mode == Check::Network {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let control = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
        drop(listener.accept().unwrap());
        drop(control);
        loopback(address.port()).unwrap();
        drop(listener.accept().unwrap());
        Some(listener)
    } else {
        None
    };
    let port = listener.as_ref().map(|listener| listener.local_addr().unwrap().port()).unwrap_or_default();

    let event = extra_event();
    // A control proves that signalling this handle would be observable in the parent.
    unsafe {
        check(SetEvent(event.as_raw_handle()));
        assert_eq!(WaitForSingleObject(event.as_raw_handle(), 0), WAIT_OBJECT_0);
        check(ResetEvent(event.as_raw_handle()));
    }
    let command = match mode {
        Check::QuickJs => "probe.exe --self-test",
        _ => "probe.exe --exact probe::appcontainer --ignored --nocapture",
    };
    let create = || Suspended::create(&staged, &package, "probe.exe", command).unwrap();
    let rejected = create();
    assert_eq!(rejected.run(mode, &other, port, &event).unwrap_err().to_string(), "wrong package SID");
    create().run(mode, &package, port, &event).unwrap();
    if let Some(listener) = listener {
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }
    // SAFETY: the parent still owns its private event.
    assert_eq!(unsafe { WaitForSingleObject(event.as_raw_handle(), 0) }, WAIT_TIMEOUT);
}

#[test]
#[ignore = "requires a local NTFS temp directory"]
fn source_handle() {
    let package = Package::fresh().unwrap();
    let root = std::env::temp_dir().join(format!("source-{}", package.text().unwrap()));
    directory(&root, "").unwrap();
    let fixture = Fixture(root);
    let path = fixture.0.join("plugin.json");
    fs::write(&path, b"manifest").unwrap();
    let mut file = plugin_sandbox::open_file(&path).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"manifest");
    assert!(fs::write(&path, b"changed").is_err());
    assert!(fs::rename(&path, fixture.0.join("new.json")).is_err());
    drop(file);
    // Use a real alternate stream, so an ordinary missing-file error cannot pass.
    let stream = fixture.0.join("plugin.json:stream");
    fs::write(&stream, b"other").unwrap();
    assert_eq!(fs::read(&stream).unwrap(), b"other");
    for bad in ["plugin.json:stream", "plugin.json.", "plugin.json ", "..", "missing.json"] {
        assert!(plugin_sandbox::open_file(&fixture.0.join(bad)).is_err());
    }
    // Junctions don't require Developer Mode. Only touch relative names in
    // the fresh, private fixture and prove the target itself is readable.
    use std::os::windows::process::CommandExt;
    let target = fixture.0.join("ordinary");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("main.js"), b"example").unwrap();
    plugin_sandbox::open_file(&target.join("main.js")).unwrap();
    let mklink = std::process::Command::new("cmd.exe")
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .current_dir(&fixture.0)
        .args(["/d", "/c", "mklink", "/j", "junction", "ordinary"])
        .output()
        .unwrap();
    assert!(mklink.status.success(), "{mklink:?}");
    let redirected = fixture.0.join("junction").join("main.js");
    assert_eq!(fs::read(&redirected).unwrap(), b"example");
    assert!(plugin_sandbox::open_file(&redirected).is_err());
    fs::hard_link(&path, fixture.0.join("copy.json")).unwrap();
    assert!(plugin_sandbox::open_file(&path).is_err());
    // Two versions of the Microsoft Store's package share an unchanged host this way.
    assert!(plugin_sandbox::open_host(&path, false).is_err());
    plugin_sandbox::open_host(&path, true).unwrap();
    assert!(plugin_sandbox::open_host(&redirected, true).is_err());
}

#[test]
#[ignore = "stage openarc-plugin-host.exe beside this test in an isolated Windows account"]
fn packaged_channel() {
    use std::io::{BufRead, BufReader, Write};
    let image = std::env::current_exe().unwrap().with_file_name("openarc-plugin-host.exe");
    let start = |source: &[u8]| {
        let (host, reader, mut writer) = plugin_sandbox::spawn(&image, false).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        let line = move || rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert_eq!(line(), "openarc-lpac-v1");
        writer.write_all(&(source.len() as u32).to_le_bytes()).unwrap();
        writer.write_all(source).unwrap();
        (host, writer, line)
    };
    let (repl, mut commands, repl_line) = start(b"");
    assert_eq!(repl_line(), r#"{"ready":true}"#);
    let (plugin, mut calls, plugin_line) = start(b"definePlugin({commands:{check:async()=>7*7}});");
    let ready = plugin_line();
    assert!(ready.contains(r#""commands":["check"]"#), "{ready}");
    calls.write_all(b"{\"call\":7,\"command\":\"check\"}\n").unwrap();
    commands.write_all(b"{\"call\":7,\"code\":\"6*7\"}\n").unwrap();
    let reply = repl_line();
    assert!(reply.contains(r#""text":"42""#), "{reply}");
    let reply = plugin_line();
    assert!(reply.contains(r#""result":49"#), "{reply}");
    assert_eq!(repl.try_wait().unwrap(), None);
    repl.kill().unwrap();
    assert!(repl.try_wait().unwrap().is_some());
    repl.kill().unwrap();
    assert_eq!(plugin.try_wait().unwrap(), None);
    calls.write_all(b"{\"call\":8,\"command\":\"check\"}\n").unwrap();
    let reply = plugin_line();
    assert!(reply.contains(r#""reply":8"#), "{reply}");
    drop(plugin);
    assert!(calls.write_all(b"{}\n").is_err());
}
