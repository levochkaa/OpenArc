//! Help ▸ Troubleshooting ▸ Open Task Manager: the app's processes with their memory and CPU, refreshed every
//! 1.5 s, and End Process for one of them, as the AppKit interface's `BrowserTaskManagerWindow` lists them in a
//! 620 × 420 pt window. A renderer shows by the titles of the tabs it holds, the engine's other helpers by their
//! process names.

use std::{collections::HashMap, time::Duration};

use gpui::{
    App, AppContext as _, Bounds, Context, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, Render,
    Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Task, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, actions, div, point, prelude::FluentBuilder, px, size,
};
use openarc_native::processes::{self, Usage};

use super::settings::{controls, controls::Colors, t, tf};
use crate::ui::{
    theme,
    window::{CloseTab, CloseWindow},
};

actions!(openarc, [OpenTaskManager]);

const WIDTH: f32 = 620.;
/// The content under the title bar.
const HEIGHT: f32 = 420.;
/// The title bar of a titled window.
const TITLE_BAR: f32 = 32.;
const ROW_HEIGHT: f32 = 24.;
const HEADER_HEIGHT: f32 = 28.;
/// The columns' widths as the table spreads them over the window: Task, Memory and CPU; Process ID takes the rest.
const COLUMNS: [f32; 3] = [364., 107., 77.];

#[derive(Default)]
struct OpenWindow(Option<WindowHandle<TaskManager>>);

impl Global for OpenWindow {}

pub fn install(cx: &mut App) {
    cx.on_action(|_: &OpenTaskManager, cx| cx.defer(open));
}

fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let display = crate::ui::front_display(cx);
    let visible = display
        .as_ref()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.))));
    // A window with a title bar takes its content's size.
    let window_size = size(px(WIDTH), px(HEIGHT));
    // On whole points, as `NSWindow.center` places it.
    let framed = size(window_size.width, window_size.height + px(TITLE_BAR));
    let origin = crate::ui::window::windows::centered_in(visible, framed).origin;
    let title = t("browser.task_manager.title");
    let options = WindowOptions {
        display_id: display.map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, window_size))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_minimizable: false,
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    match cx.open_window_sync(options, |window, cx| {
        window.on_window_should_close(cx, |_, cx| {
            cx.set_global(OpenWindow(None));
            true
        });
        cx.new(|cx| TaskManager::new(window, cx))
    }) {
        Ok(handle) => cx.set_global(OpenWindow(Some(handle))),
        Err(error) => log::error!("cannot open the task manager: {error:#}"),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    pid: i32,
    title: String,
    memory_bytes: u64,
    cpu_percent: f64,
}

struct TaskManager {
    rows: Vec<Row>,
    selected: Option<i32>,
    previous: HashMap<i32, Usage>,
    previous_at: crate::clock::Instant,
    _refresh: Task<()>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl TaskManager {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        let mut manager = Self {
            rows: Vec::new(),
            selected: None,
            previous: HashMap::new(),
            previous_at: crate::clock::Instant::now(),
            _refresh: refresh,
            _subscriptions: vec![
                cx.observe_window_activation(window, |_, _, cx| cx.notify()),
                cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            ],
        };
        manager.refresh(cx);
        manager
    }

    /// Samples every process of the app: the app first under "Browser", a renderer by its tabs, other helpers by
    /// name, most memory first.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let own = processes::own_id();
        let now = crate::clock::Instant::now();
        let elapsed = now.duration_since(self.previous_at).as_secs_f64();
        let mut next = HashMap::new();
        let mut rows = Vec::new();
        let tabs = crate::ui::window::windows::renderer_tabs(cx);
        for pid in std::iter::once(own).chain(processes::children(own)) {
            let Some(usage) = processes::usage(pid) else { continue };
            next.insert(pid, usage);
            // A renderer goes by the tabs it shows, other helpers by their names.
            let title = if pid == own {
                t("browser.task_manager.browser")
            } else {
                u32::try_from(pid)
                    .ok()
                    .and_then(|pid| tabs.get(&pid))
                    .map(|titles| titles.join(", "))
                    .unwrap_or_else(|| processes::name(pid))
            };
            rows.push(Row {
                pid,
                title,
                memory_bytes: usage.memory_bytes,
                cpu_percent: processes::cpu_percent(self.previous.get(&pid).copied(), usage, elapsed),
            });
        }
        rows.sort_by(|left, right| right.memory_bytes.cmp(&left.memory_bytes));
        self.previous = next;
        self.previous_at = now;
        self.rows = rows;
        cx.notify();
    }
}

/// `ByteCountFormatter` in its memory style: binary units, kilobytes whole, megabytes to a tenth, gigabytes to a
/// hundredth, without the fraction's trailing zeros ("7 MB", "1.5 GB").
fn memory(bytes: u64) -> String {
    let bytes = bytes as f64;
    const KB: f64 = 1024.;
    if bytes < KB {
        format!("{bytes} bytes")
    } else if bytes < KB * KB {
        tf("browser.bytes.kilobytes", &[&format!("{:.0}", bytes / KB)])
    } else if bytes < KB * KB * KB {
        tf("browser.bytes.megabytes", &[&crate::ui::downloads::trimmed(format!("{:.1}", bytes / (KB * KB)))])
    } else {
        tf("browser.bytes.gigabytes", &[&crate::ui::downloads::trimmed(format!("{:.2}", bytes / (KB * KB * KB)))])
    }
}

impl Render for TaskManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        // The table's colors as it draws them in this window: its background (the window's, under a title bar that
        // is not transparent), the alternate rows, the header's title color, its line and the dividers between its
        // titles.
        let white = |alpha: f32| Rgba { r: 1., g: 1., b: 1., a: alpha };
        let black = |alpha: f32| Rgba { r: 0., g: 0., b: 0., a: alpha };
        let background = colors.toolbar;
        let (stripe, selection, header_text, header_line, divider) = if colors.dark {
            (
                Rgba { r: 38. / 255., g: 38. / 255., b: 38. / 255., a: 1. },
                white(0.1),
                white(1.),
                white(0.21),
                white(0.158),
            )
        } else {
            (black(0.03), black(0.08), black(0.85), black(0.1), black(0.1))
        };
        let selection_text = colors.label;
        let selection = if colors.active { Rgba::from(theme::accent_color()) } else { selection };
        let selection_text = if colors.active { Rgba { r: 1., g: 1., b: 1., a: 1. } } else { selection_text };
        let cell = |text: String, column: usize, color: Rgba, weight: FontWeight, size: f32| {
            let width = COLUMNS.get(column).copied();
            // A cell keeps half the table's 17 pt between columns on its trailing side; the last column runs on to
            // the window's edge.
            div()
                .when_some(width, |cell, width| cell.w(px(width)).flex_none())
                .when(width.is_none(), |cell| cell.flex_1())
                .pl(px(if column == 0 { 18. } else { 11. }))
                .pr(px(if width.is_some() { 8.5 } else { 4. }))
                .text_size(px(size))
                .line_height(px(16.))
                .font_weight(weight)
                .text_color(color)
                .truncate()
                .child(text)
        };
        let titles = [
            t("browser.task_manager.task"),
            t("browser.task_manager.memory"),
            t("browser.task_manager.cpu"),
            t("browser.task_manager.process_id"),
        ];
        // The header's titles in the system's 11 pt, a 16 pt divider before each but the first.
        let header = div()
            .h(px(HEADER_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(header_line)
            .children(titles.into_iter().enumerate().map(|(index, title)| {
                // The header sets its titles half a point lower than the middle.
                cell(title, index, header_text, FontWeight::NORMAL, 11.).pt(px(1.)).relative().when(index > 0, |cell| {
                    cell.child(div().absolute().left(px(0.)).top(px(6.)).w(px(1.)).h(px(16.)).bg(divider))
                })
            }));
        let rows = self.rows.iter().enumerate().map(|(index, row)| {
            let selected = self.selected == Some(row.pid);
            let text = if selected { selection_text } else { colors.label };
            let pid = row.pid;
            div()
                .id(SharedString::from(format!("browser.task-manager.row.{pid}")))
                .role(Role::Row)
                .h(px(ROW_HEIGHT))
                .flex()
                .flex_row()
                .items_center()
                .when(index % 2 == 1 && !selected, |row| row.bg(stripe))
                .when(selected, |row| row.bg(selection))
                // A row's labels set their text a point lower than the middle.
                .child(cell(row.title.clone(), 0, text, FontWeight::NORMAL, 13.).pt(px(2.)))
                .child(cell(memory(row.memory_bytes), 1, text, FontWeight::NORMAL, 13.).pt(px(2.)))
                .child(cell(format!("{:.1}", row.cpu_percent), 2, text, FontWeight::NORMAL, 13.).pt(px(2.)))
                .child(cell(row.pid.to_string(), 3, text, FontWeight::NORMAL, 13.).pt(px(2.)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(pid);
                    cx.notify();
                }))
        });
        let can_end = self.selected.is_some_and(|pid| pid != processes::own_id());
        let selected = self.selected;
        let end = controls::button(
            "browser.task-manager.end-process",
            t("browser.task_manager.end_process"),
            can_end,
            &colors,
            move |_, _| {
                if let Some(pid) = selected {
                    processes::end(pid);
                }
            },
        );
        div()
            .id("browser.task-manager")
            .on_action(|_: &CloseTab, window, cx| crate::platform::perform_close(window, cx))
            .on_action(|_: &CloseWindow, window, cx| crate::platform::perform_close(window, cx))
            .size_full()
            .bg(background)
            .font_family(theme::ui_font_family())
            .flex()
            .flex_col()
            .child(
                div()
                    .id("browser.task-manager.list")
                    .role(Role::Table)
                    .flex_1()
                    .overflow_y_scroll()
                    .bg(background)
                    .child(header)
                    .children(rows),
            )
            .child(div().flex().flex_row().justify_end().pt(px(10.)).pb(px(10.)).pr(px(12.)).child(end))
    }
}

#[cfg(test)]
mod tests {
    use super::memory;

    #[test]
    fn shows_memory_as_the_system_does() {
        assert_eq!(memory(512), "512 bytes");
        assert_eq!(memory(300 * 1024), "300 KB");
        assert_eq!(memory(45 * 1024 * 1024 + 200 * 1024), "45.2 MB");
        assert_eq!(memory(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(memory(1024 * 1024 * 1024), "1 GB");
        assert_eq!(memory(7 * 1024 * 1024 + 1000), "7 MB");
        assert_eq!(memory(11 * 1024 * 1024), "11 MB");
    }
}
