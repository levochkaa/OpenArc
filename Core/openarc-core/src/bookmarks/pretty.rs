//! JSON as `JSONSerialization` writes it with `[.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]`: two
//! spaces of indent, `"key" : value`, an empty array or object over two lines, keys in byte order, whole
//! numbers without a fraction and others in `%.17g`, and characters outside ASCII as they are.

use serde_json::{Number, Value};

pub fn write(value: &Value) -> String {
    let mut output = String::new();
    write_value(value, 0, false, &mut output);
    output
}

/// As `JSONEncoder` with `[.prettyPrinted, .sortedKeys]` writes: the same, with slashes escaped.
pub fn write_escaping_slashes(value: &Value) -> String {
    let mut output = String::new();
    write_value(value, 0, true, &mut output);
    output
}

fn indent(level: usize, output: &mut String) {
    for _ in 0..level {
        output.push_str("  ");
    }
}

fn write_value(value: &Value, level: usize, slashes: bool, output: &mut String) {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(flag) => output.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => output.push_str(&number_text(number)),
        Value::String(text) => write_string(text, slashes, output),
        Value::Array(items) => {
            output.push_str("[\n");
            if items.is_empty() {
                output.push('\n');
            }
            for (index, item) in items.iter().enumerate() {
                indent(level + 1, output);
                write_value(item, level + 1, slashes, output);
                output.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
            }
            indent(level, output);
            output.push(']');
        }
        Value::Object(object) => {
            output.push_str("{\n");
            if object.is_empty() {
                output.push('\n');
            }
            let mut entries: Vec<(&String, &Value)> = object.iter().collect();
            entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
            for (index, (key, item)) in entries.iter().enumerate() {
                indent(level + 1, output);
                write_string(key, slashes, output);
                output.push_str(" : ");
                write_value(item, level + 1, slashes, output);
                output.push_str(if index + 1 < entries.len() { ",\n" } else { "\n" });
            }
            indent(level, output);
            output.push('}');
        }
    }
}

fn write_string(text: &str, slashes: bool, output: &mut String) {
    output.push('"');
    for character in text.chars() {
        match character {
            '/' if slashes => output.push_str("\\/"),
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{8}' => output.push_str("\\b"),
            '\u{C}' => output.push_str("\\f"),
            character if u32::from(character) < 0x20 => output.push_str(&format!("\\u{:04x}", u32::from(character))),
            character => output.push(character),
        }
    }
    output.push('"');
}

fn number_text(number: &Number) -> String {
    if let Some(value) = number.as_i64() {
        return value.to_string();
    }
    if let Some(value) = number.as_u64() {
        return value.to_string();
    }
    double_text(number.as_f64().unwrap_or(0.0))
}

/// A whole number as an integer, any other as C's `%.17g`.
pub fn double_text(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    if value.fract() == 0.0 && value.abs() < 9.223_372_036_854_776e18 {
        return format!("{}", value as i64);
    }
    general(value, 17)
}

/// C's `%.{precision}g`.
fn general(value: f64, precision: usize) -> String {
    let scientific = format!("{:.*e}", precision - 1, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if exponent < -4 || exponent >= precision as i32 {
        let mantissa = trim_fraction(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    let decimals = (precision as i32 - 1 - exponent).max(0) as usize;
    trim_fraction(&format!("{value:.decimals$}")).to_owned()
}

fn trim_fraction(text: &str) -> &str {
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_as_jsonserialization_prints_them() {
        assert_eq!(double_text(1.5), "1.5");
        assert_eq!(double_text(100.0), "100");
        assert_eq!(double_text(-0.0), "-0");
        assert_eq!(double_text(0.1), "0.10000000000000001");
        assert_eq!(double_text(1e300), "1.0000000000000001e+300");
        assert_eq!(double_text(1e-7), "9.9999999999999995e-08");
        assert_eq!(double_text(0.30000000000000004), "0.30000000000000004");
    }

    #[test]
    fn empty_containers_take_two_lines() {
        let value: Value = serde_json::from_str(r#"{"b": [], "a": {"x": "a/b\u0001"}}"#).unwrap();
        assert_eq!(write(&value), "{\n  \"a\" : {\n    \"x\" : \"a/b\\u0001\"\n  },\n  \"b\" : [\n\n  ]\n}");
    }
}
