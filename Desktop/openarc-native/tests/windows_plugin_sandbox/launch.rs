//! Stage only the test or a fixed QuickJS diagnostic. No plugin or script input.

use std::io::{self, PipeReader, PipeWriter, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
    },
    Security::{
        EqualSid, GetTokenInformation, SECURITY_CAPABILITIES, TOKEN_APPCONTAINER_INFORMATION, TOKEN_DUPLICATE,
        TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer,
    },
    System::{
        JobObjects::{
            CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject, SetInformationJobObject,
        },
        Pipes::{CreatePipe, PeekNamedPipe},
        SystemInformation::GetWindowsDirectoryW,
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
            GetProcessMitigationPolicy, InitializeProcThreadAttributeList, OpenProcessToken,
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ProcessChildProcessPolicy, ResumeThread,
            STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
        },
        WindowsProgramming::{
            PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT, PROCESS_CREATION_CHILD_PROCESS_RESTRICTED,
        },
    },
};

use super::{Check, Isolation, MEMORY_LIMIT, Package, check, check_reply, wide};

const JOB_FLAGS: u32 =
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY;

fn job() -> OwnedHandle {
    // SAFETY: a new unnamed job with default security. Only this process holds the handle.
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    assert!(!raw.is_null(), "{}", io::Error::last_os_error());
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
    });
    job
}

/// The attribute list borrows its values through CreateProcessW.
struct Attributes<'a>(Vec<usize>, std::marker::PhantomData<&'a ()>);

impl<'a> Attributes<'a> {
    fn new(count: u32) -> Self {
        let mut bytes = 0;
        // SAFETY: the first call queries the size, the second writes into pointer-aligned storage.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut bytes);
            assert!(bytes > 0);
            let mut words = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            check(InitializeProcThreadAttributeList(words.as_mut_ptr().cast(), count, 0, &mut bytes));
            Self(words, std::marker::PhantomData)
        }
    }

    #[track_caller]
    fn add<T>(&mut self, key: u32, value: &'a T) {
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
        });
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: initialized once in new, backing allocation still live.
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

fn environment(staging: &Path) -> Vec<u16> {
    let mut directory = [0u16; 32768];
    // SAFETY: the buffer has the supplied number of UTF-16 code units.
    let length = unsafe { GetWindowsDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    assert!((1..directory.len()).contains(&length));
    // Windows needs LOCALAPPDATA to construct an LPAC environment. Supply the
    // read-only stage, never the desktop user's directory.
    "LOCALAPPDATA="
        .encode_utf16()
        .chain(wide(staging))
        .chain("SystemRoot=".encode_utf16())
        .chain(directory[..length].iter().copied())
        .chain([0, 0])
        .collect()
}

/// Create a synchronous pipe with no inheritable ends. Only the verified process gets a writer.
/// The returned handle is in the target process, not the caller.
fn reply_pipe(process: HANDLE) -> (PipeReader, HANDLE) {
    let (mut read, mut write, mut remote) = (null_mut(), null_mut(), null_mut());
    // SAFETY: CreatePipe fills both slots with new handles. Null security attributes disable inheritance.
    unsafe {
        check(CreatePipe(&mut read, &mut write, null(), 0));
        let reader = PipeReader::from_raw_handle(read);
        let writer = OwnedHandle::from_raw_handle(write);
        check(DuplicateHandle(
            GetCurrentProcess(),
            writer.as_raw_handle(),
            process,
            &mut remote,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        ));
        (reader, remote)
    }
}

#[test]
fn round_trip_with_local_reply_handle() {
    // SAFETY: for this test alone the target is the current process. We own the duplicate.
    let (reader, writer) = unsafe {
        let (reader, raw) = reply_pipe(GetCurrentProcess());
        (reader, OwnedHandle::from_raw_handle(raw))
    };
    super::respond(writer.as_raw_handle());
    drop(writer);
    check_reply(reader).unwrap();
}

pub(super) struct Suspended {
    job: OwnedHandle,
    mode: Check,
    process: OwnedHandle,
    thread: OwnedHandle,
    input: PipeWriter,
    output: PipeReader,
}

impl Suspended {
    pub fn create(directory: &Path, package: &Package, mode: Check) -> Self {
        let job = job();
        let (reader, input) = io::pipe().unwrap();
        let (output, writer) = io::pipe().unwrap();
        let handles = [reader.as_raw_handle(), writer.as_raw_handle()];
        for handle in handles {
            // SAFETY: only these child ends of the two anonymous pipes become inheritable.
            check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) });
        }
        let capabilities = SECURITY_CAPABILITIES { AppContainerSid: package.0, ..Default::default() };
        let jobs = [job.as_raw_handle()];
        let mut attributes = Attributes::new(5);
        attributes.add(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities);
        attributes.add(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            &PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT,
        );
        attributes.add(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &PROCESS_CREATION_CHILD_PROCESS_RESTRICTED);
        attributes.add(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs);
        attributes.add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles);
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[1];
        startup.StartupInfo.hStdError = handles[1];
        startup.lpAttributeList = attributes.0.as_mut_ptr().cast();
        let mut info = PROCESS_INFORMATION::default();
        let mut command = wide(match mode {
            Check::QuickJs => "probe.exe --self-test",
            _ => "probe.exe --exact probe::appcontainer --ignored --nocapture",
        });
        // SAFETY: the full image name, working directory, environment, writable command and attribute storage
        // all live through creation. The job takes effect at creation, including on a later verification failure.
        check(unsafe {
            CreateProcessW(
                wide(directory.join("probe.exe")).as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                environment(directory).as_ptr().cast(),
                wide(directory).as_ptr(),
                &startup.StartupInfo,
                &mut info,
            )
        });
        // SAFETY: both handles were transferred on success. Closing the job kills even a suspended child.
        unsafe {
            Self {
                job,
                mode,
                process: OwnedHandle::from_raw_handle(info.hProcess),
                thread: OwnedHandle::from_raw_handle(info.hThread),
                input,
                output,
            }
        }
    }

    fn inspect(&self, expected: &Package) -> Isolation {
        let process = self.process.as_raw_handle();
        let mut in_job = 0;
        let mut child_policy = 0u32;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        let mut size = 0;
        // SAFETY: both handles and the output buffers for job and process policy stay live.
        unsafe {
            check(IsProcessInJob(process, self.job.as_raw_handle(), &mut in_job));
            check(QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                &mut size,
            ));
            assert_eq!(size as usize, size_of_val(&limits));
            check(GetProcessMitigationPolicy(
                process,
                ProcessChildProcessPolicy,
                (&raw mut child_policy).cast(),
                size_of::<u32>(),
            ));
        }
        let token = query_token(process);
        let query = |class| information(token.as_raw_handle(), class);
        let sid = query(TokenAppContainerSid);
        // SAFETY: the result starts with TOKEN_APPCONTAINER_INFORMATION and owns the pointed-to SID.
        let actual = unsafe { (*sid.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer };
        Isolation {
            container: query(TokenIsAppContainer)[0] as u32,
            less_privileged: lpac(token.as_raw_handle()),
            // TokenCapabilities is TOKEN_GROUPS, whose first DWORD is GroupCount.
            capabilities: query(TokenCapabilities)[0] as u32,
            child_policy,
            same_package: !actual.is_null() && unsafe { EqualSid(actual, expected.0) != 0 },
            in_job: in_job != 0,
            limit_flags_match: limits.BasicLimitInformation.LimitFlags == JOB_FLAGS,
            process_limit: limits.BasicLimitInformation.ActiveProcessLimit,
            memory_limit: limits.ProcessMemoryLimit,
        }
    }

    fn check_event(&self, event: &OwnedHandle) {
        use windows_sys::Win32::Foundation::{CompareObjectHandles, ERROR_INVALID_HANDLE};
        // An inherited handle retains its index. Check before resume: after startup a
        // recycled value can refer to an unrelated object, which must not be signalled.
        let mut duplicate = null_mut();
        // SAFETY: this process owns the process handle and the comparison event. Any
        // returned duplicate belongs to the parent and is closed immediately.
        unsafe {
            if DuplicateHandle(
                self.process.as_raw_handle(),
                event.as_raw_handle(),
                GetCurrentProcess(),
                &mut duplicate,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            ) == 0
            {
                assert_eq!(io::Error::last_os_error().raw_os_error(), Some(ERROR_INVALID_HANDLE as i32));
            } else {
                let copy = OwnedHandle::from_raw_handle(duplicate);
                assert_eq!(CompareObjectHandles(copy.as_raw_handle(), event.as_raw_handle()), 0);
            }
        }
    }

    pub fn run(mut self, expected: &Package, port: u16, event: &OwnedHandle) -> Result<(), &'static str> {
        if let Err(reason) = self.inspect(expected).check() {
            // Kill the rejected probe without sending it anything or letting it run.
            drop(self.job);
            // SAFETY: the process handle remains live after its job closes.
            assert_eq!(unsafe { WaitForSingleObject(self.process.as_raw_handle(), 10000) }, WAIT_OBJECT_0);
            return Err(reason);
        }
        self.check_event(event);
        let reply = if self.mode == Check::QuickJs {
            // The real host accepts only a fixed diagnostic. It receives no input.
            None
        } else {
            let (reply, remote) = reply_pipe(self.process.as_raw_handle());
            self.input.write_all(&port.to_le_bytes()).unwrap();
            self.input.write_all(&(remote as u64).to_le_bytes()).unwrap();
            Some(reply)
        };
        drop(self.input);
        let mut status = 0;
        // SAFETY: this is the sole resume site, after checking the actual suspended child's token and job.
        unsafe {
            assert_eq!(ResumeThread(self.thread.as_raw_handle()), 1);
            if WaitForSingleObject(self.process.as_raw_handle(), 10000) != WAIT_OBJECT_0 {
                drop(self.job);
                assert_eq!(WaitForSingleObject(self.process.as_raw_handle(), 10000), WAIT_OBJECT_0);
                return Err("LPAC child timed out");
            }
            check(GetExitCodeProcess(self.process.as_raw_handle(), &mut status));
        }
        // The reply writer died with the child. Never wait for EOF on the inherited diagnostics pipe.
        if status != 0 || self.mode == Check::QuickJs {
            let mut bytes = [0; 4096];
            let mut count = 0;
            // SAFETY: read at most the buffer length. Diagnostics are optional on a broken pipe.
            unsafe {
                PeekNamedPipe(
                    self.output.as_raw_handle(),
                    bytes.as_mut_ptr().cast(),
                    bytes.len() as u32,
                    &mut count,
                    null_mut(),
                    null_mut(),
                );
            }
            let output = String::from_utf8_lossy(&bytes[..count as usize]);
            assert_eq!(status, 0, "probe exit {status:#x}: {output}");
            // An old --self-test only evaluated a constant. Zero exit alone is insufficient.
            assert_eq!(
                output.trim(),
                "QuickJS SDK and REPL self-test passed. Windows plugin execution remains disabled."
            );
        }
        reply.map_or(Ok(()), check_reply)
    }
}

fn query_token(process: HANDLE) -> OwnedHandle {
    let mut token = null_mut();
    // SAFETY: a live process and out pointer. OpenProcessToken transfers ownership on success.
    unsafe {
        check(OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE, &mut token));
        OwnedHandle::from_raw_handle(token)
    }
}

pub(super) fn require_container() {
    // Even a renamed copy of the test cannot run the child probes with a desktop token.
    let token = query_token(unsafe { GetCurrentProcess() });
    assert_eq!(information(token.as_raw_handle(), TokenIsAppContainer)[0] as u32, 1);
    assert_eq!(lpac(token.as_raw_handle()), 1);
}

fn information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Box<[usize; 64]> {
    // TokenAppContainerSid contains a pointer into this allocation. Keep its address stable.
    let mut buffer = Box::new([0usize; 64]);
    let mut bytes = 0;
    // SAFETY: pointer-aligned output. Size failure (including unexpectedly many capabilities) aborts the test.
    check(unsafe {
        GetTokenInformation(token, class, buffer.as_mut_ptr().cast(), size_of_val(&*buffer) as u32, &mut bytes)
    });
    assert!(
        bytes >= if class == TokenAppContainerSid { size_of::<TOKEN_APPCONTAINER_INFORMATION>() as u32 } else { 4 }
    );
    buffer
}

/// On Windows 11 GetTokenInformation(TokenIsLessPrivilegedAppContainer) can return
/// ERROR_INVALID_PARAMETER. Always test the two effective permissions as well. Only a
/// restricted package should get bit 2 and fail to get bit 1. Everyone grants both
/// for the ordinary side of the token. Missing grants or API failures fail closed.
fn lpac(token: HANDLE) -> u32 {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::{
        AccessCheck,
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        DuplicateToken, SecurityIdentification,
    };
    let mut flag = 0u32;
    let mut size = 0;
    // SAFETY: DWORD storage with a live size out-parameter. Honor an explicit negative
    // answer on systems that expose this query, even when the access checks succeed.
    let supported = unsafe {
        GetTokenInformation(
            token,
            windows_sys::Win32::Security::TokenIsLessPrivilegedAppContainer,
            (&raw mut flag).cast(),
            size_of_val(&flag) as u32,
            &mut size,
        )
    };
    if supported == 0 {
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER as i32)
        );
    } else if flag != 1 || size as usize != size_of_val(&flag) {
        return 0;
    }
    let mut descriptor = null_mut();
    let mut identification = null_mut();
    // SAFETY: AccessCheck needs an impersonation token. Identification is sufficient.
    // The synthetic descriptor names no real object and grants no access outside this check.
    unsafe {
        check(DuplicateToken(token, SecurityIdentification, &mut identification));
        let identification = OwnedHandle::from_raw_handle(identification);
        let acl = wide("O:SYG:SYD:P(A;;0x3;;;WD)(A;;0x1;;;AC)(A;;0x2;;;S-1-15-2-2)");
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ));
        let mut granted = 0;
        let mut status = 0;
        let mut privileges = [0usize; 64];
        let mut bytes = size_of_val(&privileges) as u32;
        const MAXIMUM_ALLOWED: u32 = 0x02000000;
        let result = AccessCheck(
            descriptor,
            identification.as_raw_handle(),
            MAXIMUM_ALLOWED,
            &Default::default(),
            privileges.as_mut_ptr().cast(),
            &mut bytes,
            &mut granted,
            &mut status,
        );
        let error = io::Error::last_os_error();
        LocalFree(descriptor.cast());
        assert_ne!(result, 0, "{error}");
        u32::from(status != 0 && granted == 2)
    }
}

#[test]
fn desktop_token_cannot_pass_lpac_attestation() {
    // SAFETY: a pseudo-handle for this process stays valid for the entire test.
    let token = query_token(unsafe { GetCurrentProcess() });
    assert_eq!(lpac(token.as_raw_handle()), 0);
}
