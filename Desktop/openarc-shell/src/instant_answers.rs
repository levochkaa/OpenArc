//! The command bar's instant answers (`BrowserInstantAnswerService` in the Mac app): sums and conversions worked
//! out by the core at once, and rates, weather, flights and encyclopedia entries from free services without
//! accounts, asked only with the typed text. The core reads what the services answer; the locale writes the
//! numbers.

use std::sync::Arc;

use gpui::RenderImage;
use openarc_core::instant_answers::{self as core, CoreInstantAnswerQuery};

/// What kind of answer, which picks its tile's color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Calculation,
    Conversion,
    Currency,
    Weather,
    Flight,
    Encyclopedia,
}

/// An answer above the command bar's list.
#[derive(Clone, Debug, PartialEq)]
pub struct InstantAnswer {
    pub kind: Kind,
    /// The answer itself, as "84" or "12° Partly Cloudy".
    pub title: String,
    /// What it answers, as "12 × (3 + 4)" or "Moscow · H 14° L 6°".
    pub subtitle: String,
    /// Where a fetched answer comes from.
    pub source: Option<String>,
    pub symbol: &'static str,
    /// A picture of the subject, as an encyclopedia entry's.
    pub picture: Option<String>,
    /// The page a click opens; none searches the typed text.
    pub open: Option<String>,
    /// What a click copies in place of opening a page.
    pub copy: Option<String>,
}

fn number(value: f64, maximum_fraction_digits: usize) -> String {
    let (grouping, decimal) = openarc_native::page_tools::number_separators();
    core::format_number(value, maximum_fraction_digits, &grouping, &decimal)
}

/// The answer worked out without the network, if the text asks for one.
pub fn local_answer(query: &str) -> Option<InstantAnswer> {
    match core::query(query)? {
        CoreInstantAnswerQuery::Calculation { expression, value } => {
            let result = number(value, 10);
            Some(InstantAnswer {
                kind: Kind::Calculation,
                title: result.clone(),
                subtitle: core::display_expression(&expression),
                source: None,
                symbol: "equal",
                picture: None,
                open: None,
                copy: Some(result),
            })
        }
        CoreInstantAnswerQuery::Conversion { amount, value, from_unit, to_unit } => Some(InstantAnswer {
            kind: Kind::Conversion,
            title: format!("{} {to_unit}", number(value, 6)),
            subtitle: format!("{} {from_unit}", number(amount, 6)),
            source: None,
            symbol: "arrow.left.arrow.right",
            picture: None,
            open: None,
            copy: Some(number(value, 6)),
        }),
        _ => None,
    }
}

/// The kind of answer [`fetch`] would ask a service for, or none.
pub fn network_kind(query: &str) -> Option<Kind> {
    match core::query(query)? {
        CoreInstantAnswerQuery::Currency { .. } => Some(Kind::Currency),
        CoreInstantAnswerQuery::Weather { .. } => Some(Kind::Weather),
        CoreInstantAnswerQuery::Flight { .. } => Some(Kind::Flight),
        CoreInstantAnswerQuery::Lookup { .. } => Some(Kind::Encyclopedia),
        _ => None,
    }
}

/// What the command bar does for typed text: shows an answer it works out, asks a service, or shows none.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    None,
    Local(InstantAnswer),
    Fetch(Kind),
}

/// The plan for `query`. With Settings ▸ Search ▸ Instant Answers off (`answers`) there is no answer at all and no
/// request; without the engine's suggestions (`network`, as AppKit's `remoteSuggestionsEnabledProvider`) only the
/// answers worked out here.
pub fn plan(query: &str, answers: bool, network: bool) -> Plan {
    if !answers {
        return Plan::None;
    }
    if let Some(local) = local_answer(query) {
        return Plan::Local(local);
    }
    match network_kind(query) {
        Some(kind) if network => Plan::Fetch(kind),
        _ => Plan::None,
    }
}

/// Asks the service the text calls for. It blocks: run it off the main thread.
pub fn fetch(query: &str) -> Option<InstantAnswer> {
    if let Some(local) = local_answer(query) {
        return Some(local);
    }
    let get = |url: String| openarc_native::fetch(&url);
    match core::query(query)? {
        CoreInstantAnswerQuery::Currency { amount, from_code, to_code } => {
            let rate = core::currency_rate(&get(core::currency_url(&from_code))?, &to_code)?;
            let value = amount * rate;
            let digits = |code: &str| if code == "BTC" { 8 } else { 2 };
            let format = openarc_native::page_tools::format_currency;
            Some(InstantAnswer {
                kind: Kind::Currency,
                title: format(value, &to_code, digits(&to_code)),
                subtitle: format!(
                    "{} · {}",
                    format(amount, &from_code, digits(&from_code)),
                    openarc_native::page_tools::currency_name(&from_code)
                ),
                source: Some("ExchangeRate-API".to_owned()),
                symbol: "dollarsign.arrow.circlepath",
                picture: None,
                open: None,
                copy: Some(number(value, 2)),
            })
        }
        CoreInstantAnswerQuery::Weather { place } => {
            // Without a place, the city of the system's time zone, which needs no permission to know.
            let name = place.or_else(|| {
                openarc_native::page_tools::time_zone()
                    .and_then(|zone| zone.rsplit('/').next().map(|city| city.replace('_', " ")))
            })?;
            if name.is_empty() {
                return None;
            }
            let language = openarc_native::page_tools::language();
            let (latitude, longitude, city) = core::geocoded_place(&get(core::geocoding_url(&name, &language))?)?;
            let fahrenheit = openarc_native::page_tools::uses_fahrenheit();
            let forecast = core::forecast(&get(core::forecast_url(latitude, longitude, fahrenheit))?)?;
            let mut subtitle = city.unwrap_or(name);
            if let (Some(high), Some(low)) = (forecast.high, forecast.low) {
                let range = crate::ui::settings::tf(
                    "browser.instant_answer.high_low",
                    &[&format!("{}°", high.round() as i64), &format!("{}°", low.round() as i64)],
                );
                subtitle += &format!(" · {range}");
            }
            Some(InstantAnswer {
                kind: Kind::Weather,
                title: format!(
                    "{}° {}",
                    forecast.temperature.round() as i64,
                    crate::ui::settings::t(&format!(
                        "browser.weather.{}",
                        forecast.condition.title.to_ascii_lowercase().replace(' ', "_")
                    ))
                ),
                subtitle,
                source: Some("Open-Meteo".to_owned()),
                symbol: forecast.condition.symbol,
                picture: None,
                open: None,
                copy: None,
            })
        }
        CoreInstantAnswerQuery::Flight { code } => {
            let route = core::flight_route(&get(core::flight_url(&code))?, &code)?;
            Some(InstantAnswer {
                kind: Kind::Flight,
                title: route.title,
                subtitle: route.subtitle,
                source: Some("adsbdb".to_owned()),
                symbol: "airplane",
                picture: None,
                open: Some(route.page),
                copy: None,
            })
        }
        CoreInstantAnswerQuery::Lookup { text } => {
            let title = core::encyclopedia_title(&get(core::encyclopedia_search_url(&text))?, &text)?;
            let entry = core::encyclopedia_entry(&get(core::encyclopedia_summary_url(&text, &title))?, &text, &title)?;
            Some(InstantAnswer {
                kind: Kind::Encyclopedia,
                title: entry.title,
                subtitle: entry.subtitle,
                source: Some("Wikipedia".to_owned()),
                symbol: "book.closed",
                picture: entry.picture,
                open: Some(entry.page),
                copy: None,
            })
        }
        CoreInstantAnswerQuery::Calculation { .. } | CoreInstantAnswerQuery::Conversion { .. } => None,
    }
}

/// An answer's picture: its middle square (a portrait's top, where faces are), 132 pixels at most. It blocks.
pub fn fetch_picture(url: &str) -> Option<Arc<RenderImage>> {
    let data = openarc_native::fetch(url)?;
    let image = image::load_from_memory(&data).ok()?;
    let (width, height) = (image.width(), image.height());
    let side = width.min(height);
    let top = if height > width { 0 } else { (height - side) / 2 };
    let square = image.crop_imm((width - side) / 2, top, side, side);
    let mut pixels = square.resize(132.min(side), 132.min(side), image::imageops::FilterType::Triangle).into_rgba8();
    // GPUI takes BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_out_sums_and_conversions() {
        let sum = local_answer("12*(3+4)").expect("a sum");
        assert_eq!((sum.title.as_str(), sum.subtitle.as_str()), ("84", "12 × (3 + 4)"));
        assert_eq!(sum.copy.as_deref(), Some("84"));
        let conversion = local_answer("10 km in miles").expect("a conversion");
        assert_eq!(conversion.kind, Kind::Conversion);
        assert!(conversion.title.ends_with(" mi"));
        assert_eq!(network_kind("weather in Paris"), Some(Kind::Weather));
        assert_eq!(network_kind("12*3"), None);
    }

    #[test]
    fn instant_answers_off_shows_none_and_asks_nothing() {
        assert_eq!(plan("12*3", false, true), Plan::None);
        assert_eq!(plan("weather in Paris", false, true), Plan::None);
        assert!(matches!(plan("12*3", true, true), Plan::Local(_)));
        assert_eq!(plan("weather in Paris", true, true), Plan::Fetch(Kind::Weather));
        // Without the engine's suggestions, only the answers worked out here, as in AppKit.
        assert!(matches!(plan("10 km in miles", true, false), Plan::Local(_)));
        assert_eq!(plan("weather in Paris", true, false), Plan::None);
    }
}
