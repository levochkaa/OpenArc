//! The translation offer, as the Mac app's `BrowserChromeModel+Translation`: once a page has loaded, its language is
//! read from a sample of it (`openarc_core::translation`); a page in a language the person does not read shows a
//! translation action, whose click translates it in place (Translate Page) and shows the original
//! again, and whose menu keeps Never Translate This Site, Never Translate and Always Translate a language. Settings ▸
//! Advanced ▸ Reset Translation Choices forgets them.

use std::time::Duration;

use gpui::{Context, Window};
use openarc_core::translation::{self as core, CoreTranslationChoice, CoreTranslationChoices, CoreTranslationOffer};

use super::{BrowserWindow, list_commands::TranslatePage};
use crate::ui::settings::prefs;

/// The menu's choices, as the Rust core writes them (`BrowserUserPreferencesStore.translationChoices`).
pub(crate) const CHOICES_KEY: &str = "browser.settings.translationChoices";
/// A translation is watched every half second, this many times, for the button to follow it.
const WATCH_INTERVAL: Duration = Duration::from_millis(500);
const WATCH_ATTEMPTS: usize = 60;

/// What the translate button shows (`BrowserTranslationButtonState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TranslateButton {
    Hidden,
    Offered,
    Translating,
    Translated,
}

pub(super) fn target_language() -> String {
    openarc_native::page_tools::preferred_languages()
        .into_iter()
        .find_map(core::base_language)
        .unwrap_or_else(|| "en".to_owned())
}

/// The menu's items, item for item as the Mac app's `addTranslationItems`: translate or show the original, then the
/// choices for the page's site and language, checked when on.
pub(crate) fn menu_items(
    button: &TranslateButton,
    language: Option<&str>,
    choices: Option<&CoreTranslationChoices>,
    translate_title: &str,
) -> Vec<(openarc_native::MenuItem, Option<(CoreTranslationChoice, bool)>)> {
    use openarc_native::MenuItem;
    let first = if *button == TranslateButton::Translated {
        crate::ui::settings::t("browser.translate.show_original")
    } else {
        translate_title.to_owned()
    };
    let mut items = vec![(MenuItem::new(first, *button != TranslateButton::Translating), None)];
    let (Some(language), Some(choices)) = (language, choices) else { return items };
    let name = core::language_display_name(language.to_owned());
    let item = |key: &str, on: bool, choice: CoreTranslationChoice| {
        let mut item = MenuItem::new(crate::ui::settings::t(key).replace("%@", &name), true);
        item.checked = on;
        (item, Some((choice, !on)))
    };
    items.push((MenuItem::separator(), None));
    items.push(item("browser.translate.never_site", choices.never_site, CoreTranslationChoice::NeverSite));
    items.push(item("browser.translate.never_language", choices.never_language, CoreTranslationChoice::NeverLanguage));
    items.push(item(
        "browser.translate.always_language",
        choices.always_language,
        CoreTranslationChoice::AlwaysLanguage,
    ));
    items
}

/// "Translate to <the person's language>", named in that language, as the page's context menu names it.
pub(crate) fn translate_title() -> String {
    let language = openarc_core::page_menu::language_name(&target_language());
    crate::ui::settings::t("browser.context.translate_to").replace("%@", &language)
}

/// Settings ▸ Advanced ▸ Reset Translation Choices.
pub(crate) fn reset_choices() {
    prefs::set_text(CHOICES_KEY, None);
}

impl BrowserWindow {
    // A private window keeps its site and language choices only until it closes.
    fn stored_translation_choices(&self) -> Option<String> {
        if self.is_incognito() { self.private_translation_choices.clone() } else { prefs::text(CHOICES_KEY) }
    }

    /// A tab's page finished loading: its language is read once, and a page in a language the person chose Always
    /// Translate for is translated at once (`detectPageLanguage`).
    pub(super) fn detect_page_language(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        let Some(url) = self.session.tab(tab).map(|tab| tab.url().to_owned()) else { return };
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) || self.engine.translation_state(page) != 0
        {
            return;
        }
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.evaluate(
            page,
            core::LANGUAGE_SAMPLE_SCRIPT,
            Box::new(move |answer| {
                sender.try_send(answer).ok();
            }),
        );
        let tab = tab.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let answer = receiver.recv().await.ok().flatten();
            this.update_in(cx, |this, window, cx| {
                if this.session.tab(&tab).is_none_or(|current| current.url() != url || current.loading)
                    || this.pages.get(&tab).is_none_or(|live| live.page != page)
                {
                    return;
                }
                let Some(sample) = core::language_sample(answer) else { return };
                let language = core::page_language(sample.declared, sample.text, None);
                let changed = match &language {
                    Some(language) => {
                        this.page_languages.insert(tab.clone(), language.clone()).as_ref() != Some(language)
                    }
                    None => this.page_languages.remove(&tab).is_some(),
                };
                if !changed {
                    return;
                }
                cx.notify();
                if let CoreTranslationOffer::Translate { .. } = this.translation_offer(&tab) {
                    this.translate_tab_in_place(&tab, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A new page in the tab: what was read of the old one goes.
    pub(super) fn forget_page_language(&mut self, tab: &str, cx: &mut Context<Self>) {
        self.translation_fallbacks.remove(tab);
        self.translation_watches.remove(tab);
        if self.page_languages.remove(tab).is_some() {
            cx.notify();
        }
    }

    fn translation_offer(&self, tab: &str) -> CoreTranslationOffer {
        let Some(url) = self.session.tab(tab).map(|tab| tab.url().to_owned()) else {
            return CoreTranslationOffer::None;
        };
        core::translation_offer(
            self.page_languages.get(tab).cloned(),
            openarc_native::page_tools::preferred_languages(),
            url,
            self.stored_translation_choices(),
        )
    }

    /// What the shown page's translate button shows.
    pub(super) fn translate_button(&self) -> TranslateButton {
        let Some(tab) = self.session.shown_tab().filter(|_| !self.shows_moved_page()) else {
            return TranslateButton::Hidden;
        };
        if let Some(page) = self.pages.get(tab.id()).map(|live| live.page) {
            match self.engine.translation_state(page) {
                2 => return TranslateButton::Translated,
                1 => return TranslateButton::Translating,
                _ => {}
            }
        }
        match self.translation_offer(tab.id()) {
            CoreTranslationOffer::None => TranslateButton::Hidden,
            CoreTranslationOffer::Offer { .. } | CoreTranslationOffer::Translate { .. } => TranslateButton::Offered,
        }
    }

    /// The sidebar caption and the standalone toolbar button share actions and translation state.
    pub(super) fn translate_button_element(
        &mut self,
        sidebar: bool,
        theme: &crate::ui::theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        use gpui::{
            InteractiveElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, div, px,
        };

        use crate::ui::{
            chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
            tooltip::{self, TooltipContent},
        };
        let button = self.translate_button();
        if button == TranslateButton::Hidden {
            return None;
        }
        let id = "browser.site.translate";
        let title = match button {
            TranslateButton::Translated => crate::ui::settings::t("browser.translate.show_original"),
            TranslateButton::Translating => crate::ui::settings::t("browser.translate.translating"),
            TranslateButton::Hidden | TranslateButton::Offered => translate_title(),
        };
        let tip = self.button_tooltip(id, TooltipContent::new(title.clone()), cx);
        let control = if sidebar {
            let caption = if button == TranslateButton::Offered {
                crate::ui::settings::t("browser.translate.available")
            } else {
                title.clone()
            };
            div()
                .id(id)
                .h(px(17.))
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.))
                .line_height(px(17.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.current_url_text)
                .child(caption)
                .on_hover(move |hovered, window, cx| tip(hovered, window, cx))
        } else {
            let mut style = ButtonStyle::chrome(theme);
            if self.page_toolbar() {
                style.size = px(24.);
                style.width = Some(px(32.));
            }
            if button != TranslateButton::Offered {
                style.foreground = theme.primary_text;
                style.resting_background = Some(theme.current_url_button_hover);
            }
            chrome_button_hovered(id, "drawn.translation", style, PressEffect::Compress, true, theme, window, cx, tip)
        };
        Some(
            control
                .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(title)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_translation_menu(event.position, window, cx);
                    }),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.press_translate_button(window, cx);
                })),
        )
    }

    /// The button's click: Translate Page, which also shows the original of a translated page.
    pub(super) fn press_translate_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(TranslatePage), cx);
    }

    /// Translates a tab in place, without the web translator a manual Translate Page falls back to.
    fn translate_tab_in_place(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        let language = target_language();
        if self.engine.translate(page, &language) == 1 {
            self.watch_translation(tab, Some(language), window, cx);
        }
    }

    /// The button follows a translation as it starts, finishes or is taken back: the engine says nothing itself.
    pub(super) fn watch_translation(
        &mut self,
        tab: &str,
        target: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = tab.to_owned();
        let Some(page) = self.pages.get(tab).map(|live| live.page) else { return };
        let Some(url) = self.session.tab(tab).map(|tab| tab.url().to_owned()) else { return };
        let watch = cx.spawn_in(window, async move |this, cx| {
            let mut last = None;
            for attempt in 0..WATCH_ATTEMPTS {
                cx.background_executor().timer(WATCH_INTERVAL).await;
                let finished = this
                    .update(cx, |this, cx| {
                        if this.pages.get(&id).is_none_or(|live| live.page != page)
                            || this.session.tab(&id).is_none_or(|tab| tab.url() != url)
                        {
                            return true;
                        }
                        let state = this.engine.translation_state(page);
                        if last != Some(state) {
                            last = Some(state);
                            cx.notify();
                        }
                        let result = translation_result(state, target.is_none(), attempt);
                        let Some(success) = result else { return false };
                        // The manual translation has its own deadline and web fallback.
                        if !success && target.is_some() && this.translation_fallbacks.contains_key(&id) {
                            return false;
                        }
                        if this.session.shown_tab().is_some_and(|tab| tab.id() == id) {
                            use crate::ui::settings::{t, tf};
                            let original = this.page_languages.get(&id);
                            let language = target.as_ref().or(original).cloned().map(core::language_display_name);
                            let message = match (success, target.is_some(), language) {
                                (true, true, Some(language)) => tf("browser.toast.translated", &[&language]),
                                (true, false, Some(language)) => tf("browser.toast.reverted", &[&language]),
                                (true, _, None) => t("browser.toast.reverted_unknown"),
                                (false, _, language) => {
                                    tf("browser.toast.translation_error", &[&language.unwrap_or_else(target_language)])
                                }
                            };
                            this.show_page_tool_note(message, cx);
                        }
                        true
                    })
                    .unwrap_or(true);
                if finished {
                    return;
                }
            }
        });
        // A new request (including Show Original) cancels any pending result for this tab.
        self.translation_watches.insert(tab.to_owned(), watch);
    }

    /// The button's menu at `position`.
    pub(super) fn show_translation_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let Some((tab, url)) = self.session.shown_tab().map(|tab| (tab.id().to_owned(), tab.url().to_owned())) else {
            return;
        };
        let language = self.page_languages.get(&tab).cloned();
        let choices = language
            .clone()
            .map(|language| core::translation_choices(self.stored_translation_choices(), url.clone(), language));
        let items = menu_items(&self.translate_button(), language.as_deref(), choices.as_ref(), &translate_title());
        let menu: Vec<openarc_native::MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| {
                if this.session.shown_tab().is_none_or(|shown| shown.id() != tab || shown.url() != url) {
                    return;
                }
                match items[chosen].1 {
                    None if chosen == 0 => this.press_translate_button(window, cx),
                    None => {}
                    Some((choice, on)) => {
                        let kept = core::set_translation_choice(
                            this.stored_translation_choices(),
                            choice,
                            url.clone(),
                            language.clone().unwrap_or_default(),
                            on,
                        );
                        if this.is_incognito() {
                            this.private_translation_choices = kept;
                        } else {
                            prefs::set_text(CHOICES_KEY, kept.as_deref());
                        }
                        let translated =
                            this.pages.get(&tab).is_some_and(|live| this.engine.translation_state(live.page) != 0);
                        if choice == CoreTranslationChoice::AlwaysLanguage && on && !translated {
                            this.press_translate_button(window, cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Initial state can lag behind a command. A busy engine is not evidence of a failure.
fn translation_result(state: i32, reverting: bool, attempt: usize) -> Option<bool> {
    if (state == 2 && !reverting) || (state == 0 && reverting) {
        Some(true)
    } else if state != 1 && attempt >= 4 {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_feedback_waits_for_the_requested_state() {
        assert_eq!(translation_result(0, false, 0), None);
        assert_eq!(translation_result(1, false, 6), None);
        assert_eq!(translation_result(2, false, 1), Some(true));
        assert_eq!(translation_result(0, false, 4), Some(false));
        assert_eq!(translation_result(2, true, 0), None);
        assert_eq!(translation_result(0, true, 1), Some(true));
    }

    #[test]
    fn the_menu_names_the_language_and_checks_the_choices_on() {
        let choices = CoreTranslationChoices { never_site: false, never_language: true, always_language: false };
        let items = menu_items(&TranslateButton::Offered, Some("de"), Some(&choices), "Translate to English");
        let titles: Vec<String> = items.iter().map(|(item, _)| item.title.clone().unwrap_or_default()).collect();
        assert_eq!(
            titles,
            [
                "Translate to English",
                "",
                "Never Translate This Site",
                "Never Translate German",
                "Always Translate German"
            ]
        );
        assert!(items[3].0.checked && !items[2].0.checked);
        assert_eq!(items[3].1, Some((CoreTranslationChoice::NeverLanguage, false)), "a second press turns it off");
        let translated = menu_items(&TranslateButton::Translated, None, None, "Translate to English");
        assert_eq!(translated.len(), 1);
        assert_eq!(translated[0].0.title.as_deref(), Some("Show Original"));
    }
}
