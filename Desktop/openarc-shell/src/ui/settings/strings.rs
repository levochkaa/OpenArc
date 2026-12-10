//! The interface's words for Settings, About and the welcome window: the Mac app's English strings
//! (`Sources/Browser/Resources/en.lproj/Localizable.strings`), by the same keys, so both interfaces read the same.

use std::{collections::HashMap, sync::OnceLock};

const ENGLISH: &str = include_str!("../../../../../Sources/Browser/Resources/en.lproj/Localizable.strings");

fn table() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| parse(ENGLISH))
}

/// A `.strings` file's `"key" = "value";` lines; comments and blank lines skipped.
fn parse(text: &str) -> HashMap<String, String> {
    let mut table = HashMap::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let Some(key) = quoted(&mut rest) else { continue };
        let Some(after) = rest.trim_start().strip_prefix('=') else { continue };
        rest = after.trim_start();
        let Some(value) = quoted(&mut rest) else { continue };
        table.insert(key, value);
    }
    table
}

/// The quoted string at the start of `rest`, unescaped; `rest` moves past it.
fn quoted(rest: &mut &str) -> Option<String> {
    let body = rest.strip_prefix('"')?;
    let mut value = String::new();
    let mut chars = body.char_indices();
    while let Some((index, char)) = chars.next() {
        match char {
            '"' => {
                *rest = &body[index + 1..];
                return Some(value);
            }
            '\\' => match chars.next()?.1 {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                other => value.push(other),
            },
            other => value.push(other),
        }
    }
    None
}

/// The text of `key`, or the key itself when the table lacks it. On Windows and Linux a `key.windows` or `key.linux`
/// beside it (a text that names macOS or the Mac) is read instead.
pub fn t(key: &str) -> String {
    let table = table();
    SYSTEM
        .and_then(|system| table.get(&format!("{key}.{system}")))
        .or_else(|| table.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// The suffix of the keys this system reads before the Mac's own ([`t`]).
const SYSTEM: Option<&str> = if cfg!(target_os = "windows") {
    Some("windows")
} else if cfg!(target_os = "linux") {
    Some("linux")
} else {
    None
};

/// The text of `key` with its `%@`, `%d` and positional `%1$@` places filled from `arguments`, in order.
pub fn tf(key: &str, arguments: &[&str]) -> String {
    format(&t(key), arguments)
}

fn format(template: &str, arguments: &[&str]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut chars = template.chars().peekable();
    while let Some(char) = chars.next() {
        if char != '%' {
            out.push(char);
            continue;
        }
        let mut position = String::new();
        while let Some(digit) = chars.peek().filter(|digit| digit.is_ascii_digit()) {
            position.push(*digit);
            chars.next();
        }
        let index = if chars.peek() == Some(&'$') {
            chars.next();
            position.parse::<usize>().ok().map(|position| position.saturating_sub(1))
        } else {
            None
        };
        match chars.next() {
            Some('%') => out.push('%'),
            Some('@' | 'd' | 'i' | 'u' | 'f' | 's' | 'l') => {
                // `%ld`, `%lld`: the length letters come before the kind.
                while chars.peek().is_some_and(|kind| matches!(kind, 'l' | 'd' | 'u' | 'i')) {
                    chars.next();
                }
                let index = index.unwrap_or_else(|| {
                    next += 1;
                    next - 1
                });
                out.push_str(arguments.get(index).copied().unwrap_or(""));
            }
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_mac_apps_strings() {
        assert_eq!(t("browser.settings.general"), "General");
        assert_eq!(t("browser.no.such.key"), "browser.no.such.key");
    }

    #[test]
    fn reads_this_systems_words() {
        let detail = t("browser.settings.general.appearance.detail");
        if cfg!(target_os = "macos") {
            assert!(detail.contains("macOS"), "{detail}");
        } else {
            assert!(!detail.contains("macOS"), "{detail}");
        }
    }

    #[test]
    fn fills_places_in_order_and_by_position() {
        assert_eq!(format("Ask %@", &["Claude"]), "Ask Claude");
        assert_eq!(format("Step %1$d of %2$d", &["2", "5"]), "Step 2 of 5");
        assert_eq!(format("Sign in to %2$@ as %1$@?", &["ann", "site"]), "Sign in to site as ann?");
        assert_eq!(format("%ld tabs, 100%%", &["3"]), "3 tabs, 100%");
    }

    #[test]
    fn unescapes_quotes_and_line_breaks() {
        let table = parse(r#""a" = "say \"hi\"\nthere";"#);
        assert_eq!(table["a"], "say \"hi\"\nthere");
    }
}
