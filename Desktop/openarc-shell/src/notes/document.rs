//! A note's body as the editor edits it: its text, one paragraph a line, the marks of every character and the
//! block of every paragraph. The edits are the Mac app's (`BrowserNoteFormatting`): blocks a paragraph at a time,
//! marks toggled over a range, the Markdown shortcuts typed in place. The Rust core reads and writes the Markdown
//! and recognizes the shortcuts. Offsets are UTF-8 bytes into [`Document::text`].

use std::ops::Range;

use openarc_core::notes::markdown::{
    self, CoreNoteBlock, CoreNoteInlineMark, CoreNoteParagraph, CoreNoteRun, MAXIMUM_LIST_LEVEL,
};

/// The picture's place in the text: one object replacement character.
pub const IMAGE_CHARACTER: char = '\u{FFFC}';

/// What a character is marked with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// A picture the note keeps, drawn in place of its character.
    pub image: Option<String>,
}

/// An inline mark the format bar and the keys toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl Marks {
    pub fn has(&self, mark: Mark) -> bool {
        match mark {
            Mark::Bold => self.bold,
            Mark::Italic => self.italic,
            Mark::Underline => self.underline,
            Mark::Strikethrough => self.strike,
        }
    }

    pub fn set(&mut self, mark: Mark, on: bool) {
        match mark {
            Mark::Bold => self.bold = on,
            Mark::Italic => self.italic = on,
            Mark::Underline => self.underline = on,
            Mark::Strikethrough => self.strike = on,
        }
    }

    /// What typing continues with: the marks without the link or picture.
    pub fn for_typing(&self) -> Self {
        Self { link: None, image: None, ..self.clone() }
    }
}

pub fn is_list(block: CoreNoteBlock) -> bool {
    matches!(block, CoreNoteBlock::Bulleted { .. } | CoreNoteBlock::Numbered { .. })
}

/// The same kind of list one level in or out; other blocks stay.
pub fn with_list_level(block: CoreNoteBlock, level: i64) -> CoreNoteBlock {
    let level = level.clamp(0, MAXIMUM_LIST_LEVEL as i64) as u32;
    match block {
        CoreNoteBlock::Bulleted { .. } => CoreNoteBlock::Bulleted { level },
        CoreNoteBlock::Numbered { .. } => CoreNoteBlock::Numbered { level },
        other => other,
    }
}

/// Both bulleted, both numbered, both text, or headings of one level.
pub fn same_kind(left: CoreNoteBlock, right: CoreNoteBlock) -> bool {
    match (left, right) {
        (CoreNoteBlock::Bulleted { .. }, CoreNoteBlock::Bulleted { .. })
        | (CoreNoteBlock::Numbered { .. }, CoreNoteBlock::Numbered { .. })
        | (CoreNoteBlock::Paragraph, CoreNoteBlock::Paragraph) => true,
        (CoreNoteBlock::Heading { level: a }, CoreNoteBlock::Heading { level: b }) => a == b,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    text: String,
    /// The marks of each byte of `text`, as an index into `styles`.
    marks: Vec<u16>,
    styles: Vec<Marks>,
    /// One block a paragraph: `text`'s line breaks plus one.
    blocks: Vec<CoreNoteBlock>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            marks: Vec::new(),
            styles: vec![Marks::default()],
            blocks: vec![CoreNoteBlock::Paragraph],
        }
    }

    /// Plain text in one paragraph, as a title.
    pub fn plain(text: &str) -> Self {
        let mut document = Self::new();
        document.replace(0..0, &text.replace('\n', " "), &Marks::default());
        document
    }

    pub fn from_markdown(markdown: &str) -> Self {
        let mut document =
            Self { text: String::new(), marks: Vec::new(), styles: vec![Marks::default()], blocks: Vec::new() };
        for (index, (block, runs)) in markdown::body_lines(markdown).into_iter().enumerate() {
            if index > 0 {
                document.text.push('\n');
                document.marks.push(0);
            }
            document.blocks.push(block);
            for run in runs {
                let marks = Marks {
                    bold: run.bold,
                    italic: run.italic,
                    underline: run.underline,
                    strike: run.strike,
                    link: run.link,
                    image: run.image_id,
                };
                let style = document.style(&marks);
                document.text.push_str(&run.text);
                document.marks.extend(std::iter::repeat_n(style, run.text.len()));
            }
        }
        if document.blocks.is_empty() {
            document.blocks.push(CoreNoteBlock::Paragraph);
        }
        document
    }

    /// The body as Markdown, one line a paragraph, as the Mac app writes it: a last empty paragraph is the line
    /// break before it, and an empty body is empty.
    pub fn to_markdown(&self) -> String {
        if self.text.is_empty() {
            return String::new();
        }
        let count = self.blocks.len();
        let ends_with_line_break = self.text.ends_with('\n');
        let written = if ends_with_line_break { count - 1 } else { count };
        let paragraphs: Vec<CoreNoteParagraph> = (0..written)
            .map(|index| CoreNoteParagraph { block: self.blocks[index], runs: self.paragraph_runs(index) })
            .collect();
        markdown::markdown(&paragraphs, ends_with_line_break)
    }

    /// A stretch of the body as Markdown, for the clipboard.
    pub fn markdown_of(&self, range: Range<usize>) -> String {
        let mut slice = self.clone();
        slice.replace(range.end..slice.text.len(), "", &Marks::default());
        slice.replace(0..range.start, "", &Marks::default());
        // The first paragraph keeps its own block, not the one before the cut.
        if let Some(first) = self.blocks.get(self.paragraph_at(range.start)) {
            slice.blocks[0] = *first;
        }
        slice.to_markdown()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn paragraph_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn block(&self, paragraph: usize) -> CoreNoteBlock {
        self.blocks.get(paragraph).copied().unwrap_or(CoreNoteBlock::Paragraph)
    }

    /// Where each paragraph's text lies, its line break left out.
    pub fn paragraph_ranges(&self) -> Vec<Range<usize>> {
        let mut ranges = Vec::with_capacity(self.blocks.len());
        let mut start = 0;
        for (index, character) in self.text.char_indices() {
            if character == '\n' {
                ranges.push(start..index);
                start = index + 1;
            }
        }
        ranges.push(start..self.text.len());
        ranges
    }

    pub fn paragraph_range(&self, paragraph: usize) -> Range<usize> {
        self.paragraph_ranges().get(paragraph).cloned().unwrap_or(self.text.len()..self.text.len())
    }

    /// The paragraph holding an offset; a line break's offset belongs to the paragraph it ends.
    pub fn paragraph_at(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].matches('\n').count()
    }

    /// The paragraphs a range touches.
    pub fn paragraphs_touching(&self, range: &Range<usize>) -> Range<usize> {
        self.paragraph_at(range.start)..self.paragraph_at(range.end) + 1
    }

    pub fn marks_at(&self, offset: usize) -> &Marks {
        &self.styles[self.marks.get(offset).copied().unwrap_or(0) as usize]
    }

    /// A paragraph's text in runs of the same marks, from its start.
    pub fn runs(&self, paragraph: usize) -> Vec<(Range<usize>, &Marks)> {
        let range = self.paragraph_range(paragraph);
        let mut runs: Vec<(Range<usize>, &Marks)> = Vec::new();
        let mut start = range.start;
        while start < range.end {
            let style = self.marks[start];
            let mut end = start;
            while end < range.end && self.marks[end] == style {
                end += 1;
            }
            // A picture is a run of its own, one character each.
            if self.styles[style as usize].image.is_some() {
                let mut at = start;
                for (offset, character) in self.text[start..end].char_indices() {
                    let next = start + offset + character.len_utf8();
                    if character == IMAGE_CHARACTER || next == end {
                        runs.push((at..next, &self.styles[style as usize]));
                        at = next;
                    }
                }
            } else {
                runs.push((start..end, &self.styles[style as usize]));
            }
            start = end;
        }
        runs
    }

    fn paragraph_runs(&self, paragraph: usize) -> Vec<CoreNoteRun> {
        self.runs(paragraph)
            .into_iter()
            .map(|(range, marks)| CoreNoteRun {
                text: self.text[range].to_owned(),
                bold: marks.bold,
                italic: marks.italic,
                underline: marks.underline,
                strike: marks.strike,
                link: marks.link.clone(),
                image_id: marks.image.clone(),
            })
            .collect()
    }

    /// Picture IDs the body shows, in order.
    pub fn image_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for paragraph in 0..self.blocks.len() {
            for (_, marks) in self.runs(paragraph) {
                if let Some(id) = &marks.image {
                    ids.push(id.clone());
                }
            }
        }
        ids
    }

    /// The number each numbered item shows: items count up within a level and start over after text or a heading.
    pub fn list_numbers(&self) -> Vec<i64> {
        let mut counters = [0i64; MAXIMUM_LIST_LEVEL as usize + 1];
        let last = self.blocks.len().saturating_sub(1);
        let trailing_empty = self.text.ends_with('\n') || self.text.is_empty();
        self.blocks
            .iter()
            .enumerate()
            .map(|(index, block)| {
                // The empty last paragraph has no character to number in the Mac app's text; it counts on.
                if index == last && trailing_empty {
                    return match block {
                        CoreNoteBlock::Numbered { level } => counters[*level as usize] + 1,
                        _ => 0,
                    };
                }
                match *block {
                    CoreNoteBlock::Numbered { level } => {
                        let level = level as usize;
                        counters[level + 1..].iter_mut().for_each(|counter| *counter = 0);
                        counters[level] += 1;
                        counters[level]
                    }
                    CoreNoteBlock::Bulleted { level } => {
                        let level = level as usize;
                        counters[level + 1..].iter_mut().for_each(|counter| *counter = 0);
                        counters[level] = 0;
                        0
                    }
                    _ => {
                        counters = [0; MAXIMUM_LIST_LEVEL as usize + 1];
                        0
                    }
                }
            })
            .collect()
    }

    /// The marks typing at `offset` takes: the character's before it, a line break's too (which took the marks
    /// typed before it), else the first one's; never a link or a picture.
    pub fn typing_marks(&self, offset: usize) -> Marks {
        let offset = offset.min(self.text.len());
        if offset > 0 {
            let before = self.text[..offset].chars().next_back().map_or(1, char::len_utf8);
            return self.marks_at(offset - before).for_typing();
        }
        if offset < self.text.len() { self.marks_at(offset).for_typing() } else { Marks::default() }
    }

    fn style(&mut self, marks: &Marks) -> u16 {
        if let Some(index) = self.styles.iter().position(|style| style == marks) {
            return index as u16;
        }
        self.styles.push(marks.clone());
        (self.styles.len() - 1) as u16
    }

    // MARK: Editing

    /// Replaces a range with text in one set of marks. A line break typed starts a paragraph of the same block;
    /// paragraphs joined take the block of their first character, as the Mac app's text does.
    pub fn replace(&mut self, range: Range<usize>, text: &str, marks: &Marks) {
        let style = self.style(marks);
        self.replace_styled(range, &[(text, style)]);
    }

    /// Replaces a range with stretches of text, each in its own style.
    fn replace_styled(&mut self, range: Range<usize>, parts: &[(&str, u16)]) {
        let range =
            range.start.min(self.text.len())..range.end.min(self.text.len()).max(range.start.min(self.text.len()));
        let first = self.paragraph_at(range.start);
        let last = self.paragraph_at(range.end);
        let paragraphs = self.paragraph_ranges();
        let prefix_empty = range.start == paragraphs[first].start;
        let inserted: String = parts.iter().map(|(text, _)| *text).collect();
        let lines: Vec<&str> = inserted.split('\n').collect();
        let (first_block, last_block) = (self.blocks[first], self.blocks[last]);
        let joined_block = if !prefix_empty || !inserted.is_empty() { first_block } else { last_block };
        let mut blocks = vec![joined_block];
        if lines.len() > 1 {
            blocks.extend(std::iter::repeat_n(first_block, lines.len() - 2));
            // Its first character is a typed one, or the joined paragraph's own.
            let last_line_empty = lines.last().is_some_and(|line| line.is_empty());
            blocks.push(if last_line_empty { last_block } else { first_block });
        }
        self.blocks.splice(first..=last, blocks);
        let mut marks = Vec::with_capacity(inserted.len());
        for (text, style) in parts {
            marks.extend(std::iter::repeat_n(*style, text.len()));
        }
        self.marks.splice(range.clone(), marks);
        self.text.replace_range(range, &inserted);
        debug_assert_eq!(self.blocks.len(), self.text.matches('\n').count() + 1);
    }

    /// Puts another document's text in place of a range, with its marks and blocks: a paste. One line keeps the
    /// paragraph it lands in.
    pub fn insert_document(&mut self, range: Range<usize>, other: &Document) {
        let parts: Vec<(String, u16)> = {
            let mut parts = Vec::new();
            let mut start = 0;
            while start < other.text.len() {
                let style = other.marks[start];
                let mut end = start;
                while end < other.text.len() && other.marks[end] == style {
                    end += 1;
                }
                parts.push((other.text[start..end].to_owned(), self.style(&other.styles[style as usize])));
                start = end;
            }
            parts
        };
        let at = range.start;
        let first = self.paragraph_at(at);
        let borrowed: Vec<(&str, u16)> = parts.iter().map(|(text, style)| (text.as_str(), *style)).collect();
        self.replace_styled(range, &borrowed);
        if other.blocks.len() > 1 {
            let landed = first..first + other.blocks.len();
            for (index, paragraph) in landed.enumerate() {
                // The first line joins the paragraph it lands in when that holds text before it.
                if index == 0 && self.paragraph_range(paragraph).start < at {
                    continue;
                }
                self.blocks[paragraph] = other.blocks[index];
            }
        }
    }

    pub fn set_block_of(&mut self, paragraph: usize, block: CoreNoteBlock) {
        if let Some(slot) = self.blocks.get_mut(paragraph) {
            *slot = block;
        }
    }

    /// Makes every paragraph the range touches one kind; choosing the kind they already are turns them back
    /// into text. Lists keep their levels.
    pub fn set_block(&mut self, block: CoreNoteBlock, range: &Range<usize>) {
        let paragraphs = self.paragraphs_touching(range);
        let toggled_off = block != CoreNoteBlock::Paragraph
            && paragraphs.clone().all(|paragraph| same_kind(self.blocks[paragraph], block));
        for paragraph in paragraphs {
            let current = self.blocks[paragraph];
            self.blocks[paragraph] = if toggled_off {
                CoreNoteBlock::Paragraph
            } else if is_list(block) && is_list(current) {
                with_list_level(block, current.list_level() as i64)
            } else {
                block
            };
        }
    }

    /// Moves list items in or out by a level; false when the range holds anything but items.
    pub fn indent_list(&mut self, range: &Range<usize>, offset: i64) -> bool {
        let paragraphs = self.paragraphs_touching(range);
        if !paragraphs.clone().all(|paragraph| is_list(self.blocks[paragraph])) {
            return false;
        }
        for paragraph in paragraphs {
            let current = self.blocks[paragraph];
            self.blocks[paragraph] = with_list_level(current, current.list_level() as i64 + offset);
        }
        true
    }

    /// Whether every character in the range has the mark; line breaks do not count.
    pub fn has_mark(&self, mark: Mark, range: &Range<usize>) -> bool {
        let mut any = false;
        for (offset, character) in self.text[range.clone()].char_indices() {
            if character == '\n' {
                continue;
            }
            any = true;
            if !self.marks_at(range.start + offset).has(mark) {
                return false;
            }
        }
        any
    }

    /// Adds the mark to the range, or takes it away when the whole range has it.
    pub fn toggle_mark(&mut self, mark: Mark, range: &Range<usize>) {
        if range.is_empty() {
            return;
        }
        let on = !self.has_mark(mark, range);
        self.change_marks(range, |marks| marks.set(mark, on));
    }

    /// Links the range to an address, or unlinks it.
    pub fn set_link(&mut self, link: Option<&str>, range: &Range<usize>) {
        self.change_marks(range, |marks| marks.link = link.map(str::to_owned));
    }

    /// The link at an offset.
    pub fn link_at(&self, offset: usize) -> Option<&str> {
        (offset < self.text.len()).then(|| self.marks_at(offset).link.as_deref()).flatten()
    }

    fn change_marks(&mut self, range: &Range<usize>, change: impl Fn(&mut Marks)) {
        for offset in range.clone() {
            if offset >= self.marks.len() || self.text.as_bytes()[offset] == b'\n' {
                continue;
            }
            let mut marks = self.styles[self.marks[offset] as usize].clone();
            change(&mut marks);
            self.marks[offset] = self.style(&marks);
        }
    }

    /// Links an address typed just before `end` once a space or line break follows it, as the Mac app's text
    /// detects links while typing: a word starting with `http://`, `https://`, `mailto:` or `www.`, its closing
    /// punctuation left out. Returns whether it linked one.
    pub fn link_typed_address(&mut self, end: usize) -> bool {
        let start = self.paragraph_range(self.paragraph_at(end)).start;
        let before = &self.text[start..end];
        let word_start = before.rfind(char::is_whitespace).map_or(0, |index| index + 1);
        let word = before[word_start..].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']);
        let lower = word.to_ascii_lowercase();
        let address = if ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
        {
            word.to_owned()
        } else if lower.starts_with("www.") && word.len() > 4 && word[4..].contains('.') {
            format!("http://{word}")
        } else {
            return false;
        };
        let range = start + word_start..start + word_start + word.len();
        if self.link_at(range.start).is_some() {
            return false;
        }
        self.set_link(Some(&address), &range);
        true
    }

    // MARK: Shortcuts

    /// The block a prefix typed before the caret asks for: "#", "-", "1." and the rest, then a space, at the
    /// start of a paragraph.
    pub fn block_shortcut_target(&self, caret: usize) -> Option<CoreNoteBlock> {
        if caret == 0 || caret > self.text.len() {
            return None;
        }
        let paragraph = self.paragraph_at(caret - 1);
        let start = self.paragraph_range(paragraph).start;
        let typed = self.text.get(start..caret)?;
        let prefix = typed.strip_suffix(' ')?;
        if prefix.is_empty() || prefix.contains(' ') {
            return None;
        }
        markdown::block_shortcut(prefix, self.blocks[paragraph])
    }

    /// Applies a block shortcut that ends at the caret; returns the caret's new place.
    pub fn apply_block_shortcut(&mut self, caret: usize) -> Option<usize> {
        let target = self.block_shortcut_target(caret)?;
        let paragraph = self.paragraph_at(caret - 1);
        let start = self.paragraph_range(paragraph).start;
        let marks = self.marks_at(start).clone();
        self.replace(start..caret, "", &marks);
        self.blocks[paragraph] = target;
        Some(start)
    }

    /// Applies the inline shortcut the text before the caret ends with (`**bold**`, `_italic_`, `~strike~`, …);
    /// returns the caret's new place.
    pub fn apply_inline_shortcut(&mut self, caret: usize) -> Option<usize> {
        if caret < 2 || caret > self.text.len() {
            return None;
        }
        let paragraph_start = self.paragraph_range(self.paragraph_at(caret - 1)).start;
        let before = &self.text[paragraph_start..caret];
        let shortcut = markdown::inline_shortcut(before)?;
        let byte = |units: u32| utf16_to_byte(before, units as usize) + paragraph_start;
        let open = byte(shortcut.open_location);
        let inner = byte(shortcut.open_location + shortcut.delimiter_length)
            ..byte(shortcut.open_location + shortcut.delimiter_length + shortcut.inner_length);
        let mark = match shortcut.mark {
            CoreNoteInlineMark::Bold => Mark::Bold,
            CoreNoteInlineMark::Italic => Mark::Italic,
            CoreNoteInlineMark::Strikethrough => Mark::Strikethrough,
        };
        let mut parts: Vec<(String, u16)> = Vec::new();
        let mut offset = inner.start;
        while offset < inner.end {
            let style = self.marks[offset];
            let mut end = offset;
            while end < inner.end && self.marks[end] == style {
                end += 1;
            }
            let mut marks = self.styles[style as usize].clone();
            marks.set(mark, true);
            parts.push((self.text[offset..end].to_owned(), self.style(&marks)));
            offset = end;
        }
        if shortcut.trailing_space {
            let mut marks = self.marks_at(caret - 1).clone();
            marks.set(mark, false);
            parts.push((" ".to_owned(), self.style(&marks)));
        }
        let length: usize = parts.iter().map(|(text, _)| text.len()).sum();
        let borrowed: Vec<(&str, u16)> = parts.iter().map(|(text, style)| (text.as_str(), *style)).collect();
        self.replace_styled(open..caret, &borrowed);
        Some(open + length)
    }
}

/// The byte offset of a UTF-16 offset into a string.
pub fn utf16_to_byte(text: &str, units: usize) -> usize {
    let mut counted = 0;
    for (index, character) in text.char_indices() {
        if counted >= units {
            return index;
        }
        counted += character.len_utf16();
    }
    text.len()
}

/// The UTF-16 offset of a byte offset into a string.
pub fn byte_to_utf16(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulleted(level: u32) -> CoreNoteBlock {
        CoreNoteBlock::Bulleted { level }
    }

    #[test]
    fn markdown_round_trips() {
        for markdown in [
            "",
            "Buy milk",
            "# Plan\n- eggs\n- **butter**\n1. call *Ann*\n    1. at noon",
            "a [link](https://example.com) and ~~gone~~ <u>under</u>\n",
            "![](note-image:A1)",
        ] {
            assert_eq!(Document::from_markdown(markdown).to_markdown(), markdown, "{markdown:?}");
        }
    }

    #[test]
    fn typed_lines_continue_their_block() {
        let mut document = Document::from_markdown("- eggs");
        let end = document.len();
        document.replace(end..end, "\n", &Marks::default());
        document.replace(end + 1..end + 1, "butter", &Marks::default());
        assert_eq!(document.to_markdown(), "- eggs\n- butter");
        // Backspace over the line break joins the item to the one before.
        document.replace(end..end + 1, "", &Marks::default());
        assert_eq!(document.to_markdown(), "- eggsbutter");
    }

    #[test]
    fn joining_an_empty_paragraph_keeps_the_next_block() {
        let mut document = Document::from_markdown("\n# Plan");
        document.replace(0..1, "", &Marks::default());
        assert_eq!(document.to_markdown(), "# Plan");
    }

    #[test]
    fn a_trailing_empty_item_is_a_line_break() {
        let mut document = Document::from_markdown("- eggs\n");
        document.set_block_of(1, bulleted(0));
        assert_eq!(document.to_markdown(), "- eggs\n");
        assert_eq!(document.list_numbers(), vec![0, 0]);
    }

    #[test]
    fn blocks_toggle_and_keep_list_levels() {
        let mut document = Document::from_markdown("a\n    - b");
        let all = 0..document.len();
        document.set_block(CoreNoteBlock::Numbered { level: 0 }, &all);
        assert_eq!(document.to_markdown(), "1. a\n    1. b");
        document.set_block(CoreNoteBlock::Numbered { level: 0 }, &all);
        assert_eq!(document.to_markdown(), "a\nb");
        assert!(!document.indent_list(&all, 1));
        document.set_block(bulleted(0), &all);
        assert!(document.indent_list(&(0..1), 1));
        assert_eq!(document.to_markdown(), "    - a\n- b");
    }

    #[test]
    fn marks_toggle_over_a_range() {
        let mut document = Document::from_markdown("call Ann");
        document.toggle_mark(Mark::Bold, &(5..8));
        assert_eq!(document.to_markdown(), "call **Ann**");
        assert!(document.has_mark(Mark::Bold, &(5..8)));
        document.toggle_mark(Mark::Bold, &(0..8));
        assert_eq!(document.to_markdown(), "**call Ann**");
        document.toggle_mark(Mark::Bold, &(0..8));
        document.set_link(Some("https://example.com"), &(5..8));
        assert_eq!(document.to_markdown(), "call [Ann](https://example.com)");
        assert_eq!(document.link_at(6), Some("https://example.com"));
    }

    #[test]
    fn shortcuts_apply_where_typed() {
        let mut document = Document::new();
        document.replace(0..0, "# ", &Marks::default());
        assert_eq!(document.apply_block_shortcut(2), Some(0));
        document.replace(0..0, "Plan", &Marks::default());
        assert_eq!(document.to_markdown(), "# Plan");

        let mut document = Document::new();
        document.replace(0..0, "a *bold*", &Marks::default());
        assert_eq!(document.apply_inline_shortcut(8), Some(6));
        assert_eq!(document.to_markdown(), "a **bold**");

        let mut document = Document::new();
        document.replace(0..0, "é -gone- ", &Marks::default());
        let caret = document.len();
        assert_eq!(document.apply_inline_shortcut(caret), Some(caret - 2));
        assert_eq!(document.to_markdown(), "é ~~gone~~ ");
    }

    #[test]
    fn typed_addresses_link() {
        let mut document = Document::from_markdown("see https://example.com/a. and www.example.org");
        assert!(document.link_typed_address("see https://example.com/a.".len()));
        assert!(document.link_typed_address(document.len()));
        assert!(!document.link_typed_address(3));
        assert_eq!(
            document.to_markdown(),
            "see [https://example.com/a](https://example.com/a). and [www.example.org](http://www.example.org)"
        );
    }

    #[test]
    fn numbers_count_within_a_level() {
        let document = Document::from_markdown("1. a\n    1. b\n    2. c\n2. d\ntext\n1. e");
        assert_eq!(document.list_numbers(), vec![1, 1, 2, 2, 0, 1]);
    }

    #[test]
    fn pasted_lines_keep_their_blocks() {
        let mut document = Document::from_markdown("intro");
        let pasted = Document::from_markdown("x\n- one\n- two");
        let end = document.len();
        document.insert_document(end..end, &pasted);
        assert_eq!(document.to_markdown(), "introx\n- one\n- two");
        assert_eq!(document.markdown_of(7..document.len()), "- one\n- two");
    }

    #[test]
    fn typing_takes_the_marks_before() {
        let document = Document::from_markdown("a **b** [c](https://x.y)");
        assert!(document.typing_marks(3).bold);
        assert!(!document.typing_marks(2).bold);
        // A line break typed in bold keeps bold for the next line.
        let mut typed = Document::new();
        let bold = Marks { bold: true, ..Marks::default() };
        typed.replace(0..0, "a\n", &bold);
        assert!(typed.typing_marks(2).bold);
        assert_eq!(document.typing_marks(document.len()).link, None);
    }
}
