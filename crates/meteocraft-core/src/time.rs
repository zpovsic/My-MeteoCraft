//! Wall-clock time and Ljubljana local time (Central European Time with EU summer time).

use std::time::{SystemTime, UNIX_EPOCH};

/// Current time as seconds since 1970-01-01 00:00:00 UTC.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// "09:10" in Ljubljana, which keeps Central European Time with the EU's summer time.
pub fn ljubljana_clock(time: i64) -> String {
    let local = time + 3600 * if is_eu_summer_time(time) { 2 } else { 1 };
    let seconds = local.rem_euclid(86_400);
    format!("{:02}:{:02}", seconds / 3600, seconds / 60 % 60)
}

/// Days since 1970-01-01 in Ljubljana local time.
pub fn ljubljana_day(time: i64) -> i64 {
    let local = time + 3600 * if is_eu_summer_time(time) { 2 } else { 1 };
    local.div_euclid(86_400)
}

/// Minutes past midnight (`0..1440`) in Ljubljana local time.
pub fn ljubljana_minutes(time: i64) -> u32 {
    let local = time + 3600 * if is_eu_summer_time(time) { 2 } else { 1 };
    (local.rem_euclid(86_400) / 60) as u32
}

/// Ljubljana's UTC offset in minutes (`+60` in CET, `+120` in CEST).
pub fn ljubljana_offset_minutes(time: i64) -> i32 {
    if is_eu_summer_time(time) { 120 } else { 60 }
}

/// Converts a Ljubljana wall-clock date and time into seconds since 1970 UTC.
pub fn ljubljana_to_unix(
    year: i64,
    month: i64,
    day: i64,
    hours: i64,
    minutes: i64,
    seconds: i64,
) -> i64 {
    let local = days_from_civil(year, month, day) * 86_400 + hours * 3600 + minutes * 60 + seconds;
    // Try CEST (UTC+2) first; fall back to CET (UTC+1).
    let utc_summer = local - 7200;
    if is_eu_summer_time(utc_summer) {
        utc_summer
    } else {
        local - 3600
    }
}

/// Human-readable elapsed time, e.g. "25 min ago", "8 h 38 min ago", "2 days 3 h ago".
pub fn format_age(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds < 60 {
        return "just now".to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    let hours = minutes / 60;
    let rem_minutes = minutes % 60;
    if hours < 24 {
        return if rem_minutes == 0 {
            format!("{hours} h ago")
        } else {
            format!("{hours} h {rem_minutes} min ago")
        };
    }
    let days = hours / 24;
    let rem_hours = hours % 24;
    let unit = if days == 1 { "day" } else { "days" };
    if rem_hours == 0 {
        format!("{days} {unit} ago")
    } else {
        format!("{days} {unit} {rem_hours} h ago")
    }
}

/// Summer time runs from 01:00 UTC on the last Sunday of March to the same on October's.
fn is_eu_summer_time(time: i64) -> bool {
    let (year, _, _) = civil_from_days(time.div_euclid(86_400));
    let last_sunday_at_one = |month| {
        let last = days_from_civil(year, month, 31);
        // 1 January 1970 was a Thursday.
        let sunday = last - (last + 4).rem_euclid(7);
        sunday * 86_400 + 3600
    };
    (last_sunday_at_one(3)..last_sunday_at_one(10)).contains(&time)
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar (Howard Hinnant).
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trips() {
        for days in [-719_468, -1, 0, 1, 10_957, 20_753, 60_000] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn ljubljana_local_round_trips_in_winter_and_summer() {
        // 3 December 2026 06:34:03 CET = 05:34:03 UTC.
        let winter = ljubljana_to_unix(2026, 12, 3, 6, 34, 3);
        assert_eq!(winter, days_from_civil(2026, 12, 3) * 86_400 + 5 * 3600 + 34 * 60 + 3);
        assert_eq!(ljubljana_clock(winter), "06:34");

        // 1 July 2026 14:00:00 CEST = 12:00:00 UTC.
        let summer = ljubljana_to_unix(2026, 7, 1, 14, 0, 0);
        assert_eq!(summer, days_from_civil(2026, 7, 1) * 86_400 + 12 * 3600);
        assert_eq!(ljubljana_clock(summer), "14:00");

        // Summer time starts at 01:00 UTC on 29 March 2026.
        let before = ljubljana_to_unix(2026, 3, 29, 1, 59, 0);
        let at_start = ljubljana_to_unix(2026, 3, 29, 3, 0, 0);
        assert_eq!(at_start - before, 60);
    }

    #[test]
    fn formats_ages() {
        assert_eq!(format_age(30), "just now");
        assert_eq!(format_age(25 * 60), "25 min ago");
        assert_eq!(format_age(2 * 3600), "2 h ago");
        assert_eq!(format_age(8 * 3600 + 38 * 60), "8 h 38 min ago");
        assert_eq!(format_age(24 * 3600), "1 day ago");
        assert_eq!(format_age(27 * 3600), "1 day 3 h ago");
        assert_eq!(format_age(50 * 3600), "2 days 2 h ago");
    }
}
