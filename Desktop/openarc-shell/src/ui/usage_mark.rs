//! Sends the daily usage mark (docs/usage-marks.md): when the person uses the app, at most once a UTC day, and only
//! from a copy that is theirs. What a mark says and when it is due is the core's (`openarc_core::usage_mark`).

use std::{path::PathBuf, time::Duration};

use gpui::{App, Global};
use openarc_core::usage_mark::{CHECK_SECONDS, CoreUsageMark, RETRY_SECONDS, usage_mark};

use crate::{
    clock::Instant,
    ui::settings::prefs::{self, key},
};

const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(windows) {
    "windows"
} else {
    "linux"
};

/// Where marks go, while this copy sends any.
struct UsageMarks {
    url: String,
    /// When the last request began; the next waits after a failure.
    asked: Option<Instant>,
    sending: bool,
}

impl Global for UsageMarks {}

/// The server marks go to: the sync server, which a check's copy leaves out. Nobody uses a debug build, a browser
/// without a window, which programs drive, or a copy on a data folder of its own, so those send none unless the
/// environment names a server to check against.
fn server(named: bool, stands_in: bool, base_url: Option<String>) -> Option<String> {
    (named || !stands_in).then_some(base_url).flatten().map(|base_url| format!("{base_url}/v1/usage"))
}

fn stands_in() -> bool {
    cfg!(debug_assertions)
        || std::env::var_os("OPENARC_DATA_DIR").is_some()
        || crate::launch::args().iter().any(|arg| arg == crate::headless::SWITCH || arg == "--no-activate")
}

/// Once the first window is up: looks now and every hour while the app runs.
pub(crate) fn start(cx: &mut App) {
    if crate::WINDOWLESS || cx.has_global::<UsageMarks>() {
        return;
    }
    let named = std::env::var_os("OPENARC_SYNC_BASE_URL").is_some();
    let Some(url) = server(named, stands_in(), crate::account::base_url()) else { return };
    cx.set_global(UsageMarks { url, asked: None, sending: false });
    cx.spawn(async move |cx| {
        loop {
            cx.update(send_if_due);
            cx.background_executor().timer(Duration::from_secs_f64(CHECK_SECONDS)).await;
        }
    })
    .detach();
}

/// Sends today's mark if the person uses the app now and it was not sent: also called as a window becomes active.
pub(crate) fn send_if_due(cx: &mut App) {
    if !cx.has_global::<UsageMarks>()
        || !prefs::flag(key::SENDS_USAGE_MARK, true)
        || !crate::ui::sync::runtime_active(cx)
    {
        return;
    }
    let marks = cx.global_mut::<UsageMarks>();
    if marks.sending || marks.asked.is_some_and(|asked| asked.elapsed().as_secs_f64() < RETRY_SECONDS) {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |duration| duration.as_secs_f64());
    let Some(CoreUsageMark { body, state }) = version().and_then(|version| {
        usage_mark(prefs::text(key::USAGE_MARK), PLATFORM.to_owned(), version, now, installed_at())
    }) else {
        return;
    };
    marks.asked = Some(Instant::now());
    marks.sending = true;
    let url = marks.url.clone();
    let answer = cx.background_executor().spawn(async move {
        // The system's own name for the client adds the system's version.
        let headers = [("Content-Type", "application/json"), ("User-Agent", "OpenArc")];
        openarc_native::request("POST", &url, &headers, Some(body.as_bytes()))
    });
    cx.spawn(async move |cx| {
        let status = answer.await.map(|(status, _)| status);
        cx.update(|cx| {
            cx.global_mut::<UsageMarks>().sending = false;
            if status.is_some_and(|status| (200..300).contains(&status)) {
                prefs::set_text(key::USAGE_MARK, Some(&state));
            } else {
                log::info!("the usage mark waits: {}", status.map_or("no answer".to_owned(), |code| code.to_string()));
            }
        });
    })
    .detach();
}

fn version() -> Option<String> {
    #[cfg(target_os = "macos")]
    return openarc_native::settings::info_string("CFBundleShortVersionString");
    // Compiled in from project.yml.
    #[cfg(not(target_os = "macos"))]
    Some(openarc_update::VERSION.to_owned())
}

/// When the app's data folder was made: at the first launch. None where the file system does not say.
fn installed_at() -> Option<f64> {
    let folder = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/OpenArc")
    } else {
        crate::launch::data_directory()
    };
    let made = std::fs::metadata(folder).ok()?.created().ok()?;
    Some(made.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::server;

    #[test]
    fn only_a_persons_copy_sends_marks() {
        let packaged = || Some("https://api.example".to_owned());
        let url = Some("https://api.example/v1/usage".to_owned());
        assert_eq!(server(false, false, packaged()), url);
        assert_eq!(server(false, true, packaged()), None);
        // A check names its own server.
        assert_eq!(server(true, true, packaged()), url);
        // No server: an isolated copy, or sync turned off in the environment.
        assert_eq!(server(true, false, None), None);
    }
}
