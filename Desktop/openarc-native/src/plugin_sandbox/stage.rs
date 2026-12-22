//! Disposable package identity and read-only code directory. Do not grant access
//! to the installation directory or any folder containing user data.
use super::token::{check, require};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    NetworkManagement::WindowsFirewall::NetworkIsolationGetAppContainerConfig,
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        },
        EqualSid, FreeSid,
        Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile},
        PSID, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        FILE_TYPE_DISK, GetDriveTypeW, GetFileInformationByHandle, GetFileType, GetVolumeInformationByHandleW,
    },
    System::{
        Com::CoCreateGuid,
        Memory::{GetProcessHeap, HeapFree},
        WindowsProgramming::DRIVE_FIXED,
    },
};

pub(crate) fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

fn local(path: &Path) -> io::Result<()> {
    let mut components = path.components();
    let disk = matches!(components.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    let valid = |c| match c {
        Component::Normal(name) => {
            !name.encode_wide().any(|unit| unit == 0 || unit == b':' as u16)
                && !name.to_string_lossy().ends_with([' ', '.'])
        }
        _ => false,
    };
    require(
        disk && components.next() == Some(Component::RootDir) && components.all(valid),
        "expected an absolute local Windows path",
    )?;
    let root = path.ancestors().last().unwrap_or(path);
    // SAFETY: root is a NUL-terminated drive root. Remote shares and removable volumes cannot stage a host.
    require(unsafe { GetDriveTypeW(wide(root).as_ptr()) } == DRIVE_FIXED, "not a fixed volume")
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Directory,
    File,
    /// A file of the Microsoft Store's package. Windows gives a file that two versions share one copy with a name in
    /// each, so it has two names from the time an update is downloaded until the app restarts.
    PackageFile,
}

fn open(path: &Path, kind: Kind) -> io::Result<File> {
    let directory = kind == Kind::Directory;
    let mut options = OpenOptions::new();
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    // Hold every ancestor without delete sharing until the last component opens.
    if directory {
        options.access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ);
    } else {
        options.read(true).share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path)?;
    // SAFETY: reject devices before interpreting any file metadata.
    require(unsafe { GetFileType(file.as_raw_handle()) } == FILE_TYPE_DISK, "not a disk file")?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the output matches the handle query. Verify and use the same file.
    check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) })?;
    require(
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) == directory
            && (kind != Kind::File || info.nNumberOfLinks == 1),
        "unexpected link or file type",
    )?;
    Ok(file)
}

fn hold_directories(path: &Path) -> io::Result<Vec<File>> {
    local(path)?;
    let mut chain = path.ancestors().collect::<Vec<_>>();
    chain.reverse();
    let mut guards = Vec::new();
    for dir in chain {
        guards.push(open(dir, Kind::Directory)?);
    }
    let mut name = [0u16; 32];
    // SAFETY: a held directory and a writable file system name buffer.
    check(unsafe {
        GetVolumeInformationByHandleW(
            guards[0].as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    })?;
    require(name.starts_with(&wide("NTFS")), "expected NTFS")?;
    Ok(guards)
}

/// Read from this handle, never by reopening the path. The caller chooses the
/// trusted root and validates any relative manifest name before joining it.
pub fn open_file(path: &Path) -> io::Result<File> {
    open_kind(path, Kind::File)
}

/// The host program beside the app. `packaged` when the app is the Microsoft Store's package, whose files only
/// Windows writes ([`Kind::PackageFile`]).
pub fn open_host(path: &Path, packaged: bool) -> io::Result<File> {
    open_kind(path, if packaged { Kind::PackageFile } else { Kind::File })
}

fn open_kind(path: &Path, kind: Kind) -> io::Result<File> {
    local(path)?;
    let _parents = hold_directories(path.parent().ok_or_else(|| io::Error::other("missing parent"))?)?;
    open(path, kind)
}

pub(crate) struct Registration(Vec<u16>);
impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: only a fresh successful registration transfers this owned name.
        let status = unsafe { DeleteAppContainerProfile(self.0.as_ptr()) };
        if status != 0 {
            eprintln!("Cannot remove the temporary OpenArc AppContainer ({status:#x})");
        }
    }
}
pub(crate) struct Package {
    pub(crate) sid: PSID,
    pub(crate) registration: Option<Registration>,
}
impl Drop for Package {
    fn drop(&mut self) {
        // SAFETY: the SID belongs to this instance only.
        unsafe {
            FreeSid(self.sid);
        }
    }
}
impl Package {
    pub(crate) fn fresh() -> io::Result<Self> {
        let mut id = windows_sys::core::GUID::default();
        let mut sid = null_mut();
        // SAFETY: both functions fill out-parameters. Never reuse an existing identity.
        unsafe {
            require(CoCreateGuid(&mut id) == 0, "cannot obtain a fresh package name")?;
            let name = wide(format!(
                "OpenArc.Host.{:08x}{:04x}{:04x}{:016x}",
                id.data1,
                id.data2,
                id.data3,
                u64::from_be_bytes(id.data4)
            ));
            let status =
                CreateAppContainerProfile(name.as_ptr(), name.as_ptr(), name.as_ptr(), std::ptr::null(), 0, &mut sid);
            if status != 0 {
                return Err(io::Error::other(format!("cannot register disposable package ({status:#x})")));
            }
            let registration = Some(Registration(name));
            require(!sid.is_null(), "missing AppContainer SID")?;
            Ok(Self { sid, registration })
        }
    }
    pub(crate) fn text(&self) -> io::Result<String> {
        let mut value = null_mut();
        // SAFETY: live SID yields a NUL-terminated SID string owned until LocalFree.
        unsafe {
            check(ConvertSidToStringSidW(self.sid, &mut value))?;
            let length = (0..).take_while(|i| *value.add(*i) != 0).count();
            let text = String::from_utf16(std::slice::from_raw_parts(value, length));
            LocalFree(value.cast());
            text.map_err(io::Error::other)
        }
    }
    pub(super) fn check_loopback(&self) -> io::Result<()> {
        let mut n = 0;
        let mut entries = null_mut();
        // SAFETY: on success the Windows Firewall API returns n entries. Its contract
        // transfers each SID and the array separately, all using the process heap.
        unsafe {
            let status = NetworkIsolationGetAppContainerConfig(&mut n, &mut entries);
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            require(n == 0 || !entries.is_null(), "missing network policy")?;
            let mut valid = true;
            for i in 0..n as usize {
                let sid = (*entries.add(i)).Sid;
                valid &= !sid.is_null() && EqualSid(sid, self.sid) == 0;
                if !sid.is_null() {
                    HeapFree(GetProcessHeap(), 0, sid);
                }
            }
            if !entries.is_null() {
                HeapFree(GetProcessHeap(), 0, entries.cast());
            }
            require(valid, "invalid or exempt AppContainer network policy")
        }
    }
}

pub(crate) fn directory(path: &Path, grant: &str) -> io::Result<()> {
    let acl = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW){grant}");
    let mut descriptor = null_mut();
    // SAFETY: new, protected directory. No change to pre-existing ACLs.
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(acl).as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ))?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let created = check(CreateDirectoryW(wide(path).as_ptr(), &security));
        LocalFree(descriptor);
        created
    }
}

pub(super) struct Stage {
    pub(super) path: PathBuf,
    _parents: Vec<File>,
    directory: Option<File>,
    image: Option<File>,
}
impl Stage {
    pub(super) fn new(host: &Path, packaged: bool, package: &Package) -> io::Result<Self> {
        require(host.file_name() == Some(OsStr::new("openarc-plugin-host.exe")), "unexpected host name")?;
        let mut input = open_host(host, packaged)?;
        let sid = package.text()?;
        let root = std::env::temp_dir();
        let guards = hold_directories(&root)?;
        let path = root.join(format!("openarc-{sid}"));
        directory(&path, &format!("(A;OICI;GRGX;;;{sid})"))?;
        let mut stage = Self { path, _parents: guards, directory: None, image: None };
        stage.directory = Some(open(&stage.path, Kind::Directory)?);
        let image = stage.path.join("openarc-plugin-host.exe");
        let mut out = OpenOptions::new().create_new(true).write(true).share_mode(0).open(&image)?;
        io::copy(&mut input, &mut out)?;
        drop(out);
        // Keep the image read-only through creation. Compare the actual locked
        // bytes with the trusted source before mapping the executable.
        let mut locked = open(&image, Kind::File)?;
        use std::io::{Read, Seek};
        input.rewind()?;
        let mut original = [0; 16384];
        let mut staged = [0; 16384];
        loop {
            let n = input.read(&mut original)?;
            if n == 0 {
                break;
            }
            locked.read_exact(&mut staged[..n])?;
            require(staged[..n] == original[..n], "host image changed")?;
        }
        require(locked.read(&mut [0])? == 0, "longer host image")?;
        stage.image = Some(locked);
        Ok(stage)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        // Delete just our image, never a tree, while its ancestors are pinned.
        drop(self.image.take());
        if self.directory.is_some()
            && let Err(err) = fs::remove_file(self.path.join("openarc-plugin-host.exe"))
            && err.kind() != io::ErrorKind::NotFound
        {
            eprintln!("Cannot remove temporary OpenArc host: {err}");
        }
        drop(self.directory.take());
        if let Err(err) = fs::remove_dir(&self.path) {
            eprintln!("Cannot remove temporary OpenArc host directory: {err}");
        }
    }
}
