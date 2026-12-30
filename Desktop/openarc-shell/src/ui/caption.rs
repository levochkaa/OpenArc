//! The window's own Minimize, Maximize and Close on Windows, and on Linux where the system draws no title bar
//! (GNOME on Wayland). Each fills the strip's whole height, flush with the window's corner and with what is under it,
//! as Windows draws them. Windows takes the presses itself (`WindowControlArea`), so its own behavior stays: the snap
//! layouts over Maximize, a press let go of outside cancelled, the window's menu on a right click beside them.

use gpui::{
    App, Decorations, Div, InteractiveElement as _, ParentElement as _, Pixels, Rgba, Role, SharedString, Stateful,
    Styled as _, Window, WindowControlArea, div, prelude::*, px, svg,
};

use super::{
    settings::t,
    symbols::{Weight, symbol},
    theme::Theme,
};

/// The strip along the window's top the buttons are in.
pub(crate) const HEIGHT: Pixels = px(40.);
pub(crate) const BUTTON_WIDTH: Pixels = px(46.);

/// Whether the windows draw their own title strip and buttons.
pub(crate) fn drawn(window: &Window) -> bool {
    if cfg!(target_os = "windows") {
        return true;
    }
    // A check in memory has no system to draw them.
    cfg!(target_os = "linux")
        && (crate::WINDOWLESS || matches!(window.window_decorations(), Decorations::Client { .. }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

impl CaptionButton {
    pub(crate) const ALL: [Self; 3] = [Self::Minimize, Self::Maximize, Self::Close];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Minimize => "browser.window.minimize",
            Self::Maximize => "browser.window.maximize",
            Self::Close => "browser.window.close",
        }
    }

    pub(crate) fn title(self, maximized: bool) -> String {
        t(match self {
            Self::Minimize => "browser.window.minimize",
            Self::Maximize if maximized => "browser.window.restore",
            Self::Maximize => "browser.window.maximize",
            Self::Close => "browser.window.close",
        })
    }

    fn area(self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Maximize => WindowControlArea::Max,
            Self::Close => WindowControlArea::Close,
        }
    }

    /// The picture's lines on a 10-unit square, as Windows draws its own: a dash, a square (two of them to restore),
    /// a cross.
    fn symbol(self, maximized: bool) -> &'static str {
        match self {
            Self::Minimize => "drawn.caption-minimize",
            Self::Maximize if maximized => "drawn.caption-restore",
            Self::Maximize => "drawn.caption-maximize",
            Self::Close => "drawn.caption-close",
        }
    }

    fn press(self, close: fn(&mut Window, &mut App), window: &mut Window, cx: &mut App) {
        match self {
            Self::Minimize => window.minimize_window(),
            Self::Maximize => window.zoom_window(),
            Self::Close => close(window, cx),
        }
    }
}

/// The colors a caption button takes.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub glyph: Rgba,
    /// While another window is in front.
    pub inactive: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
}

impl Ink {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            glyph: theme.primary_text,
            inactive: theme.secondary_text,
            hover: theme.row_hover,
            pressed: theme.current_url_row_hover,
        }
    }
}

const CLOSE_HOVER: u32 = 0xc42b1c;
const CLOSE_PRESSED: u32 = 0xb52a1d;

/// `close` closes the window where the system does not press the button itself.
pub(crate) fn button(
    kind: CaptionButton,
    height: Pixels,
    ink: Ink,
    close: fn(&mut Window, &mut App),
    window: &Window,
) -> Stateful<Div> {
    let maximized = window.is_maximized();
    let glyph = symbol(kind.symbol(maximized), 10., Weight::Regular);
    let color = if window.is_window_active() { ink.glyph } else { ink.inactive };
    let (hover, pressed) = match kind {
        CaptionButton::Close => (gpui::rgb(CLOSE_HOVER), gpui::rgb(CLOSE_PRESSED)),
        _ => (ink.hover, ink.pressed),
    };
    let id = SharedString::from(kind.id());
    let group = id.clone();
    div()
        .id(id.clone())
        .group(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(kind.title(maximized))
        .occlude()
        .flex_none()
        .w(BUTTON_WIDTH)
        .h(height)
        .flex()
        .items_center()
        .justify_center()
        .hover(move |button| button.bg(hover))
        .active(move |button| button.bg(pressed))
        .child(
            svg()
                .path(glyph.path)
                .w(glyph.size.width)
                .h(glyph.size.height)
                .flex_none()
                .text_color(color)
                // White on the red, in every theme.
                .when(kind == CaptionButton::Close, |glyph| {
                    glyph.group_hover(group, |glyph| glyph.text_color(gpui::white()))
                }),
        )
        // The press must not take the focus from the page or a field.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
        .map(|button| {
            if cfg!(target_os = "windows") {
                button
                    .window_control_area(kind.area())
                    .on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| kind.press(close, window, cx))
                    // The system presses it for a person; a click sent inside the app never reaches the system.
                    .on_click(move |_, window, cx| {
                        if crate::agent::ui_clicks() {
                            kind.press(close, window, cx)
                        }
                    })
            } else {
                button.on_click(move |_, window, cx| kind.press(close, window, cx))
            }
        })
}
