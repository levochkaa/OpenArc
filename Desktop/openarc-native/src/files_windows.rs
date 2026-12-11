//! Windows: a file to the clipboard as Explorer's Copy puts it, and to the Recycle Bin.

use windows_sys::Win32::{
    Foundation::{GlobalFree, HANDLE},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
    UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    },
};

/// `CF_HDROP`.
const DROPPED_FILES: u32 = 15;

/// The path as UTF-16 with two NULs after it, the list of one file both calls take.
fn file_list(path: &str) -> Vec<u16> {
    let mut list: Vec<u16> = path.replace('/', "\\").encode_utf16().collect();
    list.extend([0, 0]);
    list
}

/// Puts the file at `path` on the clipboard as a dropped file (`DROPFILES` and its wide path), as Explorer's Copy
/// does, so Explorer and other apps paste the file itself.
pub fn copy_file(path: &str) -> bool {
    if !std::path::Path::new(path).exists() {
        return false;
    }
    let list = file_list(path);
    // `DROPFILES`: where the list starts, the drop point (unused), whether that is in the non-client area, and
    // whether the list is wide.
    const HEADER: usize = 20;
    let size = HEADER + list.len() * 2;
    // SAFETY: a movable block of `size` bytes, written while locked; the clipboard owns it once set, else it is freed.
    unsafe {
        let memory = GlobalAlloc(GHND, size);
        if memory.is_null() {
            return false;
        }
        let bytes = GlobalLock(memory).cast::<u8>();
        if bytes.is_null() {
            GlobalFree(memory);
            return false;
        }
        let header: [u32; 5] = [HEADER as u32, 0, 0, 0, 1];
        std::ptr::copy_nonoverlapping(header.as_ptr().cast::<u8>(), bytes, HEADER);
        std::ptr::copy_nonoverlapping(list.as_ptr().cast::<u8>(), bytes.add(HEADER), list.len() * 2);
        GlobalUnlock(memory);
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(memory);
            return false;
        }
        EmptyClipboard();
        let set = !SetClipboardData(DROPPED_FILES, memory as HANDLE).is_null();
        CloseClipboard();
        if !set {
            GlobalFree(memory);
        }
        set
    }
}

/// Sends the file at `path` to the Recycle Bin without asking or showing progress; whether it went.
pub fn recycle(path: &str) -> bool {
    if !std::path::Path::new(path).exists() {
        return false;
    }
    let list = file_list(path);
    // SAFETY: a zeroed operation with a double-NUL-terminated list that outlives the call.
    unsafe {
        let mut operation: SHFILEOPSTRUCTW = std::mem::zeroed();
        operation.wFunc = FO_DELETE;
        operation.pFrom = list.as_ptr();
        operation.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
        SHFileOperationW(&mut operation) == 0 && operation.fAnyOperationsAborted == 0
    }
}
