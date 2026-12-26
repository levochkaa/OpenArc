//! About OpenArc: the AppKit interface's About window (`BrowserAboutView`), 440 × 420 pt under a transparent title
//! bar: the app's icon, name and versions, the copyright, and the credits with links to the Chromium project, its
//! open source software and OpenArc's own.

use std::sync::Arc;

use gpui::{
    App, AppContext as _, Bounds, Context, FontWeight, Global, HighlightStyle, InteractiveElement, InteractiveText,
    IntoElement, ParentElement, Render, Role, StatefulInteractiveElement as _, Styled, StyledText, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, actions, div, point, px, size,
};

use super::settings::{controls::Colors, t, tf};
use crate::ui::{
    theme,
    window::{CloseTab, CloseWindow},
};

actions!(openarc, [OpenAbout]);

/// `BrowserAboutLayout`.
const WIDTH: f32 = 440.;
const HEIGHT: f32 = 420.;
/// The Mac's transparent title bar above the content. Windows and Linux keep the system's title bar, with its close
/// button, outside the content.
const TITLE_BAR: f32 = if cfg!(target_os = "macos") { 32. } else { 0. };
const CHROMIUM_PROJECT_URL: &str = "https://www.chromium.org/chromium-projects/";
const CHROMIUM_CREDITS_URL: &str = "openarc://credits/";

#[derive(Default)]
struct OpenWindow(Option<WindowHandle<About>>);

impl Global for OpenWindow {}

pub fn install(cx: &mut App) {
    cx.on_action(|_: &OpenAbout, cx| cx.defer(open));
}

/// What the window shows (`BrowserAboutInfo.current`).
struct Info {
    name: String,
    version: String,
    engine_version: String,
    copyright: String,
    icon: Option<Arc<gpui::Image>>,
}

impl Info {
    fn current() -> Self {
        use openarc_native::settings::info_string;
        let unknown = t("browser.about.unknown_version");
        let name = info_string("CFBundleDisplayName")
            .or_else(|| info_string("CFBundleName"))
            .unwrap_or_else(|| t("browser.app.name"));
        // Windows and Linux have no Info.plist: their numbers are compiled in from project.yml (openarc-update).
        #[cfg(target_os = "macos")]
        let (marketing, build) = (
            info_string("CFBundleShortVersionString").unwrap_or_else(|| unknown.clone()),
            info_string("CFBundleVersion").unwrap_or_else(|| unknown.clone()),
        );
        #[cfg(not(target_os = "macos"))]
        let (marketing, build) = (openarc_update::VERSION.to_owned(), openarc_update::BUILD.to_string());
        let chromium = openarc_native::settings::framework_version("OpenArc Framework")
            .or_else(|| packaged_file("chromium-version").and_then(|path| std::fs::read_to_string(path).ok()))
            .map(|version| version.trim().to_owned())
            .unwrap_or(unknown);
        Self {
            name,
            version: tf("browser.about.application_version", &[&marketing, &build]),
            engine_version: tf("browser.about.chromium_version", &[&chromium]),
            copyright: info_string("NSHumanReadableCopyright").unwrap_or_else(|| t("browser.about.copyright")),
            icon: crate::ui::assets::application_icon_png(92., 2.)
                .or_else(|| packaged_file(PACKAGED_ICON).and_then(|path| std::fs::read(path).ok()))
                .map(|png| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png))),
        }
    }
}

/// Opens the About window, or brings it forward.
pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let info = Info::current();
    let window_size = size(px(WIDTH), px(HEIGHT + TITLE_BAR));
    // `NSWindow.center`: centered across, a quarter of the free height above it, on whole points.
    let display = crate::ui::front_display(cx);
    let visible = display
        .as_ref()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.))));
    let origin = crate::ui::window::windows::centered_in(visible, window_size).origin;
    let title = tf("browser.about.window_title", &[&info.name]);
    let options = WindowOptions {
        display_id: display.map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, window_size))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    match cx.open_window_sync(options, |window, cx| {
        window.on_window_should_close(cx, |_, cx| {
            cx.set_global(OpenWindow(None));
            true
        });
        cx.new(|cx| About::new(info, window, cx))
    }) {
        Ok(handle) => cx.set_global(OpenWindow(Some(handle))),
        Err(error) => log::error!("cannot open About: {error:#}"),
    }
}

struct About {
    info: Info,
    _subscriptions: Vec<gpui::Subscription>,
}

impl About {
    fn new(info: Info, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        Self { info, _subscriptions: subscriptions }
    }
}

/// The credits line (`BrowserAboutView.creditsText`) and where its links go.
fn credits() -> (String, Vec<(std::ops::Range<usize>, String)>) {
    let mut text = String::new();
    let mut links = Vec::new();
    let mut append = |part: String, link: Option<String>| {
        let start = text.len();
        text.push_str(&part);
        if let Some(link) = link {
            links.push((start..text.len(), link));
        }
    };
    append(t("browser.about.made_possible.prefix"), None);
    append(t("browser.about.chromium_project_link"), Some(CHROMIUM_PROJECT_URL.to_owned()));
    append(t("browser.about.made_possible.chromium_project_suffix"), None);
    append(t("browser.about.open_source_software_link"), Some(CHROMIUM_CREDITS_URL.to_owned()));
    append(t("browser.about.made_possible.other_prefix"), None);
    append(t("browser.about.open_source_software_link"), Some(openarc_credits_url()));
    append(t("browser.about.made_possible.suffix"), None);
    (text, links)
}

/// Windows and Linux: the app's icon as a PNG, which the release puts beside the program.
pub(crate) const PACKAGED_ICON: &str = "share/icons/hicolor/256x256/apps/openarc.png";

/// Windows and Linux: a file the release put beside the program (`script/release_linux.sh`), which is one folder up
/// from the Chrome engine's process in `chrome-engine`.
pub(crate) fn packaged_file(name: &str) -> Option<std::path::PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?;
    let folder = if folder.file_name().is_some_and(|name| name == "chrome-engine") { folder.parent()? } else { folder };
    Some(folder.join(name)).filter(|path| path.is_file())
}

/// OpenArc's own credits page in the app's resources (macOS), or beside the program (Windows and Linux).
fn openarc_credits_url() -> String {
    let program = std::env::current_exe().ok();
    let resources = program
        .as_deref()
        .and_then(|program| {
            program
                .ancestors()
                .find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
                .map(|contents| contents.join("Resources"))
        })
        .or_else(|| program.as_deref().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf))
        .unwrap_or_default();
    format!("file://{}", resources.join("Credits.html").display())
}

impl Render for About {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let label = |text: String, size: f32, weight: FontWeight, color: gpui::Rgba| {
            div()
                .text_size(px(size))
                .line_height(px(super::settings::controls::line_height(size)))
                .font_weight(weight)
                .text_color(color)
                .text_center()
                .child(text)
        };
        let (text, links) = credits();
        let link_color = if colors.dark { gpui::rgb(0x419cff) } else { gpui::rgb(0x0068da) };
        let highlights: Vec<_> = links
            .iter()
            .map(|(range, _)| {
                (
                    range.clone(),
                    HighlightStyle {
                        color: Some(link_color.into()),
                        underline: Some(gpui::UnderlineStyle {
                            thickness: px(1.),
                            color: Some(link_color.into()),
                            wavy: false,
                        }),
                        ..HighlightStyle::default()
                    },
                )
            })
            .collect();
        let targets: Vec<String> = links.iter().map(|(_, url)| url.clone()).collect();
        let credits = InteractiveText::new("browser.about.credits", StyledText::new(text).with_highlights(highlights))
            .on_click(links.into_iter().map(|(range, _)| range).collect(), move |index, _, cx| {
                if let Some(url) = targets.get(index) {
                    crate::ui::window::windows::open_url_as_tab(url, cx);
                }
            });
        div()
            .id("browser.about")
            .on_action(|_: &CloseTab, window, cx| crate::platform::perform_close(window, cx))
            .on_action(|_: &CloseWindow, window, cx| crate::platform::perform_close(window, cx))
            .role(Role::Group)
            .accessibility_id("browser.about")
            .size_full()
            .bg(colors.window)
            .font_family(theme::ui_font_family())
            .pt(px(TITLE_BAR))
            .relative()
            // The title bar keeps its own color over the transparent bar, as the content view stops under it.
            .child(div().absolute().top_0().left_0().w_full().h(px(TITLE_BAR)).bg(colors.toolbar))
            // Where AppKit's column comes to rest: centered as if 22 pt shorter below.
            .pb(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(360.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(match &self.info.icon {
                        Some(icon) => gpui::img(icon.clone()).size(px(92.)).into_any_element(),
                        None => div().size(px(92.)).into_any_element(),
                    })
                    .child(
                        div()
                            .mt(px(16.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.))
                            .child(label(self.info.name.clone(), 24., FontWeight::SEMIBOLD, colors.label))
                            .child(label(self.info.version.clone(), 12., FontWeight::NORMAL, colors.secondary))
                            .child(label(self.info.engine_version.clone(), 12., FontWeight::NORMAL, colors.secondary)),
                    )
                    .child(div().mt(px(17.5)).child(label(
                        self.info.copyright.clone(),
                        10.,
                        FontWeight::NORMAL,
                        colors.secondary,
                    )))
                    // AppKit centers the column without the credits' height: they hang below the copyright. Its
                    // paragraph spaces lines 3 pt apart below each line, where GPUI centers each line in its 15 pt:
                    // the lines start 1.1 pt higher.
                    .child(
                        div().relative().w(px(360.)).h(px(0.)).child(
                            div()
                                .absolute()
                                .top(px(22. - 1.1))
                                .w(px(360.))
                                .text_size(px(10.))
                                .line_height(px(15.))
                                .text_color(colors.secondary)
                                .text_center()
                                .child(credits),
                        ),
                    ),
            )
    }
}
