//! The translation offer: which language a page is in, and whether to offer to translate it, translate it at once
//! or leave it alone, from the person's languages and the choices they made in the offer's menu (Never Translate
//! This Site, Never Translate a language, Always Translate a language). The platforms read a sample of the page
//! with [`LANGUAGE_SAMPLE_SCRIPT`], may add the system's own guess from that text, and keep the choices as JSON
//! under one preference key; translating itself stays with the engine.

use serde_json::{Map, Value, json};

use crate::web::components::UrlComponents;

/// Reads the page's declared language and up to 3,000 characters of its text, as JSON: `lang`, `text`.
pub const LANGUAGE_SAMPLE_SCRIPT: &str = r#"(() => {
  const d = document;
  let lang = (d.documentElement && d.documentElement.getAttribute('lang')) || '';
  if (!lang) {
    const meta = d.querySelector('meta[http-equiv="content-language" i]');
    lang = meta ? (meta.getAttribute('content') || '') : '';
  }
  const text = d.body ? Array.from((d.body.innerText || '').slice(0, 6000)).slice(0, 3000).join('') : '';
  return JSON.stringify({ lang: lang.split(',')[0].trim(), text: (d.title || '') + '\n' + text });
})()"#;

/// The script that reads a page's language sample.
#[uniffi::export(name = "core_language_sample_script")]
pub fn language_sample_script() -> String {
    LANGUAGE_SAMPLE_SCRIPT.to_owned()
}

/// What [`LANGUAGE_SAMPLE_SCRIPT`] answered.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreLanguageSample {
    pub declared: String,
    pub text: String,
}

/// Reads the script's answer; `None` for anything else.
#[uniffi::export(name = "core_language_sample")]
pub fn language_sample(answer: Option<String>) -> Option<CoreLanguageSample> {
    let value: Value = serde_json::from_str(answer.as_deref()?).ok()?;
    // Some engines hand a string result back still quoted once more.
    let value = match value {
        Value::String(inner) => serde_json::from_str(&inner).ok()?,
        other => other,
    };
    Some(CoreLanguageSample {
        declared: value.get("lang")?.as_str().unwrap_or_default().to_owned(),
        text: value.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
    })
}

/// A language code as the translator takes it: the lowercase primary subtag ("de" for "de-AT"), old codes renamed,
/// Chinese with its script's region (`zh-CN`, `zh-TW`). `None` for an empty or undetermined code.
#[uniffi::export(name = "core_translation_base_language")]
pub fn base_language(code: String) -> Option<String> {
    let lower = code.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = lower.split('-').filter(|part| !part.is_empty());
    let primary = parts.next()?;
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    let rest: Vec<&str> = parts.collect();
    Some(
        match primary {
            "und" | "zxx" | "mul" => return None,
            "zh" => {
                let traditional = rest.contains(&"hant")
                    || (!rest.contains(&"hans") && rest.iter().any(|part| matches!(*part, "tw" | "hk" | "mo")));
                if traditional { "zh-TW" } else { "zh-CN" }
            }
            "iw" => "he",
            "in" => "id",
            "ji" => "yi",
            "nb" | "nn" => "no",
            "jw" => "jv",
            "fil" => "tl",
            other => other,
        }
        .to_owned(),
    )
}

/// Letters of a script, counted in a page's text.
#[derive(Default)]
struct Scripts {
    latin: usize,
    cyrillic: usize,
    greek: usize,
    arabic: usize,
    hebrew: usize,
    devanagari: usize,
    bengali: usize,
    thai: usize,
    georgian: usize,
    armenian: usize,
    hangul: usize,
    kana: usize,
    han: usize,
    tamil: usize,
    telugu: usize,
    gujarati: usize,
    kannada: usize,
    malayalam: usize,
    gurmukhi: usize,
    khmer: usize,
    lao: usize,
    myanmar: usize,
    sinhala: usize,
    ethiopic: usize,
}

impl Scripts {
    fn count(text: &str) -> Self {
        let mut scripts = Self::default();
        for char in text.chars() {
            let code = char as u32;
            match code {
                0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => scripts.latin += 1,
                0x400..=0x52F => scripts.cyrillic += 1,
                0x370..=0x3FF | 0x1F00..=0x1FFF => scripts.greek += 1,
                0x600..=0x6FF | 0x750..=0x77F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => scripts.arabic += 1,
                0x590..=0x5FF => scripts.hebrew += 1,
                0x900..=0x97F => scripts.devanagari += 1,
                0x980..=0x9FF => scripts.bengali += 1,
                0xA00..=0xA7F => scripts.gurmukhi += 1,
                0xA80..=0xAFF => scripts.gujarati += 1,
                0xB80..=0xBFF => scripts.tamil += 1,
                0xC00..=0xC7F => scripts.telugu += 1,
                0xC80..=0xCFF => scripts.kannada += 1,
                0xD00..=0xD7F => scripts.malayalam += 1,
                0xD80..=0xDFF => scripts.sinhala += 1,
                0xE00..=0xE7F => scripts.thai += 1,
                0xE80..=0xEFF => scripts.lao += 1,
                0x1000..=0x109F => scripts.myanmar += 1,
                0x10A0..=0x10FF | 0x1C90..=0x1CBF => scripts.georgian += 1,
                0x530..=0x58F => scripts.armenian += 1,
                0x1200..=0x139F => scripts.ethiopic += 1,
                0x1780..=0x17FF => scripts.khmer += 1,
                0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => scripts.hangul += 1,
                0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => scripts.kana += 1,
                0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => scripts.han += 1,
                _ => {}
            }
        }
        scripts
    }
}

/// The most common words of languages written in Latin letters, for telling them apart.
const LATIN_WORDS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "the", "and", "of", "to", "in", "is", "that", "for", "it", "with", "as", "was", "on", "are", "you", "this",
            "be", "at", "by", "not", "or", "have", "from", "they", "we", "but", "an", "which", "their", "has",
        ],
    ),
    (
        "de",
        &[
            "der", "die", "und", "in", "den", "von", "zu", "das", "mit", "sich", "des", "auf", "für", "ist", "im",
            "dem", "nicht", "ein", "eine", "als", "auch", "es", "an", "werden", "aus", "er", "hat", "dass", "sie",
            "nach",
        ],
    ),
    (
        "fr",
        &[
            "de", "la", "le", "et", "les", "des", "en", "un", "du", "une", "que", "est", "pour", "qui", "dans", "par",
            "plus", "pas", "au", "sur", "ne", "se", "ce", "il", "sont", "avec", "son", "aux", "nous", "vous",
        ],
    ),
    (
        "es",
        &[
            "de", "la", "que", "el", "en", "y", "los", "del", "se", "las", "por", "un", "para", "con", "no", "una",
            "su", "al", "es", "lo", "como", "más", "pero", "sus", "le", "ya", "o", "este", "sí", "porque",
        ],
    ),
    (
        "it",
        &[
            "di", "e", "il", "la", "che", "in", "a", "per", "un", "del", "non", "è", "una", "da", "sono", "con", "le",
            "si", "gli", "della", "al", "dei", "nel", "alla", "più", "anche", "come", "ma", "ha", "questo",
        ],
    ),
    (
        "pt",
        &[
            "de", "a", "o", "que", "e", "do", "da", "em", "um", "para", "é", "com", "não", "uma", "os", "no", "se",
            "na", "por", "mais", "as", "dos", "como", "mas", "foi", "ao", "ele", "das", "tem", "você",
        ],
    ),
    (
        "nl",
        &[
            "de", "en", "van", "het", "een", "in", "is", "dat", "op", "te", "zijn", "voor", "met", "die", "niet",
            "aan", "er", "om", "ook", "als", "bij", "of", "door", "maar", "worden", "wordt", "naar", "je", "dan",
            "wat",
        ],
    ),
    (
        "pl",
        &[
            "i", "w", "nie", "na", "się", "z", "do", "to", "że", "jest", "o", "jak", "ale", "po", "co", "tak", "za",
            "od", "jego", "przez", "dla", "czy", "już", "tym", "może", "są", "być", "oraz", "które", "przy",
        ],
    ),
    (
        "sv",
        &[
            "och", "i", "att", "det", "som", "en", "på", "är", "av", "för", "med", "till", "den", "har", "de", "inte",
            "om", "ett", "var", "men", "så", "från", "vi", "kan", "jag", "eller", "sig", "hade", "när", "efter",
        ],
    ),
    (
        "da",
        &[
            "og", "i", "at", "det", "er", "en", "til", "på", "som", "de", "med", "af", "for", "den", "ikke", "der",
            "har", "et", "var", "jeg", "om", "fra", "men", "kan", "vi", "sig", "så", "eller", "skal", "efter",
        ],
    ),
    (
        "no",
        &[
            "og", "i", "det", "som", "på", "er", "en", "til", "av", "for", "med", "at", "ikke", "har", "den", "de",
            "et", "om", "var", "jeg", "fra", "men", "kan", "vi", "seg", "så", "eller", "skal", "etter", "også",
        ],
    ),
    (
        "fi",
        &[
            "ja", "on", "ei", "se", "että", "oli", "hän", "mutta", "kun", "ovat", "myös", "sen", "joka", "tai", "niin",
            "kuin", "jos", "nyt", "vain", "mitä", "olla", "ole", "tämä", "ovat", "voi", "sitä", "jo", "hänen", "minä",
            "kanssa",
        ],
    ),
    (
        "cs",
        &[
            "a", "se", "v", "na", "je", "že", "to", "s", "z", "do", "o", "jako", "ale", "k", "pro", "by", "jsou", "si",
            "tak", "jeho", "které", "který", "jsem", "už", "po", "od", "jen", "nebo", "být", "také",
        ],
    ),
    (
        "sk",
        &[
            "a", "sa", "v", "na", "je", "že", "to", "s", "z", "do", "o", "ako", "ale", "k", "pre", "by", "sú", "si",
            "tak", "jeho", "ktoré", "ktorý", "som", "už", "po", "od", "len", "alebo", "byť", "aj",
        ],
    ),
    (
        "hu",
        &[
            "a", "az", "és", "hogy", "nem", "is", "egy", "meg", "de", "van", "ez", "csak", "már", "volt", "el", "ha",
            "mint", "még", "kell", "azt", "ki", "vagy", "fel", "sem", "lesz", "pedig", "minden", "lehet", "akkor",
            "után",
        ],
    ),
    (
        "ro",
        &[
            "de", "și", "în", "a", "la", "cu", "o", "nu", "pe", "care", "din", "se", "că", "un", "mai", "este",
            "pentru", "sunt", "să", "al", "ca", "dar", "fost", "lui", "sau", "acest", "fi", "au", "prin", "într",
        ],
    ),
    (
        "tr",
        &[
            "ve",
            "bir",
            "bu",
            "da",
            "de",
            "için",
            "ile",
            "çok",
            "daha",
            "ne",
            "olarak",
            "gibi",
            "en",
            "o",
            "ama",
            "var",
            "kadar",
            "sonra",
            "olan",
            "her",
            "değil",
            "mi",
            "ya",
            "ben",
            "şey",
            "onun",
            "diye",
            "yok",
            "üzerinde",
            "olduğu",
        ],
    ),
    (
        "id",
        &[
            "yang", "dan", "di", "ini", "itu", "dengan", "untuk", "dari", "dalam", "tidak", "akan", "pada", "juga",
            "ke", "ada", "oleh", "atau", "saya", "kami", "bisa", "karena", "sudah", "mereka", "lebih", "telah", "anda",
            "jika", "seperti", "hanya", "harus",
        ],
    ),
    (
        "vi",
        &[
            "và", "của", "là", "có", "các", "những", "được", "cho", "không", "một", "trong", "người", "này", "với",
            "đã", "khi", "để", "từ", "về", "cũng", "như", "đến", "thì", "theo", "nhiều", "tôi", "năm", "ra", "sẽ",
            "nhưng",
        ],
    ),
    (
        "ca",
        &[
            "de", "la", "i", "el", "que", "a", "en", "les", "un", "del", "per", "una", "els", "amb", "és", "no", "es",
            "al", "més", "com", "però", "seu", "dels", "són", "va", "ha", "aquest", "també", "pel", "seva",
        ],
    ),
    (
        "hr",
        &[
            "i", "je", "u", "na", "da", "se", "za", "su", "od", "s", "a", "koji", "o", "kao", "ali", "što", "biti",
            "ili", "iz", "to", "sam", "nije", "će", "bi", "kako", "samo", "koja", "još", "ima", "već",
        ],
    ),
    (
        "lt",
        &[
            "ir", "yra", "kad", "su", "į", "iš", "kaip", "bet", "tai", "ne", "jo", "o", "buvo", "dėl", "per", "už",
            "ar", "mes", "jie", "nuo", "apie", "taip", "tik", "kuris", "kurie", "savo", "nėra", "dar", "jau", "po",
        ],
    ),
    (
        "lv",
        &[
            "un", "ir", "ka", "par", "ar", "no", "uz", "kas", "to", "bet", "lai", "arī", "tas", "vai", "tā", "bija",
            "pie", "kā", "nav", "pēc", "jau", "tikai", "kad", "viņš", "mēs", "savu", "var", "līdz", "tad", "šo",
        ],
    ),
    (
        "et",
        &[
            "ja", "on", "ei", "et", "see", "ka", "oli", "kui", "mis", "ta", "aga", "nii", "või", "siis", "oma", "ning",
            "kes", "veel", "ole", "üle", "pärast", "kõik", "nagu", "mida", "seda", "selle", "mitte", "olla", "sest",
            "ainult",
        ],
    ),
];

/// The language of `text` from its letters: the script, then for Latin letters the most common words. `None` when
/// the text is too short or no language stands out.
fn text_language(text: &str) -> Option<String> {
    let scripts = Scripts::count(text);
    let total = scripts.latin
        + scripts.cyrillic
        + scripts.greek
        + scripts.arabic
        + scripts.hebrew
        + scripts.devanagari
        + scripts.bengali
        + scripts.thai
        + scripts.georgian
        + scripts.armenian
        + scripts.hangul
        + scripts.kana
        + scripts.han
        + scripts.tamil
        + scripts.telugu
        + scripts.gujarati
        + scripts.kannada
        + scripts.malayalam
        + scripts.gurmukhi
        + scripts.khmer
        + scripts.lao
        + scripts.myanmar
        + scripts.sinhala
        + scripts.ethiopic;
    if total < 20 {
        return None;
    }
    // Japanese mixes kana with Chinese characters; a fifth of kana among them is Japanese.
    if scripts.kana * 5 >= scripts.kana + scripts.han && scripts.kana > 4 {
        return Some("ja".to_owned());
    }
    let ranked = [
        (scripts.hangul, "ko"),
        (scripts.han, "zh"),
        (scripts.cyrillic, "cyrillic"),
        (scripts.greek, "el"),
        (scripts.arabic, "arabic"),
        (scripts.hebrew, "he"),
        (scripts.devanagari, "hi"),
        (scripts.bengali, "bn"),
        (scripts.thai, "th"),
        (scripts.georgian, "ka"),
        (scripts.armenian, "hy"),
        (scripts.tamil, "ta"),
        (scripts.telugu, "te"),
        (scripts.gujarati, "gu"),
        (scripts.kannada, "kn"),
        (scripts.malayalam, "ml"),
        (scripts.gurmukhi, "pa"),
        (scripts.khmer, "km"),
        (scripts.lao, "lo"),
        (scripts.myanmar, "my"),
        (scripts.sinhala, "si"),
        (scripts.ethiopic, "am"),
        (scripts.latin, "latin"),
    ];
    let (count, script) = ranked.iter().copied().max_by_key(|(count, _)| *count)?;
    // A page of English menus around a short foreign text is not foreign: the leading script needs most letters.
    if count * 2 < total {
        return None;
    }
    match script {
        "zh" => Some(chinese_variant(text).to_owned()),
        "cyrillic" => Some(cyrillic_language(text).to_owned()),
        "arabic" => Some(arabic_language(text).to_owned()),
        "latin" => latin_language(text),
        other => Some(other.to_owned()),
    }
}

/// Simplified or Traditional Chinese, by characters only one of them uses.
fn chinese_variant(text: &str) -> &'static str {
    const SIMPLIFIED: &str = "这们个说时国会来对为学发经过还进现开关问门长见东车书记话间";
    const TRADITIONAL: &str = "這們個說時國會來對為學發經過還進現開關問門長見東車書記話間";
    let simplified = text.chars().filter(|char| SIMPLIFIED.contains(*char)).count();
    let traditional = text.chars().filter(|char| TRADITIONAL.contains(*char)).count();
    if traditional > simplified { "zh-TW" } else { "zh-CN" }
}

/// Which Cyrillic language, by the letters only some of them have.
fn cyrillic_language(text: &str) -> &'static str {
    let has = |letters: &str| {
        text.chars().filter(|char| letters.contains(char.to_lowercase().next().unwrap_or(*char))).count()
    };
    let ukrainian = has("іїєґ");
    let belarusian = has("ў");
    let serbian = has("ђјљњћџ");
    let kazakh = has("әғқңөұүһ");
    let macedonian = has("ѓќѕ");
    let russian = has("ыэё");
    let bulgarian_hard = has("ъ");
    if kazakh > 2 {
        "kk"
    } else if serbian > 2 {
        if macedonian > 0 { "mk" } else { "sr" }
    } else if belarusian > 1 {
        "be"
    } else if ukrainian > 2 && ukrainian * 2 > russian {
        "uk"
    } else if russian == 0 && bulgarian_hard > 2 {
        "bg"
    } else {
        "ru"
    }
}

/// Arabic, Persian or Urdu, by the letters Arabic does not use.
fn arabic_language(text: &str) -> &'static str {
    let urdu = text.chars().filter(|char| "ےٹڈڑں".contains(*char)).count();
    let persian = text.chars().filter(|char| "پچژگ".contains(*char)).count();
    if urdu > 2 {
        "ur"
    } else if persian > 2 {
        "fa"
    } else {
        "ar"
    }
}

/// Among languages in Latin letters, the one whose common words fill the text most, when it clearly leads.
fn latin_language(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|char: char| !char.is_alphabetic() && char != '\'')
        .filter(|word| !word.is_empty())
        .take(600)
        .collect();
    if words.len() < 8 {
        return None;
    }
    // On short forms, initials and fragments such as the E in E-mail
    // can account for half the winning score. Count longer words only.
    let short = words.len() < 24;
    let mut scores: Vec<(usize, &str)> = LATIN_WORDS
        .iter()
        .map(|(language, common)| {
            (
                words.iter().filter(|word| (!short || word.chars().nth(1).is_some()) && common.contains(word)).count(),
                *language,
            )
        })
        .collect();
    // Vietnamese letters settle it at once.
    let vietnamese =
        lower.chars().filter(|char| "ơưđạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ".contains(*char)).count();
    if vietnamese > 3 {
        return Some("vi".to_owned());
    }
    scores.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    let (best, language) = scores[0];
    let second = scores.get(1).map_or(0, |score| score.0);
    // Enough common words, and clearly more than the next language's.
    if best * 8 < words.len() || best < 4 || best * 4 < second * 5 {
        return None;
    }
    Some(language.to_owned())
}

/// The page's language: what its text reads as, by the system's guess (`recognized`) or the core's own, checked
/// against what the page declares. A declared language wins unless the text clearly reads otherwise, as sites keep
/// `lang="en"` in templates whatever they hold.
#[uniffi::export(name = "core_page_language")]
pub fn page_language(declared: String, text: String, recognized: Option<String>) -> Option<String> {
    let declared = base_language(declared);
    let read = recognized.and_then(base_language).or_else(|| text_language(&text).and_then(base_language));
    match (declared, read) {
        (Some(declared), Some(read)) if same_language(&declared, &read) => Some(declared),
        (_, Some(read)) => Some(read),
        (declared, None) => declared,
    }
}

/// Two codes name one language for reading: one primary subtag, and for Chinese one script.
fn same_language(a: &str, b: &str) -> bool {
    match (base_language(a.to_owned()), base_language(b.to_owned())) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// A language's English name, for the offer's menu ("Never Translate German"); the code for one the table lacks.
#[uniffi::export(name = "core_language_display_name")]
pub fn language_display_name(code: String) -> String {
    let Some(base) = base_language(code.clone()) else { return code };
    match base.as_str() {
        "af" => "Afrikaans",
        "am" => "Amharic",
        "ar" => "Arabic",
        "be" => "Belarusian",
        "bg" => "Bulgarian",
        "bn" => "Bengali",
        "ca" => "Catalan",
        "cs" => "Czech",
        "da" => "Danish",
        "de" => "German",
        "el" => "Greek",
        "en" => "English",
        "es" => "Spanish",
        "et" => "Estonian",
        "fa" => "Persian",
        "fi" => "Finnish",
        "fr" => "French",
        "gu" => "Gujarati",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "hr" => "Croatian",
        "hu" => "Hungarian",
        "hy" => "Armenian",
        "id" => "Indonesian",
        "it" => "Italian",
        "ja" => "Japanese",
        "ka" => "Georgian",
        "kk" => "Kazakh",
        "km" => "Khmer",
        "kn" => "Kannada",
        "ko" => "Korean",
        "lo" => "Lao",
        "lt" => "Lithuanian",
        "lv" => "Latvian",
        "mk" => "Macedonian",
        "ml" => "Malayalam",
        "my" => "Burmese",
        "nl" => "Dutch",
        "no" => "Norwegian",
        "pa" => "Punjabi",
        "pl" => "Polish",
        "pt" => "Portuguese",
        "ro" => "Romanian",
        "ru" => "Russian",
        "si" => "Sinhala",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "sr" => "Serbian",
        "sv" => "Swedish",
        "ta" => "Tamil",
        "te" => "Telugu",
        "th" => "Thai",
        "tl" => "Filipino",
        "tr" => "Turkish",
        "uk" => "Ukrainian",
        "ur" => "Urdu",
        "vi" => "Vietnamese",
        "zh-CN" => "Chinese (Simplified)",
        "zh-TW" => "Chinese (Traditional)",
        _ => return code,
    }
    .to_owned()
}

/// What to do with a page once its language is known.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreTranslationOffer {
    /// The person reads it, or chose never to have it translated.
    None,
    /// Show the offer.
    Offer { language: String },
    /// They chose Always Translate for its language.
    Translate { language: String },
}

/// The menu's choices for one page.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreTranslationChoices {
    pub never_site: bool,
    pub never_language: bool,
    pub always_language: bool,
}

const NEVER_SITES: &str = "neverSites";
const NEVER_LANGUAGES: &str = "neverLanguages";
const ALWAYS_LANGUAGES: &str = "alwaysLanguages";

fn choices_object(choices: Option<&str>) -> Map<String, Value> {
    choices
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn list(object: &Map<String, Value>, key: &str) -> Vec<String> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The site a choice is kept for: the page's host, lowercase, without `www.`.
fn site_of(url_string: &str) -> Option<String> {
    let components = UrlComponents::parse(url_string)?;
    let scheme = components.scheme()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = components.host()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    (!host.is_empty()).then_some(host)
}

fn site_matches(host: &str, site: &str) -> bool {
    host == site || host.ends_with(&format!(".{site}"))
}

/// The choices kept for `url_string` and `language`.
#[uniffi::export(name = "core_translation_choices")]
pub fn translation_choices(choices: Option<String>, url_string: String, language: String) -> CoreTranslationChoices {
    let object = choices_object(choices.as_deref());
    let language = base_language(language).unwrap_or_default();
    let never_site = site_of(&url_string)
        .is_some_and(|host| list(&object, NEVER_SITES).iter().any(|site| site_matches(&host, site)));
    CoreTranslationChoices {
        never_site,
        never_language: list(&object, NEVER_LANGUAGES).contains(&language),
        always_language: list(&object, ALWAYS_LANGUAGES).contains(&language),
    }
}

/// What to do with a page in `language` at `url_string` for a person who reads `preferred` (the system's
/// languages, first first).
#[uniffi::export(name = "core_translation_offer")]
pub fn translation_offer(
    language: Option<String>,
    preferred: Vec<String>,
    url_string: String,
    choices: Option<String>,
) -> CoreTranslationOffer {
    let Some(language) = language.and_then(base_language) else { return CoreTranslationOffer::None };
    if site_of(&url_string).is_none() {
        return CoreTranslationOffer::None;
    }
    let preferred: Vec<String> = preferred.into_iter().filter_map(base_language).collect();
    let preferred = if preferred.is_empty() { vec!["en".to_owned()] } else { preferred };
    if preferred.contains(&language) {
        return CoreTranslationOffer::None;
    }
    let kept = translation_choices(choices, url_string, language.clone());
    if kept.never_site || kept.never_language {
        CoreTranslationOffer::None
    } else if kept.always_language {
        CoreTranslationOffer::Translate { language }
    } else {
        CoreTranslationOffer::Offer { language }
    }
}

/// Which of the menu's choices to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreTranslationChoice {
    NeverSite,
    NeverLanguage,
    AlwaysLanguage,
}

/// The choices with one turned on or off; Never and Always for one language exclude each other. `None` when nothing
/// is left, so the platform removes the key.
#[uniffi::export(name = "core_set_translation_choice")]
pub fn set_translation_choice(
    choices: Option<String>,
    choice: CoreTranslationChoice,
    url_string: String,
    language: String,
    on: bool,
) -> Option<String> {
    let mut object = choices_object(choices.as_deref());
    let language = base_language(language).unwrap_or_default();
    fn edit(object: &mut Map<String, Value>, key: &str, value: &str, on: bool) {
        let mut items = list(object, key);
        items.retain(|item| item != value);
        if on && !value.is_empty() {
            items.push(value.to_owned());
        }
        if items.is_empty() {
            object.remove(key);
        } else {
            object.insert(key.to_owned(), json!(items));
        }
    }
    match choice {
        CoreTranslationChoice::NeverSite => {
            let Some(host) = site_of(&url_string) else { return choices };
            if on {
                edit(&mut object, NEVER_SITES, &host, true);
            } else {
                // Off takes away every kept site this page falls under.
                let kept = list(&object, NEVER_SITES);
                for site in kept.iter().filter(|site| site_matches(&host, site)) {
                    edit(&mut object, NEVER_SITES, site, false);
                }
            }
        }
        CoreTranslationChoice::NeverLanguage => {
            edit(&mut object, NEVER_LANGUAGES, &language, on);
            if on {
                edit(&mut object, ALWAYS_LANGUAGES, &language, false);
            }
        }
        CoreTranslationChoice::AlwaysLanguage => {
            edit(&mut object, ALWAYS_LANGUAGES, &language, on);
            if on {
                edit(&mut object, NEVER_LANGUAGES, &language, false);
            }
        }
    }
    (!object.is_empty()).then(|| Value::Object(object).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GERMAN: &str = "Die Bundesregierung hat am Mittwoch beschlossen, dass die neuen Regeln für den Verkehr in \
                          der Stadt ab dem nächsten Jahr gelten sollen. Es ist nicht klar, wie die Länder auf die \
                          Pläne reagieren werden, aber die Verbände haben sich bereits kritisch geäußert.";
    const ENGLISH: &str = "The government said on Wednesday that the new rules for traffic in the city will apply \
                           from next year. It is not clear how the states will react to the plans, but the groups \
                           have already been critical of them and they say that it has to change.";
    const FRENCH: &str = "Le gouvernement a annoncé mercredi que les nouvelles règles pour la circulation dans la \
                          ville seront appliquées dès l'année prochaine. Il n'est pas clair comment les régions vont \
                          réagir à ces projets, mais les associations sont déjà critiques.";
    const SPANISH: &str = "El gobierno anunció el miércoles que las nuevas normas para el tráfico en la ciudad se \
                           aplicarán a partir del próximo año. No está claro cómo reaccionarán las regiones a los \
                           planes, pero las asociaciones ya se han mostrado críticas con el proyecto.";

    #[test]
    fn languages_read_from_their_text() {
        assert_eq!(text_language(GERMAN).as_deref(), Some("de"));
        assert_eq!(text_language(ENGLISH).as_deref(), Some("en"));
        assert_eq!(text_language(FRENCH).as_deref(), Some("fr"));
        assert_eq!(text_language(SPANISH).as_deref(), Some("es"));
        assert_eq!(
            text_language("Правительство в среду объявило, что новые правила дорожного движения вступят в силу.")
                .as_deref(),
            Some("ru")
        );
        assert_eq!(text_language("Уряд у середу оголосив, що нові правила дорожнього руху набудуть чинності з наступного року і її підтримують.").as_deref(), Some("uk"));
        assert_eq!(
            text_language("政府は水曜日、市内の交通に関する新しい規則を来年から適用すると発表しました。").as_deref(),
            Some("ja")
        );
        assert_eq!(
            text_language("政府周三宣布，城市交通新规则将从明年开始实施，这些规则对我们来说很重要。").as_deref(),
            Some("zh-CN")
        );
        assert_eq!(
            text_language("政府週三宣布，城市交通新規則將從明年開始實施，這些規則對我們來說很重要。").as_deref(),
            Some("zh-TW")
        );
        assert_eq!(
            text_language("정부는 수요일 시내 교통에 관한 새로운 규칙을 내년부터 적용한다고 발표했습니다.").as_deref(),
            Some("ko")
        );
        assert_eq!(
            text_language("ხელისუფლებამ ოთხშაბათს გამოაცხადა, რომ ქალაქში მოძრაობის ახალი წესები.").as_deref(),
            Some("ka")
        );
        assert_eq!(text_language("Hi"), None, "too short to tell");
    }

    #[test]
    fn login_labels_and_initials_are_not_language_evidence() {
        let form =
            "Log in\nEN\nPL\nLog in\nE‑MAIL\nRemember me\nPASSWORD\nForgot password?\nContinue\nData Systems S.A.";
        assert_eq!(page_language(String::new(), form.into(), None), None);
        assert_eq!(page_language("en".into(), form.into(), None).as_deref(), Some("en"));
        assert_eq!(page_language("de".into(), form.into(), None).as_deref(), Some("de"));
        assert_eq!(text_language("Die Stadt ist für den Verkehr in der Region wichtig.").as_deref(), Some("de"));
    }

    #[test]
    fn a_declared_language_yields_only_to_text_that_clearly_reads_otherwise() {
        assert_eq!(page_language("de-DE".into(), GERMAN.into(), None).as_deref(), Some("de"));
        assert_eq!(page_language("en".into(), GERMAN.into(), None).as_deref(), Some("de"), "a template's lang");
        assert_eq!(page_language("fr".into(), "Bonjour".into(), None).as_deref(), Some("fr"), "too little text");
        assert_eq!(page_language(String::new(), ENGLISH.into(), None).as_deref(), Some("en"));
        assert_eq!(
            page_language("en".into(), GERMAN.into(), Some("it".into())).as_deref(),
            Some("it"),
            "the system's guess"
        );
        assert_eq!(page_language("zh-Hant".into(), String::new(), None).as_deref(), Some("zh-TW"));
        assert_eq!(page_language(String::new(), String::new(), None), None);
    }

    #[test]
    fn codes_take_the_translators_form() {
        assert_eq!(base_language("de_AT".into()).as_deref(), Some("de"));
        assert_eq!(base_language("iw".into()).as_deref(), Some("he"));
        assert_eq!(base_language("nb-NO".into()).as_deref(), Some("no"));
        assert_eq!(base_language("zh-Hans-CN".into()).as_deref(), Some("zh-CN"));
        assert_eq!(base_language("und".into()), None);
        assert_eq!(base_language("x".into()), None);
        assert_eq!(language_display_name("de-CH".into()), "German");
    }

    #[test]
    fn the_offer_follows_the_persons_languages_and_choices() {
        let url = "https://www.spiegel.de/politik".to_owned();
        let english = vec!["en-US".to_owned(), "ru".to_owned()];
        assert_eq!(
            translation_offer(Some("de".into()), english.clone(), url.clone(), None),
            CoreTranslationOffer::Offer { language: "de".into() }
        );
        assert_eq!(
            translation_offer(Some("ru".into()), english.clone(), url.clone(), None),
            CoreTranslationOffer::None
        );
        assert_eq!(
            translation_offer(Some("de".into()), english.clone(), "openarc://settings".into(), None),
            CoreTranslationOffer::None
        );
        let never_site = set_translation_choice(None, CoreTranslationChoice::NeverSite, url.clone(), "de".into(), true);
        assert_eq!(never_site.as_deref(), Some(r#"{"neverSites":["spiegel.de"]}"#));
        assert_eq!(
            translation_offer(Some("de".into()), english.clone(), "https://m.spiegel.de/".into(), never_site.clone()),
            CoreTranslationOffer::None,
            "subdomains of a site go with it"
        );
        assert_eq!(
            set_translation_choice(
                never_site,
                CoreTranslationChoice::NeverSite,
                "https://m.spiegel.de".into(),
                String::new(),
                false
            ),
            None
        );
        let always =
            set_translation_choice(None, CoreTranslationChoice::AlwaysLanguage, url.clone(), "de-AT".into(), true);
        assert_eq!(
            translation_offer(Some("de".into()), english.clone(), url.clone(), always.clone()),
            CoreTranslationOffer::Translate { language: "de".into() }
        );
        let never =
            set_translation_choice(always, CoreTranslationChoice::NeverLanguage, url.clone(), "de".into(), true);
        assert_eq!(never.as_deref(), Some(r#"{"neverLanguages":["de"]}"#), "never takes always's place");
        assert_eq!(
            translation_choices(never, url.clone(), "de".into()),
            CoreTranslationChoices { never_site: false, never_language: true, always_language: false }
        );
    }

    #[test]
    fn the_sample_reads_once_or_twice_quoted() {
        let answer = r#"{"lang":"de","text":"Hallo"}"#.to_owned();
        let sample = CoreLanguageSample { declared: "de".into(), text: "Hallo".into() };
        assert_eq!(language_sample(Some(answer.clone())), Some(sample.clone()));
        assert_eq!(language_sample(Some(serde_json::to_string(&answer).unwrap())), Some(sample));
        assert_eq!(language_sample(Some("nonsense".into())), None);
    }

    #[test]
    fn the_translation_target_matches_the_offer() {
        for (code, expected) in [("zh-Hans-HK", "zh-CN"), ("zh-Hant-MO", "zh-TW"), ("fil-PH", "tl"), ("nb-NO", "no")] {
            assert_eq!(base_language(code.into()).as_deref(), Some(expected));
            assert_eq!(crate::tab_selection::translation_language(Some(code.into())), expected);
        }
    }
}
