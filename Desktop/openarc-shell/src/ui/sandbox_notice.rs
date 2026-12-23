//! Linux: the window that shows instead of the browser when AppArmor stops Chrome's sandbox ([`crate::sandbox`]), for
//! a start without a terminal: what to run, with Copy. The window stays after Copy, since on X11 and Wayland what an
//! app copied goes when it quits.

use gpui::{
    AppContext as _, Bounds, ClipboardItem, Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, TitlebarOptions, Window,
    WindowAppearance, WindowBounds, WindowOptions, div, px, size,
};

use super::{
    dialogs::card::{
        FIELD_INSET, FIELD_RADIUS, INSET, Look, MESSAGE_BUTTONS, Role, TEXT_LINE, TEXT_SIZE, TITLE_LINE, TITLE_MESSAGE,
        TITLE_SIZE,
    },
    settings::t,
};

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 360.;

/// Shows the notice until it is closed.
pub(crate) fn run(command: String) {
    gpui_platform::application().with_assets(super::assets::Assets).run(move |cx| {
        super::install(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("OpenArc".into()), ..TitlebarOptions::default() }),
            is_resizable: false,
            is_minimizable: false,
            app_id: Some(super::APP_ID.into()),
            ..WindowOptions::default()
        };
        let opened = cx.open_window_sync(options, |window, cx| {
            window.on_window_should_close(cx, |_, cx| {
                cx.quit();
                true
            });
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|_| Notice { command, copied: false, focus })
        });
        if let Err(error) = opened {
            log::error!("cannot show the sandbox notice: {error:#}");
            cx.quit();
        }
        cx.activate(true);
    });
}

struct Notice {
    command: String,
    copied: bool,
    focus: FocusHandle,
}

impl Notice {
    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.command.clone()));
        self.copied = true;
        cx.notify();
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark));
        let copy = t(if self.copied { "browser.instant_answer.copied" } else { "browser.menu.copy" });
        div()
            .id("sandbox-notice")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                "enter" => this.copy(cx),
                "escape" => cx.quit(),
                _ => {}
            }))
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(look.background)
            .font_family(super::theme::ui_font_family())
            .child(
                div()
                    .px(px(INSET))
                    .pt(px(INSET))
                    .flex()
                    .flex_col()
                    .gap(px(TITLE_MESSAGE))
                    .child(
                        div()
                            .text_size(px(TITLE_SIZE))
                            .line_height(px(TITLE_LINE))
                            .font_weight(FontWeight::BOLD)
                            .text_color(look.title)
                            .child(t("browser.sandbox_notice.title")),
                    )
                    .child(
                        div()
                            .text_size(px(TEXT_SIZE))
                            .line_height(px(TEXT_LINE))
                            .text_color(look.message)
                            .child(t("browser.sandbox_notice.message")),
                    )
                    .child(
                        div()
                            .p(px(FIELD_INSET))
                            .rounded(px(FIELD_RADIUS))
                            .bg(look.field_fill)
                            .border_1()
                            .border_color(look.field_border)
                            .font_family(super::easel_editor::MONO_FAMILY)
                            .text_size(px(12.))
                            .line_height(px(TEXT_LINE))
                            .text_color(look.title)
                            .child(self.command.clone()),
                    ),
            )
            .child(
                look.footer()
                    .mt(px(MESSAGE_BUTTONS))
                    .child(
                        look.button("sandbox-quit", &t("browser.settings.quit_warning.quit"), Role::Cancel, true)
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    )
                    .child(
                        look.button("sandbox-copy", &copy, Role::Default, true)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                    ),
            )
    }
}
