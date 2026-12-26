//! The file viewer: a finished download shown over the whole window in a page of the window's engine, as the AppKit
//! interface's `BrowserDownloadViewer`. A click on a video, a song, a picture or a PDF in the downloads tray, the
//! Library or the downloads list opens it here (`openarc_core::downloads::viewer` says which files the engine shows);
//! any other file opens in the app the system has for it.
//!
//! The viewer is a clear window of its own over the browser window, its child, as Peek's card is: the window dims
//! behind a card inset from its edges, with a bar over the file: Close, the previous and next file of the list it
//! came from, the file's name and age, a menu (Copy, Show in Finder, Move to Trash) and Open in the app the system
//! has for it. Escape, ⌘W, Close or a click beside the card close it; ⌘[ and ⌘] go to the previous and next file.
//! On Windows and Linux the keyboard stays with the viewer until a click goes into the page, which then keeps Escape
//! as a tab's page does.
//!
//! The page keeps no data and runs nothing of the app's: it is a private page (the engine's off-the-record profile,
//! no extensions, no userscripts or Boosts), and the viewer shows only files that carry no script. It shows the file
//! and nothing else: a link the file follows (a PDF's) opens as a tab of the window instead.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, Pixels, Role,
    SharedString, Task, Window, actions, div, point, prelude::*, px, size, svg,
};
use openarc_core::downloads::viewer::{CoreFileViewerEngine, CoreFileViewerKind};

use crate::ui::settings::{t, ts};
use crate::{
    engine::{PageEngine, PageEvent, PageId},
    platform::PageSurface,
    ui::{
        motion::{Animated, Curve},
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

actions!(openarc, [CloseFileViewer, PreviousViewerFile, NextViewerFile]);

const KEY_CONTEXT: &str = "FileViewer";
pub const BAR_HEIGHT: f32 = 44.;
const BUTTON: f32 = 28.;
/// The card's inset from the window's edges, and its corners.
pub const INSET: f32 = 12.;
const CORNER_RADIUS: f32 = 12.;
/// The window behind dims this far.
const DIM: f32 = 0.35;
/// The viewer fades in and out.
const FADE: Curve = Curve::EaseInOut(0.2);

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("escape", CloseFileViewer, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-w")), CloseFileViewer, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-[")), PreviousViewerFile, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-]")), NextViewerFile, Some(KEY_CONTEXT)),
    ]
}

/// A finished download the viewer can go to: its file, the name it shows and when it arrived.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewerFile {
    pub path: PathBuf,
    pub title: String,
    pub date: SystemTime,
}

impl ViewerFile {
    /// A file with its own name, arrived when the system says it was made.
    pub fn at(path: &Path) -> Self {
        let date = std::fs::metadata(path)
            .and_then(|metadata| metadata.created().or_else(|_| metadata.modified()))
            .unwrap_or_else(|_| SystemTime::now());
        let title = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Self { path: path.to_owned(), title, date }
    }
}

/// The viewer's engine as the core's rules name it: what the window's pages open in now.
pub fn viewer_engine(engine: &dyn PageEngine) -> CoreFileViewerEngine {
    match engine.name() {
        "chrome" => CoreFileViewerEngine::Chromium,
        // The windowless check stands for the Chrome engine.
        _ if crate::WINDOWLESS => CoreFileViewerEngine::Chromium,
        "webkit" if cfg!(target_os = "macos") => CoreFileViewerEngine::WebKit,
        "webkit" => CoreFileViewerEngine::SystemWebView,
        _ => CoreFileViewerEngine::Ladybird,
    }
}

/// How the viewer shows `path` in `engine`; `None` when it opens in the system's app.
pub fn kind(path: &Path, engine: &dyn PageEngine) -> Option<CoreFileViewerKind> {
    let name = path.file_name()?.to_string_lossy();
    openarc_core::downloads::viewer::kind(&name, viewer_engine(engine))
}

/// The files of `files` the viewer shows in `engine`, in order, and where `path` is among them.
pub fn viewable(files: &[ViewerFile], path: &Path, engine: &dyn PageEngine) -> (Vec<ViewerFile>, usize) {
    let mut shown: Vec<ViewerFile> = files.iter().filter(|file| kind(&file.path, engine).is_some()).cloned().collect();
    let index = match shown.iter().position(|file| file.path == path) {
        Some(index) => index,
        None => {
            shown.push(ViewerFile::at(path));
            shown.len() - 1
        }
    };
    (shown, index)
}

/// A `file://` address for a path, as a tab opens it.
pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let encoded: String = text
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' | b':' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    if encoded.starts_with('/') { format!("file://{encoded}") } else { format!("file:///{encoded}") }
}

/// What the viewer asks of its window.
#[derive(Clone, Debug, PartialEq)]
pub enum FileViewerEvent {
    /// The viewer is gone.
    Closed,
    /// A link the file followed, to open as a tab.
    OpenLink(String),
}

pub struct FileViewer {
    engine: Rc<dyn PageEngine>,
    window: gpui::AnyWindowHandle,
    page: Option<(PageId, PageSurface)>,
    files: Vec<ViewerFile>,
    index: usize,
    /// The address the page shows the file at.
    url: String,
    /// The browser window's size, which the viewer covers.
    area: gpui::Size<Pixels>,
    /// 0 gone, 1 shown.
    fade: Animated,
    closing: bool,
    /// The name of the app the system opens the shown file in, `None` without one.
    application: Option<String>,
    focus_handle: FocusHandle,
    _events: Task<()>,
    _closed: Option<Task<()>>,
}

impl EventEmitter<FileViewerEvent> for FileViewer {}

impl FileViewer {
    pub fn new(
        engine: Rc<dyn PageEngine>,
        files: Vec<ViewerFile>,
        index: usize,
        area: gpui::Size<Pixels>,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.close_page();
            crate::ui::window::windows::remove_page_owner(id, cx);
        })
        .detach();
        let events = crate::ui::window::windows::listen(
            events,
            engine.clone(),
            window,
            cx,
            |_, _| false, // A local file preview has no permission or JavaScript UI.
            Self::page_event,
        );
        let index = index.min(files.len().saturating_sub(1));
        let url = files.get(index).map(|file| file_url(&file.path)).unwrap_or_default();
        let application =
            files.get(index).and_then(|file| openarc_native::default_app_name(&file.path.to_string_lossy()));
        let mut this = Self {
            engine,
            window: window.window_handle(),
            page: None,
            files,
            index,
            url,
            area,
            fade: Animated::new(0.),
            closing: false,
            application,
            focus_handle: cx.focus_handle(),
            _events: events,
            _closed: None,
        };
        this.create_page(window, cx);
        if crate::ui::motion::reduce_motion() {
            this.fade.jump(1.);
        } else {
            this.fade.set(1., FADE);
        }
        this
    }

    fn create_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let surface = match PageSurface::new(window, cx, |view| {
            view.reserve_action::<CloseFileViewer>();
            view.reserve_action::<PreviousViewerFile>();
            view.reserve_action::<NextViewerFile>();
        }) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface for the file viewer: {error:#}");
                return;
            }
        };
        surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
        let card = self.card();
        let size = (f32::from(card.size.width) as i32, (f32::from(card.size.height) - BAR_HEIGHT) as i32);
        // SAFETY: the surface's handle is live while the surface is.
        let page = unsafe {
            if self.engine.has_private_pages() {
                self.engine.create_private_page(surface.parent(), &self.url, false)
            } else {
                self.engine.create_page_in_profile(surface.parent(), size, &self.url, false, None)
            }
        };
        if let Some(page) = page {
            // Its documents run no userscripts.
            crate::userscripts::note_private_page(page);
            surface.set_page(page, self.engine.clone());
            self.page = Some((page, surface));
        }
    }

    /// The card over the window, inset from its edges, in the viewer window's coordinates.
    fn card(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(INSET), px(INSET)),
            size((self.area.width - px(2. * INSET)).max(px(0.)), (self.area.height - px(2. * INSET)).max(px(0.))),
        )
    }

    /// The browser window took a new size: the viewer covers it again.
    pub fn set_area(&mut self, area: gpui::Size<Pixels>, cx: &mut Context<Self>) {
        if self.area != area {
            self.area = area;
            cx.notify();
        }
    }

    /// Whether an engine event about `page` is this viewer's.
    pub fn owns_page(&self, page: PageId) -> bool {
        self.page.as_ref().is_some_and(|(own, _)| *own == page)
    }

    /// The file shown now.
    pub fn shown(&self) -> Option<&ViewerFile> {
        self.files.get(self.index)
    }

    /// The address the page shows the file at.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The files the arrows go through, and where the shown one is among them.
    pub fn position(&self) -> (usize, usize) {
        (self.index, self.files.len())
    }

    pub fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus =
            self.page.as_ref().map_or_else(|| self.focus_handle.clone(), |(_, surface)| surface.focus_handle(cx));
        window.focus(&focus, cx);
    }

    /// Shows the file `offset` places along the list, the page loading it in place.
    pub fn step(&mut self, offset: isize, cx: &mut Context<Self>) {
        let Some(index) = self.index.checked_add_signed(offset).filter(|index| *index < self.files.len()) else {
            return;
        };
        if self.closing || index == self.index {
            return;
        }
        self.index = index;
        self.url = file_url(&self.files[index].path);
        self.application = openarc_native::default_app_name(&self.files[index].path.to_string_lossy());
        if let Some((page, _)) = &self.page {
            self.engine.load(*page, &self.url);
        }
        cx.notify();
    }

    fn page_event(&mut self, event: PageEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::Created(page) => {
                if let Some((own, surface)) = &self.page
                    && *own == page
                {
                    surface.page_created();
                }
            }
            PageEvent::Closed(page) => {
                if self.owns_page(page) {
                    self.page = None;
                }
            }
            // The page shows the file and nothing else: a link it follows opens as a tab, and the file comes back.
            PageEvent::AddressChanged(page, url) if self.owns_page(page) => {
                if url != self.url && url != "about:blank" && !url.starts_with("file:") && !self.closing {
                    cx.emit(FileViewerEvent::OpenLink(url));
                    self.engine.load(page, &self.url);
                }
            }
            PageEvent::RenderProcessGone { page, .. } if self.owns_page(page) => self.close(cx),
            _ => {}
        }
        cx.notify();
    }

    /// Fades out, then reports it gone; the page closes with it. Reduce Motion closes at once.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        if crate::ui::motion::reduce_motion() {
            self.finish(cx);
            return;
        }
        self.fade.set(0., FADE);
        cx.notify();
        let duration = std::time::Duration::from_secs_f64(FADE.duration());
        self._closed = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| this.finish(cx)).ok();
        }));
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.close_page();
        cx.emit(FileViewerEvent::Closed);
        // A replacement viewer may have taken over the browser's subscription during our fade.
        let popup = self.window;
        cx.defer(move |cx| {
            popup.update(cx, |_, window, _| window.remove_window()).ok();
        });
    }

    /// The viewer's page closes with it.
    pub fn close_page(&mut self) {
        if let Some((page, surface)) = self.page.take() {
            surface.release();
            self.engine.close(page);
        }
    }

    /// Open in the app the system has for the file, which the viewer leaves to.
    fn open_in_application(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.shown().map(|file| file.path.clone()) else { return };
        crate::ui::downloads::open_with_system(&file, cx);
        self.close(cx);
    }

    /// The file's menu under its button: Copy, Show in Finder, Move to Trash.
    fn show_menu(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let Some(file) = self.shown().map(|file| file.path.clone()) else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let picture = kind(&file, self.engine.as_ref()) == Some(CoreFileViewerKind::Image);
        let items = vec![
            MenuItem::new(
                if picture { ts("browser.downloads.copy_image") } else { ts("browser.downloads.copy_file") },
                crate::platform::can_copy_file(picture),
            ),
            MenuItem::new(ts("browser.downloads.reveal"), true),
            MenuItem::separator(),
            MenuItem::new(crate::ui::window::trash_title(), true),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            this.update(cx, |this, cx| match chosen {
                0 => {
                    crate::platform::copy_file(&file, picture, cx);
                }
                1 => cx.reveal_path(&file),
                3 => {
                    if openarc_native::move_to_trash(&file.to_string_lossy()) {
                        this.remove_shown(cx);
                    }
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    /// The shown file went to the Trash: the next one shows, or the viewer closes after the last.
    fn remove_shown(&mut self, cx: &mut Context<Self>) {
        if self.index >= self.files.len() {
            return;
        }
        self.files.remove(self.index);
        if self.files.is_empty() {
            self.close(cx);
            return;
        }
        self.index = self.index.min(self.files.len() - 1);
        self.url = file_url(&self.files[self.index].path);
        self.application = openarc_native::default_app_name(&self.files[self.index].path.to_string_lossy());
        if let Some((page, _)) = &self.page {
            self.engine.load(*page, &self.url);
        }
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        &self,
        id: &'static str,
        symbol_name: &str,
        label: &'static str,
        x: f32,
        enabled: bool,
        theme: &Theme,
        on_press: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = symbol(symbol_name, 14., Weight::Semibold);
        let hover = theme.current_url_button_hover;
        let ink = if enabled { theme.sidebar_chrome_foreground } else { theme.sidebar_chrome_disabled_foreground };
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(label)
            .when(!enabled, |button| button.aria_disabled(true))
            .absolute()
            .left(px(x))
            .top(px((BAR_HEIGHT - BUTTON) / 2.))
            .size(px(BUTTON))
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |button| {
                button
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| on_press(this, cx)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(ink))
            .into_any_element()
    }
}

impl Focusable for FileViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for FileViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let fade = self.fade.value().clamp(0., 1.);
        if self.fade.is_running() {
            window.request_animation_frame();
        }
        if let Some((_, surface)) = &self.page {
            surface.set_alpha(fade);
        }
        let card = self.card();
        let width = f32::from(card.size.width);
        // The window's own background, as Peek's bar shows it.
        let background = if theme.dark { gpui::rgba(0x1b1b1bff) } else { gpui::rgba(0xececebff) };
        let (title, age) = self
            .shown()
            .map(|file| (file.title.clone(), crate::ui::window::relative_date(file.date, SystemTime::now())))
            .unwrap_or_default();
        let close = self.bar_button(
            "browser.file-viewer.close",
            "xmark",
            ts("browser.command_bar.close"),
            8.,
            true,
            &theme,
            |this, cx| this.close(cx),
            cx,
        );
        let previous = self.bar_button(
            "browser.file-viewer.previous",
            "chevron.left",
            ts("browser.file_viewer.previous"),
            8. + BUTTON + 8.,
            self.index > 0,
            &theme,
            |this, cx| this.step(-1, cx),
            cx,
        );
        let next = self.bar_button(
            "browser.file-viewer.next",
            "chevron.right",
            ts("browser.file_viewer.next"),
            8. + BUTTON * 2. + 10.,
            self.index + 1 < self.files.len(),
            &theme,
            |this, cx| this.step(1, cx),
            cx,
        );
        let open_title = match &self.application {
            Some(application) => {
                crate::ui::settings::strings::tf("browser.downloads.open_in_app", &[application.as_str()])
            }
            None => t("browser.downloads.open"),
        };
        let arrow = symbol("arrow.up.right", 11., Weight::Semibold);
        let hover = theme.current_url_button_hover;
        let open = div()
            .id("browser.file-viewer.open-in")
            .role(Role::Button)
            .accessibility_id("browser.file-viewer.open-in")
            .aria_label(SharedString::from(open_title.clone()))
            .flex_none()
            .h(px(BUTTON))
            .px(px(10.))
            .rounded(px(9.))
            .flex()
            .items_center()
            .gap(px(5.))
            .bg(theme.row_hover)
            .hover(move |style| style.bg(hover))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.primary_text)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| this.open_in_application(cx)))
            .child(SharedString::from(open_title))
            .child(svg().path(arrow.path).w(arrow.size.width).h(arrow.size.height).text_color(theme.primary_text));
        let ellipsis = symbol("ellipsis", 14., Weight::Semibold);
        let menu = div()
            .id("browser.file-viewer.menu")
            .role(Role::Button)
            .accessibility_id("browser.file-viewer.menu")
            .aria_label(crate::ui::settings::strings::t("browser.library.more_actions"))
            .flex_none()
            .size(px(BUTTON))
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .hover(move |style| style.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.show_menu(event.position(), window, cx);
            }))
            .child(
                svg()
                    .path(ellipsis.path)
                    .w(ellipsis.size.width)
                    .h(ellipsis.size.height)
                    .text_color(theme.sidebar_chrome_foreground),
            );
        let label_x = 8. + BUTTON * 3. + 10. + 10.;
        let page: AnyElement = match &self.page {
            Some((_, surface)) => {
                div().size_full().bg(theme.content_background).child(surface.element()).into_any_element()
            }
            None => div().size_full().bg(theme.content_background).into_any_element(),
        };
        div()
            .id("browser.file-viewer")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .bg(gpui::hsla(0., 0., 0., DIM * fade))
            .on_action(cx.listener(|this, _: &CloseFileViewer, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &PreviousViewerFile, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &NextViewerFile, _, cx| this.step(1, cx)))
            // A click beside the card closes the viewer.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close(cx)))
            .child(
                div()
                    .id("browser.file-viewer.card")
                    .absolute()
                    .left(card.origin.x)
                    .top(card.origin.y)
                    .w(card.size.width)
                    .h(card.size.height)
                    .rounded(px(CORNER_RADIUS))
                    .overflow_hidden()
                    .bg(background)
                    .opacity(fade)
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.3 * fade),
                        offset: point(px(0.), px(8.)),
                        blur_radius: px(24.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(close)
                    .child(previous)
                    .child(next)
                    .child(
                        div()
                            .absolute()
                            .left(px(label_x))
                            .right(px(8.))
                            .top(px(0.))
                            .h(px(BAR_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("browser.file-viewer.title")
                                    .role(Role::Label)
                                    .accessibility_id("browser.file-viewer.title")
                                    .aria_label(SharedString::from(title.clone()))
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(SharedString::from(title)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(theme.secondary_text)
                                    .whitespace_nowrap()
                                    .child(SharedString::from(age)),
                            )
                            .child(div().flex_1())
                            .child(menu)
                            .child(open),
                    )
                    .child(
                        div()
                            .id("browser.file-viewer.page")
                            .absolute()
                            .left(px(0.))
                            .top(px(BAR_HEIGHT))
                            .w(px(width))
                            .h(card.size.height - px(BAR_HEIGHT))
                            .child(page),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_becomes_a_file_address() {
        assert_eq!(file_url(Path::new("/Users/a/Downloads/clip one.mp4")), "file:///Users/a/Downloads/clip%20one.mp4");
        assert_eq!(file_url(Path::new("C:\\Users\\a\\clip.mp4")), "file:///C:/Users/a/clip.mp4");
    }
}
