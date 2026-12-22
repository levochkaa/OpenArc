//! Pages composited into a Wayland window. The embedding table owns the frame
//! only for the duration of the callback on the UI thread.
use super::{API, CString, PageId, c_void};

use std::borrow::Cow;

/// Packed premultiplied pixels. Chromium lends them only during FrameDone,
/// whereas other engines can transfer the buffer they already own.
pub struct PageFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub bgra: Cow<'a, [u8]>,
}

#[derive(Default)]
pub struct PageInput {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub button: i32,
    pub clicks: i32,
    pub modifiers: i32,
    pub key_code: i32,
    pub text: String,
}

pub fn supports_frames() -> bool {
    API.get().is_some_and(|api| api.page_frame.is_some() && api.page_input.is_some() && api.page_scale.is_some())
}

pub type FrameDone = Box<dyn FnOnce(Option<PageFrame<'_>>)>;

fn packed_frame(data: &[u8], width: u32, height: u32, stride: usize) -> Option<PageFrame<'_>> {
    let row = (width as usize).checked_mul(4)?;
    if row == 0
        || height == 0
        || row > stride
        || stride.checked_mul(height as usize - 1)?.checked_add(row)? != data.len()
    {
        return None;
    }
    let bgra = if row == stride {
        Cow::Borrowed(data)
    } else {
        let mut packed = Vec::with_capacity(row * height as usize);
        for line in data.chunks(stride) {
            packed.extend_from_slice(&line[..row]);
        }
        Cow::Owned(packed)
    };
    Some(PageFrame { width, height, bgra })
}

extern "C" fn receive(context: *mut c_void, pixels: *const u8, w: i32, h: i32, stride: i32) {
    // SAFETY: the v17 engine completes each request exactly once on its UI thread.
    let done = unsafe { Box::from_raw(context.cast::<FrameDone>()) };
    let frame = if !pixels.is_null() && w > 0 && h > 0 && stride / 4 >= w {
        // The last row can end immediately after its last visible pixel.
        let len = (h as usize - 1).checked_mul(stride as usize).and_then(|n| n.checked_add(w as usize * 4));
        let Some(len) = len.filter(|n| *n <= isize::MAX as usize) else {
            return done(None);
        };
        // SAFETY: the engine lends precisely this region until we return.
        let src = unsafe { std::slice::from_raw_parts(pixels, len) };
        packed_frame(src, w as u32, h as u32, stride as usize)
    } else {
        None
    };
    done(frame);
}

pub fn request_frame(page: PageId, done: FrameDone) {
    if let Some(request) = API.get().and_then(|api| api.page_frame) {
        request(page, receive, Box::into_raw(Box::new(done)).cast());
    } else {
        done(None);
    }
}

/// Stays the same while [`request_frame`] would return the same pixels. 0 is unknown, also from an engine before v20.
pub fn frame_serial(page: PageId) -> u64 {
    API.get().and_then(|api| api.page_frame_serial).map_or(0, |serial| serial(page))
}

/// Older engines already handle background tabs, but not a covered top-level window.
pub fn set_occluded(page: PageId, occluded: bool) {
    if let Some(set) = API.get().and_then(|api| api.page_set_occluded) {
        set(page, occluded);
    }
}

pub fn set_clipboard_sink(sink: fn(&str)) {
    static SINK: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();
    extern "C" fn copied(text: *const super::c_char) {
        if let Some(sink) = SINK.get() {
            sink(&super::text(text));
        }
    }
    if let Some(register) = API.get().and_then(|api| api.set_clipboard_sink) {
        let _ = SINK.set(sink);
        register(copied);
    }
}

pub fn page_scale(page: PageId, scale: f32) {
    if let Some(apply) = API.get().and_then(|api| api.page_scale) {
        apply(page, scale);
    }
}

pub fn page_input(page: PageId, input: &PageInput) {
    if let Some(send) = API.get().and_then(|api| api.page_input) {
        let text = CString::new(input.text.as_bytes()).unwrap_or_default();
        send(
            page,
            input.kind,
            input.x,
            input.y,
            input.dx,
            input.dy,
            input.button,
            input.clicks,
            input.modifiers,
            input.key_code,
            text.as_ptr(),
        );
    }
}

#[test]
fn copies_only_the_visible_pixels_of_padded_rows() {
    let frame = packed_frame(&[1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8], 1, 2, 8).unwrap();
    assert!(matches!(frame.bgra, Cow::Owned(_)));
    assert_eq!(frame.bgra.as_ref(), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(packed_frame(&[0; 4], 2, 1, 4).is_none());
    assert!(packed_frame(&[0; 4], 1, 2, 4).is_none());
}

#[test]
fn packed_rows_are_borrowed_until_the_callback_returns() {
    let data = [17_u8; 24];
    let frame = packed_frame(&data, 3, 2, 12).unwrap();
    assert!(matches!(frame.bgra, Cow::Borrowed(_)));
    assert_eq!(frame.bgra.as_ptr(), data.as_ptr());
    assert!(packed_frame(&data, 2, 2, usize::MAX).is_none());
}
