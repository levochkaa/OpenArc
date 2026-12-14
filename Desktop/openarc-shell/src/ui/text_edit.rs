//! The editing commands of a one-line text field, apart from drawing and input: where each key moves the caret or
//! the selection and what it deletes, as `NSTextView` does in a field editor on the Mac (AppKit's standard key
//! bindings) and as edit controls do on Windows and Linux. Offsets are UTF-8 byte offsets on grapheme boundaries.

use std::{ops::Range, sync::Mutex};

use unicode_segmentation::UnicodeSegmentation as _;

/// Where a word move to the right stops: the end of the word (the Mac, GTK) or the start of the next one (Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordEnd {
    End,
    NextStart,
}

impl WordEnd {
    pub const PLATFORM: Self = if cfg!(target_os = "windows") { Self::NextStart } else { Self::End };
}

/// A place a key moves to, from the caret or from the selection's edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    /// The line's start and end, which in a one-line field are the text's.
    LineStart,
    LineEnd,
}

impl Motion {
    /// Toward the text's start.
    fn backward(self) -> bool {
        matches!(self, Self::Left | Self::WordLeft | Self::LineStart)
    }
}

/// What an edit was, for coalescing undo: typing runs and deletion runs undo as one step each, as `NSTextView` groups
/// them; anything else is a step of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    /// A cut or kill deletes text but undoes as a separate step.
    Cut,
    Other,
}

/// Undo and Redo of a field: the states before each step, typing and deleting runs taken as one step each.
#[derive(Debug)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    /// The kind of the last edit while it can still take the next one into its step.
    run: Option<EditKind>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), run: None }
    }
}

impl<T> History<T> {
    /// At most this many steps undo.
    pub const LIMIT: usize = 100;

    /// Before an edit of `kind`: keeps `before` as a step unless the edit goes on with the run before it.
    pub fn record(&mut self, before: impl FnOnce() -> T, kind: EditKind) {
        if self.run != Some(kind) {
            self.undo.push(before());
            if self.undo.len() > Self::LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.run = matches!(kind, EditKind::Typing | EditKind::Deleting).then_some(kind);
    }

    /// The caret moved or the text was shown from outside: the next edit starts a step of its own.
    pub fn end_run(&mut self) {
        self.run = None;
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.run = None;
    }

    /// The state to go back to, keeping `now` for Redo.
    pub fn undo(&mut self, now: T) -> Option<T> {
        let before = self.undo.pop()?;
        self.redo.push(now);
        self.run = None;
        Some(before)
    }

    pub fn redo(&mut self, now: T) -> Option<T> {
        let after = self.redo.pop()?;
        self.undo.push(now);
        self.run = None;
        Some(after)
    }
}

/// Where `NSTextView` leaves the caret after Undo or Redo puts `restored` in place of `now`: after the text the step
/// put back, where the two differ, with nothing selected.
pub fn caret_after_restore(now: &str, restored: &str) -> usize {
    let prefix = now
        .char_indices()
        .zip(restored.chars())
        .find_map(|((index, a), b)| (a != b).then_some(index))
        .unwrap_or(now.len().min(restored.len()));
    let room = now.len().min(restored.len()) - prefix;
    let suffix = now
        .chars()
        .rev()
        .zip(restored.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .scan(0, |total, length| {
            *total += length;
            Some(*total)
        })
        .take_while(|total| *total <= room)
        .last()
        .unwrap_or(0);
    restored.len() - suffix
}

/// The text, the selection and which of its ends moves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    pub text: String,
    pub selection: Range<usize>,
    /// The selection's moving end is its start.
    pub reversed: bool,
}

/// What the last Control-K took, which Control-Y puts back: one for the process, as AppKit's kill buffer.
static KILL_BUFFER: Mutex<String> = Mutex::new(String::new());

impl TextEdit {
    pub fn new(text: &str, selection: Range<usize>) -> Self {
        Self { text: text.to_owned(), selection, reversed: false }
    }

    /// Keep the caret at the typed end while the whole suggested suffix remains replaceable.
    pub fn completion(text: String, from: usize) -> Self {
        let end = text.len();
        let start = if text.is_char_boundary(from) { from } else { end };
        Self { text, selection: start..end, reversed: start < end }
    }

    /// The selection's moving end: where the caret is.
    pub fn cursor(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    pub fn previous_grapheme(&self, offset: usize) -> usize {
        self.text.grapheme_indices(true).rev().find_map(|(index, _)| (index < offset).then_some(index)).unwrap_or(0)
    }

    pub fn next_grapheme(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }

    /// The text's words (UAX #29 segments with a letter or digit), as start and end offsets.
    fn words(&self) -> impl DoubleEndedIterator<Item = (usize, usize)> + '_ {
        self.text
            .split_word_bound_indices()
            .filter(|(_, segment)| segment.chars().any(char::is_alphanumeric))
            .map(|(start, segment)| (start, start + segment.len()))
    }

    /// The start of the word before `offset` (or that it is in), as Option-Left and Control-Left stop.
    pub fn word_left(&self, offset: usize) -> usize {
        self.words().rev().find_map(|(start, _)| (start < offset).then_some(start)).unwrap_or(0)
    }

    /// The end of the word after `offset` (or that it is in), or on Windows the start of the next word.
    pub fn word_right(&self, offset: usize, end: WordEnd) -> usize {
        match end {
            WordEnd::End => self.words().find_map(|(_, word_end)| (word_end > offset).then_some(word_end)),
            WordEnd::NextStart => self.words().find_map(|(start, _)| (start > offset).then_some(start)),
        }
        .unwrap_or(self.text.len())
    }

    /// What a double click at `offset` selects: the word there, or the run of spaces or the punctuation mark.
    pub fn word_range_at(&self, offset: usize) -> Range<usize> {
        if self.text.is_empty() {
            return 0..0;
        }
        let offset = offset.min(self.text.len());
        let mut last = 0..0;
        for (start, segment) in self.text.split_word_bound_indices() {
            let range = start..start + segment.len();
            if range.contains(&offset) {
                return range;
            }
            last = range;
        }
        // Past the end: the last segment, as AppKit selects the last word for a click after the text.
        last
    }

    fn target(&self, motion: Motion, from: usize, word_end: WordEnd) -> usize {
        match motion {
            Motion::Left => self.previous_grapheme(from),
            Motion::Right => self.next_grapheme(from),
            Motion::WordLeft => self.word_left(from),
            Motion::WordRight => self.word_right(from, word_end),
            Motion::LineStart => 0,
            Motion::LineEnd => self.text.len(),
        }
    }

    pub fn move_to(&mut self, offset: usize) {
        self.selection = offset..offset;
        self.reversed = false;
    }

    /// Moves the caret, the selection's moving end, to `offset`; the other end stays.
    pub fn select_to(&mut self, offset: usize) {
        if self.reversed {
            self.selection.start = offset;
        } else {
            self.selection.end = offset;
        }
        if self.selection.end < self.selection.start {
            self.reversed = !self.reversed;
            self.selection = self.selection.end..self.selection.start;
        }
    }

    /// Grows the selection to take in `offset`, as `NSTextView` extends it to a line's or the text's end: the far
    /// end stays where it is even when the caret was on the other side.
    pub fn extend_to(&mut self, offset: usize) {
        if offset <= self.selection.start {
            self.selection.start = offset;
            self.reversed = true;
        } else if offset >= self.selection.end {
            self.selection.end = offset;
            self.reversed = false;
        }
    }

    /// An arrow key: a selection collapses to its edge in the arrow's direction (a word move goes on from there);
    /// otherwise the caret moves.
    pub fn apply_motion(&mut self, motion: Motion, word_end: WordEnd) {
        let target = if self.selection.is_empty() {
            self.target(motion, self.cursor(), word_end)
        } else {
            match motion {
                Motion::Left => self.selection.start,
                Motion::Right => self.selection.end,
                Motion::WordLeft => self.word_left(self.selection.start),
                Motion::WordRight => self.word_right(self.selection.end, word_end),
                Motion::LineStart | Motion::LineEnd => self.target(motion, 0, word_end),
            }
        };
        self.move_to(target);
    }

    /// The arrow key with Shift: the caret moves and the selection follows; to a line's end the selection grows.
    pub fn apply_selection(&mut self, motion: Motion, word_end: WordEnd) {
        let target = self.target(motion, self.cursor(), word_end);
        if matches!(motion, Motion::LineStart | Motion::LineEnd) {
            self.extend_to(target);
        } else {
            self.select_to(target);
        }
    }

    /// Replaces `range` with `text` and puts the caret after it.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        self.text.replace_range(range.clone(), text);
        self.move_to(range.start + text.len());
    }

    /// What a deleting key takes: the selection, or from the caret to where `motion` goes. None when nothing.
    pub fn deletion(&self, motion: Motion, word_end: WordEnd) -> Option<Range<usize>> {
        let range = if !self.selection.is_empty() {
            self.selection.clone()
        } else {
            let cursor = self.cursor();
            let target = self.target(motion, cursor, word_end);
            if motion.backward() { target..cursor } else { cursor..target }
        };
        (!range.is_empty()).then_some(range)
    }

    /// Delete, Option-Delete, Command-Delete and their forward kinds. True when something went.
    pub fn delete(&mut self, motion: Motion, word_end: WordEnd) -> bool {
        let Some(range) = self.deletion(motion, word_end) else { return false };
        self.replace(range, "");
        true
    }

    /// Control-Delete on the Mac: the character before the caret loses its last combining mark, or goes whole.
    pub fn delete_decomposing(&mut self) -> bool {
        if !self.selection.is_empty() {
            return self.delete(Motion::Left, WordEnd::End);
        }
        let cursor = self.cursor();
        let start = self.previous_grapheme(cursor);
        if start == cursor {
            return false;
        }
        let grapheme = &self.text[start..cursor];
        let last = grapheme.char_indices().last().map_or(start, |(index, _)| start + index);
        let from = if last > start { last } else { start };
        self.replace(from..cursor, "");
        true
    }

    /// Control-K: from the caret to the line's end, or the selection, into the kill buffer.
    pub fn kill_to_end(&mut self) -> bool {
        let range = if self.selection.is_empty() { self.cursor()..self.text.len() } else { self.selection.clone() };
        if range.is_empty() {
            return false;
        }
        *KILL_BUFFER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = self.text[range.clone()].to_owned();
        self.replace(range, "");
        true
    }

    /// Control-Y: what the last Control-K took, in place of the selection.
    pub fn yank(&mut self) -> bool {
        let killed = KILL_BUFFER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        if killed.is_empty() {
            return false;
        }
        self.replace(self.selection.clone(), &killed);
        true
    }

    /// Control-T: the characters on either side of the caret change places and the caret moves past both; at the
    /// end, the last two. Nothing with a selection or at the start.
    pub fn transpose(&mut self) -> bool {
        if !self.selection.is_empty() {
            return false;
        }
        let cursor = self.cursor();
        let (middle, end) = if cursor >= self.text.len() {
            (self.previous_grapheme(self.text.len()), self.text.len())
        } else {
            (cursor, self.next_grapheme(cursor))
        };
        let start = self.previous_grapheme(middle);
        if start == middle || middle == end {
            return false;
        }
        let swapped = format!("{}{}", &self.text[middle..end], &self.text[start..middle]);
        self.text.replace_range(start..end, &swapped);
        self.move_to(end);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, caret: usize) -> TextEdit {
        TextEdit::new(text, caret..caret)
    }

    /// Option-Right and Option-Left from each offset, as NSTextView moves in a field editor.
    #[test]
    fn word_moves_stop_where_the_mac_stops() {
        let cases: [(&str, &[usize], &[usize]); 5] = [
            (
                "hello world  foo",
                &[5, 5, 5, 5, 5, 11, 11, 11, 11, 11, 11, 16, 16, 16, 16, 16, 16],
                &[0, 0, 0, 0, 0, 0, 0, 6, 6, 6, 6, 6, 6, 6, 13, 13, 13],
            ),
            ("foo.bar baz", &[7, 7, 7, 7, 7, 7, 7, 11, 11, 11, 11, 11], &[0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8, 8]),
            (
                "it's a don't-stop",
                &[4, 4, 4, 4, 6, 6, 12, 12, 12, 12, 12, 12, 17, 17, 17, 17, 17, 17],
                &[0, 0, 0, 0, 0, 0, 5, 5, 7, 7, 7, 7, 7, 7, 13, 13, 13, 13],
            ),
            ("a, b; c", &[1, 4, 4, 4, 7, 7, 7, 7], &[0, 0, 0, 0, 3, 3, 3, 6]),
            ("  lead", &[6, 6, 6, 6, 6, 6, 6], &[0, 0, 0, 2, 2, 2, 2]),
        ];
        for (text, right, left) in cases {
            let edit = at(text, 0);
            for offset in 0..=text.len() {
                assert_eq!(edit.word_right(offset, WordEnd::End), right[offset], "right of {offset} in {text:?}");
                assert_eq!(edit.word_left(offset), left[offset], "left of {offset} in {text:?}");
            }
        }
        // An address stops at its dashes, colons and slashes, not inside a host's dotted name.
        let address = at("openarc-parity.localhost:47731/violet.html", 0);
        assert_eq!(address.word_right(0, WordEnd::End), 7);
        assert_eq!(address.word_right(7, WordEnd::End), 24);
        assert_eq!(address.word_right(24, WordEnd::End), 30);
        assert_eq!(address.word_left(42), 31);
        // Cyrillic words, by characters, not bytes.
        let russian = at("Вава — Бразильский", 0);
        assert_eq!(russian.word_right(0, WordEnd::End), "Вава".len());
        assert_eq!(russian.word_left(russian.text.len()), "Вава — ".len());
    }

    #[test]
    fn windows_word_moves_go_to_the_next_word() {
        let edit = at("hello world  foo", 0);
        assert_eq!(edit.word_right(0, WordEnd::NextStart), 6);
        assert_eq!(edit.word_right(6, WordEnd::NextStart), 13);
        assert_eq!(edit.word_right(13, WordEnd::NextStart), 16);
    }

    #[test]
    fn deleting_keys_take_what_nstextview_takes() {
        // Option-Delete after trailing spaces takes the word and the spaces.
        let mut edit = at("hello world  ", 13);
        assert!(edit.delete(Motion::WordLeft, WordEnd::End));
        assert_eq!((edit.text.as_str(), edit.selection.clone()), ("hello ", 6..6));
        let mut edit = at("hello world", 6);
        edit.delete(Motion::WordLeft, WordEnd::End);
        assert_eq!(edit.text, "world");
        // Option-Forward-Delete takes to the word's end.
        let mut edit = at("hello world", 3);
        edit.delete(Motion::WordRight, WordEnd::End);
        assert_eq!(edit.text, "hel world");
        let mut edit = at("hello world", 5);
        edit.delete(Motion::WordRight, WordEnd::End);
        assert_eq!(edit.text, "hello");
        // Command-Delete takes to the line's start; at the start, nothing.
        let mut edit = at("hello world", 6);
        assert!(edit.delete(Motion::LineStart, WordEnd::End));
        assert_eq!((edit.text.as_str(), edit.selection.clone()), ("world", 0..0));
        assert!(!at("hello world", 0).delete(Motion::LineStart, WordEnd::End));
        // With a selection, every deleting key takes the selection alone.
        for motion in [Motion::Left, Motion::Right, Motion::WordLeft, Motion::WordRight, Motion::LineStart] {
            let mut edit = TextEdit::new("hello world", 6..9);
            edit.delete(motion, WordEnd::End);
            assert_eq!((edit.text.as_str(), edit.selection.clone()), ("hello ld", 6..6), "{motion:?}");
        }
        // Delete takes a whole character, an emoji with its modifiers included.
        let mut edit = at("a👍🏽", "a👍🏽".len());
        edit.delete(Motion::Left, WordEnd::End);
        assert_eq!(edit.text, "a");
    }

    #[test]
    fn control_keys_transpose_kill_and_yank() {
        let mut edit = at("abcd", 2);
        assert!(edit.transpose());
        assert_eq!((edit.text.as_str(), edit.selection.clone()), ("acbd", 3..3));
        let mut edit = at("abcd", 4);
        edit.transpose();
        assert_eq!((edit.text.as_str(), edit.selection.clone()), ("abdc", 4..4));
        assert!(!at("abcd", 0).transpose());
        assert!(!TextEdit::new("abcd", 1..3).transpose());

        let mut edit = at("hello world", 6);
        assert!(edit.kill_to_end());
        assert_eq!(edit.text, "hello ");
        let mut other = at("abc", 3);
        assert!(other.yank());
        assert_eq!(other.text, "abcworld");
        let mut edit = TextEdit::new("hello world", 6..8);
        edit.kill_to_end();
        assert_eq!(edit.text, "hello rld");
        assert!(!at("abc", 3).kill_to_end());
    }

    #[test]
    fn control_delete_takes_a_combining_mark() {
        let mut edit = at("cafe\u{301}", "cafe\u{301}".len());
        assert!(edit.delete_decomposing());
        assert_eq!(edit.text, "cafe");
        let mut edit = at("ab", 2);
        edit.delete_decomposing();
        assert_eq!(edit.text, "a");
    }

    #[test]
    fn arrows_collapse_a_selection_to_its_edge() {
        let mut edit = TextEdit::new("hello world", 6..8);
        edit.apply_motion(Motion::Left, WordEnd::End);
        assert_eq!(edit.selection, 6..6);
        let mut edit = TextEdit::new("hello world", 6..8);
        edit.apply_motion(Motion::Right, WordEnd::End);
        assert_eq!(edit.selection, 8..8);
        let mut edit = TextEdit::new("hello world", 6..8);
        edit.apply_motion(Motion::WordLeft, WordEnd::End);
        assert_eq!(edit.selection, 0..0);
        let mut edit = TextEdit::new("hello world", 6..8);
        edit.apply_motion(Motion::WordRight, WordEnd::End);
        assert_eq!(edit.selection, 11..11);
    }

    #[test]
    fn shift_selects_from_its_anchor_and_grows_to_line_ends() {
        let mut edit = at("hello world", 6);
        edit.apply_selection(Motion::Left, WordEnd::End);
        edit.apply_selection(Motion::Left, WordEnd::End);
        edit.apply_selection(Motion::Right, WordEnd::End);
        assert_eq!(edit.selection, 5..6);
        // Shift-Option-Right, then Shift-Command-Left: the selection takes in the line's start and keeps its end.
        let mut edit = at("hello world", 6);
        edit.apply_selection(Motion::WordRight, WordEnd::End);
        assert_eq!(edit.selection, 6..11);
        edit.apply_selection(Motion::LineStart, WordEnd::End);
        assert_eq!(edit.selection, 0..11);
    }

    #[test]
    fn typing_and_deleting_undo_in_runs() {
        let mut history = History::default();
        let mut text = String::new();
        for character in "abc".chars() {
            history.record(|| text.clone(), EditKind::Typing);
            text.push(character);
        }
        history.record(|| text.clone(), EditKind::Deleting);
        text.pop();
        history.record(|| text.clone(), EditKind::Deleting);
        text.pop();
        // A paste is a step of its own.
        history.record(|| text.clone(), EditKind::Other);
        text.push_str("xy");
        assert_eq!(text, "axy");
        text = history.undo(text).unwrap();
        assert_eq!(text, "a");
        text = history.undo(text).unwrap();
        assert_eq!(text, "abc");
        text = history.undo(text).unwrap();
        assert_eq!(text, "");
        assert!(history.undo(text.clone()).is_none());
        text = history.redo(text).unwrap();
        assert_eq!(text, "abc");
        // A caret move ends a run: the typing after it is a step of its own.
        history.end_run();
        history.record(|| text.clone(), EditKind::Typing);
        text.push('d');
        history.record(|| text.clone(), EditKind::Typing);
        text.push('e');
        assert!(history.redo(text.clone()).is_none(), "a new edit drops what Redo had");
        assert_eq!(history.undo(text).unwrap(), "abc");
    }

    /// After Undo the caret goes after what came back, as a field editor puts it.
    #[test]
    fn undo_leaves_the_caret_after_what_it_put_back() {
        // Transpose undone: after the two characters.
        assert_eq!(caret_after_restore("hello bigw ide ", "hello big wide "), 11);
        // Typing undone: where it was typed.
        assert_eq!(caret_after_restore("hello XYbig wide ", "hello big wide "), 6);
        // Command-Delete undone: after the text it took.
        assert_eq!(caret_after_restore("wide ", "hello big wide "), 10);
        // Option-Delete and a replaced selection undone: after the word.
        assert_eq!(caret_after_restore("hello  wide ", "hello big wide "), 9);
        assert_eq!(caret_after_restore("hello Z wide ", "hello big wide "), 9);
        assert_eq!(caret_after_restore("", "abc"), 3);
        assert_eq!(caret_after_restore("Вава", "Вава!"), "Вава!".len());
    }

    #[test]
    fn cuts_do_not_join_deletion_runs_or_each_other() {
        let mut history = History::default();
        history.record(|| "abcd", EditKind::Deleting);
        history.record(|| "abc", EditKind::Cut);
        history.record(|| "ab", EditKind::Cut);
        assert_eq!(history.undo("a"), Some("ab"));
        assert_eq!(history.undo("ab"), Some("abc"));
        assert_eq!(history.undo("abc"), Some("abcd"));
    }

    #[test]
    fn double_click_selects_the_word_or_mark() {
        let edit = at("hello, world foo.bar", 0);
        assert_eq!(edit.word_range_at(3), 0..5);
        assert_eq!(edit.word_range_at(5), 5..6);
        assert_eq!(edit.word_range_at(6), 6..7);
        assert_eq!(edit.word_range_at(14), 13..20);
        assert_eq!(edit.word_range_at(99), 13..20);
    }
}
