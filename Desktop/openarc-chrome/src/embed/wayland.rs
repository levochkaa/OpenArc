//! Pages composited into a Wayland window. The embedding table owns the frame
//! only for the duration of the callback on the UI thread.
use super::{API, CString, PageId, c_void};

pub struct PageFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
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

type Done = Box<dyn FnOnce(Option<PageFrame>)>;

fn copy_frame(data: &[u8], width: u32, height: u32, stride: usize) -> Option<PageFrame> {
    let row = (width as usize).checked_mul(4)?;
    if row == 0
        || height == 0
        || row > stride
        || stride.checked_mul(height as usize - 1)?.checked_add(row)? != data.len()
    {
        return None;
    }
    let mut bgra = Vec::with_capacity(row * height as usize);
    if row == stride {
        bgra.extend_from_slice(data);
    } else {
        for line in data.chunks(stride) {
            bgra.extend_from_slice(&line[..row]);
        }
    }
    Some(PageFrame { width, height, bgra })
}

extern "C" fn receive(context: *mut c_void, pixels: *const u8, w: i32, h: i32, stride: i32) {
    // SAFETY: the v17 engine completes each request exactly once on its UI thread.
    let done = unsafe { Box::from_raw(context.cast::<Done>()) };
    let frame = if !pixels.is_null() && w > 0 && h > 0 && stride / 4 >= w {
        // The last row can end immediately after its last visible pixel.
        let len = (h as usize - 1).checked_mul(stride as usize).and_then(|n| n.checked_add(w as usize * 4));
        let Some(len) = len.filter(|n| *n <= isize::MAX as usize) else {
            return done(None);
        };
        // SAFETY: the engine lends precisely this region until we return.
        let src = unsafe { std::slice::from_raw_parts(pixels, len) };
        copy_frame(src, w as u32, h as u32, stride as usize)
    } else {
        None
    };
    done(frame);
}

pub fn request_frame(page: PageId, done: Done) {
    if let Some(request) = API.get().and_then(|api| api.page_frame) {
        request(page, receive, Box::into_raw(Box::new(done)).cast());
    } else {
        done(None);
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
    let frame = copy_frame(&[1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8], 1, 2, 8).unwrap();
    assert_eq!(frame.bgra, [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(copy_frame(&[0; 4], 2, 1, 4).is_none());
    assert!(copy_frame(&[0; 4], 1, 2, 4).is_none());
}
