//! The note's context menu, as the Mac app's note editor (an `NSTextView`) shows it on a secondary click: the
//! checker's guesses for a misspelled word with Ignore and Learn Spelling, Look Up, Search With Google, the clipboard's
//! items, and the Spelling and Grammar, Substitutions, Transformations, Speech and Layout Orientation submenus, which
//! tick the editor's checks. A click outside the selection selects the word under it first, as a text view does.
//!
//! Shown and unavailable, as the shell has no way to them yet: Translate (the system's translation of a text view),
//! Share… for text, Writing Tools (a text view's `NSWritingToolsCoordinator`), the Substitutions that rewrite the
//! selection, and the vertical layout.

use gpui::{Action, Context, MouseDownEvent, Window};
use openarc_native::{
    MenuItem,
    commands::{self as native, Finding, checking},
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::{Field, NoteEditor, NoteEditorEvent, utf16_to_byte};
use crate::ui::text_services as services;

#[derive(Clone)]
enum Choice {
    None,
    Guess(String),
    Ignore(String),
    Learn(String),
    LookUp(String),
    Search(String),
    Cut,
    Copy,
    Paste,
    PasteAndMatchStyle,
    Action(fn() -> Box<dyn Action>),
}

impl NoteEditor {
    /// A secondary click in the note: the word under it selected, unless the selection holds it, then the menu.
    pub(super) fn show_context_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.missing {
            return;
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let view = crate::platform::native_view(window);
        let position = event.position - self.origin;
        let (field, index) = self.hit(position);
        self.focus_field(field, window, cx);
        let area = self.area_mut(field);
        let inside = !area.selection.is_empty() && area.selection.start <= index && index <= area.selection.end;
        if !inside {
            let text = area.document.text();
            let word = text
                .split_word_bound_indices()
                .find(|(start, word)| *start <= index && index < start + word.len())
                .filter(|(_, word)| word.chars().any(char::is_alphanumeric))
                .map(|(start, word)| start..start + word.len());
            match word {
                Some(word) => area.select(word.start, word.end),
                None => area.select(index, index),
            }
        }
        cx.notify();
        let area = self.area(field);
        let selected = area.document.text()[area.selection.clone()].replace(super::IMAGE_CHARACTER, "");
        let items = self.context_menu_items(&selected);
        let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
        let point = event.position;
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(point, &menu) else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| this.choose(choice, field, view, point, window, cx)).ok();
        })
        .detach();
    }

    /// The items, as `NSTextView.menu(for:)` gives them for this selection.
    fn context_menu_items(&self, selected: &str) -> Vec<(MenuItem, Choice)> {
        let mut items = Vec::new();
        let separator = || (MenuItem::separator(), Choice::None);
        let word = selected.trim();
        let misspelled = !word.is_empty()
            && !word.contains(char::is_whitespace)
            && native::check_text(word, checking::SPELLING, self.spell_tag, None).iter().any(|(range, finding)| {
                *finding == Finding::Misspelling
                    && utf16_to_byte(word, range.start) == 0
                    && utf16_to_byte(word, range.end) == word.len()
            });
        if misspelled {
            let guesses = native::spell_guesses(word, self.spell_tag);
            if guesses.is_empty() {
                items.push((MenuItem::new("No Guesses Found", false), Choice::None));
            }
            for guess in guesses {
                items.push((MenuItem::new(guess.clone(), true), Choice::Guess(guess)));
            }
            items.push(separator());
            items.push((MenuItem::new("Ignore Spelling", true), Choice::Ignore(word.to_owned())));
            items.push((MenuItem::new("Learn Spelling", true), Choice::Learn(word.to_owned())));
            items.push(separator());
        }
        let has_selection = !word.is_empty();
        if has_selection {
            let quoted = if word.chars().count() > 30 {
                format!("{}…", word.chars().take(30).collect::<String>())
            } else {
                word.to_owned()
            };
            items.push((MenuItem::new(format!("Look Up “{quoted}”"), true), Choice::LookUp(word.to_owned())));
            items.push((MenuItem::new(format!("Translate “{quoted}”"), false), Choice::None));
            items.push(separator());
            items.push((MenuItem::new("Search With Google", true), Choice::Search(word.to_owned())));
            items.push(separator());
        }
        items.push((MenuItem::new("Cut", has_selection), Choice::Cut));
        items.push((MenuItem::new("Copy", has_selection), Choice::Copy));
        items.push((MenuItem::new("Paste", true), Choice::Paste));
        items.push((MenuItem::new("Paste and Match Style", true), Choice::PasteAndMatchStyle));
        items.push(separator());
        if has_selection {
            items.push((MenuItem::new("Share…", false), Choice::None));
            items.push(separator());
        }
        items.push(separator());
        for title in ["Show Writing Tools", "Proofread", "Rewrite"] {
            items.push((MenuItem::new(title, false), Choice::None));
        }
        items.push(separator());
        let checks = self.checks;
        let action = |title: &str, enabled: bool, checked: bool, make: fn() -> Box<dyn Action>| {
            let mut item = MenuItem::new(title, enabled).nested(1);
            item.checked = checked;
            (item, Choice::Action(make))
        };
        items.push((MenuItem::new("Spelling and Grammar", true), Choice::None));
        items.push(action("Show Spelling and Grammar", true, false, || Box::new(services::ShowSpellingAndGrammar)));
        items.push(action("Check Document Now", true, false, || Box::new(services::CheckDocumentNow)));
        items.push((MenuItem::separator().nested(1), Choice::None));
        items.push(action("Check Spelling While Typing", true, checks.spelling, || {
            Box::new(services::ToggleContinuousSpellChecking)
        }));
        items.push(action("Check Grammar With Spelling", true, checks.grammar, || {
            Box::new(services::ToggleGrammarChecking)
        }));
        items.push(action("Correct Spelling Automatically", true, checks.correction, || {
            Box::new(services::ToggleAutomaticSpellingCorrection)
        }));
        items.push((MenuItem::new("Substitutions", true), Choice::None));
        for title in ["Replace Quotes", "Replace Dashes", "Add Links", "Replace Text"] {
            items.push((MenuItem::new(title, false).nested(1), Choice::None));
        }
        items.push((MenuItem::separator().nested(1), Choice::None));
        items.push(action("Show Substitutions", true, false, || Box::new(services::ShowSubstitutions)));
        items.push((MenuItem::separator().nested(1), Choice::None));
        items.push(action("Smart Copy/Paste", true, checks.smart_copy_paste, || {
            Box::new(services::ToggleSmartCopyPaste)
        }));
        items.push(action("Smart Quotes", true, checks.quotes, || Box::new(services::ToggleSmartQuotes)));
        items.push(action("Smart Dashes", true, checks.dashes, || Box::new(services::ToggleSmartDashes)));
        items.push(action("Smart Links", true, checks.links, || Box::new(services::ToggleSmartLinks)));
        items.push(action("Data Detectors", true, checks.data_detectors, || Box::new(services::ToggleDataDetectors)));
        items.push(action("Text Replacement", true, checks.replacement, || Box::new(services::ToggleTextReplacement)));
        items.push((MenuItem::new("Transformations", true), Choice::None));
        items.push(action("Make Upper Case", true, false, || Box::new(services::UppercaseWord)));
        items.push(action("Make Lower Case", true, false, || Box::new(services::LowercaseWord)));
        items.push(action("Capitalize", true, false, || Box::new(services::CapitalizeWord)));
        items.push((MenuItem::new("Speech", true), Choice::None));
        items.push(action("Start Speaking", true, false, || Box::new(services::StartSpeaking)));
        items.push(action("Stop Speaking", true, false, || Box::new(services::StopSpeaking)));
        items.push((MenuItem::new("Layout Orientation", true), Choice::None));
        let mut horizontal = MenuItem::new("Horizontal", true).nested(1);
        horizontal.checked = true;
        items.push((horizontal, Choice::None));
        items.push((MenuItem::new("Vertical", false).nested(1), Choice::None));
        items
    }

    fn choose(
        &mut self,
        choice: Choice,
        field: Field,
        view: Option<*mut std::ffi::c_void>,
        point: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::None => {}
            Choice::Guess(guess) => {
                self.undo_name = Some("Change Spelling");
                self.replace_selection(field, &guess, cx);
            }
            Choice::Ignore(word) => {
                native::spell_ignore(&word, self.spell_tag);
                self.schedule_check(cx);
                cx.notify();
            }
            Choice::Learn(word) => {
                native::spell_learn(&word);
                self.schedule_check(cx);
                cx.notify();
            }
            Choice::LookUp(word) => {
                if let Some(view) = view {
                    // SAFETY: the window's own view, live while the window is, on the main thread.
                    unsafe { native::look_up(view, f64::from(point.x), f64::from(point.y), &word) };
                }
            }
            Choice::Search(text) => {
                let query: String = text
                    .bytes()
                    .map(|byte| match byte {
                        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                            (byte as char).to_string()
                        }
                        b' ' => "+".to_owned(),
                        _ => format!("%{byte:02X}"),
                    })
                    .collect();
                cx.emit(NoteEditorEvent::OpenLink(format!("https://www.google.com/search?q={query}")));
            }
            Choice::Cut => self.cut(window, cx),
            Choice::Copy => self.copy(window, cx),
            Choice::Paste => self.paste(false, window, cx),
            Choice::PasteAndMatchStyle => self.paste(true, window, cx),
            Choice::Action(make) => window.dispatch_action(make(), cx),
        }
    }
}
