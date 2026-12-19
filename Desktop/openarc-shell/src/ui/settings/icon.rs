//! Icon: the app icons to pick from, each a row with its radio button, picture and name (`configureIcon`).

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled, Window, div, prelude::*,
    px,
};

use super::{SettingsWindow, controls, controls::Colors, prefs, prefs::key, refresh, t};

/// `BrowserAppIcon`: stored values, in the pane's order.
const ICONS: [&str; 8] =
    ["standard", "candy", "neon", "hologram", "sunset", "sticker", "monochrome", "hologramMonochrome"];

fn title_key(icon: &str) -> String {
    let snake: String = icon
        .chars()
        .flat_map(|char| if char.is_uppercase() { vec!['_', char.to_ascii_lowercase()] } else { vec![char] })
        .collect();
    format!("browser.app_icon.{snake}")
}

/// The icon chosen for the app, by its name (`standard`, `candy`, …).
pub(crate) fn chosen() -> &'static str {
    prefs::choice(key::APP_ICON, &ICONS, "standard")
}

/// Makes `icon` the app's icon, as a click on its row does: `false` for a name the pane does not offer.
pub(crate) fn choose(icon: &str, cx: &mut gpui::App) -> bool {
    let Some(icon) = ICONS.iter().copied().find(|known| *known == icon) else { return false };
    prefs::set_text(key::APP_ICON, Some(icon));
    openarc_native::settings::set_app_icon((icon != "standard").then(|| format!("openarc-icon-{icon}")).as_deref());
    // Once this update is over: the icon reaches the windows through messages to them.
    #[cfg(windows)]
    cx.defer(|_| {
        apply_to_windows();
        apply_to_system(true);
    });
    #[cfg(not(windows))]
    let _ = cx;
    true
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    _window: &mut Window,
    _cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let chosen = prefs::choice(key::APP_ICON, &ICONS, "standard");
    let rows = ICONS
        .iter()
        .map(|icon| {
            let icon = *icon;
            let resource = if icon == "standard" { "AppIcon".to_owned() } else { format!("openarc-icon-{icon}") };
            let picture = view.picture(&format!("app-icon-choice:{icon}"), || {
                if cfg!(target_os = "macos") {
                    openarc_native::settings::app_image_png(&resource, 52., 2.)
                } else {
                    crate::ui::assets::app_icon(icon)
                }
            });
            let selected = icon == chosen;
            let id = SharedString::from(format!("browser.settings.app-icon.{icon}"));
            div()
                .id(id.clone())
                .role(Role::RadioButton)
                .accessibility_id(id)
                .aria_label(SharedString::from(t(&title_key(icon))))
                .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                .py(px(6.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .child(radio(selected, colors))
                .child(match picture {
                    Some(picture) => controls::picture(&picture, 52.).into_any_element(),
                    None => div().size(px(52.)).into_any_element(),
                })
                .child(controls::text(t(&title_key(icon)), 13., FontWeight::MEDIUM, colors.label))
                .on_click(move |_, _, cx| {
                    choose(icon, cx);
                    refresh(cx);
                })
                .into_any_element()
        })
        .collect();
    vec![controls::section(t("browser.settings.icon_tab"), rows, colors).into_any_element()]
}

/// Windows: the chosen icon on the app's windows, those open and those opened later; [`apply_to_system`] puts it
/// where the system draws the app besides them. An installed site's app keeps its own icon.
#[cfg(windows)]
pub(crate) fn apply_to_windows() {
    if crate::ui::web_app::taskbar_identity().is_some() {
        return;
    }
    let chosen = prefs::choice(key::APP_ICON, &ICONS, "standard");
    if let Some(png) = crate::ui::assets::app_icon(chosen) {
        openarc_native::settings::set_window_icons(&png);
    }
}

/// Windows: an icon other than the program's own is chosen, so new windows need it put on them.
#[cfg(windows)]
pub(crate) fn chosen_differs_from_program() -> bool {
    prefs::choice(key::APP_ICON, &ICONS, "standard") != "standard"
}

/// Windows: where the app keeps the icons it gives its shortcuts and its windows' taskbar buttons, in the profile.
/// A shortcut is a file of the person's that names its icon by a path, so each icon is a file of its own there.
#[cfg(windows)]
fn icons_folder() -> std::path::PathBuf {
    crate::launch::data_directory().join("App Icons")
}

/// Windows: the chosen icon as an `.ico` in the profile, written when it is missing or `fresh` asks for it again;
/// `None` for the program's own icon.
#[cfg(windows)]
fn chosen_icon_file(fresh: bool) -> Option<std::path::PathBuf> {
    let chosen = prefs::choice(key::APP_ICON, &ICONS, "standard");
    if chosen == "standard" {
        return None;
    }
    let file = icons_folder().join(format!("{chosen}.ico"));
    if fresh || !file.is_file() {
        let ico = crate::ui::assets::app_icon(chosen).and_then(|png| ico_from_png(&png))?;
        std::fs::create_dir_all(icons_folder()).ok()?;
        std::fs::write(&file, ico).ok()?;
    }
    Some(file)
}

/// Windows: the chosen icon where the system draws the app besides its windows' own icons: the taskbar buttons of
/// its windows, the Start menu's entry and a button pinned to the taskbar. Their shortcuts are the installer's and
/// the person's; only their icon changes, and choosing the standard icon gives them the program's back. A copy with
/// a data folder of its own (`OPENARC_DATA_DIR`, as the checks run one beside an installed app of the same
/// AppUserModelID) leaves the shortcuts alone.
#[cfg(windows)]
pub(crate) fn apply_to_system(fresh: bool) {
    if crate::ui::web_app::taskbar_identity().is_some() {
        return;
    }
    let Some(program) = crate::ui::window::browser_program() else { return };
    let icon = chosen_icon_file(fresh);
    let shortcuts = std::env::var_os("OPENARC_DATA_DIR").is_none();
    openarc_native::settings::set_shell_icon(&program, icon.as_deref(), &icons_folder(), shortcuts);
}

/// An ICO of the sizes Windows shows an app's icon at, from a picture.
#[cfg(any(windows, test))]
fn ico_from_png(png: &[u8]) -> Option<Vec<u8>> {
    use image::codecs::ico::IcoFrame;
    let picture = image::load_from_memory(png).ok()?;
    let frames: Vec<IcoFrame> = [16, 20, 24, 32, 40, 48, 64, 128, 256]
        .into_iter()
        .filter_map(|side| {
            let pixels = picture.resize_exact(side, side, image::imageops::FilterType::Lanczos3).into_rgba8();
            IcoFrame::as_png(pixels.as_raw(), side, side, image::ExtendedColorType::Rgba8).ok()
        })
        .collect();
    let mut ico = Vec::new();
    image::codecs::ico::IcoEncoder::new(&mut ico).encode_images(&frames).ok()?;
    Some(ico)
}

#[test]
fn an_app_icon_makes_an_ico_of_every_size() {
    let png = crate::ui::assets::app_icon("candy").expect("the candy icon");
    let ico = ico_from_png(&png).expect("an ico");
    // The header: reserved, type 1 (icon), nine pictures.
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 9, 0]);
    let decoded = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).expect("a readable ico");
    assert_eq!((decoded.width(), decoded.height()), (256, 256));
}

/// The system's radio button, 16 pt: a ring, filled with the accent and a white dot when chosen.
fn radio(selected: bool, colors: &Colors) -> gpui::Div {
    let ring = div().flex_none().size(px(16.)).rounded_full().flex().items_center().justify_center();
    if selected {
        let fill = if colors.active {
            gpui::Rgba::from(crate::ui::theme::accent_color())
        } else {
            colors.control_fill_pressed
        };
        ring.bg(fill).child(div().size(px(6.)).rounded_full().bg(gpui::white()))
    } else {
        ring.bg(colors.control_fill).border_1().border_color(colors.field_stroke)
    }
}
