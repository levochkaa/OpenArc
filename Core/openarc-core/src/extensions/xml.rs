//! Just enough of an XML reader for small service answers: elements and their attributes, in order, as
//! `XMLParser` reports them to its delegate. Reading stops at the first fault, after the events before it.

pub enum Event<'a> {
    Start {
        name: &'a str,
        attributes: Vec<(String, String)>,
    },
    End {
        name: &'a str,
    },
    /// Character data inside the root, references replaced and line ends made line feeds; CDATA sections
    /// included, as `XMLParser` reports them to a delegate without `foundCDATA`.
    Text(String),
}

pub fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn is_name_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_' || character == ':' || !character.is_ascii()
}

fn is_name_character(character: char) -> bool {
    is_name_start(character) || character.is_ascii_digit() || character == '-' || character == '.'
}

fn is_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r')
}

/// Characters XML allows in a document.
fn is_allowed(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r')
        || (u32::from(character) >= 0x20 && !matches!(character, '\u{FFFE}' | '\u{FFFF}'))
}

/// `<?xml version="1.x" encoding="UTF-8" standalone="yes"?>`, in that order, the last two optional; this reader
/// takes only UTF-8.
fn is_declaration(text: &str) -> bool {
    let mut reader = Reader { text, position: 0 };
    let pseudo = |reader: &mut Reader, name: &str, required: bool, valid: &dyn Fn(&str) -> bool| -> Option<bool> {
        let start = reader.position;
        if !reader.skip_space() {
            reader.position = start;
            return (!required).then_some(false);
        }
        if !reader.rest().starts_with(name) {
            reader.position = start;
            return (!required).then_some(false);
        }
        reader.position += name.len();
        reader.skip_space();
        if !reader.rest().starts_with('=') {
            return None;
        }
        reader.position += 1;
        reader.skip_space();
        let quote = reader.rest().chars().next().filter(|quote| *quote == '"' || *quote == '\'')?;
        reader.position += 1;
        let length = reader.rest().find(quote)?;
        let value = &reader.rest()[..length];
        reader.position += length + 1;
        valid(value).then_some(true)
    };
    let version = |value: &str| {
        value
            .strip_prefix("1.")
            .is_some_and(|minor| !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let encoding = |value: &str| value.eq_ignore_ascii_case("UTF-8") || value.eq_ignore_ascii_case("UTF8");
    let standalone = |value: &str| value == "yes" || value == "no";
    if pseudo(&mut reader, "version", true, &version).is_none()
        || pseudo(&mut reader, "encoding", false, &encoding).is_none()
        || pseudo(&mut reader, "standalone", false, &standalone).is_none()
    {
        return false;
    }
    reader.skip_space();
    reader.rest().is_empty()
}

/// Text with its references replaced; `None` for an unknown entity or a reference to no character.
fn unescaped(text: &str) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        let end = rest[start..].find(';')? + start;
        let entity = &rest[start + 1..end];
        let character = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = if let Some(hex) = entity.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    entity.strip_prefix('#')?.parse::<u32>().ok()?
                };
                let character = char::from_u32(number)?;
                let allowed = matches!(character, '\t' | '\n' | '\r') || u32::from(character) >= 0x20;
                if !allowed || matches!(number, 0xFFFE | 0xFFFF) {
                    return None;
                }
                character
            }
        };
        output.push(character);
        rest = &rest[end + 1..];
    }
    output.push_str(rest);
    Some(output)
}

struct Reader<'a> {
    text: &'a str,
    position: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.position..]
    }

    fn skip_space(&mut self) -> bool {
        let start = self.position;
        while self.rest().starts_with(is_space) {
            self.position += 1;
        }
        self.position > start
    }

    fn name(&mut self) -> Option<&'a str> {
        let rest = self.rest();
        if !rest.starts_with(is_name_start) {
            return None;
        }
        let length = rest.find(|character| !is_name_character(character)).unwrap_or(rest.len());
        self.position += length;
        Some(&rest[..length])
    }
}

/// Reads the document, reporting its events in order; `true` when it ends well formed, as `XMLParser.parse()`
/// answers.
pub fn parse(data: &[u8], mut handle: impl FnMut(Event<'_>)) -> bool {
    let text = match std::str::from_utf8(data) {
        Ok(text) => text,
        Err(error) => std::str::from_utf8(&data[..error.valid_up_to()]).unwrap_or_default(),
    };
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut reader = Reader { text, position: 0 };
    let mut open: Vec<&str> = Vec::new();
    let mut seen_root = false;
    while reader.position < text.len() {
        let rest = reader.rest();
        if !rest.starts_with('<') {
            let length = rest.find('<').unwrap_or(rest.len());
            let content = &rest[..length];
            if (open.is_empty() && !content.chars().all(is_space)) || !content.chars().all(is_allowed) {
                return false;
            }
            if content.contains("]]>") {
                return false;
            }
            let Some(content) = unescaped(&content.replace("\r\n", "\n").replace('\r', "\n")) else { return false };
            if !open.is_empty() {
                handle(Event::Text(content));
            }
            reader.position += length;
            continue;
        }
        if rest.starts_with("<?") {
            reader.position += 2;
            let Some(target) = reader.name() else { return false };
            let Some(length) = reader.rest().find("?>") else { return false };
            let body = &reader.rest()[..length];
            if !body.chars().all(is_allowed) || !(body.is_empty() || body.starts_with(is_space)) {
                return false;
            }
            // The declaration may only open the document; no other instruction takes the name.
            if target == "xml" {
                if reader.position != 5 || !is_declaration(body) {
                    return false;
                }
            } else if target.eq_ignore_ascii_case("xml") {
                return false;
            }
            reader.position += length + 2;
        } else if let Some(comment) = rest.strip_prefix("<!--") {
            let Some(length) = comment.find("--") else { return false };
            if !comment[length..].starts_with("-->") || !comment[..length].chars().all(is_allowed) {
                return false;
            }
            reader.position += 4 + length + 3;
        } else if let Some(section) = rest.strip_prefix("<![CDATA[") {
            let Some(length) = section.find("]]>") else { return false };
            if open.is_empty() || !section[..length].chars().all(is_allowed) {
                return false;
            }
            handle(Event::Text(section[..length].replace("\r\n", "\n").replace('\r', "\n")));
            reader.position += 9 + length + 3;
        } else if rest.starts_with("<!DOCTYPE") {
            if seen_root {
                return false;
            }
            let mut depth = 0;
            let mut end = None;
            for (index, character) in rest.char_indices() {
                match character {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    '>' if depth == 0 => {
                        end = Some(index);
                        break;
                    }
                    _ => {}
                }
            }
            let Some(end) = end else { return false };
            reader.position += end + 1;
        } else if rest.starts_with("</") {
            reader.position += 2;
            let Some(name) = reader.name() else { return false };
            reader.skip_space();
            if !reader.rest().starts_with('>') || open.last() != Some(&name) {
                return false;
            }
            reader.position += 1;
            open.pop();
            handle(Event::End { name });
        } else {
            if seen_root && open.is_empty() {
                return false;
            }
            reader.position += 1;
            let Some(name) = reader.name() else { return false };
            let mut attributes: Vec<(String, String)> = Vec::new();
            loop {
                let spaced = reader.skip_space();
                let rest = reader.rest();
                if rest.starts_with("/>") {
                    reader.position += 2;
                    seen_root = true;
                    handle(Event::Start { name, attributes });
                    handle(Event::End { name });
                    break;
                }
                if rest.starts_with('>') {
                    reader.position += 1;
                    seen_root = true;
                    open.push(name);
                    handle(Event::Start { name, attributes });
                    break;
                }
                if !spaced {
                    return false;
                }
                let Some(key) = reader.name() else { return false };
                reader.skip_space();
                if !reader.rest().starts_with('=') {
                    return false;
                }
                reader.position += 1;
                reader.skip_space();
                let Some(quote) = reader.rest().chars().next().filter(|quote| *quote == '"' || *quote == '\'') else {
                    return false;
                };
                reader.position += 1;
                let rest = reader.rest();
                let Some(length) = rest.find(quote) else { return false };
                let raw = &rest[..length];
                if raw.contains('<') || !raw.chars().all(is_allowed) {
                    return false;
                }
                // Line ends become one line feed, then white space in a value becomes spaces.
                let Some(value) = unescaped(&raw.replace("\r\n", "\n").replace(['\t', '\n', '\r'], " ")) else {
                    return false;
                };
                if attributes.iter().any(|(existing, _)| existing == key) {
                    return false;
                }
                attributes.push((key.to_owned(), value));
                reader.position += length + 1;
            }
        }
    }
    seen_root && open.is_empty()
}
