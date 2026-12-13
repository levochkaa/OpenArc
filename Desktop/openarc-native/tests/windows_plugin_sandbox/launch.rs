//! Only the test executable can be staged. No caller-supplied command, environment or plugin.

use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
    Security::{
        EqualSid, GetTokenInformation, SECURITY_CAPABILITIES, TOKEN_APPCONTAINER_INFORMATION, TOKEN_INFORMATION_CLASS,
        TOKEN_QUERY, TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer, TokenIsLessPrivilegedAppContainer,
    },
    System::{
        JobObjects::{
            CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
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

use super::{Isolation, Package, check, wide};

fn job() -> OwnedHandle {
    // SAFETY: a new unnamed job with default security. Only this process holds the handle.
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    assert!(!raw.is_null(), "{}", io::Error::last_os_error());
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = 256 << 20;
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

fn environment() -> Vec<u16> {
    let mut directory = [0u16; 32768];
    // SAFETY: the buffer has the supplied number of UTF-16 code units.
    let length = unsafe { GetWindowsDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    assert!((1..directory.len()).contains(&length));
    "SystemRoot=".encode_utf16().chain(directory[..length].iter().copied()).chain([0, 0]).collect()
}

pub(super) struct Suspended {
    job: OwnedHandle,
    process: OwnedHandle,
    thread: OwnedHandle,
    input: PipeWriter,
    output: PipeReader,
}

impl Suspended {
    pub fn create(directory: &Path, package: &Package) -> Self {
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
        let mut command = wide("probe.exe --exact probe::appcontainer --ignored --nocapture");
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
                environment().as_ptr().cast(),
                wide(directory).as_ptr(),
                &startup.StartupInfo,
                &mut info,
            )
        });
        // SAFETY: both handles were transferred on success. Closing the job kills even a suspended child.
        unsafe {
            Self {
                job,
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
        // SAFETY: valid handles and live output slots. We only query the token.
        unsafe {
            check(IsProcessInJob(process, self.job.as_raw_handle(), &mut in_job));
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
            less_privileged: query(TokenIsLessPrivilegedAppContainer)[0] as u32,
            // TokenCapabilities is TOKEN_GROUPS, whose first DWORD is GroupCount.
            capabilities: query(TokenCapabilities)[0] as u32,
            child_policy,
            same_package: !actual.is_null() && unsafe { EqualSid(actual, expected.0) != 0 },
            in_job: in_job != 0,
        }
    }

    pub fn run(mut self, expected: &Package, request: &[u8; 10]) -> Result<Vec<u8>, &'static str> {
        if let Err(reason) = self.inspect(expected).check() {
            // Kill the rejected probe without sending it anything or letting it run.
            drop(self.job);
            // SAFETY: the process handle remains live after its job closes.
            assert_eq!(unsafe { WaitForSingleObject(self.process.as_raw_handle(), 10000) }, WAIT_OBJECT_0);
            return Err(reason);
        }
        self.input.write_all(request).unwrap();
        drop(self.input);
        let mut status = 0;
        // SAFETY: this is the sole resume site, after checking the actual suspended child's token and job.
        unsafe {
            assert_eq!(ResumeThread(self.thread.as_raw_handle()), 1);
            assert_eq!(WaitForSingleObject(self.process.as_raw_handle(), 10000), WAIT_OBJECT_0);
            check(GetExitCodeProcess(self.process.as_raw_handle(), &mut status));
        }
        // Only this test process and its exited child owned pipe ends. Bound the libtest transcript.
        let mut transcript = Vec::new();
        self.output.take(4096).read_to_end(&mut transcript).unwrap();
        assert_eq!(status, 0, "probe exit {status:#x}: {}", String::from_utf8_lossy(&transcript));
        Ok(transcript)
    }
}

fn query_token(process: HANDLE) -> OwnedHandle {
    let mut token = null_mut();
    // SAFETY: a live process and out pointer. OpenProcessToken transfers ownership on success.
    unsafe {
        check(OpenProcessToken(process, TOKEN_QUERY, &mut token));
        OwnedHandle::from_raw_handle(token)
    }
}

pub(super) fn require_container() {
    // Even a renamed copy of the test cannot run the child probes with a desktop token.
    let token = query_token(unsafe { GetCurrentProcess() });
    assert_eq!(information(token.as_raw_handle(), TokenIsAppContainer)[0] as u32, 1);
    assert_eq!(information(token.as_raw_handle(), TokenIsLessPrivilegedAppContainer)[0] as u32, 1);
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
