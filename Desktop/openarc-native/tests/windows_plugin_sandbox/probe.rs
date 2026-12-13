#[path = "launch.rs"]
mod launch;

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Networking::WinSock::WSAEACCES,
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        },
        FreeSid,
        Isolation::DeriveAppContainerSidFromAppContainerName,
        PSID, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{CreateDirectoryW, FILE_TYPE_PIPE, GetFileType, WriteFile},
    System::{
        Com::CoCreateGuid,
        Threading::{CreateEventW, ResetEvent, SetEvent, WaitForSingleObject},
    },
};

use super::{Isolation, MEMORY_LIMIT, REPLY, check_reply};

#[track_caller]
fn check(result: i32) {
    assert_ne!(result, 0, "{}", io::Error::last_os_error());
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

struct Package(PSID);

impl Package {
    fn fresh() -> Self {
        let mut id = windows_sys::core::GUID::default();
        // SAFETY: both functions fill out-parameters. Derive a fresh identity without creating a profile.
        unsafe {
            assert_eq!(CoCreateGuid(&mut id), 0);
            let name = format!(
                "OpenArc.Test.{:08x}{:04x}{:04x}{:016x}",
                id.data1,
                id.data2,
                id.data3,
                u64::from_be_bytes(id.data4)
            );
            let mut sid = null_mut();
            assert_eq!(DeriveAppContainerSidFromAppContainerName(wide(name).as_ptr(), &mut sid), 0);
            assert!(!sid.is_null());
            Self(sid)
        }
    }

    fn text(&self) -> String {
        let mut value = null_mut();
        // SAFETY: the live package SID yields a NUL-terminated SID string owned until LocalFree.
        unsafe {
            check(ConvertSidToStringSidW(self.0, &mut value));
            let length = (0..).take_while(|i| *value.add(*i) != 0).count();
            let text = String::from_utf16(std::slice::from_raw_parts(value, length));
            LocalFree(value.cast());
            text.unwrap()
        }
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        // SAFETY: the SID returned by DeriveAppContainerSidFromAppContainerName is ours.
        unsafe { FreeSid(self.0) };
    }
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

fn directory(path: &Path, grant: &str) {
    let acl = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW){grant}");
    let mut descriptor = null_mut();
    // SAFETY: create a new directory with a protected DACL. Never modify an existing ACL.
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(acl).as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ));
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let created = CreateDirectoryW(wide(path).as_ptr(), &security);
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        assert_ne!(created, 0, "{error}");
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

fn synthetic_child() {
    launch::require_container();
    let mut request = [0; 10];
    io::stdin().read_exact(&mut request).unwrap();
    let port = u16::from_le_bytes(request[..2].try_into().unwrap());
    let event = u64::from_le_bytes(request[2..].try_into().unwrap()) as HANDLE;
    let mut value = [0; 8];
    io::stdin().read_exact(&mut value).unwrap();
    let reply = u64::from_le_bytes(value) as HANDLE;
    // SAFETY: the synthetic event must not have crossed the handle allowlist. An invalid handle is expected.
    unsafe { SetEvent(event) };
    for key in ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "PATH", "CARGO_MANIFEST_DIR"] {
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
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let error = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(WSAEACCES), "expected WSAEACCES, got {error}");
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

    let package = Package::fresh();
    let other = Package::fresh();
    let root = std::env::temp_dir().join(format!("openarc-{}", package.text()));
    assert!(
        matches!(root.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    );
    // Let the package traverse the parent. Each sibling has to deny access on its own.
    directory(&root, &format!("(A;;0x20;;;{})", package.text()));
    let fixture = Fixture(root);
    let staged = fixture.0.join("code");
    directory(&staged, &format!("(A;OICI;GRGX;;;{})", package.text()));
    // Copy bytes only. The new image inherits the staging directory's ACL.
    io::copy(&mut fs::File::open(image).unwrap(), &mut fs::File::create_new(staged.join("probe.exe")).unwrap())
        .unwrap();
    fs::write(staged.join("public"), b"visible").unwrap();
    for (name, grant) in [
        ("profile", String::new()),
        ("other", format!("(A;OICI;GRGX;;;{})", other.text())),
        ("shared", "(A;OICI;GRGX;;;AC)".to_owned()),
    ] {
        let path = fixture.0.join(name);
        directory(&path, &grant);
        let marker = path.join("marker");
        fs::write(&marker, b"private").unwrap();
        assert_eq!(fs::read(&marker).unwrap(), b"private");
    }

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let control = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    drop(listener.accept().unwrap());
    drop(control);

    let event = extra_event();
    // A control proves that signalling this handle would be observable in the parent.
    unsafe {
        check(SetEvent(event.as_raw_handle()));
        assert_eq!(WaitForSingleObject(event.as_raw_handle(), 0), WAIT_OBJECT_0);
        check(ResetEvent(event.as_raw_handle()));
    }
    let mut request = [0; 10];
    request[..2].copy_from_slice(&address.port().to_le_bytes());
    request[2..].copy_from_slice(&(event.as_raw_handle() as u64).to_le_bytes());
    let rejected = launch::Suspended::create(&staged, &package);
    assert_eq!(rejected.run(&other, &request).unwrap_err(), "wrong package SID");
    launch::Suspended::create(&staged, &package).run(&package, &request).unwrap();
    // SAFETY: the parent still owns its private event.
    assert_eq!(unsafe { WaitForSingleObject(event.as_raw_handle(), 0) }, WAIT_TIMEOUT);
}
