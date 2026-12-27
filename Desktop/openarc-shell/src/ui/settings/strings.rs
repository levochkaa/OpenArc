//! Native and GPUI windows share the same localized string tables.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock, RwLock},
};

pub(crate) const PREFERENCE: &str = "browser.settings.appLanguage";

macro_rules! catalogs {
    ($($code:literal => $name:literal, $english:literal),+ $(,)?) => {
        pub(super) const LANGUAGES: &[(&str, &str)] = &[$(($code, $name)),+];
        /// A language's English name.
        fn english_name(code: &str) -> &'static str {
            match code {
                $($code => $english,)+
                _ => "",
            }
        }
        pub(super) fn matches_language(code: &str, name: &str, query: &str) -> bool {
            [code, name, english_name(code)].iter().any(|text| text.to_lowercase().contains(query))
        }
        fn catalog(code: &str) -> &'static str {
            match code {
                $($code => include_str!(concat!("../../../../../Sources/Browser/Resources/", $code, ".lproj/Localizable.strings")),)+
                _ => catalog("en"),
            }
        }
    };
}

catalogs! {
    "ms" => "Bahasa Melayu", "Malay",
    "ca" => "Català", "Catalan",
    "da" => "Dansk", "Danish",
    "de" => "Deutsch", "German",
    "en" => "English", "English",
    "en-AU" => "English (Australia)", "English (Australia)",
    "en-CA" => "English (Canada)", "English (Canada)",
    "en-GB" => "English (United Kingdom)", "English (United Kingdom)",
    "es" => "Español", "Spanish",
    "es-MX" => "Español (México)", "Spanish (Mexico)",
    "fr" => "Français", "French",
    "fr-CA" => "Français (Canada)", "French (Canada)",
    "hr" => "Hrvatski", "Croatian",
    "id" => "Indonesia", "Indonesian",
    "it" => "Italiano", "Italian",
    "hu" => "Magyar", "Hungarian",
    "nl" => "Nederlands", "Dutch",
    "nb" => "Norsk Bokmål", "Norwegian Bokmål",
    "pl" => "Polski", "Polish",
    "pt-BR" => "Português (Brasil)", "Portuguese (Brazil)",
    "pt-PT" => "Português (Portugal)", "Portuguese (Portugal)",
    "ro" => "Română", "Romanian",
    "sk" => "Slovenčina", "Slovak",
    "sl" => "Slovenščina", "Slovenian",
    "fi" => "Suomi", "Finnish",
    "sv" => "Svenska", "Swedish",
    "vi" => "Tiếng Việt", "Vietnamese",
    "tr" => "Türkçe", "Turkish",
    "cs" => "Čeština", "Czech",
    "el" => "Ελληνικά", "Greek",
    "ru" => "Русский", "Russian",
    "uk" => "Українська", "Ukrainian",
    "he" => "עברית", "Hebrew",
    "ur" => "اردو", "Urdu",
    "ar" => "العربية", "Arabic",
    "mr" => "मराठी", "Marathi",
    "hi" => "हिन्दी", "Hindi",
    "bn" => "বাংলা", "Bangla",
    "pa" => "ਪੰਜਾਬੀ", "Punjabi",
    "gu" => "ગુજરાતી", "Gujarati",
    "or" => "ଓଡ଼ିଆ", "Odia",
    "ta" => "தமிழ்", "Tamil",
    "te" => "తెలుగు", "Telugu",
    "kn" => "ಕನ್ನಡ", "Kannada",
    "ml" => "മലയാളം", "Malayalam",
    "th" => "ไทย", "Thai",
    "ja" => "日本語", "Japanese",
    "zh-Hans" => "简体中文", "Chinese, Simplified",
    "zh-Hant" => "繁體中文", "Chinese, Traditional",
    "ko" => "한국어", "Korean",
}

pub(super) fn system_label() -> String {
    let system = preferred(&openarc_native::page_tools::system_languages());
    let name = LANGUAGES.iter().find(|(code, _)| *code == system).map_or(system, |(_, name)| *name);
    tf("browser.settings.app_language.system", &[name])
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

type Table = HashMap<String, String>;

fn translations(code: &str) -> Table {
    let mut table = parse(catalog("en"));
    if code != "en" {
        table.extend(parse(catalog(code)));
    }
    if let Some(folder) = openarc_native::store_package::app_data_name() {
        name_app_data(&mut table, &folder);
    }
    table
}

/// The Microsoft Store's package keeps in `folder` what the texts say is in `%APPDATA%`.
fn name_app_data(table: &mut Table, folder: &str) {
    for value in table.values_mut().filter(|value| value.contains("%APPDATA%")) {
        *value = value.replace("%APPDATA%", folder);
    }
}

/// The language's code and its texts.
fn table() -> &'static RwLock<(&'static str, Table)> {
    static TABLE: OnceLock<RwLock<(&'static str, Table)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let codes = if cfg!(test) {
            vec!["en".to_owned()]
        } else {
            super::prefs::text(PREFERENCE)
                .map(|code| vec![code])
                .unwrap_or_else(openarc_native::page_tools::preferred_languages)
        };
        let code = preferred(&codes);
        RwLock::new((code, translations(code)))
    })
}

pub(super) fn apply_language(code: &str) {
    let code = if code.is_empty() { openarc_native::page_tools::system_languages() } else { vec![code.to_owned()] };
    let code = preferred(&code);
    let next = (code, translations(code));
    *table().write().expect("language table") = next;
}

/// The language the interface shows now: its code, and its English name, as a prompt names it to a model.
pub(crate) fn current_language() -> (&'static str, &'static str) {
    let code = table().read().expect("language table").0;
    (code, english_name(code))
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
    let (_, table) = &*table().read().expect("language table");
    SYSTEM
        .and_then(|system| table.get(&format!("{key}.{system}")))
        .or_else(|| table.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// [`t`] as a `&'static str`, for a label kept where the code holds a literal's type: a `match` arm, a field, a row
/// of a table. Each different text is kept once for the life of the process.
pub fn ts(key: &str) -> &'static str {
    static KEPT: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let text = t(key);
    let mut kept = KEPT.get_or_init(Mutex::default).lock().expect("kept texts");
    if let Some(&found) = kept.get(text.as_str()) {
        return found;
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    kept.insert(text);
    text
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
    fn a_package_names_its_own_folder_in_place_of_the_roaming_one() {
        let mut table = parse(catalog("ru"));
        name_app_data(&mut table, r"%LOCALAPPDATA%\Packages\P\LocalCache");
        assert!(table.values().all(|value| !value.contains("%APPDATA%")));
        assert!(
            table["browser.settings.general.theme.detail.windows"]
                .contains(r"%LOCALAPPDATA%\Packages\P\LocalCache\OpenArc\config\themes")
        );
    }

    #[test]
    fn language_search_matches_the_code_native_name_or_english_name() {
        assert!(matches_language("ru", "Русский", "рус"));
        assert!(matches_language("de", "Deutsch", "germ"));
        assert!(matches_language("fr-CA", "Français (Canada)", "fr-ca"));
        assert!(!matches_language("fr", "Français", "fr-ca"));
        assert_eq!(current_language(), ("en", "English"));
        assert_eq!(english_name(preferred(&["ru-RU".to_owned()])), "Russian");
    }

    #[test]
    fn reads_the_mac_apps_strings() {
        assert_eq!(t("browser.settings.general"), "General");
        assert_eq!(t("browser.no.such.key"), "browser.no.such.key");
    }

    #[test]
    fn keeps_one_copy_of_a_text() {
        let first = ts("browser.settings.general");
        assert_eq!(first, "General");
        assert!(std::ptr::eq(first, ts("browser.settings.general")));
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
