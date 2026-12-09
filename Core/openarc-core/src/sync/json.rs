//! JSON as Foundation's `JSONEncoder` writes it, and the reading rules of its `JSONDecoder`.
//!
//! Stored rows and digests were written by `JSONEncoder` and stay readable and comparable: a value goes out
//! with the same bytes Swift would give it. Numbers take `Double.description` with a trailing `.0` dropped
//! (`1`, `0.5`, `1e+16`, `2.5e-07`), strings escape `"`, `\`, control characters (`\b \t \n \f \r`, else
//! `\u00XX`) and, unless told otherwise, `/`. `.sortedKeys` orders keys by their UTF-8 bytes. Without it
//! Swift's order follows its per-process hash seed; the core writes keys in declaration order instead.

use serde_json::{Map, Value};

/// A JSON value with ordered keys, ready to write.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    /// A `UInt`, as `JSONEncoder` writes it.
    UInt(u64),
    Double(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// The `JSONEncoder.outputFormatting` options the app uses.
#[derive(Clone, Copy, Debug, Default)]
pub struct Format {
    pub sorted_keys: bool,
    pub escapes_slashes: bool,
}

impl Format {
    /// `JSONEncoder()`.
    pub const DEFAULT: Self = Self { sorted_keys: false, escapes_slashes: true };
    /// `[.sortedKeys]`.
    pub const SORTED: Self = Self { sorted_keys: true, escapes_slashes: true };
    /// `[.sortedKeys, .withoutEscapingSlashes]`.
    pub const SORTED_UNESCAPED: Self = Self { sorted_keys: true, escapes_slashes: false };
}

/// `JSONEncoder` throws for a number that is not finite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonFiniteNumber;

impl Json {
    pub fn string(value: &str) -> Self {
        Self::String(value.to_owned())
    }

    pub fn optional_string(value: Option<&str>) -> Self {
        value.map_or(Self::Null, Self::string)
    }

    pub fn optional_double(value: Option<f64>) -> Self {
        value.map_or(Self::Null, Self::Double)
    }

    pub fn strings(values: &[String]) -> Self {
        Self::Array(values.iter().map(|value| Self::string(value)).collect())
    }

    pub fn write(&self, format: Format) -> Result<Vec<u8>, NonFiniteNumber> {
        let mut out = Vec::new();
        self.write_into(&mut out, format)?;
        Ok(out)
    }

    /// As `JSONEncoder` with `.prettyPrinted` writes it: two spaces a level, `" : "` after a key, an empty array or
    /// object as `[\n\n]` or `{\n\n}`.
    pub fn write_pretty(&self, format: Format) -> Result<Vec<u8>, NonFiniteNumber> {
        let mut out = Vec::new();
        self.write_pretty_into(&mut out, format, 0)?;
        Ok(out)
    }

    fn write_pretty_into(&self, out: &mut Vec<u8>, format: Format, depth: usize) -> Result<(), NonFiniteNumber> {
        let indent = |out: &mut Vec<u8>, depth: usize| out.extend(std::iter::repeat_n(b' ', depth * 2));
        match self {
            Self::Array(values) => {
                out.extend_from_slice(b"[\n");
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.extend_from_slice(b",\n");
                    }
                    indent(out, depth + 1);
                    value.write_pretty_into(out, format, depth + 1)?;
                }
                out.push(b'\n');
                indent(out, if values.is_empty() { 0 } else { depth });
                out.push(b']');
            }
            Self::Object(members) => {
                let mut ordered: Vec<&(String, Json)> = members.iter().collect();
                if format.sorted_keys {
                    ordered.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
                }
                out.extend_from_slice(b"{\n");
                for (index, (key, value)) in ordered.iter().enumerate() {
                    if index > 0 {
                        out.extend_from_slice(b",\n");
                    }
                    indent(out, depth + 1);
                    write_string(out, key, format);
                    out.extend_from_slice(b" : ");
                    value.write_pretty_into(out, format, depth + 1)?;
                }
                out.push(b'\n');
                indent(out, if members.is_empty() { 0 } else { depth });
                out.push(b'}');
            }
            value => value.write_into(out, format)?,
        }
        Ok(())
    }

    fn write_into(&self, out: &mut Vec<u8>, format: Format) -> Result<(), NonFiniteNumber> {
        match self {
            Self::Null => out.extend_from_slice(b"null"),
            Self::Bool(value) => out.extend_from_slice(if *value { b"true" } else { b"false" }),
            Self::Int(value) => out.extend_from_slice(value.to_string().as_bytes()),
            Self::UInt(value) => out.extend_from_slice(value.to_string().as_bytes()),
            Self::Double(value) => out.extend_from_slice(number(*value)?.as_bytes()),
            Self::String(value) => write_string(out, value, format),
            Self::Array(values) => {
                out.push(b'[');
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.push(b',');
                    }
                    value.write_into(out, format)?;
                }
                out.push(b']');
            }
            Self::Object(members) => {
                let mut ordered: Vec<&(String, Json)> = members.iter().collect();
                if format.sorted_keys {
                    ordered.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
                }
                out.push(b'{');
                for (index, (key, value)) in ordered.into_iter().enumerate() {
                    if index > 0 {
                        out.push(b',');
                    }
                    write_string(out, key, format);
                    out.push(b':');
                    value.write_into(out, format)?;
                }
                out.push(b'}');
            }
        }
        Ok(())
    }
}

/// Builds an object member by member, as a keyed encoding container does.
#[derive(Default)]
pub struct Object(Vec<(String, Json)>);

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    /// `encode(_:forKey:)`.
    pub fn put(mut self, key: &str, value: Json) -> Self {
        self.set(key, value);
        self
    }

    /// `encodeIfPresent(_:forKey:)`.
    pub fn put_some(mut self, key: &str, value: Option<Json>) -> Self {
        if let Some(value) = value {
            self.set(key, value);
        }
        self
    }

    /// A later write of a key replaces its value in place, as a container does.
    pub fn set(&mut self, key: &str, value: Json) {
        if let Some(member) = self.0.iter_mut().find(|member| member.0 == key) {
            member.1 = value;
        } else {
            self.0.push((key.to_owned(), value));
        }
    }

    pub fn build(self) -> Json {
        Json::Object(self.0)
    }
}

/// `Double.description` without a trailing `.0`, as `JSONEncoder` writes a `Double`.
pub fn number(value: f64) -> Result<String, NonFiniteNumber> {
    if !value.is_finite() {
        return Err(NonFiniteNumber);
    }
    if value == 0.0 {
        return Ok(if value.is_sign_negative() { "-0" } else { "0" }.to_owned());
    }
    // `{:e}` gives the shortest digits that read back as `value`, as Swift's description does.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("exponent");
    let exponent: i32 = exponent.parse().expect("exponent digits");
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let mut text = String::new();
    if negative {
        text.push('-');
    }
    if !(-4..16).contains(&exponent) {
        text.push_str(&digits[..1]);
        if digits.len() > 1 {
            text.push('.');
            text.push_str(&digits[1..]);
        }
        text.push('e');
        text.push(if exponent < 0 { '-' } else { '+' });
        text.push_str(&format!("{:02}", exponent.unsigned_abs()));
    } else if exponent < 0 {
        text.push_str("0.");
        for _ in 0..(-exponent - 1) {
            text.push('0');
        }
        text.push_str(&digits);
    } else {
        let integer_digits = exponent as usize + 1;
        if digits.len() <= integer_digits {
            text.push_str(&digits);
            for _ in digits.len()..integer_digits {
                text.push('0');
            }
        } else {
            text.push_str(&digits[..integer_digits]);
            text.push('.');
            text.push_str(&digits[integer_digits..]);
        }
    }
    Ok(text)
}

fn write_string(out: &mut Vec<u8>, value: &str, format: Format) {
    out.push(b'"');
    for byte in value.bytes() {
        match byte {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'/' if format.escapes_slashes => out.extend_from_slice(b"\\/"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x09 => out.extend_from_slice(b"\\t"),
            0x0A => out.extend_from_slice(b"\\n"),
            0x0C => out.extend_from_slice(b"\\f"),
            0x0D => out.extend_from_slice(b"\\r"),
            0x00..=0x1F => out.extend_from_slice(format!("\\u{byte:04x}").as_bytes()),
            _ => out.push(byte),
        }
    }
    out.push(b'"');
}

// MARK: - Reading

/// A value `JSONDecoder` would refuse: missing, of another type, or out of range.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid JSON at {0}")]
pub struct DecodeError(pub String);

pub type Decoded<T> = Result<T, DecodeError>;

pub fn error<T>(what: impl Into<String>) -> Decoded<T> {
    Err(DecodeError(what.into()))
}

pub fn parse(bytes: &[u8]) -> Decoded<Value> {
    serde_json::from_slice(bytes).map_err(|error| DecodeError(error.to_string()))
}

/// A keyed decoding container.
#[derive(Clone, Copy)]
pub struct Keyed<'a>(pub &'a Map<String, Value>);

impl<'a> Keyed<'a> {
    pub fn of(value: &'a Value) -> Decoded<Self> {
        match value {
            Value::Object(map) => Ok(Self(map)),
            _ => error("expected an object"),
        }
    }

    /// `contains(_:)`: the key is there, even with a null.
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// The value, or `None` when the key is missing or null, as `decodeIfPresent` reads it.
    pub fn present(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    pub fn value(&self, key: &str) -> Decoded<&'a Value> {
        match self.0.get(key) {
            Some(value) => Ok(value),
            None => error(format!("missing {key}")),
        }
    }

    /// `decode(_:forKey:)`: the key must hold a value of the type; null fails.
    pub fn decode<T>(&self, key: &str, read: impl FnOnce(&'a Value) -> Decoded<T>) -> Decoded<T> {
        let value = self.value(key)?;
        if value.is_null() {
            return error(format!("null {key}"));
        }
        read(value).map_err(|DecodeError(what)| DecodeError(format!("{key}: {what}")))
    }

    /// `decodeIfPresent(_:forKey:)`: missing or null is `None`, any other type fails.
    pub fn decode_if_present<T>(&self, key: &str, read: impl FnOnce(&'a Value) -> Decoded<T>) -> Decoded<Option<T>> {
        match self.present(key) {
            None => Ok(None),
            Some(value) => read(value).map(Some).map_err(|DecodeError(what)| DecodeError(format!("{key}: {what}"))),
        }
    }

    /// `decode(T?.self, forKey:)`: the key must be there; null is `None`.
    pub fn decode_optional<T>(&self, key: &str, read: impl FnOnce(&'a Value) -> Decoded<T>) -> Decoded<Option<T>> {
        let value = self.value(key)?;
        if value.is_null() {
            return Ok(None);
        }
        read(value).map(Some).map_err(|DecodeError(what)| DecodeError(format!("{key}: {what}")))
    }

    /// `try? decodeIfPresent(_:forKey:)`: anything unreadable is `None`.
    pub fn lenient<T>(&self, key: &str, read: impl FnOnce(&'a Value) -> Decoded<T>) -> Option<T> {
        self.decode_if_present(key, read).ok().flatten()
    }
}

pub fn string(value: &Value) -> Decoded<String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        _ => error("expected a string"),
    }
}

pub fn boolean(value: &Value) -> Decoded<bool> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        _ => error("expected a boolean"),
    }
}

pub fn double(value: &Value) -> Decoded<f64> {
    match value {
        Value::Number(number) => number.as_f64().map_or_else(|| error("expected a number"), Ok),
        _ => error("expected a number"),
    }
}

/// An `Int`: a number with an exact integer value.
pub fn integer(value: &Value) -> Decoded<i64> {
    match value {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                return Ok(integer);
            }
            match number.as_f64() {
                Some(float) if float.fract() == 0.0 && float.abs() < 9.223_372_036_854_775e18 => Ok(float as i64),
                _ => error("expected an integer"),
            }
        }
        _ => error("expected an integer"),
    }
}

pub fn array<T>(value: &Value, mut read: impl FnMut(&Value) -> Decoded<T>) -> Decoded<Vec<T>> {
    match value {
        Value::Array(items) => items.iter().map(&mut read).collect(),
        _ => error("expected an array"),
    }
}

pub fn strings(value: &Value) -> Decoded<Vec<String>> {
    array(value, string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_swift_writes_them() {
        let cases = [
            (0.0, "0"),
            (-0.0, "-0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000"),
            (123_456_789_012_345_680.0, "1.2345678901234568e+17"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (1e21, "1e+21"),
            (5e-324, "5e-324"),
            (1.797_693_134_862_315_7e308, "1.7976931348623157e+308"),
            (1_764_331_234.567_891, "1764331234.567891"),
            (2.5e-7, "2.5e-07"),
            (100.0, "100"),
            (1e300, "1e+300"),
            (0.300_000_000_000_000_04, "0.30000000000000004"),
            (-2.75, "-2.75"),
            (9_007_199_254_740_992.0, "9007199254740992"),
            (12_345_678.9, "12345678.9"),
        ];
        for (value, text) in cases {
            assert_eq!(number(value).unwrap(), text, "{value}");
        }
        assert_eq!(number(f64::NAN), Err(NonFiniteNumber));
    }

    #[test]
    fn strings_escape_as_swift_escapes_them() {
        let value = Json::Array(vec![
            Json::string("\u{0}\u{1}\u{8}\u{9}\u{a}\u{c}\u{d}\u{1f}\u{7f}"),
            Json::string("\"\\/"),
            Json::string("\u{2028}é😀"),
        ]);
        assert_eq!(
            String::from_utf8(value.write(Format::DEFAULT).unwrap()).unwrap(),
            "[\"\\u0000\\u0001\\b\\t\\n\\f\\r\\u001f\u{7f}\",\"\\\"\\\\\\/\",\"\u{2028}é😀\"]"
        );
        assert_eq!(Json::string("a/b").write(Format::SORTED_UNESCAPED).unwrap(), b"\"a/b\"");
    }

    #[test]
    fn sorted_keys_follow_utf8_bytes() {
        let object = Json::Object(
            ["b10", "b9", "B1", "a", "é", "e\u{301}x", "~", "_"]
                .iter()
                .enumerate()
                .map(|(index, key)| ((*key).to_owned(), Json::Int(index as i64)))
                .collect(),
        );
        assert_eq!(
            String::from_utf8(object.write(Format::SORTED).unwrap()).unwrap(),
            "{\"B1\":2,\"_\":7,\"a\":3,\"b10\":0,\"b9\":1,\"e\u{301}x\":5,\"~\":6,\"é\":4}"
        );
    }
}
