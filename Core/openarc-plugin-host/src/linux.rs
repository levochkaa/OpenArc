//! Trusted startup reads just the manifest's entry. Before QuickJS starts, seccomp confines both threads.
//! No path or socket operations after that point, including through an inherited descriptor.

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::{CHANNEL_FD, LINE_LIMIT};

pub(super) fn prepare() {
    let probe = std::env::args().nth(1).as_deref() == Some("--probe-linux-v1");
    // SAFETY: no pointers. Before any worker starts, discard inherited descriptors and disable core dumps.
    unsafe {
        if libc::syscall(libc::SYS_close_range, if probe { 3u32 } else { 4u32 }, u32::MAX, 0u32) != 0
            || libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) != 0
            || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
        {
            std::process::exit(2);
        }
    }
    if probe {
        let supported = open_beneath(libc::AT_FDCWD, ".", libc::O_PATH).is_ok() && confine(CHANNEL_FD);
        std::process::exit(if supported { 0 } else { 2 });
    }
    // Check fd 3 before opening any files or taking ownership of it.
    // SAFETY: getpeername writes at most the supplied buffer length.
    unsafe {
        let mut address: libc::sockaddr_storage = std::mem::zeroed();
        let mut size = size_of_val(&address) as libc::socklen_t;
        if libc::getpeername(CHANNEL_FD, (&raw mut address).cast(), &mut size) != 0
            || i32::from(address.ss_family) != libc::AF_UNIX
        {
            std::process::exit(2);
        }
    }
}

fn open_beneath(directory: i32, path: &str, flags: i32) -> io::Result<File> {
    let path = CString::new(path)?;
    // SAFETY: open_how contains integers. The kernel copies both arguments during the call.
    unsafe {
        let mut how: libc::open_how = std::mem::zeroed();
        how.flags = (flags | libc::O_CLOEXEC) as u64;
        how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_XDEV;
        let fd = libc::syscall(libc::SYS_openat2, directory, path.as_ptr(), &how, size_of_val(&how));
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd as i32))
    }
}

pub(super) fn read_main(folder: &str, main: &str) -> io::Result<String> {
    if !Path::new(folder).is_absolute() || !main.ends_with(".js") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(folder)?;
    let file = open_beneath(directory.as_raw_fd(), main, libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > LINE_LIMIT as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut source = String::new();
    if file.take(LINE_LIMIT as u64 + 1).read_to_string(&mut source)? > LINE_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(source)
}

pub(super) fn confine(reader: i32) -> bool {
    use libc::*;
    // Linux audit ABI tags, little-endian LP64 only. No compatibility ABI or x32 syscall numbers.
    let arch = match (std::env::consts::ARCH, cfg!(target_endian = "little"), size_of::<usize>()) {
        ("x86_64", true, 8) => 0xc000_003e,
        ("aarch64", true, 8) => 0xc000_00b7,
        _ => return false,
    };
    let load = |offset: usize| sock_filter { code: (BPF_LD | BPF_W | BPF_ABS) as u16, jt: 0, jf: 0, k: offset as u32 };
    let jump = |op, k, jt, jf| sock_filter { code: (BPF_JMP | op | BPF_K) as u16, jt, jf, k };
    let ret = |k| sock_filter { code: (BPF_RET | BPF_K) as u16, jt: 0, jf: 0, k };
    let arg = |index: usize| load(std::mem::offset_of!(seccomp_data, args) + 8 * index);
    let deny = || ret(SECCOMP_RET_ERRNO | EPERM as u32);
    let allow = || ret(SECCOMP_RET_ALLOW);
    let mut filter = vec![
        load(std::mem::offset_of!(seccomp_data, arch)),
        jump(BPF_JEQ, arch, 1, 0),
        ret(SECCOMP_RET_KILL_PROCESS),
        load(std::mem::offset_of!(seccomp_data, nr)),
    ];
    // Every matching block terminates. On a miss the accumulator still holds the syscall number.
    for (call, fd) in [(SYS_read, reader), (SYS_write, CHANNEL_FD)] {
        filter.extend([jump(BPF_JEQ, call as u32, 0, 4), arg(0), jump(BPF_JEQ, fd as u32, 0, 1), allow(), deny()]);
    }
    // QuickJS is an interpreter. Its allocator only needs anonymous, non-executable mappings.
    filter.extend([
        jump(BPF_JEQ, SYS_mmap as u32, 0, 6),
        arg(3),
        jump(BPF_JSET, MAP_ANONYMOUS as u32, 0, 3),
        arg(2),
        jump(BPF_JSET, PROT_EXEC as u32, 1, 0),
        allow(),
        deny(),
        jump(BPF_JEQ, SYS_mprotect as u32, 0, 4),
        arg(2),
        jump(BPF_JSET, PROT_EXEC as u32, 1, 0),
        allow(),
        deny(),
    ]);
    for call in [
        SYS_brk,
        SYS_munmap,
        SYS_mremap,
        SYS_madvise,
        SYS_futex,
        SYS_sched_yield,
        SYS_clock_gettime,
        SYS_gettimeofday,
        SYS_getrandom,
        SYS_rt_sigreturn,
        SYS_rt_sigprocmask,
        SYS_sigaltstack,
        SYS_close,
        SYS_exit,
        SYS_exit_group,
    ] {
        filter.extend([jump(BPF_JEQ, call as u32, 0, 1), allow()]);
    }
    filter.push(deny());
    let program = sock_fprog { len: filter.len() as u16, filter: filter.as_mut_ptr() };
    // SAFETY: the program and its instructions live through seccomp. TSYNC can also return a positive
    // thread ID on failure. Only zero means the reader and the interpreter share the filter.
    unsafe {
        syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, &program) == 0
            && syscall(SYS_getpid) == -1
            && io::Error::last_os_error().raw_os_error() == Some(EPERM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_a_single_regular_entry_beneath_the_plugin_can_be_loaded() {
        let dir = std::env::temp_dir().join(format!("openarc-entry-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.js"), "42").unwrap();
        symlink("src", dir.join("linked")).unwrap();
        symlink("src/main.js", dir.join("alias.js")).unwrap();
        let read = |name| read_main(dir.to_str().unwrap(), name);
        assert_eq!(read("src/main.js").unwrap(), "42");
        for name in ["linked/main.js", "alias.js", "../main.js", "/main.js"] {
            assert!(read(name).is_err());
        }
        std::fs::hard_link(dir.join("src/main.js"), dir.join("hard.js")).unwrap();
        assert!(read("hard.js").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn filter_denies_other_io_and_processes_on_both_threads() {
        const CHILD: &str = "OPENARC_SECCOMP_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "linux::tests::filter_denies_other_io_and_processes_on_both_threads"])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(42));
            return;
        }
        // Use invalid arguments so even a policy regression cannot open a file, start a program or send data.
        fn denied() -> bool {
            use libc::*;
            [SYS_openat, SYS_read, SYS_write, SYS_socket, SYS_connect, SYS_sendmsg, SYS_execve, SYS_dup, SYS_ptrace]
                .into_iter()
                .all(|call| unsafe {
                    syscall(call, -1i64, 0i64, 0i64, 0i64, 0i64, 0i64) == -1
                        && io::Error::last_os_error().raw_os_error() == Some(EPERM)
                })
        }
        let (send, receive) = std::sync::mpsc::channel();
        // As in run_plugin, let Rust and libc initialize the reader before TSYNC.
        // Keep the second rendezvous so both probes run only after confinement.
        let (ready, started) = std::sync::mpsc::sync_channel(0);
        let worker = std::thread::spawn(move || {
            ready.send(()).unwrap();
            receive.recv().unwrap();
            denied()
        });
        started.recv().unwrap();
        assert_eq!(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }, 0);
        assert!(confine(4));
        send.send(()).unwrap();
        let success = denied() && worker.join().unwrap();
        // SAFETY: terminate this isolated test process without running the now-confined harness.
        unsafe { libc::_exit(if success { 42 } else { 1 }) }
    }
}
