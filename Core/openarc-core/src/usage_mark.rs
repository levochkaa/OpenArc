//! The daily usage mark: how OpenArc counts copies in use without knowing any of them.
//!
//! Once a UTC day, when the person uses the app, it tells the server "a copy was used today", with the platform, the
//! version, the week it was installed, and whether this is its first mark of the week and of the month. The server
//! only adds to totals. The copy itself remembers what it already reported, so nothing in a mark names it, and two
//! marks of one copy cannot be linked. docs/usage-marks.md has the rest.

use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use serde_json::json;

/// How long a copy in use waits before it looks again whether a mark is due.
pub const CHECK_SECONDS: f64 = 60. * 60.;
/// How long it waits after a mark the server did not take.
pub const RETRY_SECONDS: f64 = 10. * 60.;
/// The Monday of OpenArc's first public week. Nothing was installed before it: an earlier date is a wrong clock.
const FIRST_WEEK: Date = jiff::civil::date(2026, 11, 2);

/// A mark to send.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreUsageMark {
    /// The JSON to POST to `/v1/usage`.
    pub body: String,
    /// What to store once the server took it (any 2xx), and give to the next call.
    pub state: String,
}

/// What a copy remembers: the last day it reported, and the Monday of the week it was installed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    reported: Date,
    installed: Date,
}

impl State {
    fn parse(text: &str) -> Option<Self> {
        let (reported, installed) = text.split_once(' ')?;
        Some(Self { reported: reported.parse().ok()?, installed: installed.parse().ok()? })
    }
}

fn day(seconds: f64) -> Option<Date> {
    Some(Timestamp::from_second(seconds as i64).ok()?.to_zoned(TimeZone::UTC).date())
}

fn monday(date: Date) -> Date {
    date.saturating_sub(i64::from(date.weekday().to_monday_zero_offset()).days())
}

/// The mark due at `now`, or none when this UTC day has one already. `state` is what the last mark left stored.
/// `installed_at` is when the system says this copy was installed or first ran; it tells a new copy from one that
/// only updated to the first version with marks. Times are in seconds since 1970.
#[uniffi::export(name = "core_usage_mark")]
pub fn usage_mark(
    state: Option<String>,
    platform: String,
    version: String,
    now: f64,
    installed_at: Option<f64>,
) -> Option<CoreUsageMark> {
    let today = day(now)?;
    let last = state.as_deref().and_then(State::parse);
    // A clock set back waits for the day it had reached; the server took that day, so it was right.
    if last.is_some_and(|last| last.reported >= today) {
        return None;
    }
    let (installed, is_new) = match last {
        Some(last) => (last.installed, false),
        None => {
            let installed = installed_at.and_then(day).unwrap_or(today).min(today);
            (monday(installed).max(FIRST_WEEK), installed >= today.saturating_sub(1.days()))
        }
    };
    let body = json!({
        "platform": platform,
        "version": version,
        "day": today.to_string(),
        "installWeek": installed.to_string(),
        "isNew": is_new,
        "isFirstOfWeek": last.is_none_or(|last| monday(last.reported) != monday(today)),
        "isFirstOfMonth": last.is_none_or(|last| last.reported.first_of_month() != today.first_of_month()),
    });
    Some(CoreUsageMark { body: body.to_string(), state: format!("{today} {installed}") })
}

/// [`CHECK_SECONDS`] for Swift and Kotlin.
#[uniffi::export(name = "core_usage_mark_check_seconds")]
pub fn check_seconds() -> f64 {
    CHECK_SECONDS
}

/// [`RETRY_SECONDS`] for Swift and Kotlin.
#[uniffi::export(name = "core_usage_mark_retry_seconds")]
pub fn retry_seconds() -> f64 {
    RETRY_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn at(text: &str) -> f64 {
        text.parse::<Timestamp>().unwrap().as_second() as f64
    }

    fn mark(state: Option<&str>, now: &str, installed: Option<&str>) -> Option<(Value, String)> {
        usage_mark(state.map(str::to_owned), "linux".into(), "0.6.20".into(), at(now), installed.map(at))
            .map(|mark| (serde_json::from_str(&mark.body).unwrap(), mark.state))
    }

    #[test]
    fn a_new_copy_reports_everything_once_a_day() {
        let (body, state) = mark(None, "2027-01-06T23:59:00Z", Some("2027-01-06T20:00:00Z")).unwrap();
        assert_eq!(
            body,
            json!({"platform": "linux", "version": "0.6.20", "day": "2027-01-06", "installWeek": "2027-01-04",
                   "isNew": true, "isFirstOfWeek": true, "isFirstOfMonth": true})
        );
        assert_eq!(state, "2027-01-06 2027-01-04");
        assert_eq!(mark(Some(&state), "2027-01-06T23:59:59Z", None), None);
        let (body, state) = mark(Some(&state), "2027-01-07T00:00:00Z", None).unwrap();
        assert_eq!(
            (&body["isNew"], &body["isFirstOfWeek"], &body["isFirstOfMonth"]),
            (&json!(false), &json!(false), &json!(false))
        );
        assert_eq!(body["installWeek"], "2027-01-04");
        let (body, _) = mark(Some(&state), "2027-01-11T08:00:00Z", None).unwrap();
        assert_eq!((&body["isFirstOfWeek"], &body["isFirstOfMonth"]), (&json!(true), &json!(false)));
    }

    #[test]
    fn a_week_across_two_months_counts_in_both() {
        let (body, _) = mark(Some("2027-01-31 2026-11-02"), "2027-02-01T08:00:00Z", None).unwrap();
        assert_eq!((&body["isFirstOfWeek"], &body["isFirstOfMonth"]), (&json!(true), &json!(true)));
        let (body, _) = mark(Some("2026-12-31 2026-11-02"), "2027-01-01T08:00:00Z", None).unwrap();
        assert_eq!((&body["isFirstOfWeek"], &body["isFirstOfMonth"]), (&json!(false), &json!(true)));
        // The same month a year later is another month.
        let (body, _) = mark(Some("2027-01-05 2026-11-02"), "2028-01-05T08:00:00Z", None).unwrap();
        assert_eq!((&body["isFirstOfWeek"], &body["isFirstOfMonth"]), (&json!(true), &json!(true)));
    }

    #[test]
    fn a_copy_from_before_marks_is_not_new() {
        let (body, _) = mark(None, "2027-01-06T12:00:00Z", Some("2026-12-26T12:00:00Z")).unwrap();
        assert_eq!((&body["isNew"], &body["installWeek"]), (&json!(false), &json!("2026-12-21")));
        // Installed just before midnight, opened after it.
        let (body, _) = mark(None, "2027-01-06T00:05:00Z", Some("2027-01-05T23:55:00Z")).unwrap();
        assert_eq!(body["isNew"], true);
    }

    #[test]
    fn wrong_dates_stay_within_openarcs_life() {
        let (body, _) = mark(None, "2027-01-06T12:00:00Z", Some("1970-01-01T00:00:00Z")).unwrap();
        assert_eq!((&body["isNew"], &body["installWeek"]), (&json!(false), &json!("2026-11-02")));
        let (body, _) = mark(None, "2027-01-06T12:00:00Z", Some("2030-01-01T00:00:00Z")).unwrap();
        assert_eq!((&body["isNew"], &body["installWeek"]), (&json!(true), &json!("2027-01-04")));
        assert_eq!(mark(Some("2027-01-09 2026-11-02"), "2027-01-06T12:00:00Z", None), None);
        assert!(mark(Some("damaged"), "2027-01-06T12:00:00Z", None).is_some());
    }
}
