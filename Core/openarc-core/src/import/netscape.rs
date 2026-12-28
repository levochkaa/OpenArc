//! Bookmarks from the Netscape HTML file Safari and other browsers export. The apps first read it with
//! `XMLDocument`'s HTML tidying, so this reader builds the tree that tidying leaves for such files:
//!
//! - The charset comes from a `content="…; charset=…"` meta tag, and a byte order mark means UTF-8. Anything
//!   but UTF-8 reads as Windows-1252. Without a charset, or with one other than UTF-8 and Latin-1, text keeps
//!   only ASCII, unless the file has Netscape's own attributes (`ADD_DATE`) or elements (`<nobr>`).
//! - `dt` and `dd` close an open `dt` or `dd` of the same list, `a` closes an open `a`, and blocks close `p`.
//!   A `dt` that gets a block becomes a `dd`, or ends first when it has other content. Children of a list
//!   other than `dt` and `dd` are wrapped in a `dd`.
//! - Inline elements a block's end tag closes open again at the next content, as tidying's inline stack does.
//! - Runs of whitespace in text read as one space; a heading with neither text nor attributes is dropped.
//! - In a link's address, surrounding whitespace is dropped, a backslash reads as a slash, and spaces, `<`,
//!   `>` and characters outside ASCII are percent-encoded. (Tidying keeps one leading space of some addresses,
//!   depending on the text before them; this reader drops it.)

use super::entities::ENTITIES;
use super::foundation as f;
use super::*;
use crate::bytes::Bytes;

/// Files larger than this are not read.
pub const MAXIMUM_FILE_SIZE: usize = 50 * 1024 * 1024;

#[derive(Debug)]
enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Default)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
}

impl Element {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|child| match child {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|element| element.name == name)
    }

    fn raw_text(&self, into: &mut String) {
        for child in &self.children {
            match child {
                Node::Text(text) => into.push_str(text),
                Node::Element(element) => element.raw_text(into),
            }
        }
    }

    /// The text of the element and everything in it, with runs of whitespace as one space.
    fn text(&self) -> String {
        let mut raw = String::new();
        self.raw_text(&mut raw);
        let mut text = String::with_capacity(raw.len());
        let mut in_space = false;
        for character in raw.chars() {
            if matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{C}') {
                if !in_space {
                    text.push(' ');
                }
                in_space = true;
            } else {
                text.push(character);
                in_space = false;
            }
        }
        text
    }
}

/// How tidying reads the file's bytes, and whether it keeps characters outside ASCII in text.
#[derive(Clone, Copy, PartialEq)]
struct Encoding {
    utf8: bool,
    keeps_text: bool,
}

/// Windows-1252's characters for the bytes 0x80 to 0x9F; zero where it has none, and the byte is dropped.
const WINDOWS_1252: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0,
    0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

fn encoding(data: &[u8]) -> Encoding {
    if data.starts_with(b"\xEF\xBB\xBF") {
        return Encoding { utf8: true, keeps_text: true };
    }
    // Netscape's own attributes and elements make tidying write every character.
    let lower = data.to_ascii_lowercase();
    let proprietary = ["add_date", "last_modified", "last_visit", "<marquee", "<nobr", "<blink"]
        .iter()
        .any(|marker| lower.windows(marker.len()).any(|window| window == marker.as_bytes()));
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_ascii_lowercase();
    let Some(start) = head.find("charset=") else { return Encoding { utf8: false, keeps_text: proprietary } };
    let name: String = head[start + 8..]
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        .collect();
    match name.as_str() {
        "utf-8" | "utf8" => Encoding { utf8: true, keeps_text: true },
        "" | "iso-8859-1" | "latin1" | "iso8859-1" => Encoding { utf8: false, keeps_text: true },
        _ => Encoding { utf8: false, keeps_text: proprietary },
    }
}

fn decode(data: &[u8]) -> (String, Encoding) {
    let encoding = encoding(data);
    let text = if encoding.utf8 {
        String::from_utf8_lossy(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data)).into_owned()
    } else {
        data.iter()
            .filter_map(|byte| match byte {
                0x80..=0x9F => char::from_u32(u32::from(WINDOWS_1252[usize::from(byte - 0x80)])).filter(|c| *c != '\0'),
                byte => Some(char::from(*byte)),
            })
            .collect()
    };
    (text.replace('\0', ""), encoding)
}

// MARK: - Entities

fn entity(name: &str) -> Option<char> {
    ENTITIES.binary_search_by(|(key, _)| (*key).cmp(name)).ok().map(|index| ENTITIES[index].1)
}

/// Text with character references decoded. An unknown name stays as written.
fn decode_entities(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        result.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        if let Some(number) = rest.strip_prefix('#') {
            let (hex, digits) = match number.strip_prefix(['x', 'X']) {
                Some(hex) => (true, hex),
                None => (false, number),
            };
            let length = digits.find(|character: char| !character.is_ascii_alphanumeric()).unwrap_or(digits.len());
            let value = if hex {
                u32::from_str_radix(&digits[..length], 16).ok()
            } else {
                digits[..length].parse::<u32>().ok()
            };
            if let Some(character) = value.and_then(char::from_u32).filter(|character| *character != '\0') {
                result.push(character);
            }
            let consumed = (if hex { 2 } else { 1 }) + length;
            rest = &rest[consumed..];
            rest = rest.strip_prefix(';').unwrap_or(rest);
            continue;
        }
        let length = rest.find(|character: char| !character.is_ascii_alphanumeric()).unwrap_or(rest.len());
        match entity(&rest[..length]) {
            Some(character) => {
                result.push(character);
                rest = &rest[length..];
                rest = rest.strip_prefix(';').unwrap_or(rest);
            }
            None => result.push('&'),
        }
    }
    result.push_str(rest);
    result
}

/// Text as tidying keeps it: without its characters outside ASCII when it cannot write them.
fn kept_text(text: String, encoding: Encoding) -> String {
    if encoding.keeps_text || text.is_ascii() {
        return text;
    }
    text.chars()
        .filter_map(|character| match character {
            '\u{A0}' => Some(' '),
            character if character.is_ascii() => Some(character),
            _ => None,
        })
        .collect()
}

// MARK: - Tree

const VOID: &[&str] =
    &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "wbr"];
const RAW_TEXT: &[&str] = &["script", "style", "xmp"];
const INLINE: &[&str] = &[
    "a", "abbr", "b", "big", "cite", "code", "em", "font", "i", "q", "s", "small", "span", "strike", "strong", "sub",
    "sup", "tt", "u",
];
const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
const HEAD: &[&str] = &["base", "link", "meta", "script", "style", "title"];
/// Marks a list made for a list item that had none.
const IMPLICIT: &str = "\u{0}implicit";
const BLOCKS: &[&str] = &[
    "address",
    "blockquote",
    "center",
    "dd",
    "div",
    "dl",
    "dt",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "li",
    "ol",
    "p",
    "pre",
    "table",
    "ul",
];

/// What happens to the inline elements a close ends.
#[derive(Clone, Copy, PartialEq)]
enum Ending {
    /// They stay open and come back in the next block that has content.
    Resume,
    /// They end for good.
    End,
    /// Empty ones end for good; others come back.
    EndEmpty,
}

/// An inline element that is still open, which tidying opens again in the next block with content.
struct Active {
    id: usize,
    name: String,
    attributes: Vec<(String, String)>,
    open: bool,
}

struct Builder {
    stack: Vec<(Element, Option<usize>)>,
    active: Vec<Active>,
    next_id: usize,
    encoding: Encoding,
    /// A list item outside a list: it gets a list when content follows, and goes when a tag comes first.
    pending_term: Option<String>,
    /// Inline elements open again after a block, rather than by their own tag.
    resumed: Vec<usize>,
}

fn is_blank(node: &Node) -> bool {
    match node {
        Node::Text(text) => text.chars().all(|character| character.is_ascii_whitespace()),
        Node::Element(_) => false,
    }
}

impl Builder {
    fn new(encoding: Encoding) -> Self {
        Self {
            stack: vec![(Element { name: "#document".to_owned(), ..Element::default() }, None)],
            active: Vec::new(),
            next_id: 0,
            encoding,
            pending_term: None,
            resumed: Vec::new(),
        }
    }

    fn current(&mut self) -> &mut Element {
        &mut self.stack.last_mut().expect("the document").0
    }

    fn close_top(&mut self, ending: Ending) {
        if self.stack.len() <= 1 {
            return;
        }
        let (element, id) = self.stack.pop().expect("an open element");
        if let Some(id) = id {
            self.resumed.retain(|resumed| *resumed != id);
            let empty = element.children.iter().all(is_blank);
            let ends = ending == Ending::End || (ending == Ending::EndEmpty && empty);
            if ends {
                self.active.retain(|active| active.id != id);
            } else if let Some(active) = self.active.iter_mut().find(|active| active.id == id) {
                active.open = false;
            }
        }
        self.current().children.push(Node::Element(element));
    }

    fn close_to(&mut self, index: usize, ending: Ending) {
        while self.stack.len() > index {
            self.close_top(ending);
        }
    }

    fn open_index(&self, name: &str, stop: &[&str]) -> Option<usize> {
        for (index, (element, _)) in self.stack.iter().enumerate().rev() {
            if element.name == name {
                return Some(index);
            }
            if stop.contains(&element.name.as_str()) {
                return None;
            }
        }
        None
    }

    /// Opens again the inline elements a block closed, in the current element.
    fn resume(&mut self) {
        for index in 0..self.active.len() {
            if self.active[index].open {
                continue;
            }
            self.active[index].open = true;
            let element = Element {
                name: self.active[index].name.clone(),
                attributes: self.active[index].attributes.clone(),
                children: Vec::new(),
            };
            self.stack.push((element, Some(self.active[index].id)));
            self.resumed.push(self.active[index].id);
        }
    }

    /// Closes the inline elements at the top of the stack.
    fn close_inline(&mut self, ending: Ending) {
        while self.stack.len() > 1 && INLINE.contains(&self.stack.last().expect("an element").0.name.as_str()) {
            self.close_top(ending);
        }
    }

    fn push(&mut self, name: String, attributes: Vec<(String, String)>, id: Option<usize>) {
        let element = Element { name, attributes, children: Vec::new() };
        if VOID.contains(&element.name.as_str()) {
            self.current().children.push(Node::Element(element));
        } else {
            self.stack.push((element, id));
        }
    }

    fn start(&mut self, name: String, attributes: Vec<(String, String)>) {
        // A title holds only text: any tag ends it.
        if self.stack.last().is_some_and(|(element, _)| element.name == "title") {
            self.close_top(Ending::End);
        }
        if !INLINE.contains(&name.as_str()) {
            self.pending_term = None;
        }
        // Tags of the head go there, which ends a list a stray item began.
        if HEAD.contains(&name.as_str())
            && let Some(index) = self.stack.iter().position(|(element, _)| element.attribute(IMPLICIT).is_some())
        {
            self.close_to(index, Ending::End);
        }
        if INLINE.contains(&name.as_str()) {
            self.place_pending_term();
            self.resume();
            if name == "a"
                && let Some(index) = self.open_index("a", &["dl", "dd", "dt", "li", "td", "p"])
            {
                self.close_to(index, Ending::End);
            }
            let id = self.next_id;
            self.next_id += 1;
            self.active.push(Active { id, name: name.clone(), attributes: attributes.clone(), open: true });
            self.push(name, attributes, Some(id));
            return;
        }
        if !BLOCKS.contains(&name.as_str()) {
            self.push(name, attributes, None);
            return;
        }
        // A paragraph inside an inline element its own tag opened reads as a line break.
        if name == "p"
            && self.stack.last().is_some_and(|(element, id)| {
                INLINE.contains(&element.name.as_str()) && id.is_some_and(|id| !self.resumed.contains(&id))
            })
        {
            self.push("br".to_owned(), Vec::new(), None);
            return;
        }
        // A block ends open inline elements, a paragraph and a heading; a list item ends them for good.
        let term = name == "dt" || name == "dd";
        let ending = if term { Ending::End } else { Ending::EndEmpty };
        self.close_inline(ending);
        for open in ["p", "h1", "h2", "h3", "h4", "h5", "h6"] {
            if let Some(index) = self.open_index(open, &["dl", "dd", "dt", "li", "td", "th", "table"]) {
                self.close_to(index, ending);
            }
        }
        if term {
            if self.open_index("dl", &[]).is_none() {
                self.pending_term = Some(name);
                return;
            }
            for (index, (element, _)) in self.stack.iter().enumerate().rev() {
                if element.name == "dt" || element.name == "dd" {
                    self.close_to(index, Ending::End);
                    break;
                }
                if element.name == "dl" {
                    break;
                }
            }
            self.push(name, attributes, None);
            return;
        }
        // A list item term holds no block: one with content ends, and the block goes into a new description.
        let current = &self.stack.last().expect("an element").0;
        if current.name == "dt" {
            let heading = HEADINGS.contains(&name.as_str());
            let taken = current.children.iter().any(|child| match child {
                Node::Element(element) => heading || !HEADINGS.contains(&element.name.as_str()),
                text => !is_blank(text),
            });
            if taken {
                self.close_top(Ending::End);
                self.push("dd".to_owned(), Vec::new(), None);
            } else {
                self.stack.last_mut().expect("an element").0.name = "dd".to_owned();
            }
        }
        let paragraph = name == "p";
        self.push(name, attributes, None);
        if paragraph {
            self.resume();
        }
    }

    /// Puts a list item that had no list in a list of its own, now that content follows it.
    fn place_pending_term(&mut self) {
        if let Some(term) = self.pending_term.take() {
            if self.stack.last().is_some_and(|(element, _)| element.name == "title") {
                self.close_top(Ending::End);
            }
            self.push("dl".to_owned(), vec![(IMPLICIT.to_owned(), String::new())], None);
            self.push(term, Vec::new(), None);
        }
    }

    fn end(&mut self, name: &str) {
        self.pending_term = None;
        if INLINE.contains(&name) {
            if let Some(index) = self.open_index(name, &["dl", "dd", "dt", "li", "td", "p"]) {
                self.close_to(index + 1, Ending::Resume);
                self.close_top(Ending::End);
            } else if let Some(position) = self.active.iter().rposition(|active| active.name == name && !active.open) {
                self.active.remove(position);
            }
            return;
        }
        let stop: &[&str] = match name {
            "dt" | "dd" => &["dl"],
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &["dl", "dd", "dt"],
            _ => &[],
        };
        let Some(index) = self.open_index(name, stop) else { return };
        // Whitespace that ends the innermost inline element's content moves after the block, which opens it again.
        let trailing_space = self
            .stack
            .iter()
            .skip(index)
            .rev()
            .find(|(element, id)| id.is_some() && INLINE.contains(&element.name.as_str()))
            .filter(|(element, _)| !element.children.iter().all(is_blank))
            .and_then(|(element, _)| element.children.last())
            .is_some_and(|last| matches!(last, Node::Text(text) if text.ends_with(|c: char| c.is_ascii_whitespace())));
        self.close_to(index, Ending::Resume);
        if trailing_space {
            self.resume();
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let text = kept_text(decode_entities(text), self.encoding);
        if !text.chars().all(|character| character.is_ascii_whitespace()) {
            self.place_pending_term();
            self.resume();
        }
        self.current().children.push(Node::Text(text));
    }

    fn finish(mut self) -> Element {
        self.close_to(1, Ending::Resume);
        let mut document = self.stack.pop().expect("the document").0;
        wrap_lists(&mut document);
        document
    }
}

/// Children of a list other than `dt` and `dd` go into a `dd`, as tidying puts them.
fn wrap_lists(element: &mut Element) {
    for child in &mut element.children {
        if let Node::Element(child) = child {
            wrap_lists(child);
        }
    }
    if element.name != "dl" {
        return;
    }
    let mut children = Vec::new();
    let mut loose: Vec<Node> = Vec::new();
    let flush = |loose: &mut Vec<Node>, children: &mut Vec<Node>| {
        let meaningful = loose.iter().any(|node| match node {
            Node::Text(text) => !text.trim_matches(|character: char| character.is_ascii_whitespace()).is_empty(),
            Node::Element(_) => true,
        });
        if meaningful {
            children.push(Node::Element(Element {
                name: "dd".to_owned(),
                attributes: Vec::new(),
                children: std::mem::take(loose),
            }));
        }
        loose.clear();
    };
    for child in std::mem::take(&mut element.children) {
        match child {
            Node::Element(child) if child.name == "dt" || child.name == "dd" => {
                flush(&mut loose, &mut children);
                children.push(Node::Element(child));
            }
            child => loose.push(child),
        }
    }
    flush(&mut loose, &mut children);
    element.children = children;
}

fn parse(data: &[u8]) -> Element {
    let (text, encoding) = decode(data);
    let mut builder = Builder::new(encoding);
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut text_start = 0;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        let rest = &text[index..];
        if rest.starts_with("<!--") {
            builder.text(&text[text_start..index]);
            index = rest
                .strip_prefix("<!--")
                .and_then(|comment| comment.find("-->"))
                .map_or(bytes.len(), |end| index + 4 + end + 3);
            text_start = index;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            builder.text(&text[text_start..index]);
            index = rest.find('>').map_or(bytes.len(), |end| index + end + 1);
            text_start = index;
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = index + if closing { 2 } else { 1 };
        let name_length = text[name_start..]
            .find(|character: char| {
                !(character.is_ascii_alphanumeric() || character == '-' || character == '_' || character == ':')
            })
            .unwrap_or(text.len() - name_start);
        if name_length == 0 || !bytes[name_start].is_ascii_alphabetic() {
            index += 1;
            continue;
        }
        builder.text(&text[text_start..index]);
        let name = text[name_start..name_start + name_length].to_ascii_lowercase();
        let (attributes, end) = attributes(&text, name_start + name_length);
        index = end;
        text_start = index;
        if closing {
            builder.end(&name);
            continue;
        }
        // Scripts and styles hold no tags; their text is not read.
        if RAW_TEXT.contains(&name.as_str()) {
            let close = format!("</{name}");
            let lower = text[index..].to_ascii_lowercase();
            let content_end = lower.find(&close).map_or(text.len(), |offset| index + offset);
            builder.start(name.clone(), attributes);
            builder.end(&name);
            index = text[content_end..].find('>').map_or(text.len(), |offset| content_end + offset + 1);
            text_start = index;
            continue;
        }
        builder.start(name, attributes);
    }
    builder.text(&text[text_start..]);
    builder.finish()
}

/// A tag's attributes from `start`, and the index after its `>`. Names are lower case.
fn attributes(text: &str, start: usize) -> (Vec<(String, String)>, usize) {
    let bytes = text.as_bytes();
    let mut index = start;
    let mut attributes = Vec::new();
    loop {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        if index >= bytes.len() {
            return (attributes, index);
        }
        if bytes[index] == b'>' {
            return (attributes, index + 1);
        }
        let name_start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() && !matches!(bytes[index], b'=' | b'>' | b'/')
        {
            index += 1;
        }
        let name = text[name_start..index].to_ascii_lowercase();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let mut value = String::new();
        if index < bytes.len() && bytes[index] == b'=' {
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if index < bytes.len() && (bytes[index] == b'"' || bytes[index] == b'\'') {
                let quote = bytes[index];
                let value_start = index + 1;
                let value_end = text[value_start..].find(char::from(quote)).map_or(text.len(), |end| value_start + end);
                value = decode_entities(&text[value_start..value_end]);
                index = (value_end + 1).min(text.len());
            } else {
                let value_start = index;
                while index < bytes.len()
                    && !bytes[index].is_ascii_whitespace()
                    && bytes[index] != b'>'
                    && bytes[index] != b'<'
                {
                    index += 1;
                }
                value = decode_entities(&text[value_start..index]);
            }
        }
        if !name.is_empty() && !attributes.iter().any(|(key, _): &(String, String)| *key == name) {
            attributes.push((name, value));
        }
    }
}

/// An address as tidying leaves it.
fn tidy_address(address: &str) -> String {
    let trimmed = address.trim_matches(|character: char| character.is_ascii_whitespace());
    let mut result = String::with_capacity(trimmed.len());
    for character in trimmed.chars() {
        match character {
            '\\' => result.push('/'),
            '\n' | '\r' => {}
            ' ' | '\t' => result.push_str("%20"),
            '<' | '>' => result.push_str(&format!("%{:02X}", u32::from(character))),
            character if !character.is_ascii() => {
                let mut buffer = [0u8; 4];
                for byte in character.encode_utf8(&mut buffer).bytes() {
                    result.push_str(&format!("%{byte:02X}"));
                }
            }
            character => result.push(character),
        }
    }
    result
}

// MARK: - Bookmarks

/// The bookmarks of a Netscape bookmark file. `untitled_folder` names a folder without a title.
pub fn bookmark_items(data: &[u8], untitled_folder: &str) -> Vec<CoreBookmarkImportItem> {
    if data.len() > MAXIMUM_FILE_SIZE {
        return Vec::new();
    }
    let mut result = Vec::new();
    top_level_items(&parse(data), untitled_folder, &mut None, &mut result);
    result
}

/// The items of every list that stands in no other. Safari's export has no list around its folders: each heading
/// is followed by a list of its own, and links outside folders stand between them.
fn top_level_items<'a>(
    element: &'a Element,
    untitled_folder: &str,
    folder: &mut Option<&'a Element>,
    result: &mut Vec<CoreBookmarkImportItem>,
) {
    for child in element.elements() {
        match child.name.as_str() {
            "h3" => *folder = is_heading(child).then_some(child),
            "dl" => {
                let children = items(child, untitled_folder);
                match folder.take().filter(|_| child.attribute(IMPLICIT).is_none()) {
                    Some(heading) => result.extend(folder_item(heading, children, untitled_folder)),
                    None => result.extend(children),
                }
            }
            _ => top_level_items(child, untitled_folder, folder, result),
        }
    }
}

/// A heading tidying keeps: one with text or attributes.
fn is_heading(element: &Element) -> bool {
    element.name == "h3" && (!element.attributes.is_empty() || !element.text().trim().is_empty())
}

/// A folder with what is in it, or nothing for an empty one.
fn folder_item(
    heading: &Element,
    children: Vec<CoreBookmarkImportItem>,
    untitled_folder: &str,
) -> Option<CoreBookmarkImportItem> {
    if children.is_empty() {
        return None;
    }
    let title = f::trimmed(&heading.text()).unwrap_or_else(|| {
        if heading.attribute("id") == Some("com.apple.ReadingList") {
            "Reading List".to_owned()
        } else {
            untitled_folder.to_owned()
        }
    });
    Some(CoreBookmarkImportItem { title, url_string: None, children })
}

impl Element {
    fn child_where(&self, predicate: impl Fn(&Element) -> bool) -> Option<&Element> {
        self.elements().find(|element| predicate(element))
    }
}

fn items(list: &Element, untitled_folder: &str) -> Vec<CoreBookmarkImportItem> {
    list.elements()
        .filter_map(|element| {
            if let Some(link) = element.child("a")
                && let Some(address) = link.attribute("href").map(tidy_address)
                && !address.is_empty()
            {
                let title = f::trimmed(&link.text()).unwrap_or_else(|| address.clone());
                return Some(CoreBookmarkImportItem { title, url_string: Some(address), children: Vec::new() });
            }
            let heading = element.child_where(is_heading)?;
            folder_item(heading, items(element.child("dl")?, untitled_folder), untitled_folder)
        })
        .collect()
}

#[uniffi::export(name = "core_import_netscape_bookmarks")]
pub fn import_netscape_bookmarks(data: Bytes, untitled_folder: String) -> Vec<CoreBookmarkImportItem> {
    bookmark_items(&data, &untitled_folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = "<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">";

    fn titles(items: &[CoreBookmarkImportItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match &item.url_string {
                Some(url) => format!("{}={url}", item.title),
                None => format!("{}[{}]", item.title, titles(&item.children).join(",")),
            })
            .collect()
    }

    fn read(html: &str) -> Vec<String> {
        titles(&bookmark_items(format!("{META}{html}").as_bytes(), "Untitled"))
    }

    #[test]
    fn a_safari_export_reads_as_folders_of_links() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n\
            <DT><H3 FOLDED ID=\"favorites\">Favorites</H3>\n<DL><p>\n<DT><A HREF=\"https://apple.example\">Apple &amp; co</A>\n\
            </DL><p>\n<DT><H3 ID=\"com.apple.ReadingList\"></H3>\n<DL><p>\n<DT><A HREF=\"https://r.example\"> </A>\n</DL><p>\n</DL><p>";
        assert_eq!(
            read(html),
            ["Favorites[Apple & co=https://apple.example]", "Reading List[https://r.example=https://r.example]"]
        );
    }

    /// Safari 27.3 writes no list around the folders, so each stands at the root of the file.
    #[test]
    fn a_safari_27_export_keeps_every_folder_and_the_links_outside_them() {
        let html = "<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n\
            <DT><H3 id=\"BookmarksBar\">Favorites</H3>\n<DL><p>\n\t<DT><A HREF=\"https://a.example/\">A</A>\n\
            \t<DT><H3>Inner</H3>\n\t<DL><p>\n\t\t<DT><A HREF=\"https://b.example/\">B</A>\n\t</DL><p>\n</DL><p>\n\
            <DT><H3 id=\"BookmarksMenu\">Bookmarks Menu</H3>\n<DL><p>\n</DL><p>\n\
            <DT><A HREF=\"https://c.example/\">C</A>\n\
            <DT><H3>Work</H3>\n<DL><p>\n\t<DT><A HREF=\"https://d.example/\">D</A>\n</DL><p>\n\
            <DT><A HREF=\"https://e.example/\">E</A>\n\
            <DT><H3 id=\"com.apple.ReadingList\">Reading List</H3>\n<DL><p>\n\t<DT><A HREF=\"https://f.example/\">F</A>\n\
            </DL><p>\n</HTML>";
        assert_eq!(
            read(&format!("<HTML>{html}")),
            [
                "Favorites[A=https://a.example/,Inner[B=https://b.example/]]",
                "C=https://c.example/",
                "Work[D=https://d.example/]",
                "E=https://e.example/",
                "Reading List[F=https://f.example/]",
            ]
        );
    }

    #[test]
    fn tidying_rules_apply() {
        assert_eq!(read("<DL><A HREF=x>X</A><A HREF=y>Y</A><DT><A HREF=z>Z</A></DL>"), ["X=x", "Z=z"]);
        assert_eq!(read("<DL><DT><H3></H3><DL><DT><A HREF=e>E</A></DL></DL>"), Vec::<String>::new());
        assert_eq!(read("<DL><DT><A HREF=\" a b<\\é \">A   B\n C</A></DL>"), ["A B C=a%20b%3C/%C3%A9"]);
        assert_eq!(read("<DL><DT><A HREF=x>X<DT><H3>F<DL><DT><A HREF=z>Z</DL></DL>"), ["X=x", "F[Z=z]"]);
        assert_eq!(read("<DL><DT><H3>F</H3><DD>desc<DL><DT><A HREF=w>W</A></DL></DL>"), Vec::<String>::new());
        assert_eq!(titles(&bookmark_items("<DL><DT><A HREF=x>caf\u{E9}</A></DL>".as_bytes(), "U")), ["caf=x"]);
    }
}

#[cfg(test)]
mod debugging {
    use super::*;

    fn write(node: &Node, out: &mut String) {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Element(element) => {
                out.push('<');
                out.push_str(&element.name);
                for (key, value) in &element.attributes {
                    out.push_str(&format!(" {key}=\"{value}\""));
                }
                out.push('>');
                for child in &element.children {
                    write(child, out);
                }
                out.push_str(&format!("</{}>", element.name));
            }
        }
    }

    /// Prints the tree of `OPENARC_NETSCAPE_FILE`, to compare with what tidying makes of it.
    #[test]
    fn print_tree() {
        let Ok(path) = std::env::var("OPENARC_NETSCAPE_FILE") else { return };
        let document = parse(&std::fs::read(path).unwrap());
        let mut out = String::new();
        for child in &document.children {
            write(child, &mut out);
        }
        println!("{out}");
    }
}
