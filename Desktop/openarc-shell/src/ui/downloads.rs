//! The downloads tray, as the AppKit interface's `BrowserDownloadsViewController` shows it above the Library
//! button: "Downloads" with Clear Finished, then a row for each download, newest first: its icon, name, state and
//! progress, and Open and Show in Finder once it is done.

use gpui::{Context, EventEmitter, FontWeight, Pixels, Role, SharedString, Window, div, prelude::*, px, svg};

use crate::ui::settings::{t, tf, ts};
use crate::{
    engine::{Download, DownloadState},
    ui::{
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

pub const WIDTH: Pixels = px(360.);
const INSET: f32 = 14.;
const ROW_WIDTH: f32 = 332.;
const MAX_BODY: f32 = 320.;

/// The home folder: `HOME`, or on Windows `USERPROFILE`.
pub fn home() -> std::path::PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(Into::into).unwrap_or_default()
}

/// The folder downloads go to: the one the active profile chose in Settings while it exists, else Downloads in the
/// home folder (the Mac app's `BrowserDownloadLocation`), and whether Settings chose it.
pub fn folder() -> (std::path::PathBuf, bool) {
    folder_of(&crate::ui::settings::prefs::active_profile())
}

/// A profile's download folder, and whether Settings chose it.
pub fn folder_of(profile: &str) -> (std::path::PathBuf, bool) {
    let chosen = crate::ui::settings::prefs::profile_settings(profile).download_directory;
    match Some(chosen).filter(|path| !path.is_empty() && std::path::Path::new(path).is_dir()) {
        Some(path) => (path.into(), true),
        None => (home().join("Downloads"), false),
    }
}

/// Opens a finished download in the app the system has for it, as Finder's or Explorer's Open does: a disk image
/// mounts, an app starts, an archive unpacks. With `OPENARC_SYSTEM_OPEN_LOG` naming a file, as the checks run the
/// app, nothing opens: the path is added to that file as a line.
pub fn open_with_system(path: &std::path::Path, cx: &mut gpui::App) {
    if let Some(log) = std::env::var_os("OPENARC_SYSTEM_OPEN_LOG") {
        use std::io::Write as _;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
            let _ = writeln!(file, "{}", path.display());
        }
        return;
    }
    cx.open_with_system(path);
}

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadsEvent {
    Open(String),
    Reveal(String),
    ClearFinished,
}

/// A byte count as the AppKit interface's downloads write it (`ByteCountFormatter`, file style, in kilobytes and
/// up): "Zero KB", "12 KB", "1.2 MB", "2 MB", "3.45 GB".
pub fn byte_string(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    match bytes {
        0. => t("browser.bytes.zero"),
        b if b < 999_500. => tf("browser.bytes.kilobytes", &[&((b / 1_000.).round() as i64).to_string()]),
        b if b < 999_950_000. => tf("browser.bytes.megabytes", &[&trimmed(format!("{:.1}", b / 1_000_000.))]),
        b => tf("browser.bytes.gigabytes", &[&trimmed(format!("{:.2}", b / 1_000_000_000.))]),
    }
}

/// A number's text without its fraction's trailing zeros, as `ByteCountFormatter` writes it: "2.0" as "2", "1.50"
/// as "1.5".
pub fn trimmed(text: String) -> String {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The row's state on the trailing edge.
pub fn status(state: DownloadState) -> &'static str {
    match state {
        DownloadState::InProgress => ts("browser.downloads.status.in_progress"),
        DownloadState::Complete => ts("browser.downloads.status.completed"),
        DownloadState::Canceled => ts("browser.downloads.status.canceled"),
        DownloadState::Interrupted => ts("browser.downloads.status.interrupted"),
    }
}

/// The row's second line: how far it is, or how it ended.
pub fn detail(download: &Download) -> String {
    match download.state {
        DownloadState::Complete => t("browser.downloads.detail.completed"),
        DownloadState::Canceled => t("browser.downloads.status.canceled"),
        DownloadState::Interrupted => t("browser.downloads.status.interrupted"),
        DownloadState::InProgress => {
            let received = byte_string(download.received_bytes);
            let speed = (download.bytes_per_second > 0).then(|| byte_string(download.bytes_per_second));
            match (download.total_bytes > 0, speed) {
                (true, Some(speed)) => format!("{received} of {} • {speed}/s", byte_string(download.total_bytes)),
                (true, None) => format!("{received} of {}", byte_string(download.total_bytes)),
                (false, Some(speed)) => format!("{received} • {speed}/s"),
                (false, None) => format!("{received} downloaded"),
            }
        }
    }
}

fn row_height(download: &Download) -> f32 {
    match download.state {
        DownloadState::Complete if !download.path.is_empty() => 73.,
        DownloadState::InProgress => 62.,
        _ => 53.,
    }
}

pub struct DownloadsTray {
    downloads: Vec<Download>,
    theme: Theme,
}

impl EventEmitter<DownloadsEvent> for DownloadsTray {}

impl DownloadsTray {
    pub fn new(downloads: Vec<Download>, theme: Theme) -> Self {
        Self { downloads, theme }
    }

    pub fn set_downloads(&mut self, downloads: Vec<Download>, cx: &mut Context<Self>) {
        self.downloads = downloads;
        cx.notify();
    }

    fn body_height(&self) -> f32 {
        if self.downloads.is_empty() { 96. } else { self.downloads.iter().map(row_height).sum::<f32>().min(MAX_BODY) }
    }

    pub fn height(&self) -> Pixels {
        px(INSET + 18. + 12. + self.body_height() + INSET)
    }
}

impl Render for DownloadsTray {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let link = |id: SharedString, label: &'static str, event: DownloadsEvent, cx: &mut Context<Self>| {
            div()
                .id(id.clone())
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(label)
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::accent_color())
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
                .child(label)
        };
        let reveal_label = ts("browser.downloads.reveal");
        let count = self.downloads.len();
        let rows: Vec<_> = self
            .downloads
            .iter()
            .enumerate()
            .map(|(index, download)| {
                let (symbol_name, tint) = match download.state {
                    DownloadState::InProgress => ("arrow.down", theme.secondary_text),
                    DownloadState::Complete => ("checkmark.circle.fill", gpui::rgb(0x34c759)),
                    DownloadState::Canceled => ("xmark.circle", theme.secondary_text),
                    DownloadState::Interrupted => ("exclamationmark.triangle", theme.secondary_text),
                };
                let icon = symbol(symbol_name, 15., Weight::Semibold);
                let name: SharedString = if download.file_name.is_empty() {
                    t("browser.downloads.default_file_name").into()
                } else {
                    download.file_name.clone().into()
                };
                let id = format!("browser.downloads.item.{}", download.id);
                let fraction = (download.total_bytes > 0)
                    .then(|| (download.received_bytes as f32 / download.total_bytes as f32).clamp(0., 1.));
                let actions = download.state == DownloadState::Complete && !download.path.is_empty();
                let path = download.path.clone();
                div()
                    .id(SharedString::from(id.clone()))
                    .accessibility_id(id)
                    .relative()
                    .w(px(ROW_WIDTH))
                    .h(px(row_height(download)))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(9.))
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(tint)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(32.))
                            .right(px(80.))
                            .top(px(9.))
                            .h(px(18.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.primary_text)
                            .truncate()
                            .child(name),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(0.))
                            .top(px(12.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.secondary_text)
                            .child(status(download.state)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(32.))
                            .right(px(0.))
                            .top(px(32.))
                            .text_size(px(11.5))
                            .text_color(theme.secondary_text)
                            .truncate()
                            .child(detail(download)),
                    )
                    .when(download.state == DownloadState::InProgress, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left(px(32.))
                                .right(px(0.))
                                .top(px(51.))
                                .h(px(4.))
                                .rounded(px(2.))
                                .bg(theme.button_background)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded(px(2.))
                                        .bg(theme::accent_color())
                                        .w(px((ROW_WIDTH - 32.) * fraction.unwrap_or(0.))),
                                ),
                        )
                    })
                    .when(actions, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left(px(28.))
                                .top(px(48.))
                                .h(px(20.))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(link(
                                    format!("browser.downloads.open.{}", download.id).into(),
                                    ts("browser.downloads.open"),
                                    DownloadsEvent::Open(path.clone()),
                                    cx,
                                ))
                                .child(link(
                                    format!("browser.downloads.reveal.{}", download.id).into(),
                                    reveal_label,
                                    DownloadsEvent::Reveal(path),
                                    cx,
                                )),
                        )
                    })
                    .when(index + 1 < count, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left(px(34.))
                                .right(px(0.))
                                .bottom(px(0.))
                                .h(px(1.))
                                .bg(theme.sidebar_divider),
                        )
                    })
            })
            .collect();
        let finished = self.downloads.iter().any(|download| download.state != DownloadState::InProgress);
        div()
            .id("browser.downloads.popover")
            .role(Role::Group)
            .accessibility_id("browser.downloads.popover")
            .aria_label(crate::ui::settings::strings::t("browser.library.media_source.downloads"))
            .occlude()
            .relative()
            .w(WIDTH)
            .h(self.height())
            .rounded(crate::platform::popup_card_corner(px(12.)))
            .bg(theme.find_bar_fill)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: gpui::point(px(0.), px(3.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .child(
                div()
                    .absolute()
                    .left(px(INSET))
                    .top(px(INSET))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .child(crate::ui::settings::strings::t("browser.library.media_source.downloads")),
            )
            .child(
                div()
                    .id("browser.downloads.clear-finished")
                    .role(Role::Button)
                    .accessibility_id("browser.downloads.clear-finished")
                    .aria_label(crate::ui::settings::strings::t("browser.downloads.clear_finished"))
                    .absolute()
                    .right(px(INSET))
                    .top(px(14.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if finished { theme::accent_color().into() } else { theme.secondary_text })
                    .when(finished, |button| {
                        button
                            .cursor_pointer()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DownloadsEvent::ClearFinished)))
                    })
                    .child(crate::ui::settings::strings::t("browser.downloads.clear_finished")),
            )
            .map(|tray| {
                if self.downloads.is_empty() {
                    tray.child(
                        div()
                            .absolute()
                            .left(px(INSET))
                            .top(px(44.))
                            .w(px(ROW_WIDTH))
                            .h(px(96.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(theme.secondary_text)
                            .child(crate::ui::settings::strings::t("browser.downloads.empty")),
                    )
                } else {
                    tray.child(
                        div()
                            .id("browser.downloads.list")
                            .absolute()
                            .left(px(INSET))
                            .top(px(44.))
                            .w(px(ROW_WIDTH))
                            .h(px(self.body_height()))
                            .overflow_y_scroll()
                            .children(rows),
                    )
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_sizes_and_progress_as_the_mac_does() {
        assert_eq!(byte_string(0), "Zero KB");
        assert_eq!(byte_string(6), "0 KB");
        assert_eq!(byte_string(999), "1 KB");
        assert_eq!(byte_string(12_400), "12 KB");
        assert_eq!(byte_string(1_234_567), "1.2 MB");
        assert_eq!(byte_string(1_070_000_000), "1.07 GB");
        assert_eq!(byte_string(3_000_000_000), "3 GB");
        let download = Download {
            profile_path: None,
            page: 1,
            id: 1,
            file_name: "file.txt".into(),
            url: String::new(),
            path: String::new(),
            received_bytes: 500_000,
            total_bytes: 2_000_000,
            bytes_per_second: 0,
            state: DownloadState::InProgress,
            insecure: false,
            harmful: false,
        };
        assert_eq!(detail(&download), "500 KB of 2 MB");
    }
}
