//! The app's processes for the task manager, as the system counts them: a process's memory footprint and CPU time,
//! its child processes and its name. macOS asks the kernel (`proc_pid_rusage`, as the AppKit interface's
//! `BrowserTaskManagerSampler` does); Linux reads `/proc`; elsewhere nothing is known.

/// A process's memory in bytes and its CPU time so far in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub memory_bytes: u64,
    pub cpu_nanoseconds: u64,
}

/// The CPU a process used between two samples `elapsed_seconds` apart, in percent of one core.
pub fn cpu_percent(old: Option<Usage>, new: Usage, elapsed_seconds: f64) -> f64 {
    match old {
        Some(old) if elapsed_seconds > 0. && new.cpu_nanoseconds >= old.cpu_nanoseconds => {
            (new.cpu_nanoseconds - old.cpu_nanoseconds) as f64 / (elapsed_seconds * 1e9) * 100.
        }
        _ => 0.,
    }
}

/// This process's ID.
pub fn own_id() -> i32 {
    std::process::id() as i32
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_int, c_void};

    /// `rusage_info_v4`, of which the fields up to the footprint are read.
    #[repr(C)]
    #[derive(Default)]
    pub struct RusageInfoV4 {
        pub uuid: [u8; 16],
        pub user_time: u64,
        pub system_time: u64,
        pub pkg_idle_wkups: u64,
        pub interrupt_wkups: u64,
        pub pageins: u64,
        pub wired_size: u64,
        pub resident_size: u64,
        pub phys_footprint: u64,
        pub rest: [u64; 30],
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct TimebaseInfo {
        pub numer: u32,
        pub denom: u32,
    }

    unsafe extern "C" {
        pub fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
        pub fn proc_listchildpids(pid: c_int, buffer: *mut c_void, size: c_int) -> c_int;
        pub fn proc_name(pid: c_int, buffer: *mut c_char, size: u32) -> c_int;
        pub fn mach_timebase_info(info: *mut TimebaseInfo) -> c_int;
    }

    pub const RUSAGE_INFO_V4: c_int = 4;
}

/// The memory footprint and CPU time of `pid`, or `None` when it is gone or out of reach.
pub fn usage(pid: i32) -> Option<Usage> {
    #[cfg(target_os = "macos")]
    {
        let mut info = mac::RusageInfoV4::default();
        // SAFETY: a buffer the size of `rusage_info_v4`.
        if unsafe { mac::proc_pid_rusage(pid, mac::RUSAGE_INFO_V4, (&mut info as *mut mac::RusageInfoV4).cast()) } != 0
        {
            return None;
        }
        let mut timebase = mac::TimebaseInfo::default();
        // SAFETY: an out-parameter.
        unsafe { mac::mach_timebase_info(&mut timebase) };
        let ticks = info.user_time + info.system_time;
        Some(Usage {
            memory_bytes: info.phys_footprint,
            cpu_nanoseconds: ticks.wrapping_mul(u64::from(timebase.numer)) / u64::from(timebase.denom.max(1)),
        })
    }
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let resident = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|value| value.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0);
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The fields after the name, which may hold spaces, in parentheses: utime and stime are the 12th and 13th.
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        // The kernel counts in clock ticks of 1/100 s on every common configuration.
        Some(Usage { memory_bytes: resident * 1024, cpu_nanoseconds: ticks * 10_000_000 })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = pid;
        None
    }
}

/// The processes `pid` started.
pub fn children(pid: i32) -> Vec<i32> {
    #[cfg(target_os = "macos")]
    {
        let mut buffer = vec![0i32; 512];
        let size = (buffer.len() * std::mem::size_of::<i32>()) as i32;
        // SAFETY: a buffer of `size` bytes; the call answers a count of processes.
        let count = unsafe { mac::proc_listchildpids(pid, buffer.as_mut_ptr().cast(), size) };
        buffer.truncate(count.max(0) as usize);
        buffer
    }
    #[cfg(target_os = "linux")]
    {
        let mut found = Vec::new();
        for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(child) = entry.file_name().to_str().and_then(|name| name.parse::<i32>().ok()) else { continue };
            let parent = std::fs::read_to_string(format!("/proc/{child}/stat"))
                .ok()
                .and_then(|stat| stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse::<i32>().ok());
            if parent == Some(pid) {
                found.push(child);
            }
        }
        found
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = pid;
        Vec::new()
    }
}

/// A process's name, or its ID when the system gives none.
pub fn name(pid: i32) -> String {
    #[cfg(target_os = "macos")]
    {
        let mut buffer = [0u8; 256];
        // SAFETY: a buffer of 256 bytes.
        let length = unsafe { mac::proc_name(pid, buffer.as_mut_ptr().cast(), 256) };
        if length > 0 {
            return String::from_utf8_lossy(&buffer[..length as usize]).into_owned();
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(name) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
        return name.trim().to_owned();
    }
    pid.to_string()
}

/// Ends a process of this app, never the app itself; returns whether it could.
pub fn end(pid: i32) -> bool {
    if pid == own_id() || !children(own_id()).contains(&pid) {
        return false;
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: a child of this process, SIGTERM.
        unsafe { kill(pid, 15) == 0 }
    }
    #[cfg(not(unix))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_cpu_between_samples() {
        let old = Usage { memory_bytes: 0, cpu_nanoseconds: 1_000_000_000 };
        let new = Usage { memory_bytes: 0, cpu_nanoseconds: 1_750_000_000 };
        assert!((cpu_percent(Some(old), new, 1.5) - 50.).abs() < 1e-9);
        assert_eq!(cpu_percent(None, new, 1.5), 0.);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn reads_this_process() {
        let own = usage(own_id()).expect("this process's usage");
        assert!(own.memory_bytes > 0);
        assert!(!name(own_id()).is_empty());
    }
}
