//! Links: the small window, Peek, and the rules that send links from other apps to a Space or a small window
//! (`configureLinks`).

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px,
    svg,
};
use openarc_core::preferences::{CoreLinkRoute, CoreLinkRouteDestination};

use super::{
    SettingsWindow, controls, controls::Colors, drawings::Drawing, picker, picture_toggle, prefs, prefs::key, refresh,
    t, toggle,
};
use crate::ui::{
    symbols::{self, Weight},
    text_input::TextInput,
};

/// The window's own profile, which owns its Spaces (`BrowserProfile.id` of the default profile).
const PROFILE: &str = crate::profiles::WINDOW_PROFILE;

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let lifetimes = [
        (3600., "browser.settings.small_window.lifetime.one_hour"),
        (43200., "browser.settings.small_window.lifetime.twelve_hours"),
        (86400., "browser.settings.small_window.lifetime.one_day"),
        (0., "browser.settings.small_window.lifetime.never"),
    ];
    let stored = prefs::defaults_double(key::SMALL_WINDOW_LIFETIME, 43200.);
    let lifetime = picker(
        "small-window-lifetime",
        "browser.settings.small_window.lifetime",
        None,
        lifetimes.iter().map(|(seconds, title)| (seconds.to_string(), t(title))).collect(),
        lifetimes.iter().position(|(seconds, _)| *seconds == stored).or(Some(1)),
        true,
        colors,
        window,
        |value, _| prefs::set_defaults_double(key::SMALL_WINDOW_LIFETIME, value.parse().unwrap_or(43200.)),
    );
    // The Mac alone opens a small window for ⌥⌘-clicked links and from any app.
    let mac = cfg!(target_os = "macos");
    let mut small_window = vec![picture_toggle(
        Drawing::SmallWindow,
        "small-window-links",
        "browser.settings.little_arc",
        Some("browser.settings.little_arc.detail"),
        key::LITTLE_WINDOW,
        true,
        colors,
        |_, _| {},
    )];
    if mac {
        small_window.extend([
            toggle(
                "little-window-option-command-click",
                "browser.settings.little_window_option_command_click",
                None,
                key::LITTLE_WINDOW_OPTION_COMMAND_CLICK,
                false,
                colors,
                |_, _| {},
            ),
            toggle(
                "little-window-any-app",
                "browser.settings.little_window_any_app",
                None,
                key::LITTLE_WINDOW_ANY_APP,
                false,
                colors,
                |_, _| {},
            ),
        ]);
    }
    small_window.push(lifetime);
    let peek = vec![
        picture_toggle(
            Drawing::Peek,
            "peek",
            "browser.settings.peek",
            Some("browser.settings.peek.detail"),
            key::PEEK,
            true,
            colors,
            |_, _| {},
        ),
        toggle(
            "peek-other-sites",
            "browser.settings.peek_other_sites",
            Some("browser.settings.peek_other_sites.detail"),
            key::PEEK_OTHER_SITES,
            false,
            colors,
            |_, _| {},
        ),
    ];
    vec![
        controls::section(t("browser.settings.small_window_section"), small_window, colors).into_any_element(),
        controls::section(t("browser.settings.peek_section"), peek, colors).into_any_element(),
        controls::section(t("browser.settings.link_routes"), link_routes(view, colors, window, cx), colors)
            .into_any_element(),
        controls::section(
            t("browser.settings.email_links_section"),
            vec![toggle(
                "email-links",
                "browser.settings.email_links_from_other_apps",
                Some("browser.settings.email_links_from_other_apps_detail"),
                crate::protocol_handlers::EMAIL_LINKS_KEY,
                false,
                colors,
                |on, _| crate::protocol_handlers::set_email_app(on),
            )],
            colors,
        )
        .into_any_element(),
        controls::section(t("browser.settings.protocol_handlers_section"), protocol_handlers(colors), colors)
            .into_any_element(),
    ]
}

/// The sites the person let open a scheme's links, each with Remove (`refreshProtocolHandlers`).
fn protocol_handlers(colors: &Colors) -> Vec<AnyElement> {
    let handlers = crate::protocol_handlers::handlers();
    let mut rows = vec![controls::note(t("browser.settings.protocol_handlers_detail"), colors)];
    if handlers.is_empty() {
        rows.push(controls::note(t("browser.settings.protocol_handlers_empty"), colors));
    }
    for handler in handlers {
        let detail =
            super::tf("browser.settings.protocol_handler_kind", &[&crate::protocol_handlers::kind(&handler.scheme)]);
        let title = handler.host.clone();
        let button = controls::button(
            "browser.settings.protocol-handlers.remove",
            t("browser.settings.privacy.allowed_sites.remove"),
            true,
            colors,
            move |_, cx| {
                crate::protocol_handlers::remove(handler.clone());
                refresh(cx);
            },
        );
        rows.push(controls::keyed(
            format!("protocol-handler-{}", rows.len()),
            controls::row(controls::title_detail(title, Some(detail), colors), button),
        ));
    }
    rows
}

/// The link rules, as Settings keeps them.
pub(crate) fn stored_routes() -> Vec<CoreLinkRoute> {
    prefs::data(key::LINK_ROUTES)
        .map(|data| openarc_core::preferences::link_routes_read(data.into()))
        .unwrap_or_default()
}

/// Rules brought from another browser, after the person's own: one for a Space goes to the window's Space of its
/// title. Returns how many came and how many found no Space; a rule already here is not added twice.
pub(crate) fn import_rules(
    imported: &[openarc_core::import::arc::links::CoreImportedLinkRule],
    spaces: &[openarc_core::sync::model::CoreSpaceSnapshot],
    profiles: &crate::session::ProfileChoice,
) -> (usize, usize) {
    use openarc_core::{import::arc::links::CoreImportedLinkDestination, link_routing::CoreLinkRouteMatch};
    let mut routes = stored_routes();
    let (mut added, mut skipped) = (0, 0);
    for rule in imported {
        let (destination, space_title) = match &rule.destination {
            CoreImportedLinkDestination::LittleWindow => (CoreLinkRouteDestination::LittleWindow, None),
            CoreImportedLinkDestination::Space { title, profile_directory } => {
                let folder = profile_directory.as_deref().unwrap_or("Default");
                let title = openarc_core::tab_selection::trimmed_title(Some(title.clone()));
                let mut matches = spaces.iter().filter(|space| {
                    profiles.includes(folder)
                        && title.as_ref() == Some(&space.title)
                        && space.profile_directory.as_ref() == profiles.targets.get(folder)
                });
                let (Some(space), None) = (matches.next(), matches.next()) else {
                    skipped += 1;
                    continue;
                };
                (
                    CoreLinkRouteDestination::Space { profile_id: PROFILE.to_owned(), space_id: space.id.clone() },
                    Some(space.title.clone()),
                )
            }
        };
        let site_match = rule.kind == CoreLinkRouteMatch::Site;
        if routes.iter().any(|route| {
            route.site_match == site_match && route.pattern == rule.pattern && route.destination == destination
        }) {
            continue;
        }
        routes.push(CoreLinkRoute {
            id: crate::session::new_id(),
            site_match,
            pattern: rule.pattern.clone(),
            destination,
            space_title,
        });
        added += 1;
    }
    if added > 0 {
        save_routes(routes);
    }
    (added, skipped)
}

/// Spaces took new identities as the device joined its account: the rules that send links to them follow.
pub(crate) fn spaces_renamed(renames: &[openarc_core::store::records::CoreSyncSpaceRename]) {
    let mut routes = stored_routes();
    let mut changed = false;
    for route in &mut routes {
        if let CoreLinkRouteDestination::Space { profile_id, space_id } = &mut route.destination
            && profile_id == PROFILE
            && let Some(rename) = renames.iter().find(|rename| rename.from == *space_id)
        {
            space_id.clone_from(&rename.to);
            changed = true;
        }
    }
    if changed {
        save_routes(routes);
    }
}

fn save_routes(routes: Vec<CoreLinkRoute>) {
    let data = openarc_core::preferences::link_routes_write(routes);
    prefs::set_data(key::LINK_ROUTES, Some(&data));
}

fn update_route(id: &str, change: impl FnOnce(&mut CoreLinkRoute)) {
    let mut routes = stored_routes();
    if let Some(route) = routes.iter_mut().find(|route| route.id == id) {
        change(route);
        save_routes(routes);
    }
}

/// A text field in the system's bezel, `width` wide or filling its row.
pub(super) fn field_box(field: Entity<TextInput>, width: Option<f32>, colors: &Colors) -> gpui::Div {
    div()
        .h(px(22.))
        .when_some(width, |field, width| field.w(px(width)).flex_none())
        .when(width.is_none(), |field| field.flex_1().min_w(px(140.)))
        .px(px(4.))
        .flex()
        .items_center()
        .bg(colors.field_fill)
        .border_1()
        .border_color(colors.field_stroke)
        .rounded(px(5.))
        .text_size(px(13.))
        .child(field)
}

fn link_routes(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let routes = stored_routes();
    let (spaces, selected) = crate::ui::window::windows::front_spaces(cx);
    let mut rows = vec![controls::note(t("browser.settings.link_routes.detail"), colors)];
    let live: Vec<String> = routes.iter().map(|route| format!("link-route.{}", route.id)).collect();
    view.drop_fields_except("link-route.", &live);
    for route in &routes {
        rows.push(route_row(view, route, &spaces, colors, window, cx));
    }
    let add =
        controls::button("browser.settings.link-routes.add", t("browser.settings.link_routes.add"), true, colors, {
            let spaces = spaces.clone();
            move |_, cx| {
                let space = spaces.iter().find(|space| Some(&space.id) == selected.as_ref()).or(spaces.first());
                let mut routes = stored_routes();
                routes.push(CoreLinkRoute {
                    id: crate::session::new_id(),
                    site_match: true,
                    pattern: String::new(),
                    destination: space.map_or(CoreLinkRouteDestination::LittleWindow, |space| {
                        CoreLinkRouteDestination::Space { profile_id: PROFILE.to_owned(), space_id: space.id.clone() }
                    }),
                    space_title: space.map(|space| space.title.clone()),
                });
                save_routes(routes);
                refresh(cx);
            }
        });
    rows.push(div().py(px(8.)).child(add).into_any_element());
    rows
}

fn route_row(
    view: &mut SettingsWindow,
    route: &CoreLinkRoute,
    spaces: &[openarc_core::sync::model::CoreSpaceSnapshot],
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let id = route.id.clone();
    let matches = vec![t("browser.settings.link_routes.site"), t("browser.settings.link_routes.contains")];
    let match_popup = controls::popup(
        "browser.settings.link-routes.match",
        t("browser.settings.link_routes.site"),
        matches,
        Some(if route.site_match { 0 } else { 1 }),
        true,
        colors,
        window,
        {
            let id = id.clone();
            move |index, _, cx| {
                update_route(&id, |route| route.site_match = index == 0);
                refresh(cx);
            }
        },
    );
    let field = view.field(
        &format!("link-route.{id}"),
        &route.pattern,
        &t("browser.settings.link_routes.pattern_placeholder"),
        colors,
        {
            let id = id.clone();
            move |text, _| update_route(&id, |route| route.pattern = text.to_owned())
        },
        cx,
    );
    let mut destinations: Vec<(String, CoreLinkRouteDestination)> = spaces
        .iter()
        .map(|space| {
            (
                space.title.clone(),
                CoreLinkRouteDestination::Space { profile_id: PROFILE.to_owned(), space_id: space.id.clone() },
            )
        })
        .collect();
    destinations.push((t("browser.settings.link_routes.little_window"), CoreLinkRouteDestination::LittleWindow));
    if !destinations.iter().any(|(_, destination)| *destination == route.destination) {
        destinations.insert(0, (unavailable_title(route), route.destination.clone()));
    }
    let selected = destinations.iter().position(|(_, destination)| *destination == route.destination);
    let destination_popup = controls::popup(
        "browser.settings.link-routes.destination",
        t("browser.settings.link_routes.opens_in"),
        destinations.iter().map(|(title, _)| title.clone()).collect(),
        selected,
        true,
        colors,
        window,
        {
            let id = id.clone();
            move |index, _, cx| {
                let Some((title, chosen)) = destinations.get(index).cloned() else { return };
                update_route(&id, |route| {
                    if chosen != route.destination {
                        if matches!(chosen, CoreLinkRouteDestination::Space { .. }) {
                            route.space_title = Some(title);
                        }
                        route.destination = chosen;
                    }
                });
                refresh(cx);
            }
        },
    );
    let minus = symbols::symbol("minus.circle", 13., Weight::Regular);
    let remove = div()
        .id("browser.settings.link-routes.remove")
        .role(gpui::Role::Button)
        .accessibility_id("browser.settings.link-routes.remove")
        .aria_label(t("browser.settings.link_routes.remove"))
        .flex_none()
        .child(svg().path(minus.path).w(minus.size.width).h(minus.size.height).text_color(colors.label))
        .on_click(move |_, _, cx: &mut App| {
            let mut routes = stored_routes();
            routes.retain(|route| route.id != id);
            save_routes(routes);
            refresh(cx);
        });
    div()
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(match_popup)
        .child(field_box(field, None, colors))
        .child(controls::text(
            t("browser.settings.link_routes.opens_in"),
            12.,
            gpui::FontWeight::NORMAL,
            colors.secondary,
        ))
        .child(destination_popup)
        .child(remove)
        .id(SharedString::from(format!("link-route-{}", route.id)))
        .into_any_element()
}

/// A rule's Space that is gone, or in another profile: its title (or "Deleted Space") with the profile's name
/// (`settingsLinkRouteUnavailableSpace`).
fn unavailable_title(route: &CoreLinkRoute) -> String {
    let space = route.space_title.clone().unwrap_or_else(|| t("browser.settings.link_routes.missing_space"));
    match &route.destination {
        CoreLinkRouteDestination::Space { profile_id, .. } if profile_id != PROFILE => {
            let profile = crate::profiles::profiles()
                .into_iter()
                .find(|profile| &profile.directory_name == profile_id)
                .map(|profile| crate::profiles::name(&profile))
                .unwrap_or_else(|| profile_id.clone());
            super::tf("browser.settings.link_routes.other_profile_space", &[&space, &profile])
        }
        _ => space,
    }
}
