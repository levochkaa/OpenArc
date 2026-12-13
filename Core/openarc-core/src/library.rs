//! Date groups shared by the Library's Archived Tabs and Downloads.

/// Full weeks since the item, for the four weekly headings. Count local calendar
/// days, not elapsed hours: a day at a daylight saving transition can be shorter or longer.
#[uniffi::export(name = "core_library_weeks_ago")]
pub fn weeks_ago(days_ago: i64) -> Option<u8> {
    match days_ago {
        7..=34 => Some((days_ago / 7) as u8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_week_has_seven_local_dates() {
        for (week, days) in [(1, 7..=13), (2, 14..=20), (3, 21..=27), (4, 28..=34)] {
            for day in days {
                assert_eq!(weeks_ago(day), Some(week), "day {day}");
            }
        }
    }

    #[test]
    fn keep_daily_headings_outside_the_four_weeks() {
        for day in [i64::MIN, -1, 0, 1, 2, 6, 35, 365, i64::MAX] {
            assert_eq!(weeks_ago(day), None, "day {day}");
        }
    }
}
