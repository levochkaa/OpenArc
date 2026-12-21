//! Windows launch checks, deliberately outside the browser.
//! See docs/windows-plugin-sandbox.md before running the ignored test.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "windows_plugin_sandbox/probe.rs"]
mod probe;

#[cfg(windows)]
#[path = "../src/plugin_sandbox/mod.rs"]
mod plugin_sandbox;
#[cfg(not(windows))]
#[path = "../src/plugin_sandbox/policy.rs"]
mod policy;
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
