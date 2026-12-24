//! Which days a month shows.

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use std::ops::Range;

/// Every month takes six weeks, so that its height never changes.
pub const DAYS: usize = 42;
/// The days around today that can be in it, with some to spare for when the month turns.
pub const REACH: Range<i64> = -40..45;

/// The day in the top left corner of the month that `today` is in.
pub fn first_day(today: Date, week_starts: Weekday) -> Date {
    let first = today.first_of_month();
    let before = week_starts.until(first.weekday());
    first.saturating_sub(i32::from(before).days())
}

pub fn days(first: Date) -> impl Iterator<Item = Date> {
    (0..DAYS as i32).map(move |day| first.saturating_add(day.days()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_have_all_their_days() {
        let corner = |today: &str, week_starts| {
            let today: Date = today.parse().unwrap();
            let first = first_day(today, week_starts);
            assert_eq!(first.weekday(), week_starts);
            let shown: Vec<_> = days(first).collect();
            assert!(shown.contains(&today.first_of_month()));
            assert!(shown.contains(&today.last_of_month()));
            first.to_string()
        };
        assert_eq!(corner("2026-12-24", Weekday::Sunday), "2026-11-29");
        assert_eq!(corner("2026-12-24", Weekday::Monday), "2026-11-30");
        // Four weeks, where February 1 is a Monday, and six.
        assert_eq!(corner("2027-02-28", Weekday::Monday), "2027-02-01");
        assert_eq!(corner("2027-02-01", Weekday::Sunday), "2027-01-31");
        assert_eq!(corner("2027-05-31", Weekday::Monday), "2027-04-26");
        assert_eq!(corner("2027-08-31", Weekday::Monday), "2027-07-26");
    }
}
