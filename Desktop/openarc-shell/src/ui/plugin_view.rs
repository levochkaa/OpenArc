//! A plugin command's view (docs/plugins.md), as the Mac app's `BrowserPluginViewPanel` draws it: a utility panel per
//! plugin and view over the browser window, with OpenArc's own controls for the node tree the core checked. The
//! plugin never draws: an action goes back to it as its handler id, with the form's values, and it answers with the
//! tree to show next.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Global, IntoElement, Render,
    ScrollHandle, SharedString, Subscription, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions, div,
    point, prelude::*, px, size, svg,
};
use openarc_core::plugins::CorePluginNode;
use serde_json::{Map, Value, json};

use super::{
    settings::controls::{self, Colors},
    symbols::{Weight, symbol},
    text_input::TextInput,
    theme,
};

/// The panel's content size, and how far below the browser window's top it opens: 80 pt for its frame, less the
/// 8 pt the utility panel's title bar gives back to the content after GPUI placed it.
const WIDTH: f32 = 420.;
const HEIGHT: f32 = 460.;
const TOP: f32 = 72.;
/// The stack's spacing and insets.
const SPACING: f32 = 6.;
const INSET: f32 = 12.;
/// A form's text field's width, and the widest a detail's text runs.
const FIELD_WIDTH: f32 = 380.;
const DETAIL_WIDTH: f32 = 390.;

/// The open panels, by `plugin/view`.
#[derive(Default)]
struct PluginViews(HashMap<String, WindowHandle<PluginView>>);

impl Global for PluginViews {}

fn key(plugin: &str, view: &str) -> String {
    format!("{plugin}/{view}")
}

pub struct PluginView {
    plugin: String,
    view: String,
    node: CorePluginNode,
    /// What went wrong asking the plugin, under the view.
    problem: Option<String>,
    fields: HashMap<String, Entity<TextInput>>,
    toggles: HashMap<String, bool>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// Shows the view in its own panel per plugin and view, over the front browser window, which it then moves and
/// orders with; an open one takes the new tree.
pub fn show(plugin: &str, view: &str, title: &str, node: CorePluginNode, cx: &mut App) {
    let key = key(plugin, view);
    if let Some(handle) = cx.try_global::<PluginViews>().and_then(|views| views.0.get(&key).copied())
        && handle.update(cx, |panel, _, cx| panel.update_node(node.clone(), cx)).is_ok()
    {
        return;
    }
    let front = crate::ui::window::windows::agent_windows(cx).into_iter().next();
    let placed = front.and_then(|front| {
        front
            .update(cx, |_, window, _| {
                let frame = window.bounds();
                let origin = point(frame.center().x - px(WIDTH / 2.), frame.top() + px(TOP));
                (gpui::Bounds::new(origin, size(px(WIDTH), px(HEIGHT))), crate::platform::native_view(window))
            })
            .ok()
    });
    let bounds =
        placed.map_or_else(|| gpui::Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx), |(bounds, _)| bounds);
    let parent = placed.and_then(|(_, parent)| parent);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(title.to_owned().into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        // The browser window stays the key one, with its menus; the panel takes keys once a field is clicked.
        focus: false,
        show: true,
        is_minimizable: false,
        ..WindowOptions::default()
    };
    let (plugin, view) = (plugin.to_owned(), view.to_owned());
    let opened = cx.open_window_sync(options, move |window, cx| {
        crate::platform::make_utility_panel(window);
        if let Some(parent) = parent {
            crate::platform::attach_child_window(parent, window);
        }
        cx.new(|cx| {
            let mut panel = PluginView {
                plugin,
                view,
                node: node.clone(),
                problem: None,
                fields: HashMap::new(),
                toggles: HashMap::new(),
                scroll: ScrollHandle::new(),
                _subscriptions: Vec::new(),
            };
            panel.update_node(node, cx);
            panel
        })
    });
    match opened {
        Ok(handle) => {
            if !cx.has_global::<PluginViews>() {
                cx.set_global(PluginViews::default());
            }
            cx.global_mut::<PluginViews>().0.insert(key, handle);
        }
        Err(error) => log::error!("no window for the plugin's view: {error:#}"),
    }
}

/// The plugin asked to draw the view again (`ui.refresh`).
pub fn refresh(plugin: &str, view: &str, cx: &mut App) {
    let Some(handle) = cx.try_global::<PluginViews>().and_then(|views| views.0.get(&key(plugin, view)).copied()) else {
        return;
    };
    handle.update(cx, |panel, _, cx| panel.rerender(None, None, cx)).ok();
}

/// The plugins with a view open.
pub fn open_plugins(cx: &App) -> Vec<String> {
    cx.try_global::<PluginViews>()
        .map(|views| views.0.keys().filter_map(|key| key.split('/').next().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// A plugin turned off: its views go.
pub fn close(plugin: &str, cx: &mut App) {
    if !cx.has_global::<PluginViews>() {
        return;
    }
    let views = cx.global_mut::<PluginViews>();
    let closing: Vec<String> = views.0.keys().filter(|key| key.split('/').next() == Some(plugin)).cloned().collect();
    let handles: Vec<WindowHandle<PluginView>> = closing.iter().filter_map(|key| views.0.remove(key)).collect();
    for handle in handles {
        handle.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

impl PluginView {
    fn update_node(&mut self, node: CorePluginNode, cx: &mut Context<Self>) {
        self.fields.clear();
        self.toggles.clear();
        self._subscriptions.clear();
        self.problem = None;
        self.add_fields(&node, cx);
        self.node = node;
        cx.notify();
    }

    /// A text field per `TextField` node and the state of each `Toggle`, by the node's id or title.
    fn add_fields(&mut self, node: &CorePluginNode, cx: &mut Context<Self>) {
        let id = node.id.clone().unwrap_or_else(|| node.title.clone());
        match node.kind.as_str() {
            "TextField" => {
                let (placeholder, value) = (node.placeholder.clone(), node.value.clone());
                let named = (format!("browser.plugin-view.{id}"), node.title.clone());
                let field = cx.new(|cx| {
                    let mut field = TextInput::new(placeholder, cx);
                    field.set_text(value, false, cx);
                    field.name(named.0, named.1);
                    field.truncates = true;
                    field
                });
                self.fields.insert(id, field);
            }
            "Toggle" => {
                self.toggles.insert(id, node.on);
            }
            _ => {}
        }
        for child in &node.children {
            self.add_fields(child, cx);
        }
    }

    /// Asks the plugin for the view again, after running `handler` with `args`.
    fn rerender(&mut self, handler: Option<String>, args: Option<Value>, cx: &mut Context<Self>) {
        let (plugin, view) = (self.plugin.clone(), self.view.clone());
        cx.spawn(async move |this, cx| {
            let answer = crate::plugins::render(&plugin, &view, handler, args, json!({}), cx).await;
            this.update(cx, |panel, cx| match answer {
                Ok(node) => panel.update_node(node, cx),
                Err(problem) => {
                    panel.problem = Some(problem);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn values(&self, cx: &App) -> Value {
        let mut values = Map::new();
        for (id, field) in &self.fields {
            values.insert(id.clone(), field.read(cx).text().to_owned().into());
        }
        for (id, on) in &self.toggles {
            values.insert(id.clone(), (*on).into());
        }
        values.into()
    }

    /// An action: its address opens in a new tab, its text goes to the clipboard, or its handler runs in the plugin.
    fn perform(&mut self, action: &CorePluginNode, with_values: bool, cx: &mut Context<Self>) {
        if let Some(url) = &action.open_url {
            crate::ui::window::windows::open_url_as_tab(url, cx);
        } else if let Some(text) = &action.copy_text {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        } else if let Some(handler) = &action.handler {
            let args = with_values.then(|| self.values(cx));
            self.rerender(Some(handler.clone()), args, cx);
        }
    }

    /// An action's button; `place` tells apart actions of one title in one row or panel.
    fn button(
        &self,
        place: usize,
        action: &CorePluginNode,
        with_values: bool,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if action.title.is_empty() {
            crate::ui::settings::t("browser.plugins.action.run")
        } else {
            action.title.clone()
        };
        let id =
            SharedString::from(format!("browser.plugin.action.{}", action.handler.clone().unwrap_or(title.clone())));
        let icon = action.icon.clone();
        let action = action.clone();
        let entity = cx.entity().downgrade();
        small_button(place, id, icon.as_deref(), title, colors, move |_, cx| {
            entity.update(cx, |panel, cx| panel.perform(&action, with_values, cx)).ok();
        })
        .into_any_element()
    }

    /// Adds `node`'s controls to `rows`, as the AppKit panel's stack takes them.
    fn add(&self, node: &CorePluginNode, rows: &mut Vec<AnyElement>, colors: &Colors, cx: &mut Context<Self>) {
        match node.kind.as_str() {
            "List" | "Section" => {
                if !node.title.is_empty() {
                    let list = node.kind == "List";
                    rows.push(
                        label(
                            node.title.clone(),
                            if list { 13. } else { 11. },
                            FontWeight::SEMIBOLD,
                            if list { colors.label } else { colors.secondary },
                        )
                        .into_any_element(),
                    );
                }
                for child in &node.children {
                    self.add(child, rows, colors, cx);
                }
            }
            "Item" => {
                let icon = node.icon.as_deref().map(|name| {
                    // An image view's symbol at its default size (13 pt) and tint (the secondary label's), never
                    // squeezed by a long title beside it.
                    let glyph = symbol(name, 13., Weight::Regular);
                    svg()
                        .path(glyph.path)
                        .flex_none()
                        .w(glyph.size.width)
                        .h(glyph.size.height)
                        .text_color(colors.secondary)
                });
                let texts = div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .min_w_0()
                    .child(item_label(node.title.clone(), 13., colors.label))
                    .when(!node.subtitle.is_empty(), |texts| {
                        texts.child(item_label(node.subtitle.clone(), 11., colors.secondary))
                    });
                let buttons: Vec<AnyElement> = node
                    .children
                    .iter()
                    .filter(|panel| panel.kind == "ActionPanel")
                    .flat_map(|panel| panel.children.iter().filter(|action| action.kind == "Action"))
                    .enumerate()
                    .map(|(place, action)| self.button(place, action, false, colors, cx))
                    .collect();
                rows.push(
                    div()
                        // By its place, not its title: two tabs of one title are two rows.
                        .id(("browser.plugin.item", rows.len()))
                        .role(gpui::Role::Row)
                        .aria_label(node.title.clone())
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        // A row keeps the stack's insets on both sides: a long title or subtitle is cut short.
                        .max_w_full()
                        .children(icon)
                        .child(texts)
                        .children(buttons)
                        .into_any_element(),
                );
            }
            "Detail" => {
                rows.push(
                    div()
                        .max_w(px(DETAIL_WIDTH))
                        .text_size(px(13.))
                        .line_height(px(controls::line_height(13.)))
                        .text_color(colors.label)
                        .child(inline_markdown(&node.text))
                        .into_any_element(),
                );
                for child in node.children.iter().filter(|child| child.kind == "ActionPanel") {
                    self.add(child, rows, colors, cx);
                }
            }
            "Form" => {
                for child in node.children.iter().filter(|child| child.kind != "ActionPanel") {
                    self.add(child, rows, colors, cx);
                }
                for panel in node.children.iter().filter(|child| child.kind == "ActionPanel") {
                    for action in panel.children.iter().filter(|action| action.kind == "Action") {
                        rows.push(self.button(rows.len(), action, true, colors, cx));
                    }
                }
            }
            "TextField" => {
                rows.push(label(node.title.clone(), 11., FontWeight::NORMAL, colors.secondary).into_any_element());
                let id = node.id.clone().unwrap_or_else(|| node.title.clone());
                if let Some(field) = self.fields.get(&id) {
                    field.update(cx, |field, _| {
                        field.text_color = colors.label.into();
                        field.placeholder_color = colors.tertiary.into();
                        field.cursor_color = theme::accent_color();
                    });
                    rows.push(
                        div()
                            .w(px(FIELD_WIDTH))
                            .h(px(22.))
                            .px(px(4.))
                            .flex()
                            .items_center()
                            .bg(colors.field_fill)
                            .border_1()
                            .border_color(colors.field_stroke)
                            .rounded(px(5.))
                            .text_size(px(13.))
                            .child(field.clone())
                            .into_any_element(),
                    );
                }
            }
            "Toggle" => {
                let id = node.id.clone().unwrap_or_else(|| node.title.clone());
                let on = self.toggles.get(&id).copied().unwrap_or(node.on);
                let entity = cx.entity().downgrade();
                rows.push(
                    checkbox(SharedString::from(format!("browser.plugin.toggle.{id}")), node.title.clone(), on, colors)
                        .on_click(move |_: &ClickEvent, _, cx| {
                            entity
                                .update(cx, |panel, cx| {
                                    panel.toggles.insert(id.clone(), !on);
                                    cx.notify();
                                })
                                .ok();
                        })
                        .into_any_element(),
                );
            }
            "ActionPanel" => {
                let buttons: Vec<AnyElement> = node
                    .children
                    .iter()
                    .filter(|action| action.kind == "Action")
                    .enumerate()
                    .map(|(place, action)| self.button(place, action, false, colors, cx))
                    .collect();
                rows.push(
                    div()
                        .id(("browser.plugin.actions", rows.len()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .children(buttons)
                        .into_any_element(),
                );
            }
            "Action" => rows.push(self.button(rows.len(), node, false, colors, cx)),
            _ => rows.push(
                div()
                    .max_w_full()
                    .text_size(px(13.))
                    .line_height(px(controls::line_height(13.)))
                    .text_color(colors.label)
                    .child(node.text.clone())
                    .into_any_element(),
            ),
        }
    }
}

impl Render for PluginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let mut rows = Vec::new();
        let node = self.node.clone();
        self.add(&node, &mut rows, &colors, cx);
        if let Some(problem) = &self.problem {
            rows.push(label(problem.clone(), 12., FontWeight::NORMAL, colors.error).into_any_element());
        }
        div()
            .id(SharedString::from(format!("browser.plugin.view.{}.{}", self.plugin, self.view)))
            .accessibility_id(SharedString::from(format!("browser.plugin.view.{}.{}", self.plugin, self.view)))
            .size_full()
            .bg(colors.window)
            .font_family(theme::ui_font_family())
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(div().w_full().flex().flex_col().items_start().gap(px(SPACING)).p(px(INSET)).children(rows))
    }
}

/// A label in the system font, one line, clipped where it runs out of room as `NSTextField(labelWithString:)` is.
fn label(text: impl Into<SharedString>, size: f32, weight: FontWeight, color: gpui::Rgba) -> gpui::Div {
    controls::text(text, size, weight, color).whitespace_nowrap().overflow_hidden().max_w_full()
}

/// Leave the action buttons at their natural widths. Only the item text can shrink.
fn item_label(text: String, size: f32, color: gpui::Rgba) -> gpui::Div {
    controls::text(text, size, FontWeight::NORMAL, color).min_w_0().max_w_full().truncate()
}

/// The inline Markdown a detail shows (`**bold**`, `*italic*`, `` `code` ``), the marks taken out: GPUI's text runs
/// style a whole line, so the text keeps its words.
fn inline_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '*' | '_' | '`' => {}
            '\\' => out.extend(characters.next()),
            _ => out.push(character),
        }
    }
    out
}

/// AppKit's small rounded push button (`.rounded`, `.small`), with its symbol before its title.
fn small_button(
    place: usize,
    id: SharedString,
    icon: Option<&str>,
    title: String,
    colors: &Colors,
    press: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let icon = icon.map(|name| {
        let glyph = symbol(name, 11., Weight::Regular);
        svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(colors.label)
    });
    let pressed = colors.control_fill_pressed;
    div()
        .id((id.clone(), place))
        .role(gpui::Role::Button)
        .accessibility_id(id)
        .aria_label(SharedString::from(title.clone()))
        .flex_none()
        .h(px(20.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(colors.control_fill)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(colors.label)
        .whitespace_nowrap()
        .children(icon)
        .child(title)
        .active(move |style| style.bg(pressed))
        .on_click(move |_: &ClickEvent, window, cx| press(window, cx))
}

/// A checkbox with its title, as `NSButton(checkboxWithTitle:)` draws it.
fn checkbox(id: SharedString, title: String, on: bool, colors: &Colors) -> gpui::Stateful<gpui::Div> {
    let check = symbol("checkmark", 9., Weight::Bold);
    let accent = theme::accent_color();
    div()
        .id(id.clone())
        .role(gpui::Role::CheckBox)
        .accessibility_id(id)
        .aria_label(SharedString::from(title.clone()))
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .size(px(14.))
                .rounded(px(3.5))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |box_| box_.bg(accent))
                .when(!on, |box_| box_.bg(colors.field_fill).border_1().border_color(colors.field_stroke))
                .when(on, |box_| {
                    box_.child(
                        svg().path(check.path).w(check.size.width).h(check.size.height).text_color(gpui::white()),
                    )
                }),
        )
        .child(controls::text(title, 13., FontWeight::NORMAL, colors.label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_labels_show_a_tail_ellipsis_when_the_actions_leave_too_little_room() {
        for (text, size) in [("A long article title", 13.), ("https://example.test/article", 11.)] {
            let mut field = item_label(text.into(), size, gpui::rgb(0));
            let style = field.text_style();
            assert_eq!(style.white_space, Some(gpui::WhiteSpace::Nowrap));
            assert!(matches!(&style.text_overflow, Some(gpui::TextOverflow::Truncate(mark)) if mark.as_ref() == "…"));
        }
    }

    #[test]
    fn a_detail_shows_its_words_without_the_marks() {
        assert_eq!(inline_markdown("**Bold** and *it* `code` \\*star"), "Bold and it code *star");
    }
}
