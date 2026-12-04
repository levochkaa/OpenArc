//! Colors and sizes of the shell's chrome, the same values the Mac app's AppKit chrome uses.

use gpui::{Hsla, Pixels, Rgba, Window, WindowAppearance, px, rgba};

pub const SIDEBAR_WIDTH: Pixels = px(240.);
pub const OUTER_PADDING: Pixels = px(8.);
pub const ROW_HEIGHT: Pixels = px(36.);
pub const ROW_RADIUS: Pixels = px(12.);
pub const ROW_PADDING: Pixels = px(10.);
pub const ROW_FONT_SIZE: Pixels = px(14.);
pub const SPACE_FONT_SIZE: Pixels = px(13.);
pub const FAVICON_SIZE: Pixels = px(16.);
pub const FOLDER_INDENT: Pixels = px(16.);
pub const CLOSE_BUTTON_SIZE: Pixels = px(24.);
pub const CHROME_BUTTON_SIZE: Pixels = px(28.);
pub const CONTENT_RADIUS: Pixels = px(10.);
/// The top strip that holds the window controls and the navigation buttons.
pub const TOOLBAR_HEIGHT: Pixels = px(40.);
pub const COMMAND_BAR_WIDTH: Pixels = px(640.);

fn rgb8(red: u8, green: u8, blue: u8) -> Rgba {
    rgba(u32::from_be_bytes([red, green, blue, 0xff]))
}

fn rgba8(red: u8, green: u8, blue: u8, alpha: f32) -> Rgba {
    Rgba { r: red as f32 / 255., g: green as f32 / 255., b: blue as f32 / 255., a: alpha }
}

/// The chrome's colors for one appearance.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub window_background: Rgba,
    pub content_background: Rgba,
    pub row_hover: Rgba,
    pub row_selected: Rgba,
    pub row_text: Rgba,
    pub dim_text: Rgba,
    pub chrome_foreground: Rgba,
    pub chrome_hover: Rgba,
    pub chrome_pressed: Rgba,
    pub chrome_disabled: Rgba,
    pub current_url_row: Rgba,
    pub current_url_row_hover: Rgba,
    pub current_url_text: Rgba,
    pub divider: Rgba,
    pub primary_text: Rgba,
    pub secondary_text: Rgba,
    pub command_bar_background: Rgba,
    pub command_bar_border: Rgba,
    pub command_bar_selection: Rgba,
    pub accent: Rgba,
}

impl Theme {
    pub fn for_window(window: &Window) -> Self {
        match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            window_background: rgb8(246, 247, 249),
            content_background: rgb8(255, 255, 255),
            row_hover: rgba8(0, 0, 0, 0.06),
            row_selected: rgba8(0, 0, 0, 0.11),
            row_text: rgb8(0, 0, 0),
            dim_text: rgba8(0, 0, 0, 0.45),
            chrome_foreground: rgba8(0, 0, 0, 0.59),
            chrome_hover: rgba8(0, 0, 0, 0.077),
            chrome_pressed: rgba8(0, 0, 0, 0.103),
            chrome_disabled: rgba8(0, 0, 0, 0.25),
            current_url_row: rgba8(0, 0, 0, 0.06),
            current_url_row_hover: rgba8(0, 0, 0, 0.09),
            current_url_text: rgba8(0, 0, 0, 0.6),
            divider: rgba8(0, 0, 0, 0.15),
            primary_text: rgba8(0, 0, 0, 0.86),
            secondary_text: rgba8(0, 0, 0, 0.5),
            command_bar_background: rgb8(255, 255, 255),
            command_bar_border: rgba8(0, 0, 0, 0.12),
            command_bar_selection: rgb8(66, 72, 207),
            accent: rgb8(56, 113, 224),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            window_background: rgb8(0, 0, 0),
            content_background: rgb8(20, 20, 22),
            row_hover: rgba8(255, 255, 255, 0.1),
            row_selected: rgba8(255, 255, 255, 0.2),
            row_text: rgb8(217, 217, 217),
            dim_text: rgba8(255, 255, 255, 0.45),
            chrome_foreground: rgba8(255, 255, 255, 0.59),
            chrome_hover: rgba8(255, 255, 255, 0.077),
            chrome_pressed: rgba8(255, 255, 255, 0.103),
            chrome_disabled: rgba8(255, 255, 255, 0.25),
            current_url_row: rgba8(255, 255, 255, 0.1),
            current_url_row_hover: rgba8(255, 255, 255, 0.15),
            current_url_text: rgba8(255, 255, 255, 0.6),
            divider: rgba8(255, 255, 255, 0.15),
            primary_text: rgba8(255, 255, 255, 0.92),
            secondary_text: rgba8(255, 255, 255, 0.58),
            command_bar_background: rgb8(38, 38, 42),
            command_bar_border: rgba8(255, 255, 255, 0.12),
            command_bar_selection: rgb8(66, 72, 207),
            accent: rgb8(56, 113, 224),
        }
    }

    pub fn content_background_hsla(&self) -> Hsla {
        self.content_background.into()
    }
}

/// Desktop sans faces in the order a Linux interface prefers them; the first one installed wins.
#[cfg(target_os = "linux")]
const LINUX_UI_FONTS: &[&str] =
    &["Cantarell", "Ubuntu", "Noto Sans", "Inter", "DejaVu Sans", "Liberation Sans", "Nimbus Sans"];

#[cfg(target_os = "linux")]
static LINUX_UI_FONT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Picks the interface font among the installed ones. Linux has no family name every desktop resolves.
pub fn choose_ui_font(_cx: &gpui::App) {
    #[cfg(target_os = "linux")]
    {
        let installed = _cx.text_system().all_font_names();
        let font = LINUX_UI_FONTS
            .iter()
            .find(|font| installed.iter().any(|name| name == *font))
            .copied()
            .unwrap_or(".SystemUIFont");
        let _ = LINUX_UI_FONT.set(font);
    }
}

/// The interface font: the system's own on each platform.
pub fn ui_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    return ".SystemUIFont";
    #[cfg(target_os = "windows")]
    return "Segoe UI";
    #[cfg(target_os = "linux")]
    return LINUX_UI_FONT.get().copied().unwrap_or(".SystemUIFont");
}
