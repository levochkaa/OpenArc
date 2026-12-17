//! Native and GPUI windows share the same localized string tables. The running process
//! keeps its language until restart, like Foundation's main bundle.

use std::{collections::HashMap, sync::OnceLock};

pub(super) const PREFERENCE: &str = "browser.settings.appLanguage";

macro_rules! catalogs {
    ($($code:literal => $name:literal),+ $(,)?) => {
        pub(super) const LANGUAGES: &[(&str, &str)] = &[$(($code, $name)),+];
        fn catalog(code: &str) -> &'static str {
            match code {
                $($code => include_str!(concat!("../../../../../Sources/Browser/Resources/", $code, ".lproj/Localizable.strings")),)+
                _ => catalog("en"),
            }
        }
    };
}

catalogs! {
    "ms" => "Bahasa Melayu",
    "ca" => "Català",
    "da" => "Dansk",
    "de" => "Deutsch",
    "en" => "English",
    "en-AU" => "English (Australia)",
    "en-CA" => "English (Canada)",
    "en-GB" => "English (United Kingdom)",
    "es" => "Español",
    "es-MX" => "Español (México)",
    "fr" => "Français",
    "fr-CA" => "Français (Canada)",
    "hr" => "Hrvatski",
    "id" => "Indonesia",
    "it" => "Italiano",
    "hu" => "Magyar",
    "nl" => "Nederlands",
    "nb" => "Norsk Bokmål",
    "pl" => "Polski",
    "pt-BR" => "Português (Brasil)",
    "pt-PT" => "Português (Portugal)",
    "ro" => "Română",
    "sk" => "Slovenčina",
    "sl" => "Slovenščina",
    "fi" => "Suomi",
    "sv" => "Svenska",
    "vi" => "Tiếng Việt",
    "tr" => "Türkçe",
    "cs" => "Čeština",
    "el" => "Ελληνικά",
    "ru" => "Русский",
    "uk" => "Українська",
    "he" => "עברית",
    "ur" => "اردو",
    "ar" => "العربية",
    "mr" => "मराठी",
    "hi" => "हिन्दी",
    "bn" => "বাংলা",
    "pa" => "ਪੰਜਾਬੀ",
    "gu" => "ગુજરાતી",
    "or" => "ଓଡ଼ିଆ",
    "ta" => "தமிழ்",
    "te" => "తెలుగు",
    "kn" => "ಕನ್ನಡ",
    "ml" => "മലയാളം",
    "th" => "ไทย",
    "ja" => "日本語",
    "zh-Hans" => "简体中文",
    "zh-Hant" => "繁體中文",
    "ko" => "한국어",
}

fn preferred(codes: &[String]) -> &'static str {
    for code in codes {
        let normalized = code.replace('_', "-").to_ascii_lowercase();
        let mut parts = normalized.split('-');
        let base = parts.next().unwrap_or_default();
        let suffixes: Vec<_> = parts.collect();
        if base == "zh" {
            return if !suffixes.contains(&"hans")
                && suffixes.iter().any(|part| matches!(*part, "hant" | "tw" | "hk" | "mo"))
            {
                "zh-Hant"
            } else {
                "zh-Hans"
            };
        }
        if let Some(&(code, _)) = LANGUAGES.iter().find(|(code, _)| code.eq_ignore_ascii_case(&normalized)) {
            return code;
        }
        match base {
            "no" | "nn" => return "nb",
            "pt" => return "pt-BR",
            _ => {}
        }
        if let Some(&(code, _)) = LANGUAGES.iter().find(|(code, _)| *code == base) {
            return code;
        }
    }
    "en"
}

fn table() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = parse(catalog("en"));
        if !cfg!(test) {
            let codes = super::prefs::text(PREFERENCE)
                .map(|code| vec![code])
                .unwrap_or_else(openarc_native::page_tools::preferred_languages);
            let selected = preferred(&codes);
            if selected != "en" {
                table.extend(parse(catalog(selected)));
            }
        }
        table
    })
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
    fn matches_language_region_and_script_in_preference_order() {
        for (code, _) in LANGUAGES {
            assert_eq!(preferred(&[code.to_string()]), *code);
            assert_eq!(parse(catalog(code)).len(), parse(catalog("en")).len(), "{code}");
        }
        assert_eq!(preferred(&["zz".into(), "ru_RU".into()]), "ru");
        assert_eq!(preferred(&["zh-HK".into()]), "zh-Hant");
        assert_eq!(preferred(&["zh-Hans-TW".into()]), "zh-Hans");
        assert_eq!(preferred(&["no".into()]), "nb");
        assert_eq!(preferred(&["es-MX".into()]), "es-MX");
        assert_eq!(preferred(&["zz".into()]), "en");
        assert_eq!(parse(catalog("ru"))["browser.tab.new"], "Новая вкладка");
    }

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
