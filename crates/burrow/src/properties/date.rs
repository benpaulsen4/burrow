//! The Date and Date & Time editors (PROP-02, board B2): the value at rest
//! is a button that opens the date picker under it, a month of days with
//! Clear and Today, and for a date-time a time entry too.
//!
//! The picker is a grid of buttons, not a `GtkCalendar`: B2's header puts the
//! month and year between one pair of arrows where GtkCalendar has a pair for
//! each, and GtkCalendar's days can't be focused or named one by one, which
//! PROP-02's keyboard and screen reader rules need (§20).

use super::dates;
use super::display::{self, RowModel};
use super::editors::Commit;
use super::types_menu::type_name;
use super::{Host, PropEdit};
use crate::app::context_menu::{MENU_ARROW_INSET, menu_anchor};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use burrow_core::frontmatter::dates::{Day, parse_date_time};
use burrow_core::frontmatter::edit::NewValue;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
pub(super) fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    format_day(year, month, day, &gettext("%-e %b %Y"))
}

fn format_day(year: i32, month: u32, day: u32, format: &str) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    date.format(format).ok().map(String::from)
}

/// `day` through a `g_date_time_format` format.
fn day_text(day: Day, format: &str) -> String {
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
fn gnome_interface() -> Option<gio::Settings> {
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

const CLOCK_FORMAT: &str = "clock-format";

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
pub(super) fn medium_date_time(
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
pub(super) fn short_date(year: i32, month: u32, day: u32) -> Option<String> {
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
pub(super) fn short_date_time(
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
fn time_text(value: &str) -> String {
    parse_date_time(value)
        .and_then(|(_, t)| short_time(t.hour, t.minute))
        .unwrap_or_default()
}

/// The locale's words for morning and afternoon, which the time entry reads
/// and a 12-hour time shows. A locale without its own has these.
fn am_pm() -> (String, String) {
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

/// Today on the user's clock (UTC if the zone can't be read).
fn today() -> Day {
    let now = glib::DateTime::now_local()
        .or_else(|_| glib::DateTime::now_utc())
        .expect("the clock has a date");
    Day::new(now.year(), now.month() as u32, now.day_of_month() as u32)
        .expect("GLib's date is a real day")
}

/// The locale's first day of the week, 0 Monday to 6 Sunday: as the locale
/// says, or Monday, as ISO 8601 has it, when it can't say (§20).
fn first_weekday() -> u32 {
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
fn full_date(day: Day) -> String {
    // Translators: a day in the date picker as a screen reader reads it, as
    // GLib's g_date_time_format writes it: "Saturday 14 November 2026".
    day_text(day, &gettext("%A %-e %B %Y"))
}

/// The picker's header: "November 2026".
fn month_title(day: Day) -> String {
    // Translators: the date picker's month and year, as GLib's
    // g_date_time_format writes them: "November 2026".
    day_text(day, &gettext("%B %Y"))
}

/// What a day's state adds to its name (PROP-02).
fn day_description(selected: bool, today: bool) -> String {
    match (selected, today) {
        (true, true) => gettext("Selected, today"),
        (true, false) => gettext("Selected"),
        (false, true) => gettext("Today"),
        (false, false) => String::new(),
    }
}

/// Where the picker's start edge sits, from the value column (B2).
const POPOVER_X: i32 = -14;
/// The value's pill inside its 36 px row: `style.css`'s margin and height.
const PILL_MARGIN: i32 = 3;
const PILL_HEIGHT: i32 = 30;

/// The popover and what it shows. Built the first time it opens.
struct Picker {
    popover: gtk::Popover,
    title: gtk::Label,
    grid: gtk::Grid,
    days: Vec<gtk::Button>,
    /// The day each button shows.
    shown: RefCell<Vec<Day>>,
    time: gtk::Entry,
    /// The day keyboard focus is on, or would be: the grid shows its month.
    focus: Cell<Day>,
    /// The day the value names.
    selected: Cell<Option<Day>>,
    first_weekday: u32,
    /// A commit closed the popover (or it has closed): nothing is left to commit.
    done: Cell<bool>,
    /// Esc was pressed: the popover is closing without committing the time.
    /// Cleared again once the key has been handled, so an Esc that only
    /// closed the entry's own menu doesn't count.
    esc: Cell<bool>,
    /// A press on a day, Clear or Today moved focus out of the time entry:
    /// the click makes the one edit, with the typed time in it.
    acting: Cell<bool>,
    /// The user has changed the time since it was set.
    time_touched: Cell<bool>,
    programmatic: Cell<bool>,
}

impl Picker {
    /// Show `focus`'s month.
    fn refresh(&self) {
        let focus = self.focus.get();
        let (today, selected) = (today(), self.selected.get());
        let title = month_title(focus);
        self.title.set_label(&title);
        self.grid
            .update_property(&[gtk::accessible::Property::Label(&title)]);
        let grid = dates::month_grid(focus, self.first_weekday);
        for (button, day) in self.days.iter().zip(&grid) {
            if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                label.set_label(&day_text(*day, "%-e"));
            }
            let states = [
                ("other-month", !day.same_month(&focus)),
                ("today", *day == today),
                ("selected", Some(*day) == selected),
            ];
            for (class, on) in states {
                if on {
                    button.add_css_class(class);
                } else {
                    button.remove_css_class(class);
                }
            }
            // One keyboard stop for the grid: the arrow keys move in it.
            button.set_focusable(*day == focus);
            button.update_property(&[
                gtk::accessible::Property::Label(&full_date(*day)),
                gtk::accessible::Property::Description(&day_description(
                    Some(*day) == selected,
                    *day == today,
                )),
            ]);
        }
        *self.shown.borrow_mut() = grid;
    }

    fn focused_button(&self) -> Option<gtk::Button> {
        let focus = self.focus.get();
        let at = self.shown.borrow().iter().position(|d| *d == focus)?;
        self.days.get(at).cloned()
    }

    /// Move keyboard focus to `day`, showing its month.
    fn move_to(&self, day: Day) {
        self.focus.set(day);
        self.refresh();
        if let Some(b) = self.focused_button() {
            b.grab_focus();
        }
    }

    fn set_time_text(&self, text: &str) {
        self.programmatic.set(true);
        self.time.set_text(text);
        self.programmatic.set(false);
        self.time_touched.set(false);
        self.set_time_invalid(false);
    }

    fn set_time_invalid(&self, invalid: bool) {
        let state = if invalid {
            self.time.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            self.time.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        self.time
            .update_state(&[gtk::accessible::State::Invalid(state)]);
        let why = if invalid {
            gettext("This isn’t a time")
        } else {
            String::new()
        };
        self.time
            .update_property(&[gtk::accessible::Property::Description(&why)]);
    }

    /// The typed time: `None` if untouched, `Some(None)` if it isn't a time.
    fn typed_time(&self) -> Option<Option<(u32, u32)>> {
        if !self.time_touched.get() {
            return None;
        }
        let (am, pm) = am_pm();
        Some(dates::parse_time(&self.time.text(), &am, &pm))
    }
}

struct DateState {
    button: gtk::MenuButton,
    label: gtk::Label,
    /// The value the note holds, as written.
    value: RefCell<String>,
    /// Date & Time rather than Date.
    with_time: bool,
    index: usize,
    key: String,
    /// The key as the row shows it.
    name: String,
    host: Host,
    picker: RefCell<Option<Rc<Picker>>>,
    /// Follows GNOME's Time Format while the row is there.
    /// The settings it is connected to, kept so `Drop` needn't look them up.
    clock_handler: RefCell<Option<(gio::Settings, glib::SignalHandlerId)>>,
}

impl Drop for DateState {
    fn drop(&mut self) {
        if let Some((settings, h)) = self.clock_handler.take() {
            settings.disconnect(h);
        }
    }
}

impl DateState {
    /// GNOME's Time Format changed: the times show on the new clock.
    fn clock_changed(&self) {
        if !self.with_time {
            return;
        }
        self.show_value();
        if let Some(p) = self.picker()
            && !p.time_touched.get()
        {
            p.set_time_text(&time_text(&self.value.borrow()));
        }
    }

    fn picker(&self) -> Option<Rc<Picker>> {
        self.picker.borrow().clone()
    }

    fn show_value(&self) {
        let value = self.value.borrow().clone();
        let text = if self.with_time {
            display::date_time_text(&value, &medium_date_time)
        } else {
            display::date_text(&value, &medium_date)
        };
        self.label.set_label(&text);
        // An empty value fills the column, so there is something to click.
        let empty = text.is_empty();
        self.button.set_hexpand(empty);
        self.button.set_halign(if empty {
            gtk::Align::Fill
        } else {
            gtk::Align::Start
        });
        let name = if text.is_empty() {
            self.name.clone()
        } else {
            gettext_f("{key}: {value}", &[("key", &self.name), ("value", &text)])
        };
        // The type is the description: without one, GTK makes one from the
        // open picker's days ("Selected Today"). The toggle inside the menu
        // button is what takes focus, so it gets both too.
        let kind = type_name(if self.with_time {
            PropType::DateTime
        } else {
            PropType::Date
        });
        let inner = self.button.first_child();
        let widgets = std::iter::once(self.button.upcast_ref::<gtk::Widget>()).chain(&inner);
        for w in widgets {
            w.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(&kind),
            ]);
        }
    }

    /// Close the picker, then write `value`: one undo step.
    fn send(&self, value: NewValue) {
        if let Some(p) = self.picker() {
            p.done.set(true);
            p.time_touched.set(false);
        }
        self.button.popdown();
        self.host.edit(PropEdit::Set {
            index: self.index,
            key: self.key.clone(),
            value,
        });
    }

    /// PROP-02: picking a day commits at once, one edit. A Date picker
    /// closes (`close`); a Date & Time one stays open with focus in the
    /// time, so the time can be set next. A
    /// time typed and not yet committed goes with the day.
    /// A time that isn't one keeps the popover open, the entry marked, and
    /// writes nothing. A typed time equal to the value's own is no change,
    /// so seconds survive.
    fn pick(&self, day: Day, close: bool) {
        // The press that started this has been handled.
        if let Some(p) = self.picker() {
            p.acting.set(false);
        }
        let typed = match self.picker().and_then(|p| p.typed_time()) {
            Some(None) if self.with_time => {
                if let Some(p) = self.picker() {
                    p.set_time_invalid(true);
                }
                return;
            }
            Some(Some(time)) if self.with_time && !self.same_time(time) => Some(time),
            _ => None,
        };
        let value = match typed {
            Some((h, m)) => dates::timed(day, h, m),
            None => dates::picked(&self.value.borrow(), day, self.with_time),
        };
        let value = NewValue::Text(value);
        if close {
            self.send(value);
            return;
        }
        let Some(p) = self.picker() else { return };
        p.time_touched.set(false);
        self.host.edit(PropEdit::Set {
            index: self.index,
            key: self.key.clone(),
            value,
        });
        // The value's own time shows now; the next keys replace it.
        p.time.grab_focus();
    }

    /// Whether the value already has this hour and minute.
    fn same_time(&self, (hour, minute): (u32, u32)) -> bool {
        parse_date_time(&self.value.borrow())
            .is_some_and(|(_, t)| (t.hour, t.minute) == (hour, minute))
    }

    /// Commit a typed time on the value's day, or today's. False if what was
    /// typed isn't a time: the entry is marked and nothing is written.
    fn commit_time(&self, close: bool) -> bool {
        let Some(p) = self.picker() else { return true };
        match p.typed_time() {
            // Nothing typed: Enter still closes.
            None => {
                if close {
                    p.done.set(true);
                    self.button.popdown();
                }
                true
            }
            Some(None) => {
                p.set_time_invalid(true);
                false
            }
            // Retyping the time the value has changes nothing.
            Some(Some(time)) if self.same_time(time) => {
                p.time_touched.set(false);
                if close {
                    p.done.set(true);
                    self.button.popdown();
                }
                true
            }
            Some(Some((h, m))) => {
                // An empty value gets today's date with the time (§20).
                let day = p.selected.get().unwrap_or_else(today);
                let value = NewValue::Text(dates::timed(day, h, m));
                if close {
                    self.send(value);
                } else {
                    p.time_touched.set(false);
                    self.host.edit(PropEdit::Set {
                        index: self.index,
                        key: self.key.clone(),
                        value,
                    });
                }
                true
            }
        }
    }

    /// The picker as the value says, about to open.
    fn open(&self, p: &Picker) {
        let value = self.value.borrow().clone();
        let selected = dates::value_day(&value);
        p.selected.set(selected);
        p.focus.set(selected.unwrap_or_else(today));
        p.done.set(false);
        p.esc.set(false);
        p.acting.set(false);
        p.grid.remove_css_class("keyboard");
        p.set_time_text(&time_text(&value));
        p.refresh();
    }
}

/// A Date or Date & Time value: a button showing the value as A1 does, which
/// opens the picker (B2). Click, Enter or Space open it.
#[derive(Clone)]
pub struct DateField(Rc<DateState>);

impl DateField {
    pub fn new(model: &RowModel, with_time: bool, value: &str, host: Host) -> Self {
        relm4::view! {
            button = gtk::MenuButton {
                set_has_frame: false,
                set_valign: gtk::Align::Center,
                add_css_class: "property-date",

                #[wrap(Some)]
                #[name = "label"]
                set_child = &gtk::Label {
                    set_xalign: 0.0,
                    add_css_class: "property-text",
                },
            }
        }
        let field = Self(Rc::new(DateState {
            button,
            label,
            value: RefCell::new(value.to_string()),
            with_time,
            index: model.index,
            key: model.key.clone(),
            name: model.label.clone(),
            host,
            picker: RefCell::default(),
            clock_handler: RefCell::default(),
        }));
        field.0.show_value();
        if with_time && let Some(settings) = gnome_interface() {
            let weak = Rc::downgrade(&field.0);
            let h = settings.connect_changed(Some(CLOCK_FORMAT), move |_, _| {
                if let Some(st) = weak.upgrade() {
                    st.clock_changed();
                }
            });
            // GSettings only promises `changed` for a key read while a
            // handler is connected.
            settings.string(CLOCK_FORMAT);
            *field.0.clock_handler.borrow_mut() = Some((settings, h));
        }
        let weak = Rc::downgrade(&field.0);
        field.0.button.set_create_popup_func(move |_| {
            let Some(st) = weak.upgrade() else { return };
            let picker = st.picker().unwrap_or_else(|| {
                let p = build_picker(&st);
                *st.picker.borrow_mut() = Some(p.clone());
                p
            });
            st.open(&picker);
        });
        field
    }

    pub fn widget(&self) -> &gtk::MenuButton {
        &self.0.button
    }

    /// Date & Time rather than Date.
    pub fn with_time(&self) -> bool {
        self.0.with_time
    }

    /// The note's value changed.
    pub fn set_value(&self, value: &str) {
        let st = &self.0;
        if *st.value.borrow() == value {
            return;
        }
        *st.value.borrow_mut() = value.to_string();
        st.show_value();
        // A commit that leaves the picker open (the time, on focus leaving)
        // shows its day.
        if let Some(p) = st.picker().filter(|p| p.popover.is_visible()) {
            let selected = dates::value_day(value);
            p.selected.set(selected);
            if let Some(day) = selected {
                p.focus.set(day);
            }
            p.refresh();
            if !p.time_touched.get() {
                p.set_time_text(&time_text(value));
            }
        }
    }

    /// The note is being left: a typed time goes in, and the picker closes.
    pub fn commit(&self, _how: Commit) {
        let st = &self.0;
        if let Some(p) = st.picker().filter(|p| p.popover.is_visible()) {
            st.commit_time(false);
            p.done.set(true);
            p.popover.popdown();
        }
    }

    pub fn grab(&self) {
        self.0.button.grab_focus();
    }
}

/// The picker, as B2 draws it. The static parts are declared; the days are
/// made in a loop.
fn build_picker(st: &Rc<DateState>) -> Rc<Picker> {
    // Outside `view!`, where xgettext finds them.
    let (previous, next_month) = (gettext("Previous Month"), gettext("Next Month"));
    let (time_name, clear_name, today_name) = (gettext("Time"), gettext("Clear"), gettext("Today"));
    relm4::view! {
        popover = gtk::Popover {
            add_css_class: "date-picker",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,

                gtk::CenterBox {
                    add_css_class: "date-header",

                    #[wrap(Some)]
                    #[name = "prev"]
                    set_start_widget = &gtk::Button {
                        set_icon_name: "go-previous-symbolic",
                        set_tooltip_text: Some(&previous),
                        add_css_class: "flat",
                        add_css_class: "circular",
                    },
                    #[wrap(Some)]
                    #[name = "title"]
                    set_center_widget = &gtk::Label {
                        add_css_class: "date-title",
                    },
                    #[wrap(Some)]
                    #[name = "next"]
                    set_end_widget = &gtk::Button {
                        set_icon_name: "go-next-symbolic",
                        set_tooltip_text: Some(&next_month),
                        add_css_class: "flat",
                        add_css_class: "circular",
                    },
                },
                #[name = "grid"]
                gtk::Grid {
                    set_column_homogeneous: true,
                    add_css_class: "date-grid",
                },
                gtk::Box {
                    set_visible: st.with_time,
                    set_spacing: 12,
                    add_css_class: "date-time",

                    #[name = "time_label"]
                    gtk::Label {
                        set_label: &time_name,
                        add_css_class: "dim-label",
                    },
                    #[name = "time"]
                    gtk::Entry {
                        set_hexpand: true,
                        set_width_chars: 8,
                    },
                },
                gtk::Box {
                    add_css_class: "date-actions",

                    #[name = "clear"]
                    gtk::Button {
                        set_label: &clear_name,
                        set_hexpand: true,
                        set_halign: gtk::Align::Start,
                        add_css_class: "flat",
                    },
                    #[name = "today_button"]
                    gtk::Button {
                        set_label: &today_name,
                        set_halign: gtk::Align::End,
                    },
                },
            }
        }
    }
    time.update_relation(&[gtk::accessible::Relation::LabelledBy(&[
        time_label.upcast_ref()
    ])]);
    // The weekday names: GLib's, counted from a Monday.
    let first_weekday = first_weekday();
    let monday = Day::new(2026, 11, 2).expect("a real day");
    for col in 0..7 {
        let day = monday.add_days(i64::from((first_weekday + col) % 7));
        relm4::view! {
            weekday = gtk::Label {
                set_label: &day_text(day, "%a"),
                add_css_class: "date-weekday",
            }
        }
        grid.attach(&weekday, col as i32, 0, 1, 1);
    }
    let mut days = Vec::with_capacity(dates::GRID_DAYS);
    for i in 0..dates::GRID_DAYS {
        relm4::view! {
            button = gtk::Button {
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Center,
                add_css_class: "date-day",
                #[wrap(Some)]
                set_child = &gtk::Label {},
            }
        }
        grid.attach(&button, (i % 7) as i32, (i / 7) as i32 + 1, 1, 1);
        days.push(button);
    }
    let picker = Rc::new(Picker {
        popover: popover.clone(),
        title,
        grid,
        days,
        shown: RefCell::default(),
        time,
        focus: Cell::new(today()),
        selected: Cell::new(None),
        first_weekday,
        done: Cell::new(false),
        esc: Cell::new(false),
        acting: Cell::new(false),
        time_touched: Cell::new(false),
        programmatic: Cell::new(false),
    });
    connect_picker(st, &picker, [&prev, &next, &clear, &today_button]);
    // The press that takes focus from the time entry is the start of the
    // one edit: the entry's own commit mustn't run first.
    for button in picker.days.iter().chain([&clear, &today_button]) {
        let press = gtk::GestureClick::new();
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&picker);
        press.connect_pressed(move |_, _, _, _| {
            if let Some(p) = weak.upgrade() {
                p.acting.set(true);
            }
        });
        button.add_controller(press);
    }
    st.button.set_popover(Some(&popover));
    // B2: the picker's start edge sits just before the value's pill, with
    // its arrow under the pill's first characters, as far in from the
    // rounded corner as the menus'.
    crate::popover_anchor::point_rect(
        &popover,
        &menu_anchor(POPOVER_X + MENU_ARROW_INSET, PILL_MARGIN, PILL_HEIGHT),
    );
    picker
}

fn connect_picker(st: &Rc<DateState>, p: &Rc<Picker>, buttons: [&gtk::Button; 4]) {
    let [prev, next, clear, today_button] = buttons;
    // Weak both ways: the popover belongs to the button the state holds.
    for (i, button) in p.days.iter().enumerate() {
        let (st, picker) = (Rc::downgrade(st), Rc::downgrade(p));
        button.connect_clicked(move |_| {
            let (Some(st), Some(p)) = (st.upgrade(), picker.upgrade()) else {
                return;
            };
            let day = p.shown.borrow().get(i).copied();
            if let Some(day) = day {
                st.pick(day, !st.with_time);
            }
        });
    }
    for (button, by) in [(prev, -1), (next, 1)] {
        let picker = Rc::downgrade(p);
        button.connect_clicked(move |_| {
            if let Some(p) = picker.upgrade() {
                p.focus.set(p.focus.get().add_months(by));
                p.refresh();
            }
        });
    }
    let weak = Rc::downgrade(st);
    clear.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.send(NewValue::Empty);
        }
    });
    let weak = Rc::downgrade(st);
    today_button.connect_clicked(move |_| {
        // Today sets the day and closes, in a Date & Time picker too: it
        // is the quick way out (a typed time goes with it).
        if let Some(st) = weak.upgrade() {
            st.pick(today(), true);
        }
    });
    // The arrow keys move the day, PageUp and PageDown the month.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let picker = Rc::downgrade(p);
    keys.connect_key_pressed(move |ctl, key, _, mods| {
        let Some(p) = picker.upgrade() else {
            return glib::Propagation::Proceed;
        };
        // Caps Lock and Num Lock don't count as modifiers.
        if mods.intersects(gtk::accelerator_get_default_mod_mask()) {
            return glib::Propagation::Proceed;
        }
        let rtl = ctl
            .widget()
            .is_some_and(|w| w.direction() == gtk::TextDirection::Rtl);
        let side = if rtl { -1 } else { 1 };
        let focus = p.focus.get();
        let to = match key {
            gdk::Key::Left | gdk::Key::KP_Left => focus.add_days(-side),
            gdk::Key::Right | gdk::Key::KP_Right => focus.add_days(side),
            gdk::Key::Up | gdk::Key::KP_Up => focus.add_days(-7),
            gdk::Key::Down | gdk::Key::KP_Down => focus.add_days(7),
            gdk::Key::Page_Up | gdk::Key::KP_Page_Up => focus.add_months(-1),
            gdk::Key::Page_Down | gdk::Key::KP_Page_Down => focus.add_months(1),
            _ => return glib::Propagation::Proceed,
        };
        p.move_to(to);
        glib::Propagation::Stop
    });
    p.grid.add_controller(keys);
    // Esc closes without a change, the typed time included. Any key marks
    // the grid as used from the keyboard, so its focused day is ringed: a
    // popover's days don't get `:focus-visible` under Xvfb, and the ring
    // mustn't show when the picker is only clicked (B2).
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let picker = Rc::downgrade(p);
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(p) = picker.upgrade() else {
            return glib::Propagation::Proceed;
        };
        p.grid.add_css_class("keyboard");
        let plain = !mods.intersects(gtk::accelerator_get_default_mod_mask());
        if key == gdk::Key::Escape && plain {
            p.esc.set(true);
            let weak = Rc::downgrade(&p);
            glib::idle_add_local_once(move || {
                if let Some(p) = weak.upgrade() {
                    p.esc.set(false);
                }
            });
        }
        glib::Propagation::Proceed
    });
    p.popover.add_controller(keys);
    // Opening puts focus on the selected day, or today.
    let picker = Rc::downgrade(p);
    p.popover.connect_map(move |_| {
        if let Some(b) = picker.upgrade().and_then(|p| p.focused_button()) {
            b.grab_focus();
        }
    });
    // The time commits on Enter (and closes), and when focus leaves it.
    let picker = Rc::downgrade(p);
    p.time.connect_changed(move |_| {
        if let Some(p) = picker.upgrade()
            && !p.programmatic.get()
        {
            p.time_touched.set(true);
            p.set_time_invalid(false);
        }
    });
    let weak = Rc::downgrade(st);
    p.time.connect_activate(move |_| {
        if let Some(st) = weak.upgrade() {
            st.commit_time(true);
        }
    });
    let focus = gtk::EventControllerFocus::new();
    let weak = Rc::downgrade(st);
    focus.connect_leave(move |_| {
        let weak = weak.clone();
        // After the focus change, as a text field commits.
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if let Some(st) = weak.upgrade()
                && let Some(p) = st.picker()
            {
                let acting = p.acting.replace(false);
                if !acting && !p.done.get() && !p.esc.get() {
                    st.commit_time(false);
                }
            }
            glib::ControlFlow::Break
        });
    });
    p.time.add_controller(focus);
    // Closing by a click outside commits a typed time; Esc doesn't.
    let weak = Rc::downgrade(st);
    p.popover.connect_closed(move |_| {
        let Some(st) = weak.upgrade() else { return };
        if st.picker().is_some_and(|p| !p.done.get() && !p.esc.get()) {
            st.commit_time(false);
        }
        if let Some(p) = st.picker() {
            p.done.set(true);
        }
    });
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
