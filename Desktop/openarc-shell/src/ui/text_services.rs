//! Edit's text commands, as the Mac app's Edit menu has them (`addTextServicesMenus`): Undo and Redo, Delete,
//! Paste and Match Style, Spelling and Grammar, Substitutions, Transformations, Speech and Format ▸ Font. Each item
//! goes first to the native view with the keyboard through AppKit's own selector, so a web page answers it as it
//! does in the Mac app; where none does, the shell's focused editor takes the action (`OsAction::Responder`).
//! Fields, the note editor and the Easel's text handle what they can; elsewhere the item shows unavailable, as
//! AppKit's does with no text view in front.

use crate::ui::settings::ts;
use gpui::{Action, Menu, MenuItem, OsAction};

gpui::actions!(
    text_services,
    [
        Undo,
        Redo,
        Delete,
        PasteAndMatchStyle,
        ShowSpellingAndGrammar,
        CheckDocumentNow,
        ToggleContinuousSpellChecking,
        ToggleGrammarChecking,
        ToggleAutomaticSpellingCorrection,
        ShowSubstitutions,
        ToggleSmartCopyPaste,
        ToggleSmartQuotes,
        ToggleSmartDashes,
        ToggleSmartLinks,
        ToggleDataDetectors,
        ToggleTextReplacement,
        UppercaseWord,
        LowercaseWord,
        CapitalizeWord,
        StartSpeaking,
        StopSpeaking,
        Bold,
        Italic,
        Underline,
    ]
);

/// The Spelling and Grammar panel's Change: the selected misspelling becomes this word.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = text_services, no_json)]
pub struct ChangeSpelling(pub String);

/// The panel's Ignore: the word stops counting as misspelled in the focused text.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = text_services, no_json)]
pub struct IgnoreSpelling(pub String);

/// The Spelling and Grammar panel's buttons reach the focused editor as actions.
pub fn install(cx: &mut gpui::App) {
    let app = cx.to_async();
    openarc_native::commands::handle_spelling_panel(move |request| {
        use openarc_native::commands::SpellingPanelRequest;
        let action: Box<dyn Action> = match request {
            SpellingPanelRequest::Change(word) => Box::new(ChangeSpelling(word)),
            SpellingPanelRequest::Ignore(word) => Box::new(IgnoreSpelling(word)),
        };
        app.update(|cx| cx.dispatch_action(action.as_ref()));
    });
}

/// What the focused editor's checks are on, which the Spelling and Substitutions items tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextChecks {
    pub spelling: bool,
    pub grammar: bool,
    pub correction: bool,
    pub smart_copy_paste: bool,
    pub quotes: bool,
    pub dashes: bool,
    pub links: bool,
    pub data_detectors: bool,
    pub replacement: bool,
}

thread_local! {
    /// The checks of the editor that last had the keyboard, for the menus' ticks.
    static CHECKS: std::cell::Cell<TextChecks> = std::cell::Cell::new(TextChecks::default());
    /// What Undo and Redo of the editor with the keyboard would undo and redo ("Typing"), for their titles.
    static UNDO_NAMES: std::cell::Cell<(Option<&'static str>, Option<&'static str>)> =
        const { std::cell::Cell::new((None, None)) };
    /// Whether Undo and Redo are the window's browser steps (`ui/window/undo.rs`), which a page with the keyboard
    /// does not take, rather than the focused view's own.
    static BROWSER_ROUTE: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// Undo and Redo go to the window's browser steps (`true`) or to the focused view first, as a page that was typed
/// in takes them.
pub fn set_browser_undo_route(undo: bool, redo: bool, cx: &gpui::App) {
    if BROWSER_ROUTE.with(|route| route.replace((undo, redo))) != (undo, redo) {
        super::app_menu::refresh(cx);
    }
}

/// The focused editor's next undo and redo steps changed: Edit ▸ Undo and Redo name them, as "Undo Typing".
pub fn set_undo_names(undo: Option<&'static str>, redo: Option<&'static str>, cx: &gpui::App) {
    if UNDO_NAMES.with(|names| names.replace((undo, redo))) != (undo, redo) {
        super::app_menu::refresh(cx);
    }
}

/// The focused editor's checks changed: the menus tick them.
pub fn set_checks(checks: TextChecks, cx: &gpui::App) {
    if CHECKS.with(|current| current.replace(checks)) != checks {
        super::app_menu::refresh(cx);
    }
}

pub fn checks() -> TextChecks {
    CHECKS.with(std::cell::Cell::get)
}

fn item(title: &'static str, action: impl Action, selector: &'static str) -> MenuItem {
    MenuItem::os_action(title, action, OsAction::Responder(selector))
}

/// Undo and Redo: a page's own typing goes to the page, the shell's editors undo their own, and the window its browser
/// steps, the step named.
pub fn undo_items() -> [MenuItem; 2] {
    let (undo, redo) = UNDO_NAMES.with(std::cell::Cell::get);
    // "Undo Typing", in the words the command bar's Undo and Redo rows use.
    let title = |plain: &str, named: &str, name: Option<&str>| match name {
        Some(name) if !name.is_empty() => crate::ui::settings::tf(named, &[name]),
        _ => crate::ui::settings::t(plain),
    };
    let undo_title = || title("browser.menu.undo", "browser.command_bar.action.undo", undo);
    let redo_title = || title("browser.menu.redo", "browser.command_bar.action.redo", redo);
    let (browser_undo, browser_redo) = BROWSER_ROUTE.with(std::cell::Cell::get);
    [
        if browser_undo {
            MenuItem::action(undo_title(), Undo)
        } else {
            MenuItem::os_action(undo_title(), Undo, OsAction::Responder("undo:"))
        },
        if browser_redo {
            MenuItem::action(redo_title(), Redo)
        } else {
            MenuItem::os_action(redo_title(), Redo, OsAction::Responder("redo:"))
        },
    ]
}

pub fn paste_and_match_style() -> MenuItem {
    item(ts("browser.menu.paste_and_match_style"), PasteAndMatchStyle, "pasteAndMatchStyle:")
}

pub fn delete() -> MenuItem {
    item(ts("browser.menu.delete"), Delete, "delete:")
}

/// The Edit menu's submenus after Find: Spelling and Grammar, Substitutions, Transformations, Speech, Format.
pub fn submenus() -> Vec<MenuItem> {
    let checks = checks();
    vec![
        MenuItem::submenu(
            Menu::new(ts("browser.menu.spelling")).items([
                item(ts("browser.menu.show_spelling"), ShowSpellingAndGrammar, "showGuessPanel:"),
                item(ts("browser.menu.check_document"), CheckDocumentNow, "checkSpelling:"),
                item(
                    ts("browser.menu.check_while_typing"),
                    ToggleContinuousSpellChecking,
                    "toggleContinuousSpellChecking:",
                )
                .checked(checks.spelling),
                item(ts("browser.menu.check_grammar"), ToggleGrammarChecking, "toggleGrammarChecking:")
                    .checked(checks.grammar),
                item(
                    ts("browser.menu.correct_spelling"),
                    ToggleAutomaticSpellingCorrection,
                    "toggleAutomaticSpellingCorrection:",
                )
                .checked(checks.correction),
            ]),
        ),
        MenuItem::submenu(
            Menu::new(ts("browser.menu.substitutions")).items([
                item(ts("browser.menu.show_substitutions"), ShowSubstitutions, "orderFrontSubstitutionsPanel:"),
                item(ts("browser.menu.smart_copy_paste"), ToggleSmartCopyPaste, "toggleSmartInsertDelete:")
                    .checked(checks.smart_copy_paste),
                item(ts("browser.menu.smart_quotes"), ToggleSmartQuotes, "toggleAutomaticQuoteSubstitution:")
                    .checked(checks.quotes),
                item(ts("browser.menu.smart_dashes"), ToggleSmartDashes, "toggleAutomaticDashSubstitution:")
                    .checked(checks.dashes),
                item(ts("browser.menu.smart_links"), ToggleSmartLinks, "toggleAutomaticLinkDetection:")
                    .checked(checks.links),
                item(ts("browser.menu.data_detectors"), ToggleDataDetectors, "toggleAutomaticDataDetection:")
                    .checked(checks.data_detectors),
                item(ts("browser.menu.text_replacement"), ToggleTextReplacement, "toggleAutomaticTextReplacement:")
                    .checked(checks.replacement),
            ]),
        ),
        MenuItem::submenu(Menu::new(ts("browser.menu.transformations")).items([
            item(ts("browser.menu.upper_case"), UppercaseWord, "uppercaseWord:"),
            item(ts("browser.menu.lower_case"), LowercaseWord, "lowercaseWord:"),
            item(ts("browser.menu.capitalize"), CapitalizeWord, "capitalizeWord:"),
        ])),
        MenuItem::submenu(Menu::new(ts("browser.menu.speech")).items([
            item(ts("browser.menu.start_speaking"), StartSpeaking, "startSpeaking:"),
            item(ts("browser.menu.stop_speaking"), StopSpeaking, "stopSpeaking:"),
        ])),
        // Format ▸ Font: the Mac app's own items, which the shell's editors take, and a page's selection otherwise.
        MenuItem::submenu(Menu::new(ts("browser.menu.format")).items([MenuItem::submenu(
            Menu::new(ts("browser.menu.font")).items([
                MenuItem::action(ts("browser.menu.bold"), Bold),
                MenuItem::action(ts("browser.menu.italic"), Italic),
                MenuItem::action(ts("browser.menu.underline"), Underline),
            ]),
        )])),
    ]
}

/// The keys of the items that have them, as AppKit's Edit menu gives them.
pub fn key_bindings(primary: &str) -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let key = |keys: String| super::keys(keys);
    let p = primary;
    let mut bindings = vec![
        KeyBinding::new(key(format!("{p}-z")), Undo, None),
        KeyBinding::new(key(format!("{p}-shift-z")), Redo, None),
        KeyBinding::new(key(format!("{p}-b")), Bold, None),
        KeyBinding::new(key(format!("{p}-i")), Italic, None),
        KeyBinding::new(key(format!("{p}-u")), Underline, None),
        KeyBinding::new(key(format!("{p}-shift-v")), PasteAndMatchStyle, None),
    ];
    if cfg!(target_os = "macos") {
        bindings.extend([
            // AppKit shows the first binding in the menu. Keep the physical Shift variant for input.
            KeyBinding::new("cmd-:", ShowSpellingAndGrammar, None),
            KeyBinding::new("cmd-shift-;", ShowSpellingAndGrammar, None),
            KeyBinding::new("cmd-;", CheckDocumentNow, None),
        ]);
    }
    bindings
}

/// Make Upper Case, Make Lower Case and Capitalize, as a text view applies them to its selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transformation {
    Upper,
    Lower,
    Capitalize,
}

impl Transformation {
    pub fn apply(self, text: &str) -> String {
        match self {
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
            Self::Capitalize => capitalized(text),
        }
    }
}

/// Each word with its first letter in capitals and the rest in lowercase, as `NSString.capitalizedString` writes it.
fn capitalized(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_word_start = true;
    for character in text.chars() {
        if character.is_alphanumeric() || character == '\'' || character == '\u{2019}' {
            if at_word_start {
                out.extend(character.to_uppercase());
            } else {
                out.extend(character.to_lowercase());
            }
            at_word_start = false;
        } else {
            out.push(character);
            at_word_start = true;
        }
    }
    out
}

/// The range a transformation takes: the selection, or the word the caret is in or after, as a text view does with
/// nothing selected.
pub fn transformation_range(text: &str, selection: std::ops::Range<usize>) -> std::ops::Range<usize> {
    use unicode_segmentation::UnicodeSegmentation as _;
    if !selection.is_empty() {
        return selection;
    }
    let caret = selection.start;
    text.split_word_bound_indices()
        .find(|(start, word)| *start <= caret && caret <= start + word.len() && word.chars().any(char::is_alphanumeric))
        .map_or(caret..caret, |(start, word)| start..start + word.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn spelling_panel_accepts_a_dedicated_colon_key_or_shift_semicolon() {
        let keys = gpui::Keymap::new(key_bindings("cmd"));
        // The Mac menu presents the first eligible binding, including its exact punctuation.
        let preferred = keys.bindings_for_action(&ShowSpellingAndGrammar).next().unwrap();
        assert_eq!(preferred.keystrokes()[0].inner(), &gpui::Keystroke::parse("cmd-:").unwrap());
        for binding in ["cmd-:", "cmd-shift-;"] {
            let input = gpui::Keystroke::parse(binding).unwrap();
            let (matches, _) = keys.bindings_for_input(&[input], &[]);
            assert!(matches[0].action().as_any().is::<ShowSpellingAndGrammar>());
        }
    }

    #[test]
    fn capitalize_writes_each_word_as_a_title() {
        assert_eq!(Transformation::Capitalize.apply("hELLO wORLD it's"), "Hello World It's");
        assert_eq!(Transformation::Upper.apply("straße"), "STRASSE");
        assert_eq!(Transformation::Lower.apply("ÉCOLE"), "école");
    }

    #[test]
    fn a_transformation_without_a_selection_takes_the_word_at_the_caret() {
        assert_eq!(transformation_range("one two three", 5..5), 4..7);
        assert_eq!(transformation_range("one two", 3..3), 0..3);
        assert_eq!(transformation_range("one two", 1..6), 1..6);
    }
}
