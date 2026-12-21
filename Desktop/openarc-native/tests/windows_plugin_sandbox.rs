//! Windows launch checks, deliberately outside the browser.
//! See docs/windows-plugin-sandbox.md before running the ignored test.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "windows_plugin_sandbox/probe.rs"]
mod probe;

const MEMORY_LIMIT: usize = 256 << 20;
const REPLY: &[u8] = b"\nOPENARC-PROBE-OK\n";

/// The reply has its own pipe. Neither libtest output nor a diagnostic can stand in for it.
fn check_reply(mut reader: impl std::io::Read) -> Result<(), &'static str> {
    let mut bytes = [0; REPLY.len()];
    reader.read_exact(&mut bytes).map_err(|_| "missing or incomplete probe reply")?;
    if bytes != REPLY || !matches!(reader.read(&mut [0]), Ok(0)) {
        return Err("invalid probe reply");
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Isolation {
    container: u32,
    less_privileged: u32,
    capabilities: u32,
    child_policy: u32,
    same_package: bool,
    in_job: bool,
    limit_flags_match: bool,
    process_limit: u32,
    memory_limit: usize,
}

impl Isolation {
    fn check(self) -> Result<(), &'static str> {
        if self.container != 1 {
            return Err("not an AppContainer");
        }
        if self.less_privileged != 1 {
            return Err("not a less privileged AppContainer");
        }
        if self.capabilities != 0 {
            return Err("unexpected capabilities");
        }
        // PROCESS_MITIGATION_CHILD_PROCESS_POLICY.NoChildProcessCreation, with no exceptions.
        if self.child_policy != 1 {
            return Err("unexpected child process policy");
        }
        if !self.same_package {
            return Err("wrong package SID");
        }
        if !self.in_job {
            return Err("outside the private job");
        }
        if !self.limit_flags_match || self.process_limit != 1 || self.memory_limit != MEMORY_LIMIT {
            return Err("unexpected job limits");
        }
        Ok(())
    }
}

#[test]
fn require_every_constraint_before_resume() {
    let ok = Isolation {
        container: 1,
        less_privileged: 1,
        capabilities: 0,
        child_policy: 1,
        same_package: true,
        in_job: true,
        limit_flags_match: true,
        process_limit: 1,
        memory_limit: 256 << 20,
    };
    ok.check().unwrap();
    for invalid in [
        Isolation { container: 0, ..ok },
        Isolation { less_privileged: 0, ..ok },
        Isolation { less_privileged: 2, ..ok },
        Isolation { capabilities: 1, ..ok },
        Isolation { child_policy: 0, ..ok },
        Isolation { child_policy: 5, ..ok },
        Isolation { same_package: false, ..ok },
        Isolation { in_job: false, ..ok },
        Isolation { limit_flags_match: false, ..ok },
        Isolation { process_limit: 0, ..ok },
        Isolation { process_limit: 2, ..ok },
        Isolation { memory_limit: 0, ..ok },
        Isolation { memory_limit: (256 << 20) + 1, ..ok },
    ] {
        assert!(invalid.check().is_err());
    }
}

#[test]
fn require_one_complete_probe_reply() {
    use std::io::{Error, Read};
    check_reply(REPLY).unwrap();
    for size in 0..REPLY.len() {
        assert!(check_reply(&REPLY[..size]).is_err());
    }
    let mut wrong = REPLY.to_vec();
    wrong[0] ^= 1;
    for invalid in [wrong, [b"diagnostic".as_slice(), REPLY].concat(), REPLY.repeat(2), REPLY.repeat(300)] {
        assert!(check_reply(invalid.as_slice()).is_err());
    }
    struct InterruptedPipe;
    impl Read for InterruptedPipe {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(Error::other("lost channel"))
        }
    }
    assert!(check_reply(REPLY.chain(InterruptedPipe)).is_err());
}
