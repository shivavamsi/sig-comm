//! A time of day as people read it. It is in UTC: the local offset is not to be had without
//! another library.

use std::time::SystemTime;

const DAY_SECONDS: u64 = 86_400;

/// `at` as `2026-12-21 09:14:02`. A time before 1970 shows as the start of it.
#[must_use]
pub fn utc(at: SystemTime) -> String {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (year, month, day) = date(seconds / DAY_SECONDS);
    let (hour, minute, second) = (
        seconds % DAY_SECONDS / 3_600,
        seconds % 3_600 / 60,
        seconds % 60,
    );
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// The year, month and day that lie `days` after 1970-01-01, by the Gregorian calendar. This is
/// Howard Hinnant's `civil_from_days`, for days from 1970 on.
const fn date(days: u64) -> (u64, u64, u64) {
    let from_march_of_year_0 = days.saturating_add(719_468);
    let era = from_march_of_year_0 / 146_097;
    let day_of_era = from_march_of_year_0 % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March, so that the leap day comes last.
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}
