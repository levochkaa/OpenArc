//! Shortcuts: every command with its shortcut, Record and Reset, under a search field, Reset All and Extension
//! Shortcuts (`configureShortcuts`). The core resolves the shortcuts from the defaults and the person's overrides
//! (`CoreShortcutTable`), as the Mac app's `BrowserShortcutStore` does, and both read the same stored overrides.

use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement, SharedString, Styled,
    Window, div, prelude::*, px, svg,
};
use openarc_core::shortcuts::{CoreCommandShortcut, CoreShortcut, CoreShortcutConflict, CoreShortcutTable};

use super::{
    SettingsWindow, controls, controls::Colors, prefs, prefs::key, refresh, shortcut_catalog::COMMANDS, t, tf,
};
use crate::ui::symbols::{self, Weight};

const COMMAND: u64 = 1 << 20;
const SHIFT: u64 = 1 << 17;
const OPTION: u64 = 1 << 19;
const CONTROL: u64 = 1 << 18;
pub(super) const ROW_HEIGHT: f32 = 36.;
const VALUE_WIDTH: f32 = 132.;
const RECORD_WIDTH: f32 = 92.;
const RESET_WIDTH: f32 = 72.;
const EXTENSION_SHORTCUTS_URL: &str = "openarc://extensions/shortcuts";

/// The keys the system keeps, and those of menu items outside the shortcut list, with the menu item each belongs to
/// (`BrowserShortcutStore.reservedShortcuts`): a command given one would leave it to that item.
fn reserved() -> Vec<(CoreShortcut, String)> {
    let shortcut = |key: &str, modifiers: u64| CoreShortcut { key_equivalent: key.to_owned(), modifiers };
    let mut reserved = vec![
        (shortcut("z", COMMAND), t("browser.menu.undo")),
        (shortcut("z", COMMAND | SHIFT), t("browser.menu.redo")),
        (shortcut("x", COMMAND), t("browser.menu.cut")),
        (shortcut("c", COMMAND), t("browser.menu.copy")),
        (shortcut("v", COMMAND), t("browser.menu.paste")),
        (shortcut("v", COMMAND | SHIFT), t("browser.menu.paste_and_match_style")),
        (shortcut("a", COMMAND), t("browser.menu.select_all")),
        (shortcut("q", COMMAND), t("browser.menu.quit_shortcut_title")),
        (shortcut("h", COMMAND), super::tf("browser.menu.hide", &["OpenArc"])),
        (shortcut("h", COMMAND | OPTION), t("browser.menu.hide_others")),
        (shortcut("m", COMMAND), t("browser.menu.minimize")),
        (shortcut("w", COMMAND | SHIFT), t("browser.web_app.close_window_action")),
        (shortcut("b", COMMAND), t("browser.menu.bold")),
        (shortcut("i", COMMAND), t("browser.menu.italic")),
        (shortcut("u", COMMAND), t("browser.menu.underline")),
        (shortcut(":", COMMAND), t("browser.menu.show_spelling")),
        (shortcut(";", COMMAND), t("browser.menu.check_document")),
        (shortcut("f", COMMAND | CONTROL), t("browser.menu.enter_full_screen")),
    ];
    // Control-1 to Control-4 go to the sidebar's first Spaces (`BrowserSpaceShortcuts`).
    for index in 1..=crate::ui::app_menu::INDEXED_SPACES {
        reserved.push((
            shortcut(&index.to_string(), CONTROL),
            super::tf("browser.space.default_title", &[&index.to_string()]),
        ));
    }
    reserved
}

fn defaults() -> Vec<CoreCommandShortcut> {
    COMMANDS
        .iter()
        .map(|(command, _, _, key, modifiers)| CoreCommandShortcut {
            command: (*command).to_owned(),
            shortcut: CoreShortcut { key_equivalent: (*key).to_owned(), modifiers: *modifiers },
        })
        .collect()
}

fn overrides() -> Vec<CoreCommandShortcut> {
    let commands = COMMANDS.iter().map(|(command, ..)| (*command).to_owned()).collect();
    prefs::data(key::SHORTCUT_OVERRIDES)
        .map(|data| openarc_core::shortcuts::overrides_read(data.into(), commands))
        .unwrap_or_default()
}

/// Saves the overrides and binds the shell's keys to them at once.
fn save_overrides(overrides: Vec<CoreCommandShortcut>, cx: &mut App) {
    match openarc_core::shortcuts::overrides_write(overrides) {
        Some(data) => prefs::set_data(key::SHORTCUT_OVERRIDES, Some(&data)),
        None => openarc_native::settings::remove_default(key::SHORTCUT_OVERRIDES),
    }
    crate::ui::shortcut_overrides::apply(cx);
}

/// Each overridden command with its default shortcut and the one the person gave it (no key: none).
pub(crate) fn overridden() -> Vec<(String, CoreShortcut, CoreShortcut)> {
    overrides()
        .into_iter()
        .filter_map(|item| {
            let (_, _, _, key, modifiers) = COMMANDS.iter().find(|(command, ..)| *command == item.command)?;
            Some((
                item.command,
                CoreShortcut { key_equivalent: (*key).to_owned(), modifiers: *modifiers },
                item.shortcut,
            ))
        })
        .collect()
}

fn table(overrides: Vec<CoreCommandShortcut>) -> Arc<CoreShortcutTable> {
    CoreShortcutTable::new(defaults(), overrides, reserved().into_iter().map(|(shortcut, _)| shortcut).collect())
}

/// A command's menu title.
fn title(index: usize) -> String {
    let (_, key, argument, ..) = COMMANDS[index];
    if argument.is_empty() { t(key) } else { tf(key, &[argument]) }
}

/// A shortcut as the platform writes it: the Mac's glyphs there ([`mac_display`]), "Ctrl+Alt+Down" elsewhere.
pub(super) fn display(shortcut: &CoreShortcut) -> String {
    crate::ui::shortcut_text::from_mac(&mac_display(shortcut))
}

/// `BrowserKeyboardShortcut.displayText`: ⌃⌥⇧⌘ then the key, arrows as arrows.
fn mac_display(shortcut: &CoreShortcut) -> String {
    let mut text = String::new();
    for (bit, cap) in [(CONTROL, "⌃"), (OPTION, "⌥"), (SHIFT, "⇧"), (COMMAND, "⌘")] {
        if shortcut.modifiers & bit != 0 {
            text.push_str(cap);
        }
    }
    let key = match shortcut.key_equivalent.as_str() {
        "\u{f700}" => "↑".to_owned(),
        "\u{f701}" => "↓".to_owned(),
        "\u{f702}" => "←".to_owned(),
        "\u{f703}" => "→".to_owned(),
        key => key.to_uppercase(),
    };
    text + &key
}

/// A key press as a shortcut: a key equivalent as AppKit's menus take it and modifier bits. Only presses with ⌘, ⌃
/// or ⌥ make one, as `BrowserShortcutCaptureNSView` takes them.
fn captured(event: &KeyDownEvent) -> Option<CoreShortcut> {
    let keystroke = &event.keystroke;
    let modifiers = &keystroke.modifiers;
    // Escape takes Shift too: with no modifier it ends the recording.
    let escape = keystroke.key == "escape";
    if !(modifiers.platform || modifiers.control || modifiers.alt || escape && modifiers.shift) {
        return None;
    }
    let key = match keystroke.key.as_str() {
        "escape" => "\u{1b}".to_owned(),
        "up" => "\u{f700}".to_owned(),
        "down" => "\u{f701}".to_owned(),
        "left" => "\u{f702}".to_owned(),
        "right" => "\u{f703}".to_owned(),
        "space" => " ".to_owned(),
        key if key.chars().count() == 1 => key.to_lowercase(),
        _ => return None,
    };
    let mut bits = 0;
    for (on, bit) in
        [(modifiers.platform, COMMAND), (modifiers.shift, SHIFT), (modifiers.alt, OPTION), (modifiers.control, CONTROL)]
    {
        if on {
            bits |= bit;
        }
    }
    Some(CoreShortcut { key_equivalent: key, modifiers: bits })
}

pub(super) fn render(
    view: &mut SettingsWindow,
    colors: &Colors,
    _window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> Vec<AnyElement> {
    let search = view.field(
        "shortcut-search",
        "",
        &t("browser.settings.shortcuts.search_placeholder"),
        colors,
        |_, cx| refresh(cx),
        cx,
    );
    // A search field's placeholder takes the secondary color, brighter than a text field's.
    let secondary = colors.secondary;
    search.update(cx, |field, _| field.placeholder_color = secondary.into());
    let query = search.read(cx).text().trim().to_lowercase();
    let overrides = overrides();
    let table = table(overrides.clone());
    let shortcuts = table.shortcuts();
    let magnifier = symbols::symbol("magnifyingglass", 12., Weight::Regular);
    // `NSSearchField`: a 22 pt field whose capsule, a shade darker than the window, reaches 2 pt past it.
    let search_box = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(-1.))
        .h(px(26.))
        .pl(px(5.5))
        .pr(px(8.))
        .rounded_full()
        .bg(colors.search_fill)
        .border_1()
        .border_color(colors.search_stroke)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.5))
        .text_size(px(13.))
        .child(svg().path(magnifier.path).w(magnifier.size.width).h(magnifier.size.height).text_color(colors.secondary))
        .child(div().flex_1().child(search));
    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(div().flex_1().h(px(24.)).child(search_box))
        .child(controls::button(
            "browser.settings.shortcuts.reset-all",
            t("browser.settings.shortcuts.reset_all"),
            true,
            colors,
            |_, cx| {
                save_overrides(Vec::new(), cx);
                with_view(cx, |view| {
                    view.recording = None;
                    view.shortcut_message = None;
                });
            },
        ))
        .child(controls::button(
            "browser.settings.shortcuts.extension-shortcuts",
            t("browser.settings.shortcuts.extension_shortcuts"),
            true,
            colors,
            |_, cx| super::open_url(EXTENSION_SHORTCUTS_URL, cx),
        ));
    let focus = view.recording_focus(cx);
    let mut rows = Vec::new();
    for (index, (command, ..)) in COMMANDS.iter().enumerate() {
        let shortcut = &shortcuts[index];
        let menu_title = title(index);
        let shown = !shortcut.key_equivalent.is_empty();
        if !query.is_empty()
            && !menu_title.to_lowercase().contains(&query)
            && !(shown && display(shortcut).to_lowercase().contains(&query))
        {
            continue;
        }
        let first = rows.is_empty();
        rows.push(row(
            view,
            index,
            command,
            menu_title,
            shortcut,
            table.is_customized(index as u32),
            first,
            &focus,
            colors,
        ));
    }
    let mut sections = vec![header.into_any_element()];
    if let Some(message) = &view.shortcut_message {
        sections.push(controls::text(message.clone(), 12., FontWeight::NORMAL, colors.error).into_any_element());
    }
    sections.push(controls::section_with(t("browser.settings.shortcuts"), rows, false, colors).into_any_element());
    sections
}

/// Runs `change` on the open Settings window, then redraws it.
fn with_view(cx: &mut App, change: impl FnOnce(&mut SettingsWindow)) {
    if let Some(handle) = cx.try_global::<super::OpenWindow>().and_then(|open| open.0) {
        handle
            .update(cx, |view, _, cx| {
                change(view);
                cx.notify();
            })
            .ok();
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    view: &SettingsWindow,
    index: usize,
    command: &'static str,
    menu_title: String,
    shortcut: &CoreShortcut,
    customized: bool,
    first: bool,
    focus: &FocusHandle,
    colors: &Colors,
) -> AnyElement {
    let recording = view.recording.as_deref() == Some(command);
    let value: AnyElement = if recording {
        div()
            .id(SharedString::from(format!("browser.settings.shortcut.capture.{command}")))
            .track_focus(focus)
            .w(px(VALUE_WIDTH))
            .h(px(22.))
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::Rgba::from(crate::ui::theme::accent_color()))
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                cx.stop_propagation();
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    with_view(cx, |view| view.recording = None);
                    return;
                }
                let Some(shortcut) = captured(event) else { return };
                apply(index, shortcut, cx);
            })
            .into_any_element()
    } else {
        let text = if shortcut.key_equivalent.is_empty() {
            t("browser.settings.shortcuts.not_set")
        } else {
            display(shortcut)
        };
        div()
            .w(px(VALUE_WIDTH))
            .flex()
            .justify_end()
            .child(controls::text(text, 12., FontWeight::SEMIBOLD, colors.label))
            .into_any_element()
    };
    let record = controls::button(
        format!("browser.settings.shortcut.record.{command}"),
        t(if recording { "browser.settings.shortcuts.press_shortcut" } else { "browser.settings.shortcuts.record" }),
        true,
        colors,
        move |window, cx| {
            with_view(cx, |view| {
                view.recording = if recording { None } else { Some(command.to_owned()) };
                view.shortcut_message = None;
            });
            if !recording {
                with_focus(window, cx);
            }
        },
    )
    .w(px(RECORD_WIDTH));
    let reset = controls::button(
        format!("browser.settings.shortcut.reset.{command}"),
        t("browser.settings.shortcuts.reset"),
        customized,
        colors,
        move |_, cx| {
            let mut overrides = overrides();
            overrides.retain(|item| item.command != command);
            save_overrides(overrides, cx);
            with_view(cx, |view| {
                if view.recording.as_deref() == Some(command) {
                    view.recording = None;
                }
                view.shortcut_message = None;
            });
        },
    )
    .w(px(RESET_WIDTH));
    // A hairline above each row but the first, inside its 36 pt (`BrowserShortcutSettingsRow`).
    div()
        .h(px(ROW_HEIGHT))
        .when(!first, |row| row.border_t(px(0.5)).border_color(colors.separator))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        // The title is a label from the row's leading edge, which sets its text 2 pt in from either side.
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px(px(2.))
                .truncate()
                .text_size(px(13.))
                .text_color(colors.label)
                .child(menu_title),
        )
        .child(value)
        .child(record)
        .child(reset)
        .into_any_element()
}

/// Moves the keyboard to the row being recorded, once the window has drawn it.
fn with_focus(window: &mut Window, cx: &mut App) {
    if let Some(handle) = cx.try_global::<super::OpenWindow>().and_then(|open| open.0) {
        let focus = handle.update(cx, |view, _, cx| view.recording_focus(cx)).ok();
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
    }
}

/// Shortcuts brought from another browser: each command takes its key unless another command or the system holds it.
/// Returns how many were set and how many found their key taken.
pub(crate) fn import(imported: Vec<CoreCommandShortcut>, cx: &mut App) -> (usize, usize) {
    let defaults = defaults();
    let mut overrides = overrides();
    let (mut set, mut taken) = (0, 0);
    for item in imported {
        let Some(index) = COMMANDS.iter().position(|(command, ..)| *command == item.command) else { continue };
        let (command, ..) = COMMANDS[index];
        let table = table(overrides.clone());
        // Brought before: nothing to set again.
        if table.shortcuts().get(index) == Some(&item.shortcut) {
            continue;
        }
        if table.conflict(item.shortcut.clone(), Some(index as u32)) != CoreShortcutConflict::None {
            taken += 1;
            continue;
        }
        overrides.retain(|existing| existing.command != command);
        let default = defaults[index].shortcut.clone();
        if let Some(shortcut) = openarc_core::shortcuts::shortcut_override(item.shortcut, default) {
            overrides.push(CoreCommandShortcut { command: command.to_owned(), shortcut });
        }
        set += 1;
    }
    if set > 0 {
        save_overrides(overrides, cx);
    }
    (set, taken)
}

/// Gives the command at `index` the shortcut, unless another command or the system has it.
fn apply(index: usize, shortcut: CoreShortcut, cx: &mut App) {
    let (command, _, _, key, modifiers) = COMMANDS[index];
    let current = overrides();
    let table = table(current.clone());
    let message = match table.conflict(shortcut.clone(), Some(index as u32)) {
        CoreShortcutConflict::None => None,
        CoreShortcutConflict::Command { index } => Some(title(index as usize)),
        CoreShortcutConflict::Reserved { index } => reserved().get(index as usize).map(|(_, title)| title.clone()),
    };
    if let Some(conflict) = message {
        with_view(cx, |view| view.shortcut_message = Some(tf("browser.settings.shortcuts.conflict", &[&conflict])));
        return;
    }
    let default = CoreShortcut { key_equivalent: key.to_owned(), modifiers };
    let mut overrides = current;
    overrides.retain(|item| item.command != command);
    if let Some(shortcut) = openarc_core::shortcuts::shortcut_override(shortcut, default) {
        overrides.push(CoreCommandShortcut { command: command.to_owned(), shortcut });
    }
    save_overrides(overrides, cx);
    with_view(cx, |view| {
        view.recording = None;
        view.shortcut_message = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_shortcuts_as_the_mac_app_does() {
        let shortcut = |key: &str, modifiers| CoreShortcut { key_equivalent: key.to_owned(), modifiers };
        assert_eq!(mac_display(&shortcut(",", COMMAND)), "⌘,");
        assert_eq!(mac_display(&shortcut("i", COMMAND | OPTION)), "⌥⌘I");
        assert_eq!(mac_display(&shortcut("n", COMMAND | CONTROL)), "⌃⌘N");
        assert_eq!(mac_display(&shortcut("\u{f701}", COMMAND | OPTION)), "⌥⌘↓");
    }

    #[test]
    fn a_menu_item_outside_the_shortcut_list_keeps_its_key() {
        let shortcut = |key: &str, modifiers| CoreShortcut { key_equivalent: key.to_owned(), modifiers };
        let table = table(Vec::new());
        let conflict = |key: CoreShortcut| match table.conflict(key, Some(0)) {
            CoreShortcutConflict::Reserved { index } => Some(reserved()[index as usize].1.clone()),
            _ => None,
        };
        // ⌘B is Show Chat's, a command of the list, which takes it before Bold.
        assert_eq!(conflict(shortcut("i", COMMAND)).as_deref(), Some("Italic"));
        assert_eq!(conflict(shortcut("f", COMMAND | CONTROL)).as_deref(), Some("Enter Full Screen"));
        assert_eq!(conflict(shortcut("1", CONTROL)).as_deref(), Some("Space 1"));
        assert_eq!(conflict(shortcut("u", COMMAND | SHIFT)), None);
    }

    #[test]
    fn lists_every_command_with_its_title() {
        assert!(COMMANDS.len() > 100);
        assert_eq!(title(0), "Settings…");
        assert!(COMMANDS.iter().enumerate().all(|(index, _)| !title(index).starts_with("browser.")));
    }
}
