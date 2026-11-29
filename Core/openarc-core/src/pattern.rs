//! The part of `NSRegularExpression` (ICU) that the app's text rules use: literals, classes, `\s`, `\S`, `\b`,
//! groups with alternatives, `*`, `+`, `?` and their lazy forms over single characters, and backreferences.
//! Matching backtracks as ICU does, leftmost first; case-insensitive matching compares each character's simple
//! case folding. A pattern outside the subset does not compile, as an invalid one does not in ICU.

use crate::sync::text::FOLDS;

#[derive(Clone, Debug)]
enum Node {
    Char(char),
    /// A class: ranges, `\s` and `\S` inside, and whether it is negated.
    Class {
        ranges: Vec<(char, char)>,
        space: bool,
        not_space: bool,
        negated: bool,
    },
    Space(bool),
    Boundary,
    Group {
        index: Option<usize>,
        alternatives: Vec<Vec<Node>>,
    },
    Repeat {
        node: Box<Node>,
        min: usize,
        max: usize,
        greedy: bool,
    },
    Backreference(usize),
}

#[derive(Debug)]
pub(crate) struct Pattern {
    nodes: Vec<Node>,
    groups: usize,
    case_insensitive: bool,
}

/// A match: its range and each group's, in characters.
#[derive(Clone, Debug)]
pub(crate) struct Match {
    pub start: usize,
    pub end: usize,
    pub groups: Vec<Option<(usize, usize)>>,
}

/// ICU's `\s`: Unicode's `White_Space`.
pub(crate) fn is_icu_space(character: char) -> bool {
    matches!(character, '\t'..='\r' | '\u{85}')
        || matches!(
            character,
            ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
}

/// ICU's `\w`: alphabetic, a mark, a decimal digit, a connector, or a joiner.
fn is_word(character: char) -> bool {
    use icu_properties::props::{Alphabetic, GeneralCategory, GeneralCategoryGroup};
    use icu_properties::{CodePointMapData, CodePointSetData};
    if character.is_ascii() {
        return character.is_ascii_alphanumeric() || character == '_';
    }
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    CodePointSetData::new::<Alphabetic>().contains(character)
        || GeneralCategoryGroup::Mark.contains(category)
        || category == GeneralCategory::DecimalNumber
        || category == GeneralCategory::ConnectorPunctuation
        || matches!(character, '\u{200C}' | '\u{200D}')
}

/// Characters `\b` steps over: grapheme extenders and format characters.
fn is_ignored_by_boundary(character: char) -> bool {
    use icu_properties::props::{GeneralCategory, GraphemeExtend};
    use icu_properties::{CodePointMapData, CodePointSetData};
    !character.is_ascii()
        && (CodePointSetData::new::<GraphemeExtend>().contains(character)
            || CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::Format)
}

/// A character's simple case folding.
pub(crate) fn simple_fold(character: char) -> char {
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    if let Some((_, folded)) = FOLDS.iter().find(|(from, _)| *from == character) {
        let mut characters = folded.chars();
        return match (characters.next(), characters.next()) {
            (Some(only), None) => only,
            _ => character,
        };
    }
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(only), None) => only,
        _ => character,
    }
}

struct Parser<'a> {
    characters: std::iter::Peekable<std::str::Chars<'a>>,
    groups: usize,
}

impl Parser<'_> {
    fn hex(&mut self, digits: usize) -> Option<char> {
        let text: String = (0..digits).map(|_| self.characters.next()).collect::<Option<_>>()?;
        char::from_u32(u32::from_str_radix(&text, 16).ok()?)
    }

    /// An escape after `\`, as a node, or `None` when the subset lacks it.
    fn escape(&mut self) -> Option<Node> {
        Some(match self.characters.next()? {
            's' => Node::Space(true),
            'S' => Node::Space(false),
            'b' => Node::Boundary,
            't' => Node::Char('\t'),
            'n' => Node::Char('\n'),
            'r' => Node::Char('\r'),
            'x' => Node::Char(self.hex(2)?),
            'u' => Node::Char(self.hex(4)?),
            digit @ '1'..='9' => Node::Backreference(digit.to_digit(10)? as usize),
            other if !other.is_ascii_alphanumeric() => Node::Char(other),
            _ => return None,
        })
    }

    fn class_character(&mut self) -> Option<Result<char, Node>> {
        Some(match self.characters.next()? {
            '\\' => match self.escape()? {
                Node::Char(character) => Ok(character),
                node @ Node::Space(_) => Err(node),
                _ => return None,
            },
            character => Ok(character),
        })
    }

    fn class(&mut self) -> Option<Node> {
        let negated = self.characters.next_if_eq(&'^').is_some();
        let (mut ranges, mut space, mut not_space) = (Vec::new(), false, false);
        let mut first = true;
        loop {
            if !first && self.characters.next_if_eq(&']').is_some() {
                break;
            }
            first = false;
            match self.class_character()? {
                Err(Node::Space(true)) => space = true,
                Err(_) => not_space = true,
                Ok(low) => {
                    let high = if self.characters.peek() == Some(&'-') {
                        self.characters.next();
                        if self.characters.peek() == Some(&']') {
                            ranges.push(('-', '-'));
                            low
                        } else {
                            self.class_character()?.ok()?
                        }
                    } else {
                        low
                    };
                    ranges.push((low, high));
                }
            }
        }
        Some(Node::Class { ranges, space, not_space, negated })
    }

    fn atom(&mut self) -> Option<Node> {
        Some(match self.characters.next()? {
            '\\' => self.escape()?,
            '[' => self.class()?,
            '(' => {
                let index = if self.characters.next_if_eq(&'?').is_some() {
                    (self.characters.next()? == ':').then_some(())?;
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups)
                };
                let alternatives = self.alternatives()?;
                (self.characters.next()? == ')').then_some(())?;
                Node::Group { index, alternatives }
            }
            '.' | '^' | '$' | '{' => return None,
            character => Node::Char(character),
        })
    }

    fn sequence(&mut self) -> Option<Vec<Node>> {
        let mut nodes = Vec::new();
        while let Some(&next) = self.characters.peek() {
            if next == '|' || next == ')' {
                break;
            }
            let atom = self.atom()?;
            let (min, max) = match self.characters.peek() {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                _ => {
                    nodes.push(atom);
                    continue;
                }
            };
            self.characters.next();
            let greedy = self.characters.next_if_eq(&'?').is_none();
            if matches!(atom, Node::Group { .. } | Node::Boundary | Node::Backreference(_)) {
                return None;
            }
            nodes.push(Node::Repeat { node: Box::new(atom), min, max, greedy });
        }
        Some(nodes)
    }

    fn alternatives(&mut self) -> Option<Vec<Vec<Node>>> {
        let mut alternatives = vec![self.sequence()?];
        while self.characters.next_if_eq(&'|').is_some() {
            alternatives.push(self.sequence()?);
        }
        Some(alternatives)
    }
}

type Groups = Vec<Option<(usize, usize)>>;

impl Pattern {
    pub(crate) fn new(pattern: &str, case_insensitive: bool) -> Option<Self> {
        let mut parser = Parser { characters: pattern.chars().peekable(), groups: 0 };
        let mut alternatives = parser.alternatives()?;
        if parser.characters.next().is_some() {
            return None;
        }
        let nodes =
            if alternatives.len() == 1 { alternatives.pop()? } else { vec![Node::Group { index: None, alternatives }] };
        Some(Self { nodes, groups: parser.groups, case_insensitive })
    }

    fn same(&self, left: char, right: char) -> bool {
        left == right || (self.case_insensitive && simple_fold(left) == simple_fold(right))
    }

    fn single(&self, node: &Node, character: char) -> bool {
        match node {
            Node::Char(wanted) => self.same(*wanted, character),
            Node::Space(true) => is_icu_space(character),
            Node::Space(false) => !is_icu_space(character),
            Node::Class { ranges, space, not_space, negated } => {
                let folded = simple_fold(character);
                let inside = ranges.iter().any(|&(low, high)| {
                    (low..=high).contains(&character) || (self.case_insensitive && (low..=high).contains(&folded))
                }) || (*space && is_icu_space(character))
                    || (*not_space && !is_icu_space(character));
                inside != *negated
            }
            _ => false,
        }
    }

    fn boundary(text: &[char], position: usize) -> bool {
        let here = match text.get(position) {
            Some(&character) if is_ignored_by_boundary(character) => return false,
            Some(&character) => is_word(character),
            None => false,
        };
        let before = text[..position]
            .iter()
            .rev()
            .find(|character| !is_ignored_by_boundary(**character))
            .is_some_and(|c| is_word(*c));
        here != before
    }

    fn step(
        &self,
        nodes: &[Node],
        text: &[char],
        position: usize,
        groups: &mut Groups,
        next: &mut dyn FnMut(usize, &mut Groups) -> bool,
    ) -> bool {
        let Some((node, rest)) = nodes.split_first() else { return next(position, groups) };
        match node {
            Node::Boundary => Self::boundary(text, position) && self.step(rest, text, position, groups, next),
            Node::Backreference(index) => {
                let Some(Some((start, end))) = groups.get(*index).copied() else {
                    return false;
                };
                let length = end - start;
                position + length <= text.len()
                    && (0..length).all(|offset| self.same(text[start + offset], text[position + offset]))
                    && self.step(rest, text, position + length, groups, next)
            }
            Node::Group { index, alternatives } => {
                let index = *index;
                for alternative in alternatives {
                    let saved = groups.clone();
                    let matched = self.step(alternative, text, position, groups, &mut |end, groups: &mut Groups| {
                        let previous = index.map(|index| groups[index]);
                        if let Some(index) = index {
                            groups[index] = Some((position, end));
                        }
                        if self.step(rest, text, end, groups, next) {
                            return true;
                        }
                        if let (Some(index), Some(previous)) = (index, previous) {
                            groups[index] = previous;
                        }
                        false
                    });
                    if matched {
                        return true;
                    }
                    *groups = saved;
                }
                false
            }
            Node::Repeat { node, min, max, greedy: true } => {
                let run =
                    text[position..].iter().take(*max).take_while(|character| self.single(node, **character)).count();
                run >= *min && (*min..=run).rev().any(|count| self.step(rest, text, position + count, groups, next))
            }
            Node::Repeat { node, min, max, greedy: false } => {
                // One more character at a time, so a short match does not read to the end of the text.
                let mut count = 0;
                loop {
                    if count >= *min && self.step(rest, text, position + count, groups, next) {
                        return true;
                    }
                    if count == *max
                        || !text.get(position + count).is_some_and(|character| self.single(node, *character))
                    {
                        return false;
                    }
                    count += 1;
                }
            }
            single => {
                text.get(position).is_some_and(|character| self.single(single, *character))
                    && self.step(rest, text, position + 1, groups, next)
            }
        }
    }

    /// The first match at or after `from`.
    pub(crate) fn find_at(&self, text: &[char], from: usize) -> Option<Match> {
        let first = match self.nodes.first() {
            Some(Node::Char(character)) => Some(*character),
            _ => None,
        };
        for start in from..=text.len() {
            if let Some(first) = first
                && !text.get(start).is_some_and(|character| self.same(first, *character))
            {
                continue;
            }
            let mut groups = vec![None; self.groups + 1];
            let mut end = None;
            if self.step(&self.nodes, text, start, &mut groups, &mut |position, _| {
                end = Some(position);
                true
            }) {
                let end = end?;
                groups[0] = Some((start, end));
                return Some(Match { start, end, groups });
            }
        }
        None
    }

    /// Every match, left to right, as `matches(in:range:)` lists them.
    pub(crate) fn matches(&self, text: &[char]) -> Vec<Match> {
        let mut found = Vec::new();
        let mut from = 0;
        while from <= text.len() {
            let Some(found_match) = self.find_at(text, from) else { break };
            from = if found_match.end == found_match.start { found_match.end + 1 } else { found_match.end };
            found.push(found_match);
        }
        found
    }

    /// The text of group 1 of the first match.
    pub(crate) fn first_group(&self, text: &str) -> Option<String> {
        let characters: Vec<char> = text.chars().collect();
        let found = self.find_at(&characters, 0)?;
        let (start, end) = found.groups.get(1).copied().flatten()?;
        Some(characters[start..end].iter().collect())
    }

    /// `replacingOccurrences(of:with:options: .regularExpression)` with a template free of `$` and `\`.
    pub(crate) fn replace_all(&self, text: &str, with: &str) -> String {
        let characters: Vec<char> = text.chars().collect();
        let mut result = String::with_capacity(text.len());
        let mut copied = 0;
        for found in self.matches(&characters) {
            result.extend(&characters[copied..found.start]);
            result.push_str(with);
            copied = found.end;
        }
        result.extend(&characters[copied..]);
        result
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    /// `NSRegularExpression`'s matches and replacements for the app's patterns over made-up HTML
    /// (`tests/fixtures/pattern-cases.json.gz`); `OPENARC_PATTERN_FIXTURE` names a larger file.
    #[test]
    fn matches_match_icu() {
        let path = std::env::var("OPENARC_PATTERN_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/pattern-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let text = case["text"].as_str().unwrap();
            let pattern = Pattern::new(case["pattern"].as_str().unwrap(), case["ci"].as_bool().unwrap());
            let got = match &pattern {
                None => json!({"valid": false}),
                Some(pattern) => {
                    let characters: Vec<char> = text.chars().collect();
                    let found: Vec<Value> = pattern
                        .matches(&characters)
                        .iter()
                        .map(|found| {
                            json!(
                                found
                                    .groups
                                    .iter()
                                    .map(|group| group
                                        .map(|(start, end)| characters[start..end].iter().collect::<String>()))
                                    .collect::<Vec<_>>()
                            )
                        })
                        .collect();
                    json!({"valid": true, "matches": found, "replaced": pattern.replace_all(text, " ")})
                }
            };
            if got != *want {
                failures.push(format!("{}: {text:?}\n  got {got}\n  want {want}", case["pattern"]));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }
}
