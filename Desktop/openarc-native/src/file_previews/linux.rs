use std::{fs::File, os::fd::AsRawFd};

use rustix::fs::{Mode, OFlags, ResolveFlags, fstatfs, openat2};

use super::{DynamicImage, ImageFormat, Kind, decode, linux_path, read_local};

/// Stay on the local root filesystem. Even an intermediate symlink, automount or a separate /home mount must
/// not cause a network lookup. Fail closed on kernels without openat2. O_PATH lets us reject devices and FIFOs
/// before opening for read. Reopen the pinned inode, never the original name.
pub(super) fn open_local(path: &str) -> Option<File> {
    if !linux_path(path) {
        return None;
    }
    let root = File::open("/").ok()?;
    // ext, XFS, Btrfs, tmpfs, overlay, F2FS.
    if !matches!(
        fstatfs(&root).ok()?.f_type as u32,
        0xef53 | 0x58465342 | 0x9123683e | 0x01021994 | 0x794c7630 | 0xf2f52010
    ) {
        return None;
    }
    let fd = openat2(
        &root,
        &path[1..],
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .ok()?;
    let pinned = File::from(fd);
    if !pinned.metadata().ok()?.is_file() {
        return None;
    }
    File::open(format!("/proc/self/fd/{}", pinned.as_raw_fd())).ok()
}

/// Use installed freedesktop MIME icons. Neither a path supplied by a download nor a theme's SVG or thumbnailer
/// enters the lookup. Keep a generic document in the UI on minimal installations without these PNGs.
pub(super) fn icon(kind: Kind, side: u32) -> Option<DynamicImage> {
    let name = match kind {
        Kind::Image => "image-x-generic",
        Kind::Audio => "audio-x-generic",
        Kind::Video => "video-x-generic",
        Kind::Archive => "package-x-generic",
        Kind::Document => "text-x-generic",
        Kind::Unknown => "application-x-generic",
    };
    let mut sizes = [48u32, 32, 64, 96, 128, 24, 16];
    sizes.sort_by_key(|&size| size.abs_diff(side));
    for theme in ["Adwaita", "Yaru", "hicolor"] {
        for size in sizes {
            let path = format!("/usr/share/icons/{theme}/{size}x{size}/mimetypes/{name}.png");
            if let Some(bytes) = read_local(&path, 1024 * 1024)
                && let Some(image) = decode(&bytes, ImageFormat::Png)
            {
                return Some(image.thumbnail_exact(side, side));
            }
        }
    }
    None
}
