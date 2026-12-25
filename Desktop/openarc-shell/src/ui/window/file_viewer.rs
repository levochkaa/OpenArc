//! A finished download opened from the downloads tray, the Library or the downloads list: a video, a song, a picture
//! or a PDF in the file viewer over the window (`ui/file_viewer.rs`), any other file in the app the system has for it,
//! as the AppKit interface's `BrowserDownloadOpening` decides. Space on a finished download's row previews it in Quick
//! Look on the Mac while the pointer rests on the row.

use std::path::Path;

use gpui::{Context, Subscription, Window, WindowHandle, prelude::*};

use super::{BrowserWindow, windows};
use crate::ui::file_viewer::{self, FileViewer, FileViewerEvent, ViewerFile};

/// The window's file viewer, while one shows.
#[derive(Default)]
pub(super) struct FileViewerState {
    panel: Option<WindowHandle<FileViewer>>,
    /// Replaced viewers still fading out must also close if the browser window closes first.
    closing_panels: Vec<WindowHandle<FileViewer>>,
    panel_id: Option<gpui::EntityId>,
    /// The browser window's size the viewer covers.
    area: Option<gpui::Size<gpui::Pixels>>,
    /// The row whose file Space previews now, by its path.
    space_row: Option<String>,
    _events: Option<Subscription>,
}

impl BrowserWindow {
    /// A click on a finished download: the viewer shows it among the files of `among` it shows, or the system's app
    /// opens it.
    pub(super) fn open_download(
        &mut self,
        path: &Path,
        among: &[ViewerFile],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !path.exists() {
            return;
        }
        if file_viewer::kind(path, self.engine.as_ref()).is_none() {
            crate::ui::downloads::open_with_system(path, cx);
            return;
        }
        let (files, index) = file_viewer::viewable(among, path, self.engine.as_ref());
        if let Some(panel) = self.file_viewer.panel.take() {
            // Another download clicked while the viewer shows goes there.
            self.file_viewer.closing_panels.retain(|handle| handle.read(cx).is_ok());
            self.file_viewer.closing_panels.push(panel);
            panel.update(cx, |panel, _, cx| panel.close(cx)).ok();
        }
        self.present_file_viewer(files, index, window, cx);
    }

    fn present_file_viewer(
        &mut self,
        files: Vec<ViewerFile>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let area = window.viewport_size();
        let bounds = gpui::Bounds::new(window.bounds().origin, area);
        let options = gpui::WindowOptions {
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: crate::ui::panel_kind(window, gpui::Point::default()),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let engine = self.engine.clone();
        let (sender, receiver) = async_channel::unbounded();
        let parent = crate::platform::native_view(window);
        let opened = cx.open_window_sync(options, move |popup, cx| {
            cx.new(|cx| FileViewer::new(engine, files, index, area, receiver, popup, cx))
        });
        let Ok(handle) = opened else { return };
        crate::ui::transient::overlay(window, handle, cx);
        let Ok(panel) = handle.update(cx, |panel, popup, cx| {
            // A clear borderless window without the system's shadow: the card draws its own.
            crate::platform::clear_popup_frame(popup);
            #[cfg(target_os = "macos")]
            if let Some(view) = crate::platform::native_view(popup) {
                // SAFETY: the viewer's own live window, on the main thread.
                unsafe { openarc_native::pip::clear_window(view) };
                // The viewer takes the keyboard, without bringing the app forward.
                // SAFETY: as above.
                unsafe { openarc_native::pip::make_key_window(view) };
            }
            if let Some(parent) = parent {
                crate::platform::attach_child_window(parent, popup);
            }
            // The Mac's page gives the viewer's keys (Escape, ⌘W, ⌘[ and ⌘]) back to it; elsewhere the engine's page
            // would keep Escape, so the viewer keeps the keyboard until a click goes into the page.
            if cfg!(target_os = "macos") {
                panel.focus_page(popup, cx);
            } else {
                let focus = gpui::Focusable::focus_handle(panel, cx);
                popup.focus(&focus, cx);
                crate::platform::take_keyboard(crate::platform::native_window(popup) as usize);
            }
            let entity = cx.entity();
            popup.on_window_should_close(cx, move |_, cx| {
                entity.update(cx, |viewer, _| viewer.close_page());
                true
            });
            cx.entity()
        }) else {
            return;
        };
        let weak = panel.downgrade();
        windows::add_page_owner(
            panel.entity_id(),
            move |page, cx| weak.upgrade().is_some_and(|panel| panel.read(cx).owns_page(page)),
            sender,
            cx,
        );
        let id = panel.entity_id();
        self.file_viewer._events =
            Some(cx.subscribe_in(&panel, window, move |this, _, event: &FileViewerEvent, window, cx| match event {
                FileViewerEvent::Closed => this.remove_file_viewer(id, cx),
                FileViewerEvent::OpenLink(url) => {
                    this.session.open_tab(url);
                    this.show_current_tab(window, cx);
                    this.schedule_save(cx);
                }
            }));
        self.file_viewer.panel = Some(handle);
        self.file_viewer.panel_id = Some(id);
        self.file_viewer.area = Some(area);
        cx.notify();
    }

    fn remove_file_viewer(&mut self, id: gpui::EntityId, cx: &mut Context<Self>) {
        if self.file_viewer.panel_id != Some(id) {
            return;
        }
        self.file_viewer._events = None;
        self.file_viewer.panel_id = None;
        self.file_viewer.area = None;
        self.file_viewer.panel = None;
        cx.notify();
    }

    /// A separate GPUI window must go with its parent, even during its closing fade.
    pub(super) fn dispose_file_viewer(&mut self, cx: &mut gpui::App) {
        self.file_viewer._events = None;
        let mut panels = std::mem::take(&mut self.file_viewer.closing_panels);
        if let Some(panel) = self.file_viewer.panel.take() {
            panels.push(panel);
        }
        for panel in panels {
            cx.defer(move |cx| {
                panel
                    .update(cx, |viewer, window, _| {
                        viewer.close_page();
                        window.remove_window();
                    })
                    .ok();
            });
        }
    }

    /// Each frame: Space stops previewing once no downloads show, and the viewer covers the window at its new size.
    pub(super) fn track_file_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_viewer.space_row.is_some()
            && !self.library_tray_shown()
            && self.library.section != Some(super::library::LibrarySection::Downloads)
        {
            openarc_native::set_space_preview(&[], 0);
            self.file_viewer.space_row = None;
        }
        let Some(panel) = self.file_viewer.panel else { return };
        let area = window.viewport_size();
        if self.file_viewer.area == Some(area) {
            return;
        }
        self.file_viewer.area = Some(area);
        let bounds = gpui::Bounds::new(window.bounds().origin, area);
        cx.defer(move |cx| {
            panel
                .update(cx, |panel, popup, cx| {
                    crate::platform::place_window(popup, bounds);
                    panel.set_area(area, cx);
                })
                .ok();
        });
    }

    /// The pointer came onto a finished download's row (`hovered`) or left it: while it rests there, Space previews
    /// `path` among `among` in Quick Look (macOS).
    pub(super) fn hover_download(&mut self, path: &Path, among: &[ViewerFile], hovered: bool) {
        // Only the Mac has a previewer for Space; elsewhere Space stays the page's.
        if !cfg!(target_os = "macos") {
            return;
        }
        let key = path.to_string_lossy().into_owned();
        if hovered {
            let files: Vec<String> = among.iter().map(|file| file.path.to_string_lossy().into_owned()).collect();
            let (files, selected) = match files.iter().position(|file| *file == key) {
                Some(selected) => (files, selected),
                None => (vec![key.clone()], 0),
            };
            openarc_native::set_space_preview(&files, selected);
            self.file_viewer.space_row = Some(key);
        } else if self.file_viewer.space_row.as_deref() == Some(key.as_str()) {
            openarc_native::set_space_preview(&[], 0);
            self.file_viewer.space_row = None;
        }
    }

    /// What the viewer shows, for the checks: `none`, or `shown <name> <index>/<count> <address>`.
    pub(super) fn file_viewer_state(&self, cx: &gpui::App) -> String {
        let Some(panel) = self.file_viewer.panel else { return "none".to_owned() };
        panel
            .read(cx)
            .map(|panel| {
                let (index, count) = panel.position();
                let name = panel.shown().map(|file| file.title.clone()).unwrap_or_default();
                format!("shown {name} {}/{count} {}", index + 1, panel.url())
            })
            .unwrap_or_else(|_| "none".to_owned())
    }

    /// The viewer's previous or next file, as its arrows go, for the checks.
    pub(super) fn step_file_viewer(&mut self, offset: isize, cx: &mut Context<Self>) {
        if let Some(panel) = self.file_viewer.panel {
            panel.update(cx, |panel, _, cx| panel.step(offset, cx)).ok();
        }
    }

    /// Closes the viewer, for the checks.
    pub(super) fn close_file_viewer(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = self.file_viewer.panel {
            panel.update(cx, |panel, _, cx| panel.close(cx)).ok();
        }
    }

    /// The Space preview a hovered row armed, for the checks: the file Space shows now, `none` without one.
    pub(super) fn space_preview_state(&self) -> String {
        self.file_viewer.space_row.clone().unwrap_or_else(|| "none".to_owned())
    }
}
