use std::{
    fs::File,
    os::windows::{fs::MetadataExt, io::FromRawHandle},
    ptr::{null, null_mut},
};

use windows_sys::{
    Wdk::{Foundation::OBJECT_ATTRIBUTES, Storage::FileSystem::*},
    Win32::{
        Foundation::{OBJ_CASE_INSENSITIVE, OBJ_DONT_REPARSE, UNICODE_STRING},
        Graphics::Gdi::*,
        Storage::FileSystem::*,
        System::IO::IO_STATUS_BLOCK,
        UI::{
            Shell::*,
            WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
        },
    },
};

use super::{DynamicImage, Kind, local_disk, stock_bitmap, windows_path};

/// Resolve only local disk letters, then use the volume name directly. A drive mapping cannot change under the
/// open. OBJ_DONT_REPARSE also rejects junctions in parent directories, unlike FILE_FLAG_OPEN_REPARSE_POINT alone.
pub(super) fn open_local(path: &str) -> Option<File> {
    if !windows_path(path) {
        return None;
    }
    let drive = [path.as_bytes()[0].to_ascii_uppercase() as u16, b':' as u16, 0];
    let mut target = [0u16; 1024];
    // SAFETY: a terminated drive name and a buffer of the indicated number of UTF-16 code units.
    if unsafe { QueryDosDeviceW(drive.as_ptr(), target.as_mut_ptr(), target.len() as u32) } == 0 {
        return None;
    }
    let device = String::from_utf16(&target[..target.iter().position(|&c| c == 0)?]).ok()?;
    if !local_disk(&device) {
        return None;
    }
    let mut full: Vec<u16> = device.encode_utf16().chain(path[2..].replace('/', "\\").encode_utf16()).collect();
    let length = u16::try_from(full.len() * 2).ok()?;
    let name = UNICODE_STRING { Length: length, MaximumLength: length, Buffer: full.as_mut_ptr() };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        ..Default::default()
    };
    let mut handle = null_mut();
    // SAFETY: all buffers outlive the synchronous open. A successful call returns an owned handle for File.
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            FILE_GENERIC_READ,
            &attributes,
            &mut IO_STATUS_BLOCK::default(),
            null(),
            0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_NO_RECALL | FILE_OPEN_REPARSE_POINT,
            null(),
            0,
        )
    };
    if status != 0 || handle.is_null() {
        return None;
    }
    // SAFETY: the successful NtCreateFile above transferred ownership to us.
    let file = unsafe { File::from_raw_handle(handle) };
    let reject = FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    (file.metadata().ok()?.file_attributes() & reject == 0).then_some(file)
}

/// Ask for stock resources only. An extension's registered icon may itself be a network path or a shell handler.
pub(super) fn icon(kind: Kind, side: u32) -> Option<DynamicImage> {
    let id = match kind {
        Kind::Image => SIID_IMAGEFILES,
        Kind::Video => SIID_VIDEOFILES,
        Kind::Audio => SIID_AUDIOFILES,
        Kind::Archive => SIID_ZIPFILE,
        Kind::Document => SIID_DOCASSOC,
        Kind::Unknown => SIID_DOCNOASSOC,
    };
    let mut info = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
    // SAFETY: info has the requested size and receives an owned icon, destroyed after drawing.
    unsafe {
        if SHGetStockIconInfo(id, SHGSI_ICON | SHGSI_LARGEICON, &mut info) < 0 || info.hIcon.is_null() {
            return None;
        }
        let image = draw(info.hIcon, side);
        DestroyIcon(info.hIcon);
        image
    }
}

fn draw(icon: HICON, side: u32) -> Option<DynamicImage> {
    let bitmap = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: a top-down 32-bit DIB has exactly side * side * 4 bytes. It remains selected in this thread's
    // memory DC until GDI has finished writing. Copy its pixels before releasing the bitmap.
    let pixels = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let dib = CreateDIBSection(dc, &bitmap, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, dib);
        let len = (side * side * 4) as usize;
        let pixels = if !old.is_null() && !bits.is_null() {
            bits.cast::<u8>().write_bytes(0, len);
            let drawn = DrawIconEx(dc, 0, 0, icon, side as i32, side as i32, 0, null_mut(), DI_NORMAL);
            let ok = GdiFlush() != 0 && drawn != 0;
            SelectObject(dc, old);
            ok.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec())
        } else {
            None
        };
        DeleteDC(dc);
        DeleteObject(dib);
        pixels?
    };
    stock_bitmap(side, pixels)
}
