//! Live calendars: a pinned calendar tab (Google Calendar, Outlook, Notion Calendar) shows the next meeting in its
//! sidebar row, a Join button while a call is on, and reminds before it starts. The meetings come from the private
//! iCalendar address the person pastes for the tab, which the platform fetches; this module reads the feed (time
//! zones, repeating events and their exceptions, declined and cancelled ones), finds each meeting's call link and
//! answers what to show and when to remind. Nothing about the calendar is kept beyond the address.

use std::collections::{HashMap, HashSet};

use jiff::{
    Span, Timestamp,
    civil::{Date, DateTime, Time, Weekday},
    tz::{Offset, TimeZone},
};
use serde_json::{Map, Value};

use crate::{sync::model::CoreTabPlacement, web::components::UrlComponents};

/// How long before its start a meeting with a call link can be joined.
const JOIN_LEAD_SECONDS: i64 = 5 * 60;
/// ⌃⌘J also takes a meeting that starts within this long.
const JOIN_SHORTCUT_LEAD_SECONDS: i64 = 10 * 60;
/// The row shows a meeting that starts within this long.
const ROW_HORIZON_SECONDS: i64 = 12 * 3600;
/// The most occurrences one repeating event is followed through.
const MAXIMUM_STEPS: usize = 20_000;

/// The calendar sites a pinned tab can show meetings for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreCalendarSite {
    Google,
    Outlook,
    NotionCalendar,
}

/// Which calendar site a tab's address is, if any.
#[uniffi::export(name = "core_calendar_site")]
pub fn calendar_site(url_string: String) -> Option<CoreCalendarSite> {
    let components = UrlComponents::parse(&url_string)?;
    let scheme = components.scheme()?.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = components.host()?.to_lowercase();
    let path = components.path().to_lowercase();
    match host.as_str() {
        "calendar.google.com" => Some(CoreCalendarSite::Google),
        "calendar.notion.so" | "calendar.notion.com" => Some(CoreCalendarSite::NotionCalendar),
        "outlook.live.com" | "outlook.office.com" | "outlook.office365.com" | "outlook.cloud.microsoft"
            if path == "/calendar" || path.starts_with("/calendar/") =>
        {
            Some(CoreCalendarSite::Outlook)
        }
        _ => None,
    }
}

/// The address itself can grant read access. Require HTTPS outside the local machine.
#[uniffi::export(name = "core_calendar_feed_url")]
pub fn calendar_feed_url(text: String) -> Option<String> {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let url = if let Some(rest) = lower.strip_prefix("webcals://").or_else(|| lower.strip_prefix("webcal://")) {
        format!("https://{}", &trimmed[trimmed.len() - rest.len()..])
    } else {
        trimmed.to_owned()
    };
    let components = UrlComponents::parse(&url)?;
    let host = components.url_host()?.to_ascii_lowercase();
    match components.scheme()?.to_ascii_lowercase().as_str() {
        "https" if !host.is_empty() => Some(url),
        "http" if matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost") => {
            // Require an unambiguous local authority across URL parsers, including when a port is present.
            let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
            let name = authority
                .rsplit_once(':')
                .filter(|(_, port)| port.parse::<u16>().is_ok())
                .map_or(authority, |(name, _)| name);
            (name.eq_ignore_ascii_case(&host) && !name.contains(['@', '\\'])).then_some(url)
        }
        _ => None,
    }
}

/// The address kept for the tab `key` in the feeds' JSON (`{"<tab>": "<address>"}`).
#[uniffi::export(name = "core_calendar_feed")]
pub fn calendar_feed(feeds: Option<String>, key: String) -> Option<String> {
    let object = feeds_object(feeds.as_deref());
    calendar_feed_url(object.get(&key)?.as_str()?.to_owned())
}

/// The feeds' JSON with the tab's address set, or taken away with `None`; `None` when no feed is left.
#[uniffi::export(name = "core_set_calendar_feed")]
pub fn set_calendar_feed(feeds: Option<String>, key: String, url: Option<String>) -> Option<String> {
    let mut object = feeds_object(feeds.as_deref());
    match url {
        Some(url) => object.insert(key, Value::String(url)),
        None => object.remove(&key),
    };
    (!object.is_empty()).then(|| Value::Object(object).to_string())
}

fn feeds_object(feeds: Option<&str>) -> Map<String, Value> {
    feeds
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// One meeting, as one occurrence of an event.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCalendarEvent {
    /// The event's id and this occurrence's start: what a reminder is kept by.
    pub key: String,
    pub title: String,
    /// Seconds since 1970.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub location: String,
    /// The call to join: Google Meet, Zoom, Teams, Webex and the like.
    pub join_url: Option<String>,
}

/// The meetings of a feed that touch `from`...`to` (seconds since 1970), first first: repeating events followed,
/// moved and cancelled occurrences applied, declined and cancelled events left out. `local_zone` (an IANA name) reads
/// times without a zone; the system's when `None`. `None` when the text is not a calendar.
#[uniffi::export(name = "core_calendar_events")]
pub fn calendar_events(text: String, from: i64, to: i64, local_zone: Option<String>) -> Option<Vec<CoreCalendarEvent>> {
    let calendar = Calendar::parse(&text)?;
    let local = local_zone.and_then(|name| TimeZone::get(&name).ok()).unwrap_or_else(TimeZone::system);
    Some(calendar.events(from, to, &local))
}

/// What a calendar row shows now.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCalendarNext {
    pub event: CoreCalendarEvent,
    /// It has started.
    pub ongoing: bool,
    /// Whole minutes until it starts, rounded up; 0 once it has.
    pub minutes_until: i64,
    /// Its call can be joined: it has a link, and starts within 5 minutes or is on.
    pub joinable: bool,
}

/// A call opens in the selected Space. Only its own pins and Favorites that share its profile can offer calls.
#[uniffi::export(name = "core_calendar_in_selected_space")]
pub fn calendar_in_selected_space(placement: CoreTabPlacement, same_space: bool, uses_window_profile: bool) -> bool {
    match placement {
        CoreTabPlacement::SpacePinned => same_space,
        CoreTabPlacement::App => uses_window_profile,
        CoreTabPlacement::Temporary => false,
    }
}

// Prefer the next start within five minutes, then the latest ongoing meeting, then the next later start.
fn meeting(events: Vec<CoreCalendarEvent>, now: i64, horizon: i64, calls_only: bool) -> Option<CoreCalendarEvent> {
    events
        .into_iter()
        .filter(|event| {
            !event.all_day
                && event.end > now
                && event.start <= now.saturating_add(horizon)
                && (!calls_only || event.join_url.is_some())
        })
        .min_by_key(|event| {
            let priority = if event.start <= now {
                1
            } else if event.start <= now.saturating_add(JOIN_LEAD_SECONDS) {
                0
            } else {
                2
            };
            (priority, event.start.abs_diff(now))
        })
}

/// The row prefers a meeting starting within five minutes, then one in progress, then the next within 12 hours.
#[uniffi::export(name = "core_calendar_next")]
pub fn calendar_next(events: Vec<CoreCalendarEvent>, now: i64) -> Option<CoreCalendarNext> {
    let event = meeting(events, now, ROW_HORIZON_SECONDS, false)?;
    let ongoing = event.start <= now;
    Some(CoreCalendarNext {
        ongoing,
        minutes_until: if ongoing { 0 } else { (event.start - now + 59) / 60 },
        joinable: event.join_url.is_some() && event.start <= now.saturating_add(JOIN_LEAD_SECONDS),
        event,
    })
}

/// ⌃⌘J uses the row's order among calls in progress or starting within ten minutes.
#[uniffi::export(name = "core_calendar_join_target")]
pub fn calendar_join_target(events: Vec<CoreCalendarEvent>, now: i64) -> Option<CoreCalendarEvent> {
    meeting(events, now, JOIN_SHORTCUT_LEAD_SECONDS, true)
}

/// The meetings to remind of at `now`, `lead_seconds` before each starts, leaving out those whose key is in
/// `reminded`.
#[uniffi::export(name = "core_calendar_reminders")]
pub fn calendar_reminders(
    events: Vec<CoreCalendarEvent>,
    now: i64,
    lead_seconds: i64,
    reminded: Vec<String>,
) -> Vec<CoreCalendarEvent> {
    if lead_seconds <= 0 {
        return Vec::new();
    }
    let reminded: HashSet<String> = reminded.into_iter().collect();
    events
        .into_iter()
        .filter(|event| {
            !event.all_day && event.start > now && event.start - lead_seconds <= now && !reminded.contains(&event.key)
        })
        .collect()
}

// MARK: - Reading the feed

/// One content line: its name, parameters and value, unescaped only where the value is text.
#[derive(Clone, Debug)]
struct Property {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Property {
    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug, Default)]
struct Component {
    name: String,
    properties: Vec<Property>,
    children: Vec<Component>,
}

impl Component {
    fn get(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|property| property.name == name)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> + 'a {
        self.properties.iter().filter(move |property| property.name == name)
    }

    fn text(&self, name: &str) -> String {
        self.get(name).map(|property| unescape(&property.value)).unwrap_or_default()
    }
}

/// Lines unfolded: a line that starts with a space or a tab continues the one before.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        if !line.is_empty() {
            lines.push(line.to_owned());
        }
    }
    lines
}

/// `NAME;PARAM=VALUE;PARAM="QUOTED":value`.
fn parse_property(line: &str) -> Option<Property> {
    let mut in_quotes = false;
    let mut colon = None;
    for (index, char) in line.char_indices() {
        match char {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon = Some(index);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = split_unquoted(head, ';').into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    let params = parts
        .filter_map(|part| {
            let (key, value) = part.split_once('=')?;
            Some((key.trim().to_ascii_uppercase(), value.trim().trim_matches('"').to_owned()))
        })
        .collect();
    Some(Property { name, params, value: value.to_owned() })
}

fn split_unquoted(text: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for char in text.chars() {
        if char == '"' {
            in_quotes = !in_quotes;
        }
        if char == separator && !in_quotes {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(char);
        }
    }
    parts.push(current);
    parts
}

fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(char) = chars.next() {
        if char == '\\' {
            match chars.next() {
                Some('n' | 'N') => text.push('\n'),
                Some(other) => text.push(other),
                None => {}
            }
        } else {
            text.push(char);
        }
    }
    text.trim().to_owned()
}

fn parse_components(text: &str) -> Option<Component> {
    let mut stack: Vec<Component> = Vec::new();
    let mut root = None;
    for line in unfold(text.trim_start_matches('\u{feff}')) {
        if stack.len() > 16 {
            return None;
        }
        let Some(property) = parse_property(&line) else { continue };
        match property.name.as_str() {
            "BEGIN" => {
                stack.push(Component { name: property.value.trim().to_ascii_uppercase(), ..Component::default() })
            }
            "END" => {
                let Some(done) = stack.pop() else { continue };
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => root = Some(done),
                }
            }
            _ => {
                if let Some(current) = stack.last_mut() {
                    current.properties.push(property);
                }
            }
        }
    }
    // A feed cut short still gives what it held.
    while let Some(done) = stack.pop() {
        match stack.last_mut() {
            Some(parent) => parent.children.push(done),
            None => root = Some(done),
        }
    }
    root.filter(|root| root.name == "VCALENDAR")
}

// MARK: - Times

/// A time as written: in a zone, at an offset from UTC, floating (the reader's local time) or a whole day.
#[derive(Clone, Debug, PartialEq)]
enum Moment {
    Utc(DateTime),
    Zoned(DateTime, String),
    Floating(DateTime),
    Day(Date),
}

impl Moment {
    fn parse(property: &Property) -> Option<Self> {
        Self::parse_value(property.value.trim(), property.param("TZID"), property.param("VALUE"))
    }

    fn parse_value(value: &str, tzid: Option<&str>, kind: Option<&str>) -> Option<Self> {
        let digits = |text: &str| text.parse::<i32>().ok();
        let date = |text: &str| -> Option<Date> {
            if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Date::new(digits(&text[..4])? as i16, digits(&text[4..6])? as i8, digits(&text[6..8])? as i8).ok()
        };
        if kind.is_some_and(|kind| kind.eq_ignore_ascii_case("DATE")) || value.len() == 8 {
            return date(value).map(Moment::Day);
        }
        let (day, time) = value.split_once(['T', 't'])?;
        let day = date(day)?;
        let (time, utc) = match time.strip_suffix(['Z', 'z']) {
            Some(time) => (time, true),
            None => (time, false),
        };
        if time.len() != 6 || !time.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let seconds = digits(&time[4..6])?;
        if seconds > 60 {
            return None;
        }
        let time = Time::new(digits(&time[..2])? as i8, digits(&time[2..4])? as i8, seconds.min(59) as i8, 0).ok()?;
        let datetime = day.to_datetime(time);
        Some(if utc {
            Moment::Utc(datetime)
        } else if let Some(tzid) = tzid {
            Moment::Zoned(datetime, tzid.to_owned())
        } else {
            Moment::Floating(datetime)
        })
    }

    fn civil(&self) -> DateTime {
        match self {
            Moment::Utc(datetime) | Moment::Zoned(datetime, _) | Moment::Floating(datetime) => *datetime,
            Moment::Day(date) => date.at(0, 0, 0, 0),
        }
    }

    fn with_civil(&self, datetime: DateTime) -> Moment {
        match self {
            Moment::Utc(_) => Moment::Utc(datetime),
            Moment::Zoned(_, zone) => Moment::Zoned(datetime, zone.clone()),
            Moment::Floating(_) => Moment::Floating(datetime),
            Moment::Day(_) => Moment::Day(datetime.date()),
        }
    }
}

/// A `VTIMEZONE`'s observance: from its onsets on, the zone is `offset` from UTC.
#[derive(Clone, Debug)]
struct Observance {
    start: DateTime,
    offset_from: i32,
    offset_to: i32,
    rule: Option<Rule>,
}

/// `+0300`, `-0530`, `+023000` as seconds.
fn parse_offset(text: &str) -> Option<i32> {
    let text = text.trim();
    let (sign, rest) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => (1, text),
    };
    if !matches!(rest.len(), 4 | 6) || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = rest[..2].parse().ok()?;
    let minutes: i32 = rest[2..4].parse().ok()?;
    let seconds: i32 = rest.get(4..6).and_then(|text| text.parse().ok()).unwrap_or(0);
    (hours <= 23 && minutes <= 59 && seconds <= 59).then_some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// The zones a feed names: an IANA name the system knows, else the feed's own `VTIMEZONE`, else the reader's.
struct Zones {
    defined: HashMap<String, Vec<Observance>>,
    known: HashMap<String, Option<TimeZone>>,
}

impl Zones {
    fn new(calendar: &Component) -> Self {
        let mut defined = HashMap::new();
        for zone in calendar.children.iter().filter(|child| child.name == "VTIMEZONE") {
            let Some(id) = zone.get("TZID").map(|property| property.value.trim().to_owned()) else { continue };
            let observances = zone
                .children
                .iter()
                .filter(|child| child.name == "STANDARD" || child.name == "DAYLIGHT")
                .filter_map(|child| {
                    Some(Observance {
                        start: Moment::parse(child.get("DTSTART")?)?.civil(),
                        offset_from: parse_offset(&child.get("TZOFFSETFROM")?.value)?,
                        offset_to: parse_offset(&child.get("TZOFFSETTO")?.value)?,
                        rule: child.get("RRULE").and_then(|property| Rule::parse(&property.value)),
                    })
                })
                .collect::<Vec<_>>();
            if !observances.is_empty() {
                defined.insert(id, observances);
            }
        }
        Self { defined, known: HashMap::new() }
    }

    /// The instant of `datetime` read in `zone`.
    fn timestamp(&mut self, datetime: DateTime, zone: &str, local: &TimeZone) -> i64 {
        let known = self.known.entry(zone.to_owned()).or_insert_with(|| {
            // Some feeds put a path before the IANA name ("/mozilla.org/20050126_1/Europe/Berlin").
            let name = zone.trim().trim_start_matches('/');
            TimeZone::get(name)
                .ok()
                .or_else(|| name.match_indices('/').find_map(|(index, _)| TimeZone::get(&name[index + 1..]).ok()))
        });
        if let Some(tz) = known.as_ref().filter(|_| !self.defined.contains_key(zone) || zone.contains('/')) {
            return tz.to_ambiguous_timestamp(datetime).compatible().map_or(0, |stamp| stamp.as_second());
        }
        if let Some(observances) = self.defined.get(zone) {
            let offset = observance_offset(observances, datetime);
            return Offset::from_seconds(offset)
                .ok()
                .and_then(|offset| offset.to_timestamp(datetime).ok())
                .map_or(0, |stamp| stamp.as_second());
        }
        if let Some(tz) = known.as_ref() {
            return tz.to_ambiguous_timestamp(datetime).compatible().map_or(0, |stamp| stamp.as_second());
        }
        local.to_ambiguous_timestamp(datetime).compatible().map_or(0, |stamp| stamp.as_second())
    }

    fn moment(&mut self, moment: &Moment, local: &TimeZone) -> i64 {
        match moment {
            Moment::Utc(datetime) => {
                TimeZone::UTC.to_ambiguous_timestamp(*datetime).compatible().map_or(0, |s| s.as_second())
            }
            Moment::Zoned(datetime, zone) => self.timestamp(*datetime, zone, local),
            Moment::Floating(datetime) => {
                local.to_ambiguous_timestamp(*datetime).compatible().map_or(0, |s| s.as_second())
            }
            // A whole day starts at the reader's midnight.
            Moment::Day(date) => {
                local.to_ambiguous_timestamp(date.at(0, 0, 0, 0)).compatible().map_or(0, |s| s.as_second())
            }
        }
    }
}

/// The offset in force at local time `datetime`: the observance whose latest onset at or before it is latest.
fn observance_offset(observances: &[Observance], datetime: DateTime) -> i32 {
    let mut best: Option<(DateTime, i32)> = None;
    for observance in observances {
        let onset = match &observance.rule {
            Some(rule) => {
                let mut latest = None;
                for year in [datetime.year() - 1, datetime.year()] {
                    for onset in rule.yearly_onsets(observance.start, year) {
                        if onset <= datetime && onset >= observance.start {
                            latest = Some(latest.map_or(onset, |kept: DateTime| kept.max(onset)));
                        }
                    }
                }
                latest
            }
            None => (observance.start <= datetime).then_some(observance.start),
        };
        if let Some(onset) = onset
            && best.is_none_or(|(kept, _)| onset > kept)
        {
            best = Some((onset, observance.offset_to));
        }
    }
    best.map(|(_, offset)| offset).unwrap_or_else(|| {
        // Before every onset: the earliest observance's offset before it.
        observances.iter().min_by_key(|observance| observance.start).map_or(0, |observance| observance.offset_from)
    })
}

// MARK: - Repeating events

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// An `RRULE`, the parts that calendars write.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    frequency: Frequency,
    interval: i64,
    count: Option<usize>,
    until: Option<Moment>,
    by_day: Vec<(i8, Weekday)>,
    by_month_day: Vec<i8>,
    by_month: Vec<i8>,
    by_set_pos: Vec<i32>,
    week_start: Weekday,
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

impl Rule {
    fn parse(text: &str) -> Option<Self> {
        if !text.is_ascii() {
            return None;
        }
        let mut rule = Rule {
            frequency: Frequency::Daily,
            interval: 1,
            count: None,
            until: None,
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            by_month: Vec::new(),
            by_set_pos: Vec::new(),
            week_start: Weekday::Monday,
        };
        let mut frequency = None;
        for part in text.trim().split(';') {
            let Some((key, value)) = part.split_once('=') else { continue };
            let value = value.trim().to_ascii_uppercase();
            let numbers = || value.split(',').filter_map(|item| item.trim().parse::<i32>().ok());
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    frequency = Some(match value.as_str() {
                        "DAILY" => Frequency::Daily,
                        "WEEKLY" => Frequency::Weekly,
                        "MONTHLY" => Frequency::Monthly,
                        "YEARLY" => Frequency::Yearly,
                        _ => return None,
                    })
                }
                "INTERVAL" => {
                    rule.interval = value.parse().ok()?;
                    if !(1..=7_304_484).contains(&rule.interval) {
                        return None;
                    }
                }
                "COUNT" => rule.count = value.parse().ok(),
                "UNTIL" => rule.until = Moment::parse_value(&value, None, None),
                "BYDAY" => {
                    rule.by_day = value
                        .split(',')
                        .filter_map(|item| {
                            let item = item.trim();
                            let split = item.len().checked_sub(2)?;
                            let ordinal = if split == 0 { 0 } else { item[..split].parse::<i8>().ok()? };
                            Some((ordinal, weekday(&item[split..])?))
                        })
                        .collect()
                }
                "BYMONTHDAY" => {
                    rule.by_month_day =
                        numbers().filter(|day| (1..=31).contains(&day.unsigned_abs())).map(|day| day as i8).collect()
                }
                "BYMONTH" => {
                    rule.by_month =
                        numbers().filter(|month| (1..=12).contains(month)).map(|month| month as i8).collect()
                }
                "BYSETPOS" => rule.by_set_pos = numbers().collect(),
                "WKST" => rule.week_start = weekday(&value).unwrap_or(Weekday::Monday),
                _ => {}
            }
        }
        rule.frequency = frequency?;
        Some(rule)
    }

    /// A `VTIMEZONE` rule's onsets in `year`, at the observance's time of day.
    fn yearly_onsets(&self, start: DateTime, year: i16) -> Vec<DateTime> {
        let months: Vec<i8> = if self.by_month.is_empty() { vec![start.month()] } else { self.by_month.clone() };
        let mut onsets = Vec::new();
        for month in months {
            let Ok(first) = Date::new(year, month, 1) else { continue };
            for date in self.days_in_month(first, start.date()) {
                onsets.push(date.to_datetime(start.time()));
            }
        }
        onsets
    }

    /// The days of the month starting `first` the rule picks (`BYMONTHDAY`, `BYDAY` with or without ordinals), or
    /// the start's day.
    fn days_in_month(&self, first: Date, start: Date) -> Vec<Date> {
        let length = first.days_in_month();
        let mut days: Vec<Date> = Vec::new();
        if !self.by_month_day.is_empty() {
            for &day in &self.by_month_day {
                let day = if day < 0 { length + 1 + day } else { day };
                if (1..=length).contains(&day)
                    && let Ok(date) = first.with().day(day).build()
                {
                    days.push(date);
                }
            }
            if !self.by_day.is_empty() {
                days.retain(|date| self.by_day.iter().any(|(_, weekday)| date.weekday() == *weekday));
            }
        } else if !self.by_day.is_empty() {
            for &(ordinal, weekday) in &self.by_day {
                if ordinal != 0 {
                    if let Ok(date) = first.nth_weekday_of_month(ordinal, weekday) {
                        days.push(date);
                    }
                } else {
                    for day in 1..=length {
                        if let Ok(date) = first.with().day(day).build()
                            && date.weekday() == weekday
                        {
                            days.push(date);
                        }
                    }
                }
            }
        } else if let Ok(date) = first.with().day(start.day()).build()
            && date.day() == start.day()
        {
            days.push(date);
        }
        days.sort();
        days.dedup();
        days
    }

    /// `BYSETPOS` keeps only those places in a period's sorted days.
    fn set_positions(&self, days: Vec<Date>) -> Vec<Date> {
        if self.by_set_pos.is_empty() {
            return days;
        }
        let length = days.len() as i32;
        let mut kept: Vec<Date> = self
            .by_set_pos
            .iter()
            .filter_map(|&position| {
                let index = if position > 0 { position - 1 } else { length + position };
                (0..length).contains(&index).then(|| days[index as usize])
            })
            .collect();
        kept.sort();
        kept.dedup();
        kept
    }

    /// The days of the rule's `step`-th period after the start's.
    fn period_days(&self, start: Date, step: i64) -> Vec<Date> {
        let months_ok = |date: &Date| self.by_month.is_empty() || self.by_month.contains(&date.month());
        match self.frequency {
            Frequency::Daily => {
                let Ok(date) = Span::new().try_days(step * self.interval).and_then(|span| start.checked_add(span))
                else {
                    return Vec::new();
                };
                let weekday_ok =
                    self.by_day.is_empty() || self.by_day.iter().any(|(_, weekday)| date.weekday() == *weekday);
                let day_ok = self.by_month_day.is_empty() || self.by_month_day.contains(&date.day());
                if months_ok(&date) && weekday_ok && day_ok { vec![date] } else { Vec::new() }
            }
            Frequency::Weekly => {
                let back = (start.weekday().to_monday_zero_offset() - self.week_start.to_monday_zero_offset() + 7) % 7;
                let Ok(week) = Span::new()
                    .try_days(step * self.interval * 7 - back as i64)
                    .and_then(|span| start.checked_add(span))
                else {
                    return Vec::new();
                };
                let weekdays: Vec<Weekday> = if self.by_day.is_empty() {
                    vec![start.weekday()]
                } else {
                    self.by_day.iter().map(|(_, weekday)| *weekday).collect()
                };
                let mut days: Vec<Date> = weekdays
                    .into_iter()
                    .filter_map(|weekday| {
                        let ahead = (weekday.to_monday_zero_offset() - self.week_start.to_monday_zero_offset() + 7) % 7;
                        week.checked_add(Span::new().days(ahead as i64)).ok()
                    })
                    .filter(months_ok)
                    .collect();
                days.sort();
                self.set_positions(days)
            }
            Frequency::Monthly => {
                let Ok(first) = Span::new()
                    .try_months(step * self.interval)
                    .and_then(|span| start.first_of_month().checked_add(span))
                else {
                    return Vec::new();
                };
                if !months_ok(&first) {
                    return Vec::new();
                }
                self.set_positions(self.days_in_month(first, start))
            }
            Frequency::Yearly => {
                let year = start.year() as i64 + step * self.interval;
                let Ok(year) = i16::try_from(year) else { return Vec::new() };
                let months: Vec<i8> =
                    if self.by_month.is_empty() { vec![start.month()] } else { self.by_month.clone() };
                let mut days = Vec::new();
                for month in months {
                    if let Ok(first) = Date::new(year, month, 1) {
                        days.extend(self.days_in_month(first, start));
                    }
                }
                days.sort();
                self.set_positions(days)
            }
        }
    }

    /// How many periods to skip to come near `from` without passing it, for a rule with no count.
    fn periods_before(&self, start: Date, from: Date) -> i64 {
        if self.count.is_some() || from <= start {
            return 0;
        }
        let days = start.until(from).ok().map_or(0, |span| span.get_days() as i64);
        let periods = match self.frequency {
            Frequency::Daily => days / self.interval,
            Frequency::Weekly => days / (7 * self.interval),
            Frequency::Monthly => days / (31 * self.interval),
            Frequency::Yearly => days / (366 * self.interval),
        };
        (periods - 1).max(0)
    }
}

// MARK: - Events

/// What one `VEVENT` says.
#[derive(Clone, Debug)]
struct Event {
    uid: String,
    title: String,
    start: Moment,
    /// The length, in seconds of local time for timed events or days for whole days.
    length: i64,
    location: String,
    join_url: Option<String>,
    rule: Option<Rule>,
    extra: Vec<Moment>,
    excluded: Vec<Moment>,
    recurrence_id: Option<Moment>,
    cancelled: bool,
    declined: bool,
}

/// Hosts of calls a meeting can be joined at.
const CALL_HOSTS: &[&str] = &[
    "meet.google.com",
    "zoom.us",
    "zoom.com",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
    "whereby.com",
    "meet.jit.si",
    "gotomeeting.com",
    "gotomeet.me",
    "chime.aws",
    "bluejeans.com",
    "facetime.apple.com",
    "around.co",
    "meet.around.co",
    "app.slack.com",
    "discord.gg",
    "cal.com",
    "telemost.yandex.ru",
];

/// The first call link in `text`.
fn call_link(text: &str) -> Option<String> {
    for (index, _) in text.match_indices("http") {
        let rest = &text[index..];
        let end = rest
            .find(|char: char| char.is_whitespace() || matches!(char, '"' | '<' | '>' | ')' | ']' | '\'' | '\\' | ','))
            .unwrap_or(rest.len());
        let candidate = rest[..end].trim_end_matches(['.', ';']);
        let Some(components) = UrlComponents::parse(candidate) else { continue };
        if !components.scheme().is_some_and(|scheme| scheme.eq_ignore_ascii_case("https")) {
            continue;
        }
        let Some(host) = components.host().map(|host| host.to_lowercase()) else { continue };
        let path = components.path();
        let is_call = CALL_HOSTS.iter().any(|known| host == *known || host.ends_with(&format!(".{known}")));
        // Zoom, Teams and Slack also serve pages that are not calls.
        let is_meeting_page = match host.as_str() {
            host if host == "zoom.us"
                || host.ends_with(".zoom.us")
                || host.ends_with(".zoom.com")
                || host == "zoom.com" =>
            {
                path.starts_with("/j/")
                    || path.starts_with("/my/")
                    || path.starts_with("/w/")
                    || path.starts_with("/s/")
            }
            "teams.microsoft.com" => path.contains("meetup-join") || path.starts_with("/meet/"),
            "app.slack.com" => path.contains("huddle"),
            "meet.google.com" => path.len() > 1,
            _ => true,
        };
        if is_call && is_meeting_page {
            return Some(candidate.to_owned());
        }
    }
    None
}

impl Event {
    fn parse(component: &Component, owners: &[String]) -> Option<Self> {
        let cancelled =
            component.get("STATUS").is_some_and(|status| status.value.trim().eq_ignore_ascii_case("CANCELLED"));
        let recurrence_id = component.get("RECURRENCE-ID").and_then(Moment::parse);
        let start = if cancelled {
            recurrence_id.clone().or_else(|| component.get("DTSTART").and_then(Moment::parse))?
        } else {
            Moment::parse(component.get("DTSTART")?)?
        };
        let length = if let Some(end) = component.get("DTEND").and_then(Moment::parse) {
            match (&start, &end) {
                (Moment::Day(first), Moment::Day(last)) => {
                    first.until(*last).ok().map_or(1, |span| span.get_days() as i64)
                }
                // A timed end is read per occurrence (`event_end`): its zone may differ from the start's.
                _ => 0,
            }
        } else if let Some(duration) = component.get("DURATION") {
            let seconds = parse_duration(&duration.value).unwrap_or(0);
            if matches!(start, Moment::Day(_)) { seconds / 86400 } else { seconds }
        } else if matches!(start, Moment::Day(_)) {
            1
        } else {
            0
        };
        let conference = component
            .get("X-GOOGLE-CONFERENCE")
            .and_then(|property| call_link(&property.value))
            .or_else(|| component.all("CONFERENCE").find_map(|property| call_link(&property.value)));
        let join_url = conference
            .or_else(|| component.get("URL").and_then(|property| call_link(&property.value)))
            .or_else(|| call_link(&component.text("LOCATION")))
            .or_else(|| call_link(&component.text("DESCRIPTION")))
            .or_else(|| {
                component.all("X-MICROSOFT-SKYPETEAMSMEETINGURL").find_map(|property| call_link(&property.value))
            });
        let moments = |name: &str| -> Vec<Moment> {
            component
                .all(name)
                .flat_map(|property| {
                    property
                        .value
                        .split(',')
                        .filter_map(|value| {
                            Moment::parse_value(value.trim(), property.param("TZID"), property.param("VALUE"))
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let declined = component.all("ATTENDEE").any(|attendee| {
            let address =
                attendee.value.trim().trim_start_matches("mailto:").trim_start_matches("MAILTO:").to_lowercase();
            owners.contains(&address)
                && attendee.param("PARTSTAT").is_some_and(|state| state.eq_ignore_ascii_case("DECLINED"))
        });
        Some(Event {
            uid: component.text("UID"),
            title: component.text("SUMMARY"),
            start,
            length,
            location: component.text("LOCATION"),
            join_url,
            rule: component.get("RRULE").and_then(|property| Rule::parse(&property.value)),
            extra: moments("RDATE"),
            excluded: moments("EXDATE"),
            recurrence_id,
            cancelled,
            declined,
        })
    }
}

/// `PT1H30M`, `P1D`, `-PT15M` as seconds.
fn parse_duration(text: &str) -> Option<i64> {
    let text = text.trim();
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let mut total = 0i64;
    let mut number = String::new();
    for char in rest.chars() {
        match char.to_ascii_uppercase() {
            '0'..='9' => number.push(char),
            'T' => {}
            unit => {
                let value: i64 = number.parse().ok()?;
                number.clear();
                let factor = match unit {
                    'W' => 7 * 86400,
                    'D' => 86400,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => return None,
                };
                total = total.checked_add(value.checked_mul(factor)?)?;
            }
        }
    }
    Some(sign * total)
}

struct Calendar {
    root: Component,
}

impl Calendar {
    fn parse(text: &str) -> Option<Self> {
        Some(Self { root: parse_components(text)? })
    }

    fn events(&self, from: i64, to: i64, local: &TimeZone) -> Vec<CoreCalendarEvent> {
        let mut zones = Zones::new(&self.root);
        // The calendar's owner, whose declined invitations are left out: Google names a person's calendar after
        // their address.
        let owners: Vec<String> = self
            .root
            .all("X-WR-CALNAME")
            .map(|property| unescape(&property.value).to_lowercase())
            .filter(|name| name.contains('@'))
            .collect();
        let components: Vec<&Component> = self.root.children.iter().filter(|child| child.name == "VEVENT").collect();
        let events: Vec<(Event, &Component)> =
            components.iter().filter_map(|component| Some((Event::parse(component, &owners)?, *component))).collect();
        // Moved or cancelled occurrences of a repeating event, by the event and the start they replace.
        let mut overrides: HashMap<(String, i64), &Event> = HashMap::new();
        for (event, _) in &events {
            if let Some(original) = &event.recurrence_id {
                overrides.insert((event.uid.clone(), zones.moment(original, local)), event);
            }
        }
        let mut found = Vec::new();
        for (event, component) in &events {
            if event.recurrence_id.is_some() {
                // Shown where it now falls, unless cancelled or declined.
                if !event.cancelled && !event.declined {
                    let start = zones.moment(&event.start, local);
                    let end = event_end(event, component, &event.start, start, &mut zones, local);
                    push_occurrence(&mut found, event, start, end, from, to);
                }
                continue;
            }
            if event.cancelled {
                continue;
            }
            let excluded: HashSet<i64> = event.excluded.iter().map(|moment| zones.moment(moment, local)).collect();
            let mut starts = Vec::new();
            if let Some(rule) = &event.rule {
                expand(rule, event, &mut zones, local, from.saturating_sub(86400 * 2), to, &mut starts);
            } else {
                starts.push(event.start.clone());
            }
            starts.extend(event.extra.iter().cloned());
            for moment in starts {
                let start = zones.moment(&moment, local);
                if excluded.contains(&start) {
                    continue;
                }
                if overrides.contains_key(&(event.uid.clone(), start)) {
                    continue;
                }
                if event.declined {
                    continue;
                }
                let end = event_end(event, component, &moment, start, &mut zones, local);
                push_occurrence(&mut found, event, start, end, from, to);
            }
        }
        found.sort_by(|a: &CoreCalendarEvent, b| (a.start, a.end, &a.title).cmp(&(b.start, b.end, &b.title)));
        found.dedup_by(|a, b| a.key == b.key);
        found
    }
}

/// When an occurrence starting at `moment` (`start` as an instant) ends: its `DTEND` moved by as much as the start
/// moved, read in the end's own zone, else its length.
fn event_end(
    event: &Event,
    component: &Component,
    moment: &Moment,
    start: i64,
    zones: &mut Zones,
    local: &TimeZone,
) -> i64 {
    if let Moment::Day(day) = moment {
        let end = Span::new().try_days(event.length.max(1)).and_then(|span| day.checked_add(span)).unwrap_or(*day);
        return zones.moment(&Moment::Day(end), local);
    }
    if let Some(end) = component.get("DTEND").and_then(Moment::parse)
        && !matches!(end, Moment::Day(_))
    {
        let moved = event.start.civil().until(moment.civil()).ok();
        let shifted = moved.and_then(|span| end.civil().checked_add(span).ok()).unwrap_or(end.civil());
        let end = zones.moment(&end.with_civil(shifted), local);
        if end >= start {
            return end;
        }
    }
    start.checked_add(event.length.max(0)).unwrap_or(start)
}

fn push_occurrence(found: &mut Vec<CoreCalendarEvent>, event: &Event, start: i64, end: i64, from: i64, to: i64) {
    let end = end.max(start);
    // A meeting with no length still shows while it starts.
    if start > to || end < from || (end == start && start < from) {
        return;
    }
    found.push(CoreCalendarEvent {
        key: format!("{}@{start}", event.uid),
        title: event.title.clone(),
        start,
        end,
        all_day: matches!(event.start, Moment::Day(_)),
        location: event.location.clone(),
        join_url: event.join_url.clone(),
    });
}

/// The starts of a repeating event's occurrences up to `to`, from near `from`.
fn expand(
    rule: &Rule,
    event: &Event,
    zones: &mut Zones,
    local: &TimeZone,
    from: i64,
    to: i64,
    starts: &mut Vec<Moment>,
) {
    let start = event.start.civil();
    let until = rule.until.as_ref().map(|until| match until {
        // A whole day's limit includes that day.
        Moment::Day(day) => zones.moment(&Moment::Floating(day.at(23, 59, 59, 0)), local),
        other => zones.moment(other, local),
    });
    let from_date =
        Timestamp::from_second(from).ok().map(|stamp| stamp.to_zoned(local.clone()).date()).unwrap_or(start.date());
    let mut step = rule.periods_before(start.date(), from_date);
    // Stop even if the rule yields no dates (such as February 31).
    let last = Timestamp::from_second(to).ok().map(|stamp| stamp.to_zoned(local.clone()).date()).unwrap_or(Date::MAX);
    let days = start.date().until(last).ok().map_or(0, |span| i64::from(span.get_days())).max(0);
    let period = match rule.frequency {
        Frequency::Daily => 1,
        Frequency::Weekly => 7,
        Frequency::Monthly => 28,
        Frequency::Yearly => 365,
    };
    let last_step = (days + 2) / (period * rule.interval) + 1;
    let mut emitted = 0usize;
    for _ in 0..MAXIMUM_STEPS {
        if step > last_step {
            return;
        }
        let days = rule.period_days(start.date(), step);
        step += 1;
        let mut past_end = false;
        for day in days {
            let moment = event.start.with_civil(day.to_datetime(start.time()));
            if moment.civil() < start {
                continue;
            }
            let instant = zones.moment(&moment, local);
            if until.is_some_and(|until| instant > until) || instant > to {
                past_end = true;
                break;
            }
            emitted += 1;
            if rule.count.is_some_and(|count| emitted > count) {
                return;
            }
            starts.push(moment);
        }
        if past_end {
            return;
        }
        // A rule whose periods have no days left (BYMONTH outside its months) still ends by count or date.
        if rule.count.is_some_and(|count| emitted >= count) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        text.parse::<Timestamp>().unwrap().as_second()
    }

    const FEED: &str = "BEGIN:VCALENDAR\r
PRODID:-//Google Inc//Google Calendar 70.9054//EN\r
VERSION:2.0\r
X-WR-CALNAME:person@example.com\r
X-WR-TIMEZONE:Europe/Berlin\r
BEGIN:VTIMEZONE\r
TZID:Europe/Berlin\r
BEGIN:DAYLIGHT\r
TZOFFSETFROM:+0100\r
TZOFFSETTO:+0200\r
DTSTART:19700329T020000\r
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r
END:DAYLIGHT\r
BEGIN:STANDARD\r
TZOFFSETFROM:+0200\r
TZOFFSETTO:+0100\r
DTSTART:19701025T030000\r
RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r
END:STANDARD\r
END:VTIMEZONE\r
BEGIN:VEVENT\r
DTSTART;TZID=Europe/Berlin:20261201T100000\r
DTEND;TZID=Europe/Berlin:20261201T101500\r
RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r
EXDATE;TZID=Europe/Berlin:20261215T100000\r
UID:standup@google.com\r
SUMMARY:Standup\r
X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij\r
DESCRIPTION:Join with Google Meet: https://meet.google.com/abc-defg-hij\\nOr dial in\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;TZID=Europe/Berlin:20261214T150000\r
DTEND;TZID=Europe/Berlin:20261214T153000\r
RECURRENCE-ID;TZID=Europe/Berlin:20261214T100000\r
UID:standup@google.com\r
SUMMARY:Standup (moved)\r
X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART:20261214T120000Z\r
DTEND:20261214T130000Z\r
UID:review@example.com\r
SUMMARY:Design review\r
LOCATION:https://us02web.zoom.us/j/123456789?pwd=abc\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART:20261214T140000Z\r
DURATION:PT1H\r
UID:declined@example.com\r
SUMMARY:Declined thing\r
ATTENDEE;CN=Person;PARTSTAT=DECLINED:mailto:person@example.com\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART;VALUE=DATE:20261214\r
DTEND;VALUE=DATE:20261215\r
UID:holiday@example.com\r
SUMMARY:Holiday\r
END:VEVENT\r
BEGIN:VEVENT\r
DTSTART:20261214T160000Z\r
DTEND:20261214T170000Z\r
UID:cancelled@example.com\r
STATUS:CANCELLED\r
SUMMARY:Cancelled\r
END:VEVENT\r
END:VCALENDAR\r
";

    #[test]
    fn a_feed_gives_the_days_meetings_with_their_calls() {
        let events =
            calendar_events(FEED.into(), at("2026-12-14T00:00:00Z"), at("2026-12-16T23:00:00Z"), Some("UTC".into()))
                .unwrap();
        let listed: Vec<(String, i64, bool)> =
            events.iter().map(|event| (event.title.clone(), event.start, event.join_url.is_some())).collect();
        assert_eq!(
            listed,
            [
                ("Holiday".to_owned(), at("2026-12-14T00:00:00Z"), false),
                ("Design review".to_owned(), at("2026-12-14T12:00:00Z"), true),
                ("Standup (moved)".to_owned(), at("2026-12-14T14:00:00Z"), true),
                // The 15th is excluded; Berlin is UTC+1 in December.
                ("Standup".to_owned(), at("2026-12-16T09:00:00Z"), true),
            ]
        );
        assert_eq!(events[1].join_url.as_deref(), Some("https://us02web.zoom.us/j/123456789?pwd=abc"));
        assert_eq!(events[3].end - events[3].start, 15 * 60);
        assert!(events[0].all_day);
    }

    #[test]
    fn summer_time_follows_the_feeds_own_zone() {
        // A zone the system does not know by that name, defined by the feed (as Outlook writes them).
        let feed = FEED.replace("Europe/Berlin", "W. Europe Standard Time");
        let events =
            calendar_events(feed, at("2027-06-01T00:00:00Z"), at("2027-06-01T23:00:00Z"), Some("UTC".into())).unwrap();
        assert_eq!(events.iter().map(|event| event.start).collect::<Vec<_>>(), [at("2027-06-01T08:00:00Z")]);
    }

    #[test]
    fn calendar_calls_stay_in_their_space_and_profile() {
        use CoreTabPlacement::*;
        for window_profile in [true, false] {
            assert!(calendar_in_selected_space(SpacePinned, true, window_profile));
            assert!(!calendar_in_selected_space(SpacePinned, false, window_profile));
            for same_space in [true, false] {
                assert_eq!(calendar_in_selected_space(App, same_space, window_profile), window_profile);
                assert!(!calendar_in_selected_space(Temporary, same_space, window_profile));
            }
        }
    }

    #[test]
    fn join_follows_the_row_when_calls_overlap() {
        let now = at("2026-12-14T12:00:00Z");
        let feed = include_str!("../tests/fixtures/calendar-overlap.ics");
        let mut events = calendar_events(feed.into(), now - 3600, now + 3600, Some("UTC".into())).unwrap();
        for _ in 0..2 {
            let row = calendar_next(events.clone(), now).unwrap();
            assert_eq!(row.event.title, "B");
            assert!(row.joinable);
            assert_eq!(row.minutes_until, 4);
            assert_eq!(calendar_join_target(events.clone(), now), Some(row.event));
            assert_eq!(calendar_join_target(events.clone(), now + 240).unwrap().title, "B");
            events.reverse();
        }
        events[1].join_url = None;
        assert_eq!(calendar_join_target(events, now).unwrap().title, "A");
    }

    #[test]
    fn the_row_shows_the_next_meeting_and_joins_near_its_start() {
        let events =
            calendar_events(FEED.into(), at("2026-12-14T00:00:00Z"), at("2026-12-15T00:00:00Z"), Some("UTC".into()))
                .unwrap();
        let next = calendar_next(events.clone(), at("2026-12-14T11:40:00Z")).unwrap();
        assert_eq!(
            (next.event.title.as_str(), next.ongoing, next.minutes_until, next.joinable),
            ("Design review", false, 20, false)
        );
        let soon = calendar_next(events.clone(), at("2026-12-14T11:56:30Z")).unwrap();
        assert_eq!((soon.minutes_until, soon.joinable), (4, true));
        let on = calendar_next(events.clone(), at("2026-12-14T12:30:00Z")).unwrap();
        assert!(on.ongoing && on.joinable);
        // A meeting about to start goes before the one ending.
        let overlap = calendar_next(events.clone(), at("2026-12-14T13:57:00Z")).unwrap();
        assert_eq!(overlap.event.title, "Standup (moved)");
        assert!(calendar_next(events.clone(), at("2026-12-14T23:00:00Z")).is_none());

        assert_eq!(calendar_join_target(events.clone(), at("2026-12-14T11:52:00Z")).unwrap().title, "Design review");
        assert!(calendar_join_target(events.clone(), at("2026-12-14T11:30:00Z")).is_none());

        let due = calendar_reminders(events.clone(), at("2026-12-14T11:59:10Z"), 60, Vec::new());
        assert_eq!(due.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["Design review"]);
        assert!(
            calendar_reminders(events.clone(), at("2026-12-14T11:59:10Z"), 60, vec![due[0].key.clone()]).is_empty()
        );
        assert!(calendar_reminders(events, at("2026-12-14T11:57:00Z"), 60, Vec::new()).is_empty());
    }

    #[test]
    fn repeating_rules_follow_counts_months_and_positions() {
        let rule = |text: &str| Rule::parse(text).unwrap();
        let start = Date::new(2026, 1, 31).unwrap();
        // Monthly on the 31st skips months without one.
        let monthly = rule("FREQ=MONTHLY");
        assert!(monthly.period_days(start, 1).is_empty());
        assert_eq!(monthly.period_days(start, 2), [Date::new(2026, 3, 31).unwrap()]);
        // The last weekday of the month.
        let last_weekday = rule("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1");
        assert_eq!(last_weekday.period_days(start, 1), [Date::new(2026, 2, 27).unwrap()]);
        // Every second Tuesday and Thursday.
        let biweekly = rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;WKST=SU");
        assert_eq!(
            biweekly.period_days(Date::new(2026, 12, 1).unwrap(), 1),
            [Date::new(2026, 12, 15).unwrap(), Date::new(2026, 12, 17).unwrap()]
        );
        let feed = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nSUMMARY:Retro\nDTSTART:20261201T150000Z\nDTEND:20261201T160000Z\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nEND:VCALENDAR\n";
        let events =
            calendar_events(feed.into(), at("2026-12-01T00:00:00Z"), at("2026-12-31T00:00:00Z"), Some("UTC".into()))
                .unwrap();
        assert_eq!(events.len(), 3);
        let until = feed.replace("COUNT=3", "UNTIL=20261202T150000Z");
        assert_eq!(
            calendar_events(until, at("2026-12-01T00:00:00Z"), at("2026-12-31T00:00:00Z"), Some("UTC".into()))
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn call_links_come_from_known_call_sites_only() {
        assert_eq!(call_link("Room 4, https://zoom.us/j/99?pwd=x."), Some("https://zoom.us/j/99?pwd=x".into()));
        assert_eq!(
            call_link("<a href=\"https://teams.microsoft.com/l/meetup-join/19%3ameeting\">Join</a>"),
            Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting".into())
        );
        assert_eq!(call_link("https://zoom.us/pricing and https://example.com/x"), None);
        assert_eq!(call_link("http://meet.google.com/abc"), None, "web addresses without TLS are not taken");
    }

    #[test]
    fn calendar_sites_and_feed_addresses() {
        assert_eq!(calendar_site("https://calendar.google.com/calendar/u/0/r".into()), Some(CoreCalendarSite::Google));
        assert_eq!(
            calendar_site("https://outlook.office.com/calendar/view/week".into()),
            Some(CoreCalendarSite::Outlook)
        );
        assert_eq!(calendar_site("https://outlook.live.com/mail/0/".into()), None);
        assert_eq!(calendar_site("https://calendar.notion.so/".into()), Some(CoreCalendarSite::NotionCalendar));
        assert_eq!(
            calendar_feed_url(" webcal://p01-calendars.icloud.com/published/2/X ".into()).as_deref(),
            Some("https://p01-calendars.icloud.com/published/2/X")
        );
        assert_eq!(calendar_feed_url("not a feed".into()), None);
        let feeds = set_calendar_feed(None, "tab-1".into(), Some("https://example.com/basic.ics".into()));
        assert_eq!(calendar_feed(feeds.clone(), "tab-1".into()).as_deref(), Some("https://example.com/basic.ics"));
        assert_eq!(set_calendar_feed(feeds, "tab-1".into(), None), None);
        assert_eq!(parse_duration("-PT15M"), Some(-900));
        assert_eq!(parse_duration("P1DT2H"), Some(93600));
    }

    #[test]
    fn private_feed_addresses_require_secure_transport_off_device() {
        for address in [
            "http://calendar.invalid/private.ics?key=fixture",
            "http://localhost.calendar.invalid/private.ics",
            "http://localhost@calendar.invalid/private.ics",
            "http://calendar.invalid\\@localhost/private.ics",
        ] {
            assert_eq!(calendar_feed_url(address.into()), None);
        }
        for address in [
            "http://127.0.0.1:47731/a.ics",
            "http://[::1]:47731/b.ics",
            "http://localhost/c.ics",
            "https://intranet/calendar",
        ] {
            assert_eq!(calendar_feed_url(address.into()).as_deref(), Some(address));
        }
    }

    #[test]
    fn previously_saved_addresses_are_checked_before_polling() {
        let feeds = r#"{"old":"http://calendar.invalid/private.ics","web":"webcal://example.org/public.ics"}"#;
        assert_eq!(calendar_feed(Some(feeds.into()), "old".into()), None);
        assert_eq!(calendar_feed(Some(feeds.into()), "web".into()).as_deref(), Some("https://example.org/public.ics"));
    }

    fn december(properties: &str) -> Vec<CoreCalendarEvent> {
        let feed = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:test\n{properties}\nEND:VEVENT\nEND:VCALENDAR");
        calendar_events(feed, at("2026-12-01T00:00:00Z"), at("2026-12-31T23:59:59Z"), Some("UTC".into())).unwrap()
    }

    #[test]
    fn join_opens_only_the_validated_call() {
        let events = december(
            "DTSTART:20261212T120000Z\nX-GOOGLE-CONFERENCE:https://example.org/?next=https://meet.google.com/abc-defg-hij",
        );
        assert_eq!(events[0].join_url.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        let standard = december("DTSTART:20261212T120000Z\nCONFERENCE;VALUE=URI:https://meet.google.com/abc-defg-hij");
        assert_eq!(standard[0].join_url, events[0].join_url);
    }

    #[test]
    fn malformed_dates_are_ignored() {
        for date in ["20261201T250000Z", "20261201T126100Z", "202é201", "20261201T1é0000Z"] {
            assert!(december(&format!("DTSTART:{date}")).is_empty());
        }
        assert!(parse_offset("+1é0").is_none());
        assert!(Rule::parse("FREQ=WEEKLY;BYDAY=éM").is_none());
    }

    #[test]
    fn large_intervals_and_durations_are_bounded() {
        for freq in ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] {
            let events = december(&format!("DTSTART:20261212T120000Z\nRRULE:FREQ={freq};INTERVAL=9223372036854775807"));
            assert_eq!(events.len(), 1);
        }
        assert!(parse_duration("P9223372036854775807D").is_none());
        assert!(december("DTSTART:20261212T120000Z\nDURATION:PT9223372036854775807S")[0].end > 0);
    }

    #[test]
    fn whole_day_duration_counts_days() {
        let events = december("DTSTART;VALUE=DATE:20261212\nDURATION:P2D");
        assert_eq!(events[0].end, at("2026-12-14T00:00:00Z"));
    }

    #[test]
    fn cancellation_needs_only_the_original_start() {
        let events = december(
            "DTSTART:20261212T120000Z\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\nBEGIN:VEVENT\nUID:test\nRECURRENCE-ID:20261213T120000Z\nSTATUS:CANCELLED",
        );
        assert_eq!(events.len(), 1);
    }
}
