//! JSON as Foundation reads it, in `JSONSerialization` and `JSONDecoder`: a byte order mark may lead, one
//! trailing comma may close an array or object, and of repeated keys the first wins. Numbers and strings
//! follow JSON's grammar, as serde reads them.

use serde_json::{Map, Value};

/// Foundation stops at this depth.
const MAXIMUM_DEPTH: usize = 512;

struct Parser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.bytes.get(self.position).is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn literal(&mut self, word: &[u8], value: Value) -> Option<Value> {
        if self.bytes[self.position..].starts_with(word) {
            self.position += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn string(&mut self) -> Option<String> {
        let start = self.position;
        self.position += 1;
        let mut plain = true;
        loop {
            match self.peek()? {
                b'"' => break,
                b'\\' => {
                    plain = false;
                    self.position += 2;
                }
                byte => {
                    plain &= byte >= 0x20;
                    self.position += 1;
                }
            }
        }
        self.position += 1;
        if plain {
            return std::str::from_utf8(&self.bytes[start + 1..self.position - 1]).ok().map(str::to_owned);
        }
        serde_json::from_slice(self.bytes.get(start..self.position)?).ok()
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit() || matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.position += 1;
        }
        let number: serde_json::Number = serde_json::from_slice(&self.bytes[start..self.position]).ok()?;
        Some(Value::Number(number))
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAXIMUM_DEPTH {
            return None;
        }
        self.skip_space();
        match self.peek()? {
            b'{' => {
                self.position += 1;
                let mut object = Map::new();
                self.skip_space();
                if self.peek()? == b'}' {
                    self.position += 1;
                    return Some(Value::Object(object));
                }
                loop {
                    self.skip_space();
                    if self.peek()? != b'"' {
                        return None;
                    }
                    let key = self.string()?;
                    self.skip_space();
                    if self.peek()? != b':' {
                        return None;
                    }
                    self.position += 1;
                    let value = self.value(depth + 1)?;
                    object.entry(key).or_insert(value);
                    self.skip_space();
                    match self.peek()? {
                        b',' => {
                            self.position += 1;
                            self.skip_space();
                            if self.peek()? == b'}' {
                                self.position += 1;
                                return Some(Value::Object(object));
                            }
                        }
                        b'}' => {
                            self.position += 1;
                            return Some(Value::Object(object));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.position += 1;
                let mut array = Vec::new();
                self.skip_space();
                if self.peek()? == b']' {
                    self.position += 1;
                    return Some(Value::Array(array));
                }
                loop {
                    array.push(self.value(depth + 1)?);
                    self.skip_space();
                    match self.peek()? {
                        b',' => {
                            self.position += 1;
                            self.skip_space();
                            if self.peek()? == b']' {
                                self.position += 1;
                                return Some(Value::Array(array));
                            }
                        }
                        b']' => {
                            self.position += 1;
                            return Some(Value::Array(array));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(Value::String),
            b't' => self.literal(b"true", Value::Bool(true)),
            b'f' => self.literal(b"false", Value::Bool(false)),
            b'n' => self.literal(b"null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }
}

/// A document; `fragments` allows a lone number, string, `true`, `false` or `null`, as `JSONDecoder` and
/// `.fragmentsAllowed` do.
pub fn parse(bytes: &[u8], fragments: bool) -> Option<Value> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut parser = Parser { bytes, position: 0 };
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.position != bytes.len() || (!fragments && !matches!(value, Value::Array(_) | Value::Object(_))) {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_as_foundation_reads() {
        assert_eq!(parse(br#"{"a":1,"a":2}"#, false), Some(serde_json::json!({"a": 1})));
        assert_eq!(parse(b"[1,2,]", false), Some(serde_json::json!([1, 2])));
        assert_eq!(parse(br#"{"a" : 1 , }"#, false), Some(serde_json::json!({"a": 1})));
        for bad in [
            "{,}",
            "[,]",
            "[1,,2]",
            "1",
            "[01]",
            "[1e400]",
            "[\"\\ud800\"]",
            "[\"a\u{1}b\"]",
            "[1]\0",
            "[+1]",
            "[.5]",
            "[1.]",
        ] {
            assert_eq!(parse(bad.as_bytes(), false), None, "{bad}");
        }
        assert_eq!(parse(b"\xEF\xBB\xBF[1]", false), Some(serde_json::json!([1])));
        assert_eq!(parse(b"1", true), Some(serde_json::json!(1)));
        assert_eq!(parse(br#"["\uD83D\uDE00"]"#, false), Some(serde_json::json!(["\u{1F600}"])));
    }

    #[test]
    #[ignore = "measures speed"]
    fn speed() {
        let items: Vec<Value> = (0..60_000)
            .map(|index| serde_json::json!({"id": format!("item-{index}"), "title": "Some title \u{e9} \\ \"q\"", "rank": index as f64 * 1.5, "flags": [true, null, 3]}))
            .collect();
        let text = serde_json::to_vec(&Value::Array(items)).unwrap();
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let ours = parse(&text, false).unwrap();
            let middle = std::time::Instant::now();
            let theirs: Value = serde_json::from_slice(&text).unwrap();
            println!("{} bytes: ours {:?}, serde {:?}", text.len(), middle - start, middle.elapsed());
            assert_eq!(ours, theirs);
        }
    }
}
