//! Accounts: the OpenArc account's sign-in panel and the default browser (`configureAccounts`). The shell signs in
//! to no account yet: it shows the panel signed out, with the server's state, as the AppKit interface does before a
//! sign-in.

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};

use super::{SettingsWindow, controls, controls::Colors, refresh, t};

/// `BrowserHostedService.isEnabled`: this build talks to OpenArc's hosted service, so Accounts shows.
pub fn hosted_service_enabled() -> bool {
    true
}

/// Whether the build has a sync server (`BrowserSyncConfiguration.current`): `OPENARC_SYNC_BASE_URL`, else the
/// packaged one, which a copy with a runtime suffix leaves out.
fn sync_configured() -> bool {
    if let Ok(url) = std::env::var("OPENARC_SYNC_BASE_URL") {
        return !url.is_empty();
    }
    crate::session::runtime_suffix(std::env::args()).is_none()
        && openarc_native::settings::info_string("OpenArcSyncBaseURL").is_some_and(|url| !url.is_empty())
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    _window: &mut Window,
    _cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let icon = view.picture("application-icon", || openarc_native::settings::application_icon_png(64., 2.));
    let detail = if sync_configured() {
        t("browser.settings.accounts.sign_in_detail")
    } else {
        t("browser.sync.account.server_not_configured")
    };
    let panel = div()
        .w_full()
        .py(px(22.))
        .flex()
        .flex_col()
        .items_center()
        .child(match icon {
            Some(icon) => controls::picture(&icon, 64.).into_any_element(),
            None => div().size(px(64.)).into_any_element(),
        })
        .child(div().mt(px(14.)).child(controls::text(
            t("browser.settings.accounts.sign_in_title"),
            17.,
            FontWeight::SEMIBOLD,
            colors.label,
        )))
        .child(div().mt(px(4.)).max_w(px(360.)).text_center().child(controls::text(
            detail,
            13.,
            FontWeight::NORMAL,
            colors.secondary,
        )));
    let default_browser = openarc_native::settings::is_default_browser();
    let button = controls::button(
        "browser.settings.default-browser",
        t("browser.settings.default_browser.action"),
        !default_browser,
        colors,
        |_, cx| {
            openarc_native::settings::set_default_browser();
            refresh(cx);
        },
    );
    vec![
        controls::card(vec![panel.into_any_element()], colors).into_any_element(),
        controls::section(
            t("browser.settings.default_browser_section"),
            vec![
                controls::setting_row(
                    Some("default-browser"),
                    t("browser.settings.default_browser.prompt"),
                    None,
                    button,
                    colors,
                )
                .into_any_element(),
            ],
            colors,
        )
        .into_any_element(),
    ]
}
