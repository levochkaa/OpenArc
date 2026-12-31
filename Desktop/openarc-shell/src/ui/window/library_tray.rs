//! The downloads tray over the bottom of the sidebar while the Library button is hovered, as the AppKit interface's
//! `BrowserDownloadsTrayView`: the newest files of the download folder and the downloads still running, oldest at
//! the top and the newest by the button. It shows 0.15 s after the pointer reaches the button and stays while the
//! pointer is over the button or the tray; the rows rise from the button and fade in while the list above fades
//! out, and on the way out they sink and fade first, then the list comes back. A click on a file previews it over the
//! window with the tray's other files beside it, and Remove from List takes a file out of the tray, leaving it in its
//! folder (`browser.downloads.hiddenTrayPaths`, the Mac app's `hiddenTrayDownloadPaths`).

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};

use gpui::{AnyElement, Context, MouseButton, Pixels, Role, SharedString, Window, div, prelude::*, px, svg};

use super::BrowserWindow;
use crate::ui::settings::{t, ts};
use crate::{
    engine::DownloadState,
    ui::{
        downloads::detail,
        motion::{Animated, Curve},
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

const ROW_HEIGHT: f32 = 56.;
const MAXIMUM_ENTRIES: usize = 4;
/// How far the rows gather toward the Library button as they come in, and as they leave, as a share of their
/// distance from it; the point they gather toward lies this far below the tray.
const SHOW_SPREAD: f32 = 0.46;
const HIDE_SPREAD: f32 = 0.1;
const GATHER_POINT_BELOW: f32 = 55.;
const THUMBNAIL_SIZE: f32 = 40.;
/// A label's text cell insets its text this far from the label's frame on each side.
const LABEL_INSET: f32 = 2.;
/// The list above fades in over this many points above the tray.
const FADE_BAND: f32 = 155.;
/// Where the Mac app keeps the files taken out of the tray, and how many of the newest it keeps.
const HIDDEN_KEY: &str = "browser.downloads.hiddenTrayPaths";
const HIDDEN_LIMIT: usize = 300;

/// The tray's rows rising and fading in; sinking and fading out; the list fading out and coming back.
const TRAY_IN: Curve = Curve::Bezier { duration: 0.19, x1: 0.215, y1: 0.61, x2: 0.355, y2: 1. };
const TRAY_OUT: Curve = Curve::EaseInOut(0.12);
const LIST_OUT: Curve = Curve::EaseInOut(0.1);
const LIST_BACK: Curve = Curve::EaseInOut(0.14);

/// A row: a file of the download folder, or a download the engine reports.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayEntry {
    pub path: PathBuf,
    pub title: String,
    pub date: SystemTime,
    /// A running download's progress, in place of when it arrived.
    pub progress: Option<String>,
    pub fraction: Option<f32>,
    /// A running download stops with this id.
    pub cancel: Option<u32>,
    /// A canceled or failed download: no file to show, open or reveal.
    pub canceled: bool,
}

impl TrayEntry {
    fn is_file(&self) -> bool {
        self.progress.is_none() && !self.canceled
    }
}

/// Where along a row its file's full name shows, as a share of the row's width.
const NAME_TIP_X: f32 = 0.97;

/// Drags a downloaded file out of the window holding `window`, wherever the pointer takes it: into a page, the
/// file manager or another app (macOS from the window's view; Windows as the system's file drag; Linux through XDND).
fn begin_file_drag(path: &Path, window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = crate::platform::native_view(window) {
        // SAFETY: the window's own view, on the main thread, while the pointer's drag is handled.
        unsafe { openarc_native::page_tools::begin_file_drag(view, &path.to_string_lossy(), None, 40.) };
    }
    #[cfg(windows)]
    openarc_native::drag_file_out(crate::platform::native_window(window), &path.to_string_lossy());
    #[cfg(target_os = "linux")]
    window.start_file_drag(vec![path.to_path_buf()]);
}

/// The tray's state in a window.
pub struct LibraryTray {
    button_hovered: bool,
    tray_hovered: bool,
    /// Whether it is on screen, coming in or going out.
    visible: bool,
    hiding: bool,
    /// 0 while the rows are gathered toward the Library button and clear, 1 in place.
    entrance: Animated,
    spread: f32,
    /// How far the list above is faded out, 0 to 1.
    fade: Animated,
    files: Vec<TrayEntry>,
    thumbnails: super::media::Thumbnails,
    /// The next change, after its delay.
    pending: Option<gpui::Task<()>>,
    /// Where a press on a file's row began, until it moves far enough to drag the file out.
    pub(super) drag_from: Option<(PathBuf, gpui::Point<Pixels>)>,
}

impl Default for LibraryTray {
    fn default() -> Self {
        Self {
            button_hovered: false,
            tray_hovered: false,
            visible: false,
            hiding: false,
            entrance: Animated::new(0.),
            spread: SHOW_SPREAD,
            fade: Animated::new(0.),
            files: Vec::new(),
            thumbnails: Default::default(),
            pending: None,
            drag_from: None,
        }
    }
}

/// The folder downloads go to, as the Mac app's `BrowserDownloadLocation` takes it.
fn download_folder() -> PathBuf {
    crate::ui::downloads::folder().0
}

/// The newest visible items of `folder`, newest last; unfinished downloads and the files taken out of the tray
/// (`hidden`, by path) are left out.
pub fn recent_entries(folder: &Path, hidden: &[String], limit: usize) -> Vec<TrayEntry> {
    if limit == 0 {
        return Vec::new();
    }
    let Ok(items) = std::fs::read_dir(folder) else { return Vec::new() };
    let hidden: std::collections::HashSet<&Path> = hidden.iter().map(Path::new).collect();
    // Only keep the four paths the tray can show. On volumes with whole-second timestamps use the
    // file name to break ties, so a second read always picks the same files.
    let mut files = Vec::new();
    for item in items.flatten() {
        let path = item.path();
        if path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
            || path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("crdownload") || ext.eq_ignore_ascii_case("download"))
            || hidden.contains(path.as_path())
        {
            continue;
        }
        let Ok(metadata) = item.metadata() else { continue };
        let Ok(date) = metadata.created().or_else(|_| metadata.modified()) else { continue };
        let file = (date, path.into_os_string());
        let mut index = files.partition_point(|other| other < &file);
        if files.len() == limit {
            if index == 0 {
                continue;
            }
            files.remove(0);
            index -= 1;
        }
        files.insert(index, file);
    }
    files
        .into_iter()
        .map(|(date, path)| TrayEntry {
            title: Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
            path: path.into(),
            date,
            progress: None,
            fraction: None,
            cancel: None,
            canceled: false,
        })
        .collect()
}

/// The files taken out of the tray with `path` among them, the newest few hundred kept so the list stays short.
pub fn hiding(mut hidden: Vec<String>, path: &str) -> Vec<String> {
    if !hidden.iter().any(|hidden| hidden == path) {
        hidden.push(path.to_owned());
    }
    let skip = hidden.len().saturating_sub(HIDDEN_LIMIT);
    hidden.split_off(skip)
}

/// Files and canceled downloads by date, then the running downloads, newest last; a running download's file is
/// already on disk and shows once, with its progress.
pub fn merged(files: Vec<TrayEntry>, canceled: Vec<TrayEntry>, running: Vec<TrayEntry>) -> Vec<TrayEntry> {
    let mut settled: Vec<TrayEntry> =
        files.into_iter().filter(|file| !running.iter().any(|entry| entry.path == file.path)).chain(canceled).collect();
    settled.sort_by(|a, b| a.date.cmp(&b.date));
    let all: Vec<TrayEntry> = settled.into_iter().chain(running).collect();
    let skip = all.len().saturating_sub(MAXIMUM_ENTRIES);
    all.into_iter().skip(skip).collect()
}

/// The rows' ids, by their files. Two canceled downloads of one file have the same path, and rows with one id share
/// their hover: each draw would take it from the one under the pointer and give it back, without end.
fn row_ids(entries: &[TrayEntry]) -> Vec<String> {
    let id = |(index, entry): (usize, &TrayEntry)| {
        let before = entries[..index].iter().filter(|other| other.path == entry.path).count();
        let id = format!("browser.sidebar.downloads-tray.{}", entry.path.display());
        if before == 0 { id } else { format!("{id}#{}", before + 1) }
    };
    entries.iter().enumerate().map(id).collect()
}

/// "42 minutes ago", as `RelativeDateTimeFormatter` says it.
pub fn relative_date(date: SystemTime, now: SystemTime) -> String {
    let (seconds, past) = match now.duration_since(date) {
        Ok(elapsed) => (elapsed.as_secs(), true),
        Err(error) => (error.duration().as_secs(), false),
    };
    let (count, unit) = match seconds {
        0..60 => (seconds, "second"),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..604_800 => (seconds / 86_400, "day"),
        604_800..2_629_800 => (seconds / 604_800, "week"),
        2_629_800..31_557_600 => (seconds / 2_629_800, "month"),
        _ => (seconds / 31_557_600, "year"),
    };
    let unit = if count == 1 { unit.to_owned() } else { format!("{unit}s") };
    if past && seconds > 0 { format!("{count} {unit} ago") } else { format!("in {count} {unit}") }
}

/// How far below its place a row sits: rows farther from the button travel farther, so the stack opens upward
/// from it.
fn entrance_offset(row_mid: f32, tray_height: f32, entrance: f32, spread: f32) -> f32 {
    (1. - entrance.clamp(0., 1.)) * spread * (tray_height + GATHER_POINT_BELOW - row_mid)
}

impl BrowserWindow {
    /// The entries the tray shows now: the folder's newest files with the engine's downloads.
    fn tray_entries(&self) -> Vec<TrayEntry> {
        let entry = |download: &super::download_history::Row| TrayEntry {
            path: if download.path.is_empty() {
                PathBuf::from(&download.file_name)
            } else {
                PathBuf::from(&download.path)
            },
            title: download.file_name.clone(),
            date: download.started,
            progress: None,
            fraction: None,
            cancel: None,
            canceled: false,
        };
        let running = self
            .downloads
            .iter()
            .filter(|download| download.state == DownloadState::InProgress)
            .map(|download| TrayEntry {
                progress: Some(detail(download)),
                fraction: (download.total_bytes > 0)
                    .then(|| (download.received_bytes as f32 / download.total_bytes as f32).clamp(0., 1.)),
                cancel: Some(download.id),
                ..entry(download)
            })
            .collect();
        // A canceled download left no file; it shows by when it began, with where it came from.
        let canceled = self
            .downloads
            .iter()
            .filter(|download| matches!(download.state, DownloadState::Canceled | DownloadState::Interrupted))
            .map(|download| {
                let host = download
                    .url
                    .split_once("://")
                    .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("www."))
                    .unwrap_or_default()
                    .to_owned();
                let progress = if download.state == DownloadState::Interrupted {
                    t("browser.downloads.tray_failed")
                } else if host.is_empty() {
                    t("browser.downloads.status.canceled")
                } else {
                    crate::ui::settings::tf("browser.downloads.tray_canceled_from_host", &[&host])
                };
                TrayEntry { progress: Some(progress), canceled: true, ..entry(download) }
            })
            .collect();
        merged(self.library_tray.files.clone(), canceled, running)
    }

    /// Whether the tray is on screen, coming in or going out.
    pub(super) fn library_tray_shown(&self) -> bool {
        self.library_tray.visible
    }

    /// The pointer came onto the Library button or left it.
    pub(super) fn library_button_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.library_tray.button_hovered = hovered;
        self.schedule_library_tray(cx);
    }

    fn schedule_library_tray(&mut self, cx: &mut Context<Self>) {
        let tray = &mut self.library_tray;
        let shows = tray.button_hovered || tray.tray_hovered;
        if shows == (tray.visible && !tray.hiding) {
            tray.pending = None;
            return;
        }
        let delay = Duration::from_secs_f32(if shows { 0.15 } else { 0.1 });
        tray.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.set_library_tray_shown(shows, cx)).ok();
        }));
    }

    fn set_library_tray_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.library_tray.pending = None;
        if !shown {
            self.present_library_tray(false, cx);
            return;
        }
        // The folder's newest files come first, read off the main thread; the tray shows once they are in. A pointer
        // that leaves before then drops the wait with `pending`.
        let read = self.read_tray_files(cx);
        self.library_tray.pending = Some(cx.spawn(async move |this, cx| {
            let files = read.await;
            this.update(cx, |this, cx| {
                this.library_tray.pending = None;
                if let Some(files) = files {
                    this.library_tray.files = files;
                }
                this.present_library_tray(true, cx);
            })
            .ok();
        }));
    }

    fn present_library_tray(&mut self, shown: bool, cx: &mut Context<Self>) {
        let entries = if shown { self.tray_entries() } else { Vec::new() };
        let tray = &mut self.library_tray;
        if entries.is_empty() {
            if !tray.visible || tray.hiding {
                return;
            }
            tray.hiding = true;
            if tray.entrance.value() >= 1. {
                tray.spread = HIDE_SPREAD;
            }
            tray.entrance.set(0., TRAY_OUT);
            // The rows go first, then the list comes back.
            tray.pending = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(TRAY_OUT.duration())).await;
                this.update(cx, |this, cx| {
                    let tray = &mut this.library_tray;
                    if tray.hiding {
                        tray.fade.set(0., LIST_BACK);
                    }
                    cx.notify();
                })
                .ok();
                cx.background_executor().timer(Duration::from_secs_f64(LIST_BACK.duration())).await;
                this.update(cx, |this, cx| {
                    let tray = &mut this.library_tray;
                    if tray.hiding {
                        tray.hiding = false;
                        tray.visible = false;
                        tray.pending = None;
                    }
                    cx.notify();
                })
                .ok();
            }));
            cx.notify();
            return;
        }
        if !tray.visible {
            tray.visible = true;
            tray.entrance.jump(0.);
            tray.spread = SHOW_SPREAD;
        }
        tray.hiding = false;
        tray.entrance.set(1., TRAY_IN);
        tray.fade.set(1., LIST_OUT);
        cx.notify();
    }

    /// The download folder's newest files, read on a background thread: macOS holds a read of Downloads while it
    /// asks the person for access to it, and the window keeps drawing meanwhile. One read runs at a time for the
    /// app; `None` when one already runs, and the files read last stay.
    fn read_tray_files(&self, cx: &Context<Self>) -> gpui::Task<Option<Vec<TrayEntry>>> {
        static READING: AtomicBool = AtomicBool::new(false);
        /// Lets the next read start once this one ends or is dropped before it began.
        struct Reading;
        impl Drop for Reading {
            fn drop(&mut self) {
                READING.store(false, Ordering::Release);
            }
        }
        if READING.swap(true, Ordering::AcqRel) {
            return gpui::Task::ready(None);
        }
        let reading = Reading;
        let hidden = openarc_native::defaults_strings(HIDDEN_KEY);
        cx.background_executor().spawn(async move {
            let _reading = reading;
            Some(recent_entries(&download_folder(), &hidden, MAXIMUM_ENTRIES))
        })
    }

    /// Remove from List: the file leaves the tray and stays in its folder; an older file takes its place.
    fn remove_from_tray(&mut self, path: &Path, cx: &mut Context<Self>) {
        let hidden = hiding(openarc_native::defaults_strings(HIDDEN_KEY), &path.to_string_lossy());
        openarc_native::set_defaults_strings(HIDDEN_KEY, &hidden);
        let removed = path.to_owned();
        self.library_tray.files.retain(|entry| entry.path != removed);
        cx.notify();
        let read = self.read_tray_files(cx);
        cx.spawn(async move |this, cx| {
            if let Some(files) = read.await {
                this.update(cx, |this, cx| {
                    this.library_tray.files = files;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// The tray's files, in its order, as the file viewer goes through them.
    pub(super) fn tray_viewer_files(&self) -> Vec<crate::ui::file_viewer::ViewerFile> {
        self.tray_entries()
            .into_iter()
            .filter(TrayEntry::is_file)
            .map(|entry| crate::ui::file_viewer::ViewerFile { path: entry.path, title: entry.title, date: entry.date })
            .collect()
    }

    /// A click on a file of the tray: a video, a song, a picture or a PDF shows in the file viewer among the tray's
    /// others, any other file opens in the app the system has for it.
    fn open_tray_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.tray_viewer_files();
        self.open_download(path, &files, window, cx);
    }

    /// How far the list above the tray is faded out, and the tray's height; `None` while it is away.
    pub(super) fn library_tray_fade(&self) -> Option<(f32, Pixels)> {
        let tray = &self.library_tray;
        (tray.visible || tray.fade.value() > 0.).then(|| {
            let rows = self.tray_entries().len();
            (tray.fade.value(), px(rows as f32 * ROW_HEIGHT))
        })
    }

    /// The list's fade above the tray, as AppKit's mask over the list (`BrowserDownloadsTrayListFade`): how much of
    /// the list stays from the tray's top down (1 less how far it has faded out), and the tray's height, while the
    /// tray shows or goes. The list fades in over `FADE_BAND` points above the tray.
    pub(super) fn library_tray_list_fade(&self, window: &mut Window) -> Option<(f32, Pixels, Pixels)> {
        let (strength, tray_height) = self.library_tray_fade()?;
        if self.library_tray.fade.is_running() {
            window.request_animation_frame();
        }
        (strength > 0.).then_some((1. - strength, tray_height, px(FADE_BAND)))
    }

    /// The tray's rows, their bottom at the bottom of the list above the footer, `width` wide.
    pub(super) fn render_library_tray(
        &mut self,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.library_tray.visible {
            return None;
        }
        let entries = self.tray_entries();
        let entrance = self.library_tray.entrance.value();
        if self.library_tray.entrance.is_running() {
            window.request_animation_frame();
        }
        let spread = self.library_tray.spread;
        let height = entries.len() as f32 * ROW_HEIGHT;
        let mut tray = div()
            .id("browser.sidebar.downloads-tray")
            .absolute()
            .left(px(0.))
            .bottom(-theme::SIDEBAR_DOCK_TOP_INSET)
            .w(width)
            // It reaches down to the Library button, so the pointer crossing to it keeps it open.
            .h(px(height) + theme::SIDEBAR_DOCK_TOP_INSET)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.library_tray.tray_hovered = *hovered;
                this.schedule_library_tray(cx);
            }));
        let ids = row_ids(&entries);
        for (index, (entry, id)) in entries.into_iter().zip(ids).enumerate() {
            let y = index as f32 * ROW_HEIGHT;
            let offset = entrance_offset(y + ROW_HEIGHT / 2., height, entrance, spread);
            let opacity = entrance.clamp(0., 1.);
            tray = tray.child(self.render_tray_row(id.into(), entry, y + offset, opacity, width, theme, window, cx));
        }
        Some(tray.into_any_element())
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tray_row(
        &mut self,
        id: SharedString,
        entry: TrayEntry,
        y: f32,
        opacity: f32,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let running = entry.progress.is_some() && !entry.canceled;
        let thumbnail = entry.is_file().then(|| {
            let image = self
                .download_thumbnail(&entry.path, THUMBNAIL_SIZE, window, cx)
                .unwrap_or_else(|| self.file_icon(&entry.title, THUMBNAIL_SIZE, window, theme, cx));
            div()
                .absolute()
                .left(px(8.))
                .top(px((ROW_HEIGHT - THUMBNAIL_SIZE) / 2.))
                .size(px(THUMBNAIL_SIZE))
                .child(image)
        });
        let detail = entry.progress.clone().unwrap_or_else(|| relative_date(entry.date, SystemTime::now()));
        let cancel_size = 24.;
        // The labels' frames start at 60 pt; their text keeps a text cell's 2 pt inset on each side.
        let text_x = 60. + LABEL_INSET;
        let text_width = if entry.cancel.is_some() {
            f32::from(width) - 12. - cancel_size - 6. - 60.
        } else {
            f32::from(width) - 10. - 60.
        } - 2. * LABEL_INSET;
        let hover_id = id.clone();
        let tip_id: SharedString = format!("{id}.name").into();
        let name = entry.title.clone();
        let open = entry.clone();
        let menu = entry.clone();
        let space = entry.clone();
        let cancel = entry.cancel;
        let ring = running.then(|| progress_ring(entry.fraction.unwrap_or(0.)));
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(entry.title.clone())
            .aria_value(detail.clone())
            .absolute()
            .left(px(0.))
            .top(px(y))
            .w(width)
            .h(px(ROW_HEIGHT))
            .opacity(opacity)
            .when(hovered, |row| {
                row.child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .right(px(4.))
                        .top(px(2.))
                        .bottom(px(2.))
                        .rounded(px(10.))
                        .bg(theme.row_hover),
                )
            })
            .children(thumbnail)
            .children(
                ring.map(|ring| {
                    div().absolute().left(px(14.)).top(px((ROW_HEIGHT - 28.) / 2.)).size(px(28.)).child(ring)
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    // The 14 pt label draws its text half a point lower in its 18 pt frame than a line at its top.
                    .top(px(ROW_HEIGHT / 2. - 18. + 0.5))
                    .w(px(text_width.max(0.)))
                    .h(px(18.))
                    .text_size(px(14.))
                    .line_height(px(14. * 1.193))
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(entry.title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(text_x))
                    .top(px(ROW_HEIGHT / 2. + 1.))
                    .w(px(text_width.max(0.)))
                    .h(px(16.))
                    .text_size(px(12.))
                    .line_height(px(12. * 1.193))
                    .text_color(theme.secondary_text)
                    .truncate()
                    .child(detail),
            )
            .when_some(cancel, |row, download| {
                let xmark = symbol("xmark", 11., Weight::Semibold);
                row.child(
                    div()
                        .id(SharedString::from(format!("browser.sidebar.downloads-tray.cancel.{download}")))
                        .role(Role::Button)
                        .aria_label(crate::ui::settings::strings::t("browser.downloads.cancel"))
                        .absolute()
                        .left(width - px(12. + cancel_size))
                        .top(px((ROW_HEIGHT - cancel_size) / 2.))
                        .size(px(cancel_size))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        // Its hover background shows while its row is hovered too.
                        .when(hovered, |button| button.bg(theme.row_close_hover))
                        .hover(|button| button.bg(theme.row_close_hover))
                        .child(
                            svg()
                                .path(xmark.path)
                                .w(xmark.size.width)
                                .h(xmark.size.height)
                                .text_color(theme.row_close_foreground),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.cancel_download(download, cx);
                        })),
                )
            })
            // Its full name shows at the row's trailing corner, past the sidebar's edge.
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .h(px(ROW_HEIGHT))
                    .left(width * NAME_TIP_X - px(1.))
                    .w(px(2.))
                    .child(crate::ui::tooltip::anchor(&self.tooltips.anchors, tip_id.clone())),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.set_hovered_row(&hover_id, *hovered, cx);
                // Space previews a finished file while the pointer rests on it.
                if space.is_file() {
                    let files = this.tray_viewer_files();
                    this.hover_download(&space.path, &files, *hovered);
                }
                crate::ui::tooltip::hover(
                    this,
                    tip_id.clone(),
                    crate::ui::tooltip::TooltipTarget::Row,
                    crate::ui::tooltip::TooltipContent::new(name.clone()),
                    *hovered,
                    window,
                    cx,
                );
            }))
            // A file dragged out of its row leaves a copy wherever it lands.
            .when(entry.is_file(), |row| {
                let path = entry.path.clone();
                row.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                        this.library_tray.drag_from = Some((path.clone(), event.position));
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.library_tray.drag_from = None))
                .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, _| {
                    this.drag_file_out(event, window);
                }))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if open.is_file() {
                    this.open_tray_file(&open.path, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_tray_menu(menu.clone(), event.position, window, cx);
                }),
            )
            .into_any_element()
    }

    /// The pointer moved over a file's row while pressed: past 4 pt the file is dragged out of the window.
    pub(super) fn drag_file_out(&mut self, event: &gpui::MouseMoveEvent, window: &Window) {
        let Some((path, origin)) = self.library_tray.drag_from.clone() else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.library_tray.drag_from = None;
            return;
        }
        let moved = event.position - origin;
        if f32::from(moved.x).hypot(f32::from(moved.y)) < 4. {
            return;
        }
        self.library_tray.drag_from = None;
        begin_file_drag(&path, window);
    }

    /// A downloaded file `side` points a side, as the Mac app's `BrowserDownloadThumbnailView`: a picture fills a
    /// rounded square, another file shows its QuickLook thumbnail, or its icon until that comes or when there is
    /// none. It fills the frame the caller places.
    pub(super) fn download_thumbnail(
        &mut self,
        path: &Path,
        side: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picture = super::media::is_picture(path);
        if !picture && !cfg!(target_os = "macos") {
            // Only Quick Look can preview documents and movies. Keep their system icons elsewhere.
            return None;
        }
        let scale = window.scale_factor();
        let made = match self.library_tray.thumbnails.get(path) {
            Some(made) => made.clone(),
            None => {
                self.library_tray.thumbnails.insert(path.to_owned(), None);
                let made_for = path.to_owned();
                cx.spawn(async move |this, cx| {
                    let source = made_for.clone();
                    let image = cx
                        .background_executor()
                        .spawn(async move {
                            if picture {
                                square_thumbnail(&source)
                            } else {
                                // Made at the tray's size; the Library's smaller rows show it scaled down.
                                openarc_native::quick_look_thumbnail_png(
                                    &source.to_string_lossy(),
                                    f64::from(THUMBNAIL_SIZE),
                                    f64::from(scale),
                                )
                                .and_then(|png| crate::ui::favicons::decode(&png))
                            }
                        })
                        .await;
                    this.update(cx, |this, cx| {
                        this.library_tray.thumbnails.insert(made_for, image);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                None
            }
        };
        let image = made?;
        // Sized outright: a thumbnail not square, made for the tray, would take its own height in a smaller frame.
        Some(if picture {
            gpui::img(image).size(px(side)).rounded(px(6.)).into_any_element()
        } else {
            gpui::img(image).size(px(side)).object_fit(gpui::ObjectFit::Contain).into_any_element()
        })
    }

    /// A finished file's menu, as the tray's in the Mac app: Copy, the ways to send it (Messages, AirDrop), Open in the
    /// app that opens it, Show in Finder, Remove from List and Move to Trash; a running download's Cancel Download.
    fn show_tray_menu(
        &mut self,
        entry: TrayEntry,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let picture = super::media::is_picture(&entry.path);
        let items: Vec<(MenuItem, u8)> = if entry.is_file() {
            let file = entry.path.to_string_lossy();
            let mut items = vec![
                (
                    MenuItem::new(
                        if picture { ts("browser.downloads.copy_image") } else { ts("browser.downloads.copy_file") },
                        crate::platform::can_copy_file(picture),
                    ),
                    1,
                ),
                (MenuItem::separator(), 0),
            ];
            // A service chosen sends the file there and then.
            let shares = openarc_native::file_share_services(&file);
            if !shares.is_empty() {
                items.extend(shares.into_iter().map(|(service, title)| {
                    (MenuItem { share_file: Some((file.to_string(), service)), ..MenuItem::new(title, true) }, 0)
                }));
                items.push((MenuItem::separator(), 0));
            }
            let open = match openarc_native::default_app_name(&file) {
                Some(application) => crate::ui::settings::strings::tf("browser.downloads.open_in_app", &[&application]),
                None => t("browser.downloads.open"),
            };
            items.extend([
                (MenuItem::new(open, true), 2),
                (MenuItem::new(ts("browser.downloads.reveal"), true), 3),
                (MenuItem::separator(), 0),
                (MenuItem::new(ts("browser.downloads.remove_from_list"), true), 6),
                (MenuItem::new(super::library::trash_title(), true), 4),
            ]);
            items
        } else if entry.cancel.is_some() {
            vec![(MenuItem::new(ts("browser.downloads.cancel"), true), 5)]
        } else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let chosen = anchor.show(cx, position, &menu).await;
            // The pointer where the menu left it takes what lies under it again, as AppKit's tracking areas do once
            // a menu closes: the Library button under it shows its tooltip.
            #[cfg(not(target_os = "macos"))]
            cx.update(|window, cx| {
                let moved = gpui::MouseMoveEvent {
                    position: window.mouse_position(),
                    pressed_button: None,
                    modifiers: window.modifiers(),
                };
                window.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
            })
            .ok();
            let Some(chosen) = chosen else { return };
            let path = entry.path.clone();
            this.update(cx, |this, cx| match items[chosen].1 {
                1 => {
                    this.copy_download(&path, picture, cx);
                }
                2 => crate::ui::downloads::open_with_system(&path, cx),
                3 => cx.reveal_path(&path),
                4 => {
                    openarc_native::move_to_trash(&path.to_string_lossy());
                }
                5 => {
                    if let Some(download) = entry.cancel {
                        this.cancel_download(download, cx);
                    }
                }
                6 => this.remove_from_tray(&path, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }
}

/// A picture made small and cut to a square about its middle, as a layer's aspect fill shows it.
fn square_thumbnail(path: &Path) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let image = super::media::small_picture(path, 200)?;
    let side = image.width().min(image.height());
    let mut pixels = image.crop_imm((image.width() - side) / 2, (image.height() - side) / 2, side, side).into_rgba8();
    // GPUI takes BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])))
}

/// A running download: an accent ring that fills with it, around a down arrow.
fn progress_ring(fraction: f32) -> AnyElement {
    let arrow = symbol("arrow.down", 12., Weight::Bold);
    let accent = theme::accent_color();
    div()
        .size_full()
        .relative()
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let line = 2.5;
                    let radius = f32::from(bounds.size.width) / 2. - line / 2.;
                    let center = bounds.center();
                    let point = |angle: f32| center + gpui::point(px(radius * angle.cos()), px(radius * angle.sin()));
                    let arc = |from: f32, to: f32| {
                        let mut path = gpui::PathBuilder::stroke(px(line));
                        let steps = (((to - from).abs() / 0.1).ceil() as usize).max(2);
                        path.move_to(point(from));
                        for step in 1..=steps {
                            path.line_to(point(from + (to - from) * step as f32 / steps as f32));
                        }
                        path.build().ok()
                    };
                    let start = -std::f32::consts::FRAC_PI_2;
                    if let Some(track) = arc(start, start + std::f32::consts::TAU) {
                        window.paint_path(track, accent.opacity(0.25));
                    }
                    if fraction > 0.
                        && let Some(progress) = arc(start, start + std::f32::consts::TAU * fraction.min(1.))
                    {
                        window.paint_path(progress, accent);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(svg().path(arrow.path).w(arrow.size.width).h(arrow.size.height).text_color(accent)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, seconds: u64) -> TrayEntry {
        TrayEntry {
            path: PathBuf::from(format!("/d/{name}")),
            title: name.to_owned(),
            date: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
            progress: None,
            fraction: None,
            cancel: None,
            canceled: false,
        }
    }

    #[test]
    fn the_newest_four_show_with_running_downloads_last() {
        let files = vec![entry("a", 1), entry("b", 2), entry("c", 3), entry("d", 4)];
        let running = vec![TrayEntry { progress: Some("1 MB".into()), ..entry("c", 9) }];
        let merged = merged(files, vec![entry("x", 5)], running);
        let names: Vec<&str> = merged.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(names, ["b", "d", "x", "c"]);
    }

    #[test]
    fn two_canceled_downloads_of_one_file_are_two_rows() {
        let canceled = |seconds| TrayEntry { canceled: true, ..entry("a", seconds) };
        let ids = row_ids(&[canceled(1), entry("b", 2), canceled(3)]);
        assert_eq!(ids[0], "browser.sidebar.downloads-tray./d/a");
        assert_eq!(ids[2], "browser.sidebar.downloads-tray./d/a#2");
        assert!(ids[1].ends_with("/d/b"));
    }

    #[test]
    fn a_file_taken_out_of_the_tray_stays_out_and_an_older_one_takes_its_place() {
        let folder = std::env::temp_dir().join(format!("openarc-tray-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.crdownload", "g.DOWNLOAD", ".hidden"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        let names = |entries: Vec<TrayEntry>| entries.into_iter().map(|entry| entry.title).collect::<Vec<_>>();
        assert_eq!(names(recent_entries(&folder, &[], MAXIMUM_ENTRIES)), ["b.txt", "c.txt", "d.txt", "e.txt"]);
        assert!(recent_entries(&folder, &[], 0).is_empty());
        assert_eq!(names(recent_entries(&folder, &[], 1)), ["e.txt"]);
        let hidden = hiding(Vec::new(), &folder.join("e.txt").to_string_lossy());
        assert_eq!(names(recent_entries(&folder, &hidden, MAXIMUM_ENTRIES)), ["a.txt", "b.txt", "c.txt", "d.txt"]);
        let mut many = vec![String::from("elsewhere"); HIDDEN_LIMIT - 2];
        many.extend(hidden);
        many.push(folder.join("c.txt").to_string_lossy().into_owned());
        assert_eq!(names(recent_entries(&folder, &many, 2)), ["b.txt", "d.txt"]);
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn the_newest_hidden_paths_are_kept() {
        let mut hidden = Vec::new();
        for index in 0..HIDDEN_LIMIT + 5 {
            hidden = hiding(hidden, &format!("/d/{index}"));
        }
        hidden = hiding(hidden, "/d/304");
        assert_eq!(hidden.len(), HIDDEN_LIMIT);
        assert_eq!(hidden.first().map(String::as_str), Some("/d/5"));
        assert_eq!(hidden.last().map(String::as_str), Some("/d/304"));
    }

    #[test]
    fn dates_read_as_the_system_says_them() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100_000);
        assert_eq!(relative_date(now - Duration::from_secs(42 * 60), now), "42 minutes ago");
        assert_eq!(relative_date(now - Duration::from_secs(3_600), now), "1 hour ago");
        assert_eq!(relative_date(now - Duration::from_secs(5), now), "5 seconds ago");
    }

    #[test]
    fn rows_gather_toward_the_button() {
        assert_eq!(entrance_offset(28., 112., 1., SHOW_SPREAD), 0.);
        assert!(entrance_offset(28., 112., 0., SHOW_SPREAD) > entrance_offset(84., 112., 0., SHOW_SPREAD));
    }
}
