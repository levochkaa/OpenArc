//! The capture shutter on Windows and Linux. Generate it here so neither package needs a sound file or a codec.

use std::sync::atomic::{AtomicBool, Ordering};

/// Two short bursts of filtered noise for the shutter opening and closing.
fn shutter() -> Vec<i16> {
    let frames_per_ms = crate::microphone::SAMPLE_RATE as usize / 1000;
    let mut samples = vec![0; 110 * frames_per_ms];
    let mut seed = 1_u32;
    for (start, duration, gain) in [(0, 28, 0.32), (65, 40, 0.22)] {
        let mut previous = 0.;
        let length = duration * frames_per_ms;
        for (index, sample) in samples[start * frames_per_ms..][..length].iter_mut().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 16) as i16 as f32;
            let decay = 1. - index as f32 / length as f32;
            *sample = ((noise - previous) * gain * decay * decay) as i16;
            previous = noise;
        }
    }
    samples
}

/// Skip overlapping clicks. Even if the sound server stalls, there is at most one worker and no backlog.
fn start(
    playing: &'static AtomicBool,
    output: impl FnOnce(&[i16]) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    if playing.swap(true, Ordering::Relaxed) {
        return None;
    }
    let worker = std::thread::Builder::new().name("openarc-capture-sound".into()).spawn(move || {
        output(&shutter());
        playing.store(false, Ordering::Relaxed);
    });
    if worker.is_err() {
        playing.store(false, Ordering::Relaxed);
    }
    worker.ok()
}

#[cfg(any(windows, target_os = "linux"))]
pub fn play_capture_sound() {
    static PLAYING: AtomicBool = AtomicBool::new(false);
    #[cfg(windows)]
    let _ = start(&PLAYING, play_wave);
    #[cfg(target_os = "linux")]
    let _ = start(&PLAYING, crate::pulse::play_capture);
}

#[cfg(windows)]
fn play_wave(samples: &[i16]) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_NOSTOP, SND_SYNC};

    let wave = crate::microphone::wav(samples);
    // SAFETY: SND_MEMORY takes a complete RIFF/WAVE buffer. SND_SYNC keeps it alive through playback on this worker.
    unsafe {
        PlaySoundW(wave.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_SYNC | SND_NODEFAULT | SND_NOSTOP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutter_has_two_distinct_clicks_and_fits_a_mono_wave() {
        let samples = shutter();
        let ms = crate::microphone::SAMPLE_RATE as usize / 1000;
        assert_eq!(samples.len(), 110 * ms);
        assert!(samples[..28 * ms].iter().any(|sample| sample.unsigned_abs() > 1000));
        assert!(samples[28 * ms..65 * ms].iter().all(|&sample| sample == 0));
        assert!(samples[65 * ms..].iter().any(|sample| sample.unsigned_abs() > 1000));
        assert!(samples.iter().all(|sample| sample.unsigned_abs() < 22000));
        let wave = crate::microphone::wav(&samples);
        assert_eq!(&wave[20..24], &[1, 0, 1, 0]); // PCM, mono
        assert_eq!(&wave[34..36], &16u16.to_le_bytes());
        assert_eq!(&wave[44..], samples.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>());
    }

    #[test]
    fn a_busy_output_neither_blocks_the_caller_nor_queues_more_sounds() {
        static PLAYING: AtomicBool = AtomicBool::new(false);
        let caller = std::thread::current().id();
        let (release, wait) = std::sync::mpsc::channel();
        let worker = start(&PLAYING, move |samples| {
            assert_ne!(caller, std::thread::current().id());
            assert_eq!(samples, shutter());
            wait.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        })
        .unwrap();
        assert!(start(&PLAYING, |_| panic!("overlapping capture")).is_none());
        release.send(()).unwrap();
        worker.join().unwrap();
        start(&PLAYING, |_| {}).unwrap().join().unwrap();
    }
}
