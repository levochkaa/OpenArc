//! Shortcuts: every command with its shortcut, Record and Reset, under a search field, Reset All and Extension
//! Shortcuts (`configureShortcuts`). The core resolves the shortcuts from the defaults and the person's overrides
//! (`CoreShortcutTable`), as the Mac app's `BrowserShortcutStore` does, and both read the same stored overrides.

use std::{cell::RefCell, sync::Arc};

use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement, SharedString, Styled,
    Window, div, prelude::*, px, svg,
};
use openarc_core::shortcuts::{CoreCommandShortcut, CoreShortcut, CoreShortcutConflict, CoreShortcutTable};

use super::{SettingsWindow, controls, controls::Colors, prefs, prefs::key, shortcut_catalog::COMMANDS, t, tf};
use crate::ui::{
    standard_keys,
    symbols::{self, Weight},
};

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
        (
            standard_keys::full_screen_shortcut().unwrap_or_else(|| shortcut("f", COMMAND | CONTROL)),
            t("browser.menu.enter_full_screen"),
        ),
    ];
    // Windows and Linux: each command's further keys stay its own.
    for (index, (command, ..)) in COMMANDS.iter().enumerate() {
        for extra in standard_keys::extra_shortcuts(command) {
            reserved.push((extra, title(index)));
        }
    }
    reserved
}

thread_local! {
    /// The Spaces Go to Space is listed for, in the sidebar's order, by id and title: the front window's.
    static SPACES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// [`space_shortcuts`] until the Spaces or the overrides change.
    static SPACE_SHORTCUTS: RefCell<Option<Vec<(String, CoreShortcut)>>> = const { RefCell::new(None) };
}

/// Lists Go to Space for the front window's Spaces; true when they changed, so the keys are bound again.
pub(crate) fn set_spaces(spaces: Vec<(String, String)>) -> bool {
    SPACES.with_borrow_mut(|listed| {
        let changed = *listed != spaces;
        *listed = spaces;
        if changed {
            SPACE_SHORTCUTS.set(None);
        }
        changed
    })
}

/// The Spaces listed, by id and title.
pub(crate) fn spaces() -> Vec<(String, String)> {
    SPACES.with_borrow(Clone::clone)
}

/// The native Ctrl key is the primary modifier on Windows and Linux. Normalize legacy recordings as well
/// as new ones before comparing defaults, overrides and reserved keys. The Mac keeps Control and Command distinct.
fn platform_shortcut(mut shortcut: CoreShortcut) -> CoreShortcut {
    if !cfg!(target_os = "macos") && shortcut.modifiers & CONTROL != 0 {
        shortcut.modifiers = (shortcut.modifiers & !CONTROL) | COMMAND;
    }
    shortcut
}

pub(crate) fn command_default(command: &str, key: &str, modifiers: u64) -> CoreShortcut {
    platform_shortcut(standard_keys::default_shortcut(command, key, modifiers))
}

/// Ctrl+1…9 already select sidebar items on Windows and Linux. Spaces there get only explicit shortcuts.
fn defaults() -> Vec<CoreCommandShortcut> {
    let mut rows: Vec<_> = COMMANDS
        .iter()
        .map(|(command, _, _, key, modifiers)| CoreCommandShortcut {
            command: (*command).to_owned(),
            shortcut: command_default(command, key, *modifiers),
        })
        .collect();
    let ids = spaces().into_iter().map(|(id, _)| id).collect();
    for mut row in openarc_core::shortcuts::space_shortcut_defaults(ids) {
        if !cfg!(target_os = "macos") {
            row.shortcut = CoreShortcut { key_equivalent: String::new(), modifiers: 0 };
        }
        rows.push(row);
    }
    rows
}

/// The commands the person gave another shortcut (or none).
pub(crate) fn overridden_commands() -> Vec<String> {
    overrides().into_iter().map(|item| item.command).collect()
}

/// An empty override explicitly clears the command. An unsupported key must leave its default intact.
fn supported(shortcut: &CoreShortcut) -> bool {
    shortcut.key_equivalent.is_empty() || crate::ui::shortcut_overrides::keystroke(shortcut).is_some()
}

/// The overrides stored, the commands' and every Space's, also of Spaces not listed now.
fn overrides() -> Vec<CoreCommandShortcut> {
    let Some(data) = prefs::data(key::SHORTCUT_OVERRIDES) else { return Vec::new() };
    let spaces = serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&data)
        .map(|stored| {
            stored
                .keys()
                .filter(|command| openarc_core::shortcuts::space_of_shortcut_command((*command).clone()).is_some())
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let commands = COMMANDS.iter().map(|(command, ..)| (*command).to_owned()).chain(spaces).collect();
    openarc_core::shortcuts::overrides_read(data.into(), commands)
        .into_iter()
        .filter(|row| supported(&row.shortcut))
        .collect()
}

/// Spaces took new identities as the device joined its account: the shortcuts the person gave them follow.
pub(crate) fn spaces_renamed(renames: &[openarc_core::store::records::CoreSyncSpaceRename], cx: &mut App) {
    let mut overrides = overrides();
    let mut changed = false;
    for item in &mut overrides {
        if let Some(space) = openarc_core::shortcuts::space_of_shortcut_command(item.command.clone())
            && let Some(rename) = renames.iter().find(|rename| rename.from == space)
        {
            item.command = openarc_core::shortcuts::space_shortcut_command(rename.to.clone());
            changed = true;
        }
    }
    if changed {
        save_overrides(overrides, cx);
    }
}

/// Saves the overrides and binds the shell's keys to them at once.
fn save_overrides(overrides: Vec<CoreCommandShortcut>, cx: &mut App) {
    SPACE_SHORTCUTS.set(None);
    match openarc_core::shortcuts::overrides_write(overrides) {
        Some(data) => prefs::set_data(key::SHORTCUT_OVERRIDES, Some(&data)),
        None => openarc_native::settings::remove_default(key::SHORTCUT_OVERRIDES),
    }
    crate::ui::shortcut_overrides::apply(cx);
}

/// Each overridden command of `COMMANDS` with its default shortcut and the one the person gave it (no key: none).
pub(crate) fn overridden() -> Vec<(String, CoreShortcut, CoreShortcut)> {
    overrides()
        .into_iter()
        .filter_map(|item| {
            let (id, _, _, key, modifiers) = COMMANDS.iter().find(|(command, ..)| *command == item.command)?;
            Some((item.command, command_default(id, key, *modifiers), platform_shortcut(item.shortcut)))
        })
        .collect()
}

fn resolved_command(command: &str) -> Option<CoreShortcut> {
    let (_, _, _, key, defaults) = COMMANDS.iter().find(|(id, ..)| *id == command)?;
    let shortcut = overridden()
        .into_iter()
        .find(|(id, _, _)| id == command)
        .map(|(_, _, shortcut)| shortcut)
        .unwrap_or_else(|| command_default(command, key, *defaults));
    (!shortcut.key_equivalent.is_empty()).then_some(shortcut)
}

pub(crate) fn command_label(command: &str) -> Option<String> {
    resolved_command(command).as_ref().map(display)
}

/// A context menu uses the same command bindings as the main menu, including a removed shortcut.
pub(crate) fn menu_shortcut(command: &str) -> Option<(String, u32)> {
    use openarc_native::modifiers;
    let shortcut = resolved_command(command)?;
    let mut flags = 0;
    for (bit, flag) in [
        (COMMAND, modifiers::COMMAND),
        (SHIFT, modifiers::SHIFT),
        (OPTION, modifiers::OPTION),
        (CONTROL, modifiers::CONTROL),
    ] {
        if shortcut.modifiers & bit != 0 {
            flags |= flag;
        }
    }
    Some((shortcut.key_equivalent, flags))
}

/// The symbol the command bar shows a command with.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn command_symbol(command: &str) -> Option<&'static str> {
    super::shortcut_catalog::COMMAND_BAR
        .iter()
        .find(|(id, ..)| *id == command)
        .map(|(.., symbol)| *symbol)
        .filter(|symbol| !symbol.is_empty())
}

/// Each listed Space's id with its Go to Space shortcut as resolved (no key: none).
pub(crate) fn space_shortcuts() -> Vec<(String, CoreShortcut)> {
    if let Some(cached) = SPACE_SHORTCUTS.with_borrow(Clone::clone) {
        return cached;
    }
    let resolved = resolve_space_shortcuts(overrides());
    SPACE_SHORTCUTS.set(Some(resolved.clone()));
    resolved
}

pub(crate) fn resolve_space_shortcuts(overrides: Vec<CoreCommandShortcut>) -> Vec<(String, CoreShortcut)> {
    let shortcuts = table(overrides).shortcuts();
    spaces()
        .into_iter()
        .zip(shortcuts.into_iter().skip(COMMANDS.len()))
        .map(|((id, _), shortcut)| (id, shortcut))
        .collect()
}

/// A shortcut's key caps for a tooltip, as `BrowserKeyboardShortcut.keyCaps`: ⌃⌥⇧⌘ then the key.
pub(crate) fn key_caps(shortcut: &CoreShortcut) -> Vec<String> {
    mac_display(shortcut).chars().map(String::from).collect()
}

/// The table of the rows: the overrides of commands and Spaces not listed leave it, so a Space of another window
/// does not keep a default from a Space listed now.
fn table(overrides: Vec<CoreCommandShortcut>) -> Arc<CoreShortcutTable> {
    let defaults = defaults();
    let listed = overrides
        .into_iter()
        .filter(|item| supported(&item.shortcut) && defaults.iter().any(|row| row.command == item.command))
        .map(|item| CoreCommandShortcut { command: item.command, shortcut: platform_shortcut(item.shortcut) })
        .collect();
    CoreShortcutTable::new(
        defaults,
        listed,
        reserved().into_iter().map(|(shortcut, _)| platform_shortcut(shortcut)).collect(),
    )
}

/// A row's title: a command's menu title, or Go to “Space” after them.
fn title(index: usize) -> String {
    let Some((_, key, argument, ..)) = COMMANDS.get(index) else {
        let spaces = spaces();
        let space = spaces.get(index - COMMANDS.len()).map(|(_, title)| title.as_str()).unwrap_or_default();
        return tf("browser.menu.go_to_space", &[space]);
    };
    if argument.is_empty() { t(key) } else { tf(key, &[argument]) }
}

/// A shortcut as the platform writes it: the Mac's glyphs there ([`mac_display`]), "Ctrl+Alt+Down" elsewhere.
pub(super) fn display(shortcut: &CoreShortcut) -> String {
    crate::ui::shortcut_text::resolved(&mac_display(shortcut))
}

/// The further keys `command` answers to here, as the platform writes them ("Ctrl+F5, Shift+F5"); empty on the Mac.
fn extra_display(command: &str) -> String {
    standard_keys::extra_shortcuts(command).iter().map(display).collect::<Vec<_>>().join(", ")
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
    // The Windows/Super key is not Ctrl. GPUI will bind COMMAND to Ctrl on these platforms.
    if !cfg!(target_os = "macos") && modifiers.platform {
        return None;
    }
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
    let shortcut = platform_shortcut(CoreShortcut { key_equivalent: key, modifiers: bits });
    supported(&shortcut).then_some(shortcut)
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
        |_, cx| cx.notify(),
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
        .child(div().flex_1().min_w_0().child(search.clone()))
        .children(crate::ui::search_clear::button(
            "browser.settings.shortcuts.search-clear",
            &search,
            colors.secondary,
            colors.label,
            cx,
        ));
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
            |window, cx| {
                save_overrides(Vec::new(), cx);
                with_view(window, cx, |view| {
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
    for (index, command) in defaults().into_iter().map(|row| row.command).enumerate() {
        let Some(shortcut) = shortcuts.get(index) else { break };
        let menu_title = title(index);
        let shown = !shortcut.key_equivalent.is_empty();
        if !query.is_empty()
            && !menu_title.to_lowercase().contains(&query)
            && !(shown && display(shortcut).to_lowercase().contains(&query))
            && (table.is_customized(index as u32) || !extra_display(&command).to_lowercase().contains(&query))
        {
            continue;
        }
        let first = rows.is_empty();
        rows.push(row(
            view,
            index,
            command.clone(),
            menu_title,
            shortcut,
            table.is_customized(index as u32),
            first,
            &focus,
            colors,
        ));
    }
    if rows.is_empty() {
        rows.push(controls::note(t("browser.find_bar.not_found"), colors));
    }
    let mut sections = vec![header.into_any_element()];
    if let Some(message) = &view.shortcut_message {
        sections.push(controls::text(message.clone(), 12., FontWeight::NORMAL, colors.error).into_any_element());
    }
    sections.push(controls::section_with(t("browser.settings.shortcuts"), rows, false, colors).into_any_element());
    sections
}

/// Button and key handlers already have this window. Looking it up through its handle during
/// dispatch would fail because GPUI has taken it out of the window map for the event.
fn with_view(window: &Window, cx: &mut App, change: impl FnOnce(&mut SettingsWindow)) {
    if let Some(Some(view)) = window.root::<SettingsWindow>() {
        view.update(cx, |view, cx| {
            change(view);
            cx.notify();
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    view: &SettingsWindow,
    index: usize,
    command: String,
    menu_title: String,
    shortcut: &CoreShortcut,
    customized: bool,
    first: bool,
    focus: &FocusHandle,
    colors: &Colors,
) -> AnyElement {
    let recording = view.recording.as_deref() == Some(command.as_str());
    let value: AnyElement = if recording {
        div()
            .id(SharedString::from(format!("browser.settings.shortcut.capture.{command}")))
            .track_focus(focus)
            .w(px(VALUE_WIDTH))
            .h(px(22.))
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::Rgba::from(crate::ui::theme::accent_color()))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    end_recording(window, cx);
                    return;
                }
                let Some(shortcut) = captured(event) else { return };
                apply(index, shortcut, window, cx);
            })
            .into_any_element()
    } else {
        let text = if shortcut.key_equivalent.is_empty() {
            t("browser.settings.shortcuts.not_set")
        } else {
            display(shortcut)
        };
        // Windows and Linux: the further keys the command answers to (F5 beside Ctrl+R), under its own, while the
        // person has not given it another.
        let extra = if customized { String::new() } else { extra_display(&command) };
        div()
            .w(px(VALUE_WIDTH))
            .flex()
            .flex_col()
            .items_end()
            .child(controls::text(text, 12., FontWeight::SEMIBOLD, colors.label))
            .when(!extra.is_empty(), |value| {
                value.child(controls::text(extra, 11., FontWeight::NORMAL, colors.secondary))
            })
            .into_any_element()
    };
    let recorded = command.clone();
    let capture_focus = focus.clone();
    let record = controls::button(
        format!("browser.settings.shortcut.record.{command}"),
        t(if recording { "browser.settings.shortcuts.press_shortcut" } else { "browser.settings.shortcuts.record" }),
        true,
        colors,
        move |window, cx| {
            if recording {
                return end_recording(window, cx);
            }
            with_view(window, cx, |view| {
                view.recording = Some(recorded.clone());
                view.shortcut_message = None;
            });
            window.focus(&capture_focus, cx);
        },
    )
    .w(px(RECORD_WIDTH));
    let reset = controls::button(
        format!("browser.settings.shortcut.reset.{command}"),
        t("browser.settings.shortcuts.reset"),
        customized,
        colors,
        move |window, cx| {
            let mut overrides = overrides();
            overrides.retain(|item| item.command != command);
            save_overrides(overrides, cx);
            with_view(window, cx, |view| {
                if view.recording.as_deref() == Some(command.as_str()) {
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

/// Shortcuts brought from another browser: each command takes its key unless another command or the system holds it.
/// Returns how many were set and how many found their key taken.
pub(crate) fn import(imported: Vec<CoreCommandShortcut>, cx: &mut App) -> (usize, usize) {
    let mut overrides = overrides();
    let (set, taken) = merge_imported(imported, &mut overrides);
    if set > 0 {
        save_overrides(overrides, cx);
    }
    (set, taken)
}

fn merge_imported(imported: Vec<CoreCommandShortcut>, overrides: &mut Vec<CoreCommandShortcut>) -> (usize, usize) {
    let defaults = defaults();
    let (mut set, mut taken) = (0, 0);
    for item in imported {
        let Some(index) = COMMANDS.iter().position(|(command, ..)| *command == item.command) else { continue };
        let (command, ..) = COMMANDS[index];
        // Imported Control and Command both bind Ctrl on Windows and Linux.
        let shortcut = platform_shortcut(item.shortcut);
        if !supported(&shortcut) {
            taken += 1;
            continue;
        }
        let table = table(overrides.clone());
        // Brought before: nothing to set again.
        if table.shortcuts().get(index) == Some(&shortcut) {
            continue;
        }
        if table.conflict(shortcut.clone(), Some(index as u32)) != CoreShortcutConflict::None {
            taken += 1;
            continue;
        }
        overrides.retain(|existing| existing.command != command);
        let default = defaults[index].shortcut.clone();
        if let Some(shortcut) = openarc_core::shortcuts::shortcut_override(shortcut, default) {
            overrides.push(CoreCommandShortcut { command: command.to_owned(), shortcut });
        }
        set += 1;
    }
    (set, taken)
}

/// Gives the row at `index` the shortcut, unless another row or the system has it.
fn apply(index: usize, shortcut: CoreShortcut, window: &mut Window, cx: &mut App) {
    let Some(CoreCommandShortcut { command, shortcut: default }) = defaults().into_iter().nth(index) else { return };
    let current = overrides();
    let table = table(current.clone());
    let message = match table.conflict(shortcut.clone(), Some(index as u32)) {
        CoreShortcutConflict::None => None,
        CoreShortcutConflict::Command { index } => Some(title(index as usize)),
        CoreShortcutConflict::Reserved { index } => reserved().get(index as usize).map(|(_, title)| title.clone()),
    };
    if let Some(conflict) = message {
        with_view(window, cx, |view| {
            view.shortcut_message = Some(tf("browser.settings.shortcuts.conflict", &[&conflict]))
        });
        return;
    }
    let mut overrides = current;
    overrides.retain(|item| item.command != command);
    if let Some(shortcut) = openarc_core::shortcuts::shortcut_override(shortcut, default) {
        overrides.push(CoreCommandShortcut { command, shortcut });
    }
    save_overrides(overrides, cx);
    end_recording(window, cx);
}

/// The field that took the keys goes, and the window takes them back: without it ⌘W and the arrows would do nothing
/// until the next click.
fn end_recording(window: &mut Window, cx: &mut App) {
    with_view(window, cx, |view| {
        view.recording = None;
        view.shortcut_message = None;
    });
    if let Some(Some(view)) = window.root::<SettingsWindow>() {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_keys_never_silently_unbind_a_command() {
        let row = |key: &str| CoreCommandShortcut {
            command: "toggleSidebar".into(),
            shortcut: CoreShortcut { key_equivalent: key.into(), modifiers: COMMAND },
        };
        let original = defaults().into_iter().find(|item| item.command == "toggleSidebar").unwrap();
        let index = table(vec![]).command(original.shortcut.clone());
        assert!(index.is_some());
        let ev = KeyDownEvent {
            keystroke: gpui::Keystroke::parse("ctrl-ж").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert!(captured(&ev).is_none());
        let mut overrides = Vec::new();
        assert_eq!(merge_imported(vec![row("ж")], &mut overrides), (0, 1));
        assert!(overrides.is_empty());
        assert_eq!(table(vec![row("ж")]).command(original.shortcut.clone()), index);
        assert_eq!(table(vec![row("")]).command(original.shortcut), None);
    }

    #[test]
    fn shows_shortcuts_as_the_mac_app_does() {
        let shortcut = |key: &str, modifiers| CoreShortcut { key_equivalent: key.to_owned(), modifiers };
        assert_eq!(mac_display(&shortcut(",", COMMAND)), "⌘,");
        assert_eq!(mac_display(&shortcut("i", COMMAND | OPTION)), "⌥⌘I");
        assert_eq!(mac_display(&shortcut("n", COMMAND | CONTROL)), "⌃⌘N");
        assert_eq!(mac_display(&shortcut("\u{f701}", COMMAND | OPTION)), "⌥⌘↓");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn settings_displays_the_resolved_key_once() {
        for (command, expected) in [
            ("savePage", "Ctrl+Shift+S"),
            ("toggleSidebar", "Ctrl+S"),
            ("viewDownloads", "Ctrl+J"),
            ("joinMeeting", "Ctrl+Alt+J"),
            ("javaScriptConsole", "Ctrl+Shift+J"),
            ("toggleReader", "F9"),
        ] {
            let row = defaults().into_iter().find(|row| row.command == command).unwrap();
            assert_eq!(display(&row.shortcut), expected);
        }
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
        let full_screen = standard_keys::full_screen_shortcut().unwrap_or_else(|| shortcut("f", COMMAND | CONTROL));
        assert_eq!(conflict(full_screen).as_deref(), Some("Enter Full Screen"));
        assert_eq!(conflict(shortcut("1", CONTROL)), None);
        assert_eq!(conflict(shortcut("u", COMMAND | SHIFT)), None);
    }

    #[test]
    fn lists_go_to_space_after_the_commands() {
        set_spaces(vec![("a".into(), "Work".into()), ("b".into(), "Home".into())]);
        let rows = defaults();
        assert_eq!(rows.len(), COMMANDS.len() + 2);
        assert_eq!(rows[COMMANDS.len()].command, "goToSpace:a");
        assert_eq!(title(COMMANDS.len() + 1), "Go to “Home”");
        let shortcuts = table(Vec::new()).shortcuts();
        let first = if cfg!(target_os = "macos") {
            CoreShortcut { key_equivalent: "1".into(), modifiers: CONTROL }
        } else {
            CoreShortcut { key_equivalent: String::new(), modifiers: 0 }
        };
        assert_eq!(shortcuts[COMMANDS.len()], first);
        // A Space of another window keeps its override without taking a key from the listed ones.
        let other = CoreCommandShortcut {
            command: "goToSpace:elsewhere".into(),
            shortcut: CoreShortcut { key_equivalent: "2".into(), modifiers: CONTROL },
        };
        assert_eq!(table(vec![other]).shortcuts()[COMMANDS.len() + 1], shortcuts[COMMANDS.len() + 1]);
        set_spaces(Vec::new());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn recorded_ctrl_matches_defaults_and_legacy_overrides() {
        let recorded = |key| {
            captured(&KeyDownEvent {
                keystroke: gpui::Keystroke::parse(key).unwrap(),
                is_held: false,
                prefer_character_input: false,
            })
            .unwrap()
        };
        let rows = defaults();
        let shortcuts = table(Vec::new());
        for (key, command) in [
            ("ctrl-j", "viewDownloads"),
            ("ctrl-alt-j", "joinMeeting"),
            ("ctrl-s", "toggleSidebar"),
            ("ctrl-shift-s", "savePage"),
            ("ctrl-2", "goToSidebarItem2"),
        ] {
            let index = rows.iter().position(|row| row.command == command).unwrap();
            assert_eq!(shortcuts.conflict(recorded(key), None), CoreShortcutConflict::Command { index: index as u32 });
            assert_eq!(openarc_core::shortcuts::shortcut_override(recorded(key), rows[index].shortcut.clone()), None);
        }
        let legacy = CoreCommandShortcut {
            command: "viewDownloads".into(),
            shortcut: CoreShortcut { key_equivalent: "k".into(), modifiers: CONTROL },
        };
        let moved = table(vec![legacy]);
        assert_eq!(moved.command(recorded("ctrl-j")), None);
        assert_eq!(rows[moved.command(recorded("ctrl-k")).unwrap() as usize].command, "viewDownloads");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn imported_control_keys_respect_tabs_and_existing_shortcuts() {
        let downloads = |key: &str| CoreCommandShortcut {
            command: "viewDownloads".into(),
            shortcut: CoreShortcut { key_equivalent: key.into(), modifiers: CONTROL },
        };
        let mut overrides = Vec::new();
        assert_eq!(merge_imported(vec![downloads("2"), downloads("j")], &mut overrides), (0, 1));
        assert!(overrides.is_empty());
        assert_eq!(merge_imported(vec![downloads("k")], &mut overrides), (1, 0));
        assert_eq!(overrides[0].shortcut.modifiers, COMMAND);
        assert_eq!(merge_imported(vec![downloads("k")], &mut overrides), (0, 0));
    }

    #[test]
    fn every_assigned_default_has_one_owner() {
        let mut seen = std::collections::HashMap::new();
        for row in defaults().into_iter().filter(|row| !row.shortcut.key_equivalent.is_empty()) {
            if let Some(other) = seen.insert(row.shortcut.clone(), row.command.clone()) {
                panic!("{other} and {} both use {:?}", row.command, row.shortcut);
            }
        }
    }

    #[test]
    fn lists_every_command_with_its_title() {
        assert!(COMMANDS.len() > 100);
        assert_eq!(title(0), "Settings…");
        assert!(COMMANDS.iter().enumerate().all(|(index, _)| !title(index).starts_with("browser.")));
    }
}
