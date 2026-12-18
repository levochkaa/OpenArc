//! Export as Web Page… and Export All Easels…, as the Mac app's `BrowserEaselExport`: a save dialog over the window,
//! then the Rust core writes the folder or the ZIP on a background thread; a failure says so in an alert.

use gpui::{App, Window};
use openarc_core::easels::export::{self, CoreEaselExportStrings};

use crate::ui::settings::strings::t;

/// The words an export's pages carry: the footer names today.
pub(crate) fn strings(count: usize) -> CoreEaselExportStrings {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    let days = (seconds + openarc_native::utc_offset_seconds()).div_euclid(86_400);
    let date = openarc_core::chat::prompt::day(days);
    let summary = if count == 1 {
        t("browser.easel.export_index_summary_one").replacen("%@", &date, 1)
    } else {
        t("browser.easel.export_index_summary").replacen("%d", &count.to_string(), 1).replacen("%@", &date, 1)
    };
    CoreEaselExportStrings {
        untitled: crate::easels::untitled().to_owned(),
        footer: t("browser.easel.export_footer").replacen("%@", &date, 1),
        all_easels: t("browser.easel.export_all_easels"),
        index_title: t("browser.easel.export_index_title"),
        index_summary: summary,
        language: "en".to_owned(),
    }
}

/// The faces the app ships, which the pages carry.
pub(crate) fn font_paths() -> Vec<String> {
    let directories = crate::ui::easel_editor::font_directories();
    export::FONT_FILES
        .iter()
        .filter_map(|file| directories.iter().map(|directory| directory.join(file)).find(|path| path.is_file()))
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

fn home() -> std::path::PathBuf {
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(home).map(std::path::PathBuf::from).unwrap_or_default()
}

fn fail(message: String, cx: &mut App) {
    crate::ui::dialogs::alert_then(cx, &t("browser.easel.export_failed"), &message, &[], |_, _| {});
}

/// Runs `work` off the main thread and says when it failed.
fn run(cx: &mut App, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let task = cx.background_executor().spawn(async move { work() });
    cx.spawn(async move |cx| {
        if let Err(message) = task.await {
            cx.update(|cx| fail(message, cx));
        }
    })
    .detach();
}

/// One Easel as a folder named after it.
pub(crate) fn export_page(easel_id: String, title: &str, window: &Window, cx: &mut App) {
    let Some(directory) = crate::easels::directory() else { return };
    let message = t("browser.easel.export_page_message");
    let panel = crate::ui::dialogs::FilePanel { types: &[], title: "", message: &message };
    let chosen = crate::ui::dialogs::save_path(window, cx, &title.replace('/', "-"), &panel, &home());
    cx.spawn(async move |cx| {
        let Some(path) = chosen.await else { return };
        cx.update(|cx| {
            run(cx, move || {
                export::easel_export_page(
                    directory.to_string_lossy().into_owned(),
                    easel_id,
                    path.to_string_lossy().into_owned(),
                    font_paths(),
                    strings(1),
                )
                .map_err(|error| error.to_string())
            })
        });
    })
    .detach();
}

/// Every Easel, in the Library's order, in one ZIP.
pub(crate) fn export_all(easel_ids: Vec<String>, window: &Window, cx: &mut App) {
    let Some(directory) = crate::easels::directory() else { return };
    if easel_ids.is_empty() {
        return;
    }
    let panel = crate::ui::dialogs::FilePanel { types: &["zip"], title: "", message: "" };
    let chosen = crate::ui::dialogs::save_path(window, cx, &t("browser.easel.export_archive_name"), &panel, &home());
    cx.spawn(async move |cx| {
        let Some(path) = chosen.await else { return };
        cx.update(|cx| {
            let count = easel_ids.len();
            run(cx, move || {
                export::easel_export_all(
                    directory.to_string_lossy().into_owned(),
                    easel_ids,
                    path.to_string_lossy().into_owned(),
                    font_paths(),
                    strings(count),
                )
                .map(drop)
                .map_err(|error| error.to_string())
            })
        });
    })
    .detach();
}
