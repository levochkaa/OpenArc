//! PulseAudio's simple API for PulseAudio or PipeWire's PulseAudio service. Both directions use mono 16-bit PCM.
//! The calls block, so only the microphone and sound workers use them.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    mem::size_of_val,
    ptr::{null, null_mut},
    sync::OnceLock,
};

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

struct Api {
    new: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        *const c_char,
        *const c_char,
        *const SampleSpec,
        *const c_void,
        *const c_void,
        *mut c_int,
    ) -> *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int,
    write: unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int,
    drain: unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int,
    free: unsafe extern "C" fn(*mut c_void),
}

fn library() -> Option<&'static Api> {
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: NUL-terminated names, each symbol cast to its declared signature. Keep the library loaded.
        unsafe {
            let handle = dlopen(c"libpulse-simple.so.0".as_ptr(), 2);
            if handle.is_null() {
                return None;
            }
            let symbol = |name: &CStr| {
                let pointer = dlsym(handle, name.as_ptr());
                (!pointer.is_null()).then_some(pointer)
            };
            Some(Api {
                new: std::mem::transmute(symbol(c"pa_simple_new")?),
                read: std::mem::transmute(symbol(c"pa_simple_read")?),
                write: std::mem::transmute(symbol(c"pa_simple_write")?),
                drain: std::mem::transmute(symbol(c"pa_simple_drain")?),
                free: std::mem::transmute(symbol(c"pa_simple_free")?),
            })
        }
    })
    .as_ref()
}

pub(super) struct Stream {
    api: &'static Api,
    handle: *mut c_void,
}

impl Stream {
    fn open(direction: c_int, name: &CStr) -> Option<Self> {
        let api = library()?;
        const S16LE: c_int = 3;
        let spec = SampleSpec { format: S16LE, rate: crate::microphone::SAMPLE_RATE, channels: 1 };
        // SAFETY: live C strings and spec, default server and device, no optional outputs.
        let handle = unsafe {
            (api.new)(null(), c"OpenArc".as_ptr(), direction, null(), name.as_ptr(), &spec, null(), null(), null_mut())
        };
        if handle.is_null() { None } else { Some(Self { api, handle }) }
    }

    pub(super) fn record() -> Option<Self> {
        const RECORD: c_int = 2;
        Self::open(RECORD, c"Dictation")
    }

    pub(super) fn read(&mut self, samples: &mut [i16]) -> bool {
        // SAFETY: the recording stream fills the slice before it returns.
        unsafe { (self.api.read)(self.handle, samples.as_mut_ptr().cast(), size_of_val(samples), null_mut()) == 0 }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream is ours, freed once on its worker.
        unsafe { (self.api.free)(self.handle) };
    }
}

pub(super) fn play_capture(samples: &[i16]) {
    const PLAYBACK: c_int = 1;
    let Some(stream) = Stream::open(PLAYBACK, c"Capture") else { return };
    // SAFETY: write consumes the slice synchronously. Let the server finish playing it before closing the stream.
    unsafe {
        if (stream.api.write)(stream.handle, samples.as_ptr().cast(), size_of_val(samples), null_mut()) == 0 {
            (stream.api.drain)(stream.handle, null_mut());
        }
    }
}
