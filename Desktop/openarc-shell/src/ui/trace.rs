//! Help > Troubleshooting > Record Trace. Only the running Chromium engine can record.
use super::{
    code_editor::CodeEditor,
    settings::{
        controls::{self, Colors},
        t, tf,
    },
};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FontWeight, Global, MenuItem, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, actions, div, prelude::*, px, size,
};

actions!(openarc, [RecordTrace]);
const DURATIONS: [i32; 4] = [5, 15, 30, 60];

fn available() -> bool {
    crate::engine::engines().is_some_and(|engines| engines.active() == crate::engine::EngineKind::Chrome)
}

pub(super) fn menu_item() -> MenuItem {
    if available() {
        MenuItem::action(t("browser.menu.record_trace"), RecordTrace)
    } else {
        super::app_menu::unavailable("browser.menu.record_trace")
    }
}

pub(super) fn install(cx: &mut App) {
    cx.on_action(|_: &RecordTrace, cx| cx.defer(open));
}

struct Recorder {
    duration: usize,
    issue: Entity<CodeEditor>,
    recording: bool,
    failed: bool,
}
struct Panel(WindowHandle<Recorder>);
impl Global for Panel {}

fn open(cx: &mut App) {
    if !available() {
        return;
    }
    if let Some(handle) = cx.try_global::<Panel>().map(|panel| panel.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let display = super::front_display(cx);
    let size = size(px(426.), px(386.));
    let bounds = display
        .as_ref()
        .map(|screen| WindowBounds::Windowed(super::window::windows::centered_in(screen.visible_bounds(), size)))
        .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size, cx)));
    let options = WindowOptions {
        display_id: display.map(|screen| screen.id()),
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(t("browser.menu.record_trace").trim_end_matches('…').to_owned().into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    if let Ok(handle) = cx.open_window_sync(options, |window, cx| {
        let issue = cx.new(|cx| {
            let mut editor = CodeEditor::new("", 13., (8., 6.), window, cx);
            editor.font_family = Some(super::theme::ui_font_family().into());
            editor.accessibility = Some(("browser.trace.issue".into(), t("browser.trace.issue").into()));
            editor
        });
        cx.new(|cx| {
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
            Recorder { duration: 0, issue, recording: false, failed: false }
        })
    }) {
        cx.set_global(Panel(handle));
    }
}

impl Recorder {
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording || !available() {
            return;
        }
        let directory = crate::session::runtime_suffix(crate::launch::args())
            .map(|suffix| std::env::temp_dir().join(format!("OpenArc-Trace-{suffix}")));
        if let Some(path) = &directory
            && std::fs::create_dir_all(path).is_err()
        {
            return;
        }
        let (send, recv) = async_channel::bounded(1);
        openarc_chrome::record_trace(
            DURATIONS[self.duration],
            self.issue.read(cx).text(),
            directory.as_ref().and_then(|p| p.to_str()),
            move |saved| {
                send.try_send(saved).ok();
            },
        );
        self.recording = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = recv.recv().await == Ok(true);
            this.update_in(cx, |this, window, cx| {
                this.recording = false;
                if saved {
                    window.remove_window();
                } else {
                    cx.notify();
                    this.failed = true;
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Recorder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let label = |key: &str| controls::text(t(key), 13., FontWeight::MEDIUM, colors.label);
        let titles = DURATIONS.iter().map(|seconds| tf("browser.trace.seconds", &[&seconds.to_string()])).collect();
        let owner = cx.weak_entity();
        let picker = controls::popup(
            "browser.trace.duration",
            t("browser.trace.duration"),
            titles,
            Some(self.duration),
            !self.recording,
            &colors,
            window,
            move |index, _, cx| {
                owner
                    .update(cx, |view, cx| {
                        if !view.recording && index < DURATIONS.len() {
                            view.duration = index;
                            cx.notify();
                        }
                    })
                    .ok();
            },
        );
        let owner = cx.weak_entity();
        let start = controls::button(
            "browser.trace.start",
            t(if self.recording {
                "browser.trace.recording"
            } else if self.failed {
                "browser.onboarding.try_again"
            } else {
                "browser.trace.start"
            }),
            !self.recording,
            &colors,
            move |window, cx| {
                owner.update(cx, |view, cx| view.start(window, cx)).ok();
            },
        );
        self.issue.update(cx, |editor, _| {
            editor.text_color = colors.label.into();
            editor.cursor_color = colors.label.into();
        });
        div()
            .size_full()
            .bg(colors.window)
            .font_family(super::theme::ui_font_family())
            .flex()
            .flex_col()
            .p(px(20.))
            .gap(px(12.))
            .child(label("browser.trace.duration"))
            .child(div().flex().child(picker))
            .child(label("browser.trace.issue"))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(60.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(colors.field_stroke)
                    .bg(colors.field_fill)
                    .when(!self.recording, |view| view.child(self.issue.clone()))
                    .when(self.recording, |view| {
                        view.p(px(8.)).overflow_hidden().child(controls::text(
                            self.issue.read(cx).text().to_owned(),
                            13.,
                            FontWeight::NORMAL,
                            colors.secondary,
                        ))
                    }),
            )
            .child(controls::note(t("browser.trace.note"), &colors))
            .child(div().flex().justify_end().child(start))
    }
}
