//! The editor's app-wide preferences (spec §12, ED-09, THEME-03): Line Width
//! and the editor font, followed live by every open editor.
//!
//! - **Line Width** is the view's column (`LiveView::set_line_width`); each
//!   editor follows the `line-width` key itself (`LiveEditor::follow_preferences`).
//! - **The editor font** is one CSS rule for every editor, on a provider
//!   above the app's own stylesheet (`EditorFont`). GTK has no other way to
//!   set a text view's font; heading and code tags scale from it, so the
//!   size chosen is the body size (§20, milestone 8). Each editor notices
//!   the new font when GTK applies it (`LiveView::connect_font_changed`) and
//!   measures and restyles again.

use super::view::LineWidth;
use crate::i18n::gettext;
use relm4::gtk::glib::translate::IntoGlib;
use relm4::gtk::{self, gio, pango, prelude::*};

/// The body size when no font is chosen (THEME-03).
pub const BASE_POINTS: i32 = 12;

/// The `line-width` key's value (its enum nick).
pub fn line_width(nick: &str) -> LineWidth {
    match nick {
        "narrow" => LineWidth::Narrow,
        "wide" => LineWidth::Wide,
        "full" => LineWidth::Full,
        _ => LineWidth::Medium,
    }
}

/// The nick the `line-width` key stores for `w`.
pub fn line_width_nick(w: LineWidth) -> &'static str {
    match w {
        LineWidth::Narrow => "narrow",
        LineWidth::Medium => "medium",
        LineWidth::Wide => "wide",
        LineWidth::Full => "full",
    }
}

/// Line Width's choices, in the order the Preferences list shows them.
pub const LINE_WIDTHS: [LineWidth; 4] = [
    LineWidth::Narrow,
    LineWidth::Medium,
    LineWidth::Wide,
    LineWidth::Full,
];

/// The name Preferences shows for a line width.
pub fn line_width_label(w: LineWidth) -> String {
    match w {
        LineWidth::Narrow => gettext("Narrow"),
        LineWidth::Medium => gettext("Medium"),
        LineWidth::Wide => gettext("Wide"),
        LineWidth::Full => gettext("Full"),
    }
}

/// `"…"` with CSS string escapes.
fn css_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            // A newline can't be in a CSS string; a family never has one.
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The CSS rule for the editor font: empty while Use System Font is on or
/// no font is chosen (the stylesheet's system font at 12 pt then applies).
/// `font` is a Pango font description, as the `editor-font` key holds it.
/// A size it leaves out stays 12 pt.
pub fn font_css(use_system: bool, font: &str) -> String {
    if use_system || font.trim().is_empty() {
        return String::new();
    }
    let desc = pango::FontDescription::from_string(font);
    let mut rules = Vec::new();
    let mask = desc.set_fields();
    if let Some(family) = desc.family().filter(|f| !f.is_empty()) {
        rules.push(format!("font-family: {};", css_string(&family)));
    }
    if desc.size() > 0 {
        let size = desc.size() as f64 / pango::SCALE as f64;
        let unit = if desc.is_size_absolute() { "px" } else { "pt" };
        rules.push(format!("font-size: {}{unit};", trim_number(size)));
    }
    if mask.contains(pango::FontMask::WEIGHT) {
        let w: i32 = desc.weight().into_glib();
        rules.push(format!("font-weight: {};", w.clamp(1, 1000)));
    }
    if mask.contains(pango::FontMask::STYLE) {
        let style = match desc.style() {
            pango::Style::Italic => "italic",
            pango::Style::Oblique => "oblique",
            _ => "normal",
        };
        rules.push(format!("font-style: {style};"));
    }
    if rules.is_empty() {
        return String::new();
    }
    format!("textview.burrow-editor {{ {} }}", rules.join(" "))
}

/// `12` rather than `12.0`, and at most two decimals.
fn trim_number(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The system font's family (THEME-03), from GTK's `gtk-font-name`.
pub fn system_family() -> String {
    gtk::Settings::default()
        .and_then(|s| s.gtk_font_name())
        .map(|n| pango::FontDescription::from_string(&n))
        .and_then(|d| d.family().map(|f| f.to_string()))
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| "Sans".into())
}

/// The font the editor uses with Use System Font on: the system family at
/// 12 pt (THEME-03), e.g. "Adwaita Sans 12".
pub fn system_font() -> pango::FontDescription {
    let mut d = pango::FontDescription::new();
    d.set_family(&system_family());
    d.set_size(BASE_POINTS * pango::SCALE);
    d
}

/// The font the editor uses now, as the Editor Font row shows it.
pub fn current_font(settings: &gio::Settings) -> pango::FontDescription {
    if settings.boolean("use-system-font") {
        return system_font();
    }
    pango::FontDescription::from_string(&font_label(&settings.string("editor-font")))
}

/// What the Editor Font row shows for the `editor-font` key's value: the
/// font, or the system's at 12 pt while none is chosen (board F1).
pub fn font_label(font: &str) -> String {
    let mut d = if font.trim().is_empty() {
        system_font()
    } else {
        pango::FontDescription::from_string(font)
    };
    if d.family().is_none_or(|f| f.is_empty()) {
        d.set_family(&system_family());
    }
    if d.size() <= 0 {
        d.set_size(BASE_POINTS * pango::SCALE);
    }
    d.to_string()
}

/// Keeps the editor font's CSS current with the settings while it lives;
/// dropping it removes the rule and stops following them.
pub struct EditorFont {
    provider: gtk::CssProvider,
    settings: gio::Settings,
    handlers: Vec<gtk::glib::SignalHandlerId>,
}

impl EditorFont {
    /// Follow `settings` on the default display. Above the app's
    /// stylesheet (`relm4::set_global_css`, at APPLICATION priority), whose
    /// `textview.burrow-editor` rule sets the 12 pt default.
    pub fn install(settings: &gio::Settings) -> Option<Self> {
        let display = gtk::gdk::Display::default()?;
        let provider = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        let apply = {
            let p = provider.clone();
            move |s: &gio::Settings| {
                let css = font_css(s.boolean("use-system-font"), &s.string("editor-font"));
                p.load_from_string(&css);
            }
        };
        apply(settings);
        let handlers = ["use-system-font", "editor-font"]
            .into_iter()
            .map(|key| {
                let apply = apply.clone();
                settings.connect_changed(Some(key), move |s, _| apply(s))
            })
            .collect();
        Some(Self {
            provider,
            settings: settings.clone(),
            handlers,
        })
    }
}

impl Drop for EditorFont {
    fn drop(&mut self) {
        for h in self.handlers.drain(..) {
            self.settings.disconnect(h);
        }
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_remove_provider_for_display(&display, &self.provider);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_width_nicks_round_trip() {
        for w in LINE_WIDTHS {
            assert_eq!(line_width(line_width_nick(w)), w);
        }
        assert_eq!(line_width("huge"), LineWidth::Medium);
    }

    #[test]
    fn the_system_font_needs_no_rule() {
        assert_eq!(font_css(true, "Serif 16"), "");
        assert_eq!(font_css(false, ""), "");
        assert_eq!(font_css(false, "  "), "");
    }

    #[test]
    fn a_chosen_font_sets_family_and_body_size() {
        assert_eq!(
            font_css(false, "Serif 16"),
            r#"textview.burrow-editor { font-family: "Serif"; font-size: 16pt; font-weight: 400; font-style: normal; }"#
        );
        assert_eq!(
            font_css(false, "Noto Serif 10.5"),
            r#"textview.burrow-editor { font-family: "Noto Serif"; font-size: 10.5pt; font-weight: 400; font-style: normal; }"#
        );
        // No size: the stylesheet's 12 pt stays.
        assert_eq!(
            font_css(false, "Cantarell"),
            r#"textview.burrow-editor { font-family: "Cantarell"; font-weight: 400; font-style: normal; }"#
        );
    }

    #[test]
    fn a_chosen_face_sets_weight_and_style() {
        assert_eq!(
            font_css(false, "Serif Bold Italic 14"),
            r#"textview.burrow-editor { font-family: "Serif"; font-size: 14pt; font-weight: 700; font-style: italic; }"#
        );
    }

    #[test]
    fn the_font_row_names_the_chosen_font() {
        assert_eq!(font_label("Serif 18"), "Serif 18");
        assert_eq!(font_label("Serif Bold 14"), "Serif Bold 14");
        // No size: the body's 12 pt.
        assert_eq!(font_label("Serif"), "Serif 12");
    }

    #[test]
    fn a_family_is_escaped() {
        assert_eq!(css_string(r#"a"b\c"#), r#""a\"b\\c""#);
    }
}
