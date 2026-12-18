//! Max: the features, one switch each, with Turn On All, future features and the command bar's Ask row
//! (`BrowserMaxSettingsViewController`). On the Mac they run on Apple Intelligence, or on the person's ChatGPT plan
//! when the Model choice says so; Windows and Linux use the ChatGPT plan (`crate::intelligence`). While the model
//! cannot run them a note says why, with a way to turn it on: Open System Settings, or Sign in with OpenAI through the
//! chat's sign-in. The switches keep the choice both interfaces read.

use gpui::{AnyElement, App, Context, FontWeight, Rgba, Window, div, prelude::*, px, svg};
use openarc_core::preferences::CoreMaxSettings;

use super::{SettingsWindow, controls, controls::Colors, prefs, prefs::key, refresh, t, tf};
use crate::intelligence::{self, Provider};

/// `BrowserMaxFeature`: stored name, title key and the symbol on its picture.
const FEATURES: [(&str, &str, &str); 6] = [
    ("tidyTabs", "browser.max.tidy_tabs", "wand.and.sparkles"),
    ("instantLinks", "browser.max.instant_links", "bolt.fill"),
    ("fiveSecondPreviews", "browser.max.previews", "text.bubble"),
    ("askOnPage", "browser.max.ask_on_page", "text.magnifyingglass"),
    ("tidyTabTitles", "browser.max.tidy_titles", "character.cursor.ibeam"),
    ("tidyDownloads", "browser.max.tidy_downloads", "arrow.down.doc"),
];

/// The brand's blue (`BrowserOnboardingPalette`).
pub(super) const BRAND_BLUE: Rgba = Rgba { r: 0x31 as f32 / 255., g: 0x39 as f32 / 255., b: 0xfb as f32 / 255., a: 1. };

fn settings() -> CoreMaxSettings {
    let features: Vec<String> = FEATURES.iter().map(|(name, ..)| (*name).to_owned()).collect();
    prefs::data(key::MAX)
        .and_then(|data| openarc_core::preferences::max_settings_read(data.into(), features.clone()))
        .unwrap_or(CoreMaxSettings {
            enabled_features: Vec::new(),
            enables_future_features: false,
            known_features: features,
        })
}

/// Whether a Max feature is on in Settings, by its stored name (`BrowserMaxSettings.isEnabled`).
pub fn feature_enabled(name: &str) -> bool {
    settings().enabled_features.iter().any(|enabled| enabled == name)
}

/// Turns on exactly these Max features, by their stored names, as their switches would (for the checks).
pub fn set_features(names: &[&str]) {
    let mut settings = settings();
    settings.enabled_features =
        FEATURES.iter().map(|(name, ..)| *name).filter(|name| names.contains(name)).map(str::to_owned).collect();
    save(settings);
}

fn save(settings: CoreMaxSettings) {
    let data = openarc_core::preferences::max_settings_write(settings);
    prefs::set_data(key::MAX, Some(&data));
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let current = settings();
    let all_enabled = FEATURES.iter().all(|(name, ..)| current.enabled_features.iter().any(|enabled| enabled == name));
    let dark = colors.dark;
    let banner = if cfg!(target_os = "macos") {
        let banner = view.picture(&format!("max-banner:{dark}"), || {
            openarc_native::settings::max_banner_png(&t("browser.max.title"), 636., 132., 2., dark)
        });
        match banner {
            Some(banner) => gpui::img(banner).w_full().h(px(132.)).into_any_element(),
            None => div().w_full().h(px(132.)).rounded(px(controls::CARD_RADIUS)).bg(BRAND_BLUE).into_any_element(),
        }
    } else {
        super::max_pictures::banner(view, &t("browser.max.title"), 636., 132., colors.window)
    };
    let badge = drawn(view, "badge", &[], [0.; 3], 26., 26.);
    let enable_label = div().flex().flex_row().items_center().gap(px(10.)).child(badge).child(controls::text(
        t("browser.max.enable"),
        15.,
        FontWeight::MEDIUM,
        colors.label,
    ));
    let turn_on_all = controls::button(
        "browser.settings.max.turn-on-all",
        t(if all_enabled { "browser.max.turn_off_all" } else { "browser.max.turn_on_all" }),
        true,
        colors,
        move |_, cx| {
            let mut settings = settings();
            settings.enabled_features =
                if all_enabled { Vec::new() } else { FEATURES.iter().map(|(name, ..)| (*name).to_owned()).collect() };
            save(settings);
            refresh(cx);
        },
    )
    .h(px(28.));
    let future = controls::switch(
        "browser.settings.max.future-features",
        t("browser.max.future_features"),
        current.enables_future_features,
        true,
        colors,
        |on, _, cx| {
            let mut settings = settings();
            settings.enables_future_features = on;
            save(settings);
            refresh(cx);
        },
    );
    let features: Vec<AnyElement> = FEATURES
        .iter()
        .map(|(name, title, _)| {
            let on = current.enabled_features.iter().any(|enabled| enabled == name);
            let name = *name;
            let control = controls::switch(
                format!("browser.settings.max.{name}"),
                t(title),
                on,
                true,
                colors,
                move |on, _, cx| {
                    let mut settings = settings();
                    settings.enabled_features.retain(|enabled| enabled != name);
                    if on {
                        settings.enabled_features.push(name.to_owned());
                    }
                    save(settings);
                    refresh(cx);
                },
            );
            let words = scene_words(name);
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            feature_row(
                drawn(view, name, &words, [0.; 3], 96., 64.),
                t(title),
                t(&format!("{title}.detail")),
                control,
                colors,
            )
        })
        .collect();
    let provider =
        prefs::choice(key::AI_SEARCH_PROVIDER, &["chatGPT", "claude", "gemini", "perplexity", "deepSeek"], "chatGPT");
    let provider_title = t(&format!(
        "browser.settings.ai_search_provider.{}",
        match provider {
            "chatGPT" => "chatgpt",
            "deepSeek" => "deepseek",
            other => other,
        }
    ));
    let ask = controls::switch(
        "browser.settings.max.ask-ai",
        t("browser.max.ask_ai"),
        prefs::flag("browser.settings.showsAISearchSuggestion", false),
        true,
        colors,
        |on, _, cx| {
            prefs::set_flag("browser.settings.showsAISearchSuggestion", on);
            refresh(cx);
        },
    );
    // Ask AI's switch is the AppKit interface's: nothing reads it on Windows and Linux.
    let ask_card = cfg!(target_os = "macos").then(|| {
        controls::card(
            vec![feature_row(
                drawn(
                    view,
                    "askAI",
                    &[&t("browser.max.picture.ask"), &provider_title],
                    provider_color(provider),
                    96.,
                    64.,
                ),
                t("browser.max.ask_ai"),
                tf("browser.max.ask_ai.detail", &[&provider_title]),
                ask,
                colors,
            )],
            colors,
        )
        .into_any_element()
    });
    vec![
        banner,
        // A wrapping label keeps 2 pt of its width either side of its lines.
        div()
            .pl(px(4.))
            .pr(px(8.))
            .py(px(2.))
            .child(controls::text(intelligence::text("browser.max.intro"), 13., FontWeight::NORMAL, colors.label))
            .into_any_element(),
    ]
    .into_iter()
    .chain(availability_note(colors, cx))
    .chain([
        controls::card(
            provider_row(colors, window)
                .into_iter()
                .chain([
                    row(enable_label, turn_on_all, 28.).into_any_element(),
                    row(controls::title_detail(t("browser.max.future_features"), None, colors), future, SWITCH_HEIGHT)
                        .into_any_element(),
                ])
                .collect(),
            colors,
        )
        .into_any_element(),
        controls::card(features, colors).into_any_element(),
        div()
            .px(px(24.))
            .py(px(4.))
            .text_center()
            .child(controls::text(intelligence::text("browser.max.privacy"), 12., FontWeight::NORMAL, colors.secondary))
            .into_any_element(),
    ])
    .chain(ask_card)
    .collect()
}

/// The Mac's choice of model: Apple Intelligence, or the ChatGPT plan. Windows, Linux and Macs before macOS 26 have
/// only the plan.
fn provider_row(colors: &Colors, window: &Window) -> Option<AnyElement> {
    if !intelligence::apple_possible() {
        return None;
    }
    let chatgpt = intelligence::provider() == Provider::ChatGPT;
    let popup = controls::popup(
        "browser.settings.max.provider",
        t("browser.max.provider"),
        vec![t("browser.max.provider.apple"), t("browser.max.provider.chatgpt")],
        Some(usize::from(chatgpt)),
        true,
        colors,
        window,
        |index, _, cx| {
            intelligence::set_provider(if index == 1 { Provider::ChatGPT } else { Provider::Apple });
            refresh(cx);
        },
    );
    Some(
        row(
            controls::title_detail(t("browser.max.provider"), Some(t("browser.max.provider.detail")), colors),
            popup,
            controls::CONTROL_HEIGHT,
        )
        .into_any_element(),
    )
}

/// Shown while the model cannot run the features (`availabilityNote`): a warning, why, and Open System Settings while
/// Apple Intelligence is only turned off, or Sign in with OpenAI while nobody signed in for ChatGPT. Signed in, it
/// names the account the features run on.
fn availability_note(colors: &Colors, cx: &App) -> Option<AnyElement> {
    use crate::intelligence::Availability;
    let availability = intelligence::availability();
    if availability == Availability::Available {
        return (intelligence::provider() == Provider::ChatGPT).then(|| account_note(colors));
    }
    let signing_in = availability == Availability::SignedOut && crate::chat::signing_in(cx);
    let message = if signing_in {
        t("browser.max.chatgpt.signing_in")
    } else {
        intelligence::unavailable_message().unwrap_or_else(|| t("browser.max.unavailable.not_eligible"))
    };
    // `NSColor.systemOrange`.
    let orange = if colors.dark {
        Rgba { r: 1., g: 159. / 255., b: 10. / 255., a: 1. }
    } else {
        Rgba { r: 1., g: 149. / 255., b: 0., a: 1. }
    };
    let glyph = crate::ui::symbols::symbol("exclamationmark.triangle.fill", 13., crate::ui::symbols::Weight::Regular);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .child(svg().flex_none().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(orange))
        .child(div().flex_1().min_w_0().child(controls::text(message, 12., FontWeight::NORMAL, colors.secondary)));
    if availability == Availability::NotEnabled {
        row = row.child(
            controls::button(
                "browser.settings.max.open-system-settings",
                t("browser.max.open_system_settings"),
                true,
                colors,
                |_, _| openarc_native::intelligence::open_settings(),
            )
            .flex_none(),
        );
    }
    if availability == Availability::SignedOut {
        row = row.child(
            controls::button(
                "browser.settings.max.sign-in",
                t("browser.max.chatgpt.sign_in"),
                !signing_in,
                colors,
                |_, cx| {
                    // The Mac app's chats serve the sign-in there once the chat is set up.
                    crate::ui::chat::available(cx);
                    crate::ui::chat::command("signIn", cx);
                },
            )
            .flex_none(),
        );
    }
    Some(
        div()
            .id("browser.settings.max.availability")
            .accessibility_id("browser.settings.max.availability")
            .w_full()
            .rounded(px(controls::CARD_RADIUS))
            .bg(colors.card_fill)
            .border_1()
            .border_color(Rgba { a: 0.5, ..orange })
            .px(px(14.))
            .py(px(10.))
            .child(row)
            .into_any_element(),
    )
}

/// The ChatGPT account the features run on.
fn account_note(colors: &Colors) -> AnyElement {
    let message = match crate::chat::files().account().and_then(|account| account.email) {
        Some(email) => tf("browser.max.chatgpt.account", &[&email]),
        None => t("browser.max.chatgpt.account_unnamed"),
    };
    div()
        .id("browser.settings.max.account")
        .accessibility_id("browser.settings.max.account")
        .w_full()
        .rounded(px(controls::CARD_RADIUS))
        .bg(colors.card_fill)
        .px(px(14.))
        .py(px(10.))
        .child(controls::text(message, 12., FontWeight::NORMAL, colors.secondary))
        .into_any_element()
}

/// A switch's height, which its row keeps 6 pt above and below at least.
const SWITCH_HEIGHT: f32 = 16.;

/// A row of the pane (its own `row(label:control:)`): the label 8 pt in from the top and bottom, the control
/// centered, and at least 12 pt more than the control's height. The other panes' rows keep room for a 24 pt
/// control, which made the switch's row 4 pt taller here.
fn row(label: impl IntoElement, control: impl IntoElement, control_height: f32) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.))
        .min_h(px(control_height + 12.))
        .child(div().flex_1().min_w_0().py(px(8.)).child(label))
        .child(div().flex_none().child(control))
}

/// The words a feature's scene shows.
fn scene_words(feature: &str) -> Vec<String> {
    match feature {
        "instantLinks" => vec![t("browser.max.picture.searching")],
        "askOnPage" => vec![t("browser.max.picture.question")],
        "tidyTabTitles" => vec![t("browser.max.picture.tab_title"), t("browser.max.rename_hint")],
        "tidyDownloads" => vec![t("browser.max.download_renamed"), t("browser.max.picture.renamed_file")],
        _ => Vec::new(),
    }
}

/// The assistant's color in the command bar (`BrowserAISearchProvider.commandBarColor`).
fn provider_color(provider: &str) -> [f64; 3] {
    let [red, green, blue] = match provider {
        "claude" => [217, 119, 87],
        "gemini" => [66, 133, 244],
        "perplexity" => [32, 128, 141],
        "deepSeek" => [77, 107, 254],
        _ => [117, 169, 156],
    };
    [red as f64 / 255., green as f64 / 255., blue as f64 / 255.]
}

/// A picture of the pane as the Mac app draws it (`BrowserMaxFeaturePicture`), or the brand's blue where it cannot;
/// Windows and Linux draw the same scenes themselves (`max_pictures`).
fn drawn(
    view: &mut SettingsWindow,
    feature: &str,
    words: &[&str],
    color: [f64; 3],
    width: f32,
    height: f32,
) -> gpui::Div {
    if !cfg!(target_os = "macos") {
        return super::max_pictures::picture(view, feature, words, color, width, height);
    }
    let key = format!("max-picture:{feature}:{}:{color:?}", words.join("|"));
    let picture = view.picture(&key, || {
        openarc_native::settings::max_picture_png(feature, words, color, width as f64, height as f64)
    });
    let frame = div().flex_none().w(px(width)).h(px(height));
    match picture {
        Some(picture) => frame.child(gpui::img(picture).size_full()),
        None => frame.rounded(px(9.)).bg(BRAND_BLUE),
    }
}

fn feature_row(
    picture: gpui::Div,
    title: String,
    detail: String,
    control: impl IntoElement,
    colors: &Colors,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(16.))
        .min_h(px(controls::CONTROL_HEIGHT + 12.))
        .child(
            div().flex_1().min_w_0().py(px(10.)).flex().flex_row().items_center().gap(px(14.)).child(picture).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(controls::text(title, 15., FontWeight::MEDIUM, colors.label))
                    .child(controls::text(detail, 12., FontWeight::NORMAL, colors.secondary)),
            ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}
