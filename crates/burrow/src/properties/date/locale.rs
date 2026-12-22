//! The date editors' words and clock (PROP-02): dates and times as the
//! locale and GNOME's Time Format write them, and the locale's first day of
//! the week.

use super::dates;
use super::display;
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::dates::{Day, parse_date_time};
use relm4::gtk::{gio, glib, prelude::*};

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
pub(in crate::properties) fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    format_day(year, month, day, &gettext("%-e %b %Y"))
}

fn format_day(year: i32, month: u32, day: u32, format: &str) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    date.format(format).ok().map(String::from)
}

/// `day` through a `g_date_time_format` format.
pub(super) fn day_text(day: Day, format: &str) -> String {
    format_day(day.year, day.month, day.day, format).unwrap_or_else(|| day.iso())
}

/// Whether this locale writes times on a 12-hour clock.
fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
        .and_then(|t| t.format("%X"))
        .is_ok_and(|t| display::twelve_hour_clock(&t))
}

/// GNOME's interface settings, where Settings → Date & Time → Time Format
/// lives, or `None` where the schema isn't installed (looked up first:
/// `gio::Settings::new` on a missing schema aborts).
pub(super) fn gnome_interface() -> Option<gio::Settings> {
    thread_local! {
        static SETTINGS: Option<gio::Settings> = {
            const SCHEMA: &str = "org.gnome.desktop.interface";
            gio::SettingsSchemaSource::default()
                .and_then(|s| s.lookup(SCHEMA, true))
                .filter(|s| s.has_key(CLOCK_FORMAT))
                .map(|_| gio::Settings::new(SCHEMA))
        };
    }
    // `try_with`: not during thread-local teardown at exit.
    SETTINGS.try_with(Clone::clone).ok().flatten()
}

pub(super) const CLOCK_FORMAT: &str = "clock-format";

/// Whether times show on a 12-hour clock: GNOME's Time Format, else the
/// locale's (PROP-02).
fn twelve_hour() -> bool {
    let setting = gnome_interface().map(|s| s.string(CLOCK_FORMAT));
    display::clock_is_twelve_hour(setting.as_deref(), locale_twelve_hour())
}

/// PROP-02's short time, on the user's clock: "16:45" or "4:45 PM".
fn short_time(hour: u32, minute: u32) -> Option<String> {
    let t = glib::DateTime::from_utc(2026, 1, 1, hour as i32, minute as i32, 0.0).ok()?;
    let twelve = twelve_hour();
    let text = t.format(display::short_time_format(twelve)).ok()?;
    let text = text.trim();
    // A locale without am and pm words of its own, on a 12-hour clock.
    if twelve && t.format("%p").is_ok_and(|p| p.trim().is_empty()) {
        let (am, pm) = am_pm();
        let word = if hour < 12 { am } else { pm };
        return Some(format!("{text} {word}"));
    }
    Some(text.to_string())
}

/// PROP-02: the locale's medium date and short time.
pub(in crate::properties) fn medium_date_time(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<String> {
    let time = short_time(hour, minute)?;
    let day = medium_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov 2026, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// PROP-01's summary row (G1): the short date, "14 Nov", with the year
/// only when it isn't this one ("14 Nov 2024", §20).
pub(in crate::properties) fn short_date(year: i32, month: u32, day: u32) -> Option<String> {
    let this_year = glib::DateTime::now_local().map_or(year, |d| d.year());
    let iso = format!("{year:04}-{month:02}-{day:02}");
    if display::short_date_has_year(&iso, this_year) {
        return medium_date(year, month, day);
    }
    // Translators: a short date as GLib's g_date_time_format writes it,
    // "14 Nov", in the narrow window's properties summary.
    format_day(year, month, day, &gettext("%-e %b"))
}

/// PROP-01's summary row: the short date and the short time.
pub(in crate::properties) fn short_date_time(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<String> {
    let time = short_time(hour, minute)?;
    let day = short_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// What the time entry shows for `value`: its time on the locale's clock,
/// or nothing.
pub(super) fn time_text(value: &str) -> String {
    parse_date_time(value)
        .and_then(|(_, t)| short_time(t.hour, t.minute))
        .unwrap_or_default()
}

/// The locale's words for morning and afternoon, which the time entry reads
/// and a 12-hour time shows. A locale without its own has these.
pub(super) fn am_pm() -> (String, String) {
    let word = |hour, fallback: fn() -> String| {
        glib::DateTime::from_utc(2026, 1, 1, hour, 0, 0.0)
            .and_then(|t| t.format("%p"))
            .map(|p| p.trim().to_string())
            .ok()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(fallback)
    };
    // Translators: a 12-hour clock's morning and afternoon, for a language
    // whose locale has no words of its own: "4:45 AM", "4:45 PM".
    (word(1, || gettext("AM")), word(13, || gettext("PM")))
}

/// The locale's first day of the week, 0 Monday to 6 Sunday: as the locale
/// says, or Monday, as ISO 8601 has it, when it can't say (§20).
pub(super) fn first_weekday() -> u32 {
    locale_week_start().unwrap_or(0)
}

/// The C and POSIX locales have no week of their own.
fn is_c_locale(name: &str) -> bool {
    name == "C" || name == "POSIX" || name.starts_with("C.")
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn locale_week_start() -> Option<u32> {
    use std::ffi::CStr;
    // glibc's <langinfo.h>, which the libc crate doesn't export:
    // _NL_ITEM (LC_TIME, 102) and _NL_ITEM (LC_TIME, 104).
    const NL_TIME_WEEK_1STDAY: libc::nl_item = 0x20066;
    const NL_TIME_FIRST_WEEKDAY: libc::nl_item = 0x20068;
    // SAFETY: both only read the current locale, on the main thread, where
    // GTK set it, and each result is read at once. setlocale with a null
    // locale names the current one. nl_langinfo returns a pointer into the
    // locale's data: for _NL_TIME_WEEK_1STDAY the pointer's value is the
    // number itself, as GtkCalendar reads it; for _NL_TIME_FIRST_WEEKDAY it
    // points at a byte.
    let (c_locale, origin, first) = unsafe {
        let name = libc::setlocale(libc::LC_TIME, std::ptr::null());
        let c_locale = name.is_null() || is_c_locale(&CStr::from_ptr(name).to_string_lossy());
        let origin = libc::nl_langinfo(NL_TIME_WEEK_1STDAY) as usize as u32;
        let first = libc::nl_langinfo(NL_TIME_FIRST_WEEKDAY);
        (
            c_locale,
            origin,
            if first.is_null() { 0 } else { *first as u8 },
        )
    };
    if c_locale {
        return None;
    }
    dates::week_start(first, origin)
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn locale_week_start() -> Option<u32> {
    None
}

/// What a screen reader hears for a day: the whole date.
pub(super) fn full_date(day: Day) -> String {
    // Translators: a day in the date picker as a screen reader reads it, as
    // GLib's g_date_time_format writes it: "Saturday 14 November 2026".
    day_text(day, &gettext("%A %-e %B %Y"))
}

/// The picker's header: "November 2026".
pub(super) fn month_title(day: Day) -> String {
    // Translators: the date picker's month and year, as GLib's
    // g_date_time_format writes them: "November 2026".
    day_text(day, &gettext("%B %Y"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever locale the process has (the test never sets one), the week
    /// starts on a real weekday.
    #[test]
    fn the_week_starts_on_a_weekday() {
        assert!(first_weekday() < 7);
        if let Some(day) = locale_week_start() {
            assert!(day < 7);
        }
    }
}
