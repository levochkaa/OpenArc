//! Windows: the system's share window (Windows 11's share sheet) for a page's address, text or a picture, through the
//! window's DataTransferManager, as the Mac's share picker hangs from a control.

use std::cell::RefCell;

use windows::{
    ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager},
    Foundation::{TypedEventHandler, Uri},
    Storage::{StorageFile, Streams::RandomAccessStreamReference},
    Win32::{Foundation::HWND, UI::Shell::IDataTransferManagerInterop},
    core::{HSTRING, Ref, factory},
};

thread_local! {
    /// The window's manager and the handler the last share put on it, which the next share takes off first.
    static HANDLER: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) };
}

/// Shows the share window for `window` (an HWND) with `url`: a web address as a link, a `file://` picture as a
/// picture, under `title`.
pub fn share(window: *mut std::ffi::c_void, url: &str, title: &str) -> Result<(), String> {
    show(window, url, title, false)
}

/// Plain text is never resolved as a URI, including a note containing a file path.
pub fn share_text(window: *mut std::ffi::c_void, text: &str) -> Result<(), String> {
    show(window, text, "OpenArc", true)
}

fn show(window: *mut std::ffi::c_void, url: &str, title: &str, plain_text: bool) -> Result<(), String> {
    let hwnd = HWND(window);
    let interop: IDataTransferManagerInterop =
        factory::<DataTransferManager, IDataTransferManagerInterop>().map_err(|error| error.to_string())?;
    // SAFETY: the shell's own top-level window.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd) }.map_err(|error| error.to_string())?;
    HANDLER.with(|handler| {
        if let Some((manager, token)) = handler.borrow_mut().take() {
            let _ = manager.RemoveDataRequested(token);
        }
    });
    let (url, title) = (url.to_owned(), title.to_owned());
    let handler = TypedEventHandler::new(move |_, args: Ref<DataRequestedEventArgs>| {
        let Some(args) = args.as_ref() else { return Ok(()) };
        let request = args.Request()?;
        let data = request.Data()?;
        data.Properties()?.SetTitle(&HSTRING::from(if title.is_empty() { url.as_str() } else { title.as_str() }))?;
        if plain_text {
            return data.SetText(&HSTRING::from(url.as_str()));
        }
        match url.strip_prefix("file:///").or_else(|| url.strip_prefix("file://")) {
            Some(path) => {
                // The file is read while the sheet waits.
                let deferral = request.GetDeferral()?;
                let path = percent_decoded(path).replace('/', "\\");
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
                data.SetBitmap(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
                deferral.Complete()?;
            }
            None => data.SetWebLink(&Uri::CreateUri(&HSTRING::from(url.as_str()))?)?,
        }
        Ok(())
    });
    let token = manager.DataRequested(&handler).map_err(|error| error.to_string())?;
    HANDLER.with(|slot| *slot.borrow_mut() = Some((manager, token)));
    // SAFETY: as above.
    unsafe { interop.ShowShareUIForWindow(hwnd) }.map_err(|error| error.to_string())
}

/// A `file://` path's `%XX` escapes back to their bytes.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Some(byte) = text.get(index + 1..index + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
