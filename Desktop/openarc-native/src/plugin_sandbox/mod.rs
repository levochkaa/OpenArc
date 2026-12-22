//! Launch only the packaged QuickJS helper, suspended in a private, one-process
//! job. No script or browser capability is transferred during bootstrap.
mod policy;
pub(crate) mod stage;
pub(crate) mod token;
use policy::{Isolation, MEMORY_LIMIT};
use stage::{Package, Registration, Stage, wide};
pub use stage::{open_file, open_host};
use std::io::{self, PipeReader, PipeWriter, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
pub use token::verify_current_process;
use token::{check, information, lpac, query_token, require};

use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, HANDLE_FLAG_INHERIT,
        SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::{
        EqualSid, SECURITY_CAPABILITIES, TOKEN_APPCONTAINER_INFORMATION, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
        TOKEN_QUERY, TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer,
    },
    Storage::Packaging::Appx::GetCurrentPackageFamilyName,
    System::{
        JobObjects::{
            CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
        },
        SystemInformation::GetWindowsDirectoryW,
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
            InitializeProcThreadAttributeList, OpenProcessToken, PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION,
            ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
            UpdateProcThreadAttribute, WaitForSingleObject,
        },
        WindowsProgramming::{
            PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT, PROCESS_CREATION_CHILD_PROCESS_RESTRICTED,
        },
    },
};

const JOB_FLAGS: u32 =
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY;

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: a new unnamed job with default security. Only this process holds the handle.
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_FLAGS;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = MEMORY_LIMIT;
    // SAFETY: the size and class describe the live limits structure.
    check(unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    })?;
    Ok(job)
}

/// The attribute list borrows its values through CreateProcessW.
struct Attributes<'a>(Vec<usize>, std::marker::PhantomData<&'a ()>);

impl<'a> Attributes<'a> {
    fn new(count: u32) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: the first call queries the size, the second writes into pointer-aligned storage.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut bytes);
            require(bytes > 0, "missing process attribute size")?;
            let mut words = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            check(InitializeProcThreadAttributeList(words.as_mut_ptr().cast(), count, 0, &mut bytes))?;
            Ok(Self(words, std::marker::PhantomData))
        }
    }

    #[track_caller]
    fn add<T>(&mut self, key: u32, value: &'a T) -> io::Result<()> {
        // SAFETY: each call below pairs the attribute with its Win32 type. No value moves before deletion.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.0.as_mut_ptr().cast(),
                0,
                key as usize,
                std::ptr::from_ref(value).cast(),
                size_of::<T>(),
                null_mut(),
                null(),
            )
        })
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: initialized once in new, backing allocation still live.
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

fn environment(staging: &Path) -> io::Result<Vec<u16>> {
    let mut directory = [0u16; 32768];
    // SAFETY: the buffer has the supplied number of UTF-16 code units.
    let length = unsafe { GetWindowsDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    require((1..directory.len()).contains(&length), "missing Windows directory")?;
    // Windows needs LOCALAPPDATA to construct an LPAC environment. Supply the
    // read-only stage, never the desktop user's directory.
    Ok("LOCALAPPDATA="
        .encode_utf16()
        .chain(wide(staging))
        .chain("SystemRoot=".encode_utf16())
        .chain(directory[..length].iter().copied())
        .chain([0, 0])
        .collect())
}

/// Whether this process has the identity of a package (the Microsoft Store's).
fn packaged() -> bool {
    let mut length = 0;
    // SAFETY: a zero length asks only for the size, which a process without a package has no name for.
    unsafe { GetCurrentPackageFamilyName(&mut length, null_mut()) == ERROR_INSUFFICIENT_BUFFER }
}

/// The Microsoft Store's package only: the person's token without the package's identity. Windows gives every
/// AppContainer that a process of the package starts the package's own capability, which opens the whole data folder
/// (the profile), and the check of the suspended process then rejects it. An ordinary process whose program is
/// not in the package's folder starts outside the package, with the same token without that identity. This one is
/// created suspended and never runs.
fn outside_package(image: &Path) -> io::Result<Option<OwnedHandle>> {
    if !packaged() {
        return Ok(None);
    }
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: the image name lives through creation. The handles are owned on success, and
    // the process ends before the token is used.
    unsafe {
        check(CreateProcessW(
            wide(image).as_ptr(),
            null_mut(),
            null(),
            null(),
            0,
            CREATE_SUSPENDED | CREATE_NO_WINDOW,
            null(),
            null(),
            &startup,
            &mut info,
        ))?;
        let process = OwnedHandle::from_raw_handle(info.hProcess);
        drop(OwnedHandle::from_raw_handle(info.hThread));
        let mut raw = null_mut();
        let opened = check(OpenProcessToken(
            process.as_raw_handle(),
            TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY,
            &mut raw,
        ));
        let token = opened.map(|()| OwnedHandle::from_raw_handle(raw));
        check(TerminateProcess(process.as_raw_handle(), 1))?;
        // The image is staged for one process. It must be closed before the stage is removed.
        require(WaitForSingleObject(process.as_raw_handle(), 10000) == WAIT_OBJECT_0, "helper did not exit")?;
        token.map(Some)
    }
}

/// Duplicate only into the verified process. The resulting value is meaningful
/// only there and never inheritable, including by concurrent browser launches.
pub(crate) fn duplicate(process: HANDLE, local: HANDLE) -> io::Result<u64> {
    let mut remote = null_mut();
    // SAFETY: both handles belong to this process. The target owns its duplicate.
    check(unsafe { DuplicateHandle(GetCurrentProcess(), local, process, &mut remote, 0, 0, DUPLICATE_SAME_ACCESS) })?;
    Ok(remote as u64)
}
pub(crate) struct Suspended {
    pub(crate) job: OwnedHandle,
    pub(crate) process: OwnedHandle,
    pub(crate) thread: OwnedHandle,
    pub(crate) input: PipeWriter,
    pub(crate) output: PipeReader,
}

impl Suspended {
    pub fn create(directory: &Path, package: &Package, image: &str, command: &str) -> io::Result<Self> {
        // A broken desktop Winsock installation cannot establish a boundary.
        use windows_sys::Win32::Networking::WinSock::{WSACleanup, WSADATA, WSAStartup};
        token::catalogs(false)?;
        let mut data = WSADATA::default();
        // SAFETY: WSADATA is writable. Balance only this call's startup.
        unsafe {
            let status = WSAStartup(0x0202, &mut data);
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status));
            }
            require(WSACleanup() == 0, "Winsock control cleanup failed")?;
        }
        package.check_loopback()?;
        let job = job()?;
        let (reader, input) = io::pipe()?;
        let (output, writer) = io::pipe()?;
        let handles = [reader.as_raw_handle(), writer.as_raw_handle()];
        for handle in handles {
            // SAFETY: only these child ends of the two anonymous pipes become inheritable.
            check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
        }
        let capabilities = SECURITY_CAPABILITIES { AppContainerSid: package.sid, ..Default::default() };
        let jobs = [job.as_raw_handle()];
        let outside = outside_package(&directory.join(image))?;
        let mut attributes = Attributes::new(5)?;
        attributes.add(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
        attributes.add(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            &PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT,
        )?;
        attributes.add(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &PROCESS_CREATION_CHILD_PROCESS_RESTRICTED)?;
        attributes.add(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        attributes.add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[1];
        startup.StartupInfo.hStdError = handles[1];
        startup.lpAttributeList = attributes.0.as_mut_ptr().cast();
        let mut info = PROCESS_INFORMATION::default();
        let mut command = wide(command);
        let env = environment(directory)?;
        // SAFETY: the full image name, working directory, environment, writable command and attribute storage
        // all live through creation. The job takes effect at creation, including on a later verification failure.
        check(unsafe {
            // Without a token of its own the process gets this one's, as CreateProcessW gives it.
            CreateProcessAsUserW(
                outside.as_ref().map_or(null_mut(), |token| token.as_raw_handle()),
                wide(directory.join(image)).as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                env.as_ptr().cast(),
                wide(directory).as_ptr(),
                &startup.StartupInfo,
                &mut info,
            )
        })?;
        // SAFETY: both handles were transferred on success. Closing the job kills even a suspended child.
        unsafe {
            Ok(Self {
                job,
                process: OwnedHandle::from_raw_handle(info.hProcess),
                thread: OwnedHandle::from_raw_handle(info.hThread),
                input,
                output,
            })
        }
    }

    pub(crate) fn inspect(&self, expected: &Package) -> io::Result<()> {
        let process = self.process.as_raw_handle();
        let mut in_job = 0;
        let child_policy = token::child_policy(process)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        let mut size = 0;
        // SAFETY: both handles and the output buffers for job and process policy stay live.
        unsafe {
            check(IsProcessInJob(process, self.job.as_raw_handle(), &mut in_job))?;
            check(QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                &mut size,
            ))?;
            require(size as usize == size_of_val(&limits), "short job response")?;
        }
        let token = query_token(process)?;
        let query = |class| information(token.as_raw_handle(), class);
        let sid = query(TokenAppContainerSid)?;
        // SAFETY: the result starts with TOKEN_APPCONTAINER_INFORMATION and owns the pointed-to SID.
        let actual = unsafe { (*sid.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer };
        Isolation {
            container: query(TokenIsAppContainer)?[0] as u32,
            less_privileged: lpac(token.as_raw_handle())?,
            // TokenCapabilities is TOKEN_GROUPS, whose first DWORD is GroupCount.
            capabilities: query(TokenCapabilities)?[0] as u32,
            child_policy,
            same_package: !actual.is_null() && unsafe { EqualSid(actual, expected.sid) != 0 },
            in_job: in_job != 0,
            limit_flags_match: limits.BasicLimitInformation.LimitFlags == JOB_FLAGS,
            process_limit: limits.BasicLimitInformation.ActiveProcessLimit,
            memory_limit: limits.ProcessMemoryLimit,
        }
        .check()
        .map_err(|reason| io::Error::new(io::ErrorKind::PermissionDenied, reason))
    }
}

/// Owns the job, process and staging lifetime. Dropping this value stops the host.
pub struct Sandbox {
    job: OwnedHandle,
    process: OwnedHandle,
    _stage: Stage,
    _registration: Registration,
}
impl Sandbox {
    pub fn kill(&self) -> io::Result<()> {
        if self.try_wait()?.is_none() {
            // SAFETY: only this sandbox's job can be affected.
            let result = check(unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) });
            if self.try_wait()?.is_none() {
                result?;
            }
        }
        // SAFETY: the process handle stays open across the bounded wait.
        require(
            unsafe { WaitForSingleObject(self.process.as_raw_handle(), 10000) } == WAIT_OBJECT_0,
            "host did not exit",
        )
    }
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        let mut status = 0;
        // SAFETY: read the exit code only after the process is signalled.
        unsafe {
            match WaitForSingleObject(self.process.as_raw_handle(), 0) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    check(GetExitCodeProcess(self.process.as_raw_handle(), &mut status))?;
                    Ok(Some(status))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

/// The caller must select the trusted packaged executable and require the
/// host's acknowledgement on the private reader before sending any source.
/// `packaged` is [`open_host`]'s.
pub fn spawn(host: &Path, packaged: bool) -> io::Result<(Sandbox, PipeReader, PipeWriter)> {
    let mut package = Package::fresh()?;
    let stage = Stage::new(host, packaged, &package)?;
    let child = Suspended::create(
        &stage.path,
        &package,
        "openarc-plugin-host.exe",
        "openarc-plugin-host.exe --windows-lpac-v1",
    )?;
    child.inspect(&package)?;
    let Suspended { job, process, thread, mut input, output } = child;
    let sandbox = Sandbox {
        job,
        process,
        _stage: stage,
        _registration: package.registration.take().ok_or_else(|| io::Error::other("missing registration"))?,
    };
    let (request, writer) = io::pipe()?;
    let (reader, reply) = io::pipe()?;
    for handle in [request.as_raw_handle(), reply.as_raw_handle()] {
        let remote = duplicate(sandbox.process.as_raw_handle(), handle)?;
        input.write_all(&remote.to_le_bytes())?;
    }
    drop((input, output, request, reply));
    // SAFETY: the initial thread remains suspended until we have verified
    // the token, job and mitigations, and transferred just the two endpoints.
    require(unsafe { ResumeThread(thread.as_raw_handle()) } == 1, "could not resume verified host")?;
    Ok((sandbox, reader, writer))
}

#[test]
fn desktop_token_cannot_pass_lpac_attestation() {
    // SAFETY: a pseudo-handle for this process stays valid for the entire test.
    let token = query_token(unsafe { GetCurrentProcess() }).unwrap();
    assert_eq!(lpac(token.as_raw_handle()).unwrap(), 0);
    assert!(token::verify_current_process().is_err());
}
