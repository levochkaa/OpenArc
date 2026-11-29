//! Saved addresses and cards for filling forms: their names in prompts and Settings, when a typed address is one
//! already kept, which card numbers count, and which frames may read or offer them. Fields go by their
//! `autocomplete` name. The platform keeps them in the keychain and asks before a card fills.

use std::collections::HashMap;

use crate::import::foundation::{characters, url_host, url_scheme};
use crate::import::password_origin;
use crate::sync::text::{has_prefix, same};

fn field<'a>(fields: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    fields.get(key).map(String::as_str)
}

/// What the prompt and Settings show for an address: the person and the place.
#[uniffi::export(name = "core_address_summary")]
pub fn address_summary(fields: HashMap<String, String>) -> String {
    let name = field(&fields, "name").map_or_else(
        || {
            [field(&fields, "given-name"), field(&fields, "family-name")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        },
        str::to_owned,
    );
    let place = field(&fields, "street-address")
        .or_else(|| field(&fields, "address-line1"))
        .or_else(|| field(&fields, "address-level2"))
        .unwrap_or("");
    [name.as_str(), place].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}

/// An address's identity in lists: its summary, phone and email.
#[uniffi::export(name = "core_address_id")]
pub fn address_id(fields: HashMap<String, String>) -> String {
    let tel = field(&fields, "tel").unwrap_or("").to_owned();
    let email = field(&fields, "email").unwrap_or("").to_owned();
    address_summary(fields) + &tel + &email
}

/// The same place and person typed again is not a new address: every field of `fields` is in `other`.
#[uniffi::export(name = "core_address_is_covered")]
pub fn address_is_covered(fields: HashMap<String, String>, other: HashMap<String, String>) -> bool {
    fields.iter().all(|(key, value)| other.get(key).is_some_and(|kept| same(kept, value)))
}

fn passes_luhn(number: &[&str]) -> bool {
    let mut sum = 0;
    for (index, character) in number.iter().rev().enumerate() {
        let &[digit] = character.as_bytes() else { return false };
        if !digit.is_ascii_digit() {
            return false;
        }
        let digit = u32::from(digit - b'0');
        let value = if index % 2 == 0 { digit } else { digit * 2 };
        sum += if value > 9 { value - 9 } else { value };
    }
    sum % 10 == 0
}

/// A card from a form's fields, its number without spaces and dashes; `None` unless the number has 12 to 19
/// digits that pass the check every card number carries.
#[uniffi::export(name = "core_saved_card")]
pub fn saved_card(mut fields: HashMap<String, String>) -> Option<HashMap<String, String>> {
    let number: Vec<&str> = characters(field(&fields, "cc-number").unwrap_or(""))
        .into_iter()
        .filter(|character| *character != "-" && !character.chars().next().is_some_and(char::is_whitespace))
        .collect();
    if !(12..=19).contains(&number.len()) || !passes_luhn(&number) {
        return None;
    }
    let number = number.concat();
    fields.insert("cc-number".to_owned(), number);
    Some(fields)
}

/// What the prompt and Settings show for a card: never the whole number.
#[uniffi::export(name = "core_card_summary")]
pub fn card_summary(fields: HashMap<String, String>) -> String {
    let expiry = field(&fields, "cc-exp").map_or_else(
        || {
            [field(&fields, "cc-exp-month"), field(&fields, "cc-exp-year")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("/")
        },
        str::to_owned,
    );
    let number = characters(field(&fields, "cc-number").unwrap_or(""));
    let last = number[number.len().saturating_sub(4)..].concat();
    [format!("\u{2022}\u{2022}\u{2022}\u{2022} {last}"), expiry]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Addresses stay with the page the tab shows: a frame from elsewhere can't read or offer them. `tab_url` is
/// `None` when the tab is gone.
#[uniffi::export(name = "core_autofill_is_address_frame")]
pub fn is_address_frame(frame_url: String, tab_url: Option<String>) -> bool {
    let Some(origin) = password_origin(&frame_url) else { return false };
    tab_url.is_none_or(|tab_url| password_origin(&tab_url).is_some_and(|tab| same(&tab, &origin)))
}

/// Cards go only through encryption, or to this computer itself.
#[uniffi::export(name = "core_autofill_is_card_frame")]
pub fn is_card_frame(frame_url: String, tab_url: Option<String>) -> bool {
    if !is_address_frame(frame_url.clone(), tab_url) {
        return false;
    }
    let Some(origin) = password_origin(&frame_url) else { return false };
    url_scheme(&origin).as_deref() == Some("https")
        || url_host(&origin).is_some_and(|host| host == "127.0.0.1" || host == "localhost")
}

/// The Peek a prompt's tab ID names, as `peek-<session>`.
#[uniffi::export(name = "core_autofill_peek_session")]
pub fn peek_session(tab_id: String) -> Option<i64> {
    if !has_prefix(&tab_id, "peek-") {
        return None;
    }
    let rest = characters(&tab_id)[5..].concat();
    let digits = rest.strip_prefix(['+', '-']).unwrap_or(&rest);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn fields(value: &Value) -> HashMap<String, String> {
        value
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
            .collect()
    }

    /// The Swift address and card rules' answers for made-up forms, frames and tabs
    /// (`tests/fixtures/autofill-cases.json.gz`). `OPENARC_AUTOFILL_FIXTURE` names a larger fixture.
    #[test]
    fn autofill_matches_the_swift_rules() {
        let path = std::env::var("OPENARC_AUTOFILL_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/autofill-cases.json.gz"), Into::into);
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        for (index, (case, expected)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let (form, other) = (fields(&case["fields"]), fields(&case["other"]));
            let frame = case["frame"].as_str().unwrap().to_owned();
            let tab = case["tab"].as_str().map(str::to_owned);
            let card = saved_card(form.clone())
                .map(|card| json!({"fields": card, "id": card["cc-number"], "summary": card_summary(card.clone())}));
            let got = json!({
                "addressID": address_id(form.clone()), "addressSummary": address_summary(form.clone()),
                "covered": address_is_covered(form, other), "card": card, "origin": password_origin(&frame),
                "addressFrame": is_address_frame(frame.clone(), tab.clone()), "cardFrame": is_card_frame(frame, tab),
                "peek": peek_session(case["tabID"].as_str().unwrap().to_owned()),
            });
            if got != *expected {
                failures.push(format!("case {index} {case}: {got} != {expected}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
    }
}
