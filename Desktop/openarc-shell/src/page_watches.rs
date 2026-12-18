//! Notify Me (`BrowserPageWatches.swift` in the Mac app): pages checked now and then, and what the person waits for
//! on each, kept where the Mac app keeps them (`browser.pageWatches` in the app's defaults, as its encoder writes
//! them), so both interfaces share the watches. The window checks the due ones while it runs: it fetches the page
//! without cookies, keeps its readable text (the core's), and when the text changed asks the model Max uses whether
//! what the person waits for happened (`intelligence::page_watch_verdict`, the Mac app's own prompt); without it any
//! change is told, as the Mac app does.

use std::time::{SystemTime, UNIX_EPOCH};

use jiff::{
    Timestamp,
    tz::{AmbiguousOffset, TimeZone},
};
use serde_json::{Map, Value, json};

const KEY: &str = "browser.pageWatches";
/// Seconds from 1970 to 2001, where Foundation's dates count from.
const REFERENCE_DATE: f64 = 978_307_200.;
/// A Safari user agent, as the Mac app's checker sends.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                          Version/26.0 Safari/605.1.15";
/// What a notification says when the page's text changed and no model judges the change.
pub fn changed() -> String {
    crate::ui::settings::t("browser.page_watch.changed")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Hourly,
    EverySixHours,
    Daily,
}

impl Frequency {
    pub const ALL: [Frequency; 3] = [Frequency::Hourly, Frequency::EverySixHours, Frequency::Daily];

    pub fn title(self) -> &'static str {
        match self {
            Frequency::Hourly => "Hourly",
            Frequency::EverySixHours => "Every 6 Hours",
            Frequency::Daily => "Daily",
        }
    }

    fn raw(self) -> &'static str {
        match self {
            Frequency::Hourly => "hourly",
            Frequency::EverySixHours => "everySixHours",
            Frequency::Daily => "daily",
        }
    }

    fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|frequency| frequency.raw() == raw)
    }
}

/// A watched page. Dates are seconds since 2001, as Foundation keeps them.
#[derive(Clone, Debug, PartialEq)]
pub struct PageWatch {
    pub id: String,
    pub url: String,
    pub title: String,
    pub condition: String,
    pub frequency: Frequency,
    /// The minute of the day a daily check runs at, from midnight.
    pub daily_minute: i64,
    pub created_at: f64,
    pub last_checked: Option<f64>,
    /// The page's text at the last check, to tell what changed.
    pub last_text: Option<String>,
    pub last_notified: Option<f64>,
}

/// Now, in seconds since 2001.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |elapsed| elapsed.as_secs_f64()) - REFERENCE_DATE
}

/// The minute of the day now, in the local time zone.
pub fn minute_of_day_now() -> i64 {
    let local = now() + REFERENCE_DATE + openarc_native::utc_offset_seconds() as f64;
    (local.rem_euclid(86_400.) / 60.) as i64
}

/// Calendar.nextDate's nextTime policy: the first occurrence on a repeated hour, or the first valid
/// instant after a skipped wall time. Tomorrow can be 23 or 25 hours away.
fn next_daily_minute(zone: &TimeZone, from: f64, minute: i64) -> Option<f64> {
    if !(0..1440).contains(&minute) {
        return None;
    }
    let start = Timestamp::from_second((from + REFERENCE_DATE).floor() as i64).ok()?;
    let today = start.to_zoned(zone.clone()).date();
    let at = |day: jiff::civil::Date| {
        let local = day.at((minute / 60) as i8, (minute % 60) as i8, 0, 0);
        let candidate = zone.to_ambiguous_timestamp(local);
        if matches!(candidate.offset(), AmbiguousOffset::Gap { .. }) {
            return Some(zone.following(candidate.earlier().ok()?).next()?.timestamp());
        }
        candidate.earlier().ok()
    };
    let mut next = at(today)?;
    if next <= start {
        next = at(today.tomorrow().ok()?)?;
    }
    Some(next.as_second() as f64 - REFERENCE_DATE)
}

impl PageWatch {
    /// The next hourly or six-hour check, or the next daily check at the chosen local time.
    fn next_check(&self, zone: &TimeZone) -> f64 {
        let from = self.last_checked.unwrap_or(self.created_at);
        match self.frequency {
            Frequency::Hourly => from + 3600.,
            Frequency::EverySixHours => from + 6. * 3600.,
            Frequency::Daily => next_daily_minute(zone, from, self.daily_minute).unwrap_or(from + 86_400.),
        }
    }

    /// "Checks daily at about 4:10 PM", for the sheet.
    pub fn schedule_description(&self) -> String {
        match self.frequency {
            Frequency::Hourly => "Checks about once an hour".to_owned(),
            Frequency::EverySixHours => "Checks about every 6 hours".to_owned(),
            Frequency::Daily => {
                format!("Checks daily at about {}", openarc_native::page_tools::short_time(self.daily_minute as i32))
            }
        }
    }

    fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("id".into(), json!(self.id));
        object.insert("urlString".into(), json!(self.url));
        object.insert("title".into(), json!(self.title));
        object.insert("condition".into(), json!(self.condition));
        object.insert("frequency".into(), json!(self.frequency.raw()));
        object.insert("dailyMinute".into(), json!(self.daily_minute));
        object.insert("createdAt".into(), json!(self.created_at));
        if let Some(checked) = self.last_checked {
            object.insert("lastChecked".into(), json!(checked));
        }
        if let Some(text) = &self.last_text {
            object.insert("lastText".into(), json!(text));
        }
        if let Some(notified) = self.last_notified {
            object.insert("lastNotified".into(), json!(notified));
        }
        Value::Object(object)
    }

    fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key)?.as_str().map(str::to_owned);
        Some(Self {
            id: text("id")?,
            url: text("urlString")?,
            title: text("title")?,
            condition: text("condition")?,
            frequency: Frequency::from_raw(value.get("frequency")?.as_str()?)?,
            daily_minute: value.get("dailyMinute")?.as_i64()?,
            created_at: value.get("createdAt")?.as_f64()?,
            last_checked: value.get("lastChecked").and_then(Value::as_f64),
            last_text: text("lastText"),
            last_notified: value.get("lastNotified").and_then(Value::as_f64),
        })
    }
}

/// A page's address without its fragment: one watch a page.
pub fn page_key(url: &str) -> &str {
    url.split_once('#').map_or(url, |(page, _)| page)
}

/// The watches, read from the app's defaults each time, so a change the Mac app made is seen.
pub fn load() -> Vec<PageWatch> {
    let Some(data) = openarc_native::defaults_data(KEY) else { return Vec::new() };
    serde_json::from_slice::<Vec<Value>>(&data)
        .map(|values| values.iter().filter_map(PageWatch::from_json).collect())
        .unwrap_or_default()
}

fn store(watches: &[PageWatch]) {
    let values: Vec<Value> = watches.iter().map(PageWatch::to_json).collect();
    if let Ok(data) = serde_json::to_vec(&values) {
        openarc_native::set_defaults_data(KEY, Some(&data));
    }
}

/// The page's watch, if it has one.
pub fn watch_for(url: &str) -> Option<PageWatch> {
    load().into_iter().find(|watch| page_key(&watch.url) == page_key(url))
}

/// Adds the watch, or replaces the one with its id.
pub fn save(watch: PageWatch) {
    let mut watches = load();
    match watches.iter_mut().find(|known| known.id == watch.id) {
        Some(known) => *known = watch,
        None => watches.push(watch),
    }
    store(&watches);
}

pub fn remove(id: &str) {
    let mut watches = load();
    watches.retain(|watch| watch.id != id);
    store(&watches);
}

/// The watches due now.
pub fn due() -> Vec<PageWatch> {
    let zone = TimeZone::system();
    let now = now();
    load().into_iter().filter(|watch| watch.next_check(&zone) <= now).collect()
}

/// Fetches the page and keeps its readable text. It blocks: run it off the main thread. What to tell the person,
/// when the text changed since the last check in the way they wait for; the first check only keeps the text.
pub fn check(watch: &PageWatch) -> Option<String> {
    let body = openarc_native::fetch_page(&watch.url, USER_AGENT, "text/html,*/*", "", 4_000_000);
    let mut updated = load().into_iter().find(|known| known.id == watch.id).unwrap_or_else(|| watch.clone());
    updated.last_checked = Some(now());
    let Some(body) = body else {
        save(updated);
        return None;
    };
    let html = String::from_utf8_lossy(&body).into_owned();
    let text = openarc_core::max_text::trimmed(openarc_core::max_text::readable_text(html), 6000);
    let previous = updated.last_text.replace(text.clone());
    save(updated.clone());
    let previous = previous.filter(|previous| *previous != text)?;
    let message = crate::intelligence::page_watch_verdict(&watch.condition, &previous, &text)?;
    let mut notified = load().into_iter().find(|known| known.id == watch.id).unwrap_or(updated);
    notified.last_notified = Some(now());
    save(notified);
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(frequency: Frequency, daily_minute: i64, created_at: f64) -> PageWatch {
        PageWatch {
            id: "a".into(),
            url: "https://example.com/item#reviews".into(),
            title: "Item".into(),
            condition: "price below $60".into(),
            frequency,
            daily_minute,
            created_at,
            last_checked: None,
            last_text: None,
            last_notified: None,
        }
    }

    #[test]
    fn schedules_checks() {
        // 2001-01-01 10:00 UTC.
        let start = 10. * 3600.;
        assert_eq!(watch(Frequency::Hourly, 0, start).next_check(&TimeZone::UTC), start + 3600.);
        assert_eq!(watch(Frequency::EverySixHours, 0, start).next_check(&TimeZone::UTC), start + 6. * 3600.);
        // 16:10 the same day, then 09:00 the next.
        assert_eq!(watch(Frequency::Daily, 16 * 60 + 10, start).next_check(&TimeZone::UTC), 16. * 3600. + 600.);
        assert_eq!(watch(Frequency::Daily, 9 * 60, start).next_check(&TimeZone::UTC), 86_400. + 9. * 3600.);
        // At UTC+4, 10:00 UTC is 14:00 there: 16:10 there is 12:10 UTC.
        assert_eq!(
            watch(Frequency::Daily, 16 * 60 + 10, start).next_check(&TimeZone::fixed(jiff::tz::offset(4))),
            12. * 3600. + 600.
        );
    }

    #[test]
    fn daily_checks_use_local_wall_time() {
        let east = TimeZone::fixed(jiff::tz::offset(4));
        assert_eq!(watch(Frequency::Daily, 9 * 60, 0.).next_check(&east), 5. * 3600.);
        let zone = TimeZone::get("America/New_York").unwrap();
        let instant = |utc: &str| utc.parse::<Timestamp>().unwrap().as_second() as f64 - REFERENCE_DATE;
        let check = |minute, from| watch(Frequency::Daily, minute, instant(from)).next_check(&zone);
        // 09:00 on adjacent days either side of a clock change.
        assert_eq!(check(540, "2025-03-08T14:00:00Z"), instant("2025-03-09T13:00:00Z"));
        assert_eq!(check(540, "2025-11-01T13:00:00Z"), instant("2025-11-02T14:00:00Z"));
        // A missing 02:30 runs at 03:00. A repeated 01:30 fires only once.
        assert_eq!(check(150, "2025-03-09T06:00:00Z"), instant("2025-03-09T07:00:00Z"));
        assert_eq!(check(90, "2025-11-02T05:00:00Z"), instant("2025-11-02T05:30:00Z"));
        assert_eq!(check(90, "2025-11-02T05:30:00Z"), instant("2025-11-03T06:30:00Z"));
    }

    #[test]
    fn reads_what_it_writes() {
        let mut watched = watch(Frequency::Daily, 970, 123.5);
        watched.last_text = Some("text".into());
        assert_eq!(PageWatch::from_json(&watched.to_json()), Some(watched));
        assert_eq!(page_key("https://example.com/item#reviews"), "https://example.com/item");
    }
}
