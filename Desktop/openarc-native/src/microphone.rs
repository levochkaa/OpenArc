//! The microphone for the chat's dictation on Windows (waveIn) and Linux (PulseAudio's simple API, loaded when first
//! needed): 16 kHz mono 16-bit samples, and the voice's level as it records. The Mac records through AVAudioEngine in
//! the app (`BrowserDictationRecorder`).

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

pub const SAMPLE_RATE: u32 = 16_000;

/// Why recording could not start.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// No microphone, or the system has no audio service to reach one.
    NoInput,
    /// The system refused it.
    Denied,
}

/// A recording in progress; dropping it stops it.
pub struct Recorder {
    samples: Arc<Mutex<Vec<i16>>>,
    level: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recorder {
    /// The voice's level now, 0…1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Ends the recording: every sample.
    pub fn stop(mut self) -> Vec<i16> {
        self.finish();
        std::mem::take(&mut *self.samples.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn finish(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.finish();
    }
}

/// The loudness of a stretch, 0…1, as a meter shows it.
fn level_of(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    let mean = samples.iter().map(|sample| f64::from(*sample).powi(2)).sum::<f64>() / samples.len() as f64;
    let rms = mean.sqrt() / f64::from(i16::MAX);
    // Speech sits well under full scale: a gentle curve spreads it over the meter.
    (rms * 4.).sqrt().min(1.) as f32
}

/// Starts recording from the default microphone.
pub fn start() -> Result<Recorder, Failure> {
    let samples = Arc::new(Mutex::new(Vec::new()));
    let level = Arc::new(AtomicU32::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let (ready, opened) = std::sync::mpsc::channel::<Result<(), Failure>>();
    let (thread_samples, thread_level, thread_stopped) = (samples.clone(), level.clone(), stopped.clone());
    let thread = std::thread::Builder::new()
        .name("openarc-microphone".into())
        .spawn(move || record(&ready, &thread_samples, &thread_level, &thread_stopped))
        .map_err(|_| Failure::NoInput)?;
    match opened.recv() {
        Ok(Ok(())) => Ok(Recorder { samples, level, stopped, thread: Some(thread) }),
        Ok(Err(failure)) => {
            let _ = thread.join();
            Err(failure)
        }
        Err(_) => Err(Failure::NoInput),
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn keep(chunk: &[i16], samples: &Mutex<Vec<i16>>, level: &AtomicU32) {
    level.store(level_of(chunk).to_bits(), Ordering::Relaxed);
    samples.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend_from_slice(chunk);
}

#[cfg(windows)]
fn record(
    ready: &std::sync::mpsc::Sender<Result<(), Failure>>,
    samples: &Mutex<Vec<i16>>,
    level: &AtomicU32,
    stopped: &AtomicBool,
) {
    use windows_sys::Win32::Media::Audio::{
        CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer,
        waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInStop, waveInUnprepareHeader,
    };
    const BUFFERS: usize = 4;
    // A tenth of a second each.
    const FRAMES: usize = (SAMPLE_RATE / 10) as usize;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: SAMPLE_RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut input: HWAVEIN = std::ptr::null_mut();
    // SAFETY: a sized format and an out-parameter; no callback.
    let opened = unsafe { waveInOpen(&mut input, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
    if opened != 0 {
        // MMSYSERR_ALLOCATED, BADDEVICEID, NODRIVER: no microphone to use.
        ready.send(Err(if opened == 10 { Failure::Denied } else { Failure::NoInput })).ok();
        return;
    }
    let mut data: Vec<Vec<i16>> = (0..BUFFERS).map(|_| vec![0i16; FRAMES]).collect();
    let mut headers: Vec<WAVEHDR> = data
        .iter_mut()
        .map(|buffer| WAVEHDR {
            lpData: buffer.as_mut_ptr().cast(),
            dwBufferLength: (FRAMES * 2) as u32,
            ..Default::default()
        })
        .collect();
    let size = std::mem::size_of::<WAVEHDR>() as u32;
    // SAFETY: the headers and their buffers live until they are unprepared below, after the device stopped.
    unsafe {
        for header in &mut headers {
            waveInPrepareHeader(input, header, size);
            waveInAddBuffer(input, header, size);
        }
        waveInStart(input);
    }
    ready.send(Ok(())).ok();
    while !stopped.load(Ordering::Relaxed) {
        let mut idle = true;
        for (index, header) in headers.iter_mut().enumerate() {
            // SAFETY: the device sets the flag; the buffer is ours to read once it is done.
            let done = unsafe { std::ptr::addr_of!(header.dwFlags).read_unaligned() } & WHDR_DONE != 0;
            if done {
                let recorded = header.dwBytesRecorded as usize / 2;
                keep(&data[index][..recorded.min(FRAMES)], samples, level);
                header.dwFlags &= !WHDR_DONE;
                // SAFETY: the header stays prepared; it goes back to the device.
                unsafe { waveInAddBuffer(input, header, size) };
                idle = false;
            }
        }
        if idle {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    // SAFETY: the device stops and gives every buffer back before they are unprepared and freed.
    unsafe {
        waveInStop(input);
        waveInReset(input);
        for (index, header) in headers.iter_mut().enumerate() {
            if header.dwFlags & WHDR_DONE != 0 && header.dwBytesRecorded > 0 {
                let recorded = header.dwBytesRecorded as usize / 2;
                keep(&data[index][..recorded.min(FRAMES)], samples, level);
            }
            waveInUnprepareHeader(input, header, size);
        }
        waveInClose(input);
    }
}

#[cfg(target_os = "linux")]
fn record(
    ready: &std::sync::mpsc::Sender<Result<(), Failure>>,
    samples: &Mutex<Vec<i16>>,
    level: &AtomicU32,
    stopped: &AtomicBool,
) {
    use std::ffi::{c_char, c_int, c_void};

    #[repr(C)]
    struct SampleSpec {
        format: c_int,
        rate: u32,
        channels: u8,
    }
    const RECORD: c_int = 2;
    const S16LE: c_int = 3;
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    type New = unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        c_int,
        *const c_char,
        *const c_char,
        *const SampleSpec,
        *const c_void,
        *const c_void,
        *mut c_int,
    ) -> *mut c_void;
    type Read = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int;
    type Free = unsafe extern "C" fn(*mut c_void);
    // SAFETY: dlopen and dlsym with NUL-terminated names, each symbol cast to its documented signature.
    let library = unsafe {
        let handle = dlopen(c"libpulse-simple.so.0".as_ptr(), 2);
        if handle.is_null() {
            None
        } else {
            let symbol = |name: &std::ffi::CStr| {
                let pointer = dlsym(handle, name.as_ptr());
                (!pointer.is_null()).then_some(pointer)
            };
            match (symbol(c"pa_simple_new"), symbol(c"pa_simple_read"), symbol(c"pa_simple_free")) {
                (Some(new), Some(read), Some(free)) => Some((
                    std::mem::transmute::<*mut c_void, New>(new),
                    std::mem::transmute::<*mut c_void, Read>(read),
                    std::mem::transmute::<*mut c_void, Free>(free),
                )),
                _ => None,
            }
        }
    };
    let Some((new, read, free)) = library else {
        ready.send(Err(Failure::NoInput)).ok();
        return;
    };
    let spec = SampleSpec { format: S16LE, rate: SAMPLE_RATE, channels: 1 };
    let mut error: c_int = 0;
    // SAFETY: valid C strings, a sized spec and an out-parameter; the default server and source.
    let stream = unsafe {
        new(
            std::ptr::null(),
            c"OpenArc".as_ptr(),
            RECORD,
            std::ptr::null(),
            c"Dictation".as_ptr(),
            &spec,
            std::ptr::null(),
            std::ptr::null(),
            &mut error,
        )
    };
    if stream.is_null() {
        ready.send(Err(Failure::NoInput)).ok();
        return;
    }
    ready.send(Ok(())).ok();
    let mut chunk = vec![0i16; (SAMPLE_RATE / 20) as usize];
    while !stopped.load(Ordering::Relaxed) {
        // SAFETY: the buffer holds `len * 2` bytes; the read blocks until they came.
        let read_ok = unsafe { read(stream, chunk.as_mut_ptr().cast(), chunk.len() * 2, &mut error) } == 0;
        if !read_ok {
            break;
        }
        keep(&chunk, samples, level);
    }
    // SAFETY: the stream is ours, freed once.
    unsafe { free(stream) };
}

#[cfg(not(any(windows, target_os = "linux")))]
fn record(
    ready: &std::sync::mpsc::Sender<Result<(), Failure>>,
    _samples: &Mutex<Vec<i16>>,
    _level: &AtomicU32,
    _stopped: &AtomicBool,
) {
    ready.send(Err(Failure::NoInput)).ok();
}

/// The samples as a WAV file, what Whisper takes.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data_length = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_length as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_length).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_length.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_recording_becomes_a_wav_file() {
        let file = super::wav(&[0, 1000, -1000]);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(file.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), super::SAMPLE_RATE);
        assert!(super::level_of(&[i16::MAX; 10]) > 0.9);
        assert_eq!(super::level_of(&[]), 0.);
    }
}
