//! The note's context menu, as the Mac app's note editor (an `NSTextView`) shows it on a secondary click: the
//! checker's guesses for a misspelled word with Ignore and Learn Spelling, Look Up, Search With Google, the clipboard's
//! items, and the Spelling and Grammar, Substitutions, Transformations, Speech and Layout Orientation submenus, which
//! tick the editor's checks. A click outside the selection selects the word under it first, as a text view does.
//!
//! Translate shows the system's translation popover over the selection, Share… the share picker for its text, and
//! Substitutions' Replace Quotes, Replace Dashes, Add Links and Replace Text rewrite the selection as the checker
//! finds it, as a text view's `replaceQuotesInSelection:` and its siblings do. Shown and unavailable: the vertical
//! layout, which the editor does not lay out.

use gpui::{Action, Context, MouseDownEvent, Window};
use openarc_native::{
    MenuItem,
    commands::{self as native, Finding, checking},
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::{Field, NoteEditor, NoteEditorEvent, utf16_to_byte};
use crate::ui::settings::ts;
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
    CopyDetected(String),
    OpenDetected(String),
    Paste,
    PasteAndMatchStyle,
    Translate(String),
    Share(String),
    /// Rewrites the selection with the checker's findings of these types (see `checking`).
    Substitute(u64),
    WritingTools(&'static str),
    Action(fn() -> Box<dyn Action>),
}

impl NoteEditor {
    /// A secondary click in the note: the word under it selected, unless the selection holds it, then the menu.
    pub(super) fn show_context_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.missing {
            return;
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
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
        let mut items =
            Self::context_menu_items(&selected, self.spell_tag, self.checks, self.writing_tools.is_available());
        if cfg!(target_os = "macos") && self.checks.data_detectors {
            let text = area.document.text();
            let before = text[..index].rsplit('\n').next().unwrap_or_default();
            let after = text[index..].split('\n').next().unwrap_or_default();
            let paragraph = &text[index - before.len()..index + after.len()];
            if let Some([value, app, url]) = native::detect_at(paragraph, before.encode_utf16().count()) {
                items.insert(0, (MenuItem::separator(), Choice::None));
                let label = format!("{} “{}”", ts("browser.menu.copy"), value);
                items.insert(0, (MenuItem::new(label, true), Choice::CopyDetected(value)));
                if !app.is_empty() && !url.is_empty() {
                    let title = crate::ui::settings::tf("browser.downloads.open_in_app", &[&app]);
                    items.insert(1, (MenuItem::new(title, true), Choice::OpenDetected(url)));
                }
            }
        }
        let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
        let point = event.position;
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, point, &menu).await else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| this.choose(choice, field, point, window, cx)).ok();
        })
        .detach();
    }

    /// The items, as `NSTextView.menu(for:)` gives them for this selection.
    fn context_menu_items(
        selected: &str,
        spell_tag: i64,
        checks: services::TextChecks,
        writing_tools: bool,
    ) -> Vec<(MenuItem, Choice)> {
        let mac = cfg!(target_os = "macos");
        let mut items = Vec::new();
        let separator = || (MenuItem::separator(), Choice::None);
        let word = selected.trim();
        let misspelled = mac
            && !word.is_empty()
            && !word.contains(char::is_whitespace)
            && native::check_text(word, checking::SPELLING, spell_tag, None).iter().any(|(range, finding)| {
                *finding == Finding::Misspelling
                    && utf16_to_byte(word, range.start) == 0
                    && utf16_to_byte(word, range.end) == word.len()
            });
        if misspelled {
            let guesses = native::spell_guesses(word, spell_tag);
            if guesses.is_empty() {
                items.push((MenuItem::new(ts("browser.spelling.no_guesses"), false), Choice::None));
            }
            for guess in guesses {
                items.push((MenuItem::new(guess.clone(), true), Choice::Guess(guess)));
            }
            items.push(separator());
            items.push((MenuItem::new(ts("browser.spelling.ignore"), true), Choice::Ignore(word.to_owned())));
            items.push((MenuItem::new(ts("browser.spelling.learn"), true), Choice::Learn(word.to_owned())));
            items.push(separator());
        }
        let has_selection = !word.is_empty();
        if mac && has_selection {
            let quoted = if word.chars().count() > 30 {
                format!("{}…", word.chars().take(30).collect::<String>())
            } else {
                word.to_owned()
            };
            items.push((
                MenuItem::new(crate::ui::settings::tf("browser.context.look_up", &[&quoted]), true),
                Choice::LookUp(word.to_owned()),
            ));
            items.push((
                MenuItem::new(crate::ui::settings::tf("browser.context.translate_selection", &[&quoted]), true),
                Choice::Translate(word.to_owned()),
            ));
            items.push(separator());
        }
        if has_selection {
            items
                .push((MenuItem::new(ts("browser.context.search_with_google"), true), Choice::Search(word.to_owned())));
            items.push(separator());
        }
        items.push((MenuItem::new(ts("browser.menu.cut"), has_selection), Choice::Cut));
        items.push((MenuItem::new(ts("browser.menu.copy"), has_selection), Choice::Copy));
        items.push((MenuItem::new(ts("browser.menu.paste"), true), Choice::Paste));
        items.push((MenuItem::new(ts("browser.menu.paste_and_match_style"), true), Choice::PasteAndMatchStyle));
        if has_selection && crate::platform::SHARES {
            items.push(separator());
            items.push((MenuItem::new(ts("browser.menu.share_tab"), true), Choice::Share(selected.to_owned())));
        }
        items.push(separator());
        if mac {
            // The system takes the action by its English name; the menu shows the person's words.
            for (action, title) in [
                ("Show Writing Tools", "browser.writing_tools.show"),
                ("Proofread", "browser.writing_tools.proofread"),
                ("Rewrite", "browser.writing_tools.rewrite"),
            ] {
                let item = MenuItem::new(ts(title), writing_tools);
                items.push((item, Choice::WritingTools(action)));
            }
            items.push(separator());
        }
        let action = |title: &str, enabled: bool, checked: bool, make: fn() -> Box<dyn Action>| {
            let mut item = MenuItem::new(title, enabled).nested(1);
            item.checked = checked;
            (item, Choice::Action(make))
        };
        if mac {
            items.push((MenuItem::new(ts("browser.menu.spelling"), true), Choice::None));
            items.push(action(ts("browser.menu.show_spelling"), true, false, || {
                Box::new(services::ShowSpellingAndGrammar)
            }));
            items.push(action(ts("browser.menu.check_document"), true, false, || Box::new(services::CheckDocumentNow)));
            items.push((MenuItem::separator().nested(1), Choice::None));
            items.push(action(ts("browser.menu.check_while_typing"), true, checks.spelling, || {
                Box::new(services::ToggleContinuousSpellChecking)
            }));
            items.push(action(ts("browser.menu.check_grammar"), true, checks.grammar, || {
                Box::new(services::ToggleGrammarChecking)
            }));
            items.push(action(ts("browser.menu.correct_spelling"), true, checks.correction, || {
                Box::new(services::ToggleAutomaticSpellingCorrection)
            }));
        }
        items.push((MenuItem::new(ts("browser.menu.substitutions"), true), Choice::None));
        if mac {
            for (title, types) in [
                ("browser.notes.undo.replace_quotes", checking::QUOTE),
                ("browser.notes.undo.replace_dashes", checking::DASH),
                ("browser.notes.undo.add_links", checking::LINK),
                ("browser.notes.undo.replace_text", checking::REPLACEMENT),
            ] {
                items.push((MenuItem::new(ts(title), has_selection).nested(1), Choice::Substitute(types)));
            }
            items.push((MenuItem::separator().nested(1), Choice::None));
            items.push(action(ts("browser.menu.show_substitutions"), true, false, || {
                Box::new(services::ShowSubstitutions)
            }));
            items.push((MenuItem::separator().nested(1), Choice::None));
        }
        // Smart spacing and link detection are implemented by the editor on every desktop.
        items.push(action(ts("browser.menu.smart_copy_paste"), true, checks.smart_copy_paste, || {
            Box::new(services::ToggleSmartCopyPaste)
        }));
        if mac {
            items.push(action(ts("browser.menu.smart_quotes"), true, checks.quotes, || {
                Box::new(services::ToggleSmartQuotes)
            }));
            items.push(action(ts("browser.menu.smart_dashes"), true, checks.dashes, || {
                Box::new(services::ToggleSmartDashes)
            }));
        }
        items.push(action(ts("browser.menu.smart_links"), true, checks.links, || Box::new(services::ToggleSmartLinks)));
        if mac {
            items.push(action(ts("browser.menu.data_detectors"), true, checks.data_detectors, || {
                Box::new(services::ToggleDataDetectors)
            }));
            items.push(action(ts("browser.menu.text_replacement"), true, checks.replacement, || {
                Box::new(services::ToggleTextReplacement)
            }));
        }
        items.push((MenuItem::new(ts("browser.menu.transformations"), true), Choice::None));
        items.push(action(ts("browser.menu.upper_case"), true, false, || Box::new(services::UppercaseWord)));
        items.push(action(ts("browser.menu.lower_case"), true, false, || Box::new(services::LowercaseWord)));
        items.push(action(ts("browser.menu.capitalize"), true, false, || Box::new(services::CapitalizeWord)));
        if mac {
            items.push((MenuItem::new(ts("browser.menu.speech"), true), Choice::None));
            items.push(action(ts("browser.menu.start_speaking"), true, false, || Box::new(services::StartSpeaking)));
            items.push(action(ts("browser.menu.stop_speaking"), true, false, || Box::new(services::StopSpeaking)));
            items.push((MenuItem::new(ts("browser.menu.layout_orientation"), true), Choice::None));
            let mut horizontal = MenuItem::new(ts("browser.menu.layout_horizontal"), true).nested(1);
            horizontal.checked = true;
            items.push((horizontal, Choice::None));
            items.push((MenuItem::new(ts("browser.menu.layout_vertical"), false).nested(1), Choice::None));
        }
        items
    }

    /// The selection's bounds in the window, (x, y, width, height) in points, or a point's when it shows none.
    fn selection_rect(&self, field: Field, point: gpui::Point<gpui::Pixels>) -> (f64, f64, f64, f64) {
        let rects = self.selection_rects(field, &self.area(field).selection);
        let value = |pixels: gpui::Pixels| f64::from(f32::from(pixels));
        match rects.iter().copied().reduce(|union, rect| union.union(&rect)) {
            Some(union) => {
                let origin = union.origin + self.origin;
                (value(origin.x), value(origin.y), value(union.size.width), value(union.size.height))
            }
            None => (value(point.x), value(point.y), 1., 1.),
        }
    }

    /// Substitutions' Replace Quotes, Replace Dashes, Add Links and Replace Text: what the checker finds of `types`
    /// in the selection rewritten in one undo step, links as link marks, the selection kept around the result.
    fn substitute_in_selection(&mut self, field: Field, types: u64, cx: &mut Context<Self>) {
        let area = self.area(field);
        let selection = area.selection.clone();
        if selection.is_empty() {
            return;
        }
        let text = area.document.text()[selection.clone()].to_owned();
        let mut findings = native::check_text(&text, types, self.spell_tag, None);
        findings.retain(|(_, finding)| matches!(finding, Finding::Replace(_) | Finding::Link(_)));
        if findings.is_empty() {
            return;
        }
        findings.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        self.undo_name = Some(ts(match types {
            checking::QUOTE => "browser.notes.undo.replace_quotes",
            checking::DASH => "browser.notes.undo.replace_dashes",
            checking::LINK => "browser.notes.undo.add_links",
            _ => "browser.notes.undo.replace_text",
        }));
        self.snapshot(false);
        let area = self.area_mut(field);
        let mut grown = 0isize;
        for (range, finding) in findings {
            let range =
                selection.start + utf16_to_byte(&text, range.start)..selection.start + utf16_to_byte(&text, range.end);
            match finding {
                Finding::Replace(replacement) => {
                    let marks = area.document.marks_at(range.start).clone();
                    grown += replacement.len() as isize - range.len() as isize;
                    area.document.replace(range, &replacement, &marks);
                }
                Finding::Link(url) => area.document.set_link(Some(&url), &range),
                _ => {}
            }
        }
        let end = (selection.end as isize + grown) as usize;
        area.select(selection.start, end);
        self.changed(field, cx);
    }

    fn choose(
        &mut self,
        choice: Choice,
        field: Field,
        point: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::None => {}
            Choice::Guess(guess) => {
                self.undo_name = Some(ts("browser.notes.undo.change_spelling"));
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
                if let Some(view) = crate::platform::native_view(window) {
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
            Choice::CopyDetected(value) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(value)),
            Choice::OpenDetected(url) => cx.open_url(&url),
            Choice::Paste => self.paste(false, window, cx),
            Choice::PasteAndMatchStyle => self.paste(true, window, cx),
            Choice::Translate(text) => {
                if let Some(view) = crate::platform::native_view(window) {
                    // SAFETY: the window's own view, live while the window is, on the main thread.
                    unsafe { native::translate(view, self.selection_rect(field, point), &text) };
                }
            }
            Choice::Share(text) => crate::platform::share_text(window, self.selection_rect(field, point), &text),
            Choice::Substitute(types) => self.substitute_in_selection(field, types, cx),
            Choice::WritingTools(title) => self.perform_writing_tools(title),
            Choice::Action(make) => window.dispatch_action(make(), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_actions_follow_available_text_services() {
        let items = NoteEditor::context_menu_items("some text", 0, services::TextChecks::default(), false);
        let has = |key| items.iter().any(|(item, _)| item.title.as_deref() == Some(ts(key)));
        for key in [
            "browser.menu.smart_copy_paste",
            "browser.menu.smart_links",
            "browser.menu.upper_case",
            "browser.context.search_with_google",
        ] {
            assert!(has(key), "{key}");
        }
        for key in [
            "browser.menu.spelling",
            "browser.menu.speech",
            "browser.menu.show_substitutions",
            "browser.menu.data_detectors",
        ] {
            assert_eq!(has(key), cfg!(target_os = "macos"), "{key}");
        }
        assert_eq!(items.iter().any(|(_, c)| matches!(c, Choice::Share(_))), crate::platform::SHARES);
        assert_eq!(items.iter().any(|(_, c)| matches!(c, Choice::Translate(_))), cfg!(target_os = "macos"));
        assert_eq!(items.iter().any(|(_, c)| matches!(c, Choice::LookUp(_))), cfg!(target_os = "macos"));
        assert!(!items.windows(2).any(|pair| pair.iter().all(|(item, _)| item.title.is_none())));
    }
}
