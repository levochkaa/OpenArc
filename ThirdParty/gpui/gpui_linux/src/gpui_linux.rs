#![cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux;

pub use linux::{
    attached_event_loop_fd, attached_linux_platform, current_platform, dispatch_attached, linux_platform,
};
