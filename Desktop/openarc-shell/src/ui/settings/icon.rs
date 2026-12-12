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
                    prefs::set_text(key::APP_ICON, Some(icon));
                    openarc_native::settings::set_app_icon(
                        (icon != "standard").then(|| format!("openarc-icon-{icon}")).as_deref(),
                    );
                    refresh(cx);
                })
                .into_any_element()
        })
        .collect();
    vec![controls::section(t("browser.settings.icon_tab"), rows, colors).into_any_element()]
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
