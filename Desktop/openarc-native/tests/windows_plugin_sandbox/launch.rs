//! Exercise the production launcher against synthetic inputs.
use super::super::plugin_sandbox::{Suspended, duplicate};
use super::{Check, Package, check, check_reply};
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, WAIT_OBJECT_0},
    System::{
        Pipes::PeekNamedPipe,
        Threading::{GetCurrentProcess, GetExitCodeProcess, ResumeThread, WaitForSingleObject},
    },
};

#[test]
fn round_trip_with_local_reply_handle() {
    let (reader, writer) = io::pipe().unwrap();
    // SAFETY: for this test alone the target is the current process. We own the duplicate.
    let copy = unsafe {
        let raw = duplicate(GetCurrentProcess(), writer.as_raw_handle()).unwrap();
        OwnedHandle::from_raw_handle(raw as _)
    };
    drop(writer);
    super::respond(copy.as_raw_handle());
    drop(copy);
    check_reply(reader).unwrap();
}

impl Suspended {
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

    pub(super) fn run(mut self, mode: Check, expected: &Package, port: u16, event: &OwnedHandle) -> io::Result<()> {
        if let Err(reason) = self.inspect(expected) {
            // Kill the rejected probe without sending it anything or letting it run.
            drop(self.job);
            // SAFETY: the process handle remains live after its job closes.
            assert_eq!(unsafe { WaitForSingleObject(self.process.as_raw_handle(), 10000) }, WAIT_OBJECT_0);
            return Err(reason);
        }
        self.check_event(event);
        let reply = if mode == Check::QuickJs {
            // The real host accepts only a fixed diagnostic. It receives no input.
            None
        } else {
            let (reply, writer) = io::pipe()?;
            let remote = duplicate(self.process.as_raw_handle(), writer.as_raw_handle())?;
            self.input.write_all(&port.to_le_bytes()).unwrap();
            self.input.write_all(&remote.to_le_bytes()).unwrap();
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
                return Err(io::ErrorKind::TimedOut.into());
            }
            check(GetExitCodeProcess(self.process.as_raw_handle(), &mut status));
        }
        // The reply writer died with the child. Never wait for EOF on the inherited diagnostics pipe.
        if status != 0 || mode == Check::QuickJs {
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
            assert_eq!(output.trim(), "QuickJS SDK and REPL self-test passed.");
        }
        if let Some(mut reply) = reply {
            if port != 0 {
                use std::io::Read;
                let mut echoed = [0; 2];
                reply.read_exact(&mut echoed)?;
                assert_eq!(u16::from_le_bytes(echoed), port);
            }
            check_reply(reply).map_err(io::Error::other)?;
        }
        Ok(())
    }
}
