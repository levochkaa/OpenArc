//! Settings ▸ Passwords, as the AppKit interface's tab (`configurePasswords`): the intro, the profile whose sign-ins
//! show (a picker, with more than one profile; the window's at first), and its sign-ins by site and username. Copying
//! a password asks for Touch ID or the Mac's password once, until the tab is left or Settings closes; a refusal is
//! not remembered.

use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, img, prelude::*, px, svg};

use super::{SettingsWindow, controls, controls::Colors, strings::t};
use crate::ui::symbols::{self, Weight};

fn keychain_service(profile: &str) -> String {
    let service = format!("com.levochkaa.OpenArc.passwords.{profile}");
    match crate::session::runtime_suffix(crate::launch::args()) {
        Some(suffix) => format!("{service}.runtime-{suffix}"),
        None => service,
    }
}

/// The profile's saved sign-ins, by origin and username, read without their passwords.
fn logins(profile: &str) -> Vec<(String, String)> {
    let mut logins: Vec<(String, String)> = openarc_native::settings::keychain_accounts(&keychain_service(profile))
        .into_iter()
        .filter_map(|account| {
            let (origin, username) = account.split_once('\n')?;
            Some((origin.to_owned(), username.to_owned()))
        })
        .collect();
    logins.sort_by(|left, right| (host(&left.0), &left.1).cmp(&(host(&right.0), &right.1)));
    logins
}

fn host(origin: &str) -> String {
    origin.split_once("://").map_or(origin, |(_, rest)| rest).split(['/', ':']).next().unwrap_or(origin).to_owned()
}

/// Copies the sign-in's password once the person proved it is them, which this visit to the tab keeps.
fn copy_password(profile: String, account: String, cx: &mut Context<SettingsWindow>) {
    let site = account.split_once('\n').map(|(origin, _)| host(origin)).unwrap_or_default();
    let copy = move || {
        if let Some(password) = openarc_native::settings::keychain_data(&keychain_service(&profile), &account) {
            openarc_native::settings::copy_text(&String::from_utf8_lossy(&password));
        }
    };
    let this = cx.entity().downgrade();
    if this.upgrade().is_some_and(|view| view.read(cx).passwords_unlocked) {
        copy();
        return;
    }
    let reason = super::strings::tf("browser.password.copy_reason", &[&site]);
    let (sender, receiver) = async_channel::bounded::<bool>(1);
    openarc_native::settings::authenticate(&reason, move |ok| {
        sender.try_send(ok).ok();
    });
    cx.spawn(async move |this, cx| {
        if receiver.recv().await.unwrap_or(false) {
            this.update(cx, |view, _| view.passwords_unlocked = true).ok();
            copy();
        }
    })
    .detach();
}

/// The site's icon at 20 pt, as `BrowserFaviconNSView` shows it before a sign-in: the icon its pages showed, its
/// site's, or the icon service's once it arrives; a globe in the secondary text's color until then or without one.
fn site_icon(origin: &str, colors: &Colors) -> AnyElement {
    const SIDE: f32 = 20.;
    let icon = div().flex_none().size(px(SIDE)).flex().items_center().justify_center();
    if let Some(image) = crate::ui::favicons::address_icon(origin) {
        return icon.child(img(image).size_full()).into_any_element();
    }
    let globe = symbols::symbol("globe", 13., Weight::Regular);
    let scale = (SIDE / f32::from(globe.size.width)).min(SIDE / f32::from(globe.size.height));
    let tint = if colors.dark {
        gpui::Rgba { r: 1., g: 1., b: 1., a: 0.58 }
    } else {
        gpui::Rgba { r: 0., g: 0., b: 0., a: 0.5 }
    };
    icon.child(svg().path(globe.path).w(globe.size.width * scale).h(globe.size.height * scale).text_color(tint))
        .into_any_element()
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let profiles = crate::profiles::profiles();
    let profile = view
        .passwords_profile
        .clone()
        .filter(|selected| profiles.iter().any(|profile| profile.directory_name == *selected))
        .unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned());
    let mut sections = vec![
        controls::text(t("browser.settings.passwords.intro"), 13., FontWeight::NORMAL, colors.secondary)
            .into_any_element(),
    ];
    if profiles.len() > 1 {
        let titles: Vec<String> = profiles
            .iter()
            .map(|profile| openarc_core::profiles::display_name(&profile.directory_name, &profile.name))
            .collect();
        let selected = profiles.iter().position(|candidate| candidate.directory_name == profile);
        let directories: Vec<String> = profiles.iter().map(|profile| profile.directory_name.clone()).collect();
        let this = cx.entity().downgrade();
        let picker = controls::popup(
            "browser.settings.passwords.profile",
            t("browser.settings.passwords.profile"),
            titles,
            selected,
            true,
            colors,
            window,
            move |index, _, cx| {
                let Some(directory) = directories.get(index).cloned() else { return };
                this.update(cx, |view, cx| {
                    view.passwords_profile = Some(directory);
                    cx.notify();
                })
                .ok();
            },
        );
        sections.push(
            controls::card(
                vec![
                    controls::row(
                        controls::text(t("browser.settings.passwords.profile"), 13., FontWeight::NORMAL, colors.label),
                        picker,
                    )
                    .into_any_element(),
                ],
                colors,
            )
            .into_any_element(),
        );
    }
    let logins = logins(&profile);
    let rows = if logins.is_empty() {
        vec![
            controls::text(t("browser.password.none_saved"), 13., FontWeight::NORMAL, colors.secondary)
                .into_any_element(),
        ]
    } else {
        let copy = symbols::symbol("doc.on.doc", 12., Weight::Regular);
        logins
            .into_iter()
            .map(|(origin, username)| {
                let account = format!("{origin}\n{username}");
                let label =
                    controls::title_detail(host(&origin), (!username.is_empty()).then(|| username.clone()), colors);
                let profile = profile.clone();
                let this = cx.entity().downgrade();
                let copy_button = controls::button("browser.settings.password.copy", "", true, colors, move |_, cx| {
                    let (profile, account) = (profile.clone(), account.clone());
                    this.update(cx, |_, cx| copy_password(profile, account, cx)).ok();
                })
                .child(svg().path(copy.path.clone()).w(copy.size.width).h(copy.size.height).text_color(colors.label));
                controls::keyed(
                    SharedString::from(format!("login-{origin}-{username}")),
                    controls::row(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(site_icon(&origin, colors))
                            .child(label),
                        copy_button,
                    ),
                )
            })
            .collect()
    };
    sections.push(controls::card(rows, colors).into_any_element());
    sections
}
