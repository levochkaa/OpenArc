//! The apps' daily usage marks (docs/usage-marks.md): each adds to totals, and nothing of the mark itself stays.
//! A version and a week of installation are counted apart, so no row tells which copies have both.

use crate::error::{ApiError, ApiResult};
use chrono::{Datelike, NaiveDate, Utc, Weekday};
use deadpool_postgres::Pool;
use serde_json::Value;

const PLATFORMS: [&str; 6] = ["android", "ios", "ipados", "macos", "windows", "linux"];

/// A mark that passed the checks.
#[derive(Debug, PartialEq)]
pub struct Mark {
    day: NaiveDate,
    platform: &'static str,
    version: String,
    install_week: NaiveDate,
    is_new: bool,
    is_first_of_week: bool,
    is_first_of_month: bool,
}

impl Mark {
    /// Reads a request the schema took. `today` is the server's UTC day: a clock more than a day off would put the
    /// mark into a wrong total, so the app tries again once its clock is right.
    pub fn parse(request: &Value, today: NaiveDate) -> ApiResult<Self> {
        let refused = |what: &str| ApiError::BadRequest(format!("Invalid {what}"));
        let text = |key: &str| request[key].as_str().unwrap_or_default();
        let date = |key: &str| text(key).parse::<NaiveDate>().map_err(|_| refused(key));
        let platform =
            PLATFORMS.into_iter().find(|known| *known == text("platform")).ok_or_else(|| refused("platform"))?;
        let version = text("version");
        let parts: Vec<_> = version.split('.').collect();
        if !(2..=4).contains(&parts.len())
            || parts
                .iter()
                .any(|part| !(1..=4).contains(&part.len()) || !part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return Err(refused("version"));
        }
        let day = date("day")?;
        if (day - today).num_days().abs() > 1 {
            return Err(refused("day"));
        }
        let install_week = date("installWeek")?;
        // The first public week; see FIRST_WEEK in the core's usage_mark.
        if install_week.weekday() != Weekday::Mon
            || install_week > day
            || install_week < NaiveDate::from_ymd_opt(2026, 11, 2).unwrap_or_default()
        {
            return Err(refused("installWeek"));
        }
        let flag = |key: &str| request[key].as_bool().unwrap_or_default();
        Ok(Self {
            day,
            platform,
            version: version.to_owned(),
            install_week,
            is_new: flag("isNew"),
            is_first_of_week: flag("isFirstOfWeek"),
            is_first_of_month: flag("isFirstOfMonth"),
        })
    }

    /// The totals the mark adds one to. Summed over a week's days, `week` is that week's active copies and `cohort`
    /// how many of them each week of installation has; `month` works the same over a month.
    fn measures(&self) -> Vec<(&'static str, String)> {
        let mut measures = vec![("day", String::new()), ("version", self.version.clone())];
        if self.is_first_of_week {
            measures.extend([("week", String::new()), ("cohort", self.install_week.to_string())]);
        }
        if self.is_first_of_month {
            measures.push(("month", String::new()));
        }
        if self.is_new {
            measures.push(("new", String::new()));
        }
        measures
    }
}

#[derive(Clone)]
pub struct UsageService {
    pool: Pool,
}

impl UsageService {
    pub fn new(pool: Pool) -> Self {
        Self { pool }
    }

    pub async fn add(&self, request: &Value) -> ApiResult<()> {
        let mark = Mark::parse(request, Utc::now().date_naive())?;
        // One order for everyone: two marks at once never wait for each other in a circle.
        let mut measures = mark.measures();
        measures.sort();
        let (names, labels): (Vec<_>, Vec<_>) = measures.into_iter().unzip();
        self.pool
            .get()
            .await?
            .execute(
                "INSERT INTO usage_counts (day, platform, measure, label, count)
                SELECT $1, $2, measure, label, 1 FROM unnest($3::text[], $4::text[]) AS added (measure, label)
                ON CONFLICT (day, platform, measure, label) DO UPDATE SET count = usage_counts.count + 1",
                &[&mark.day, &mark.platform, &names, &labels],
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn today() -> NaiveDate {
        "2027-01-06".parse().unwrap()
    }

    fn mark(change: Value) -> ApiResult<Mark> {
        let mut request = json!({"platform": "android", "version": "0.6.20", "day": "2027-01-06",
            "installWeek": "2026-12-28", "isNew": false, "isFirstOfWeek": true, "isFirstOfMonth": false});
        request.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        Mark::parse(&request, today())
    }

    #[test]
    fn a_mark_adds_to_separate_totals() {
        let text = |measures: Vec<(&str, String)>| {
            measures.into_iter().map(|(name, label)| format!("{name}:{label}")).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(text(mark(json!({})).unwrap().measures()), "day: version:0.6.20 week: cohort:2026-12-28");
        let all = mark(json!({"isNew": true, "isFirstOfMonth": true})).unwrap();
        assert_eq!(text(all.measures()), "day: version:0.6.20 week: cohort:2026-12-28 month: new:");
        assert_eq!(text(mark(json!({"isFirstOfWeek": false})).unwrap().measures()), "day: version:0.6.20");
    }

    #[test]
    fn refuses_what_would_spoil_the_totals() {
        for change in [
            json!({"platform": "beos"}),
            json!({"version": "1"}),
            json!({"version": "0.6.20-beta"}),
            json!({"version": "0.99999"}),
            json!({"day": "2027-01-04", "installWeek": "2026-12-28"}),
            json!({"day": "2027-01-08"}),
            json!({"day": "today"}),
            json!({"installWeek": "2026-12-29"}),
            json!({"installWeek": "2027-01-11"}),
            json!({"installWeek": "2026-10-26"}),
        ] {
            assert!(mark(change.clone()).is_err(), "{change}");
        }
        for day in ["2027-01-05", "2027-01-07"] {
            assert!(mark(json!({"day": day})).is_ok());
        }
    }
}
