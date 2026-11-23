//! The date picker's rules (PROP-02, PROP-05): calendar days, the month
//! grid, how values are read and written, and the time entry's forms. Pure
//! logic, no GTK, so every rule is unit-tested without a display or a locale.

/// A calendar day. Ordered by date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// What a Date & Time value gets when a day is picked and it had no time
/// (§20): the start of a working day.
pub const DEFAULT_TIME: (u32, u32) = (9, 0);

/// The grid always has six weeks, so the popover never changes size.
pub const GRID_DAYS: usize = 42;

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

    /// Exactly `YYYY-MM-DD`, as PROP-02 infers a date.
    pub fn parse(s: &str) -> Option<Day> {
        let mut p = s.split('-');
        let year = digits(p.next()?, 4)?;
        let month = digits(p.next()?, 2)?;
        let day = digits(p.next()?, 2)?;
        if p.next().is_some() {
            return None;
        }
        Day::new(year as i32, month, day)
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

/// The six weeks shown for `month`: the week holding its first day starts
/// the grid, on `first_weekday` (0 Monday to 6 Sunday). Days of the months
/// either side fill the first and last weeks.
pub fn month_grid(month: Day, first_weekday: u32) -> Vec<Day> {
    let first = month.first_of_month();
    let lead = (first.weekday() + 7 - first_weekday % 7) % 7;
    let start = first.add_days(-i64::from(lead));
    (0..GRID_DAYS as i64).map(|i| start.add_days(i)).collect()
}

/// The locale's first day of the week, 0 Monday to 6 Sunday, from glibc's
/// `_NL_TIME_FIRST_WEEKDAY` (1 is the day `_NL_TIME_WEEK_1STDAY` names) and
/// `_NL_TIME_WEEK_1STDAY` (19971130, a Sunday, or 19971201, a Monday), as
/// GtkCalendar reads them. `None` when they make no sense.
pub fn week_start(first_weekday: u8, week_1stday: u32) -> Option<u32> {
    let origin = match week_1stday {
        19971130 => 6,
        19971201 => 0,
        _ => return None,
    };
    (1..=7)
        .contains(&first_weekday)
        .then(|| (origin + u32::from(first_weekday) - 1) % 7)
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
    let day = Day::parse(date)?;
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

/// The day a value names: a date, or a date-time's date.
pub fn value_day(value: &str) -> Option<Day> {
    Day::parse(value).or_else(|| parse_date_time(value).map(|(d, _)| d))
}

/// What a row holds once `day` is picked (PROP-05). A Date writes
/// `YYYY-MM-DD`. A Date & Time keeps the time it had exactly, seconds and
/// all, or gets [`DEFAULT_TIME`].
pub fn picked(old: &str, day: Day, with_time: bool) -> String {
    if !with_time {
        return day.iso();
    }
    match old
        .split_once('T')
        .filter(|_| parse_date_time(old).is_some())
    {
        Some((_, time)) => format!("{}T{time}", day.iso()),
        None => {
            let (h, m) = DEFAULT_TIME;
            format!("{}T{h:02}:{m:02}", day.iso())
        }
    }
}

/// PROP-05: a date-time with a time the user set, `YYYY-MM-DDTHH:MM`.
pub fn timed(day: Day, hour: u32, minute: u32) -> String {
    format!("{}T{hour:02}:{minute:02}", day.iso())
}

/// What the time entry accepts (PROP-02), on either clock: `HH:MM` or
/// `H:MM` on a 24-hour clock, and `h:mm` or `h` followed by am or pm (or
/// just a or p), in either case, with or without a space and dots. `am`
/// and `pm` are the locale's own words as well.
pub fn parse_time(text: &str, am: &str, pm: &str) -> Option<(u32, u32)> {
    let text = text.trim().to_lowercase();
    let suffix = |words: &[&str]| -> Option<String> {
        words
            .iter()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .find_map(|w| {
                text.strip_suffix(w.as_str())
                    .map(|t| t.trim_end().to_string())
            })
    };
    let (clock, afternoon) = match suffix(&[pm, "pm", "p.m.", "p.m", "p"]) {
        Some(t) => (t, Some(true)),
        None => match suffix(&[am, "am", "a.m.", "a.m", "a"]) {
            Some(t) => (t, Some(false)),
            None => (text.clone(), None),
        },
    };
    // An hour alone is on the hour, with am or pm only.
    let (h, m) = match clock.split_once(':') {
        Some(parts) => parts,
        None if afternoon.is_some() => (clock.as_str(), "00"),
        None => return None,
    };
    if !(1..=2).contains(&h.len()) {
        return None;
    }
    let hour = digits(h, h.len())?;
    let minute = digits(m, 2).filter(|m| *m <= 59)?;
    let hour = match afternoon {
        None => hour.le(&23).then_some(hour)?,
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour % 12 + if pm { 12 } else { 0 }
        }
    };
    Some((hour, minute))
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
    fn the_grid_matches_b2() {
        let grid = month_grid(d(2026, 11, 14), 0);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0], d(2026, 10, 26));
        assert_eq!(grid[6], d(2026, 11, 1));
        assert_eq!(grid[35], d(2026, 11, 30));
        assert_eq!(grid[41], d(2026, 12, 6));
    }

    #[test]
    fn the_grid_starts_on_the_first_weekday() {
        // Sunday first: November 2026 starts the grid on its own first day.
        let grid = month_grid(d(2026, 11, 1), 6);
        assert_eq!(grid[0], d(2026, 11, 1));
        assert_eq!(grid[41], d(2026, 12, 12));
        // Saturday first.
        assert_eq!(month_grid(d(2026, 11, 1), 5)[0], d(2026, 10, 31));
    }

    #[test]
    fn months_starting_on_each_weekday() {
        // 2026: Jun starts Mon, Sep Tue, Apr Wed, Jan Thu, May Fri, Aug Sat, Feb Sun.
        for (month, weekday) in [(6, 0), (9, 1), (4, 2), (1, 3), (5, 4), (8, 5), (2, 6)] {
            let first = d(2026, month, 1);
            assert_eq!(first.weekday(), weekday, "{month}");
            for fw in 0..7 {
                let grid = month_grid(first, fw);
                let at = grid.iter().position(|g| *g == first).unwrap();
                assert!(at < 7, "{month} {fw}");
                assert_eq!(grid[0].weekday(), fw, "{month} {fw}");
                // Every day of the month is in the grid, in order.
                let last = d(2026, month, days_in_month(2026, month));
                let end = grid.iter().position(|g| *g == last).unwrap();
                assert_eq!(end - at + 1, days_in_month(2026, month) as usize);
            }
        }
    }

    #[test]
    fn february_fills_its_grid_in_common_and_leap_years() {
        // February 2027 starts on a Monday and has 28 days: four whole weeks,
        // then two of March.
        let grid = month_grid(d(2027, 2, 1), 0);
        assert_eq!(grid[0], d(2027, 2, 1));
        assert_eq!(grid[28], d(2027, 3, 1));
        let grid = month_grid(d(2024, 2, 10), 0);
        assert_eq!(grid[0], d(2024, 1, 29));
        assert!(grid.contains(&d(2024, 2, 29)));
        assert_eq!(grid[32], d(2024, 3, 1));
    }

    #[test]
    fn the_first_weekday_comes_from_glibc() {
        // en_US and C: first weekday 1 from Sunday.
        assert_eq!(week_start(1, 19971130), Some(6));
        // en_GB, de_DE: 2 from Sunday, Monday.
        assert_eq!(week_start(2, 19971130), Some(0));
        // ar_EG: 7 from Sunday, Saturday.
        assert_eq!(week_start(7, 19971130), Some(5));
        // A Monday origin.
        assert_eq!(week_start(1, 19971201), Some(0));
        assert_eq!(week_start(7, 19971201), Some(6));
        assert_eq!(week_start(0, 19971130), None);
        assert_eq!(week_start(1, 0), None);
    }

    #[test]
    fn dates_parse_and_write_exactly() {
        assert_eq!(Day::parse("2026-11-14"), Some(d(2026, 11, 14)));
        assert_eq!(Day::parse("2024-02-29"), Some(d(2024, 2, 29)));
        for bad in [
            "2026-02-29",
            "2026-1-14",
            "2026-11-14T09:30",
            "26-11-14",
            "2026-11-14 ",
            "",
            "soon",
        ] {
            assert_eq!(Day::parse(bad), None, "{bad}");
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
        assert_eq!(value_day("2026-11-14T09:30"), Some(d(2026, 11, 14)));
        assert_eq!(value_day("2026-11-14"), Some(d(2026, 11, 14)));
        assert_eq!(value_day(""), None);
    }

    #[test]
    fn picking_a_day_writes_the_value() {
        let day = d(2026, 12, 3);
        assert_eq!(picked("2026-11-14", day, false), "2026-12-03");
        assert_eq!(picked("", day, false), "2026-12-03");
        // A date-time keeps its time, seconds and all.
        assert_eq!(picked("2026-11-14T18:05", day, true), "2026-12-03T18:05");
        assert_eq!(
            picked("2026-11-14T18:05:42", day, true),
            "2026-12-03T18:05:42"
        );
        // Or gets the default time.
        assert_eq!(picked("", day, true), "2026-12-03T09:00");
        assert_eq!(picked("2026-11-14", day, true), "2026-12-03T09:00");
    }

    #[test]
    fn a_set_time_is_written_without_seconds() {
        assert_eq!(timed(d(2026, 11, 14), 7, 5), "2026-11-14T07:05");
    }

    #[test]
    fn the_time_entry_reads_a_24_hour_clock() {
        for (text, want) in [
            ("09:30", (9, 30)),
            ("9:30", (9, 30)),
            (" 23:59 ", (23, 59)),
            ("0:00", (0, 0)),
            ("00:05", (0, 5)),
        ] {
            assert_eq!(parse_time(text, "", ""), Some(want), "{text}");
        }
        for bad in [
            "24:00", "9:60", "930", "9:3", "123:00", "", "nine", ":30", "9:30:00",
        ] {
            assert_eq!(parse_time(bad, "", ""), None, "{bad}");
        }
    }

    #[test]
    fn the_time_entry_reads_a_12_hour_clock() {
        for (text, want) in [
            ("9:30 AM", (9, 30)),
            ("9:30 PM", (21, 30)),
            ("9:30pm", (21, 30)),
            ("12:00 am", (0, 0)),
            ("12:15 PM", (12, 15)),
            ("11:59 p.m.", (23, 59)),
            ("1:05 a.m.", (1, 5)),
            // The 24-hour forms still work.
            ("21:30", (21, 30)),
        ] {
            assert_eq!(parse_time(text, "AM", "PM"), Some(want), "{text}");
        }
        for bad in ["13:00 pm", "0:30 am", "9:30 xm", "pm"] {
            assert_eq!(parse_time(bad, "AM", "PM"), None, "{bad}");
        }
    }

    #[test]
    fn the_time_entry_reads_short_12_hour_forms() {
        // Ben's checklist (2026-11-23): either mode reads all of these.
        for (text, want) in [
            ("4:45 pm", (16, 45)),
            ("4:45pm", (16, 45)),
            ("4:45 p", (16, 45)),
            ("4:45p", (16, 45)),
            ("4:45 P", (16, 45)),
            ("4 pm", (16, 0)),
            ("4pm", (16, 0)),
            ("4 a", (4, 0)),
            ("12:30 am", (0, 30)),
            ("12:30 a", (0, 30)),
            ("12 am", (0, 0)),
            ("12 pm", (12, 0)),
            ("12:01 p", (12, 1)),
            ("11:59 pm", (23, 59)),
            ("16:45", (16, 45)),
        ] {
            assert_eq!(parse_time(text, "AM", "PM"), Some(want), "{text}");
            assert_eq!(
                parse_time(text, "", ""),
                Some(want),
                "{text} (no locale words)"
            );
        }
        // An hour alone needs am or pm; 0 and 13 aren't 12-hour hours.
        for bad in ["4", "16", "0 am", "13 pm", "4:45 q", "p", "4 :45 pm"] {
            assert_eq!(parse_time(bad, "AM", "PM"), None, "{bad}");
        }
        // The locale's own words.
        assert_eq!(parse_time("9:30 nachm.", "vorm.", "nachm."), Some((21, 30)));
    }

    #[test]
    fn a_malformed_old_time_gets_the_default_and_months_clamp() {
        assert_eq!(
            picked("2026-11-14T99:99", d(2026, 11, 20), true),
            "2026-11-20T09:00"
        );
        assert_eq!(picked("soon", d(2026, 11, 20), true), "2026-11-20T09:00");
        // Jan 31, a month on twice: the 28th, not back to the 31st.
        assert_eq!(d(2026, 1, 31).add_months(1).add_months(1), d(2026, 3, 28));
    }
}
