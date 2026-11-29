//! A note's body as Markdown: one line per paragraph, a block prefix (`# `, `- `, `1. `) and inline marks
//! (`**bold**`, `*italic*`, `~~strike~~`, `<u>underline</u>`, links and `note-image:` pictures). Reading gives
//! runs of text with their marks, which the platform styles; writing takes the same runs back. Text is read
//! character by character, as Swift's `Character` splits it.

use unicode_segmentation::UnicodeSegmentation;

use crate::sync::text::{has_prefix, has_suffix, is_whitespace};

pub const IMAGE_SCHEME: &str = "note-image";
pub const MAXIMUM_LIST_LEVEL: u32 = 5;
const OBJECT_REPLACEMENT: &str = "\u{FFFC}";

/// What a paragraph of a note is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreNoteBlock {
    Paragraph,
    /// Levels 1 to 3.
    Heading {
        level: u32,
    },
    Bulleted {
        level: u32,
    },
    Numbered {
        level: u32,
    },
}

impl CoreNoteBlock {
    pub fn list_level(self) -> u32 {
        match self {
            Self::Bulleted { level } | Self::Numbered { level } => level,
            Self::Paragraph | Self::Heading { .. } => 0,
        }
    }
}

/// Text with the same marks: a stretch of one line, or one picture.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// A picture the note keeps, drawn in place of `U+FFFC`.
    pub image_id: Option<String>,
}

/// A paragraph to write: its block and its runs. A heading's runs are bold by its style, so their bold mark
/// is not written.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteParagraph {
    pub block: CoreNoteBlock,
    pub runs: Vec<CoreNoteRun>,
}

/// An inline mark a shortcut applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreNoteInlineMark {
    Bold,
    Italic,
    Strikethrough,
}

/// A typed inline shortcut: the mark, and where its text sits in UTF-16 units from the paragraph's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteInlineShortcut {
    pub mark: CoreNoteInlineMark,
    pub open_location: u32,
    pub delimiter_length: u32,
    pub inner_length: u32,
    /// The shortcut ended with a space, which stays after the marked text.
    pub trailing_space: bool,
}

// MARK: - Characters

fn characters(text: &str) -> Vec<&str> {
    text.graphemes(true).collect()
}

/// `Character.isWhitespace`, which reads the first scalar.
fn is_space_character(character: &str) -> bool {
    character.chars().next().is_some_and(char::is_whitespace)
}

/// `Character.isLetter || isNumber`.
fn is_letter_or_number(character: &str) -> bool {
    crate::search::is_word_character(character)
}

/// `Character.isASCII && isNumber`: an ASCII digit alone.
fn is_ascii_digit(character: &str) -> bool {
    character.len() == 1 && character.as_bytes()[0].is_ascii_digit()
}

// MARK: - Blocks

pub fn block_from_raw(raw: &str) -> CoreNoteBlock {
    let parts: Vec<&str> = raw.split(':').filter(|part| !part.is_empty()).collect();
    let number = parts.get(1).and_then(|part| part.parse::<i64>().ok()).unwrap_or(0);
    let level = |low: i64, high: i64| number.clamp(low, high) as u32;
    match parts.first().copied() {
        Some("heading") => CoreNoteBlock::Heading { level: level(1, 3) },
        Some("bulleted") => CoreNoteBlock::Bulleted { level: level(0, MAXIMUM_LIST_LEVEL.into()) },
        Some("numbered") => CoreNoteBlock::Numbered { level: level(0, MAXIMUM_LIST_LEVEL.into()) },
        _ => CoreNoteBlock::Paragraph,
    }
}

pub fn block_raw(block: CoreNoteBlock) -> String {
    match block {
        CoreNoteBlock::Paragraph => "paragraph".to_owned(),
        CoreNoteBlock::Heading { level } => format!("heading:{level}"),
        CoreNoteBlock::Bulleted { level } => format!("bulleted:{level}"),
        CoreNoteBlock::Numbered { level } => format!("numbered:{level}"),
    }
}

/// A line's block and the text after its prefix.
pub fn parse_block(line: &str) -> (CoreNoteBlock, String) {
    let all = characters(line);
    let mut indent = 0;
    let mut start = 0;
    while let Some(first) = all.get(start) {
        match *first {
            " " => indent += 1,
            "\t" => indent += 4,
            _ => break,
        }
        start += 1;
    }
    let rest = &all[start..];
    let rest_text: String = rest.concat();
    let level = ((f64::from(indent) / 4.0).round() as u32).min(MAXIMUM_LIST_LEVEL);
    let from = |index: usize| rest[index.min(rest.len())..].concat();
    if indent < 4 {
        for (prefix, level) in [("### ", 3), ("## ", 2), ("# ", 1)] {
            if has_prefix(&rest_text, prefix) {
                return (CoreNoteBlock::Heading { level }, from(prefix.len()));
            }
        }
        if ["#### ", "##### ", "###### "].iter().any(|prefix| has_prefix(&rest_text, prefix)) {
            let hashes = rest.iter().take_while(|character| **character == "#").count();
            return (CoreNoteBlock::Heading { level: 3 }, from(hashes + 1));
        }
    }
    for prefix in ["- ", "* ", "+ "] {
        if has_prefix(&rest_text, prefix) {
            let mut content = &rest[2..];
            for task_box in ["[ ] ", "[x] ", "[X] "] {
                if has_prefix(&content.concat(), task_box) {
                    content = &content[4..];
                }
            }
            return (CoreNoteBlock::Bulleted { level }, content.concat());
        }
    }
    if let Some(marker) = rest.iter().position(|character| *character == "." || *character == ")") {
        let number = &rest[..marker];
        if !number.is_empty()
            && number.len() <= 9
            && number.iter().all(|character| is_ascii_digit(character))
            && rest.get(marker + 1) == Some(&" ")
        {
            return (CoreNoteBlock::Numbered { level }, from(marker + 2));
        }
    }
    let content = if indent > 0 && indent < 4 { rest_text } else { line.to_owned() };
    (CoreNoteBlock::Paragraph, content)
}

/// Text that starts like a numbered item ("1. ") keeps its number as text.
pub fn escaping_list_number(line: &str) -> String {
    let all = characters(line);
    let digits = all.iter().take_while(|character| is_ascii_digit(character)).count();
    if digits == 0 || digits > 9 {
        return line.to_owned();
    }
    let mark = all.get(digits).copied();
    if !matches!(mark, Some(".") | Some(")")) || all.get(digits + 1) != Some(&" ") {
        return line.to_owned();
    }
    format!("{}\\{}", all[..digits].concat(), all[digits..].concat())
}

/// The marker drawn before a list item.
pub fn list_marker(block: CoreNoteBlock, number: i64) -> Option<String> {
    match block {
        CoreNoteBlock::Bulleted { level } => Some(["•", "◦", "▪\u{FE0E}"][(level % 3) as usize].to_owned()),
        CoreNoteBlock::Numbered { level } => Some(match level % 3 {
            1 => format!("{}.", letters(number)),
            2 => format!("{}.", roman(number)),
            _ => format!("{number}."),
        }),
        CoreNoteBlock::Paragraph | CoreNoteBlock::Heading { .. } => None,
    }
}

fn letters(number: i64) -> String {
    let mut value = number.max(1);
    let mut result = Vec::new();
    while value > 0 {
        value -= 1;
        result.push(char::from(b'a' + (value % 26) as u8));
        value /= 26;
    }
    result.iter().rev().collect()
}

fn roman(number: i64) -> String {
    const TABLE: &[(i64, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut value = number.clamp(1, 3999);
    let mut result = String::new();
    for (amount, letters) in TABLE {
        while value >= *amount {
            result += letters;
            value -= amount;
        }
    }
    result
}

/// The block a typed prefix asks for when a space follows it at the start of a paragraph: "#", "##", "###",
/// "-", "*", "1.".
pub fn block_shortcut(prefix: &str, current: CoreNoteBlock) -> Option<CoreNoteBlock> {
    match prefix {
        "#" => Some(CoreNoteBlock::Heading { level: 1 }),
        "##" => Some(CoreNoteBlock::Heading { level: 2 }),
        "###" => Some(CoreNoteBlock::Heading { level: 3 }),
        "-" | "*" | "+" | "•" => Some(CoreNoteBlock::Bulleted { level: current.list_level() }),
        _ => {
            let all = characters(prefix);
            let numbered = all.len() <= 4
                && (has_suffix(prefix, ".") || has_suffix(prefix, ")"))
                && all.len() > 1
                && all[..all.len() - 1].iter().all(|character| is_number(character));
            numbered.then_some(CoreNoteBlock::Numbered { level: current.list_level() })
        }
    }
}

/// `Character.isNumber`: a first scalar with a numeric value.
fn is_number(character: &str) -> bool {
    use icu_properties::CodePointMapData;
    use icu_properties::props::NumericType;
    character.chars().next().is_some_and(|first| CodePointMapData::<NumericType>::new().get(first) != NumericType::None)
}

/// An inline shortcut the text before the caret ends with: `**bold**` and `*bold*`, `_italic_`, `~~strike~~`,
/// `~strike~`, and `-strike-` before a space.
pub fn inline_shortcut(before: &str) -> Option<CoreNoteInlineShortcut> {
    const RULES: &[(&str, CoreNoteInlineMark, bool)] = &[
        ("**", CoreNoteInlineMark::Bold, false),
        ("~~", CoreNoteInlineMark::Strikethrough, false),
        ("*", CoreNoteInlineMark::Bold, false),
        ("_", CoreNoteInlineMark::Italic, false),
        ("~", CoreNoteInlineMark::Strikethrough, false),
        ("-", CoreNoteInlineMark::Strikethrough, true),
    ];
    let utf16 = |text: &str| text.encode_utf16().count() as u32;
    for (delimiter, mark, needs_space) in RULES {
        let mut candidate: Vec<&str> = characters(before);
        if *needs_space {
            if candidate.last() != Some(&" ") {
                continue;
            }
            candidate.pop();
        }
        let delimiter_characters = characters(delimiter);
        if candidate.len() < delimiter_characters.len()
            || candidate[candidate.len() - delimiter_characters.len()..] != delimiter_characters[..]
        {
            continue;
        }
        let body = &candidate[..candidate.len() - delimiter_characters.len()];
        // `range(of:options: .backwards)`: the last place the delimiter starts.
        let Some(open) = (0..=body.len().saturating_sub(delimiter_characters.len())).rev().find(|start| {
            body.len() >= delimiter_characters.len()
                && body[*start..*start + delimiter_characters.len()] == delimiter_characters[..]
        }) else {
            continue;
        };
        let inner = &body[open + delimiter_characters.len()..];
        let before_open = &body[..open];
        let inner_text = inner.concat();
        let before_text = before_open.concat();
        let pair_of_single = delimiter_characters.len() == 1
            && (has_suffix(&before_text, delimiter) || has_prefix(&inner_text, delimiter));
        if inner.is_empty()
            || inner.first() == Some(&" ")
            || inner.last() == Some(&" ")
            || contains_characters(inner, &delimiter_characters)
            || !(before_open.is_empty() || before_open.last().is_some_and(|last| is_space_character(last)))
            || pair_of_single
        {
            continue;
        }
        return Some(CoreNoteInlineShortcut {
            mark: *mark,
            open_location: utf16(&before_text),
            delimiter_length: utf16(delimiter),
            inner_length: utf16(&inner_text),
            trailing_space: *needs_space,
        });
    }
    None
}

fn contains_characters(text: &[&str], needle: &[&str]) -> bool {
    needle.is_empty() || text.windows(needle.len()).any(|window| window == needle)
}

// MARK: - Reading inline marks

#[derive(Clone, Default)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    link: Option<String>,
}

const ESCAPABLE: &[&str] = &["\\", "*", "_", "~", "[", "]", "(", ")", "<", ">", "#", "-", "+", "!", "`", "."];

struct Parser<'a> {
    characters: &'a [&'a str],
    index: usize,
    marks: Marks,
    output: Vec<CoreNoteRun>,
}

/// `trimmingCharacters(in: .whitespaces)`.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_whitespace)
}

impl<'a> Parser<'a> {
    fn new(characters: &'a [&'a str], marks: Marks) -> Self {
        Self { characters, index: 0, marks, output: Vec::new() }
    }

    fn append(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let marks = &self.marks;
        if let Some(last) = self.output.last_mut()
            && last.image_id.is_none()
            && last.bold == marks.bold
            && last.italic == marks.italic
            && last.underline == marks.underline
            && last.strike == marks.strike
            && last.link == marks.link
        {
            last.text.push_str(text);
            return;
        }
        self.output.push(CoreNoteRun {
            text: text.to_owned(),
            bold: marks.bold,
            italic: marks.italic,
            underline: marks.underline,
            strike: marks.strike,
            link: marks.link.clone(),
            image_id: None,
        });
    }

    fn starts(&self, text: &[&str]) -> bool {
        self.index + text.len() <= self.characters.len()
            && self.characters[self.index..self.index + text.len()] == *text
    }

    fn parse(&mut self) {
        let count = self.characters.len();
        while self.index < count {
            let character = self.characters[self.index];
            if character == "\\" && self.index + 1 < count && ESCAPABLE.contains(&self.characters[self.index + 1]) {
                let escaped = self.characters[self.index + 1];
                self.append(escaped);
                self.index += 2;
                continue;
            }
            if self.starts(&["<", "u", ">"]) {
                self.marks.underline = true;
                self.index += 3;
                continue;
            }
            if self.starts(&["<", "/", "u", ">"]) {
                self.marks.underline = false;
                self.index += 4;
                continue;
            }
            if character == "!"
                && self.index + 1 < count
                && self.characters[self.index + 1] == "["
                && self.parse_image()
            {
                continue;
            }
            if character == "[" && self.parse_link() {
                continue;
            }
            if character == "<" && self.parse_autolink() {
                continue;
            }
            if self.starts(&["*", "*"]) || self.starts(&["_", "_"]) {
                let delimiter = [character, character];
                if self.marks.bold || self.has_closing(&delimiter, self.index + 2) {
                    self.marks.bold = !self.marks.bold;
                    self.index += 2;
                    continue;
                }
            }
            if self.starts(&["~", "~"]) && (self.marks.strike || self.has_closing(&["~", "~"], self.index + 2)) {
                self.marks.strike = !self.marks.strike;
                self.index += 2;
                continue;
            }
            if character == "*" || character == "_" {
                if self.marks.italic && self.closes_emphasis(self.index) {
                    self.marks.italic = false;
                    self.index += 1;
                    continue;
                }
                if !self.marks.italic
                    && self.opens_emphasis(self.index)
                    && self.has_closing(&[character], self.index + 1)
                {
                    self.marks.italic = true;
                    self.index += 1;
                    continue;
                }
            }
            self.append(character);
            self.index += 1;
        }
    }

    fn has_closing(&self, needle: &[&str], start: usize) -> bool {
        let characters = self.characters;
        if start >= characters.len() || is_space_character(characters[start]) {
            return false;
        }
        let mut position = start + 1;
        while position + needle.len() <= characters.len() {
            if characters[position] == "\\" {
                position += 2;
                continue;
            }
            if characters[position..position + needle.len()] == *needle && !is_space_character(characters[position - 1])
            {
                if needle == ["_"] {
                    let next = position + 1;
                    if next < characters.len() && is_letter_or_number(characters[next]) {
                        position += 1;
                        continue;
                    }
                }
                return true;
            }
            position += 1;
        }
        false
    }

    fn opens_emphasis(&self, position: usize) -> bool {
        let characters = self.characters;
        if position + 1 >= characters.len() || is_space_character(characters[position + 1]) {
            return false;
        }
        if characters[position] == "_" && position > 0 {
            return !is_letter_or_number(characters[position - 1]);
        }
        true
    }

    fn closes_emphasis(&self, position: usize) -> bool {
        let characters = self.characters;
        if position == 0 || is_space_character(characters[position - 1]) {
            return false;
        }
        if characters[position] == "_" && position + 1 < characters.len() {
            return !is_letter_or_number(characters[position + 1]);
        }
        true
    }

    fn matching_bracket(&self, start: usize) -> Option<usize> {
        let mut depth = 0i64;
        let mut position = start;
        while position < self.characters.len() {
            match self.characters[position] {
                "\\" => position += 1,
                "[" => depth += 1,
                "]" => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(position);
                    }
                }
                _ => {}
            }
            position += 1;
        }
        None
    }

    /// The bracket that closes at `close`, then `(address)`: the address's end.
    fn address_end(&self, close: usize) -> Option<usize> {
        if close + 1 >= self.characters.len() || self.characters[close + 1] != "(" {
            return None;
        }
        self.characters[close + 2..].iter().position(|character| *character == ")").map(|offset| close + 2 + offset)
    }

    /// `[text](address)`.
    fn parse_link(&mut self) -> bool {
        let Some(close) = self.matching_bracket(self.index) else { return false };
        let Some(end) = self.address_end(close) else { return false };
        let address = self.characters[close + 2..end].concat();
        let address = trim_spaces(&address);
        if address.is_empty() {
            return false;
        }
        let link = address.replace("%20", " ").replace("%29", ")");
        let mut marks = self.marks.clone();
        marks.link = Some(link);
        let inner_characters = &self.characters[self.index + 1..close];
        let mut inner = Parser::new(inner_characters, marks);
        inner.parse();
        for run in inner.output {
            if run.image_id.is_some() {
                self.output.push(run);
            } else {
                let saved = std::mem::replace(
                    &mut self.marks,
                    Marks {
                        bold: run.bold,
                        italic: run.italic,
                        underline: run.underline,
                        strike: run.strike,
                        link: run.link.clone(),
                    },
                );
                self.append(&run.text);
                self.marks = saved;
            }
        }
        self.index = end + 1;
        true
    }

    /// `![alt](note-image:id)`; another image address becomes a link with its alt text.
    fn parse_image(&mut self) -> bool {
        let Some(close) = self.matching_bracket(self.index + 1) else { return false };
        let Some(end) = self.address_end(close) else { return false };
        let alt = self.characters[self.index + 2..close].concat();
        let address = self.characters[close + 2..end].concat();
        let address = trim_spaces(&address).to_owned();
        let prefix = format!("{IMAGE_SCHEME}:");
        if has_prefix(&address, &prefix) {
            let id: String = address.graphemes(true).skip(prefix.len()).collect();
            self.output.push(CoreNoteRun {
                text: OBJECT_REPLACEMENT.to_owned(),
                image_id: Some(id),
                ..CoreNoteRun::default()
            });
        } else {
            let saved = self.marks.link.replace(address.clone());
            self.append(if alt.is_empty() { &address } else { &alt });
            self.marks.link = saved;
        }
        self.index = end + 1;
        true
    }

    /// `<https://example.com>`.
    fn parse_autolink(&mut self) -> bool {
        let Some(end) = self.characters[self.index..].iter().position(|character| *character == ">") else {
            return false;
        };
        let end = self.index + end;
        let address = self.characters[self.index + 1..end].concat();
        let address_characters = &self.characters[self.index + 1..end];
        let has_scheme = address.contains("://") || has_prefix(&address, "mailto:");
        if !has_scheme || address_characters.contains(&" ") {
            return false;
        }
        let saved = self.marks.link.replace(address.clone());
        self.append(&address);
        self.marks.link = saved;
        self.index = end + 1;
        true
    }
}

/// One line's runs: emphasis, links and pictures read, the marks gone.
pub fn inline_runs(line: &str) -> Vec<CoreNoteRun> {
    let all = characters(line);
    let mut parser = Parser::new(&all, Marks::default());
    parser.parse();
    parser.output
}

/// The text of a line without marks, and without pictures.
pub fn inline_plain_text(line: &str) -> String {
    inline_runs(line).iter().map(|run| run.text.as_str()).collect::<String>().replace(OBJECT_REPLACEMENT, "")
}

/// Swift's `split(separator: "\n", omittingEmptySubsequences: false)`: a `\r\n` pair is one character and
/// does not split.
fn lines(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for character in text.graphemes(true) {
        if character == "\n" {
            lines.push(String::new());
        } else if let Some(last) = lines.last_mut() {
            last.push_str(character);
        }
    }
    lines
}

/// The text a reader sees: no heading, list or emphasis marks, link text without its address, no images.
pub fn plain_text(markdown: &str) -> String {
    lines(markdown).iter().map(|line| inline_plain_text(&parse_block(line).1)).collect::<Vec<_>>().join("\n")
}

/// The lines of a note's body, `\r\n` read as one line end.
pub fn body_lines(markdown: &str) -> Vec<(CoreNoteBlock, Vec<CoreNoteRun>)> {
    lines(&markdown.replace("\r\n", "\n"))
        .iter()
        .map(|line| {
            let (block, content) = parse_block(line);
            (block, inline_runs(&content))
        })
        .collect()
}

/// Picture IDs the body shows, in order: `![…](note-image:<id>)`.
pub fn image_ids(markdown: &str) -> Vec<String> {
    let prefix = format!("]({IMAGE_SCHEME}:");
    let mut ids = Vec::new();
    let mut search = 0;
    while let Some(offset) = markdown[search..].find("![") {
        let start = search + offset;
        let after = start + 2;
        let matched = markdown[after..].find(']').and_then(|close| {
            let close = after + close;
            let rest = markdown[close..].strip_prefix(prefix.as_str())?;
            let length = rest.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-').count();
            (length > 0 && rest[length..].starts_with(')'))
                .then(|| (rest[..length].to_owned(), close + prefix.len() + length + 1))
        });
        match matched {
            Some((id, end)) => {
                ids.push(id);
                search = end;
            }
            None => search = start + 1,
        }
    }
    ids
}

// MARK: - Writing

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Mark {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

fn closing(delimiter: &str) -> &str {
    if delimiter == "<u>" { "</u>" } else { delimiter }
}

fn escaped(character: char, at_line_start: bool) -> String {
    if matches!(character, '\\' | '*' | '_' | '~' | '[' | ']' | '<' | '>' | '`')
        || (at_line_start && matches!(character, '#' | '-' | '+'))
    {
        format!("\\{character}")
    } else {
        character.to_string()
    }
}

/// One paragraph's runs as Markdown, without the paragraph's own prefix. Spaces take the marks both neighbors
/// share, so delimiters always touch text.
pub fn inline_markdown(runs: &[CoreNoteRun], heading: bool) -> String {
    let mut characters = Vec::new();
    let mut marks = Vec::new();
    let mut links = Vec::new();
    let mut images = Vec::new();
    for run in runs {
        for character in run.text.chars() {
            characters.push(character);
            marks.push(Mark {
                bold: run.bold && !heading,
                italic: run.italic,
                underline: run.underline,
                strike: run.strike,
            });
            links.push(run.link.clone());
            images.push(run.image_id.clone());
        }
    }
    let is_space = |index: usize| matches!(characters[index], ' ' | '\t');
    let mut index = 0;
    while index < marks.len() {
        if !is_space(index) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < marks.len() && is_space(end) {
            end += 1;
        }
        let before = if index > 0 { marks[index - 1] } else { Mark::default() };
        let after = if end < marks.len() { marks[end] } else { Mark::default() };
        let shared = Mark {
            bold: before.bold && after.bold,
            italic: before.italic && after.italic,
            underline: before.underline && after.underline,
            strike: before.strike && after.strike,
        };
        marks[index..end].fill(shared);
        index = end;
    }

    let mut output = String::new();
    let mut open: Vec<&str> = Vec::new();
    let close = |depth: usize, open: &mut Vec<&str>, output: &mut String| {
        while open.len() > depth {
            output.push_str(closing(open.pop().unwrap_or_default()));
        }
    };
    let apply = |mark: Mark, open: &mut Vec<&'static str>, output: &mut String| {
        let mut desired: Vec<&'static str> = Vec::new();
        if mark.bold {
            desired.push("**");
        }
        if mark.italic {
            desired.push("*");
        }
        if mark.strike {
            desired.push("~~");
        }
        if mark.underline {
            desired.push("<u>");
        }
        let mut keep = 0;
        while keep < open.len() && keep < desired.len() && open[keep] == desired[keep] {
            keep += 1;
        }
        // A mark that ends closes those opened after it, which reopen.
        if open[keep..].iter().any(|delimiter| !desired.contains(delimiter)) || desired.len() < open.len() {
            while open.len() > keep {
                output.push_str(closing(open.pop().unwrap_or_default()));
            }
        }
        for delimiter in desired.iter().skip(open.len()) {
            output.push_str(delimiter);
            open.push(delimiter);
        }
    };
    let mut position = 0;
    while position < marks.len() {
        if let Some(image_id) = &images[position] {
            close(0, &mut open, &mut output);
            output.push_str(&format!("![]({IMAGE_SCHEME}:{image_id})"));
            position += 1;
            continue;
        }
        if let Some(link) = &links[position] {
            let mut end = position;
            while end < marks.len() && links[end].as_ref() == Some(link) && images[end].is_none() {
                end += 1;
            }
            close(0, &mut open, &mut output);
            output.push('[');
            for inner in position..end {
                apply(marks[inner], &mut open, &mut output);
                output.push_str(&escaped(characters[inner], false));
            }
            close(0, &mut open, &mut output);
            output.push_str(&format!("]({})", link.replace(' ', "%20").replace(')', "%29")));
            position = end;
            continue;
        }
        apply(marks[position], &mut open, &mut output);
        if characters[position] != '\u{FFFC}' {
            output.push_str(&escaped(characters[position], position == 0));
        }
        position += 1;
    }
    close(0, &mut open, &mut output);
    output
}

/// The paragraphs as Markdown, one line each; `ends_with_line_break` adds the empty last line a final line
/// break leaves.
pub fn markdown(paragraphs: &[CoreNoteParagraph], ends_with_line_break: bool) -> String {
    let mut lines = Vec::new();
    let mut counters = [0i64; MAXIMUM_LIST_LEVEL as usize + 1];
    for paragraph in paragraphs {
        let heading = matches!(paragraph.block, CoreNoteBlock::Heading { .. });
        let inline = inline_markdown(&paragraph.runs, heading);
        match paragraph.block {
            CoreNoteBlock::Paragraph => {
                counters = [0; MAXIMUM_LIST_LEVEL as usize + 1];
                lines.push(escaping_list_number(&inline));
            }
            CoreNoteBlock::Heading { level } => {
                counters = [0; MAXIMUM_LIST_LEVEL as usize + 1];
                lines.push(format!("{} {inline}", "#".repeat(level as usize)));
            }
            CoreNoteBlock::Bulleted { level } => {
                let level = (level as usize).min(MAXIMUM_LIST_LEVEL as usize);
                counters[level + 1..].iter_mut().for_each(|counter| *counter = 0);
                lines.push(format!("{}- {inline}", "    ".repeat(level)));
            }
            CoreNoteBlock::Numbered { level } => {
                let level = (level as usize).min(MAXIMUM_LIST_LEVEL as usize);
                counters[level + 1..].iter_mut().for_each(|counter| *counter = 0);
                counters[level] += 1;
                lines.push(format!("{}{}. {inline}", "    ".repeat(level), counters[level]));
            }
        }
    }
    if ends_with_line_break {
        lines.push(String::new());
    }
    lines.join("\n")
}
