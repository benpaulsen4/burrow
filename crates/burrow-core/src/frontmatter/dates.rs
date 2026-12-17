//! The one reading of YAML dates and date-times (PROP-02): what core infers
//! as a Date or a Date & Time, and what the properties editors and display
//! show. A value is a date only if it is exactly `YYYY-MM-DD` and a real day;
//! a date-time only if it is `YYYY-MM-DDTHH:MM` or `YYYY-MM-DDTHH:MM:SS`.
//! No zone, no fractions, no space separator.

/// A calendar day. Ordered by date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Day {
    /// A real calendar day, years 1 to 9999 (what `YYYY` can write).
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        ((1..=9999).contains(&year) && (1..=days_in_month(year, month)).contains(&day))
            .then_some(Day { year, month, day })
    }

    /// PROP-05: `YYYY-MM-DD`.
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Days since 0001-01-01 (proleptic Gregorian), which was a Monday.
    fn ordinal(&self) -> i64 {
        let y = i64::from(self.year) - 1;
        let before_year = y * 365 + y / 4 - y / 100 + y / 400;
        let before_month: i64 = (1..self.month)
            .map(|m| i64::from(days_in_month(self.year, m)))
            .sum();
        before_year + before_month + i64::from(self.day) - 1
    }

    fn from_ordinal(n: i64) -> Day {
        // 400 years are always 146 097 days.
        let (cycles, mut rest) = (n.div_euclid(146_097), n.rem_euclid(146_097));
        let mut year = (cycles * 400 + 1) as i32;
        loop {
            let len = if is_leap(year) { 366 } else { 365 };
            if rest < len {
                break;
            }
            rest -= len;
            year += 1;
        }
        let mut month = 1;
        loop {
            let len = i64::from(days_in_month(year, month));
            if rest < len {
                break;
            }
            rest -= len;
            month += 1;
        }
        Day {
            year,
            month,
            day: rest as u32 + 1,
        }
    }

    /// 0 for Monday to 6 for Sunday.
    pub fn weekday(&self) -> u32 {
        self.ordinal().rem_euclid(7) as u32
    }

    /// `n` days later (earlier if negative), kept within years 1 to 9999.
    pub fn add_days(&self, n: i64) -> Day {
        let last = Day {
            year: 9999,
            month: 12,
            day: 31,
        };
        Day::from_ordinal((self.ordinal() + n).clamp(0, last.ordinal()))
    }

    /// The same day `n` months later (earlier if negative), or the month's
    /// last day if it is shorter: 31 January plus a month is 28 February.
    pub fn add_months(&self, n: i32) -> Day {
        let months = (self.year * 12 + self.month as i32 - 1 + n).clamp(12, 9999 * 12 + 11);
        let (year, month) = (months / 12, (months % 12) as u32 + 1);
        Day {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    pub fn first_of_month(&self) -> Day {
        Day { day: 1, ..*self }
    }

    pub fn same_month(&self, other: &Day) -> bool {
        self.year == other.year && self.month == other.month
    }
}

/// A time of day as a value writes it. `second` is kept as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub hour: u32,
    pub minute: u32,
    pub second: Option<u32>,
}

/// `YYYY-MM-DDTHH:MM[:SS]`, as PROP-02 infers a date-time.
pub fn parse_date_time(s: &str) -> Option<(Day, Time)> {
    let (date, time) = s.split_once('T')?;
    let day = parse_date(date)?;
    let mut t = time.split(':');
    let hour = digits(t.next()?, 2).filter(|h| *h <= 23)?;
    let minute = digits(t.next()?, 2).filter(|m| *m <= 59)?;
    let second = match t.next() {
        None => None,
        Some(s) => Some(digits(s, 2).filter(|s| *s <= 59)?),
    };
    t.next().is_none().then_some((
        day,
        Time {
            hour,
            minute,
            second,
        },
    ))
}

/// Exactly `YYYY-MM-DD`, as PROP-02 infers a date.
pub fn parse_date(s: &str) -> Option<Day> {
    let mut p = s.split('-');
    let year = digits(p.next()?, 4)?;
    let month = digits(p.next()?, 2)?;
    let day = digits(p.next()?, 2)?;
    if p.next().is_some() {
        return None;
    }
    Day::new(year as i32, month, day)
}

/// Exactly `n` ASCII digits.
fn digits(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: i32, month: u32, day: u32) -> Day {
        Day::new(year, month, day).unwrap()
    }

    #[test]
    fn leap_years_follow_the_gregorian_rule() {
        assert!(is_leap(2024));
        assert!(!is_leap(2026));
        assert!(!is_leap(1900));
        assert!(is_leap(2000));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2026, 11), 30);
        assert!(Day::new(2026, 2, 29).is_none());
        assert!(Day::new(2024, 2, 29).is_some());
        assert!(Day::new(2026, 13, 1).is_none());
        assert!(Day::new(0, 1, 1).is_none());
    }

    #[test]
    fn weekdays_are_right() {
        // B2: 1 November 2026 is a Sunday, the 14th a Saturday.
        assert_eq!(d(2026, 11, 1).weekday(), 6);
        assert_eq!(d(2026, 11, 14).weekday(), 5);
        assert_eq!(d(1, 1, 1).weekday(), 0);
        assert_eq!(d(2000, 1, 1).weekday(), 5);
        assert_eq!(d(2024, 2, 29).weekday(), 3);
        assert_eq!(d(9999, 12, 31).weekday(), 4);
    }

    #[test]
    fn days_and_months_add_across_boundaries() {
        assert_eq!(d(2026, 11, 30).add_days(1), d(2026, 12, 1));
        assert_eq!(d(2026, 12, 31).add_days(1), d(2027, 1, 1));
        assert_eq!(d(2024, 3, 1).add_days(-1), d(2024, 2, 29));
        assert_eq!(d(2026, 11, 14).add_days(-7), d(2026, 11, 7));
        assert_eq!(d(2026, 11, 14).add_days(365), d(2027, 11, 14));
        assert_eq!(d(2026, 1, 31).add_months(1), d(2026, 2, 28));
        assert_eq!(d(2024, 1, 31).add_months(1), d(2024, 2, 29));
        assert_eq!(d(2026, 12, 15).add_months(1), d(2027, 1, 15));
        assert_eq!(d(2026, 1, 15).add_months(-1), d(2025, 12, 15));
        assert_eq!(d(2026, 3, 31).add_months(-13), d(2025, 2, 28));
        // The ends of what YYYY can write hold.
        assert_eq!(d(1, 1, 1).add_days(-1), d(1, 1, 1));
        assert_eq!(d(9999, 12, 31).add_days(1), d(9999, 12, 31));
        assert_eq!(d(1, 1, 5).add_months(-1), d(1, 1, 5));
        assert_eq!(d(9999, 12, 5).add_months(1), d(9999, 12, 5));
    }

    #[test]
    fn ordinals_round_trip() {
        for day in [d(1, 1, 1), d(1600, 2, 29), d(2026, 11, 14), d(9999, 12, 31)] {
            assert_eq!(Day::from_ordinal(day.ordinal()), day);
        }
    }

    #[test]
    fn dates_parse_and_write_exactly() {
        assert_eq!(parse_date("2026-11-14"), Some(d(2026, 11, 14)));
        assert_eq!(parse_date("2024-02-29"), Some(d(2024, 2, 29)));
        for bad in [
            "2026-02-29",
            "2026-1-14",
            "2026-11-14T09:30",
            "26-11-14",
            "2026-11-14 ",
            "",
            "soon",
        ] {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
        assert_eq!(d(2026, 1, 5).iso(), "2026-01-05");
        assert_eq!(d(7, 1, 5).iso(), "0007-01-05");
    }

    #[test]
    fn date_times_parse_with_and_without_seconds() {
        let t = |hour, minute, second| Time {
            hour,
            minute,
            second,
        };
        assert_eq!(
            parse_date_time("2026-11-14T09:30"),
            Some((d(2026, 11, 14), t(9, 30, None)))
        );
        assert_eq!(
            parse_date_time("2026-11-14T23:59:05"),
            Some((d(2026, 11, 14), t(23, 59, Some(5))))
        );
        for bad in [
            "2026-11-14",
            "2026-11-14T24:00",
            "2026-11-14T9:30",
            "2026-11-14T09:60",
            "2026-11-14T09:30:60",
            "2026-11-14T09:30:05:01",
            "2026-11-14 09:30",
        ] {
            assert_eq!(parse_date_time(bad), None, "{bad}");
        }
    }

    /// The three old copies (core's `is_date`/`is_date_time`, the picker's
    /// `Day::parse`/`parse_date_time`, the display's `date_parts`) agreed on
    /// every value a typed Date or Date & Time row can hold. Where the
    /// display's looser reading differed, the value was never a typed row.
    #[test]
    fn the_comparison_table() {
        let date = |s| parse_date(s).is_some();
        let date_time = |s| parse_date_time(s).is_some();
        // Leap days and February 30.
        assert!(date("2024-02-29") && date("2000-02-29"));
        assert!(!date("2026-02-29") && !date("1900-02-29") && !date("2026-02-30"));
        assert!(!date("2026-04-31") && !date("2026-13-01") && !date("2026-00-10"));
        assert!(!date("0000-01-01") && date("0001-01-01") && date("9999-12-31"));
        assert!(date_time("2024-02-29T00:00") && !date_time("2026-02-30T00:00"));
        // Single digits.
        assert!(!date("2026-1-14") && !date("2026-11-4") && !date("26-11-14"));
        assert!(!date_time("2026-11-14T9:30") && !date_time("2026-11-14T09:5"));
        // T versus a space, and a lowercase t.
        assert!(date_time("2026-11-14T09:30"));
        assert!(!date_time("2026-11-14 09:30") && !date_time("2026-11-14t09:30"));
        // Seconds and fractions.
        assert!(date_time("2026-11-14T09:30:59") && !date_time("2026-11-14T09:30:60"));
        assert!(!date_time("2026-11-14T09:30:05.123") && !date_time("2026-11-14T09:30:5"));
        assert!(!date_time("2026-11-14T24:00") && date_time("2026-11-14T23:59"));
        // A trailing Z and offsets.
        for bad in [
            "2026-11-14T09:30Z",
            "2026-11-14T09:30:00Z",
            "2026-11-14T09:30+01:00",
            "2026-11-14T09:30:00-05:00",
        ] {
            assert!(!date_time(bad), "{bad}");
        }
        // Surrounding whitespace, a sign, non-ASCII digits.
        for bad in [
            " 2026-11-14",
            "2026-11-14 ",
            "2026-11-14\n",
            "+026-11-14",
            "２０２６-11-14",
        ] {
            assert!(!date(bad), "{bad:?}");
        }
        assert!(!date_time(" 2026-11-14T09:30") && !date_time("2026-11-14T09:30 "));
        // A date is not a date-time and the other way round.
        assert!(!date("2026-11-14T09:30") && !date_time("2026-11-14"));
    }
}
