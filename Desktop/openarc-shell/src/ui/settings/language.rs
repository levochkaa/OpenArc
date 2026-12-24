//! App Language uses a searchable popover so opening it never moves the other settings.

use gpui::{
    AnyElement, App, Bounds, Context, Entity, Focusable, KeyDownEvent, Pixels, Render, Role, ScrollHandle,
    SharedString, Window, WindowBounds, WindowHandle, WindowOptions, div, point, prelude::*, px, size, svg,
};

use super::{
    SettingsWindow,
    controls::{self, Colors},
    prefs,
    strings::{self, LANGUAGES, PREFERENCE},
    t,
};
use crate::{
    platform,
    ui::{
        symbols::{self, Weight},
        text_input::{MoveDown, MoveUp, TextInput, TextInputEvent},
        theme,
        window::{adjacent, site_controls::PressDismissal},
    },
};

const WIDTH: f32 = 284.;
// Search field, gap, insets and twelve complete rows.
const ROW_HEIGHT: f32 = 24.;
const HEIGHT: f32 = 26. + 8. + 20. + 12. * ROW_HEIGHT;

#[derive(Default)]
pub(super) struct Popover {
    panel: Option<WindowHandle<Panel>>,
    dismissed: PressDismissal,
}

pub(super) fn row(colors: &Colors, cx: &mut Context<SettingsWindow>) -> AnyElement {
    let current = prefs::text(PREFERENCE).unwrap_or_default();
    let title = LANGUAGES
        .iter()
        .find(|(code, _)| *code == current)
        .map_or_else(strings::system_label, |(_, name)| (*name).to_owned());
    let (bounds, probe) = controls::button_bounds();
    let owner = cx.entity().downgrade();
    let chevron = symbols::symbol("chevron.down", 11., Weight::Medium);
    let button = controls::button("browser.settings.app-language", title, true, colors, move |window, cx| {
        owner
            .update(cx, |this, cx| {
                if this.language.dismissed.take() || this.language.close(cx) {
                    return;
                }
                this.language.open(bounds.get(), window, cx);
            })
            .ok();
    })
    .child(svg().path(chevron.path).w(chevron.size.width).h(chevron.size.height).text_color(colors.secondary))
    .child(probe);
    controls::setting_row(t("browser.settings.app_language"), None, button, colors).into_any_element()
}

/// Prefer below the button. On a short display use the side with more room and scroll the results.
fn placement(button: Bounds<Pixels>, screen: Bounds<Pixels>) -> (Bounds<Pixels>, f32) {
    let below = screen.bottom() - button.bottom() - px(8.);
    let above = button.top() - screen.top() - px(8.);
    let under = below >= px(HEIGHT + 12.) || below >= above;
    let arrow = if under && platform::POPOVER_MATERIAL { 12. } else { 0. };
    let height = px(HEIGHT + arrow).min(if under { below } else { above });
    let x = (button.center().x - px(WIDTH / 2.)).min(screen.right() - px(WIDTH + 8.)).max(screen.left() + px(8.));
    let y = if under { button.bottom() + px(2.) } else { button.top() - height - px(2.) };
    (Bounds::new(point(x, y), size(px(WIDTH), height)), arrow)
}

impl Popover {
    pub(super) fn close(&mut self, cx: &mut App) -> bool {
        self.panel.take().is_some_and(|handle| handle.update(cx, |_, window, _| window.remove_window()).is_ok())
    }

    fn open(&mut self, mut button: Bounds<Pixels>, window: &mut Window, cx: &mut Context<SettingsWindow>) {
        let owner = cx.entity();
        let parent = platform::native_view(window).unwrap_or_default();
        let native = platform::native_window(window);
        let origin = window.bounds().origin;
        let Some(display) = window.display(cx) else { return };
        button.origin += origin;
        let (frame, arrow) = placement(button, display.visible_bounds());
        let tip = f32::from(button.center().x - frame.left());
        let options = WindowOptions {
            display_id: Some(display.id()),
            window_bounds: Some(WindowBounds::Windowed(frame)),
            kind: crate::ui::popup_kind(window, button.center() - origin, frame.origin - origin, None),
            titlebar: None,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: platform::popover_background(),
            ..WindowOptions::default()
        };
        let handle = window.window_handle();
        let opened = cx.open_window_sync(options, move |popup, cx| {
            platform::own_popup(popup, native, frame.left() - origin.x, frame.top() - origin.y);
            platform::make_popover_window(popup);
            platform::attach_child_window(parent, popup);
            let colors = Colors::new(popup);
            platform::popover_material(popup, (arrow > 0.).then_some(tip), arrow, Some(colors.dark));
            let field = cx.new(|cx| {
                let mut field = TextInput::new(t("browser.settings.search"), cx);
                super::style_field(&mut field, &colors);
                field
            });
            platform::focus_popup_field(popup, &field.read(cx).focus_handle(cx), cx);
            #[cfg(target_os = "macos")]
            if let Some(view) = platform::native_view(popup) {
                // SAFETY: the popover's own live panel on the main thread. Attaching it can leave keys with Settings.
                unsafe { openarc_native::pip::make_key_window(view) };
            }
            let panel = popup.window_handle().downcast::<Panel>();
            let close = owner.downgrade();
            let task = cx.to_async();
            platform::dismiss_on_outside_click(popup, move || {
                task.spawn(async move |cx| {
                    close
                        .update(cx, |this, cx| {
                            if this.language.panel == panel && this.language.close(cx) {
                                this.language.dismissed.note();
                            }
                        })
                        .ok();
                })
                .detach();
            });
            cx.new(|cx| {
                cx.observe_release_in(&owner, popup, |_, _, popup, _| popup.remove_window()).detach();
                let host = owner.downgrade();
                let mut active = popup.is_window_active();
                cx.observe_window_activation(popup, move |_, popup, cx| {
                    if popup.is_window_active() {
                        active = true;
                    } else if active {
                        host.update(cx, |this, _| {
                            if this.language.panel == panel {
                                this.language.panel = None;
                                this.language.dismissed.note();
                            }
                        })
                        .ok();
                        popup.remove_window();
                    }
                })
                .detach();
                cx.subscribe_in(&field, popup, |panel: &mut Panel, _, event, popup, cx| match event {
                    TextInputEvent::Changed { .. } => {
                        panel.chosen = None;
                        panel.scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    }
                    TextInputEvent::Confirmed => {
                        let chosen = panel.options(cx).nth(panel.chosen.unwrap_or(0)).map(|(code, _)| code);
                        if let Some(code) = chosen {
                            panel.choose(code, popup, cx);
                        }
                    }
                })
                .detach();
                let current = prefs::text(PREFERENCE).unwrap_or_default();
                let scroll = ScrollHandle::new();
                if let Some(index) = LANGUAGES.iter().position(|(code, _)| *code == current) {
                    scroll.scroll_to_item(index + 1);
                }
                Panel { field, scroll, chosen: None, current, system: strings::system_label(), arrow, handle }
            })
        });
        match opened {
            Ok(handle) => {
                crate::ui::transient::opened(window, handle, cx, move |this, pressed, cx| {
                    if this.language.panel == Some(handle) && this.language.close(cx) && pressed {
                        this.language.dismissed.note();
                    }
                });
                self.panel = Some(handle);
            }
            Err(error) => log::error!("cannot open the language picker: {error:#}"),
        }
    }
}

pub(super) struct Panel {
    field: Entity<TextInput>,
    scroll: ScrollHandle,
    /// The row the arrows chose; Return takes it, else the first.
    chosen: Option<usize>,
    current: String,
    system: String,
    arrow: f32,
    handle: gpui::AnyWindowHandle,
}

impl Panel {
    fn options(&self, cx: &App) -> impl Iterator<Item = (&'static str, &str)> {
        let query = self.field.read(cx).text().trim().to_lowercase();
        std::iter::once(("", self.system.as_str()))
            .chain(LANGUAGES.iter().copied())
            .filter(move |(code, name)| strings::matches_language(code, name, &query))
    }

    /// The field's arrows go through the list, from the current language at first.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.field.read(cx).has_marked_text() {
            return;
        }
        cx.stop_propagation();
        let from = self.chosen.or_else(|| self.options(cx).position(|(code, _)| code == self.current));
        let count = self.options(cx).count();
        self.chosen = adjacent(from, count, down);
        if let Some(index) = self.chosen {
            self.scroll.scroll_to_item(index);
        }
        cx.notify();
    }

    fn choose(&self, code: &str, window: &mut Window, cx: &mut App) {
        prefs::set_text(PREFERENCE, (!code.is_empty()).then_some(code));
        #[cfg(target_os = "macos")]
        if code.is_empty() {
            prefs::set_text("AppleLanguages", None);
        } else {
            openarc_native::set_defaults_strings("AppleLanguages", &[code.to_owned()]);
        }
        strings::apply_language(code);
        self.handle.update(cx, |_, window, _| window.set_window_title(&super::Pane::General.title())).ok();
        window.remove_window();
        cx.refresh_windows();
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let search_icon = symbols::symbol("magnifyingglass", 13., Weight::Regular);
        let search = div()
            .id("language-filter")
            .role(Role::TextInput)
            .accessibility_id("browser.settings.language-filter")
            .aria_label(t("browser.settings.search"))
            .aria_value(self.field.read(cx).text().to_owned())
            .flex_none()
            .h(px(26.))
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .bg(colors.search_fill)
            .border_2()
            .border_color(theme::accent_color())
            .rounded_full()
            .child(
                svg()
                    .path(search_icon.path)
                    .w(search_icon.size.width)
                    .h(search_icon.size.height)
                    .text_color(colors.secondary),
            )
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(self.field.clone()))
            .children(crate::ui::search_clear::button(
                "browser.settings.language-filter-clear",
                &self.field,
                colors.secondary,
                colors.label,
                cx,
            ));
        let mut list = div()
            .id("language-results")
            .flex_1()
            .min_h_0()
            .rounded(px(8.))
            .bg(colors.field_fill)
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        for (index, (code, name)) in self.options(cx).enumerate() {
            let chosen = self.chosen == Some(index);
            let id: SharedString = format!("browser.settings.language.{code}").into();
            let check = symbols::symbol("checkmark", 12., Weight::Bold);
            let row = div()
                .id(id.clone())
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(name.to_owned())
                .aria_selected(chosen)
                .h(px(ROW_HEIGHT))
                .rounded(px(5.))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .when(chosen, |row| row.bg(colors.control_fill_pressed))
                .hover(|style| style.bg(colors.control_fill_pressed))
                .child(div().w(px(14.)).flex().justify_center().when(code == self.current, |slot| {
                    slot.child(
                        svg()
                            .path(check.path)
                            .w(check.size.width)
                            .h(check.size.height)
                            .text_color(theme::accent_color()),
                    )
                }))
                .child(name.to_owned())
                .on_click(cx.listener(move |panel, _, window, cx| panel.choose(code, window, cx)));
            list = list.child(row);
        }
        div()
            .size_full()
            .pt(px(self.arrow))
            .font_family(theme::ui_font_family())
            .text_color(colors.label)
            .text_size(px(13.))
            .capture_action(cx.listener(|panel, _: &MoveUp, _, cx| panel.step(false, cx)))
            .capture_action(cx.listener(|panel, _: &MoveDown, _, cx| panel.step(true, cx)))
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(10.))
                    .when(!platform::POPOVER_MATERIAL, |card| {
                        card.bg(colors.window).rounded(platform::popup_card_corner(px(12.)))
                    })
                    .child(search)
                    .child(list),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_popover_tracks_the_button_and_stays_on_screen() {
        let screen = Bounds::new(point(px(-1000.), px(20.)), size(px(1000.), px(800.)));
        let mut button = Bounds::new(point(px(-600.), px(90.)), size(px(100.), px(24.)));
        let (below, _) = placement(button, screen);
        assert_eq!(below.center().x, button.center().x);
        assert!(below.top() > button.bottom());
        button.origin = point(px(-110.), px(740.));
        let (above, _) = placement(button, screen);
        assert!(above.bottom() < button.top());
        assert!(above.right() < screen.right());
    }
}
