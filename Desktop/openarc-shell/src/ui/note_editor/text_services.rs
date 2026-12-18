//! The Edit menu's text commands in a note, as an `NSTextView` takes them in the Mac app's note editor: Undo, Redo,
//! Delete, Paste and Match Style, Format ▸ Font, Transformations and Speech, and the spelling checker's work, which
//! the system's `NSSpellChecker` does: misspellings and grammar marked while typing, Check Document Now, the Spelling
//! and Grammar panel, automatic correction, smart quotes, dashes, links and text replacement as the person types,
//! and smart copy and paste of words.

use std::{ops::Range, time::Duration};

use gpui::{Bounds, Context, Pixels, Window, point, px, size};
use openarc_native::commands::{self as native, Finding, checking};

use super::{Field, NoteEditor};
use crate::ui::settings::ts;
use crate::{
    notes::document::{Mark, byte_to_utf16, utf16_to_byte},
    ui::text_services::{self as services, TextChecks, Transformation},
};

/// Checking waits for typing to pause this long, as a text view's continuous checking does.
const CHECK_DELAY: Duration = Duration::from_millis(300);
/// The spelling marker's dots: their diameter and the step between them.
const DOT: f32 = 2.5;
const DOT_STEP: f32 = 4.;

/// What the checker marked in the text.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Marked {
    pub range: Range<usize>,
    pub grammar: bool,
}

/// The note editor's checks as a fresh `NSTextView` in `BrowserNoteEditorView` has them: spelling while typing
/// off, grammar with it on, smart copy and paste and links on; smart quotes, dashes and text replacement off, as
/// that editor turns them off; automatic correction as the system's Text Input settings say.
pub(super) fn default_checks() -> TextChecks {
    let system = native::substitution_defaults();
    TextChecks {
        spelling: false,
        grammar: true,
        correction: system.correction,
        smart_copy_paste: true,
        quotes: false,
        dashes: false,
        links: true,
        data_detectors: false,
        replacement: false,
    }
}

impl NoteEditor {
    /// The field's selection, or the word the caret is in, for the transformations.
    fn transform(&mut self, transformation: Transformation, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let area = self.area(field);
        let range = services::transformation_range(area.document.text(), area.selection.clone());
        if range.is_empty() {
            return;
        }
        self.snapshot(false);
        let area = self.area_mut(field);
        // Run by run, from the end, so each part keeps its marks and the earlier offsets hold.
        let mut runs: Vec<(Range<usize>, crate::notes::document::Marks)> = Vec::new();
        for (offset, character) in area.document.text()[range.clone()].char_indices() {
            let start = range.start + offset;
            let marks = area.document.marks_at(start).clone();
            match runs.last_mut() {
                Some((run, run_marks)) if *run_marks == marks => run.end = start + character.len_utf8(),
                _ => runs.push((start..start + character.len_utf8(), marks)),
            }
        }
        let mut grown = 0isize;
        for (run, marks) in runs.iter().rev() {
            let text = area.document.text()[run.clone()].to_owned();
            let changed = transformation.apply(&text);
            grown += changed.len() as isize - text.len() as isize;
            area.document.replace(run.clone(), &changed, marks);
        }
        let end = (range.end as isize + grown) as usize;
        area.select(range.start, end);
        self.changed(field, cx);
    }

    /// Start Speaking: the selection, or the whole field without one.
    fn start_speaking(&mut self, window: &mut Window) {
        let area = self.area(self.focused(window));
        let text = if area.selection.is_empty() {
            area.document.text().to_owned()
        } else {
            area.document.text()[area.selection.clone()].to_owned()
        };
        native::start_speaking(&text.replace(crate::notes::document::IMAGE_CHARACTER, ""));
    }

    /// Delete: the selection goes, with a space beside a whole word when Smart Copy/Paste is on.
    fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.focused(window);
        let range = self.smart_delete_range(field);
        self.undo_name = Some(ts("browser.menu.delete"));
        self.delete_range(field, range, cx);
    }

    /// The selection widened by one space when it is a whole word between spaces, as smart delete takes it.
    pub(super) fn smart_delete_range(&self, field: Field) -> Range<usize> {
        let area = self.area(field);
        let range = area.selection.clone();
        if !self.checks.smart_copy_paste || range.is_empty() {
            return range;
        }
        let text = area.document.text();
        let before = text[..range.start].chars().next_back();
        let after = text[range.end..].chars().next();
        let selected = &text[range.clone()];
        let word_edges = selected.chars().next().is_some_and(char::is_alphanumeric)
            && selected.chars().next_back().is_some_and(char::is_alphanumeric);
        match (before, after) {
            (Some(' '), Some(' ')) if word_edges => range.start..range.end + 1,
            (Some(' '), None | Some('\n')) if word_edges => range.start - 1..range.end,
            _ => range,
        }
    }

    /// Plain text pasted between words gets the spaces smart paste adds.
    pub(super) fn smart_paste_text(&self, field: Field, text: &str) -> String {
        if !self.checks.smart_copy_paste || text.is_empty() {
            return text.to_owned();
        }
        let area = self.area(field);
        let document = area.document.text();
        let word = |character: Option<char>| character.is_some_and(char::is_alphanumeric);
        let mut out = String::new();
        if word(document[..area.selection.start].chars().next_back()) && word(text.chars().next()) {
            out.push(' ');
        }
        out.push_str(text);
        if word(document[area.selection.end..].chars().next()) && word(text.chars().next_back()) {
            out.push(' ');
        }
        out
    }

    fn toggle_check(&mut self, change: impl FnOnce(&mut TextChecks), cx: &mut Context<Self>) {
        change(&mut self.checks);
        services::set_checks(self.checks, cx);
        self.schedule_check(cx);
        cx.notify();
    }

    /// The text changed or the checks did: the checker looks again once typing pauses.
    pub(super) fn schedule_check(&mut self, cx: &mut Context<Self>) {
        if !self.checks.spelling && self.marked.is_empty() {
            return;
        }
        self.check_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_DELAY).await;
            this.update(cx, |this, cx| {
                this.check_now();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Marks the body's misspellings and, with grammar on, its grammar; the word being typed waits until it ends.
    fn check_now(&mut self) {
        self.marked.clear();
        // Grammar is checked with spelling only, as a text view checks it.
        if !self.checks.spelling {
            return;
        }
        let types = if self.checks.grammar { checking::SPELLING | checking::GRAMMAR } else { checking::SPELLING };
        let text = self.body.document.text().to_owned();
        let caret = (self.body.selection.is_empty() && self.field == Field::Body).then(|| self.body.caret());
        for (range, finding) in native::check_text(&text, types, self.spell_tag, None) {
            let range = utf16_to_byte(&text, range.start)..utf16_to_byte(&text, range.end);
            let grammar = finding == Finding::Grammar;
            if !grammar && caret.is_some_and(|caret| caret == range.end) {
                continue;
            }
            if matches!(finding, Finding::Misspelling | Finding::Grammar) {
                self.marked.push(Marked { range, grammar });
            }
        }
    }

    /// Check Document Now: the next misspelled word after the selection is selected, and the Spelling and Grammar
    /// panel shows it.
    fn check_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.body.document.text().to_owned();
        let findings = native::check_text(&text, checking::SPELLING, self.spell_tag, None);
        let words: Vec<Range<usize>> = findings
            .into_iter()
            .filter(|(_, finding)| *finding == Finding::Misspelling)
            .map(|(range, _)| utf16_to_byte(&text, range.start)..utf16_to_byte(&text, range.end))
            .collect();
        let from = self.body.selection.end;
        let next = words.iter().find(|word| word.start >= from).or(words.first()).cloned();
        if let Some(word) = &next {
            self.focus_field(Field::Body, window, cx);
            self.body.select(word.start, word.end);
            self.reveal_caret = true;
        }
        if native::spelling_panel_shown() || next.is_none() {
            native::show_spelling_panel(next.map(|word| &text[word]).unwrap_or_default());
        }
        cx.notify();
    }

    fn show_spelling_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.body.document.text()[self.body.selection.clone()].to_owned();
        if selected.is_empty() {
            self.check_document(window, cx);
        }
        let selected = self.body.document.text()[self.body.selection.clone()].to_owned();
        native::show_spelling_panel(&selected);
    }

    /// The Spelling and Grammar panel's Change: the selected misspelling becomes `word`.
    pub(super) fn change_spelling(&mut self, word: &str, cx: &mut Context<Self>) {
        if self.body.selection.is_empty() {
            return;
        }
        self.insert(Field::Body, None, word, cx);
    }

    /// The panel's Ignore: the word stops counting as misspelled in this note.
    pub(super) fn ignore_spelling(&mut self, word: &str, cx: &mut Context<Self>) {
        let selected = self.body.document.text()[self.body.selection.clone()].to_owned();
        let word = if word.is_empty() { selected } else { word.to_owned() };
        if !word.is_empty() {
            native::spell_ignore(&word, self.spell_tag);
            self.check_now();
            cx.notify();
        }
    }

    /// A character was typed into the body at `caret`: smart quotes, dashes, text replacement and automatic
    /// correction finish what it ends, as a text view's do.
    pub(super) fn after_typing(&mut self, typed: &str, caret: usize) {
        let checks = self.checks;
        let mut types = 0;
        if checks.quotes {
            types |= checking::QUOTE;
        }
        if checks.dashes {
            types |= checking::DASH;
        }
        if checks.replacement {
            types |= checking::REPLACEMENT;
        }
        if checks.correction {
            types |= checking::CORRECTION;
        }
        let ends_word = typed.chars().next().is_some_and(|character| !character.is_alphanumeric());
        if types == 0 || !(ends_word || typed == "\"" || typed == "'") {
            return;
        }
        let paragraph = self.body.document.paragraph_range(self.body.document.paragraph_at(caret.saturating_sub(1)));
        let start = paragraph.start;
        let prefix = self.body.document.text()[start..caret].to_owned();
        let end = byte_to_utf16(&prefix, prefix.len());
        let typed_units = typed.encode_utf16().count();
        // Only what ends at the caret, or at the word the typed character closed.
        let mut findings: Vec<(Range<usize>, String)> = native::check_text(&prefix, types, self.spell_tag, None)
            .into_iter()
            .filter_map(|(range, finding)| match finding {
                Finding::Replace(text) if range.end == end || range.end + typed_units == end => Some((range, text)),
                _ => None,
            })
            .collect();
        findings.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut moved = 0isize;
        for (range, text) in findings {
            let range = start + utf16_to_byte(&prefix, range.start)..start + utf16_to_byte(&prefix, range.end);
            let marks = self.body.document.marks_at(range.start).clone();
            moved += text.len() as isize - range.len() as isize;
            self.body.document.replace(range, &text, &marks);
        }
        if moved != 0 {
            let caret = (caret as isize + moved) as usize;
            self.body.select(caret, caret);
        }
    }

    /// Smart Links: an address typed before a space or a line break becomes a link.
    pub(super) fn links_typed_addresses(&self) -> bool {
        self.checks.links
    }

    /// The marker under each misspelled or ungrammatical run, a row of dots under its glyphs: red for spelling,
    /// green for grammar.
    pub(super) fn paint_marked(&self, origin: gpui::Point<Pixels>, window: &mut Window) {
        let Some(layout) = self.layout.as_ref() else { return };
        let field_origin = origin + Self::field_origin(layout, Field::Body);
        for marked in &self.marked {
            let color: gpui::Hsla =
                if marked.grammar { gpui::rgb(0x34c759).into() } else { gpui::rgb(0xff3b30).into() };
            for (start, width) in self.marker_spans(&marked.range) {
                let mut x = f32::from(start.x);
                let end = x + f32::from(width);
                while x + DOT <= end + 0.5 {
                    window.paint_quad(
                        gpui::fill(Bounds::new(field_origin + point(px(x), start.y), size(px(DOT), px(DOT))), color)
                            .corner_radii(px(DOT / 2.)),
                    );
                    x += DOT_STEP;
                }
            }
        }
    }

    /// Where the marker of a run of the body goes on each line it takes: its start, just under the glyphs, and width.
    fn marker_spans(&self, range: &Range<usize>) -> Vec<(gpui::Point<Pixels>, Pixels)> {
        let Some(layout) = self.layout.as_ref() else { return Vec::new() };
        let mut spans = Vec::new();
        for paragraph in &layout.body.paragraphs {
            let paragraph_range = &paragraph.range;
            if paragraph.image.is_some() || range.end <= paragraph_range.start || range.start >= paragraph_range.end {
                continue;
            }
            let start = range.start.max(paragraph_range.start) - paragraph_range.start;
            let end = range.end.min(paragraph_range.end) - paragraph_range.start;
            let glyphs_bottom = (paragraph.line_height - paragraph.ascent - paragraph.descent) / 2.
                + paragraph.shift
                + paragraph.ascent
                + paragraph.descent;
            if let Some(lines) = &paragraph.inline {
                for line in lines {
                    if end <= line.range.start || start >= line.range.end {
                        continue;
                    }
                    let x1 = line.x_for(start.max(line.range.start));
                    let x2 = line.x_for(end.min(line.range.end));
                    let y = paragraph.top + line.top + line.text_top + glyphs_bottom - px(DOT / 2.);
                    spans.push((point(paragraph.x + x1, y), x2 - x1));
                }
                continue;
            }
            let line = &paragraph.line;
            let mut starts = vec![0usize];
            for boundary in line.wrap_boundaries() {
                starts.push(line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index);
            }
            for (row, line_start) in starts.iter().enumerate() {
                let line_end = starts.get(row + 1).copied().unwrap_or(paragraph_range.len());
                if end <= *line_start || start >= line_end {
                    continue;
                }
                let base = line.unwrapped_layout.x_for_index(*line_start);
                let x1 = line.unwrapped_layout.x_for_index(start.max(*line_start)) - base;
                let x2 = line.unwrapped_layout.x_for_index(end.min(line_end)) - base;
                let glyphs_bottom = (paragraph.line_height - paragraph.ascent - paragraph.descent) / 2.
                    + paragraph.shift
                    + paragraph.ascent
                    + paragraph.descent;
                let y = paragraph.top + paragraph.line_height * row as f32 + glyphs_bottom - px(DOT / 2.);
                spans.push((point(paragraph.x + x1, y), x2 - x1));
            }
        }
        spans
    }

    /// The actions of this file, on the editor's root.
    pub(super) fn text_service_actions(
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::InteractiveElement as _;
        root.on_action(cx.listener(|this, _: &services::Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &services::Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|this, _: &services::Delete, window, cx| this.delete_selection(window, cx)))
            .on_action(cx.listener(|this, _: &services::PasteAndMatchStyle, window, cx| this.paste(true, window, cx)))
            .on_action(cx.listener(|this, _: &services::Bold, window, cx| this.toggle(Mark::Bold, window, cx)))
            .on_action(cx.listener(|this, _: &services::Italic, window, cx| this.toggle(Mark::Italic, window, cx)))
            .on_action(
                cx.listener(|this, _: &services::Underline, window, cx| this.toggle(Mark::Underline, window, cx)),
            )
            .on_action(cx.listener(|this, _: &services::UppercaseWord, window, cx| {
                this.transform(Transformation::Upper, window, cx)
            }))
            .on_action(cx.listener(|this, _: &services::LowercaseWord, window, cx| {
                this.transform(Transformation::Lower, window, cx)
            }))
            .on_action(cx.listener(|this, _: &services::CapitalizeWord, window, cx| {
                this.transform(Transformation::Capitalize, window, cx)
            }))
            .on_action(cx.listener(|this, _: &services::StartSpeaking, window, _| this.start_speaking(window)))
            .on_action(cx.listener(|_, _: &services::StopSpeaking, _, _| native::stop_speaking()))
            .on_action(cx.listener(|this, _: &services::ShowSpellingAndGrammar, window, cx| {
                this.show_spelling_panel(window, cx)
            }))
            .on_action(cx.listener(|this, _: &services::CheckDocumentNow, window, cx| this.check_document(window, cx)))
            .on_action(cx.listener(|this, _: &services::ToggleContinuousSpellChecking, _, cx| {
                this.toggle_check(|checks| checks.spelling = !checks.spelling, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleGrammarChecking, _, cx| {
                this.toggle_check(|checks| checks.grammar = !checks.grammar, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleAutomaticSpellingCorrection, _, cx| {
                this.toggle_check(|checks| checks.correction = !checks.correction, cx)
            }))
            .on_action(
                cx.listener(|this, action: &services::ChangeSpelling, _, cx| this.change_spelling(&action.0, cx)),
            )
            .on_action(
                cx.listener(|this, action: &services::IgnoreSpelling, _, cx| this.ignore_spelling(&action.0, cx)),
            )
            .on_action(cx.listener(|_, _: &services::ShowSubstitutions, _, _| native::show_substitutions_panel()))
            .on_action(cx.listener(|this, _: &services::ToggleSmartCopyPaste, _, cx| {
                this.toggle_check(|checks| checks.smart_copy_paste = !checks.smart_copy_paste, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleSmartQuotes, _, cx| {
                this.toggle_check(|checks| checks.quotes = !checks.quotes, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleSmartDashes, _, cx| {
                this.toggle_check(|checks| checks.dashes = !checks.dashes, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleSmartLinks, _, cx| {
                this.toggle_check(|checks| checks.links = !checks.links, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleDataDetectors, _, cx| {
                this.toggle_check(|checks| checks.data_detectors = !checks.data_detectors, cx)
            }))
            .on_action(cx.listener(|this, _: &services::ToggleTextReplacement, _, cx| {
                this.toggle_check(|checks| checks.replacement = !checks.replacement, cx)
            }))
    }
}
