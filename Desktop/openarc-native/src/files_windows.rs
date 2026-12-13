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

/// A regular file with one name. A hard link is not a reparse point. Inspect the file handle without
/// following the final component or asking for access to the contents.
pub fn single_link_file(path: &std::path::Path) -> std::io::Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, GetFileInformationByHandle,
    };

    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the open handle and info is writable for the duration of the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let excluded = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT;
    Ok(info.nNumberOfLinks == 1 && info.dwFileAttributes & excluded == 0)
}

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

/// Drags the file at `path` out of the window `window` (an HWND) with the left button held, as Explorer drags a file:
/// the shell's own data object for it (`CF_HDROP` and the shell's formats, with its picture) and the system's drop
/// source. Runs from the message loop, outside GPUI's update: the drag's own loop sends the windows their messages.
pub fn drag_file(window: *mut std::ffi::c_void, path: &str) -> bool {
    if window.is_null() || !std::path::Path::new(path).is_file() {
        return false;
    }
    let (window, path) = (window as usize, path.replace('/', "\\"));
    crate::windows::on_message_loop(move || {
        if let Err(error) = run_file_drag(window as *mut std::ffi::c_void, &path) {
            eprintln!("cannot drag {path}: {error}");
        }
    });
    true
}

fn run_file_drag(window: *mut std::ffi::c_void, path: &str) -> windows::core::Result<()> {
    use windows::{
        Win32::{
            System::Com::{IBindCtx, IDataObject},
            UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
        },
        core::{HSTRING, Interface},
    };
    use windows_sys::Win32::{
        System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK},
        UI::Shell::SHDoDragDrop,
    };
    // SAFETY: COM is up on this thread (GPUI initializes OLE); the path is a valid string for the call.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)? };
    // SAFETY: as above; the item outlives the call.
    let data: IDataObject = unsafe { item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)? };
    let mut effect: DROPEFFECT = 0;
    // SAFETY: the window is the shell's own, the data object lives through the call, and a null drop source takes the
    // system's, which follows the left button.
    let result = unsafe {
        SHDoDragDrop(window, data.as_raw(), std::ptr::null_mut(), DROPEFFECT_COPY | DROPEFFECT_LINK, &mut effect)
    };
    windows::core::HRESULT(result).ok()
}
