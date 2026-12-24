//! Tabs: when temporary tabs are archived, what the sidebar previews, Picture in Picture and what background tabs may
//! use.

use gpui::{AnyElement, Context, IntoElement, Window};

use super::{
    SettingsWindow, controls, controls::Colors, drawings::Drawing, picture_toggle, prefs, prefs::key, profiles,
    string_picker, t, toggle,
};

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let archive = profiles::temporary_tab_rows(view, colors, window, cx);
    let previews = vec![
        picture_toggle(
            Drawing::FolderPreview,
            "folder-previews",
            "browser.settings.folder_previews",
            None,
            key::FOLDER_PREVIEWS,
            true,
            colors,
            |_, _| {},
        ),
        picture_toggle(
            Drawing::RecentPages,
            "recent-pages-previews",
            "browser.settings.recent_pages_previews",
            None,
            key::RECENT_PAGES_PREVIEWS,
            true,
            colors,
            |_, _| {},
        ),
        picture_toggle(
            Drawing::MailPreview,
            "mail-previews",
            "browser.settings.mail_previews",
            None,
            key::MAIL_PREVIEWS,
            false,
            colors,
            |_, _| {},
        ),
        picture_toggle(
            Drawing::Meetings,
            "calendar-previews",
            "browser.settings.calendar_previews",
            None,
            key::CALENDAR_PREVIEWS,
            true,
            colors,
            |_, cx| cx.refresh_windows(),
        ),
        string_picker(
            "meeting-reminder",
            "browser.settings.meeting_reminder",
            None,
            key::MEETING_REMINDER,
            &[
                ("off", "browser.settings.meeting_reminder.off"),
                ("1", "browser.settings.meeting_reminder.1"),
                ("5", "browser.settings.meeting_reminder.5"),
                ("10", "browser.settings.meeting_reminder.10"),
            ],
            "1",
            colors,
            window,
        ),
    ];
    let video = picture_toggle(
        Drawing::PictureInPicture,
        "picture-in-picture",
        "browser.settings.content.picture_in_picture",
        None,
        key::PICTURE_IN_PICTURE,
        true,
        colors,
        |_, _| {},
    );
    vec![
        controls::section(t("browser.settings.temporary_tabs.title"), archive, colors).into_any_element(),
        controls::section(t("browser.settings.previews"), previews, colors).into_any_element(),
        controls::card(vec![video], colors).into_any_element(),
        controls::section(t("browser.settings.performance"), performance_rows(view, colors, cx), colors)
            .into_any_element(),
    ]
}

/// Performance: background tabs unload under memory pressure and pause while they burn the CPU, but the sites listed
/// (`crate::ui::window::tab_sleep`).
fn performance_rows(view: &mut SettingsWindow, colors: &Colors, cx: &mut Context<SettingsWindow>) -> Vec<AnyElement> {
    const EXCEPTIONS: &str = "browser.settings.tabSleepExceptions";
    let field = view.field(
        "tab-sleep-exceptions",
        &prefs::text(EXCEPTIONS).unwrap_or_default(),
        &t("browser.settings.tab_sleep.exceptions.placeholder"),
        colors,
        |text, _| prefs::set_text(EXCEPTIONS, Some(text)),
        cx,
    );
    let rows = vec![
        toggle(
            "tab-sleep-unload",
            "browser.settings.tab_sleep.unload",
            Some("browser.settings.tab_sleep.unload.detail"),
            "browser.settings.tabSleepUnloadEnabled",
            true,
            colors,
            |_, _| {},
        ),
        toggle(
            "tab-sleep-freeze",
            "browser.settings.tab_sleep.freeze",
            Some("browser.settings.tab_sleep.freeze.detail"),
            "browser.settings.tabSleepFreezeEnabled",
            true,
            colors,
            |_, _| {},
        ),
        controls::setting_row(
            t("browser.settings.tab_sleep.exceptions"),
            Some(t("browser.settings.tab_sleep.exceptions.detail")),
            super::links::field_box(field, Some(220.), colors),
            colors,
        )
        .into_any_element(),
    ];
    #[cfg(target_os = "macos")]
    let rows = rows
        .into_iter()
        .chain([toggle(
            "battery-saver",
            "browser.settings.general.battery_saver",
            Some("browser.settings.general.battery_saver.detail"),
            key::BATTERY_SAVER,
            true,
            colors,
            |enabled, _| openarc_chrome::enable_battery_saver(enabled),
        )])
        .collect();
    rows
}
